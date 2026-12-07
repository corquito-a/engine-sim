//! Reference-recorded default ostream spellings used by float_to_string.
//! Inputs are bits, so the test does not depend on parsing decimal literals.

use engine_sim_script::values::Value;

#[test]
fn float_to_string_matches_reference_formatting_boundaries() {
    let fixture = include_str!("fixtures/float_text.tsv");
    let mut checked = 0;
    for line in fixture
        .lines()
        .filter(|line| !line.starts_with('#') && !line.is_empty())
    {
        let (bits, expected) = line.split_once('\t').expect("two fixture columns");
        let bits = u64::from_str_radix(bits, 16).unwrap();
        let actual = Value::Float(f64::from_bits(bits)).text();
        assert_eq!(actual, expected, "input bits {bits:016x}");
        checked += 1;
    }
    assert_eq!(checked, 676);
}
