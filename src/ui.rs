//! Native Win32 + GDI+ user interface: window, tray, layout, painting and event handling.
//!
//! The window is entirely custom-drawn into one GDI+ back buffer (no child controls). Layout
//! numbers are logical 96-DPI pixels; the GDI+ world transform scales them to the window DPI.

use std::cell::Cell;
use std::ffi::c_void;
use std::path::PathBuf;
use std::ptr;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use windows_sys::Win32::Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, UpdateWindow, PAINTSTRUCT};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::{
    GetDpiForSystem, GetDpiForWindow, SetProcessDpiAwarenessContext,
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRectEx, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClientRect,
    GetMessageW, IsIconic, IsWindowVisible, KillTimer, LoadCursorW, LoadIconW, PostMessageW, PostQuitMessage, RegisterClassW,
    RegisterWindowMessageW, SetCursor, SetForegroundWindow, SetTimer, SetWindowPos, ShowWindow,
    SystemParametersInfoW, TranslateMessage, HTCLIENT, IDC_ARROW, IDC_HAND, MINMAXINFO, MSG,
    SPI_GETWORKAREA, SW_HIDE, SW_SHOWNORMAL, SWP_NOACTIVATE, SWP_NOZORDER, WNDCLASSW, WM_CLOSE,
    WM_DESTROY, WM_DPICHANGED, WM_ERASEBKGND, WM_GETMINMAXINFO, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WM_SETCURSOR, WM_SIZE, WM_TIMER, WS_OVERLAPPEDWINDOW,
};

use crate::audio::{AudioCmd, AudioEngine};
use crate::config::{self, Settings};
use crate::gfx::{mix_rgb, shade, text_on, Align, Family, Gfx, GpGraphics, RectF};
use crate::input::InputHandle;
use crate::keys;
use crate::layout::{self, KeyboardLayout, Language};
use crate::packs::{self, PackInfo, PACK_INFOS};
use crate::trace::Tracer;
use crate::tray::{self, Tray};
use crate::update::{self, UpdateInfo, UpdateState};
use crate::win::{
    self, wide, APP_NAME, APP_VERSION, CMD_TRAY_OPEN, CMD_TRAY_QUIT, CMD_TRAY_TOGGLE_SOUND, WINDOW_CLASS,
    WINDOW_TITLE, WM_APP_HOTKEY, WM_APP_KEY, WM_APP_SHOW, WM_APP_TRAY, WM_APP_TRAY_CMD, WM_APP_UPDATE,
};

// ---------------------------------------------------------------------------
// Palette
// ---------------------------------------------------------------------------

const C_BG: u32 = 0x0A0B0D;
const C_SIDEBAR: u32 = 0x0C0D0F;
const C_PANEL: u32 = 0x121316;
const C_PANEL2: u32 = 0x17181C;
const C_BORDER: u32 = 0x1F2024;
const C_BORDER_HI: u32 = 0x2E3036;
const C_TEXT: u32 = 0xF4F5F7;
const C_TEXT_SOFT: u32 = 0xC8CBD1;
const C_MUTED: u32 = 0x9AA0A8;
const C_DIM: u32 = 0x686D75;
const C_BRAND: u32 = 0xFF4B5C;
const C_GREEN: u32 = 0x3DDC97;
const C_AMBER: u32 = 0xFFB454;
/// Fixed interface accent. The chrome never re-themes itself when the sound pack changes;
/// pack colors only appear inside each pack's own icon and the hero artwork.
const C_ACCENT: u32 = 0xE9EBF0;

/// Not exported by every windows-sys release; value from WinUser.h.
const WM_MOUSELEAVE: u32 = 0x02A3;

const fn a(rgb: u32, alpha: u8) -> u32 {
    ((alpha as u32) << 24) | (rgb & 0x00FF_FFFF)
}

fn detail(accent: u32) -> u32 {
    mix_rgb(accent, 0xFFFFFF, 0.22)
}

/// Groups the digits of a counter with thousands separators: 1234567 -> "1,234,567".
fn format_count(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

// ---------------------------------------------------------------------------
// Layout constants and visual keyboard
// ---------------------------------------------------------------------------

const SIDEBAR_W: f32 = 264.0;
const DEFAULT_CLIENT_W: f32 = 1240.0;
const DEFAULT_CLIENT_H: f32 = 860.0;
const MIN_CLIENT_W: f32 = 980.0;
const MIN_CLIENT_H: f32 = 640.0;
const TOP_PAD: f32 = 30.0;
const HEADER_H: f32 = 96.0;
const HERO_H: f32 = 176.0;
const HERO_GAP: f32 = 18.0;
const KB_HEADER_H: f32 = 48.0;
const KB_KEY_H: f32 = 42.0;
const KB_KEY_GAP: f32 = 6.0;
const KB_PAD_X: f32 = 20.0;
const KB_BOTTOM_PAD: f32 = 18.0;
const PACK_CARD_H: f32 = 66.0;
const PACK_CARD_GAP: f32 = 12.0;
const PACK_ROW_GAP: f32 = 10.0;
const ANIM_TIMER_ID: usize = 1;
const ANIM_TIMER_MS: u32 = 16;
const NAV_ITEM_H: f32 = 46.0;
const NAV_ITEM_GAP: f32 = 6.0;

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

// 65% layout, 16 units wide. Column 16 holds Del/PgUp/PgDn; the arrow cluster sits at columns
// 13-16 of the bottom rows with Up at column 14 (directly above Down).
// ISO bottom letter row used when the Spanish layout is active: short left Shift (1.25u) plus the
// extra < > key (IntlBackslash, ISO 102nd key) before Z, keeping the same 16-unit width.
static KB_ROW3_ISO: &[VKey] = &[
    vk("Shift", "ShiftLeft", 1.25), vk("< >", "IntlBackslash", 1.0), vk("Z", "KeyZ", 1.0), vk("X", "KeyX", 1.0),
    vk("C", "KeyC", 1.0), vk("V", "KeyV", 1.0), vk("B", "KeyB", 1.0), vk("N", "KeyN", 1.0),
    vk("M", "KeyM", 1.0), vk(",", "Comma", 1.0), vk(".", "Period", 1.0), vk("/", "Slash", 1.0),
    vk("Shift", "ShiftRight", 1.75), vk("↑", "ArrowUp", 1.0), sp(1.0),
];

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
        vk("Shift", "ShiftRight", 1.75), vk("↑", "ArrowUp", 1.0), sp(1.0),
    ],
    &[
        vk("Ctrl", "ControlLeft", 1.25), vk("Win", "MetaLeft", 1.25), vk("Alt", "AltLeft", 1.25),
        vk("Space", "Space", 6.25), vk("Alt", "AltRight", 1.0), vk("Menu", "ContextMenu", 1.0),
        vk("Ctrl", "ControlRight", 1.0), vk("←", "ArrowLeft", 1.0), vk("↓", "ArrowDown", 1.0),
        vk("→", "ArrowRight", 1.0),
    ],
];

// ---------------------------------------------------------------------------
// Hit targets and layout
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Page {
    Home,
    Settings,
    About,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Target {
    None,
    Nav(Page),
    VolumeTrack,
    SoundsToggle,
    PreviewBtn,
    Key(u16),
    Pack(usize),
    Autostart,
    Elevate,
    Language(Language),
    CreditsOpen,
    Quit,
    ModalClose,
    ModalSite,
    ModalDone,
    UpdateCheck,
    AutoUpdateCheck,
    UpdateNow,
    UpdateLater,
    UpdateSkip,
    UpdateClose,
}

impl Target {
    fn clickable(self) -> bool {
        !matches!(self, Target::None)
    }
}

#[derive(Clone, Copy)]
struct KeyHit {
    id: u16,
    code: &'static str,
    rect: RectF,
}

struct Layout {
    w: f32,
    h: f32,
    main_view: RectF,
    content_x: f32,
    content_w: f32,
    header_title_y: f32,
    nav_items: [RectF; 3],
    hero: RectF,
    preview_btn: RectF,
    kb_panel: RectF,
    keys: Vec<KeyHit>,
    packs_title_y: f32,
    cards: Vec<RectF>,
    card_w: f32,
    content_height: f32,
    max_scroll: f32,
    volume_card: RectF,
    volume_track: RectF,
    volume_slider: RectF,
    language_card: RectF,
    autostart_card: RectF,
    autostart_row: RectF,
    autostart_toggle: RectF,
    language_btns: [RectF; 3],
    quit_btn: RectF,
    engine_card: RectF,
    admin_card: RectF,
    admin_btn: RectF,
    update_card: RectF,
    update_check_btn: RectF,
    update_now_btn: RectF,
    update_auto_row: RectF,
    update_auto_toggle: RectF,
    about_card: RectF,
    privacy_card: RectF,
    modal: RectF,
    modal_close: RectF,
    modal_site: RectF,
    modal_done: RectF,
    update_modal: RectF,
    update_modal_close: RectF,
    update_modal_now: RectF,
    update_modal_skip: RectF,
    update_modal_later: RectF,
    targets: Vec<(RectF, Target)>,
}

fn compute_layout(w: f32, h: f32, scroll_y: f32, lang: KeyboardLayout, page: Page) -> Layout {
    let main_w = (w - SIDEBAR_W).max(200.0);
    let content_w = (main_w - 96.0).clamp(320.0, 1000.0);
    let content_x = SIDEBAR_W + (main_w - content_w) * 0.5;
    let top = TOP_PAD - scroll_y;

    let header_title_y = top;

    // Sidebar navigation: Home / Settings / About.
    let nav_w = SIDEBAR_W - 32.0;
    let nav_top = 122.0;
    let nav_items = [
        RectF::new(16.0, nav_top, nav_w, NAV_ITEM_H),
        RectF::new(16.0, nav_top + NAV_ITEM_H + NAV_ITEM_GAP, nav_w, NAV_ITEM_H),
        RectF::new(16.0, nav_top + 2.0 * (NAV_ITEM_H + NAV_ITEM_GAP), nav_w, NAV_ITEM_H),
    ];

    let body_top = top + HEADER_H;

    // Home.
    let hero = RectF::new(content_x, body_top, content_w, HERO_H);
    let preview_btn = RectF::new(hero.right() - 158.0, hero.y + 108.0, 134.0, 34.0);
    let kb_panel_y = hero.bottom() + HERO_GAP;
    let kb_inner_w = (content_w - KB_PAD_X * 2.0).max(160.0);
    let kb_h = KB_HEADER_H + 5.0 * KB_KEY_H + 4.0 * KB_KEY_GAP + KB_BOTTOM_PAD;
    let kb_panel = RectF::new(content_x, kb_panel_y, content_w, kb_h);
    let unit = (kb_inner_w + KB_KEY_GAP) / 16.0;
    let mut keys = Vec::with_capacity(64);
    if page == Page::Home {
        let kx = kb_panel.x + KB_PAD_X;
        let ky = kb_panel.y + KB_HEADER_H;
        let rows: [&[VKey]; 5] = if lang == KeyboardLayout::Spanish {
            [KB_ROWS[0], KB_ROWS[1], KB_ROWS[2], KB_ROW3_ISO, KB_ROWS[4]]
        } else {
            [KB_ROWS[0], KB_ROWS[1], KB_ROWS[2], KB_ROWS[3], KB_ROWS[4]]
        };
        for (row_idx, row) in rows.iter().enumerate() {
            let mut cur = 0.0f32;
            for key in row.iter() {
                if !key.code.is_empty() {
                    if let Some(id) = keys::key_id(key.code) {
                        let rect = RectF::new(
                            kx + cur * unit,
                            ky + row_idx as f32 * (KB_KEY_H + KB_KEY_GAP),
                            key.units * unit - KB_KEY_GAP,
                            KB_KEY_H,
                        );
                        keys.push(KeyHit { id, code: key.code, rect });
                    }
                }
                cur += key.units;
            }
        }
    }

    let packs_title_y = kb_panel.bottom() + 24.0;
    let cards_top = packs_title_y + 34.0;
    let cols = 3usize;
    let rows = (PACK_INFOS.len() + cols - 1) / cols;
    let card_w = (content_w - PACK_CARD_GAP * (cols as f32 - 1.0)) / cols as f32;
    let mut cards = Vec::with_capacity(PACK_INFOS.len());
    if page == Page::Home {
        for i in 0..PACK_INFOS.len() {
            let col = i % cols;
            let row = i / cols;
            cards.push(RectF::new(
                content_x + col as f32 * (card_w + PACK_CARD_GAP),
                cards_top + row as f32 * (PACK_CARD_H + PACK_ROW_GAP),
                card_w,
                PACK_CARD_H,
            ));
        }
    }
    let cards_bottom = cards_top + rows as f32 * (PACK_CARD_H + PACK_ROW_GAP) - PACK_ROW_GAP;

    // Settings.
    let volume_card = RectF::new(content_x, body_top, content_w, 104.0);
    let volume_slider = RectF::new(volume_card.x + 24.0, volume_card.y + 60.0, (volume_card.w - 150.0).max(120.0), 6.0);
    let volume_track = RectF::new(volume_slider.x - 12.0, volume_slider.y - 17.0, volume_slider.w + 24.0, 40.0);
    let language_card = RectF::new(content_x, volume_card.bottom() + 14.0, content_w, 92.0);
    let language_btns = [
        RectF::new(language_card.x + 24.0, language_card.y + 50.0, 96.0, 26.0),
        RectF::new(language_card.x + 128.0, language_card.y + 50.0, 96.0, 26.0),
        RectF::new(language_card.x + 232.0, language_card.y + 50.0, 96.0, 26.0),
    ];
    let autostart_card = RectF::new(content_x, language_card.bottom() + 14.0, content_w, 60.0);
    let autostart_row = RectF::new(autostart_card.x + 24.0, autostart_card.y + 16.0, autostart_card.w - 48.0, 28.0);
    let autostart_toggle = RectF::new(autostart_card.right() - 24.0 - 38.0, autostart_row.y + 4.0, 38.0, 20.0);
    let engine_card = RectF::new(content_x, autostart_card.bottom() + 14.0, content_w, 170.0);
    let admin_card = RectF::new(content_x, engine_card.bottom() + 14.0, content_w, 64.0);
    let admin_btn = RectF::new(admin_card.right() - 24.0 - 210.0, admin_card.y + 16.0, 210.0, 32.0);
    let update_card = RectF::new(content_x, admin_card.bottom() + 14.0, content_w, 158.0);
    let update_check_btn = RectF::new(update_card.x + 24.0, update_card.y + 70.0, 104.0, 26.0);
    let update_now_btn = RectF::new(update_check_btn.right() + 10.0, update_check_btn.y, 104.0, 26.0);
    let update_auto_row = RectF::new(update_card.x + 24.0, update_card.y + 110.0, update_card.w - 48.0, 28.0);
    let update_auto_toggle = RectF::new(update_card.right() - 24.0 - 38.0, update_auto_row.y + 4.0, 38.0, 20.0);

    // About.
    let about_card = RectF::new(content_x, body_top, content_w, 128.0);
    let privacy_card = RectF::new(content_x, about_card.bottom() + 14.0, content_w, 104.0);
    let quit_btn = RectF::new(content_x, privacy_card.bottom() + 20.0, 190.0, 40.0);

    let content_height = match page {
        Page::Home => cards_bottom + scroll_y + 40.0,
        Page::Settings => update_card.bottom() + scroll_y + 40.0,
        Page::About => quit_btn.bottom() + scroll_y + 40.0,
    };
    let max_scroll = (content_height - h).max(0.0);

    let modal_w = 620.0f32.min(w - 32.0);
    let modal_h = 486.0f32.min(h - 32.0);
    let modal = RectF::new(((w - modal_w) * 0.5).max(16.0), ((h - modal_h) * 0.5).max(16.0), modal_w, modal_h);
    let modal_close = RectF::new(modal.right() - 46.0, modal.y + 16.0, 30.0, 30.0);
    let modal_site = RectF::new(modal.right() - 24.0 - 194.0, modal.bottom() - 24.0 - 36.0, 194.0, 36.0);
    let modal_done = RectF::new(modal_site.x - 12.0 - 92.0, modal_site.y, 92.0, 36.0);

    // Update dialog: shorter than the credits one, with three actions.
    let update_modal_w = 560.0f32.min(w - 32.0);
    let update_modal_h = 300.0f32.min(h - 32.0);
    let update_modal = RectF::new(
        ((w - update_modal_w) * 0.5).max(16.0),
        ((h - update_modal_h) * 0.5).max(16.0),
        update_modal_w,
        update_modal_h,
    );
    let update_modal_close = RectF::new(update_modal.right() - 46.0, update_modal.y + 16.0, 30.0, 30.0);
    let update_modal_later = RectF::new(update_modal.right() - 24.0 - 92.0, update_modal.bottom() - 24.0 - 36.0, 92.0, 36.0);
    let update_modal_skip = RectF::new(update_modal_later.x - 12.0 - 136.0, update_modal_later.y, 136.0, 36.0);
    let update_modal_now = RectF::new(update_modal_skip.x - 12.0 - 112.0, update_modal_skip.y, 112.0, 36.0);

    let main_view = RectF::new(SIDEBAR_W, 0.0, w - SIDEBAR_W, h);
    let mut targets = vec![
        (nav_items[0], Target::Nav(Page::Home)),
        (nav_items[1], Target::Nav(Page::Settings)),
        (nav_items[2], Target::Nav(Page::About)),
    ];
    match page {
        Page::Home => {
            targets.push((preview_btn, Target::PreviewBtn));
        }
        Page::Settings => {
            targets.push((volume_track, Target::VolumeTrack));
            targets.push((language_btns[0], Target::Language(Language::Auto)));
            targets.push((language_btns[1], Target::Language(Language::English)));
            targets.push((language_btns[2], Target::Language(Language::Spanish)));
            targets.push((autostart_row, Target::Autostart));
            targets.push((admin_btn, Target::Elevate));
            targets.push((update_check_btn, Target::UpdateCheck));
            targets.push((update_auto_row, Target::AutoUpdateCheck));
            targets.push((update_now_btn, Target::UpdateNow));
        }
        Page::About => {
            targets.push((quit_btn, Target::Quit));
        }
    }
    Layout {
        w, h, main_view, content_x, content_w, header_title_y, nav_items, hero, preview_btn,
        kb_panel, keys, packs_title_y, cards, card_w, content_height, max_scroll, volume_card, volume_track,
        volume_slider, language_card, autostart_card, autostart_row, autostart_toggle, language_btns,
        quit_btn, engine_card, admin_card, admin_btn, update_card, update_check_btn, update_now_btn,
        update_auto_row, update_auto_toggle,
        about_card, privacy_card, modal, modal_close, modal_site, modal_done, update_modal,
        update_modal_close, update_modal_now, update_modal_skip, update_modal_later, targets,
    }
}

// ---------------------------------------------------------------------------
// State
// ---------------------------------------------------------------------------

struct Toast {
    text: String,
    tint: u32,
    expires: Instant,
}

pub struct UiOptions {
    pub data_dir: PathBuf,
    pub settings: Settings,
    pub background: bool,
    pub allow_injected: bool,
    pub tracer: Tracer,
    pub exe_path: String,
    pub shot: Option<PathBuf>,
    pub shot_page: Option<String>,
    pub no_update_check: bool,
}

struct Ui {
    hwnd: HWND,
    hinstance: HINSTANCE,
    gfx: Gfx,
    audio: AudioEngine,
    input: Option<InputHandle>,
    input_error: Option<String>,
    settings: Settings,
    key_presses: u64,
    data_dir: PathBuf,
    allow_injected: bool,
    tracer: Tracer,
    exe_path: String,
    tray: Tray,
    cursor_hand: *mut c_void,
    cursor_arrow: *mut c_void,
    taskbar_created_msg: u32,
    startup_warnings: Vec<String>,
    no_update_check: bool,
    /// Shared with updater worker threads; they only touch this and PostMessageW.
    update_state: Arc<Mutex<UpdateState>>,
    /// Last update the user could install, kept so a failed install can be retried.
    last_update: Option<UpdateInfo>,

    mouse_x: f32,
    mouse_y: f32,
    mouse_inside: bool,
    hover: Target,
    dragging_volume: bool,
    preview_key: Option<u16>,
    preview_capture: bool,
    scroll_y: f32,
    page: Page,
    credits_open: bool,
    update_modal: bool,
    update_balloon_shown: bool,
    window_visible: bool,
    physical_down: [u64; 8],

    pulse: f32,
    anim_phase: f32,
    anim_running: bool,
    toast: Option<Toast>,
}

thread_local! {
    static UI_PTR: Cell<*mut Ui> = const { Cell::new(ptr::null_mut()) };
}

// ---------------------------------------------------------------------------
// Entry point
// ---------------------------------------------------------------------------

pub fn run(opts: UiOptions) -> i32 {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let hinstance = unsafe { GetModuleHandleW(ptr::null()) };
    let mut startup_warnings: Vec<String> = Vec::new();

    // Start audio and load the active pack before the window appears.
    let mut settings = opts.settings.clone();
    let mut audio = AudioEngine::spawn(settings.volume, settings.muted, opts.tracer.clone());
    audio.wait_init(Duration::from_millis(1500));
    let rate = {
        let r = audio.shared.sample_rate.load(Ordering::Relaxed);
        if r == 0 { 48_000 } else { r }
    };
    let mut pack_idx = settings.pack_index();
    let loaded_pack = match packs::load_pack(pack_idx, rate) {
        Ok(p) => Some(p),
        Err(e) => {
            startup_warnings.push(format!("Could not load the selected sound pack ({e})."));
            pack_idx = packs::default_pack_index();
            settings.pack_id = PACK_INFOS[pack_idx].id.to_string();
            packs::load_pack(pack_idx, rate).ok()
        }
    };
    if let Some(pack) = loaded_pack {
        audio.send(AudioCmd::SetPack { pack: Arc::new(pack), index: pack_idx });
    }

    let dpi = unsafe { GetDpiForSystem() }.max(96);
    let scale = dpi as f32 / 96.0;
    let class_name = wide(WINDOW_CLASS);
    let title = wide(WINDOW_TITLE);
    let hicon_res = unsafe { LoadIconW(hinstance, 1usize as *const u16) };
    let hicon = if hicon_res.is_null() { unsafe { LoadIconW(ptr::null_mut(), 32512usize as *const u16) } } else { hicon_res };
    let cursor_arrow = unsafe { LoadCursorW(ptr::null_mut(), IDC_ARROW) };
    let cursor_hand = unsafe { LoadCursorW(ptr::null_mut(), IDC_HAND) };
    let wc = WNDCLASSW {
        style: 0,
        lpfnWndProc: Some(wndproc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinstance,
        hIcon: hicon,
        hCursor: cursor_arrow,
        hbrBackground: ptr::null_mut(),
        lpszMenuName: ptr::null(),
        lpszClassName: class_name.as_ptr(),
    };
    unsafe {
        if RegisterClassW(&wc) == 0 {
            audio.shutdown();
            return 1;
        }
    }

    let mut work = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
    unsafe {
        SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut work as *mut RECT as *mut c_void, 0);
    }
    let work_w = (work.right - work.left).max(640);
    let work_h = (work.bottom - work.top).max(480);
    let mut rc = RECT {
        left: 0, top: 0,
        right: (DEFAULT_CLIENT_W * scale).round() as i32,
        bottom: (DEFAULT_CLIENT_H * scale).round() as i32,
    };
    unsafe {
        AdjustWindowRectEx(&mut rc, WS_OVERLAPPEDWINDOW, 0, 0);
    }
    let frame_w = (rc.right - rc.left) - (DEFAULT_CLIENT_W * scale).round() as i32;
    let frame_h = (rc.bottom - rc.top) - (DEFAULT_CLIENT_H * scale).round() as i32;
    let client_w = ((DEFAULT_CLIENT_W * scale).round() as i32).min((work_w - frame_w).max(320));
    let client_h = ((DEFAULT_CLIENT_H * scale).round() as i32).min((work_h - frame_h).max(240));
    let outer_w = client_w + frame_w;
    let outer_h = client_h + frame_h;
    let pos_x = work.left + (work_w - outer_w) / 2;
    let pos_y = work.top + (work_h - outer_h) / 2;

    let hwnd = unsafe {
        CreateWindowExW(
            0, class_name.as_ptr(), title.as_ptr(), WS_OVERLAPPEDWINDOW,
            pos_x, pos_y, outer_w, outer_h,
            ptr::null_mut(), ptr::null_mut(), hinstance, ptr::null(),
        )
    };
    if hwnd.is_null() {
        audio.shutdown();
        return 1;
    }
    apply_dwm(hwnd);
    // The taskbar pin may start a non-elevated copy while this one runs elevated:
    // let its "show window" message through UIPI so the pin keeps working.
    win::allow_message_through_uipi(hwnd, win::show_message_id());

    let mut client_rc = RECT { left: 0, top: 0, right: 0, bottom: 250 };
    unsafe {
        GetClientRect(hwnd, &mut client_rc);
    }
    opts.tracer.line(&format!(
        "ui: window created client={}x{} outer={}x{} frame={}x{} at {}+{}+{}x{}",
        client_rc.right, client_rc.bottom, outer_w, outer_h, frame_w, frame_h, pos_x, pos_y, outer_w, outer_h
    ));
    let window_open = !opts.background;
    let taskbar_created_msg = unsafe { RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()) };

    let mut ui = Ui {
        hwnd,
        hinstance,
        gfx: Gfx::new(hwnd, dpi, client_rc.right, client_rc.bottom),
        audio,
        input: None,
        input_error: None,
        settings,
        key_presses: opts.settings.key_presses,
        data_dir: opts.data_dir.clone(),
        allow_injected: opts.allow_injected,
        tracer: opts.tracer.clone(),
        exe_path: opts.exe_path.clone(),
        tray: Tray::new(hwnd, hinstance),
        cursor_hand,
        cursor_arrow,
        taskbar_created_msg,
        startup_warnings,
        no_update_check: opts.no_update_check,
        update_state: Arc::new(Mutex::new(UpdateState::Idle)),
        last_update: None,
        mouse_x: -1.0,
        mouse_y: -1.0,
        mouse_inside: false,
        hover: Target::None,
        dragging_volume: false,
        preview_key: None,
        preview_capture: false,
        scroll_y: 0.0,
        page: Page::Home,
        credits_open: false,
        update_modal: false,
        update_balloon_shown: false,
        window_visible: false,
        physical_down: [0u64; 8],
        pulse: 0.0,
        anim_phase: 0.0,
        anim_running: false,
        toast: None,
    };

    // Install the Ui pointer before anything posts messages to the window.
    UI_PTR.with(|c| c.set(&mut ui as *mut Ui));

    // Headless snapshot: paint one frame into the offscreen buffer, save it as PNG and exit
    // without ever showing the window, adding a tray icon or starting the input listener.
    if let Some(shot_path) = opts.shot.clone() {
        match opts.shot_page.as_deref() {
            Some("settings") => ui.page = Page::Settings,
            Some("about") => ui.page = Page::About,
            Some("credits") => ui.credits_open = true,
            Some("update") => {
                // Preview of the update dialog with sample release data (never auto-checks).
                ui.page = Page::Settings;
                let info = UpdateInfo {
                    version: "1.3.0".to_string(),
                    notes: "Preview of the update dialog: faster audio start, a refreshed Spanish keycap set and tray menu fixes.".to_string(),
                    page: update::RELEASES_PAGE.to_string(),
                    ..UpdateInfo::default()
                };
                ui.set_update_state(UpdateState::Available(info));
                ui.update_modal = true;
            }
            _ => {}
        }
        ui.gfx.ensure_buffer(client_rc.right, client_rc.bottom);
        let ok = match ui.gfx.begin() {
            Some(g) => {
                ui.paint_all(g);
                ui.gfx.end_offscreen(g);
                ui.gfx.save_png(&shot_path)
            }
            None => false,
        };
        ui.audio.shutdown();
        drop(ui);
        return if ok { 0 } else { 1 };
    }

    // A marker left by an update that closed Clackwave but did not finish: tell the
    // user once the window is back, and clean up leftover installer files either way.
    if let Some(version) = take_pending_update() {
        ui.startup_warnings.push(format!("Update {version} did not finish. Try again from Settings."));
    }

    let tip = ui.tray_tip();
    if !ui.tray.add(&tip) {
        ui.startup_warnings.push("Tray icon unavailable — closing the window will quit Clackwave.".to_string());
    }

    match InputHandle::spawn(hwnd, &ui.audio, ui.allow_injected, ui.tracer.clone()) {
        Ok(handle) => ui.input = Some(handle),
        Err(e) => {
            ui.input_error = Some(e.clone());
            ui.startup_warnings.push(format!("Keyboard listener failed to start: {e}"));
        }
    }

    if ui.settings.start_with_windows {
        if let Err(e) = win::set_autostart(true, &ui.exe_path) {
            ui.startup_warnings.push(format!("Start with Windows could not be updated: {e}"));
        }
    }

    // Automatic update check: at most once every 24 hours, never in --shot mode
    // (that path already returned above), never with --no-update-check and only
    // when the user left automatic checks on in Settings.
    if !ui.no_update_check && ui.settings.auto_update_check && auto_check_due(ui.settings.last_update_check) {
        ui.start_update_check(false);
    }

    if window_open {
        ui.window_visible = true;
        unsafe {
            ShowWindow(hwnd, SW_SHOWNORMAL);
            SetForegroundWindow(hwnd);
            UpdateWindow(hwnd);
            InvalidateRect(hwnd, ptr::null(), 1);
        }
        let warnings: Vec<String> = ui.startup_warnings.drain(..).take(3).collect();
        for w in warnings {
            ui.show_toast(w, C_AMBER);
        }
    } else {
        // Started hidden for "Start with Windows": live in the tray and listen. The window was
        // created without WS_VISIBLE, so it is already hidden here. Record any startup warnings
        // in the opt-in trace and surface the first one as a quiet tray balloon.
        ui.window_visible = false;
        let warnings: Vec<String> = ui.startup_warnings.drain(..).collect();
        for w in &warnings {
            ui.tracer.line(&format!("ui: startup warning: {w}"));
        }
        if let Some(first) = warnings.first() {
            ui.tray.balloon("Clackwave", first);
        }
    }

    let mut msg: MSG = unsafe { std::mem::zeroed() };
    let exit_code = loop {
        let ret = unsafe { GetMessageW(&mut msg, ptr::null_mut(), 0, 0) };
        if ret == 0 {
            break msg.wParam as i32;
        }
        if ret == -1 {
            break 1;
        }
        unsafe {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    };

    UI_PTR.with(|c| c.set(ptr::null_mut()));
    ui.shutdown_workers();
    drop(ui);
    exit_code
}

fn apply_dwm(hwnd: HWND) {
    unsafe {
        let on: i32 = 1;
        DwmSetWindowAttribute(hwnd, 20, &on as *const i32 as *const c_void, 4);
        let caption: u32 = 0x001B1513; // COLORREF for #13151B
        DwmSetWindowAttribute(hwnd, 35, &caption as *const u32 as *const c_void, 4);
        let text: u32 = 0x00FAF5F3; // COLORREF for #F3F5FA
        DwmSetWindowAttribute(hwnd, 36, &text as *const u32 as *const c_void, 4);
        let border: u32 = 0x003A2D28; // COLORREF for #282D3A
        DwmSetWindowAttribute(hwnd, 34, &border as *const u32 as *const c_void, 4);
        let corner: u32 = 2; // DWMWCP_ROUND on Windows 11
        DwmSetWindowAttribute(hwnd, 33, &corner as *const u32 as *const c_void, 4);
    }
}

// ---------------------------------------------------------------------------
// Window procedure
// ---------------------------------------------------------------------------

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == 0x0081 {
        // WM_NCCREATE
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let p = UI_PTR.with(|c| c.get());
    if p.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let ui = unsafe { &mut *p };
    if dispatch(ui, hwnd, msg, wparam, lparam) {
        0
    } else {
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }
}

fn dispatch(ui: &mut Ui, hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> bool {
    if msg == WM_APP_KEY {
        ui.on_physical_key(wparam as u16, lparam != 0);
        return true;
    }
    if msg == WM_APP_HOTKEY {
        ui.toggle_sound();
        return true;
    }
    if msg == WM_APP_SHOW || msg == win::show_message_id() {
        ui.show_window();
        return true;
    }
    if msg == WM_APP_TRAY {
        ui.on_tray_callback(lparam);
        return true;
    }
    if msg == WM_APP_TRAY_CMD {
        ui.handle_tray_cmd(wparam as u32);
        return true;
    }
    if msg == WM_APP_UPDATE {
        ui.on_update_message(wparam);
        return true;
    }
    if ui.taskbar_created_msg != 0 && msg == ui.taskbar_created_msg {
        let tip = ui.tray_tip();
        if ui.tray.re_add(&tip) {
            ui.tray_sync();
        }
        return true;
    }
    match msg {
        WM_PAINT => {
            ui.paint_client();
            true
        }
        WM_ERASEBKGND => true,
        WM_SIZE => {
            let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            unsafe {
                GetClientRect(hwnd, &mut rc);
            }
            ui.gfx.ensure_buffer((rc.right - rc.left).max(1), (rc.bottom - rc.top).max(1));
            let l = ui.compute_layout();
            ui.scroll_y = ui.scroll_y.clamp(0.0, l.max_scroll);
            ui.invalidate();
            true
        }
        WM_DPICHANGED => {
            unsafe {
                let new_dpi = ((wparam >> 16) & 0xFFFF) as u32;
                ui.gfx.set_dpi(new_dpi);
                let suggested = lparam as *const RECT;
                if !suggested.is_null() {
                    let r = *suggested;
                    SetWindowPos(
                        hwnd, ptr::null_mut(), r.left, r.top, r.right - r.left, r.bottom - r.top,
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
                let dpi_now = GetDpiForWindow(hwnd);
                if dpi_now > 0 {
                    ui.gfx.set_dpi(dpi_now);
                }
                let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
                GetClientRect(hwnd, &mut rc);
                ui.gfx.ensure_buffer((rc.right - rc.left).max(1), (rc.bottom - rc.top).max(1));
            }
            ui.hover = Target::None;
            ui.preview_key = None;
            let l = ui.compute_layout();
            ui.scroll_y = ui.scroll_y.clamp(0.0, l.max_scroll);
            ui.invalidate();
            true
        }
        WM_GETMINMAXINFO => {
            unsafe {
                let info = &mut *(lparam as *mut MINMAXINFO);
                let scale = ui.gfx.scale.max(0.25);
                let mut rc = RECT {
                    left: 0, top: 0,
                    right: (MIN_CLIENT_W * scale).round() as i32,
                    bottom: (MIN_CLIENT_H * scale).round() as i32,
                };
                AdjustWindowRectEx(&mut rc, WS_OVERLAPPEDWINDOW, 0, 0);
                info.ptMinTrackSize.x = rc.right - rc.left;
                info.ptMinTrackSize.y = rc.bottom - rc.top;
            }
            true
        }
        WM_MOUSEMOVE => {
            ui.on_mouse_move(lparam);
            true
        }
        WM_MOUSELEAVE => {
            ui.on_mouse_leave();
            true
        }
        WM_LBUTTONDOWN => {
            ui.on_lbutton_down(lparam);
            true
        }
        WM_LBUTTONUP => {
            ui.on_lbutton_up();
            true
        }
        WM_MOUSEWHEEL => {
            ui.on_mouse_wheel(wparam);
            true
        }
        WM_SETCURSOR => {
            let hit = (lparam as u32) & 0xFFFF;
            if hit == HTCLIENT {
                let cursor = if ui.hover.clickable() || ui.dragging_volume { ui.cursor_hand } else { ui.cursor_arrow };
                unsafe {
                    SetCursor(cursor);
                }
                true
            } else {
                false
            }
        }
        WM_TIMER => {
            if wparam == ANIM_TIMER_ID {
                ui.on_timer();
                true
            } else {
                false
            }
        }
        WM_KEYDOWN => {
            if wparam == 0x1B {
                ui.on_escape();
                true
            } else {
                false
            }
        }
        WM_CLOSE => {
            ui.hide_to_tray();
            true
        }
        WM_DESTROY => {
            ui.kill_anim();
            ui.tray.remove();
            unsafe {
                PostQuitMessage(0);
            }
            true
        }
        _ => false,
    }
}

// ---------------------------------------------------------------------------
// Ui methods
// ---------------------------------------------------------------------------

impl Ui {
    fn pack(&self) -> &'static PackInfo {
        &PACK_INFOS[self.settings.pack_index()]
    }

    /// Fixed interface accent: pack colors never re-theme the chrome.
    fn accent(&self) -> u32 {
        C_ACCENT
    }

    fn invalidate(&self) {
        unsafe {
            InvalidateRect(self.hwnd, ptr::null(), 1);
        }
    }

    fn is_pressed(&self, id: u16) -> bool {
        let idx = id as usize / 64;
        let bit = id as usize % 64;
        idx < self.physical_down.len() && (self.physical_down[idx] & (1u64 << bit)) != 0
    }

    fn set_pressed(&mut self, id: u16, down: bool) {
        let idx = id as usize / 64;
        let bit = id as usize % 64;
        if idx < self.physical_down.len() {
            if down {
                self.physical_down[idx] |= 1u64 << bit;
            } else {
                self.physical_down[idx] &= !(1u64 << bit);
            }
        }
    }

    fn tray_tip(&self) -> String {
        let p = self.pack();
        if self.settings.muted {
            format!("{APP_NAME} — {} (sounds off)", p.name)
        } else {
            format!("{APP_NAME} — {} · Sounds on", p.name)
        }
    }

    fn tray_sync(&mut self) {
        let tip = self.tray_tip();
        self.tray.update_tip(&tip);
    }

    fn persist(&mut self) {
        self.settings.key_presses = self.key_presses;
        if let Err(e) = config::save_settings(&self.data_dir, &self.settings) {
            self.show_toast(format!("Could not save settings: {e}"), C_AMBER);
        }
    }

    // ----- animation / toast --------------------------------------------------------------

    fn ensure_anim(&mut self) {
        if !self.anim_running {
            unsafe {
                SetTimer(self.hwnd, ANIM_TIMER_ID, ANIM_TIMER_MS, None);
            }
            self.anim_running = true;
        }
    }

    fn kill_anim(&mut self) {
        if self.anim_running {
            unsafe {
                KillTimer(self.hwnd, ANIM_TIMER_ID);
            }
            self.anim_running = false;
        }
        self.pulse = 0.0;
    }

    fn boost_pulse(&mut self, amount: f32) {
        if !self.window_visible {
            return;
        }
        self.pulse = (self.pulse + amount).min(1.15);
        self.ensure_anim();
    }

    fn show_toast(&mut self, text: impl Into<String>, tint: u32) {
        if !self.window_visible {
            return;
        }
        self.toast = Some(Toast { text: text.into(), tint, expires: Instant::now() + Duration::from_millis(2300) });
        self.ensure_anim();
        self.invalidate();
    }

    fn on_timer(&mut self) {
        if !self.window_visible {
            self.kill_anim();
            self.toast = None;
            return;
        }
        self.anim_phase += 0.42;
        if self.anim_phase > 1000.0 {
            self.anim_phase = 0.0;
        }
        let now = Instant::now();
        if let Some(t) = &self.toast {
            if now >= t.expires {
                self.toast = None;
            }
        }
        if self.pulse > 0.0 {
            self.pulse = (self.pulse * 0.80 - 0.012).max(0.0);
            if self.pulse < 0.015 {
                self.pulse = 0.0;
            }
        }
        if self.toast.is_none() && self.pulse <= 0.0 {
            self.kill_anim();
        }
        self.invalidate();
    }

    // ----- actions ------------------------------------------------------------------------

    fn toggle_sound(&mut self) {
        let muted = !self.settings.muted;
        self.settings.muted = muted;
        self.audio.shared.set_muted(muted);
        self.persist();
        self.tray_sync();
        if muted {
            self.pulse = 0.0;
        }
        self.show_toast(
            if muted { "Sounds muted · Press Ctrl+Alt+M to toggle" } else { "Sounds on" },
            if muted { C_AMBER } else { C_GREEN },
        );
        self.invalidate();
    }

    fn set_volume(&mut self, v: u32) {
        let v = v.min(100);
        if v != self.settings.volume {
            self.settings.volume = v;
            self.audio.shared.set_volume_pct(v);
        }
        self.invalidate();
    }

    fn set_language(&mut self, lang: Language) {
        if self.settings.language == lang {
            return;
        }
        self.settings.language = lang;
        self.persist();
        let resolved = lang.resolve();
        self.tracer.line(&format!("ui: language={} layout={}", lang.as_setting(), resolved.name()));
        self.show_toast(format!("Keyboard layout: {}", resolved.name()), C_GREEN);
        self.invalidate();
    }

    fn toggle_autostart(&mut self) {
        let want = !self.settings.start_with_windows;
        match win::set_autostart(want, &self.exe_path) {
            Ok(()) => {
                self.settings.start_with_windows = want;
                self.persist();
                self.show_toast(
                    if want { "Clackwave will start with Windows (hidden in the tray)" } else { "Start with Windows turned off" },
                    if want { C_GREEN } else { C_AMBER },
                );
            }
            Err(e) => {
                self.show_toast(format!("Could not change Start with Windows: {e}"), C_AMBER);
            }
        }
        self.invalidate();
    }

    fn toggle_auto_update_check(&mut self) {
        if self.no_update_check {
            self.show_toast(
                "Automatic checks are off for this session (--no-update-check); Check now still works",
                C_AMBER,
            );
            self.invalidate();
            return;
        }
        let want = !self.settings.auto_update_check;
        self.settings.auto_update_check = want;
        self.persist();
        self.show_toast(
            if want { "Automatic update checks on" } else { "Automatic update checks off" },
            if want { C_GREEN } else { C_AMBER },
        );
        if want && auto_check_due(self.settings.last_update_check) {
            self.start_update_check(false);
        }
        self.invalidate();
    }

    fn select_pack(&mut self, index: usize) {
        let Some(info) = PACK_INFOS.get(index).copied() else { return };
        if index == self.settings.pack_index() {
            self.preview_tap(keys::key_id("Space").unwrap_or(0));
            return;
        }
        let rate = {
            let r = self.audio.shared.sample_rate.load(Ordering::Relaxed);
            if r == 0 { 48_000 } else { r }
        };
        match packs::load_pack(index, rate) {
            Ok(loaded) => {
                self.audio.send(AudioCmd::SetPack { pack: Arc::new(loaded), index });
                self.settings.pack_id = info.id.to_string();
                self.persist();
                self.tray_sync();
                self.tracer.line(&format!("ui: select_pack {} ({}) rate={}", info.id, info.name, rate));
                if self.settings.muted {
                    self.show_toast(format!("{} loaded · Sounds are muted", info.name), info.accent_rgb & 0xFFFFFF);
                } else {
                    self.audio.send(AudioCmd::PreviewTap { key_id: keys::key_id("Space").unwrap_or(0) });
                    self.boost_pulse(0.95);
                }
            }
            Err(e) => {
                self.show_toast(format!("Could not load {}: {e}", info.name), C_AMBER);
            }
        }
        self.preview_key = None;
        self.invalidate();
    }

    fn preview_tap(&mut self, key_id: u16) {
        if self.settings.muted {
            self.show_toast("Sounds are muted · Turn them on to hear previews", C_AMBER);
            return;
        }
        self.audio.send(AudioCmd::PreviewTap { key_id });
        self.boost_pulse(0.92);
    }

    fn show_window(&mut self) {
        self.window_visible = true;
        self.mouse_inside = false;
        self.hover = Target::None;
        unsafe {
            if IsWindowVisible(self.hwnd) == 0 || IsIconic(self.hwnd) != 0 {
                ShowWindow(self.hwnd, SW_SHOWNORMAL);
            }
            SetForegroundWindow(self.hwnd);
            SetCursor(self.cursor_arrow);
            InvalidateRect(self.hwnd, ptr::null(), 1);
        }
    }

    fn hide_to_tray(&mut self) {
        if !self.tray.is_added() {
            self.window_visible = false;
            unsafe {
                DestroyWindow(self.hwnd);
            }
            return;
        }
        self.cancel_pointer_gestures();
        self.window_visible = false;
        self.toast = None;
        self.hover = Target::None;
        self.mouse_inside = false;
        self.kill_anim();
        unsafe {
            ShowWindow(self.hwnd, SW_HIDE);
        }
        if !self.settings.close_hint_shown {
            self.settings.close_hint_shown = true;
            self.tray.balloon(
                "Clackwave is still running",
                "It keeps playing sounds from the tray. Click the tray icon to reopen, or right-click it to toggle sounds or quit.",
            );
        }
        // Persist the key-press total when the window goes away (rare, never per key).
        self.persist();
    }

    fn cancel_pointer_gestures(&mut self) {
        if self.dragging_volume {
            self.dragging_volume = false;
            self.persist();
            unsafe {
                ReleaseCapture();
            }
        }
        if let Some(id) = self.preview_key.take() {
            if self.preview_capture {
                self.preview_capture = false;
                unsafe {
                    ReleaseCapture();
                }
            }
            self.audio.send(AudioCmd::PreviewUp { key_id: id });
        }
    }

    fn on_tray_callback(&mut self, lparam: LPARAM) {
        let event = (lparam as u32) & 0xFFFF;
        const WM_LBUTTONUP_C: u32 = 0x0202;
        const WM_LBUTTONDBLCLK_C: u32 = 0x0203;
        const WM_RBUTTONUP_C: u32 = 0x0205;
        const WM_CONTEXTMENU_C: u32 = 0x007B;
        if event == WM_LBUTTONUP_C || event == WM_LBUTTONDBLCLK_C {
            self.show_window();
        } else if event == WM_RBUTTONUP_C || event == WM_CONTEXTMENU_C {
            let cmd = tray::show_menu(self.hwnd, !self.settings.muted);
            if cmd != 0 {
                self.handle_tray_cmd(cmd);
            }
        }
    }

    fn handle_tray_cmd(&mut self, cmd: u32) {
        match cmd {
            CMD_TRAY_OPEN => self.show_window(),
            CMD_TRAY_TOGGLE_SOUND => self.toggle_sound(),
            CMD_TRAY_QUIT => unsafe {
                DestroyWindow(self.hwnd);
            },
            _ => {}
        }
    }

    // ----- updater ------------------------------------------------------------------------

    fn update_snapshot(&self) -> UpdateState {
        match self.update_state.lock() {
            Ok(state) => state.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    fn set_update_state(&self, next: UpdateState) {
        match self.update_state.lock() {
            Ok(mut state) => *state = next,
            Err(poisoned) => *poisoned.into_inner() = next,
        }
    }

    /// True when "Update now" can start (or retry) an install: the release must ship
    /// an installer for this platform together with a full SHA-256 checksum.
    fn update_now_ready(&self) -> bool {
        match self.update_snapshot() {
            UpdateState::Available(info) => install_ready(&info),
            UpdateState::Failed(_) => self.last_update.as_ref().is_some_and(install_ready),
            _ => false,
        }
    }

    /// Starts a background check. A manual check reports errors and re-offers a skipped
    /// version; the startup check stays silent on failure and honors `dismissed_version`.
    fn start_update_check(&mut self, manual: bool) {
        {
            let mut state = match self.update_state.lock() {
                Ok(state) => state,
                Err(poisoned) => poisoned.into_inner(),
            };
            if state.is_busy() {
                return;
            }
            *state = UpdateState::Checking;
        }
        let state = Arc::clone(&self.update_state);
        let dismissed = self.settings.dismissed_version.clone();
        let hwnd = self.hwnd as isize;
        std::thread::spawn(move || {
            let next = match update::check_for_update(win::APP_VERSION, None) {
                Ok((info, true)) if manual || info.version != dismissed => UpdateState::Available(info),
                Ok(_) => UpdateState::UpToDate,
                Err(e) if manual => UpdateState::Failed(e),
                Err(_) => UpdateState::Idle,
            };
            set_shared_update_state(&state, next);
            post_update_message(hwnd, UPDATE_POST_CHANGED);
        });
        self.invalidate();
    }

    /// Downloads the available update and hands it to the installer. Also
    /// retries the last update after a failed install.
    fn start_update_install(&mut self) {
        let info = match self.update_snapshot() {
            UpdateState::Available(info) => info,
            UpdateState::Failed(_) => match self.last_update.clone() {
                Some(info) => info,
                None => return,
            },
            _ => return,
        };
        // A portable copy lives in a folder the installer does not own, so open the
        // release page instead of replacing files (portable.flag marks that layout).
        let exe_dir = std::path::Path::new(&self.exe_path)
            .parent()
            .map(|dir| dir.to_path_buf())
            .unwrap_or_else(|| PathBuf::from("."));
        if exe_dir.join("portable.flag").is_file() {
            if !win::open_url(self.hwnd, &info.page) {
                self.show_toast("Could not open your web browser for the release page", C_AMBER);
            }
            return;
        }
        // The UI hides the button without an installer/checksum; keep the guard here
        // too so a stale click cannot start a download that is bound to fail.
        if !install_ready(&info) {
            self.show_toast("This release has no installer or checksum for your platform", C_AMBER);
            return;
        }
        self.set_update_state(UpdateState::Downloading(info.clone()));
        self.update_modal = false;
        self.hover = Target::None;
        let state = Arc::clone(&self.update_state);
        let hwnd = self.hwnd as isize;
        let exe_dir = exe_dir.to_string_lossy().to_string();
        std::thread::spawn(move || run_update_install(state, hwnd, info, exe_dir));
        self.invalidate();
    }

    /// WM_APP_UPDATE: a worker changed the shared state. Persists the check time and
    /// surfaces new results (modal when visible, one balloon when hidden).
    fn on_update_message(&mut self, code: usize) {
        let state = self.update_snapshot();
        match &state {
            UpdateState::Available(info) | UpdateState::Downloading(info) | UpdateState::Installing(info) => {
                self.last_update = Some(info.clone());
            }
            UpdateState::UpToDate => self.last_update = None,
            _ => {}
        }
        if state.check_succeeded() {
            let now = update::now_unix();
            if now != 0 && self.settings.last_update_check != now {
                self.settings.last_update_check = now;
                self.persist();
            }
        }
        match &state {
            UpdateState::Available(info) => {
                if code == UPDATE_POST_NOT_STARTED {
                    // The setup loader exited without installing (the UAC prompt was
                    // declined): explain it and keep the update ready for another try.
                    let message = "The installer did not start (the administrator prompt may have been declined).";
                    if self.window_visible {
                        self.show_toast(message, C_AMBER);
                    } else {
                        self.tray.balloon("Update not started", message);
                    }
                } else if self.window_visible {
                    if !self.update_modal && !self.credits_open {
                        self.update_modal = true;
                        self.hover = Target::None;
                    }
                } else if !self.update_balloon_shown {
                    self.update_balloon_shown = true;
                    self.tray.balloon("Update available", &format!("Clackwave {} is ready to install", info.version));
                }
            }
            UpdateState::Failed(message) => {
                if self.window_visible {
                    self.show_toast(message.clone(), C_AMBER);
                }
            }
            _ => {}
        }
        self.invalidate();
    }

    fn on_escape(&mut self) {
        if self.update_modal {
            self.update_modal = false;
            self.hover = Target::None;
            self.invalidate();
        } else if self.credits_open {
            self.credits_open = false;
            self.hover = Target::None;
            self.invalidate();
        }
    }

    fn on_physical_key(&mut self, key_id: u16, down: bool) {
        if down {
            self.key_presses += 1;
        }
        self.set_pressed(key_id, down);
        if down && self.window_visible && !self.settings.muted {
            self.boost_pulse(0.55);
        }
        if self.window_visible {
            self.invalidate();
        }
    }

    // ----- layout and hit testing ---------------------------------------------------------

    fn compute_layout(&self) -> Layout {
        compute_layout(
            self.gfx.logical_w.max(320.0),
            self.gfx.logical_h.max(240.0),
            self.scroll_y,
            self.settings.language.resolve(),
            self.page,
        )
    }

    fn hit_test(&self, x: f32, y: f32) -> Target {
        let l = self.compute_layout();
        if self.update_modal {
            if l.update_modal_close.contains(x, y) {
                return Target::UpdateClose;
            }
            if matches!(self.update_snapshot(), UpdateState::Available(_)) {
                if self.update_now_ready() && l.update_modal_now.contains(x, y) {
                    return Target::UpdateNow;
                }
                if l.update_modal_skip.contains(x, y) {
                    return Target::UpdateSkip;
                }
            }
            if l.update_modal_later.contains(x, y) {
                return Target::UpdateLater;
            }
            return Target::None;
        }
        if self.credits_open {
            if l.modal_close.contains(x, y) {
                return Target::ModalClose;
            }
            if l.modal_site.contains(x, y) {
                return Target::ModalSite;
            }
            if l.modal_done.contains(x, y) {
                return Target::ModalDone;
            }
            return Target::None;
        }
        let update_now_ready = self.update_now_ready();
        for (r, t) in &l.targets {
            // "Update now" only exists on screen while an update can be installed.
            if *t == Target::UpdateNow && !update_now_ready {
                continue;
            }
            if r.contains(x, y) {
                return *t;
            }
        }
        if l.main_view.contains(x, y) {
            if l.kb_panel.contains(x, y) {
                for k in &l.keys {
                    if k.rect.contains(x, y) {
                        return Target::Key(k.id);
                    }
                }
            }
            for (i, r) in l.cards.iter().enumerate() {
                if r.contains(x, y) {
                    return Target::Pack(i);
                }
            }
        }
        Target::None
    }

    fn update_hover(&mut self, x: f32, y: f32) {
        self.mouse_x = x;
        self.mouse_y = y;
        let hot = self.hit_test(x, y);
        let cursor = if hot.clickable() || self.dragging_volume { self.cursor_hand } else { self.cursor_arrow };
        unsafe {
            SetCursor(cursor);
        }
        if hot != self.hover {
            self.hover = hot;
            self.invalidate();
        }
    }

    fn set_scroll(&mut self, new_scroll: f32) {
        let l = self.compute_layout();
        let clamped = new_scroll.clamp(0.0, l.max_scroll);
        if (clamped - self.scroll_y).abs() > 0.01 {
            self.scroll_y = clamped;
            self.invalidate();
        }
    }

    fn volume_from_x(&self, x: f32) -> u32 {
        let l = self.compute_layout();
        let t = ((x - l.volume_slider.x) / l.volume_slider.w.max(1.0)).clamp(0.0, 1.0);
        (t * 100.0).round() as u32
    }

    // ----- mouse messages -----------------------------------------------------------------

    fn logical_mouse(&self, lparam: LPARAM) -> (f32, f32) {
        let raw_x = (lparam & 0xFFFF) as u16 as i16 as f32;
        let raw_y = ((lparam >> 16) & 0xFFFF) as u16 as i16 as f32;
        let scale = self.gfx.scale.max(0.25);
        (raw_x / scale, raw_y / scale)
    }

    fn on_mouse_move(&mut self, lparam: LPARAM) {
        let (x, y) = self.logical_mouse(lparam);
        if self.dragging_volume {
            self.mouse_x = x;
            self.mouse_y = y;
            let v = self.volume_from_x(x);
            self.set_volume(v);
            return;
        }
        self.mouse_inside = true;
        let mut tme = TRACKMOUSEEVENT {
            cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
            dwFlags: TME_LEAVE,
            hwndTrack: self.hwnd,
            dwHoverTime: 0,
        };
        unsafe {
            TrackMouseEvent(&mut tme);
        }
        self.update_hover(x, y);
    }

    fn on_mouse_leave(&mut self) {
        self.mouse_inside = false;
        if !self.dragging_volume && self.hover != Target::None {
            self.hover = Target::None;
            self.invalidate();
        }
    }

    fn on_lbutton_down(&mut self, lparam: LPARAM) {
        let (x, y) = self.logical_mouse(lparam);
        self.mouse_x = x;
        self.mouse_y = y;
        let target = self.hit_test(x, y);
        self.tracer.line(&format!("ui: click x={:.0} y={:.0} target={:?}", x, y, target));
        match target {
            Target::Nav(page) => {
                if self.page != page {
                    self.page = page;
                    self.scroll_y = 0.0;
                    self.hover = Target::None;
                }
            }
            Target::VolumeTrack => {
                self.dragging_volume = true;
                unsafe {
                    SetCapture(self.hwnd);
                }
                let v = self.volume_from_x(x);
                self.set_volume(v);
                self.update_hover(x, y);
            }
            Target::SoundsToggle => self.toggle_sound(),
            Target::PreviewBtn => self.preview_tap(keys::key_id("Space").unwrap_or(0)),
            Target::Key(id) => {
                if self.preview_key.is_none() {
                    self.preview_key = Some(id);
                    self.preview_capture = true;
                    unsafe {
                        SetCapture(self.hwnd);
                    }
                    if !self.settings.muted {
                        self.audio.send(AudioCmd::PreviewDown { key_id: id });
                        self.boost_pulse(0.9);
                    }
                }
            }
            Target::Pack(i) => self.select_pack(i),
            Target::Autostart => self.toggle_autostart(),
            Target::Elevate => {
                if win::is_elevated() {
                    self.show_toast("Already running as administrator", C_GREEN);
                } else if win::restart_elevated(&self.exe_path) {
                    // The elevated instance takes over from here.
                    self.persist();
                    unsafe { DestroyWindow(self.hwnd) };
                } else {
                    self.show_toast("Elevation was cancelled", C_AMBER);
                }
            }
            Target::Language(lang) => self.set_language(lang),
            Target::CreditsOpen => {
                self.credits_open = true;
                self.hover = Target::None;
            }
            Target::Quit => unsafe {
                self.persist();
                DestroyWindow(self.hwnd);
            },
            Target::ModalClose | Target::ModalDone => {
                self.credits_open = false;
                self.hover = Target::None;
            }
            Target::ModalSite => {
                if !win::open_url(self.hwnd, "https://mechvibes.com") {
                    self.show_toast("Could not open your web browser for mechvibes.com", C_AMBER);
                }
            }
            Target::UpdateCheck => self.start_update_check(true),
            Target::AutoUpdateCheck => self.toggle_auto_update_check(),
            Target::UpdateNow => self.start_update_install(),
            Target::UpdateLater | Target::UpdateClose => {
                self.update_modal = false;
                self.hover = Target::None;
            }
            Target::UpdateSkip => {
                if let UpdateState::Available(info) = self.update_snapshot() {
                    self.settings.dismissed_version = info.version;
                    self.persist();
                }
                self.update_modal = false;
                self.hover = Target::None;
            }
            Target::None => {}
        }
        self.invalidate();
    }

    fn on_lbutton_up(&mut self) {
        if self.dragging_volume {
            self.dragging_volume = false;
            unsafe {
                ReleaseCapture();
            }
            self.persist();
            let (x, y) = (self.mouse_x, self.mouse_y);
            self.update_hover(x, y);
            self.invalidate();
        }
        if let Some(id) = self.preview_key.take() {
            if self.preview_capture {
                self.preview_capture = false;
                unsafe {
                    ReleaseCapture();
                }
            }
            if !self.settings.muted {
                self.audio.send(AudioCmd::PreviewUp { key_id: id });
                self.boost_pulse(0.28);
            }
            self.invalidate();
        }
    }

    fn on_mouse_wheel(&mut self, wparam: WPARAM) {
        let delta = ((wparam >> 16) & 0xFFFF) as u16 as i16 as f32;
        if delta == 0.0 || self.credits_open || self.update_modal {
            return;
        }
        let steps = delta / 120.0;
        self.set_scroll(self.scroll_y - steps * 82.0);
        if self.mouse_inside {
            let (x, y) = (self.mouse_x, self.mouse_y);
            self.update_hover(x, y);
        }
    }

    fn shutdown_workers(&mut self) {
        if let Some(mut input) = self.input.take() {
            input.shutdown();
        }
        self.audio.shutdown();
        self.tray.remove();
    }

    // ----- painting entry -----------------------------------------------------------------

    fn paint_client(&mut self) {
        unsafe {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(self.hwnd, &mut ps);
            let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            GetClientRect(self.hwnd, &mut rc);
            self.gfx.ensure_buffer((rc.right - rc.left).max(1), (rc.bottom - rc.top).max(1));
            if let Some(g) = self.gfx.begin() {
                self.paint_all(g);
                self.gfx.end(g, hdc);
            }
            EndPaint(self.hwnd, &ps);
        }
    }

    fn paint_all(&mut self, g: GpGraphics) {
        let l = self.compute_layout();
        let pack = *self.pack();
        let accent = C_ACCENT;
        let muted = self.settings.muted;
        self.gfx.clear(g, C_BG);

        self.gfx.push_clip(g, l.main_view);
        self.paint_header(g, &l, muted);
        match self.page {
            Page::Home => {
                self.paint_hero(g, &l, &pack, muted);
                self.paint_keyboard(g, &l);
                self.paint_packs(g, &l);
            }
            Page::Settings => self.paint_settings(g, &l, muted),
            Page::About => self.paint_about(g, &l),
        }
        self.gfx.reset_clip(g);

        self.paint_sidebar(g, &l);
        self.paint_scrollbar(g, &l);

        if self.update_modal {
            self.paint_update_modal(g, &l, accent);
        } else if self.credits_open {
            self.paint_modal(g, &l, accent);
        } else if let Some((text, tint)) = self.toast.as_ref().map(|t| (t.text.clone(), t.tint)) {
            self.paint_toast(g, &l, &text, tint);
        }
    }

    // ----- main column --------------------------------------------------------------------

    fn paint_header(&mut self, g: GpGraphics, l: &Layout, muted: bool) {
        let x = l.content_x;
        let y = l.header_title_y;
        let title_w = (l.content_w - 150.0).max(220.0);
        let (title, subtitle) = match self.page {
            Page::Home => ("Choose your sound", "Real switch recordings. A distinct sound for every key."),
            Page::Settings => ("Settings", "Tune the sound, the keyboard and how Clackwave starts."),
            Page::About => ("About", "A tiny local app with an optional update check."),
        };
        self.gfx.text(g, title, RectF::new(x, y - 4.0, title_w, 40.0), 32.0, true, C_TEXT, Align::Near, true);
        self.gfx.text_ellipsis(
            g,
            subtitle,
            RectF::new(x, y + 38.0, title_w + 20.0, 18.0),
            13.0,
            false,
            C_MUTED,
            Align::Near,
            true,
        );
    }

    fn paint_hero(&mut self, g: GpGraphics, l: &Layout, info: &PackInfo, muted: bool) {
        let r = l.hero;
        self.gfx.fill_round(g, r, 16.0, C_PANEL);
        self.gfx.stroke_round(g, RectF::new(r.x + 0.5, r.y + 0.5, r.w - 1.0, r.h - 1.0), 15.5, C_BORDER, 1.0);

        let c_acc = info.accent_rgb & 0x00FF_FFFF;
        let tile = RectF::new(r.x + 28.0, r.y + 30.0, 116.0, 116.0);
        self.paint_switch_art(g, tile, c_acc, self.pulse);

        let tx = r.x + 172.0;
        let text_w = (r.w - 172.0 - 200.0).max(170.0);
        let cy0 = r.y;

        self.gfx.tracked(g, "NOW PLAYING", tx, cy0 + 24.0, 14.0, 8.6, true, C_DIM, 1.6);
        self.gfx.text_ellipsis(g, info.name, RectF::new(tx, cy0 + 38.0, text_w, 34.0), 26.0, true, C_TEXT, Align::Near, true);

        // Kind + switch/material pills.
        let pill_y = cy0 + 78.0;
        let pill_h = 22.0;
        let kind = info.kind.label();
        let (kw, _) = self.gfx.measure(g, kind, Family::Ui, 10.0, true, None);
        let p1 = RectF::new(tx, pill_y, kw + 22.0, pill_h);
        self.gfx.fill_round(g, p1, 11.0, C_PANEL2);
        self.gfx.stroke_round(g, RectF::new(p1.x + 0.5, p1.y + 0.5, p1.w - 1.0, p1.h - 1.0), 10.5, a(0xFFFFFF, 22), 1.0);
        self.gfx.text(g, kind, p1, 10.0, true, C_TEXT_SOFT, Align::Center, true);

        let px2 = p1.right() + 8.0;
        let avail = (tx + text_w - px2).max(64.0);
        let (sw, _) = self.gfx.measure(g, info.subtitle, Family::Ui, 10.0, false, None);
        let p2 = RectF::new(px2, pill_y, (sw + 24.0).min(avail), pill_h);
        self.gfx.fill_round(g, p2, 11.0, a(0xFFFFFF, 8));
        self.gfx.stroke_round(g, RectF::new(p2.x + 0.5, p2.y + 0.5, p2.w - 1.0, p2.h - 1.0), 10.5, a(0xFFFFFF, 26), 1.0);
        self.gfx.text_ellipsis(g, info.subtitle, RectF::new(p2.x + 11.0, p2.y, p2.w - 22.0, p2.h), 10.0, false, C_MUTED, Align::Near, true);

        // Description: two lines normally, three at the narrowest window (clipped at 3).
        let lines = self.gfx.wrap_lines(g, info.description, 11.5, false, text_w);
        let line_h = 11.5 * 1.4;
        let mut ly = cy0 + 110.0;
        for line in lines.iter().take(2) {
            self.gfx.text(g, line, RectF::new(tx, ly, text_w, line_h + 2.0), 11.5, false, C_MUTED, Align::Near, false);
            ly += line_h;
        }

        // Right zone: live pulse bars and preview button.
        let bx_c = r.right() - 92.0;
        let baseline = r.y + 82.0;
        self.paint_pulse_bars(g, bx_c, baseline, muted);
        self.paint_preview_button(g, l, muted);
    }

    fn paint_switch_art(&self, g: GpGraphics, tile: RectF, accent: u32, pulse: f32) {
        let cx = tile.cx();
        let cy = tile.cy();
        // Housing: dark rounded square with a recessed circle and a bright stem dot,
        // matching the reference art (and far cheaper to draw than the old layered switch).
        self.gfx.fill_round_gradient(g, tile, 26.0, 0x1B1C21, 0x111216);
        self.gfx.stroke_round(g, RectF::new(tile.x + 0.5, tile.y + 0.5, tile.w - 1.0, tile.h - 1.0), 25.5, 0x24262C, 1.0);
        self.gfx.fill_circle(g, cx, cy, 30.0, 0x0D0E11);
        self.gfx.stroke_circle(g, cx, cy, 30.0, a(0xFFFFFF, 16), 1.0);
        self.gfx.fill_circle(g, cx, cy, 8.5, 0xF2F3F5);

        if pulse > 0.01 {
            let p = pulse.min(1.0);
            self.gfx.stroke_circle(g, cx, cy, 34.0 + (1.0 - p) * 8.0, a(accent, (p * 90.0) as u8), 1.6);
        }
    }

    fn paint_pulse_bars(&mut self, g: GpGraphics, cx: f32, baseline: f32, muted: bool) {
        let bar_w = 6.0f32;
        let gap = 5.0f32;
        let total_w = 7.0 * bar_w + 6.0 * gap;
        let left = cx - total_w * 0.5;
        let base = [0.28f32, 0.48, 0.68, 0.40, 0.80, 0.56, 0.34];
        let mut rects: Vec<(RectF, f32)> = Vec::with_capacity(7);
        for (i, b) in base.iter().enumerate() {
            let frac = if muted {
                b * 0.35
            } else if self.pulse > 0.0 {
                let wobble = (self.anim_phase + i as f32 * 0.86).sin() * 0.20 * self.pulse;
                (b * (0.55 + 0.50 * self.pulse) + wobble).clamp(0.10, 1.0)
            } else {
                b * 0.44
            };
            let h = 7.0 + frac * 44.0;
            let x = left + i as f32 * (bar_w + gap);
            rects.push((RectF::new(x, baseline - h, bar_w, h), 3.0));
        }
        let color = if muted {
            0x3E4147
        } else if self.pulse > 0.0 {
            0xF2F3F5
        } else {
            0x565961
        };
        self.gfx.fill_round_bars(g, &rects, color);
    }

    fn paint_preview_button(&mut self, g: GpGraphics, l: &Layout, muted: bool) {
        let pr = l.preview_btn;
        let hovered = self.hover == Target::PreviewBtn;
        let bg = if hovered { 0x1D1E23 } else { C_PANEL2 };
        let fg = if muted { C_DIM } else { C_TEXT };
        self.gfx.fill_round(g, pr, 10.0, bg);
        let border = if hovered { C_BORDER_HI } else { C_BORDER };
        self.gfx.stroke_round(g, RectF::new(pr.x + 0.5, pr.y + 0.5, pr.w - 1.0, pr.h - 1.0), 9.5, border, 1.0);
        let label = "Hear preview";
        let (tw, _) = self.gfx.measure(g, label, Family::Ui, 11.2, true, None);
        let group_w = 16.0 + tw;
        let gx = pr.cx() - group_w * 0.5;
        self.gfx.fill_triangle(g, (gx, pr.cy() - 4.5), (gx, pr.cy() + 4.5), (gx + 8.0, pr.cy()), fg);
        self.gfx.text(g, label, RectF::new(gx + 16.0, pr.y, tw + 6.0, pr.h), 11.2, true, fg, Align::Near, true);
    }

    fn paint_keyboard(&mut self, g: GpGraphics, l: &Layout) {
        let p = l.kb_panel;
        self.gfx.fill_round(g, p, 16.0, C_PANEL);
        self.gfx.stroke_round(g, p, 16.0, C_BORDER, 1.0);
        let lang = self.settings.language.resolve();
        let title = format!("Live keyboard  ·  {}", lang.name());
        self.gfx.text(g, &title, RectF::new(p.x + 20.0, p.y + 12.0, 320.0, 26.0), 14.0, true, C_TEXT, Align::Near, true);
        if p.w > 500.0 {
            self.gfx.text_ellipsis(
                g,
                "Press any key — or click a keycap to play it",
                RectF::new(p.x + p.w - 350.0, p.y + 14.0, 330.0, 22.0),
                10.5,
                false,
                C_DIM,
                Align::Far,
                true,
            );
        }
        let pressed_color = if self.settings.muted { 0x3A3D44 } else { C_ACCENT };
        let fg_pressed = text_on(pressed_color);
        for k in &l.keys {
            let r = k.rect;
            let pressed = self.is_pressed(k.id) || self.preview_key == Some(k.id);
            let hovered = self.hover == Target::Key(k.id) && !pressed;
            let lift = if pressed { 2.0 } else { 0.0 };
            let lip = RectF::new(r.x, r.y + 2.8, r.w, r.h - 1.0);
            let face = RectF::new(r.x, r.y + lift, r.w, r.h - 2.8);
            let lip_color = if pressed { shade(pressed_color, -0.55) } else { 0x090A0C };
            self.gfx.fill_round(g, lip, 8.0, lip_color);
            if pressed {
                self.gfx.fill_round_gradient(g, face, 7.4, shade(pressed_color, 0.12), shade(pressed_color, -0.06));
                self.gfx.stroke_round(g, RectF::new(face.x + 0.4, face.y + 0.4, face.w - 0.8, face.h - 0.8), 7.0, shade(pressed_color, 0.25), 1.0);
            } else {
                let (top, bot, border) = if hovered {
                    (0x24262B, 0x1B1C20, C_BORDER_HI)
                } else {
                    (0x1D1E22, 0x161719, 0x232529)
                };
                self.gfx.fill_round_gradient(g, face, 7.4, top, bot);
                self.gfx.stroke_round(g, RectF::new(face.x + 0.4, face.y + 0.4, face.w - 0.8, face.h - 0.8), 7.0, border, 1.0);
                if r.w > 22.0 {
                    self.gfx.line(g, r.x + 6.0, face.y + 1.8, r.x + r.w - 6.0, face.y + 1.8, a(0xFFFFFF, 10), 1.0);
                }
            }
            let label = layout::keycap_label(lang, k.code);
            let n = label.chars().count();
            let word = layout::is_word_label(label);
            let (fs, fg, bold) = if pressed {
                if word {
                    (8.6, fg_pressed, false)
                } else if !label.is_ascii() {
                    (12.4, fg_pressed, false)
                } else if n == 1 {
                    (11.8, fg_pressed, true)
                } else {
                    (9.4, fg_pressed, true)
                }
            } else if word {
                (if label == "Space" { 8.4 } else { 8.6 }, if hovered { C_TEXT } else { C_MUTED }, false)
            } else if !label.is_ascii() {
                (12.6, if hovered { C_TEXT } else { C_TEXT_SOFT }, false)
            } else if n == 1 {
                (12.0, if hovered { C_TEXT } else { 0xD7DAE0 }, false)
            } else {
                (9.6, if hovered { C_TEXT } else { C_MUTED }, false)
            };
            self.gfx.text(g, label, face, fs, bold, fg, Align::Center, true);
        }
    }

    fn paint_packs(&mut self, g: GpGraphics, l: &Layout) {
        let x = l.content_x;
        self.gfx.text(g, "All sound packs", RectF::new(x, l.packs_title_y, 220.0, 24.0), 15.0, true, C_TEXT, Align::Near, true);

        for (i, card) in l.cards.iter().enumerate() {
            let info = &PACK_INFOS[i];
            let c_acc = info.accent_rgb & 0x00FF_FFFF;
            let hovered = self.hover == Target::Pack(i);
            let r = *card;
            let bg = if hovered { 0x17181C } else { C_PANEL };
            self.gfx.fill_round(g, r, 13.0, bg);
            let border = if hovered { C_BORDER_HI } else { C_BORDER };
            self.gfx.stroke_round(g, RectF::new(r.x + 0.5, r.y + 0.5, r.w - 1.0, r.h - 1.0), 12.5, border, 1.0);

            // Colored icon tile with a plus glyph.
            let sw = RectF::new(r.x + 12.0, r.y + 13.0, 40.0, 40.0);
            self.gfx.fill_round(g, sw, 11.0, c_acc);
            let scx = sw.cx();
            let scy = sw.cy();
            let glyph = text_on(c_acc);
            self.gfx.fill_round(g, RectF::new(scx - 2.8, scy - 9.0, 5.6, 18.0), 2.4, glyph);
            self.gfx.fill_round(g, RectF::new(scx - 9.0, scy - 2.8, 18.0, 5.6), 2.4, glyph);

            let tx = r.x + 64.0;
            let text_w = (r.w - 64.0 - 34.0).max(60.0);
            self.gfx.text_ellipsis(g, info.name, RectF::new(tx, r.y + 14.0, text_w, 19.0), 13.2, true, C_TEXT, Align::Near, true);
            self.gfx.text_ellipsis(g, info.short, RectF::new(tx, r.y + 34.0, text_w, 15.0), 10.6, false, C_MUTED, Align::Near, true);

            // Chevron on every card, as in the reference.
            let chx = r.right() - 20.0;
            let chy = r.cy();
            let cc = if hovered { C_TEXT } else { C_DIM };
            self.gfx.line(g, chx - 2.0, chy - 4.0, chx + 2.0, chy, cc, 1.3);
            self.gfx.line(g, chx + 2.0, chy, chx - 2.0, chy + 4.0, cc, 1.3);
        }
    }

    fn paint_card(&self, g: GpGraphics, r: RectF, radius: f32) {
        self.gfx.fill_round(g, r, radius, C_PANEL);
        self.gfx.stroke_round(g, RectF::new(r.x + 0.5, r.y + 0.5, r.w - 1.0, r.h - 1.0), radius - 0.5, C_BORDER, 1.0);
    }

    // ----- settings page ------------------------------------------------------------------

    fn paint_settings(&mut self, g: GpGraphics, l: &Layout, muted: bool) {
        // Master volume.
        let vc = l.volume_card;
        self.paint_card(g, vc, 14.0);
        self.gfx.text(g, "Master volume", RectF::new(vc.x + 24.0, vc.y + 18.0, 240.0, 22.0), 14.0, true, C_TEXT, Align::Near, true);
        self.gfx.text(g, "Applies to key sounds and the preview.", RectF::new(vc.x + 24.0, vc.y + 38.0, 320.0, 16.0), 10.0, false, C_DIM, Align::Near, true);
        self.gfx.mono(g, &format!("{}%", self.settings.volume), RectF::new(vc.right() - 24.0 - 96.0, vc.y + 18.0, 96.0, 22.0), 14.0, true, if muted { C_MUTED } else { C_TEXT }, Align::Far, true);
        let vt = l.volume_slider;
        let pct = self.settings.volume.min(100) as f32 / 100.0;
        self.gfx.fill_round(g, vt, 3.0, 0x26282D);
        let fill_w = (vt.w * pct).max(if self.settings.volume > 0 { 3.0 } else { 0.0 });
        if fill_w > 0.0 {
            self.gfx.fill_round(g, RectF::new(vt.x, vt.y, fill_w, vt.h), 3.0, if muted { 0x55585F } else { C_TEXT });
        }
        let thumb_x = vt.x + vt.w * pct;
        let thumb_y = vt.cy();
        let active = self.dragging_volume || self.hover == Target::VolumeTrack;
        if active {
            self.gfx.fill_circle(g, thumb_x, thumb_y, 10.5, a(0xFFFFFF, 26));
        }
        self.gfx.fill_circle(g, thumb_x, thumb_y, 7.0, 0xF5F6FA);
        self.gfx.stroke_circle(g, thumb_x, thumb_y, 7.0, 0x0A0B0D, 2.0);

        // Keyboard language.
        let lc = l.language_card;
        self.paint_card(g, lc, 14.0);
        self.gfx.text(g, "Keyboard language", RectF::new(lc.x + 24.0, lc.y + 16.0, 260.0, 22.0), 14.0, true, C_TEXT, Align::Near, true);
        self.gfx.text(g, "Auto follows the Windows keyboard layout.", RectF::new(lc.x + 24.0, lc.y + 34.0, 360.0, 16.0), 10.0, false, C_DIM, Align::Near, true);
        for (i, lang) in [Language::Auto, Language::English, Language::Spanish].into_iter().enumerate() {
            let r = l.language_btns[i];
            let selected = self.settings.language == lang;
            let hov = self.hover == Target::Language(lang);
            let bg = if selected { 0x26272D } else if hov { 0x1B1C21 } else { 0x141519 };
            self.gfx.fill_round(g, r, 8.0, bg);
            let border = if selected { a(0xFFFFFF, 70) } else if hov { C_BORDER_HI } else { C_BORDER };
            self.gfx.stroke_round(g, RectF::new(r.x + 0.5, r.y + 0.5, r.w - 1.0, r.h - 1.0), 7.5, border, 1.0);
            let fg = if selected { C_TEXT } else if hov { C_TEXT_SOFT } else { C_MUTED };
            self.gfx.text(g, lang.button_label(), r, 9.6, selected, fg, Align::Center, true);
        }

        // Start with Windows.
        let ac = l.autostart_card;
        self.paint_card(g, ac, 14.0);
        let on = self.settings.start_with_windows;
        let row = l.autostart_row;
        let hov = self.hover == Target::Autostart;
        self.gfx.text(g, "Start with Windows", RectF::new(row.x, row.y, 200.0, 18.0), 12.0, false, if hov { C_TEXT } else { C_TEXT_SOFT }, Align::Near, true);
        self.gfx.text(g, "Keeps the sounds ready right after you sign in.", RectF::new(row.x, row.y + 17.0, 300.0, 14.0), 9.6, false, C_DIM, Align::Near, true);
        let tp = l.autostart_toggle;
        self.gfx.fill_round(g, tp, 10.0, if on { C_ACCENT } else if hov { 0x2A2C31 } else { 0x232529 });
        let tp_border = if on { a(0xFFFFFF, 90) } else if hov { C_BORDER_HI } else { a(C_BORDER_HI, 180) };
        self.gfx.stroke_round(g, RectF::new(tp.x + 0.5, tp.y + 0.5, tp.w - 1.0, tp.h - 1.0), 9.5, tp_border, 1.0);
        let kx = if on { tp.right() - 10.0 } else { tp.x + 10.0 };
        self.gfx.fill_circle(g, kx, tp.cy(), 6.0, if on { 0x0E0F12 } else { 0x8A8F99 });

        // Engine status.
        self.paint_engine_card(g, l.engine_card);

        // Administrator mode: elevation is what lets Raw Input reach the app while
        // Task Manager, cmd or PowerShell run as administrator.
        let ac = l.admin_card;
        self.paint_card(g, ac, 14.0);
        let elevated = win::is_elevated();
        self.gfx.fill_circle(g, ac.x + 27.0, ac.y + 24.0, 4.0, if elevated { C_GREEN } else { C_MUTED });
        self.gfx.text(g, "Administrator mode", RectF::new(ac.x + 40.0, ac.y + 12.0, 260.0, 20.0), 13.0, true, C_TEXT, Align::Near, true);
        self.gfx.text_ellipsis(
            g,
            if elevated {
                "Running as administrator: key sounds also play inside Task Manager, cmd and PowerShell (admin)."
            } else {
                "Hear key sounds inside Task Manager, cmd or PowerShell (admin) by restarting elevated."
            },
            RectF::new(ac.x + 40.0, ac.y + 33.0, (ac.w - 40.0 - 24.0 - 230.0).max(120.0), 16.0),
            9.8,
            false,
            C_DIM,
            Align::Near,
            true,
        );
        let ar = l.admin_btn;
        let ahov = self.hover == Target::Elevate;
        let (abg, aborder, afg) = if elevated {
            (0x141519, C_BORDER, C_MUTED)
        } else if ahov {
            (0x24262B, C_BORDER_HI, C_TEXT)
        } else {
            (0x1B1C21, C_BORDER, C_TEXT_SOFT)
        };
        self.gfx.fill_round(g, ar, 9.0, abg);
        self.gfx.stroke_round(g, RectF::new(ar.x + 0.5, ar.y + 0.5, ar.w - 1.0, ar.h - 1.0), 8.5, aborder, 1.0);
        let label = if elevated { "Already administrator" } else { "Restart as administrator" };
        self.gfx.text(g, label, ar, 10.4, true, afg, Align::Center, true);

        // Updates.
        let uc = l.update_card;
        self.paint_card(g, uc, 14.0);
        self.gfx.text(g, "Updates", RectF::new(uc.x + 24.0, uc.y + 16.0, 260.0, 22.0), 14.0, true, C_TEXT, Align::Near, true);
        let version = format!("Clackwave v{APP_VERSION}");
        self.gfx.text(g, &version, RectF::new(uc.x + 24.0, uc.y + 36.0, 320.0, 16.0), 10.0, false, C_DIM, Align::Near, true);
        let state = self.update_snapshot();
        let (status, status_color) = match &state {
            UpdateState::Idle => (
                if self.no_update_check {
                    "Automatic checks are off (--no-update-check); Check now still works."
                } else if self.settings.auto_update_check {
                    "Automatic checks are on."
                } else {
                    "Automatic checks are off."
                }
                .to_string(),
                C_MUTED,
            ),
            UpdateState::Checking => ("Checking for updates...".to_string(), C_MUTED),
            UpdateState::UpToDate => {
                let skipped = &self.settings.dismissed_version;
                if !skipped.is_empty() && update::is_newer(skipped, APP_VERSION) {
                    (format!("Version {skipped} skipped. Check now to review it."), C_MUTED)
                } else {
                    ("You're up to date.".to_string(), C_GREEN)
                }
            }
            UpdateState::Available(info) => (format!("Version {} is available.", info.version), C_GREEN),
            UpdateState::Downloading(_) => ("Downloading...".to_string(), C_TEXT_SOFT),
            UpdateState::Installing(_) => ("Starting the installer...".to_string(), C_TEXT_SOFT),
            UpdateState::Failed(message) => (message.clone(), C_AMBER),
        };
        self.gfx.text_ellipsis(
            g,
            &status,
            RectF::new(uc.x + 24.0, uc.y + 52.0, uc.w - 48.0, 15.0),
            9.8,
            false,
            status_color,
            Align::Near,
            true,
        );

        let cb = l.update_check_btn;
        let busy = state.is_busy();
        let check_hot = self.hover == Target::UpdateCheck && !busy;
        let (cbg, cborder, cfg) = if busy {
            (0x141519, C_BORDER, C_DIM)
        } else if check_hot {
            (0x24262B, C_BORDER_HI, C_TEXT)
        } else {
            (0x1B1C21, C_BORDER, C_TEXT_SOFT)
        };
        self.gfx.fill_round(g, cb, 8.0, cbg);
        self.gfx.stroke_round(g, RectF::new(cb.x + 0.5, cb.y + 0.5, cb.w - 1.0, cb.h - 1.0), 7.5, cborder, 1.0);
        self.gfx.text(g, "Check now", cb, 9.6, true, cfg, Align::Center, true);

        if self.update_now_ready() {
            let ub = l.update_now_btn;
            let now_hot = self.hover == Target::UpdateNow;
            let top = shade(C_ACCENT, if now_hot { 0.14 } else { 0.05 });
            let bottom = shade(C_ACCENT, if now_hot { 0.02 } else { -0.08 });
            self.gfx.fill_round_gradient(g, ub, 8.0, top, bottom);
            self.gfx.stroke_round(
                g,
                RectF::new(ub.x + 0.5, ub.y + 0.5, ub.w - 1.0, ub.h - 1.0),
                7.5,
                a(mix_rgb(C_ACCENT, 0xFFFFFF, 0.35), if now_hot { 160 } else { 80 }),
                1.0,
            );
            self.gfx.text(g, "Update now", ub, 9.6, true, text_on(C_ACCENT), Align::Center, true);
        }

        // Automatic checks: persisted in settings.ini; disabled for this session by --no-update-check.
        self.gfx.fill_rect(g, RectF::new(uc.x + 24.0, uc.y + 104.0, uc.w - 48.0, 1.0), 0x1F2024);
        let row = l.update_auto_row;
        let on = self.settings.auto_update_check;
        let disabled = self.no_update_check;
        let hov = self.hover == Target::AutoUpdateCheck && !disabled;
        self.gfx.text(
            g,
            "Check for updates automatically",
            RectF::new(row.x, row.y, 300.0, 18.0),
            12.0,
            false,
            if hov { C_TEXT } else { C_TEXT_SOFT },
            Align::Near,
            true,
        );
        self.gfx.text_ellipsis(
            g,
            "At most once a day; nothing else goes online.",
            RectF::new(row.x, row.y + 17.0, (row.w - 56.0).max(80.0), 14.0),
            9.6,
            false,
            C_DIM,
            Align::Near,
            true,
        );
        let tp = l.update_auto_toggle;
        let track = if disabled {
            if on { 0x3A3D44 } else { 0x1B1C20 }
        } else if on {
            C_ACCENT
        } else if hov {
            0x2A2C31
        } else {
            0x232529
        };
        self.gfx.fill_round(g, tp, 10.0, track);
        let tp_border = if on && !disabled { a(0xFFFFFF, 90) } else if hov { C_BORDER_HI } else { a(C_BORDER_HI, 180) };
        self.gfx.stroke_round(g, RectF::new(tp.x + 0.5, tp.y + 0.5, tp.w - 1.0, tp.h - 1.0), 9.5, tp_border, 1.0);
        let kx = if on { tp.right() - 10.0 } else { tp.x + 10.0 };
        self.gfx.fill_circle(g, kx, tp.cy(), 6.0, if on { 0x0E0F12 } else { 0x8A8F99 });
    }

    fn paint_engine_card(&mut self, g: GpGraphics, ec: RectF) {
        self.paint_card(g, ec, 14.0);
        let s = &self.audio.shared;
        let init_done = s.init_done.load(Ordering::Relaxed);
        let device_ok = s.device_ok.load(Ordering::Relaxed);
        let low_lat = s.low_latency.load(Ordering::Relaxed);
        let rate = s.sample_rate.load(Ordering::Relaxed);
        let ch = s.channels.load(Ordering::Relaxed);
        let lat_ms = s.latency_ms();
        let muted = self.settings.muted;
        let (dot, status, badge) = if self.input_error.is_some() {
            (0xFF6B6B, "Input unavailable", "ERR")
        } else if !init_done || !device_ok {
            (C_AMBER, if init_done { "Audio unavailable" } else { "Starting audio…" }, "WAIT")
        } else if muted {
            (C_AMBER, "Muted", "OFF")
        } else {
            (C_GREEN, "Listening", "LIVE")
        };
        let rx = ec.x + 24.0;
        let rw = ec.w - 48.0;
        let top = ec.y + 16.0;
        self.gfx.fill_circle(g, rx + 4.5, top + 11.0, 7.0, a(dot, 32));
        self.gfx.fill_circle(g, rx + 4.5, top + 11.0, 4.0, dot);
        self.gfx.text_ellipsis(g, status, RectF::new(rx + 16.0, top, rw - 60.0, 22.0), 12.6, true, C_TEXT, Align::Near, true);
        self.gfx.tracked(g, badge, rx + rw - 32.0, top + 4.0, 14.0, 8.2, true, dot, 0.8);
        self.gfx.fill_rect(g, RectF::new(rx, ec.y + 44.0, rw, 1.0), 0x1F2024);

        let col2 = rx + rw * 0.5 + 12.0;
        let r1 = ec.y + 56.0;
        self.gfx.text(g, "Engine buffer", RectF::new(rx, r1, 110.0, 15.0), 10.2, false, C_MUTED, Align::Near, true);
        let lat_str = if device_ok && rate > 0 { format!("{lat_ms:.1} ms") } else { "—".to_string() };
        self.gfx.mono(g, &lat_str, RectF::new(rx + 86.0, r1 - 1.0, 120.0, 17.0), 11.4, true, C_TEXT, Align::Far, true);
        let sub1 = if !device_ok {
            if init_done { "Waiting for an output device" } else { "Opening output…" }
        } else if low_lat {
            "IAudioClient3 minimum period"
        } else {
            "WASAPI shared mode · default period"
        };
        self.gfx.text_ellipsis(g, sub1, RectF::new(rx, r1 + 16.0, rw * 0.5 - 20.0, 13.0), 8.9, false, C_DIM, Align::Near, false);

        let r2 = ec.y + 56.0;
        self.gfx.text(g, "Key map", RectF::new(col2, r2, 100.0, 15.0), 10.2, false, C_MUTED, Align::Near, true);
        self.gfx.mono(g, "127 keys", RectF::new(col2 + 86.0, r2 - 1.0, 120.0, 17.0), 11.4, true, C_TEXT, Align::Far, true);
        self.gfx.text(g, "A unique voice for every key", RectF::new(col2, r2 + 16.0, rw * 0.5 - 20.0, 13.0), 8.9, false, C_DIM, Align::Near, false);

        let r3 = ec.y + 100.0;
        self.gfx.text(g, "Output", RectF::new(rx, r3, 60.0, 15.0), 10.2, false, C_MUTED, Align::Near, true);
        let out_str = if device_ok && rate > 0 {
            let khz = rate as f32 / 1000.0;
            let chs = match ch {
                1 => "Mono".to_string(),
                2 => "Stereo".to_string(),
                0 => "—".to_string(),
                n => format!("{n} ch"),
            };
            format!("{khz:.1} kHz · {chs}")
        } else {
            "—".to_string()
        };
        self.gfx.mono(g, &out_str, RectF::new(rx + 50.0, r3 - 1.0, rw - 50.0, 17.0), 10.5, false, C_TEXT_SOFT, Align::Far, true);

        let r4 = ec.y + 126.0;
        self.gfx.text(g, "Input mode", RectF::new(rx, r4, 110.0, 15.0), 10.2, false, C_MUTED, Align::Near, true);
        let mode = if self.allow_injected { "Raw Input · injected allowed" } else { "Raw Input · hardware only" };
        self.gfx.text_ellipsis(g, mode, RectF::new(rx + 86.0, r4, rw - 86.0, 15.0), 10.2, false, C_TEXT_SOFT, Align::Far, true);
    }

    // ----- about page ---------------------------------------------------------------------

    fn paint_about(&mut self, g: GpGraphics, l: &Layout) {
        let bc = l.about_card;
        self.paint_card(g, bc, 14.0);
        let logo = RectF::new(bc.x + 26.0, bc.y + 32.0, 64.0, 64.0);
        self.gfx.fill_round_gradient(g, logo, 17.0, 0xFF5A66, 0xE63844);
        let lcx = logo.cx();
        let lcy = logo.cy();
        for (i, bh) in [10.0f32, 20.0, 30.0, 18.0, 8.0].into_iter().enumerate() {
            self.gfx.fill_round(g, RectF::new(lcx - 14.0 + i as f32 * 6.2, lcy - bh * 0.5, 3.4, bh), 1.7, 0xFFFFFF);
        }
        self.gfx.text(g, "Clackwave", RectF::new(bc.x + 108.0, bc.y + 36.0, 240.0, 30.0), 22.0, true, C_TEXT, Align::Near, true);
        self.gfx.text(g, "Mechanical keyboard sounds", RectF::new(bc.x + 108.0, bc.y + 66.0, 240.0, 18.0), 11.0, false, C_MUTED, Align::Near, true);
        let ver = format!("Version {APP_VERSION}  ·  {} key presses", format_count(self.key_presses));
        self.gfx.text(g, &ver, RectF::new(bc.x + 108.0, bc.y + 88.0, 300.0, 18.0), 10.0, false, C_DIM, Align::Near, true);

        // Privacy.
        let pc = l.privacy_card;
        self.paint_card(g, pc, 14.0);
        self.gfx.fill_circle(g, pc.x + 27.0, pc.y + 26.0, 8.5, a(C_GREEN, 32));
        self.gfx.fill_circle(g, pc.x + 27.0, pc.y + 26.0, 4.0, C_GREEN);
        self.gfx.text(g, "Stays on this PC", RectF::new(pc.x + 46.0, pc.y + 16.0, pc.w - 62.0, 22.0), 13.0, true, C_TEXT, Align::Near, true);
        let lines = self.gfx.wrap_lines(
            g,
            "No account and no keystroke log. Keys choose a sound and light the keyboard, then they are gone. The optional update check is the only network use.",
            10.2,
            false,
            pc.w - 62.0,
        );
        let mut py = pc.y + 42.0;
        for line in lines.iter().take(3) {
            self.gfx.text(g, line, RectF::new(pc.x + 46.0, py, pc.w - 62.0, 14.0), 10.2, false, C_MUTED, Align::Near, true);
            py += 14.0;
        }

        // Quit.
        let qb = l.quit_btn;
        let qhov = self.hover == Target::Quit;
        let qbg = if qhov { mix_rgb(0x141519, 0xC63A3A, 0.20) } else { 0x141519 };
        let qborder = if qhov { mix_rgb(C_BORDER, 0xD24B4B, 0.55) } else { C_BORDER };
        let qfg = if qhov { 0xFFA3A3 } else { C_TEXT_SOFT };
        self.gfx.fill_round(g, qb, 10.0, qbg);
        self.gfx.stroke_round(g, RectF::new(qb.x + 0.5, qb.y + 0.5, qb.w - 1.0, qb.h - 1.0), 9.5, qborder, 1.0);
        let pw_x = qb.x + 24.0;
        let pw_y = qb.cy();
        self.gfx.stroke_arc(g, pw_x, pw_y, 4.6, 310.0, 280.0, qfg, 1.3);
        self.gfx.line(g, pw_x, pw_y - 5.8, pw_x, pw_y - 1.2, qfg, 1.3);
        self.gfx.text(g, "Quit Clackwave", RectF::new(qb.x + 40.0, qb.y, qb.w - 48.0, qb.h), 11.0, true, qfg, Align::Near, true);
    }

    // ----- sidebar ------------------------------------------------------------------------

    fn paint_sidebar(&mut self, g: GpGraphics, l: &Layout) {
        let h = l.h;
        self.gfx.fill_rect(g, RectF::new(0.0, 0.0, SIDEBAR_W, h), C_SIDEBAR);
        self.gfx.fill_rect(g, RectF::new(SIDEBAR_W - 1.0, 0.0, 1.0, h), 0x17181C);

        // Brand: red keycap tile with a waveform mark and the wordmark.
        let logo = RectF::new(24.0, 26.0, 40.0, 40.0);
        self.gfx.fill_round_gradient(g, logo, 11.0, 0xFF5A66, 0xE63844);
        let lcx = logo.cx();
        let lcy = logo.cy();
        for (i, bh) in [8.0f32, 15.0, 22.0, 13.0, 6.0].into_iter().enumerate() {
            self.gfx.fill_round(g, RectF::new(lcx - 12.0 + i as f32 * 5.4, lcy - bh * 0.5, 2.8, bh), 1.4, 0xFFFFFF);
        }
        self.gfx.text(g, "Clackwave", RectF::new(74.0, 24.0, 180.0, 26.0), 19.0, true, C_TEXT, Align::Near, true);
        self.gfx.text(g, "Mechanical keyboard sounds", RectF::new(74.0, 48.0, 180.0, 16.0), 9.6, false, C_DIM, Align::Near, true);

        // Navigation: Home / Settings / About.
        for (i, (page, label)) in [(Page::Home, "Home"), (Page::Settings, "Settings"), (Page::About, "About")]
            .into_iter()
            .enumerate()
        {
            let r = l.nav_items[i];
            let selected = self.page == page;
            let hovered = self.hover == Target::Nav(page);
            if selected {
                self.gfx.fill_round(g, r, 12.0, 0x1D1E23);
            } else if hovered {
                self.gfx.fill_round(g, r, 12.0, 0x151619);
            }
            let fg = if selected { C_TEXT } else if hovered { C_TEXT_SOFT } else { C_MUTED };
            let ix = r.x + 24.0;
            let iy = r.cy();
            match page {
                Page::Home => {
                    self.gfx.line(g, ix - 6.0, iy - 1.0, ix, iy - 6.0, fg, 1.5);
                    self.gfx.line(g, ix, iy - 6.0, ix + 6.0, iy - 1.0, fg, 1.5);
                    self.gfx.line(g, ix - 4.5, iy - 1.0, ix - 4.5, iy + 5.5, fg, 1.5);
                    self.gfx.line(g, ix + 4.5, iy - 1.0, ix + 4.5, iy + 5.5, fg, 1.5);
                    self.gfx.line(g, ix - 4.5, iy + 5.5, ix + 4.5, iy + 5.5, fg, 1.5);
                }
                Page::Settings => {
                    self.gfx.stroke_circle(g, ix, iy, 4.8, fg, 1.5);
                    self.gfx.fill_circle(g, ix, iy, 1.6, fg);
                    for k in 0..8 {
                        let ang = k as f32 * std::f32::consts::FRAC_PI_4;
                        let (s, c) = ang.sin_cos();
                        self.gfx.line(g, ix + c * 5.2, iy + s * 5.2, ix + c * 7.2, iy + s * 7.2, fg, 1.5);
                    }
                }
                Page::About => {
                    self.gfx.stroke_circle(g, ix, iy, 7.4, fg, 1.4);
                    self.gfx.fill_circle(g, ix, iy - 3.6, 1.2, fg);
                    self.gfx.line(g, ix, iy - 0.8, ix, iy + 4.2, fg, 1.5);
                }
            }
            self.gfx.text(g, label, RectF::new(r.x + 48.0, r.y, r.w - 60.0, r.h), 13.0, selected, fg, Align::Near, true);
        }
    }

    fn paint_scrollbar(&self, g: GpGraphics, l: &Layout) {
        if l.max_scroll <= 0.5 {
            return;
        }
        let track = RectF::new(l.w - 9.0, 10.0, 4.0, l.h - 20.0);
        self.gfx.fill_round(g, track, 2.0, a(0xFFFFFF, 16));
        let ratio = (l.h / l.content_height.max(1.0)).clamp(0.08, 1.0);
        let thumb_h = (track.h * ratio).max(30.0);
        let frac = if l.max_scroll > 0.01 { (self.scroll_y / l.max_scroll).clamp(0.0, 1.0) } else { 0.0 };
        let thumb_y = track.y + (track.h - thumb_h) * frac;
        self.gfx.fill_round(g, RectF::new(track.x, thumb_y, 4.0, thumb_h), 2.0, a(0xFFFFFF, 0x3A));
    }

    fn paint_toast(&mut self, g: GpGraphics, l: &Layout, text: &str, tint: u32) {
        let main_w = l.main_view.w;
        let (tw, _) = self.gfx.measure(g, text, Family::Ui, 11.0, false, None);
        let box_w = (tw + 50.0).clamp(180.0, (main_w - 36.0).max(180.0));
        let box_h = 34.0;
        let bx = SIDEBAR_W + (main_w - box_w) * 0.5;
        let by = l.h - 50.0;
        self.gfx.fill_round(g, RectF::new(bx, by + 3.0, box_w, box_h), 17.0, a(0x000000, 0x55));
        self.gfx.fill_round(g, RectF::new(bx, by, box_w, box_h), 17.0, 0x1F2430);
        self.gfx.stroke_round(g, RectF::new(bx + 0.5, by + 0.5, box_w - 1.0, box_h - 1.0), 16.5, mix_rgb(C_BORDER_HI, tint, 0.35), 1.0);
        self.gfx.fill_circle(g, bx + 18.0, by + box_h * 0.5, 3.4, tint);
        self.gfx.text_ellipsis(g, text, RectF::new(bx + 29.0, by, box_w - 41.0, box_h), 11.0, false, C_TEXT, Align::Near, true);
    }

    fn paint_modal(&mut self, g: GpGraphics, l: &Layout, accent: u32) {
        let m = l.modal;
        self.gfx.fill_rect(g, RectF::new(0.0, 0.0, l.w + 2.0, l.h + 2.0), a(0x050609, 0xC7));
        self.gfx.fill_round(g, RectF::new(m.x, m.y + 9.0, m.w, m.h), 18.0, a(0x000000, 0x66));
        self.gfx.fill_round_gradient(g, m, 18.0, 0x1D212C, 0x161921);
        self.gfx.stroke_round(g, RectF::new(m.x + 0.5, m.y + 0.5, m.w - 1.0, m.h - 1.0), 17.5, mix_rgb(C_BORDER_HI, accent, 0.18), 1.2);

        let pad = 28.0;
        let tx = m.x + pad;
        let tw = m.w - pad * 2.0;
        self.gfx.text(g, "Credits & licenses", RectF::new(tx, m.y + 12.0, tw - 48.0, 32.0), 20.0, true, C_TEXT, Align::Near, true);
        let subtitle = format!("Clackwave {APP_VERSION}  ·  Built with Rust for Windows");
        self.gfx.text(g, &subtitle, RectF::new(tx, m.y + 56.0, tw - 48.0, 18.0), 10.3, false, C_DIM, Align::Near, true);
        self.gfx.fill_rect(g, RectF::new(tx, m.y + 80.0, tw, 1.0), a(0xFFFFFF, 0x2A));

        // Corner close button.
        let cr = l.modal_close;
        let close_hot = self.hover == Target::ModalClose || self.hover == Target::ModalDone;
        self.gfx.fill_circle(g, cr.cx(), cr.cy(), 15.0, if close_hot { 0x323A4C } else { 0x252B39 });
        self.gfx.stroke_circle(g, cr.cx(), cr.cy(), 15.0, if close_hot { a(accent, 150) } else { 0x3A4254 }, 1.0);
        let xc = if close_hot { C_TEXT } else { C_MUTED };
        self.gfx.line(g, cr.cx() - 4.3, cr.cy() - 4.3, cr.cx() + 4.3, cr.cy() + 4.3, xc, 1.6);
        self.gfx.line(g, cr.cx() + 4.3, cr.cy() - 4.3, cr.cx() - 4.3, cr.cy() + 4.3, xc, 1.6);

        let body_size = 10.6f32;
        let line_h = body_size * 1.44;
        let mut y = m.y + 92.0;
        let head_hot = detail(accent);
        let sections: [(&str, u32, &str); 4] = [
            (
                "SWITCH RECORDINGS",
                head_hot,
                "Keyboard sounds from Mechvibes (https://mechvibes.com) and community sound-pack authors, licensed under CC BY 4.0 or MIT as listed in CREDITS.md. Recordings were sliced per key, fade-trimmed and loudness-leveled; keys sharing a slice or missing from a pack received custom-tuned per-key variants, and press-only packs get derived soft release sounds. Clackwave is not affiliated with or endorsed by Mechvibes, robolab.io, or switch manufacturers.",
            ),
            (
                "YOUR PRIVACY",
                C_GREEN,
                "Clackwave reads physical key presses only to choose a sound and light up the live keyboard. Keys are never stored, sent, or turned into text (the opt-in --trace-file logs only key IDs). Network use is only the optional update check; there is no account and no telemetry. Injected keystrokes are ignored by default.",
            ),
            (
                "HOW IT IS BUILT",
                head_hot,
                "Written in Rust with a native Win32 interface, WASAPI audio output and GDI+ drawing. No Electron, no WebView, no background services. Sound packs are pre-sliced at build time, resampled once when loaded, and mixed on a dedicated real-time audio thread.",
            ),
            (
                "TRADEMARKS",
                C_MUTED,
                "Cherry MX, Topre, Everglide and other product names are trademarks of their respective owners. They identify switch types only; Clackwave is not affiliated with or endorsed by them.",
            ),
        ];
        for (idx, (heading, tint, body)) in sections.iter().enumerate() {
            self.gfx.tracked(g, heading, tx, y, 13.0, 8.7, true, *tint, 1.3);
            y += 15.0;
            let color = if idx == 3 { C_MUTED } else { C_TEXT_SOFT };
            let lines = self.gfx.wrap_lines(g, body, body_size, false, tw);
            for line in &lines {
                self.gfx.text(g, line, RectF::new(tx, y, tw, line_h + 2.0), body_size, false, color, Align::Near, false);
                y += line_h;
            }
            y += if idx == 3 { 2.0 } else { 10.0 };
        }

        // Buttons.
        let sb = l.modal_site;
        let db = l.modal_done;
        let site_hot = self.hover == Target::ModalSite;
        let done_hot = self.hover == Target::ModalDone;

        self.gfx.fill_rect(g, RectF::new(m.x + pad, m.bottom() - 75.0, tw, 1.0), a(0xFFFFFF, 0x1E));
        let foot = "CC BY 4.0  ·  creativecommons.org/licenses/by/4.0";
        self.gfx.text_ellipsis(g, foot, RectF::new(tx, m.bottom() - 54.0, (tw - 330.0).max(80.0), 16.0), 8.8, false, C_DIM, Align::Near, true);

        let stop = shade(accent, if site_hot { 0.14 } else { 0.05 });
        let sbot = shade(accent, if site_hot { 0.02 } else { -0.08 });
        self.gfx.fill_round_gradient(g, sb, 10.2, stop, sbot);
        self.gfx.stroke_round(
            g,
            RectF::new(sb.x + 0.6, sb.y + 0.6, sb.w - 1.2, sb.h - 1.2),
            9.6,
            a(mix_rgb(accent, 0xFFFFFF, 0.35), if site_hot { 160 } else { 80 }),
            1.0,
        );
        self.gfx.text(g, "Open mechvibes.com", sb, 10.8, true, text_on(accent), Align::Center, true);

        self.gfx.fill_round(g, db, 10.0, if done_hot { 0x2C3345 } else { 0x242A38 });
        self.gfx.stroke_round(g, RectF::new(db.x + 0.5, db.y + 0.5, db.w - 1.0, db.h - 1.0), 9.5, if done_hot { C_BORDER_HI } else { 0x343C4E }, 1.0);
        self.gfx.text(g, "Close", db, 10.8, true, if done_hot { C_TEXT } else { C_TEXT_SOFT }, Align::Center, true);
    }

    fn paint_update_modal(&mut self, g: GpGraphics, l: &Layout, accent: u32) {
        let m = l.update_modal;
        self.gfx.fill_rect(g, RectF::new(0.0, 0.0, l.w + 2.0, l.h + 2.0), a(0x050609, 0xC7));
        self.gfx.fill_round(g, RectF::new(m.x, m.y + 9.0, m.w, m.h), 18.0, a(0x000000, 0x66));
        self.gfx.fill_round_gradient(g, m, 18.0, 0x1D212C, 0x161921);
        self.gfx.stroke_round(g, RectF::new(m.x + 0.5, m.y + 0.5, m.w - 1.0, m.h - 1.0), 17.5, mix_rgb(C_BORDER_HI, accent, 0.18), 1.2);

        let pad = 28.0;
        let tx = m.x + pad;
        let tw = m.w - pad * 2.0;
        self.gfx.text(g, "Update available", RectF::new(tx, m.y + 20.0, tw - 48.0, 32.0), 20.0, true, C_TEXT, Align::Near, true);

        let state = self.update_snapshot();
        let (version, notes, page) = match &state {
            UpdateState::Available(info) => (info.version.clone(), info.notes.clone(), info.page.clone()),
            _ => (String::new(), String::new(), String::new()),
        };
        let body = if version.is_empty() {
            "This update is no longer available.".to_string()
        } else {
            format!("Clackwave {version} is available. You have {APP_VERSION}.")
        };
        self.gfx.text_ellipsis(g, &body, RectF::new(tx, m.y + 58.0, tw, 20.0), 12.0, false, C_TEXT_SOFT, Align::Near, true);
        self.gfx.fill_rect(g, RectF::new(tx, m.y + 84.0, tw, 1.0), a(0xFFFFFF, 0x2A));

        // Release notes as plain text (1-3 lines), or the release page when empty.
        let notes_text = if notes.trim().is_empty() { page } else { notes };
        let lines = self.gfx.wrap_lines(g, &notes_text, 10.4, false, tw);
        let mut y = m.y + 100.0;
        for line in lines.iter().filter(|line| !line.trim().is_empty()).take(3) {
            self.gfx.text_ellipsis(g, line, RectF::new(tx, y, tw, 16.0), 10.4, false, C_MUTED, Align::Near, true);
            y += 16.0;
        }

        // Corner close button, same shape as the credits dialog.
        let cr = l.update_modal_close;
        let close_hot = self.hover == Target::UpdateClose || self.hover == Target::UpdateLater;
        self.gfx.fill_circle(g, cr.cx(), cr.cy(), 15.0, if close_hot { 0x323A4C } else { 0x252B39 });
        self.gfx.stroke_circle(g, cr.cx(), cr.cy(), 15.0, if close_hot { a(accent, 150) } else { 0x3A4254 }, 1.0);
        let xc = if close_hot { C_TEXT } else { C_MUTED };
        self.gfx.line(g, cr.cx() - 4.3, cr.cy() - 4.3, cr.cx() + 4.3, cr.cy() + 4.3, xc, 1.6);
        self.gfx.line(g, cr.cx() + 4.3, cr.cy() - 4.3, cr.cx() - 4.3, cr.cy() + 4.3, xc, 1.6);

        self.gfx.fill_rect(g, RectF::new(m.x + pad, m.bottom() - 72.0, tw, 1.0), a(0xFFFFFF, 0x1E));
        // Same rule as the install guard: only claim verification when a usable checksum exists.
        let has_checksum = match &state {
            UpdateState::Available(info) => info
                .asset_for_platform()
                .and_then(|asset| valid_sha256(asset.sha256.as_deref()))
                .is_some(),
            _ => false,
        };
        let foot = if has_checksum { "SHA-256 verified before install." } else { "No SHA-256 published." };
        self.gfx.text_ellipsis(g, foot, RectF::new(tx, m.bottom() - 52.0, (tw - 380.0).max(60.0), 16.0), 8.8, false, C_DIM, Align::Near, true);

        let lb = l.update_modal_later;
        let later_hot = self.hover == Target::UpdateLater;
        self.gfx.fill_round(g, lb, 10.0, if later_hot { 0x2C3345 } else { 0x242A38 });
        self.gfx.stroke_round(g, RectF::new(lb.x + 0.5, lb.y + 0.5, lb.w - 1.0, lb.h - 1.0), 9.5, if later_hot { C_BORDER_HI } else { 0x343C4E }, 1.0);
        self.gfx.text(g, "Later", lb, 10.8, true, if later_hot { C_TEXT } else { C_TEXT_SOFT }, Align::Center, true);

        if let UpdateState::Available(info) = &state {
            let sb = l.update_modal_skip;
            let skip_hot = self.hover == Target::UpdateSkip;
            self.gfx.fill_round(g, sb, 10.0, if skip_hot { 0x2C3345 } else { 0x242A38 });
            self.gfx.stroke_round(g, RectF::new(sb.x + 0.5, sb.y + 0.5, sb.w - 1.0, sb.h - 1.0), 9.5, if skip_hot { C_BORDER_HI } else { 0x343C4E }, 1.0);
            self.gfx.text(g, "Skip this version", sb, 10.0, true, if skip_hot { C_TEXT } else { C_TEXT_SOFT }, Align::Center, true);

            // Same rule as the install guard: never offer an install that cannot succeed.
            if install_ready(info) {
                let nb = l.update_modal_now;
                let now_hot = self.hover == Target::UpdateNow;
                let stop = shade(accent, if now_hot { 0.14 } else { 0.05 });
                let sbot = shade(accent, if now_hot { 0.02 } else { -0.08 });
                self.gfx.fill_round_gradient(g, nb, 10.2, stop, sbot);
                self.gfx.stroke_round(
                    g,
                    RectF::new(nb.x + 0.6, nb.y + 0.6, nb.w - 1.2, nb.h - 1.2),
                    9.6,
                    a(mix_rgb(accent, 0xFFFFFF, 0.35), if now_hot { 160 } else { 80 }),
                    1.0,
                );
                self.gfx.text(g, "Update now", nb, 10.8, true, text_on(accent), Align::Center, true);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Update workers
// ---------------------------------------------------------------------------

/// True when the last successful check is old enough (or never ran).
fn auto_check_due(last_check: u64) -> bool {
    if last_check == 0 {
        return true;
    }
    let now = update::now_unix();
    now < last_check || now - last_check >= update::CHECK_INTERVAL_SECS
}

/// Worker-side state change (never touches Ui or Settings).
fn set_shared_update_state(state: &Mutex<UpdateState>, next: UpdateState) {
    match state.lock() {
        Ok(mut guard) => *guard = next,
        Err(poisoned) => *poisoned.into_inner() = next,
    }
}

/// WM_APP_UPDATE wparam codes posted by the updater workers.
const UPDATE_POST_CHANGED: usize = 0;
/// The setup loader exited without installing (the UAC prompt was declined).
const UPDATE_POST_NOT_STARTED: usize = 1;

fn post_update_message(hwnd: isize, code: usize) {
    unsafe {
        PostMessageW(hwnd as HWND, WM_APP_UPDATE, code, 0);
    }
}

/// How long the setup loader gets after exiting 0 before we conclude that nothing
/// was installed (the UAC prompt was declined). The installer itself waits at most
/// 6 seconds for a running Clackwave to close before installing.
const INSTALL_START_GRACE: Duration = Duration::from_secs(10);

/// Upper bound for the installer process. A setup stuck for minutes must not leave
/// the updater buttons disabled forever.
const INSTALL_WAIT_LIMIT: Duration = Duration::from_secs(5 * 60);

/// Waits for `child` up to `limit`; None means the limit was reached first.
fn wait_for_child(
    child: &mut std::process::Child,
    limit: Duration,
) -> std::io::Result<Option<std::process::ExitStatus>> {
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(Some(status));
        }
        if start.elapsed() >= limit {
            return Ok(None);
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

/// Marker in %TEMP% for an install in flight. A setup that fails after closing
/// Clackwave is then reported on the next start instead of failing silently.
const UPDATE_MARKER_NAME: &str = "Clackwave-update.pending";

fn update_marker_path() -> PathBuf {
    std::env::temp_dir().join(UPDATE_MARKER_NAME)
}

fn write_update_marker(version: &str, installer: &std::path::Path) -> std::io::Result<()> {
    std::fs::write(update_marker_path(), format!("{version}\n{}\n", installer.display()))
}

/// True when `path` is a file this app wrote for an update: an absolute path
/// directly inside the system temp folder whose name is the pending marker or a
/// `Clackwave-update-*.exe` installer. The marker is plain text in a shared folder,
/// so anything else must be ignored (and never deleted).
fn is_update_file(path: &std::path::Path) -> bool {
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
        return false;
    };
    let known_name = name == UPDATE_MARKER_NAME
        || (name.starts_with("Clackwave-update-") && name.ends_with(".exe"));
    if !known_name || !path.is_absolute() {
        return false;
    }
    // Lexical parent comparison rejects ".." tricks and subfolders of the temp dir.
    path.parent() == Some(std::env::temp_dir().as_path())
}

fn parse_update_marker(text: &str) -> Option<(String, PathBuf)> {
    let mut lines = text.lines();
    let version = lines.next()?.trim();
    let installer = lines.next()?.trim();
    if version.is_empty() || installer.is_empty() {
        return None;
    }
    let installer = PathBuf::from(installer);
    if !is_update_file(&installer) {
        return None;
    }
    Some((version.to_string(), installer))
}

/// Consumes the marker at startup. Returns the version when the previous install
/// did not apply; leftover files of a successful update are removed silently.
fn take_pending_update() -> Option<String> {
    let text = std::fs::read_to_string(update_marker_path()).ok()?;
    let _ = std::fs::remove_file(update_marker_path());
    let (version, installer) = parse_update_marker(&text)?;
    let _ = std::fs::remove_file(installer);
    if update::is_newer(&version, APP_VERSION) {
        Some(version)
    } else {
        None
    }
}

/// Best-effort removal of the downloaded installer and the pending marker.
fn discard_update_files(installer: &std::path::Path) {
    let _ = std::fs::remove_file(installer);
    let _ = std::fs::remove_file(update_marker_path());
}

fn snapshot_shared_update_state(state: &Mutex<UpdateState>) -> UpdateState {
    match state.lock() {
        Ok(guard) => guard.clone(),
        Err(poisoned) => poisoned.into_inner().clone(),
    }
}

/// Returns the checksum when it is a full SHA-256 hex digest. Both the install
/// guard and the update dialog footer use this, so they never disagree.
fn valid_sha256(sha: Option<&str>) -> Option<&str> {
    let sha = sha?;
    if sha.len() == 64 && sha.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(sha)
    } else {
        None
    }
}

/// True when an install has a chance to succeed: the release has an asset for this
/// platform and a full SHA-256 digest to verify it with.
fn install_ready(info: &UpdateInfo) -> bool {
    info.asset_for_platform()
        .is_some_and(|asset| valid_sha256(asset.sha256.as_deref()).is_some())
}

/// Saves the verified installer in %TEMP% and returns its path (never overwrites).
fn write_update_file(version: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    use std::io::Write;
    let dir = std::env::temp_dir();
    let base = format!("Clackwave-update-{version}");
    let stamp = update::now_unix();
    for attempt in 0..100 {
        let name = if attempt == 0 { format!("{base}.exe") } else { format!("{base}-{stamp}-{attempt}.exe") };
        let path = dir.join(name);
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => {
                file.write_all(bytes).map_err(|e| format!("Could not save the update: {e}"))?;
                return Ok(path);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("Could not save the update: {e}")),
        }
    }
    Err("Could not save the update: too many leftover files in the temp folder".to_string())
}

/// Downloads, verifies and runs the installer. Runs off the UI thread and only
/// touches the shared state and WM_APP_UPDATE (never Ui, Settings or UI_PTR).
fn run_update_install(state: Arc<Mutex<UpdateState>>, hwnd: isize, info: UpdateInfo, exe_dir: String) {
    let fail = |message: String| {
        set_shared_update_state(&state, UpdateState::Failed(message));
        post_update_message(hwnd, UPDATE_POST_CHANGED);
    };
    let Some(asset) = info.asset_for_platform() else {
        fail("No installer is published for this release".to_string());
        return;
    };
    let checksum = match valid_sha256(asset.sha256.as_deref()) {
        Some(sha) => sha.to_string(),
        None => {
            fail("No checksum published for this release".to_string());
            return;
        }
    };
    let bytes = match update::http_get(&asset.url, update::MAX_DOWNLOAD_BYTES) {
        Ok(bytes) => bytes,
        Err(e) => {
            fail(e);
            return;
        }
    };
    if !update::sha256_hex(&bytes).eq_ignore_ascii_case(&checksum) {
        fail("Checksum mismatch".to_string());
        return;
    }
    let installer = match write_update_file(&info.version, &bytes) {
        Ok(path) => path,
        Err(e) => {
            fail(e);
            return;
        }
    };
    // Track the attempt: a setup that closes Clackwave and then fails leaves a
    // marker, which the next start turns into a message. A successful install is
    // cleaned up silently by the new version when it starts.
    let _ = write_update_marker(&info.version, &installer);
    set_shared_update_state(&state, UpdateState::Installing(info.clone()));
    post_update_message(hwnd, UPDATE_POST_CHANGED);
    let mode = if win::installed_for_all_users() { "/ALLUSERS" } else { "/CURRENTUSER" };
    let log_path = std::env::temp_dir().join("Clackwave-update.log");
    let args = [
        "/VERYSILENT".to_string(),
        "/SUPPRESSMSGBOXES".to_string(),
        "/NORESTART".to_string(),
        "/SP-".to_string(),
        "/NOCANCEL".to_string(),
        "/LAUNCH=1".to_string(),
        format!("/DIR={exe_dir}"),
        mode.to_string(),
        format!("/LOG={}", log_path.display()),
    ];
    // Spawn the installer directly (never through cmd.exe); it closes this app
    // during PrepareToInstall when it proceeds, so do not quit here.
    let mut child = match std::process::Command::new(&installer).args(&args).spawn() {
        Ok(child) => child,
        Err(e) => {
            discard_update_files(&installer);
            fail(format!("Could not start the installer: {e}"));
            return;
        }
    };
    // The setup loader exits 0 both when the real setup started (possibly elevated
    // through UAC) and when the UAC prompt was declined. The installer closes
    // Clackwave in PrepareToInstall when it proceeds, so if this process is still
    // alive after a grace period, nothing was installed.
    match wait_for_child(&mut child, INSTALL_WAIT_LIMIT) {
        Ok(Some(status)) if status.code() == Some(0) => {
            std::thread::sleep(INSTALL_START_GRACE);
            let still_installing = matches!(snapshot_shared_update_state(&state), UpdateState::Installing(_));
            if still_installing {
                // Clean up before publishing Available, so a fast retry cannot race the deletes.
                discard_update_files(&installer);
                set_shared_update_state(&state, UpdateState::Available(info));
                post_update_message(hwnd, UPDATE_POST_NOT_STARTED);
            }
        }
        Ok(Some(status)) => {
            discard_update_files(&installer);
            fail(format!("Update cancelled (setup exit {})", status.code().unwrap_or(-1)));
        }
        Ok(None) => {
            // The installer hung: kill and reap it (it still holds the Inno mutex)
            // before unblocking the UI, instead of leaving it running forever.
            let _ = child.kill();
            let _ = child.wait();
            discard_update_files(&installer);
            set_shared_update_state(&state, UpdateState::Available(info));
            post_update_message(hwnd, UPDATE_POST_NOT_STARTED);
        }
        Err(e) => {
            discard_update_files(&installer);
            fail(format!("Could not wait for the installer: {e}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_marker_round_trips_and_rejects_garbage() {
        let installer = std::env::temp_dir().join("Clackwave-update-9.9.9.exe");
        let text = format!("9.9.9\n{}\n", installer.display());
        let (version, path) = parse_update_marker(&text).unwrap();
        assert_eq!(version, "9.9.9");
        assert_eq!(path, installer);
        assert!(parse_update_marker("").is_none());
        assert!(parse_update_marker("1.2.3\n").is_none());
        assert!(parse_update_marker("\nC:\\temp\\x.exe").is_none());
        // Planted paths outside our temp files are ignored instead of deleted later.
        assert!(parse_update_marker("9.9.9\nC:\\Windows\\System32\\cmd.exe\n").is_none());
        assert!(parse_update_marker("9.9.9\nClackwave-update-9.9.9.exe\n").is_none());
    }

    #[test]
    fn update_marker_only_accepts_our_temp_files() {
        let temp = std::env::temp_dir();
        assert!(is_update_file(&temp.join("Clackwave-update-1.2.3.exe")));
        assert!(is_update_file(&temp.join("Clackwave-update-1.2.3-1700000000-2.exe")));
        assert!(is_update_file(&temp.join(UPDATE_MARKER_NAME)));
        assert!(!is_update_file(std::path::Path::new("Clackwave-update-1.2.3.exe")));
        assert!(!is_update_file(&temp.join("evil.exe")));
        assert!(!is_update_file(&temp.join("Clackwave-update-1.2.3.exe.txt")));
        assert!(!is_update_file(&temp.join("sub").join("Clackwave-update-1.2.3.exe")));
        assert!(!is_update_file(&temp.join("..").join("Clackwave-update-1.2.3.exe")));
        if let Some(parent) = temp.parent() {
            assert!(!is_update_file(&parent.join("Clackwave-update-1.2.3.exe")));
        }
    }

    #[test]
    fn install_needs_an_asset_and_a_valid_checksum() {
        let sha = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let asset = |sha256: Option<&str>| update::UpdateAsset {
            name: "Clackwave-1.2.1-Setup-x64.exe".into(),
            url: "https://github.com/sergio-bc/Clackwave".into(),
            sha256: sha256.map(str::to_string),
            size: None,
        };
        let mut info = UpdateInfo { version: "1.2.1".into(), ..UpdateInfo::default() };
        assert!(!install_ready(&info));
        info.windows = Some(asset(None));
        info.linux = Some(asset(None));
        assert!(!install_ready(&info));
        info.windows = Some(asset(Some("abc")));
        info.linux = Some(asset(Some("abc")));
        assert!(!install_ready(&info));
        info.windows = Some(asset(Some(sha)));
        info.linux = Some(asset(Some(sha)));
        assert!(install_ready(&info));
    }

    #[test]
    fn update_checksum_guard_matches_the_footer_rule() {
        let good = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        assert_eq!(valid_sha256(Some(good)), Some(good));
        assert!(valid_sha256(Some(&good[..63])).is_none());
        assert!(valid_sha256(Some("sha256:AA")).is_none());
        assert!(valid_sha256(None).is_none());
    }
}

