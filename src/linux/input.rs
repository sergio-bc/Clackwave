//! Linux keyboard input: a background thread reads raw key events from `/dev/input/event*`
//! (evdev) for every readable keyboard device. This works regardless of which window has focus
//! and without grabbing the keyboard.
//!
//! When evdev devices cannot be opened (typically the user is not in the `input` group, or
//! `/dev/input` is unavailable), `spawn` returns an error and the X11 UI enables its XInput2
//! raw-event fallback instead (see `src/linux/ui.rs`). Both paths feed the same `KeyState` logic
//! (repeat suppression, Ctrl+Alt+M mute hotkey, ring and UI notices).

use std::ffi::CString;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Instant;

use crate::audio::{AudioEngine, KeyEvent};
use crate::keys;
use crate::ring::SpscRing;
use crate::trace::Tracer;

const EV_KEY: u16 = 1;

const KEY_M: u16 = 50;
const KEY_LEFTCTRL: u16 = 29;
const KEY_RIGHTCTRL: u16 = 97;
const KEY_LEFTALT: u16 = 56;
const KEY_RIGHTALT: u16 = 100;

/// Notices sent to the UI thread (key highlights and the mute hotkey).
#[derive(Clone, Copy, Debug)]
pub enum InputNotice {
    Key { key_id: u16, down: bool },
    ToggleMute,
}

/// Platform-independent key handling shared by the evdev reader and the XInput2 fallback.
pub struct KeyState {
    pressed: [u64; 8],
    m_hotkey: bool,
}

impl Default for KeyState {
    fn default() -> Self {
        Self::new()
    }
}

impl KeyState {
    pub fn new() -> Self {
        Self { pressed: [0u64; 8], m_hotkey: false }
    }

    #[inline]
    fn is_pressed(&self, code: u16) -> bool {
        let c = code as usize;
        if c >= 512 {
            return false;
        }
        (self.pressed[c / 64] & (1u64 << (c % 64))) != 0
    }

    #[inline]
    fn set_pressed(&mut self, code: u16, on: bool) {
        let c = code as usize;
        if c >= 512 {
            return;
        }
        let mask = 1u64 << (c % 64);
        if on {
            self.pressed[c / 64] |= mask;
        } else {
            self.pressed[c / 64] &= !mask;
        }
    }

    fn ctrl_held(&self) -> bool {
        self.is_pressed(KEY_LEFTCTRL) || self.is_pressed(KEY_RIGHTCTRL)
    }

    fn alt_held(&self) -> bool {
        self.is_pressed(KEY_LEFTALT) || self.is_pressed(KEY_RIGHTALT)
    }

    /// Process one evdev key transition (`down = true` for press, `false` for release).
    /// Auto-repeat reports must be filtered by the caller (value 2 is ignored before this call).
    pub fn handle(
        &mut self,
        code: u16,
        down: bool,
        ring: &SpscRing<KeyEvent, 1024>,
        notices: Option<&Sender<InputNotice>>,
        dropped: &AtomicU64,
        tracer: &Tracer,
    ) {
        if down {
            if self.is_pressed(code) {
                return; // auto-repeat
            }
            self.set_pressed(code, true);
            // Ctrl+Alt+M (either side) toggles the sounds; the M keystroke is swallowed.
            if code == KEY_M && self.ctrl_held() && self.alt_held() && !self.m_hotkey {
                self.m_hotkey = true;
                if let Some(tx) = notices {
                    let _ = tx.send(InputNotice::ToggleMute);
                }
                if tracer.enabled() {
                    tracer.line("input: hotkey ctrl+alt+m");
                }
                return;
            }
            let Some(key_id) = keys::lookup_evdev(code) else { return };
            let ev = KeyEvent { key_id, down: true, at: Instant::now() };
            if ring.push(ev).is_err() {
                dropped.fetch_add(1, Ordering::Relaxed);
            }
            if let Some(tx) = notices {
                let _ = tx.send(InputNotice::Key { key_id, down: true });
            }
            if tracer.enabled() {
                tracer.line(&format!("input: key code={code} evdev id={key_id} down=1"));
            }
        } else {
            let was_pressed = self.is_pressed(code);
            self.set_pressed(code, false);
            // Swallow the release of the hotkey's M as well.
            if code == KEY_M && self.m_hotkey {
                self.m_hotkey = false;
                return;
            }
            if !was_pressed {
                return;
            }
            let Some(key_id) = keys::lookup_evdev(code) else { return };
            let ev = KeyEvent { key_id, down: false, at: Instant::now() };
            if ring.push(ev).is_err() {
                dropped.fetch_add(1, Ordering::Relaxed);
            }
            if let Some(tx) = notices {
                let _ = tx.send(InputNotice::Key { key_id, down: false });
            }
            if tracer.enabled() {
                tracer.line(&format!("input: key code={code} evdev id={key_id} down=0"));
            }
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RawInputEvent {
    tv_sec: libc::time_t,
    tv_usec: libc::suseconds_t,
    type_: u16,
    code: u16,
    value: i32,
}

fn eviocgbit(ev: u32, len: usize) -> libc::c_ulong {
    // _IOC(_IOC_READ, 'E', 0x20 + ev, len)
    const IOC_READ: u64 = 2;
    ((IOC_READ << 30) | ((len as u64) << 16) | ((b'E' as u64) << 8) | (0x20 + ev as u64)) as libc::c_ulong
}

struct EvdevDevice {
    fd: libc::c_int,
    path: String,
}

impl Drop for EvdevDevice {
    fn drop(&mut self) {
        unsafe {
            libc::close(self.fd);
        }
    }
}

fn bit_set(bits: &[u8], idx: usize) -> bool {
    bits.get(idx / 8).map(|b| (b & (1u8 << (idx % 8))) != 0).unwrap_or(false)
}

/// True when the device advertises EV_KEY plus the letter keys typical of a keyboard.
fn is_keyboard(fd: libc::c_int) -> bool {
    unsafe {
        let mut ev_bits = [0u8; 8];
        let rc = libc::ioctl(fd, eviocgbit(0, ev_bits.len()), ev_bits.as_mut_ptr());
        if rc < 0 || !bit_set(&ev_bits, EV_KEY as usize) {
            return false;
        }
        let mut key_bits = [0u8; 96]; // KEY_MAX (0x2ff) bits
        let rc = libc::ioctl(fd, eviocgbit(EV_KEY as u32, key_bits.len()), key_bits.as_mut_ptr());
        if rc < 0 {
            return false;
        }
        bit_set(&key_bits, 30 /* KEY_A */) && bit_set(&key_bits, 44 /* KEY_Z */)
    }
}

fn open_keyboards() -> (Vec<EvdevDevice>, Vec<String>) {
    let mut devices = Vec::new();
    let mut errors = Vec::new();
    for i in 0..32 {
        let path = format!("/dev/input/event{i}");
        let Ok(cpath) = CString::new(path.clone()) else { continue };
        let fd = unsafe {
            libc::open(cpath.as_ptr(), libc::O_RDONLY | libc::O_NONBLOCK | libc::O_CLOEXEC, 0)
        };
        if fd < 0 {
            let err = std::io::Error::last_os_error();
            if errors.len() < 2 && err.raw_os_error() != Some(libc::ENOENT) {
                errors.push(format!("{path}: {err}"));
            }
            continue;
        }
        if is_keyboard(fd) {
            devices.push(EvdevDevice { fd, path });
        } else {
            unsafe {
                libc::close(fd);
            }
        }
    }
    (devices, errors)
}

/// Handle to the evdev reader thread.
pub struct InputHandle {
    pub dropped: Arc<AtomicU64>,
    pub devices: usize,
    shutdown: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl InputHandle {
    /// Start reading every readable keyboard `/dev/input/event*` device.
    /// Returns Err when no readable keyboard device is found (the UI then uses XInput2).
    pub fn spawn(
        audio: &AudioEngine,
        notices: Option<Sender<InputNotice>>,
        tracer: Tracer,
    ) -> Result<Self, String> {
        let (devices, open_errors) = open_keyboards();
        if devices.is_empty() {
            let mut msg = String::from(
                "no readable keyboard input devices (/dev/input/event*): add your user to the \"input\" group and log in again, or run on an X11 desktop where the XInput2 fallback can be used",
            );
            if !open_errors.is_empty() {
                msg.push_str(&format!(" [{:?}]", open_errors));
            }
            return Err(msg);
        }
        let count = devices.len();
        let dropped = Arc::new(AtomicU64::new(0));
        let shutdown = Arc::new(AtomicBool::new(false));
        let ring = Arc::clone(&audio.ring);
        let dropped_t = Arc::clone(&dropped);
        let shutdown_t = Arc::clone(&shutdown);
        let join = thread::Builder::new()
            .name("clackwave-input".to_string())
            .spawn(move || {
                reader_thread(devices, ring, notices, dropped_t, shutdown_t, tracer);
            })
            .map_err(|e| format!("spawn input thread: {e}"))?;
        Ok(Self { dropped, devices: count, shutdown, join: Some(join) })
    }

    pub fn shutdown(&mut self) {
        self.shutdown.store(true, Ordering::Release);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

impl Drop for InputHandle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn reader_thread(
    devices: Vec<EvdevDevice>,
    ring: Arc<SpscRing<KeyEvent, 1024>>,
    notices: Option<Sender<InputNotice>>,
    dropped: Arc<AtomicU64>,
    shutdown: Arc<AtomicBool>,
    tracer: Tracer,
) {
    if tracer.enabled() {
        let names: Vec<&str> = devices.iter().map(|d| d.path.as_str()).collect();
        tracer.line(&format!("input: evdev reading {}", names.join(",")));
    }
    let mut pollfds: Vec<libc::pollfd> = devices
        .iter()
        .map(|d| libc::pollfd { fd: d.fd, events: libc::POLLIN, revents: 0 })
        .collect();
    let mut state = KeyState::new();
    let mut buf = [0u8; std::mem::size_of::<RawInputEvent>() * 64];

    while !shutdown.load(Ordering::Acquire) {
        for p in pollfds.iter_mut() {
            p.revents = 0;
        }
        let rc = unsafe {
            libc::poll(pollfds.as_mut_ptr(), pollfds.len() as libc::nfds_t, 100)
        };
        if rc <= 0 {
            continue;
        }
        for (i, p) in pollfds.iter().enumerate() {
            if p.revents & (libc::POLLIN | libc::POLLERR | libc::POLLHUP) == 0 {
                continue;
            }
            loop {
                let n = unsafe {
                    libc::read(devices[i].fd, buf.as_mut_ptr() as *mut libc::c_void, buf.len())
                };
                if n <= 0 {
                    break; // EAGAIN (drained) or device error; retry on the next poll
                }
                let n = n as usize;
                let size = std::mem::size_of::<RawInputEvent>();
                let events = n / size;
                for e in 0..events {
                    let ev: RawInputEvent = unsafe {
                        std::ptr::read_unaligned(buf.as_ptr().add(e * size) as *const RawInputEvent)
                    };
                    if ev.type_ != EV_KEY {
                        continue;
                    }
                    match ev.value {
                        1 => state.handle(ev.code, true, &ring, notices.as_ref(), &dropped, &tracer),
                        0 => state.handle(ev.code, false, &ring, notices.as_ref(), &dropped, &tracer),
                        _ => {} // 2 = auto-repeat: ignored (repeats do not play sounds)
                    }
                }
                if n < buf.len() {
                    break;
                }
            }
        }
    }
    if tracer.enabled() {
        tracer.line("input: evdev reader exit");
    }
}
