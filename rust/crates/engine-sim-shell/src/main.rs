//! `engine-sim-shell`: the port with a window of its own.
//!
//! Two ways to run it, and they share every line that draws:
//!
//! ```text
//! engine-sim-shell <script.mr>                 the window (Windows x64; see below)
//! engine-sim-shell <script.mr> --headless --frames 8 --out out.ppm
//! engine-sim-shell --still out.ppm             one frame from a fixed readout
//! ```
//!
//! `--headless` is not a debug flag: it is how the drawing is *verified*. The
//! engine's own numbers are already compared 14 ways, but the dashboard is the
//! first thing in this project whose output is a picture, and a picture can only
//! be checked by rendering it somewhere that can be hashed. `--headless` renders
//! through the same [`Dashboard`] the window uses and writes PPM files, so a test
//! on a machine with no display can pin the pixels.
//!
//! ## Windows x64
//!
//! The window and the sound card are hand-declared `extern "system"` against
//! `user32`, `gdi32` and `winmm` -- see the two backend modules in the library.
//! They exist only under `cfg(windows)`; on any other target this binary is the
//! headless renderer, which is what CI runs. There is no crate to fetch and no
//! system library to install beyond the ones Windows ships.

use std::process::ExitCode;

use engine_sim_cli::{build, load, print, search_paths, simulate, Controller, Options};
use engine_sim_core::Simulator;
use engine_sim_shell::dashboard::Colours;
use engine_sim_shell::{Dashboard, Framebuffer, History, Readout};

const SHELL_USAGE: &str = "\
usage: engine-sim-shell <script.mr> [options]

  --width <pixels>    frame width (default 960)
  --height <pixels>   frame height (default 540)

  --still <path.ppm>  draw one frame from a fixed readout and exit; no engine,
                      no script -- the renderer's own smoke test
  --headless          render to files instead of a window: needs --frames
  --frames <n>        how many frames to render headlessly
  --out <path.ppm>    where the last headless frame goes (default out.ppm);
                      --every writes one file per frame, <stem>-0000.ppm

The window is Windows x64. On any other target the binary still renders, which
is how its output is tested; see the crate documentation.

Options shared with engine-sim-cli:
";

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();

    if arguments.is_empty() || arguments.iter().any(|a| a == "--help" || a == "-h") {
        print(&SHELL_USAGE.to_string());
        print(&engine_sim_cli::usage("engine-sim-cli"));
        return ExitCode::SUCCESS;
    }

    match run(arguments) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("engine-sim-shell: {message}");
            ExitCode::FAILURE
        }
    }
}

/// The flags this binary adds, peeled off before `engine-sim-cli` sees the rest.
#[derive(Default)]
struct ShellOptions {
    width: usize,
    height: usize,
    still: Option<String>,
    headless: bool,
    frames: usize,
    out: Option<String>,
    every: bool,
}

impl ShellOptions {
    fn parse(arguments: &[String]) -> Result<(Self, Vec<String>), String> {
        let mut shell = Self { width: 960, height: 540, ..Self::default() };
        let mut rest = Vec::new();
        let mut arguments = arguments.iter();

        while let Some(argument) = arguments.next() {
            let mut value = |name: &str| -> Result<String, String> {
                arguments
                    .next()
                    .cloned()
                    .ok_or_else(|| format!("{name} needs a value"))
            };

            match argument.as_str() {
                "--width" => {
                    shell.width = value("--width")?
                        .parse()
                        .map_err(|e| format!("--width: {e}"))?
                }
                "--height" => {
                    shell.height = value("--height")?
                        .parse()
                        .map_err(|e| format!("--height: {e}"))?
                }
                "--still" => shell.still = Some(value("--still")?),
                "--headless" => shell.headless = true,
                "--frames" => {
                    shell.frames = value("--frames")?
                        .parse()
                        .map_err(|e| format!("--frames: {e}"))?
                }
                "--out" => shell.out = Some(value("--out")?),
                "--every" => shell.every = true,
                other => rest.push(other.to_string()),
            }
        }

        if shell.width < 64 || shell.height < 64 {
            return Err("a frame smaller than 64x64 cannot hold the dashboard".to_string());
        }
        if shell.headless && shell.frames == 0 {
            return Err("--headless needs --frames <n>".to_string());
        }

        Ok((shell, rest))
    }
}

fn run(arguments: Vec<String>) -> Result<(), String> {
    let (shell, rest) = ShellOptions::parse(&arguments)?;
    let colours = Colours::default_palette();
    let dashboard = Dashboard::new(shell.width, shell.height, colours);

    // `--still`: one frame, no script, no engine. The renderer's smoke test.
    if let Some(path) = &shell.still {
        let mut history = History::new(240);
        let readout = Readout {
            engine_time: 1.0,
            rpm: 4200.0,
            redline: 7800.0,
            throttle: 0.35,
            gear: 3,
            torque: 210.0,
            power: 92.0,
            exhaust_flow: 0.42,
            ignition: true,
            starter: false,
            dyno: true,
        };
        for frame in 0..240 {
            let mut readout = readout;
            // A little shape, so the plot is not a flat line in the smoke test.
            readout.exhaust_flow *= 1.0 + 0.3 * (f64::from(frame) * 0.1).sin();
            history.push(&readout);
        }

        let mut frame = Framebuffer::new(shell.width, shell.height);
        dashboard.draw(&mut frame, &readout, &history);
        std::fs::write(path, frame.to_ppm()).map_err(|e| format!("{path}: {e}"))?;
        print(&format!("wrote {path} ({}x{})\n", shell.width, shell.height));
        return Ok(());
    }

    if !shell.headless {
        return windows_app(&rest, shell.width, shell.height);
    }

    // `--headless`: the real thing, rendered to files.
    let options = Options::parse(rest)?;
    let mut program = load(&options, &search_paths(&options))?;
    let mut simulator = build(&mut program, &options)?;

    let mut sink = engine_sim_cli::Collector::default();
    let mut renderer = HeadlessRenderer {
        dashboard,
        frame: Framebuffer::new(shell.width, shell.height),
        history: History::new(240),
        remaining: shell.frames,
        every: shell.every,
        out: shell.out.clone().unwrap_or_else(|| "out.ppm".to_string()),
        written: 0,
    };

    let run = simulate(&mut simulator, &options, &mut sink, &mut renderer);
    print(&engine_sim_cli::summary(&simulator, &options, &run));
    print(&format!(
        "rendered {} frame(s) of {}x{}\n",
        renderer.written, shell.width, shell.height
    ));

    Ok(())
}

/// Renders one frame per simulation frame, for as long as `--frames` asks.
struct HeadlessRenderer {
    dashboard: Dashboard,
    frame: Framebuffer,
    history: History,
    remaining: usize,
    every: bool,
    out: String,
    written: usize,
}

impl Controller for HeadlessRenderer {
    fn frame(&mut self, simulator: &mut Simulator, engine_time: f64) {
        if self.remaining == 0 {
            return;
        }

        let readout = Readout::from_simulator(simulator, engine_time);
        self.history.push(&readout);
        self.dashboard.draw(&mut self.frame, &readout, &self.history);

        let path = if self.every {
            let stem = self.out.strip_suffix(".ppm").unwrap_or(&self.out);
            format!("{stem}-{:04}.ppm", self.written)
        } else {
            self.out.clone()
        };
        if let Err(error) = std::fs::write(&path, self.frame.to_ppm()) {
            eprintln!("engine-sim-shell: {path}: {error}");
        }

        self.written += 1;
        self.remaining -= 1;
    }
}

/// The window. Compiled only on Windows, where the two backends live; on any
/// other target there is nothing to open, and the honest answer is the one
/// function in this file that cannot pretend.
#[cfg(not(windows))]
fn windows_app(_rest: &[String], _width: usize, _height: usize) -> Result<(), String> {
    Err("the window is Windows x64 only; use --headless --frames <n> --out <file.ppm>, \
         which renders the same frames through the same dashboard"
        .to_string())
}
