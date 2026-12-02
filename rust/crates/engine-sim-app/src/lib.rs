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
//! The frame pacer follows. Nothing here draws, opens a device or reads a clock;
//! the crate has no dependency outside the workspace.

pub mod input;
pub mod settings;
