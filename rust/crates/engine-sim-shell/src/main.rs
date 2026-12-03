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
// The sink trait is only named by the window's loop, which is the only place
// that holds a device.
#[cfg(windows)]
use engine_sim_cli::AudioSink;
use engine_sim_core::Simulator;
use engine_sim_shell::dashboard::Colours;
use engine_sim_shell::{Dashboard, Framebuffer, History, Readout};

const SHELL_USAGE: &str = "\
usage: engine-sim-shell <script.mr> [options]

  --width <pixels>    frame width (default 960)
  --height <pixels>   frame height (default 540)

  --still <path.ppm>  draw one frame from a fixed readout and exit; no engine,
                      no script -- the renderer's own smoke test
  --text [<columns>]  with --still, also print the frame as text (default 120
                      columns); the view for a terminal or a pull request
  --selftest          say whether this build can render, open a sound card and
                      open a window here, then exit; nothing to install, no script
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
    text: Option<usize>,
    selftest: bool,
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
                "--text" => {
                    // The columns are optional: `--text` alone means 120.
                    let columns = arguments
                        .clone()
                        .next()
                        .and_then(|next| next.parse::<usize>().ok());
                    if columns.is_some() {
                        arguments.next();
                    }
                    shell.text = Some(columns.unwrap_or(120));
                }
                "--headless" => shell.headless = true,
                "--selftest" => shell.selftest = true,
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

    // `--selftest`: the three things this build has to be able to do on this
    // machine, asked separately, so that "it does not start" comes with a reason.
    if shell.selftest {
        return selftest(&dashboard, shell.width, shell.height);
    }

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
        if let Some(columns) = shell.text {
            print(&frame.to_ascii(columns));
        }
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

/// The frame loop, with a window in front of it and a sound card behind it.
///
/// The sequence is `engine_sim_cli::simulate`'s, line for line: a frame is
/// `start_frame`, the steps it asks for, the audio block collected from the
/// previous frame, `end_frame`, then the block this frame renders. Nothing about
/// the order is the shell's invention, which is the point -- the audio the window
/// plays is the audio `--wav` writes.
#[cfg(windows)]
fn windows_app(rest: &[String], width: usize, height: usize) -> Result<(), String> {
    let options = Options::parse(rest.to_vec())?;
    let mut program = load(&options, &search_paths(&options))?;
    let mut simulator = build(&mut program, &options)?;

    let mut window = engine_sim_shell::win32::Window::open("Engine Simulator", width, height)?;

    // A sound card is not a precondition. A machine with no output device -- a
    // runner, a server, a laptop with the wrong default -- still gets the
    // dashboard, and says so once instead of refusing to start.
    let mut audio = match engine_sim_shell::waveout::WaveOutSink::open(44_100) {
        Ok(sink) => Some(sink),
        Err(error) => {
            print(&format!("no sound card: {error}\n"));
            None
        }
    };

    let colours = Colours::default_palette();
    let dashboard = Dashboard::new(width, height, colours);
    let mut frame = Framebuffer::new(width, height);
    let mut history = History::new(240);
    let mut controls = engine_sim_shell::Controls::default();

    // The bindings a control surface will not run, said once rather than silently.
    let mut reported: Vec<engine_sim_shell::controls::Ignored> = Vec::new();

    let frame_time = 1.0 / options.fps;
    let mut engine_time = 0.0;
    let mut buffer = [0i16; 8192];

    loop {
        if !window.pump() {
            break;
        }

        let held = window.keys();
        let ignored =
            engine_sim_shell::controls::apply(&mut controls, &held, &mut simulator, frame_time);
        for item in ignored {
            if item.action == engine_sim_app::input::Action::Quit {
                return finish(audio, &simulator);
            }
            if !reported.iter().any(|seen| seen.key == item.key) {
                print(&format!(
                    "note: {:?} is bound to {:?}, which this shell does not do\n",
                    item.key, item.action
                ));
                reported.push(item);
            }
        }

        let started = std::time::Instant::now();

        simulator.start_frame(frame_time);
        let steps = simulator.simulation_steps();
        while simulator.simulate_step() {}

        simulator.collect_audio_block();
        let collected = simulator.read_audio_output(&mut buffer);
        if let Some(sink) = audio.as_mut() {
            sink.write(&buffer[..collected]);
        }
        simulator.end_frame();

        let produced = simulator.render_audio_block();
        if !options.async_audio {
            let read = simulator.read_audio_output(&mut buffer);
            if let Some(sink) = audio.as_mut() {
                sink.write(&buffer[..read]);
            }
        }
        let _ = produced;

        engine_time += steps as f64 * simulator.get_timestep();

        let readout = Readout::from_simulator(&simulator, engine_time);
        history.push(&readout);
        dashboard.draw(&mut frame, &readout, &history);
        window.present(&frame);

        // Real time: the audio device paces the sound, the clock paces the screen.
        let spent = started.elapsed().as_secs_f64();
        if spent < frame_time {
            std::thread::sleep(std::time::Duration::from_secs_f64(frame_time - spent));
        }
    }

    finish(audio, &simulator)
}

#[cfg(windows)]
fn finish(
    audio: Option<engine_sim_shell::waveout::WaveOutSink>,
    simulator: &Simulator,
) -> Result<(), String> {
    if let Some(mut audio) = audio {
        audio.close();
    }
    print(&format!(
        "rendered {:.2} s of engine time\n",
        simulator.rendered_samples() as f64 / 44_100.0
    ));
    Ok(())
}

/// Asks this build, on this machine, for the three things the shell needs and
/// reports each one separately.
///
/// A window that does not appear is not a diagnosis. This is: the renderer either
/// produces a frame or it panics, the sound card either opens or returns the
/// `winmm` code that says why, and the window either opens or returns the reason.
/// It deliberately does not need a script, an asset tree or a GPU.
fn selftest(dashboard: &Dashboard, width: usize, height: usize) -> Result<(), String> {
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
    for _ in 0..240 {
        history.push(&readout);
    }
    let mut frame = Framebuffer::new(width, height);
    dashboard.draw(&mut frame, &readout, &history);
    print(&format!(
        "renderer  ok       {width}x{height} frame, checksum {:#018x}\n",
        frame.xorshift()
    ));

    #[cfg(windows)]
    {
        print("sound     ");
        let audio = engine_sim_shell::waveout::WaveOutSink::open(44_100);
        match &audio {
            Ok(_) => print("ok       waveOut opened at 44.1 kHz, mono, 16-bit\n"),
            Err(error) => {
                // Not fatal for the window, and worth saying plainly: a machine with
                // no output device still gets a dashboard.
                print(&format!("FAILED   {error}\n"));
            }
        }

        print("window    ");
        match engine_sim_shell::win32::Window::open("Engine Simulator", width, height) {
            Ok(mut window) => {
                window.present(&frame);
                let (client_width, client_height) = window.client_size();
                print(&format!(
                    "ok       opened, one frame drawn, client area {client_width}x{client_height}\n"
                ));
            }
            Err(error) => {
                print(&format!("FAILED   {error}\n"));
                return Err("the window could not be opened".to_string());
            }
        }
    }

    #[cfg(not(windows))]
    {
        print("sound     n/a      this target has no sound-card backend (Windows x64 only)\n");
        print("window    n/a      this target has no window backend (Windows x64 only)\n");
    }

    Ok(())
}
