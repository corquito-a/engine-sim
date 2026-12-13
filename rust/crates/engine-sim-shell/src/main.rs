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

mod native_profile;

use std::process::ExitCode;

use engine_sim_cli::{build, load, print, search_paths, simulate, Controller, Options};
// The sink trait is only named by the window's loop, which is the only place
// that holds a device.
#[cfg(windows)]
use engine_sim_cli::AudioSink;
use engine_sim_cli::DynoState;
use engine_sim_core::Simulator;
use engine_sim_shell::dashboard::Colours;
use engine_sim_shell::{Dashboard, Driven, Framebuffer, History, Readout};

const SHELL_USAGE: &str = "\
usage: engine-sim-shell <script.mr> [options]

  --width <pixels>    frame width (native default 1280; headless/still 960)
  --height <pixels>   frame height (native default 800; headless/still 540)

  --still <path.ppm>  draw one frame from a fixed readout and exit; no engine,
                      no script -- the renderer's own smoke test
  --text [<columns>]  with --still, also print the frame as text (default 120
                      columns); the view for a terminal or a pull request
  --hold <keys>       with --headless: hold these keys through the run, e.g.
                      --hold S,A,R. A key may carry an engine-time window,
                      <key>@<start>:<end> in seconds -- `S@0:1.5` cranks for a
                      second and a half, `R@1.5:` opens the throttle after it,
                      and a bare `<key>@1.5` is the same as `<key>@1.5:`. The
                      keys are the application's, by name: A-Z, 1-5, UP, DOWN,
                      SHIFT, SPACE, ESCAPE, RETURN, TAB
  --selftest          say whether this build can render, open a sound card and
                      open a window here, then exit; nothing to install, no script
  --version           which build this is, and which target it was built for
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

    // Before anything else, and before `--help`: "which build is this?" is the
    // first question a pasted bug report has to answer, and the answer is cheap.
    if arguments.iter().any(|a| a == "--version" || a == "-V") {
        print(&format!("{}\n", version_line()));
        return ExitCode::SUCCESS;
    }

    if arguments.iter().any(|a| a == "--help" || a == "-h") {
        print(&SHELL_USAGE.to_string());
        print(&engine_sim_cli::usage("engine-sim-cli"));
        return ExitCode::SUCCESS;
    }

    // No arguments at all is a double-click in Explorer, which is how the zip is
    // meant to be opened. That has to do the thing the README says rather than
    // print a usage message into a console that closes: the *next* to the
    // executable is where the zip's own `assets\main.mr` lives.
    let arguments = if arguments.is_empty() {
        match beside_the_executable() {
            Some(default) => {
                print(&format!("no arguments: using {}\n", default[0]));
                default
            }
            None => {
                print(&SHELL_USAGE.to_string());
                print(&engine_sim_cli::usage("engine-sim-cli"));
                print(&format!(
                    "\nnothing to open: there is no assets{}main.mr beside this executable.\n\
                     Pass a script, or unzip the whole archive and keep the folders together.\n",
                    std::path::MAIN_SEPARATOR
                ));
                return ExitCode::FAILURE;
            }
        }
    } else {
        arguments
    };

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
    hold: Option<Vec<HeldKey>>,
    headless: bool,
    frames: usize,
    out: Option<String>,
    every: bool,
}

impl ShellOptions {
    fn parse(arguments: &[String]) -> Result<(Self, Vec<String>), String> {
        // Preserve existing file-render defaults and golden outputs. Only the
        // interactive launch changes to the F1 canvas's readable native size.
        let native = !arguments
            .iter()
            .any(|arg| arg == "--headless" || arg == "--still");
        let mut shell = Self {
            width: if native { 1280 } else { 960 },
            height: if native { 800 } else { 540 },
            ..Self::default()
        };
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
                "--hold" => shell.hold = Some(parse_hold(&value("--hold")?)?),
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
        // Drawing uses signed 32-bit coordinates and Vec byte offsets must fit
        // isize. Check before any still/headless allocation, not only Window::open.
        let frame_bytes = shell
            .width
            .checked_mul(shell.height)
            .and_then(|n| n.checked_mul(4));
        if shell.width > i32::MAX as usize
            || shell.height > i32::MAX as usize
            || frame_bytes.map_or(true, |bytes| bytes > isize::MAX as usize)
        {
            return Err("frame dimensions are not representable".to_string());
        }
        if shell.headless && shell.frames == 0 {
            return Err("--headless needs --frames <n>".to_string());
        }
        if shell.hold.is_some() && !shell.headless {
            return Err(
                "--hold is for a --headless run: a window reads the keyboard it is in front of"
                    .to_string(),
            );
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
            dyno_hold: false,
            dyno_rpm: 3500.0,
            gear_count: 6,
            ..Default::default()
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
        print(&format!(
            "wrote {path} ({}x{})\n",
            shell.width, shell.height
        ));
        if let Some(columns) = shell.text {
            print(&frame.to_ascii(columns));
        }
        return Ok(());
    }

    // `--app-state` is a question, not a run: the same lines the command line
    // prints, before the question of whether this binary has a window. Without
    // this the shell either opened one on Windows or answered "the window is
    // Windows x64 only" on Linux, to a command that never asked for a window.
    if rest.iter().any(|argument| argument == "--app-state") {
        let options = Options::parse(rest)?;
        print(&engine_sim_cli::app_state(&options)?);
        return Ok(());
    }

    if !shell.headless {
        return windows_app(&rest, shell.width, shell.height);
    }

    // `--headless`: the real thing, rendered to files.
    let options = Options::parse(rest)?;
    let mut program = load(&options, &search_paths(&options))?;
    let mut simulator = build(&mut program, &options)?;

    let dashboard = dashboard
        .with_engine(&simulator)
        .with_engine_name(&options.script);
    let mut sink = engine_sim_cli::Collector::default();
    let mut renderer = HeadlessRenderer {
        dashboard,
        frame: Framebuffer::new(shell.width, shell.height),
        history: History::for_dashboard(options.fps),
        remaining: shell.frames,
        every: shell.every,
        out: shell.out.clone().unwrap_or_else(|| "out.ppm".to_string()),
        written: 0,
        output_error: None,
        held: shell.hold.clone(),
        controls: controls_for(&options),
        frame_time: 1.0 / options.fps,
        fps: FpsTracker::new(),
        ignored: Vec::new(),
    };

    if let Some(schedule) = &shell.hold {
        if !options.quiet {
            for slot in schedule {
                print(&format!("holding {}\n", slot.describe()));
            }
        }
    }

    let run = simulate(&mut simulator, &options, &mut sink, &mut renderer);
    // Controller cannot return errors. Preserve the first image failure until
    // simulation completes, then fail before exports or a success summary.
    if let Some(error) = renderer.output_error {
        return Err(error);
    }
    run.ensure_complete()?;
    // The dyno line is the driver's, not the command line's: `--hold D` engages it
    // without `--dyno`, and then the summary's own guess would be wrong.
    let dyno_rpm = engine_sim_core::units::to_rpm(renderer.controls.dyno_speed);
    let dyno = if !renderer.controls.dyno_enabled {
        DynoState::Off
    } else if renderer.controls.dyno_hold {
        DynoState::Held(dyno_rpm)
    } else {
        DynoState::Sweeping(dyno_rpm)
    };
    // `--wav` and `--csv` are the command line's options and this binary accepts
    // them -- its help lists them -- so it has to honour them. Until this was
    // here they were parsed and dropped, which made `--csv telemetry.csv` a run
    // that reported nothing about the file it did not write.
    if let Some(path) = &options.wav {
        engine_sim_cli::wav::write(path, &sink.samples, 44100)?;
    }
    if let Some(path) = &options.csv {
        engine_sim_cli::write_csv(path, &run)?;
    }

    // The same two lines the command line prints, from the same code, because the
    // shell used to print neither `--timing` nor the report's file lines at all.
    if let Some(line) = engine_sim_cli::timing_line(&options, &run) {
        eprintln!("{}", line);
    }

    if !options.quiet {
        let mut text = engine_sim_cli::summary_of(&simulator, &options, &run, dyno);
        text.push_str(&engine_sim_cli::wrote_lines(
            &options,
            &run,
            sink.samples.len(),
        ));
        text.push_str(&format!(
            "rendered {} frame(s) of {}x{}\n",
            renderer.written, shell.width, shell.height
        ));
        print(&text);
    }

    Ok(())
}

/// Measures real wall-clock frame presentation rate as an exponential moving average.
struct FpsTracker {
    last: Option<std::time::Instant>,
    ema: Option<f64>,
}

impl FpsTracker {
    fn new() -> Self {
        Self {
            last: None,
            ema: None,
        }
    }

    fn tick(&mut self) -> f64 {
        let now = std::time::Instant::now();
        if let Some(prev) = self.last.replace(now) {
            let dt = now.duration_since(prev).as_secs_f64();
            if dt.is_finite() && dt > 0.0 {
                let inst = 1.0 / dt;
                self.ema = Some(match self.ema {
                    Some(prev_ema) => prev_ema * 0.9 + inst * 0.1,
                    None => inst,
                });
            }
        }
        self.ema.unwrap_or(f64::NAN)
    }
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
    output_error: Option<String>,
    /// Keys to hold, when `--hold` was given. `Some` means the control path runs at
    /// all: without it, a headless run is the command line's, with the shell only
    /// drawing.
    held: Option<Vec<HeldKey>>,
    controls: engine_sim_shell::Controls,
    frame_time: f64,
    fps: FpsTracker,
    ignored: Vec<engine_sim_shell::controls::Ignored>,
}

impl Controller for HeadlessRenderer {
    fn frame(&mut self, simulator: &mut Simulator, engine_time: f64) {
        // The same control path the window uses, driven by a fixed set of keys --
        // which is how the throttle, the starter and the gearbox are tested on a
        // machine that has no keyboard to press them on.
        if let Some(schedule) = self.held.clone() {
            let held: Vec<_> = schedule
                .iter()
                .filter(|slot| slot.held_at(engine_time))
                .map(|slot| slot.key)
                .collect();
            let ignored = engine_sim_shell::controls::apply(
                &mut self.controls,
                &held,
                simulator,
                self.frame_time,
            );
            for item in ignored {
                if !self.ignored.iter().any(|seen| seen.key == item.key) {
                    print(&format!(
                        "note: {:?} is bound to {:?}, which this shell does not do\n",
                        item.key, item.action
                    ));
                    self.ignored.push(item);
                }
            }
        }

        // --frames caps image production, not the run's key schedule. Releases
        // must still reach the engine when no more screenshots are requested.
        if self.remaining == 0 || self.output_error.is_some() {
            return;
        }

        let fps = self.fps.tick();
        let readout = Readout::from_simulator(simulator, engine_time)
            .driven(Driven::from(&self.controls))
            .with_fps(fps);
        self.history.push(&readout);
        self.history.update_cam_pressures(simulator);
        self.dashboard.schematic.update_pose(simulator);
        self.dashboard
            .draw(&mut self.frame, &readout, &self.history);

        let path = if self.every {
            let stem = self.out.strip_suffix(".ppm").unwrap_or(&self.out);
            format!("{stem}-{:04}.ppm", self.written)
        } else {
            self.out.clone()
        };
        if let Err(error) = std::fs::write(&path, self.frame.to_ppm()) {
            self.output_error = Some(format!("{path}: {error}"));
            return;
        }

        self.written += 1;
        self.remaining -= 1;
    }
}

#[cfg(any(windows, test))]
trait ShellHost {
    fn client_size(&self) -> (usize, usize);
    fn supports_resize(&self) -> bool {
        false
    }
    fn resize(&mut self, _width: usize, _height: usize) -> Result<(), String> {
        Ok(())
    }
    fn configure_rolling_road(&self) -> bool {
        false
    }
    fn open_audio(
        &mut self,
        sample_rate: u32,
    ) -> Result<Box<dyn engine_sim_cli::AudioSink>, String>;
    fn pump(&mut self) -> bool;
    fn keys(&mut self) -> Vec<engine_sim_app::input::Key>;
    fn input_dashboard(&mut self, dashboard: &mut Dashboard) -> Vec<engine_sim_app::input::Key>;
    fn block_input_until_release(&mut self);
    fn choose_engine(&mut self) -> Result<Option<String>, String>;
    fn show_load_error(&mut self, message: &str);
    fn present(&mut self, frame: &Framebuffer);
}

#[cfg(windows)]
struct Win32Host {
    window: engine_sim_shell::win32::Window,
}

#[cfg(windows)]
impl ShellHost for Win32Host {
    fn client_size(&self) -> (usize, usize) {
        self.window.client_size()
    }

    fn supports_resize(&self) -> bool {
        true
    }

    fn resize(&mut self, width: usize, height: usize) -> Result<(), String> {
        self.window.resize(width, height)
    }

    fn configure_rolling_road(&self) -> bool {
        true
    }

    fn open_audio(&mut self, sample_rate: u32) -> Result<Box<dyn AudioSink>, String> {
        Ok(Box::new(engine_sim_shell::waveout::WaveOutSink::open(
            sample_rate,
        )?))
    }

    fn pump(&mut self) -> bool {
        self.window.pump()
    }

    fn keys(&mut self) -> Vec<engine_sim_app::input::Key> {
        self.window.keys()
    }

    fn input_dashboard(&mut self, dashboard: &mut Dashboard) -> Vec<engine_sim_app::input::Key> {
        dashboard.input(self.window.pointer_pixels())
    }

    fn block_input_until_release(&mut self) {
        self.window.block_input_until_release();
    }

    fn choose_engine(&mut self) -> Result<Option<String>, String> {
        self.window.choose_engine()
    }

    fn show_load_error(&mut self, message: &str) {
        self.window.show_load_error(message);
    }

    fn present(&mut self, frame: &Framebuffer) {
        self.window.present(frame);
    }
}

#[cfg(any(windows, test))]
fn drain_opt_audio(
    simulator: &mut Simulator,
    audio: &mut Option<Box<dyn engine_sim_cli::AudioSink>>,
) -> (usize, usize) {
    match audio.as_mut() {
        Some(sink) => engine_sim_shell::audio_output::drain_audio(simulator, Some(&mut **sink)),
        None => engine_sim_shell::audio_output::drain_audio(simulator, None),
    }
}

#[cfg(any(windows, test))]
fn run_session<H: ShellHost>(
    host: &mut H,
    mut options: Options,
    mut simulator: Simulator,
    width: usize,
    height: usize,
    pace: bool,
) -> Result<Vec<String>, String> {
    let mut notes = Vec::new();
    let mut log = |msg: String| {
        print(&msg);
        notes.push(msg);
    };

    if !host.supports_resize() {
        let (client_width, client_height) = host.client_size();
        if (client_width, client_height) != (width, height) {
            log(format!(
                "window    client area is {client_width}x{client_height}, not {width}x{height}: \
                 the dashboard is cropped to what fits\n"
            ));
        }
    }

    let mut audio = match host.open_audio(44_100) {
        Ok(sink) => Some(sink),
        Err(error) => {
            log(format!("no sound card: {error}\n"));
            None
        }
    };

    if host.configure_rolling_road() {
        simulator
            .configure_rolling_road(engine_sim_core::rolling_road::RollingRoadConfig::default())?;
    }

    let colours = Colours::default_palette();
    let mut dashboard = Dashboard::new(width, height, colours)
        .with_engine(&simulator)
        .with_engine_name(&options.script);
    let mut frame = Framebuffer::new(width, height);
    let mut history = History::for_dashboard(options.fps);
    let mut controls = controls_for(&options);

    if let Some(gear) = options.gear {
        simulator.change_gear(gear as i32 - 1);
    }

    let mut reported: Vec<engine_sim_shell::controls::Ignored> = Vec::new();

    let frame_time = 1.0 / options.fps;
    let mut engine_time = 0.0;
    let opened = std::time::Instant::now();
    let mut frames = 0usize;
    let mut animation_clock = std::time::Instant::now();
    let mut fps_tracker = FpsTracker::new();
    let mut audio_samples = 0usize;
    let mut audio_queued = 0usize;
    let mut native_profile = native_profile::NativeProfile::from_env()?;

    loop {
        if native_profile.as_ref().is_some_and(|p| p.finished()) {
            break;
        }
        let _pi_scope = engine_sim_core::constants::PiScope::enter(simulator.corrected_pi());
        let started = std::time::Instant::now();
        let mut profile_frame = native_profile.as_ref().map(|p| p.begin(started));
        let samples_before = audio_samples;
        let queued_before = audio_queued;
        if !host.pump() {
            break;
        }
        if host.supports_resize() {
            let (client_width, client_height) = host.client_size();
            if client_width >= 64
                && client_height >= 64
                && (client_width, client_height) != (frame.width(), frame.height())
            {
                host.resize(client_width, client_height)?;
                frame = Framebuffer::new(client_width, client_height);
                dashboard.resize(client_width, client_height);
            }
        }
        frames += 1;

        let mut held = host.keys();
        for key in host.input_dashboard(&mut dashboard) {
            if !held.contains(&key) {
                held.push(key);
            }
        }

        if let Some(action) = dashboard.telemetry.take_dyno_action() {
            history.apply_dyno_action(action);
        }
        let experiment_request = dashboard.telemetry.take_experiment_request();
        let browse = dashboard.telemetry.take_load_request();
        let recent = dashboard.telemetry.take_recent_request();
        if browse || recent.is_some() || experiment_request.is_some() {
            // Pause at a frame boundary. No pending mouse/key edge is reused
            // after the modal picker. A failed candidate never replaces state.
            simulator.set_starter_enabled(false);
            controls.starter_enabled = false;
            dashboard.telemetry.cancel_pointer();
            let selected = if experiment_request.is_some() {
                Ok(Some(options.script.clone()))
            } else if let Some(path) = recent {
                host.block_input_until_release();
                Ok(Some(path))
            } else {
                host.choose_engine()
            };
            let experiments = experiment_request.unwrap_or(dashboard.telemetry.applied_experiments);
            match selected {
                Ok(Some(path)) => match engine_sim_shell::engine_loader::prepare_experiment(
                    &path,
                    &options,
                    experiments.corrected_pi,
                    experiments.corrected_delay,
                ) {
                    Ok(mut prepared) => {
                        if host.configure_rolling_road() {
                            if let Err(error) = prepared.simulator.configure_rolling_road(
                                engine_sim_core::rolling_road::RollingRoadConfig::default(),
                            ) {
                                log(format!("cannot configure rolling road: {error}\n"));
                                continue;
                            }
                        }
                        if let Some(mut old) = audio.take() {
                            old.close();
                        }
                        dashboard.telemetry.applied_experiments = experiments;
                        simulator = prepared.simulator;
                        options = prepared.options;
                        controls = controls_for(&options);
                        history = History::for_dashboard(options.fps);
                        engine_time = 0.;
                        dashboard = dashboard
                            .with_engine(&simulator)
                            .with_engine_name(&options.script);
                        dashboard.telemetry.advance_cover(false, 1.);
                        audio = match host.open_audio(44_100) {
                            Ok(sink) => Some(sink),
                            Err(error) => {
                                log(format!("no sound card after reload: {error}\n"));
                                None
                            }
                        };
                        log(format!(
                            "loaded    {} (ignition off, neutral)\n",
                            options.script
                        ));
                    }
                    Err(error) => {
                        log(format!("engine load failed: {error}\n"));
                        host.show_load_error(&error);
                    }
                },
                Ok(None) => {}
                Err(error) => {
                    log(format!("engine picker failed: {error}\n"));
                    host.show_load_error(&error);
                }
            }
            continue;
        }
        let ignored =
            engine_sim_shell::controls::apply(&mut controls, &held, &mut simulator, frame_time);
        let mut quitting = false;
        for item in ignored {
            if item.action == engine_sim_app::input::Action::Quit {
                quitting = true;
                continue;
            }
            if !reported.iter().any(|seen| seen.key == item.key) {
                log(format!(
                    "note: {:?} is bound to {:?}, which this shell does not do\n",
                    item.key, item.action
                ));
                reported.push(item);
            }
        }

        if let Some(p) = profile_frame.as_mut() {
            p.mark(0);
        }
        if !simulator.start_frame(frame_time) {
            return Err("frame clock or step count is outside the supported range".to_string());
        }
        let steps = simulator.simulation_steps();
        while simulator.simulate_step() {}

        if let Some(p) = profile_frame.as_mut() {
            p.mark(1);
        }
        simulator.collect_audio_block();
        let (read, queued) = drain_opt_audio(&mut simulator, &mut audio);
        audio_samples += read;
        audio_queued += queued;
        if let Some(p) = profile_frame.as_mut() {
            p.mark(2);
        }
        simulator.end_frame();
        if simulator.audio_input_failed() {
            return Err("audio input rate requires an unsupported resampling span".to_string());
        }

        let produced = simulator.render_audio_block();
        if !options.async_audio {
            let (read, queued) = drain_opt_audio(&mut simulator, &mut audio);
            audio_samples += read;
            audio_queued += queued;
        }
        let _ = produced;
        if let Some(p) = profile_frame.as_mut() {
            p.mark(3);
        }

        engine_time += steps as f64 * simulator.get_timestep();

        let fps = fps_tracker.tick();
        let readout = Readout::from_simulator(&simulator, engine_time)
            .driven(Driven::from(&controls))
            .with_fps(fps);
        history.push(&readout);
        history.update_cam_pressures(&simulator);
        dashboard.schematic.update_pose(&simulator);
        dashboard
            .telemetry
            .advance_cover(readout.dyno, animation_clock.elapsed().as_secs_f64());
        animation_clock = std::time::Instant::now();
        if let Some(p) = profile_frame.as_mut() {
            p.mark(4);
        }
        dashboard.draw(&mut frame, &readout, &history);
        if let Some(p) = profile_frame.as_mut() {
            p.mark(5);
        }

        host.present(&frame);
        dashboard.note_frame_presented();
        if let Some(p) = profile_frame.as_mut() {
            p.mark(6);
        }

        if pace {
            let spent = started.elapsed().as_secs_f64();
            if spent < frame_time {
                std::thread::sleep(std::time::Duration::from_secs_f64(frame_time - spent));
            }
        }

        if let Some(mut sample) = profile_frame {
            sample.mark(7);
            let queue = audio.as_ref().map_or(0, |sink| sink.latency_samples());
            if let Some(profile) = native_profile.as_mut() {
                profile.record(
                    sample,
                    steps,
                    audio_samples - samples_before,
                    audio_queued - queued_before,
                    queue,
                )?;
            }
        }
        if quitting {
            break;
        }
    }

    if let Some(profile) = native_profile.as_mut() {
        profile.flush()?;
    }

    simulator.collect_audio_block();
    let (read, queued) = drain_opt_audio(&mut simulator, &mut audio);
    audio_samples += read;
    audio_queued += queued;

    let elapsed = opened.elapsed().as_secs_f64();
    if frames > 0 && elapsed > 0.0 {
        log(format!(
            "window    {} frames in {:.1} s ({:.1} fps); engine {:.2} s\n",
            frames,
            elapsed,
            frames as f64 / elapsed,
            engine_time,
        ));
    }
    if audio_queued < audio_samples {
        log(format!(
            "audio     {} of {} samples were not queued: the device was not keeping up\n",
            audio_samples - audio_queued,
            audio_samples
        ));
    }
    if let Some(mut audio) = audio {
        audio.close();
    }
    log(format!(
        "rendered {:.2} s of engine time\n",
        simulator.rendered_samples() as f64 / 44_100.0
    ));
    Ok(notes)
}

/// The window. Compiled only on Windows, where the two backends live; on any
/// other target there is nothing to open, and the honest answer is the one
/// function in this file that cannot pretend.
#[cfg(not(windows))]
fn windows_app(_rest: &[String], _width: usize, _height: usize) -> Result<(), String> {
    Err(
        "the window is Windows x64 only; use --headless --frames <n> --out <file.ppm>, \
         which renders the same frames through the same dashboard"
            .to_string(),
    )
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

    // The application ships with the ignition off -- `ignition_module.cpp:15` sets
    // `m_enabled = false` in the constructor -- and `A` is how it is turned on.
    // `build()` turns it on because a headless run has no keyboard to press, so a
    // window puts it back: otherwise the very first `A` would stop the engine.
    simulator.engine.ignition.enabled = false;

    // The version is in the title bar: a screenshot and a bug report then say
    // which build they came from without anyone having to be asked.
    let title = format!("Engine Simulator {}", release_version());
    let window = engine_sim_shell::win32::Window::open(&title, width, height)?;
    let mut host = Win32Host { window };
    let _ = run_session(&mut host, options, simulator, width, height, true)?;
    finish(None)
}

#[cfg(windows)]
fn finish(audio: Option<engine_sim_shell::waveout::WaveOutSink>) -> Result<(), String> {
    if let Some(mut audio) = audio {
        audio.close();
    }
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
    // The first line names the build, because this output is meant to be pasted
    // and the first thing the reader needs is which binary it came from.
    print(&format!("{}\n", version_line()));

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
        dyno_hold: false,
        dyno_rpm: 3500.0,
        gear_count: 6,
        ..Default::default()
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
        let title = format!("Engine Simulator {}", release_version());
        match engine_sim_shell::win32::Window::open(&title, width, height) {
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

/// The control state a run starts in, from the command line.
///
/// `--dyno <rpm>` is two things the control layer has to know: the dyno is engaged
/// and held, and it is held *at that speed* -- otherwise the first frame's sweep
/// would take it to the engine's floor and the number asked for would be ignored.
fn controls_for(options: &Options) -> engine_sim_shell::Controls {
    let mut controls = engine_sim_shell::Controls::new(options.throttle);
    if let Some(rpm) = options.dyno {
        controls.dyno_enabled = true;
        controls.dyno_hold = true;
        controls.dyno_speed = engine_sim_core::units::rpm(rpm);
    }
    controls
}

/// The command line a double-click stands for: the script and the two search
/// paths that sit next to the executable in the zip.
fn beside_the_executable() -> Option<Vec<String>> {
    let executable = std::env::current_exe().ok()?;
    let folder = executable.parent()?;
    beside(folder)
}

/// The same, for a folder given directly, so the rule can be tested without
/// installing anything anywhere.
fn beside(folder: &std::path::Path) -> Option<Vec<String>> {
    let assets = folder.join("assets");
    let script = assets.join("main.mr");
    if !script.is_file() {
        return None;
    }

    let mut arguments = vec![script.to_string_lossy().into_owned()];
    for search in [folder.join("es"), assets] {
        if search.is_dir() {
            arguments.push("--search".to_string());
            arguments.push(search.to_string_lossy().into_owned());
        }
    }
    Some(arguments)
}

/// Cargo requires SemVer. This crate uses numeric build metadata for a fourth
/// public release part: 0.1.5+1 becomes the requested tag/display 0.1.5.1.
fn release_version() -> String {
    env!("CARGO_PKG_VERSION").replace('+', ".")
}

/// `engine-sim-shell 0.1.2 (windows-x86_64)` -- the version is the release tag's,
/// and the target is the one this binary was linked for.
fn version_line() -> String {
    format!(
        "engine-sim-shell {} ({}-{})",
        release_version(),
        std::env::consts::OS,
        std::env::consts::ARCH
    )
}

/// One key and the engine-time window it is held for.
///
/// The window is what makes a headless run more than "some keys are down": the
/// application's start-up sequence is *crank, then let go, then open the
/// throttle*, and a constant key set cannot express it. `S@0:1.5,A@0.4` is that
/// sequence, in the same units `--seconds` is in.
#[derive(Clone, Copy, Debug, PartialEq)]
struct HeldKey {
    key: engine_sim_app::input::Key,
    start: f64,
    end: f64,
}

impl HeldKey {
    fn held_at(&self, engine_time: f64) -> bool {
        engine_time >= self.start && engine_time < self.end
    }

    fn describe(&self) -> String {
        match (self.start, self.end.is_finite()) {
            (0.0, true) => format!("{:?} for {:.2} s", self.key, self.end),
            (0.0, false) => format!("{:?} throughout", self.key),
            (start, true) => format!("{:?} from {:.2} s to {:.2} s", self.key, start, self.end),
            (start, false) => format!("{:?} from {:.2} s on", self.key, start),
        }
    }
}

/// `S@0:1.5,A@0.4,R@1.5:` -- a key, optionally `@<start>:<end>` in seconds.
fn parse_hold(list: &str) -> Result<Vec<HeldKey>, String> {
    let mut schedule = Vec::new();
    for entry in list
        .split(',')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
    {
        let (name, window) = match entry.split_once('@') {
            Some((name, window)) => (name.trim(), Some(window.trim())),
            None => (entry, None),
        };
        let key = parse_key(name)?;

        let (start, end) = match window {
            None => (0.0, f64::INFINITY),
            Some(window) => {
                let (start, end) = match window.split_once(':') {
                    Some((start, end)) => (start.trim(), end.trim()),
                    None => (window, ""),
                };
                let start = if start.is_empty() {
                    0.0
                } else {
                    seconds(start, entry)?
                };
                let end = if end.is_empty() {
                    f64::INFINITY
                } else {
                    seconds(end, entry)?
                };
                if !(start < end) {
                    return Err(format!("--hold: {entry}: the window ends before it starts"));
                }
                (start, end)
            }
        };

        schedule.push(HeldKey { key, start, end });
    }

    if schedule.is_empty() {
        return Err("--hold: no keys".to_string());
    }

    Ok(schedule)
}

fn seconds(text: &str, entry: &str) -> Result<f64, String> {
    text.parse::<f64>()
        .map_err(|_| format!("--hold: {entry}: {text} is not a number of seconds"))
}

/// A key by the name a person would type: a letter, a digit, or one of the
/// application's named keys.
fn parse_key(name: &str) -> Result<engine_sim_app::input::Key, String> {
    use engine_sim_app::input::Key;

    let key = match name.to_ascii_uppercase().as_str() {
        "N1" | "1" => Key::N1,
        "N2" | "2" => Key::N2,
        "N3" | "3" => Key::N3,
        "N4" | "4" => Key::N4,
        "N5" | "5" => Key::N5,
        "F1" => Key::F1,
        "F2" => Key::F2,
        "F3" => Key::F3,
        "ESCAPE" | "ESC" => Key::Escape,
        "RETURN" | "ENTER" => Key::Return,
        "TAB" => Key::Tab,
        "INSERT" => Key::Insert,
        "RIGHT" => Key::Right,
        "UP" => Key::Up,
        "DOWN" => Key::Down,
        "SPACE" => Key::Space,
        "COMMA" | "OEM_COMMA" => Key::OemComma,
        "SHIFT" => Key::Shift,
        "A" => Key::A,
        "B" => Key::B,
        "C" => Key::C,
        "D" => Key::D,
        "E" => Key::E,
        "F" => Key::F,
        "G" => Key::G,
        "H" => Key::H,
        "M" => Key::M,
        "N" => Key::N,
        "Q" => Key::Q,
        "R" => Key::R,
        "S" => Key::S,
        "T" => Key::T,
        "U" => Key::U,
        "V" => Key::V,
        "W" => Key::W,
        "X" => Key::X,
        "Y" => Key::Y,
        "Z" => Key::Z,
        other => return Err(format!("--hold: no key called {other}")),
    };

    Ok(key)
}

#[cfg(test)]
mod tests {
    use super::*;
    mod fixture {
        include!("../../engine-sim-core/fixtures/trx520.rs");
        pub(super) fn simulator() -> Simulator {
            build_simulator()
        }
    }

    #[test]
    fn interactive_default_matches_harness_without_changing_file_render_defaults() {
        let (native, _) = ShellOptions::parse(&[]).unwrap();
        assert_eq!((native.width, native.height), (1280, 800));
        for flags in [
            vec!["--headless", "--frames", "1"],
            vec!["--still", "unused.ppm"],
        ] {
            let args: Vec<_> = flags.into_iter().map(str::to_owned).collect();
            let (file, _) = ShellOptions::parse(&args).unwrap();
            assert_eq!((file.width, file.height), (960, 540));
        }
        let args: Vec<_> = ["--width", "1600", "--height", "1000"]
            .into_iter()
            .map(str::to_owned)
            .collect();
        let (explicit, _) = ShellOptions::parse(&args).unwrap();
        assert_eq!((explicit.width, explicit.height), (1600, 1000));
    }

    #[test]
    fn headless_key_schedule_keeps_updating_after_render_budget_is_spent() {
        let options = Options::default();
        let path = std::env::temp_dir().join(format!(
            "engine-sim-controls-cap-{}.ppm",
            std::process::id()
        ));
        let mut renderer = HeadlessRenderer {
            dashboard: Dashboard::new(128, 96, Colours::default_palette()),
            frame: Framebuffer::new(128, 96),
            history: History::new(8),
            remaining: 1,
            every: false,
            out: path.to_str().unwrap().to_string(),
            written: 0,
            output_error: None,
            held: Some(vec![
                HeldKey {
                    key: engine_sim_app::input::Key::S,
                    start: 0.0,
                    end: 0.05,
                },
                HeldKey {
                    key: engine_sim_app::input::Key::R,
                    start: 0.0,
                    end: 0.05,
                },
            ]),
            controls: controls_for(&options),
            frame_time: 1.0 / 60.0,
            fps: FpsTracker::new(),
            ignored: Vec::new(),
        };
        let mut sim = fixture::simulator();
        renderer.frame(&mut sim, 0.0);
        assert!(renderer.controls.starter_enabled);
        assert_eq!(renderer.controls.target_control, 1.0);
        assert_eq!(renderer.remaining, 0);
        let original = std::fs::read(&path).unwrap();
        renderer.frame(&mut sim, 0.1);
        let after = std::fs::read(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        assert_eq!(after, original, "render budget must still cap image writes");
        assert!(
            !renderer.controls.starter_enabled,
            "render cap must not latch starter"
        );
        assert_eq!(renderer.controls.target_control, 0.0);
        assert_eq!(renderer.controls.control, 0.25);
        assert_eq!(renderer.written, 1);
        assert!(original.starts_with(b"P6"));

        // A failed output must neither count as written nor stop input releases.
        // Once the destination is repaired there is still no retry: preserve the
        // first error rather than silently producing a partial image sequence.
        std::fs::create_dir(&path).unwrap();
        renderer.remaining = 2;
        renderer.frame(&mut sim, 0.0);
        assert!(renderer.controls.starter_enabled);
        assert_eq!(renderer.written, 1);
        assert_eq!(renderer.remaining, 2);
        let error = renderer.output_error.clone().expect("image error captured");
        std::fs::remove_dir(&path).unwrap();
        renderer.frame(&mut sim, 0.1);
        assert!(!renderer.controls.starter_enabled);
        assert_eq!(renderer.controls.target_control, 0.0);
        assert_eq!(renderer.output_error.as_ref(), Some(&error));
        assert_eq!(renderer.written, 1);
        assert!(!path.exists(), "image writes stop after the first failure");
    }

    /// A double-click finds the script the zip ships, and nothing else.
    #[test]
    fn a_double_click_opens_the_script_beside_the_executable() {
        let folder = std::env::temp_dir().join(format!("engine-sim-shell-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        assert_eq!(beside(&folder), None, "no assets folder, nothing to open");

        std::fs::create_dir_all(folder.join("assets")).unwrap();
        assert_eq!(
            beside(&folder),
            None,
            "an empty assets folder is not a script"
        );

        std::fs::write(folder.join("assets").join("main.mr"), "").unwrap();
        let arguments = beside(&folder).expect("the script is there");
        assert!(arguments[0].ends_with("main.mr"));
        assert_eq!(arguments[1], "--search");
        assert!(arguments[2].ends_with("assets"));
        assert_eq!(
            arguments.len(),
            3,
            "no `es` folder means no second search path"
        );

        std::fs::create_dir_all(folder.join("es")).unwrap();
        std::fs::write(folder.join("es").join("engine_sim.mr"), "").unwrap();
        let arguments = beside(&folder).expect("still there");
        assert_eq!(arguments.len(), 5, "the script tree, then the assets");
        assert!(arguments[4].ends_with("assets"));

        std::fs::remove_dir_all(&folder).unwrap();
    }

    /// The public version derives from Cargo, including fourth-part rebuilds.
    #[test]
    fn the_version_is_the_crates() {
        let line = version_line();
        assert_eq!(
            release_version(),
            env!("CARGO_PKG_VERSION").replace('+', ".")
        );
        assert!(!release_version().contains('+'));
        assert_eq!(
            line,
            format!(
                "engine-sim-shell {} ({}-{})",
                release_version(),
                std::env::consts::OS,
                std::env::consts::ARCH
            )
        );
        assert!(line.starts_with(&format!("engine-sim-shell {} ", release_version())));
    }

    /// A bare key is held from the first frame to the last, which is what
    /// `--hold S,A` has always meant.
    #[test]
    fn a_bare_key_is_held_throughout() {
        let schedule = parse_hold("S,A").unwrap();
        assert_eq!(schedule.len(), 2);
        for slot in &schedule {
            assert!(slot.held_at(0.0));
            assert!(slot.held_at(1e6));
        }
        assert_eq!(schedule[0].describe(), "S throughout");
    }

    /// A window is engine time, half-open, so two consecutive windows do not
    /// both hold their key on the frame where they meet.
    #[test]
    fn a_window_is_engine_time_and_half_open() {
        let schedule = parse_hold("S@0:1.5,R@1.5:").unwrap();
        assert!(schedule[0].held_at(0.0));
        assert!(schedule[0].held_at(1.49));
        assert!(!schedule[0].held_at(1.5));
        assert!(!schedule[1].held_at(1.49));
        assert!(schedule[1].held_at(1.5));
        assert_eq!(schedule[0].describe(), "S for 1.50 s");
        assert_eq!(schedule[1].describe(), "R from 1.50 s on");
    }

    /// `@1.5` alone is `@1.5:`, because the thing a run wants to say is "after
    /// the engine has started", not "for no time at all".
    #[test]
    fn an_open_start_and_an_open_end_both_parse() {
        let schedule = parse_hold("A@0.5").unwrap();
        assert_eq!(schedule[0].start, 0.5);
        assert!(schedule[0].end.is_infinite());

        let schedule = parse_hold("T@:0.25").unwrap();
        assert_eq!(schedule[0].start, 0.0);
        assert_eq!(schedule[0].end, 0.25);
        assert_eq!(schedule[0].describe(), "T for 0.25 s");
    }

    #[test]
    fn unrepresentable_frame_dimensions_are_rejected_before_rendering() {
        for (width, height) in [
            (usize::MAX, 64),
            (64, usize::MAX),
            (i32::MAX as usize + 1, 64),
            (64, i32::MAX as usize + 1),
            (i32::MAX as usize, i32::MAX as usize),
        ] {
            let arguments = vec![
                "--width".to_string(),
                width.to_string(),
                "--height".to_string(),
                height.to_string(),
                "--still".to_string(),
                "unused.ppm".to_string(),
            ];
            assert!(
                ShellOptions::parse(&arguments).is_err(),
                "accepted {width}x{height}"
            );
        }
        assert!(ShellOptions::parse(&[
            "--width".into(),
            "1920".into(),
            "--height".into(),
            "1080".into()
        ])
        .is_ok());
    }

    /// A schedule that cannot be run is refused when it is parsed, not silently
    /// turned into a different run.
    #[test]
    fn an_impossible_schedule_is_an_error() {
        assert!(parse_hold("S@2:1").is_err(), "ends before it starts");
        assert!(parse_hold("S@1:1").is_err(), "an empty window");
        assert!(parse_hold("S@none").is_err(), "not a number");
        assert!(parse_hold("").is_err(), "no keys");
        assert!(
            parse_hold("S,,").unwrap().len() == 1,
            "empty entries are skipped"
        );
        assert!(parse_hold("NOTAKEY").is_err(), "no such key");
    }

    struct FakeAudio {
        accept_limit: usize,
        closed: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    }

    impl engine_sim_cli::AudioSink for FakeAudio {
        fn write(&mut self, samples: &[i16]) -> usize {
            samples.len().min(self.accept_limit)
        }
        fn latency_samples(&self) -> usize {
            0
        }
        fn close(&mut self) {
            self.closed
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
    }

    struct ScriptedHost {
        client: (usize, usize),
        frames_left: usize,
        keys_seq: std::collections::VecDeque<Vec<engine_sim_app::input::Key>>,
        pointer_seq: std::collections::VecDeque<engine_sim_shell::telemetry::Pointer>,
        pick_result: Option<Result<Option<String>, String>>,
        audio_ok: bool,
        audio_accept: usize,
        audio_opens: usize,
        audio_closes: std::sync::Arc<std::sync::atomic::AtomicUsize>,
        presented: usize,
        errors: Vec<String>,
        blocked: usize,
    }

    impl ScriptedHost {
        fn new(frames: usize) -> Self {
            Self {
                client: (960, 540),
                frames_left: frames,
                keys_seq: Default::default(),
                pointer_seq: Default::default(),
                pick_result: None,
                audio_ok: true,
                audio_accept: usize::MAX,
                audio_opens: 0,
                audio_closes: std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0)),
                presented: 0,
                errors: Vec::new(),
                blocked: 0,
            }
        }
    }

    impl ShellHost for ScriptedHost {
        fn client_size(&self) -> (usize, usize) {
            self.client
        }
        fn open_audio(
            &mut self,
            _sample_rate: u32,
        ) -> Result<Box<dyn engine_sim_cli::AudioSink>, String> {
            self.audio_opens += 1;
            if self.audio_ok {
                Ok(Box::new(FakeAudio {
                    accept_limit: self.audio_accept,
                    closed: std::sync::Arc::clone(&self.audio_closes),
                }))
            } else {
                Err("no audio device".to_string())
            }
        }
        fn pump(&mut self) -> bool {
            if self.frames_left == 0 {
                false
            } else {
                self.frames_left -= 1;
                true
            }
        }
        fn keys(&mut self) -> Vec<engine_sim_app::input::Key> {
            self.keys_seq.pop_front().unwrap_or_default()
        }
        fn input_dashboard(
            &mut self,
            dashboard: &mut Dashboard,
        ) -> Vec<engine_sim_app::input::Key> {
            let p = self.pointer_seq.pop_front().unwrap_or_default();
            dashboard.telemetry.input(p)
        }
        fn block_input_until_release(&mut self) {
            self.blocked += 1;
        }
        fn choose_engine(&mut self) -> Result<Option<String>, String> {
            self.pick_result.take().unwrap_or(Ok(None))
        }
        fn show_load_error(&mut self, message: &str) {
            self.errors.push(message.to_string());
        }
        fn present(&mut self, _frame: &Framebuffer) {
            self.presented += 1;
        }
    }

    #[test]
    fn interactive_session_reports_dpi_audio_shortfall_and_quit() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let script = root.join("assets/main.mr");
        let (options, sim) = if script.is_file() {
            let mut opts = Options::parse(vec![
                script.to_string_lossy().into_owned(),
                "--search".into(),
                root.join("es").to_string_lossy().into_owned(),
                "--search".into(),
                root.join("assets").to_string_lossy().into_owned(),
            ])
            .unwrap();
            opts.fps = 60.0;
            let mut program = load(&opts, &search_paths(&opts)).unwrap();
            let sim = build(&mut program, &opts).unwrap();
            (opts, sim)
        } else {
            let mut opts = Options::parse(vec!["assets/main.mr".into()]).unwrap();
            opts.fps = 60.0;
            (opts, fixture::simulator())
        };
        let mut host = ScriptedHost::new(6);
        host.client = (800, 500);
        host.audio_accept = 0;
        host.keys_seq.push_back(vec![]);
        host.keys_seq.push_back(vec![]);
        host.keys_seq
            .push_back(vec![engine_sim_app::input::Key::Escape]);
        let notes = run_session(&mut host, options, sim, 960, 540, false).unwrap();
        assert_eq!(host.presented, 3);
        assert_eq!(
            host.audio_closes.load(std::sync::atomic::Ordering::Relaxed),
            1
        );
        assert!(notes.iter().any(|n| n.contains("800x500, not 960x540")));
        if script.is_file() {
            assert!(notes.iter().any(|n| n.contains("not keeping up")));
        }
        assert!(notes.iter().any(|n| n.contains("rendered ")));
    }

    #[test]
    fn interactive_session_preserves_state_on_failed_reload_and_reloads_cleanly() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let script = root.join("assets/main.mr");
        if !script.is_file() {
            return;
        }
        let args = vec![
            script.to_string_lossy().into_owned(),
            "--search".into(),
            root.join("es").to_string_lossy().into_owned(),
            "--search".into(),
            root.join("assets").to_string_lossy().into_owned(),
        ];
        let mut options = Options::parse(args.clone()).unwrap();
        options.fps = 60.0;
        let mut program = load(&options, &search_paths(&options)).unwrap();
        let sim = build(&mut program, &options).unwrap();

        let mut host = ScriptedHost::new(3);
        let mut click = engine_sim_shell::telemetry::Pointer::default();
        click.x = 1100;
        click.y = 85;
        click.pressed = true;
        click.down = true;
        host.pointer_seq.push_back(click);
        host.pick_result = Some(Ok(Some("/nonexistent/missing_engine.mr".to_string())));

        let notes = run_session(&mut host, options, sim, 960, 540, false).unwrap();
        assert_eq!(host.errors.len(), 1);
        assert!(notes.iter().any(|n| n.contains("engine load failed:")));
        assert_eq!(host.presented, 2);

        let mut options2 = Options::parse(args).unwrap();
        options2.fps = 60.0;
        let mut program2 = load(&options2, &search_paths(&options2)).unwrap();
        let sim2 = build(&mut program2, &options2).unwrap();
        let mut host2 = ScriptedHost::new(3);
        host2.pointer_seq.push_back(click);
        host2.pick_result = Some(Ok(Some(script.to_string_lossy().into_owned())));
        let notes2 = run_session(&mut host2, options2, sim2, 960, 540, false).unwrap();
        assert!(host2.errors.is_empty());
        assert_eq!(host2.audio_opens, 2);
        assert_eq!(
            host2
                .audio_closes
                .load(std::sync::atomic::Ordering::Relaxed),
            2
        );
        assert!(notes2.iter().any(|n| n.contains("loaded    ")));
    }
}
