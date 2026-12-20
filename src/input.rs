//! Raw Input listener thread.
//!
//! A hidden window on its own thread registers for keyboard Raw Input with `RIDEV_INPUTSINK`
//! so key events arrive regardless of which app has focus. Each report is mapped to a registry
//! key ID, auto-repeat is suppressed with a pressed-key bitset, injected (hDevice == NULL)
//! reports are ignored unless `--allow-injected` is set for testing, Ctrl+Alt+M is detected, and
//! the event is pushed into the lock-free ring for the audio thread. A lightweight
//! `PostMessageW` notifies the UI thread so the live keyboard can light up. No audio work, file
//! I/O, or logging happens on this thread unless an opt-in trace is enabled.

use std::cell::RefCell;
use std::ffi::c_void;
use std::mem::size_of;
use std::ptr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Instant;

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::{
    GetRawInputData, RegisterRawInputDevices, RAWINPUT, RAWINPUTDEVICE, RIDEV_INPUTSINK, RID_INPUT, RIM_TYPEKEYBOARD,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, PostMessageW, PostQuitMessage,
    RegisterClassW, TranslateMessage, MSG, WNDCLASSW, WM_CLOSE, WM_DESTROY, WM_INPUT, WS_OVERLAPPED,
};

use crate::audio::{AudioEngine, KeyEvent};
use crate::keys;
use crate::trace::Tracer;
use crate::win::{wide, RAW_INPUT_CLASS, WM_APP_HOTKEY, WM_APP_KEY};

const RI_KEY_BREAK: u16 = 0x0001;
const RI_KEY_E0: u16 = 0x0002;
const RI_KEY_E1: u16 = 0x0004;

#[repr(align(8))]
struct AlignedRawInput([u8; 96]);

struct InputRuntime {
    ring: Arc<crate::ring::SpscRing<KeyEvent, 1024>>,
    hwnd_ui: isize,
    allow_injected: bool,
    dropped: Arc<AtomicU64>,
    pressed: [u64; 4],
    m_hotkey_down: bool,
    id_ctrl_l: u16,
    id_ctrl_r: u16,
    id_alt_l: u16,
    id_alt_r: u16,
    id_m: u16,
    tracer: Tracer,
}

thread_local! {
    static INPUT_RUNTIME: RefCell<Option<InputRuntime>> = const { RefCell::new(None) };
}

impl InputRuntime {
    #[inline]
    fn is_pressed(&self, id: u16) -> bool {
        let idx = (id as usize) / 64;
        let bit = (id as usize) % 64;
        idx < 4 && (self.pressed[idx] & (1u64 << bit)) != 0
    }

    #[inline]
    fn set_pressed(&mut self, id: u16, value: bool) {
        let idx = (id as usize) / 64;
        let bit = (id as usize) % 64;
        if idx < 4 {
            if value {
                self.pressed[idx] |= 1u64 << bit;
            } else {
                self.pressed[idx] &= !(1u64 << bit);
            }
        }
    }

    unsafe fn on_raw_input(&mut self, hraw: *mut c_void) {
        let mut size = 0u32;
        let header_size = size_of::<windows_sys::Win32::UI::Input::RAWINPUTHEADER>() as u32;
        GetRawInputData(
            hraw,
            RID_INPUT,
            ptr::null_mut(),
            &mut size,
            header_size,
        );
        if size == 0 || size as usize > size_of::<AlignedRawInput>() {
            return;
        }
        let mut buf = AlignedRawInput([0u8; 96]);
        let got = GetRawInputData(
            hraw,
            RID_INPUT,
            buf.0.as_mut_ptr() as *mut c_void,
            &mut size,
            header_size,
        );
        if got == 0 || got as usize != size as usize {
            return;
        }
        let raw = &*(buf.0.as_ptr() as *const RAWINPUT);
        if raw.header.dwType != RIM_TYPEKEYBOARD {
            return;
        }
        if !self.allow_injected && raw.header.hDevice.is_null() {
            // Software-injected keystrokes (IME corrections, SendInput, on-screen keyboards)
            // are ignored so they never double up or make typing noisy.
            return;
        }
        let kb = raw.data.keyboard;
        let flags = kb.Flags;
        let down = (flags & RI_KEY_BREAK) == 0;
        let e0 = (flags & RI_KEY_E0) != 0;
        let e1 = (flags & RI_KEY_E1) != 0;
        let Some(id) = keys::lookup_raw(kb.MakeCode, e0, e1, kb.VKey) else { return };

        // Auto-repeat suppression: one down per physical press, one up per release.
        let was_down = self.is_pressed(id);
        if down {
            if was_down {
                return;
            }
            self.set_pressed(id, true);
        } else {
            if !was_down {
                return;
            }
            self.set_pressed(id, false);
        }

        // Ctrl+Alt+M toggles mute, without sending M itself as a sound.
        if id == self.id_m {
            if down {
                let ctrl = self.is_pressed(self.id_ctrl_l) || self.is_pressed(self.id_ctrl_r);
                let alt = self.is_pressed(self.id_alt_l) || self.is_pressed(self.id_alt_r);
                if ctrl && alt {
                    self.m_hotkey_down = true;
                    PostMessageW(self.hwnd_ui as HWND, WM_APP_HOTKEY, 0, 0);
                    return;
                }
            } else if self.m_hotkey_down {
                self.m_hotkey_down = false;
                return;
            }
        }

        let at = Instant::now();
        if self.ring.push(KeyEvent { key_id: id, down, at }).is_err() {
            self.dropped.fetch_add(1, Ordering::Relaxed);
        }
        if self.tracer.enabled() {
            self.tracer.line(&format!(
                "input key_id={} code={} down={} injected={}",
                id,
                keys::key_code(id).unwrap_or("?"),
                down as u8,
                raw.header.hDevice.is_null() as u8
            ));
        }
        if self.hwnd_ui != 0 {
            PostMessageW(self.hwnd_ui as HWND, WM_APP_KEY, id as usize, down as isize);
        }
    }
}

unsafe extern "system" fn raw_input_wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_INPUT => {
            INPUT_RUNTIME.with(|cell| {
                if let Some(rt) = cell.borrow_mut().as_mut() {
                    rt.on_raw_input(lparam as *mut c_void);
                }
            });
            0
        }
        WM_CLOSE => {
            DestroyWindow(hwnd);
            0
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// Owns the Raw Input listener thread and its hidden window.
pub struct InputHandle {
    hidden_hwnd: isize,
    join: Option<JoinHandle<()>>,
    pub dropped: Arc<AtomicU64>,
}

impl InputHandle {
    pub fn spawn(ui_hwnd: HWND, audio: &AudioEngine, allow_injected: bool, tracer: Tracer) -> Result<Self, String> {
        let ring = Arc::clone(&audio.ring);
        let dropped = Arc::new(AtomicU64::new(0));
        let dropped_t = Arc::clone(&dropped);
        let tracer_t = tracer.clone();
        let ui_hwnd_addr = ui_hwnd as isize;
        let (tx, rx) = mpsc::channel::<Result<isize, String>>();

        let join = thread::Builder::new()
            .name("clackwave-input".to_string())
            .spawn(move || {
                let setup = unsafe { setup_hidden_window() };
                let (hwnd, hmodule) = match setup {
                    Ok(v) => v,
                    Err(e) => {
                        let _ = tx.send(Err(e));
                        return;
                    }
                };
                // With registration done, WM_INPUT may start arriving as soon as the message loop
                // runs, so publish the runtime before reporting success.
                let id_of = |code: &str| keys::key_id(code).unwrap_or(0);
                INPUT_RUNTIME.with(|cell| {
                    *cell.borrow_mut() = Some(InputRuntime {
                        ring,
                        hwnd_ui: ui_hwnd_addr,
                        allow_injected,
                        dropped: dropped_t,
                        pressed: [0; 4],
                        m_hotkey_down: false,
                        id_ctrl_l: id_of("ControlLeft"),
                        id_ctrl_r: id_of("ControlRight"),
                        id_alt_l: id_of("AltLeft"),
                        id_alt_r: id_of("AltRight"),
                        id_m: id_of("KeyM"),
                        tracer: tracer_t,
                    });
                });
                let _ = tx.send(Ok(hwnd as isize));

                unsafe {
                    let mut msg: MSG = std::mem::zeroed();
                    loop {
                        let ret = GetMessageW(&mut msg, ptr::null_mut(), 0, 0);
                        if ret <= 0 {
                            break;
                        }
                        TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                    let _ = hmodule;
                }
                INPUT_RUNTIME.with(|cell| {
                    *cell.borrow_mut() = None;
                });
            })
            .map_err(|e| format!("spawn input thread: {e}"))?;

        match rx.recv() {
            Ok(Ok(hidden_hwnd)) => Ok(Self { hidden_hwnd, join: Some(join), dropped }),
            Ok(Err(e)) => {
                let _ = join.join();
                Err(e)
            }
            Err(_) => {
                let _ = join.join();
                Err("input thread exited before registering Raw Input".into())
            }
        }
    }

    pub fn shutdown(&mut self) {
        if let Some(join) = self.join.take() {
            if self.hidden_hwnd != 0 {
                unsafe {
                    PostMessageW(self.hidden_hwnd as HWND, WM_CLOSE, 0, 0);
                }
            }
            let _ = join.join();
        }
    }
}

impl Drop for InputHandle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

unsafe fn setup_hidden_window() -> Result<(HWND, *mut c_void), String> {
    let hmodule = GetModuleHandleW(ptr::null());
    let hinstance = hmodule as *mut c_void;
    let class_name = wide(RAW_INPUT_CLASS);
    let title = wide("Clackwave Raw Input Sink");
    let wc = WNDCLASSW {
        style: 0,
        lpfnWndProc: Some(raw_input_wndproc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinstance,
        hIcon: ptr::null_mut(),
        hCursor: ptr::null_mut(),
        hbrBackground: ptr::null_mut(),
        lpszMenuName: ptr::null(),
        lpszClassName: class_name.as_ptr(),
    };
    // Registration is per-process; ignore "already registered" if this is ever called twice.
    RegisterClassW(&wc);
    let hwnd = CreateWindowExW(
        0,
        class_name.as_ptr(),
        title.as_ptr(),
        WS_OVERLAPPED,
        0,
        0,
        0,
        0,
        ptr::null_mut(),
        ptr::null_mut(),
        hinstance,
        ptr::null(),
    );
    if hwnd.is_null() {
        return Err(format!("CreateWindowExW(raw input sink) failed: {}", std::io::Error::last_os_error()));
    }
    let rid = RAWINPUTDEVICE {
        usUsagePage: 0x01, // Generic Desktop Controls
        usUsage: 0x06,     // Keyboard
        dwFlags: RIDEV_INPUTSINK,
        hwndTarget: hwnd,
    };
    let ok = RegisterRawInputDevices(&rid, 1, size_of::<RAWINPUTDEVICE>() as u32);
    if ok == 0 {
        let err = std::io::Error::last_os_error();
        DestroyWindow(hwnd);
        return Err(format!("RegisterRawInputDevices failed: {err}"));
    }
    Ok((hwnd, hmodule))
}
