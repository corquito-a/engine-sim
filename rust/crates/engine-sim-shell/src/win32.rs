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

// Full resize/maximize support; backing storage follows the client area at
// application frame boundaries, rather than stretching the old framebuffer.
const WS_OVERLAPPEDWINDOW: u32 = 0x00CF_0000;
const WS_VISIBLE: u32 = 0x1000_0000;
const SW_SHOW: i32 = 5;
const CW_USEDEFAULT: i32 = -2147483648;

const WM_DESTROY: u32 = 0x0002;
const WM_QUIT: u32 = 0x0012;
const WM_CLOSE: u32 = 0x0010;
const WM_PAINT: u32 = 0x000F;
const WM_GETMINMAXINFO: u32 = 0x0024;
const WM_KILLFOCUS: u32 = 0x0008;
const WM_NCLBUTTONDOWN: u32 = 0x00A1;
const WM_TIMER: u32 = 0x0113;
const WM_MOUSEMOVE: u32 = 0x0200;
const WM_LBUTTONDOWN: u32 = 0x0201;
const WM_LBUTTONUP: u32 = 0x0202;
const WM_MOUSEWHEEL: u32 = 0x020A;
const WM_CAPTURECHANGED: u32 = 0x0215;
const WM_ENTERSIZEMOVE: u32 = 0x0231;
const WM_EXITSIZEMOVE: u32 = 0x0232;

const MK_LBUTTON: Wparam = 0x0001;
const VK_LBUTTON: i32 = 0x01;
const VK_RBUTTON: i32 = 0x02;
const MODAL_TIMER_ID: usize = 1;

const CS_HREDRAW: u32 = 0x0002;
const CS_VREDRAW: u32 = 0x0001;

const PM_REMOVE: u32 = 0x0001;
const BI_RGB: u32 = 0;
const DIB_RGB_COLORS: u32 = 0;
const SRCCOPY: u32 = 0x00CC_0020;
const IDC_ARROW: usize = 32512;

const SM_CXSCREEN: i32 = 0;
const SM_CYSCREEN: i32 = 1;
const SM_SWAPBUTTON: i32 = 23;

#[derive(Clone, Copy)]
struct ModalHook {
    data: *mut (),
    call: unsafe fn(*mut ()),
}

struct ModalHookGuard(Option<ModalHook>);

impl Drop for ModalHookGuard {
    fn drop(&mut self) {
        let prev = self.0.take();
        MODAL_HOOK.with(|hook| hook.set(prev));
    }
}

type HookSlot = std::cell::Cell<Option<ModalHook>>;

// A paint may be dispatched inside Windows' modal sizing loop, not only pump().
thread_local! { static PAINT_EPOCH: std::cell::Cell<u64> = const {std::cell::Cell::new(0)}; }
thread_local! { static MODAL_HOOK: HookSlot = std::cell::Cell::new(None); }

fn invoke_modal_tick() {
    if let Some(hook) = MODAL_HOOK.with(|h| h.get()) {
        MODAL_HOOK.with(|h| h.set(None));
        unsafe {
            (hook.call)(hook.data);
        }
        MODAL_HOOK.with(|h| h.set(Some(hook)));
    }
}

/// Win32 MINMAXINFO, five POINT fields in SDK order.
#[repr(C)]
struct MinMaxInfo {
    reserved: Point,
    max_size: Point,
    max_position: Point,
    min_track_size: Point,
    max_track_size: Point,
}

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
    private: u32,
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

#[cfg(not(test))]
#[link(name = "user32")]
extern "system" {
    fn RegisterClassW(class: *const WndClassW) -> u16;
    fn UnregisterClassW(name: *const u16, instance: Hinstance) -> i32;
    fn IsWindow(hwnd: Hwnd) -> i32;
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
    fn DestroyWindow(hwnd: Hwnd) -> i32;
    fn ValidateRect(hwnd: Hwnd, rect: *const Rect) -> i32;
    fn GetDC(hwnd: Hwnd) -> Hdc;
    fn ReleaseDC(hwnd: Hwnd, dc: Hdc) -> i32;
    fn GetClientRect(hwnd: Hwnd, rect: *mut Rect) -> i32;
    fn ScreenToClient(hwnd: Hwnd, point: *mut Point) -> i32;
    fn GetSystemMetrics(index: i32) -> i32;
    fn GetAsyncKeyState(key: i32) -> i16;
    fn LoadCursorW(instance: Hinstance, name: usize) -> isize;
    fn GetActiveWindow() -> Hwnd;
    fn AdjustWindowRectEx(rect: *mut Rect, style: u32, menu: i32, ex_style: u32) -> i32;
    fn SetFocus(hwnd: Hwnd) -> Hwnd;
    fn SetCapture(hwnd: Hwnd) -> Hwnd;
    fn ReleaseCapture() -> i32;
    fn SetTimer(hwnd: Hwnd, id: usize, elapse_ms: u32, timer_func: isize) -> usize;
    fn KillTimer(hwnd: Hwnd, id: usize) -> i32;
    fn SetProcessDPIAware() -> i32;
    fn MessageBoxW(hwnd: Hwnd, text: *const u16, caption: *const u16, kind: u32) -> i32;
}

#[cfg(not(test))]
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
    fn GdiFlush() -> i32;
}

#[cfg(not(test))]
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
        WM_GETMINMAXINFO if l_param != 0 => {
            let mut rect = Rect {
                left: 0,
                top: 0,
                right: 640,
                bottom: 480,
            };
            if AdjustWindowRectEx(&mut rect, WS_OVERLAPPEDWINDOW, 0, 0) != 0 {
                let info = &mut *(l_param as *mut MinMaxInfo);
                info.min_track_size.x = rect.right - rect.left;
                info.min_track_size.y = rect.bottom - rect.top;
            }
            0
        }
        WM_CLOSE => {
            DestroyWindow(hwnd);
            0
        }
        // pump observes destruction with IsWindow. Do not leave a thread-wide
        // WM_QUIT behind when a failed open or Drop destroys this window.
        WM_DESTROY => {
            KillTimer(hwnd, MODAL_TIMER_ID);
            0
        }
        WM_ENTERSIZEMOVE => {
            SetTimer(hwnd, MODAL_TIMER_ID, 16, 0);
            0
        }
        WM_EXITSIZEMOVE => {
            KillTimer(hwnd, MODAL_TIMER_ID);
            0
        }
        WM_TIMER if w_param == MODAL_TIMER_ID => {
            invoke_modal_tick();
            0
        }
        // Validate here; the next present restores the retained image in full.
        // Track even reentrant paints from Windows' modal sizing loop.
        WM_PAINT => {
            PAINT_EPOCH.with(|epoch| epoch.set(epoch.get().wrapping_add(1)));
            ValidateRect(hwnd, ptr::null());
            0
        }
        _ => DefWindowProcW(hwnd, message, w_param, l_param),
    }
}

/// An open window and the memory bitmap its frames are copied into.
pub struct Window {
    hwnd: Hwnd,
    instance: Hinstance,
    class_name: Vec<u16>,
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
    pointer: crate::telemetry::Pointer,
    input_blocked: bool,
    wheel_remainder: i32,
    repaint: bool,
    paint_epoch: u64,
    damage: Vec<(usize, usize, usize, usize)>,
}

// No unsafe Send/Sync implementation: HWND/message-pump ownership is tied to
// the creating thread, as is destruction. The raw DIB pointer keeps this !Send.

impl Window {
    /// Opens a window whose *client* area is `width` by `height` pixels, centred
    /// on the primary monitor.
    pub fn open(title: &str, width: usize, height: usize) -> Result<Self, String> {
        if width == 0
            || height == 0
            || width > i32::MAX as usize
            || height > i32::MAX as usize
            || width
                .checked_mul(height)
                .and_then(|n| n.checked_mul(4))
                .is_none_or(|n| n > isize::MAX as usize)
        {
            return Err("window dimensions are not representable".to_string());
        }
        if title.contains('\0') {
            return Err("window title contains NUL".to_string());
        }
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

            // From registration onward, every acquired resource has one owner,
            // including on early returns from any later setup step.
            let mut window = Self {
                hwnd: 0,
                instance,
                class_name: class,
                memory_dc: 0,
                bitmap: 0,
                previous_bitmap: 0,
                bits: ptr::null_mut(),
                width,
                height,
                keys: crate::keymap::all_keys(),
                pointer: crate::telemetry::Pointer::default(),
                input_blocked: false,
                wheel_remainder: 0,
                repaint: true,
                paint_epoch: 0,
                damage: Vec::new(),
            };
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
            let frame_width = client
                .right
                .checked_sub(client.left)
                .filter(|&n| n > 0)
                .ok_or_else(|| "invalid adjusted window width".to_string())?;
            let frame_height = client
                .bottom
                .checked_sub(client.top)
                .filter(|&n| n > 0)
                .ok_or_else(|| "invalid adjusted window height".to_string())?;

            let screen_width = GetSystemMetrics(SM_CXSCREEN);
            let screen_height = GetSystemMetrics(SM_CYSCREEN);
            let x = ((i64::from(screen_width) - i64::from(frame_width)) / 2).max(0) as i32;
            let y = ((i64::from(screen_height) - i64::from(frame_height)) / 2).max(0) as i32;

            let hwnd = CreateWindowExW(
                0,
                window.class_name.as_ptr(),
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

            window.hwnd = hwnd;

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
            if screen_dc == 0 {
                return Err("GetDC failed".to_string());
            }
            let mut bits: *mut c_void = ptr::null_mut();
            let bitmap = CreateDIBSection(screen_dc, &info, DIB_RGB_COLORS, &mut bits, 0, 0);
            ReleaseDC(hwnd, screen_dc);
            window.bitmap = bitmap;
            if bitmap == 0 || bits.is_null() {
                return Err("CreateDIBSection failed".to_string());
            }

            let memory_dc = CreateCompatibleDC(0);
            window.memory_dc = memory_dc;
            if memory_dc == 0 {
                return Err("CreateCompatibleDC failed".to_string());
            }
            let previous_bitmap = SelectObject(memory_dc, bitmap);
            if previous_bitmap == 0 || previous_bitmap == -1 {
                return Err("SelectObject failed".to_string());
            }
            window.previous_bitmap = previous_bitmap;
            window.bits = bits.cast();
            Ok(window)
        }
    }

    /// Replace backing storage transactionally: allocation/selection failure
    /// leaves the old DIB, dimensions and mouse coordinate transform intact.
    pub fn resize(&mut self, width: usize, height: usize) -> Result<(), String> {
        if (width, height) == (self.width, self.height) {
            return Ok(());
        }
        if width < 64
            || height < 64
            || width > i32::MAX as usize
            || height > i32::MAX as usize
            || width
                .checked_mul(height)
                .and_then(|n| n.checked_mul(4))
                .is_none_or(|n| n > isize::MAX as usize)
        {
            return Err("resize dimensions are not representable".into());
        }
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
        unsafe {
            let mut bits: *mut c_void = ptr::null_mut();
            let bitmap = CreateDIBSection(self.memory_dc, &info, DIB_RGB_COLORS, &mut bits, 0, 0);
            if bitmap == 0 || bits.is_null() {
                if bitmap != 0 {
                    DeleteObject(bitmap);
                }
                return Err("CreateDIBSection failed during resize".into());
            }
            // Complete any GDI access to the old storage before releasing it.
            GdiFlush();
            let previous = SelectObject(self.memory_dc, bitmap);
            if previous == 0 || previous == -1 {
                DeleteObject(bitmap);
                return Err("SelectObject failed during resize".into());
            }
            let old = self.bitmap;
            self.bitmap = bitmap;
            self.bits = bits.cast();
            self.repaint = true;
            self.width = width;
            self.height = height;
            DeleteObject(old);
        }
        // A resize must not turn a stale pixel-space click into a new action.
        self.pointer = crate::telemetry::Pointer::default();
        self.wheel_remainder = 0;
        Ok(())
    }

    /// Handles the messages that have arrived. Returns false once the window has
    /// been destroyed, which is what ends the frame loop.
    pub fn pump(&mut self) -> bool {
        unsafe {
            if self.hwnd == 0 || IsWindow(self.hwnd) == 0 {
                self.hwnd = 0;
                return false;
            }
            let mut msg = Msg {
                hwnd: 0,
                message: 0,
                w_param: 0,
                l_param: 0,
                time: 0,
                pt: Point { x: 0, y: 0 },
                private: 0,
            };

            while PeekMessageW(&mut msg, 0, 0, 0, PM_REMOVE) != 0 {
                if msg.message == WM_QUIT {
                    // Respect an external thread quit, but retain the live HWND
                    // so Drop can still destroy it.
                    return false;
                }
                if msg.hwnd == self.hwnd {
                    self.pointer_message(msg.message, msg.w_param, msg.l_param);
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
                if IsWindow(self.hwnd) == 0 {
                    self.hwnd = 0;
                    return false;
                }
            }

            true
        }
    }

    /// Message pump allowing a shared `RefCell<Window>` to drive resize/present
    /// ticks inside Windows' modal move/resize loop (`WM_TIMER`) without holding
    /// an active `&mut Window` borrow across `DispatchMessageW`.
    pub fn pump_shared(cell: &std::cell::RefCell<Self>, tick: &mut dyn FnMut()) -> bool {
        let mut tick = tick;
        unsafe fn invoke(data: *mut ()) {
            let slot = &mut *data.cast::<&mut dyn FnMut()>();
            (*slot)();
        }
        let hook = ModalHook {
            data: (&mut tick as *mut &mut dyn FnMut()).cast(),
            call: invoke,
        };
        let previous = MODAL_HOOK.with(|slot| slot.replace(Some(hook)));
        let _guard = ModalHookGuard(previous);

        unsafe {
            let mut msg = Msg {
                hwnd: 0,
                message: 0,
                w_param: 0,
                l_param: 0,
                time: 0,
                pt: Point { x: 0, y: 0 },
                private: 0,
            };

            loop {
                {
                    let mut win = cell.borrow_mut();
                    if win.hwnd == 0 || IsWindow(win.hwnd) == 0 {
                        win.hwnd = 0;
                        return false;
                    }
                    if PeekMessageW(&mut msg, 0, 0, 0, PM_REMOVE) == 0 {
                        return true;
                    }
                    if msg.message == WM_QUIT {
                        return false;
                    }
                    if msg.hwnd == win.hwnd {
                        win.pointer_message(msg.message, msg.w_param, msg.l_param);
                    }
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
                {
                    let mut win = cell.borrow_mut();
                    if win.hwnd == 0 || IsWindow(win.hwnd) == 0 {
                        win.hwnd = 0;
                        return false;
                    }
                }
            }
        }
    }

    // Wheel LPARAM uses SCREEN coordinates, unlike mouse-move/button messages.
    // Preserve high-resolution wheel fractions across frames; dividing each
    // message by WHEEL_DELTA would silently discard touchpad/smooth-wheel input.
    // Button `down` tracks client messages (`WM_LBUTTONDOWN`..`WM_LBUTTONUP`,
    // `MK_LBUTTON`, capture/focus loss, non-client clicks) rather than raw
    // `GetAsyncKeyState(1)`, so swapped mouse buttons and title-bar drags stay accurate.
    fn pointer_message(&mut self, message: u32, w_param: Wparam, l_param: Lparam) {
        let mut position = Point {
            x: (l_param as u16 as i16) as i32,
            y: ((l_param >> 16) as u16 as i16) as i32,
        };
        match message {
            WM_LBUTTONDOWN => {
                self.pointer.x = position.x;
                self.pointer.y = position.y;
                self.pointer.pressed = true;
                self.pointer.down = true;
                unsafe {
                    SetCapture(self.hwnd);
                }
            }
            WM_LBUTTONUP => {
                self.pointer.x = position.x;
                self.pointer.y = position.y;
                self.pointer.down = false;
                unsafe {
                    ReleaseCapture();
                }
            }
            WM_MOUSEMOVE => {
                self.pointer.x = position.x;
                self.pointer.y = position.y;
                if (w_param & MK_LBUTTON) == 0 {
                    self.pointer.down = false;
                }
            }
            WM_CAPTURECHANGED => self.pointer.down = false,
            WM_NCLBUTTONDOWN => {
                self.pointer.down = false;
                self.pointer.pressed = false;
            }
            WM_MOUSEWHEEL => {
                if unsafe { ScreenToClient(self.hwnd, &mut position) } == 0 {
                    return;
                }
                self.pointer.x = position.x;
                self.pointer.y = position.y;
                self.wheel_remainder += ((w_param >> 16) as u16 as i16) as i32;
                self.pointer.wheel = self
                    .pointer
                    .wheel
                    .saturating_add(self.wheel_remainder / 120);
                self.wheel_remainder %= 120;
            }
            WM_KILLFOCUS => {
                self.pointer = crate::telemetry::Pointer::default();
                self.wheel_remainder = 0;
            }
            _ => {}
        }
    }

    /// Copies a frame into the DIB and blits it onto the window.
    ///
    /// A frame of the wrong size is *skipped*, not asserted on: a panic in the
    /// frame loop is a window that vanishes, and a display with an unusual DPI
    /// setting is not a bug worth crashing over.
    pub fn present(&mut self, frame: &Framebuffer) {
        if self.hwnd == 0 || (frame.width(), frame.height()) != (self.width, self.height) {
            return;
        }

        unsafe {
            // Skip pixel conversion and GDI work when minimized or zero-sized.
            let (client_width, client_height) = self.client_size();
            let copy_width = self.width.min(client_width) as i32;
            let copy_height = self.height.min(client_height) as i32;
            if copy_width == 0 || copy_height == 0 {
                self.repaint = true;
                return;
            }

            // Windows wants BGRA, the framebuffer holds RGBA.
            // open() validated dimensions and allocated an exact-sized DIB.
            // The frame owns a distinct Vec, so source and destination cannot alias.
            let dib = std::slice::from_raw_parts_mut(self.bits, self.width * self.height * 4);
            let epoch = PAINT_EPOCH.with(|epoch| epoch.get());
            let full = self.repaint || epoch != self.paint_epoch;
            let converted = if full {
                self.damage.clear();
                self.damage.push((0, 0, self.width, self.height));
                frame.copy_bgra_to(dib)
            } else {
                frame.update_bgra_to(dib, &mut self.damage)
            };
            debug_assert!(converted);

            if self.damage.is_empty() {
                return;
            }
            let dc = GetDC(self.hwnd);
            if dc == 0 {
                // DIB now contains new pixels but the screen does not. Retry all.
                self.repaint = true;
                return;
            }
            let mut succeeded = true;
            for &(x, y, w, h) in &self.damage {
                let w = w.min((copy_width as usize).saturating_sub(x));
                let h = h.min((copy_height as usize).saturating_sub(y));
                if w == 0 || h == 0 {
                    continue;
                }
                succeeded &= BitBlt(
                    dc,
                    x as i32,
                    y as i32,
                    w as i32,
                    h as i32,
                    self.memory_dc,
                    x as i32,
                    y as i32,
                    SRCCOPY,
                ) != 0;
            }
            self.repaint = !succeeded;
            self.paint_epoch = epoch;
            // GDI may batch the blit and retain access to the DIB. Complete
            // this thread's batch before a later frame overwrites its pixels.
            // A zero result reports a batch error, not an unexecuted batch.
            self.repaint |= GdiFlush() == 0;
            ReleaseDC(self.hwnd, dc);
        }
    }

    /// The keys the application reads that are down right now.
    ///
    /// `GetAsyncKeyState` reports the state of the whole system's keyboard, so it
    /// is only asked while this window has the focus: otherwise typing in another
    /// program would rev the engine. Alt-tabbing away releases every key, which is
    /// the behaviour a user expects of a pedal.
    pub fn keys(&mut self) -> Vec<Key> {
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
        if self.input_blocked {
            let primary_vk = if unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0 {
                VK_RBUTTON
            } else {
                VK_LBUTTON
            };
            let primary_down = unsafe { GetAsyncKeyState(primary_vk) } < 0;
            if down.is_empty() && !self.pointer.down && !primary_down {
                self.input_blocked = false;
            }
            return Vec::new();
        }
        down
    }

    /// Returns pending pointer edges in F1 logical coordinates. Losing focus
    /// releases held starter state, just as keyboard focus loss releases S.
    pub fn pointer(&mut self) -> crate::telemetry::Pointer {
        let mut p = self.pointer_pixels();
        let (x, y) = crate::viewport::Viewport::new(self.width, self.height).logical(p.x, p.y);
        p.x = x;
        p.y = y;
        p
    }

    /// Raw client pixels for the responsive layout's shared hit-test geometry.
    pub fn pointer_pixels(&mut self) -> crate::telemetry::Pointer {
        if self.input_blocked || unsafe { GetActiveWindow() } != self.hwnd {
            self.pointer.pressed = false;
            self.pointer.wheel = 0;
            if unsafe { GetActiveWindow() } != self.hwnd {
                self.pointer.down = false;
            }
            self.wheel_remainder = 0;
            return crate::telemetry::Pointer::default();
        }
        let p = self.pointer;
        self.pointer.pressed = false;
        self.pointer.wheel = 0;
        p
    }

    pub fn block_input_until_release(&mut self) {
        if self.pointer.down {
            unsafe {
                ReleaseCapture();
            }
        }
        self.input_blocked = true;
        self.pointer = crate::telemetry::Pointer::default();
        self.wheel_remainder = 0;
    }
    pub fn show_load_error(&mut self, message: &str) {
        let text: Vec<_> = format!("The current engine has not been replaced.\n\n{message}\0")
            .encode_utf16()
            .collect();
        let title: Vec<_> = "Engine load failed\0".encode_utf16().collect();
        if self.pointer.down {
            unsafe {
                ReleaseCapture();
            }
        }
        self.input_blocked = true;
        self.pointer = crate::telemetry::Pointer::default();
        self.wheel_remainder = 0;
        unsafe {
            MessageBoxW(self.hwnd, text.as_ptr(), title.as_ptr(), 0x10);
        }
    }

    pub fn choose_engine(&mut self) -> Result<Option<String>, String> {
        // A modal picker can eat button-up/key-up messages. Never carry an
        // old click into the resumed simulator frame.
        if self.pointer.down {
            unsafe {
                ReleaseCapture();
            }
        }
        self.pointer = crate::telemetry::Pointer::default();
        self.wheel_remainder = 0;
        self.input_blocked = true;
        let result = crate::file_dialog::choose_engine(self.hwnd);
        self.pointer = crate::telemetry::Pointer::default();
        self.wheel_remainder = 0;
        result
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

impl crate::FrameSurface for Window {
    fn client_size(&self) -> (usize, usize) {
        Window::client_size(self)
    }

    fn resize(&mut self, width: usize, height: usize) -> Result<(), String> {
        Window::resize(self, width, height)
    }

    fn present(&mut self, frame: &Framebuffer) {
        Window::present(self, frame)
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            // The bitmap is still selected into the memory DC, and `DeleteObject`
            // fails on a selected object -- which would leak it along with the DC.
            // Hand the DC its own bitmap back first, in the order GDI requires.
            if self.bitmap != 0 {
                GdiFlush();
            }
            if self.memory_dc != 0 {
                if self.previous_bitmap != 0 {
                    SelectObject(self.memory_dc, self.previous_bitmap);
                }
                // Destroy the DC before the bitmap even if restoring selection
                // failed, so it cannot still own the bitmap we are deleting.
                DeleteDC(self.memory_dc);
            }
            if self.bitmap != 0 {
                DeleteObject(self.bitmap);
            }
            if self.hwnd != 0 {
                DestroyWindow(self.hwnd);
            }
            UnregisterClassW(self.class_name.as_ptr(), self.instance);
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
        assert_eq!(offset_of!(Msg, private), 44);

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

    #[cfg(target_pointer_width = "32")]
    #[test]
    fn msg_layout_includes_reserved_dword_on_32_bit_targets() {
        assert_eq!(size_of::<Msg>(), 32);
        assert_eq!(offset_of!(Msg, private), 28);
    }

    #[test]
    fn win32_msg_layout_formula_matches_32_and_64_bit_abis() {
        for ptr_bytes in [4usize, 8usize] {
            let align = ptr_bytes;
            let mut offset = 0usize;
            offset += ptr_bytes; // hwnd
            offset = (offset + 3) & !3;
            offset += 4; // message (u32)
            offset = (offset + align - 1) & !(align - 1);
            offset += ptr_bytes; // w_param
            offset += ptr_bytes; // l_param
            offset += 4; // time (u32)
            offset += 8; // pt (Point: 2x i32)
            let private_offset = offset;
            offset += 4; // private (u32)
            let total = (offset + align - 1) & !(align - 1);
            if ptr_bytes == 4 {
                assert_eq!((private_offset, total), (28, 32));
            } else {
                assert_eq!((private_offset, total), (44, 48));
            }
        }
    }

    #[test]
    fn win32_window_and_gdi_constants_match_sdk() {
        assert_eq!(WS_OVERLAPPEDWINDOW, 0x00CF_0000);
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

#[cfg(test)]
use fake::*;
#[cfg(test)]
#[allow(non_snake_case, dead_code)]
mod fake {
    use super::*;
    use std::cell::RefCell;
    #[derive(Default)]
    pub struct State {
        pub fail: &'static str,
        pub unfocused: bool,
        pub left_down: bool,
        pub right_down: bool,
        pub swap_buttons: bool,
        pub captured: bool,
        pub active_timers: std::collections::HashSet<usize>,
        pub calls: Vec<&'static str>,
        pub registered: bool,
        pub alive: bool,
        pub bitmap: bool,
        pub dc: bool,
        pub selected: bool,
        pub screen_dcs: usize,
        pub client_size: Option<(i32, i32)>,
        pub pixels: Vec<u8>,
        pub messages: std::collections::VecDeque<u32>,
        pub full_messages: std::collections::VecDeque<(Hwnd, u32, Wparam, Lparam)>,
        pub pending_blits: usize,
        pub blit_rects: Vec<(i32, i32, i32, i32, i32, i32)>,
        pub displayed: Vec<Vec<u8>>,
    }
    thread_local! { pub static STATE: RefCell<State> = RefCell::new(State::default()); }
    fn call(name: &'static str) -> bool {
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            s.calls.push(name);
            s.fail != name
        })
    }
    pub unsafe fn MessageBoxW(_: Hwnd, _: *const u16, _: *const u16, _: u32) -> i32 {
        1
    }
    pub unsafe fn SetProcessDPIAware() -> i32 {
        1
    }
    pub unsafe fn GetModuleHandleW(_: *const u16) -> Hinstance {
        if call("module") {
            1
        } else {
            0
        }
    }
    pub unsafe fn LoadCursorW(_: Hinstance, _: usize) -> isize {
        1
    }
    pub unsafe fn RegisterClassW(_: *const WndClassW) -> u16 {
        if !call("register") {
            return 0;
        }
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            if s.registered {
                0
            } else {
                s.registered = true;
                1
            }
        })
    }
    pub unsafe fn UnregisterClassW(_: *const u16, _: Hinstance) -> i32 {
        call("unregister");
        STATE.with(|s| s.borrow_mut().registered = false);
        1
    }
    pub unsafe fn AdjustWindowRectEx(rect: *mut Rect, _: u32, _: i32, _: u32) -> i32 {
        if STATE.with(|s| s.borrow().fail == "adjust_overflow") {
            (*rect).left = i32::MIN;
            (*rect).right = i32::MAX;
        }
        i32::from(call("adjust"))
    }
    pub unsafe fn GetSystemMetrics(index: i32) -> i32 {
        if index == SM_SWAPBUTTON {
            STATE.with(|s| i32::from(s.borrow().swap_buttons))
        } else {
            1920
        }
    }
    pub unsafe fn CreateWindowExW(
        _: u32,
        _: *const u16,
        _: *const u16,
        _: u32,
        _: i32,
        _: i32,
        _: i32,
        _: i32,
        _: Hwnd,
        _: isize,
        _: Hinstance,
        _: *mut c_void,
    ) -> Hwnd {
        if !call("window") {
            return 0;
        }
        STATE.with(|s| s.borrow_mut().alive = true);
        10
    }
    pub unsafe fn ShowWindow(_: Hwnd, _: i32) -> i32 {
        1
    }
    pub unsafe fn UpdateWindow(_: Hwnd) -> i32 {
        1
    }
    pub unsafe fn SetFocus(_: Hwnd) -> Hwnd {
        10
    }
    pub unsafe fn SetCapture(_: Hwnd) -> Hwnd {
        call("set_capture");
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            let prev = if s.captured { 10 } else { 0 };
            s.captured = true;
            prev
        })
    }
    pub unsafe fn ReleaseCapture() -> i32 {
        call("release_capture");
        STATE.with(|s| s.borrow_mut().captured = false);
        1
    }
    pub unsafe fn SetTimer(_: Hwnd, id: usize, _: u32, _: isize) -> usize {
        call("set_timer");
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            s.active_timers.insert(id);
        });
        id
    }
    pub unsafe fn KillTimer(_: Hwnd, id: usize) -> i32 {
        call("kill_timer");
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            i32::from(s.active_timers.remove(&id))
        })
    }
    pub unsafe fn GetDC(_: Hwnd) -> Hdc {
        if !call("getdc") {
            return 0;
        }
        STATE.with(|s| s.borrow_mut().screen_dcs += 1);
        40
    }
    pub unsafe fn ReleaseDC(_: Hwnd, _: Hdc) -> i32 {
        call("release");
        STATE.with(|s| s.borrow_mut().screen_dcs -= 1);
        1
    }
    pub unsafe fn CreateDIBSection(
        _: Hdc,
        info: *const BitmapInfo,
        _: u32,
        bits: *mut *mut c_void,
        _: isize,
        _: u32,
    ) -> Hbitmap {
        if !call("bitmap") {
            return 0;
        }
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            s.bitmap = true;
            s.pixels.resize(
                (*info).header.width as usize * (-(*info).header.height) as usize * 4,
                0,
            );
            if s.fail != "null_bits" {
                *bits = s.pixels.as_mut_ptr().cast();
            }
        });
        20
    }
    pub unsafe fn CreateCompatibleDC(_: Hdc) -> Hdc {
        if !call("dc") {
            return 0;
        }
        STATE.with(|s| s.borrow_mut().dc = true);
        30
    }
    pub unsafe fn SelectObject(_: Hdc, object: isize) -> isize {
        if !call("select") {
            return 0;
        }
        STATE.with(|s| s.borrow_mut().selected = object == 20);
        50
    }
    pub unsafe fn DeleteObject(_: isize) -> i32 {
        call("delete_bitmap");
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            if s.selected {
                0
            } else {
                s.bitmap = false;
                1
            }
        })
    }
    pub unsafe fn DeleteDC(_: Hdc) -> i32 {
        call("delete_dc");
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            s.dc = false;
            s.selected = false;
        });
        1
    }
    pub unsafe fn DestroyWindow(_: Hwnd) -> i32 {
        call("destroy");
        let alive = STATE.with(|s| {
            let mut s = s.borrow_mut();
            std::mem::replace(&mut s.alive, false)
        });
        if alive {
            wnd_proc(10, WM_DESTROY, 0, 0);
        }
        i32::from(alive)
    }
    pub unsafe fn IsWindow(_: Hwnd) -> i32 {
        STATE.with(|s| i32::from(s.borrow().alive))
    }
    pub unsafe fn PostQuitMessage(_: i32) {
        STATE.with(|s| s.borrow_mut().messages.push_back(WM_QUIT));
    }
    pub unsafe fn PeekMessageW(msg: *mut Msg, _: Hwnd, min: u32, max: u32, _: u32) -> i32 {
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            let in_range = |m| (min == 0 && max == 0) || (m >= min && m <= max);
            let mut fpos = None;
            for (idx, entry) in s.full_messages.iter().enumerate() {
                if in_range(entry.1) {
                    fpos = Some(idx);
                    break;
                }
            }
            if let Some(pos) = fpos {
                let entry = s.full_messages.remove(pos).unwrap();
                let (hwnd, message, w_param, l_param) = entry;
                (*msg).hwnd = hwnd;
                (*msg).message = message;
                (*msg).w_param = w_param;
                (*msg).l_param = l_param;
                return 1;
            }
            let pos = s
                .messages
                .iter()
                .position(|&m| (min == 0 && max == 0) || (m >= min && m <= max));
            if let Some(pos) = pos {
                (*msg).hwnd = 10;
                (*msg).message = s.messages.remove(pos).unwrap();
                (*msg).w_param = 0;
                (*msg).l_param = 0;
                1
            } else {
                0
            }
        })
    }
    pub unsafe fn TranslateMessage(_: *const Msg) -> i32 {
        1
    }
    pub unsafe fn DispatchMessageW(msg: *const Msg) -> Lresult {
        let hwnd = if (*msg).hwnd == 0 { 10 } else { (*msg).hwnd };
        let (message, w_param, l_param) = ((*msg).message, (*msg).w_param, (*msg).l_param);
        wnd_proc(hwnd, message, w_param, l_param)
    }
    pub unsafe fn DefWindowProcW(_: Hwnd, _: u32, _: Wparam, _: Lparam) -> Lresult {
        0
    }
    pub unsafe fn ValidateRect(_: Hwnd, _: *const Rect) -> i32 {
        1
    }
    pub unsafe fn ScreenToClient(_: Hwnd, point: *mut Point) -> i32 {
        if !call("screen_to_client") {
            return 0;
        }
        (*point).x -= 100;
        (*point).y -= 200;
        1
    }
    pub unsafe fn GetClientRect(_: Hwnd, rect: *mut Rect) -> i32 {
        let (w, h) = STATE.with(|s| s.borrow().client_size.unwrap_or((32, 24)));
        (*rect).right = w;
        (*rect).bottom = h;
        1
    }
    pub unsafe fn BitBlt(
        _: Hdc,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        _: Hdc,
        sx: i32,
        sy: i32,
        _: u32,
    ) -> i32 {
        STATE.with(|state| state.borrow_mut().blit_rects.push((x, y, w, h, sx, sy)));
        let success = call("blit");
        if success {
            STATE.with(|s| s.borrow_mut().pending_blits += 1);
        }
        i32::from(success)
    }
    pub unsafe fn GdiFlush() -> i32 {
        let success = call("flush");
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            let count = std::mem::take(&mut s.pending_blits);
            let pixels = s.pixels.clone();
            for _ in 0..count {
                s.displayed.push(pixels.clone());
            }
        });
        i32::from(success)
    }
    pub unsafe fn GetActiveWindow() -> Hwnd {
        STATE.with(|s| if s.borrow().unfocused { 0 } else { 10 })
    }
    pub unsafe fn GetAsyncKeyState(key: i32) -> i16 {
        STATE.with(|s| {
            let s = s.borrow();
            if (key == VK_LBUTTON && s.left_down) || (key == VK_RBUTTON && s.right_down) {
                i16::MIN
            } else {
                0
            }
        })
    }
}

#[cfg(test)]
mod lifecycle_tests {
    use super::*;
    fn reset() {
        STATE.with(|s| *s.borrow_mut() = State::default());
    }
    fn assert_released() {
        STATE.with(|s| {
            let s = s.borrow();
            assert!(!s.alive, "window leaked: {:?}", s.calls);
            assert!(!s.registered, "class leaked: {:?}", s.calls);
            assert!(!s.bitmap, "bitmap leaked: {:?}", s.calls);
            assert!(!s.dc, "memory DC leaked: {:?}", s.calls);
            assert_eq!(s.screen_dcs, 0);
        });
    }
    #[test]
    fn minimum_tracking_size_keeps_compact_f1_available_without_disabling_resize() {
        reset();
        let mut info: MinMaxInfo = unsafe { std::mem::zeroed() };
        unsafe {
            wnd_proc(10, WM_GETMINMAXINFO, 0, &mut info as *mut _ as isize);
        }
        assert!(info.min_track_size.x >= 640 && info.min_track_size.y >= 480);
        assert_eq!(std::mem::size_of::<MinMaxInfo>(), 40);
        assert_eq!(std::mem::offset_of!(MinMaxInfo, min_track_size), 24);
        assert_eq!(info.max_track_size.x, 0);
    }
    #[test]
    fn partial_presentation_uses_matching_source_and_destination_rectangles() {
        reset();
        let mut window = Window::open("test", 192, 96).unwrap();
        let mut frame = Framebuffer::new(192, 96);
        STATE.with(|s| s.borrow_mut().client_size = Some((192, 96)));
        frame.clear(crate::Rgba8::WHITE);
        window.present(&frame);
        STATE.with(|s| s.borrow_mut().blit_rects.clear());
        frame.fill_rect(130, 40, 1, 1, crate::Rgba8::BLACK);
        window.present(&frame);
        STATE.with(|s| assert_eq!(s.borrow().blit_rects, vec![(128, 32, 64, 32, 128, 32)]));
    }
    #[test]
    fn unchanged_frames_skip_blits_but_paint_and_failure_force_refresh() {
        reset();
        let mut window = Window::open("test", 32, 24).unwrap();
        let mut frame = Framebuffer::new(32, 24);
        frame.clear(crate::Rgba8::WHITE);
        window.present(&frame);
        let blits = || STATE.with(|s| s.borrow().calls.iter().filter(|c| **c == "blit").count());
        let first = blits();
        window.present(&frame);
        assert_eq!(blits(), first);
        unsafe {
            wnd_proc(window.hwnd, WM_PAINT, 0, 0);
        }
        window.present(&frame);
        assert_eq!(blits(), first + 1);
        frame.clear(crate::Rgba8::BLACK);
        STATE.with(|s| s.borrow_mut().fail = "getdc");
        window.present(&frame);
        assert!(window.repaint);
        STATE.with(|s| s.borrow_mut().fail = "");
        window.present(&frame);
        assert!(!window.repaint);
        assert_eq!(blits(), first + 2);
    }
    #[test]
    fn failed_resize_keeps_the_existing_backing_storage() {
        reset();
        let mut window = Window::open("resize", 128, 96).unwrap();
        let bits = window.bits;
        assert!(window.resize(0, 800).is_err());
        STATE.with(|s| s.borrow_mut().fail = "bitmap");
        assert!(window.resize(1280, 800).is_err());
        assert_eq!((window.width, window.height, window.bits), (128, 96, bits));
        STATE.with(|s| s.borrow_mut().fail = "");
        drop(window);
        assert_released();
    }

    #[test]
    fn deferred_blits_finish_before_the_dib_is_rewritten() {
        reset();
        let mut window = Window::open("test", 32, 24).unwrap();
        let mut frame = Framebuffer::new(32, 24);
        frame.clear(crate::framebuffer::Rgba8::rgb(11, 22, 33));
        window.present(&frame);
        frame.clear(crate::framebuffer::Rgba8::rgb(44, 55, 66));
        window.present(&frame);
        // Force any leftover fake batch to execute. Without synchronization,
        // both operations read the second frame's overwritten DIB storage.
        unsafe {
            GdiFlush();
        }
        STATE.with(|s| {
            let s = s.borrow();
            assert_eq!(s.displayed.len(), 2);
            assert_eq!(&s.displayed[0][..4], &[33, 22, 11, 255]);
            assert_eq!(&s.displayed[1][..4], &[66, 55, 44, 255]);
            assert_eq!(s.pending_blits, 0);
        });
    }
    #[test]
    fn modal_picker_discards_old_edges_and_blocks_held_input_until_release() {
        reset();
        let mut window = Window::open("picker", 32, 24).unwrap();
        window.pointer = crate::telemetry::Pointer {
            x: 16,
            y: 12,
            pressed: true,
            wheel: 3,
            ..Default::default()
        };
        assert_eq!(window.choose_engine().unwrap(), None);
        STATE.with(|s| s.borrow_mut().left_down = true);
        assert!(window.keys().is_empty());
        assert!(window.input_blocked);
        let p = window.pointer();
        assert!(!p.down && !p.pressed);
        assert_eq!(p.wheel, 0);
        STATE.with(|s| s.borrow_mut().left_down = false);
        window.keys();
        assert!(!window.input_blocked);
        window.show_load_error("test failure");
        assert!(window.input_blocked);
    }

    #[test]
    fn wheel_uses_screen_position_and_accumulates_fractional_deltas() {
        reset();
        let mut window = Window::open("wheel", 32, 24).unwrap();
        let position = ((212u32 << 16) | 116) as Lparam;
        for delta in [30i16, 30, 30, 30] {
            window.pointer_message(WM_MOUSEWHEEL, (delta as u16 as usize) << 16, position);
            let p = window.pointer();
            assert_eq!((p.x, p.y), (640, 400));
            if window.wheel_remainder != 0 {
                assert_eq!(p.wheel, 0);
            } else {
                assert_eq!(p.wheel, 1);
            }
        }
        for _ in 0..2 {
            window.pointer_message(WM_MOUSEWHEEL, (-60i16 as u16 as usize) << 16, position);
        }
        assert_eq!(window.pointer().wheel, -1);
        window.pointer_message(WM_MOUSEWHEEL, 60usize << 16, position);
        window.pointer_message(WM_KILLFOCUS, 0, 0);
        assert_eq!(window.wheel_remainder, 0);
        window.pointer_message(WM_MOUSEWHEEL, 60usize << 16, position);
        assert_eq!(window.pointer().wheel, 0);
        STATE.with(|s| s.borrow_mut().fail = "screen_to_client");
        window.pointer_message(WM_MOUSEWHEEL, 120usize << 16, 0);
        assert_eq!(window.pointer().wheel, 0);
    }

    #[test]
    fn pointer_edges_are_consumed_scaled_and_released_on_focus_loss() {
        reset();
        let mut window = Window::open("pointer", 32, 24).unwrap();
        let lparam = ((12u32 << 16) | 16) as Lparam;
        window.pointer_message(WM_LBUTTONDOWN, MK_LBUTTON, lparam);
        let wheel = (-240i16 as u16 as usize) << 16;
        let wheel_pos = ((212u32 << 16) | 116) as Lparam;
        window.pointer_message(WM_MOUSEWHEEL, wheel, wheel_pos);
        let p = window.pointer();
        assert_eq!((p.x, p.y), (640, 400));
        assert!(p.pressed && p.down);
        assert_eq!(p.wheel, -2);
        let p = window.pointer();
        assert!(!p.pressed);
        assert_eq!(p.wheel, 0);
        assert!(p.down);
        STATE.with(|s| s.borrow_mut().unfocused = true);
        let p = window.pointer();
        assert!(!p.down && !p.pressed);
        assert_eq!(p.wheel, 0);
    }

    #[test]
    fn client_messages_drive_pointer_down_capture_and_nonclient_release() {
        reset();
        let mut window = Window::open("capture", 32, 24).unwrap();
        // Raw GetAsyncKeyState without a client WM_LBUTTONDOWN must not set down.
        STATE.with(|s| s.borrow_mut().left_down = true);
        assert!(!window.pointer().down);

        let pos = ((12u32 << 16) | 16) as Lparam;
        window.pointer_message(WM_LBUTTONDOWN, MK_LBUTTON, pos);
        STATE.with(|s| assert!(s.borrow().captured));
        let p = window.pointer();
        assert!(p.pressed && p.down);

        // Moving with MK_LBUTTON cleared clears held state even if LBUTTONUP dropped.
        window.pointer_message(WM_MOUSEMOVE, 0, pos);
        assert!(!window.pointer().down);

        // Re-press, then lose capture -> clears down.
        window.pointer_message(WM_LBUTTONDOWN, MK_LBUTTON, pos);
        assert!(window.pointer().down);
        window.pointer_message(WM_CAPTURECHANGED, 0, 0);
        assert!(!window.pointer().down);

        // Title-bar/border non-client click clears down & pressed.
        window.pointer_message(WM_LBUTTONDOWN, MK_LBUTTON, pos);
        window.pointer_message(WM_NCLBUTTONDOWN, 0, pos);
        let p = window.pointer();
        assert!(!p.down && !p.pressed);

        // Normal LBUTTONUP releases capture and clears down.
        window.pointer_message(WM_LBUTTONDOWN, MK_LBUTTON, pos);
        window.pointer_message(WM_LBUTTONUP, 0, pos);
        STATE.with(|s| assert!(!s.borrow().captured));
        assert!(!window.pointer().down);
    }

    #[test]
    fn swapped_mouse_buttons_keep_blocked_input_until_primary_release() {
        reset();
        let mut window = Window::open("swapped", 32, 24).unwrap();
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            s.swap_buttons = true;
            s.right_down = true;
        });
        window.block_input_until_release();
        assert!(window.keys().is_empty());
        assert!(window.input_blocked);
        STATE.with(|s| s.borrow_mut().right_down = false);
        window.keys();
        assert!(!window.input_blocked);
    }

    #[test]
    fn zero_sized_client_area_skips_present_and_marks_repaint() {
        fn blit_count() -> usize {
            STATE.with(|s| {
                let s = s.borrow();
                s.calls.iter().filter(|c| **c == "blit").count()
            })
        }
        reset();
        let mut window = Window::open("minimized", 32, 24).unwrap();
        let mut frame = Framebuffer::new(32, 24);
        frame.clear(crate::Rgba8::WHITE);
        window.present(&frame);
        let first = blit_count();

        STATE.with(|s| s.borrow_mut().client_size = Some((0, 0)));
        frame.clear(crate::Rgba8::BLACK);
        window.present(&frame);
        assert!(window.repaint);
        assert_eq!(blit_count(), first);

        STATE.with(|s| s.borrow_mut().client_size = Some((32, 24)));
        window.present(&frame);
        assert!(!window.repaint);
        assert_eq!(blit_count(), first + 1);
    }

    #[test]
    fn modal_sizemove_timer_runs_pump_shared_tick_and_preserves_paint_epoch() {
        reset();
        let opened = Window::open("modal", 64, 64).unwrap();
        let window = std::cell::RefCell::new(opened);
        let hwnd = window.borrow().hwnd;
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            s.client_size = Some((64, 64));
            let events = [
                (hwnd, WM_ENTERSIZEMOVE, 0, 0),
                (hwnd, WM_PAINT, 0, 0),
                (hwnd, WM_TIMER, MODAL_TIMER_ID, 0),
                (hwnd, WM_EXITSIZEMOVE, 0, 0),
            ];
            for event in events {
                s.full_messages.push_back(event);
            }
        });

        let mut ticks = 0usize;
        let frame = Framebuffer::new(96, 96);
        let mut tick = || {
            ticks += 1;
            STATE.with(|s| {
                let mut s = s.borrow_mut();
                let has_timer = s.active_timers.contains(&MODAL_TIMER_ID);
                assert!(has_timer);
                s.client_size = Some((96, 96));
            });
            let mut win = window.borrow_mut();
            let (cw, ch) = win.client_size();
            win.resize(cw, ch).unwrap();
            win.present(&frame);
        };
        let ran = Window::pump_shared(&window, &mut tick);
        assert!(ran);
        assert_eq!(ticks, 1);
        STATE.with(|s| {
            let s = s.borrow();
            let has_timer = s.active_timers.contains(&MODAL_TIMER_ID);
            assert!(!has_timer);
            assert!(s.calls.contains(&"set_timer"));
            assert!(s.calls.contains(&"kill_timer"));
        });
        assert_eq!(window.borrow().width, 96);
        assert_eq!(window.borrow().height, 96);
    }

    #[test]
    fn drop_finishes_pending_gdi_access_before_destroying_bitmap() {
        reset();
        let window = Window::open("test", 32, 24).unwrap();
        // Queue a raw fake GDI operation without present's normal flush so the
        // destructor's synchronization is independently exercised.
        unsafe {
            let dc = GetDC(window.hwnd);
            BitBlt(dc, 0, 0, 32, 24, window.memory_dc, 0, 0, SRCCOPY);
            ReleaseDC(window.hwnd, dc);
        }
        STATE.with(|s| assert_eq!(s.borrow().pending_blits, 1));
        drop(window);
        STATE.with(|s| {
            let s = s.borrow();
            assert_eq!(s.pending_blits, 0);
            assert_eq!(s.displayed.len(), 1);
            let flush = s.calls.iter().position(|&c| c == "flush").unwrap();
            let deleted = s.calls.iter().position(|&c| c == "delete_bitmap").unwrap();
            assert!(flush < deleted);
        });
        assert_released();
    }

    #[test]
    fn failed_blit_or_flush_releases_dc_and_allows_a_later_frame() {
        for failure in ["blit", "flush"] {
            reset();
            let mut window = Window::open("test", 32, 24).unwrap();
            let mut frame = Framebuffer::new(32, 24);
            frame.clear(crate::framebuffer::Rgba8::rgb(1, 2, 3));
            STATE.with(|s| s.borrow_mut().fail = failure);
            window.present(&frame);
            STATE.with(|s| {
                let mut s = s.borrow_mut();
                assert_eq!(s.screen_dcs, 0);
                assert_eq!(s.pending_blits, 0);
                s.fail = "";
            });
            frame.clear(crate::framebuffer::Rgba8::rgb(4, 5, 6));
            window.present(&frame);
            STATE.with(|s| {
                let s = s.borrow();
                assert_eq!(&s.displayed.last().unwrap()[..4], &[6, 5, 4, 255]);
                assert_eq!(s.screen_dcs, 0);
            });
            drop(window);
            assert_released();
        }
    }

    #[test]
    fn presentation_getdc_failure_does_not_blit_or_release_an_unowned_dc() {
        reset();
        let mut window = Window::open("test", 32, 24).unwrap();
        STATE.with(|s| s.borrow_mut().fail = "getdc");
        window.present(&Framebuffer::new(32, 24));
        STATE.with(|s| assert!(!s.borrow().calls.contains(&"blit")));
        drop(window);
        assert_released();
    }
    #[test]
    fn successful_presentation_converts_rgba_and_releases_screen_dc() {
        reset();
        let mut window = Window::open("test", 32, 24).unwrap();
        let mut frame = Framebuffer::new(32, 24);
        frame.clear(crate::framebuffer::Rgba8::rgb(11, 22, 33));
        window.present(&frame);
        STATE.with(|s| {
            let s = s.borrow();
            assert!(s
                .pixels
                .chunks_exact(4)
                .all(|pixel| pixel == [33, 22, 11, 255]));
            assert_eq!(s.screen_dcs, 0);
        });
    }
    #[test]
    fn invalid_dimensions_and_nul_title_are_rejected_before_platform_calls() {
        for (width, height) in [(0, 24), (32, 0), (usize::MAX, 24), (32, usize::MAX)] {
            reset();
            assert!(Window::open("test", width, height).is_err());
            STATE.with(|s| assert!(s.borrow().calls.is_empty()));
        }
        reset();
        assert!(Window::open("bad\0title", 32, 24).is_err());
        STATE.with(|s| assert!(s.borrow().calls.is_empty()));
    }
    #[test]
    fn external_quit_still_destroys_the_live_window_on_drop() {
        reset();
        let mut window = Window::open("test", 32, 24).unwrap();
        STATE.with(|s| s.borrow_mut().messages.push_back(WM_QUIT));
        assert!(!window.pump());
        drop(window);
        assert_released();
    }
    #[test]
    fn window_is_not_send_or_sync() {
        // These infer the unit implementation only if the auto-trait is absent;
        // adding an unsafe Send/Sync impl makes the expression ambiguous.
        trait NotSend<A> {
            fn check() {}
        }
        impl<T: ?Sized> NotSend<()> for T {}
        impl<T: ?Sized + Send> NotSend<u8> for T {}
        let _ = <Window as NotSend<_>>::check;
        trait NotSync<A> {
            fn check() {}
        }
        impl<T: ?Sized> NotSync<()> for T {}
        impl<T: ?Sized + Sync> NotSync<u8> for T {}
        let _ = <Window as NotSync<_>>::check;
    }

    #[test]
    fn every_partial_open_failure_releases_owned_resources() {
        for failure in [
            "module",
            "register",
            "adjust",
            "adjust_overflow",
            "window",
            "getdc",
            "bitmap",
            "null_bits",
            "dc",
            "select",
        ] {
            reset();
            STATE.with(|s| s.borrow_mut().fail = failure);
            assert!(Window::open("test", 32, 24).is_err(), "{failure} must fail");
            assert_released();
        }
    }
    #[test]
    fn repeated_open_drop_and_message_close_do_not_poison_next_window() {
        reset();
        for close_message in [false, true, false] {
            let mut window = Window::open("test", 32, 24).unwrap();
            assert!(window.pump());
            if close_message {
                STATE.with(|s| s.borrow_mut().messages.push_back(WM_CLOSE));
                assert!(!window.pump());
                assert!(!window.pump());
            }
            drop(window);
            assert_released();
        }
    }
}
