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
    let simulator = build(&mut program, &options)?;
    // The temporary selected-file directory must not become a fallback for
    // unrelated future engines. Keep only the caller's configured search roots.
    options.search = current.search.clone();
    Ok(PreparedEngine { simulator, options })
}
