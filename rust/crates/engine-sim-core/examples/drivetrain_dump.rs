//! Prints the drivetrain table (`tests/drivetrain_cases.rs`) one line per value.
//!
//!     <group>,<case>,<field>,<16 hex digits of the f64 bit pattern>
//!
//! `tools/parity/run_drivetrain_parity.sh` diffs this against the same table
//! computed by the original's classes, and records the result as the fixture
//! `cargo test` replays.

#[path = "../tests/drivetrain_cases.rs"]
mod cases;

fn main() {
    for line in cases::lines() {
        println!("{}", line);
    }
}
