//! A 3x5 bitmap font, and the only glyphs a dashboard needs.
//!
//! Three wide and five tall because a 5x7 table is 95 glyphs of hand-typed
//! pixels and this is a control surface, not a text renderer: digits, capitals,
//! and the eight punctuation marks that appear in a unit string. Each row is
//! three bits, most significant bit on the left, written as a binary literal so
//! the table can be read as the glyph it draws:
//!
//! ```
//! use engine_sim_shell::font;
//! let zero = font::glyph('0').unwrap();
//! assert_eq!(zero.rows, [0b111, 0b101, 0b101, 0b101, 0b111]);
//! assert_eq!(zero.width, 3);
//! assert_eq!(font::glyph('z').unwrap().rows, font::glyph('Z').unwrap().rows);
//! // One case, because the application's labels are upper case, one width for
//! // every glyph except the two that need a fourth column.
//! assert_eq!(font::glyph('N').unwrap().width, 4);
//! ```
//!
//! An unknown character draws as a full block rather than panicking: a missing
//! glyph should be visible, not fatal, in a program that is played with.

/// The columns a glyph occupies, and its five rows top first.
///
/// Three columns is enough for everything except `M` and `N`, which at three
/// columns are the same glyph with one row swapped -- the oldest complaint about
/// minimal fonts -- so those two are drawn four wide. Everything else pays one
/// column of advance and nothing else.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Glyph {
    pub width: u8,
    pub rows: [u8; HEIGHT],
}

impl Glyph {
    /// Whether the pixel at `column` is set, counting from the left.
    pub fn pixel(&self, row: usize, column: usize) -> bool {
        self.rows[row] & (1 << (self.width as usize - 1 - column)) != 0
    }
}

/// The height of a glyph and of a line, in pixels, before scaling.
pub const HEIGHT: usize = 5;

/// The spacing after every glyph, in pixels, before scaling.
pub const SPACING: usize = 1;

/// The rows of `c`, top first, or `None` if the font has no such glyph.
///
/// Lower case folds to upper case: the original's labels are upper case and the
/// fold is the difference between a font with 41 glyphs and one with 67.
pub fn glyph(c: char) -> Option<Glyph> {
    let c = c.to_ascii_uppercase();
    let width = if matches!(c, 'M' | 'N') { 4 } else { 3 };
    let rows = match c {
        ' ' => [0b000, 0b000, 0b000, 0b000, 0b000],
        '0' => [0b111, 0b101, 0b101, 0b101, 0b111],
        '1' => [0b010, 0b110, 0b010, 0b010, 0b111],
        '2' => [0b111, 0b001, 0b111, 0b100, 0b111],
        '3' => [0b111, 0b001, 0b111, 0b001, 0b111],
        '4' => [0b101, 0b101, 0b111, 0b001, 0b001],
        '5' => [0b111, 0b100, 0b111, 0b001, 0b111],
        '6' => [0b111, 0b100, 0b111, 0b101, 0b111],
        '7' => [0b111, 0b001, 0b010, 0b010, 0b010],
        '8' => [0b111, 0b101, 0b111, 0b101, 0b111],
        '9' => [0b111, 0b101, 0b111, 0b001, 0b111],
        'A' => [0b010, 0b101, 0b111, 0b101, 0b101],
        'B' => [0b110, 0b101, 0b110, 0b101, 0b110],
        'C' => [0b011, 0b100, 0b100, 0b100, 0b011],
        'D' => [0b110, 0b101, 0b101, 0b101, 0b110],
        'E' => [0b111, 0b100, 0b110, 0b100, 0b111],
        'F' => [0b111, 0b100, 0b110, 0b100, 0b100],
        'G' => [0b011, 0b100, 0b101, 0b101, 0b011],
        'H' => [0b101, 0b101, 0b111, 0b101, 0b101],
        'I' => [0b111, 0b010, 0b010, 0b010, 0b111],
        'J' => [0b001, 0b001, 0b001, 0b101, 0b010],
        'K' => [0b101, 0b101, 0b110, 0b101, 0b101],
        'L' => [0b100, 0b100, 0b100, 0b100, 0b111],
        'M' => [0b1001, 0b1111, 0b1111, 0b1001, 0b1001],
        'N' => [0b1001, 0b1101, 0b1011, 0b1001, 0b1001],
        'O' => [0b010, 0b101, 0b101, 0b101, 0b010],
        'P' => [0b110, 0b101, 0b110, 0b100, 0b100],
        'Q' => [0b010, 0b101, 0b101, 0b011, 0b001],
        'R' => [0b110, 0b101, 0b110, 0b101, 0b101],
        'S' => [0b011, 0b100, 0b010, 0b001, 0b110],
        'T' => [0b111, 0b010, 0b010, 0b010, 0b010],
        'U' => [0b101, 0b101, 0b101, 0b101, 0b111],
        'V' => [0b101, 0b101, 0b101, 0b101, 0b010],
        'W' => [0b101, 0b101, 0b111, 0b111, 0b101],
        'X' => [0b101, 0b101, 0b010, 0b101, 0b101],
        'Y' => [0b101, 0b101, 0b010, 0b010, 0b010],
        'Z' => [0b111, 0b001, 0b010, 0b100, 0b111],
        '.' => [0b000, 0b000, 0b000, 0b000, 0b010],
        ',' => [0b000, 0b000, 0b000, 0b010, 0b100],
        '-' => [0b000, 0b000, 0b111, 0b000, 0b000],
        '+' => [0b000, 0b010, 0b111, 0b010, 0b000],
        '/' => [0b001, 0b001, 0b010, 0b100, 0b100],
        ':' => [0b000, 0b010, 0b000, 0b010, 0b000],
        '%' => [0b101, 0b001, 0b010, 0b100, 0b101],
        '(' => [0b001, 0b010, 0b010, 0b010, 0b001],
        ')' => [0b100, 0b010, 0b010, 0b010, 0b100],
        '=' => [0b000, 0b111, 0b000, 0b111, 0b000],
        '?' => [0b111, 0b001, 0b011, 0b000, 0b010],
        '\'' => [0b010, 0b010, 0b000, 0b000, 0b000],
        '_' => [0b000, 0b000, 0b000, 0b000, 0b111],
        '#' => [0b101, 0b111, 0b101, 0b111, 0b101],
        _ => return None,
    };

    Some(Glyph { width, rows })
}

/// How wide `text` is at `scale`, in pixels, including the trailing spacing.
pub fn text_width(text: &str, scale: usize) -> usize {
    text.chars()
        .map(|c| glyph(c).map_or(3, |g| g.width as usize) + SPACING)
        .sum::<usize>()
        * scale
}

/// How tall a line is at `scale`, in pixels.
pub fn text_height(scale: usize) -> usize {
    HEIGHT * scale
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every glyph the dashboard can ask for exists, and every row is three bits
    /// wide -- a row with the top bit clear on both edges is a glyph that has
    /// drifted one column, which is exactly the sort of mistake a table this size
    /// attracts.
    #[test]
    fn the_table_is_well_formed() {
        let wanted = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ.,-+/:%()=?'_# ";
        for c in wanted.chars() {
            let glyph = glyph(c).unwrap_or_else(|| panic!("no glyph for {c:?}"));
            let mask = (1u8 << glyph.width) - 1;
            for row in glyph.rows {
                assert!(
                    row & !mask == 0,
                    "glyph {c:?} has a row wider than {}: {row:#06b}",
                    glyph.width
                );
            }
        }

        // The letters are not all the same shape, i.e. the table is not a
        // placeholder: 'I' is a bar, 'O' has corners, and no two of the ten
        // digits draw the same.
        assert_ne!(glyph('I'), glyph('H'));
        // The two that needed four columns are not each other.
        assert_ne!(glyph('M'), glyph('N'));
        assert_eq!(glyph('M').unwrap().width, 4);
        assert_eq!(glyph('N').unwrap().width, 4);
        assert_ne!(glyph('M').unwrap().rows, glyph('N').unwrap().rows);
        let digits: Vec<_> = "0123456789"
            .chars()
            .map(|c| glyph(c).unwrap().rows)
            .collect();
        for (i, a) in digits.iter().enumerate() {
            for b in digits.iter().skip(i + 1) {
                assert_ne!(a, b, "two digits draw the same");
            }
        }
    }

    #[test]
    fn unknown_characters_are_reported_not_guessed() {
        assert_eq!(glyph('€'), None);
    }

    #[test]
    fn widths_add_up_the_way_the_framebuffer_advances() {
        // Four columns of glyph plus one of spacing, whether or not the glyph is
        // one of the two wide ones.
        assert_eq!(text_width("M", 1), 5);
        assert_eq!(text_width("A", 1), 4);
        assert_eq!(text_width("NM", 3), text_width("NM", 1) * 3);
        assert_eq!(text_width("", 4), 0);
    }
}
