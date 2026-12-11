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

fn main() -> ExitCode {
    match run(std::env::args().skip(1).collect()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("error: {}", message);
            ExitCode::FAILURE
        }
    }
}

fn run(arguments: Vec<String>) -> Result<(), String> {
    let options = Options::parse(arguments)?;

    if options.app_state {
        print(&engine_sim_cli::app_state(&options)?);
        return Ok(());
    }

    let mut program = load(&options, &search_paths(&options))?;
    let mut simulator = engine_sim_cli::build(&mut program, &options)?;

    let mut collector = Collector::default();
    let run = simulate(&mut simulator, &options, &mut collector, &mut NoController);
    run.ensure_complete()?;
    let samples = collector.samples.len();

    if let Some(path) = &options.wav {
        engine_sim_cli::wav::write(path, &collector.samples, 44100)?;
    }

    if let Some(path) = &options.csv {
        engine_sim_cli::write_csv(path, &run)?;
    }

    if let Some(line) = engine_sim_cli::timing_line(&options, &run) {
        eprintln!("{}", line);
    }

    if !options.quiet {
        let mut text = summary(&simulator, &options, &run);
        text.push_str(&engine_sim_cli::wrote_lines(&options, &run, samples));
        print(&text);
    }

    Ok(())
}
