//! The headless runner, as a library.
//!
//! `engine-sim-cli` is this crate's command-line face and `engine-sim-play` is
//! its device face. Both build a simulator from a script the same way
//! ([`load`], [`build`]) and run the same frame loop ([`simulate`]); what
//! differs is where the samples go -- a wave file here, a sink there.
//!
//! That is deliberate and it is the point of the split. The `PLAY` gate renders
//! two seconds of the same script through both front ends and requires the wave
//! files to be identical, which is only a meaningful test if the audio path has
//! one definition. Duplicating the loop in the player would have made the gate a
//! comparison of two implementations; sharing it makes the gate a check that the
//! device side changes nothing.
//!
//! Nothing here decides *when* to run: [`simulate`] renders as fast as it is
//! called. Pacing is the sink's business (`engine-sim-play`'s `PacedSink`).

use engine_sim_app::settings::Configuration;
use engine_sim_core::simulator::Simulator;
use engine_sim_core::units;

use engine_sim_script::program::Program;
use engine_sim_script::{build, resolve};

mod export;
pub mod wav;

/// The flag list, with `program`'s name in the usage line. The flags are the
/// same for both front ends; the player prints its own above this text.
pub fn usage(program: &str) -> String {
    USAGE.replacen("engine-sim-cli", program, 1)
}

pub const USAGE: &str = "\
usage: engine-sim-cli <script.mr> [options]

  --seconds <s>      engine time to simulate            (default 5)
  --fps <n>          application frames per second      (default 60)
  --wav <path>       write the rendered audio: 44.1 kHz, 16-bit, mono
  --csv <path>       write one row of telemetry per frame
  --throttle <0..1>  throttle, 0 closed, 1 wide open      (default 0)
  --dyno <rpm>       hold the engine at <rpm> on the dynamometer
  --gear <n>         transmission gear, 1-based, 0 for neutral
  --shift <s>        select the gear after <s> seconds       (default 0)
  --clutch <0..1>    clutch pressure                        (default 1)
  --starter <s>      hold the starter for <s> seconds   (default 1)
  --lift <s>         release the throttle to zero after <s> seconds, for
                     the overrun path                 (default: never)
  --no-starter       do not spin the starter at all
  --no-ignition      leave the ignition disabled (the engine will not fire)
  --search <dir>     add an import search path          (default: ../../es/, ../es/, es/)
  --quiet            print nothing on stdout: the files are still written and
                      `--timing` still reports
  --timing           print the frame loop's own wall time to stderr, as
                     `timing,<frames>,<samples>,<seconds>` (measure_performance.sh)
  --no-async-audio   render each audio block inline instead of on a worker
                     thread overlapping the next frame  (default: overlapping)
  --app-state        print what `EngineSimApplication::configure()` derives from
                     the script's settings -- the unit strings and the eleven
                     linear colours -- and exit. This is the same output as
                     `graph_dump --app-state` and `script_reference --app-state`,
                     from the same code, which is what proves the shell's state
                     has one definition.

The starter is released after --starter seconds and the ignition is enabled, so
the engine runs on its own; --no-starter and --no-ignition turn those off.

Writes nothing unless --wav or --csv is given; the audio is rendered either way,
because the synthesizer draws from the same random sequence as combustion.

The dynamometer reports positive torque and power when the engine drives it
forward against its load (and negative when motoring or pushed backwards).
";

/// What the command line asked for.
#[derive(Debug)]
pub struct Options {
    pub script: String,
    pub seconds: f64,
    pub fps: f64,
    pub wav: Option<String>,
    pub csv: Option<String>,
    pub throttle: f64,
    pub dyno: Option<f64>,
    pub gear: Option<usize>,
    pub shift_seconds: f64,
    pub clutch: f64,
    pub starter_seconds: f64,
    /// Engine time after which the throttle drops to zero, or `None` to never.
    pub lift_seconds: Option<f64>,
    pub ignition: bool,
    pub search: Vec<String>,
    pub quiet: bool,
    pub timing: bool,
    /// Render audio blocks on a worker, overlapping block `k` with frame `k + 1`.
    pub async_audio: bool,
    /// Print `configure()`'s derived state and exit.
    pub app_state: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            script: String::new(),
            seconds: 5.0,
            fps: 60.0,
            wav: None,
            csv: None,
            throttle: 0.0,
            dyno: None,
            gear: None,
            shift_seconds: 0.0,
            clutch: 1.0,
            starter_seconds: 1.0,
            lift_seconds: None,
            ignition: true,
            search: vec![
                "../../es/".to_string(),
                "../es/".to_string(),
                "es/".to_string(),
            ],
            quiet: false,
            timing: false,
            async_audio: true,
            app_state: false,
        }
    }
}

/// Returns whether an `engine-sim-cli` flag consumes the following argument when
/// not written in `--flag=value` form.
pub fn flag_takes_value(flag: &str) -> bool {
    matches!(
        flag,
        "--seconds"
            | "--fps"
            | "--wav"
            | "--csv"
            | "--throttle"
            | "--dyno"
            | "--gear"
            | "--clutch"
            | "--shift"
            | "--lift"
            | "--starter"
            | "--search"
    )
}

impl Options {
    /// Parse the command line into options, or say what is wrong with it.
    ///
    /// ```
    /// use engine_sim_cli::Options;
    /// let opts = Options::parse(vec![
    ///     "assets/main.mr".into(),
    ///     "--seconds".into(), "2".into(),
    ///     "--throttle".into(), "0.5".into(),
    /// ]).unwrap();
    /// assert_eq!(opts.seconds, 2.0);
    /// assert_eq!(opts.throttle, 0.5);
    /// assert!(Options::parse(vec![]).is_err());
    /// ```
    ///
    /// `--help` prints [`USAGE`] and exits 0 from here, which is why a parser
    /// that is also a library takes that decision itself: both front ends share
    /// this text, and neither wants a second copy of it.
    pub fn parse(arguments: Vec<String>) -> Result<Self, String> {
        let mut options = Options::default();
        let mut arguments = arguments.into_iter();

        while let Some(argument) = arguments.next() {
            // A value is either the next argument or what follows `=` in this one.
            let (flag, inline) = match argument.split_once('=') {
                Some((flag, value)) => (flag.to_string(), Some(value.to_string())),
                None => (argument.clone(), None),
            };

            let mut value = || -> Result<String, String> {
                match inline.clone() {
                    Some(value) => Ok(value),
                    None => arguments
                        .next()
                        .ok_or_else(|| format!("{} needs a value", flag)),
                }
            };

            match flag.as_str() {
                "--help" | "-h" => {
                    print(USAGE);
                    std::process::exit(0);
                }
                "--seconds" => options.seconds = number(&value()?, "--seconds")?,
                "--fps" => options.fps = number(&value()?, "--fps")?,
                "--wav" => options.wav = Some(value()?),
                "--csv" => options.csv = Some(value()?),
                "--throttle" => options.throttle = number(&value()?, "--throttle")?,
                "--dyno" => options.dyno = Some(number(&value()?, "--dyno")?),
                "--gear" => {
                    let gear = number(&value()?, "--gear")?;

                    if gear < 0.0 || gear.fract() != 0.0 {
                        return Err(format!("--gear is a whole number, not `{}`", gear));
                    }

                    options.gear = Some(gear as usize);
                }
                "--clutch" => options.clutch = number(&value()?, "--clutch")?,
                "--shift" => options.shift_seconds = number(&value()?, "--shift")?,
                "--lift" => options.lift_seconds = Some(number(&value()?, "--lift")?),
                "--starter" => options.starter_seconds = number(&value()?, "--starter")?,
                "--no-starter" => options.starter_seconds = 0.0,
                "--no-ignition" => options.ignition = false,
                "--quiet" => options.quiet = true,
                "--timing" => options.timing = true,
                "--no-async-audio" => options.async_audio = false,
                "--app-state" => options.app_state = true,
                "--search" => {
                    if options.search == Options::default().search {
                        options.search.clear();
                    }
                    options.search.push(value()?);
                }
                other => {
                    if other.starts_with('-') {
                        return Err(format!("unknown option `{}`\n\n{}", other, USAGE));
                    }

                    if !options.script.is_empty() {
                        return Err(format!(
                            "two scripts given: `{}` and `{}`",
                            options.script, other
                        ));
                    }

                    options.script = other.to_string();
                }
            }
        }

        if options.script.is_empty() {
            return Err(format!("no script given\n\n{}", USAGE));
        }

        if !(options.seconds > 0.0) {
            return Err("--seconds must be positive".to_string());
        }

        if !(options.fps >= 1.0) {
            return Err("--fps must be at least 1".to_string());
        }

        // Float-to-integer casts saturate. Reject counts before they can become
        // usize::MAX and overflow the frame guard's +16 (or silently truncate
        // the requested audio duration). A strict float bound also avoids the
        // upward rounding of usize::MAX on 64-bit targets.
        let samples = (options.seconds * 44100.0).round();
        let frames = (options.seconds * options.fps) * 4.0;
        if !options.seconds.is_finite()
            || !options.fps.is_finite()
            || !samples.is_finite()
            || samples >= usize::MAX as f64
            || !frames.is_finite()
            || frames >= (usize::MAX - 16) as f64
        {
            return Err(
                "--seconds and --fps must produce finite representable sample and frame counts"
                    .to_string(),
            );
        }

        if !(0.0..=1.0).contains(&options.throttle) {
            return Err(format!(
                "--throttle is a position from 0 to 1, not {}",
                options.throttle
            ));
        }

        if !(0.0..=1.0).contains(&options.clutch) {
            return Err(format!(
                "--clutch is a pressure from 0 to 1, not {}",
                options.clutch
            ));
        }

        for (flag, value) in [
            ("--shift", Some(options.shift_seconds)),
            ("--starter", Some(options.starter_seconds)),
            ("--lift", options.lift_seconds),
            ("--dyno", options.dyno),
        ] {
            if value.is_some_and(|value| !value.is_finite()) {
                return Err(format!("{flag} must be finite"));
            }
        }

        if options.shift_seconds < 0.0 {
            return Err("--shift cannot be negative".to_string());
        }

        if options.starter_seconds < 0.0 {
            return Err("--starter cannot be negative".to_string());
        }

        if let Some(rpm) = options.dyno {
            if !(rpm > 0.0) {
                return Err("--dyno wants a speed above zero".to_string());
            }
        }

        Ok(options)
    }
}

/// One frame's worth of the numbers the application puts on its gauges.
pub struct Row {
    pub frame: usize,
    pub time: f64,
    pub rpm: f64,
    pub vehicle_speed: f64,
    pub crank_speed: f64,
    pub throttle: f64,
    pub torque: f64,
    pub power: f64,
    pub exhaust_pressure: f64,
    pub chamber_pressure: f64,
    pub audio_samples: usize,
}

/// Why the frame loop ended. Output draining and sink close occur for all cases.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StopReason {
    DurationReached,
    Cancelled,
    FrameLimit,
    UnsupportedInputRate,
    InvalidFrameSetup,
}

/// What one run produced: the per-frame numbers, the counts, and the wall time.
pub struct Run {
    pub stop_reason: StopReason,
    /// Samples the sink accepted, in the order the synthesizer produced them.
    /// For a collector this is exactly the wave file length. Duration completion
    /// uses samples dispatched to rendering, not sink acceptance, so a refusing
    /// device cannot prolong the simulation.
    pub written_samples: usize,
    pub rows: Vec<Row>,
    pub engine_time: f64,
    pub steps: usize,
    /// Wall time of the loop alone, for `--timing`. Loading the script, building
    /// the engine and recording the impulse responses happen before it and are
    /// not rendering.
    pub wall_seconds: f64,
}

impl Run {
    /// Reject safety-guard exhaustion before exporting a misleading partial run.
    /// Cancellation is intentional and remains the front end's responsibility.
    pub fn ensure_complete(&self) -> Result<(), String> {
        if self.stop_reason == StopReason::InvalidFrameSetup {
            return Err("frame clock or step count is outside the supported range".to_string());
        }
        if self.stop_reason == StopReason::UnsupportedInputRate {
            return Err("audio input rate requires an unsupported resampling span".to_string());
        }
        if self.stop_reason == StopReason::FrameLimit {
            Err(
                "simulation reached the frame limit before producing the requested audio duration"
                    .to_string(),
            )
        } else {
            Ok(())
        }
    }
}

/// Where a run's samples go, in the order the synthesizer produced them.
///
/// `write` is called once per block, including the block the overlapping
/// renderer still had in flight when the loop ended, so the concatenation of
/// every call is exactly the sample stream.
pub trait AudioSink {
    /// Accept samples and say how many were taken. A sink that drops some --
    /// a device that cannot keep up -- returns less, and the run records what it
    /// actually took, not what it was offered.
    fn write(&mut self, samples: &[i16]) -> usize;

    /// How many samples sit between `write` and the ear, as best it can be
    /// known: zero for a file, the queue depth for a device. The player samples
    /// it after every block and reports the largest value as the run's peak
    /// queue; nothing in the loop depends on it.
    fn latency_samples(&self) -> usize;

    /// Called once, after the last block: let anything queued play out.
    fn close(&mut self);
}

/// Keeps everything, which is what `--wav` needs.
#[derive(Default)]
pub struct Collector {
    pub samples: Vec<i16>,
}

impl AudioSink for Collector {
    fn write(&mut self, samples: &[i16]) -> usize {
        self.samples.extend_from_slice(samples);
        samples.len()
    }

    fn latency_samples(&self) -> usize {
        0
    }

    fn close(&mut self) {}
}

/// What a front end may do to the engine between frames.
///
/// The loop's own controls -- `--lift`, `--starter`, `--shift` -- are sequences
/// the command line can express. This is for the ones it cannot: a keyboard.
pub trait Controller {
    /// Called once per frame, before `start_frame`, with the engine time the
    /// frame is about to advance from.
    fn frame(&mut self, simulator: &mut Simulator, engine_time: f64);

    /// Cooperative cancellation, checked before and after each frame callback.
    /// The current frame/render may finish; pending output is drained and the
    /// sink closed normally. This cannot interrupt a blocking sink call.
    fn stop_requested(&self) -> bool {
        false
    }
}

/// The controller of a run nobody is touching, which is every run in CI.
pub struct NoController;

impl Controller for NoController {
    fn frame(&mut self, _simulator: &mut Simulator, _engine_time: f64) {}
}

/// The import search paths, as the application's `Compiler::initialize` sets
/// them unless `--search` overrides them.
pub fn search_paths(options: &Options) -> Vec<&str> {
    options.search.iter().map(|path| path.as_str()).collect()
}

/// Resolve the script and run it: the front end half of `loadScript`.
///
/// Standalone scripts like `assets/engines/atg-video-*/*.mr` define a
/// parameterless `node main` without invoking it at top level. When top-level
/// execution builds no engine and the entry script defines such a `main`, invoke
/// it automatically (preserving `engine-sim-script` parity for direct calls).
pub fn load(options: &Options, search: &[&str]) -> Result<Program, String> {
    let graph = resolve::load_graph(&options.script, search)
        .map_err(|error| format!("{}", error))?;
    let mut program = resolve::compile_graph(&graph);

    program
        .execute()
        .map_err(|message| format!("the script failed: {}", message))?;

    if !program.has_published_engine() && resolve::has_zero_arg_main(&graph) {
        let mut with_main = graph;
        resolve::append_main_call(&mut with_main);
        let mut invoked = resolve::compile_graph(&with_main);
        invoked
            .execute()
            .map_err(|message| format!("the script failed: {}", message))?;
        return Ok(invoked);
    }

    Ok(program)
}

/// `buildEngine` plus the state the application installs before its first frame.
pub fn build(program: &mut Program, options: &Options) -> Result<Simulator, String> {
    // Reject front-end setup errors while the one-shot publication is still
    // available, including before fallible WAV setup or simulator allocation.
    if let Some(gear) = options.gear {
        let gears = program
            .context
            .selected_transmission()
            .map_or(build::DEFAULT_GEAR_RATIOS.len(), |transmission| {
                transmission.gear_ratios.len()
            });
        if gear > gears {
            return Err(format!("--gear is 0 to {}, not {}", gears, gear));
        }
    }
    let mut simulator = build::simulator(program)?;

    // The starter is a velocity constraint: while it is enabled it holds the
    // crankshaft at its own speed, which is why the application only spins it
    // while `S` is down. A run that held it would sit at the starter's speed
    // forever, so it is released after `--starter` seconds, as a user would.
    simulator.set_starter_enabled(options.starter_seconds > 0.0);

    // The ignition module ships disabled -- the application enables it with `A`
    // (which is why its on-screen log says "IGNITION ENABLED" the first time the
    // key is pressed) -- so a run that wants a running engine must turn it on.
    simulator.engine.ignition.enabled = options.ignition;

    if let Some(rpm) = options.dyno {
        // `Dynamometer::calculate` chooses spin sign from `v_theta < 0` vs `>= 0`.
        // From a cold stationary crank (`v_theta == 0`), bias it toward the
        // engine's intended starter rotation so CW engines (`starter_speed >= 0`)
        // do not get dragged backwards (CCW) at t = 0.
        let spin_sign = if simulator.engine.starter_speed < 0.0 {
            1.0
        } else {
            -1.0
        };
        for crank in &simulator.engine.crankshafts {
            if let Some(body) = simulator.solver.bodies.get_mut(crank.body.get()) {
                if body.v_theta == 0.0 {
                    body.v_theta = spin_sign * 1e-6;
                }
            }
        }
        simulator.set_dyno_enabled(true);
        simulator.set_dyno_hold(true);
        simulator.set_dyno_rotation_speed(units::rpm(rpm));
    }

    // The application sets the clutch pressure every frame, ramping to one within
    // a millisecond unless the clutch key is held, so an engaged clutch is its
    // resting state; the transmission itself starts at zero. In neutral the clutch
    // limits are zero anyway, which is why `--gear` is what makes it matter.
    simulator.set_clutch_pressure(options.clutch);

    // The application drives the throttle through its *speed control*: the keys
    // set a speed setting and the engine's linkage turns that into a plate
    // position (`position = 1 - control^gamma`), so a control of one is wide open
    // -- the same sense `--throttle` has, and the reason a run reproduces the
    // application's user by setting the control alone. The plate is set as well,
    // the complement of the control, because a script can wire a plain throttle
    // that ignores the control, and then the position is the only channel.
    simulator.engine.set_speed_control(options.throttle);
    simulator.engine.set_throttle(1.0 - options.throttle);

    // Block `k` renders on a worker while frame `k + 1` simulates. Everything the
    // synthesizer needs -- impulse responses, audio parameters -- is installed by
    // now, so the synthesizer can start moving between threads.
    simulator.set_async_audio(options.async_audio);
    Ok(simulator)
}

/// The application's frame loop: run the frame, end it, render what the
/// synthesizer made, and read it back.
///
/// The loop stops at the first frame that has produced `--seconds` of audio
/// rather than at a frame count, because `Simulator::startFrame` decides how many
/// simulation steps a frame gets -- it rounds `dt` to the simulation frequency and
/// then scales it by 1.1 or 0.9 to steer the synthesizer's latency, so a frame is
/// not exactly `1/fps` seconds of engine time. Asking for the duration in audio
/// is the same as asking for it in engine time, and it is the number the wave file
/// ends up with. Each call requests additional audio relative to entry, so a
/// simulator may be reused for successive runs. Engine/audio state continues;
/// run telemetry and control-schedule times restart at zero. Initial build
/// settings are not automatically reapplied. On normal return the sink has
/// been closed once; this is not a panic-recovery boundary.
pub fn simulate(
    simulator: &mut Simulator,
    options: &Options,
    sink: &mut dyn AudioSink,
    controller: &mut dyn Controller,
) -> Run {
    let started = std::time::Instant::now();
    let frame_time = 1.0 / options.fps;
    let target_samples = (options.seconds * 44100.0).round() as usize;
    let rendered_at_start = simulator.rendered_samples();

    // A frame that renders nothing would otherwise spin: the guard is generous
    // (four times the frames the duration should need) but finite.
    let max_frames = ((options.seconds * options.fps) * 4.0) as usize + 16;

    let mut run = Run {
        stop_reason: if simulator.audio_input_failed() {
            StopReason::UnsupportedInputRate
        } else {
            StopReason::DurationReached
        },
        written_samples: 0,
        rows: Vec::new(),
        engine_time: 0.0,
        steps: 0,
        wall_seconds: 0.0,
    };

    let mut buffer = [0i16; 8192];
    let mut frame = 0;
    let mut starting = options.starter_seconds > 0.0;

    // `--shift 0` engages before the first frame; a later shift waits for the
    // engine's own clock, which is not the frame count.
    // Taking this consumes the scheduled selection, not merely this frame's
    // copy. Later controller shifts must remain in effect.
    let mut pending_gear = options.gear;

    // Count samples handed to the renderer, not samples read back: with the
    // overlapping renderer the last block is always still in flight, and a loop
    // that waited for it would dispatch one block too many.
    while simulator
        .rendered_samples()
        .saturating_sub(rendered_at_start)
        < target_samples
    {
        if simulator.audio_input_failed() {
            run.stop_reason = StopReason::UnsupportedInputRate;
            break;
        }
        if controller.stop_requested() {
            run.stop_reason = StopReason::Cancelled;
            break;
        }
        if frame >= max_frames {
            run.stop_reason = StopReason::FrameLimit;
            break;
        }

        // `--lift <s>`: the overrun path. The throttle is held where the command
        // line put it until that engine time, then released to zero, so the
        // engine coasts back through every coefficient region in reverse, under
        // closed-throttle load. Both channels the setup set are released, for the
        // same reason both were set.
        if let Some(lift) = options.lift_seconds {
            if run.engine_time >= lift {
                simulator.engine.set_speed_control(0.0);
                simulator.engine.set_throttle(1.0);
            }
        }

        if starting && run.engine_time >= options.starter_seconds {
            simulator.set_starter_enabled(false);
            starting = false;
        }

        // The gear is selected once, when the driver says so. A gear engaged from
        // the first frame leaves the starter turning the whole car, which is why
        // the application's user starts in neutral and shifts after the engine is
        // running; `--shift` is that wait.
        if run.engine_time >= options.shift_seconds {
            if let Some(gear) = pending_gear.take() {
                // `change_gear(-1)` is neutral; the command line counts gears from one.
                simulator.change_gear(gear as i32 - 1);
            }
        }

        // Anything the front end wants to do to the engine before the frame,
        // in engine time: the CLI passes a no-op and `engine-sim-play` passes
        // the keyboard. It runs before `start_frame`, so a control set here
        // takes effect in this frame.
        controller.frame(simulator, run.engine_time);
        if controller.stop_requested() {
            run.stop_reason = StopReason::Cancelled;
            break;
        }

        if !simulator.start_frame(frame_time) {
            run.stop_reason = StopReason::InvalidFrameSetup;
            break;
        }

        let steps = simulator.simulation_steps();
        while simulator.simulate_step() {}

        // The block dispatched at the end of the previous iteration has been
        // rendering during the steps above; it has to be back before `end_frame`,
        // which consumes the input block that render read.
        simulator.collect_audio_block();
        let collected = simulator.read_audio_output(&mut buffer);
        // Match Recorder's defensive contract: a buggy sink cannot accept
        // more samples than offered, even for an empty block.
        run.written_samples += sink.write(&buffer[..collected]).min(collected);

        simulator.end_frame();

        run.steps += steps;
        run.engine_time += steps as f64 * simulator.get_timestep();

        // The block this frame renders: `render_audio_block` reports its length
        // whether it was rendered here or dispatched to the worker, so the
        // telemetry column is the same number in both modes.
        let produced = simulator.render_audio_block();
        if !options.async_audio {
            let read = simulator.read_audio_output(&mut buffer);
            run.written_samples += sink.write(&buffer[..read]).min(read);
        }

        run.rows.push(Row {
            frame,
            time: run.engine_time,
            rpm: simulator.engine.get_rpm(&simulator.solver.bodies),
            vehicle_speed: simulator.vehicle.get_speed(&simulator.solver.bodies) * 3.6,
            crank_speed: simulator.engine.get_speed(&simulator.solver.bodies),
            throttle: simulator.engine.get_throttle(),
            torque: simulator.get_filtered_dyno_torque(),
            power: simulator.get_dyno_power(),
            exhaust_pressure: simulator
                .engine
                .exhausts
                .first()
                .map(|exhaust| exhaust.system.pressure())
                .unwrap_or(0.0),
            chamber_pressure: simulator
                .engine
                .chambers
                .first()
                .map(|chamber| chamber.system.pressure())
                .unwrap_or(0.0),
            audio_samples: produced,
        });

        frame += 1;
        if simulator.audio_input_failed() {
            run.stop_reason = StopReason::UnsupportedInputRate;
            break;
        }
    }

    // The last block was dispatched before the loop's condition ended the run; it
    // is part of that run, so join it and keep its samples.
    simulator.collect_audio_block();
    // A reused simulator may have queued more than one scratch buffer. Drain
    // all output before closing; a refusing sink still consumes each offered
    // block here, so it cannot make this loop spin.
    loop {
        let collected = simulator.read_audio_output(&mut buffer);
        if collected == 0 {
            break;
        }
        run.written_samples += sink.write(&buffer[..collected]).min(collected);
    }

    sink.close();

    run.wall_seconds = started.elapsed().as_secs_f64();
    run
}

/// What the dynamometer was doing, for the summary line.
///
/// `Options::dyno` is the command line's answer -- a speed to hold -- but the
/// shell's keys engage the dyno themselves and sweep it, so the caller that
/// knows which of those happened says so. `Off` is a run nobody engaged it on.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum DynoState {
    #[default]
    Off,
    /// `--dyno <rpm>`: the speed was set, and the hold pinched the crank there.
    Held(f64),
    /// The keys engaged it without the hold: the speed climbed through the run,
    /// so the number below is where it finished rather than where it started.
    Sweeping(f64),
    /// A sweep completed (for example, auto-disengaged past redline) with
    /// recorded peak torque and power.
    Swept {
        peak_torque_nm: f64,
        peak_torque_rpm: f64,
        peak_power_kw: f64,
        peak_power_rpm: f64,
    },
}

pub fn summary(simulator: &Simulator, options: &Options, run: &Run) -> String {
    let dyno = options.dyno.map(DynoState::Held).unwrap_or(DynoState::Off);
    summary_of(simulator, options, run, dyno)
}

/// [`summary`], with the dynamometer's state supplied rather than read off the
/// command line.
pub fn summary_of(simulator: &Simulator, options: &Options, run: &Run, dyno: DynoState) -> String {
    let engine = &simulator.engine;

    let rpm_min = run
        .rows
        .iter()
        .map(|row| row.rpm)
        .fold(f64::INFINITY, f64::min);
    let rpm_max = run.rows.iter().map(|row| row.rpm).fold(0.0, f64::max);

    // `get_filtered_dyno_torque()` and `get_dyno_power()` already follow positive-
    // output convention when the engine drives the dyno forward. Skip the first
    // few startup frames where the filter ramps up from zero or spin-up spikes.
    let settled = (run.rows.len() / 4).min(8);
    let output_torque = |row: &Row| row.torque;
    let output_power = |row: &Row| row.power;
    let torque = run.rows[settled..]
        .iter()
        .map(output_torque)
        .fold(0.0, f64::max);
    let power = run.rows[settled..]
        .iter()
        .map(output_power)
        .fold(0.0, f64::max);

    let mut text = String::new();

    text.push_str(&format!("engine    {}\n", engine.name));
    text.push_str(&format!(
        "layout    {} banks, {} cylinders, {} exhaust system(s), {} intake(s)\n",
        engine.banks.len(),
        engine.pistons.len(),
        engine.exhausts.len(),
        engine.intakes.len(),
    ));
    text.push_str(&format!(
        "frames    {} frames, {} simulation steps ({:.2} s of engine time at {:.0} fps)\n",
        run.rows.len(),
        run.steps,
        run.engine_time,
        options.fps,
    ));
    text.push_str(&format!(
        "rpm       {:.0} to {:.0} (final {:.0})\n",
        if rpm_min.is_finite() { rpm_min } else { 0.0 },
        rpm_max,
        run.rows.last().map(|row| row.rpm).unwrap_or(0.0),
    ));

    match dyno {
        // A held dyno sits at one speed, so its peak over the window is the whole
        // story. A swept one moves through the run and the torque it measures is
        // the load at each speed -- there the last sample is the active value,
        // while a completed sweep reports the captured peak torque and power.
        DynoState::Held(rpm) => text.push_str(&format!(
            "dyno      holding {rpm:.0} rpm: peak {torque:.1} Nm ({:.1} kW), \
final {:.1} Nm ({:.1} kW)\n",
            power / units::KW,
            run.rows.last().map(output_torque).unwrap_or(0.0),
            run.rows.last().map(output_power).unwrap_or(0.0) / units::KW,
        )),
        DynoState::Sweeping(rpm) => text.push_str(&format!(
            "dyno      sweeping to {rpm:.0} rpm: final {:.1} Nm ({:.1} kW)\n",
            run.rows.last().map(output_torque).unwrap_or(0.0),
            run.rows.last().map(output_power).unwrap_or(0.0) / units::KW,
        )),
        DynoState::Swept {
            peak_torque_nm,
            peak_torque_rpm,
            peak_power_kw,
            peak_power_rpm,
        } => text.push_str(&format!(
            "dyno      sweep complete: peak {peak_torque_nm:.1} Nm @ {peak_torque_rpm:.0} rpm, \
{peak_power_kw:.1} kW @ {peak_power_rpm:.0} rpm\n",
        )),
        DynoState::Off => text.push_str(
            "dyno      not engaged (--dyno <rpm> holds the engine and fills torque/power)\n",
        ),
    }

    text.push_str(&format!(
        "audio     {} samples ({:.2} s at 44.1 kHz)\n",
        run.written_samples,
        run.written_samples as f64 / 44100.0,
    ));

    text
}

/// One CSV row per frame, the header naming the columns.
/// `--app-state`: what `EngineSimApplication::configure()` derives from the
/// script's settings, as lines. Every front end prints the same text from here,
/// which is what makes "the shell's state has one definition" checkable rather
/// than a claim; the `APPSTATE` gate compares it with the reference.
pub fn app_state(options: &Options) -> Result<String, String> {
    let program = load(options, &search_paths(options))?;
    let configuration = Configuration::from_settings(&program.settings);
    let mut text = String::new();
    for line in configuration.app_state_lines() {
        text.push_str(&line);
        text.push('\n');
    }
    Ok(text)
}

/// The lines a run's files earn: one per file that was written. Both front ends
/// print them, so they are written once -- the shell and the player each used to
/// carry a copy, and a copy is a thing that stops matching.
pub fn wrote_lines(options: &Options, run: &Run, samples: usize) -> String {
    let mut text = String::new();

    if let Some(path) = &options.wav {
        text.push_str(&format!("  wrote   {} ({} samples)\n", path, samples));
    }

    if let Some(path) = &options.csv {
        text.push_str(&format!("  wrote   {} ({} rows)\n", path, run.rows.len()));
    }

    text
}

/// `--timing`'s line, or `None` when the flag was not given. It goes to stderr so
/// that the report can go to stdout and `measure_performance.sh` can read the
/// number without the prose around it.
pub fn timing_line(options: &Options, run: &Run) -> Option<String> {
    if !options.timing {
        return None;
    }

    Some(format!(
        "timing,{},{},{:.6}",
        run.rows.len(),
        run.written_samples,
        run.wall_seconds
    ))
}

/// Publish a complete CSV, preserving an existing regular destination on
/// serialization/flush failure. WAV and CSV are independent publications.
pub fn write_csv(path: &str, run: &Run) -> Result<(), String> {
    export::write(path, |writer| write_csv_to(writer, run))
}

fn write_csv_to(writer: &mut dyn std::io::Write, run: &Run) -> std::io::Result<()> {
    let mut csv = String::from(
        "frame,time_s,rpm,vehicle_kmh,crank_rad_s,throttle,dyno_torque_nm,dyno_power_w,exhaust_pa,chamber0_pa,audio_samples\n",
    );

    for row in &run.rows {
        csv.push_str(&format!(
            "{},{:.6},{:.3},{:.3},{:.6},{:.4},{:.4},{:.3},{:.3},{:.3},{}\n",
            row.frame,
            row.time,
            row.rpm,
            row.vehicle_speed,
            row.crank_speed,
            row.throttle,
            row.torque,
            row.power,
            row.exhaust_pressure,
            row.chamber_pressure,
            row.audio_samples,
        ));
    }

    writer.write_all(csv.as_bytes())
}

/// Writes to stdout without caring whether anything is reading: a closed pipe is
/// not an error for a tool whose output can be long.
pub fn print(text: &str) {
    use std::io::Write;
    let _ = std::io::stdout().write_all(text.as_bytes());
}

fn number(text: &str, flag: &str) -> Result<f64, String> {
    text.parse()
        .map_err(|_| format!("{} wants a number, not `{}`", flag, text))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Options, String> {
        Options::parse(args.iter().map(|s| s.to_string()).collect())
    }

    #[test]
    fn timing_counts_must_be_representable_before_simulation() {
        for (flag, value) in [
            ("--seconds", "inf"),
            ("--fps", "inf"),
            ("--seconds", "1e300"),
            ("--fps", "1e300"),
        ] {
            assert!(
                parse(&["assets/main.mr", flag, value]).is_err(),
                "accepted {flag} {value}"
            );
        }
        assert!(parse(&["assets/main.mr", "--seconds", "1e10", "--fps", "1e10"]).is_err());
    }

    #[test]
    fn options_parse_accepts_inline_values_and_replaces_default_search() {
        let opts = parse(&[
            "assets/main.mr",
            "--seconds=1.5",
            "--fps=30",
            "--throttle=0.25",
            "--clutch=0.5",
            "--shift=0.2",
            "--starter=0.4",
            "--dyno=2500",
            "--gear=2",
            "--lift=1.0",
            "--search=custom_es",
            "--no-async-audio",
        ])
        .unwrap();

        assert_eq!(opts.script, "assets/main.mr");
        assert_eq!(opts.seconds, 1.5);
        assert_eq!(opts.fps, 30.0);
        assert_eq!(opts.throttle, 0.25);
        assert_eq!(opts.clutch, 0.5);
        assert_eq!(opts.shift_seconds, 0.2);
        assert_eq!(opts.starter_seconds, 0.4);
        assert_eq!(opts.dyno, Some(2500.0));
        assert_eq!(opts.gear, Some(2));
        assert_eq!(opts.lift_seconds, Some(1.0));
        assert_eq!(opts.search, vec!["custom_es"]);
        assert!(!opts.async_audio);
    }

    #[test]
    fn scheduled_controls_require_finite_numeric_values() {
        for flag in ["--shift", "--starter", "--lift", "--dyno"] {
            for value in ["NaN", "inf", "-inf"] {
                let result = parse(&["a.mr", flag, value]);
                assert!(result.is_err(), "accepted {flag} {value}");
                assert!(result.unwrap_err().contains(flag));
            }
        }
        // Preserve existing finite timing semantics, including an immediate lift.
        assert!(parse(&["a.mr", "--shift", "0", "--starter", "0", "--lift", "-1"]).is_ok());
    }

    #[test]
    fn options_parse_rejects_out_of_range_and_malformed_inputs() {
        assert!(parse(&["a.mr", "--seconds", "0"])
            .unwrap_err()
            .contains("--seconds"));
        assert!(parse(&["a.mr", "--fps", "0.5"])
            .unwrap_err()
            .contains("--fps"));
        assert!(parse(&["a.mr", "--clutch", "-0.1"])
            .unwrap_err()
            .contains("--clutch"));
        assert!(parse(&["a.mr", "--shift", "-0.5"])
            .unwrap_err()
            .contains("--shift"));
        assert!(parse(&["a.mr", "--starter", "-1"])
            .unwrap_err()
            .contains("--starter"));
        assert!(parse(&["a.mr", "--dyno", "0"])
            .unwrap_err()
            .contains("--dyno"));
        assert!(parse(&["a.mr", "--gear", "1.5"])
            .unwrap_err()
            .contains("--gear"));
        assert!(parse(&["a.mr", "--seconds"])
            .unwrap_err()
            .contains("needs a value"));
        assert!(parse(&["a.mr", "--fps", "abc"])
            .unwrap_err()
            .contains("wants a number"));
        assert!(parse(&["a.mr", "b.mr"])
            .unwrap_err()
            .contains("two scripts"));
    }

    #[test]
    fn usage_wrote_lines_and_timing_line_cover_all_output_combinations() {
        let player_usage = usage("engine-sim-play");
        assert!(player_usage.starts_with("usage: engine-sim-play <script.mr>"));
        assert!(!player_usage.contains("usage: engine-sim-cli"));

        let mut opts = Options::default();
        let run = Run {
            stop_reason: StopReason::DurationReached,
            written_samples: 882,
            rows: vec![Row {
                frame: 0,
                time: 0.016,
                rpm: 900.0,
                vehicle_speed: 0.0,
                crank_speed: 94.2,
                throttle: 1.0,
                torque: 0.0,
                power: 0.0,
                exhaust_pressure: 0.0,
                chamber_pressure: 0.0,
                audio_samples: 882,
            }],
            engine_time: 0.016,
            steps: 160,
            wall_seconds: 0.125,
        };
        assert_eq!(wrote_lines(&opts, &run, 882), "");
        assert_eq!(timing_line(&opts, &run), None);

        opts.wav = Some("out.wav".to_string());
        opts.csv = Some("out.csv".to_string());
        opts.timing = true;
        assert_eq!(
            wrote_lines(&opts, &run, 882),
            "  wrote   out.wav (882 samples)\n  wrote   out.csv (1 rows)\n"
        );
        assert_eq!(
            timing_line(&opts, &run).as_deref(),
            Some("timing,1,882,0.125000")
        );
    }

    #[test]
    fn dyno_hold_preserves_cw_and_ccw_starter_spin_polarity() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let es_dir = root.join("es").to_string_lossy().into_owned();
        let assets_dir = root.join("assets").to_string_lossy().into_owned();

        for (rel, expect_cw) in [
            ("assets/engines/atg-video-1/04_hayabusa.mr", true),
            ("assets/engines/atg-video-1/05_honda_vtec.mr", false),
        ] {
            let script = root.join(rel);
            let opts = Options {
                script: script.to_string_lossy().into_owned(),
                search: vec![es_dir.clone(), assets_dir.clone()],
                seconds: 0.2,
                throttle: 1.0,
                dyno: Some(3000.0),
                async_audio: false,
                ..Default::default()
            };
            let search_refs = [es_dir.as_str(), assets_dir.as_str()];
            let mut program = load(&opts, &search_refs).unwrap();
            let mut sim = build(&mut program, &opts).unwrap();
            assert_eq!(
                sim.engine.is_spinning_cw(&sim.solver.bodies),
                expect_cw,
                "{rel} initial spin direction mismatch"
            );
            let mut sink = Collector::default();
            let mut controller = NoController;
            let _run = simulate(&mut sim, &opts, &mut sink, &mut controller);
            assert_eq!(
                sim.engine.is_spinning_cw(&sim.solver.bodies),
                expect_cw,
                "{rel} spin direction flipped after simulate"
            );
        }
    }
}

#[cfg(test)]
mod csv_export_tests {
    use super::*;
    use std::io::{self, Write};

    #[test]
    fn csv_bytes_survive_short_writes_and_report_failure_in_header_or_row() {
        let run = Run {
            stop_reason: StopReason::DurationReached,
            written_samples: 3,
            engine_time: 0.25,
            steps: 1,
            wall_seconds: 0.0,
            rows: vec![Row {
                frame: 2,
                time: 0.25,
                rpm: 1000.0,
                vehicle_speed: 2.0,
                crank_speed: -1.0,
                throttle: 0.5,
                torque: 3.0,
                power: 4.0,
                exhaust_pressure: 5.0,
                chamber_pressure: 6.0,
                audio_samples: 3,
            }],
        };
        let mut reference = Vec::new();
        write_csv_to(&mut reference, &run).unwrap();
        assert_eq!(std::str::from_utf8(&reference).unwrap(), concat!(
            "frame,time_s,rpm,vehicle_kmh,crank_rad_s,throttle,dyno_torque_nm,dyno_power_w,exhaust_pa,chamber0_pa,audio_samples\n",
            "2,0.250000,1000.000,2.000,-1.000000,0.5000,3.0000,4.000,5.000,6.000,3\n"
        ));
        struct Short {
            bytes: Vec<u8>,
            limit: usize,
            zero: bool,
            interrupted: bool,
        }
        impl Write for Short {
            fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
                if self.interrupted {
                    self.interrupted = false;
                    return Err(io::ErrorKind::Interrupted.into());
                }
                if self.bytes.len() >= self.limit {
                    return if self.zero {
                        Ok(0)
                    } else {
                        Err(io::Error::new(io::ErrorKind::Other, "injected disk full"))
                    };
                }
                let n = bytes.len().min(3).min(self.limit - self.bytes.len());
                self.bytes.extend_from_slice(&bytes[..n]);
                Ok(n)
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let mut short = Short {
            bytes: Vec::new(),
            limit: usize::MAX,
            zero: false,
            interrupted: true,
        };
        write_csv_to(&mut short, &run).unwrap();
        assert_eq!(short.bytes, reference);
        for limit in [0, 12, reference.len() - 1] {
            for zero in [false, true] {
                let mut failed = Short {
                    bytes: Vec::new(),
                    limit,
                    zero,
                    interrupted: false,
                };
                let error = write_csv_to(&mut failed, &run).unwrap_err();
                assert_eq!(
                    error.kind(),
                    if zero {
                        io::ErrorKind::WriteZero
                    } else {
                        io::ErrorKind::Other
                    }
                );
                assert_eq!(failed.bytes, reference[..limit]);
            }
        }
    }
}
