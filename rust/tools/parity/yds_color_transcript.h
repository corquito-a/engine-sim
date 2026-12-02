// delta-studio's `ysColor` conversion, transcribed for the two references that
// need it.
//
// `EngineSimApplication::configure()` (src/engine_sim_application.cpp:543) calls
// `ysColor::srgbiToLinear` eleven times. `ysColor` lives in delta-studio, the git
// submodule at `dependencies/submodules/delta-studio`, and is **not vendored in
// this tree**: `include/yds_color.h`, `src/yds_color.cpp`. The three functions
// the conversion is built from are therefore transcribed here exactly as
// upstream writes them -- `float` arithmetic, `float` constants, `::pow` on
// floats, which resolves to `powf` -- so that the port in
// `rust/crates/engine-sim-app/src/settings.rs` can be diffed against the real
// thing rather than against the sRGB specification.
//
// Transcribed from delta-studio `src/yds_color.cpp`:
//   float    ysColor::inverseGammaSrgb(float u)
//   ysVector ysColor::srgbToLinear(float r, float g, float b, float a)
//   ysVector ysColor::srgbiToLinear(unsigned int rgb, float a = 1.0f)
//
// Two references include this: `shell_reference.cpp` (the eleven default
// colours, and the 256-entry table the port's `INVERSE_GAMMA` is built from) and
// `script_reference.cpp` (`--app-state`, which is the same conversion applied to
// the settings a script wrote). One transcription, so one place to fix if
// upstream moves.
//
// It is a header and not a translation unit so both can stay single-file
// programs that a person can compile by hand:
//
//   g++ -O2 -std=c++17 -ffp-contract=off -o /tmp/shell_reference \
//       rust/tools/parity/shell_reference.cpp
//
// `-ffp-contract=off` is not optional: `std::pow` on a `float` is `powf`, and the
// two references must not contract the arithmetic around it any more than the
// Rust port does.

#ifndef ENGINE_SIM_YDS_COLOR_TRANSCRIPT_H
#define ENGINE_SIM_YDS_COLOR_TRANSCRIPT_H

#include <cmath>
#include <cstdint>
#include <cstring>

namespace yds_color {

struct Vec4 {
    float x, y, z, w;
};

inline float inverseGammaSrgb(float u) {
    static constexpr float MinSrgbPower = 0.04045f;

    if (u < MinSrgbPower) {
        return u / 12.92f;
    } else {
        return ::pow((u + 0.055f) / 1.055f, 2.4f);
    }
}

inline Vec4 srgbToLinear(float r, float g, float b, float a) {
    return Vec4{ inverseGammaSrgb(r), inverseGammaSrgb(g), inverseGammaSrgb(b), a };
}

inline Vec4 srgbiToLinear(unsigned int rgb, float a = 1.0f) {
    const int b = rgb & 0xFF;
    const int g = (rgb >>= 8) & 0xFF;
    const int r = (rgb >>= 8) & 0xFF;
    return srgbToLinear(r / 255.0f, g / 255.0f, b / 255.0f, a);
}

/// The four channels of a colour as raw bit patterns, which is how the port and
/// the references compare colours.
inline uint32_t bits(float f) {
    uint32_t u;
    std::memcpy(&u, &f, sizeof u);
    return u;
}

/// `configure()`'s eleven colours, in the order it assigns them, with the names
/// `settings.rs` uses. The colours themselves are the script's.
struct Binding {
    const char *name;
    int rgb;
};

} // namespace yds_color

#endif // ENGINE_SIM_YDS_COLOR_TRANSCRIPT_H
