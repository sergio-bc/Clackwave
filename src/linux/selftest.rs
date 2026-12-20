//! Linux self-test: automated audio/mixer/input checks without opening the window.
//!
//! Mirrors the Windows self-test (`src/selftest.rs`): spawns the audio engine, waits for the
//! output device, feeds synthetic key events straight into the engine ring, exercises previews,
//! a pack switch and mute, then writes a JSON report. Exit codes: 0 pass, 1 failure, 2 no audio
//! device. Software-injection testing is Windows-only (SendInput), so `--allow-injected` is
//! ignored on Linux and the report notes it.

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use crate::audio::{AudioCmd, AudioEngine, KeyEvent};
use crate::input::InputHandle;
use crate::keys;
use crate::packs;
use crate::trace::Tracer;
use crate::win;

pub struct SelftestOptions {
    pub report_path: Option<PathBuf>,
    pub allow_injected: bool,
    pub tracer: Tracer,
    pub data_dir: PathBuf,
}

fn json_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn json_list(items: &[String]) -> String {
    let body: Vec<String> = items.iter().map(|s| json_str(s)).collect();
    format!("[{}]", body.join(", "))
}

struct ReportInput {
    listener_started: bool,
    devices: usize,
    dropped: u64,
}

pub fn run(opts: SelftestOptions) -> i32 {
    let _ = opts.allow_injected;
    let start = Instant::now();
    let mut failures: Vec<String> = Vec::new();
    let mut notes: Vec<String> = Vec::new();
    let tracer = opts.tracer.clone();

    let mut audio = AudioEngine::spawn(100, false, tracer.clone());
    let init_ok = audio.wait_init(Duration::from_millis(2500));
    let device_ok = audio.shared.device_ok.load(Ordering::Acquire);
    if !init_ok {
        failures.push("audio engine did not finish initialization within 2500 ms".to_string());
    }
    if !device_ok {
        failures.push("audio_device_unavailable: no PulseAudio/PipeWire or ALSA output could be opened".to_string());
        notes.push(
            "Install libpulse-simple.so.0 (PulseAudio or pipewire-pulse) or libasound.so.2 and make sure a default output device exists."
                .to_string(),
        );
        let report = build_report(start.elapsed().as_millis(), &audio, None, &failures, &notes);
        finish_report(&opts, &report, false);
        audio.shutdown();
        return 2;
    }

    // Settings in `opts.data_dir` are neither read nor written by the self-test.

    // Input listener (optional on Linux: evdev permissions may be absent in headless environments).
    let mut input_handle: Option<InputHandle> = None;
    let input_info = match InputHandle::spawn(&audio, None, tracer.clone()) {
        Ok(h) => {
            let info = ReportInput {
                listener_started: true,
                devices: h.devices,
                dropped: h.dropped.load(Ordering::Relaxed),
            };
            input_handle = Some(h);
            info
        }
        Err(e) => {
            notes.push(format!("evdev input unavailable: {e}"));
            notes.push(
                "In the interactive app the X11 UI falls back to XInput2 raw key events when evdev cannot be opened."
                    .to_string(),
            );
            ReportInput { listener_started: false, devices: 0, dropped: 0 }
        }
    };

    let mut checks_fail: Vec<String> = Vec::new();

    // Load the default (Red) pack and switch the engine to it.
    match packs::load_pack(packs::default_pack_index(), 48000) {
        Ok(pack) => audio.send(AudioCmd::SetPack { pack: Arc::new(pack), index: packs::default_pack_index() }),
        Err(e) => checks_fail.push(format!("load red pack: {e}")),
    }
    thread::sleep(Duration::from_millis(200));

    // Direct ring events: 12 key presses and releases -> 12 down + 12 up triggers.
    audio.shared.reset_stats();
    for i in 0..12u16 {
        let _ = audio.ring.push(KeyEvent { key_id: i, down: true, at: Instant::now() });
    }
    for i in 0..12u16 {
        let _ = audio.ring.push(KeyEvent { key_id: i, down: false, at: Instant::now() });
    }
    thread::sleep(Duration::from_millis(350));
    let phy_down = audio.shared.phy_down.load(Ordering::Relaxed);
    let phy_up = audio.shared.phy_up.load(Ordering::Relaxed);
    let nonzero = audio.shared.nonzero_buffers.load(Ordering::Relaxed);
    let voices_peak = audio.shared.voices_peak.load(Ordering::Relaxed);
    if !(phy_down == 12 && phy_up == 12 && nonzero > 0 && voices_peak >= 2) {
        checks_fail.push(format!(
            "direct keys expected 12 down / 12 up / nonzero buffers / peak voices >= 2, got down={phy_down} up={phy_up} nonzero={nonzero} peak={voices_peak}"
        ));
    }

    // Preview taps (each tap = press now + release after ~45 ms -> 2 preview voices).
    let space = keys::key_id("Space").unwrap_or(0);
    audio.shared.reset_stats();
    audio.send(AudioCmd::PreviewTap { key_id: space });
    audio.send(AudioCmd::PreviewTap { key_id: space });
    thread::sleep(Duration::from_millis(300));
    let previews_tap = audio.shared.previews.load(Ordering::Relaxed);
    if previews_tap < 2 {
        checks_fail.push(format!("preview tap expected >= 2 preview voices, got {previews_tap}"));
    }

    // Pack switch to Blue + two preview taps.
    match packs::load_pack(1, 48000) {
        Ok(blue) => {
            audio.shared.reset_stats();
            audio.send(AudioCmd::SetPack { pack: Arc::new(blue), index: 1 });
            audio.send(AudioCmd::PreviewTap { key_id: space });
            audio.send(AudioCmd::PreviewTap { key_id: space });
            thread::sleep(Duration::from_millis(300));
            let sw = audio.shared.pack_switches.load(Ordering::Relaxed);
            let pv = audio.shared.previews.load(Ordering::Relaxed);
            if !(sw == 1 && pv >= 2) {
                checks_fail.push(format!(
                    "pack switch expected 1 switch and >= 2 previews, got switches={sw} previews={pv}"
                ));
            }
        }
        Err(e) => checks_fail.push(format!("load blue pack: {e}")),
    }

    // Mute control: muted previews must not trigger.
    audio.shared.reset_stats();
    audio.shared.set_muted(true);
    audio.send(AudioCmd::PreviewTap { key_id: space });
    audio.send(AudioCmd::PreviewDown { key_id: space });
    thread::sleep(Duration::from_millis(180));
    let muted_previews = audio.shared.previews.load(Ordering::Relaxed);
    audio.shared.set_muted(false);
    if muted_previews != 0 {
        checks_fail.push(format!("mute control expected 0 previews while muted, got {muted_previews}"));
    }

    notes.push("injection: software-injected key test is Windows-only (SendInput); skipped on Linux".to_string());

    failures.extend(checks_fail);
    let pass = failures.is_empty();
    let report = build_report(start.elapsed().as_millis(), &audio, Some(input_info), &failures, &notes);
    if let Some(mut h) = input_handle.take() {
        h.shutdown();
    }
    audio.shutdown();
    finish_report(&opts, &report, pass);
    tracer.line(&format!("selftest: pass={pass} failures={}", failures.len()));
    if pass { 0 } else { 1 }
}

fn build_report(
    elapsed_ms: u128,
    audio: &AudioEngine,
    input: Option<ReportInput>,
    failures: &[String],
    notes: &[String],
) -> String {
    let s = &audio.shared;
    let rate = s.sample_rate.load(Ordering::Relaxed);
    let count = s.trigger_count.load(Ordering::Relaxed);
    let sum = s.trigger_sum_us.load(Ordering::Relaxed);
    let avg = if count > 0 { sum / count } else { 0 };
    let max = s.max_trigger_us.load(Ordering::Relaxed);
    let max_mix = s.max_mix_us.load(Ordering::Relaxed);
    let pass = failures.is_empty();
    let (listener_started, devices, dropped) = match input {
        Some(i) => (i.listener_started, i.devices, i.dropped),
        None => (false, 0, 0),
    };
    format!(
        "{{\n  \"test\": \"selftest\",\n  \"platform\": \"linux\",\n  \"version\": {ver},\n  \"overall_pass\": {pass},\n  \"elapsed_ms\": {elapsed},\n  \"audio\": {{\n    \"backend\": \"pulse-simple/alsa via dlopen\",\n    \"low_latency\": {low},\n    \"sample_rate_hz\": {rate},\n    \"channels\": {ch},\n    \"format_tag\": {tag},\n    \"bits_per_sample\": {bits},\n    \"period_frames\": {period_frames},\n    \"buffer_frames\": {buffer_frames},\n    \"period_ms\": {period_ms:.2},\n    \"buffer_latency_ms\": {buffer_ms:.2},\n    \"nonzero_buffers\": {nonzero},\n    \"voices_peak\": {peak},\n    \"max_mix_us\": {max_mix},\n    \"device_restarts\": {restarts}\n  }},\n  \"timing\": {{\n    \"trigger_to_mix_avg_us\": {avg},\n    \"trigger_to_mix_max_us\": {max},\n    \"mix_callback_max_us\": {max_mix}\n  }},\n  \"input\": {{\n    \"backend\": \"evdev\",\n    \"listener_started\": {listener},\n    \"devices\": {devices},\n    \"dropped\": {dropped},\n    \"software_injection\": \"skipped_on_linux\"\n  }},\n  \"failures\": {failures},\n  \"notes\": {notes}\n}}\n",
        ver = json_str(win::APP_VERSION),
        pass = pass,
        elapsed = elapsed_ms,
        low = s.low_latency.load(Ordering::Relaxed),
        rate = rate,
        ch = s.channels.load(Ordering::Relaxed),
        tag = s.format_tag.load(Ordering::Relaxed),
        bits = s.bits_per_sample.load(Ordering::Relaxed),
        period_frames = s.period_frames.load(Ordering::Relaxed),
        buffer_frames = s.buffer_frames.load(Ordering::Relaxed),
        period_ms = s.period_ms() as f64,
        buffer_ms = s.latency_ms() as f64,
        nonzero = s.nonzero_buffers.load(Ordering::Relaxed),
        peak = s.voices_peak.load(Ordering::Relaxed),
        max_mix = max_mix,
        restarts = s.restarts.load(Ordering::Relaxed),
        avg = avg,
        max = max,
        listener = listener_started,
        devices = devices,
        dropped = dropped,
        failures = json_list(failures),
        notes = json_list(notes),
    )
}

fn finish_report(opts: &SelftestOptions, report: &str, pass: bool) {
    if let Some(path) = &opts.report_path {
        if let Some(dir) = path.parent() {
            if !dir.as_os_str().is_empty() {
                let _ = fs::create_dir_all(dir);
            }
        }
        if let Err(e) = fs::write(path, report) {
            eprintln!("Clackwave selftest: could not write report {}: {e}", path.display());
        }
    }
    println!("Clackwave {} Linux self-test: {}", win::APP_VERSION, if pass { "PASS" } else { "FAIL" });
    println!("{report}");
}
