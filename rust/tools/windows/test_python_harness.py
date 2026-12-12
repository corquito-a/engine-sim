"""Device-free tests: python -m unittest discover -s rust/tools/windows -p test_python_harness.py"""
import argparse
import csv
import io
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import unittest
from unittest import mock
import wave

import test_engine_sim as harness


class HarnessTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory(prefix="engine harness tests ")
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)

    def test_wave_metrics_and_reject_truncation(self):
        path = self.root / "fixture.wav"
        with wave.open(str(path), "wb") as stream:
            stream.setparams((1, 2, 44100, 0, "NONE", "not compressed"))
            stream.writeframes(b"\x00\x80\xff\x7f\x00\x00\xe8\x03")
        metrics = harness.wav_metrics(path)
        self.assertEqual(metrics["samples"], 4)
        self.assertEqual(metrics["peakPcm"], 32768)
        self.assertEqual(metrics["dcPcm"], 249.75)
        self.assertEqual(metrics["fullScaleSamples"], 2)
        self.assertEqual(metrics["zeroSamples"], 1)
        path.write_bytes(path.read_bytes()[:-2])
        with self.assertRaises(ValueError):
            harness.wav_metrics(path)

    def test_ppm_header_shape_and_truncation(self):
        path = self.root / "fixture.ppm"
        path.write_bytes(b"P6\n2 1\n255\n123456")
        self.assertEqual(harness.ppm_metrics(path), {"width": 2, "height": 1, "pixelBytes": 6})
        path.write_bytes(b"P6\n2 1\n255\n123")
        with self.assertRaises(ValueError):
            harness.ppm_metrics(path)

    def test_telemetry_finite_monotonic_and_counts(self):
        path = self.root / "telemetry.csv"
        row = dict(frame=0, time_s=.016, rpm=100, vehicle_kmh=0, throttle=.5,
                   dyno_torque_nm=1, dyno_power_w=2, exhaust_pa=101325, chamber0_pa=101325, audio_samples=735)
        harness.write_csv(path, [row, dict(row, frame=1, time_s=.032, rpm=200)])
        metrics = harness.telemetry_metrics(path)
        self.assertEqual(metrics["audioSamples"], 1470)
        self.assertEqual(metrics["ranges"][0]["maximum"], 200)
        for bad in (dict(row, rpm="nan"), row):
            harness.write_csv(path, [row, bad])
            with self.assertRaises(ValueError):
                harness.telemetry_metrics(path)

    def test_pipeline_stage_and_distribution(self):
        path = self.root / "pipeline.txt"
        path.write_text("idle async=false: setup 1 ms\n  physics            median    1.250 / p95    2.500 / max    3.750 ms; >16.67ms 0/60\n", encoding="utf-8")
        rows = harness.pipeline_stages(path)
        self.assertEqual(len(rows), 1)
        self.assertEqual(rows[0]["medianMs"], 1.25)
        self.assertEqual(rows[0]["async"], "false")
        self.assertEqual(harness.distribution([1., 20., 3.])["over16_67ms"], 1)
        with self.assertRaises(ValueError):
            harness.distribution([float("nan")])

    def test_process_paths_arguments_logs_exit_and_cpu(self):
        child = self.root / "child script.py"
        arguments = ["space path\\", 'embedded"quote', "", "unicode-\u03b1"]
        child.write_text("import json,sys,time\nprint(json.dumps(sys.argv[1:]))\nprint('stderr captured',file=sys.stderr)\ntime.sleep(.3)\nsys.exit(7)\n", encoding="utf-8")
        result = harness.captured_process("exit", sys.executable, [str(child), *arguments], self.root, self.root, 10)
        self.assertEqual(result["exitCode"], 7)
        self.assertFalse(result["timedOut"])
        self.assertEqual(json.loads(Path(result["stdout"]).read_text()), arguments)
        self.assertIn("stderr captured", Path(result["stderr"]).read_text())
        if os.name == "nt":
            self.assertGreater(result["sampleCount"], 0)
            self.assertIn("cpuSeconds", result["resourceCounters"])
            self.assertIn("ioReadBytes", result["resourceCounters"])

    def test_hung_process_is_bounded(self):
        result = harness.captured_process("hang", sys.executable, ["-c", "import time; time.sleep(60)"], self.root, self.root, .5)
        self.assertTrue(result["timedOut"])
        self.assertNotEqual(result["exitCode"], 0)
        self.assertLess(result["wallSeconds"], 20)

    def make_harness(self):
        options = argparse.Namespace(root=self.root, output=self.root / "output", exe=None,
            baseline=None, quick=True, build=False, test_source=False, native=False,
            native_sync=False, native_seconds=10, trace=False, zip=False, repeats=1, benchmark_frames=10)
        instance = harness.Harness(options)
        instance.output.mkdir()
        return instance

    def test_expected_failure_is_not_crash_success(self):
        instance = self.make_harness()
        instance.run_case("reject", sys.executable, ["-c", "raise SystemExit(2)"], reject=True)
        self.assertFalse(instance.failures)
        instance.run_case("unexpected", sys.executable, ["-c", "raise SystemExit(2)"])
        self.assertTrue(instance.failures)

    def test_baseline_detects_changed_and_missing_artifacts(self):
        instance = self.make_harness()
        baseline = self.root / "baseline"
        baseline.mkdir()
        instance.options.baseline = baseline
        inputs = [{"name": "assets/main.mr", "sha256": "A"}]
        harness.save_json(instance.output / "inputs.json", inputs)
        harness.save_json(baseline / "inputs.json", inputs)
        harness.save_json(baseline / "artifacts.json", [{"name": "frame.ppm", "sha256": "ABC"}])
        instance.artifacts = [{"name": "frame.ppm", "sha256": "abc"}]
        instance.compare()
        self.assertFalse(instance.failures)
        instance.artifacts[0]["sha256"] = "different"
        instance.compare()
        self.assertTrue(instance.failures)
        instance.failures.clear()
        instance.artifacts.clear()
        instance.compare()
        self.assertTrue(instance.failures)

    def test_native_ranking_and_sample_loss(self):
        instance = self.make_harness()
        row = {key: 1. for key in ("frame_interval_ms", "input_ms", "physics_ms", "audio_collect_write_ms",
            "end_render_audio_ms", "history_pose_ms", "draw_ms", "gdi_present_ms", "pace_ms", "total_ms")}
        row.update(frame=0, physics_ms=10., pace_ms=100., audio_read=735, audio_accepted=700, device_queue_samples=4096)
        harness.write_csv(instance.output / "native.frames.csv", [row, dict(row, frame=1)])
        instance.native_summary()
        ranking = (instance.output / "native.bottlenecks.txt").read_text()
        self.assertTrue(ranking.splitlines()[1].startswith("physics_ms"))
        self.assertNotIn("pace_ms", ranking)
        self.assertTrue(instance.failures)

    def test_interrupted_run_preserves_summary(self):
        instance = self.make_harness()
        instance.output.rmdir()
        with mock.patch.object(instance, "inventory", side_effect=KeyboardInterrupt), mock.patch("sys.stdout", new_callable=io.StringIO):
            self.assertEqual(instance.execute(), 1)
        summary = harness.load_json(instance.output / "summary.json")
        self.assertFalse(summary["automatedPassed"])
        self.assertIn("Interrupted", summary["failures"][0])

    def test_trace_only_stops_owned_recording(self):
        for success in (False, True):
            with self.subTest(success=success):
                instance = self.make_harness()
                instance.options.native = instance.options.trace = True
                calls = []
                def run(name, *args, **kwargs):
                    calls.append(name)
                    if name == "native":
                        raise KeyboardInterrupt()
                    return {"exitCode": 0 if success else 1, "timedOut": False}
                with mock.patch.object(instance, "run_case", side_effect=run), mock.patch("sys.stdout", new_callable=io.StringIO):
                    with self.assertRaises(KeyboardInterrupt):
                        instance.native()
                self.assertEqual("wpr-stop" in calls, success)
                instance.output.rmdir()

    def test_output_overwrite_and_option_bounds(self):
        (self.root / "assets").mkdir()
        (self.root / "assets/main.mr").touch()
        (self.root / "es").mkdir()
        for extra in (["--output", str(self.root)], ["--native-seconds", "999"], ["--trace"]):
            with self.subTest(extra=extra), mock.patch("sys.stderr", new_callable=io.StringIO), self.assertRaises(SystemExit):
                harness.parse_args(["--root", str(self.root), *extra])


if __name__ == "__main__":
    unittest.main()
