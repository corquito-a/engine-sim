//! Bounded synthetic responsive render/resize benchmark; no GDI/WinMM/FPS claim.
use engine_sim_cli::Options;
use engine_sim_shell::{
    dashboard::Colours, telemetry::Channel, Dashboard, Framebuffer, History, Readout,
};
use std::time::Instant;
fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let frames = match args.as_slice() {
        [] => 10,
        [flag, count] if flag == "--frames" => {
            count.parse::<usize>().map_err(|_| "invalid frames")?
        }
        _ => return Err("usage: responsive_bench [--frames 10..180]".into()),
    };
    if !(10..=180).contains(&frames) {
        return Err("frames must be 10..180".into());
    }
    let root = std::env::var_os("ENGINE_SIM_BENCH_ROOT")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.."));
    let options = Options {
        search: vec![
            root.join("es").to_string_lossy().into(),
            root.join("assets").to_string_lossy().into(),
        ],
        ..Default::default()
    };
    let prepared = engine_sim_shell::engine_loader::prepare(
        root.join("assets/main.mr").to_str().ok_or("invalid root")?,
        &options,
    )?;
    let mut dashboard =
        Dashboard::new(1280, 800, Colours::default_palette()).with_engine(&prepared.simulator);
    let pose = dashboard.schematic.cylinders.clone();
    let mut history = History::for_dashboard(60.);
    let mut readout = Readout {
        rpm: 4200.,
        redline: 8000.,
        torque: 130.,
        power: 57.2,
        throttle: 0.5,
        gear: 2,
        ..Default::default()
    };
    for i in 0..1800 {
        readout.engine_time = i as f64 / 60.;
        history.push(&readout);
    }
    println!("Animated synthetic history (initial 1800 samples), changing RPM/torque/power and synthetic piston/rod endpoints every frame; real loaded geometry; {frames} measured + 3 warmup frames; no physics/device/pacing. Reuses one dashboard across resize transitions.");
    println!("width,height,state,median_ms,p95_ms,p99_ms,max_ms,over_16_67ms,frames");
    for (width, height) in [
        (640, 480),
        (800, 600),
        (1024, 768),
        (1280, 800),
        (1920, 1080),
        (2560, 1440),
        (3840, 2160),
        (640, 480),
        (1280, 800),
    ] {
        dashboard.resize(width, height);
        let mut frame = Framebuffer::new(width, height);
        for state in ["normal", "settings", "overlays"] {
            dashboard.telemetry.main = if state == "overlays" {
                Channel::Rpm
            } else {
                Channel::Dyno
            };
            dashboard.telemetry.settings = (state == "settings").then_some(Channel::Torque);
            dashboard.telemetry.overlays = if state == "overlays" {
                vec![Channel::Torque, Channel::Power]
            } else {
                vec![]
            };
            let mut timings = Vec::with_capacity(frames);
            for index in 0..frames + 3 {
                readout.engine_time += 1. / 60.;
                readout.rpm = 4200. + 1200. * (readout.engine_time * 2.).sin();
                readout.torque = 130. + 30. * readout.engine_time.sin();
                readout.power = readout.torque * readout.rpm / 9549.;
                history.push(&readout);
                // Synthetic moving piston/rod endpoints; no solver time is measured.
                for (index, (c, initial)) in dashboard
                    .schematic
                    .cylinders
                    .iter_mut()
                    .zip(&pose)
                    .enumerate()
                {
                    let dy = 0.01 * (readout.engine_time * 20. + index as f64).sin();
                    c.piston = initial.piston.map(|(x, y)| (x, y + dy));
                    c.wrist = initial.wrist.map(|(x, y)| (x, y + dy));
                    c.rod_end = initial.rod_end.map(|(x, y)| (x, y - dy));
                }
                let start = Instant::now();
                dashboard.draw(&mut frame, &readout, &history);
                let ms = start.elapsed().as_secs_f64() * 1000.;
                std::hint::black_box(frame.pixels());
                if index >= 3 {
                    timings.push(ms);
                }
            }
            timings.sort_by(f64::total_cmp);
            let misses = timings.iter().filter(|v| **v > 1000. / 60.).count();
            println!(
                "{width},{height},{state},{:.4},{:.4},{:.4},{:.4},{misses},{frames}",
                timings[frames / 2],
                timings[((frames - 1) * 95).div_ceil(100)],
                timings[((frames - 1) * 99).div_ceil(100)],
                timings[frames - 1]
            );
        }
    }
    Ok(())
}
