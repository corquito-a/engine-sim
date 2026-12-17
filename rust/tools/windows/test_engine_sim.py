#!/usr/bin/env python3
"""Windows engine-sim validation/profiling; Python 3.9+, standard library only.

No PowerShell invocation or execution-policy changes. See WINDOWS-TESTING.txt.
"""
import argparse
import array
import csv
import ctypes
from ctypes import wintypes
import datetime as dt
import hashlib
import json
import math
import os
from pathlib import Path
import platform
import re
import shutil
import signal
import subprocess
import sys
import time
import uuid
import wave
import zipfile


def save_json(path, value):
    Path(path).write_text(json.dumps(value, indent=2, allow_nan=False) + "\n", encoding="utf-8")


def load_json(path):
    return json.loads(Path(path).read_text(encoding="utf-8-sig"))


def sha256(path):
    digest = hashlib.sha256()
    with Path(path).open("rb") as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest().upper()


def write_csv(path, rows):
    rows = list(rows)
    if rows:
        with Path(path).open("w", newline="", encoding="utf-8") as stream:
            writer = csv.DictWriter(stream, fieldnames=list(rows[0]))
            writer.writeheader()
            writer.writerows(rows)


def read_csv(path):
    with Path(path).open(newline="", encoding="utf-8-sig") as stream:
        return list(csv.DictReader(stream))


def ppm_metrics(path):
    with Path(path).open("rb") as stream:
        header = b"".join(stream.readline(256) for _ in range(3))
        match = re.fullmatch(rb"P6\n(\d+) (\d+)\n255\n", header)
        if not match:
            raise ValueError("unexpected PPM header")
        width, height = map(int, match.groups())
        if not (0 < width <= 10000 and 0 < height <= 10000):
            raise ValueError("unexpected PPM dimensions")
        if Path(path).stat().st_size - stream.tell() != width * height * 3:
            raise ValueError("PPM pixel byte count mismatch")
    return {"width": width, "height": height, "pixelBytes": width * height * 3}


def wav_metrics(path):
    with wave.open(str(path), "rb") as stream:
        if (stream.getnchannels(), stream.getsampwidth(), stream.getframerate(), stream.getcomptype()) != (1, 2, 44100, "NONE"):
            raise ValueError("expected PCM16 mono 44100 Hz")
        count = stream.getnframes()
        if not 0 < count <= 44100 * 15:
            raise ValueError("empty or unexpectedly long WAV (maximum 15 seconds)")
        raw = stream.readframes(count)
        if len(raw) != count * 2:
            raise ValueError("truncated PCM data")
    values = array.array("h", raw)
    if sys.byteorder != "little":
        values.byteswap()
    return {"samples": count, "seconds": count / 44100, "sampleRate": 44100,
            "peakPcm": max(abs(v) for v in values),
            "rmsPcm": math.sqrt(sum(v * v for v in values) / count),
            "dcPcm": sum(values) / count,
            "fullScaleSamples": sum(v in (-32768, 32767) for v in values),
            "zeroSamples": values.count(0), "sha256": sha256(path)}


def telemetry_metrics(path):
    rows = read_csv(path)
    if not rows:
        raise ValueError("empty telemetry")
    previous = -1.0
    samples = 0
    for row in rows:
        if not all(math.isfinite(float(value)) for value in row.values()):
            raise ValueError("non-finite telemetry")
        current = float(row["time_s"])
        if current <= previous:
            raise ValueError("non-increasing telemetry time")
        previous = current
        samples += int(row["audio_samples"])
    columns = ("rpm", "vehicle_kmh", "throttle", "dyno_torque_nm", "dyno_power_w", "exhaust_pa", "chamber0_pa")
    return {"frames": len(rows), "finalTimeSeconds": previous, "audioSamples": samples,
            "ranges": [{"column": key, "minimum": min(float(r[key]) for r in rows),
                        "maximum": max(float(r[key]) for r in rows)} for key in columns]}


def pipeline_stages(path):
    scenario = asynchronous = ""
    rows = []
    for line in Path(path).read_text(encoding="utf-8", errors="replace").splitlines():
        case = re.match(r"^(idle|cranking|ignition) async=(true|false):", line)
        if case:
            scenario, asynchronous = case.groups()
        match = re.match(r"^\s+(.*?)\s+median\s+([\d.]+) / p95\s+([\d.]+) / max\s+([\d.]+) ms; >16.67ms (\d+)/(\d+)", line)
        if match:
            stage, median, p95, maximum, misses, frames = match.groups()
            if not scenario:
                raise ValueError("stage without scenario")
            rows.append({"scenario": scenario, "async": asynchronous, "stage": stage.strip(),
                         "medianMs": float(median), "p95Ms": float(p95), "maxMs": float(maximum),
                         "overBudget": int(misses), "frames": int(frames)})
    return rows


def distribution(values):
    values = sorted(values)
    if not values or not all(math.isfinite(v) and v >= 0 for v in values):
        raise ValueError("empty/non-finite/negative timing series")
    # Same upper-middle/nearest-rank convention as the existing benchmarks.
    return {"frames": len(values), "medianMs": values[len(values) // 2],
            "p95Ms": values[math.ceil((len(values) - 1) * .95)], "maxMs": values[-1],
            "over16_67ms": sum(v > 1000 / 60 for v in values)}


class WindowsSampler:
    """Read-only Win32 process counters; owns no process handles."""
    def __init__(self):
        self.kernel = ctypes.WinDLL("kernel32", use_last_error=True)
        self.psapi = ctypes.WinDLL("psapi", use_last_error=True)

        class Memory(ctypes.Structure):
            _fields_ = [("cb", wintypes.DWORD), ("PageFaultCount", wintypes.DWORD)] + [
                (name, ctypes.c_size_t) for name in ("PeakWorkingSetSize", "WorkingSetSize", "QuotaPeakPagedPoolUsage",
                    "QuotaPagedPoolUsage", "QuotaPeakNonPagedPoolUsage", "QuotaNonPagedPoolUsage", "PagefileUsage", "PeakPagefileUsage", "PrivateUsage")]

        class IO(ctypes.Structure):
            _fields_ = [(name, ctypes.c_ulonglong) for name in ("ReadOperationCount", "WriteOperationCount", "OtherOperationCount", "ReadTransferCount", "WriteTransferCount", "OtherTransferCount")]

        self.Memory, self.IO = Memory, IO
        self.kernel.GetProcessTimes.argtypes = [wintypes.HANDLE] + [ctypes.POINTER(wintypes.FILETIME)] * 4
        self.kernel.GetProcessTimes.restype = wintypes.BOOL
        self.kernel.GetProcessHandleCount.argtypes = [wintypes.HANDLE, ctypes.POINTER(wintypes.DWORD)]
        self.kernel.GetProcessHandleCount.restype = wintypes.BOOL
        self.kernel.GetProcessIoCounters.argtypes = [wintypes.HANDLE, ctypes.POINTER(IO)]
        self.kernel.GetProcessIoCounters.restype = wintypes.BOOL
        self.psapi.GetProcessMemoryInfo.argtypes = [wintypes.HANDLE, ctypes.POINTER(Memory), wintypes.DWORD]
        self.psapi.GetProcessMemoryInfo.restype = wintypes.BOOL

    def sample(self, process):
        handle = wintypes.HANDLE(int(process._handle))  # CPython retains this handle through wait().
        created, exited, kernel, user = (wintypes.FILETIME() for _ in range(4))
        if not self.kernel.GetProcessTimes(handle, ctypes.byref(created), ctypes.byref(exited), ctypes.byref(kernel), ctypes.byref(user)):
            raise ctypes.WinError(ctypes.get_last_error())
        ticks = lambda t: (t.dwHighDateTime << 32) | t.dwLowDateTime
        result = {"cpuSeconds": (ticks(kernel) + ticks(user)) / 10_000_000}
        memory = self.Memory()
        memory.cb = ctypes.sizeof(memory)
        if self.psapi.GetProcessMemoryInfo(handle, ctypes.byref(memory), memory.cb):
            result.update(workingSetBytes=memory.WorkingSetSize, privateBytes=memory.PrivateUsage,
                          peakWorkingSetBytes=memory.PeakWorkingSetSize, pageFaultCount=memory.PageFaultCount)
        handles = wintypes.DWORD()
        if self.kernel.GetProcessHandleCount(handle, ctypes.byref(handles)):
            result["handles"] = handles.value
        io = self.IO()
        if self.kernel.GetProcessIoCounters(handle, ctypes.byref(io)):
            result.update(ioReadBytes=io.ReadTransferCount, ioWriteBytes=io.WriteTransferCount,
                          ioReadOperations=io.ReadOperationCount, ioWriteOperations=io.WriteOperationCount)
        return result


class ResizeStress:
    """Opt-in geometry stress on OUR HWND only; no input injection or global hooks."""
    def __init__(self):
        self.user = ctypes.WinDLL("user32", use_last_error=True)
        self.hwnd = None
        self.events, self.errors = [], []
        self.index = 0
        self.pending = None
        self.actions = []
        self.callback_type = ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
        self.user.EnumWindows.argtypes = [self.callback_type, wintypes.LPARAM]
        self.user.GetWindowThreadProcessId.argtypes = [wintypes.HWND, ctypes.POINTER(wintypes.DWORD)]
        self.user.IsWindowVisible.argtypes = [wintypes.HWND]
        self.user.GetWindowLongW.argtypes = [wintypes.HWND, ctypes.c_int]
        self.user.GetWindowLongW.restype = wintypes.LONG
        self.user.GetClientRect.argtypes = [wintypes.HWND, ctypes.POINTER(wintypes.RECT)]
        self.user.AdjustWindowRectEx.argtypes = [ctypes.POINTER(wintypes.RECT), wintypes.DWORD, wintypes.BOOL, wintypes.DWORD]
        self.user.SetWindowPos.argtypes = [wintypes.HWND, wintypes.HWND, ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_int, wintypes.UINT]
        self.user.ShowWindowAsync.argtypes = [wintypes.HWND, ctypes.c_int]

    def client(self):
        rect = wintypes.RECT()
        if not self.user.GetClientRect(self.hwnd, ctypes.byref(rect)):
            return None
        return [rect.right - rect.left, rect.bottom - rect.top]

    def tick(self, process, elapsed):
        if self.errors:
            return
        if self.hwnd is None:
            def visit(hwnd, _):
                pid = wintypes.DWORD()
                self.user.GetWindowThreadProcessId(hwnd, ctypes.byref(pid))
                if pid.value == process.pid and self.user.IsWindowVisible(hwnd):
                    self.hwnd = hwnd
                    return False
                return True
            callback = self.callback_type(visit)
            self.user.EnumWindows(callback, 0)
            if self.hwnd is None:
                if elapsed > 10:
                    self.errors.append("No visible application window found for resize stress")
                return
            style = self.user.GetWindowLongW(self.hwnd, -16) & 0xffffffff
            if style & 0x00050000 != 0x00050000:
                self.errors.append("Window lacks resize/maximize style; use the updated build")
                return
            sw, sh = self.user.GetSystemMetrics(0), self.user.GetSystemMetrics(1)
            for width, height in [(640,480),(800,600),(1024,768),(1280,800),(1920,1080),(2560,1440),(3840,2160)]:
                if width + 64 <= sw and height + 96 <= sh:
                    self.actions.append(("resize", width, height))
                else:
                    self.events.append({"action": "skip-unavailable-size", "requested": [width,height], "elapsedSeconds": elapsed})
            initial = self.client() or [640,480]
            self.actions += [("maximize",0,0),("restore",0,0),("minimize",0,0),("restore",0,0),("resize",*initial)]
        if self.pending is not None:
            event = self.events[self.pending]
            event["observedClient"] = self.client()
            if event["action"] == "resize" and event["observedClient"] != event["requested"]:
                self.errors.append("Client size did not follow resize request: " + str(event))
            self.pending = None
        if self.index >= len(self.actions) or elapsed < 3 + self.index * 3:
            return
        action, width, height = self.actions[self.index]
        self.index += 1
        event = {"action": action, "elapsedSeconds": elapsed}
        if action == "resize":
            rect = wintypes.RECT(0,0,width,height)
            style = self.user.GetWindowLongW(self.hwnd,-16) & 0xffffffff
            ex = self.user.GetWindowLongW(self.hwnd,-20) & 0xffffffff
            ok = self.user.AdjustWindowRectEx(ctypes.byref(rect),style,False,ex)
            if ok:
                # ASYNCWINDOWPOS prevents waiting indefinitely on a stuck UI thread.
                ok = self.user.SetWindowPos(self.hwnd,None,0,0,rect.right-rect.left,rect.bottom-rect.top,0x4016)
            if not ok:
                self.errors.append("Resize API request failed")
            event["requested"] = [width,height]
        else:
            self.user.ShowWindowAsync(self.hwnd,{"maximize":3,"restore":9,"minimize":6}[action])
        self.events.append(event)
        self.pending = len(self.events)-1

    def result(self):
        if not self.errors and (not self.actions or self.index < len(self.actions)):
            self.errors.append("Resize stress did not complete; keep the window open for the full session")
        return {"events": self.events, "errors": self.errors,
                "note": "Programmatic resize is not a substitute for manually dragging the border or testing per-monitor DPI. Sizes not fitting the primary display were skipped."}


def terminate_tree(process, prefix):
    if process.poll() is not None:
        return
    if os.name == "nt":
        # Only the process tree started by this run, never an image-wide kill.
        with Path(str(prefix) + ".kill.stdout.txt").open("wb") as out, Path(str(prefix) + ".kill.stderr.txt").open("wb") as err:
            try:
                subprocess.run([str(Path(os.environ["SystemRoot"]) / "System32/taskkill.exe"),
                                "/PID", str(process.pid), "/T", "/F"], stdout=out, stderr=err, timeout=5, check=False)
            except (OSError, subprocess.TimeoutExpired):
                pass
    else:  # Allows portable unit/integration testing; production CLI requires Windows.
        try:
            os.killpg(process.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
    if process.poll() is None:
        process.kill()
    process.wait(timeout=10)


def captured_process(name, executable, arguments, cwd, output, timeout=120, env=None, resize_stress=False):
    prefix = Path(output) / name
    stdout, stderr = Path(str(prefix) + ".stdout.txt"), Path(str(prefix) + ".stderr.txt")
    samples, warnings = [], []
    sampler = WindowsSampler() if os.name == "nt" else None
    probe = ResizeStress() if os.name == "nt" and resize_stress else None
    started = time.monotonic()
    process = None
    timed_out = False
    last_cpu = last_time = 0.0
    final = {}
    with stdout.open("wb") as out, stderr.open("wb") as err:
        try:
            process = subprocess.Popen([str(executable), *map(str, arguments)], cwd=str(cwd), env=env,
                stdout=out, stderr=err, stdin=subprocess.DEVNULL, shell=False,
                start_new_session=(os.name != "nt"))
            while process.poll() is None:
                elapsed = time.monotonic() - started
                if elapsed >= timeout:
                    timed_out = True
                    terminate_tree(process, prefix)
                    break
                if probe:
                    probe.tick(process, elapsed)
                if sampler:
                    try:
                        sample = sampler.sample(process)
                        sample["elapsedSeconds"] = elapsed
                        sample["cpuPercentOneCore"] = 100 * (sample["cpuSeconds"] - last_cpu) / max(.001, elapsed - last_time)
                        last_cpu, last_time = sample["cpuSeconds"], elapsed
                        samples.append(sample)
                    except OSError as error:
                        if not warnings:
                            warnings.append(str(error))
                time.sleep(min(.25, max(.001, timeout - elapsed)))
            process.wait(timeout=10)
            if sampler:
                try:
                    final = sampler.sample(process)
                except OSError as error:
                    warnings.append("Final resource sample unavailable: " + str(error))
        finally:
            if process is not None and process.poll() is None:
                terminate_tree(process, prefix)
    # Counter availability can vary at exit; emit a stable union of CSV fields.
    if samples:
        fields = list(dict.fromkeys(key for row in samples for key in row))
        write_csv(str(prefix) + ".process.csv", [{key: row.get(key, "") for key in fields} for row in samples])
    if not final and samples:
        final = dict(samples[-1])
    return {"name": name, "executable": str(executable), "arguments": list(map(str, arguments)),
            "pid": process.pid, "exitCode": process.returncode, "timedOut": timed_out,
            "wallSeconds": time.monotonic() - started, "sampleCount": len(samples),
            "stdout": str(stdout), "stderr": str(stderr), "resourceCounters": final,
            "samplingWarnings": warnings, "resizeStress": probe.result() if probe else None}


SCENARIOS = {
    "idle": ["--no-starter", "--no-ignition"],
    "crank": ["--starter", "0.8", "--no-ignition"],
    "fire-lift": ["--starter", "0.5", "--throttle", "1", "--lift", "0.9"],
    "dyno": ["--starter", "0.5", "--throttle", "0.5", "--dyno", "3000"],
    "drive": ["--starter", "0.5", "--throttle", "0.5", "--gear", "1", "--shift", "0.8", "--clutch", "0.5"],
    "keys": ["--hold", "S@0:0.5,A@0:0.1,R@0.6:0.9,D@0.7:0.8"],
}


class Harness:
    def __init__(self, options):
        self.options = options
        self.root = options.root.resolve()
        raw_script = getattr(options, "script", None) or "assets/main.mr"
        self.script = (
            (self.root / raw_script).resolve()
            if not Path(raw_script).is_absolute()
            else Path(raw_script).resolve()
        )
        self.output = options.output.resolve()
        self.results, self.failures, self.skips = [], [], []
        self.artifacts, self.audio, self.telemetry = [], [], []
        self.started = dt.datetime.now(dt.timezone.utc)
        self.env = os.environ.copy()
        self.env.pop("ENGINE_SIM_NATIVE_PROFILE", None)
        self.env["ENGINE_SIM_BENCH_ROOT"] = str(self.root)
        self.exe = options.exe.resolve() if options.exe else self.root / "engine-sim-shell.exe"
        if not options.exe and not self.exe.exists():
            self.exe = self.root / "rust/target/release/engine-sim-shell.exe"

    def run_case(self, name, executable, arguments, timeout=120, reject=False, cwd=None, env=None, optional=False, resize_stress=False):
        print(f"[{time.strftime('%H:%M:%S')}] {name} (limit {timeout}s)", flush=True)
        try:
            result = captured_process(name, executable, arguments, cwd or self.root, self.output, timeout, env or self.env, resize_stress=resize_stress)
            self.results.append(result)
            if result.get("resizeStress"):
                save_json(self.output / "native.resize-stress.json", result["resizeStress"])
                self.failures.extend(result["resizeStress"]["errors"])
            if result["samplingWarnings"]:
                self.skips.append(f"{name}: some resource samples unavailable; inspect samplingWarnings")
            if result["timedOut"] or (result["exitCode"] == 0) == reject:
                message = f"{name}: unexpected exit {result['exitCode']}, timeout={result['timedOut']}"
                (self.skips if optional else self.failures).append(message)
            return result
        except (OSError, subprocess.SubprocessError) as error:
            (self.skips if optional else self.failures).append(f"{name}: {error}")
            return None

    def artifact(self, name):
        path = self.output / name
        try:
            if path.suffix == ".ppm":
                metrics = ppm_metrics(path)
                size = re.match(r"still-(\d+)x(\d+)", name)
                expected = tuple(map(int, size.groups())) if size else (960, 540)
                if (metrics["width"], metrics["height"]) != expected:
                    raise ValueError("unexpected output resolution")
            self.artifacts.append({"name": name, "bytes": path.stat().st_size, "sha256": sha256(path)})
        except (OSError, ValueError) as error:
            self.failures.append(f"{name}: {error}")

    def inventory(self):
        system = {"utc": self.started.isoformat(), "python": sys.version, "os": platform.platform(),
                  "architecture": platform.machine(), "pythonPointerBits": ctypes.sizeof(ctypes.c_void_p) * 8,
                  "logicalProcessors": os.cpu_count(), "rustflags": self.env.get("RUSTFLAGS"),
                  "toolchain": self.env.get("RUSTUP_TOOLCHAIN"),
                  "harnessSha256": sha256(__file__),
                  "configuration": {key: str(value) if isinstance(value, Path) else value for key, value in vars(self.options).items()},
                  "note": "Read-only Win32 CPU/memory/handle/I/O counters every 250ms. CPU percent is one-core-relative. Collection adds overhead."}
        save_json(self.output / "environment.json", system)
        # Native Windows utilities only. No PowerShell, WMIC dependency or policy change.
        self.run_case("power-plan", "powercfg.exe", ["/getactivescheme"], 10, optional=True)
        self.run_case("dxdiag", "dxdiag.exe", ["/dontskip", "/whql:off", "/t", str(self.output / "dxdiag.txt")], 60, optional=True)
        if not (self.output / "dxdiag.txt").is_file():
            self.skips.append("dxdiag did not produce a hardware/driver report.")
        self.skips.append("dxdiag/ETW may contain machine/user paths or other processes; review before sharing.")

    def build(self):
        opts = self.options
        if opts.build or opts.test_source:
            for name, command in (("rustc", ["-Vv"]), ("cargo", ["-V"])):
                self.run_case(name + "-version", name + ".exe", command, 15, cwd=self.root / "rust")
        if opts.test_source:
            self.run_case("rust-tests", "cargo.exe", ["test", "--locked", "--offline", "--all-targets"], 600, cwd=self.root / "rust")
        else:
            self.skips.append("Full source tests not requested (--test-source).")
        if opts.build:
            env = dict(self.env, CARGO_PROFILE_RELEASE_DEBUG="1")
            result = self.run_case("build", "cargo.exe", ["build", "--locked", "--offline", "--release", "-p", "engine-sim-shell", "--bins", "--examples"], 600, cwd=self.root / "rust", env=env)
            if not result or result["exitCode"] or result["timedOut"]:
                raise ValueError("Build failed; see logs. Initialize the pinned toolchain first.")

    def functional(self):
        if not self.exe.is_file():
            raise ValueError(f"Executable not found: {self.exe}")
        save_json(self.output / "binary.json", {"path": str(self.exe), "sha256": sha256(self.exe)})
        if (self.root / "BUILD.txt").exists():
            shutil.copyfile(self.root / "BUILD.txt", self.output / "BUILD.txt")
        if (self.root / ".git").exists():
            self.run_case("git-revision", "git", ["rev-parse", "HEAD"], 10, optional=True)
            self.run_case("git-status", "git", ["status", "--porcelain"], 10, optional=True)
        self.run_case("version", self.exe, ["--version"], 10)
        self.run_case("selftest", self.exe, ["--selftest"], 30)
        text = (self.output / "selftest.stdout.txt").read_text(encoding="utf-8", errors="replace")
        if re.search(r"FAILED|n/a", text, re.I):
            self.failures.append("selftest reports unavailable/failed backend (sound failure can return exit 0)")
        for name, arguments in {
            "small": ["--width", "63", "--still", str(self.output / "invalid.ppm")],
            "overflow": ["--width", "2147483648", "--still", str(self.output / "invalid.ppm")],
            "no-frames": ["--headless", "--frames", "0"],
            "missing-script": [str(self.output / "missing.mr"), "--headless", "--frames", "1"],
            "bad-key": ["--headless", "--frames", "1", "--hold", "INVALID_KEY"],
        }.items():
            self.run_case("reject-" + name, self.exe, arguments, 15, reject=True)
        sizes = [(64, 64), (640,480), (800,600), (1024,768), (1280,800), (1600,1000)]
        if not self.options.quick:
            sizes.extend([(1920,1080),(2560,1440),(3840,2160)])
        for width, height in sizes:
            name = f"still-{width}x{height}"
            self.run_case(name, self.exe, ["--still", str(self.output / (name + ".ppm")), "--width", str(width), "--height", str(height)], 30)
            self.artifact(name + ".ppm")
        inputs = [{"name": path.relative_to(self.root).as_posix(), "sha256": sha256(path)}
                  for tree in ("assets", "es") for path in sorted((self.root / tree).rglob("*")) if path.is_file()]
        save_json(self.output / "inputs.json", inputs)
        self.scenarios()

    def scenarios(self):
        common = [str(self.script), "--search", str(self.root / "es"), "--search", str(self.root / "assets"),
                  "--headless", "--frames", "600", "--seconds", "1" if self.options.quick else "6", "--timing", "--width", "960", "--height", "540"]
        for scenario, arguments in SCENARIOS.items():
            for mode in ("sync", "async"):
                for repeat in range(1, 2 if self.options.quick else 3):
                    name = f"{scenario}-{mode}-{repeat}"
                    command = common + arguments + ["--out", str(self.output / (name + ".ppm")), "--wav", str(self.output / (name + ".wav")), "--csv", str(self.output / (name + ".csv"))]
                    if mode == "sync":
                        command.append("--no-async-audio")
                    self.run_case(name, self.exe, command)
                    for extension in ("ppm", "wav", "csv"):
                        self.artifact(name + "." + extension)
                    try:
                        audio = wav_metrics(self.output / (name + ".wav"))
                        telemetry = telemetry_metrics(self.output / (name + ".csv"))
                        self.audio.append({"case": name, "metrics": audio})
                        self.telemetry.append({"case": name, "metrics": telemetry})
                        if audio["samples"] != telemetry["audioSamples"]:
                            raise ValueError("WAV and telemetry sample counts differ")
                        if scenario == "fire-lift" and audio["peakPcm"] == 0:
                            raise ValueError("firing case produced silent audio")
                    except (OSError, ValueError, KeyError, wave.Error, EOFError) as error:
                        self.failures.append(f"{name}: audio/telemetry validation: {error}")
            for extension in ("wav", "csv", "ppm"):
                reference = next((a for a in self.artifacts if a["name"] == f"{scenario}-sync-1.{extension}"), None)
                if reference:
                    for other in self.artifacts:
                        if other["name"].startswith(scenario + "-") and other["name"].endswith("." + extension) and other["sha256"] != reference["sha256"]:
                            self.failures.append(f"output mismatch: {other['name']} versus {reference['name']}")

    def benchmarks(self):
        if self.options.quick:
            self.skips.append("Quick mode skips benchmarks and repeatability runs.")
            return
        directory = self.exe.parent / "examples"
        if not directory.is_dir():
            directory = self.exe.parent
        for bench in ("pipeline_bench", "dashboard_bench", "allocation_bench", "responsive_bench"):
            program = directory / (bench + ".exe")
            if not program.is_file():
                self.skips.append(f"{bench} unavailable; use --build or a profiling-enabled ZIP")
                continue
            save_json(self.output / (bench + ".binary.json"), {"path": str(program), "sha256": sha256(program)})
            for repeat in range(1, self.options.repeats + 1 if bench == "pipeline_bench" else 2):
                frames = min(30, self.options.benchmark_frames) if bench == "dashboard_bench" else self.options.benchmark_frames
                arguments = ["--frames", str(frames)]
                if bench == "dashboard_bench":
                    arguments += ["--samples", "18000"]
                name = f"{bench}-{repeat}"
                self.run_case(name, program, arguments, 180)
                if bench == "pipeline_bench" and (self.output / (name + ".stdout.txt")).exists():
                    rows = pipeline_stages(self.output / (name + ".stdout.txt"))
                    if len(rows) != 48:
                        self.failures.append(f"{name}: expected 48 stage rows, got {len(rows)}")
                    write_csv(self.output / (name + ".stages.csv"), rows)

    def native(self):
        if not self.options.native:
            self.skips.append("Native GDI/WinMM and physical-device checks not requested (--native).")
            return
        print("NATIVE: hold S to crank, tap A ignition, W/R throttle, D dyno. Exercise overlays/focus/DPI.\n"
              f"Diagnostic build closes after {self.options.native_seconds}s. Listen for glitches; no automatic playback-quality guarantee.", flush=True)
        env = dict(self.env, ENGINE_SIM_NATIVE_PROFILE=str(self.output / "native.frames.csv"),
                   ENGINE_SIM_PROFILE_SECONDS=str(self.options.native_seconds))
        recording = False
        try:
            if self.options.trace:
                result = self.run_case("wpr-start", "wpr.exe", ["-start", "GeneralProfile", "-filemode"], 20)
                recording = bool(result and result["exitCode"] == 0 and not result["timedOut"])
                if not recording:
                    self.failures.append("WPR did not start; inspect elevation/existing session. No recording was cancelled.")
            command = [str(self.script), "--search", str(self.root / "es"), "--search", str(self.root / "assets"), "--width", "1280", "--height", "800"]
            if self.options.native_sync:
                command.append("--no-async-audio")
            self.run_case("native", self.exe, command, self.options.native_seconds + 15, env=env, resize_stress=getattr(self.options,"resize_stress",False))
        finally:
            if recording:
                self.run_case("wpr-stop", "wpr.exe", ["-stop", str(self.output / "native.etl")], 120)
        self.native_summary()
        (self.output / "native-observations.txt").write_text(
            "NOT AUTOMATICALLY VERIFIED: audible dropouts/crackles, physical display FPS/input latency, DPI/resize correctness, device recovery.\n"
            "Record observations and elapsed seconds here. Optional WASAPI loopback/PresentMon are separate tools.\n", encoding="utf-8")

    def native_summary(self):
        path = self.output / "native.frames.csv"
        if not path.exists():
            self.failures.append("Native timing CSV missing; use a diagnostic-enabled executable.")
            return
        rows = read_csv(path)
        if not rows:
            raise ValueError("native profile has no completed frames")
        fields = ("frame_interval_ms", "input_ms", "physics_ms", "audio_collect_write_ms", "end_render_audio_ms",
                  "history_pose_ms", "draw_ms", "gdi_present_ms", "pace_ms", "total_ms")
        metrics = []
        for field in fields:
            values = [float(r[field]) for r in rows if field != "frame_interval_ms" or int(r["frame"]) != 0]
            if not values and field == "frame_interval_ms":
                self.skips.append("Only one native frame; no start-to-start interval distribution.")
                continue
            metrics.append({"stage": field, **distribution(values)})
        write_csv(self.output / "native.stage-summary.csv", metrics)
        ranked = sorted((r for r in metrics if r["stage"] not in ("total_ms", "pace_ms", "frame_interval_ms")), key=lambda r: r["p95Ms"], reverse=True)
        (self.output / "native.bottlenecks.txt").write_text(
            "Native stages ranked by p95 (ms); observer overhead applies; not physical scanout FPS.\n" +
            "\n".join(f"{r['stage']:24} median {r['medianMs']:.3f} / p95 {r['p95Ms']:.3f} / max {r['maxMs']:.3f}" for r in ranked) + "\n", encoding="utf-8")
        read = sum(int(r["audio_read"]) for r in rows)
        accepted = sum(int(r["audio_accepted"]) for r in rows)
        save_json(self.output / "native.counters.json", {"completedFrames": len(rows), "audioRead": read, "audioAccepted": accepted,
            "unacceptedSamples": read - accepted, "queueMinSamples": min(int(r["device_queue_samples"]) for r in rows),
            "queueMaxSamples": max(int(r["device_queue_samples"]) for r in rows),
            "note": "Queue depth/acceptance are not hardware underrun counters. Initial zero frame interval excluded from distribution."})
        if read != accepted:
            self.failures.append("Native session did not accept all audio samples; inspect backend logs")

    def events(self):
        # XML retained verbatim, not executed; errors/no matches remain explicit.
        milliseconds = int((dt.datetime.now(dt.timezone.utc) - self.started).total_seconds() * 1000)
        query = f"*[System[(EventID=1000 or EventID=1001 or EventID=1002) and TimeCreated[timediff(@SystemTime) <= {milliseconds}]]]"
        self.run_case("windows-application-events", "wevtutil.exe", ["qe", "Application", "/q:" + query, "/c:100", "/rd:true", "/f:xml"], 20, optional=True)
        self.skips.append("Event query includes up to 100 recent application crash/hang events (possibly other applications); absence is not proof of stability.")

    def compare(self):
        baseline = self.options.baseline
        if not baseline:
            self.skips.append("No external output baseline supplied (--baseline); only mode/repeat equivalence checked.")
            return
        normalize = lambda rows: {r["name"]: r["sha256"].upper() for r in rows}
        if normalize(load_json(baseline / "inputs.json")) != normalize(load_json(self.output / "inputs.json")):
            self.failures.append("Baseline input files differ; comparison is not controlled")
        before = normalize(load_json(baseline / "artifacts.json"))
        after = normalize(self.artifacts)
        for name in sorted(before.keys() | after.keys()):
            if before.get(name) != after.get(name):
                self.failures.append("baseline mismatch or missing artifact: " + name)
        deltas = []
        for path in sorted(self.output.glob("*.stages.csv")):
            prior = baseline / path.name
            if not prior.exists():
                self.skips.append("Baseline stage file unavailable: " + path.name)
                continue
            key = lambda r: (r["scenario"], r["async"], r["stage"])
            old = {key(r): r for r in read_csv(prior)}
            for row in read_csv(path):
                b = old.get(key(row))
                if not b or row["frames"] != b["frames"]:
                    self.failures.append("Missing/incompatible baseline stage: " + str(key(row)))
                    continue
                deltas.append({"run": path.stem, "scenario": row["scenario"], "async": row["async"], "stage": row["stage"],
                    "beforeMedianMs": float(b["medianMs"]), "afterMedianMs": float(row["medianMs"]),
                    "medianDeltaMs": float(row["medianMs"]) - float(b["medianMs"]),
                    "beforeP95Ms": float(b["p95Ms"]), "afterP95Ms": float(row["p95Ms"])})
        write_csv(self.output / "performance-comparison.csv", deltas)

    def execute(self):
        self.output.mkdir(parents=True, exist_ok=False)
        try:
            self.inventory()
            self.build()
            self.functional()
            self.benchmarks()
            self.native()
            self.events()
            self.compare()
        except KeyboardInterrupt:
            self.failures.append("Interrupted by operator; incomplete run")
        except Exception as error:
            self.failures.append(f"Harness error ({type(error).__name__}): {error}")
        finally:
            for name, data in (("process-results", self.results), ("artifacts", self.artifacts), ("audio-metrics", self.audio), ("telemetry-metrics", self.telemetry)):
                save_json(self.output / (name + ".json"), data)
            save_json(self.output / "summary.json", {"startedUtc": self.started.isoformat(), "finishedUtc": dt.datetime.now(dt.timezone.utc).isoformat(),
                "automatedPassed": not self.failures, "failures": self.failures, "skippedOrUnverified": self.skips,
                "note": "Automated checks only; review native/ETW and physical playback/display observations separately."})
        if self.options.zip:
            with zipfile.ZipFile(str(self.output) + ".zip", "x", zipfile.ZIP_DEFLATED) as archive:
                for path in sorted(self.output.rglob("*")):
                    if path.is_file():
                        archive.write(path, Path(self.output.name) / path.relative_to(self.output))
        print("Results:", self.output)
        for failure in self.failures:
            print("FAIL:", failure)
        print("FAILED" if self.failures else "Automated checks passed; inspect summary.json for unverified coverage.")
        return int(bool(self.failures))


def bounded_int(low, high):
    def parse(text):
        number = int(text)
        if not low <= number <= high:
            raise argparse.ArgumentTypeError(f"must be {low}..{high}")
        return number
    return parse


def parse_args(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--script", default="assets/main.mr", help="Engine script relative to --root or absolute path")
    for name in ("root", "exe", "output", "baseline"):
        parser.add_argument("--" + name, type=Path)
    for name in ("build", "test-source", "quick", "native", "native-sync", "trace", "zip", "resize-stress"):
        parser.add_argument("--" + name, action="store_true")
    parser.add_argument("--native-seconds", type=bounded_int(10, 120), default=45)
    parser.add_argument("--repeats", type=bounded_int(1, 5), default=3)
    parser.add_argument("--benchmark-frames", type=bounded_int(10, 180), default=60)
    opts = parser.parse_args(argv)
    if opts.resize_stress and (not opts.native or opts.native_seconds < 45):
        parser.error("--resize-stress requires --native and --native-seconds >= 45")
    if (opts.trace or opts.native_sync) and not opts.native:
        parser.error("--trace/--native-sync require --native")
    if opts.root is None:
        here = Path(__file__).resolve().parent
        opts.root = here if (here / "assets/main.mr").is_file() else (here.parents[2] if len(here.parents) > 2 else here)
    opts.root = opts.root.resolve()
    if not (opts.root / "assets/main.mr").is_file() or not (opts.root / "es").is_dir():
        parser.error("--root must contain assets/main.mr and es/")
    resolved_script = Path(opts.script) if Path(opts.script).is_absolute() else (opts.root / opts.script)
    if not resolved_script.is_file():
        parser.error(f"Missing script: {resolved_script}")
    if opts.output is None:
        opts.output = opts.root / "build/windows-test" / (time.strftime("%Y%m%d-%H%M%S") + "-" + uuid.uuid4().hex[:6])
    opts.output = opts.output.resolve()
    if opts.output.exists() or Path(str(opts.output) + ".zip").exists():
        parser.error("Output must be a NEW directory (and ZIP); refusing to overwrite evidence")
    if opts.baseline:
        opts.baseline = opts.baseline.resolve()
        if not (opts.baseline / "artifacts.json").is_file():
            parser.error("Baseline must be an existing result directory")
    return opts


def main(argv=None):
    if os.name != "nt":
        print("Run this harness on Windows with Python 3.9+; no PowerShell required.", file=sys.stderr)
        return 2
    return Harness(parse_args(argv)).execute()


if __name__ == "__main__":
    sys.exit(main())
