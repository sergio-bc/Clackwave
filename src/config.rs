//! Settings persistence (plain text, atomic replace) and data-directory resolution.
//!
//! Resolution order for the data directory:
//!   1. `--data-dir <path>` (testing / advanced override)
//!   2. `<exe_dir>\data` when `portable.flag` exists next to the exe (portable package)
//!   3. `%APPDATA%\Clackwave` (installed app; never deleted by uninstall)
//!
//! The settings file is `settings.ini` inside that directory.

use std::fs;
use std::path::{Path, PathBuf};

use crate::layout::Language;
use crate::packs;

pub const DEFAULT_VOLUME: u32 = 75;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    pub pack_id: String,
    pub volume: u32,
    pub muted: bool,
    pub start_with_windows: bool,
    pub close_hint_shown: bool,
    /// On-screen keyboard language: Auto (follow the default keyboard) / English / Spanish.
    pub language: Language,
    /// Total key presses heard by Clackwave, persisted coarsely (never written per key).
    pub key_presses: u64,
    /// Unix time of the last successful update check (0 = never checked).
    pub last_update_check: u64,
    /// Version the user chose to skip (empty = none).
    pub dismissed_version: String,
    /// Check for updates automatically at startup (at most once a day).
    pub auto_update_check: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            pack_id: "red".to_string(),
            volume: DEFAULT_VOLUME,
            muted: false,
            start_with_windows: false,
            close_hint_shown: false,
            language: Language::Auto,
            key_presses: 0,
            last_update_check: 0,
            dismissed_version: String::new(),
            auto_update_check: true,
        }
    }
}

impl Settings {
    pub fn pack_index(&self) -> usize {
        packs::pack_index_by_id(&self.pack_id).unwrap_or_else(packs::default_pack_index)
    }
}

/// Linux base configuration directory: `$XDG_CONFIG_HOME` when it is an absolute path, else
/// `$HOME/.config`. Returns None when neither is available (then the data dir falls back next
/// to the executable).
pub fn xdg_config_base(xdg_config_home: Option<std::ffi::OsString>, home: Option<PathBuf>) -> Option<PathBuf> {
    if let Some(x) = xdg_config_home {
        let p = PathBuf::from(x);
        if p.is_absolute() {
            return Some(p);
        }
    }
    home.map(|h| h.join(".config"))
}

pub fn resolve_data_dir(exe_dir: &Path, cli_override: Option<&Path>, appdata: Option<&Path>) -> PathBuf {
    if let Some(dir) = cli_override {
        return dir.to_path_buf();
    }
    if exe_dir.join("portable.flag").is_file() {
        return exe_dir.join("data");
    }
    if let Some(appdata) = appdata {
        return appdata.join("Clackwave");
    }
    exe_dir.join("data")
}

pub fn settings_path(data_dir: &Path) -> PathBuf {
    data_dir.join("settings.ini")
}

pub fn parse_settings(text: &str) -> Settings {
    let mut s = Settings::default();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') || line.starts_with('[') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else { continue };
        let key = key.trim();
        let value = value.trim().trim_matches('"');
        match key {
            "pack" => {
                if packs::pack_index_by_id(value).is_some() {
                    s.pack_id = value.to_string();
                }
            }
            "volume" => {
                if let Ok(v) = value.parse::<u32>() {
                    s.volume = v.min(100);
                }
            }
            "muted" => s.muted = parse_bool(value, s.muted),
            "start_with_windows" => s.start_with_windows = parse_bool(value, s.start_with_windows),
            "close_hint_shown" => s.close_hint_shown = parse_bool(value, s.close_hint_shown),
            "language" => {
                if let Some(lang) = Language::parse(value) {
                    s.language = lang;
                }
            }
            "key_presses" => {
                if let Ok(v) = value.parse::<u64>() {
                    s.key_presses = v;
                }
            }
            "last_update_check" => {
                if let Ok(v) = value.parse::<u64>() {
                    s.last_update_check = v;
                }
            }
            "dismissed_version" => s.dismissed_version = value.to_string(),
            "auto_update_check" => s.auto_update_check = parse_bool(value, s.auto_update_check),
            _ => {}
        }
    }
    if packs::pack_index_by_id(&s.pack_id).is_none() {
        s.pack_id = Settings::default().pack_id;
    }
    s
}

fn parse_bool(value: &str, fallback: bool) -> bool {
    match value.to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => true,
        "0" | "false" | "no" | "off" => false,
        _ => fallback,
    }
}

pub fn format_settings(s: &Settings) -> String {
    format!(
        "# Clackwave settings (plain text; safe to edit while the app is closed)\nversion=1\npack={}\nvolume={}\nmuted={}\nstart_with_windows={}\nclose_hint_shown={}\nlanguage={}\nkey_presses={}\nlast_update_check={}\ndismissed_version={}\nauto_update_check={}\n",
        s.pack_id,
        s.volume.min(100),
        s.muted as u8,
        s.start_with_windows as u8,
        s.close_hint_shown as u8,
        s.language.as_setting(),
        s.key_presses,
        s.last_update_check,
        s.dismissed_version,
        s.auto_update_check as u8
    )
}

pub fn load_settings(data_dir: &Path) -> Settings {
    match fs::read_to_string(settings_path(data_dir)) {
        Ok(text) => parse_settings(&text),
        Err(_) => Settings::default(),
    }
}

pub fn save_settings(data_dir: &Path, settings: &Settings) -> Result<(), String> {
    fs::create_dir_all(data_dir).map_err(|e| format!("create {}: {e}", data_dir.display()))?;
    let path = settings_path(data_dir);
    let tmp = data_dir.join("settings.ini.tmp");
    fs::write(&tmp, format_settings(settings)).map_err(|e| format!("write {}: {e}", tmp.display()))?;
    if let Err(first_err) = fs::rename(&tmp, &path) {
        // Extremely defensive fallback for filesystems where replace-rename is refused.
        let _ = fs::remove_file(&path);
        fs::rename(&tmp, &path).map_err(|e| format!("replace {}: {e} (first attempt: {first_err})", path.display()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_red_switch_at_75_percent_unmuted() {
        let s = Settings::default();
        assert_eq!(s.pack_id, "red");
        assert_eq!(s.volume, 75);
        assert!(!s.muted);
        assert!(!s.start_with_windows);
        assert!(s.auto_update_check);
        assert_eq!(s.key_presses, 0);
        assert_eq!(s.pack_index(), packs::default_pack_index());
    }

    #[test]
    fn parse_format_round_trip() {
        let s = Settings {
            pack_id: "blue".into(),
            volume: 42,
            muted: true,
            start_with_windows: true,
            close_hint_shown: true,
            language: Language::Spanish,
            key_presses: 1234,
            last_update_check: 1_700_000_000,
            dismissed_version: "1.2.0".into(),
            auto_update_check: false,
        };
        assert!(format_settings(&s).contains("\nlanguage=spanish\n"));
        assert_eq!(parse_settings("version=1\nlanguage=en\n").language, Language::English);
        assert_eq!(parse_settings("language=bogus\n").language, Language::Auto);
        assert_eq!(parse_settings("volume=50\n").language, Language::Auto);
        let text = format_settings(&s);
        assert_eq!(parse_settings(&text), s);
        assert_eq!(parse_settings(&format_settings(&Settings::default())), Settings::default());
    }

    #[test]
    fn auto_update_check_defaults_on_and_parses_bools() {
        assert!(Settings::default().auto_update_check);
        assert!(parse_settings("").auto_update_check);
        // Unknown values keep the previous (default) value.
        assert!(parse_settings("auto_update_check=maybe\n").auto_update_check);
        assert!(!parse_settings("auto_update_check=0\n").auto_update_check);
        assert!(!parse_settings("auto_update_check=off\n").auto_update_check);
        assert!(parse_settings("auto_update_check=yes\n").auto_update_check);
        assert!(format_settings(&Settings::default()).contains("\nauto_update_check=1\n"));
    }

    #[test]
    fn invalid_values_fall_back_without_panicking() {
        let s = parse_settings("version=1\npack=does-not-exist\nvolume=999\nmuted=maybe\nnonsense\nvolume = 55\n");
        assert_eq!(s.pack_id, "red");
        assert_eq!(s.volume, 55);
        assert!(!s.muted);
        let s2 = parse_settings("pack=crystal\nvolume=0\nmuted=yes\n# comment\n");
        assert_eq!(s2.pack_id, "crystal");
        assert_eq!(s2.volume, 0);
        assert!(s2.muted);
    }

    #[test]
    fn xdg_base_prefers_absolute_config_home_then_home_dot_config() {
        let home = PathBuf::from(if cfg!(windows) { "C:\\Users\\tester" } else { "/home/tester" });
        let abs = if cfg!(windows) { "C:\\custom\\cfg" } else { "/custom/cfg" };
        assert_eq!(
            xdg_config_base(Some(std::ffi::OsString::from(abs)), Some(home.clone())),
            Some(PathBuf::from(abs))
        );
        // Relative or empty XDG_CONFIG_HOME is ignored per the XDG base directory spec.
        assert_eq!(
            xdg_config_base(Some(std::ffi::OsString::from("relative/dir")), Some(home.clone())),
            Some(home.join(".config"))
        );
        assert_eq!(
            xdg_config_base(Some(std::ffi::OsString::new()), Some(home.clone())),
            Some(home.join(".config"))
        );
        assert_eq!(xdg_config_base(None, Some(home.clone())), Some(home.join(".config")));
        assert_eq!(xdg_config_base(None, None), None);
    }

    #[test]
    fn data_dir_resolution_priority() {
        let exe = Path::new("D:/Apps/Clackwave");
        let cli = Path::new("D:/CustomData");
        let appdata = Path::new("D:/Roaming");
        // CLI override wins even in a portable folder.
        assert_eq!(resolve_data_dir(exe, Some(cli), Some(appdata)), cli.to_path_buf());
        // Without a portable flag, installed mode uses AppData.
        assert_eq!(resolve_data_dir(exe, None, Some(appdata)), appdata.join("Clackwave"));
        // Without AppData, fall back next to the exe.
        assert_eq!(resolve_data_dir(exe, None, None), exe.join("data"));
    }

    #[test]
    fn portable_flag_chooses_exe_local_data_dir() {
        let base = std::env::temp_dir().join(format!("clackwave-config-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let exe = base.join("app");
        fs::create_dir_all(&exe).unwrap();
        fs::write(exe.join("portable.flag"), "portable").unwrap();
        let appdata = base.join("roaming");
        assert_eq!(resolve_data_dir(&exe, None, Some(&appdata)), exe.join("data"));
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn save_load_round_trip_and_overwrite() {
        let base = std::env::temp_dir().join(format!("clackwave-settings-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let s = Settings { pack_id: "topre".into(), volume: 88, muted: true, start_with_windows: false, close_hint_shown: true, language: Language::English, key_presses: 42, last_update_check: 0, dismissed_version: String::new(), auto_update_check: true };
        save_settings(&base, &s).unwrap();
        assert_eq!(load_settings(&base), s);
        // Second save replaces the existing file and leaves no temp file behind.
        let s2 = Settings { pack_id: "black".into(), volume: 10, muted: false, start_with_windows: true, close_hint_shown: false, language: Language::Auto, key_presses: 7, last_update_check: 123, dismissed_version: "1.0.0".into(), auto_update_check: false };
        save_settings(&base, &s2).unwrap();
        assert_eq!(load_settings(&base), s2);
        assert!(!base.join("settings.ini.tmp").exists());
        let _ = fs::remove_dir_all(&base);
    }
}
