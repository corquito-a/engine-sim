//! Bounded render-only benchmark. Histories are explicitly synthetic fixtures;
//! loaded geometry is real, but this measures neither physics nor Windows GDI/audio.
use engine_sim_cli::Options;
use engine_sim_shell::dashboard::Colours;
use engine_sim_shell::telemetry::Channel;
use engine_sim_shell::{Dashboard, Framebuffer, History, Readout};
use std::time::Instant;
fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let (mut frames, mut samples) = (60, 1800);
    if args.len() % 2 != 0 {
        return Err("usage: dashboard_bench [--frames 1..120] [--samples 2..18000]".into());
    }
    for pair in args.chunks_exact(2) {
        let n = pair[1]
            .parse::<usize>()
            .map_err(|_| "invalid benchmark count")?;
        match pair[0].as_str() {
            "--frames" => frames = n,
            "--samples" => samples = n,
            _ => return Err("unknown benchmark option".into()),
        }
    }
    if !(1..=120).contains(&frames) || !(2..=18000).contains(&samples) {
        return Err("frames must be 1..120 and samples 2..18000".into());
    }
    // Release ZIPs run away from the build machine's manifest directory.
    let root = std::env::var_os("ENGINE_SIM_BENCH_ROOT")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.."))
        .canonicalize()
        .map_err(|e| e.to_string())?;
    let options = Options {
        search: vec![
            root.join("es").to_string_lossy().into(),
            root.join("assets").to_string_lossy().into(),
        ],
        async_audio: false,
        ..Options::default()
    };
    let prepared = engine_sim_shell::engine_loader::prepare(
        root.join("assets/main.mr")
            .to_str()
            .ok_or("invalid repository path")?,
        &options,
    )?;
    let mut history = History::for_dashboard(samples as f64 / 30.);
    let mut last = Readout::default();
    for i in 0..samples {
        let t = i as f64 / (samples as f64 / 30.);
        last = Readout {
            engine_time: t,
            rpm: 4200. + 1500. * (t * 0.3).sin(),
            redline: 8000.,
            torque: 186. + 40. * t.sin(),
            power: 83. + 20. * t.sin(),
            throttle: 0.32,
            exhaust_flow: 0.4 + 0.05 * t.cos(),
            dyno: true,
            ..Default::default()
        };
        history.push(&last);
    }
    println!("Render-only / synthetic {samples}-sample history / {frames} measured frames per case; no physics, GDI or audio");
    for (w, h) in [(960, 540), (1280, 800), (1600, 1000)] {
        for scenario in ["normal", "collapsed", "overlays", "settings"] {
            let mut d = Dashboard::new(w, h, Colours::default_palette())
                .with_engine(&prepared.simulator)
                .with_engine_name("assets/main.mr");
            match scenario {
                "collapsed" => d.telemetry.collapsed = true,
                "overlays" => {
                    d.telemetry.swap(4);
                    d.telemetry.overlay(Channel::Torque);
                    d.telemetry.overlay(Channel::Power);
                }
                "settings" => d.telemetry.settings = Some(Channel::Flow),
                _ => {}
            }
            let mut frame = Framebuffer::new(w, h);
            for _ in 0..4 {
                d.draw(&mut frame, &last, &history);
            }
            let mut timings = Vec::with_capacity(frames);
            for _ in 0..frames {
                let start = Instant::now();
                d.draw(&mut frame, &last, &history);
                timings.push(start.elapsed().as_secs_f64() * 1000.);
                std::hint::black_box(frame.pixels());
            }
            timings.sort_by(f64::total_cmp);
            println!(
                "{w}x{h} {scenario:10} median {:7.3} ms / p95 {:7.3} ms / max {:7.3} ms",
                timings[frames / 2],
                timings[((frames - 1) * 95).div_ceil(100)],
                timings[frames - 1]
            );
        }
    }
    Ok(())
}
