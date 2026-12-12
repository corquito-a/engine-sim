//! Bounded EJ25 rolling-road diagnostic; no window, device, or power-curve claim.
//! CSV on stdout; invoke from source with `--frames 960`, capture it, and use
//! an external timeout. Includes a bounded acceleration run, not a steady-state power certification.
use engine_sim_app::input::Key;
use engine_sim_cli::Options;
use engine_sim_core::rolling_road::RollingRoadConfig;
use engine_sim_shell::{Controls, Driven, Readout};
fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let frames = match args.as_slice() {
        [] => 960,
        [flag, n] if flag == "--frames" => n.parse::<usize>().map_err(|_| "invalid frames")?,
        _ => return Err("usage: rolling_road_probe [--frames 60..3600]".into()),
    };
    if !(60..=3600).contains(&frames) {
        return Err("frames must be 60..3600".into());
    }
    let root = std::env::var_os("ENGINE_SIM_BENCH_ROOT")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.."));
    let opts = Options {
        search: vec![
            root.join("es").to_string_lossy().into(),
            root.join("assets").to_string_lossy().into(),
        ],
        async_audio: false,
        ..Default::default()
    };
    let mut sim = engine_sim_shell::engine_loader::prepare(
        root.join("assets/main.mr").to_str().ok_or("invalid root")?,
        &opts,
    )?
    .simulator;
    sim.configure_rolling_road(RollingRoadConfig::default())?;
    let mut controls = Controls::default();
    let mut total = 0usize;
    let mut time = 0.;
    println!("frame,time,gear,rpm,surface_kmh,active,target_kmh,crank_nm,crank_kw,wheel_kw,absorber_kw,clutch_heat_kw,wheel_storage_kw,roller_storage_kw,balance_error_w");
    for frame in 0..frames {
        let mut keys = vec![];
        if frame == 0 {
            keys.push(Key::A);
        }
        if frame < 60 {
            keys.push(Key::S);
        }
        if frame >= 90 {
            keys.push(Key::R);
        }
        if (120..=720).contains(&frame) && (frame - 120) % 120 == 0 {
            keys.push(Key::Up);
        }
        if frame >= 115 && (frame - 115) % 120 < 15 && frame < 850 {
            keys.push(Key::Shift);
        }
        if frame == 180 {
            keys.push(Key::D);
        }
        engine_sim_shell::apply(&mut controls, &keys, &mut sim, 1. / 60.);
        if let Some(error) = sim.rolling_road_error() {
            return Err(error.into());
        }
        if !sim.start_frame(1. / 60.) {
            return Err("rejected frame".into());
        }
        let steps = sim.simulation_steps();
        total += steps;
        if steps > 5000 || total > 3_000_000 {
            return Err("step budget exceeded".into());
        }
        while sim.simulate_step() {}
        sim.collect_audio_block();
        engine_sim_shell::audio_output::drain_audio(&mut sim, None);
        sim.end_frame();
        sim.render_audio_block();
        engine_sim_shell::audio_output::drain_audio(&mut sim, None);
        if sim.audio_input_failed() {
            return Err("audio input failed".into());
        }
        time += steps as f64 * sim.get_timestep();
        let r = Readout::from_simulator(&sim, time).driven(Driven::from(&controls));
        let m = sim.rolling_road_measurement().unwrap_or_default();
        println!(
            "{frame},{time},{},{},{},{},{},{},{},{},{},{},{},{},{}",
            r.gear,
            r.rpm,
            r.speed,
            r.rolling_road,
            m.target_surface_speed_m_s * 3.6,
            r.torque,
            r.power,
            r.wheel_power,
            r.absorber_power,
            r.clutch_heat,
            m.wheel_storage_w / 1000.,
            r.roller_storage,
            r.power_balance_error
        );
    }
    Ok(())
}
