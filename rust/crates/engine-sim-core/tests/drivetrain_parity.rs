//! The drivetrain formulas against the original's, bit for bit, with no `g++`.
//!
//! `tests/drivetrain_cases.rs` is the table; `tools/parity/drivetrain_reference.cpp`
//! computes the same table with the original's classes and
//! `tools/parity/run_drivetrain_parity.sh` records the agreed values into
//! `tools/parity/values/drivetrain.txt`. This replays the Rust half against that
//! record, so CI catches a changed formula on a machine that cannot build the
//! oracle -- and the table is arithmetic only, so it costs milliseconds.

#[path = "drivetrain_cases.rs"]
mod cases;

use std::collections::HashMap;

fn fixture() -> HashMap<String, u64> {
    include_str!("../../../tools/parity/values/drivetrain.txt")
        .lines()
        .filter(|line| !line.trim().is_empty() && !line.starts_with('#'))
        .map(|line| {
            let fields: Vec<&str> = line.split(',').collect();
            assert_eq!(fields.len(), 4, "malformed fixture line: {line}");
            let key = format!("{},{},{}", fields[0], fields[1], fields[2]);
            let bits = u64::from_str_radix(fields[3], 16)
                .unwrap_or_else(|_| panic!("malformed hex on fixture line: {line}"));
            (key, bits)
        })
        .collect()
}

#[test]
fn every_drivetrain_value_matches_the_reference() {
    let expected = fixture();
    let cases: Vec<String> = cases::lines();

    assert!(
        expected.len() >= 1000,
        "the fixture records {} values; the plan asks for at least a thousand cases",
        expected.len()
    );

    let mut mismatches = Vec::new();
    for line in &cases {
        let fields: Vec<&str> = line.split(',').collect();
        let key = format!("{},{},{}", fields[0], fields[1], fields[2]);
        let bits = u64::from_str_radix(fields[3], 16).expect("hex");

        match expected.get(&key) {
            None => mismatches.push(format!("{key}: not in the fixture")),
            Some(&recorded) if recorded != bits => {
                let want = f64::from_bits(recorded);
                let got = f64::from_bits(bits);
                mismatches.push(format!(
                    "{key}: reference {recorded:016x} ({want:e}), port {bits:016x} ({got:e})"
                ));
            }
            Some(_) => {}
        }
    }

    assert!(
        mismatches.is_empty(),
        "{} of {} drivetrain values differ from the reference:\n{}",
        mismatches.len(),
        cases.len(),
        mismatches
            .iter()
            .take(20)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}
