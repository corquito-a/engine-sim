//! Stacked F1 sections: preserve native text size instead of shrinking the
//! whole console. Tile geometry is shared by painting and pointer inversion.
use crate::{console_font, telemetry::Pointer, Dashboard, Framebuffer, Rgba8};
use engine_sim_app::input::Key;

#[derive(Clone, Copy, Default, Debug)]
pub(crate) struct Tile {
    pub sx: i32,
    pub sy: i32,
    pub w: i32,
    pub h: i32,
    pub x: i32,
    pub y: i32,
}
pub(crate) struct Layout {
    tiles: [Tile; 12],
    count: usize,
    pub scroll: i32,
    pub max_scroll: i32,
    width: i32,
    height: i32,
    pub primary_width: i32,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LayoutMode {
    Desktop,
    Compact,
    Bars,
}

pub(crate) fn layout_mode(width: usize, height: usize) -> LayoutMode {
    if width >= 1280 && height >= 800 {
        LayoutMode::Desktop
    } else if width >= 640 && height >= 480 {
        LayoutMode::Compact
    } else {
        LayoutMode::Bars
    }
}

pub(crate) fn compact(width: usize, height: usize) -> bool {
    layout_mode(width, height) == LayoutMode::Compact
}
impl Layout {
    pub fn new(width: usize, height: usize, collapsed: bool, scroll: i32) -> Self {
        let width = width.min(i32::MAX as usize) as i32;
        let height = height.min(i32::MAX as usize) as i32;
        let desktop_primary_w = crate::telemetry::primary_width(collapsed);
        let (cam_sx, cam_sw) = crate::telemetry::cam_card_bounds(collapsed);
        let mut result = Self {
            tiles: [Tile::default(); 12],
            count: 0,
            scroll: 0,
            max_scroll: 0,
            width,
            height,
            primary_width: (width - 32).clamp(458, desktop_primary_w),
        };
        let header_left = (width - 12 - 570) / 2;
        result.push(500, 0, 300, 110, 48);
        result.tiles[0].x = header_left;
        result.push(1010, 0, 250, 110, 48);
        result.tiles[1].x = header_left + 320;
        let mut y = 170;
        for (sx, sy, w, h) in [
            (12, 112, 458, 344),
            (480, 112, 458, 344),
            (12, 466, result.primary_width, 214),
            (cam_sx, 466, cam_sw, 214),
        ] {
            result.push(sx, sy, w, h, y);
            y += h + 12;
        }
        if !collapsed {
            result.push(948, 112, 320, 568, y);
            y += 580;
        }
        for sx in [16, 334, 649, 959] {
            result.push(sx, 688, 306, 112, y);
            y += 124;
        }
        result.max_scroll = (y - (height - 24)).max(0);
        result.scroll = scroll.clamp(0, result.max_scroll);
        result
    }
    fn push(&mut self, sx: i32, sy: i32, w: i32, h: i32, y: i32) {
        self.tiles[self.count] = Tile {
            sx,
            sy,
            w,
            h,
            x: (self.width - 12 - w) / 2,
            y,
        };
        self.count += 1;
    }
    pub fn modal(&self, settings: bool, debug: bool, recent_count: Option<usize>) -> Option<Tile> {
        let (sx, sy, w, h) = if debug {
            (490, 110, 480, 160)
        } else if settings {
            (390, 210, 500, 340)
        } else if let Some(count) = recent_count {
            (1010, 72, 250, (count.max(1).min(8) * 26) as i32)
        } else {
            return None;
        };
        Some(Tile {
            sx,
            sy,
            w,
            h,
            x: (self.width - w) / 2,
            y: (self.height - h) / 2,
        })
    }
    pub fn paint(
        &self,
        target: &mut Framebuffer,
        source: &Framebuffer,
        units: crate::telemetry::UnitSystem,
    ) {
        target.clear(Rgba8::rgb(58, 80, 94));
        for tile in &self.tiles[..self.count] {
            let mut tile = *tile;
            tile.y -= self.scroll;
            copy_tile(target, source, tile);
        }
        target.fill_rect(0, 0, self.width, 36, Rgba8::rgb(41, 58, 67));
        console_font::draw(target, 12, 10, 2, "ENGINE SIM / F1", Rgba8::WHITE);
        target.stroke_rect(self.width - 330, 3, 172, 29, Rgba8::WHITE);
        console_font::draw(target, self.width - 322, 10, 2, units.label(), Rgba8::WHITE);
        console_font::draw(target, self.width - 150, 10, 2, "TEL", Rgba8::WHITE);
        target.fill_rect(0, self.height - 24, self.width, 24, Rgba8::rgb(41, 58, 67));
        console_font::draw(
            target,
            8,
            self.height - 18,
            2,
            "S START / A IGN / W R THROTTLE / D DYNO / WHEEL SCROLL",
            Rgba8::WHITE,
        );
        target.fill_rect(
            self.width - 10,
            36,
            8,
            self.height - 60,
            Rgba8::rgb(185, 192, 178),
        );
        let track = self.height - 60;
        let thumb = (track * track / (track + self.max_scroll)).max(24);
        let top = 36 + self.scroll * (track - thumb) / self.max_scroll.max(1);
        target.fill_rect(self.width - 10, top, 8, thumb, Rgba8::WHITE);
    }
    fn source(&self, x: i32, y: i32) -> Option<(i32, i32)> {
        if y < 36 || y >= self.height - 24 || x >= self.width - 12 {
            return None;
        }
        for tile in &self.tiles[..self.count] {
            let py = tile.y - self.scroll;
            if (tile.x..tile.x + tile.w).contains(&x) && (py..py + tile.h).contains(&y) {
                return Some((tile.sx + x - tile.x, tile.sy + y - py));
            }
        }
        None
    }
}
pub(crate) fn copy_tile(target: &mut Framebuffer, source: &Framebuffer, tile: Tile) {
    let left = tile.x.max(0);
    let right = (tile.x + tile.w).min(target.width() as i32);
    let top = tile.y.max(0);
    let bottom = (tile.y + tile.h).min(target.height() as i32);
    if right <= left || bottom <= top {
        return;
    }
    for y in top..bottom {
        let sx = tile.sx + left - tile.x;
        let sy = tile.sy + y - tile.y;
        let source_at = (sy as usize * source.width() + sx as usize) * 4;
        let at = (y as usize * target.width() + left as usize) * 4;
        let bytes = (right - left) as usize * 4;
        target.pixels_mut()[at..at + bytes]
            .copy_from_slice(&source.pixels()[source_at..source_at + bytes]);
    }
}
impl Dashboard {
    /// Physical client pixels in; keys follow the existing control safety path.
    pub(crate) fn input_content(&mut self, mut p: Pointer) -> Vec<Key> {
        match layout_mode(self.width, self.height) {
            LayoutMode::Bars => {
                self.telemetry.cancel_pointer();
                self.page_drag = false;
                return vec![];
            }
            LayoutMode::Desktop => {
                let (x, y) =
                    crate::viewport::Viewport::new(self.width, self.height).logical(p.x, p.y);
                p.x = x;
                p.y = y;
                return self.telemetry.input(p);
            }
            LayoutMode::Compact => {}
        }
        let layout = Layout::new(
            self.width,
            self.height,
            self.telemetry.collapsed,
            self.page_scroll,
        );
        if let Some(tile) = layout.modal(
            self.telemetry.settings.is_some(),
            false,
            self.telemetry
                .recent_open
                .then_some(self.telemetry.recent.len()),
        ) {
            if (tile.x..tile.x + tile.w).contains(&p.x) && (tile.y..tile.y + tile.h).contains(&p.y)
            {
                p.x += tile.sx - tile.x;
                p.y += tile.sy - tile.y;
            } else {
                p.x = -1;
                p.y = -1;
            }
            return self.telemetry.input(p);
        }
        if p.pressed
            && (3..32).contains(&p.y)
            && (self.width as i32 - 330..self.width as i32 - 158).contains(&p.x)
        {
            self.telemetry.units.toggle();
            self.telemetry.cancel_pointer();
            return vec![];
        }
        if p.pressed && p.y < 36 && p.x >= self.width as i32 - 154 {
            self.telemetry.collapsed = !self.telemetry.collapsed;
            self.telemetry.cancel_pointer();
            return vec![];
        }
        if p.pressed && p.x >= self.width as i32 - 12 {
            self.page_drag = true;
        }
        if !p.down {
            self.page_drag = false;
        }
        if self.page_drag {
            self.page_scroll = ((p.y - 36).clamp(0, self.height as i32 - 60) * layout.max_scroll
                / (self.height as i32 - 60).max(1))
            .clamp(0, layout.max_scroll);
            self.telemetry.cancel_pointer();
            return vec![];
        }
        let source = layout.source(p.x, p.y);
        // Telemetry keeps its own scrollbar. The surrounding page always has
        // a wheel/drag path, including when that panel is taller than the window.
        let over_telemetry =
            source.is_some_and(|(x, y)| (948..1268).contains(&x) && (112..680).contains(&y));
        if p.wheel != 0 && !over_telemetry {
            self.page_scroll = (layout.scroll.saturating_sub(p.wheel.saturating_mul(72)))
                .clamp(0, layout.max_scroll);
            self.telemetry.cancel_pointer();
            return vec![];
        }
        let (mut x, y) = source.unwrap_or((-1, -1));
        if (473..493).contains(&y) && (12..12 + layout.primary_width).contains(&x) {
            let desktop_w = crate::telemetry::primary_width(self.telemetry.collapsed);
            if x >= crate::telemetry::settings_button_x(layout.primary_width) {
                x = crate::telemetry::settings_button_x(desktop_w) + 2;
            } else {
                for index in 0..4 {
                    let (bx, bw) = crate::telemetry::dyno_button_rect(layout.primary_width, index);
                    if (bx..bx + bw).contains(&x) {
                        x = crate::telemetry::dyno_button_rect(desktop_w, index).0 + 2;
                        break;
                    }
                }
            }
        }
        p.x = x;
        p.y = y;
        self.telemetry.input(p)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unit_button_hitboxes_work_at_compact_and_scaled_desktop_sizes() {
        use crate::telemetry::UnitSystem;
        let mut d = Dashboard::new(640, 480, crate::dashboard::Colours::default_palette());
        d.input(Pointer {
            x: 320,
            y: 15,
            pressed: true,
            ..Default::default()
        });
        assert_eq!(d.telemetry.units, UnitSystem::Imperial);
        d.resize(1920, 1080);
        assert_eq!(d.telemetry.units, UnitSystem::Imperial);
        let v = crate::viewport::Viewport::new(1920, 1080);
        d.input(Pointer {
            x: (v.left + 830 * v.width / 1280) as i32,
            y: (v.top + 60 * v.height / 800) as i32,
            pressed: true,
            ..Default::default()
        });
        assert_eq!(d.telemetry.units, UnitSystem::Metric);
        d.telemetry.settings = Some(crate::telemetry::Channel::Flow);
        d.input(Pointer {
            x: (v.left + 830 * v.width / 1280) as i32,
            y: (v.top + 60 * v.height / 800) as i32,
            pressed: true,
            ..Default::default()
        });
        assert_eq!(d.telemetry.units, UnitSystem::Metric);
    }
    #[test]
    fn resize_sweep_preserves_card_bounds_and_hit_testing() {
        for width in (640..1280).step_by(13) {
            for height in [480, 600, 768, 1080] {
                for collapsed in [false, true] {
                    let initial = Layout::new(width, height, collapsed, i32::MAX);
                    assert!(initial.scroll <= initial.max_scroll);
                    for tile in &initial.tiles[..initial.count] {
                        assert!(tile.x >= 0 && tile.x + tile.w <= width as i32 - 12);
                        assert!(tile.sx >= 0 && tile.sx + tile.w <= 1280);
                        assert!(tile.sy >= 0 && tile.sy + tile.h <= 800);
                        let layout = Layout::new(width, height, collapsed, tile.y - 48);
                        let y = tile.y - layout.scroll + 1;
                        if (36..height as i32 - 24).contains(&y) {
                            assert_eq!(
                                layout.source(tile.x + 1, y),
                                Some((tile.sx + 1, tile.sy + 1))
                            );
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn native_size_tiles_keep_every_pixel_and_pointer_in_sync_at_640() {
        let layout = Layout::new(640, 480, false, 600);
        assert!(layout.max_scroll > 1000);
        for tile in &layout.tiles[..layout.count] {
            assert!(tile.w <= 608 && tile.x >= 0);
            let scrolled = Layout::new(640, 480, false, tile.y - 48);
            let y = tile.y - scrolled.scroll + 8;
            if (36..456).contains(&y) {
                assert_eq!(
                    scrolled.source(tile.x + 8, y),
                    Some((tile.sx + 8, tile.sy + 8))
                );
            }
        }
    }
    #[test]
    fn modal_is_readable_and_fits_the_minimum_window() {
        let layout = Layout::new(640, 480, false, 0);
        let tile = layout.modal(true, false, None).unwrap();
        assert_eq!((tile.w, tile.h), (500, 340));
        assert!(tile.x >= 0 && tile.y >= 36 && tile.y + tile.h <= 456);
    }

    #[test]
    fn bars_fallback_ignores_pointer_and_cancels_drag_instead_of_clicking_invisible_ui() {
        use crate::telemetry::UnitSystem;
        assert_eq!(layout_mode(1280, 800), LayoutMode::Desktop);
        assert_eq!(layout_mode(960, 540), LayoutMode::Compact);
        assert_eq!(layout_mode(640, 480), LayoutMode::Compact);
        for (w, h) in [(640, 360), (500, 600), (1000, 400)] {
            assert_eq!(layout_mode(w, h), LayoutMode::Bars);
            let mut d = Dashboard::new(w, h, crate::dashboard::Colours::default_palette());
            d.page_drag = true;
            let v = crate::viewport::Viewport::new(w, h);
            for (lx, ly) in [(830, 60), (538, 60), (640, 60), (1050, 60)] {
                let x = (v.left + lx * v.width / 1280) as i32;
                let y = (v.top + ly * v.height / 800) as i32;
                let keys = d.input(Pointer {
                    x,
                    y,
                    pressed: true,
                    down: true,
                    wheel: 2,
                });
                assert!(keys.is_empty(), "{w}x{h} emitted keys on bars click");
            }
            assert!(!d.page_drag);
            assert_eq!(d.telemetry.units, UnitSystem::Metric);
            assert!(d.telemetry.settings.is_none());
            assert!(!d.telemetry.recent_open);
        }
    }
}
