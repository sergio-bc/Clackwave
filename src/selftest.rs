//! Automated engine self-test (`Clackwave.exe --selftest --report <file>`).
//!
//! Runs the real audio engine and Raw Input listener without opening the UI. With
//! `--allow-injected` it also injects a few harmless keystrokes with `SendInput` and verifies
//! that they arrive through Raw Input and reach the audio ring (this can type those keys into
//! whatever window has focus, so it is intended for automated QA only).

use std::fs;
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP,
    KEYEVENTF_SCANCODE,
};

use crate::audio::{AudioCmd, AudioEngine, KeyEvent};
use crate::input::InputHandle;
use crate::keys;
use crate::packs;
use crate::trace::Tracer;

pub struct SelftestOptions {
    pub report_path: Option<PathBuf>,
    pub allow_injected: bool,
    pub tracer: Tracer,
    pub data_dir: PathBuf,
}

fn send_key(scan: u16, extended: bool, key_up: bool) -> bool {
    unsafe {
        let mut flags: u32 = KEYEVENTF_SCANCODE;
        if extended {
            flags |= KEYEVENTF_EXTENDEDKEY;
        }
        if key_up {
            flags |= KEYEVENTF_KEYUP;
        }
        let mut input: INPUT = std::mem::zeroed();
        input.r#type = INPUT_KEYBOARD;
        input.Anonymous.ki = KEYBDINPUT { wVk: 0, wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: 0 };
        SendInput(1, &input, std::mem::size_of::<INPUT>() as i32) == 1
    }
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

fn write_report(path: Option<&Path>, body: &str) {
    if let Some(p) = path {
        if let Some(parent) = p.parent() {
            let _ = fs::create_dir_all(parent);
        }
        match fs::write(p, body) {
            Ok(()) => println!("selftest: report written to {}", p.display()),
            Err(e) => println!("selftest: could not write report {}: {e}", p.display()),
        }
    }
}

fn bool_str(b: bool) -> &'static str {
    if b { "true" } else { "false" }
}

pub fn run(opts: SelftestOptions) -> i32 {
    let _ = &opts.data_dir;
    let started = Instant::now();
    let mut failures: Vec<String> = Vec::new();
    let mut notes: Vec<String> = Vec::new();

    // ---- Audio device and initial pack ---------------------------------------------------
    let mut audio = AudioEngine::spawn(100, false, opts.tracer.clone());
    audio.wait_init(Duration::from_millis(2500));
    let shared = audio.shared.clone();
    let init_done = shared.init_done.load(Ordering::Acquire);
    let device_ok = shared.device_ok.load(Ordering::Acquire);
    if !init_done || !device_ok {
        failures.push("No usable WASAPI output device is available (the engine will keep retrying in normal mode).".into());
        let report = format!(
            "{{\n  \"test\": \"clackwave-selftest\",\n  \"version\": \"{}\",\n  \"overall_pass\": false,\n  \"error\": \"audio_device_unavailable\",\n  \"failures\": [{}],\n  \"notes\": []\n}}\n",
            crate::win::APP_VERSION,
            failures.iter().map(|f| format!("\"{}\"", json_escape(f))).collect::<Vec<_>>().join(", ")
        );
        write_report(opts.report_path.as_deref(), &report);
        println!("selftest: FAIL - no audio output device");
        audio.shutdown();
        return 2;
    }
    let rate = shared.sample_rate.load(Ordering::Relaxed);
    let red_idx = packs::default_pack_index();
    match packs::load_pack(red_idx, rate) {
        Ok(pack) => audio.send(AudioCmd::SetPack { pack: Arc::new(pack), index: red_idx }),
        Err(e) => failures.push(format!("Could not load the Red pack at {rate} Hz: {e}")),
    }
    thread::sleep(Duration::from_millis(100));

    // ---- Raw Input listener --------------------------------------------------------------
    let mut input = match InputHandle::spawn(ptr::null_mut(), &audio, opts.allow_injected, opts.tracer.clone()) {
        Ok(handle) => Some(handle),
        Err(e) => {
            failures.push(format!("Raw Input listener failed to start: {e}"));
            None
        }
    };
    thread::sleep(Duration::from_millis(80));

    // Reset counters now that the initial pack switch has settled.
    shared.reset_stats();
    thread::sleep(Duration::from_millis(80));

    // ---- Phase 1: direct ring events -----------------------------------------------------
    let phase_keys = [
        "KeyA", "KeyB", "KeyC", "Space", "Enter", "ArrowLeft", "ArrowUp", "Numpad8", "ShiftRight",
        "PrintScreen", "Tab", "Backspace",
    ];
    for code in phase_keys {
        let id = keys::key_id(code).unwrap_or(0);
        let _ = audio.ring.push(KeyEvent { key_id: id, down: true, at: Instant::now() });
        thread::sleep(Duration::from_millis(8));
    }
    thread::sleep(Duration::from_millis(14));
    for code in phase_keys {
        let id = keys::key_id(code).unwrap_or(0);
        let _ = audio.ring.push(KeyEvent { key_id: id, down: false, at: Instant::now() });
        thread::sleep(Duration::from_millis(6));
    }
    thread::sleep(Duration::from_millis(280));

    let direct_down = shared.phy_down.load(Ordering::Relaxed);
    let direct_up = shared.phy_up.load(Ordering::Relaxed);
    let direct_triggers = shared.trigger_count.load(Ordering::Relaxed);
    let nonzero_before = shared.nonzero_buffers.load(Ordering::Relaxed);
    let voices_peak = shared.voices_peak.load(Ordering::Relaxed);
    let direct_ok = direct_down == 12 && direct_up == 12 && direct_triggers == 24 && nonzero_before > 0 && voices_peak >= 2;
    if !direct_ok {
        failures.push(format!(
            "Direct ring test: expected 12 down / 12 up / 24 timed triggers with audible output and overlap; got down={direct_down} up={direct_up} triggers={direct_triggers} nonzero_buffers={nonzero_before} voices_peak={voices_peak}"
        ));
    }

    // Preview tap: one down now + one scheduled release ~45 ms later = 2 voices.
    let prev0 = shared.previews.load(Ordering::Relaxed);
    audio.send(AudioCmd::PreviewTap { key_id: keys::key_id("Space").unwrap_or(0) });
    thread::sleep(Duration::from_millis(190));
    let prev1 = shared.previews.load(Ordering::Relaxed);
    let preview_ok = prev1.saturating_sub(prev0) == 2;
    if !preview_ok {
        failures.push(format!("Preview tap test: expected 2 preview voices, counted {}", prev1.saturating_sub(prev0)));
    }

    // Pack switch: Blue pack should load at the device rate, register, and preview correctly.
    let blue_idx = packs::pack_index_by_id("blue");
    let mut pack_switch_ok = false;
    if let Some(blue) = blue_idx {
        match packs::load_pack(blue, rate) {
            Ok(loaded) => {
                audio.send(AudioCmd::SetPack { pack: Arc::new(loaded), index: blue });
                thread::sleep(Duration::from_millis(70));
                let pv0 = shared.previews.load(Ordering::Relaxed);
                audio.send(AudioCmd::PreviewTap { key_id: keys::key_id("Space").unwrap_or(0) });
                thread::sleep(Duration::from_millis(190));
                let pv1 = shared.previews.load(Ordering::Relaxed);
                let switches = shared.pack_switches.load(Ordering::Relaxed);
                pack_switch_ok = switches == 1 && pv1.saturating_sub(pv0) == 2;
                if !pack_switch_ok {
                    failures.push(format!(
                        "Pack switch test: expected 1 switch and 2 preview voices after switching; got switches={switches} preview_delta={}",
                        pv1.saturating_sub(pv0)
                    ));
                }
            }
            Err(e) => failures.push(format!("Could not load the Blue pack at {rate} Hz: {e}")),
        }
    } else {
        failures.push("Blue pack is missing from the embedded pack list".into());
    }

    // Mute: events reaching the engine while muted must not produce voices.
    shared.set_muted(true);
    thread::sleep(Duration::from_millis(50));
    let mute_d0 = shared.phy_down.load(Ordering::Relaxed);
    let mute_u0 = shared.phy_up.load(Ordering::Relaxed);
    let key_a = keys::key_id("KeyA").unwrap_or(0);
    let _ = audio.ring.push(KeyEvent { key_id: key_a, down: true, at: Instant::now() });
    let _ = audio.ring.push(KeyEvent { key_id: key_a, down: false, at: Instant::now() });
    thread::sleep(Duration::from_millis(90));
    let mute_ok = shared.phy_down.load(Ordering::Relaxed) == mute_d0 && shared.phy_up.load(Ordering::Relaxed) == mute_u0;
    shared.set_muted(false);
    thread::sleep(Duration::from_millis(50));
    if !mute_ok {
        failures.push("Mute test: keystrokes produced voices while muted".into());
    }

    // ---- Phase 2: optional OS-level SendInput -> Raw Input test --------------------------
    let mut injection_status = "skipped";
    let mut injection_down = 0u64;
    let mut injection_up = 0u64;
    let mut injection_triggers = 0u64;
    if opts.allow_injected {
        if input.is_none() {
            failures.push("OS input injection test requested but the Raw Input listener is not running".into());
            injection_status = "fail";
        } else {
            let i_d0 = shared.phy_down.load(Ordering::Relaxed);
            let i_u0 = shared.phy_up.load(Ordering::Relaxed);
            let i_t0 = shared.trigger_count.load(Ordering::Relaxed);
            thread::sleep(Duration::from_millis(60));
            let injected: [(u16, bool); 4] = [
                (0x1E, false), // A
                (0x39, false), // Space
                (0x4B, true),  // ArrowLeft (E0)
                (0x36, false), // Right Shift
            ];
            let mut all_sent = true;
            for (scan, extended) in injected {
                all_sent &= send_key(scan, extended, false);
                thread::sleep(Duration::from_millis(22));
                all_sent &= send_key(scan, extended, true);
                thread::sleep(Duration::from_millis(28));
            }
            thread::sleep(Duration::from_millis(320));
            let i_d1 = shared.phy_down.load(Ordering::Relaxed);
            let i_u1 = shared.phy_up.load(Ordering::Relaxed);
            let i_t1 = shared.trigger_count.load(Ordering::Relaxed);
            injection_down = i_d1.saturating_sub(i_d0);
            injection_up = i_u1.saturating_sub(i_u0);
            injection_triggers = i_t1.saturating_sub(i_t0);
            let ok = all_sent && injection_down == 4 && injection_up == 4 && injection_triggers == 8;
            injection_status = if ok { "pass" } else { "fail" };
            if !ok {
                failures.push(format!(
                    "OS input test (SendInput -> Raw Input): send_ok={all_sent}, received_down={injection_down}, received_up={injection_up}, timed_triggers={injection_triggers} (expected 4/4/8)"
                ));
            }
        }
    } else {
        notes.push("OS-level SendInput test skipped (run with --allow-injected to include it).".into());
    }

    let dropped = input.as_ref().map(|h| h.dropped.load(Ordering::Relaxed)).unwrap_or(0);
    if dropped > 0 {
        failures.push(format!("Input ring reported {dropped} dropped events"));
    }

    // ---- Metrics and report --------------------------------------------------------------
    let t_count = shared.trigger_count.load(Ordering::Relaxed).max(1);
    let avg_us = shared.trigger_sum_us.load(Ordering::Relaxed) / t_count;
    let max_us = shared.max_trigger_us.load(Ordering::Relaxed);
    let max_mix = shared.max_mix_us.load(Ordering::Relaxed);
    let buffers = shared.buffer_frames.load(Ordering::Relaxed);
    let period = shared.period_frames.load(Ordering::Relaxed);
    let channels = shared.channels.load(Ordering::Relaxed);
    let low_latency = shared.low_latency.load(Ordering::Relaxed);
    let buffer_ms = shared.latency_ms();
    let period_ms = shared.period_ms();
    let nonzero = shared.nonzero_buffers.load(Ordering::Relaxed);
    let restarts = shared.restarts.load(Ordering::Relaxed);
    let overall = failures.is_empty();

    let failures_json = failures.iter().map(|f| format!("\"{}\"", json_escape(f))).collect::<Vec<_>>().join(", ");
    let notes_json = notes.iter().map(|n| format!("\"{}\"", json_escape(n))).collect::<Vec<_>>().join(", ");
    let report = format!(
        concat!(
            "{{\n",
            "  \"test\": \"clackwave-selftest\",\n",
            "  \"version\": \"{}\",\n",
            "  \"overall_pass\": {},\n",
            "  \"elapsed_ms\": {},\n",
            "  \"audio\": {{\n",
            "    \"wasapi_shared_low_latency\": {},\n",
            "    \"sample_rate_hz\": {},\n",
            "    \"channels\": {},\n",
            "    \"format_tag\": {},\n",
            "    \"bits_per_sample\": {},\n",
            "    \"period_frames\": {},\n",
            "    \"buffer_frames\": {},\n",
            "    \"buffer_latency_ms\": {:.3},\n",
            "    \"period_ms\": {:.3},\n",
            "    \"nonzero_buffers\": {},\n",
            "    \"voices_peak\": {},\n",
            "    \"max_mix_us\": {},\n",
            "    \"device_restarts\": {}\n",
            "  }},\n",
            "  \"timing\": {{\n",
            "    \"note\": \"trigger_to_mix is measured from the event timestamp to the audio callback that adds its voice; add ~one buffer queue (buffer_latency_ms) for output start. The OS keyboard/user-action path is not included.\",\n",
            "    \"trigger_to_mix_avg_us\": {},\n",
            "    \"trigger_to_mix_max_us\": {},\n",
            "    \"buffer_latency_ms\": {:.3}",
            "  }},\n",
            "  \"checks\": {{\n",
            "    \"direct_ring_12_keys\": {},\n",
            "    \"preview_tap\": {},\n",
            "    \"pack_switch_blue\": {},\n",
            "    \"mute_ignores_keys\": {},\n",
            "    \"raw_input_listener_started\": {},\n",
            "    \"input_ring_dropped\": {}\n",
            "  }},\n",
            "  \"input\": {{\n",
            "    \"allow_injected\": {},\n",
            "    \"os_injection_status\": \"{}\",\n",
            "    \"injected_keys\": 4,\n",
            "    \"received_down\": {},\n",
            "    \"received_up\": {},\n",
            "    \"timed_triggers\": {}\n",
            "  }},\n",
            "  \"failures\": [{}],\n",
            "  \"notes\": [{}]\n",
            "}}\n"
        ),
        crate::win::APP_VERSION,
        bool_str(overall),
        started.elapsed().as_millis(),
        bool_str(low_latency),
        rate,
        channels,
        shared.format_tag.load(Ordering::Relaxed),
        shared.bits_per_sample.load(Ordering::Relaxed),
        period,
        buffers,
        buffer_ms,
        period_ms,
        nonzero,
        voices_peak,
        max_mix,
        restarts,
        avg_us,
        max_us,
        buffer_ms,
        bool_str(direct_ok),
        bool_str(preview_ok),
        bool_str(pack_switch_ok),
        bool_str(mute_ok),
        bool_str(input.is_some()),
        dropped,
        bool_str(opts.allow_injected),
        injection_status,
        injection_down,
        injection_up,
        injection_triggers,
        failures_json,
        notes_json
    );
    write_report(opts.report_path.as_deref(), &report);

    println!("Clackwave selftest: {}", if overall { "PASS" } else { "FAIL" });
    println!(
        "  audio: {} Hz, {} ch, {} frames/period, {} frames/buffer, buffer {:.2} ms, low_latency={}, restarts={}",
        rate, channels, period, buffers, buffer_ms, low_latency, restarts
    );
    println!(
        "  checks: direct_ring={} preview={} pack_switch={} mute={} input_listener={} dropped={}",
        direct_ok, preview_ok, pack_switch_ok, mute_ok, input.is_some(), dropped
    );
    println!("  OS injection: {} ({} down / {} up / {} timed triggers)", injection_status, injection_down, injection_up, injection_triggers);
    println!("  trigger_to_mix: avg {} us, max {} us; max mix {} us; peak voices {}; elapsed {} ms", avg_us, max_us, max_mix, voices_peak, started.elapsed().as_millis());
    for n in &notes {
        println!("  note: {n}");
    }
    for f in &failures {
        println!("  FAILURE: {f}");
    }

    // Cleanup.
    if let Some(h) = input.as_mut() {
        h.shutdown();
    }
    audio.shutdown();
    if overall { 0 } else { 1 }
}
