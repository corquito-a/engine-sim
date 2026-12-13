//! Fixed-budget EJ25 A/B/C/B+C audio and native debug-panel render capture.
//! From repository root: timeout 90s rust/target/release/examples/debug_audio_probe
#![forbid(unsafe_code)]
use engine_sim_cli::{Collector, NoController, Options};
use engine_sim_shell::dashboard::Colours;
use engine_sim_shell::{Dashboard, Framebuffer, History, Readout};

fn main() -> Result<(), String> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let out = root.join("build/debug-delay");
    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    for (name, corrected_pi, corrected) in [
        ("legacy", false, false),
        ("corrected", false, true),
        ("C", true, false),
        ("BC", true, true),
    ] {
        let _scope = engine_sim_core::constants::PiScope::enter(corrected_pi);
        let options = Options {
            script: root.join("assets/main.mr").to_string_lossy().into(),
            search: vec![
                root.join("es").to_string_lossy().into(),
                root.join("assets").to_string_lossy().into(),
            ],
            seconds: 5.0,
            throttle: 1.0,
            async_audio: false,
            ..Default::default()
        };
        let mut program = engine_sim_cli::load(&options, &engine_sim_cli::search_paths(&options))?;
        let mut sim = engine_sim_cli::build(&mut program, &options)?;
        sim.set_corrected_exhaust_delay(corrected);
        let mut collector = Collector::default();
        let run = engine_sim_cli::simulate(&mut sim, &options, &mut collector, &mut NoController);
        run.ensure_complete()?;
        engine_sim_cli::wav::write(
            out.join(format!("{name}.wav"))
                .to_str()
                .ok_or("output path")?,
            &collector.samples,
            44100,
        )?;
        engine_sim_cli::write_csv(
            out.join(format!("{name}.csv"))
                .to_str()
                .ok_or("output path")?,
            &run,
        )?;
        if corrected_pi {
            let async_options = Options {
                script: options.script.clone(),
                search: options.search.clone(),
                seconds: 5.0,
                throttle: 1.0,
                async_audio: true,
                ..Default::default()
            };
            let mut program = engine_sim_cli::load(
                &async_options,
                &engine_sim_cli::search_paths(&async_options),
            )?;
            let mut asynchronous = engine_sim_cli::build(&mut program, &async_options)?;
            asynchronous.set_corrected_exhaust_delay(corrected);
            let mut async_collector = Collector::default();
            let async_run = engine_sim_cli::simulate(
                &mut asynchronous,
                &async_options,
                &mut async_collector,
                &mut NoController,
            );
            async_run.ensure_complete()?;
            assert_eq!(
                collector.samples, async_collector.samples,
                "PI profile must reach audio worker"
            );
        }
        println!("{name}: {} samples", collector.samples.len());
        let r = Readout::from_simulator(&sim, run.engine_time);
        let mut history = History::new(240);
        history.push(&r);
        for (w, h) in [(1280, 800), (640, 480), (3840, 2160)] {
            let mut dashboard = Dashboard::new(w, h, Colours::default_palette())
                .with_engine(&sim)
                .with_engine_name(&options.script);
            dashboard.telemetry.corrected_exhaust_delay = corrected;
            dashboard.telemetry.corrected_pi = corrected_pi;
            dashboard.telemetry.applied_experiments = dashboard.telemetry.selected_experiments();
            for open in [false, true] {
                dashboard.telemetry.debug_open = open;
                let mut frame = Framebuffer::new(w, h);
                dashboard.draw(&mut frame, &r, &history);
                std::fs::write(
                    out.join(format!(
                        "{name}-{w}-{}.ppm",
                        if open { "open" } else { "closed" }
                    )),
                    frame.to_ppm(),
                )
                .map_err(|e| e.to_string())?;
            }
        }
    }
    Ok(())
}
