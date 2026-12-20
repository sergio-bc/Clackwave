//! System tray icon, tooltip updates, balloon notifications and native popup menu.

use std::ptr;

use windows_sys::Win32::Foundation::{HINSTANCE, HWND, POINT};
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconW, NOTIFYICONDATAW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO,
    NIIF_NOSOUND, NIIF_RESPECT_QUIET_TIME, NIM_ADD, NIM_DELETE, NIM_MODIFY,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, LoadIconW, PostMessageW, SetForegroundWindow,
    TrackPopupMenu, HICON, MF_CHECKED, MF_SEPARATOR, MF_STRING, TPM_RETURNCMD, TPM_RIGHTBUTTON, WM_NULL,
};

use crate::win::{
    wide, CMD_TRAY_OPEN, CMD_TRAY_QUIT, CMD_TRAY_TOGGLE_SOUND, WM_APP_TRAY,
};

pub const TRAY_ICON_ID: u32 = 1;

pub struct Tray {
    hwnd: HWND,
    hicon: HICON,
    added: bool,
    pub last_error: Option<String>,
}

impl Tray {
    pub fn new(hwnd: HWND, hinstance: HINSTANCE) -> Self {
        // Resource icon ID 1 from assets/win/app.rc; fall back to the stock application icon.
        let mut hicon = unsafe { LoadIconW(hinstance, 1 as *const u16) };
        if hicon.is_null() {
            hicon = unsafe { LoadIconW(ptr::null_mut(), 32512 as *const u16) };
        }
        Self { hwnd, hicon, added: false, last_error: None }
    }

    fn base_data(&self) -> NOTIFYICONDATAW {
        let mut nid: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = self.hwnd;
        nid.uID = TRAY_ICON_ID;
        nid.hIcon = self.hicon;
        nid
    }

    pub fn is_added(&self) -> bool {
        self.added
    }

    /// Re-create the tray icon after Explorer restarts (TaskbarCreated). Always issue NIM_ADD
    /// again: the shell has forgotten the icon even though it was added successfully before.
    pub fn re_add(&mut self, tip: &str) -> bool {
        self.added = false;
        self.add(tip)
    }

    pub fn add(&mut self, tip: &str) -> bool {
        let mut nid = self.base_data();
        nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        nid.uCallbackMessage = WM_APP_TRAY;
        copy_wide(&mut nid.szTip, tip);
        let ok = unsafe { Shell_NotifyIconW(NIM_ADD, &nid) } != 0;
        self.added = ok;
        if !ok {
            self.last_error = Some("Shell_NotifyIconW(NIM_ADD) failed".to_string());
        }
        ok
    }

    /// Update the hover tooltip; also clears any displayed balloon.
    pub fn update_tip(&mut self, tip: &str) {
        if !self.added {
            return;
        }
        let mut nid = self.base_data();
        nid.uFlags = NIF_TIP;
        copy_wide(&mut nid.szTip, tip);
        unsafe {
            Shell_NotifyIconW(NIM_MODIFY, &nid);
        }
    }

    /// Show a tray balloon notification (no sound, respects Windows quiet time).
    pub fn balloon(&mut self, title: &str, text: &str) {
        if !self.added {
            return;
        }
        let mut nid = self.base_data();
        nid.uFlags = NIF_INFO;
        copy_wide(&mut nid.szInfoTitle, title);
        copy_wide(&mut nid.szInfo, text);
        nid.dwInfoFlags = NIIF_INFO | NIIF_NOSOUND | NIIF_RESPECT_QUIET_TIME;
        unsafe {
            Shell_NotifyIconW(NIM_MODIFY, &nid);
        }
    }

    pub fn remove(&mut self) {
        if self.added {
            let nid = self.base_data();
            unsafe {
                Shell_NotifyIconW(NIM_DELETE, &nid);
            }
            self.added = false;
        }
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        self.remove();
    }
}

fn copy_wide(dst: &mut [u16], s: &str) {
    for v in dst.iter_mut() {
        *v = 0;
    }
    let cap = dst.len().saturating_sub(1);
    let units = s.encode_utf16();
    for (slot, unit) in dst.iter_mut().take(cap).zip(units) {
        *slot = unit;
    }
}

/// Show the native tray context menu at the cursor and return the chosen command ID (0 = none).
pub fn show_menu(hwnd: HWND, sounds_on: bool) -> u32 {
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return 0;
        }
        let open = wide("Open Clackwave");
        let toggle = wide(if sounds_on { "Sounds On" } else { "Sounds Off" });
        let quit = wide("Quit Clackwave");
        AppendMenuW(menu, MF_STRING, CMD_TRAY_OPEN as usize, open.as_ptr());
        AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());
        AppendMenuW(
            menu,
            MF_STRING | if sounds_on { MF_CHECKED } else { 0 },
            CMD_TRAY_TOGGLE_SOUND as usize,
            toggle.as_ptr(),
        );
        AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());
        AppendMenuW(menu, MF_STRING, CMD_TRAY_QUIT as usize, quit.as_ptr());

        let mut pt = POINT { x: 0, y: 0 };
        GetCursorPos(&mut pt);
        // Required so the popup menu closes correctly when the user clicks elsewhere.
        SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(
            menu,
            TPM_RIGHTBUTTON | TPM_RETURNCMD,
            pt.x,
            pt.y,
            0,
            hwnd,
            ptr::null(),
        ) as u32;
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(menu);
        cmd
    }
}
