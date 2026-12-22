#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

// Cross-platform modules (pure Rust, compiled for every target and tested on every host).
mod config;
mod keys;
mod layout;
mod packs;
mod ring;
mod trace;
mod update;

// Windows (Win32 + WASAPI + GDI+) backend.
#[cfg(windows)]
mod audio;
#[cfg(windows)]
mod gfx;
#[cfg(windows)]
mod input;
#[cfg(windows)]
mod selftest;
#[cfg(windows)]
mod tray;
#[cfg(windows)]
mod ui;
#[cfg(windows)]
mod win;

// Linux (X11 + evdev + PulseAudio/ALSA via dlopen + software renderer) backend.
#[cfg(target_os = "linux")]
#[path = "linux/audio.rs"]
mod audio;
#[cfg(target_os = "linux")]
#[path = "linux/input.rs"]
mod input;
#[cfg(target_os = "linux")]
#[path = "linux/platform.rs"]
mod win;
#[cfg(target_os = "linux")]
#[path = "linux/selftest.rs"]
mod selftest;
#[cfg(target_os = "linux")]
#[path = "linux/ui.rs"]
mod ui;
// The software renderer is pure Rust; its unit tests also run on a Windows host.
#[cfg(any(target_os = "linux", test))]
#[path = "linux/render.rs"]
mod render;

use std::path::PathBuf;
#[cfg(windows)]
use std::ptr;

#[derive(Default)]
struct Cli {
    background: bool,
    data_dir: Option<PathBuf>,
    allow_injected: bool,
    trace_file: Option<PathBuf>,
    selftest: bool,
    report: Option<PathBuf>,
    shot: Option<PathBuf>,
    shot_page: Option<String>,
    elevated_relaunch: bool,
    check_update: bool,
    update_url: Option<String>,
    no_update_check: bool,
    version: bool,
    help: bool,
}

fn parse_cli() -> Result<Cli, String> {
    let mut cli = Cli::default();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--background" => cli.background = true,
            "--allow-injected" => cli.allow_injected = true,
            "--selftest" => cli.selftest = true,
            "--version" | "-V" => cli.version = true,
            "--help" | "-h" => cli.help = true,
            "--data-dir" => {
                let v = args.next().ok_or("--data-dir needs a folder path")?;
                cli.data_dir = Some(PathBuf::from(v));
            }
            "--trace-file" => {
                let v = args.next().ok_or("--trace-file needs a file path")?;
                cli.trace_file = Some(PathBuf::from(v));
            }
            "--report" => {
                let v = args.next().ok_or("--report needs a file path")?;
                cli.report = Some(PathBuf::from(v));
            }
            "--shot" => {
                let v = args.next().ok_or("--shot needs a file path")?;
                cli.shot = Some(PathBuf::from(v));
            }
            "--shot-page" => {
                let v = args.next().ok_or("--shot-page needs a page name")?;
                cli.shot_page = Some(v);
            }
            "--elevated-relaunch" => cli.elevated_relaunch = true,
            "--check-update" => cli.check_update = true,
            "--update-url" => {
                let v = args.next().ok_or("--update-url needs a URL")?;
                cli.update_url = Some(v);
            }
            "--no-update-check" => cli.no_update_check = true,
            other => return Err(format!("unknown option: {other}")),
        }
    }
    Ok(cli)
}

#[cfg(windows)]
const PLATFORM_NAME: &str = "Windows";

#[cfg(target_os = "linux")]
const PLATFORM_NAME: &str = "Linux";

fn print_help() {
    let usage = if cfg!(windows) { "Clackwave.exe [OPTIONS]" } else { "clackwave [OPTIONS]" };
    let settings = if cfg!(windows) {
        "Settings live in %APPDATA%\\Clackwave (installed) or data\\ (portable package)."
    } else {
        "Settings live in $XDG_CONFIG_HOME/Clackwave or ~/.config/Clackwave (installed) or data/ (portable package)."
    };
    // The Linux UI has no automatic update check, so say so instead of accepting a silent no-op.
    let no_update_check = if cfg!(windows) {
        "--no-update-check     Do not check for updates automatically at startup"
    } else {
        "--no-update-check     Accepted for compatibility; this build never checks for updates automatically"
    };
    println!(
        "Clackwave {} - low-latency mechanical keyboard sounds for {}\n\
         \n\
         USAGE:\n\
         \t{}\n\
         \n\
         OPTIONS:\n\
         \t--background          Start without showing the window (used by Start with Windows / autostart)\n\
         \t--data-dir <folder>   Read/write settings.ini in <folder> instead of the default location\n\
         \t--trace-file <file>   Write an opt-in diagnostic trace (timing + key/sound IDs, no typed text)\n\
         \t--selftest            Run automated audio/input checks without opening the window, then exit\n\
         \t--report <file>       With --selftest: write the JSON report to <file>\n\
         \t--shot <file>         Testing: render one frame offscreen to a PNG and exit (no window shown)\n\
         \t--shot-page <name>    With --shot: page to render (home, settings, about, credits, update)\n\
         \t--elevated-relaunch   Internal: wait for the previous instance to exit (admin restart)\n\
         \t--check-update        Check GitHub for a newer release, print the result and exit\n\
         \t                      (exit code: 0 up to date, 2 update available, 1 check failed)\n\
         \t--update-url <url>    With --check-update: read the manifest from <url> instead\n\
         \t{}\n\
         \t--allow-injected      Testing only: also listen to software-injected keystrokes\n\
         \t--version             Print the version and exit\n\
         \t--help                Print this help and exit\n\
         \n\
         {}\n\
         Sound recordings: Keyboard sounds from Mechvibes (https://mechvibes.com), CC BY 4.0.",
        win::APP_VERSION, PLATFORM_NAME, usage, no_update_check, settings
    );
}

/// Returns Ok(true) when this process is the primary instance, Ok(false) when another instance
/// was found and asked to show its window, or Err when the named mutex could not be created.
#[cfg(windows)]
fn acquire_single_instance(relaunch: bool) -> Result<bool, String> {
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS};
    use windows_sys::Win32::System::Threading::CreateMutexW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW};
    unsafe {
        let name = win::wide("Local\\Clackwave.SingleInstance");
        // On an elevation relaunch the previous instance quits as soon as the elevated
        // process exists, so wait for the mutex instead of asking it to show a window
        // (the old behavior made the elevated copy exit and the app vanished).
        let attempts = if relaunch { 200 } else { 1 };
        for attempt in 0..attempts {
            let mutex = CreateMutexW(ptr::null(), 0, name.as_ptr());
            if mutex.is_null() {
                return Err(format!("CreateMutexW failed: {}", std::io::Error::last_os_error()));
            }
            if GetLastError() != ERROR_ALREADY_EXISTS {
                return Ok(true);
            }
            CloseHandle(mutex);
            if attempt + 1 < attempts {
                std::thread::sleep(std::time::Duration::from_millis(40));
            }
        }
        // Another copy is genuinely running: ask it to show its window; retry for ~3 s
        // while a cold first instance finishes audio initialization and creates it.
        let class = win::wide(win::WINDOW_CLASS);
        let mut hwnd = ptr::null_mut();
        for _ in 0..75 {
            hwnd = FindWindowW(class.as_ptr(), ptr::null());
            if !hwnd.is_null() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(40));
        }
        if !hwnd.is_null() {
            PostMessageW(hwnd, win::show_message_id(), 0, 0);
        }
        Ok(false)
    }
}

/// Base configuration directory passed to `config::resolve_data_dir`.
#[cfg(windows)]
fn platform_config_base() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(PathBuf::from)
}

/// Base configuration directory passed to `config::resolve_data_dir`.
#[cfg(target_os = "linux")]
fn platform_config_base() -> Option<PathBuf> {
    config::xdg_config_base(
        std::env::var_os("XDG_CONFIG_HOME"),
        std::env::var_os("HOME").map(PathBuf::from),
    )
}

fn main() {
    // Mark the trace clock before any worker threads start.
    trace::mark_start();

    let cli = match parse_cli() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("Clackwave: {e}\nRun with --help for usage.");
            std::process::exit(2);
        }
    };
    if cli.version {
        println!("Clackwave {}", win::APP_VERSION);
        return;
    }
    if cli.help {
        print_help();
        return;
    }
    if cli.check_update {
        // Runs before any window/audio/X11 setup so it works headless.
        match update::check_for_update(win::APP_VERSION, cli.update_url.as_deref()) {
            Ok((info, newer)) => {
                let mut lines = vec![
                    format!("current={}", win::APP_VERSION),
                    format!("latest={}", info.version),
                    format!("update_available={}", newer as u8),
                    format!("page={}", info.page),
                ];
                if let Some(asset) = info.asset_for_platform() {
                    lines.push(format!("download={}", asset.url));
                    if let Some(sha) = &asset.sha256 {
                        lines.push(format!("sha256={sha}"));
                    }
                }
                if let Some(path) = &cli.report {
                    if let Err(e) = std::fs::write(path, lines.join("\n") + "\n") {
                        eprintln!("Clackwave: cannot write {}: {e}", path.display());
                    }
                }
                for line in &lines {
                    println!("{line}");
                }
                std::process::exit(if newer { 2 } else { 0 });
            }
            Err(e) => {
                // Keep --report useful when the check itself fails (offline, no release yet).
                if let Some(path) = &cli.report {
                    let text = format!("current={}\nerror={e}\n", win::APP_VERSION);
                    if let Err(we) = std::fs::write(path, text) {
                        eprintln!("Clackwave: cannot write {}: {we}", path.display());
                    }
                }
                eprintln!("Clackwave: update check failed: {e}");
                std::process::exit(1);
            }
        }
    }

    let tracer = match &cli.trace_file {
        Some(path) => match trace::Tracer::to_file(path) {
            Ok(t) => t,
            Err(e) => {
                eprintln!("Clackwave: {e}");
                trace::Tracer::disabled()
            }
        },
        None => trace::Tracer::disabled(),
    };

    let exe_full = std::env::current_exe().ok();
    let exe_path = exe_full
        .as_ref()
        .map(|p| p.to_string_lossy().trim_start_matches("\\\\?\\").to_string())
        .unwrap_or_else(|| {
            if cfg!(windows) { "Clackwave.exe".to_string() } else { "clackwave".to_string() }
        });
    let exe_dir = exe_full
        .as_ref()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."));
    let config_base = platform_config_base();
    let data_dir = config::resolve_data_dir(&exe_dir, cli.data_dir.as_deref(), config_base.as_deref());

    if cli.selftest {
        let code = selftest::run(selftest::SelftestOptions {
            report_path: cli.report.clone(),
            allow_injected: cli.allow_injected,
            tracer: tracer.clone(),
            data_dir: data_dir.clone(),
        });
        std::process::exit(code);
    }

    // On Linux the single-instance guard lives in the X11 UI startup (X selection ownership),
    // because it needs the X connection and the window that owns the selection.
    // Headless renders (--shot) never show a window, so they bypass the guard on purpose.
    #[cfg(windows)]
    if cli.shot.is_none() {
        match acquire_single_instance(cli.elevated_relaunch) {
            Ok(true) => {}
            Ok(false) => return,
            Err(e) => eprintln!("Clackwave: single-instance guard unavailable ({e}); continuing."),
        }
    }

    let settings = config::load_settings(&data_dir);
    tracer.line(&format!(
        "app: start version={} data_dir={} background={} pack={} volume={} muted={} no_update_check={}",
        win::APP_VERSION,
        data_dir.display(),
        cli.background as u8,
        settings.pack_id,
        settings.volume,
        settings.muted as u8,
        cli.no_update_check as u8
    ));

    let opts = ui::UiOptions {
        data_dir,
        settings,
        background: cli.background,
        allow_injected: cli.allow_injected,
        tracer: tracer.clone(),
        exe_path,
        shot: cli.shot.clone(),
        shot_page: cli.shot_page.clone(),
        // The in-app updater is Windows-only; the Linux UI has no such option.
        #[cfg(windows)]
        no_update_check: cli.no_update_check,
    };
    let code = ui::run(opts);
    tracer.line(&format!("app: exit code={code}"));
    if code != 0 {
        std::process::exit(code);
    }
}
