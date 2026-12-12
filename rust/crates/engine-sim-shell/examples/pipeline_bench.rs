//! Bounded, instrumented native CPU pipeline audit. Not Windows application FPS.
//! Runs actual controls/physics/audio/history/geometry/rendering, no sleep or I/O
//! per frame. BGRA copy uses the real conversion routine, but remains a CPU presentation proxy, NOT BitBlt/GDI/WinMM.
#[path = "support/allocation_meter.rs"]
mod allocation_meter;
#[global_allocator]
static ALLOCATOR: allocation_meter::Meter = allocation_meter::Meter;
use engine_sim_app::input::Key;
use engine_sim_cli::{AudioSink, Options};
use engine_sim_shell::{
    dashboard::Colours, Controls, Dashboard, Driven, Framebuffer, History, Readout,
};
use std::time::Instant;
#[derive(Default)]
struct Sink {
    count: usize,
    checksum: i64,
}
impl AudioSink for Sink {
    fn write(&mut self, samples: &[i16]) -> usize {
        self.count += samples.len();
        self.checksum = samples
            .iter()
            .fold(self.checksum, |sum, x| sum.wrapping_add(*x as i64));
        samples.len()
    }
    fn latency_samples(&self) -> usize {
        0
    }
    fn close(&mut self) {}
}
fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let frames = match args.as_slice() {
        [] => 60,
        [flag, n] if flag == "--frames" => n.parse::<usize>().map_err(|_| "invalid frames")?,
        _ => return Err("usage: pipeline_bench [--frames 10..180]".into()),
    };
    if !(10..=180).contains(&frames) {
        return Err("frames must be 10..180".into());
    }
    // Release ZIPs run away from the build machine's manifest directory.
    let root = std::env::var_os("ENGINE_SIM_BENCH_ROOT")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.."))
        .canonicalize()
        .map_err(|e| e.to_string())?;
    println!("Instrumented CPU pipeline; EJ25; 1280x800; {frames} measured + 8 warmup frames/case; 60 Hz requested. No pacing, WinMM or GDI. Allocator counters include worker threads; timings include instrumentation.");
    for asynchronous in [false, true] {
        for scenario in ["idle", "cranking", "ignition"] {
            let setup = Instant::now();
            let options = Options {
                search: vec![
                    root.join("es").to_string_lossy().into(),
                    root.join("assets").to_string_lossy().into(),
                ],
                async_audio: asynchronous,
                ..Default::default()
            };
            let prepared = engine_sim_shell::engine_loader::prepare(
                root.join("assets/main.mr").to_str().ok_or("invalid root")?,
                &options,
            )?;
            let mut sim = prepared.simulator;
            let mut dashboard =
                Dashboard::new(1280, 800, Colours::default_palette()).with_engine(&sim);
            let mut frame = Framebuffer::new(1280, 800);
            let mut bgra = vec![0u8; 1280 * 800 * 4];
            let mut history = History::for_dashboard(60.);
            let mut controls = Controls::default();
            let mut sink = Sink::default();
            let mut engine_time = 0.;
            let mut total_steps = 0usize;
            let mut rpm_range = (f64::INFINITY, f64::NEG_INFINITY);
            let mut metrics: [Vec<f64>; 8] = std::array::from_fn(|_| Vec::with_capacity(frames));
            let setup_ms = setup.elapsed().as_secs_f64() * 1000.;
            let mut memory_start = allocation_meter::snapshot();
            let mut rendered_allocs = (0usize, 0usize);
            for index in 0..frames + 8 {
                if index == 8 {
                    allocation_meter::reset_peak();
                    memory_start = allocation_meter::snapshot();
                }
                let total = Instant::now();
                let mut stage = [0.; 8];
                let t = Instant::now();
                let mut keys = Vec::with_capacity(3);
                if scenario != "idle" && (scenario == "cranking" || index < 30) {
                    keys.push(Key::S);
                }
                if scenario == "ignition" {
                    keys.push(Key::W);
                    if index == 0 {
                        keys.push(Key::A);
                    }
                }
                engine_sim_shell::controls::apply(&mut controls, &keys, &mut sim, 1. / 60.);
                stage[0] = t.elapsed().as_secs_f64() * 1000.;
                let t = Instant::now();
                if !sim.start_frame(1. / 60.) {
                    return Err("rejected frame".into());
                }
                let steps = sim.simulation_steps();
                if steps > 5000 || total_steps + steps > 1_000_000 {
                    return Err("pipeline step budget exceeded".into());
                }
                while sim.simulate_step() {}
                total_steps += steps;
                stage[1] = t.elapsed().as_secs_f64() * 1000.;
                let t = Instant::now();
                sim.collect_audio_block();
                engine_sim_shell::audio_output::drain_audio(&mut sim, Some(&mut sink));
                sim.end_frame();
                if sim.audio_input_failed() {
                    return Err("unsupported audio input clock".into());
                }
                sim.render_audio_block();
                if !asynchronous {
                    engine_sim_shell::audio_output::drain_audio(&mut sim, Some(&mut sink));
                }
                stage[2] = t.elapsed().as_secs_f64() * 1000.;
                engine_time += steps as f64 * sim.get_timestep();
                let t = Instant::now();
                let reading =
                    Readout::from_simulator(&sim, engine_time).driven(Driven::from(&controls));
                if reading.rpm.is_finite() {
                    rpm_range.0 = rpm_range.0.min(reading.rpm);
                    rpm_range.1 = rpm_range.1.max(reading.rpm);
                }
                history.push(&reading);
                stage[3] = t.elapsed().as_secs_f64() * 1000.;
                let t = Instant::now();
                dashboard.schematic.update_pose(&sim);
                dashboard.telemetry.advance_cover(reading.dyno, 1. / 60.);
                stage[4] = t.elapsed().as_secs_f64() * 1000.;
                let t = Instant::now();
                let a = allocation_meter::snapshot();
                dashboard.draw(&mut frame, &reading, &history);
                let b = allocation_meter::snapshot();
                if index >= 8 {
                    rendered_allocs.0 += b.calls - a.calls;
                    rendered_allocs.1 += b.bytes - a.bytes;
                }
                stage[5] = t.elapsed().as_secs_f64() * 1000.;
                let t = Instant::now();
                assert!(frame.copy_bgra_to(&mut bgra));
                std::hint::black_box(&bgra);
                stage[6] = t.elapsed().as_secs_f64() * 1000.;
                stage[7] = total.elapsed().as_secs_f64() * 1000.;
                if index >= 8 {
                    for (values, value) in metrics.iter_mut().zip(stage) {
                        values.push(value);
                    }
                }
            }
            // Include collection/draining of the last async block in completion,
            // but keep this explicit tail separate from per-frame timing.
            let tail = Instant::now();
            sim.collect_audio_block();
            engine_sim_shell::audio_output::drain_audio(&mut sim, Some(&mut sink));
            let tail_ms = tail.elapsed().as_secs_f64() * 1000.;
            let memory_end = allocation_meter::snapshot();
            println!("\n{scenario} async={asynchronous}: setup {setup_ms:.2} ms; engine {engine_time:.3} s / {total_steps} steps; {} audio samples, checksum {}; completion tail {tail_ms:.3} ms",sink.count,sink.checksum);
            println!("  measured RPM {:.1}..{:.1}, final {:.1}; ignition case is a bounded startup transient, not a validated sustained power run",rpm_range.0,rpm_range.1,sim.engine.get_rpm(&sim.solver.bodies));
            for (name, mut values) in [
                "controls",
                "physics",
                "audio+collect+end",
                "readout+history",
                "pose",
                "draw",
                "BGRA proxy",
                "TOTAL",
            ]
            .into_iter()
            .zip(metrics)
            {
                let misses = values.iter().filter(|v| **v > 1000. / 60.).count();
                values.sort_by(f64::total_cmp);
                println!("  {name:18} median {:8.3} / p95 {:8.3} / max {:8.3} ms; >16.67ms {misses}/{frames}",values[frames/2],values[((frames-1)*95).div_ceil(100)],values[frames-1]);
            }
            println!("  allocations/frame {:.1}; requested {:.1} KiB/frame; live delta {} KiB; peak excess {} KiB; draw-window allocations/frame {:.1}, {:.1} KiB (async worker activity may overlap)",(memory_end.calls-memory_start.calls) as f64/frames as f64,(memory_end.bytes-memory_start.bytes) as f64/frames as f64/1024.,(memory_end.live as i64-memory_start.live as i64)/1024,memory_end.peak.saturating_sub(memory_start.live)/1024,rendered_allocs.0 as f64/frames as f64,rendered_allocs.1 as f64/frames as f64/1024.);
        }
    }
    Ok(())
}
