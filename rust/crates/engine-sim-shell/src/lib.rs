//! A glyph table, a framebuffer and a dashboard: the part of the window that
//! does not need a window.
//!
//! The shell is the one component of this port whose *output* cannot be compared
//! against the original's -- nobody has a recorded Direct3D frame, and a
//! screenshot is not a trace. So the split is deliberate: everything here writes
//! pixels into a plain byte buffer, and can therefore be run, compared and pinned
//! on a machine with no display, while the device layer that shows those bytes
//! (`win32`, on Windows) stays as small and as dumb as it can be.
//!
//! * [`font`] -- a 3x5 bitmap font, digits and capitals, integer-scaled.
//! * [`framebuffer`] -- RGBA8, rectangles, lines, glyphs, and a PPM writer so a
//!   frame can be looked at (or hashed) from a test.
//! * [`controls`] -- the two frames a key edge needs, and the simulator calls
//!   that follow from the `engine-sim-app` table, also with no device.
//! * [`keymap`] -- the Windows virtual-key code for each key: the only piece of the
//!   device layer that is data, and therefore the only piece of it that is not
//!   behind `cfg(windows)` -- and the piece that was wrong.
//! * [`dashboard`] -- the readout the shell shows and the drawing of it: an RPM
//!   bar with a redline, torque and power, gear, throttle, and a rolling exhaust
//!   flow plot, in the original's own colours from
//!   [`engine_sim_app::settings`].
//!
//! What is *decidable* about a shell lives in `engine-sim-app` -- the key table
//! and the eleven colours -- and this crate draws with it rather than
//! re-deriving it. What is new here is pixels, and pixels are the one thing this
//! project ships on "it looks right".
//!
//! ## The Windows rule
//!
//! The application must run on Windows x64 as a program with its own window. The
//! backends in this crate are therefore hand-declared `extern "system"` against
//! `user32`, `gdi32` and `winmm` -- no crate, no vendored dependency tree, no
//! `--features` to remember. They compile on the Windows CI job, which is the
//! only place in this project where a Windows binary is built.

pub mod audio_output;
pub mod audio_queue;
mod console_font;
pub mod controls;
pub mod dashboard;
mod debug_panel;
mod dyno;
pub mod engine_loader;
#[cfg(any(windows, test))]
mod file_dialog;
pub mod font;
pub mod framebuffer;
mod ivory;
pub mod keymap;
mod responsive;
pub mod schematic;
pub mod telemetry;
pub mod viewport;
#[cfg(any(windows, test))]
pub mod waveout;
#[cfg(any(windows, test))]
pub mod win32;

pub use controls::{apply, Controls, KeyTracker};
pub use dashboard::{Dashboard, Driven, History, Readout};
pub use framebuffer::{Framebuffer, Rgba8};

/// Surface subset passed into modal move/resize timer ticks so frames keep
/// resizing and presenting without holding a borrow on the full shell host.
pub trait FrameSurface {
    fn client_size(&self) -> (usize, usize);
    fn resize(&mut self, width: usize, height: usize) -> Result<(), String>;
    fn present(&mut self, frame: &Framebuffer);
}
