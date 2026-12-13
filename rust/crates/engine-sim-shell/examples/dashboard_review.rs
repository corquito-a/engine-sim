//! Bounded native-render review, using measured cranking data (not a power run).
//! No window/audio device is opened. Outputs PPMs for offline visual inspection.
use engine_sim_cli::Options;
use engine_sim_shell::dashboard::{Colours, Driven};
use engine_sim_shell::telemetry::Channel;
use engine_sim_shell::{Dashboard, Framebuffer, History, Readout};
use std::path::PathBuf;

fn main() -> Result<(), String> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
        .canonicalize()
        .map_err(|e| e.to_string())?;
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.len() > 2 {
        return Err("usage: dashboard_review [engine.mr] [output-directory]".into());
    }
    let script = args
        .first()
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("assets/main.mr"));
    let output = args
        .get(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("build/dashboard-native/review"));
    let options = Options {
        search: vec![
            root.join("es").to_string_lossy().into(),
            root.join("assets").to_string_lossy().into(),
        ],
        async_audio: false,
        ..Default::default()
    };
    let prepared = engine_sim_shell::engine_loader::prepare(
        script.to_str().ok_or("invalid engine path")?,
        &options,
    )?;
    let mut sim = prepared.simulator;
    // Explicitly crank with ignition OFF: the gallery is not an engine tune,
    // combustion/power validation, or a claimed real-world dyno measurement.
    sim.set_starter_enabled(true);
    let mut time = 0.;
    let mut total_steps = 0usize;
    let mut history = History::for_dashboard(60.);
    let mut last = Readout::default();
    let mut prev_frame: Option<std::time::Instant> = None;
    let mut fps_ema: Option<f64> = None;
    for frame in 0..60 {
        let now = std::time::Instant::now();
        if let Some(prev) = prev_frame.replace(now) {
            let dt = now.duration_since(prev).as_secs_f64();
            if dt.is_finite() && dt > 0.0 {
                let inst = 1.0 / dt;
                fps_ema = Some(match fps_ema {
                    Some(prev_ema) => prev_ema * 0.9 + inst * 0.1,
                    None => inst,
                });
            }
        }
        let engaged = frame >= 30;
        sim.set_dyno_enabled(engaged);
        sim.set_dyno_hold(true);
        if !sim.start_frame(1. / 60.) {
            return Err("simulation rejected review frame".into());
        }
        let mut steps = 0;
        while sim.simulate_step() {
            steps += 1;
            total_steps += 1;
            if total_steps > 100_000 {
                return Err("review step budget exceeded".into());
            }
        }
        sim.end_frame();
        time += steps as f64 * sim.get_timestep();
        // Keep offline synthesis buffers drained; no sound device is used.
        sim.render_audio_block();
        let mut buffer = [0i16; 4096];
        while sim.read_audio_output(&mut buffer) > 0 {}
        last = Readout::from_simulator(&sim, time)
            .driven(Driven {
                starter: true,
                dyno: engaged,
                dyno_hold: true,
                dyno_rpm: 0.,
            })
            .with_fps(fps_ema.unwrap_or(f64::NAN));
        history.push(&last);
        history.update_cam_pressures(&sim);
    }
    std::fs::create_dir_all(&output).map_err(|e| e.to_string())?;
    for (name, w, h) in [
        ("normal", 1280, 800),
        ("wide", 1280, 720),
        ("large", 1600, 1000),
        ("collapsed", 1280, 800),
        ("overlays", 1280, 800),
        ("dyno-settings", 1280, 800),
        ("scrolled", 1280, 800),
    ] {
        let mut d = Dashboard::new(w, h, Colours::default_palette())
            .with_engine(&sim)
            .with_engine_name(&script.to_string_lossy());
        d.schematic.update_pose(&sim);
        d.telemetry.advance_cover(true, 1.);
        match name {
            "collapsed" => d.telemetry.collapsed = true,
            "overlays" => {
                d.telemetry.swap(4);
                d.telemetry.overlay(Channel::Torque);
                d.telemetry.overlay(Channel::Power);
            }
            "dyno-settings" => d.telemetry.settings = Some(Channel::Dyno),
            "scrolled" => d.telemetry.scroll = d.telemetry.max_scroll(),
            _ => {}
        }
        let mut image = Framebuffer::new(w, h);
        d.draw(&mut image, &last, &history);
        std::fs::write(output.join(format!("{name}.ppm")), image.to_ppm())
            .map_err(|e| e.to_string())?;
        println!("{name}: {w}x{h}");
    }
    println!("Measured ignition-off cranking: {total_steps} steps / {time:.3} engine seconds; {} dyno points. Not a combustion/power test.",history.dyno_points().count());
    Ok(())
}
