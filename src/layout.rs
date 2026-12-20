//! Keyboard language / layout support.
//!
//! Physical key sounds are keyed by hardware key codes, so the same switch recording plays no
//! matter which layout is active. The layout setting controls the on-screen keyboard rows and
//! legends, and can follow the user's default keyboard automatically.

use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

/// User-selectable language setting (stored in `settings.ini` as `language=`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    /// Follow the operating system's default keyboard layout (Spanish -> Spanish, else English).
    Auto,
    English,
    Spanish,
}

impl Default for Language {
    fn default() -> Self {
        Language::Auto
    }
}

impl Language {
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "auto" | "system" | "default" | "detect" => Some(Language::Auto),
            "english" | "en" | "en-us" | "en_gb" | "us" | "ingles" | "inglés" => Some(Language::English),
            "spanish" | "es" | "es-es" | "es_es" | "español" | "espanol" | "castellano" => Some(Language::Spanish),
            _ => None,
        }
    }

    /// Canonical value written to `settings.ini`.
    pub fn as_setting(self) -> &'static str {
        match self {
            Language::Auto => "auto",
            Language::English => "english",
            Language::Spanish => "spanish",
        }
    }

    /// Short button label shown in the language selector.
    pub fn button_label(self) -> &'static str {
        match self {
            Language::Auto => "Auto",
            Language::English => "English",
            Language::Spanish => "Español",
        }
    }

    /// Resolve this setting to the concrete on-screen keyboard layout.
    pub fn resolve(self) -> KeyboardLayout {
        match self {
            Language::English => KeyboardLayout::EnglishUs,
            Language::Spanish => KeyboardLayout::Spanish,
            Language::Auto => {
                if default_keyboard_is_spanish() {
                    KeyboardLayout::Spanish
                } else {
                    KeyboardLayout::EnglishUs
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyboardLayout {
    EnglishUs,
    Spanish,
}

impl KeyboardLayout {
    pub fn name(self) -> &'static str {
        match self {
            KeyboardLayout::EnglishUs => "English (US)",
            KeyboardLayout::Spanish => "Español (ES)",
        }
    }
}

/// Detected-layout override supplied by the Linux UI after reading the X server's
/// `_XKB_RULES_NAMES` property: 0 = not supplied, 1 = English, 2 = Spanish.
static DETECTED_OVERRIDE: AtomicU8 = AtomicU8::new(0);
static DETECTED_SPANISH: OnceLock<bool> = OnceLock::new();

/// Linux UI calls this once at startup with the XKB default layout when the X server exposes
/// `_XKB_RULES_NAMES`. Must be called before the first `resolve()`/`default_keyboard_is_spanish()`.
pub fn set_detected_xkb_layout(is_spanish: bool) {
    if DETECTED_SPANISH.get().is_none() {
        DETECTED_OVERRIDE.store(if is_spanish { 2 } else { 1 }, Ordering::Relaxed);
    }
}

/// Detect whether the operating system's default keyboard layout is Spanish (cached).
pub fn default_keyboard_is_spanish() -> bool {
    *DETECTED_SPANISH.get_or_init(|| {
        let ov = DETECTED_OVERRIDE.load(Ordering::Relaxed);
        if ov != 0 {
            return ov == 2;
        }
        platform_default_keyboard_is_spanish()
    })
}

/// Pure test helper: XKB `_XKB_RULES_NAMES` property bytes -> whether the default (first) layout
/// is `es` (returns None when the property has no layout field).
pub fn xkb_rules_names_is_spanish(value: &[u8]) -> Option<bool> {
    let names: Vec<&[u8]> = value.split(|&b| b == 0).collect();
    let layout_field = names.get(2)?;
    if layout_field.is_empty() {
        return Some(false);
    }
    let text = String::from_utf8_lossy(layout_field);
    let first = text.split(',').map(str::trim).find(|s| !s.is_empty()).unwrap_or("");
    let base = first.split(['-', '+', ':']).next().unwrap_or(first);
    Some(base.eq_ignore_ascii_case("es"))
}

/// Windows detection: `SystemParametersInfoW(SPI_GETDEFAULTINPUTLANG)` returns the user's default
/// input language HKL. The low word is the LANGID; primary language 0x0A is Spanish (all
/// Spanish variants: es-ES, es-MX, es-AR, ...). Falls back to `HKCU\Keyboard Layout\Preload\1`,
/// then to the calling thread's active layout.
#[cfg(windows)]
fn platform_default_keyboard_is_spanish() -> bool {
    use core::ffi::c_void;
    use std::ptr;

    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, REG_SZ,
    };
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetKeyboardLayout, HKL};
    use windows_sys::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETDEFAULTINPUTLANG};

    const LANG_SPANISH: u32 = 0x0A;
    const PRIMARY_LANG_MASK: u32 = 0x3FF;

    fn hkl_is_spanish(hkl: HKL) -> bool {
        // HKL: low word = LANGID, high word = device handle.
        let langid = hkl as usize as u32 & 0xFFFF;
        langid & PRIMARY_LANG_MASK == LANG_SPANISH
    }

    // 1) The user's default input language (authoritative when the call succeeds).
    let mut hkl: HKL = ptr::null_mut();
    let ok = unsafe {
        SystemParametersInfoW(SPI_GETDEFAULTINPUTLANG, 0, &mut hkl as *mut HKL as *mut c_void, 0)
    };
    if ok != 0 {
        return hkl_is_spanish(hkl);
    }

    // 2) Registry fallback: HKCU\Keyboard Layout\Preload value "1" is the default HKL hex string.
    unsafe {
        let subkey: Vec<u16> = "Keyboard Layout\\Preload\0".encode_utf16().collect();
        let value_name: Vec<u16> = "1\0".encode_utf16().collect();
        let mut key: HKEY = ptr::null_mut();
        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut key) == 0 {
            let mut buf = [0u16; 32];
            let mut len = (buf.len() * 2) as u32;
            let mut ty: u32 = 0;
            let rc = RegQueryValueExW(
                key,
                value_name.as_ptr(),
                ptr::null(),
                &mut ty,
                buf.as_mut_ptr() as *mut u8,
                &mut len,
            );
            RegCloseKey(key);
            if rc == 0 && ty == REG_SZ {
                let n = (len as usize / 2).saturating_sub(1).min(buf.len());
                let text = String::from_utf16_lossy(&buf[..n]);
                if let Ok(hkl_val) = u32::from_str_radix(text.trim(), 16) {
                    return (hkl_val & 0xFFFF) & PRIMARY_LANG_MASK == LANG_SPANISH;
                }
            }
        }
    }

    // 3) Last resort: this thread's active layout.
    hkl_is_spanish(unsafe { GetKeyboardLayout(0) })
}

#[cfg(target_os = "linux")]
fn platform_default_keyboard_is_spanish() -> bool {
    linux_env_is_spanish(
        std::env::var("XKB_DEFAULT_LAYOUT").ok().as_deref(),
        std::env::var("LC_ALL").ok().as_deref(),
        std::env::var("LC_CTYPE").ok().as_deref(),
        std::env::var("LANG").ok().as_deref(),
    )
}

/// Linux environment fallback (pure, unit-testable): XKB_DEFAULT_LAYOUT's first layout starting
/// with `es`, otherwise the effective locale beginning with `es`.
pub fn linux_env_is_spanish(
    xkb_layout: Option<&str>,
    lc_all: Option<&str>,
    lc_ctype: Option<&str>,
    lang: Option<&str>,
) -> bool {
    if let Some(layouts) = xkb_layout {
        if let Some(first) = layouts.split(',').map(str::trim).find(|s| !s.is_empty()) {
            let base = first.split(['-', '+', ':']).next().unwrap_or(first);
            return base.eq_ignore_ascii_case("es");
        }
    }
    let locale = [lc_all, lc_ctype, lang]
        .into_iter()
        .flatten()
        .map(str::trim)
        .find(|s| !s.is_empty());
    match locale {
        Some(loc) => {
            let lower = loc.to_ascii_lowercase();
            lower == "es" || lower.starts_with("es_") || lower.starts_with("es.") || lower.starts_with("es@")
        }
        None => false,
    }
}

/// Keycap label for a W3C/registry key code in the given layout.
pub fn keycap_label(layout: KeyboardLayout, code: &str) -> &'static str {
    match layout {
        KeyboardLayout::EnglishUs => english_label(code).unwrap_or(""),
        KeyboardLayout::Spanish => spanish_label(code).unwrap_or(""),
    }
}

/// True for multi-letter/word key labels (drawn with the smaller word font on Windows).
pub fn is_word_label(label: &str) -> bool {
    matches!(
        label,
        "Esc" | "Tab" | "Caps" | "Shift" | "Ctrl" | "Win" | "Alt" | "AltGr" | "Menu" | "Bksp" | "Del"
            | "Enter" | "Space" | "PgUp" | "PgDn" | "Intro" | "Supr" | "Mayús" | "Bloq Mayús" | "Retroceso"
            | "Espacio" | "Menú" | "Re Pág" | "Av Pág"
    )
}

fn english_label(code: &str) -> Option<&'static str> {
    Some(match code {
        "Escape" => "Esc",
        "Digit1" => "1",
        "Digit2" => "2",
        "Digit3" => "3",
        "Digit4" => "4",
        "Digit5" => "5",
        "Digit6" => "6",
        "Digit7" => "7",
        "Digit8" => "8",
        "Digit9" => "9",
        "Digit0" => "0",
        "Minus" => "-",
        "Equal" => "=",
        "Backspace" => "Bksp",
        "Delete" => "Del",
        "Tab" => "Tab",
        "KeyQ" => "Q",
        "KeyW" => "W",
        "KeyE" => "E",
        "KeyR" => "R",
        "KeyT" => "T",
        "KeyY" => "Y",
        "KeyU" => "U",
        "KeyI" => "I",
        "KeyO" => "O",
        "KeyP" => "P",
        "BracketLeft" => "[",
        "BracketRight" => "]",
        "Backslash" => "\\",
        "PageUp" => "PgUp",
        "CapsLock" => "Caps",
        "KeyA" => "A",
        "KeyS" => "S",
        "KeyD" => "D",
        "KeyF" => "F",
        "KeyG" => "G",
        "KeyH" => "H",
        "KeyJ" => "J",
        "KeyK" => "K",
        "KeyL" => "L",
        "Semicolon" => ";",
        "Quote" => "'",
        "Enter" => "Enter",
        "PageDown" => "PgDn",
        "ShiftLeft" | "ShiftRight" => "Shift",
        "IntlBackslash" => "< >",
        "KeyZ" => "Z",
        "KeyX" => "X",
        "KeyC" => "C",
        "KeyV" => "V",
        "KeyB" => "B",
        "KeyN" => "N",
        "KeyM" => "M",
        "Comma" => ",",
        "Period" => ".",
        "Slash" => "/",
        "ArrowUp" => "↑",
        "ControlLeft" | "ControlRight" => "Ctrl",
        "MetaLeft" | "MetaRight" => "Win",
        "AltLeft" => "Alt",
        "Space" => "Space",
        "AltRight" => "Alt",
        "ContextMenu" => "Menu",
        "ArrowLeft" => "←",
        "ArrowDown" => "↓",
        "ArrowRight" => "→",
        _ => return None,
    })
}

/// Spanish (Spain, ISO) keycap labels, cross-checked against Windows KBDSP (0000040A) and XKB
/// `es(basic)` from xkeyboard-config 2.44. Base legend first, Shift legend second where printed;
/// dead keys are shown as `´ ¨` and `` ` ^ ``.
fn spanish_label(code: &str) -> Option<&'static str> {
    Some(match code {
        "Escape" => "Esc",
        "Digit1" => "1",
        "Digit2" => "2",
        "Digit3" => "3",
        "Digit4" => "4",
        "Digit5" => "5",
        "Digit6" => "6",
        "Digit7" => "7",
        "Digit8" => "8",
        "Digit9" => "9",
        "Digit0" => "0",
        "Minus" => "' ?",
        "Equal" => "¡ ¿",
        "Backspace" => "Bksp",
        "Delete" => "Del",
        "Tab" => "Tab",
        "KeyQ" => "Q",
        "KeyW" => "W",
        "KeyE" => "E",
        "KeyR" => "R",
        "KeyT" => "T",
        "KeyY" => "Y",
        "KeyU" => "U",
        "KeyI" => "I",
        "KeyO" => "O",
        "KeyP" => "P",
        "BracketLeft" => "` ^",
        "BracketRight" => "+ *",
        "Backslash" => "Ç",
        "PageUp" => "PgUp",
        "CapsLock" => "Caps",
        "KeyA" => "A",
        "KeyS" => "S",
        "KeyD" => "D",
        "KeyF" => "F",
        "KeyG" => "G",
        "KeyH" => "H",
        "KeyJ" => "J",
        "KeyK" => "K",
        "KeyL" => "L",
        "Semicolon" => "Ñ",
        "Quote" => "´ ¨",
        "Enter" => "Enter",
        "PageDown" => "PgDn",
        "ShiftLeft" | "ShiftRight" => "Shift",
        "IntlBackslash" => "< >",
        "KeyZ" => "Z",
        "KeyX" => "X",
        "KeyC" => "C",
        "KeyV" => "V",
        "KeyB" => "B",
        "KeyN" => "N",
        "KeyM" => "M",
        "Comma" => ", ;",
        "Period" => ". :",
        "Slash" => "- _",
        "ArrowUp" => "↑",
        "ControlLeft" | "ControlRight" => "Ctrl",
        "MetaLeft" | "MetaRight" => "Win",
        "AltLeft" => "Alt",
        "Space" => "Space",
        "AltRight" => "AltGr",
        "ContextMenu" => "Menu",
        "ArrowLeft" => "←",
        "ArrowDown" => "↓",
        "ArrowRight" => "→",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_parse_and_setting_round_trip() {
        for (text, want) in [
            ("auto", Language::Auto),
            ("English", Language::English),
            ("en", Language::English),
            ("spanish", Language::Spanish),
            ("ES", Language::Spanish),
            ("español", Language::Spanish),
        ] {
            assert_eq!(Language::parse(text), Some(want), "parse {text}");
        }
        assert_eq!(Language::parse("klingon"), None);
        assert_eq!(Language::Auto.as_setting(), "auto");
        assert_eq!(Language::English.as_setting(), "english");
        assert_eq!(Language::Spanish.as_setting(), "spanish");
        assert_eq!(Language::Spanish.resolve(), KeyboardLayout::Spanish);
        assert_eq!(Language::English.resolve(), KeyboardLayout::EnglishUs);
    }

    #[test]
    fn linux_env_detection_heuristics() {
        assert!(linux_env_is_spanish(Some("es"), None, None, None));
        assert!(linux_env_is_spanish(Some("es,us"), None, None, None));
        assert!(!linux_env_is_spanish(Some("us,es"), None, None, None));
        assert!(linux_env_is_spanish(None, None, None, Some("es_ES.UTF-8")));
        assert!(linux_env_is_spanish(None, None, Some("es_AR.UTF-8"), Some("en_US.UTF-8")));
        assert!(!linux_env_is_spanish(None, None, Some("en_US.UTF-8"), Some("es_ES.UTF-8")));
        assert!(!linux_env_is_spanish(None, None, None, Some("en_US.UTF-8")));
        assert!(!linux_env_is_spanish(None, None, None, None));
    }

    #[test]
    fn xkb_rules_names_parsing() {
        // rules \0 model \0 layout \0 variant \0 options \0
        let es = b"evdev\0pc105\0es,us\0\0\0";
        assert_eq!(xkb_rules_names_is_spanish(es), Some(true));
        let us = b"evdev\0pc105\0us\0\0\0";
        assert_eq!(xkb_rules_names_is_spanish(us), Some(false));
        assert_eq!(xkb_rules_names_is_spanish(b"evdev\0pc105"), None);
        assert_eq!(xkb_rules_names_is_spanish(b"evdev\0pc105\0\0\0"), Some(false));
    }

    #[test]
    fn english_and_spanish_labels_differ_where_expected() {
        let en = |c| keycap_label(KeyboardLayout::EnglishUs, c);
        let es = |c| keycap_label(KeyboardLayout::Spanish, c);
        assert_eq!(en("Semicolon"), ";");
        assert_eq!(es("Semicolon"), "Ñ");
        assert_eq!(es("Quote"), "´ ¨");
        assert_eq!(en("Backslash"), "\\");
        assert_eq!(es("Backslash"), "Ç");
        assert_eq!(es("Equal"), "¡ ¿");
        assert_eq!(es("Minus"), "' ?");
        assert_eq!(es("BracketLeft"), "` ^");
        assert_eq!(es("BracketRight"), "+ *");
        assert_eq!(es("Comma"), ", ;");
        assert_eq!(es("Period"), ". :");
        assert_eq!(es("Slash"), "- _");
        assert_eq!(es("IntlBackslash"), "< >");
        assert_eq!(es("AltRight"), "AltGr");
        assert_eq!(en("AltRight"), "Alt");
        assert_eq!(es("KeyA"), "A");
        assert_eq!(es("Space"), "Space");
        assert!(is_word_label(es("AltRight")));
        assert!(!is_word_label(es("Ñ")));
        assert!(es("BracketLeft").is_ascii());
    }
}
