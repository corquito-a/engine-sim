//! Runs an Engine Simulator `.mr` script headlessly: build the engine the script
//! configures, simulate it, and write what it did.
//!
//! This is the application's job with the window removed, and it is now the
//! command-line face of [`engine_sim_cli`]: the options, the engine setup, the
//! frame loop and the summary all live in the library, because
//! `engine-sim-play` runs the same ones with a sink instead of a wave file. What
//! is left here is the part that is specific to being a command: parse the
//! arguments, decide where the samples go, and write the files.
//!
//! Keep it that way. Anything that both front ends would need belongs in
//! `lib.rs`, where the `PLAY` gate keeps them honest by construction.
//!
use std::process::ExitCode;

use engine_sim_cli::{
    load, print, search_paths, simulate, summary, Collector, NoController, Options,
};

use engine_sim_app::settings::Configuration;

fn main() -> ExitCode {
    match run(std::env::args().skip(1).collect()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("error: {}", message);
            ExitCode::FAILURE
        }
    }
}

/// `EngineSimApplication::configure()` with the window removed, through the
/// crate the application will use rather than a copy of its arithmetic. The
/// reference's `--app-state` is what this is compared against.
fn app_state(options: &Options) -> Result<(), String> {
    let program = load(options, &search_paths(options))?;

    let configuration = Configuration::from_settings(&program.settings);

    for line in configuration.app_state_lines() {
        println!("{}", line);
    }

    Ok(())
}

fn run(arguments: Vec<String>) -> Result<(), String> {
    let options = Options::parse(arguments)?;

    if options.app_state {
        return app_state(&options);
    }

    let mut program = load(&options, &search_paths(&options))?;
    let mut simulator = engine_sim_cli::build(&mut program, &options)?;

    let mut collector = Collector::default();
    let run = simulate(&mut simulator, &options, &mut collector, &mut NoController);
    let samples = collector.samples.len();

    if let Some(path) = &options.wav {
        engine_sim_cli::wav::write(path, &collector.samples, 44100)?;
    }

    if let Some(path) = &options.csv {
        engine_sim_cli::write_csv(path, &run)?;
    }

    if options.timing {
        eprintln!(
            "timing,{},{},{:.6}",
            run.rows.len(),
            run.written_samples,
            run.wall_seconds
        );
    }

    if !options.quiet {
        let mut text = summary(&simulator, &options, &run);

        if let Some(path) = &options.wav {
            text.push_str(&format!("  wrote   {} ({} samples)\n", path, samples));
        }

        if let Some(path) = &options.csv {
            text.push_str(&format!("  wrote   {} ({} rows)\n", path, run.rows.len()));
        }

        print(&text);
    }

    Ok(())
}
