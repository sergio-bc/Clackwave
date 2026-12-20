//! Linux user interface: a single X11 (Xorg / XWayland) window drawn with the software renderer
//! in `src/linux/render.rs` and presented with core-protocol PutImage. Keyboard input comes from
//! the evdev reader (`src/linux/input.rs`); when evdev devices are not readable, XInput2 raw key
//! events on the root window are used instead.
//!
//! Linux differences from the Windows UI: no system-tray icon (closing the window quits), the
//! "Start with Windows" switch becomes an XDG autostart entry (`~/.config/autostart`), and
//! single-instance handling uses an X11 selection owned by the running window.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use x11rb::connection::Connection;
use x11rb::protocol::xinput;
use x11rb::protocol::xinput::ConnectionExt as _;
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ClientMessageData, ClientMessageEvent, ConfigureWindowAux, ConnectionExt, CreateGCAux,
    CreateWindowAux, EventMask, ImageFormat, PropMode, StackMode, WindowClass,
};
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;
use x11rb::{COPY_DEPTH_FROM_PARENT, CURRENT_TIME};

use crate::audio::{AudioCmd, AudioEngine};
use crate::config::{self, Settings};
use crate::input::{InputHandle, InputNotice, KeyState};
use crate::keys;
use crate::layout::{self, KeyboardLayout, Language};
use crate::packs::{self, PackInfo, PACK_INFOS};
use crate::render::Canvas;
use crate::trace::Tracer;
use crate::win;

const WIN_W: i32 = 1040;
const WIN_H: i32 = 720;

// Same palette as the Windows UI.
const C_BG: u32 = 0x0F1116;
const C_SIDEBAR: u32 = 0x13151B;
const C_PANEL: u32 = 0x181B23;
const C_PANEL_SEL: u32 = 0x1E2330;
const C_BORDER: u32 = 0x282D3A;
const C_BORDER_HI: u32 = 0x3C4558;
const C_TEXT: u32 = 0xF3F5FA;
const C_TEXT_SOFT: u32 = 0xC9D0DD;
const C_MUTED: u32 = 0x98A2B5;
const C_DIM: u32 = 0x6E788C;
const C_BRAND: u32 = 0xFF4B4B;
const C_GREEN: u32 = 0x3DDC97;
const C_AMBER: u32 = 0xFFB454;

const SIDEBAR_W: i32 = 226;
const COL_X: f32 = 254.0;
const COL_W: f32 = 758.0;

// Pack picker: 4 columns x 2 rows per page, with previous/next page buttons and mouse-wheel
// page flipping (the Windows UI scrolls the whole main column instead).
const PACK_COLS: usize = 4;
const PACK_ROWS: usize = 2;
const PACK_PAGE_SIZE: usize = PACK_COLS * PACK_ROWS;
const CARDS_Y: i32 = 292;
const CARD_W: i32 = 182;
const CARD_H: i32 = 78;
const CARD_GAP_X: i32 = 10;
const CARD_GAP_Y: i32 = 8;

const KB_TOP: i32 = 494;
const KB_KEY_H: i32 = 32;
const KB_ROW_GAP: i32 = 5;
const KB_KEY_GAP: f32 = 4.0;
const KB_UNIT_GAP: f32 = 4.0;

const TOAST_MS: u64 = 2300;
const PREVIEW_KEY: &str = "Space";

pub struct UiOptions {
    pub data_dir: PathBuf,
    pub settings: Settings,
    pub background: bool,
    pub allow_injected: bool,
    pub tracer: Tracer,
    pub exe_path: String,
    pub shot: Option<PathBuf>,
    pub shot_page: Option<String>,
}

#[derive(Clone, Copy)]
struct VKey {
    label: &'static str,
    code: &'static str,
    units: f32,
}

const fn vk(label: &'static str, code: &'static str, units: f32) -> VKey {
    VKey { label, code, units }
}
const fn sp(units: f32) -> VKey {
    VKey { label: "", code: "", units }
}

// 65% layout, 16 units wide (same layout as the Windows on-screen keyboard).
static KB_ROWS: [&[VKey]; 5] = [
    &[
        vk("Esc", "Escape", 1.0), vk("1", "Digit1", 1.0), vk("2", "Digit2", 1.0), vk("3", "Digit3", 1.0),
        vk("4", "Digit4", 1.0), vk("5", "Digit5", 1.0), vk("6", "Digit6", 1.0), vk("7", "Digit7", 1.0),
        vk("8", "Digit8", 1.0), vk("9", "Digit9", 1.0), vk("0", "Digit0", 1.0), vk("-", "Minus", 1.0),
        vk("=", "Equal", 1.0), vk("Bksp", "Backspace", 2.0), vk("Del", "Delete", 1.0),
    ],
    &[
        vk("Tab", "Tab", 1.5), vk("Q", "KeyQ", 1.0), vk("W", "KeyW", 1.0), vk("E", "KeyE", 1.0),
        vk("R", "KeyR", 1.0), vk("T", "KeyT", 1.0), vk("Y", "KeyY", 1.0), vk("U", "KeyU", 1.0),
        vk("I", "KeyI", 1.0), vk("O", "KeyO", 1.0), vk("P", "KeyP", 1.0), vk("[", "BracketLeft", 1.0),
        vk("]", "BracketRight", 1.0), vk("\\", "Backslash", 1.5), vk("PgUp", "PageUp", 1.0),
    ],
    &[
        vk("Caps", "CapsLock", 1.75), vk("A", "KeyA", 1.0), vk("S", "KeyS", 1.0), vk("D", "KeyD", 1.0),
        vk("F", "KeyF", 1.0), vk("G", "KeyG", 1.0), vk("H", "KeyH", 1.0), vk("J", "KeyJ", 1.0),
        vk("K", "KeyK", 1.0), vk("L", "KeyL", 1.0), vk(";", "Semicolon", 1.0), vk("'", "Quote", 1.0),
        vk("Enter", "Enter", 2.25), vk("PgDn", "PageDown", 1.0),
    ],
    &[
        vk("Shift", "ShiftLeft", 2.25), vk("Z", "KeyZ", 1.0), vk("X", "KeyX", 1.0), vk("C", "KeyC", 1.0),
        vk("V", "KeyV", 1.0), vk("B", "KeyB", 1.0), vk("N", "KeyN", 1.0), vk("M", "KeyM", 1.0),
        vk(",", "Comma", 1.0), vk(".", "Period", 1.0), vk("/", "Slash", 1.0),
        vk("Shift", "ShiftRight", 1.75), vk("\u{2191}", "ArrowUp", 1.0), sp(1.0),
    ],
    &[
        vk("Ctrl", "ControlLeft", 1.25), vk("Win", "MetaLeft", 1.25), vk("Alt", "AltLeft", 1.25),
        vk("Space", "Space", 6.25), vk("Alt", "AltRight", 1.0), vk("Menu", "ContextMenu", 1.0),
        vk("Ctrl", "ControlRight", 1.0), vk("\u{2190}", "ArrowLeft", 1.0), vk("\u{2193}", "ArrowDown", 1.0),
        vk("\u{2192}", "ArrowRight", 1.0),
    ],
];

#[derive(Clone, Copy, Debug)]
struct Rect {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

impl Rect {
    fn contains(&self, px: i32, py: i32) -> bool {
        px >= self.x && py >= self.y && px < self.x + self.w && py < self.y + self.h
    }
    fn center(&self) -> (f32, f32) {
        (self.x as f32 + self.w as f32 / 2.0, self.y as f32 + self.h as f32 / 2.0)
    }
}

fn volume_track_rect() -> (f32, f32) {
    (24.0, 204.0)
}

fn volume_hit_rect() -> Rect {
    Rect { x: 10, y: 118, w: 206, h: 40 }
}

fn sounds_toggle_rect() -> Rect {
    Rect { x: 880, y: 26, w: 132, h: 40 }
}

fn preview_btn_rect() -> Rect {
    Rect { x: 886, y: 158, w: 104, h: 36 }
}

fn autostart_rect() -> Rect {
    Rect { x: 14, y: 308, w: 198, h: 40 }
}

fn credits_btn_rect() -> Rect {
    Rect { x: 14, y: 356, w: 198, h: 36 }
}

fn quit_btn_rect() -> Rect {
    Rect { x: 14, y: 400, w: 198, h: 36 }
}

/// Grid cell rectangle for a slot (0..PACK_PAGE_SIZE-1) on the current pack page.
fn pack_slot_rect(slot: usize) -> Rect {
    let col = (slot % PACK_COLS) as i32;
    let row = (slot / PACK_COLS) as i32;
    Rect {
        x: COL_X as i32 + col * (CARD_W + CARD_GAP_X),
        y: CARDS_Y + row * (CARD_H + CARD_GAP_Y),
        w: CARD_W,
        h: CARD_H,
    }
}

fn pack_page_count() -> usize {
    (PACK_INFOS.len() + PACK_PAGE_SIZE - 1) / PACK_PAGE_SIZE
}

fn pack_prev_rect() -> Rect {
    Rect { x: (COL_X as i32 + COL_W as i32) - 112, y: 262, w: 28, h: 22 }
}

fn pack_next_rect() -> Rect {
    Rect { x: (COL_X as i32 + COL_W as i32) - 28, y: 262, w: 28, h: 22 }
}

fn language_btn_rects() -> [Rect; 3] {
    [
        Rect { x: 20, y: 484, w: 58, h: 24 },
        Rect { x: 84, y: 484, w: 58, h: 24 },
        Rect { x: 148, y: 484, w: 58, h: 24 },
    ]
}

const LANGUAGES: [Language; 3] = [Language::Auto, Language::English, Language::Spanish];

fn modal_rect() -> Rect {
    Rect { x: 250, y: 160, w: 540, h: 400 }
}

fn modal_close_rect() -> Rect {
    Rect { x: 628, y: 508, w: 134, h: 36 }
}

// ISO bottom letter row used when the Spanish layout is active: short left Shift (1.25u) plus
// the extra < > key (IntlBackslash, ISO 102nd key) before Z, still 16 units wide in total.
static KB_ROW3_ISO: &[VKey] = &[
    vk("Shift", "ShiftLeft", 1.25), vk("< >", "IntlBackslash", 1.0), vk("Z", "KeyZ", 1.0), vk("X", "KeyX", 1.0),
    vk("C", "KeyC", 1.0), vk("V", "KeyV", 1.0), vk("B", "KeyB", 1.0), vk("N", "KeyN", 1.0),
    vk("M", "KeyM", 1.0), vk(",", "Comma", 1.0), vk(".", "Period", 1.0), vk("/", "Slash", 1.0),
    vk("Shift", "ShiftRight", 1.75), vk("\u{2191}", "ArrowUp", 1.0), sp(1.0),
];

/// Keycap rectangles for the live keyboard, in row order: (key id, registry code, rect).
fn key_rects(lang: KeyboardLayout) -> Vec<(u16, &'static str, Rect)> {
    let mut out = Vec::with_capacity(70);
    let gap = KB_KEY_GAP;
    let unit_w = (COL_W - 16.0 * KB_UNIT_GAP) / 16.0;
    let rows: [&[VKey]; 5] = if lang == KeyboardLayout::Spanish {
        [KB_ROWS[0], KB_ROWS[1], KB_ROWS[2], KB_ROW3_ISO, KB_ROWS[4]]
    } else {
        [KB_ROWS[0], KB_ROWS[1], KB_ROWS[2], KB_ROWS[3], KB_ROWS[4]]
    };
    for (row_idx, row) in rows.iter().enumerate() {
        let y = KB_TOP + row_idx as i32 * (KB_KEY_H + KB_ROW_GAP);
        let mut pos = 0.0f32;
        for k in row.iter() {
            if !k.code.is_empty() {
                let x = COL_X + pos * (unit_w + KB_UNIT_GAP);
                let w = k.units * unit_w + (k.units - 1.0) * gap;
                if let Some(id) = keys::key_id(k.code) {
                    out.push((id, k.code, Rect {
                        x: x.round() as i32,
                        y,
                        w: w.round() as i32,
                        h: KB_KEY_H,
                    }));
                }
            }
            pos += k.units;
        }
    }
    out
}

fn space_id() -> u16 {
    keys::key_id(PREVIEW_KEY).unwrap_or(0)
}

fn wrap_text(canvas: &Canvas, text: &str, px: f32, bold: bool, max_w: f32, max_lines: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut cur = String::new();
    for word in text.split_whitespace() {
        let trial = if cur.is_empty() { word.to_string() } else { format!("{cur} {word}") };
        if canvas.text_width(&trial, px, bold) <= max_w || cur.is_empty() {
            cur = trial;
        } else {
            lines.push(std::mem::take(&mut cur));
            cur = word.to_string();
            if lines.len() >= max_lines {
                break;
            }
        }
    }
    if lines.len() < max_lines && !cur.is_empty() {
        lines.push(cur);
    }
    lines
}

struct Ui {
    settings: Settings,
    data_dir: PathBuf,
    exe_path: String,
    pack_index: usize,
    pack_page: usize,
    audio: AudioEngine,
    input_handle: Option<InputHandle>,
    input_desc: String,
    xinput_enabled: bool,
    xkey_state: KeyState,
    dropped: Arc<AtomicU64>,
    pressed_keys: [bool; 128],
    dragging_volume: bool,
    modal_open: bool,
    toast: Option<(String, Instant)>,
    dirty: bool,
    quit: bool,
    tracer: Tracer,
}

impl Ui {
    fn toast(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), Instant::now() + Duration::from_millis(TOAST_MS)));
        self.dirty = true;
    }

    fn persist(&mut self) {
        if let Err(e) = config::save_settings(&self.data_dir, &self.settings) {
            self.toast(format!("Could not save settings: {e}"));
        }
    }

    fn toggle_mute(&mut self) {
        self.settings.muted = !self.settings.muted;
        self.audio.shared.set_muted(self.settings.muted);
        self.persist();
        let msg = if self.settings.muted { "Sounds off" } else { "Sounds on" };
        self.toast(msg);
    }

    fn toggle_autostart(&mut self) {
        let want = !self.settings.start_with_windows;
        match win::set_autostart(want, &self.exe_path) {
            Ok(_) => {
                self.settings.start_with_windows = want;
                self.persist();
                let msg = if want { "Start at login enabled" } else { "Start at login disabled" };
                self.toast(msg);
            }
            Err(e) => self.toast(format!("Autostart failed: {e}")),
        }
    }

    fn set_language(&mut self, lang: Language) {
        if self.settings.language == lang {
            return;
        }
        self.settings.language = lang;
        self.persist();
        let resolved = lang.resolve();
        self.tracer.line(&format!("ui: language={} layout={}", lang.as_setting(), resolved.name()));
        self.toast(format!("Keyboard layout: {}", resolved.name()));
    }

    fn change_page(&mut self, delta: i32) {
        let pages = pack_page_count().max(1) as i32;
        let cur = self.pack_page as i32;
        let next = ((cur + delta) % pages + pages) % pages;
        if next as usize != self.pack_page {
            self.pack_page = next as usize;
            self.dirty = true;
        }
    }

    fn select_pack(&mut self, index: usize) {
        if index == self.pack_index || index >= PACK_INFOS.len() {
            return;
        }
        let info = &PACK_INFOS[index];
        match packs::load_pack(index, 48000) {
            Ok(pack) => {
                self.audio.send(AudioCmd::SetPack { pack: Arc::new(pack), index });
                self.pack_index = index;
                self.pack_page = index / PACK_PAGE_SIZE;
                self.settings.pack_id = info.id.to_string();
                self.persist();
                self.audio.send(AudioCmd::PreviewTap { key_id: space_id() });
                let msg = format!("{} loaded", info.name);
                self.toast(msg);
            }
            Err(e) => {
                let msg = format!("Could not load {}: {e}", info.name);
                self.toast(msg);
            }
        }
    }

    fn update_volume_from_x(&mut self, x: i32) {
        let (x0, x1) = volume_track_rect();
        let pct = ((x as f32 - x0) / (x1 - x0)).clamp(0.0, 1.0);
        let v = (pct * 100.0).round() as u32;
        if v != self.settings.volume {
            self.settings.volume = v;
            self.audio.shared.set_volume_pct(v);
            self.dirty = true;
        }
    }

    fn press(&mut self, x: i32, y: i32) {
        if self.modal_open {
            if modal_close_rect().contains(x, y) {
                self.modal_open = false;
                self.dirty = true;
            }
            return;
        }
        if volume_hit_rect().contains(x, y) {
            self.dragging_volume = true;
            self.update_volume_from_x(x);
            return;
        }
        if sounds_toggle_rect().contains(x, y) {
            self.toggle_mute();
            return;
        }
        if autostart_rect().contains(x, y) {
            self.toggle_autostart();
            return;
        }
        for (i, r) in language_btn_rects().iter().enumerate() {
            if r.contains(x, y) {
                self.set_language(LANGUAGES[i]);
                return;
            }
        }
        if credits_btn_rect().contains(x, y) {
            self.modal_open = true;
            self.dirty = true;
            return;
        }
        if quit_btn_rect().contains(x, y) {
            self.quit = true;
            return;
        }
        if preview_btn_rect().contains(x, y) {
            self.audio.send(AudioCmd::PreviewTap { key_id: space_id() });
            self.dirty = true;
            return;
        }
        if pack_page_count() > 1 {
            if pack_prev_rect().contains(x, y) {
                self.change_page(-1);
                return;
            }
            if pack_next_rect().contains(x, y) {
                self.change_page(1);
                return;
            }
        }
        for slot in 0..PACK_PAGE_SIZE {
            let idx = self.pack_page * PACK_PAGE_SIZE + slot;
            if idx < PACK_INFOS.len() && pack_slot_rect(slot).contains(x, y) {
                self.select_pack(idx);
                return;
            }
        }
        let lang = self.settings.language.resolve();
        for (id, _code, r) in key_rects(lang) {
            if r.contains(x, y) {
                self.audio.send(AudioCmd::PreviewTap { key_id: id });
                return;
            }
        }
    }

    fn release(&mut self) {
        if self.dragging_volume {
            self.dragging_volume = false;
            self.persist();
        }
    }

    fn motion(&mut self, x: i32, _y: i32) {
        if self.dragging_volume && !self.modal_open {
            self.update_volume_from_x(x);
        }
    }

    fn handle_notice(&mut self, notice: InputNotice) {
        match notice {
            InputNotice::Key { key_id, down } => {
                if (key_id as usize) < self.pressed_keys.len() {
                    self.pressed_keys[key_id as usize] = down;
                    self.dirty = true;
                }
            }
            InputNotice::ToggleMute => self.toggle_mute(),
        }
    }

    fn handle_xinput_key(&mut self, evdev_code: u16, down: bool, notices: &Sender<InputNotice>) {
        self.xkey_state.handle(
            evdev_code,
            down,
            &self.audio.ring,
            Some(notices),
            &self.dropped,
            &self.tracer,
        );
    }

    // -----------------------------------------------------------------------
    // Rendering
    // -----------------------------------------------------------------------

    fn draw(&self, c: &mut Canvas) {
        c.clear(C_BG);
        self.draw_sidebar(c);
        self.draw_main(c);
        if self.modal_open {
            self.draw_modal(c);
        }
        if let Some((msg, until)) = &self.toast {
            if Instant::now() < *until {
                self.draw_toast(c, msg);
            }
        }
    }

    fn draw_sidebar(&self, c: &mut Canvas) {
        c.fill_rect(0, 0, SIDEBAR_W, WIN_H, C_SIDEBAR);
        c.fill_rect(SIDEBAR_W - 1, 0, 1, WIN_H, C_BORDER);
        // Brand mark.
        c.fill_rounded_rect(20, 20, 30, 30, 8.0, C_BRAND);
        let _ = c.draw_text_centered(35.0, 35.0, 26.0, "C", 18.0, true, 0xFFFFFF);
        let _ = c.draw_text(58.0, 42.0, "Clackwave", 20.0, true, C_TEXT);
        let _ = c.draw_text(59.0, 60.0, "keyboard sounds", 10.0, false, C_MUTED);
        c.fill_rect(20, 84, 186, 1, C_BORDER);

        // Master volume.
        let _ = c.draw_text(24.0, 112.0, "MASTER VOLUME", 10.0, true, C_DIM);
        let vol_text = format!("{}%", self.settings.volume);
        let vw = c.text_width(&vol_text, 13.0, true);
        let _ = c.draw_text(204.0 - vw, 112.0, &vol_text, 13.0, true, C_TEXT);
        let (x0, x1) = volume_track_rect();
        let track_w = x1 - x0;
        c.fill_rounded_rect_alpha(x0.round() as i32, 133, track_w.round() as i32, 6, 3.0, C_BORDER_HI, 255);
        let pct = self.settings.volume.min(100) as f32 / 100.0;
        let fill_w = (track_w * pct).max(6.0).round() as i32;
        c.fill_rounded_rect(x0.round() as i32, 133, fill_w, 6, 3.0, C_BRAND);
        let thumb_x = x0 + track_w * pct;
        c.fill_circle(thumb_x, 136.0, 8.0, C_TEXT);
        c.fill_circle(thumb_x, 136.0, 3.0, C_BRAND);

        // Engine status card.
        c.fill_rounded_rect(14, 172, 198, 126, 12.0, C_PANEL);
        c.stroke_rounded_rect(14, 172, 198, 126, 12.0, 1.0, C_BORDER);
        let _ = c.draw_text(28.0, 196.0, "ENGINE", 10.0, true, C_DIM);
        let device_ok = self.audio.shared.device_ok.load(Ordering::Relaxed);
        let muted = self.settings.muted;
        let rate = self.audio.shared.sample_rate.load(Ordering::Relaxed);
        let (dot, status) = if device_ok {
            if muted {
                (C_AMBER, "Muted")
            } else {
                (C_GREEN, "Listening")
            }
        } else {
            (C_DIM, "Opening audio\u{2026}")
        };
        c.fill_circle(34.0, 215.0, 4.0, dot);
        let _ = c.draw_text(46.0, 220.0, status, 13.0, true, C_TEXT);
        let _ = c.draw_text_clipped(28.0, 238.0, 172.0, "PulseAudio / ALSA shared output", 10.5, false, C_MUTED);
        let fmt_line = if rate > 0 {
            format!("{} kHz stereo \u{00B7} {:.0} ms buffer", rate / 1000, self.audio.shared.latency_ms())
        } else {
            "No output device open yet".to_string()
        };
        let _ = c.draw_text_clipped(28.0, 254.0, 172.0, &fmt_line, 10.5, false, C_MUTED);
        let period_line = if rate > 0 {
            format!("{:.0} ms period \u{00B7} 16-bit PCM", self.audio.shared.period_ms())
        } else {
            String::new()
        };
        let _ = c.draw_text_clipped(28.0, 270.0, 172.0, &period_line, 10.5, false, C_MUTED);
        let input_line = format!("Input: {}", self.input_desc);
        let _ = c.draw_text_clipped(28.0, 286.0, 172.0, &input_line, 10.5, false, C_MUTED);

        // Start at login row.
        let ar = autostart_rect();
        let _ = c.draw_text_vcenter(24.0, ar.center().1, "Start at login", 12.5, false, C_TEXT);
        let on = self.settings.start_with_windows;
        let tx = 160;
        let ty = ar.y + 9;
        c.fill_rounded_rect(tx, ty, 40, 22, 11.0, if on { C_GREEN } else { C_BORDER_HI });
        let kx = if on { (tx + 40 - 11) as f32 } else { (tx + 11) as f32 };
        c.fill_circle(kx, ty as f32 + 11.0, 8.0, 0xFFFFFF);

        // Credits and Quit buttons.
        let cr = credits_btn_rect();
        c.fill_rounded_rect(cr.x, cr.y, cr.w, cr.h, 9.0, C_PANEL);
        c.stroke_rounded_rect(cr.x, cr.y, cr.w, cr.h, 9.0, 1.0, C_BORDER);
        let _ = c.draw_text_centered(cr.center().0, cr.center().1, (cr.w - 12) as f32, "Credits & licenses", 12.5, false, C_TEXT_SOFT);
        let qr = quit_btn_rect();
        c.stroke_rounded_rect(qr.x, qr.y, qr.w, qr.h, 9.0, 1.0, C_BORDER);
        let _ = c.draw_text_centered(qr.center().0, qr.center().1, (qr.w - 12) as f32, "Quit Clackwave", 12.5, false, C_TEXT_SOFT);

        // Keyboard language selector (Auto follows the X11 default keyboard layout).
        let _ = c.draw_text(24.0, 472.0, "KEYBOARD LANGUAGE", 9.5, true, C_DIM);
        for (i, lang) in LANGUAGES.iter().enumerate() {
            let r = language_btn_rects()[i];
            let selected = self.settings.language == *lang;
            c.fill_rounded_rect(r.x, r.y, r.w, r.h, 9.0, if selected { 0x2A3142 } else { 0x1A1E28 });
            c.stroke_rounded_rect(r.x, r.y, r.w, r.h, 9.0, 1.0, if selected { C_TEXT_SOFT } else { C_BORDER });
            let _ = c.draw_text_centered(
                r.center().0,
                r.center().1,
                (r.w - 8) as f32,
                lang.button_label(),
                9.2,
                selected,
                if selected { C_TEXT } else { C_MUTED },
            );
        }

        // Footer.
        let _ = c.draw_text(24.0, 648.0, "Tip: Ctrl+Alt+M toggles the sounds.", 10.0, false, C_DIM);
        let _ = c.draw_text(24.0, 663.0, "Linux uses X11 / XWayland; there is no tray icon.", 10.0, false, C_DIM);
        let ver = format!("Version {}", win::APP_VERSION);
        let _ = c.draw_text(24.0, 694.0, &ver, 10.5, false, C_DIM);
    }

    fn draw_main(&self, c: &mut Canvas) {
        // Header.
        let _ = c.draw_text(COL_X, 56.0, "Choose your sound", 24.0, true, C_TEXT);
        let sub = format!("{} keyboard sound packs \u{2014} one distinct sound for every key", PACK_INFOS.len());
        let _ = c.draw_text_clipped(COL_X, 78.0, COL_W, &sub, 12.0, false, C_MUTED);

        // Sounds toggle.
        let on = !self.settings.muted;
        let label = if on { "Sounds On" } else { "Sounds Off" };
        let lw = c.text_width(label, 13.0, true);
        let _ = c.draw_text(954.0 - lw, 50.0, label, 13.0, true, if on { C_GREEN } else { C_MUTED });
        c.fill_rounded_rect(966, 34, 46, 24, 12.0, if on { C_GREEN } else { C_BORDER_HI });
        let knob_x = if on { 966.0 + 46.0 - 12.0 } else { 966.0 + 12.0 };
        c.fill_circle(knob_x, 46.0, 9.0, 0xFFFFFF);

        // "Now playing" hero card.
        let info: &PackInfo = &PACK_INFOS[self.pack_index];
        let accent = info.accent_rgb;
        c.fill_rounded_rect(COL_X as i32, 100, COL_W as i32, 150, 14.0, C_PANEL);
        c.stroke_rounded_rect(COL_X as i32, 100, COL_W as i32, 150, 14.0, 1.0, C_BORDER);
        c.fill_rounded_rect(274, 122, 44, 44, 11.0, accent);
        let initial = info.name.chars().next().map(|ch| ch.to_string()).unwrap_or_default();
        let _ = c.draw_text_centered(296.0, 144.0, 36.0, &initial, 20.0, true, 0xFFFFFF);
        let _ = c.draw_text(334.0, 130.0, "NOW PLAYING", 10.0, true, C_DIM);
        let _ = c.draw_text_clipped(334.0, 155.0, 520.0, info.name, 21.0, true, C_TEXT);
        let kind_line = format!("{} \u{00B7} {}", info.kind.label(), info.subtitle);
        let _ = c.draw_text_clipped(334.0, 177.0, 540.0, &kind_line, 12.0, false, C_MUTED);
        let desc_lines = wrap_text(c, info.description, 11.5, false, 530.0, 2);
        for (i, line) in desc_lines.iter().enumerate() {
            let _ = c.draw_text_clipped(334.0, 200.0 + i as f32 * 16.0, 540.0, line, 11.5, false, C_TEXT_SOFT);
        }
        let stats = format!(
            "{} untouched recordings \u{00B7} {} tuned variants \u{00B7} {}",
            info.untouched_keys, info.variant_keys, info.upstream_name
        );
        let _ = c.draw_text_clipped(274.0, 238.0, 720.0, &stats, 10.5, false, C_DIM);
        let pr = preview_btn_rect();
        c.fill_rounded_rect(pr.x, pr.y, pr.w, pr.h, 10.0, accent);
        let _ = c.draw_text_centered(pr.center().0, pr.center().1, (pr.w - 10) as f32, "Hear preview", 11.5, true, 0xFFFFFF);

        // Pack picker: header with pager controls, then 4 x 2 cards for the current page.
        let pages = pack_page_count().max(1);
        let page = self.pack_page.min(pages - 1);
        let _ = c.draw_text(COL_X, 278.0, "Sound packs", 13.5, true, C_TEXT);
        let total = format!("{} packs", PACK_INFOS.len());
        let tw = c.text_width(&total, 10.5, false);
        let _ = c.draw_text(COL_X + COL_W - 124.0 - tw, 277.0, &total, 10.5, false, C_DIM);
        if pages > 1 {
            let pr = pack_prev_rect();
            let nr = pack_next_rect();
            for (r, glyph) in [(pr, "<"), (nr, ">")] {
                c.fill_rounded_rect(r.x, r.y, r.w, r.h, 8.0, C_PANEL);
                c.stroke_rounded_rect(r.x, r.y, r.w, r.h, 8.0, 1.0, C_BORDER_HI);
                let _ = c.draw_text_centered(r.center().0, r.center().1, (r.w - 6) as f32, glyph, 11.0, true, C_TEXT_SOFT);
            }
            let page_txt = format!("{} / {}", page + 1, pages);
            let _ = c.draw_text_centered((pr.x + pr.w + nr.x) as f32 / 2.0, pr.center().1, (nr.x - pr.x - pr.w) as f32, &page_txt, 10.5, false, C_TEXT_SOFT);
        }
        for slot in 0..PACK_PAGE_SIZE {
            let i = page * PACK_PAGE_SIZE + slot;
            if i >= PACK_INFOS.len() {
                break;
            }
            let pinfo = &PACK_INFOS[i];
            let r = pack_slot_rect(slot);
            let selected = i == self.pack_index;
            let bg = if selected { C_PANEL_SEL } else { C_PANEL };
            c.fill_rounded_rect(r.x, r.y, r.w, r.h, 11.0, bg);
            if selected {
                c.stroke_rounded_rect(r.x, r.y, r.w, r.h, 11.0, 1.6, pinfo.accent_rgb);
            } else {
                c.stroke_rounded_rect(r.x, r.y, r.w, r.h, 11.0, 1.0, C_BORDER);
            }
            c.fill_rounded_rect(r.x + 12, r.y + 12, 9, 9, 3.0, pinfo.accent_rgb);
            let name_w = if selected { (r.w - 24 - 54) as f32 } else { (r.w - 24) as f32 };
            let _ = c.draw_text_clipped((r.x + 28) as f32, (r.y + 24) as f32, name_w, pinfo.name, 12.5, true, C_TEXT);
            if selected {
                let bx = r.x + r.w - 12 - 46;
                let by = r.y + 10;
                c.fill_rounded_rect(bx, by, 46, 16, 8.0, pinfo.accent_rgb);
                let _ = c.draw_text_centered((bx + 23) as f32, (by + 8) as f32, 42.0, "Loaded", 8.5, true, 0xFFFFFF);
            }
            let _ = c.draw_text_clipped((r.x + 12) as f32, (r.y + 45) as f32, (r.w - 24) as f32, pinfo.short, 10.0, false, C_TEXT_SOFT);
            let _ = c.draw_text_clipped((r.x + 12) as f32, (r.y + 63) as f32, (r.w - 24) as f32, pinfo.subtitle, 9.5, false, C_DIM);
        }

        // Live keyboard.
        let lang = self.settings.language.resolve();
        let kb_title = format!("Live keyboard  \u{00B7}  {}", lang.name());
        let _ = c.draw_text(COL_X, 484.0, &kb_title, 13.5, true, C_TEXT);
        let hint = "Press any key on your keyboard or click a keycap to hear it";
        let hw = c.text_width(hint, 10.5, false);
        let _ = c.draw_text(COL_X + COL_W - hw, 484.0, hint, 10.5, false, C_DIM);
        for (id, code, r) in key_rects(lang) {
            let label = layout::keycap_label(lang, code);
            let pressed = (id as usize) < self.pressed_keys.len() && self.pressed_keys[id as usize];
            let px = if c.text_width(label, 11.0, pressed) > (r.w - 6) as f32 { 8.5 } else { 11.0 };
            if pressed {
                c.fill_rounded_rect(r.x, r.y, r.w, r.h, 6.0, accent);
                c.stroke_rounded_rect(r.x, r.y, r.w, r.h, 6.0, 1.0, 0xFFFFFF);
                let _ = c.draw_text_centered(r.center().0, r.center().1, (r.w - 6) as f32, label, px, true, 0xFFFFFF);
            } else {
                c.fill_rounded_rect(r.x, r.y, r.w, r.h, 6.0, C_PANEL);
                c.stroke_rounded_rect(r.x, r.y, r.w, r.h, 6.0, 1.0, C_BORDER);
                let _ = c.draw_text_centered(r.center().0, r.center().1, (r.w - 6) as f32, label, px, false, C_TEXT_SOFT);
            }
        }
    }

    fn draw_modal(&self, c: &mut Canvas) {
        c.fill_rect_alpha(0, 0, WIN_W, WIN_H, 0x000000, 150);
        let m = modal_rect();
        c.fill_rounded_rect(m.x, m.y, m.w, m.h, 16.0, C_PANEL);
        c.stroke_rounded_rect(m.x, m.y, m.w, m.h, 16.0, 1.0, C_BORDER_HI);
        let _ = c.draw_text((m.x + 32) as f32, (m.y + 44) as f32, "Credits & licenses", 19.0, true, C_TEXT);
        c.fill_rect(m.x + 32, m.y + 60, m.w - 64, 1, C_BORDER);
        let body_x = (m.x + 32) as f32;
        let body_w = (m.w - 64) as f32;
        let mut y = (m.y + 86) as f32;
        let max_y = (m.y + 334) as f32;
        let credit = "Keyboard sounds from Mechvibes (https://mechvibes.com) and community authors";
        let _ = c.draw_text_clipped(body_x, y, body_w, credit, 12.5, true, C_TEXT);
        y += 22.0;
        let inv = format!(
            "Clackwave {} \u{2014} MIT License. Built with Rust crates under MIT OR Apache-2.0, the community pack audio under CC BY 4.0 or MIT as credited in CREDITS.md, and the embedded DejaVu Sans font. Full notices: CREDITS.md, LICENSE and the licenses/ folder.",
            win::APP_VERSION
        );
        let paragraphs: [&str; 3] = [
            "Sound recordings from Mechvibes (Hai Nguyen) and community sound-pack authors, licensed under Creative Commons Attribution 4.0 (CC BY 4.0) or MIT. Clackwave slices, trims, loudness-levels, tunes and repairs the recordings; it is independent software and is not affiliated with Mechvibes.",
            &inv,
            "Privacy: key events are used only to choose a sound and light the on-screen keyboard. Nothing is stored, logged or sent; typed text is never recorded.",
        ];
        'outer: for para in paragraphs {
            for line in wrap_text(c, para, 12.0, false, body_w, 20) {
                if y > max_y {
                    break 'outer;
                }
                let _ = c.draw_text_clipped(body_x, y, body_w, &line, 12.0, false, C_TEXT_SOFT);
                y += 17.0;
            }
            y += 8.0;
        }
        let cb = modal_close_rect();
        c.fill_rounded_rect(cb.x, cb.y, cb.w, cb.h, 9.0, C_BRAND);
        let _ = c.draw_text_centered(cb.center().0, cb.center().1, (cb.w - 12) as f32, "Close", 12.5, true, 0xFFFFFF);
    }

    fn draw_toast(&self, c: &mut Canvas, msg: &str) {
        let tw = c.text_width(msg, 12.0, false);
        let w = (tw + 36.0).ceil() as i32;
        let x = SIDEBAR_W + (WIN_W - SIDEBAR_W - w) / 2;
        let y = 688;
        c.fill_rounded_rect(x, y, w, 26, 13.0, 0x232836);
        c.stroke_rounded_rect(x, y, w, 26, 13.0, 1.0, C_BORDER_HI);
        let _ = c.draw_text_centered((x as f32) + w as f32 / 2.0, y as f32 + 13.0, (w - 12) as f32, msg, 12.0, false, C_TEXT);
    }
}

fn intern(conn: &RustConnection, name: &[u8]) -> Result<Atom, String> {
    conn.intern_atom(false, name)
        .map_err(|e| e.to_string())?
        .reply()
        .map_err(|e| e.to_string())
        .map(|r| r.atom)
}

fn try_enable_xinput2(conn: &RustConnection, root: u32) -> Result<(), String> {
    use x11rb::connection::RequestConnection;
    let info = conn
        .extension_information(xinput::X11_EXTENSION_NAME)
        .map_err(|e| e.to_string())?;
    if info.is_none() {
        return Err("XInput extension is not available on this X server".to_string());
    }
    let mask = x11rb::protocol::xinput::XIEventMask::RAW_KEY_PRESS | x11rb::protocol::xinput::XIEventMask::RAW_KEY_RELEASE;
    let masks = [xinput::EventMask { deviceid: 1 /* XIAllMasterDevices */, mask: vec![mask] }];
    conn.xinput_xi_select_events(root, &masks).map_err(|e| e.to_string())?;
    conn.flush().map_err(|e| e.to_string())?;
    Ok(())
}

pub fn run(opts: UiOptions) -> i32 {
    match run_inner(opts) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("Clackwave: {e}");
            1
        }
    }
}

fn run_inner(opts: UiOptions) -> Result<i32, String> {
    let tracer = opts.tracer.clone();
    let (conn, screen_num) = RustConnection::connect(None).map_err(|e| {
        format!("cannot open X display (is DISPLAY set?): {e}")
    })?;
    let (root, root_visual, root_depth, black_pixel) = {
        let setup = conn.setup();
        let s = setup.roots.get(screen_num).ok_or_else(|| "X screen not found".to_string())?;
        (s.root, s.root_visual, s.root_depth, s.black_pixel)
    };

    let wm_protocols = intern(&conn, b"WM_PROTOCOLS")?;
    let wm_delete_window = intern(&conn, b"WM_DELETE_WINDOW")?;
    let net_wm_name = intern(&conn, b"_NET_WM_NAME")?;
    let utf8_string = intern(&conn, b"UTF8_STRING")?;
    let net_wm_pid = intern(&conn, b"_NET_WM_PID")?;
    let selection_atom = intern(&conn, b"CLACKWAVE_SELECTION")?;
    let show_atom = intern(&conn, b"CLACKWAVE_SHOW")?;
    let wm_class = intern(&conn, b"WM_CLASS")?;

    // Auto language detection: the root-window _XKB_RULES_NAMES property holds NUL-separated
    // rules/model/layout/variant/options; the first layout entry (e.g. "es") is the XKB default.
    // When the property is absent, layout.rs falls back to XKB_DEFAULT_LAYOUT and the locale.
    if let Ok(xkb_atom) = intern(&conn, b"_XKB_RULES_NAMES") {
        if let Ok(cookie) = conn.get_property(false, root, xkb_atom, AtomEnum::STRING, 0, 1024) {
            if let Ok(reply) = cookie.reply() {
                if let Some(is_spanish) = layout::xkb_rules_names_is_spanish(&reply.value) {
                    layout::set_detected_xkb_layout(is_spanish);
                    tracer.line(&format!("ui: xkb default layout detected spanish={is_spanish}"));
                }
            }
        }
    }

    // Single instance: if another window owns the selection, ask it to show and exit.
    let owner = conn
        .get_selection_owner(selection_atom)
        .map_err(|e| e.to_string())?
        .reply()
        .map_err(|e| e.to_string())?
        .owner;
    if owner != 0 {
        let ev = ClientMessageEvent::new(32, owner, show_atom, ClientMessageData::from([0u32; 5]));
        let _ = conn.send_event(false, owner, EventMask::NO_EVENT, ev);
        let _ = conn.flush();
        tracer.line("app: second instance asked the running copy to show its window");
        return Ok(0);
    }

    let win = conn.generate_id().map_err(|e| e.to_string())?;
    let aux = CreateWindowAux::new()
        .background_pixel(C_BG)
        .border_pixel(black_pixel)
        .event_mask(
            EventMask::EXPOSURE
                | EventMask::STRUCTURE_NOTIFY
                | EventMask::BUTTON_PRESS
                | EventMask::BUTTON_RELEASE
                | EventMask::POINTER_MOTION
                | EventMask::KEY_PRESS,
        );
    conn.create_window(
        COPY_DEPTH_FROM_PARENT,
        win,
        root,
        0,
        0,
        WIN_W as u16,
        WIN_H as u16,
        0,
        WindowClass::INPUT_OUTPUT,
        root_visual,
        &aux,
    )
    .map_err(|e| e.to_string())?;

    // Window properties: class, UTF-8 title, PID, WM_DELETE_WINDOW protocol.
    conn.change_property8(PropMode::REPLACE, win, wm_class, AtomEnum::STRING, b"clackwave\0Clackwave\0")
        .map_err(|e| e.to_string())?;
    conn.change_property8(PropMode::REPLACE, win, net_wm_name, utf8_string, b"Clackwave")
        .map_err(|e| e.to_string())?;
    conn.change_property32(PropMode::REPLACE, win, net_wm_pid, AtomEnum::CARDINAL, &[std::process::id()])
        .map_err(|e| e.to_string())?;
    conn.change_property32(PropMode::REPLACE, win, wm_protocols, AtomEnum::ATOM, &[wm_delete_window])
        .map_err(|e| e.to_string())?;

    let gc = conn.generate_id().map_err(|e| e.to_string())?;
    conn.create_gc(gc, win, &CreateGCAux::new().foreground(black_pixel).background(black_pixel))
        .map_err(|e| e.to_string())?;

    // Claim single-instance ownership; if someone else won the race, hand over to them.
    conn.set_selection_owner(win, selection_atom, CURRENT_TIME)
        .map_err(|e| e.to_string())?;
    let winner = conn
        .get_selection_owner(selection_atom)
        .map_err(|e| e.to_string())?
        .reply()
        .map_err(|e| e.to_string())?
        .owner;
    if winner != win {
        if winner != 0 {
            let ev = ClientMessageEvent::new(32, winner, show_atom, ClientMessageData::from([0u32; 5]));
            let _ = conn.send_event(false, winner, EventMask::NO_EVENT, ev);
            let _ = conn.flush();
        }
        return Ok(0);
    }

    if !opts.background {
        conn.map_window(win).map_err(|e| e.to_string())?;
        conn.flush().map_err(|e| e.to_string())?;
    }

    // ---- Audio + pack ----
    let pack_index = opts.settings.pack_index();
    let audio = AudioEngine::spawn(opts.settings.volume, opts.settings.muted, tracer.clone());
    match packs::load_pack(pack_index, 48000) {
        Ok(pack) => audio.send(AudioCmd::SetPack { pack: Arc::new(pack), index: pack_index }),
        Err(e) => tracer.line(&format!("ui: failed to load initial pack: {e}")),
    }

    // ---- Input: evdev first, XInput2 fallback ----
    let (notice_tx, notice_rx): (Sender<InputNotice>, Receiver<InputNotice>) = mpsc::channel();
    let input_result = InputHandle::spawn(&audio, Some(notice_tx.clone()), tracer.clone());
    let (input_handle, input_desc, xinput_enabled, dropped) = match input_result {
        Ok(h) => {
            let desc = format!("evdev ({} device{})", h.devices, if h.devices == 1 { "" } else { "s" });
            let dropped = Arc::clone(&h.dropped);
            (Some(h), desc, false, dropped)
        }
        Err(e) => {
            tracer.line(&format!("input: evdev unavailable: {e}"));
            match try_enable_xinput2(&conn, root) {
                Ok(()) => (None, "XInput2 raw events (fallback)".to_string(), true, Arc::new(AtomicU64::new(0))),
                Err(e2) => {
                    tracer.line(&format!("input: XInput2 fallback unavailable: {e2}"));
                    (None, "unavailable (see README)".to_string(), false, Arc::new(AtomicU64::new(0)))
                }
            }
        }
    };

    let mut ui = Ui {
        settings: opts.settings,
        data_dir: opts.data_dir,
        exe_path: opts.exe_path,
        pack_index,
        pack_page: pack_index / PACK_PAGE_SIZE,
        audio,
        input_handle,
        input_desc,
        xinput_enabled,
        xkey_state: KeyState::new(),
        dropped,
        pressed_keys: [false; 128],
        dragging_volume: false,
        modal_open: false,
        toast: None,
        dirty: true,
        quit: false,
        tracer: tracer.clone(),
    };

    let mut canvas = Canvas::new(WIN_W as usize, WIN_H as usize, C_BG);
    let mut last_status = Instant::now();
    let mut last_sig: (bool, u32, u32, u32) = (false, 0, 0, 0);
    let mut mapped_once = !opts.background;

    'main: loop {
        // X events.
        loop {
            match conn.poll_for_event() {
                Ok(Some(ev)) => match ev {
                    Event::Expose(e) => {
                        if e.window == win && e.count == 0 {
                            ui.dirty = true;
                        }
                    }
                    Event::ButtonPress(e) if e.event == win => {
                        if e.detail == 1 {
                            ui.press(e.event_x as i32, e.event_y as i32);
                        } else if !ui.modal_open && e.detail == 4 {
                            ui.change_page(-1);
                        } else if !ui.modal_open && e.detail == 5 {
                            ui.change_page(1);
                        }
                    }
                    Event::ButtonRelease(e) if e.event == win => {
                        if e.detail == 1 {
                            ui.release();
                        }
                    }
                    Event::MotionNotify(e) if e.event == win => {
                        ui.motion(e.event_x as i32, e.event_y as i32);
                    }
                    Event::KeyPress(e) if e.event == win => {
                        // Escape (X11 keycode 9) closes the credits modal.
                        if e.detail == 9 && ui.modal_open {
                            ui.modal_open = false;
                            ui.dirty = true;
                        }
                    }
                    Event::ClientMessage(e) => {
                        if e.window == win && e.type_ == show_atom {
                            let _ = conn.map_window(win);
                            let _ = conn.configure_window(
                                win,
                                &ConfigureWindowAux::new()
                                    .width(WIN_W as u32)
                                    .height(WIN_H as u32)
                                    .stack_mode(StackMode::ABOVE),
                            );
                            let _ = conn.flush();
                            mapped_once = true;
                            ui.dirty = true;
                            tracer.line("ui: show requested by second instance");
                        }
                    }
                    Event::DestroyNotify(e) if e.window == win => {
                        ui.quit = true;
                    }
                    Event::XinputRawKeyPress(e) => {
                        if ui.xinput_enabled && e.detail > 8 {
                            let code = (e.detail - 8) as u16;
                            ui.handle_xinput_key(code, true, &notice_tx);
                        }
                    }
                    Event::XinputRawKeyRelease(e) => {
                        if ui.xinput_enabled && e.detail > 8 {
                            let code = (e.detail - 8) as u16;
                            ui.handle_xinput_key(code, false, &notice_tx);
                        }
                    }
                    Event::Error(e) => {
                        tracer.line(&format!("x11: protocol error {:?}", e));
                    }
                    _ => {}
                },
                Ok(None) => break,
                Err(e) => {
                    tracer.line(&format!("x11: connection error: {e}"));
                    ui.quit = true;
                    break;
                }
            }
        }

        // Input notices (key highlights, mute hotkey).
        while let Ok(n) = notice_rx.try_recv() {
            ui.handle_notice(n);
        }

        // Periodic engine-status refresh.
        if last_status.elapsed() >= Duration::from_millis(200) {
            last_status = Instant::now();
            let sig = (
                ui.audio.shared.device_ok.load(Ordering::Relaxed),
                ui.audio.shared.sample_rate.load(Ordering::Relaxed),
                ui.audio.shared.buffer_frames.load(Ordering::Relaxed),
                ui.audio.shared.restarts.load(Ordering::Relaxed),
            );
            if sig != last_sig {
                last_sig = sig;
                ui.dirty = true;
            }
        }

        // Toast expiry.
        if let Some((_, until)) = &ui.toast {
            if Instant::now() >= *until {
                ui.toast = None;
                ui.dirty = true;
            }
        }

        if ui.quit {
            break 'main;
        }

        if ui.dirty && (mapped_once || true) {
            ui.draw(&mut canvas);
            let bytes: &[u8] = unsafe {
                std::slice::from_raw_parts(canvas.pixels.as_ptr() as *const u8, canvas.pixels.len() * 4)
            };
            let _ = conn.put_image(
                ImageFormat::Z_PIXMAP,
                win,
                gc,
                WIN_W as u16,
                WIN_H as u16,
                0,
                0,
                0,
                root_depth as u8,
                bytes,
            );
            let _ = conn.flush();
            ui.dirty = false;
        }

        std::thread::sleep(Duration::from_millis(8));
    }

    if let Some(mut h) = ui.input_handle.take() {
        h.shutdown();
    }
    ui.audio.shutdown();
    tracer.line("ui: exit");
    Ok(0)
}
