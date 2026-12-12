//! Bounded render allocation/retention stress; explicitly synthetic history.
//! Instrumentation is example-only. No Windows/audio/physics performance claim.
#[path = "support/allocation_meter.rs"]
mod allocation_meter;
#[global_allocator]
static ALLOCATOR: allocation_meter::Meter = allocation_meter::Meter;
use engine_sim_cli::Options;
use engine_sim_shell::{
    dashboard::Colours, telemetry::Channel, Dashboard, Framebuffer, History, Readout,
};
fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let frames = match args.as_slice() {
        [] => 180,
        [flag, value] if flag == "--frames" => {
            value.parse::<usize>().map_err(|_| "invalid frames")?
        }
        _ => return Err("usage: allocation_bench [--frames 10..600]".into()),
    };
    if !(10..=600).contains(&frames) {
        return Err("frames must be 10..600".into());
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
        ..Default::default()
    };
    let prepared = engine_sim_shell::engine_loader::prepare(
        root.join("assets/main.mr").to_str().ok_or("invalid root")?,
        &options,
    )?;
    let mut history = History::for_dashboard(600.);
    let mut reading = Readout::default();
    for run in 0..4 {
        for index in 0..20_000 {
            let time = (run * 20_000 + index) as f64 / 600.;
            reading = Readout {
                engine_time: time,
                rpm: 3000. + 1000. * time.sin(),
                redline: 8000.,
                torque: 200. * time.cos(),
                power: 80. * time.sin(),
                dyno: true,
                ..Default::default()
            };
            history.push(&reading);
        }
        history.push(&Readout {
            dyno: false,
            ..reading
        });
    }
    assert_eq!(history.len(), 18_000);
    assert_eq!(history.dyno_run_count(), 4);
    assert_eq!(history.dyno_points().count(), 4096);
    println!("Instrumented render allocation stress: synthetic 18000 history / 4 full dyno runs; {frames} measured frames per case, 8 warmups; 1280x800. Requested bytes include realloc sizes, not OS RSS.");
    for scene in ["normal", "collapsed", "overlays", "settings"] {
        let mut d =
            Dashboard::new(1280, 800, Colours::default_palette()).with_engine(&prepared.simulator);
        match scene {
            "collapsed" => d.telemetry.collapsed = true,
            "overlays" => {
                d.telemetry.swap(4);
                d.telemetry.overlay(Channel::Torque);
                d.telemetry.overlay(Channel::Power);
            }
            "settings" => d.telemetry.settings = Some(Channel::Flow),
            _ => {}
        }
        let mut image = Framebuffer::new(1280, 800);
        for _ in 0..8 {
            d.draw(&mut image, &reading, &history);
        }
        allocation_meter::reset_peak();
        let before = allocation_meter::snapshot();
        for _ in 0..frames {
            d.draw(&mut image, &reading, &history);
            std::hint::black_box(image.pixels());
        }
        let after = allocation_meter::snapshot();
        println!("{scene:10} allocations/frame {:.1}; requested KiB/frame {:.2}; retained delta {} bytes; transient peak {} bytes; live heap {:.1} KiB",(after.calls-before.calls) as f64/frames as f64,(after.bytes-before.bytes) as f64/frames as f64/1024.,after.live as i64-before.live as i64,after.peak.saturating_sub(before.live),after.live as f64/1024.);
        if before.live != after.live {
            return Err(format!("{scene}: repeated rendering retained allocations"));
        }
    }
    Ok(())
}
