//! What `EngineSimApplication::configure()` turns the script's settings into.
//!
//! The C++ is `src/engine_sim_application.cpp:543-562`: eleven
//! `ysColor::srgbiToLinear` conversions and five unit strings copied out of the
//! `ApplicationSettings` object that `set_application_settings` filled in. The
//! settings themselves are already gated (`SETTINGS`, all 40 scripts); this
//! module is the second half — what the application *does* with them.
//!
//! ## Where the colour curve comes from
//!
//! `ysColor` is part of delta-studio, which is a git submodule of the original
//! repository (`dependencies/submodules/delta-studio`) and is not vendored in
//! this tree. The two functions the conversion is built from are transcribed
//! verbatim in [`rust/tools/parity/shell_reference.cpp`](../../../../../rust/tools/parity/shell_reference.cpp)
//! — `inverseGammaSrgb` and `srgbToLinear`, float arithmetic, float constants,
//! `::pow` on floats, which resolves to `powf` — and ported below with the same
//! operations in the same order. The unit test pins the eleven colours' bit
//! patterns against that C++ build, so the curve is checked rather than
//! assumed; `f32` `pow` goes through `engine-sim-maths`, the workspace's own
//! libm, exactly as the rest of the port does.

use engine_sim_maths::Maths;
use engine_sim_script::objects::ApplicationSettings;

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

/// `ysColor::inverseGammaSrgb` (`src/yds_color.cpp`): the sRGB transfer curve,
/// in `f32`, as upstream writes it.
#[inline]
fn inverse_gamma_srgb(u: f32) -> f32 {
    const MIN_SRGB_POWER: f32 = 0.04045;

    if u < MIN_SRGB_POWER {
        u / 12.92_f32
    } else {
        Maths::powf((u + 0.055_f32) / 1.055_f32, 2.4_f32)
    }
}

/// `ysColor::srgbToLinear`.
#[inline]
pub fn srgb_to_linear(r: f32, g: f32, b: f32, a: f32) -> Rgba {
    Rgba {
        r: inverse_gamma_srgb(r),
        g: inverse_gamma_srgb(g),
        b: inverse_gamma_srgb(b),
        a,
    }
}

/// `ysColor::srgbiToLinear(unsigned int rgb, float a)`: eight bits per channel,
/// red in the top byte.
pub fn srgbi_to_linear(rgb: u32, a: f32) -> Rgba {
    let b = (rgb & 0xFF) as i32;
    let g = ((rgb >> 8) & 0xFF) as i32;
    let r = ((rgb >> 16) & 0xFF) as i32;

    srgb_to_linear(
        r as f32 / 255.0_f32,
        g as f32 / 255.0_f32,
        b as f32 / 255.0_f32,
        a,
    )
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
    /// The C++ assigns ten of the eleven colours from ten settings fields with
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
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The eleven colours of the default settings, converted by
    /// `rust/tools/parity/shell_reference.cpp` — the transcribed `ysColor` code,
    /// built with `g++ -O2 -std=c++17 -ffp-contract=off` — printed as raw `f32`
    /// bit patterns for `r g b a`.
    ///
    /// Regenerate with:
    ///
    /// ```text
    /// g++ -O2 -std=c++17 -ffp-contract=off -o /tmp/shell_reference \
    ///     rust/tools/parity/shell_reference.cpp
    /// /tmp/shell_reference 0 hp lb-ft mph inHg psi \
    ///     0x0E1012 0xFFFFFF 0x0E1012 0xEF4545 0xFFFFFF 0xF394BE 0xEE4445 \
    ///     0xF4802A 0xFDBD2E 0x77CEE0 0xBDD869
    /// ```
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
    fn the_gamma_curve_is_the_originals_arithmetic() {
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
    fn the_endpoints_are_exact() {
        // 0x000000 -> 0.0 in every channel; 0xFF in every channel -> 1.0. Both
        // are exact in the transfer curve, so a formula that is *nearly* right
        // still passes here and only the table above catches it.
        assert_eq!(srgbi_to_linear(0x000000, 1.0).bits(), [0, 0, 0, 0x3f800000]);
        assert_eq!(
            srgbi_to_linear(0xFFFFFF, 1.0).bits(),
            [0x3f800000, 0x3f800000, 0x3f800000, 0x3f800000]
        );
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

    /// The wiring gate: eleven *distinct* colours and five distinct strings, so
    /// a copy-paste that assigns one member from another member's field shows
    /// up as a wrong colour rather than as a coincidence.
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
}
