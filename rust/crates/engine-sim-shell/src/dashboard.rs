//! What the shell shows, and the drawing of it.
//!
//! The readout is not a design: every field is a number the simulator already
//! publishes and the gates already pin -- revs from `Engine::get_rpm`, the dyno's
//! filtered torque, power, exhaust flow, the gear in the transmission and the
//! throttle plate. The shell invents no quantity, which keeps the untestable part
//! of this crate down to *where* a number is drawn.
//!
//! The colours are the original's: `engine_sim_app::settings::Configuration` is a
//! transcription of `EngineSimApplication::configure()`, and this module renders
//! those eleven linear colours through [`Rgba8::linear`].

use std::collections::VecDeque;

use engine_sim_app::settings::{ApplicationSettings, Configuration};
use engine_sim_core::{units, Simulator};

use crate::controls::Controls;
use crate::font;
use crate::framebuffer::{Framebuffer, Rgba8};

const CAM_BINS: usize = engine_sim_core::simulator::CAM_PRESSURE_SAMPLES;
type CamTrace = engine_sim_core::simulator::CamPressureTrace;

/// The numbers on screen at one frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Readout {
    pub engine_time: f64,
    /// Actual ignition-cut rev limiter, not an inferred redline crossing.
    pub limiter_active: bool,
    /// Revs per minute, as `Engine::get_rpm(&bodies)` reports them.
    pub rpm: f64,
    /// The engine's redline, so the bar's warning zone is the engine's, not a
    /// constant: `radial_9` and `f136_v8` do not rev alike.
    pub redline: f64,
    /// Throttle plate position, 0 to 1.
    pub throttle: f64,
    /// Vehicle speed in km/h, read from the vehicle solver (not inferred RPM).
    pub speed: f64,
    pub gear_count: usize,
    /// Absolute manifold pressure, kPa.
    pub manifold_pressure: f64,
    /// Intake air/fuel mass ratio; NaN if unavailable.
    pub intake_afr: f64,
    pub clutch: f64,
    /// Total consumed fuel volume in litres.
    pub fuel_used: f64,
    /// -1 is neutral, 0.. are forward ratio indices -- `Transmission::gear`.
    pub gear: i32,
    /// N.m at the crank-to-clutch plane in rolling-road-configured mode;
    /// legacy crank-brake reaction in unconfigured/reference mode.
    pub torque: f64,
    /// kW transmitted at crank-to-clutch plane in rolling-road-configured mode;
    /// legacy crank-brake absorption power otherwise. Not indicated cylinder power.
    pub power: f64,
    /// Power at tyre/roller contact, kW; unavailable without an active road.
    pub wheel_power: f64,
    pub absorber_power: f64,
    pub clutch_heat: f64,
    pub roller_storage: f64,
    pub power_balance_error: f64,
    pub rolling_road: bool,
    /// Net actual exhaust outlet volume rate in L/s at the `collector_to_atmosphere`
    /// plane (`Simulator::collector_to_atmosphere_outlet_flow`), derived from
    /// interval-integrated directional molar transfers and pre-transfer donor
    /// conditions (`dV = dn * R * T_donor / P_donor`). `NaN` when zero physics
    /// steps completed or outlet conditions are invalid.
    pub exhaust_flow: f64,
    /// Average exhaust collector pressure, in kilopascals (`Simulator::get_average_output_signal`).
    pub exhaust_pressure: f64,
    /// Synthesizer input queue latency, in milliseconds (`Simulator::synthesizer_latency`).
    pub audio_queue_ms: f64,
    /// Volumetric efficiency percentage (`Engine::get_volumetric_efficiency`); NaN when unavailable.
    pub volumetric_efficiency: f64,
    /// Average exhaust manifold/collector gas temperature in degrees Celsius (`NaN` without exhausts).
    pub exhaust_temperature: f64,
    /// Standard intake airflow in L/s (converted to SCFM in Imperial); NaN without intakes.
    pub intake_flow: f64,
    /// Physics simulation frequency in Hz (`Simulator::simulation_frequency`).
    pub simulation_frequency: f64,
    /// Measured wall-clock presentation rate in frames per second (`NaN` until sampled).
    pub fps: f64,
    pub ignition: bool,
    pub starter: bool,
    pub dyno: bool,
    /// The dyno's hold switch: an engaged dyno either pins the crank (`true`) or
    /// sweeps its speed past it (`false`), and they are different things to watch.
    pub dyno_hold: bool,
    /// The speed the dyno is being driven at, in rpm -- the number the sweep moves.
    pub dyno_rpm: f64,
}

/// Completed-interval net actual exhaust outlet volume rate in L/s at the
/// `collector_to_atmosphere` plane (`Simulator::collector_to_atmosphere_outlet_flow`).
///
/// Uses pre-transfer donor-condition actual volume (`dV = dn * R * T_donor / P_donor`)
/// integrated over the completed physics steps in the interval, returning `NaN`
/// when unavailable (zero completed steps, disabled, invalid donor state, or
/// non-finite transfer).
fn exhaust_litres_per_second(simulator: &Simulator) -> f64 {
    simulator
        .collector_to_atmosphere_outlet_flow()
        .net_actual_litres_per_s()
        .unwrap_or(f64::NAN)
}

impl Readout {
    /// Reads one frame's worth of state. Nothing here advances the simulation.
    pub fn from_simulator(simulator: &Simulator, engine_time: f64) -> Self {
        let (gear, gear_count, clutch) = simulator
            .transmission
            .lock()
            .map(|t| (t.gear, t.gear_ratios.len(), t.clutch_pressure))
            .unwrap_or((-1, 0, f64::NAN));
        let afr = simulator.engine.get_intake_afr();
        let crank = simulator.crank_output();
        let road = simulator.rolling_road_measurement();
        let manifold_pressure = if simulator.engine.intakes.is_empty() {
            f64::NAN
        } else {
            simulator.engine.get_manifold_pressure() / units::KPA
        };
        let exhaust_pressure = if simulator.engine.exhausts.is_empty() {
            f64::NAN
        } else {
            simulator.get_average_output_signal() / units::KPA
        };
        let exhaust_temperature = if simulator.engine.exhausts.is_empty() {
            f64::NAN
        } else {
            let temp_k = simulator.engine.get_exhaust_temperature();
            if temp_k.is_finite() {
                temp_k - units::K0
            } else {
                f64::NAN
            }
        };
        let intake_flow = if simulator.engine.intakes.is_empty() {
            f64::NAN
        } else {
            let moles_per_sec = simulator.engine.get_intake_flow_rate();
            if moles_per_sec.is_finite() {
                units::convert(moles_per_sec, units::SCFM) * (28.316846592 / 60.0)
            } else {
                f64::NAN
            }
        };
        let engine = &simulator.engine;
        let bodies = &simulator.solver.bodies;
        let volumetric_efficiency = engine.get_volumetric_efficiency(bodies);
        let latency = simulator.synthesizer_latency();
        let audio_queue_ms = if latency.is_finite() {
            latency * 1000.0
        } else {
            0.0
        };

        Self {
            engine_time,
            limiter_active: simulator.engine.ignition.rev_limit_timer > 0.,
            rpm: simulator.engine.get_rpm(&simulator.solver.bodies),
            redline: units::to_rpm(simulator.engine.redline),
            throttle: 1. - simulator.engine.get_throttle(),
            speed: if simulator
                .solver
                .bodies
                .get(simulator.vehicle.rotating_mass.get())
                .is_some()
            {
                simulator.measured_surface_speed() * 3.6
            } else {
                f64::NAN
            },
            gear_count,
            manifold_pressure,
            intake_afr: if afr > 0. { afr } else { f64::NAN },
            clutch,
            fuel_used: simulator.engine.get_total_volume_fuel_consumed() * 1000.,
            gear,
            torque: crank.map_or_else(
                || {
                    if simulator.rolling_road_configured() {
                        f64::NAN
                    } else {
                        simulator.get_filtered_dyno_torque()
                    }
                },
                |c| c.0,
            ),
            power: crank.map_or_else(
                || {
                    if simulator.rolling_road_configured() {
                        f64::NAN
                    } else {
                        kilowatts(simulator.get_dyno_power())
                    }
                },
                |c| kilowatts(c.1),
            ),
            wheel_power: road.map_or(f64::NAN, |r| kilowatts(r.wheel_power_w)),
            absorber_power: road.map_or(f64::NAN, |r| kilowatts(r.absorber_power_w)),
            clutch_heat: road.map_or(f64::NAN, |r| kilowatts(r.clutch_heat_w)),
            roller_storage: road.map_or(f64::NAN, |r| kilowatts(r.roller_storage_w)),
            power_balance_error: road.map_or(f64::NAN, |r| r.balance_error_w),
            rolling_road: simulator.rolling_road_active(),
            exhaust_flow: exhaust_litres_per_second(simulator),
            exhaust_pressure,
            audio_queue_ms,
            volumetric_efficiency,
            exhaust_temperature,
            intake_flow,
            simulation_frequency: simulator.simulation_frequency,
            fps: f64::NAN,
            ignition: simulator.engine.ignition.enabled,
            // The starter and the dyno are write-only on the simulator's public
            // surface -- `set_starter_enabled`, `set_dyno_enabled`,
            // `set_dyno_hold`, `set_dyno_rotation_speed`, none with a matching
            // read -- so whoever drives them says what they are. These four stay
            // at rest until [`Readout::driven`] fills them in.
            starter: false,
            dyno: false,
            dyno_hold: false,
            dyno_rpm: 0.0,
        }
    }

    /// Folds the driver's switches into a readout that came from the simulator.
    ///
    /// Nothing above is a guess: `starter`, `dyno`, `dyno_hold` and `dyno_rpm`
    /// are what the shell last told the simulator, which is the only place that
    /// knows -- the setters have no getters.
    pub fn driven(mut self, driven: Driven) -> Self {
        self.starter = driven.starter;
        self.dyno = driven.dyno;
        self.dyno_hold = driven.dyno_hold;
        self.dyno_rpm = driven.dyno_rpm;
        self
    }

    /// Attaches a real wall-clock measured FPS estimate (leaving invalid/non-positive values as NaN).
    pub fn with_fps(mut self, fps: f64) -> Self {
        let valid = fps.is_finite() && fps > 0.0;
        self.fps = if valid { fps } else { f64::NAN };
        self
    }
}

/// What the driver has switched on.
///
/// Four of the simulator's knobs are write-only -- the starter and the
/// dynamometer's enable, hold and speed -- so the shell keeps the answer itself
/// and hands it to the frame. Reading these back out of the simulator would mean
/// adding getters to a struct the parity gates compare field for field.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Driven {
    pub starter: bool,
    pub dyno: bool,
    pub dyno_hold: bool,
    /// The dyno's commanded speed in rpm; `Controls::dyno_speed` is rad/s.
    pub dyno_rpm: f64,
}

impl From<&Controls> for Driven {
    fn from(controls: &Controls) -> Self {
        Self {
            starter: controls.starter_enabled,
            dyno: controls.dyno_enabled,
            dyno_hold: controls.dyno_hold,
            dyno_rpm: units::to_rpm(controls.dyno_speed),
        }
    }
}

/// Watts to the kilowatts the panel's `KW` label promises.
pub fn kilowatts(watts: f64) -> f64 {
    watts / units::KW
}

/// The gear as the application labels it.
///
/// `Transmission` counts from zero and calls `-1` neutral (`drivetrain.rs:391`),
/// which is the opposite of what a driver counts: the application's own message is
/// `"UPSHIFTED TO " + (getGear() + 1)`. Reading `0` as neutral -- which this
/// dashboard did -- meant the display stayed on `N` for the whole of first gear.
pub fn gear_label(gear: i32) -> String {
    if gear < 0 {
        "N".to_string()
    } else {
        format!("{}", gear + 1)
    }
}

/// What a window has to say that a keyboard would have said: the four keys that
/// start the engine, and the one that stops the program.
pub const KEYS: [&str; 2] = ["S STARTER  A IGNITION", "QWER THROTTLE  ESC QUIT"];

/// C++ `LoadSimulationCluster::updateHpAndTorque` uses `RC = 0.1 s` for torque
/// and power gauge presentation.
const GAUGE_RC_SECONDS: f64 = 0.1;

#[derive(Clone, Copy, Debug, Default)]
struct GaugeRcState {
    torque: Option<f64>,
    power: Option<f64>,
    last_engine_time: Option<f64>,
    last_raw_torque_bits: u64,
    last_raw_power_bits: u64,
}

impl GaugeRcState {
    fn step_rc(filtered: &mut Option<f64>, raw: f64, dt: f64) {
        if !raw.is_finite() {
            *filtered = None;
            return;
        }
        *filtered = match *filtered {
            Some(prev) if dt.is_finite() && dt > 0.0 => {
                let alpha = dt / (dt + GAUGE_RC_SECONDS);
                Some((1.0 - alpha) * prev + alpha * raw)
            }
            Some(prev) => Some(prev),
            None => Some(raw),
        };
    }

    fn update(&mut self, readout: &Readout, explicit_dt: Option<f64>) {
        let rewound = match (self.last_engine_time, readout.engine_time.is_finite()) {
            (Some(prev), true) => readout.engine_time < prev,
            (_, false) => true,
            (None, true) => false,
        };
        if rewound {
            self.torque = None;
            self.power = None;
        }
        let dt = match explicit_dt {
            Some(dt) if dt.is_finite() && dt > 0.0 => dt,
            Some(_) => 0.0,
            None => match (self.last_engine_time, readout.engine_time.is_finite()) {
                (Some(prev), true) if readout.engine_time >= prev => readout.engine_time - prev,
                _ => 0.0,
            },
        };
        Self::step_rc(&mut self.torque, readout.torque, dt);
        Self::step_rc(&mut self.power, readout.power, dt);
        self.last_engine_time = readout
            .engine_time
            .is_finite()
            .then_some(readout.engine_time);
        self.last_raw_torque_bits = readout.torque.to_bits();
        self.last_raw_power_bits = readout.power.to_bits();
    }
}

/// The last few hundred frames of the two things that only make sense as a
/// trend: revs and exhaust flow.
///
/// A ring buffer with a fixed capacity, because a shell must not grow without
/// bound while somebody holds the throttle open.
#[derive(Clone, Debug)]
pub struct History {
    rpm: VecDeque<f64>,
    flow: VecDeque<f64>,
    capacity: usize,
    samples: VecDeque<Readout>,
    dyno: crate::dyno::Capture,
    gauge_rc: GaugeRcState,
    cam_intake_kpa: [f64; CAM_BINS],
    cam_exhaust_kpa: [f64; CAM_BINS],
    cam_angle_deg: f64,
}

impl History {
    pub fn new(capacity: usize) -> Self {
        Self {
            rpm: VecDeque::with_capacity(capacity),
            flow: VecDeque::with_capacity(capacity),
            capacity: capacity.max(2),
            samples: VecDeque::new(),
            dyno: crate::dyno::Capture::new(capacity),
            gauge_rc: GaugeRcState::default(),
            cam_intake_kpa: [f64::NAN; CAM_BINS],
            cam_exhaust_kpa: [f64::NAN; CAM_BINS],
            cam_angle_deg: f64::NAN,
        }
    }

    /// Display-only gauge/numeric readout value:
    /// - `Torque` & `Power`: causal `RC = 0.1 s` low-pass filter tracked by
    ///   [`History::push_with_dt`] / [`History::push`], falling back to raw
    ///   when called with an unpushed synthetic [`Readout`].
    /// - Selected continuous metrics: trailing 0.25 simulated-second,
    ///   time-weighted mean (stopping at non-finite gaps).
    ///
    /// Raw `Readout` values, `History::samples`, and `dyno::Capture` are never
    /// mutated.
    pub fn numeric_value(&self, channel: crate::telemetry::Channel, current: &Readout) -> f64 {
        use crate::telemetry::Channel;
        let raw = channel.value(current);
        if matches!(channel, Channel::Torque | Channel::Power) {
            if !raw.is_finite() {
                return raw;
            }
            let matches_latest = self.samples.back().is_some_and(|back| {
                let same_time = match (
                    back.engine_time.is_finite(),
                    current.engine_time.is_finite(),
                ) {
                    (true, true) => back.engine_time == current.engine_time,
                    (false, false) => true,
                    _ => false,
                };
                same_time
                    && match channel {
                        Channel::Torque => self.gauge_rc.last_raw_torque_bits == raw.to_bits(),
                        Channel::Power => self.gauge_rc.last_raw_power_bits == raw.to_bits(),
                        _ => false,
                    }
            });
            if matches_latest {
                if let Some(filtered) = match channel {
                    Channel::Torque => self.gauge_rc.torque,
                    Channel::Power => self.gauge_rc.power,
                    _ => None,
                } {
                    return filtered;
                }
            }
            return raw;
        }
        if !matches!(
            channel,
            Channel::Rpm
                | Channel::Speed
                | Channel::Flow
                | Channel::ManifoldPressure
                | Channel::Exhaust
                | Channel::IntakeAfr
                | Channel::VolumetricEfficiency
                | Channel::ExhaustTemperature
                | Channel::IntakeFlow
                | Channel::WheelPower
                | Channel::AbsorberPower
                | Channel::ClutchHeat
                | Channel::RollerStorage
        ) || !raw.is_finite()
            || !current.engine_time.is_finite()
        {
            return raw;
        }
        if self
            .samples
            .back()
            .is_some_and(|r| r.engine_time > current.engine_time)
        {
            return raw;
        }
        let cutoff = current.engine_time - 0.25;
        let mut end = current.engine_time;
        let mut value = raw;
        let (mut sum, mut duration) = (0.0, 0.0);
        for sample in self.samples.iter().rev() {
            if !sample.engine_time.is_finite() {
                break;
            }
            if sample.engine_time > end {
                break; // Never blend across an engine-clock rewind.
            }
            if sample.engine_time == end {
                continue;
            }
            let start = sample.engine_time.max(cutoff);
            let dt = end - start;
            sum += value * dt;
            duration += dt;
            if start <= cutoff {
                break;
            }
            value = channel.value(sample);
            if !value.is_finite() {
                break;
            }
            end = sample.engine_time;
        }
        if duration > 0.0 {
            sum / duration
        } else {
            raw
        }
    }

    /// Snapshot the 360-bin camshaft-cycle pressure traces directly from `Simulator`
    /// without storing per-frame 5.7 KB arrays in the time-history ring buffer.
    pub fn update_cam_pressures(&mut self, simulator: &Simulator) {
        let (intake, exhaust) = simulator.cam_pressure_traces();
        self.cam_intake_kpa = *intake;
        self.cam_exhaust_kpa = *exhaust;
        self.cam_angle_deg = simulator.cam_angle_degrees();
    }

    pub fn set_cam_pressure_bin(&mut self, degree: usize, intake_kpa: f64, exhaust_kpa: f64) {
        if degree < CAM_BINS {
            self.cam_intake_kpa[degree] = intake_kpa;
            self.cam_exhaust_kpa[degree] = exhaust_kpa;
        }
    }

    pub fn set_cam_angle_deg(&mut self, angle_deg: f64) {
        self.cam_angle_deg = angle_deg;
    }

    pub fn cam_pressures(&self) -> (&CamTrace, &CamTrace, f64) {
        (
            &self.cam_intake_kpa,
            &self.cam_exhaust_kpa,
            self.cam_angle_deg,
        )
    }

    pub fn push(&mut self, readout: &Readout) {
        self.push_inner(readout, None);
    }

    /// Appends a frame with an explicit frame duration `dt` (seconds) for the
    /// `RC = 0.1 s` torque and power gauge filter, keeping raw `Readout`
    /// fields, `History::samples`, and `dyno::Capture` unmodified.
    pub fn push_with_dt(&mut self, readout: &Readout, dt: f64) {
        self.push_inner(readout, Some(dt));
    }

    fn push_inner(&mut self, readout: &Readout, explicit_dt: Option<f64>) {
        if self.rpm.len() == self.capacity {
            self.rpm.pop_front();
            self.flow.pop_front();
        }
        if self.samples.len() == self.capacity {
            self.samples.pop_front();
        }
        self.gauge_rc.update(readout, explicit_dt);
        self.samples.push_back(*readout);
        self.dyno.push(readout);
        self.rpm.push_back(readout.rpm);
        self.flow.push_back(readout.exhaust_flow);
    }

    pub fn len(&self) -> usize {
        self.rpm.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rpm.is_empty()
    }

    pub fn samples(&self) -> impl DoubleEndedIterator<Item = &Readout> + ExactSizeIterator + Clone {
        self.samples.iter()
    }
    /// Measured dyno points, never mixed with the frame-history axis.
    pub fn dyno_points(&self) -> impl Iterator<Item = &(f64, f64, f64)> {
        self.dyno
            .selected()
            .into_iter()
            .flat_map(|run| run.points.iter())
    }
    pub fn dyno_wheel_points(&self) -> impl Iterator<Item = &(f64, f64)> {
        self.dyno
            .selected()
            .into_iter()
            .flat_map(|run| run.wheel_points.iter())
    }
    pub fn dyno_latest_point(&self) -> Option<&(f64, f64, f64)> {
        self.dyno.selected().and_then(|run| run.points.back())
    }
    /// Selected run's full-run peaks, including samples evicted from the curve.
    pub fn dyno_peaks(&self) -> (Option<(f64, f64)>, Option<(f64, f64)>) {
        self.dyno
            .selected()
            .map_or((None, None), |r| (r.peak_torque, r.peak_power))
    }
    pub fn dyno_run_is_hold(&self) -> bool {
        self.dyno.selected().is_some_and(|run| run.hold)
    }
    pub fn begin_dyno_run(&mut self) {
        self.dyno.begin();
    }
    pub fn clear_dyno_runs(&mut self) {
        self.dyno.clear();
    }
    pub fn navigate_dyno_run(&mut self, step: i32) {
        self.dyno.navigate(step);
    }
    pub fn apply_dyno_action(&mut self, action: crate::telemetry::DynoAction) {
        use crate::telemetry::DynoAction;
        match action {
            DynoAction::Previous => self.navigate_dyno_run(-1),
            DynoAction::Next => self.navigate_dyno_run(1),
            DynoAction::New => self.begin_dyno_run(),
            DynoAction::Clear => self.clear_dyno_runs(),
        }
    }
    pub fn dyno_run_label(&self) -> String {
        self.dyno.selected().map_or_else(
            || "NO CAPTURE".into(),
            |run| {
                let mode = if run.points.is_empty() {
                    "PENDING"
                } else if run.hold {
                    "HOLD"
                } else {
                    "SWEEP"
                };
                let state = if run.limiter_stopped {
                    "STOPPED AT LIMITER"
                } else if self.dyno.selected_is_armed() {
                    "ARMED"
                } else if self.dyno.is_capturing_selected() {
                    "LIVE"
                } else {
                    "STORED"
                };
                let mut label = format!(
                    "RUN {} / {mode} / {state} / {} POINTS",
                    run.id,
                    run.points.len()
                );
                if let Some(gear) = run.gear {
                    label.push_str(&format!(" / GEAR {}", gear + 1));
                }
                if run.discarded > 0 {
                    label.push_str(&format!(" / {} OLDER POINTS DROPPED", run.discarded));
                }
                label
            },
        )
    }
    pub fn dyno_run_count(&self) -> usize {
        self.dyno.len()
    }
    /// Thirty seconds of nominal frame history and a separately bounded 4096
    /// points per dyno run. Retaining runs never extends the time-history axis.
    pub fn for_dashboard(fps: f64) -> Self {
        let capacity = if fps.is_finite() {
            (fps * 30.).ceil().clamp(2., 18000.) as usize
        } else {
            1800
        };
        let mut h = Self::new(capacity);
        h.dyno = crate::dyno::Capture::new(4096);
        h
    }

    pub fn rpm(&self) -> impl Iterator<Item = f64> + '_ {
        self.rpm.iter().copied()
    }

    pub fn flow(&self) -> impl Iterator<Item = f64> + '_ {
        self.flow.iter().copied()
    }
}

/// The eleven colours `configure()` derives, in the form the framebuffer wants.
#[derive(Clone, Copy, Debug)]
pub struct Colours {
    pub background: Rgba8,
    pub foreground: Rgba8,
    pub shadow: Rgba8,
    pub highlight1: Rgba8,
    pub highlight2: Rgba8,
    pub pink: Rgba8,
    pub red: Rgba8,
    pub orange: Rgba8,
    pub yellow: Rgba8,
    pub blue: Rgba8,
    pub green: Rgba8,
}

impl Colours {
    pub fn from_configuration(configuration: &Configuration) -> Self {
        let c =
            |colour: engine_sim_app::settings::Rgba| Rgba8::linear(colour.r, colour.g, colour.b);

        Self {
            background: c(configuration.background),
            foreground: c(configuration.foreground),
            shadow: c(configuration.shadow),
            highlight1: c(configuration.highlight1),
            highlight2: c(configuration.highlight2),
            pink: c(configuration.pink),
            red: c(configuration.red),
            orange: c(configuration.orange),
            yellow: c(configuration.yellow),
            blue: c(configuration.blue),
            green: c(configuration.green),
        }
    }

    /// The original's defaults, for a shell with no settings file.
    pub fn default_palette() -> Self {
        Self::from_configuration(&Configuration::from_settings(
            &ApplicationSettings::default(),
        ))
    }
}

/// The bar's upper bound: at least 8 000 rpm, otherwise the engine's own redline
/// rounded up to the next thousand, so every asset's scale is its own.
pub fn rev_scale(redline: f64) -> f64 {
    let redline = if redline.is_finite() {
        redline.max(0.0)
    } else {
        0.0
    };
    (redline / 1000.0).ceil().mul_add(1000.0, 0.0).max(8000.0)
}

/// Where the redline sits on the bar, as a fraction: zero when the engine does not
/// declare one.
///
/// `fraction(0.0, 8000.0)` is zero, and a red zone that starts at zero paints the
/// whole bar red -- which is what a script that never sets `redline` produced.
pub fn red_zone(redline: f64, max: f64) -> f64 {
    if !(redline > 0.0) {
        return 0.0;
    }
    fraction(redline, max)
}

/// Where `value` sits on a 0-to-`max` bar, clamped. A number that is not finite
/// sits at zero rather than turning the whole bar into nonsense.
pub fn fraction(value: f64, max: f64) -> f64 {
    if !value.is_finite() || max <= 0.0 {
        return 0.0;
    }
    (value / max).clamp(0.0, 1.0)
}

/// How a plot draws its samples.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    /// One bar per sample.
    Bars,
    /// A polyline through the samples.
    Line,
}

/// A frame of the dashboard: a title bar, a rev bar with the engine's redline, the
/// big numbers, a rolling exhaust-flow plot, the throttle, and the gear.
#[derive(Clone, Debug)]
pub struct Dashboard {
    pub(crate) width: usize,
    pub(crate) height: usize,
    pub(crate) page_scroll: i32,
    pub(crate) frame_rate: crate::debug_panel::FrameRate,
    pub(crate) page_drag: bool,
    colours: Colours,
    pub telemetry: crate::telemetry::Telemetry,
    pub(crate) engine_name: String,
    pub schematic: crate::schematic::Schematic,
    pub(crate) scratch: std::cell::RefCell<crate::ivory::RenderScratch>,
}

impl Dashboard {
    pub fn new(width: usize, height: usize, colours: Colours) -> Self {
        Self {
            width,
            height,
            page_scroll: 0,
            frame_rate: Default::default(),
            page_drag: false,
            colours,
            scratch: Default::default(),
            schematic: crate::schematic::Schematic::default(),
            telemetry: crate::telemetry::Telemetry::default(),
            engine_name: "NO SCRIPT LOADED".into(),
        }
    }

    /// Snapshot geometry from the loaded engine, never a sample schematic.
    pub fn with_engine(mut self, simulator: &Simulator) -> Self {
        self.schematic = crate::schematic::Schematic::from_simulator(simulator);
        self
    }

    pub fn with_engine_name(mut self, path: &str) -> Self {
        self.telemetry.record_engine(path);
        self.engine_name = path.rsplit(['/', '\\']).next().unwrap_or(path).to_string();
        self
    }

    /// Change the render target without replacing controls, layout, loaded
    /// geometry or history. The logical F1 canvas stays 1280x800.
    pub fn resize(&mut self, width: usize, height: usize) {
        assert!(width >= 64 && height >= 64);
        self.width = width;
        self.height = height;
        let debug_open = self.telemetry.debug_open;
        self.telemetry.cancel_pointer();
        self.telemetry.debug_open = debug_open;
        self.page_drag = false;
    }

    pub fn colours(&self) -> &Colours {
        &self.colours
    }

    /// Draws one frame. The layout is in fractions of the frame so the same
    /// dashboard is legible at 640x360 and at 1280x720; the font is integer
    /// scaled, which is why the scale is computed from the height rather than
    /// fixed.
    pub(crate) fn draw_content(
        &self,
        frame: &mut Framebuffer,
        readout: &Readout,
        history: &History,
    ) {
        assert_eq!((frame.width(), frame.height()), (self.width, self.height));
        if crate::responsive::layout_mode(self.width, self.height)
            != crate::responsive::LayoutMode::Bars
        {
            self.draw_ivory(frame, readout, history);
            return;
        }
        let c = &self.colours;
        let w = self.width as i32;
        let h = self.height as i32;
        // Integer scales from the height, so the same layout is legible at 640x360
        // and at 1280x720: `small` for captions, `large` for the numbers that are
        // the point of the panel.
        let small = (h as f32 / 180.0).round().max(1.0) as i32;
        let large = small * 2;
        let small_h = font::text_height(small as usize) as i32;
        let large_h = font::text_height(large as usize) as i32;
        let margin = 4 * small;

        frame.clear(c.background);
        frame.stroke_rect(0, 0, w, h, c.shadow);

        // Title on the left, the three on/off states on the right.
        frame.text(
            margin,
            3 * small,
            small as usize,
            "ENGINE SIMULATOR",
            c.highlight1,
        );
        let state = format!(
            "IGNITION {}  STARTER {}  DYNO {}",
            on_off(readout.ignition),
            on_off(readout.starter),
            dyno_state(readout)
        );
        let state_width = font::text_width(&state, small as usize) as i32;
        frame.text(
            w - margin - state_width,
            3 * small,
            small as usize,
            &state,
            c.foreground.dim(0.55),
        );

        // The rev bar: zero to the engine's own ceiling, the redline zone in red,
        // the live value inset inside it so the zone stays visible past the
        // redline instead of being painted over.
        let bar_x = margin;
        let bar_y = 10 * small;
        let bar_w = w - 2 * margin;
        let bar_h = 4 * small;
        let max_revs = rev_scale(readout.redline);

        frame.fill_rect(bar_x, bar_y, bar_w, bar_h, c.shadow);
        let red_zone = red_zone(readout.redline, max_revs);
        if red_zone > 0.0 {
            let redline_x = bar_x + (red_zone * bar_w as f64) as i32;
            frame.fill_rect(redline_x, bar_y, bar_x + bar_w - redline_x, bar_h, c.red);
        }
        let filled = (fraction(readout.rpm, max_revs) * bar_w as f64) as i32;
        frame.fill_rect(
            bar_x,
            bar_y + small / 2,
            filled,
            bar_h - small,
            c.highlight2,
        );
        frame.stroke_rect(bar_x, bar_y, bar_w, bar_h, c.foreground);

        // A tick and a label every two thousand revs, under the bar.
        let mut revs = 0.0;
        while revs <= max_revs + 1.0 {
            let x = bar_x + (fraction(revs, max_revs) * bar_w as f64) as i32;
            frame.fill_rect(x, bar_y + bar_h, small.max(1) / 2 + 1, small, c.foreground);
            if (revs / 1000.0) % 2.0 == 0.0 {
                let label = format!("{}", revs as i32 / 1000);
                let width = font::text_width(&label, small as usize) as i32;
                let label_x = (x - width / 2).max(bar_x);
                frame.text(
                    label_x,
                    bar_y + bar_h + small,
                    small as usize,
                    &label,
                    c.foreground.dim(0.45),
                );
            }
            revs += 1000.0;
        }

        // Revs, large, with the unit under it: the number a driver looks at.
        let top = bar_y + bar_h + 3 * small + small_h;
        frame.text(
            margin,
            top,
            large as usize,
            &format!("{:.0}", readout.rpm),
            c.foreground,
        );
        frame.text(
            margin,
            top + large_h + small,
            small as usize,
            "RPM",
            c.foreground.dim(0.65),
        );

        // The gear, the other number a driver looks at, at the same size and in a
        // column of its own: at a quarter of the width, because a column that moved
        // with the width of the rev counter would jitter once a second.
        let gear_text = gear_label(readout.gear);
        let gear_x = w / 4;
        let gear_colour = if readout.gear < 0 {
            c.foreground
        } else {
            c.yellow
        };
        frame.text(gear_x, top, large as usize, &gear_text, gear_colour);
        frame.text(
            gear_x,
            top + large_h + small,
            small as usize,
            "GEAR",
            c.foreground.dim(0.65),
        );

        // The three gauges, stacked: a caption and its number, spaced by the size
        // of the tallest thing in the row rather than by a guess.
        let column = w / 2 + margin;
        let row_step = large_h + small_h + 4 * small;
        // The dyno's speed is the fourth row, and only while the dyno is engaged:
        // it is the number a sweep moves, and a row that is always there would be
        // a lie the rest of the time (there is no dyno speed when there is no
        // dyno). It is last so that the three gauges do not move when it appears.
        let stats = [
            (
                "TORQUE",
                format!(
                    "{:.0}",
                    history.numeric_value(crate::telemetry::Channel::Torque, readout)
                ),
                "NM",
            ),
            (
                "POWER",
                format!(
                    "{:.0}",
                    history.numeric_value(crate::telemetry::Channel::Power, readout)
                ),
                "KW",
            ),
            ("EXHAUST", format!("{:.3}", readout.exhaust_flow), "L/S"),
            ("DYNO", format!("{:.0}", readout.dyno_rpm), "RPM"),
        ];
        let rows = if readout.dyno { stats.len() } else { 3 };
        for (index, (caption, value, unit)) in stats.iter().take(rows).enumerate() {
            let y = top + index as i32 * row_step;
            frame.text(column, y, small as usize, caption, c.foreground.dim(0.65));
            frame.text(
                column,
                y + small_h + small,
                large as usize,
                value,
                c.foreground,
            );
            let value_width = font::text_width(value, large as usize) as i32;
            frame.text(
                column + value_width + small,
                y + small_h + small + large_h - small_h,
                small as usize,
                unit,
                c.foreground.dim(0.65),
            );
        }

        // First-run help, under the rev counter: a window is not a keyboard, and
        // nothing else on the frame says which keys start the engine. It goes away
        // once the ignition is on -- by then the keys have been learned and the
        // space belongs to the engine.
        if !readout.ignition {
            let hint_y = top + large_h + small + small_h + 2 * small;
            for (index, line) in KEYS.iter().enumerate() {
                frame.text(
                    margin,
                    hint_y + index as i32 * (small_h + small),
                    small as usize,
                    line,
                    c.foreground.dim(0.5),
                );
            }
        }

        // Two plots, because a trend is the one thing a number cannot show: revs
        // in the space the original gives its 3D view, exhaust flow under it.
        let bottom_plot_h = 12 * small;
        let bottom_plot_y = h - 10 * small - bottom_plot_h;
        let top_plot_y = top + rows as i32 * row_step;
        let top_plot_h = bottom_plot_y - small_h - 2 * small - top_plot_y;
        // A frame too short to hold both plots draws neither: a plot of negative
        // height is a rectangle the framebuffer clips into nonsense.
        if top_plot_h > small_h && bottom_plot_y > top_plot_y {
            self.plot(
                frame,
                bar_x,
                top_plot_y,
                bar_w,
                top_plot_h,
                history.rpm(),
                "REVS",
                max_revs,
                c.foreground,
                Style::Line,
            );
            self.plot(
                frame,
                bar_x,
                bottom_plot_y,
                bar_w,
                bottom_plot_h,
                history.flow(),
                "EXHAUST OUTLET",
                f64::NAN,
                c.green,
                Style::Bars,
            );
        }

        // Throttle along the bottom: the bar, and its caption centred on the bar
        // rather than below it -- a caption below the last row is a caption half
        // outside the frame, which is where this one used to be.
        let bar_h = 3 * small;
        let bottom = h - 3 * small - bar_h;
        let caption_y = bottom + (bar_h - small_h) / 2;
        let throttle_w = bar_w / 2;
        frame.fill_rect(bar_x, bottom, throttle_w, bar_h, c.shadow);
        let open = (fraction(readout.throttle, 1.0) * throttle_w as f64) as i32;
        frame.fill_rect(bar_x, bottom, open, bar_h, c.orange);
        frame.stroke_rect(bar_x, bottom, throttle_w, bar_h, c.foreground);
        frame.text(
            bar_x + throttle_w + 2 * small,
            caption_y,
            small as usize,
            "THROTTLE",
            c.foreground.dim(0.65),
        );
    }
}

impl Dashboard {
    /// A plot of `values`, scaled to `ceiling` or -- when `ceiling` is not a
    /// number -- to the largest value in the window, which is what makes the
    /// exhaust flow readable at any engine size.
    ///
    /// Revolutions get a line and flow gets bars, for the reason the two signals
    /// differ: revs is one smooth number per frame and a line is what it looks
    /// like, while flow is a per-frame quantity whose *envelope* is the shape, and
    /// bars show the envelope without pretending to be continuous.
    #[allow(clippy::too_many_arguments)]
    fn plot(
        &self,
        frame: &mut Framebuffer,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        values: impl Iterator<Item = f64>,
        caption: &str,
        ceiling: f64,
        colour: Rgba8,
        style: Style,
    ) {
        let small = (self.height as f32 / 180.0).round().max(1.0) as i32;
        frame.stroke_rect(x, y, width, height, self.colours.foreground.dim(0.3));
        frame.text(
            x + small,
            y - font::text_height(small as usize) as i32 - small / 2,
            small as usize,
            caption,
            self.colours.foreground.dim(0.65),
        );

        let values: Vec<f64> = values.collect();
        let peak = if ceiling.is_finite() {
            ceiling
        } else {
            values.iter().copied().fold(0.0f64, f64::max)
        };
        let peak = peak.max(0.001);
        let count = values.len().max(1);
        let step = (width as f64 / count as f64).max(1.0);

        let mut previous: Option<(i32, i32)> = None;
        for (index, value) in values.iter().enumerate() {
            let column = x + 1 + (index as f64 * step) as i32;
            let bar = (fraction(*value, peak) * (height - 2) as f64) as i32;
            let top = y + height - 1 - bar;

            match style {
                Style::Bars => {
                    frame.fill_rect(column, top, (step as i32 - 1).max(1), bar, colour);
                }
                Style::Line => {
                    match previous {
                        // The step between two frames is one sample wide, so the
                        // line is drawn as the vertical run at each column plus a
                        // pixel joining it to the last: a polyline without an
                        // antialiasing pass.
                        Some((last_x, last_y)) => {
                            let from = last_y.min(top);
                            let to = last_y.max(top);
                            for row in from..=to {
                                frame.put(last_x, row, colour);
                            }
                            for column in last_x..=column {
                                frame.put(column, top, colour);
                            }
                        }
                        None => frame.put(column, top, colour),
                    }
                    previous = Some((column, top));
                }
            }
        }
    }
}

fn on_off(value: bool) -> &'static str {
    if value {
        "ON"
    } else {
        "OFF"
    }
}

/// The dyno in one word. A dyno that is engaged and held is not a dyno that is
/// engaged and sweeping: the first pins the crank at a speed, the second drags it
/// along as the speed climbs, and the torque under them is the same measurement
/// taken two ways. `OFF` also covers a hold with no dyno, which the keys cannot
/// produce and the readout can.
fn dyno_state(readout: &Readout) -> &'static str {
    if !readout.dyno {
        "OFF"
    } else if readout.dyno_hold {
        "HOLD"
    } else {
        "ON"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    include!("../../engine-sim-core/fixtures/trx520.rs");

    fn steady() -> Readout {
        Readout {
            engine_time: 1.0,
            rpm: 4200.0,
            redline: 7800.0,
            throttle: 0.35,
            gear: 3,
            torque: 210.0,
            power: 92.0,
            exhaust_flow: 0.42,
            manifold_pressure: 68.2,
            exhaust_pressure: 104.8,
            clutch: 1.0,
            audio_queue_ms: 23.2,
            ignition: true,
            starter: false,
            dyno: true,
            dyno_hold: false,
            dyno_rpm: 3500.0,
            gear_count: 6,
            ..Default::default()
        }
    }

    /// The frame a readout draws, as a checksum and a count of pixels that are
    /// not the background. Two frames that differ are two frames that look
    /// different; the count keeps a "difference" that is one pixel from passing.
    fn drawn(dashboard: &Dashboard, readout: &Readout) -> (u64, usize) {
        let mut history = History::new(4);
        history.push(readout);
        let mut frame = Framebuffer::new(dashboard.width, dashboard.height);
        dashboard.draw(&mut frame, readout, &history);
        let background = Colours::default_palette().background.channels();
        let written = frame
            .pixels()
            .chunks(4)
            .filter(|pixel| *pixel != background)
            .count();
        (frame.xorshift(), written)
    }

    #[test]
    fn exhaust_flow_reads_collector_to_atmosphere_outlet_and_nan_when_zero_steps() {
        let mut sim = build_simulator();
        let initial = Readout::from_simulator(&sim, 0.0);
        assert!(initial.exhaust_flow.is_nan());

        let vol = sim.engine.exhausts[0].system.volume();
        sim.engine.exhausts[0].system.initialize(
            units::pressure(1.5, units::ATM),
            vol,
            600.0,
            engine_sim_core::Mix::DEFAULT,
            5,
        );
        sim.step(16);
        let after = Readout::from_simulator(&sim, 16.0 * sim.get_timestep());
        let expected = sim
            .collector_to_atmosphere_outlet_flow()
            .net_actual_litres_per_s()
            .expect("completed steps should measure collector outlet flow");
        assert_eq!(after.exhaust_flow, expected);
        assert!(after.exhaust_flow > 0.0);

        sim.step(0);
        let zero = Readout::from_simulator(&sim, 16.0 * sim.get_timestep());
        assert!(zero.exhaust_flow.is_nan());
    }

    #[test]
    fn gauge_rc_filter_smooths_torque_and_power_display_without_mutating_raw_samples() {
        use crate::telemetry::Channel;

        let mut history = History::new(8);
        history.begin_dyno_run();

        let r0 = Readout {
            engine_time: 0.0,
            rpm: 2000.0,
            torque: 100.0,
            power: 50.0,
            ..steady()
        };
        history.push_with_dt(&r0, 1.0 / 60.0);
        assert_eq!(history.numeric_value(Channel::Torque, &r0), 100.0);
        assert_eq!(history.numeric_value(Channel::Power, &r0), 50.0);

        // dt == RC (0.1 s) => alpha = 0.5 => exact midpoint of previous and raw.
        let r1 = Readout {
            engine_time: 0.1,
            rpm: 3000.0,
            torque: 200.0,
            power: 100.0,
            ..steady()
        };
        history.push_with_dt(&r1, 0.1);
        assert!((history.numeric_value(Channel::Torque, &r1) - 150.0).abs() < 1e-12);
        assert!((history.numeric_value(Channel::Power, &r1) - 75.0).abs() < 1e-12);

        // Raw samples and dyno capture remain unsmoothed.
        assert_eq!(r1.torque, 200.0);
        assert_eq!(r1.power, 100.0);
        assert_eq!(history.samples().next_back().unwrap().torque, 200.0);
        assert_eq!(history.samples().next_back().unwrap().power, 100.0);
        assert_eq!(history.dyno_latest_point(), Some(&(3000.0, 200.0, 100.0)));

        // Unpushed synthetic readout falls back to raw.
        let synthetic = Readout {
            engine_time: 0.1,
            torque: 260.0,
            power: 130.0,
            ..steady()
        };
        assert_eq!(history.numeric_value(Channel::Torque, &synthetic), 260.0);

        // `NaN` clears filter state; next valid sample re-initializes directly.
        let nan_sample = Readout {
            engine_time: 0.2,
            torque: f64::NAN,
            power: f64::NAN,
            ..steady()
        };
        history.push_with_dt(&nan_sample, 0.1);
        assert!(history.numeric_value(Channel::Torque, &nan_sample).is_nan());
        assert!(history.numeric_value(Channel::Power, &nan_sample).is_nan());

        let recovered = Readout {
            engine_time: 0.3,
            torque: 80.0,
            power: 40.0,
            ..steady()
        };
        history.push_with_dt(&recovered, 0.1);
        assert_eq!(history.numeric_value(Channel::Torque, &recovered), 80.0);
        assert_eq!(history.numeric_value(Channel::Power, &recovered), 40.0);

        // Engine clock rewind resets filter directly, and implicit-dt `push` uses Δengine_time.
        let rewound = Readout {
            engine_time: 0.05,
            torque: 20.0,
            power: 10.0,
            ..steady()
        };
        history.push(&rewound);
        assert_eq!(history.numeric_value(Channel::Torque, &rewound), 20.0);

        let next_implicit = Readout {
            engine_time: 0.15,
            torque: 60.0,
            power: 30.0,
            ..steady()
        };
        history.push(&next_implicit);
        assert!((history.numeric_value(Channel::Torque, &next_implicit) - 40.0).abs() < 1e-12);
    }
    #[test]
    fn continuous_numeric_damping_preserves_raw_samples_and_discrete_controls() {
        use crate::telemetry::Channel;
        let mut history = History::new(10);
        let first = Readout {
            engine_time: 1.0,
            volumetric_efficiency: 80.0,
            gear: 0,
            ..Default::default()
        };
        let second = Readout {
            engine_time: 1.1,
            volumetric_efficiency: 120.0,
            gear: 1,
            ..Default::default()
        };
        let third = Readout {
            engine_time: 1.2,
            volumetric_efficiency: 80.0,
            gear: 2,
            ..Default::default()
        };
        for readout in [first, second, third] {
            history.push(&readout);
        }
        assert!(
            (history.numeric_value(Channel::VolumetricEfficiency, &third) - 100.0).abs() < 1e-9
        );
        assert_eq!(
            history.numeric_value(Channel::Gear, &third),
            Channel::Gear.value(&third)
        );
        assert_eq!(
            history.samples().nth(1).unwrap().volumetric_efficiency,
            120.0
        );
    }

    #[test]
    fn the_power_is_kilowatts_not_watts() {
        // `get_dyno_power` multiplies newton-metres by radians per second, so its
        // unit is the watt. A 92 kW engine at 4200 rpm makes this number.
        assert_eq!(kilowatts(92_000.0), 92.0);
        assert_eq!(kilowatts(0.0), 0.0);
        assert_eq!(kilowatts(-934.0), -0.934);
    }

    #[test]
    fn the_bar_uses_the_engines_own_ceiling() {
        assert_eq!(rev_scale(0.0), 8000.0);
        assert_eq!(rev_scale(7800.0), 8000.0);
        assert_eq!(rev_scale(9000.0), 9000.0);
        assert_eq!(rev_scale(9100.0), 10000.0);
        assert_eq!(rev_scale(f64::NAN), 8000.0);
        // A bar clamps rather than scrolling off the end.
        assert_eq!(fraction(12000.0, 8000.0), 1.0);
        assert_eq!(fraction(-5.0, 8000.0), 0.0);
        assert_eq!(fraction(f64::INFINITY, 8000.0), 0.0);
        assert_eq!(fraction(4000.0, 8000.0), 0.5);

        // An engine that declares no redline has no red zone, rather than the
        // whole bar being one.
        assert_eq!(red_zone(0.0, 8000.0), 0.0);
        assert_eq!(red_zone(-1.0, 8000.0), 0.0);
        assert_eq!(red_zone(f64::NAN, 8000.0), 0.0);
        assert_eq!(red_zone(7800.0, 8000.0), 0.975);
    }

    #[test]
    fn readout_from_simulator_reports_redline_in_rpm_not_rad_s() {
        use engine_sim_core::{
            drivetrain::{Transmission, Vehicle},
            engine::Engine,
            fuel::{Fuel, FuelParameters},
            function::Function,
            ignition::IgnitionModule,
        };
        use std::sync::Arc;
        let fuel = Arc::new(Fuel::new(FuelParameters {
            molecular_mass: 0.114,
            energy_density: 4.4e7,
            density: 750.0,
            turbulence_to_flame_speed_ratio: Arc::new(Function::new(4, 0.0)),
            molecular_afr: 12.5,
            burning_efficiency_randomness: 0.0,
            max_burning_efficiency: 0.9,
            max_dilution_effect: 10.0,
            max_turbulence_effect: 10.0,
            low_efficiency_attenuation: 1.0,
        }));
        let mut sim = Simulator::new(
            Engine::new(
                "redline".into(),
                fuel,
                Arc::new(Function::new(4, 0.0)),
                IgnitionModule::new(0, Arc::new(Function::new(4, 0.0)), 600.0, 0.5),
            ),
            Vehicle::default(),
            Transmission::default(),
        );
        sim.engine.redline = units::rpm(11_000.0);
        let readout = Readout::from_simulator(&sim, 0.0);
        assert!((readout.redline - 11_000.0).abs() < 1e-9);
        assert_eq!(rev_scale(readout.redline), 11_000.0);
        assert_eq!(red_zone(readout.redline, rev_scale(readout.redline)), 1.0);

        sim.engine.redline = units::rpm(8_400.0);
        let honda = Readout::from_simulator(&sim, 0.0);
        assert!((honda.redline - 8_400.0).abs() < 1e-9);
        assert_eq!(rev_scale(honda.redline), 9_000.0);
    }

    #[test]
    fn the_history_is_a_ring_and_holds_the_trend() {
        let mut history = History::new(4);
        for rpm in [1000.0, 2000.0, 3000.0, 4000.0, 5000.0, 6000.0] {
            history.push(&Readout {
                rpm,
                exhaust_flow: rpm / 1000.0,
                ..steady()
            });
        }
        assert_eq!(history.len(), 4);
        assert_eq!(
            history.rpm().collect::<Vec<_>>(),
            vec![3000.0, 4000.0, 5000.0, 6000.0]
        );
        assert_eq!(history.flow().last(), Some(6.0));
    }

    /// The frame a given readout draws, pinned. This is the shell's only
    /// regression test that is worth anything: it does not say the dashboard looks
    /// good, it says it still looks the *same*, and any change to the layout is a
    /// deliberate re-record of this number.
    /// The approved F1 keyboard banner is permanent, including with ignition on.
    #[test]
    fn the_keyboard_banner_is_permanent_and_ignition_remains_visible() {
        let dashboard = Dashboard::new(960, 540, Colours::default_palette());
        let history = History::new(4);

        let lit = |ignition: bool| {
            let mut frame = Framebuffer::new(960, 540);
            dashboard.draw(
                &mut frame,
                &Readout {
                    ignition,
                    ..steady()
                },
                &history,
            );
            let background = Colours::default_palette().background.channels();
            let written = frame
                .pixels()
                .chunks(4)
                .filter(|pixel| *pixel != background)
                .count();
            (written, frame.xorshift())
        };

        let (waiting, waiting_hash) = lit(false);
        let (running, running_hash) = lit(true);
        assert_eq!(waiting, running, "the permanent console fills both frames");
        assert_ne!(waiting_hash, running_hash);
        assert!(
            running > 0,
            "everything else is still drawn, hint or no hint"
        );

        let footer = |ignition| {
            let mut frame = Framebuffer::new(960, 540);
            dashboard.draw(
                &mut frame,
                &Readout {
                    ignition,
                    ..steady()
                },
                &history,
            );
            frame.pixels()[480 * 960 * 4..].to_vec()
        };
        assert_eq!(
            footer(false),
            footer(true),
            "keyboard banner remains visible after ignition"
        );
    }

    /// The transmission counts from zero with `-1` for neutral; a driver counts
    /// from one.
    #[test]
    fn the_gear_is_the_transmissions_plus_one() {
        assert_eq!(gear_label(-1), "N");
        assert_eq!(gear_label(0), "1");
        assert_eq!(gear_label(1), "2");
        assert_eq!(gear_label(5), "6");
    }

    #[test]
    fn a_steady_frame_is_the_same_frame_every_time() {
        let mut history = History::new(240);
        for _ in 0..240 {
            history.push(&steady());
        }

        let dashboard = Dashboard::new(960, 540, Colours::default_palette());
        let mut frame = Framebuffer::new(960, 540);
        dashboard.draw(&mut frame, &steady(), &history);

        let again = {
            let mut other = Framebuffer::new(960, 540);
            dashboard.draw(&mut other, &steady(), &history);
            other.xorshift()
        };
        assert_eq!(
            frame.xorshift(),
            again,
            "the same readout drew two different frames"
        );
        assert_ne!(frame.xorshift(), 0);

        // Not blank: a frame that is one colour is a layout bug, not a dashboard.
        let background = Colours::default_palette().background.channels();
        let pixels = frame.pixels();
        assert!(pixels.chunks_exact(4).any(|p| p != background));
    }

    #[test]
    fn an_empty_history_and_a_zero_readout_draw_without_panicking() {
        let dashboard = Dashboard::new(640, 360, Colours::default_palette());
        let mut frame = Framebuffer::new(640, 360);
        dashboard.draw(&mut frame, &Readout::default(), &History::new(240));
        assert_ne!(frame.xorshift(), 0);
    }

    /// The three words the header can say about the dyno, and the frame carrying
    /// the difference: a held dyno is not drawn like a sweeping one.
    #[test]
    fn the_dyno_says_whether_it_is_held_or_sweeping() {
        assert_eq!(
            dyno_state(&Readout {
                dyno: false,
                dyno_hold: true,
                ..steady()
            }),
            "OFF"
        );
        assert_eq!(dyno_state(&steady()), "ON");
        assert_eq!(
            dyno_state(&Readout {
                dyno_hold: true,
                ..steady()
            }),
            "HOLD"
        );

        let dashboard = Dashboard::new(960, 540, Colours::default_palette());
        let sweeping = drawn(&dashboard, &steady());
        let held = drawn(
            &dashboard,
            &Readout {
                dyno_hold: true,
                ..steady()
            },
        );
        assert_ne!(
            sweeping.0, held.0,
            "the word is in the frame or it is decoration"
        );
    }

    /// The dyno's speed is on the frame while the dyno is engaged -- it is the
    /// number a sweep moves -- and the row goes away with the dyno.
    #[test]
    fn the_dyno_row_is_there_only_while_the_dyno_is() {
        let dashboard = Dashboard::new(960, 540, Colours::default_palette());
        let slow = drawn(
            &dashboard,
            &Readout {
                dyno_rpm: 1000.0,
                ..steady()
            },
        );
        let fast = drawn(
            &dashboard,
            &Readout {
                dyno_rpm: 6000.0,
                ..steady()
            },
        );
        assert_ne!(slow.0, fast.0, "the dyno's speed is not drawn");

        let on = drawn(&dashboard, &steady());
        let off = drawn(
            &dashboard,
            &Readout {
                dyno: false,
                ..steady()
            },
        );
        assert_ne!(on.0, off.0, "the dyno state is visible");

        // With no dyno there is no dyno speed, so the number must not reach the
        // frame by another route.
        let other_speed = drawn(
            &dashboard,
            &Readout {
                dyno: false,
                dyno_rpm: 0.0,
                ..steady()
            },
        );
        assert_eq!(off.0, other_speed.0, "a speed drawn with the dyno off");
    }

    /// The shell's switches, not the simulator's: `driven` takes what the keys put
    /// in `Controls`, and changes nothing else about the readout.
    #[test]
    fn the_drivers_switches_come_from_the_keys() {
        let mut controls = Controls::default();
        controls.dyno_enabled = true;
        controls.dyno_hold = true;
        controls.dyno_speed = units::rpm(3000.0);
        let driven = Driven::from(&controls);
        assert!(driven.dyno && driven.dyno_hold && !driven.starter);
        assert!(
            (driven.dyno_rpm - 3000.0).abs() < 1e-9,
            "{}",
            driven.dyno_rpm
        );

        let folded = Readout {
            rpm: 4200.0,
            ..steady()
        }
        .driven(driven);
        assert!(folded.dyno && folded.dyno_hold && !folded.starter);
        assert_eq!(
            folded.dyno_rpm, driven.dyno_rpm,
            "to the last place the units allow"
        );
        assert!((folded.dyno_rpm - 3000.0).abs() < 1e-12);
        assert_eq!(folded.rpm, 4200.0, "and nothing else moved");
    }

    #[test]
    fn readout_from_simulator_populates_new_telemetry_and_guards_empty_manifolds() {
        let mut sim = build_simulator();
        sim.synthesizer
            .initialize_impulse_response(&[16000, 8000, 0, 0], 1.0, 0);
        sim.set_starter_enabled(true);
        sim.set_clutch_pressure(0.65);
        sim.step(32);
        sim.render_audio_block();

        let readout = Readout::from_simulator(&sim, 0.25);
        assert!(readout.manifold_pressure.is_finite() && readout.manifold_pressure > 0.0);
        assert!(readout.exhaust_pressure.is_finite() && readout.exhaust_pressure > 0.0);
        assert!((readout.clutch - 0.65).abs() < 1e-12);
        assert!(readout.audio_queue_ms.is_finite() && readout.audio_queue_ms >= 0.0);
        assert!(readout.exhaust_temperature.is_finite());
        assert!(readout.intake_flow.is_finite());
        assert!(readout.volumetric_efficiency.is_nan());
        sim.engine.calculate_displacement();
        let readout = Readout::from_simulator(&sim, 0.25);
        assert!(readout.volumetric_efficiency.is_finite());
        assert_eq!(readout.simulation_frequency, sim.simulation_frequency);
        assert!(readout.fps.is_nan());
        assert_eq!(readout.with_fps(59.5).fps, 59.5);
        assert!(readout.with_fps(-1.0).fps.is_nan());
        assert!(readout.with_fps(f64::NAN).fps.is_nan());

        let mut history = History::new(4);
        history.update_cam_pressures(&sim);
        let (cam_in, cam_ex, cam_deg) = history.cam_pressures();
        assert!(cam_deg.is_finite() && (0.0..=360.0).contains(&cam_deg));
        assert!(cam_in.iter().any(|v| v.is_finite()));
        assert!(cam_ex.iter().any(|v| v.is_finite()));

        let fuel = Arc::new(Fuel::new(FuelParameters {
            molecular_mass: 0.114,
            energy_density: 4.4e7,
            density: 750.0,
            turbulence_to_flame_speed_ratio: Arc::new(Function::new(4, 0.0)),
            molecular_afr: 12.5,
            burning_efficiency_randomness: 0.0,
            max_burning_efficiency: 0.9,
            max_dilution_effect: 10.0,
            max_turbulence_effect: 10.0,
            low_efficiency_attenuation: 1.0,
        }));
        let empty = Simulator::new(
            Engine::new(
                "empty".into(),
                fuel,
                Arc::new(Function::new(4, 0.0)),
                IgnitionModule::new(0, Arc::new(Function::new(4, 0.0)), 600.0, 0.5),
            ),
            Vehicle::default(),
            Transmission::default(),
        );
        let empty_readout = Readout::from_simulator(&empty, 0.0);
        assert!(empty_readout.manifold_pressure.is_nan());
        assert!(empty_readout.exhaust_pressure.is_nan());
        assert!(empty_readout.exhaust_temperature.is_nan());
        assert!(empty_readout.intake_flow.is_nan());
        assert!(empty_readout.volumetric_efficiency.is_nan());
        let empty_freq = empty_readout.simulation_frequency;
        assert_eq!(empty_freq, empty.simulation_frequency);
        assert!(empty_readout.fps.is_nan());
        assert_eq!(empty_readout.clutch, 0.0);
        assert!(empty_readout.audio_queue_ms.is_finite());
    }
}
