//! Bounded render-only benchmark. Histories are explicitly synthetic fixtures;
//! loaded geometry is real, but this measures neither physics nor Windows GDI/audio.
use engine_sim_cli::Options;
use engine_sim_shell::dashboard::Colours;
use engine_sim_shell::telemetry::Channel;
use engine_sim_shell::{Dashboard, Framebuffer, History, Readout};
use std::time::Instant;
fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let frames = match args.as_slice() {
        [] => 60,
        [flag, n] if flag == "--frames" => n.parse::<usize>().map_err(|_| "invalid frame count")?,
        _ => return Err("usage: dashboard_bench [--frames 1..120]".into()),
    };
    if !(1..=120).contains(&frames) {
        return Err("frame count must be 1..120".into());
    }
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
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
    let mut history = History::for_dashboard(60.);
    let mut last = Readout::default();
    for i in 0..1800 {
        let t = i as f64 / 60.;
        last = Readout {
            engine_time: t,
            rpm: 4200. + 1500. * (t * 0.3).sin(),
            redline: 8000.,
            torque: 186. + 40. * t.sin(),
            power: 83. + 20. * t.sin(),
            throttle: 0.32,
            exhaust_flow: 0.4 + 0.05 * t.cos(),
            dyno: i < 1000,
            ..Default::default()
        };
        history.push(&last);
    }
    println!("Render-only / synthetic 1800-sample history / {frames} measured frames per case; no physics, GDI or audio");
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
