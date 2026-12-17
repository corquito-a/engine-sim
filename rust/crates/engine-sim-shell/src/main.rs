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

enum PreflightAction {
    Version,
    Help,
}

fn shell_flag_takes_value(flag: &str) -> bool {
    matches!(
        flag,
        "--width" | "--height" | "--still" | "--hold" | "--frames" | "--out"
    )
}

fn is_ascii_digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

fn preflight_action(arguments: &[String]) -> Option<PreflightAction> {
    let mut iter = arguments.iter().peekable();
    while let Some(argument) = iter.next() {
        let (flag, inline) = match argument.split_once('=') {
            Some((flag, value)) => (flag, Some(value)),
            None => (argument.as_str(), None),
        };
        if inline.is_none() {
            if flag == "--text" {
                if iter.peek().is_some_and(|next| is_ascii_digits(next)) {
                    iter.next();
                }
                continue;
            }
            if shell_flag_takes_value(flag) || engine_sim_cli::flag_takes_value(flag) {
                iter.next();
                continue;
            }
        }
        match argument.as_str() {
            "--version" | "-V" => return Some(PreflightAction::Version),
            "--help" | "-h" => return Some(PreflightAction::Help),
            _ => {}
        }
    }
    None
}

fn cli_has_flag(arguments: &[String], target: &str) -> bool {
    let mut iter = arguments.iter();
    while let Some(argument) = iter.next() {
        if argument == target {
            return true;
        }
        if !argument.contains('=') && engine_sim_cli::flag_takes_value(argument) {
            iter.next();
        }
    }
    false
}

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();

    // Before anything else, and before `--help`: "which build is this?" is the
    // first question a pasted bug report has to answer, and the answer is cheap.
    match preflight_action(&arguments) {
        Some(PreflightAction::Version) => {
            print(&format!("{}\n", version_line()));
            return ExitCode::SUCCESS;
        }
        Some(PreflightAction::Help) => {
            print(&SHELL_USAGE.to_string());
            print(&engine_sim_cli::usage("engine-sim-cli"));
            return ExitCode::SUCCESS;
        }
        None => {}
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
        let mut width: Option<usize> = None;
        let mut height: Option<usize> = None;
        let mut shell = Self::default();
        let mut rest = Vec::new();
        let mut iter = arguments.iter().peekable();

        while let Some(argument) = iter.next() {
            let (flag, inline) = match argument.split_once('=') {
                Some((flag, value)) => (flag, Some(value)),
                None => (argument.as_str(), None),
            };
            let mut value = |name: &str| -> Result<String, String> {
                match inline {
                    Some(value) => Ok(value.to_string()),
                    None => iter
                        .next()
                        .cloned()
                        .ok_or_else(|| format!("{name} needs a value")),
                }
            };

            match flag {
                "--width" => {
                    width = Some(
                        value("--width")?
                            .parse()
                            .map_err(|e| format!("--width: {e}"))?,
                    );
                }
                "--height" => {
                    height = Some(
                        value("--height")?
                            .parse()
                            .map_err(|e| format!("--height: {e}"))?,
                    );
                }
                "--still" => shell.still = Some(value("--still")?),
                "--text" => {
                    // The columns are optional: `--text` alone means 120.
                    let columns = match inline {
                        Some(raw) => {
                            Some(raw.parse::<usize>().map_err(|e| format!("--text: {e}"))?)
                        }
                        None if iter.peek().is_some_and(|next| is_ascii_digits(next)) => {
                            let raw = iter.next().expect("peeked");
                            Some(raw.parse::<usize>().map_err(|e| format!("--text: {e}"))?)
                        }
                        None => None,
                    };
                    shell.text = Some(columns.unwrap_or(120));
                }
                "--headless" => {
                    if inline.is_some() {
                        return Err("--headless does not take a value".to_string());
                    }
                    shell.headless = true;
                }
                "--selftest" => {
                    if inline.is_some() {
                        return Err("--selftest does not take a value".to_string());
                    }
                    shell.selftest = true;
                }
                "--hold" => shell.hold = Some(parse_hold(&value("--hold")?)?),
                "--frames" => {
                    shell.frames = value("--frames")?
                        .parse()
                        .map_err(|e| format!("--frames: {e}"))?;
                }
                "--out" => shell.out = Some(value("--out")?),
                "--every" => {
                    if inline.is_some() {
                        return Err("--every does not take a value".to_string());
                    }
                    shell.every = true;
                }
                _ => {
                    rest.push(argument.to_string());
                    if inline.is_none() && engine_sim_cli::flag_takes_value(flag) {
                        if let Some(next) = iter.next() {
                            rest.push(next.to_string());
                        }
                    }
                }
            }
        }

        // Preserve existing file-render defaults and golden outputs. Only the
        // interactive launch changes to the F1 canvas's readable native size.
        let file_render = shell.headless || shell.still.is_some();
        shell.width = width.unwrap_or(if file_render { 960 } else { 1280 });
        shell.height = height.unwrap_or(if file_render { 540 } else { 800 });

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
    if cli_has_flag(&rest, "--app-state") {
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
        starter_seconds: options.starter_seconds,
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
    // without `--dyno`, and if a sweep reaches redline it disengages before exit
    // leaving captured peaks in `renderer.history`.
    let dyno_rpm = engine_sim_core::units::to_rpm(renderer.controls.dyno_speed);
    let dyno = if renderer.controls.dyno_enabled {
        if renderer.controls.dyno_hold {
            DynoState::Held(dyno_rpm)
        } else {
            DynoState::Sweeping(dyno_rpm)
        }
    } else if let (
        Some((peak_torque_nm, peak_torque_rpm)),
        Some((peak_power_kw, peak_power_rpm)),
    ) = renderer.history.dyno_peaks()
    {
        DynoState::Swept {
            peak_torque_nm,
            peak_torque_rpm,
            peak_power_kw,
            peak_power_rpm,
        }
    } else {
        DynoState::Off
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
    starter_seconds: f64,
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
        } else {
            // Without `--hold`, `engine_sim_cli::simulate` drives the CLI starter
            // window; keep `controls.starter_enabled` synchronized so the readout
            // reflects when the starter stops spinning.
            self.controls.starter_enabled = engine_time < self.starter_seconds;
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
        self.history.push_with_dt(&readout, self.frame_time);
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
    fn pump_with(&mut self, _on_modal_tick: &mut dyn FnMut()) -> bool {
        self.pump()
    }
    fn frame_surface(
        &self,
    ) -> Option<std::rc::Rc<std::cell::RefCell<dyn engine_sim_shell::FrameSurface>>> {
        None
    }
    fn keys(&mut self) -> Vec<engine_sim_app::input::Key>;
    fn input_dashboard(&mut self, dashboard: &mut Dashboard) -> Vec<engine_sim_app::input::Key>;
    fn block_input_until_release(&mut self);
    fn choose_engine(&mut self) -> Result<Option<String>, String>;
    fn show_load_error(&mut self, message: &str);
    fn present(&mut self, frame: &Framebuffer);
}

#[cfg(windows)]
struct Win32Host {
    window: std::rc::Rc<std::cell::RefCell<engine_sim_shell::win32::Window>>,
}

#[cfg(windows)]
impl ShellHost for Win32Host {
    fn client_size(&self) -> (usize, usize) {
        self.window.borrow().client_size()
    }

    fn supports_resize(&self) -> bool {
        true
    }

    fn resize(&mut self, width: usize, height: usize) -> Result<(), String> {
        self.window.borrow_mut().resize(width, height)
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
        self.window.borrow_mut().pump()
    }

    fn pump_with(&mut self, on_modal_tick: &mut dyn FnMut()) -> bool {
        engine_sim_shell::win32::Window::pump_shared(&self.window, on_modal_tick)
    }

    fn frame_surface(
        &self,
    ) -> Option<std::rc::Rc<std::cell::RefCell<dyn engine_sim_shell::FrameSurface>>> {
        let surface = std::rc::Rc::clone(&self.window);
        Some(surface)
    }

    fn keys(&mut self) -> Vec<engine_sim_app::input::Key> {
        self.window.borrow_mut().keys()
    }

    fn input_dashboard(&mut self, dashboard: &mut Dashboard) -> Vec<engine_sim_app::input::Key> {
        let pointer = self.window.borrow_mut().pointer_pixels();
        dashboard.input(pointer)
    }

    fn block_input_until_release(&mut self) {
        self.window.borrow_mut().block_input_until_release();
    }

    fn choose_engine(&mut self) -> Result<Option<String>, String> {
        self.window.borrow_mut().choose_engine()
    }

    fn show_load_error(&mut self, message: &str) {
        self.window.borrow_mut().show_load_error(message);
    }

    fn present(&mut self, frame: &Framebuffer) {
        self.window.borrow_mut().present(frame);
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
    options: Options,
    mut simulator: Simulator,
    width: usize,
    height: usize,
    pace: bool,
) -> Result<Vec<String>, String> {
    struct Session {
        simulator: Simulator,
        options: Options,
        controls: engine_sim_shell::Controls,
        dashboard: Dashboard,
        frame: Framebuffer,
        history: History,
        audio: Option<Box<dyn engine_sim_cli::AudioSink>>,
        engine_time: f64,
        frames: usize,
        animation_clock: std::time::Instant,
        fps_tracker: FpsTracker,
        audio_samples: usize,
        audio_queued: usize,
        reported: Vec<engine_sim_shell::controls::Ignored>,
        notes: Vec<String>,
        frame_time: f64,
        pace: bool,
    }

    impl Session {
        fn log(&mut self, msg: String) {
            print(&msg);
            self.notes.push(msg);
        }

        fn step_and_draw(
            &mut self,
            held: &[engine_sim_app::input::Key],
            mut profile_frame: Option<&mut native_profile::FrameProfile>,
        ) -> Result<(bool, usize), String> {
            let ignored = engine_sim_shell::controls::apply(
                &mut self.controls,
                held,
                &mut self.simulator,
                self.frame_time,
            );
            let mut quitting = false;
            for item in ignored {
                if item.action == engine_sim_app::input::Action::Quit {
                    quitting = true;
                    continue;
                }
                if !self.reported.iter().any(|seen| seen.key == item.key) {
                    self.log(format!(
                        "note: {:?} is bound to {:?}, which this shell does not do\n",
                        item.key, item.action
                    ));
                    self.reported.push(item);
                }
            }

            if let Some(p) = profile_frame.as_deref_mut() {
                p.mark(0);
            }
            if !self.simulator.start_frame(self.frame_time) {
                let msg = "frame clock or step count is outside the supported range";
                return Err(msg.to_string());
            }
            let steps = self.simulator.simulation_steps();
            while self.simulator.simulate_step() {}

            if let Some(p) = profile_frame.as_deref_mut() {
                p.mark(1);
            }
            self.simulator.collect_audio_block();
            let (read, queued) = drain_opt_audio(&mut self.simulator, &mut self.audio);
            self.audio_samples += read;
            self.audio_queued += queued;
            if let Some(p) = profile_frame.as_deref_mut() {
                p.mark(2);
            }
            self.simulator.end_frame();
            if self.simulator.audio_input_failed() {
                let msg = "audio input rate requires an unsupported resampling span";
                return Err(msg.to_string());
            }

            let produced = self.simulator.render_audio_block();
            if !self.options.async_audio {
                let (read, queued) = drain_opt_audio(&mut self.simulator, &mut self.audio);
                self.audio_samples += read;
                self.audio_queued += queued;
            }
            let _ = produced;
            if let Some(p) = profile_frame.as_deref_mut() {
                p.mark(3);
            }

            self.engine_time += steps as f64 * self.simulator.get_timestep();

            let elapsed = self.animation_clock.elapsed().as_secs_f64();
            let rc_dt = if self.pace {
                elapsed.clamp(0.0, 0.25)
            } else {
                self.frame_time
            };
            let fps = self.fps_tracker.tick();
            let readout = Readout::from_simulator(&self.simulator, self.engine_time)
                .driven(Driven::from(&self.controls))
                .with_fps(fps);
            self.history.push_with_dt(&readout, rc_dt);
            self.history.update_cam_pressures(&self.simulator);
            self.dashboard.schematic.update_pose(&self.simulator);
            let telemetry = &mut self.dashboard.telemetry;
            telemetry.advance_cover(readout.dyno, elapsed);
            self.animation_clock = std::time::Instant::now();
            if let Some(p) = profile_frame.as_deref_mut() {
                p.mark(4);
            }
            let dashboard = &mut self.dashboard;
            dashboard.draw(&mut self.frame, &readout, &self.history);
            if let Some(p) = profile_frame.as_deref_mut() {
                p.mark(5);
            }

            Ok((quitting, steps))
        }
    }

    let mut notes = Vec::new();
    if !host.supports_resize() {
        let (client_width, client_height) = host.client_size();
        if (client_width, client_height) != (width, height) {
            let msg = format!(
                "window    client area is {client_width}x{client_height}, not {width}x{height}: \
                 the dashboard is cropped to what fits\n"
            );
            print(&msg);
            notes.push(msg);
        }
    }

    let audio = match host.open_audio(44_100) {
        Ok(sink) => Some(sink),
        Err(error) => {
            let msg = format!("no sound card: {error}\n");
            print(&msg);
            notes.push(msg);
            None
        }
    };

    if host.configure_rolling_road() && options.dyno.is_none() {
        simulator
            .configure_rolling_road(engine_sim_core::rolling_road::RollingRoadConfig::default())?;
    }

    let colours = Colours::default_palette();
    let dashboard = Dashboard::new(width, height, colours)
        .with_engine(&simulator)
        .with_engine_name(&options.script);
    let frame = Framebuffer::new(width, height);
    let history = History::for_dashboard(options.fps);
    let controls = controls_for(&options);

    if let Some(gear) = options.gear {
        simulator.change_gear(gear as i32 - 1);
    }

    let frame_time = 1.0 / options.fps;
    let opened = std::time::Instant::now();
    let mut session = Session {
        simulator,
        options,
        controls,
        dashboard,
        frame,
        history,
        audio,
        engine_time: 0.0,
        frames: 0,
        animation_clock: std::time::Instant::now(),
        fps_tracker: FpsTracker::new(),
        audio_samples: 0,
        audio_queued: 0,
        reported: Vec::new(),
        notes,
        frame_time,
        pace,
    };
    let mut native_profile = native_profile::NativeProfile::from_env()?;
    let surface = host.frame_surface();

    loop {
        if native_profile.as_ref().is_some_and(|p| p.finished()) {
            break;
        }
        let mut started = std::time::Instant::now();
        let mut profile_frame = native_profile.as_ref().map(|p| p.begin(started));
        let mut samples_before = session.audio_samples;
        let mut queued_before = session.audio_queued;

        let mut modal_ticks = 0usize;
        let mut modal_error: Option<String> = None;
        let running = {
            let mut on_modal_tick = || {
                if modal_error.is_some() {
                    return;
                }
                modal_ticks += 1;
                if let Some(surface) = &surface {
                    let (client_width, client_height) = surface.borrow().client_size();
                    let cur_size = (session.frame.width(), session.frame.height());
                    if client_width >= 64
                        && client_height >= 64
                        && (client_width, client_height) != cur_size
                    {
                        let res = surface.borrow_mut().resize(client_width, client_height);
                        if let Err(err) = res {
                            modal_error = Some(err);
                            return;
                        }
                        session.frame = Framebuffer::new(client_width, client_height);
                        session.dashboard.resize(client_width, client_height);
                    }
                }
                session.frames += 1;
                match session.step_and_draw(&[], None) {
                    Ok(_) => {
                        if let Some(surface) = &surface {
                            surface.borrow_mut().present(&session.frame);
                            session.dashboard.note_frame_presented();
                        }
                    }
                    Err(err) => modal_error = Some(err),
                }
            };
            host.pump_with(&mut on_modal_tick)
        };
        if let Some(err) = modal_error {
            return Err(err);
        }
        if !running {
            break;
        }

        let mut resized_after_modal = false;
        if host.supports_resize() {
            let (client_width, client_height) = host.client_size();
            let cur_size = (session.frame.width(), session.frame.height());
            if client_width >= 64
                && client_height >= 64
                && (client_width, client_height) != cur_size
            {
                host.resize(client_width, client_height)?;
                session.frame = Framebuffer::new(client_width, client_height);
                session.dashboard.resize(client_width, client_height);
                resized_after_modal = true;
            }
        }
        if modal_ticks > 0 {
            if !resized_after_modal {
                continue;
            }
            started = std::time::Instant::now();
            profile_frame = native_profile.as_ref().map(|p| p.begin(started));
            samples_before = session.audio_samples;
            queued_before = session.audio_queued;
        }
        session.frames += 1;

        let mut held = host.keys();
        for key in host.input_dashboard(&mut session.dashboard) {
            if !held.contains(&key) {
                held.push(key);
            }
        }
        if let Some(action) = session.dashboard.telemetry.take_dyno_action() {
            session.history.apply_dyno_action(action);
        }
        let experiment_request = session.dashboard.telemetry.take_experiment_request();
        let browse = session.dashboard.telemetry.take_load_request();
        let recent = session.dashboard.telemetry.take_recent_request();
        if browse || recent.is_some() || experiment_request.is_some() {
            // Pause at a frame boundary. No pending mouse/key edge is reused
            // after the modal picker. A failed candidate never replaces state.
            session.simulator.set_starter_enabled(false);
            session.controls.starter_enabled = false;
            session.dashboard.telemetry.cancel_pointer();
            let selected = if experiment_request.is_some() {
                Ok(Some(session.options.script.clone()))
            } else if let Some(path) = recent {
                host.block_input_until_release();
                Ok(Some(path))
            } else {
                host.choose_engine()
            };
            let applied = session.dashboard.telemetry.applied_experiments;
            let experiments = experiment_request.unwrap_or(applied);
            match selected {
                Ok(Some(path)) => match engine_sim_shell::engine_loader::prepare_experiment(
                    &path,
                    &session.options,
                    experiments.corrected_delay,
                ) {
                    Ok(mut prepared) => {
                        if host.configure_rolling_road() && prepared.options.dyno.is_none() {
                            if let Err(error) = prepared.simulator.configure_rolling_road(
                                engine_sim_core::rolling_road::RollingRoadConfig::default(),
                            ) {
                                let msg = format!("cannot configure rolling road: {error}\n");
                                session.log(msg);
                                host.show_load_error(&error);
                                session.animation_clock = std::time::Instant::now();
                                session.fps_tracker.last = None;
                                continue;
                            }
                        }
                        if let Some(mut old) = session.audio.take() {
                            old.close();
                        }
                        session.dashboard.telemetry.applied_experiments = experiments;
                        session.simulator = prepared.simulator;
                        session.options = prepared.options;
                        session.controls = controls_for(&session.options);
                        session.history = History::for_dashboard(session.options.fps);
                        session.engine_time = 0.;
                        session.fps_tracker = FpsTracker::new();
                        let dashboard = session.dashboard;
                        session.dashboard = dashboard
                            .with_engine(&session.simulator)
                            .with_engine_name(&session.options.script);
                        session.dashboard.telemetry.advance_cover(false, 1.);
                        session.audio = match host.open_audio(44_100) {
                            Ok(sink) => Some(sink),
                            Err(error) => {
                                session.log(format!("no sound card after reload: {error}\n"));
                                None
                            }
                        };
                        let script = session.options.script.clone();
                        let msg = format!("loaded    {script} (ignition off, neutral)\n");
                        session.log(msg);
                    }
                    Err(error) => {
                        session.log(format!("engine load failed: {error}\n"));
                        host.show_load_error(&error);
                    }
                },
                Ok(None) => {}
                Err(error) => {
                    session.log(format!("engine picker failed: {error}\n"));
                    host.show_load_error(&error);
                }
            }
            session.animation_clock = std::time::Instant::now();
            session.fps_tracker.last = None;
            continue;
        }

        let (quitting, steps) = session.step_and_draw(&held, profile_frame.as_mut())?;
        host.present(&session.frame);
        session.dashboard.note_frame_presented();
        if let Some(p) = profile_frame.as_mut() {
            p.mark(6);
        }

        if pace && !quitting {
            let spent = started.elapsed().as_secs_f64();
            if spent < session.frame_time {
                let remain = std::time::Duration::from_secs_f64(session.frame_time - spent);
                std::thread::sleep(remain);
            }
        }

        if let Some(mut sample) = profile_frame {
            sample.mark(7);
            let audio = session.audio.as_ref();
            let queue = audio.map_or(0, |sink| sink.latency_samples());
            if let Some(profile) = native_profile.as_mut() {
                profile.record(
                    sample,
                    steps,
                    session.audio_samples - samples_before,
                    session.audio_queued - queued_before,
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

    session.simulator.collect_audio_block();
    let (read, queued) = drain_opt_audio(&mut session.simulator, &mut session.audio);
    session.audio_samples += read;
    session.audio_queued += queued;

    let elapsed = opened.elapsed().as_secs_f64();
    if session.frames > 0 && elapsed > 0.0 {
        session.log(format!(
            "window    {} frames in {:.1} s ({:.1} fps); engine {:.2} s\n",
            session.frames,
            elapsed,
            session.frames as f64 / elapsed,
            session.engine_time,
        ));
    }
    if session.audio_queued < session.audio_samples {
        session.log(format!(
            "audio     {} of {} samples were not queued: the device was not keeping up\n",
            session.audio_samples - session.audio_queued,
            session.audio_samples
        ));
    }
    if let Some(mut audio) = session.audio.take() {
        audio.close();
    }
    let rendered = session.simulator.rendered_samples() as f64 / 44_100.0;
    session.log(format!("rendered {rendered:.2} s of engine time\n"));
    Ok(session.notes)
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
    let win = engine_sim_shell::win32::Window::open(&title, width, height)?;
    let window = std::rc::Rc::new(std::cell::RefCell::new(win));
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
    controls.starter_enabled = options.starter_seconds > 0.0;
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
            starter_seconds: options.starter_seconds,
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

    #[test]
    fn headless_without_hold_tracks_cli_starter_state_in_readout() {
        let mut options = Options::default();
        options.starter_seconds = 1.0;
        let filename = format!("engine-sim-headless-starter-{}.ppm", std::process::id());
        let path = std::env::temp_dir().join(filename);
        let mut renderer = HeadlessRenderer {
            dashboard: Dashboard::new(128, 96, Colours::default_palette()),
            frame: Framebuffer::new(128, 96),
            history: History::new(8),
            remaining: 4,
            every: false,
            out: path.to_str().unwrap().to_string(),
            written: 0,
            output_error: None,
            held: None,
            controls: controls_for(&options),
            starter_seconds: options.starter_seconds,
            frame_time: 1.0 / 60.0,
            fps: FpsTracker::new(),
            ignored: Vec::new(),
        };
        let mut sim = fixture::simulator();
        assert!(renderer.controls.starter_enabled);
        renderer.frame(&mut sim, 0.25);
        assert!(renderer.controls.starter_enabled);
        renderer.frame(&mut sim, 1.0);
        assert!(!renderer.controls.starter_enabled);
        let _ = std::fs::remove_file(&path);

        let mut no_starter = Options::default();
        no_starter.starter_seconds = 0.0;
        assert!(!controls_for(&no_starter).starter_enabled);
    }

    #[test]
    fn interactive_session_skips_rolling_road_when_explicit_dyno_requested() {
        struct RollingRoadHost {
            inner: ScriptedHost,
            rolling_road: bool,
        }
        impl ShellHost for RollingRoadHost {
            fn client_size(&self) -> (usize, usize) {
                self.inner.client_size()
            }
            fn configure_rolling_road(&self) -> bool {
                self.rolling_road
            }
            fn open_audio(
                &mut self,
                sample_rate: u32,
            ) -> Result<Box<dyn engine_sim_cli::AudioSink>, String> {
                self.inner.open_audio(sample_rate)
            }
            fn pump(&mut self) -> bool {
                self.inner.pump()
            }
            fn keys(&mut self) -> Vec<engine_sim_app::input::Key> {
                self.inner.keys()
            }
            fn input_dashboard(
                &mut self,
                dashboard: &mut Dashboard,
            ) -> Vec<engine_sim_app::input::Key> {
                self.inner.input_dashboard(dashboard)
            }
            fn block_input_until_release(&mut self) {
                self.inner.block_input_until_release();
            }
            fn choose_engine(&mut self) -> Result<Option<String>, String> {
                self.inner.choose_engine()
            }
            fn show_load_error(&mut self, message: &str) {
                self.inner.show_load_error(message);
            }
            fn present(&mut self, frame: &Framebuffer) {
                self.inner.present(frame);
            }
        }

        let args = ["assets/main.mr", "--dyno", "3000"].map(String::from);
        let mut opts = Options::parse(args.to_vec()).unwrap();
        opts.fps = 60.0;
        let sim = fixture::simulator();
        assert!(!sim.rolling_road_configured());
        let mut host = RollingRoadHost {
            inner: ScriptedHost::new(2),
            rolling_road: true,
        };
        let notes = run_session(&mut host, opts, sim, 960, 540, false).unwrap();
        assert_eq!(host.inner.presented, 2);
        assert!(notes.iter().any(|n| n.contains("rendered ")));
    }

    #[test]
    fn interactive_session_modal_pump_tick_resizes_and_presents_live() {
        use engine_sim_shell::FrameSurface;
        #[derive(Default)]
        struct FakeSurface {
            size: (usize, usize),
            resizes: Vec<(usize, usize)>,
            presented: Vec<(usize, usize)>,
        }
        impl FrameSurface for FakeSurface {
            fn client_size(&self) -> (usize, usize) {
                self.size
            }
            fn resize(&mut self, width: usize, height: usize) -> Result<(), String> {
                self.resizes.push((width, height));
                self.size = (width, height);
                Ok(())
            }
            fn present(&mut self, frame: &Framebuffer) {
                self.presented.push((frame.width(), frame.height()));
            }
        }
        struct ModalHost {
            surface: std::rc::Rc<std::cell::RefCell<FakeSurface>>,
            frames_left: usize,
            modal_ticks_on_first_pump: usize,
        }
        impl ShellHost for ModalHost {
            fn client_size(&self) -> (usize, usize) {
                self.surface.borrow().size
            }
            fn supports_resize(&self) -> bool {
                true
            }
            fn resize(&mut self, width: usize, height: usize) -> Result<(), String> {
                self.surface.borrow_mut().resize(width, height)
            }
            fn open_audio(
                &mut self,
                _sample_rate: u32,
            ) -> Result<Box<dyn engine_sim_cli::AudioSink>, String> {
                Err("mute".into())
            }
            fn pump(&mut self) -> bool {
                if self.frames_left == 0 {
                    false
                } else {
                    self.frames_left -= 1;
                    true
                }
            }
            fn pump_with(&mut self, on_modal_tick: &mut dyn FnMut()) -> bool {
                if !self.pump() {
                    return false;
                }
                if self.modal_ticks_on_first_pump > 0 {
                    let ticks = std::mem::take(&mut self.modal_ticks_on_first_pump);
                    for _ in 0..ticks {
                        self.surface.borrow_mut().size = (1280, 800);
                        on_modal_tick();
                    }
                }
                true
            }
            fn frame_surface(&self) -> Option<std::rc::Rc<std::cell::RefCell<dyn FrameSurface>>> {
                let surface = std::rc::Rc::clone(&self.surface);
                Some(surface)
            }
            fn keys(&mut self) -> Vec<engine_sim_app::input::Key> {
                vec![]
            }
            fn input_dashboard(&mut self, _: &mut Dashboard) -> Vec<engine_sim_app::input::Key> {
                vec![]
            }
            fn block_input_until_release(&mut self) {}
            fn choose_engine(&mut self) -> Result<Option<String>, String> {
                Ok(None)
            }
            fn show_load_error(&mut self, _: &str) {}
            fn present(&mut self, frame: &Framebuffer) {
                self.surface.borrow_mut().present(frame);
            }
        }

        let mut opts = Options::parse(vec!["assets/main.mr".into()]).unwrap();
        opts.fps = 60.0;
        let mut fake = FakeSurface::default();
        fake.size = (960, 540);
        let surface = std::rc::Rc::new(std::cell::RefCell::new(fake));
        let mut host = ModalHost {
            surface: std::rc::Rc::clone(&surface),
            frames_left: 2,
            modal_ticks_on_first_pump: 2,
        };
        let notes = run_session(&mut host, opts, fixture::simulator(), 960, 540, false).unwrap();
        let s = surface.borrow();
        assert_eq!(s.resizes, vec![(1280, 800)]);
        let expected = vec![(1280, 800); 3];
        assert_eq!(s.presented, expected);
        assert!(notes.iter().any(|n| n.contains("window    3 frames")));
    }

    #[test]
    fn shell_option_parsing_respects_cli_value_flags_inline_values_and_text_columns() {
        assert!(preflight_action(&[
            "--still".into(),
            "--version".into(),
            "--out".into(),
            "--help".into(),
        ])
        .is_none());
        assert!(preflight_action(&[
            "assets/main.mr".into(),
            "--wav".into(),
            "--version".into(),
            "--search".into(),
            "--help".into(),
        ])
        .is_none());
        assert!(matches!(
            preflight_action(&["--width".into(), "640".into(), "-h".into()]),
            Some(PreflightAction::Help)
        ));
        assert!(matches!(
            preflight_action(&["--text".into(), "80".into(), "-V".into()]),
            Some(PreflightAction::Version)
        ));

        let (inline, rest) = ShellOptions::parse(&[
            "assets/main.mr".into(),
            "--width=1280".into(),
            "--height=800".into(),
            "--headless".into(),
            "--frames=4".into(),
            "--out=out.ppm".into(),
            "--hold=S".into(),
            "--every".into(),
        ])
        .unwrap();
        assert_eq!((inline.width, inline.height, inline.frames), (1280, 800, 4));
        assert!(inline.headless && inline.every);
        assert_eq!(inline.out.as_deref(), Some("out.ppm"));
        assert_eq!(inline.hold.as_ref().map(|h| h.len()), Some(1));
        assert_eq!(rest, vec!["assets/main.mr"]);

        let (cli_val, rest) = ShellOptions::parse(&[
            "assets/main.mr".into(),
            "--out".into(),
            "--still".into(),
            "--wav".into(),
            "--app-state".into(),
            "--search".into(),
            "--headless".into(),
        ])
        .unwrap();
        assert_eq!((cli_val.width, cli_val.height), (1280, 800));
        assert!(!cli_val.headless && cli_val.still.is_none());
        assert!(!cli_has_flag(&rest, "--app-state"));
        assert!(cli_has_flag(
            &["assets/main.mr".into(), "--app-state".into()],
            "--app-state"
        ));

        let (still_inline, rest) =
            ShellOptions::parse(&["--still=out.ppm".into(), "--text=72".into()]).unwrap();
        assert_eq!(still_inline.still.as_deref(), Some("out.ppm"));
        assert_eq!(still_inline.text, Some(72));
        assert_eq!((still_inline.width, still_inline.height), (960, 540));
        assert!(rest.is_empty());

        let (plus_text, rest) = ShellOptions::parse(&[
            "--still".into(),
            "out.ppm".into(),
            "--text".into(),
            "+80".into(),
        ])
        .unwrap();
        assert_eq!(plus_text.text, Some(120));
        assert_eq!(rest, vec!["+80"]);
        assert!(ShellOptions::parse(&["--headless=1".into(), "--frames=1".into()]).is_err());
        assert!(ShellOptions::parse(&["--still=x.ppm".into(), "--text=nope".into()]).is_err());
    }
}
