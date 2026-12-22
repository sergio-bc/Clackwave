//! Shared Win32 constants and small helpers.

use std::ptr;
use std::sync::atomic::{AtomicU32, Ordering};

use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_SET_VALUE, REG_SZ, RegCloseKey,
    RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegSetValueExW,
};
use windows_sys::Win32::UI::Shell::ShellExecuteW;

pub const APP_NAME: &str = "Clackwave";
pub const APP_VERSION: &str = "1.2.1";
pub const WINDOW_CLASS: &str = "ClackwaveMainWindow";
pub const WINDOW_TITLE: &str = "Clackwave — Mechanical keyboard sounds";
pub const RAW_INPUT_CLASS: &str = "ClackwaveRawInputSink";

// Private window messages (WM_APP = 0x8000).
pub const WM_APP_KEY: u32 = 0x8000 + 10;
pub const WM_APP_HOTKEY: u32 = 0x8000 + 11;
pub const WM_APP_SHOW: u32 = 0x8000 + 12;
pub const WM_APP_TRAY: u32 = 0x8000 + 13;
pub const WM_APP_TRAY_CMD: u32 = 0x8000 + 14;
/// Posted by updater worker threads after they change the shared update state.
pub const WM_APP_UPDATE: u32 = 0x8000 + 15;

// Tray menu command IDs.
pub const CMD_TRAY_OPEN: u32 = 101;
pub const CMD_TRAY_TOGGLE_SOUND: u32 = 102;
pub const CMD_TRAY_QUIT: u32 = 103;

/// Process-wide registered message id for "show the running window".
pub fn show_message_id() -> u32 {
    static ID: AtomicU32 = AtomicU32::new(0);
    let id = ID.load(Ordering::Relaxed);
    if id != 0 {
        return id;
    }
    let registered = unsafe { windows_sys::Win32::UI::WindowsAndMessaging::RegisterWindowMessageW(wide("ClackwaveShowWindow").as_ptr()) };
    let id = if registered != 0 { registered } else { WM_APP_SHOW };
    ID.store(id, Ordering::Relaxed);
    id
}

/// NUL-terminated UTF-16 encoding for Win32 W APIs.
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Read a fixed-size UTF-16 buffer up to the first NUL into a String.
pub fn from_wide(buf: &[u16]) -> String {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_VALUE: &str = "Clackwave";
const TASK_NAME: &str = "Clackwave";

/// Runs schtasks.exe without opening a console window.
fn run_schtasks(args: &[&str]) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let out = std::process::Command::new("schtasks.exe")
        .args(args)
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .output()
        .map_err(|e| format!("could not run schtasks: {e}"))?;
    if out.status.success() {
        return Ok(());
    }
    let msg = String::from_utf8_lossy(&out.stderr).trim().to_string();
    let msg = if msg.is_empty() { String::from_utf8_lossy(&out.stdout).trim().to_string() } else { msg };
    Err(if msg.is_empty() { format!("schtasks failed ({})", out.status) } else { msg })
}

fn write_run_value(exe_path: &str) -> Result<(), String> {
    let subkey = wide(RUN_KEY);
    let value_name = wide(RUN_VALUE);
    unsafe {
        let mut hkey: HKEY = ptr::null_mut();
        let mut disposition: u32 = 0;
        let rc = RegCreateKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            ptr::null(),
            0,
            KEY_SET_VALUE,
            ptr::null(),
            &mut hkey,
            &mut disposition,
        );
        if rc != 0 {
            return Err(format!("could not open the startup registry key (code {rc})"));
        }
        let command = format!("\"{exe_path}\" --background");
        let data = wide(&command);
        let rc = RegSetValueExW(
            hkey,
            value_name.as_ptr(),
            0,
            REG_SZ,
            data.as_ptr() as *const u8,
            (data.len() * 2) as u32,
        );
        RegCloseKey(hkey);
        if rc != 0 {
            return Err(format!("could not write the startup entry (code {rc})"));
        }
    }
    Ok(())
}

fn delete_run_value() -> Result<(), String> {
    let subkey = wide(RUN_KEY);
    let value_name = wide(RUN_VALUE);
    unsafe {
        let mut hkey: HKEY = ptr::null_mut();
        let rc = RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_SET_VALUE, &mut hkey);
        if rc != 0 {
            return Ok(()); // key absent: nothing is registered
        }
        let rc = RegDeleteValueW(hkey, value_name.as_ptr());
        RegCloseKey(hkey);
        // 2 = ERROR_FILE_NOT_FOUND: already absent.
        if rc != 0 && rc != 2 {
            return Err(format!("could not remove the startup entry (code {rc})"));
        }
    }
    Ok(())
}

/// Enable or disable "Start with Windows" for the current user.
///
/// Prefers a logon scheduled task with highest privileges so the app starts elevated
/// (Raw Input then reaches it while admin windows like Task Manager have focus).
/// Creating that task needs elevation; without it the per-user Run key is used instead,
/// which still starts the app at login but not elevated.
pub fn set_autostart(enabled: bool, exe_path: &str) -> Result<(), String> {
    if enabled {
        let command = format!("\"{exe_path}\" --background");
        match run_schtasks(&[
            "/Create", "/TN", TASK_NAME, "/TR", &command, "/SC", "ONLOGON", "/RL", "HIGHEST", "/F",
        ]) {
            Ok(()) => {
                // Migrate away from the old Run entry so the app never starts twice.
                delete_run_value()
            }
            Err(_) => write_run_value(exe_path),
        }
    } else {
        // Deleting the task needs elevation; ignore failures (absent or not permitted)
        // and always clear the Run-key fallback.
        let _ = run_schtasks(&["/Delete", "/TN", TASK_NAME, "/F"]);
        delete_run_value()
    }
}

/// Inno Setup uninstall subkey of Clackwave (AppId from scripts/installer/Clackwave.iss).
const UNINSTALL_SUBKEY: &str =
    "Microsoft\\Windows\\CurrentVersion\\Uninstall\\{B7A1D3E5-2C4F-4E6A-8B9D-0F1E2D3C4B5A}_is1";

fn reg_key_exists(root: HKEY, subkey: &str) -> bool {
    let name = wide(subkey);
    unsafe {
        let mut hkey: HKEY = ptr::null_mut();
        if RegOpenKeyExW(root, name.as_ptr(), 0, KEY_READ, &mut hkey) != 0 {
            return false;
        }
        RegCloseKey(hkey);
        true
    }
}

/// True when Clackwave was installed for all users (machine-wide uninstall entry exists).
/// The updater uses this to pass /ALLUSERS instead of /CURRENTUSER to the installer.
pub fn installed_for_all_users() -> bool {
    reg_key_exists(HKEY_LOCAL_MACHINE, &format!("Software\\{UNINSTALL_SUBKEY}"))
        || reg_key_exists(HKEY_LOCAL_MACHINE, &format!("Software\\WOW6432Node\\{UNINSTALL_SUBKEY}"))
}

/// Open an https URL in the user's default browser (credits panel and the updater).
pub fn open_url(hwnd: HWND, url: &str) -> bool {
    let op = wide("open");
    let target = wide(url);
    let result = unsafe { ShellExecuteW(hwnd, op.as_ptr(), target.as_ptr(), ptr::null(), ptr::null(), 1) };
    result as isize > 32
}

/// True when the process runs with an elevated (administrator) token.
pub fn is_elevated() -> bool {
    unsafe { windows_sys::Win32::UI::Shell::IsUserAnAdmin() != 0 }
}

/// Lets lower-integrity processes post `msg` to `hwnd`.
///
/// Without this, clicking the taskbar pin while Clackwave runs elevated starts a
/// non-elevated copy whose "show the running window" PostMessage is silently blocked
/// by UIPI - the pin would appear to do nothing.
pub fn allow_message_through_uipi(hwnd: HWND, msg: u32) {
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::ChangeWindowMessageFilterEx(
            hwnd,
            msg,
            windows_sys::Win32::UI::WindowsAndMessaging::MSGFLT_ALLOW,
            ptr::null_mut(),
        );
    }
}

/// Relaunches the app elevated through the UAC consent dialog ("runas" verb).
/// The child is told to wait for this instance's single-instance mutex instead of
/// asking it to show a window, so the app survives the handover.
/// Returns true only when the elevated process was actually created.
pub fn restart_elevated(exe_path: &str) -> bool {
    let op = wide("runas");
    let target = wide(exe_path);
    let params = wide("--elevated-relaunch");
    let result = unsafe { ShellExecuteW(ptr::null_mut(), op.as_ptr(), target.as_ptr(), params.as_ptr(), ptr::null(), 1) };
    result as isize > 32
}
