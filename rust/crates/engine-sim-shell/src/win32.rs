//! The window: `user32` and `gdi32`, declared by hand.
//!
//! This is the same trade `engine-sim-play` made for ALSA — a file of `extern
//! "system"` declarations instead of a crate and its dependency tree — with one
//! difference that matters: Windows always has these libraries, so there is
//! nothing to install and no `--features` to remember.
//!
//! What it does is deliberately small. A window class, a message pump, a DIB
//! section the framebuffer is copied into, and a `BitBlt` onto the window. All the
//! drawing is in [`crate::dashboard`], which knows nothing about Windows.
//!
//! ## Structure sizes
//!
//! Every `#[repr(C)]` below is a Win32 structure passed by pointer to code that
//! was not compiled with these definitions. A wrong field order is not a compile
//! error; it is a crash, or a window that draws garbage. Each one carries the
//! fields in the order the SDK header declares them.

use std::ffi::c_void;
use std::ptr;

use engine_sim_app::input::Key;

use crate::framebuffer::Framebuffer;

type Hwnd = isize;
type Hinstance = isize;
type Hdc = isize;
type Hbitmap = isize;
type Wparam = usize;
type Lparam = isize;
type Lresult = isize;

// `WS_OVERLAPPEDWINDOW` without `WS_THICKFRAME` (0x0004_0000) and
// `WS_MAXIMIZEBOX` (0x0001_0000): the client area *is* the framebuffer, and a
// resize would either stretch it or leave the rest of the window stale.
const WS_OVERLAPPEDWINDOW: u32 = 0x00CF_0000 & !0x0004_0000 & !0x0001_0000;
const WS_VISIBLE: u32 = 0x1000_0000;
const SW_SHOW: i32 = 5;
const CW_USEDEFAULT: i32 = -2147483648;

const WM_DESTROY: u32 = 0x0002;
const WM_QUIT: u32 = 0x0012;
const WM_CLOSE: u32 = 0x0010;
const WM_PAINT: u32 = 0x000F;

const CS_HREDRAW: u32 = 0x0002;
const CS_VREDRAW: u32 = 0x0001;

const PM_REMOVE: u32 = 0x0001;
const BI_RGB: u32 = 0;
const DIB_RGB_COLORS: u32 = 0;
const SRCCOPY: u32 = 0x00CC_0020;
const IDC_ARROW: usize = 32512;

const SM_CXSCREEN: i32 = 0;
const SM_CYSCREEN: i32 = 1;

/// `WNDCLASSW`.
#[repr(C)]
struct WndClassW {
    style: u32,
    lpfn_wnd_proc: Option<unsafe extern "system" fn(Hwnd, u32, Wparam, Lparam) -> Lresult>,
    cb_cls_extra: i32,
    cb_wnd_extra: i32,
    h_instance: Hinstance,
    h_icon: isize,
    h_cursor: isize,
    hbr_background: isize,
    lpsz_menu_name: *const u16,
    lpsz_class_name: *const u16,
}

#[repr(C)]
struct Point {
    x: i32,
    y: i32,
}

/// `MSG`.
#[repr(C)]
struct Msg {
    hwnd: Hwnd,
    message: u32,
    w_param: Wparam,
    l_param: Lparam,
    time: u32,
    pt: Point,
}

/// `RECT`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// `BITMAPINFOHEADER`.
#[repr(C)]
struct BitmapInfoHeader {
    size: u32,
    width: i32,
    height: i32,
    planes: u16,
    bit_count: u16,
    compression: u32,
    size_image: u32,
    x_pels_per_meter: i32,
    y_pels_per_meter: i32,
    clr_used: u32,
    clr_important: u32,
}

/// `BITMAPINFO`, plus the one palette entry the SDK declares inline. `BI_RGB` at
/// 32 bits-per-pixel uses none of it, but the structure Windows reads is this
/// size, so this is the structure passed.
#[repr(C)]
struct BitmapInfo {
    header: BitmapInfoHeader,
    colours: [u32; 1],
}

#[link(name = "user32")]
extern "system" {
    fn RegisterClassW(class: *const WndClassW) -> u16;
    fn CreateWindowExW(
        ex_style: u32,
        class_name: *const u16,
        window_name: *const u16,
        style: u32,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        parent: Hwnd,
        menu: isize,
        instance: Hinstance,
        param: *mut c_void,
    ) -> Hwnd;
    fn DefWindowProcW(hwnd: Hwnd, message: u32, w_param: Wparam, l_param: Lparam) -> Lresult;
    fn ShowWindow(hwnd: Hwnd, command: i32) -> i32;
    fn UpdateWindow(hwnd: Hwnd) -> i32;
    fn PeekMessageW(msg: *mut Msg, hwnd: Hwnd, min: u32, max: u32, remove: u32) -> i32;
    fn TranslateMessage(msg: *const Msg) -> i32;
    fn DispatchMessageW(msg: *const Msg) -> Lresult;
    fn PostQuitMessage(code: i32);
    fn DestroyWindow(hwnd: Hwnd) -> i32;
    fn ValidateRect(hwnd: Hwnd, rect: *const Rect) -> i32;
    fn GetDC(hwnd: Hwnd) -> Hdc;
    fn ReleaseDC(hwnd: Hwnd, dc: Hdc) -> i32;
    fn GetClientRect(hwnd: Hwnd, rect: *mut Rect) -> i32;
    fn GetSystemMetrics(index: i32) -> i32;
    fn GetAsyncKeyState(key: i32) -> i16;
    fn LoadCursorW(instance: Hinstance, name: usize) -> isize;
    fn GetActiveWindow() -> Hwnd;
    fn AdjustWindowRectEx(rect: *mut Rect, style: u32, menu: i32, ex_style: u32) -> i32;
    fn SetFocus(hwnd: Hwnd) -> Hwnd;
    fn SetProcessDPIAware() -> i32;
}

#[link(name = "gdi32")]
extern "system" {
    fn CreateDIBSection(
        dc: Hdc,
        info: *const BitmapInfo,
        usage: u32,
        bits: *mut *mut c_void,
        section: isize,
        offset: u32,
    ) -> Hbitmap;
    fn CreateCompatibleDC(dc: Hdc) -> Hdc;
    fn SelectObject(dc: Hdc, object: isize) -> isize;
    fn BitBlt(
        dst: Hdc,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        src: Hdc,
        src_x: i32,
        src_y: i32,
        rop: u32,
    ) -> i32;
    fn DeleteObject(object: isize) -> i32;
    fn DeleteDC(dc: Hdc) -> i32;
}

#[link(name = "kernel32")]
extern "system" {
    fn GetModuleHandleW(name: *const u16) -> Hinstance;
}

unsafe extern "system" fn wnd_proc(
    hwnd: Hwnd,
    message: u32,
    w_param: Wparam,
    l_param: Lparam,
) -> Lresult {
    match message {
        WM_CLOSE => {
            DestroyWindow(hwnd);
            0
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        // The loop blits every frame, so a paint message only has to be
        // validated: drawing here as well would be a second, racy copy.
        WM_PAINT => {
            ValidateRect(hwnd, ptr::null());
            0
        }
        _ => DefWindowProcW(hwnd, message, w_param, l_param),
    }
}

/// An open window and the memory bitmap its frames are copied into.
pub struct Window {
    hwnd: Hwnd,
    memory_dc: Hdc,
    bitmap: Hbitmap,
    /// What `SelectObject` displaced -- the DC's stock 1x1 bitmap. Kept so the
    /// selected object can be handed back before this one is deleted: Windows
    /// refuses to delete an object that is still selected into a DC.
    previous_bitmap: Hbitmap,
    bits: *mut u8,
    width: usize,
    height: usize,
    /// The keys the application reads, so the poll below is one array walk
    /// rather than a list repeated in two places.
    keys: &'static [Key],
}

// The window handle and the bitmap are process-wide resources, not thread-local
// state; `Send` is what lets the shell run the loop on whatever thread main is.
unsafe impl Send for Window {}

impl Window {
    /// Opens a window whose *client* area is `width` by `height` pixels, centred
    /// on the primary monitor.
    pub fn open(title: &str, width: usize, height: usize) -> Result<Self, String> {
        unsafe {
            // Without this, Windows treats the process as DPI-unaware on a display
            // set above 100 % and *stretches* the finished window: the frame is
            // 960x540 either way, but a stretched one is a blurry one, and the
            // letterforms in it are two pixels wide. Saying it is aware makes a
            // framebuffer pixel a screen pixel, which is the only thing a
            // software renderer can promise. `DPI_AWARENESS_CONTEXT` and its
            // per-monitor variants need `shcore`/`user32` 1703-era entry points
            // that `GetProcAddress` would have to find; `SetProcessDPIAware` is
            // user32 since Vista and is enough for one fixed-size window.
            SetProcessDPIAware();

            let instance = GetModuleHandleW(ptr::null());
            if instance == 0 {
                return Err("GetModuleHandleW failed".to_string());
            }

            let class = "EngineSimShell\0".encode_utf16().collect::<Vec<u16>>();
            let class = Box::leak(class.into_boxed_slice());

            let window_class = WndClassW {
                style: CS_HREDRAW | CS_VREDRAW,
                lpfn_wnd_proc: Some(wnd_proc),
                cb_cls_extra: 0,
                cb_wnd_extra: 0,
                h_instance: instance,
                h_icon: 0,
                h_cursor: LoadCursorW(0, IDC_ARROW),
                hbr_background: 0,
                lpsz_menu_name: ptr::null(),
                lpsz_class_name: class.as_ptr(),
            };

            if RegisterClassW(&window_class) == 0 {
                return Err("RegisterClassW failed (is a window already open?)".to_string());
            }

            let title = format!("{title}\0").encode_utf16().collect::<Vec<u16>>();

            // The client area is what the framebuffer covers, so the window is
            // asked for the client size plus its frame -- and the frame is not a
            // constant: it is a caption and a border, both of which scale with the
            // display's DPI. It used to be `+16` and `+39`, which is right at 96
            // DPI and about twenty pixels short at 150 %, where the bottom of the
            // dashboard would have been outside the window.
            let style = WS_OVERLAPPEDWINDOW | WS_VISIBLE;
            let mut client = Rect {
                left: 0,
                top: 0,
                right: width as i32,
                bottom: height as i32,
            };
            if AdjustWindowRectEx(&mut client, style, 0, 0) == 0 {
                return Err("AdjustWindowRectEx failed".to_string());
            }
            let frame_width = client.right - client.left;
            let frame_height = client.bottom - client.top;

            let screen_width = GetSystemMetrics(SM_CXSCREEN);
            let screen_height = GetSystemMetrics(SM_CYSCREEN);
            let x = ((screen_width - frame_width) / 2).max(0);
            let y = ((screen_height - frame_height) / 2).max(0);

            let hwnd = CreateWindowExW(
                0,
                class.as_ptr(),
                title.as_ptr(),
                style,
                x,
                y,
                frame_width,
                frame_height,
                0,
                0,
                instance,
                ptr::null_mut(),
            );
            if hwnd == 0 {
                return Err("CreateWindowExW failed".to_string());
            }

            ShowWindow(hwnd, SW_SHOW);
            UpdateWindow(hwnd);
            // Keys are read from the *system's* keyboard, so the window has to be
            // the one with the focus or the engine would drive from a keystroke
            // meant for another program.
            SetFocus(hwnd);

            // A top-down DIB: a negative height means the first row of the buffer
            // is the top row of the window, which is the order the framebuffer
            // already has.
            let info = BitmapInfo {
                header: BitmapInfoHeader {
                    size: std::mem::size_of::<BitmapInfoHeader>() as u32,
                    width: width as i32,
                    height: -(height as i32),
                    planes: 1,
                    bit_count: 32,
                    compression: BI_RGB,
                    size_image: 0,
                    x_pels_per_meter: 0,
                    y_pels_per_meter: 0,
                    clr_used: 0,
                    clr_important: 0,
                },
                colours: [0],
            };

            let screen_dc = GetDC(hwnd);
            let mut bits: *mut c_void = ptr::null_mut();
            let bitmap = CreateDIBSection(screen_dc, &info, DIB_RGB_COLORS, &mut bits, 0, 0);
            ReleaseDC(hwnd, screen_dc);
            if bitmap == 0 || bits.is_null() {
                return Err("CreateDIBSection failed".to_string());
            }

            let memory_dc = CreateCompatibleDC(0);
            if memory_dc == 0 {
                DeleteObject(bitmap);
                return Err("CreateCompatibleDC failed".to_string());
            }
            let previous_bitmap = SelectObject(memory_dc, bitmap);

            Ok(Self {
                hwnd,
                memory_dc,
                bitmap,
                previous_bitmap,
                bits: bits as *mut u8,
                width,
                height,
                keys: crate::keymap::all_keys(),
            })
        }
    }

    /// Handles the messages that have arrived. Returns false once the window has
    /// been destroyed, which is what ends the frame loop.
    pub fn pump(&mut self) -> bool {
        unsafe {
            let mut msg = Msg {
                hwnd: 0,
                message: 0,
                w_param: 0,
                l_param: 0,
                time: 0,
                pt: Point { x: 0, y: 0 },
            };

            while PeekMessageW(&mut msg, 0, 0, 0, PM_REMOVE) != 0 {
                if msg.message == WM_QUIT {
                    // `PostQuitMessage` from `WM_DESTROY`: the window is gone and
                    // the loop that called this is over.
                    return false;
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }

            true
        }
    }

    /// Copies a frame into the DIB and blits it onto the window.
    ///
    /// A frame of the wrong size is *skipped*, not asserted on: a panic in the
    /// frame loop is a window that vanishes, and a display with an unusual DPI
    /// setting is not a bug worth crashing over.
    pub fn present(&mut self, frame: &Framebuffer) {
        if (frame.width(), frame.height()) != (self.width, self.height) {
            return;
        }

        unsafe {
            // Windows wants BGRA, the framebuffer holds RGBA.
            let pixels = frame.pixels();
            let count = (self.width * self.height) as usize;
            for index in 0..count {
                let at = index * 4;
                *self.bits.add(at) = pixels[at + 2];
                *self.bits.add(at + 1) = pixels[at + 1];
                *self.bits.add(at + 2) = pixels[at];
                *self.bits.add(at + 3) = 255;
            }

            // The DIB is exactly the framebuffer, but the *client area* is
            // whatever Windows made of the window request: on a display whose DPI
            // was set after the window opened, it can be a few pixels smaller. GDI
            // clips, so asking for the intersection shows the part that fits
            // instead of nothing -- and `open` says so on the console.
            let (client_width, client_height) = self.client_size();
            let copy_width = self.width.min(client_width) as i32;
            let copy_height = self.height.min(client_height) as i32;
            if copy_width == 0 || copy_height == 0 {
                return;
            }

            let dc = GetDC(self.hwnd);
            BitBlt(
                dc,
                0,
                0,
                copy_width,
                copy_height,
                self.memory_dc,
                0,
                0,
                SRCCOPY,
            );
            ReleaseDC(self.hwnd, dc);
        }
    }

    /// The keys the application reads that are down right now.
    ///
    /// `GetAsyncKeyState` reports the state of the whole system's keyboard, so it
    /// is only asked while this window has the focus: otherwise typing in another
    /// program would rev the engine. Alt-tabbing away releases every key, which is
    /// the behaviour a user expects of a pedal.
    pub fn keys(&self) -> Vec<Key> {
        if unsafe { GetActiveWindow() } != self.hwnd {
            return Vec::new();
        }

        let mut down = Vec::new();
        for key in self.keys {
            // The high bit is "down now"; the low bit is "pressed since the last
            // call", which this loop does not use.
            if unsafe { GetAsyncKeyState(crate::keymap::virtual_key(*key)) } < 0 {
                down.push(*key);
            }
        }
        down
    }

    /// The client area, in pixels -- the window can be resized, and the shell
    /// reports the difference rather than pretending it cannot.
    pub fn client_size(&self) -> (usize, usize) {
        let mut rect = Rect::default();
        unsafe {
            GetClientRect(self.hwnd, &mut rect);
        }
        (
            (rect.right - rect.left).max(0) as usize,
            (rect.bottom - rect.top).max(0) as usize,
        )
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            // The bitmap is still selected into the memory DC, and `DeleteObject`
            // fails on a selected object -- which would leak it along with the DC.
            // Hand the DC its own bitmap back first, in the order GDI requires.
            SelectObject(self.memory_dc, self.previous_bitmap);
            DeleteObject(self.bitmap);
            DeleteDC(self.memory_dc);
            DestroyWindow(self.hwnd);
        }
    }
}

/// `CW_USEDEFAULT`, exported for the shell's own use when a window is placed by
/// Windows rather than centred here.
pub const PLACE_BY_WINDOWS: i32 = CW_USEDEFAULT;

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::{offset_of, size_of};

    #[cfg(target_pointer_width = "64")]
    #[test]
    fn win32_repr_c_layouts_match_windows_x64_abi() {
        assert_eq!(size_of::<Point>(), 8);
        assert_eq!(size_of::<Rect>(), 16);
        assert_eq!(offset_of!(Rect, left), 0);
        assert_eq!(offset_of!(Rect, top), 4);
        assert_eq!(offset_of!(Rect, right), 8);
        assert_eq!(offset_of!(Rect, bottom), 12);

        assert_eq!(size_of::<Msg>(), 48);
        assert_eq!(offset_of!(Msg, hwnd), 0);
        assert_eq!(offset_of!(Msg, message), 8);
        assert_eq!(offset_of!(Msg, w_param), 16);
        assert_eq!(offset_of!(Msg, l_param), 24);
        assert_eq!(offset_of!(Msg, time), 32);
        assert_eq!(offset_of!(Msg, pt), 36);

        assert_eq!(size_of::<WndClassW>(), 72);
        assert_eq!(offset_of!(WndClassW, style), 0);
        assert_eq!(offset_of!(WndClassW, lpfn_wnd_proc), 8);
        assert_eq!(offset_of!(WndClassW, cb_cls_extra), 16);
        assert_eq!(offset_of!(WndClassW, cb_wnd_extra), 20);
        assert_eq!(offset_of!(WndClassW, h_instance), 24);
        assert_eq!(offset_of!(WndClassW, lpsz_class_name), 64);

        assert_eq!(size_of::<BitmapInfoHeader>(), 40);
        assert_eq!(offset_of!(BitmapInfoHeader, size), 0);
        assert_eq!(offset_of!(BitmapInfoHeader, bit_count), 14);
        assert_eq!(offset_of!(BitmapInfoHeader, compression), 16);
        assert_eq!(offset_of!(BitmapInfoHeader, clr_important), 36);

        assert_eq!(size_of::<BitmapInfo>(), 44);
        assert_eq!(offset_of!(BitmapInfo, colours), 40);
    }

    #[test]
    fn win32_window_and_gdi_constants_match_sdk() {
        assert_eq!(WS_OVERLAPPEDWINDOW, 0x00CA_0000);
        assert_eq!(WS_VISIBLE, 0x1000_0000);
        assert_eq!(WM_DESTROY, 0x0002);
        assert_eq!(WM_PAINT, 0x000F);
        assert_eq!(WM_CLOSE, 0x0010);
        assert_eq!(WM_QUIT, 0x0012);
        assert_eq!(SRCCOPY, 0x00CC_0020);
        assert_eq!(IDC_ARROW, 32512);
        assert_eq!(PLACE_BY_WINDOWS, -2147483648);
    }
}
