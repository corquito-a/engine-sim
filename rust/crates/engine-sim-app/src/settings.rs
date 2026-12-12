//! What `EngineSimApplication::configure()` turns the script's settings into.
//!
//! The C++ is `src/engine_sim_application.cpp:543-562`: eleven
//! `ysColor::srgbiToLinear` conversions and five unit strings copied out of the
//! `ApplicationSettings` object that `set_application_settings` filled in. The
//! settings themselves are already gated (`SETTINGS`, all 40 scripts); this
//! module is the second half -- what the application *does* with them.
//!
//! ## Why the gamma curve is a table
//!
//! `ysColor` is part of delta-studio, a git submodule of the original repository
//! that is not vendored in this tree, so the conversion has to be ported. Its
//! inputs are bounded in a way that makes the port exact: `srgbiToLinear` takes
//! eight bits per channel, so `inverseGammaSrgb` is only ever called with
//! `k / 255.0f` for `k` in `0..=255`. There are 256 possible values, and
//! [`INVERSE_GAMMA`] is the original's answer for every one of them, recorded
//! from the transcribed C++ in `rust/tools/parity/shell_reference.cpp`:
//!
//! ```text
//! g++ -O2 -std=c++17 -ffp-contract=off -o /tmp/shell_reference \
//!     rust/tools/parity/shell_reference.cpp
//! /tmp/shell_reference --table
//! ```
//!
//! A table rather than a formula for two reasons. The first is that the formula
//! is `inverseGammaSrgb`'s, and a table of the original's answers cannot drift
//! with a compiler or a library. The second is history: when this was written,
//! this workspace's `f32` `powf` was musl's from `libm`, glibc's was not, and
//! **23 of the 256 inputs differed, each by one ulp** (`tests/powf_gap.rs`).
//! `f32` `powf` is now the ARM optimized-routines algorithm the C++ was calling,
//! and that test measures zero differences -- but the table stays, because the
//! table is what the *original* answered, not what any library answers.
//!
//! The table is pinned three ways: the eleven colours of the default settings as
//! raw bit patterns, a hash over all 256 entries, and monotonicity, so an entry
//! cannot be edited by accident.

pub use engine_sim_script::objects::ApplicationSettings;

/// A linear RGBA colour, i.e. what `ysColor::srgbiToLinear` returns as a
/// `ysVector`. `a` is not converted; it is passed through.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rgba {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Rgba {
    /// The four channels as raw bit patterns, which is how the colours are
    /// compared: two colours are the same colour when their bits match.
    pub fn bits(self) -> [u32; 4] {
        [
            self.r.to_bits(),
            self.g.to_bits(),
            self.b.to_bits(),
            self.a.to_bits(),
        ]
    }
}

/// `ysColor::inverseGammaSrgb(k / 255.0f)` for every `k`, as `f32` bit
/// patterns, recorded from `rust/tools/parity/shell_reference.cpp --table`.
const INVERSE_GAMMA: [u32; 256] = [
    0x00000000, 0x399f22b4, 0x3a1f22b4, 0x3a6eb40e, 0x3a9f22b4, 0x3ac6eb61, 0x3aeeb40e, 0x3b0b3e5d,
    0x3b1f22b4, 0x3b33070b, 0x3b46eb61, 0x3b5b518d, 0x3b70f18d, 0x3b83e1c6, 0x3b8fe616, 0x3b9c87fd,
    0x3ba9c9b7, 0x3bb7ad6f, 0x3bc63549, 0x3bd56361, 0x3be539c1, 0x3bf5ba70, 0x3c0373b5, 0x3c0c6152,
    0x3c15a703, 0x3c1f45be, 0x3c293e6b, 0x3c3391f7, 0x3c3e4149, 0x3c494d43, 0x3c54b6c7, 0x3c607eb1,
    0x3c6ca5df, 0x3c792d22, 0x3c830aa8, 0x3c89af9f, 0x3c9085db, 0x3c978dc5, 0x3c9ec7c2, 0x3ca63433,
    0x3cadd37d, 0x3cb5a601, 0x3cbdac20, 0x3cc5e639, 0x3cce54ab, 0x3cd6f7d5, 0x3cdfd010, 0x3ce8ddb9,
    0x3cf2212c, 0x3cfb9ac1, 0x3d02a569, 0x3d0798dc, 0x3d0ca7e6, 0x3d11d2af, 0x3d171963, 0x3d1c7c2e,
    0x3d21fb3c, 0x3d2796b2, 0x3d2d4ebb, 0x3d332380, 0x3d39152b, 0x3d3f23e3, 0x3d454fd1, 0x3d4b991c,
    0x3d51ffef, 0x3d58846a, 0x3d5f26b7, 0x3d65e6fe, 0x3d6cc564, 0x3d73c20f, 0x3d7add29, 0x3d810b67,
    0x3d84b795, 0x3d887330, 0x3d8c3e4a, 0x3d9018f6, 0x3d940345, 0x3d97fd4a, 0x3d9c0716, 0x3da020bb,
    0x3da44a4b, 0x3da883d7, 0x3daccd70, 0x3db12728, 0x3db59112, 0x3dba0b3b, 0x3dbe95b5, 0x3dc33092,
    0x3dc7dbe2, 0x3dcc97b6, 0x3dd1641f, 0x3dd6412c, 0x3ddb2eef, 0x3de02d77, 0x3de53cd5, 0x3dea5d19,
    0x3def8e52, 0x3df4d091, 0x3dfa23e8, 0x3dff8861, 0x3e027f07, 0x3e054280, 0x3e080ea3, 0x3e0ae378,
    0x3e0dc105, 0x3e10a754, 0x3e13966b, 0x3e168e52, 0x3e198f10, 0x3e1c98ad, 0x3e1fab30, 0x3e22c6a3,
    0x3e25eb09, 0x3e29186c, 0x3e2c4ed0, 0x3e2f8e41, 0x3e32d6c4, 0x3e362861, 0x3e39831e, 0x3e3ce703,
    0x3e405416, 0x3e43ca5f, 0x3e4749e4, 0x3e4ad2ae, 0x3e4e64c2, 0x3e520027, 0x3e55a4e6, 0x3e595303,
    0x3e5d0a8b, 0x3e60cb7c, 0x3e6495e0, 0x3e6869bf, 0x3e6c4720, 0x3e702e0c, 0x3e741e84, 0x3e781890,
    0x3e7c1c38, 0x3e8014c2, 0x3e82203c, 0x3e84308d, 0x3e8645ba, 0x3e885fc5, 0x3e8a7eb2, 0x3e8ca283,
    0x3e8ecb3d, 0x3e90f8e1, 0x3e932b74, 0x3e9562f8, 0x3e979f71, 0x3e99e0e2, 0x3e9c274e, 0x3e9e72b7,
    0x3ea0c322, 0x3ea31892, 0x3ea57308, 0x3ea7d289, 0x3eaa3718, 0x3eaca0b7, 0x3eaf0f69, 0x3eb18333,
    0x3eb3fc18, 0x3eb67a18, 0x3eb8fd37, 0x3ebb8579, 0x3ebe12e1, 0x3ec0a571, 0x3ec33d2d, 0x3ec5da17,
    0x3ec87c33, 0x3ecb2383, 0x3ecdd00b, 0x3ed081cd, 0x3ed338cc, 0x3ed5f50b, 0x3ed8b68d, 0x3edb7d54,
    0x3ede4965, 0x3ee11ac1, 0x3ee3f16b, 0x3ee6cd67, 0x3ee9aeb6, 0x3eec955d, 0x3eef815d, 0x3ef272ba,
    0x3ef56976, 0x3ef86594, 0x3efb6717, 0x3efe6e02, 0x3f00bd2d, 0x3f02460e, 0x3f03d1a7, 0x3f055ff9,
    0x3f06f106, 0x3f0884cf, 0x3f0a1b56, 0x3f0bb49b, 0x3f0d50a0, 0x3f0eef67, 0x3f1090f1, 0x3f12353e,
    0x3f13dc51, 0x3f15862b, 0x3f1732cd, 0x3f18e239, 0x3f1a946f, 0x3f1c4971, 0x3f1e0141, 0x3f1fbbdf,
    0x3f21794e, 0x3f23398e, 0x3f24fca0, 0x3f26c286, 0x3f288b41, 0x3f2a56d3, 0x3f2c253d, 0x3f2df680,
    0x3f2fca9e, 0x3f31a197, 0x3f337b6c, 0x3f355820, 0x3f3737b3, 0x3f391a26, 0x3f3aff7c, 0x3f3ce7b5,
    0x3f3ed2d2, 0x3f40c0d4, 0x3f42b1be, 0x3f44a590, 0x3f469c4b, 0x3f4895f1, 0x3f4a9282, 0x3f4c9201,
    0x3f4e946e, 0x3f5099cb, 0x3f52a218, 0x3f54ad57, 0x3f56bb8a, 0x3f58ccb0, 0x3f5ae0cd, 0x3f5cf7e0,
    0x3f5f11ec, 0x3f612eee, 0x3f634eef, 0x3f6571e9, 0x3f6797e3, 0x3f69c0d6, 0x3f6beccd, 0x3f6e1bbf,
    0x3f704db8, 0x3f7282af, 0x3f74baae, 0x3f76f5ae, 0x3f7933b9, 0x3f7b74c6, 0x3f7db8e0, 0x3f800000,
];

/// `ysColor::srgbiToLinear(unsigned int rgb, float a)`: eight bits per channel,
/// red in the top byte, alpha passed through unconverted.
///
/// ```
/// use engine_sim_app::settings::srgbi_to_linear;
/// let white = srgbi_to_linear(0xFFFFFF, 0.5);
/// assert_eq!(white.r, 1.0);
/// assert_eq!(white.a, 0.5);
/// assert_eq!(srgbi_to_linear(0x000000, 1.0).b, 0.0);
/// ```
pub fn srgbi_to_linear(rgb: u32, a: f32) -> Rgba {
    let b = (rgb & 0xFF) as usize;
    let g = ((rgb >> 8) & 0xFF) as usize;
    let r = ((rgb >> 16) & 0xFF) as usize;

    Rgba {
        r: f32::from_bits(INVERSE_GAMMA[r]),
        g: f32::from_bits(INVERSE_GAMMA[g]),
        b: f32::from_bits(INVERSE_GAMMA[b]),
        a,
    }
}

/// The state `configure()` derives. One field per C++ member of the same name,
/// in the order `configure()` assigns them.
#[derive(Clone, Debug, PartialEq)]
pub struct Configuration {
    pub start_fullscreen: bool,

    pub power_units: String,
    pub torque_units: String,
    pub speed_units: String,
    pub pressure_units: String,
    pub boost_units: String,

    pub background: Rgba,
    pub foreground: Rgba,
    pub shadow: Rgba,
    pub highlight1: Rgba,
    pub highlight2: Rgba,
    pub pink: Rgba,
    pub red: Rgba,
    pub orange: Rgba,
    pub yellow: Rgba,
    pub blue: Rgba,
    pub green: Rgba,
}

impl Configuration {
    /// `EngineSimApplication::configure(settings)`, minus the window call.
    ///
    /// The C++ assigns each colour from the settings field of the same name with
    /// identical names; the transcription is one line per member so the two can
    /// be diffed by eye.
    pub fn from_settings(settings: &ApplicationSettings) -> Self {
        Self {
            start_fullscreen: settings.start_fullscreen,

            power_units: settings.power_units.clone(),
            torque_units: settings.torque_units.clone(),
            speed_units: settings.speed_units.clone(),
            pressure_units: settings.pressure_units.clone(),
            boost_units: settings.boost_units.clone(),

            background: srgbi_to_linear(settings.color_background as u32, 1.0),
            foreground: srgbi_to_linear(settings.color_foreground as u32, 1.0),
            shadow: srgbi_to_linear(settings.color_shadow as u32, 1.0),
            highlight1: srgbi_to_linear(settings.color_highlight1 as u32, 1.0),
            highlight2: srgbi_to_linear(settings.color_highlight2 as u32, 1.0),
            pink: srgbi_to_linear(settings.color_pink as u32, 1.0),
            red: srgbi_to_linear(settings.color_red as u32, 1.0),
            orange: srgbi_to_linear(settings.color_orange as u32, 1.0),
            yellow: srgbi_to_linear(settings.color_yellow as u32, 1.0),
            blue: srgbi_to_linear(settings.color_blue as u32, 1.0),
            green: srgbi_to_linear(settings.color_green as u32, 1.0),
        }
    }

    /// `configure()`'s derived state as the lines `--app-state` prints, in the
    /// order `configure()` assigns the fields.
    ///
    /// The format is `script_reference --app-state`'s, which is what the APPSTATE
    /// gate diffs against: `name<TAB>value`, one line per field, colours as four
    /// `f32` bit patterns. Three programs print this -- the C++ oracle, this
    /// crate's examples and `engine-sim-cli --app-state` -- and only the oracle
    /// has its own copy of it, on purpose.
    pub fn app_state_lines(&self) -> Vec<String> {
        let mut lines = Vec::with_capacity(17);

        lines.push(format!(
            "start_fullscreen\t{}",
            self.start_fullscreen as i32
        ));
        lines.push(format!("power_units\t{}", self.power_units));
        lines.push(format!("torque_units\t{}", self.torque_units));
        lines.push(format!("speed_units\t{}", self.speed_units));
        lines.push(format!("pressure_units\t{}", self.pressure_units));
        lines.push(format!("boost_units\t{}", self.boost_units));

        for (name, color) in [
            ("background", self.background),
            ("foreground", self.foreground),
            ("shadow", self.shadow),
            ("highlight1", self.highlight1),
            ("highlight2", self.highlight2),
            ("pink", self.pink),
            ("red", self.red),
            ("orange", self.orange),
            ("yellow", self.yellow),
            ("blue", self.blue),
            ("green", self.green),
        ] {
            let [r, g, b, a] = color.bits();
            lines.push(format!(
                "color_{}\t{:08x} {:08x} {:08x} {:08x}",
                name, r, g, b, a
            ));
        }

        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// FNV-1a over the 256 entries, each as four little-endian bytes. One number
    /// that pins every entry of the table.
    const TABLE_HASH: u32 = 0xf2ffe35f;

    /// The eleven colours of the default settings as the original converts them
    /// -- `shell_reference` with the default settings -- as `r g b a` bit
    /// patterns. Regenerate with the command in this module's documentation.
    const REFERENCE: [(u32, [u32; 4]); 11] = [
        (0x0E1012, [0x3b8fe616, 0x3ba9c9b7, 0x3bc63549, 0x3f800000]),
        (0xFFFFFF, [0x3f800000, 0x3f800000, 0x3f800000, 0x3f800000]),
        (0x0E1012, [0x3b8fe616, 0x3ba9c9b7, 0x3bc63549, 0x3f800000]),
        (0xEF4545, [0x3f5cf7e0, 0x3d73c20f, 0x3d73c20f, 0x3f800000]),
        (0xFFFFFF, [0x3f800000, 0x3f800000, 0x3f800000, 0x3f800000]),
        (0xF394BE, [0x3f6571e9, 0x3e979f71, 0x3f03d1a7, 0x3f800000]),
        (0xEE4445, [0x3f5ae0cd, 0x3d6cc564, 0x3d73c20f, 0x3f800000]),
        (0xF4802A, [0x3f6797e3, 0x3e5d0a8b, 0x3cbdac20, 0x3f800000]),
        (0xFDBD2E, [0x3f7b74c6, 0x3f02460e, 0x3cdfd010, 0x3f800000]),
        (0x77CEE0, [0x3e3ce703, 0x3f1e0141, 0x3f3ed2d2, 0x3f800000]),
        (0xBDD869, [0x3f02460e, 0x3f2fca9e, 0x3e10a754, 0x3f800000]),
    ];

    #[test]
    fn the_table_is_the_reference_table() {
        let mut hash: u32 = 2_166_136_261;

        for entry in INVERSE_GAMMA {
            for byte in entry.to_le_bytes() {
                hash = (hash ^ byte as u32).wrapping_mul(16_777_619);
            }
        }

        assert_eq!(
            hash, TABLE_HASH,
            "the table no longer matches shell_reference --table"
        );
    }

    #[test]
    fn the_curve_is_monotonic_and_ends_exactly() {
        assert_eq!(INVERSE_GAMMA[0], 0, "black must be exactly 0.0");

        for k in 0..255 {
            let dark = f32::from_bits(INVERSE_GAMMA[k]);
            let light = f32::from_bits(INVERSE_GAMMA[k + 1]);

            assert!(
                dark <= light,
                "channel {k} is brighter than channel {}: {dark} > {light}",
                k + 1
            );
        }

        assert_eq!(
            f32::from_bits(INVERSE_GAMMA[255]),
            1.0,
            "white must be exactly 1.0"
        );
    }

    #[test]
    fn the_default_colours_are_the_originals_bits() {
        for (rgb, expected) in REFERENCE {
            let colour = srgbi_to_linear(rgb, 1.0);

            assert_eq!(
                colour.bits(),
                expected,
                "0x{rgb:06X} converts differently in this port ({:?}) than in the C++ ({expected:?})",
                colour.bits()
            );
        }
    }

    #[test]
    fn alpha_is_the_arguments_alpha() {
        assert_eq!(srgbi_to_linear(0x123456, 1.0).a, 1.0);
        assert_eq!(srgbi_to_linear(0x123456, 0.25).a, 0.25);
    }

    #[test]
    fn the_byte_order_is_red_in_the_top_byte() {
        // `srgbiToLinear` shifts red down from the top: 0x00FF00 is green.
        let green = srgbi_to_linear(0x00FF00, 1.0);
        assert_eq!(green.g, 1.0);
        assert_eq!(green.r, 0.0);
        assert_eq!(green.b, 0.0);

        let red = srgbi_to_linear(0xFF0000, 1.0);
        assert_eq!(red.r, 1.0);
        assert_eq!(red.g, 0.0);

        let blue = srgbi_to_linear(0x0000FF, 1.0);
        assert_eq!(blue.b, 1.0);
        assert_eq!(blue.r, 0.0);
    }

    #[test]
    fn the_default_settings_produce_the_default_colours() {
        let configuration = Configuration::from_settings(&ApplicationSettings::default());

        assert!(!configuration.start_fullscreen);
        assert_eq!(configuration.power_units, "hp");
        assert_eq!(configuration.torque_units, "lb-ft");
        assert_eq!(configuration.speed_units, "mph");
        assert_eq!(configuration.pressure_units, "inHg");
        assert_eq!(configuration.boost_units, "psi");

        assert_eq!(configuration.background.bits(), REFERENCE[0].1);
        assert_eq!(configuration.foreground.bits(), REFERENCE[1].1);
        assert_eq!(configuration.shadow.bits(), REFERENCE[2].1);
        assert_eq!(configuration.highlight1.bits(), REFERENCE[3].1);
        assert_eq!(configuration.highlight2.bits(), REFERENCE[4].1);
        assert_eq!(configuration.pink.bits(), REFERENCE[5].1);
        assert_eq!(configuration.red.bits(), REFERENCE[6].1);
        assert_eq!(configuration.orange.bits(), REFERENCE[7].1);
        assert_eq!(configuration.yellow.bits(), REFERENCE[8].1);
        assert_eq!(configuration.blue.bits(), REFERENCE[9].1);
        assert_eq!(configuration.green.bits(), REFERENCE[10].1);
    }

    /// The wiring gate: eleven *distinct* colours and five distinct strings, so a
    /// copy-paste that assigns one member from another member's field shows up as
    /// a wrong colour rather than as a coincidence.
    #[test]
    fn every_field_reaches_its_own_member() {
        let mut settings = ApplicationSettings::default();
        settings.start_fullscreen = true;
        settings.power_units = "kW".to_string();
        settings.torque_units = "Nm".to_string();
        settings.speed_units = "km/h".to_string();
        settings.pressure_units = "bar".to_string();
        settings.boost_units = "kPa".to_string();

        settings.color_background = 0x010101;
        settings.color_foreground = 0x020202;
        settings.color_shadow = 0x030303;
        settings.color_highlight1 = 0x040404;
        settings.color_highlight2 = 0x050505;
        settings.color_pink = 0x060606;
        settings.color_red = 0x070707;
        settings.color_orange = 0x080808;
        settings.color_yellow = 0x090909;
        settings.color_blue = 0x0A0A0A;
        settings.color_green = 0x0B0B0B;

        let configuration = Configuration::from_settings(&settings);

        assert!(configuration.start_fullscreen);
        assert_eq!(configuration.power_units, "kW");
        assert_eq!(configuration.torque_units, "Nm");
        assert_eq!(configuration.speed_units, "km/h");
        assert_eq!(configuration.pressure_units, "bar");
        assert_eq!(configuration.boost_units, "kPa");

        assert_eq!(configuration.background, srgbi_to_linear(0x010101, 1.0));
        assert_eq!(configuration.foreground, srgbi_to_linear(0x020202, 1.0));
        assert_eq!(configuration.shadow, srgbi_to_linear(0x030303, 1.0));
        assert_eq!(configuration.highlight1, srgbi_to_linear(0x040404, 1.0));
        assert_eq!(configuration.highlight2, srgbi_to_linear(0x050505, 1.0));
        assert_eq!(configuration.pink, srgbi_to_linear(0x060606, 1.0));
        assert_eq!(configuration.red, srgbi_to_linear(0x070707, 1.0));
        assert_eq!(configuration.orange, srgbi_to_linear(0x080808, 1.0));
        assert_eq!(configuration.yellow, srgbi_to_linear(0x090909, 1.0));
        assert_eq!(configuration.blue, srgbi_to_linear(0x0A0A0A, 1.0));
        assert_eq!(configuration.green, srgbi_to_linear(0x0B0B0B, 1.0));
    }

    /// The `--app-state` lines for the default settings: seventeen of them, in
    /// `configure()`'s order, with the pinned reference bits rather than a
    /// re-derivation of them.
    #[test]
    fn the_app_state_lines_are_the_reference_lines() {
        let configuration = Configuration::from_settings(&ApplicationSettings::default());
        let lines = configuration.app_state_lines();

        assert_eq!(lines.len(), 17, "6 settings lines and 11 colours");

        assert_eq!(lines[0], "start_fullscreen\t0");
        assert_eq!(lines[1], "power_units\thp");
        assert_eq!(lines[5], "boost_units\tpsi");
        assert_eq!(
            lines[6],
            "color_background\t3b8fe616 3ba9c9b7 3bc63549 3f800000"
        );
        assert_eq!(lines[11], "color_pink\t3f6571e9 3e979f71 3f03d1a7 3f800000");
        assert_eq!(
            lines[16],
            "color_green\t3f02460e 3f2fca9e 3e10a754 3f800000"
        );
    }

    #[test]
    fn custom_app_state_lines_reflect_fullscreen_units_and_endpoints() {
        let mut settings = ApplicationSettings::default();
        settings.start_fullscreen = true;
        settings.power_units = "PS".to_string();
        settings.color_background = 0x000000;
        settings.color_green = 0xFFFFFF;

        let lines = Configuration::from_settings(&settings).app_state_lines();
        assert_eq!(lines[0], "start_fullscreen\t1");
        assert_eq!(lines[1], "power_units\tPS");
        assert_eq!(
            lines[6],
            "color_background\t00000000 00000000 00000000 3f800000"
        );
        assert_eq!(
            lines[16],
            "color_green\t3f800000 3f800000 3f800000 3f800000"
        );
    }
}
