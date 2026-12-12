//! An RGBA8 framebuffer, and the six operations a dashboard needs.
//!
//! ```
//! use engine_sim_shell::framebuffer::{Framebuffer, Rgba8};
//! let mut fb = Framebuffer::new(2, 2);
//! fb.clear(Rgba8::rgb(10, 20, 30));
//! assert_eq!(&fb.pixels()[..4], &[10, 20, 30, 255]);
//! let mut copy = Framebuffer::new(2, 2);
//! assert!(copy.copy_from(&fb));
//! assert_eq!(copy.pixels(), fb.pixels());
//! ```
//!
//! Everything a frame is made of goes through here, which is what makes the
//! shell testable without a display: [`Framebuffer::to_ppm`] turns one into a
//! file this project can hash, and [`Framebuffer::xorshift`] into a number a test
//! can pin. Both are deterministic for the same reason the engine is: integers,
//! in a fixed order.

use crate::font;

/// Eight bits per channel, in memory order R, G, B, A.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgba8([u8; 4]);

impl Rgba8 {
    pub const BLACK: Rgba8 = Rgba8([0, 0, 0, 255]);
    pub const WHITE: Rgba8 = Rgba8([255, 255, 255, 255]);

    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Rgba8([r, g, b, 255])
    }

    /// A linear-light colour -- what `engine_sim_app::settings::Rgba` holds, because
    /// the C++ converts every setting through `ysColor::srgbiToLinear` -- turned
    /// back into the eight bits a display expects.
    ///
    /// This is the inverse of `srgbi_to_linear`'s table, computed rather than
    /// tabulated, and it is used *only* for presentation: no number the port
    /// compares ever passes through it.
    pub fn linear(r: f32, g: f32, b: f32) -> Self {
        fn channel(v: f32) -> u8 {
            let v = v.clamp(0.0, 1.0);
            let s = if v <= 0.003_130_8 {
                12.92 * v
            } else {
                1.055 * v.powf(1.0 / 2.4) - 0.055
            };
            (s * 255.0 + 0.5) as u8
        }

        Rgba8([channel(r), channel(g), channel(b), 255])
    }

    pub const fn channels(self) -> [u8; 4] {
        self.0
    }

    /// The same colour at `amount` of its brightness, for captions: the settings
    /// file's `shadow` is the *background*, so a caption drawn in it is invisible.
    pub fn dim(self, amount: f32) -> Rgba8 {
        let amount = amount.clamp(0.0, 1.0);
        let mut out = self.0;
        for channel in &mut out[..3] {
            *channel = (*channel as f32 * amount) as u8;
        }
        Rgba8(out)
    }
}

/// A width, a height, and `width * height * 4` bytes.
#[derive(Clone, Debug)]
pub struct Framebuffer {
    width: usize,
    height: usize,
    pixels: Vec<u8>,
}

impl Framebuffer {
    pub fn new(width: usize, height: usize) -> Self {
        assert!(width > 0 && height > 0);
        Self {
            width,
            height,
            pixels: vec![0; width * height * 4],
        }
    }

    pub fn width(&self) -> usize {
        self.width
    }

    pub fn height(&self) -> usize {
        self.height
    }

    /// The bytes, top row first, which is the order a Windows DIB wants when its
    /// height is negative.
    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    pub fn clear(&mut self, colour: Rgba8) {
        let c = colour.channels();
        for pixel in self.pixels.chunks_exact_mut(4) {
            pixel.copy_from_slice(&c);
        }
    }

    /// Exact-size copy avoids a per-pixel conversion in the native canvas path.
    pub fn copy_from(&mut self, source: &Self) -> bool {
        if (self.width, self.height) != (source.width, source.height) {
            return false;
        }
        self.pixels.copy_from_slice(&source.pixels);
        true
    }
    /// O(visible rows) clipped RGBA blit, including negative offsets. Source and
    /// destination are distinct borrows, so overlapping memory cannot alias.
    pub fn blit(&mut self, source: &Self, x: i32, y: i32) {
        let dx = x.max(0) as usize;
        let dy = y.max(0) as usize;
        let sx = if x < 0 { x.unsigned_abs() as usize } else { 0 };
        let sy = if y < 0 { y.unsigned_abs() as usize } else { 0 };
        if dx >= self.width || dy >= self.height || sx >= source.width || sy >= source.height {
            return;
        }
        let w = (source.width - sx).min(self.width - dx);
        let h = (source.height - sy).min(self.height - dy);
        for row in 0..h {
            let a = ((dy + row) * self.width + dx) * 4;
            let b = ((sy + row) * source.width + sx) * 4;
            self.pixels[a..a + w * 4].copy_from_slice(&source.pixels[b..b + w * 4]);
        }
    }

    pub fn put(&mut self, x: i32, y: i32, colour: Rgba8) {
        if x < 0 || y < 0 || x as usize >= self.width || y as usize >= self.height {
            return;
        }
        let at = (y as usize * self.width + x as usize) * 4;
        self.pixels[at..at + 4].copy_from_slice(&colour.channels());
    }

    /// Coverage blend used by the bundled font. Integer arithmetic keeps
    /// native/headless output identical; drawing outside the canvas is clipped.
    pub fn blend(&mut self, x: i32, y: i32, colour: Rgba8, alpha: u8) {
        if x < 0 || y < 0 || x as usize >= self.width || y as usize >= self.height {
            return;
        }
        let at = (y as usize * self.width + x as usize) * 4;
        let c = colour.channels();
        let a = alpha as u32;
        for (i, channel) in c.iter().take(3).enumerate() {
            self.pixels[at + i] =
                ((*channel as u32 * a + self.pixels[at + i] as u32 * (255 - a) + 127) / 255) as u8;
        }
        self.pixels[at + 3] = 255;
    }

    pub fn fill_rect(&mut self, x: i32, y: i32, w: i32, h: i32, colour: Rgba8) {
        for row in y..y + h {
            for column in x..x + w {
                self.put(column, row, colour);
            }
        }
    }

    /// A one-pixel rectangle outline, which is all a panel edge needs.
    pub fn stroke_rect(&mut self, x: i32, y: i32, w: i32, h: i32, colour: Rgba8) {
        self.fill_rect(x, y, w, 1, colour);
        self.fill_rect(x, y + h - 1, w, 1, colour);
        self.fill_rect(x, y, 1, h, colour);
        self.fill_rect(x + w - 1, y, 1, h, colour);
    }

    /// Bresenham. Vertical and horizontal runs are rectangles instead, because a
    /// needle is almost always one or the other and a run of `put`s is slower for
    /// no gain in a pixel-exact renderer.
    pub fn line(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, colour: Rgba8) {
        let (dx, dy) = ((x1 - x0).abs(), -(y1 - y0).abs());
        let (sx, sy) = (if x0 < x1 { 1 } else { -1 }, if y0 < y1 { 1 } else { -1 });
        let (mut x, mut y) = (x0, y0);
        let mut error = dx + dy;
        loop {
            self.put(x, y, colour);
            if x == x1 && y == y1 {
                return;
            }
            let e2 = 2 * error;
            if e2 >= dy {
                error += dy;
                x += sx;
            }
            if e2 <= dx {
                error += dx;
                y += sy;
            }
        }
    }

    /// Draws `text` with its top-left corner at (`x`, `y`), one `scale`x`scale`
    /// block per font pixel. A character the font does not have draws as a filled
    /// box, so a typo in a label is visible on screen.
    pub fn text(&mut self, x: i32, y: i32, scale: usize, text: &str, colour: Rgba8) {
        let scale = scale.max(1) as i32;
        let mut pen = x;
        for c in text.chars() {
            let width = match font::glyph(c) {
                Some(glyph) => {
                    for row in 0..font::HEIGHT {
                        for column in 0..glyph.width as usize {
                            if glyph.pixel(row, column) {
                                self.fill_rect(
                                    pen + column as i32 * scale,
                                    y + row as i32 * scale,
                                    scale,
                                    scale,
                                    colour,
                                );
                            }
                        }
                    }
                    glyph.width as i32
                }
                None => {
                    self.fill_rect(pen, y, 3 * scale, font::HEIGHT as i32 * scale, colour);
                    3
                }
            };
            pen += (width + font::SPACING as i32) * scale;
        }
    }

    /// A frame as a binary PPM (P6), which is the smallest image format a test can
    /// write and a human can open: no header fields to get wrong, no compression
    /// to make two identical frames differ.
    pub fn to_ppm(&self) -> Vec<u8> {
        let mut out = format!("P6\n{} {}\n255\n", self.width, self.height).into_bytes();
        out.reserve(self.width * self.height * 3);
        for pixel in self.pixels.chunks_exact(4) {
            out.extend_from_slice(&pixel[..3]);
        }
        out
    }

    /// A frame as text, for the places where a picture cannot go: a terminal, a
    /// pull request, or a machine that has neither a window nor an image viewer.
    ///
    /// Each cell is a block of pixels, drawn with the ramp `" .:-=+*#%@"` from the
    /// *fraction of the block that is lit* -- brighter than the background by more
    /// than noise. Coverage rather than average brightness, because both extremes
    /// lie: an average makes a three-pixel glyph stroke in an eight-pixel cell
    /// nearly invisible, and the brightest pixel makes a one-pixel panel border
    /// shout as loudly as a filled bar. The block is twice as tall as it is wide
    /// because a character cell is, so the picture keeps its proportions.
    ///
    /// This is a *view*, not a second renderer: it reads the same pixels the
    /// window blits, so a frame that looks wrong here looks wrong there.
    pub fn to_ascii(&self, columns: usize) -> String {
        const RAMP: [char; 10] = [' ', '.', ':', '-', '=', '+', '*', '#', '%', '@'];
        let columns = columns.clamp(16, 400);
        let cell_width = (self.width / columns).max(1);
        let cell_height = (cell_width * 2).max(1);
        let rows = (self.height / cell_height).max(1);
        let columns = (self.width / cell_width).max(1);

        let mut out = String::with_capacity((columns + 1) * rows);
        for row in 0..rows {
            for column in 0..columns {
                let mut lit = 0u32;
                let mut count = 0u32;
                for y in row * cell_height..((row + 1) * cell_height).min(self.height) {
                    for x in column * cell_width..((column + 1) * cell_width).min(self.width) {
                        let at = (y * self.width + x) * 4;
                        let pixel = &self.pixels[at..at + 3];
                        // Perceived luminance, integer arithmetic: no reason for
                        // the text view of a frame to involve a float.
                        let luma =
                            (299 * pixel[0] as u32 + 587 * pixel[1] as u32 + 113 * pixel[2] as u32)
                                / 1000;
                        if luma > 48 {
                            lit += 1;
                        }
                        count += 1;
                    }
                }

                let coverage = if count == 0 { 0 } else { (lit * 100) / count };
                let level = (coverage as usize * (RAMP.len() - 1)) / 100;
                out.push(RAMP[level.min(RAMP.len() - 1)]);
            }
            out.push('\n');
        }

        out
    }

    /// A frame as one number, for pinning a rendering that nobody wants to diff
    /// byte by byte. It is a checksum, not a hash: it detects change, and the
    /// recording in the test documents what the frame looked like when the
    /// checksum was taken.
    pub fn xorshift(&self) -> u64 {
        let mut state = 0x2545_f491_4f6c_dd1du64;
        for byte in &self.pixels {
            state ^= u64::from(*byte);
            state = state.wrapping_mul(0x100_0000_01b3);
            state ^= state >> 29;
        }
        state
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drawing_stays_inside_the_frame() {
        let mut frame = Framebuffer::new(8, 8);
        frame.clear(Rgba8::BLACK);
        // Every one of these is out of bounds or straddles an edge.
        frame.put(-1, 0, Rgba8::WHITE);
        frame.put(0, -1, Rgba8::WHITE);
        frame.put(8, 0, Rgba8::WHITE);
        frame.fill_rect(-4, -4, 6, 6, Rgba8::WHITE);
        frame.text(-5, 6, 2, "TEST", Rgba8::WHITE);
        frame.line(-3, -3, 20, 20, Rgba8::WHITE);
        assert_eq!(frame.pixels().len(), 8 * 8 * 4);
    }

    #[test]
    fn a_clear_frame_has_one_colour_and_a_written_one_does_not() {
        let mut frame = Framebuffer::new(16, 16);
        frame.clear(Rgba8::rgb(1, 2, 3));
        let empty = frame.xorshift();
        frame.fill_rect(4, 4, 8, 8, Rgba8::WHITE);
        assert_ne!(empty, frame.xorshift());

        let ppm = frame.to_ppm();
        assert!(ppm.starts_with(b"P6\n16 16\n255\n"));
        assert_eq!(ppm.len(), 13 + 16 * 16 * 3);
    }

    #[test]
    fn the_text_view_is_a_view_of_the_same_pixels() {
        let mut frame = Framebuffer::new(64, 32);
        frame.clear(Rgba8::rgb(14, 16, 18));
        let empty = frame.to_ascii(32);
        assert_eq!(
            empty.lines().count(),
            8,
            "32 columns of 2x4 cells is 8 rows"
        );
        assert!(
            empty.chars().filter(|c| *c != '\n').all(|c| c == ' '),
            "a blank frame is blank text"
        );

        frame.fill_rect(0, 0, 64, 16, Rgba8::WHITE);
        let half = frame.to_ascii(32);
        let rows: Vec<&str> = half.lines().collect();
        assert!(
            rows[0].chars().all(|c| c == '@'),
            "the white half is the top of the ramp"
        );
        assert!(rows[7].chars().all(|c| c == ' '), "the dark half is blank");
    }

    /// Linear light to sRGB is the inverse of the table `srgbi_to_linear` uses, to
    /// within the rounding of eight bits -- the colours on screen are the ones the
    /// settings file names, not a second palette.
    #[test]
    fn linear_colours_come_back_as_the_bytes_they_started_as() {
        use engine_sim_app::settings::srgbi_to_linear;

        for rgb in [
            0x00_00_00u32,
            0xFF_FF_FF,
            0x80_40_20,
            0x10_20_30,
            0xEA_33_2C,
        ] {
            let linear = srgbi_to_linear(rgb, 1.0);
            let back = Rgba8::linear(linear.r, linear.g, linear.b);
            let expected = [
                ((rgb >> 16) & 0xFF) as u8,
                ((rgb >> 8) & 0xFF) as u8,
                (rgb & 0xFF) as u8,
            ];
            for (got, want) in back.channels()[..3].iter().zip(expected) {
                assert!(
                    got.abs_diff(want) <= 1,
                    "{rgb:#08x} came back as {:?}, wanted {:?}",
                    back.channels(),
                    expected
                );
            }
        }
    }

    #[test]
    fn clipped_blits_match_individual_pixel_copies() {
        let mut src = Framebuffer::new(4, 3);
        for y in 0..3 {
            for x in 0..4 {
                src.put(x, y, Rgba8::rgb(x as u8 * 40, y as u8 * 50, 90));
            }
        }
        for (x, y) in [(-2, -1), (2, 1), (0, 0), (i32::MIN, i32::MAX)] {
            let mut fast = Framebuffer::new(5, 4);
            fast.clear(Rgba8::WHITE);
            let mut expected = fast.clone();
            for sy in 0..3 {
                for sx in 0..4 {
                    let dx = x as i64 + sx;
                    let dy = y as i64 + sy;
                    if (0..5).contains(&dx) && (0..4).contains(&dy) {
                        let i = (sy * 4 + sx) as usize * 4;
                        let p = &src.pixels()[i..i + 4];
                        expected.put(dx as i32, dy as i32, Rgba8::rgb(p[0], p[1], p[2]));
                    }
                }
            }
            fast.blit(&src, x, y);
            assert_eq!(fast.pixels(), expected.pixels());
        }
        let mut copy = Framebuffer::new(4, 3);
        assert!(copy.copy_from(&src));
        assert_eq!(copy.pixels(), src.pixels());
        let wrong = Framebuffer::new(2, 2);
        let before = copy.xorshift();
        assert!(!copy.copy_from(&wrong));
        assert_eq!(copy.xorshift(), before);
    }
}
