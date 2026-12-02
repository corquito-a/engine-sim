//! The application shell's *decidable* half.
//!
//! `EngineSimApplication` is 1 136 lines of which almost everything is either a
//! device call (window, GPU, audio, keyboard) or a decision. The decisions are
//! portable, and this crate is where they live, so they can be asserted instead
//! of inferred from a photograph of a window:
//!
//! * [`settings`] — `ApplicationSettings` and `configure()`'s derived state: the
//!   eleven linear colours and the five unit strings.
//! * [`input`] — the 39 key reads in `run()`, `process()` and
//!   `processEngineInput()`, as a table each row of which cites the line it came
//!   from, plus the state machine that turns a frame's key state into actions.
//!
//! The third piece, the frame pacer, is not here: it is
//! `engine-sim-core::pacing::steps_for_frame`, because the thing that has to
//! *call* it is the core's own `Simulator::start_frame` and the gate that pins
//! it is the `frame_steps` in every recorded core trace. Moving it out of the
//! core to keep this crate symmetrical would have put a function between the
//! simulator and itself for no reason.
//!
//! Nothing here draws, opens a device or reads a clock; the crate has no
//! dependency outside the workspace.

pub mod input;
pub mod settings;
