//! Prepare a complete replacement before touching the running engine.
use engine_sim_cli::{build, load, search_paths, Options};
use engine_sim_core::Simulator;

pub struct PreparedEngine {
    pub simulator: Simulator,
    pub options: Options,
}

/// Reloads start safely stopped, in neutral, with released starter and no dyno.
/// Imported modules resolve beside the selected file as well as through the
/// existing search paths. Failure leaves all caller-owned state untouched.
pub fn prepare(script: &str, current: &Options) -> Result<PreparedEngine, String> {
    prepare_experiment(script, current, false, false)
}

/// Rebuild all initialized core geometry/DSP for an isolated PI-only experiment.
/// Script literals and the separate RPM coefficient remain legacy conventions.
pub fn prepare_experiment(
    script: &str,
    current: &Options,
    corrected_pi: bool,
    corrected_delay: bool,
) -> Result<PreparedEngine, String> {
    let _pi_scope = engine_sim_core::constants::PiScope::enter(corrected_pi);
    let mut search = current.search.clone();
    if let Some(parent) = std::path::Path::new(script)
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
    {
        let parent = parent
            .to_str()
            .ok_or("engine directory is not valid Unicode")?
            .to_string();
        if !search.contains(&parent) {
            search.insert(0, parent);
        }
    }
    let mut options = Options {
        script: script.into(),
        fps: current.fps,
        search,
        async_audio: current.async_audio,
        ignition: false,
        starter_seconds: 0.,
        throttle: 0.,
        dyno: None,
        gear: None,
        clutch: 1.,
        ..Options::default()
    };
    let mut program = load(&options, &search_paths(&options))?;
    let mut simulator = build(&mut program, &options)?;
    simulator.set_corrected_exhaust_delay(corrected_delay);
    // The temporary selected-file directory must not become a fallback for
    // unrelated future engines. Keep only the caller's configured search roots.
    options.search = current.search.clone();
    Ok(PreparedEngine { simulator, options })
}

#[cfg(test)]
mod experiment_tests {
    use super::*;
    use engine_sim_core::constants;
    #[test]
    fn all_combinations_rebuild_independently_and_restore_callers_convention() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let opts = Options {
            async_audio: false,
            search: vec![
                root.join("es").to_string_lossy().into(),
                root.join("assets").to_string_lossy().into(),
            ],
            ..Default::default()
        };
        let script = root.join("assets/main.mr");
        let mut legacy_area = None;
        for (pi, delay) in [(false, false), (false, true), (true, false), (true, true)] {
            let mut prepared =
                prepare_experiment(script.to_str().unwrap(), &opts, pi, delay).unwrap();
            let sim = &mut prepared.simulator;
            assert_eq!(sim.corrected_pi(), pi);
            assert_eq!(sim.corrected_exhaust_delay(), delay);
            assert_eq!(constants::pi().to_bits(), constants::PI.to_bits());
            // Cylinder geometry is initialized under the selected convention.
            let _scope = constants::PiScope::enter(pi);
            let area = sim.engine.banks[0].bore_surface_area();
            if !pi {
                legacy_area = Some(area);
            } else {
                assert_ne!(Some(area), legacy_area);
            }
            assert!(!sim.engine.ignition.enabled);
            assert!(sim.start_frame(sim.get_timestep() * 0.1));
            while sim.simulate_step() {}
            sim.end_frame();
        }
    }
}
