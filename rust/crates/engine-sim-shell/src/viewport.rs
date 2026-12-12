//! One aspect-preserving transform shared by native drawing and mouse input.
//! The F1 console is a 1280x800 logical face; unused margins remain slate instead
//! of stretching circular gauges into ellipses on 16:9 windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Viewport {
    pub left: usize,
    pub top: usize,
    pub width: usize,
    pub height: usize,
}
impl Viewport {
    pub fn new(width: usize, height: usize) -> Self {
        assert!(width > 0 && height > 0);
        let (w, h) = if width as u128 * 800 <= height as u128 * 1280 {
            (width, ((width as u128 * 800 / 1280) as usize).max(1))
        } else {
            (((height as u128 * 1280 / 800) as usize).max(1), height)
        };
        Self {
            left: (width - w) / 2,
            top: (height - h) / 2,
            width: w,
            height: h,
        }
    }
    pub fn logical(self, x: i32, y: i32) -> (i32, i32) {
        let x = x as i128 - self.left as i128;
        let y = y as i128 - self.top as i128;
        if x < 0 || y < 0 || x >= self.width as i128 || y >= self.height as i128 {
            return (-1, -1);
        }
        (
            (x * 1280 / self.width as i128) as i32,
            (y * 800 / self.height as i128) as i32,
        )
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gauges_keep_their_aspect_and_letterbox_is_not_clickable() {
        for (w, h) in [
            (960, 540),
            (1280, 720),
            (1280, 800),
            (1600, 1000),
            (1024, 900),
            (1, 1),
        ] {
            let v = Viewport::new(w, h);
            assert!(v.left + v.width <= w && v.top + v.height <= h);
            assert!((v.width as f64 / v.height as f64 - 1.6).abs() < 0.01 || w == 1);
            let centre = v.logical((v.left + v.width / 2) as i32, (v.top + v.height / 2) as i32);
            assert!((centre.0 - 640).abs() < 3 || w == 1);
            assert!((centre.1 - 400).abs() < 3 || h == 1);
            if v.left > 0 {
                assert_eq!(v.logical(0, h as i32 / 2), (-1, -1));
            }
            if v.top > 0 {
                assert_eq!(v.logical(w as i32 / 2, 0), (-1, -1));
            }
        }
    }
    #[test]
    fn exact_native_size_is_an_identity_transform() {
        let v = Viewport::new(1280, 800);
        assert_eq!(v.logical(730, 50), (730, 50));
        assert_eq!(v.logical(-1, 100), (-1, -1));
        assert_eq!(v.logical(1280, 800), (-1, -1));
    }
}
