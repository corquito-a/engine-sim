//! Port of `include/simulator.h`, `src/simulator.cpp`,
//! `include/piston_engine_simulator.h` and `src/piston_engine_simulator.cpp`.
//!
//! The audio path is wired in: `write_to_synthesizer` builds the per-exhaust
//! flow signal (including the pipe-length delay), and `synthesizer` turns it
//! into 44.1 kHz `int16` audio. The rendering "thread" of the original is
//! replaced by an explicit [`Simulator::render_audio_block`] call, which makes
//! the audio output reproducible sample-for-sample.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use crate::constants;
use crate::drivetrain::{Dynamometer, StarterMotor, Transmission, Vehicle, VehicleDragConstraint};
use crate::dsp::DelayFilter;
use crate::engine::Engine;
use crate::fuel::Rng;
use crate::scs::{
    ClutchConstraint, Constraint, FixedPositionConstraint, ForceGenerator, LineConstraint,
    LinkConstraint, RigidBody, RigidBodySystem, RotationFrictionConstraint,
};
use crate::synth::{AudioParameters, Synthesizer, SynthesizerParameters};
use crate::units;
use engine_sim_maths::Maths;

/// `Simulator::DynoTorqueSamples`
pub const DYNO_TORQUE_SAMPLES: usize = 512;

/// Number of 1-degree bins covering one full 360-degree camshaft cycle (720-degree 4-stroke crank cycle).
pub const CAM_PRESSURE_SAMPLES: usize = 360;

/// Fixed 360-degree camshaft-cycle pressure trace in kPa.
pub type CamPressureTrace = [f64; CAM_PRESSURE_SAMPLES];

/// `Simulator`
/// The widest convolution pass the audio path asks for; `Synthesizer::render_block`
/// uses the same number, so a block rendered on the worker batching is identical.
const SYNTH_BLOCK_WIDTH: usize = 8;

pub struct Simulator {
    pub engine: Engine,
    pub vehicle: Arc<Vehicle>,
    pub transmission: Arc<Mutex<Transmission>>,

    pub solver: RigidBodySystem,

    pub simulation_speed: f64,
    pub target_synthesizer_latency: f64,
    pub simulation_frequency: f64,
    pub steps: usize,
    pub current_iteration: usize,

    pub filtered_engine_speed: f64,
    pub dyno_torque_samples: [f64; DYNO_TORQUE_SAMPLES],
    pub last_dyno_torque_sample: i32,

    /// Read-only 1-degree camshaft-cycle pressure snapshots (kPa, NaN until visited).
    pub cam_intake_pressure_samples: [f64; CAM_PRESSURE_SAMPLES],
    pub cam_exhaust_pressure_samples: [f64; CAM_PRESSURE_SAMPLES],
    pub last_cam_pressure_sample: i32,

    pub physics_processing_time: f64,
    pub simulation_start: Instant,

    /// `Simulator::m_synthesizer`
    pub synthesizer: Synthesizer,

    /// Set when the audio block is rendered on a worker (see `audio.rs`). The
    /// default is inline: that is the reproducible path every trace and gate was
    /// recorded on, and the application opts in.
    audio_pipeline: Option<crate::audio::AudioPipeline>,
    /// Output retained across renderer mode changes. It must not be copied
    /// back through the fixed-size synthesizer ring (which can wrap/drop it).
    pending_output: VecDeque<i16>,

    /// This frame's input samples, held back while a block is being rendered --
    /// the worker owns the synthesizer then, so nothing may write into it.
    pending_input: Vec<f64>,

    /// `set_input_sample_rate` for the block about to be dispatched: applying it
    /// on the frame thread would touch a synthesizer the worker owns.
    pending_input_sample_rate: Option<f64>,
    audio_input_failed: bool,

    /// Audio samples handed to the renderer so far, whether or not they have been
    /// collected yet. A run loop asks this rather than the audio it has read: with
    /// the asynchronous renderer the last block is always still in flight, and a
    /// loop that counted collected samples would render one block too many.
    rendered_samples: usize,

    /// `synthesizer.get_latency()` as of the last `end_frame`. `start_frame`
    /// reads it while a block is in flight, when the synthesizer itself is not
    /// here to ask.
    synthesizer_latency: f64,
    /// `PistonEngineSimulator::m_delayFilters` — one per cylinder, delaying the
    /// exhaust pulse by the header-primary + pipe length.
    pub delay_filters: Vec<DelayFilter>,
    corrected_exhaust_delay: bool,
    exhaust_delay_sample_rate: f64,

    // constraint handles (indices into `solver.constraints`)
    pub crank_constraints: Vec<usize>,
    pub cylinder_wall_constraints: Vec<usize>,
    pub link_constraints: Vec<usize>,
    pub crankshaft_friction_constraints: Vec<usize>,
    pub dyno_constraint: usize,
    pub starter_constraint: usize,

    pub vehicle_mass_body: usize,
    pub(crate) transmission_constraint: usize,
    pub(crate) road_drag_constraint: usize,
    pub(crate) road_config: Option<crate::rolling_road::RollingRoadConfig>,
    pub(crate) road_session: Option<crate::rolling_road::Session>,
    pub(crate) road_meter: crate::rolling_road::Meter,
    pub(crate) road_hold: bool,
    pub(crate) road_error: Option<String>,

    pub fluid_simulation_steps: usize,
    pub exhaust_flow_staging_buffer: Vec<f64>,
    /// One chamber volume per cylinder for the current timestep. `getVolume` is
    /// read once per timestep here and consumed by `chamber.update` and by every
    /// one of the fluid sub-steps' `chamber.flow` calls; the bodies do not move
    /// inside `simulate_step_internal`, so those are one value, not nine reads.
    pub chamber_volumes: Vec<f64>,

    outlet_measurement_enabled: bool,
    interval_completed_steps: usize,
    completed_outlet_flow: crate::parts::OutletFlowMeasurement,

    pub rng: Rng,
}

impl Simulator {
    /// `Simulator::initialize` + `PistonEngineSimulator::loadSimulation`.
    pub fn new(engine: Engine, vehicle: Vehicle, transmission: Transmission) -> Self {
        let vehicle = Arc::new(vehicle);

        let mut sim = Self {
            engine,
            vehicle: vehicle.clone(),
            transmission: Arc::new(Mutex::new(transmission)),
            solver: RigidBodySystem::new(),
            simulation_speed: 1.0,
            target_synthesizer_latency: 0.1,
            simulation_frequency: 10000.0,
            steps: 0,
            current_iteration: 0,
            filtered_engine_speed: 0.0,
            dyno_torque_samples: [0.0; DYNO_TORQUE_SAMPLES],
            last_dyno_torque_sample: 0,
            cam_intake_pressure_samples: [f64::NAN; CAM_PRESSURE_SAMPLES],
            cam_exhaust_pressure_samples: [f64::NAN; CAM_PRESSURE_SAMPLES],
            last_cam_pressure_sample: -1,
            physics_processing_time: 0.0,
            simulation_start: Instant::now(),
            synthesizer: Synthesizer::new(),
            delay_filters: Vec::new(),
            corrected_exhaust_delay: true,
            exhaust_delay_sample_rate: 10000.0,
            crank_constraints: Vec::new(),
            cylinder_wall_constraints: Vec::new(),
            link_constraints: Vec::new(),
            crankshaft_friction_constraints: Vec::new(),
            dyno_constraint: usize::MAX,
            starter_constraint: usize::MAX,
            vehicle_mass_body: usize::MAX,
            transmission_constraint: usize::MAX,
            road_drag_constraint: usize::MAX,
            road_config: None,
            road_session: None,
            road_meter: Default::default(),
            road_hold: false,
            road_error: None,
            fluid_simulation_steps: 8,
            exhaust_flow_staging_buffer: Vec::new(),
            chamber_volumes: Vec::new(),
            outlet_measurement_enabled: true,
            interval_completed_steps: 0,
            completed_outlet_flow: crate::parts::OutletFlowMeasurement::zero_steps(),
            audio_pipeline: None,
            pending_output: VecDeque::new(),
            rendered_samples: 0,
            pending_input: Vec::new(),
            pending_input_sample_rate: None,
            audio_input_failed: false,
            synthesizer_latency: 0.0,
            rng: Rng::default(),
        };

        sim.load_simulation();

        sim.simulation_frequency = sim.engine.initial_simulation_frequency;
        sim.sync_exhaust_delay_rate();

        sim
    }

    /// Select correct timing or the legacy diagnostic mode. Switching clears only the short exhaust-delay
    /// histories; engine state, convolution and other sound elements are kept.
    /// A brief transition transient is possible. Correct timing is the default.
    pub fn set_corrected_exhaust_delay(&mut self, enabled: bool) {
        if self.corrected_exhaust_delay == enabled {
            return;
        }
        self.corrected_exhaust_delay = enabled;
        self.sync_exhaust_delay_rate();
    }

    pub fn corrected_exhaust_delay(&self) -> bool {
        self.corrected_exhaust_delay
    }

    fn sync_exhaust_delay_rate(&mut self) {
        let rate = if self.corrected_exhaust_delay {
            self.simulation_frequency
        } else {
            10000.0
        };
        if rate.is_finite() && rate > 0.0 && rate != self.exhaust_delay_sample_rate {
            self.rebuild_exhaust_delays(rate);
        }
    }

    fn rebuild_exhaust_delays(&mut self, sample_rate: f64) {
        let cylinder_count = self.engine.get_cylinder_count();
        self.delay_filters = Vec::with_capacity(cylinder_count);
        for i in 0..cylinder_count {
            let piston = &self.engine.pistons[i];
            let bank = piston.bank.clone();
            let head = self.engine.heads[bank.index().max(0) as usize].clone();
            let cylinder_index = piston.cylinder_index.max(0) as usize;

            let exhaust_index = head.exhaust_system(cylinder_index).expect("exhaust system");
            let exhaust_length = head.header_primary_length(cylinder_index)
                + self.engine.exhausts[exhaust_index].length;

            let delay = exhaust_length / crate::synth::SPEED_OF_SOUND;
            let mut filter = DelayFilter::new();
            filter.initialize(delay, sample_rate);
            self.delay_filters.push(filter);
        }

        self.exhaust_delay_sample_rate = sample_rate;
    }

    // ------------------------------------------------------------- assembly

    /// `PistonEngineSimulator::loadSimulation`
    fn load_simulation(&mut self) {
        let crank_count = self.engine.get_crankshaft_count();
        let cylinder_count = self.engine.get_cylinder_count();

        if crank_count == 0 {
            return;
        }

        let ks = 5000.0;
        let kd = 10.0;

        // Rigid bodies: crankshafts first, exactly as the original adds them.
        for i in 0..crank_count {
            let shaft = self.engine.crankshafts[i].clone();

            let mut body = RigidBody {
                p_x: shaft.pos_x,
                p_y: shaft.pos_y,
                theta: 0.0,
                m: shaft.mass + shaft.flywheel_mass,
                i: shaft.moment_of_inertia,
                ..Default::default()
            };
            body.index = i as i32;

            let index = self.solver.add_rigid_body(body);
            shaft.body.set(index);
        }

        // Vehicle rotating mass.
        let vehicle_mass_body = self.solver.add_rigid_body(RigidBody {
            m: 1.0,
            i: 1.0,
            ..Default::default()
        });
        self.vehicle_mass_body = vehicle_mass_body;

        // Per-cylinder bodies.
        for i in 0..cylinder_count {
            let piston = &self.engine.pistons[i];
            let rod = piston.rod.clone();

            let piston_body = self.solver.add_rigid_body(RigidBody {
                m: piston.mass,
                i: 1.0,
                ..Default::default()
            });
            self.engine.pistons[i].body = piston_body;

            let rod_body = self.solver.add_rigid_body(RigidBody {
                m: rod.mass,
                i: rod.moment_of_inertia,
                ..Default::default()
            });
            rod.body.set(rod_body);

            self.engine.rods[i].body.set(rod_body);
        }

        // Chambers need the body indices assigned above.
        self.engine.build_chambers();

        // ------------------------------------------------------- constraints
        for i in 0..crank_count {
            let shaft = self.engine.crankshafts[i].clone();
            let output_shaft = self.engine.crankshafts[0].clone();

            let mut crank_constraint = FixedPositionConstraint::default();
            crank_constraint.set_body(shaft.body.get() as i32);
            crank_constraint.set_world_position(shaft.pos_x, shaft.pos_y);
            crank_constraint.set_local_position(0.0, 0.0);
            crank_constraint.kd = kd;
            crank_constraint.ks = ks;
            let idx = self.add_constraint(crank_constraint);
            self.crank_constraints.push(idx);

            let mut friction = RotationFrictionConstraint::default();
            friction.min_torque = -shaft.friction_torque;
            friction.max_torque = shaft.friction_torque;
            friction.set_body(shaft.body.get() as i32);
            let idx = self.add_constraint(friction);
            self.crankshaft_friction_constraints.push(idx);

            if i != 0 {
                let mut link = ClutchConstraint::new();
                link.set_body1(output_shaft.body.get() as i32);
                link.set_body2(shaft.body.get() as i32);
                self.add_constraint(link);
            }
        }

        // Transmission + vehicle
        self.transmission.lock().unwrap().add_to_system(
            self.engine.crankshafts[0].body.get(),
            vehicle_mass_body,
            self.vehicle.clone(),
        );
        let clutch = TransmissionClutch {
            transmission: self.transmission.clone(),
            forces: Default::default(),
        };
        self.transmission_constraint = self.add_constraint(clutch);

        self.vehicle.add_to_system(vehicle_mass_body);
        self.road_drag_constraint = self.add_constraint(VehicleDragConstraint::new(
            vehicle_mass_body,
            self.vehicle.clone(),
        ));

        // Per-cylinder constraints
        for i in 0..cylinder_count {
            let (piston_body, wrist_pin_location, rod, bank) = {
                let piston = &self.engine.pistons[i];
                (
                    piston.body,
                    piston.wrist_pin_location,
                    piston.rod.clone(),
                    piston.bank.clone(),
                )
            };

            let dx = Maths::cos(bank.angle() + constants::pi() / 2.0);
            let dy = Maths::sin(bank.angle() + constants::pi() / 2.0);

            let mut little_end = LinkConstraint::default();
            little_end.set_body1(rod.body.get() as i32);
            little_end.set_body2(piston_body as i32);
            little_end.set_local_position1(0.0, rod.little_end_local());
            little_end.set_local_position2(0.0, wrist_pin_location);
            little_end.ks = ks;
            little_end.kd = kd;
            let idx = self.add_constraint(little_end);
            self.link_constraints.push(idx);

            let (journal_x, journal_y, big_end_body) = match &rod.master {
                None => {
                    let shaft = rod.crankshaft.clone();
                    let (jx, jy) = shaft.rod_journal_position_local(rod.journal as usize);
                    (jx, jy, shaft.body.get())
                }
                Some(master) => {
                    let (jx, jy) = master.rod_journal_position_local(rod.journal as usize);
                    (jx, jy, master.body.get())
                }
            };

            let mut big_end = LinkConstraint::default();
            big_end.set_body1(rod.body.get() as i32);
            big_end.set_body2(big_end_body as i32);
            big_end.set_local_position1(0.0, rod.big_end_local());
            big_end.set_local_position2(journal_x, journal_y);
            big_end.ks = ks;
            big_end.kd = kd;
            let idx = self.add_constraint(big_end);
            self.link_constraints.push(idx);
            let mut wall = LineConstraint::default();
            wall.set_body(piston_body as i32);
            wall.dx = dx;
            wall.dy = dy;
            wall.local_x = 0.0;
            wall.local_y = wrist_pin_location;
            wall.p0_x = bank.x();
            wall.p0_y = bank.y();
            wall.ks = ks;
            wall.kd = kd;
            let idx = self.add_constraint(wall);
            self.cylinder_wall_constraints.push(idx);
        }

        // Dynamometer + starter motor
        let mut dyno = Dynamometer::default();
        dyno.connect_crankshaft(self.engine.crankshafts[0].body.get());
        self.dyno_constraint = self.add_constraint(dyno);

        let mut starter = StarterMotor::default();
        starter.connect_crankshaft(self.engine.crankshafts[0].body.get());
        starter.max_torque = self.engine.starter_torque;
        starter.rotation_speed = -self.engine.starter_speed;
        self.starter_constraint = self.add_constraint(starter);

        self.place_and_initialize();
    }

    fn add_constraint<C: Constraint + 'static>(&mut self, constraint: C) -> usize {
        let index = self.solver.constraints.len();
        self.solver.add_constraint(Box::new(constraint));
        index
    }

    /// `PistonEngineSimulator::placeAndInitialize`
    fn place_and_initialize(&mut self) {
        let cylinder_count = self.engine.get_cylinder_count();

        for _pass in 0..2 {
            for i in 0..cylinder_count {
                if _pass == 0 {
                    let rod = &self.engine.rods[i];
                    if rod.rod_journal_count() != 0 {
                        self.place_cylinder(i);
                    }
                } else {
                    self.place_cylinder(i);
                }
            }
        }

        for i in 0..cylinder_count {
            let volume = self.engine.chambers[i].get_volume(&self.solver.bodies);
            self.engine.chambers[i].system.initialize(
                units::pressure(1.0, units::ATM),
                volume,
                units::celcius(25.0),
                crate::gas::Mix::DEFAULT,
                5,
            );
        }

        let cycle_angle = self.engine.crankshafts[0].get_cycle_angle(0.0, &self.solver.bodies);
        self.engine.ignition.reset(cycle_angle);

        self.exhaust_flow_staging_buffer = vec![0.0; self.engine.get_exhaust_system_count()];
        self.chamber_volumes = vec![0.0; cylinder_count];

        // `PistonEngineSimulator::placeAndInitialize`: one delay filter per
        // cylinder, from the header-primary + exhaust pipe length.
        self.rebuild_exhaust_delays(10000.0);

        self.initialize_synthesizer();
        self.reset_outlet_interval();
    }

    /// `Simulator::initializeSynthesizer`
    pub fn initialize_synthesizer(&mut self) {
        let params = SynthesizerParameters {
            input_channel_count: self.engine.get_exhaust_system_count(),
            input_buffer_size: 44100,
            audio_buffer_size: 44100,
            input_sample_rate: self.simulation_frequency as f32,
            audio_sample_rate: 44100.0,
            initial_audio_parameters: AudioParameters::default(),
        };

        self.synthesizer.initialize(&params);
    }

    /// `PistonEngineSimulator::placeCylinder`
    fn place_cylinder(&mut self, i: usize) {
        let rod = self.engine.rods[i].clone();
        let bank = self.engine.pistons[i].bank.clone();

        let (p_x, p_y) = match &rod.master {
            None => rod
                .crankshaft
                .rod_journal_position_global(rod.journal as usize, &self.solver.bodies),
            Some(master) => {
                master.rod_journal_position_global(rod.journal as usize, &self.solver.bodies)
            }
        };

        let a = bank.dx() * bank.dx() + bank.dy() * bank.dy();
        if a <= 0.0 || !a.is_finite() || rod.length <= 0.0 || !rod.length.is_finite() {
            return;
        }
        let b = -2.0 * bank.dx() * (p_x - bank.x()) - 2.0 * bank.dy() * (p_y - bank.y());
        let c = (p_x - bank.x()) * (p_x - bank.x()) + (p_y - bank.y()) * (p_y - bank.y())
            - rod.length * rod.length;

        let det = b * b - 4.0 * a * c;
        if det < 0.0 {
            return;
        }

        let sqrt_det = det.sqrt();
        let s0 = (-b + sqrt_det) / (2.0 * a);
        let s1 = (-b - sqrt_det) / (2.0 * a);

        let s = s0.max(s1);
        if s < 0.0 {
            return;
        }

        let e_x = s * bank.dx() + bank.x();
        let e_y = s * bank.dy() + bank.y();

        let theta = if (e_y - p_y) > 0.0 {
            Maths::acos((e_x - p_x) / rod.length)
        } else {
            2.0 * constants::pi() - Maths::acos((e_x - p_x) / rod.length)
        };

        let rod_body = rod.body.get();
        self.solver.bodies[rod_body].theta = theta - constants::pi() / 2.0;

        let (cl_x, cl_y) = {
            let body = &self.solver.bodies[rod_body];
            body.local_to_world(0.0, rod.big_end_local())
        };
        self.solver.bodies[rod_body].p_x += p_x - cl_x;
        self.solver.bodies[rod_body].p_y += p_y - cl_y;

        let piston_body = self.engine.pistons[i].body;
        self.solver.bodies[piston_body].p_x = e_x;
        self.solver.bodies[piston_body].p_y = e_y;
        self.solver.bodies[piston_body].theta = bank.angle() + constants::pi();
    }

    // ----------------------------------------------------------- simulation

    pub fn get_timestep(&self) -> f64 {
        1.0 / self.simulation_frequency
    }

    pub fn simulation_steps(&self) -> usize {
        self.steps
    }

    /// `Simulator::startFrame`. Returns false with zero steps if the frame
    /// clock or latency-adjusted work count is not representable. No input clock
    /// is installed on rejection; callers must not report a successful frame.
    #[must_use = "a rejected frame must not be reported as successful"]
    pub fn start_frame(&mut self, dt: f64) -> bool {
        self.simulation_start = Instant::now();
        self.current_iteration = 0;
        self.steps = 0;
        self.reset_outlet_interval();
        if self.road_config.is_some() {
            self.road_meter = Default::default();
        }
        let timestep = self.get_timestep();
        if !dt.is_finite()
            || dt < 0.0
            || !self.simulation_speed.is_finite()
            || self.simulation_speed <= 0.0
            || !timestep.is_finite()
            || timestep <= 0.0
        {
            return false;
        }
        let rounded = ((dt * self.simulation_speed) / timestep).round();
        if !rounded.is_finite() || rounded < 0.0 || rounded >= usize::MAX as f64 {
            return false;
        }
        let Some(steps) = crate::pacing::checked_steps_for_frame(
            rounded as usize,
            self.get_synthesizer_latency(),
            self.target_synthesizer_latency,
        ) else {
            return false;
        };
        self.steps = steps;

        let input_sample_rate = self.simulation_frequency * self.simulation_speed;
        if self.async_audio() {
            self.pending_input_sample_rate = Some(input_sample_rate);
        } else {
            self.synthesizer.set_input_sample_rate(input_sample_rate);
        }

        if self.steps > 0 {
            for intake in self.engine.intakes.iter_mut() {
                intake.flow_rate = 0.0;
            }
        }
        true
    }

    /// Runs exactly `steps` simulation steps of the current timestep. This is
    /// the headless equivalent of `startFrame` + `simulateStep` × n + `endFrame`.
    pub fn step(&mut self, steps: usize) {
        if self.road_config.is_some() {
            self.road_meter = Default::default();
        }
        self.current_iteration = 0;
        self.steps = steps;
        self.reset_outlet_interval();

        for intake in self.engine.intakes.iter_mut() {
            intake.flow_rate = 0.0;
        }

        while self.simulate_step() {}

        self.end_frame();
    }

    /// `Simulator::simulateStep`
    pub fn simulate_step(&mut self) -> bool {
        if self.current_iteration >= self.steps {
            let last_frame = self.simulation_start.elapsed().as_micros() as f64;
            self.physics_processing_time = self.physics_processing_time * 0.98 + 0.02 * last_frame;

            return false;
        }
        if self.engine.crankshafts.is_empty() {
            self.current_iteration += 1;
            return true;
        }

        let timestep = self.get_timestep();

        let road_sample = self.road_before_step(timestep);
        self.step_solver(timestep);
        if let Some(sample) = road_sample {
            self.road_after_step(sample, timestep);
        }

        // Exchange the per-cylinder wall forces, which the original reads
        // directly through the piston's constraint pointer.
        self.update_cylinder_wall_forces();

        {
            let bodies = &self.solver.bodies;
            self.engine.update(timestep, bodies);
            if self.road_session.is_none() {
                self.vehicle.update(timestep, bodies);
            }
        }

        self.transmission.lock().unwrap().update(timestep);

        // `Simulator::updateFilteredEngineSpeed`. Note the reference weights the
        // *new* value by `1 - alpha` (alpha ~= 1e-6 at 10 kHz), so this is
        // effectively an instantaneous read — the DSP's speed attenuation
        // depends on it, so it is transliterated rather than "fixed".
        {
            let alpha = timestep / (100.0 + timestep);
            let rpm = self.engine.get_rpm(&self.solver.bodies);
            self.filtered_engine_speed = alpha * self.filtered_engine_speed + (1.0 - alpha) * rpm;
        }

        // `resetAngle` + drift correction
        let output_theta = {
            let mut body = self.solver.bodies[self.engine.crankshafts[0].body.get()].theta;
            body %= 4.0 * constants::pi();
            body
        };

        for shaft in self.engine.crankshafts.iter() {
            self.solver.bodies[shaft.body.get()].theta = output_theta;
        }

        let cycle_angle = self.engine.crankshafts[0].get_cycle_angle(0.0, &self.solver.bodies);
        let index =
            (DYNO_TORQUE_SAMPLES as f64 * cycle_angle / (4.0 * constants::pi())).floor() as i32;
        let index = index.clamp(0, DYNO_TORQUE_SAMPLES as i32 - 1);
        let step_dir = if self.engine.is_spinning_cw(&self.solver.bodies) {
            1
        } else {
            -1
        };

        let torque = self.dyno_torque();
        self.dyno_torque_samples[index as usize] = torque;

        if self.last_dyno_torque_sample != index {
            // Mirrors the C++ `for` loop, whose `continue` still applies the
            // increment: the wrap-around assignments are followed by `+= step`.
            let mut i = self.last_dyno_torque_sample + step_dir;
            while i != index {
                if i >= DYNO_TORQUE_SAMPLES as i32 {
                    i = -1 + step_dir;
                    continue;
                } else if i < 0 {
                    i = DYNO_TORQUE_SAMPLES as i32 + step_dir;
                    continue;
                }

                self.dyno_torque_samples[i as usize] = torque;
                i += step_dir;
            }

            self.last_dyno_torque_sample = index;
        }

        self.simulate_step_internal();

        self.record_cam_pressure_sample();

        self.write_to_synthesizer();

        self.current_iteration += 1;
        true
    }

    fn step_solver(&mut self, timestep: f64) {
        let engine = &mut self.engine;
        self.solver.process(timestep, 1, &mut |state| {
            for chamber in engine.chambers.iter_mut() {
                chamber.apply(state);
            }
        });
    }

    fn update_cylinder_wall_forces(&mut self) {
        for i in 0..self.cylinder_wall_constraints.len() {
            let constraint = self.cylinder_wall_constraints[i];
            let forces = *self.solver.constraints[constraint].forces();
            let f_x = forces.f_x[0][0];
            let f_y = forces.f_y[0][0];
            let magnitude = (f_x * f_x + f_y * f_y).sqrt();

            self.engine.pistons[i].cylinder_wall_force = magnitude;
            self.engine.chambers[i].cylinder_wall_force = magnitude;
        }
    }

    /// `PistonEngineSimulator::simulateStep_`
    fn simulate_step_internal(&mut self) {
        let timestep = self.get_timestep();
        let cylinder_count = self.engine.get_cylinder_count();

        let cycle_angle = self.engine.crankshafts[0].get_cycle_angle(0.0, &self.solver.bodies);
        let v_theta = self.solver.bodies[self.engine.crankshafts[0].body.get()].v_theta;
        self.engine.ignition.update(timestep, cycle_angle, v_theta);

        let crank_angle = self.engine.crankshafts[0].get_angle(&self.solver.bodies);
        let vtec = self.engine.vtec_conditions(&self.solver.bodies);

        for i in 0..cylinder_count {
            let ignited = self.engine.ignition.get_ignition_event(i);
            let bodies = &self.solver.bodies;
            if ignited {
                self.engine.chambers[i].ignite(bodies, &mut self.rng);
            }
        }

        // The chamber volume depends only on where the piston is, and the solver
        // has already run for this timestep: read it once per cylinder and hand
        // the same value to `update` and to every fluid sub-step below.
        if self.chamber_volumes.len() != cylinder_count {
            self.chamber_volumes.resize(cylinder_count, 0.0);
        }

        for i in 0..cylinder_count {
            self.chamber_volumes[i] = self.engine.chambers[i].get_volume(&self.solver.bodies);
        }

        for i in 0..cylinder_count {
            let bodies = &self.solver.bodies;
            let bank_index = self.engine.pistons[i].bank.index().max(0) as usize;
            let vtec_enabled = self.engine.heads[bank_index]
                .valvetrain
                .is_vtec_enabled(&vtec);
            let volume = self.chamber_volumes[i];
            self.engine.chambers[i].update(bodies, volume, crank_angle, cycle_angle, vtec_enabled);
        }

        for i in 0..cylinder_count {
            self.engine.chambers[i].reset_last_timestep_exhaust_flow();
            self.engine.chambers[i].reset_last_timestep_intake_flow();
        }

        if self.fluid_simulation_steps > 0 {
            let fluid_timestep = timestep / self.fluid_simulation_steps as f64;

            for _ in 0..self.fluid_simulation_steps {
                for exhaust in self.engine.exhausts.iter_mut() {
                    exhaust.process(fluid_timestep);
                }

                for intake in self.engine.intakes.iter_mut() {
                    intake.process(fluid_timestep);
                    intake.flow_rate += intake.flow;
                }

                for j in 0..cylinder_count {
                    self.engine.chambers[j].flow(
                        fluid_timestep,
                        self.chamber_volumes[j],
                        &mut self.engine.intakes,
                        &mut self.engine.exhausts,
                    );
                }
            }

            if self.outlet_measurement_enabled {
                self.interval_completed_steps += 1;
            }
        }

        self.engine.ignition.reset_ignition_events();
    }

    /// `PistonEngineSimulator::writeToSynthesizer` — collects the per-exhaust
    /// flow signal that the (not yet ported) synthesizer consumes.
    pub fn write_to_synthesizer(&mut self) {
        self.sync_exhaust_delay_rate();
        for value in self.exhaust_flow_staging_buffer.iter_mut() {
            *value = 0.0;
        }

        let filtered_speed = self.filtered_engine_speed;
        let attenuation = filtered_speed.abs().min(40.0) / 40.0;
        let attenuation_3 = attenuation * attenuation * attenuation;

        let cylinder_count = self.engine.get_cylinder_count();

        for i in 0..cylinder_count {
            // Everything here reads the engine and only the delay filter writes,
            // so the reads are taken in one immutable borrow and the filter
            // advanced afterwards. Cloning the head instead -- four `Arc`s and a
            // `Vec` per cylinder, per simulation step -- is what a borrow checker
            // workaround costs: on the nine-cylinder radial it was most of the
            // frame.
            let (exhaust_index, exhaust_length, audio_volume, attenuation_sound, exhaust_flow) = {
                let piston = &self.engine.pistons[i];
                let head = &self.engine.heads[piston.bank.index().max(0) as usize];
                let cylinder_index = piston.cylinder_index.max(0) as usize;
                let exhaust_index = head.exhaust_system(cylinder_index).expect("exhaust");
                let chamber = &self.engine.chambers[i];

                let exhaust_length = head.header_primary_length(cylinder_index)
                    + self.engine.exhausts[exhaust_index].length;

                let exhaust_flow = attenuation_3
                    * 1600.0
                    * (1.0
                        * (chamber.exhaust_runner_and_primary.pressure()
                            - units::pressure(1.0, units::ATM))
                        + 0.1
                            * chamber
                                .exhaust_runner_and_primary
                                .dynamic_pressure(1.0, 0.0)
                        + 0.1
                            * chamber
                                .exhaust_runner_and_primary
                                .dynamic_pressure(-1.0, 0.0));

                (
                    exhaust_index,
                    exhaust_length,
                    self.engine.exhausts[exhaust_index].audio_volume,
                    head.sound_attenuation(cylinder_index),
                    exhaust_flow,
                )
            };

            let delayed_exhaust_pulse = self.delay_filters[i].fast_f(exhaust_flow);

            let index = self.engine.exhausts[exhaust_index].index.max(0) as usize;

            if exhaust_length > 0.0 && exhaust_length.is_finite() {
                if let Some(slot) = self.exhaust_flow_staging_buffer.get_mut(index) {
                    *slot += attenuation_sound
                        * (audio_volume * delayed_exhaust_pulse / cylinder_count as f64)
                        * (1.0 / (exhaust_length * exhaust_length));
                }
            }
        }

        if self.async_audio() {
            // The worker owns the synthesizer until the block comes back; the
            // samples wait here and go in at the next dispatch.
            self.pending_input
                .extend_from_slice(&self.exhaust_flow_staging_buffer);
        } else {
            if !self
                .synthesizer
                .write_input(&self.exhaust_flow_staging_buffer)
            {
                self.audio_input_failed = true;
            }
        }
    }

    // ------------------------------------------------------------- audio out

    /// `Synthesizer::renderAudio()` (one block) — the reference runs this on a
    /// dedicated audio thread; here the caller drives it, which is what makes
    /// the output reproducible.
    pub fn render_audio_block(&mut self) -> usize {
        // Nothing to render until the application installs the impulse response
        // recording (the reference reads an uninitialised buffer here).
        if !self.synthesizer.has_impulse_response() {
            return 0;
        }

        if !self.async_audio() {
            // The synthesizer and the physics share one `rand()` sequence in the
            // original, so they must share one `Rng` here too.
            let rng = &mut self.rng;
            let rendered = self.synthesizer.render_block(rng);
            self.rendered_samples += rendered;
            return rendered;
        }

        // Async: flush the frame's input, draw this block's randomness from the
        // shared sequence in the reference's order, and hand the whole
        // synthesizer over. Everything the block needs is true of it now, so the
        // worker's copy of the state is the state the inline renderer would have
        // seen.
        debug_assert!(
            !self
                .audio_pipeline
                .as_ref()
                .expect("pipeline")
                .is_rendering(),
            "the previous block has not been collected"
        );

        let channels = self.synthesizer.input_channel_count;
        let block_length = self.synthesizer.pending_block_length();
        let noise = crate::synth::draw_block_noise(&mut self.rng, channels, block_length);
        let threads = self.synthesizer.channel_threads();

        let pipeline = self.audio_pipeline.as_mut().expect("pipeline");
        pipeline.dispatch(
            &mut self.synthesizer,
            noise,
            block_length,
            SYNTH_BLOCK_WIDTH,
            threads,
        );

        self.rendered_samples += block_length;
        block_length
    }

    /// Take the block the worker rendered last, if any, and keep its samples.
    ///
    /// Called before `end_frame`: that is where the input block the render read
    /// is consumed, so the synthesizer has to be back by then.
    pub fn collect_audio_block(&mut self) {
        if let Some(pipeline) = self.audio_pipeline.as_mut() {
            pipeline.collect(&mut self.synthesizer);
        }

        // The synthesizer is back, and this is the last moment it can be touched
        // before `end_frame` consumes the block the last render read. The frame's
        // input goes in here, not at dispatch, because the inline renderer writes
        // it during the frame: `write_input` resamples against the ring buffer's
        // write index, so writing after `end_input_block` has removed that block
        // is a different arithmetic, not merely a different order.
        if self.async_audio() {
            if let Some(sample_rate) = self.pending_input_sample_rate.take() {
                self.synthesizer.set_input_sample_rate(sample_rate);
            }

            let channels = self.synthesizer.input_channel_count;
            for chunk in self.pending_input.chunks(channels.max(1)) {
                if !self.synthesizer.write_input(chunk) {
                    self.audio_input_failed = true;
                }
            }
            self.pending_input.clear();
        }
    }

    /// Sticky failure: an input clock requested an unsupported interpolation
    /// span. No further run should be exported as complete from this simulator.
    pub fn audio_input_failed(&self) -> bool {
        self.audio_input_failed
    }

    /// How many audio samples have been handed to the renderer.
    pub fn rendered_samples(&self) -> usize {
        self.rendered_samples
    }

    /// `Simulator::readAudioOutput`: read FIFO output, zero-filling the unused
    /// tail. Samples preserved by renderer mode changes precede newer output.
    pub fn read_audio_output(&mut self, buffer: &mut [i16]) -> usize {
        let preserved = buffer.len().min(self.pending_output.len());
        for sample in &mut buffer[..preserved] {
            *sample = self
                .pending_output
                .pop_front()
                .expect("counted pending output");
        }
        let read = match self.audio_pipeline.as_mut() {
            Some(pipeline) => pipeline.read(&mut buffer[preserved..]),
            None => self.synthesizer.read_audio_output(&mut buffer[preserved..]),
        };
        let total = preserved + read;
        buffer[total..].fill(0);
        total
    }

    /// `Simulator::getSynthesizerInputLatency`
    pub fn synthesizer_latency(&self) -> f64 {
        self.get_synthesizer_latency()
    }

    fn get_synthesizer_latency(&self) -> f64 {
        if self.async_audio() {
            self.synthesizer_latency
        } else {
            self.synthesizer.get_latency()
        }
    }

    /// Render audio blocks on a worker thread, overlapping block `k` with frame
    /// `k + 1`. Off by default: every trace and gate in this port was recorded
    /// with the block rendered inline, and the two paths have to agree -- the
    /// audio gate is what says they do. Mode changes preserve unread output;
    /// disabling collects an in-flight block and waits for its finite render.
    pub fn set_async_audio(&mut self, enabled: bool) {
        if enabled == self.async_audio() {
            return;
        }

        if enabled {
            self.synthesizer_latency = self.synthesizer.get_latency();
            // These samples predate the worker's next block. Preserve them
            // before read_audio_output switches to the pipeline queue.
            let mut unread = vec![0; self.synthesizer.audio_buffer.size()];
            self.synthesizer.read_audio_output(&mut unread);
            self.pending_output.extend(unread);
            self.audio_pipeline = Some(crate::audio::AudioPipeline::new());
        } else {
            self.collect_audio_block();
            if let Some(pipeline) = self.audio_pipeline.take() {
                // Collected output may exceed the synthesizer ring capacity.
                // Keep it in FIFO order, ahead of any newer inline output.
                self.pending_output
                    .extend(pipeline.pending().iter().copied());
            }
        }
    }

    pub fn async_audio(&self) -> bool {
        self.audio_pipeline.is_some()
    }

    /// `Simulator::getSynthesizerInputLatencyTarget`
    pub fn target_synthesizer_latency(&self) -> f64 {
        self.target_synthesizer_latency
    }

    /// `Simulator::endFrame`
    pub fn end_frame(&mut self) {
        self.finalize_outlet_interval();

        if self.engine.get_crankshaft_count() == 0 {
            return;
        }

        self.synthesizer.end_input_block();
        self.synthesizer_latency = self.synthesizer.get_latency();

        let frame_timestep = self.steps as f64 * self.get_timestep();
        if frame_timestep == 0.0 {
            return;
        }

        for intake in self.engine.intakes.iter_mut() {
            intake.flow_rate /= frame_timestep;
        }
    }

    fn reset_outlet_interval(&mut self) {
        self.interval_completed_steps = 0;
        self.completed_outlet_flow = if self.outlet_measurement_enabled {
            crate::parts::OutletFlowMeasurement::zero_steps()
        } else {
            crate::parts::OutletFlowMeasurement::disabled()
        };
        for exhaust in self.engine.exhausts.iter_mut() {
            exhaust.reset_outlet_accumulator();
        }
    }

    fn finalize_outlet_interval(&mut self) {
        let completed_steps = self.interval_completed_steps;
        self.interval_completed_steps = 0;

        if !self.outlet_measurement_enabled {
            self.completed_outlet_flow = crate::parts::OutletFlowMeasurement::disabled();
            for exhaust in self.engine.exhausts.iter_mut() {
                exhaust.reset_outlet_accumulator();
            }
            return;
        }

        let timestep = self.get_timestep();
        let elapsed_s = completed_steps as f64 * timestep;
        if completed_steps == 0
            || self.engine.exhausts.is_empty()
            || !elapsed_s.is_finite()
            || elapsed_s <= 0.0
        {
            self.completed_outlet_flow = crate::parts::OutletFlowMeasurement::zero_steps();
            for exhaust in self.engine.exhausts.iter_mut() {
                exhaust.reset_outlet_accumulator();
            }
            return;
        }

        let mut combined = crate::parts::DirectionalFlowAccumulator::new();
        for exhaust in self.engine.exhausts.iter_mut() {
            let acc = exhaust.take_outlet_accumulator();
            combined.merge(&acc);
        }
        self.completed_outlet_flow = combined.finalize(elapsed_s);
    }

    /// Enables or disables collector-to-atmosphere outlet flow accumulation.
    /// Disabling prevents per-substep donor reads and accumulation while
    /// leaving physics, gas state, chamber flow, and audio unchanged.
    pub fn set_outlet_flow_measurement_enabled(&mut self, enabled: bool) {
        self.outlet_measurement_enabled = enabled;
        for exhaust in self.engine.exhausts.iter_mut() {
            exhaust.set_outlet_measurement_enabled(enabled);
        }
        self.reset_outlet_interval();
    }

    pub fn outlet_flow_measurement_enabled(&self) -> bool {
        self.outlet_measurement_enabled
    }

    /// Returns the immutable completed-interval outlet flow measurement at the
    /// `collector_to_atmosphere` plane from the most recently finished `end_frame`
    /// (or `step`). Returns `ZeroSteps` when zero physics steps completed.
    pub fn collector_to_atmosphere_outlet_flow(&self) -> crate::parts::OutletFlowMeasurement {
        self.completed_outlet_flow
    }

    // ------------------------------------------------------------- telemetry

    /// `Dynamometer::getTorque` for the attached dynamometer.
    pub fn dyno_torque(&self) -> f64 {
        self.solver
            .constraints
            .get(self.dyno_constraint)
            .map_or(0.0, |c| c.output_torque(&self.solver.bodies))
    }

    /// `Simulator::getFilteredDynoTorque`
    pub fn get_filtered_dyno_torque(&self) -> f64 {
        let mut average_torque = 0.0;
        for i in 0..DYNO_TORQUE_SAMPLES {
            average_torque += self.dyno_torque_samples[i];
        }

        average_torque / DYNO_TORQUE_SAMPLES as f64
    }

    /// `Simulator::getDynoPower`
    pub fn get_dyno_power(&self) -> f64 {
        self.get_filtered_dyno_torque() * self.engine.get_speed(&self.solver.bodies)
    }

    /// `PistonEngineSimulator::getTotalExhaustFlow`
    pub fn get_total_exhaust_flow(&self) -> f64 {
        let mut total_flow = 0.0;
        for chamber in self.engine.chambers.iter() {
            total_flow += chamber.last_timestep_exhaust_flow();
        }

        total_flow
    }

    /// `PistonEngineSimulator::getAverageOutputSignal`
    pub fn get_average_output_signal(&self) -> f64 {
        if self.engine.exhausts.is_empty() {
            return f64::NAN;
        }
        let mut sum = 0.0;
        for exhaust in self.engine.exhausts.iter() {
            sum += exhaust.system.pressure();
        }

        sum / self.engine.exhausts.len() as f64
    }

    pub fn get_fluid_simulation_frequency(&self) -> f64 {
        self.fluid_simulation_steps as f64 * self.simulation_frequency
    }

    // ------------------------------------------------------------ dyno setup

    pub fn set_dyno_enabled(&mut self, enabled: bool) {
        if self.road_config.is_some() {
            self.road_error = self.set_rolling_road_enabled(enabled).err();
            return;
        }
        if let Some(dyno) = self
            .solver
            .constraints
            .get_mut(self.dyno_constraint)
            .and_then(|c| c.as_any_mut().downcast_mut::<Dynamometer>())
        {
            dyno.enabled = enabled;
        }
    }

    pub fn set_dyno_hold(&mut self, hold: bool) {
        if self.road_config.is_some() {
            self.set_rolling_road_hold(hold);
            return;
        }
        if let Some(dyno) = self
            .solver
            .constraints
            .get_mut(self.dyno_constraint)
            .and_then(|c| c.as_any_mut().downcast_mut::<Dynamometer>())
        {
            dyno.hold = hold;
        }
    }

    /// `EngineSimApplication::processEngineInput`'s `setClutchPressure`: the
    /// transmission's clutch is a torque limit scaled by this, and it starts at
    /// zero -- the application ramps it to one within a millisecond unless the
    /// clutch key is held.
    pub fn set_clutch_pressure(&mut self, pressure: f64) {
        self.transmission.lock().unwrap().clutch_pressure = pressure;
    }

    pub fn set_dyno_rotation_speed(&mut self, speed: f64) {
        if self.road_config.is_some() {
            return;
        }
        if let Some(dyno) = self
            .solver
            .constraints
            .get_mut(self.dyno_constraint)
            .and_then(|c| c.as_any_mut().downcast_mut::<Dynamometer>())
        {
            dyno.rotation_speed = speed;
        }
    }

    pub fn set_starter_enabled(&mut self, enabled: bool) {
        if let Some(starter) = self
            .solver
            .constraints
            .get_mut(self.starter_constraint)
            .and_then(|c| c.as_any_mut().downcast_mut::<StarterMotor>())
        {
            starter.enabled = enabled;
        }
    }

    pub fn change_gear(&mut self, gear: i32) {
        self.transmission
            .lock()
            .unwrap()
            .change_gear(gear, &mut self.solver.bodies);
        if self.road_session.is_some() {
            self.road_sync_gear();
        }
    }

    /// Current camshaft phase angle in degrees `[0, 360]` (`0.5 * cycle_angle`).
    /// `0`/`360` deg is cylinder-0 Firing TDC and `180` deg (`360` deg crank) is
    /// cylinder-0 Overlap TDC (the center of the cam-pressure plot).
    /// Returns `NaN` when no crankshaft is attached or phase is non-finite.
    pub fn cam_angle_degrees(&self) -> f64 {
        if self.engine.crankshafts.is_empty() {
            return f64::NAN;
        }
        let crank = &self.engine.crankshafts[0];
        let cycle_angle = crank.get_cycle_angle(0.0, &self.solver.bodies);
        if cycle_angle.is_finite() {
            (cycle_angle * 0.5 * (180.0 / constants::PI)).clamp(0.0, 360.0)
        } else {
            f64::NAN
        }
    }

    /// Read-only 360-bin `[0..360 deg]` camshaft-cycle average intake and exhaust
    /// manifold pressures in kPa (`NaN` for bins not yet sampled). Bin `180`
    /// corresponds to cylinder-0 Overlap TDC (`360` deg crank, `-180..+180` deg
    /// centered at Overlap TDC in the dashboard plot).
    pub fn cam_pressure_traces(&self) -> (&CamPressureTrace, &CamPressureTrace) {
        (
            &self.cam_intake_pressure_samples,
            &self.cam_exhaust_pressure_samples,
        )
    }

    fn record_cam_pressure_sample(&mut self) {
        if self.engine.crankshafts.is_empty() {
            return;
        }
        let crank = &self.engine.crankshafts[0];
        let cycle_angle = crank.get_cycle_angle(0.0, &self.solver.bodies);
        if !cycle_angle.is_finite() {
            return;
        }
        let n = CAM_PRESSURE_SAMPLES as i32;
        let raw_bin = (CAM_PRESSURE_SAMPLES as f64 * cycle_angle / (4.0 * constants::PI)).floor();
        let index = (raw_bin as i32).clamp(0, n - 1);
        let intake_kpa = if self.engine.intakes.is_empty() {
            f64::NAN
        } else {
            self.engine.get_manifold_pressure() / units::KPA
        };
        let exhaust_kpa = if self.engine.exhausts.is_empty() {
            f64::NAN
        } else {
            self.get_average_output_signal() / units::KPA
        };

        if self.last_cam_pressure_sample >= 0 && self.last_cam_pressure_sample != index {
            let cw = self.engine.is_spinning_cw(&self.solver.bodies);
            let step_dir = if cw { 1 } else { -1 };
            let delta = if step_dir > 0 {
                (index - self.last_cam_pressure_sample).rem_euclid(n)
            } else {
                (self.last_cam_pressure_sample - index).rem_euclid(n)
            };
            if delta > 1 && delta <= 30 {
                let prev_idx = self.last_cam_pressure_sample as usize;
                let prev_in = self.cam_intake_pressure_samples[prev_idx];
                let prev_ex = self.cam_exhaust_pressure_samples[prev_idx];
                let prev_sample = self.last_cam_pressure_sample;
                for step in 1..delta {
                    let t = step as f64 / delta as f64;
                    let bin = (prev_sample + step_dir * step).rem_euclid(n) as usize;
                    let next_in = if prev_in.is_finite() && intake_kpa.is_finite() {
                        prev_in + (intake_kpa - prev_in) * t
                    } else {
                        intake_kpa
                    };
                    let next_ex = if prev_ex.is_finite() && exhaust_kpa.is_finite() {
                        prev_ex + (exhaust_kpa - prev_ex) * t
                    } else {
                        exhaust_kpa
                    };
                    self.cam_intake_pressure_samples[bin] = next_in;
                    self.cam_exhaust_pressure_samples[bin] = next_ex;
                }
            }
        }

        self.cam_intake_pressure_samples[index as usize] = intake_kpa;
        self.cam_exhaust_pressure_samples[index as usize] = exhaust_kpa;
        self.last_cam_pressure_sample = index;
    }
}

/// The transmission's clutch, as a constraint. The transmission itself stays
/// owned by the simulator (behind its mutex) so `update`/`change_gear` can be
/// called between steps.
struct TransmissionClutch {
    transmission: Arc<Mutex<Transmission>>,
    forces: crate::scs::ConstraintForces,
}

impl Constraint for TransmissionClutch {
    fn constraint_count(&self) -> usize {
        1
    }

    fn bodies(&self) -> [i32; crate::scs::MAX_BODY_COUNT] {
        let t = self.transmission.lock().unwrap();
        [t.clutch_body1, t.clutch_body2]
    }

    fn calculate(
        &mut self,
        output: &mut crate::scs::Output,
        state: &crate::scs::SystemState,
        bodies: &[RigidBody],
    ) {
        let mut t = self.transmission.lock().unwrap();
        Constraint::calculate(&mut *t, output, state, bodies);
    }

    fn forces(&self) -> &crate::scs::ConstraintForces {
        &self.forces
    }

    fn forces_mut(&mut self) -> &mut crate::scs::ConstraintForces {
        // The forces live inside the transmission; hand out a stable pointer by
        // leaking into the constraint's own storage is not possible, so the
        // proxy keeps its own copy that is refreshed by `calculate`.
        &mut self.forces
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fuel::{Fuel, FuelParameters};
    use crate::function::Function;
    use crate::gas::GasSystem;
    use crate::ignition::IgnitionModule;
    use crate::parts::{
        Camshaft, CamshaftParameters, ConnectingRod, ConnectingRodParameters, Crankshaft,
        CrankshaftParameters, CylinderBank, CylinderBankParameters, CylinderHead,
        DirectThrottleLinkage, ExhaustSystem, ExhaustSystemParameters, HeadCylinder, Intake,
        IntakeParameters, Piston, PistonParameters, Valvetrain,
    };

    fn test_fuel() -> Arc<Fuel> {
        let mut turb_ratio = Function::new(4, 1.0);
        turb_ratio.add_sample(0.0, 2.0);
        turb_ratio.add_sample(50.0, 5.0);
        Arc::new(Fuel::new(FuelParameters {
            molecular_mass: units::mass(114.23, units::G),
            energy_density: units::energy(44.0, units::MJ),
            density: 750.0,
            turbulence_to_flame_speed_ratio: Arc::new(turb_ratio),
            molecular_afr: 25.0 / 2.0,
            burning_efficiency_randomness: 0.0,
            max_burning_efficiency: 0.9,
            max_dilution_effect: 10.0,
            max_turbulence_effect: 10.0,
            low_efficiency_attenuation: 1.0,
        }))
    }

    fn build_single_cylinder_simulator() -> Simulator {
        let crank = Arc::new(Crankshaft::new(CrankshaftParameters {
            mass: 4.0,
            flywheel_mass: 4.0,
            moment_of_inertia: 0.05,
            crank_throw: 0.036,
            rod_journals: 1,
            pos_x: 0.0,
            pos_y: 0.0,
            tdc: constants::PI / 2.0,
            friction_torque: 5.0,
        }));
        let bank = Arc::new(CylinderBank::new(CylinderBankParameters {
            angle: 0.0,
            bore: 0.096,
            deck_height: 0.22,
            cylinder_count: 1,
            position_x: 0.0,
            position_y: 0.0,
            display_depth: 0.4,
            index: 0,
        }));
        let intake = Intake::new(&IntakeParameters {
            volume: units::volume(1.5, units::L),
            cross_section_area: 1e-3,
            input_flow_k: GasSystem::k_carb(100.0),
            idle_flow_k: 0.0,
            runner_flow_rate: GasSystem::k_carb(300.0),
            idle_throttle_plate_position: 0.99,
            velocity_decay: 0.5,
            ..Default::default()
        });
        let exhaust = ExhaustSystem::new(&ExhaustSystemParameters {
            length: 1.0,
            collector_cross_section_area: 2e-3,
            outlet_flow_rate: GasSystem::k_carb(500.0),
            primary_tube_length: 0.5,
            primary_flow_rate: GasSystem::k_carb(200.0),
            velocity_decay: 0.5,
            audio_volume: 1.0,
            impulse_response: None,
        });
        let cam = Arc::new(Camshaft::new(CamshaftParameters {
            lobes: 1,
            lobe_profile: Arc::new(Function::new(4, 0.0)),
            advance: 0.0,
            base_radius: 0.01,
        }));
        let mut port_flow = Function::new(4, 1.0);
        port_flow.add_sample(0.0, 0.0);
        port_flow.add_sample(0.02, 0.01);
        let port_flow = Arc::new(port_flow);
        let head = Arc::new(CylinderHead {
            bank: bank.clone(),
            valvetrain: Arc::new(Valvetrain::Standard {
                intake_camshaft: cam.clone(),
                exhaust_camshaft: cam,
            }),
            exhaust_port_flow: port_flow.clone(),
            intake_port_flow: port_flow,
            intake_runner_volume: units::volume(100.0, units::CC),
            intake_runner_cross_section_area: 3e-3,
            exhaust_runner_volume: units::volume(100.0, units::CC),
            exhaust_runner_cross_section_area: 3e-3,
            combustion_chamber_volume: units::volume(60.0, units::CC),
            flip_display: false,
            cylinders: vec![HeadCylinder {
                exhaust_system: Some(0),
                intake: Some(0),
                sound_attenuation: 1.0,
                header_primary_length: 0.0,
            }],
        });
        let rod = Arc::new(ConnectingRod::new(ConnectingRodParameters {
            center_of_mass: 0.0,
            length: 0.15,
            mass: 0.1,
            moment_of_inertia: 0.0016,
            journal: 0,
            crankshaft: Some(crank.clone()),
            slave_throw: 0.0,
            rod_journals: 1,
            master: None,
            piston_bank: Some(bank.clone()),
            piston_cylinder_index: 0,
        }));
        let piston = Piston::new(PistonParameters {
            rod: Some(rod.clone()),
            bank: Some(bank.clone()),
            cylinder_index: 0,
            compression_height: 0.025,
            displacement: 0.0,
            wrist_pin_position: 0.0,
            mass: 0.1,
            blowby_flow_coefficient: GasSystem::k_28in_h2o(0.1),
        });
        let mut timing = Function::new(4, 1.0);
        timing.add_sample(0.0, 0.0);
        timing.add_sample(units::rpm(5000.0), units::angle(30.0, units::DEG));
        let mut ignition = IgnitionModule::new(1, Arc::new(timing), units::rpm(6000.0), 0.5);
        ignition.set_firing_order(0, 0.0);
        ignition.enabled = true;

        let mut engine = Engine::new(
            "test".to_string(),
            test_fuel(),
            Arc::new(Function::new(4, 0.0)),
            ignition,
        );
        engine.crankshafts.push(crank);
        engine.banks.push(bank);
        engine.heads.push(head);
        engine.pistons.push(piston);
        engine.rods.push(rod);
        engine.intakes.push(intake);
        engine.exhausts.push(exhaust);
        engine.starter_torque = 60.0;
        engine.starter_speed = units::rpm(500.0);
        engine.redline = units::rpm(5000.0);
        engine.initial_simulation_frequency = 10000.0;
        engine.throttle = Box::new(DirectThrottleLinkage::default());
        engine.set_speed_control(1.0);

        let vehicle = Vehicle::new(500.0, 0.25, 1.4, 3.33, 0.28, 200.0);
        let tx = Transmission::new(vec![4.0, 2.5], 60.0);
        let mut sim = Simulator::new(engine, vehicle, tx);
        sim.synthesizer
            .initialize_impulse_response(&[16000, 8000, 0, 0], 1.0, 0);
        sim
    }

    #[test]
    fn empty_engine_simulator_handles_steps_and_end_frame_without_panicking() {
        let mut ignition = IgnitionModule::new(0, Arc::new(Function::new(4, 0.0)), 600.0, 0.5);
        ignition.enabled = false;
        let engine = Engine::new(
            "empty".to_string(),
            test_fuel(),
            Arc::new(Function::new(4, 0.0)),
            ignition,
        );
        let vehicle = Vehicle::default();
        let tx = Transmission::default();
        let mut sim = Simulator::new(engine, vehicle, tx);

        assert_eq!(sim.simulation_steps(), 0);
        sim.end_frame();
        assert!(sim.start_frame(1.0 / 60.0));
        assert!(sim.simulation_steps() > 0);
    }

    #[test]
    fn start_frame_rejects_invalid_timings_without_clobbering_steps() {
        let mut sim = build_single_cylinder_simulator();
        assert!(!sim.start_frame(-0.01));
        assert!(!sim.start_frame(f64::NAN));
        assert!(!sim.start_frame(f64::INFINITY));

        sim.simulation_speed = 0.0;
        assert!(!sim.start_frame(1.0 / 60.0));
        assert_eq!(sim.simulation_steps(), 0);

        sim.simulation_speed = 1.0;
        assert!(sim.start_frame(1.0 / 60.0));
        assert!(sim.simulation_steps() > 0);
    }

    #[test]
    fn step_advances_crank_populates_dyno_samples_and_wraps_angle_modulo_4pi() {
        let mut sim = build_single_cylinder_simulator();
        sim.set_starter_enabled(true);
        sim.step(64);

        let theta = sim.solver.bodies[sim.engine.crankshafts[0].body.get()].theta;
        assert!(theta.abs() < 4.0 * constants::PI);
        assert!(sim.engine.get_rpm(&sim.solver.bodies) > 0.0);
        assert!(sim.get_average_output_signal() > 0.0);
        assert!(sim.get_fluid_simulation_frequency() > sim.simulation_frequency);
    }

    #[test]
    fn async_audio_toggle_preserves_pending_output_without_dropping_samples() {
        let mut sim = build_single_cylinder_simulator();
        assert!(!sim.async_audio());

        sim.set_starter_enabled(true);
        sim.step(32);
        sim.render_audio_block();

        sim.set_async_audio(true);
        assert!(sim.async_audio());

        assert!(sim.start_frame(1.0 / 60.0));
        while sim.simulate_step() {}
        sim.collect_audio_block();
        sim.end_frame();
        let rendered = sim.render_audio_block();
        assert!(rendered > 0);

        sim.set_async_audio(false);
        assert!(!sim.async_audio());

        let mut out = vec![0i16; 1024];
        let count = sim.read_audio_output(&mut out);
        assert!(count > 0);
    }

    #[test]
    fn dyno_starter_and_gear_helpers_update_constraints_and_transmission() {
        let mut sim = build_single_cylinder_simulator();
        sim.set_dyno_enabled(true);
        sim.set_dyno_hold(true);
        sim.set_dyno_rotation_speed(units::rpm(3000.0));
        sim.set_clutch_pressure(0.65);
        sim.change_gear(0);

        assert_eq!(sim.transmission.lock().unwrap().gear, 0);
        assert_eq!(sim.transmission.lock().unwrap().clutch_pressure, 0.65);
        let dyno = sim.solver.constraints[sim.dyno_constraint]
            .as_any()
            .downcast_ref::<Dynamometer>()
            .expect("dyno constraint");
        assert!(dyno.enabled && dyno.hold);
        assert!((dyno.rotation_speed - units::rpm(3000.0)).abs() < 1e-12);
    }

    #[test]
    fn cam_pressure_traces_start_nan_and_populate_bins_across_cranking_cycle() {
        let mut sim = build_single_cylinder_simulator();
        let (in_initial, ex_initial) = sim.cam_pressure_traces();
        assert!(in_initial.iter().all(|v| v.is_nan()));
        assert!(ex_initial.iter().all(|v| v.is_nan()));

        sim.set_starter_enabled(true);
        for _ in 0..8 {
            sim.step(64);
        }

        let angle = sim.cam_angle_degrees();
        assert!(angle.is_finite() && (0.0..=360.0).contains(&angle));
        let (in_after, ex_after) = sim.cam_pressure_traces();
        let in_count = in_after.iter().filter(|v| v.is_finite()).count();
        let ex_count = ex_after.iter().filter(|v| v.is_finite()).count();
        assert!(in_count > 10, "cam bins visited: {in_count}");
        assert_eq!(in_count, ex_count);
    }

    #[test]
    fn overlap_tdc_maps_to_center_cam_bin() {
        let mut sim = build_single_cylinder_simulator();
        let body = sim.engine.crankshafts[0].body.get();
        let tdc = sim.engine.crankshafts[0].tdc;
        // `cycle_angle = (-get_angle) % 4*PI`, so `theta = tdc - 2*PI` places the
        // piston at cylinder-0 Overlap TDC (360 deg crank = 180 deg cam).
        sim.solver.bodies[body].theta = tdc - 2.0 * constants::PI;
        assert!((sim.cam_angle_degrees() - 180.0).abs() < 1e-9);
        sim.record_cam_pressure_sample();
        let (cam_in, cam_ex) = sim.cam_pressure_traces();
        assert!(cam_in[180].is_finite());
        assert!(cam_ex[180].is_finite());
        assert!(cam_in[179].is_nan());
        assert!(cam_in[181].is_nan());
    }

    #[test]
    fn empty_engine_simulator_step_and_controls_do_not_panic() {
        let mut ignition = IgnitionModule::new(0, Arc::new(Function::new(4, 0.0)), 600.0, 0.5);
        ignition.enabled = false;
        let engine = Engine::new(
            "empty".to_string(),
            test_fuel(),
            Arc::new(Function::new(4, 0.0)),
            ignition,
        );
        let vehicle = Vehicle::default();
        let tx = Transmission::new(vec![3.0], 100.0);
        let mut sim = Simulator::new(engine, vehicle, tx);

        sim.set_dyno_enabled(true);
        sim.set_dyno_hold(true);
        sim.set_dyno_rotation_speed(100.0);
        sim.set_starter_enabled(true);
        sim.change_gear(0);
        assert_eq!(sim.dyno_torque(), 0.0);
        assert!(sim.get_average_output_signal().is_nan());
        sim.step(4);
        assert_eq!(sim.current_iteration, 4);
    }

    #[test]
    fn collector_outlet_flow_tracks_completed_steps_zero_steps_and_opt_off_invariance() {
        let mut sim_on = build_single_cylinder_simulator();
        let mut sim_off = build_single_cylinder_simulator();
        sim_off.set_outlet_flow_measurement_enabled(false);
        assert!(sim_on.outlet_flow_measurement_enabled());
        assert!(!sim_off.outlet_flow_measurement_enabled());

        // Initially ZeroSteps (unavailable, not zero).
        let init = sim_on.collector_to_atmosphere_outlet_flow();
        assert_eq!(
            init.molar_status(),
            crate::OutletMeasurementStatus::ZeroSteps
        );
        assert_eq!(init.net_moles(), None);
        assert_eq!(init.net_actual_litres_per_s(), None);

        // Pressurize exhaust collector slightly so collector -> atmosphere flow is nonzero.
        let vol = sim_on.engine.exhausts[0].system.volume();
        sim_on.engine.exhausts[0].system.initialize(
            units::pressure(1.5, units::ATM),
            vol,
            600.0,
            crate::gas::Mix::DEFAULT,
            5,
        );
        sim_off.engine.exhausts[0].system.initialize(
            units::pressure(1.5, units::ATM),
            vol,
            600.0,
            crate::gas::Mix::DEFAULT,
            5,
        );

        sim_on.set_starter_enabled(true);
        sim_off.set_starter_enabled(true);

        // Run identical partial interval (`start_frame` requests more steps than executed).
        assert!(sim_on.start_frame(0.01));
        assert!(sim_off.start_frame(0.01));
        for _ in 0..15 {
            assert!(sim_on.simulate_step());
            assert!(sim_off.simulate_step());
        }
        sim_on.end_frame();
        sim_off.end_frame();

        let meas = sim_on.collector_to_atmosphere_outlet_flow();
        assert_eq!(meas.molar_status(), crate::OutletMeasurementStatus::Valid);
        assert_eq!(meas.volume_status(), crate::OutletVolumeStatus::Valid);
        // Elapsed duration reflects the 15 completed steps, NOT the requested 0.01 s frame.
        assert!((meas.elapsed_simulation_s() - 15.0 * sim_on.get_timestep()).abs() < 1e-12);
        assert!(meas.forward_moles().unwrap() > 0.0);
        assert!(meas.net_actual_litres_per_s().unwrap() > 0.0);

        // Disabled mode reports Disabled and produces bitwise-identical physics/audio state.
        let meas_off = sim_off.collector_to_atmosphere_outlet_flow();
        assert_eq!(
            meas_off.molar_status(),
            crate::OutletMeasurementStatus::Disabled
        );
        assert_eq!(meas_off.net_moles(), None);
        assert_eq!(
            sim_on.engine.exhausts[0].system.pressure().to_bits(),
            sim_off.engine.exhausts[0].system.pressure().to_bits()
        );
        assert_eq!(
            sim_on.engine.exhausts[0].flow.to_bits(),
            sim_off.engine.exhausts[0].flow.to_bits()
        );
        assert_eq!(
            sim_on.get_total_exhaust_flow().to_bits(),
            sim_off.get_total_exhaust_flow().to_bits()
        );
        assert_eq!(
            sim_on.exhaust_flow_staging_buffer,
            sim_off.exhaust_flow_staging_buffer
        );

        // A zero-step frame must become ZeroSteps and must NOT retain stale measurement.
        sim_on.step(0);
        let after_zero = sim_on.collector_to_atmosphere_outlet_flow();
        assert_eq!(
            after_zero.molar_status(),
            crate::OutletMeasurementStatus::ZeroSteps
        );
        assert_eq!(after_zero.net_actual_litres_per_s(), None);
    }

    #[test]
    fn collector_outlet_elapsed_time_never_multiplies_by_exhaust_count() {
        let mut sim = build_single_cylinder_simulator();
        let extra = ExhaustSystem::new(&ExhaustSystemParameters {
            length: 1.0,
            collector_cross_section_area: 2e-3,
            outlet_flow_rate: GasSystem::k_carb(500.0),
            primary_tube_length: 0.5,
            primary_flow_rate: GasSystem::k_carb(200.0),
            velocity_decay: 0.5,
            audio_volume: 1.0,
            impulse_response: None,
        });
        sim.engine.exhausts.push(extra);
        sim.exhaust_flow_staging_buffer.resize(2, 0.0);

        sim.step(12);
        let m = sim.collector_to_atmosphere_outlet_flow();
        assert_eq!(m.molar_status(), crate::OutletMeasurementStatus::Valid);
        assert!((m.elapsed_simulation_s() - 12.0 * sim.get_timestep()).abs() < 1e-12);
    }
}
