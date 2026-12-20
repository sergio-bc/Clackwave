//! Physical key registry and Windows Raw Input scan-code mapping.
//!
//! The registry order is the single source of truth for pack key IDs. It is mirrored by
//! `config/keys.txt` (also read by tools/packgen); a unit test asserts they stay in sync.
//! Key IDs 0..104 are the standard full-size keys (W3C `KeyboardEvent.code` names, matching
//! the upstream pack configs), followed by F13-F24, international/legacy keys and media keys.

use std::sync::OnceLock;

pub const KEY_COUNT: usize = 127;

#[derive(Clone, Copy, Debug)]
pub struct KeyDef {
    pub id: u16,
    pub code: &'static str,
    pub scan: u8,
    pub e0: bool,
    pub e1: bool,
    pub vk: u16,
}

#[derive(Clone, Copy)]
struct KeyMeta {
    scan: u8,
    flags: u8,
    vk: u16,
}

const F_E0: u8 = 1;
const F_E1: u8 = 2;

const fn km(scan: u8, flags: u8, vk: u16) -> KeyMeta {
    KeyMeta { scan, flags, vk }
}

/// Metadata in registry order (must match `config/keys.txt`).
static META: [KeyMeta; KEY_COUNT] = [
    // Escape, F1..F12
    km(0x01, 0, 0x1B),
    km(0x3B, 0, 0x70),
    km(0x3C, 0, 0x71),
    km(0x3D, 0, 0x72),
    km(0x3E, 0, 0x73),
    km(0x3F, 0, 0x74),
    km(0x40, 0, 0x75),
    km(0x41, 0, 0x76),
    km(0x42, 0, 0x77),
    km(0x43, 0, 0x78),
    km(0x44, 0, 0x79),
    km(0x57, 0, 0x7A),
    km(0x58, 0, 0x7B),
    // Backquote, Digit1..Digit0, Minus, Equal, Backspace
    km(0x29, 0, 0xC0),
    km(0x02, 0, 0x31),
    km(0x03, 0, 0x32),
    km(0x04, 0, 0x33),
    km(0x05, 0, 0x34),
    km(0x06, 0, 0x35),
    km(0x07, 0, 0x36),
    km(0x08, 0, 0x37),
    km(0x09, 0, 0x38),
    km(0x0A, 0, 0x39),
    km(0x0B, 0, 0x30),
    km(0x0C, 0, 0xBD),
    km(0x0D, 0, 0xBB),
    km(0x0E, 0, 0x08),
    // Tab, QWERTYUIOP, brackets, backslash
    km(0x0F, 0, 0x09),
    km(0x10, 0, 0x51),
    km(0x11, 0, 0x57),
    km(0x12, 0, 0x45),
    km(0x13, 0, 0x52),
    km(0x14, 0, 0x54),
    km(0x15, 0, 0x59),
    km(0x16, 0, 0x55),
    km(0x17, 0, 0x49),
    km(0x18, 0, 0x4F),
    km(0x19, 0, 0x50),
    km(0x1A, 0, 0xDB),
    km(0x1B, 0, 0xDD),
    km(0x2B, 0, 0xDC),
    // CapsLock, ASDFGHJKL, ; ' Enter
    km(0x3A, 0, 0x14),
    km(0x1E, 0, 0x41),
    km(0x1F, 0, 0x53),
    km(0x20, 0, 0x44),
    km(0x21, 0, 0x46),
    km(0x22, 0, 0x47),
    km(0x23, 0, 0x48),
    km(0x24, 0, 0x4A),
    km(0x25, 0, 0x4B),
    km(0x26, 0, 0x4C),
    km(0x27, 0, 0xBA),
    km(0x28, 0, 0xDE),
    km(0x1C, 0, 0x0D),
    // ShiftLeft, ZXCVBNM, , . / ShiftRight
    km(0x2A, 0, 0xA0),
    km(0x2C, 0, 0x5A),
    km(0x2D, 0, 0x58),
    km(0x2E, 0, 0x43),
    km(0x2F, 0, 0x56),
    km(0x30, 0, 0x42),
    km(0x31, 0, 0x4E),
    km(0x32, 0, 0x4D),
    km(0x33, 0, 0xBC),
    km(0x34, 0, 0xBE),
    km(0x35, 0, 0xBF),
    km(0x36, 0, 0xA1),
    // Bottom row
    km(0x1D, 0, 0xA2),      // ControlLeft
    km(0x5B, F_E0, 0x5B),   // MetaLeft
    km(0x38, 0, 0xA4),      // AltLeft
    km(0x39, 0, 0x20),      // Space
    km(0x38, F_E0, 0xA5),   // AltRight
    km(0x5C, F_E0, 0x5C),   // MetaRight
    km(0x5D, F_E0, 0x5D),   // ContextMenu
    km(0x1D, F_E0, 0xA3),   // ControlRight
    // PrintScreen, ScrollLock, Pause
    km(0x37, F_E0, 0x2C),
    km(0x46, 0, 0x91),
    km(0x45, F_E1, 0x13),
    // Navigation
    km(0x52, F_E0, 0x2D), // Insert
    km(0x47, F_E0, 0x24), // Home
    km(0x49, F_E0, 0x21), // PageUp
    km(0x53, F_E0, 0x2E), // Delete
    km(0x4F, F_E0, 0x23), // End
    km(0x51, F_E0, 0x22), // PageDown
    // Arrows
    km(0x48, F_E0, 0x26),
    km(0x50, F_E0, 0x28),
    km(0x4B, F_E0, 0x25),
    km(0x4D, F_E0, 0x27),
    // Numpad
    km(0x45, 0, 0x90),     // NumLock
    km(0x35, F_E0, 0x6F),  // NumpadDivide
    km(0x37, 0, 0x6A),     // NumpadMultiply
    km(0x4A, 0, 0x6D),     // NumpadSubtract
    km(0x47, 0, 0x67),     // Numpad7
    km(0x48, 0, 0x68),     // Numpad8
    km(0x49, 0, 0x69),     // Numpad9
    km(0x4E, 0, 0x6B),     // NumpadAdd
    km(0x4B, 0, 0x64),     // Numpad4
    km(0x4C, 0, 0x65),     // Numpad5
    km(0x4D, 0, 0x66),     // Numpad6
    km(0x4F, 0, 0x61),     // Numpad1
    km(0x50, 0, 0x62),     // Numpad2
    km(0x51, 0, 0x63),     // Numpad3
    km(0x1C, F_E0, 0x0D),  // NumpadEnter
    km(0x52, 0, 0x60),     // Numpad0
    km(0x53, 0, 0x6E),     // NumpadDecimal
    // Extended function keys F13..F24
    km(0x64, 0, 0x7C),
    km(0x65, 0, 0x7D),
    km(0x66, 0, 0x7E),
    km(0x67, 0, 0x7F),
    km(0x68, 0, 0x80),
    km(0x69, 0, 0x81),
    km(0x6A, 0, 0x82),
    km(0x6B, 0, 0x83),
    km(0x6C, 0, 0x84),
    km(0x6D, 0, 0x85),
    km(0x6E, 0, 0x86),
    km(0x76, 0, 0x87),
    // International / legacy
    km(0x56, 0, 0xE2), // IntlBackslash
    km(0x73, 0, 0xE1), // IntlRo
    km(0x7D, 0, 0x00), // IntlYen (scan-code only)
    km(0x59, 0, 0x92), // NumpadEqual
    // Media keys (virtual-key lookup; HID reports vary by keyboard)
    km(0x00, 0, 0xAD), // AudioVolumeMute
    km(0x00, 0, 0xAE), // AudioVolumeDown
    km(0x00, 0, 0xAF), // AudioVolumeUp
    km(0x00, 0, 0xB0), // MediaTrackNext
    km(0x00, 0, 0xB1), // MediaTrackPrevious
    km(0x00, 0, 0xB2), // MediaTrackStop
    km(0x00, 0, 0xB3), // MediaPlayPause
];

struct Registry {
    defs: Vec<KeyDef>,
    /// Direct base (no E0/E1) scan-code table.
    base: [i16; 256],
    /// E0-prefixed scan-code table.
    e0: [i16; 256],
    /// Virtual-key fallback table.
    vk: [i16; 256],
    /// Registry ID of the E1-prefixed Pause key (it shares scan 0x45 with NumLock).
    pause: i16,
}

static REGISTRY: OnceLock<Registry> = OnceLock::new();

fn registry() -> &'static Registry {
    REGISTRY.get_or_init(|| {
        let codes: Vec<&'static str> = include_str!("../config/keys.txt")
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(|l| &*Box::leak(l.to_string().into_boxed_str()))
            .collect();
        assert_eq!(codes.len(), KEY_COUNT, "config/keys.txt must list {KEY_COUNT} keys");
        let mut defs = Vec::with_capacity(KEY_COUNT);
        let mut base = [-1i16; 256];
        let mut e0 = [-1i16; 256];
        let mut vk = [-1i16; 256];
        let mut pause = -1i16;
        for (i, code) in codes.into_iter().enumerate() {
            let m = META[i];
            defs.push(KeyDef {
                id: i as u16,
                code,
                scan: m.scan,
                e0: m.flags & F_E0 != 0,
                e1: m.flags & F_E1 != 0,
                vk: m.vk,
            });
            if m.scan != 0 {
                if m.flags & F_E0 != 0 {
                    e0[m.scan as usize] = i as i16;
                } else if m.flags & F_E1 != 0 {
                    pause = i as i16;
                } else {
                    base[m.scan as usize] = i as i16;
                }
            }
            if m.vk != 0 {
                let slot = &mut vk[m.vk as usize];
                // First entry wins: L/R-specific keys are listed before generic fallbacks,
                // and every listed VK is unique.
                if *slot < 0 {
                    *slot = i as i16;
                }
            }
        }
        assert!(pause >= 0, "Pause key must be present in the registry");
        Registry { defs, base, e0, vk, pause }
    })
}

/// All registry keys in pack ID order.
pub fn key_defs() -> &'static [KeyDef] {
    &registry().defs
}

pub fn key_code(id: u16) -> Option<&'static str> {
    registry().defs.get(id as usize).map(|k| k.code)
}

pub fn key_def(id: u16) -> Option<&'static KeyDef> {
    registry().defs.get(id as usize)
}

/// Registry ID for a W3C code (used by the UI for keycap mapping and tests).
pub fn key_id(code: &str) -> Option<u16> {
    registry().defs.iter().find(|k| k.code == code).map(|k| k.id)
}

/// Resolve a Windows Raw Input keyboard report to a registry key ID.
/// `e1` marks the Pause key's E1 prefix; `scan` is the Set 1 make code.
pub fn lookup_raw(scan: u16, e0: bool, e1: bool, vk: u16) -> Option<u16> {
    let reg = registry();
    if e1 {
        // Pause: the only E1-prefixed key in Set 1. Its reported make code varies between
        // 0x1D and 0x45; any E1 report is Pause.
        return Some(reg.pause as u16);
    }
    if scan < 256 {
        let idx = if e0 { reg.e0[scan as usize] } else { reg.base[scan as usize] };
        if idx >= 0 {
            return Some(idx as u16);
        }
    }
    if vk != 0 && vk < 256 {
        let idx = reg.vk[vk as usize];
        if idx >= 0 {
            return Some(idx as u16);
        }
    }
    None
}

/// Linux evdev key codes (`linux/input-event-codes.h`, `KEY_*`) in registry order.
/// Used by the Linux port (evdev input devices and the XInput2 raw-event fallback, where the
/// X keycode equals the evdev code + 8).
static EVDEV_CODES: [u16; KEY_COUNT] = [
    // Escape, F1..F12
    1, 59, 60, 61, 62, 63, 64, 65, 66, 67, 68, 87, 88,
    // Backquote, Digit1..Digit0, Minus, Equal, Backspace
    41, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14,
    // Tab, QWERTYUIOP, brackets, backslash
    15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 43,
    // CapsLock, ASDFGHJKL, ; ' Enter
    58, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 40, 28,
    // ShiftLeft, ZXCVBNM, , . / ShiftRight
    42, 44, 45, 46, 47, 48, 49, 50, 51, 52, 53, 54,
    // Bottom row
    29, 125, 56, 57, 100, 126, 127, 97,
    // PrintScreen, ScrollLock, Pause
    99, 70, 119,
    // Navigation
    110, 102, 104, 111, 107, 109,
    // Arrows
    103, 108, 105, 106,
    // Numpad
    69, 98, 55, 74, 71, 72, 73, 78, 75, 76, 77, 79, 80, 81, 96, 82, 83,
    // Extended function keys F13..F24
    183, 184, 185, 186, 187, 188, 189, 190, 191, 192, 193, 194,
    // International / legacy
    86, 89, 124, 117,
    // Media keys
    113, 114, 115, 163, 165, 166, 164,
];

/// Resolve a Linux evdev `KEY_*` code (as read from `/dev/input/event*`, or as an X11 keycode
/// minus 8) to a registry key ID.
pub fn lookup_evdev(code: u16) -> Option<u16> {
    EVDEV_CODES
        .iter()
        .position(|&c| c == code)
        .map(|idx| idx as u16)
}

/// Registry evdev code for a registry key ID (0 when out of range).
pub fn evdev_code(id: u16) -> u16 {
    EVDEV_CODES.get(id as usize).copied().unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn evdev_table_covers_every_registry_key_uniquely() {
        let mut seen: HashSet<u16> = HashSet::new();
        for d in key_defs() {
            let code = evdev_code(d.id);
            assert_ne!(code, 0, "missing evdev code for {}", d.code);
            assert!(seen.insert(code), "duplicate evdev code {code} at {}", d.code);
            assert_eq!(lookup_evdev(code), Some(d.id), "evdev lookup failed for {}", d.code);
        }
        assert_eq!(seen.len(), KEY_COUNT);
        assert_eq!(lookup_evdev(0), None);
        assert_eq!(lookup_evdev(250), None);
    }

    #[test]
    fn evdev_lookup_spot_checks() {
        assert_eq!(lookup_evdev(1), key_id("Escape"));
        assert_eq!(lookup_evdev(30), key_id("KeyA"));
        assert_eq!(lookup_evdev(42), key_id("ShiftLeft"));
        assert_eq!(lookup_evdev(54), key_id("ShiftRight"));
        assert_eq!(lookup_evdev(29), key_id("ControlLeft"));
        assert_eq!(lookup_evdev(97), key_id("ControlRight"));
        assert_eq!(lookup_evdev(56), key_id("AltLeft"));
        assert_eq!(lookup_evdev(100), key_id("AltRight"));
        assert_eq!(lookup_evdev(125), key_id("MetaLeft"));
        assert_eq!(lookup_evdev(126), key_id("MetaRight"));
        assert_eq!(lookup_evdev(28), key_id("Enter"));
        assert_eq!(lookup_evdev(96), key_id("NumpadEnter"));
        assert_eq!(lookup_evdev(98), key_id("NumpadDivide"));
        assert_eq!(lookup_evdev(117), key_id("NumpadEqual"));
        assert_eq!(lookup_evdev(86), key_id("IntlBackslash"));
        assert_eq!(lookup_evdev(124), key_id("IntlYen"));
        assert_eq!(lookup_evdev(194), key_id("F24"));
        assert_eq!(lookup_evdev(113), key_id("AudioVolumeMute"));
        assert_eq!(lookup_evdev(164), key_id("MediaPlayPause"));
    }

    #[test]
    fn registry_matches_config_keys_txt_and_meta() {
        let defs: &[KeyDef] = key_defs();
        let expected: Vec<&str> = include_str!("../config/keys.txt")
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect();
        assert_eq!(defs.len(), KEY_COUNT);
        assert_eq!(expected.len(), KEY_COUNT);
        for (i, d) in defs.iter().enumerate() {
            assert_eq!(d.id as usize, i);
            assert_eq!(d.code, expected[i], "registry order drift at index {i}");
        }
        let unique: HashSet<&str> = defs.iter().map(|d| d.code).collect();
        assert_eq!(unique.len(), KEY_COUNT);
    }

    #[test]
    fn standard_104_keys_come_first_in_w3c_names() {
        for code in ["Escape", "KeyA", "Space", "Enter", "ShiftLeft", "ControlRight", "NumpadEnter", "ArrowUp", "PrintScreen", "ContextMenu"] {
            let id = key_id(code).unwrap_or_else(|| panic!("missing {code}"));
            assert!(id < 104, "{code} should be a standard key");
        }
        assert!(key_id("F13").unwrap() >= 104);
        assert!(key_id("AudioVolumeUp").unwrap() >= 104);
    }

    #[test]
    fn raw_lookup_distinguishes_left_right_and_numpad_twins() {
        assert_eq!(lookup_raw(0x1D, false, false, 0xA2), key_id("ControlLeft"));
        assert_eq!(lookup_raw(0x1D, true, false, 0xA3), key_id("ControlRight"));
        assert_eq!(lookup_raw(0x38, false, false, 0xA4), key_id("AltLeft"));
        assert_eq!(lookup_raw(0x38, true, false, 0xA5), key_id("AltRight"));
        assert_eq!(lookup_raw(0x2A, false, false, 0xA0), key_id("ShiftLeft"));
        assert_eq!(lookup_raw(0x36, false, false, 0xA1), key_id("ShiftRight"));
        assert_eq!(lookup_raw(0x1C, false, false, 0x0D), key_id("Enter"));
        assert_eq!(lookup_raw(0x1C, true, false, 0x0D), key_id("NumpadEnter"));
        assert_eq!(lookup_raw(0x35, false, false, 0xBF), key_id("Slash"));
        assert_eq!(lookup_raw(0x35, true, false, 0x6F), key_id("NumpadDivide"));
        assert_eq!(lookup_raw(0x48, false, false, 0x68), key_id("Numpad8"));
        assert_eq!(lookup_raw(0x48, true, false, 0x26), key_id("ArrowUp"));
        assert_eq!(lookup_raw(0x37, false, false, 0x6A), key_id("NumpadMultiply"));
        assert_eq!(lookup_raw(0x37, true, false, 0x2C), key_id("PrintScreen"));
        assert_eq!(lookup_raw(0x45, false, false, 0x90), key_id("NumLock"));
        assert_eq!(lookup_raw(0x45, false, true, 0x13), key_id("Pause"));
        assert_eq!(lookup_raw(0x1D, false, true, 0x13), key_id("Pause"));
        assert_eq!(lookup_raw(0x5B, true, false, 0x5B), key_id("MetaLeft"));
        assert_eq!(lookup_raw(0x5C, true, false, 0x5C), key_id("MetaRight"));
        assert_eq!(lookup_raw(0x5D, true, false, 0x5D), key_id("ContextMenu"));
    }

    #[test]
    fn every_scanned_key_round_trips_and_is_unique() {
        let mut base_seen: HashSet<u8> = HashSet::new();
        let mut e0_seen: HashSet<u8> = HashSet::new();
        for d in key_defs() {
            if d.scan == 0 || d.e1 {
                continue;
            }
            let got = lookup_raw(d.scan as u16, d.e0, false, d.vk);
            assert_eq!(got, Some(d.id), "scan lookup failed for {}", d.code);
            if d.e0 {
                assert!(e0_seen.insert(d.scan), "duplicate E0 scan {:#04x}", d.scan);
            } else {
                assert!(base_seen.insert(d.scan), "duplicate base scan {:#04x}", d.scan);
            }
        }
    }

    #[test]
    fn vk_fallback_handles_media_and_letters() {
        assert_eq!(lookup_raw(0, false, false, 216), None); // unmapped VK
        assert_eq!(lookup_raw(0x7F, false, false, 0xAD), key_id("AudioVolumeMute")); // unknown scan -> VK
        assert_eq!(lookup_raw(0x7F, false, false, 0xAF), key_id("AudioVolumeUp"));
        assert_eq!(lookup_raw(0x7F, false, false, 0xB3), key_id("MediaPlayPause"));
        assert_eq!(lookup_raw(0x1E, false, false, 0x41), key_id("KeyA"));
    }
}
