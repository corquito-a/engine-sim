//! Live browser transport for the native Rust simulator/renderer. No recordings.
//! Driven by rust/tools/live-debug-preview/server.py; stdout emits JSON + RGBA + PCM.
#![forbid(unsafe_code)]
use engine_sim_app::input::Key;
use engine_sim_cli::{Collector, Options};
use engine_sim_shell::dashboard::Colours;
use engine_sim_shell::telemetry::Pointer;
use engine_sim_shell::{Dashboard, Driven, Framebuffer, History, Readout};
use std::io::{self, BufRead, Write};

fn main() -> Result<(), String> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let mut args = std::env::args().skip(1);
    let mut script_arg = std::env::var("ENGINE_SIM_SCRIPT").ok();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--script" => {
                script_arg = Some(
                    args.next()
                        .ok_or("usage: live_debug_bridge [--script <path>]")?,
                );
            }
            other if !other.starts_with('-') && script_arg.is_none() => {
                script_arg = Some(other.to_string());
            }
            _ => return Err("usage: live_debug_bridge [--script <path>]".into()),
        }
    }
    let script_path = match script_arg {
        Some(path) => {
            let p = std::path::PathBuf::from(&path);
            if p.is_absolute() || p.exists() {
                p
            } else {
                root.join(p)
            }
        }
        None => root.join("assets/main.mr"),
    };
    let script = script_path.to_string_lossy().into_owned();
    let mut options = Options {
        script: script.clone(),
        async_audio: false,
        search: vec![
            root.join("es").to_string_lossy().into(),
            root.join("assets").to_string_lossy().into(),
        ],
        ..Default::default()
    };
    let prepared = engine_sim_shell::engine_loader::prepare(&script, &options)?;
    let mut sim = prepared.simulator;
    options = prepared.options;
    sim.configure_rolling_road(engine_sim_core::rolling_road::RollingRoadConfig::default())?;
    let (width, height) = (1280, 800);
    let mut dashboard = Dashboard::new(width, height, Colours::default_palette())
        .with_engine(&sim)
        .with_engine_name(&script);
    let mut frame = Framebuffer::new(width, height);
    let mut history = History::for_dashboard(60.0);
    let mut controls = engine_sim_shell::Controls::default();
    let mut time = 0.0;
    let mut generation = 0_u64;
    let mut last_presented: Option<std::time::Instant> = None;
    let mut fps_ema: Option<f64> = None;
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut output = stdout.lock();
    for line in stdin.lock().lines() {
        let line = line.map_err(|e| e.to_string())?;
        if line.len() > 512 {
            return Err("command too long".into());
        }
        let parts: Vec<_> = line.split_whitespace().collect();
        if parts.len() != 8 {
            return Err("expected frames,x,y,down,pressed,wheel,keymask,throttle".into());
        }
        let parse = |i: usize| {
            parts[i]
                .parse::<i32>()
                .map_err(|_| "invalid integer".to_string())
        };
        let frames = parse(0)?.clamp(1, 6);
        let mask = parse(6)?;
        let mut pointer = Pointer {
            x: parse(1)?.clamp(-1, 1280),
            y: parse(2)?.clamp(-1, 800),
            down: parse(3)? != 0,
            pressed: parse(4)? != 0,
            wheel: parse(5)?.clamp(-8, 8),
        };
        let throttle = parts[7].parse::<f64>().map_err(|_| "invalid throttle")?;
        if !throttle.is_finite() {
            return Err("nonfinite throttle".into());
        }
        let mut collector = Collector::default();
        for _ in 0..frames {
            let mut keys = Vec::new();
            for (i, key) in [
                Key::A,
                Key::S,
                Key::R,
                Key::W,
                Key::D,
                Key::H,
                Key::Up,
                Key::Down,
                Key::Shift,
                Key::T,
                Key::Y,
                Key::Space,
                Key::Q,
                Key::E,
            ]
            .into_iter()
            .enumerate()
            {
                if mask & (1 << i) != 0 {
                    keys.push(key);
                }
            }
            for key in dashboard.input(pointer) {
                if !keys.contains(&key) {
                    keys.push(key);
                }
            }
            pointer.pressed = false;
            pointer.wheel = 0;
            if let Some(experiments) = dashboard.telemetry.take_experiment_request() {
                let candidate = engine_sim_shell::engine_loader::prepare_experiment(
                    &script,
                    &options,
                    experiments.corrected_delay,
                )?;
                sim = candidate.simulator;
                options = candidate.options;
                sim.configure_rolling_road(
                    engine_sim_core::rolling_road::RollingRoadConfig::default(),
                )?;
                controls = engine_sim_shell::Controls::default();
                history = History::for_dashboard(60.0);
                time = 0.0;
                generation += 1;
                last_presented = None;
                fps_ema = None;
                dashboard.telemetry.applied_experiments = experiments;
                dashboard = dashboard.with_engine(&sim).with_engine_name(&script);
                keys.clear();
                collector.samples.clear();
            }
            if let Some(action) = dashboard.telemetry.take_dyno_action() {
                history.apply_dyno_action(action);
            }
            // File pickers require a desktop; never accidentally open one here.
            dashboard.telemetry.take_load_request();
            dashboard.telemetry.take_recent_request();
            if throttle >= 0.0 {
                controls.target_control = throttle.clamp(0.0, 1.0);
            }
            engine_sim_shell::controls::apply(&mut controls, &keys, &mut sim, 1.0 / 60.0);
            if !sim.start_frame(1.0 / 60.0) {
                return Err("frame rejected".into());
            }
            let steps = sim.simulation_steps();
            if steps > 5000 {
                return Err("frame step budget exceeded".into());
            }
            while sim.simulate_step() {}
            sim.collect_audio_block();
            engine_sim_shell::audio_output::drain_audio(&mut sim, Some(&mut collector));
            sim.end_frame();
            sim.render_audio_block();
            engine_sim_shell::audio_output::drain_audio(&mut sim, Some(&mut collector));
            if sim.audio_input_failed() {
                return Err("audio resampling limit".into());
            }
            time += steps as f64 * sim.get_timestep();
            let fps = fps_ema.unwrap_or(f64::NAN);
            let r = Readout::from_simulator(&sim, time)
                .driven(Driven::from(&controls))
                .with_fps(fps);
            history.push(&r);
            history.update_cam_pressures(&sim);
            dashboard
                .telemetry
                .advance_cover(controls.dyno_enabled, 1.0 / 60.0);
        }
        let now = std::time::Instant::now();
        if let Some(prev) = last_presented.replace(now) {
            let dt = now.duration_since(prev).as_secs_f64();
            if dt.is_finite() && dt > 0.0 {
                let inst = 1.0 / dt;
                fps_ema = Some(match fps_ema {
                    Some(prev_ema) => prev_ema * 0.9 + inst * 0.1,
                    None => inst,
                });
            }
        }
        dashboard.schematic.update_pose(&sim);
        let r = Readout::from_simulator(&sim, time)
            .driven(Driven::from(&controls))
            .with_fps(fps_ema.unwrap_or(f64::NAN));
        dashboard.draw(&mut frame, &r, &history);
        let applied = dashboard.telemetry.applied_experiments;
        writeln!(
            output,
            "{{\"width\":{width},\"height\":{height},\"image_bytes\":{},\"samples\":{},\"time\":{time},\"rpm\":{},\"ignition\":{},\"starter\":{},\"throttle\":{},\"B\":{},\"generation\":{generation}}}",
            frame.pixels().len(),
            collector.samples.len(),
            r.rpm,
            r.ignition,
            controls.starter_enabled,
            controls.control,
            applied.corrected_delay,
        )
        .map_err(|e| e.to_string())?;
        output
            .write_all(frame.pixels())
            .map_err(|e| e.to_string())?;
        for sample in collector.samples {
            output
                .write_all(&sample.to_le_bytes())
                .map_err(|e| e.to_string())?;
        }
        output.flush().map_err(|e| e.to_string())?;
        dashboard.note_frame_presented();
    }
    Ok(())
}
