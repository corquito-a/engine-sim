//! The Windows virtual-key code for each key the application reads.
//!
//! This is the one part of the Windows layer that is *data* rather than a call:
//! `GetAsyncKeyState` takes an `i32`, and everything that can go wrong with the
//! table goes wrong silently -- a key that does nothing, or two keys that are the
//! same key. So the table lives here, outside `cfg(windows)`, where it can be
//! tested on any machine.
//!
//! That is not a hypothetical. The first version of it was written from the
//! keyboard's layout rather than from `WinUser.h`: `N1` was `0x4E` and `N1`..`N5`
//! climbed `0x4E`..`0x52`, which is `N`, `O`, `P`, `Q`, `R` -- so the five
//! simulation-speed keys were reachable only through five *letters*, two of which
//! (`N`, `Q`, `R`) are keys in their own right. `F1`..`F3` were `F`, `G`, `H`,
//! and did the same thing twice over. Nothing failed to compile, and nothing
//! could have: the numbers were plausible.
//!
//! | keys | code | note |
//! | --- | --- | --- |
//! | `A`..`Z` | `0x41`..`0x5A` | the letter's own capital, which is why the letters were right |
//! | `1`..`5` | `0x31`..`0x35` | the character, not the letter below it on the phone keypad |
//! | `F1`..`F3` | `0x70`..`0x72` | a block of its own, far from `F`, `G`, `H` |
//! | `OemComma` | `0xBC` | `VK_OEM_COMMA`, on a US layout the key next to `M` |

use engine_sim_app::input::Key;

/// The Windows virtual-key code for a key the application reads.
///
/// One arm per variant of [`Key`], and the match is exhaustive on purpose: a key
/// added to the table upstream fails to compile here rather than being silently
/// unpollable.
pub fn virtual_key(key: Key) -> i32 {
    match key {
        // `VK_0`..`VK_9` are the characters, `0x30`..`0x39`.
        Key::N1 => 0x31,
        Key::N2 => 0x32,
        Key::N3 => 0x33,
        Key::N4 => 0x34,
        Key::N5 => 0x35,
        // `VK_F1`..`VK_F24` are `0x70`..`0x87`, not the letters that follow `E`.
        Key::F1 => 0x70,
        Key::F2 => 0x71,
        Key::F3 => 0x72,
        Key::Escape => 0x1b,
        Key::Return => 0x0d,
        Key::Tab => 0x09,
        Key::F => 0x46,
        Key::Insert => 0x2d,
        Key::Right => 0x27,
        Key::Space => 0x20,
        Key::Z => 0x5a,
        Key::X => 0x58,
        Key::C => 0x43,
        Key::V => 0x56,
        Key::B => 0x42,
        Key::N => 0x4e,
        Key::G => 0x47,
        Key::Q => 0x51,
        Key::W => 0x57,
        Key::E => 0x45,
        Key::R => 0x52,
        Key::M => 0x4d,
        Key::OemComma => 0xbc,
        Key::D => 0x44,
        Key::H => 0x48,
        Key::S => 0x53,
        Key::A => 0x41,
        Key::Up => 0x26,
        Key::Down => 0x28,
        Key::T => 0x54,
        Key::U => 0x55,
        Key::Shift => 0x10,
        Key::Y => 0x59,
    }
}

/// Every key the application's table reads, once, in code order.
///
/// Built from [`engine_sim_app::input::BINDINGS`] so a key added upstream is polled
/// without this file being edited, and deduplicated because `Space` is bound twice.
pub fn all_keys() -> &'static [Key] {
    use std::sync::OnceLock;
    static KEYS: OnceLock<Vec<Key>> = OnceLock::new();
    KEYS.get_or_init(|| {
        let mut keys: Vec<Key> = engine_sim_app::input::BINDINGS
            .iter()
            .map(|binding| binding.key)
            .collect();
        keys.sort_by_key(|key| virtual_key(*key));
        keys.dedup();
        keys
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two keys with one code is a key that does two things, and neither of them
    /// on purpose. This is the test the `0x4E` table would have failed.
    #[test]
    fn every_key_has_a_code_of_its_own() {
        let keys = all_keys();
        assert_eq!(keys.len(), 38, "the table has 38 distinct keys");

        for (index, key) in keys.iter().enumerate() {
            for other in &keys[index + 1..] {
                assert_ne!(
                    virtual_key(*key),
                    virtual_key(*other),
                    "{key:?} and {other:?} are the same key to Windows"
                );
            }
        }
    }

    /// The two blocks that were wrong: digits and function keys.
    #[test]
    fn digits_and_function_keys_are_their_own_blocks() {
        for (offset, key) in [Key::N1, Key::N2, Key::N3, Key::N4, Key::N5]
            .iter()
            .enumerate()
        {
            assert_eq!(virtual_key(*key), 0x31 + offset as i32, "{key:?}");
        }
        for (offset, key) in [Key::F1, Key::F2, Key::F3].iter().enumerate() {
            assert_eq!(virtual_key(*key), 0x70 + offset as i32, "{key:?}");
        }

        // The letters they were confused with are still letters.
        assert_eq!(virtual_key(Key::N), 0x4e);
        assert_eq!(virtual_key(Key::F), 0x46);
        assert_eq!(virtual_key(Key::G), 0x47);
        assert_eq!(virtual_key(Key::H), 0x48);
    }

    /// Every letter is its capital, which is the one thing the first table got
    /// right and is worth pinning so it stays right.
    #[test]
    fn a_letter_is_its_capital() {
        for (key, letter) in [
            (Key::A, 'A'),
            (Key::B, 'B'),
            (Key::C, 'C'),
            (Key::D, 'D'),
            (Key::E, 'E'),
            (Key::F, 'F'),
            (Key::G, 'G'),
            (Key::H, 'H'),
            (Key::M, 'M'),
            (Key::N, 'N'),
            (Key::Q, 'Q'),
            (Key::R, 'R'),
            (Key::S, 'S'),
            (Key::T, 'T'),
            (Key::U, 'U'),
            (Key::V, 'V'),
            (Key::W, 'W'),
            (Key::X, 'X'),
            (Key::Y, 'Y'),
            (Key::Z, 'Z'),
        ] {
            assert_eq!(virtual_key(key), letter as i32, "{key:?}");
        }
    }

    /// The four keys that are not letters or digits, at the values `WinUser.h`
    /// gives them.
    #[test]
    fn the_named_keys_are_win32s_values() {
        assert_eq!(virtual_key(Key::Escape), 0x1b);
        assert_eq!(virtual_key(Key::Return), 0x0d);
        assert_eq!(virtual_key(Key::Tab), 0x09);
        assert_eq!(virtual_key(Key::Space), 0x20);
        assert_eq!(virtual_key(Key::Shift), 0x10);
        assert_eq!(virtual_key(Key::Up), 0x26);
        assert_eq!(virtual_key(Key::Down), 0x28);
        assert_eq!(virtual_key(Key::Right), 0x27);
        assert_eq!(virtual_key(Key::Insert), 0x2d);
        assert_eq!(virtual_key(Key::OemComma), 0xbc);
    }
}
