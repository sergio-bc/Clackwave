//! Linux platform constants and XDG autostart helpers (compiled as `crate::win` on Linux so the
//! shared code can keep using `win::APP_VERSION`).

use std::fs;
use std::path::{Path, PathBuf};

pub const APP_NAME: &str = "Clackwave";
pub const APP_VERSION: &str = "1.1.0";
pub const APP_ID: &str = "clackwave";

/// `$XDG_CONFIG_HOME` (when absolute) or `$HOME/.config`.
pub fn config_home() -> Option<PathBuf> {
    crate::config::xdg_config_base(
        std::env::var_os("XDG_CONFIG_HOME"),
        std::env::var_os("HOME").map(PathBuf::from),
    )
}

/// `$XDG_CONFIG_HOME/autostart/clackwave.desktop` (or `~/.config/autostart/...`).
pub fn autostart_file() -> Option<PathBuf> {
    config_home().map(|base| base.join("autostart").join("clackwave.desktop"))
}

/// Contents of the XDG autostart entry. `Exec` is quoted per the Desktop Entry spec when the
/// path contains spaces or reserved characters.
pub fn autostart_desktop_entry(exe_path: &str) -> String {
    format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=Clackwave\n\
         Comment=Mechanical keyboard sounds while you type\n\
         Exec=\"{}\" --background\n\
         Icon=clackwave\n\
         Terminal=false\n\
         Categories=Utility;AudioVideo;\n\
         X-GNOME-Autostart-enabled=true\n\
         StartupWMClass=clackwave\n",
        exe_path.replace('\\', "\\\\").replace('"', "\\\"").replace('%', "%%")
    )
}

/// Enable or disable autostart by writing/removing the per-user XDG autostart entry.
/// Returns the `.desktop` path on success.
pub fn set_autostart(enabled: bool, exe_path: &str) -> Result<PathBuf, String> {
    let path = autostart_file().ok_or_else(|| "cannot locate ~/.config (HOME is not set)".to_string())?;
    if enabled {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).map_err(|e| format!("create {}: {e}", dir.display()))?;
        }
        fs::write(&path, autostart_desktop_entry(exe_path))
            .map_err(|e| format!("write {}: {e}", path.display()))?;
    } else if path.exists() {
        fs::remove_file(&path).map_err(|e| format!("remove {}: {e}", path.display()))?;
    }
    Ok(path)
}

/// True when the autostart entry exists (settings.start_with_windows mirrors it on Linux).
pub fn autostart_exists() -> bool {
    autostart_file().map(|p| p.is_file()).unwrap_or(false)
}

#[allow(dead_code)]
pub fn data_dir_description(data_dir: &Path) -> String {
    data_dir.display().to_string()
}
