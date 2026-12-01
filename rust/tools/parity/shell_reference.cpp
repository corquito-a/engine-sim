// The application shell's `configure()` as the original computes it.
//
// `EngineSimApplication::configure()` calls `ysColor::srgbiToLinear` eleven
// times and copies five unit strings. `ysColor` lives in delta-studio, the git
// submodule at `dependencies/submodules/delta-studio`, and is **not vendored in
// this tree**: `include/yds_color.h`, `src/yds_color.cpp`. The two functions the
// conversion is built from are therefore transcribed here exactly as upstream
// writes them -- `float` arithmetic, `float` constants, `::pow` on floats, which
// resolves to `powf` -- so that the port in
// `rust/crates/engine-sim-app/src/settings.rs` can be diffed against the real
// thing rather than against the sRGB specification.
//
// Transcribed from delta-studio `src/yds_color.cpp`:
//   float  ysColor::inverseGammaSrgb(float u)
//   ysVector ysColor::srgbToLinear(float r, float g, float b, float a)
//   ysVector ysColor::srgbiToLinear(unsigned int rgb, float a = 1.0f)
//
// Build and run:
//   g++ -O2 -std=c++17 -ffp-contract=off -o shell_reference shell_reference.cpp
//   ./shell_reference 0 hp lb-ft mph inHg psi \
//       0x0E1012 0xFFFFFF 0x0E1012 0xEF4545 0xFFFFFF 0xF394BE 0xEE4445 \
//       0xF4802A 0xFDBD2E 0x77CEE0 0xBDD869
//
// argv: fullscreen, five unit strings, then the eleven colours; output: one
// `name<TAB>value` line per derived field, colours as four `f32` bit patterns.

#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <string>

struct Vec4 { float x, y, z, w; };

static float inverseGammaSrgb(float u) {
    static constexpr float MinSrgbPower = 0.04045f;

    if (u < MinSrgbPower) {
        return u / 12.92f;
    } else {
        return ::pow((u + 0.055f) / 1.055f, 2.4f);
    }
}

static Vec4 srgbToLinear(float r, float g, float b, float a) {
    return Vec4{ inverseGammaSrgb(r), inverseGammaSrgb(g), inverseGammaSrgb(b), a };
}

static Vec4 srgbiToLinear(unsigned int rgb, float a = 1.0f) {
    const int b = rgb & 0xFF;
    const int g = (rgb >>= 8) & 0xFF;
    const int r = (rgb >>= 8) & 0xFF;
    return srgbToLinear(r / 255.0f, g / 255.0f, b / 255.0f, a);
}

static uint32_t bits(float f) { uint32_t u; std::memcpy(&u, &f, 4); return u; }

struct Settings {
    bool startFullscreen;
    std::string powerUnits, torqueUnits, speedUnits, pressureUnits, boostUnits;
    int colorBackground, colorForeground, colorShadow, colorHighlight1, colorHighlight2;
    int colorPink, colorRed, colorOrange, colorYellow, colorBlue, colorGreen;
};

static const char *channelNames[3] = { "r", "g", "b" };
static const char *colorNames[11] = {
    "background", "foreground", "shadow", "highlight1", "highlight2",
    "pink", "red", "orange", "yellow", "blue", "green"
};

int main(int argc, char **argv) {
    // `--table`: every input `srgbiToLinear` can be given -- one byte per
    // channel is `k / 255.0f` for k in 0..=255, and alpha is passed through --
    // as bit patterns, which is the data the Rust port's table is built from.
    if (argc == 2 && std::strcmp(argv[1], "--table") == 0) {
        for (int k = 0; k < 256; ++k) {
            std::printf("%d\t%08x\n", k, bits(srgbToLinear(k / 255.0f, 0.0f, 0.0f, 0.0f).x));
        }
        return 0;
    }

    // argv: fullscreen power torque speed pressure boost r... (11 colours)
    if (argc != 18) { std::fprintf(stderr, "usage: 18 args, or --table\n"); return 2; }
    Settings s;
    s.startFullscreen = std::atoi(argv[1]) != 0;
    s.powerUnits = argv[2]; s.torqueUnits = argv[3]; s.speedUnits = argv[4];
    s.pressureUnits = argv[5]; s.boostUnits = argv[6];
    int *colors[11] = {
        &s.colorBackground, &s.colorForeground, &s.colorShadow, &s.colorHighlight1,
        &s.colorHighlight2, &s.colorPink, &s.colorRed, &s.colorOrange,
        &s.colorYellow, &s.colorBlue, &s.colorGreen
    };
    for (int i = 0; i < 11; ++i) { *colors[i] = (int)std::strtol(argv[7 + i], nullptr, 0); }

    std::printf("start_fullscreen\t%d\n", (int)s.startFullscreen);
    std::printf("power_units\t%s\n", s.powerUnits.c_str());
    std::printf("torque_units\t%s\n", s.torqueUnits.c_str());
    std::printf("speed_units\t%s\n", s.speedUnits.c_str());
    std::printf("pressure_units\t%s\n", s.pressureUnits.c_str());
    std::printf("boost_units\t%s\n", s.boostUnits.c_str());
    for (int i = 0; i < 11; ++i) {
        Vec4 c = srgbiToLinear((unsigned int)*colors[i]);
        std::printf("color_%s\t%08x %08x %08x %08x\n", colorNames[i],
                    bits(c.x), bits(c.y), bits(c.z), bits(c.w));
    }
    return 0;
}
