//! Bundled antialiased console typography; no installed font or OS dependency.
//! Alpha masks are generated at four native sizes rather than magnifying the
//! diagnostic 3x5 font. Unsupported characters use a visible question mark.
use crate::{Framebuffer, Rgba8};
include!("console_font_data.rs");
const ALPHA: &[u8] = include_bytes!("../assets/console-font.alpha");
fn face(scale: usize) -> &'static (usize, usize, usize, [u8; 95]) {
    &FONTS[scale.clamp(1, 4) - 1]
}
fn glyph(c: char) -> usize {
    if (' '..='~').contains(&c) {
        c as usize - 32
    } else {
        '?' as usize - 32
    }
}
pub(crate) fn width(scale: usize, text: &str) -> i32 {
    let f = face(scale);
    text.chars().map(|c| f.3[glyph(c)] as i32).sum()
}
/// Elide by rendered width, not byte count; work remains bounded even for a
/// long filename or a string containing multibyte Unicode characters.
pub(crate) fn elide(scale: usize, text: &str, max_width: i32) -> String {
    let mut chars = text.chars();
    let mut out: String = chars.by_ref().take(max_width.max(0) as usize).collect();
    let truncated = chars.next().is_some();
    if !truncated && width(scale, &out) <= max_width {
        return out;
    }
    let dots = width(scale, "...");
    if dots > max_width {
        return String::new();
    }
    while !out.is_empty() && width(scale, &out) + dots > max_width {
        out.pop();
    }
    out.push_str("...");
    out
}
pub(crate) fn draw(
    f: &mut Framebuffer,
    mut x: i32,
    y: i32,
    scale: usize,
    text: &str,
    colour: Rgba8,
) {
    let (offset, w, h, advances) = face(scale);
    for c in text.chars() {
        let index = glyph(c);
        let start = offset + index * w * h;
        for row in 0..*h {
            for col in 0..*w {
                let a = ALPHA[start + row * w + col];
                if a > 0 {
                    f.blend(x + col as i32, y + row as i32, colour, a);
                }
            }
        }
        x += advances[index] as i32;
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn atlas_has_exact_bounds_and_real_antialiasing() {
        let last = &FONTS[3];
        assert_eq!(ALPHA.len(), last.0 + last.1 * last.2 * 95);
        assert!(ALPHA.iter().any(|a| *a > 0 && *a < 255));
        for f in &FONTS {
            assert!(f.3.iter().all(|a| *a as usize <= f.1));
        }
    }
    #[test]
    fn text_is_deterministic_clipped_and_measured() {
        let mut a = Framebuffer::new(100, 32);
        let mut b = a.clone();
        a.clear(Rgba8::WHITE);
        b.clear(Rgba8::WHITE);
        draw(&mut a, -3, 0, 2, "Torque 123", Rgba8::BLACK);
        draw(&mut b, -3, 0, 2, "Torque 123", Rgba8::BLACK);
        assert_eq!(a.xorshift(), b.xorshift());
        assert!(width(3, "123") > width(2, "123"));
        assert_eq!(width(2, "日本"), width(2, "??"));
    }

    #[test]
    fn long_and_unicode_labels_stay_inside_their_selector() {
        for label in ["W".repeat(4000), "日本語エンジン.mr".repeat(100)] {
            let fitted = elide(2, &label, 210);
            assert!(width(2, &fitted) <= 210);
            assert!(fitted.ends_with("..."));
        }
        assert_eq!(elide(2, "main.mr", 210), "main.mr");
        assert_eq!(elide(2, "too long", 1), "");
    }
}
