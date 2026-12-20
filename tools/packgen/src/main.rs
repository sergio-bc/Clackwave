//! Clackwave pack generator (build-time only, not part of the app binary).
//!
//! Inputs (relative to the project root, which must be the working directory):
//!   config/keys.txt              ordered list of the 127 registry key codes
//!   config/packs.json            pack metadata + upstream pack folder names
//!   temp/upstream/<dir>/         pinned upstream config.json + Ogg Vorbis recording
//!
//! Outputs:
//!   assets/packs/<id>.clackpack  binary pack: header + directory + i16 LE mono PCM @ 44.1 kHz
//!   src/generated_packs.rs       generated Rust metadata (include_bytes! + PackInfo)
//!   logs/pack-build-report.json  provenance, uniqueness checks, loudness stats
//!
//! Per-key sound policy (see research/02-sound-packs-and-per-key-design.md):
//!   * Every one of the 127 registry keys gets a distinct down waveform and a distinct up waveform.
//!   * If upstream defines a key with a usable, exclusive timing slice, that slice is used untouched.
//!   * Keys sharing an upstream timing slice with a more primary key (normally Numpad twins) and
//!     keys upstream does not define (F13-F24, ISO/JIS, media, NumpadEqual) get a family source
//!     slice with a unique small varispeed factor (pitch + duration together, within ~2.9%).
//!   * An upstream slice that is effectively silent (e.g. Topre F8) is never shipped as-is:
//!     the key falls back to a healthy neighbour slice, reported as a silent-source fallback.
//!   * An effectively silent release slice is replaced with the healthy release of a neighbour.
//!   * Each key is loudness-leveled using its press slice: press RMS -> 0.055 (gain clamped and
//!     peak-capped at 0.85). The release slice uses the same gain, so the natural release/press
//!     ratio of the recording is kept, and only its own peak is capped. Fades: 1 ms in, 4 ms out.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File};
use std::io::{BufReader, Write};
use std::path::Path;

const TARGET_RATE: u32 = 44_100;
const KEY_COUNT: usize = 127;
const MAGIC: &[u8; 8] = b"CLKPK01\0";
const FORMAT_VERSION: u32 = 1;
const HEADER_LEN: usize = 24;
const DIR_ENTRY_LEN: usize = 24;

const TAPS_PER_SIDE: usize = 8;
const PHASES: usize = 256;
const VARIANT_STEP: f64 = 0.0006;

const RMS_DOWN_TARGET: f32 = 0.055;
// Headroom: 44.1 kHz assets are sinc-resampled to 48 kHz at load time, which can overshoot
// on sharp transients; 0.85 leaves enough margin that resampled peaks stay below full scale.
const PEAK_CAP: f32 = 0.85;
const GAIN_MIN: f32 = 0.35;
const GAIN_MAX: f32 = 24.0;
const MIN_DOWN_RMS: f32 = 0.0008;
const MIN_DOWN_PEAK: f32 = 0.004;
const MIN_UP_RMS: f32 = 0.0009;
const MIN_UP_PEAK: f32 = 0.006;
const MIN_ACCEPT_DOWN_RMS: f32 = 0.010;
const MIN_ACCEPT_DOWN_PEAK: f32 = 0.050;

// ---------------------------------------------------------------------------
// Windowed-sinc resampler (16 taps, Hann window, 256 quantized phases)
// ---------------------------------------------------------------------------

fn build_kernel_table(step: f64) -> Vec<f32> {
    let k = TAPS_PER_SIDE as f64;
    let cutoff = if step > 1.0 { 1.0 / step } else { 1.0 };
    let taps = 2 * TAPS_PER_SIDE;
    let mut table = vec![0.0f32; PHASES * taps];
    for p in 0..PHASES {
        let frac = p as f64 / PHASES as f64;
        let mut sum = 0.0f64;
        for t in 0..taps {
            let kk = t as f64 - (TAPS_PER_SIDE as f64 - 1.0);
            let x = frac - kk;
            let w = if x.abs() < k { 0.5 + 0.5 * (std::f64::consts::PI * x / k).cos() } else { 0.0 };
            let h = if x.abs() < 1e-10 {
                cutoff
            } else {
                (std::f64::consts::PI * cutoff * x).sin() / (std::f64::consts::PI * x)
            };
            let v = h * w;
            table[p * taps + t] = v as f32;
            sum += v;
        }
        if sum.abs() > 1e-12 {
            for t in 0..taps {
                table[p * taps + t] = (table[p * taps + t] as f64 / sum) as f32;
            }
        }
    }
    table
}

/// Resample `input` so that output sample `n` reads source position `n * step`.
/// `step > 1` shortens the clip and raises pitch; `step < 1` lengthens and lowers.
fn resample_step(input: &[f32], step: f64) -> Vec<f32> {
    if (step - 1.0).abs() < 1e-9 || input.is_empty() {
        return input.to_vec();
    }
    let out_len = ((input.len() as f64 / step).round() as usize).max(1);
    let table = build_kernel_table(step);
    let taps = 2 * TAPS_PER_SIDE;
    let step_q = (step * 4_294_967_296.0).round() as u64;
    let mut out = Vec::with_capacity(out_len);
    let in_len = input.len() as i64;
    for n in 0..out_len {
        let pos_q = (n as u64).wrapping_mul(step_q);
        let mut i = (pos_q >> 32) as i64;
        let frac_q = pos_q & 0xFFFF_FFFF;
        let mut phase = ((frac_q as u128 * PHASES as u128 + (1u128 << 31)) >> 32) as usize;
        if phase >= PHASES {
            phase -= PHASES;
            i += 1;
        }
        let row = &table[phase * taps..phase * taps + taps];
        let mut acc = 0.0f32;
        for (t, &w) in row.iter().enumerate() {
            let idx = i + t as i64 - (TAPS_PER_SIDE as i64 - 1);
            if idx >= 0 && idx < in_len {
                acc += input[idx as usize] * w;
            }
        }
        out.push(acc);
    }
    out
}

// ---------------------------------------------------------------------------
// Small helpers
// ---------------------------------------------------------------------------

fn fade_edges(buf: &mut [f32], rate: u32) {
    if buf.is_empty() {
        return;
    }
    let half = buf.len() / 2;
    let fade_in = ((rate as f32 * 0.001).round() as usize).max(1).min(half.max(1));
    let fade_out = ((rate as f32 * 0.004).round() as usize).max(1).min(half.max(1));
    if buf.len() > 1 {
        for i in 0..fade_in.min(buf.len()) {
            buf[i] *= i as f32 / fade_in as f32;
        }
        for i in 0..fade_out.min(buf.len()) {
            let idx = buf.len() - 1 - i;
            buf[idx] *= i as f32 / fade_out as f32;
        }
    }
}

fn rms(buf: &[f32]) -> f32 {
    if buf.is_empty() {
        return 0.0;
    }
    let sum: f64 = buf.iter().map(|&x| (x as f64) * (x as f64)).sum();
    (sum / buf.len() as f64).sqrt() as f32
}

fn peak(buf: &[f32]) -> f32 {
    buf.iter().fold(0.0f32, |a, &x| a.max(x.abs()))
}

/// Scale by `gain`, cap to [-1, 1], quantize to i16, and return measured RMS/peak.
fn quantize_with_gain(buf: &[f32], gain: f32) -> (Vec<i16>, f32, f32) {
    let mut out = Vec::with_capacity(buf.len());
    let mut sum_sq = 0.0f64;
    let mut out_peak = 0.0f32;
    for &x in buf {
        let v = (x * gain).clamp(-1.0, 1.0);
        let q = (v * 32767.0).round().clamp(-32768.0, 32767.0) as i16;
        let qf = q as f32 / 32767.0;
        sum_sq += (qf as f64) * (qf as f64);
        out_peak = out_peak.max(qf.abs());
        out.push(q);
    }
    let out_rms = if out.is_empty() { 0.0 } else { (sum_sq / out.len() as f64).sqrt() as f32 };
    (out, out_rms, out_peak)
}

/// FNV-1a fingerprint of an f32 slice (used to group identical source slices across keys/files).
fn slice_fingerprint(data: &[f32]) -> u64 {
    let mut h = 0xcbf29ce484222325u64;
    for &s in data {
        for b in s.to_bits().to_le_bytes() {
            h ^= b as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
    }
    h = h.wrapping_mul(0x100000001b3);
    h
}

fn unique_hash(samples: &[i16], seed: u64) -> u64 {
    let mut h = 0xcbf29ce484222325u64 ^ seed;
    for &s in samples {
        for b in s.to_le_bytes() {
            h ^= b as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
    }
    h ^= samples.len() as u64;
    h = h.wrapping_mul(0x100000001b3);
    h
}

fn parse_hex_color(s: &str) -> u32 {
    let t = s.trim().trim_start_matches('#');
    u32::from_str_radix(t, 16).expect("accent color must be RRGGBB")
}

// ---------------------------------------------------------------------------
// Ogg Vorbis decode (mono f32 @ source rate, approximately -1..1 full scale)
// ---------------------------------------------------------------------------

struct DecodedAudio {
    rate: u32,
    mono: Vec<f32>,
}

fn decode_ogg(path: &Path) -> Result<DecodedAudio, String> {
    let file = File::open(path).map_err(|e| format!("open {}: {e}", path.display()))?;
    let mut reader = lewton::inside_ogg::OggStreamReader::new(BufReader::new(file))
        .map_err(|e| format!("ogg open {}: {e}", path.display()))?;
    let rate = reader.ident_hdr.audio_sample_rate;
    let channels = reader.ident_hdr.audio_channels as usize;
    if channels == 0 {
        return Err(format!("{}: zero audio channels", path.display()));
    }
    let mut mono = Vec::new();
    while let Some(packet) = reader
        .read_dec_packet_itl()
        .map_err(|e| format!("decode {}: {e}", path.display()))?
    {
        for frame in packet.chunks_exact(channels) {
            let mut acc = 0i32;
            for &s in frame {
                acc += s as i32;
            }
            mono.push(acc as f32 / (channels as f32 * 32768.0));
        }
    }
    if mono.is_empty() {
        return Err(format!("{}: decoded no audio", path.display()));
    }
    Ok(DecodedAudio { rate, mono })
}

/// Decode a RIFF/WAVE file (PCM 8/16/24/32-bit or IEEE float 32/64-bit) to mono f32.
fn decode_wav(path: &Path) -> Result<DecodedAudio, String> {
    let data = fs::read(path).map_err(|e| format!("open {}: {e}", path.display()))?;
    if data.len() < 12 || &data[0..4] != b"RIFF" || &data[8..12] != b"WAVE" {
        return Err(format!("{}: not a RIFF/WAVE file", path.display()));
    }
    let mut pos = 12usize;
    let mut fmt_tag = 0u16;
    let mut channels = 0u16;
    let mut rate = 0u32;
    let mut bits = 0u16;
    let mut data_slice: Option<&[u8]> = None;
    while pos + 8 <= data.len() {
        let id = &data[pos..pos + 4];
        let size = u32::from_le_bytes([data[pos + 4], data[pos + 5], data[pos + 6], data[pos + 7]]) as usize;
        let body_start = pos + 8;
        let body_end = body_start.saturating_add(size).min(data.len());
        let body = &data[body_start..body_end];
        if id == b"fmt " {
            if body.len() < 16 {
                return Err(format!("{}: truncated fmt chunk", path.display()));
            }
            fmt_tag = u16::from_le_bytes([body[0], body[1]]);
            channels = u16::from_le_bytes([body[2], body[3]]);
            rate = u32::from_le_bytes([body[4], body[5], body[6], body[7]]);
            bits = u16::from_le_bytes([body[14], body[15]]);
            if fmt_tag == 0xFFFE && body.len() >= 26 {
                // WAVE_FORMAT_EXTENSIBLE: first two bytes of the SubFormat GUID are the real tag.
                fmt_tag = u16::from_le_bytes([body[24], body[25]]);
            }
        } else if id == b"data" {
            data_slice = Some(body);
        }
        pos = body_start.saturating_add(size).saturating_add(size & 1);
    }
    let body = data_slice.ok_or_else(|| format!("{}: missing data chunk", path.display()))?;
    if channels == 0 || rate == 0 {
        return Err(format!("{}: invalid WAV format", path.display()));
    }
    let bytes_per_sample = (bits as usize + 7) / 8;
    if bytes_per_sample == 0 {
        return Err(format!("{}: invalid WAV bit depth", path.display()));
    }
    let ch = channels as usize;
    let frame_bytes = bytes_per_sample * ch;
    let frames = body.len() / frame_bytes;
    if frames == 0 {
        return Err(format!("{}: WAV has no audio frames", path.display()));
    }
    let mut mono = Vec::with_capacity(frames);
    for f in 0..frames {
        let mut acc = 0.0f64;
        for c in 0..ch {
            let o = f * frame_bytes + c * bytes_per_sample;
            let s = &body[o..o + bytes_per_sample];
            let v: f64 = match (fmt_tag, bits) {
                (1, 8) => (s[0] as f64 - 128.0) / 128.0,
                (1, 16) => i16::from_le_bytes([s[0], s[1]]) as f64 / 32768.0,
                (1, 24) => {
                    let raw = (s[0] as i32) | ((s[1] as i32) << 8) | ((s[2] as i32) << 16);
                    let signed = (raw << 8) >> 8;
                    signed as f64 / 8_388_608.0
                }
                (1, 32) => i32::from_le_bytes([s[0], s[1], s[2], s[3]]) as f64 / 2_147_483_648.0,
                (3, 32) => f32::from_le_bytes([s[0], s[1], s[2], s[3]]) as f64,
                (3, 64) => f64::from_le_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]]),
                _ => return Err(format!("{}: unsupported WAV format tag {} / {} bits", path.display(), fmt_tag, bits)),
            };
            acc += v;
        }
        mono.push((acc / ch as f64) as f32);
    }
    Ok(DecodedAudio { rate, mono })
}

/// Decode an audio file by extension: Ogg Vorbis (lewton) or RIFF/WAVE.
fn decode_audio(path: &Path) -> Result<DecodedAudio, String> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "ogg" => decode_ogg(path),
        "wav" => decode_wav(path),
        other => Err(format!("{}: unsupported audio format .{other} (only .ogg and .wav are supported)", path.display())),
    }
}

/// For press-only community recordings: build a softer, shorter key-up sound from the tail of
/// the already-resampled press waveform (the same recording stays the source, at ~40 % level).
fn derive_release(down: &[f32]) -> Vec<f32> {
    if down.is_empty() {
        return Vec::new();
    }
    let start = down.len() * 42 / 100;
    let tail = &down[start.min(down.len() - 1)..];
    let max_len = (TARGET_RATE as usize * 90) / 1000; // cap at 90 ms
    let take = tail.len().clamp(1, max_len);
    let mut up: Vec<f32> = tail[tail.len() - take..].to_vec();
    if up.len() < 64 {
        up = down.to_vec();
    }
    fade_edges(&mut up, TARGET_RATE);
    for s in up.iter_mut() {
        *s *= 0.40;
    }
    up
}

// ---------------------------------------------------------------------------
// Per-key source assignment
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct SourceSpec {
    /// Registry index of the upstream key whose press slice is used.
    source_key: usize,
    source_code: String,
    /// Varispeed factor. 1.0 = untouched original.
    factor: f64,
    /// True when this key received a custom varispeed variant for its press slice.
    variant: bool,
}

fn is_secondary(code: &str) -> bool {
    code.starts_with("Numpad") || code == "ContextMenu"
}

/// Family source for keys the upstream config does not define.
fn extra_source_code(code: &str) -> Option<&'static str> {
    Some(match code {
        "F13" => "F1",
        "F14" => "F2",
        "F15" => "F3",
        "F16" => "F4",
        "F17" => "F5",
        "F18" => "F6",
        "F19" => "F7",
        "F20" => "F8",
        "F21" => "F9",
        "F22" => "F10",
        "F23" => "F11",
        "F24" => "F12",
        "IntlBackslash" => "Backslash",
        "IntlRo" => "Slash",
        "IntlYen" => "Backslash",
        "NumpadEqual" => "Equal",
        "AudioVolumeMute" => "F1",
        "AudioVolumeDown" => "F2",
        "AudioVolumeUp" => "F3",
        "MediaTrackNext" => "F4",
        "MediaTrackPrevious" => "F5",
        "MediaTrackStop" => "F6",
        "MediaPlayPause" => "F7",
        _ => return None,
    })
}

fn neighbor_code(code: &str) -> String {
    if let Some(rest) = code.strip_prefix('F') {
        if let Ok(n) = rest.parse::<u32>() {
            if (1..=24).contains(&n) {
                let prev = if n == 1 { 2 } else { n - 1 };
                return format!("F{prev}");
            }
        }
    }
    if let Some(rest) = code.strip_prefix("Digit") {
        if let Ok(n) = rest.parse::<u32>() {
            if n <= 9 {
                let prev = if n == 0 { 9 } else if n == 1 { 2 } else { n - 1 };
                return format!("Digit{prev}");
            }
        }
    }
    if let Some(rest) = code.strip_prefix("Key") {
        let chars: Vec<char> = rest.chars().collect();
        if chars.len() == 1 && chars[0].is_ascii_uppercase() {
            let c = chars[0] as u8;
            let prev = if c == b'A' { b'Z' } else { c - 1 } as char;
            return format!("Key{prev}");
        }
    }
    let s = match code {
        "Equal" => "Minus",
        "Minus" => "Equal",
        "Backquote" => "Digit1",
        "BracketLeft" => "BracketRight",
        "BracketRight" => "BracketLeft",
        "Backslash" => "BracketRight",
        "Semicolon" => "Quote",
        "Quote" => "Semicolon",
        "Comma" => "Period",
        "Period" => "Comma",
        "Slash" => "Period",
        "NumpadEqual" => "NumpadAdd",
        "NumpadAdd" => "NumpadSubtract",
        "NumpadSubtract" => "NumpadAdd",
        "NumpadDecimal" => "Numpad0",
        "Numpad0" => "NumpadDecimal",
        "NumpadDivide" => "NumpadMultiply",
        "NumpadMultiply" => "NumpadDivide",
        "NumpadEnter" => "Enter",
        "ContextMenu" => "MetaRight",
        _ => "Space",
    };
    s.to_string()
}

/// Deterministic unique small varispeed factor for the `n`-th variant of a pack.
fn variant_factor(n: usize) -> f64 {
    // Up to 128 unique offsets, never exactly 1.0. Offsets 0..95 keep the original
    // +/-[1..48] * 0.0006 range (so the six original packs are unchanged). Offsets 96..127 use
    // +/-[49..64] * 0.0006, needed by partial community packs where many registry keys share a
    // small set of source slices (max deviation 64 * 0.0006 = 3.84%).
    let j = n % 128;
    let (mag, sign) = if j < 96 {
        ((j / 2 + 1) as i64, if j % 2 == 0 { 1 } else { -1 })
    } else {
        let k = j - 96;
        ((49 + k / 2) as i64, if k % 2 == 0 { 1 } else { -1 })
    };
    1.0 + (sign * mag) as f64 * VARIANT_STEP
}

#[derive(Clone, Copy)]
struct Slice {
    audio_idx: usize,
    start_sample: usize,
    end_sample: usize,
}

#[derive(Clone)]
struct Timing {
    slices: Vec<Slice>,
}

fn ms_to_sample(ms: f64, rate: u32) -> usize {
    (ms * rate as f64 / 1000.0).round().max(0.0) as usize
}

// ---------------------------------------------------------------------------
// Main
// ---------------------------------------------------------------------------

fn main() {
    if let Err(err) = run() {
        eprintln!("packgen: ERROR: {err}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let root = std::env::current_dir().map_err(|e| format!("cwd: {e}"))?;
    let keys_text = fs::read_to_string(root.join("config/keys.txt")).map_err(|e| format!("config/keys.txt: {e}"))?;
    let keys: Vec<String> = keys_text.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect();
    if keys.len() != KEY_COUNT {
        return Err(format!("config/keys.txt has {} keys, expected {KEY_COUNT}", keys.len()));
    }
    let unique_keys: HashSet<&String> = keys.iter().collect();
    if unique_keys.len() != KEY_COUNT {
        return Err("config/keys.txt contains duplicate codes".into());
    }
    let index_of: HashMap<&str, usize> = keys.iter().enumerate().map(|(i, k)| (k.as_str(), i)).collect();

    let meta_text = fs::read_to_string(root.join("config/packs.json")).map_err(|e| format!("config/packs.json: {e}"))?;
    let meta: serde_json::Value = serde_json::from_str(&meta_text).map_err(|e| format!("packs.json parse: {e}"))?;
    let packs = meta["packs"].as_array().ok_or("packs.json: missing packs array")?;
    if packs.is_empty() {
        return Err("packs.json: no packs".into());
    }

    fs::create_dir_all(root.join("assets/packs")).map_err(|e| e.to_string())?;
    fs::create_dir_all(root.join("src")).map_err(|e| e.to_string())?;
    fs::create_dir_all(root.join("logs")).map_err(|e| e.to_string())?;

    let mut generated_infos = String::new();
    let mut report_packs = Vec::new();
    let mut all_ok = true;

    for (pack_idx, pack) in packs.iter().enumerate() {
        let id = pack["id"].as_str().ok_or("pack missing id")?;
        let name = pack["name"].as_str().ok_or("pack missing name")?;
        let short = pack["short"].as_str().ok_or("pack missing short")?;
        let kind = pack["kind"].as_str().ok_or("pack missing kind")?;
        let subtitle = pack["subtitle"].as_str().ok_or("pack missing subtitle")?;
        let description = pack["description"].as_str().ok_or("pack missing description")?;
        let accent_hex = pack["accent"].as_str().ok_or("pack missing accent")?;
        let accent = parse_hex_color(accent_hex);
        let upstream_dir = pack["upstream_dir"].as_str().ok_or("pack missing upstream_dir")?;
        let upstream_name = pack["upstream_name"].as_str().unwrap_or(name);
        let upstream_path = root.join("temp/upstream").join(upstream_dir);
        let config_path = upstream_path.join("config.json");
        let cfg_text = fs::read_to_string(&config_path).map_err(|e| format!("{id}: read {}: {e}", config_path.display()))?;
        let cfg: serde_json::Value = serde_json::from_str(&cfg_text).map_err(|e| format!("{id}: config.json parse: {e}"))?;
        let defs = cfg["definitions"].as_object().ok_or_else(|| format!("{id}: missing definitions object"))?;

        // Generic Mechvibes loader (V1 built-in single-sprite packs and V2 community packs):
        // each key definition names an audio file (falling back to the top-level audio_file) and
        // a list of [start_ms, end_ms] timing segments: 1 = press only, 2 = press + release.
        let mut audios: Vec<DecodedAudio> = Vec::new();
        let mut audio_idx_by_file: HashMap<String, usize> = HashMap::new();
        let mut timing_by_code: HashMap<String, Timing> = HashMap::new();
        let mut skipped_keys: Vec<String> = Vec::new();
        let mut multi_segment_keys: Vec<String> = Vec::new();
        for (code, def) in defs {
            if !index_of.contains_key(code.as_str()) {
                continue; // ignore definitions outside the registry (MouseLeft, ...)
            }
            let Some(pairs) = def["timing"].as_array() else { continue };
            if pairs.is_empty() {
                skipped_keys.push(code.clone());
                continue;
            }
            let audio_file = def["audio_file"]
                .as_str()
                .or_else(|| cfg["audio_file"].as_str())
                .or_else(|| cfg["sound"].as_str())
                .ok_or_else(|| format!("{id}: {code} has no audio_file"))?
                .replace('\\', "/");
            let audio_idx = if let Some(&i) = audio_idx_by_file.get(&audio_file) {
                i
            } else {
                let audio_path = upstream_path.join(&audio_file);
                let decoded = decode_audio(&audio_path).map_err(|e| format!("{id}: {e}"))?;
                if decoded.rate == 0 {
                    return Err(format!("{id}: {audio_file}: invalid sample rate"));
                }
                eprintln!(
                    "packgen: [{}/{}] {id}: decoded {} ({} Hz, {:.2} s)",
                    pack_idx + 1,
                    packs.len(),
                    audio_file,
                    decoded.rate,
                    decoded.mono.len() as f64 / decoded.rate as f64
                );
                audios.push(decoded);
                audio_idx_by_file.insert(audio_file.clone(), audios.len() - 1);
                audios.len() - 1
            };
            let sr_a = audios[audio_idx].rate;
            let total = audios[audio_idx].mono.len();
            if pairs.len() > 2 {
                multi_segment_keys.push(code.clone());
            }
            let mut slices = Vec::new();
            for pair in pairs.iter().take(2) {
                let arr = pair.as_array().ok_or_else(|| format!("{id}: {code} timing entry is not an array"))?;
                if arr.len() != 2 {
                    return Err(format!("{id}: {code} timing entry must have two values"));
                }
                let a = arr[0].as_f64().ok_or_else(|| format!("{id}: {code} timing start not a number"))?;
                let b = arr[1].as_f64().ok_or_else(|| format!("{id}: {code} timing end not a number"))?;
                let s = ms_to_sample(a, sr_a).min(total);
                let e = ms_to_sample(b, sr_a).min(total);
                if e <= s {
                    slices.clear();
                    break;
                }
                slices.push(Slice { audio_idx, start_sample: s, end_sample: e });
            }
            if slices.is_empty() {
                skipped_keys.push(code.clone());
                continue;
            }
            timing_by_code.insert(code.clone(), Timing { slices });
        }
        if audios.is_empty() {
            return Err(format!("{id}: no registry-key audio found in config.json"));
        }
        if !skipped_keys.is_empty() || !multi_segment_keys.is_empty() {
            eprintln!(
                "packgen: {id}: skipped {} definitions without usable timing; multi-segment keys: {:?} (only the first two segments are used)",
                skipped_keys.len(),
                multi_segment_keys.iter().take(5).collect::<Vec<_>>()
            );
        }
        let primary_sr = audios[0].rate;

        // Raw health stats per timing code (before fades/resampling).
        let mut raw_stats_by_code: HashMap<String, [(f32, f32); 2]> = HashMap::new();
        for (code, timing) in &timing_by_code {
            let s0 = timing.slices[0];
            let d_seg = &audios[s0.audio_idx].mono[s0.start_sample..s0.end_sample.min(audios[s0.audio_idx].mono.len())];
            let mut pair = [(rms(d_seg), peak(d_seg)), (0.0, 0.0)];
            if let Some(s1) = timing.slices.get(1) {
                let u_seg = &audios[s1.audio_idx].mono[s1.start_sample..s1.end_sample.min(audios[s1.audio_idx].mono.len())];
                pair[1] = (rms(u_seg), peak(u_seg));
            }
            raw_stats_by_code.insert(code.clone(), pair);
        }
        let healthy_down = |code: &str| -> bool {
            raw_stats_by_code
                .get(code)
                .map(|s| s[0].0 >= MIN_DOWN_RMS && s[0].1 >= MIN_DOWN_PEAK)
                .unwrap_or(false)
        };
        let healthy_up = |code: &str| -> bool {
            timing_by_code.get(code).map(|t| t.slices.len() >= 2).unwrap_or(false)
                && raw_stats_by_code
                    .get(code)
                    .map(|s| s[1].0 >= MIN_UP_RMS && s[1].1 >= MIN_UP_PEAK)
                    .unwrap_or(false)
        };
        let any_healthy_up = keys.iter().any(|c| healthy_up(c));
        let resolve_healthy = |start: &str, want_up: bool| -> Result<String, String> {
            let ok = |c: &str| -> bool {
                if want_up {
                    healthy_up(c)
                } else {
                    healthy_down(c)
                }
            };
            let mut cur = start.to_string();
            if ok(&cur) {
                return Ok(cur);
            }
            // Walk the family-neighbour chain (bounded; some families cycle when undefined).
            let mut seen: HashSet<String> = HashSet::new();
            for _ in 0..96 {
                if !seen.insert(cur.clone()) {
                    break;
                }
                let next = neighbor_code(&cur);
                if ok(&next) {
                    return Ok(next);
                }
                cur = next;
            }
            // Partial community packs may omit a whole family (e.g. no F-row or no Escape):
            // fall back to the first healthy registry key in pack order.
            if let Some(k) = keys.iter().find(|k| ok(k)) {
                return Ok(k.clone());
            }
            Err(format!("{id}: could not find a healthy source starting from {start}"))
        };


        // Fingerprint of a timing code's raw slice data (press/release), to group identical
        // recordings even when they are stored at different offsets or in different files.
        let slice_fp = |code: &str, stroke: usize| -> Option<u64> {
            let t = timing_by_code.get(code)?;
            let s = t.slices.get(stroke)?;
            let a = &audios[s.audio_idx];
            let end = s.end_sample.min(a.mono.len());
            if s.start_sample >= end {
                return None;
            }
            Some(slice_fingerprint(&a.mono[s.start_sample..end]))
        };

        // Group upstream keys with a healthy press slice by actual audio content.
        let mut groups: BTreeMap<u64, Vec<usize>> = BTreeMap::new();
        for (i, code) in keys.iter().enumerate() {
            if !healthy_down(code) {
                continue;
            }
            if let Some(fp) = slice_fp(code, 0) {
                groups.entry(fp).or_default().push(i);
            }
        }

        let mut sources: Vec<Option<SourceSpec>> = vec![None; KEY_COUNT];
        let mut variant_counter = 0usize;
        let mut silent_source_fallbacks: Vec<String> = Vec::new();

        for (_sig, mut members) in groups {
            members.sort_by_key(|&i| (if is_secondary(&keys[i]) { 100 } else { 1 }, i));
            let winner = members[0];
            for (pos, &member) in members.iter().enumerate() {
                if pos == 0 {
                    sources[member] = Some(SourceSpec {
                        source_key: winner,
                        source_code: keys[winner].clone(),
                        factor: 1.0,
                        variant: false,
                    });
                } else {
                    let factor = variant_factor(variant_counter);
                    variant_counter += 1;
                    sources[member] = Some(SourceSpec {
                        source_key: winner,
                        source_code: keys[winner].clone(),
                        factor,
                        variant: true,
                    });
                }
            }
        }

        // Keys without a healthy exclusive source: upstream keys whose recording slice is silent
        // (fallback to a neighbour) plus keys upstream does not define (family source).
        for (i, code) in keys.iter().enumerate() {
            if sources[i].is_some() {
                continue;
            }
            let start_code: String = if timing_by_code.contains_key(code) {
                silent_source_fallbacks.push(code.clone());
                neighbor_code(code)
            } else if let Some(extra) = extra_source_code(code) {
                // Prefer the family mapping when the upstream pack actually defines it, else
                // fall back to the target's own neighbour chain / any healthy key.
                if healthy_down(extra) {
                    extra.to_string()
                } else {
                    code.clone()
                }
            } else {
                code.clone()
            };
            let base_code = resolve_healthy(&start_code, false)?;
            let source_key = *index_of
                .get(base_code.as_str())
                .ok_or_else(|| format!("{id}: source key {base_code} missing from registry"))?;
            let factor = variant_factor(variant_counter);
            variant_counter += 1;
            sources[i] = Some(SourceSpec {
                source_key,
                source_code: base_code,
                factor,
                variant: true,
            });
        }
        if sources.iter().any(|s| s.is_none()) {
            return Err(format!("{id}: internal error, some keys have no source"));
        }
        if variant_counter >= 128 {
            return Err(format!("{id}: too many variants ({variant_counter}) for unique varispeed factors"));
        }

        // Render every key (down + up).
        let mut samples: Vec<(Vec<i16>, Vec<i16>)> = Vec::with_capacity(KEY_COUNT);
        let mut provenance: Vec<serde_json::Value> = Vec::new();
        let mut down_hashes: HashSet<(u64, usize)> = HashSet::new();
        let mut up_hashes: HashSet<(u64, usize)> = HashSet::new();
        let mut d_min_rms = 1.0f32;
        let mut d_max_rms = 0.0f32;
        let mut d_peak = 0.0f32;
        let mut u_min_rms = 1.0f32;
        let mut u_max_rms = 0.0f32;
        let mut u_peak = 0.0f32;
        let mut d_min_ms = 1e9f64;
        let mut d_max_ms = 0.0f64;
        let mut u_min_ms = 1e9f64;
        let mut u_max_ms = 0.0f64;
        let mut d_total_ms = 0.0f64;
        let mut u_total_ms = 0.0f64;
        let mut up_fallback_codes: Vec<String> = Vec::new();
        let mut derived_release_codes: Vec<String> = Vec::new();
        let mut recorded_release_keys = 0usize;
        let mut untouched_final = 0usize;
        // (release content fingerprint, factor bits) of recorded releases already rendered, so a
        // duplicate release (e.g. two keys recorded with the same release clip) gets nudged.
        let mut used_recorded_ups: HashSet<(u64, u64)> = HashSet::new();

        for (i, code) in keys.iter().enumerate() {
            let spec = sources[i].as_ref().unwrap();
            let down_code = spec.source_code.clone();
            let down_timing = timing_by_code
                .get(&down_code)
                .ok_or_else(|| format!("{id}: missing timing for source {down_code}"))?;
            // Release plan: recorded release from the same source; otherwise from a healthy
            // family neighbour; if the recording is press-only, derive a softer release.
            let (up_code, up_fallback): (Option<String>, bool) = if healthy_up(&down_code) {
                (Some(down_code.clone()), false)
            } else if any_healthy_up {
                match resolve_healthy(&neighbor_code(&down_code), true) {
                    Ok(resolved) => (Some(resolved), true),
                    Err(_) => (None, false),
                }
            } else {
                (None, false)
            };
            let up_slice: Option<Slice> = match &up_code {
                Some(uc) => timing_by_code
                    .get(uc)
                    .and_then(|t| t.slices.get(1).copied()),
                None => None,
            };
            if up_fallback {
                up_fallback_codes.push(code.clone());
            }
            let derived = up_slice.is_none();
            if derived {
                derived_release_codes.push(code.clone());
            } else {
                recorded_release_keys += 1;
            }

            // Raw (faded + varispeed + 44.1 kHz) buffers for both strokes.
            let mut raw_bufs: Vec<Vec<f32>> = Vec::with_capacity(2);
            let mut raw_rms_pair = [0.0f32; 2];
            let mut raw_peak_pair = [0.0f32; 2];
            {
                let slice = down_timing.slices[0];
                let src_audio = &audios[slice.audio_idx];
                if slice.end_sample > src_audio.mono.len() || slice.start_sample >= slice.end_sample {
                    return Err(format!("{id}: {code} press slice out of bounds"));
                }
                let mut seg: Vec<f32> = src_audio.mono[slice.start_sample..slice.end_sample].to_vec();
                fade_edges(&mut seg, src_audio.rate);
                // Varispeed + conversion to 44.1 kHz in one resampling pass.
                let step = spec.factor * (src_audio.rate as f64 / TARGET_RATE as f64);
                let resampled = resample_step(&seg, step);
                raw_rms_pair[0] = rms(&resampled);
                raw_peak_pair[0] = peak(&resampled);
                raw_bufs.push(resampled);
            }
            if let Some(slice) = up_slice {
                let src_audio = &audios[slice.audio_idx];
                if slice.end_sample > src_audio.mono.len() || slice.start_sample >= slice.end_sample {
                    return Err(format!("{id}: {code} release slice out of bounds"));
                }
                let mut seg: Vec<f32> = src_audio.mono[slice.start_sample..slice.end_sample].to_vec();
                fade_edges(&mut seg, src_audio.rate);
                // A borrowed release (the key's own recorded release was silent) gets a tiny
                // per-key pitch offset so it never collides with the neighbour's own release.
                let mut up_factor = if up_fallback {
                    spec.factor * (1.0 + 0.00037 + 0.0000173 * i as f64)
                } else {
                    spec.factor
                };
                if let Some(fp) = up_slice.and_then(|s| {
                    let a = &audios[s.audio_idx];
                    let end = s.end_sample.min(a.mono.len());
                    if s.start_sample < end { Some(slice_fingerprint(&a.mono[s.start_sample..end])) } else { None }
                }) {
                    if !used_recorded_ups.insert((fp, up_factor.to_bits())) {
                        up_factor = spec.factor * (1.0 + 0.00011 + 0.0000137 * i as f64);
                    }
                }
                let step = up_factor * (src_audio.rate as f64 / TARGET_RATE as f64);
                let resampled = resample_step(&seg, step);
                raw_rms_pair[1] = rms(&resampled);
                raw_peak_pair[1] = peak(&resampled);
                raw_bufs.push(resampled);
            } else {
                let derived_up = derive_release(&raw_bufs[0]);
                raw_rms_pair[1] = rms(&derived_up);
                raw_peak_pair[1] = peak(&derived_up);
                raw_bufs.push(derived_up);
            }

            // Press gain: target RMS, clamped, and peak-capped. Release keeps the recording's
            // natural relative loudness (same gain) but gets its own peak cap.
            let mut gain_down = (RMS_DOWN_TARGET / raw_rms_pair[0].max(1e-7)).clamp(GAIN_MIN, GAIN_MAX);
            if raw_peak_pair[0] * gain_down > PEAK_CAP {
                gain_down = PEAK_CAP / raw_peak_pair[0].max(1e-7);
            }
            let gain_up = if raw_peak_pair[1] * gain_down > PEAK_CAP {
                PEAK_CAP / raw_peak_pair[1].max(1e-7)
            } else {
                gain_down
            };

            let mut pair: Vec<Vec<i16>> = Vec::with_capacity(2);
            let mut stroke_info = Vec::new();
            for stroke in 0..2 {
                let gain = if stroke == 0 { gain_down } else { gain_up };
                let (pcm, out_rms, out_peak) = quantize_with_gain(&raw_bufs[stroke], gain);
                if pcm.len() < 16 {
                    return Err(format!("{id}: {code} stroke {stroke} is suspiciously short ({} samples)", pcm.len()));
                }
                if out_peak > PEAK_CAP + 0.002 {
                    return Err(format!("{id}: {code} stroke {stroke} exceeded peak cap ({out_peak:.3})"));
                }
                if stroke == 0 && (out_rms < MIN_ACCEPT_DOWN_RMS || out_peak < MIN_ACCEPT_DOWN_PEAK) {
                    return Err(format!(
                        "{id}: {code} press sound too quiet after leveling (rms {out_rms:.3}, peak {out_peak:.3}, source {down_code})"
                    ));
                }
                let pcm_peak_int = pcm.iter().fold(0i32, |a, &s| a.max((s as i32).abs()));
                if pcm_peak_int >= 32767 {
                    return Err(format!("{id}: {code} stroke {stroke} hit full scale ({pcm_peak_int})"));
                }
                let hash = unique_hash(&pcm, if stroke == 0 { 0x1111 } else { 0x2222 });
                let set = if stroke == 0 { &mut down_hashes } else { &mut up_hashes };
                if !set.insert((hash, pcm.len())) {
                    return Err(format!("{id}: duplicate waveform detected for key {code} stroke {stroke}"));
                }
                let ms = pcm.len() as f64 * 1000.0 / TARGET_RATE as f64;
                if stroke == 0 {
                    d_min_rms = d_min_rms.min(out_rms);
                    d_max_rms = d_max_rms.max(out_rms);
                    d_peak = d_peak.max(out_peak);
                    d_min_ms = d_min_ms.min(ms);
                    d_max_ms = d_max_ms.max(ms);
                    d_total_ms += ms;
                } else {
                    u_min_rms = u_min_rms.min(out_rms);
                    u_max_rms = u_max_rms.max(out_rms);
                    u_peak = u_peak.max(out_peak);
                    u_min_ms = u_min_ms.min(ms);
                    u_max_ms = u_max_ms.max(ms);
                    u_total_ms += ms;
                }
                stroke_info.push(serde_json::json!({
                    "raw_rms": (raw_rms_pair[stroke] * 10000.0).round() / 10000.0,
                    "raw_peak": (raw_peak_pair[stroke] * 10000.0).round() / 10000.0,
                    "gain": (gain * 1000.0).round() / 1000.0,
                    "rms": (out_rms * 1000.0).round() / 1000.0,
                    "peak": (out_peak * 1000.0).round() / 1000.0,
                    "ms": (ms * 10.0).round() / 10.0,
                    "samples": pcm.len()
                }));
                pair.push(pcm);
            }
            let up_pcm = pair.pop().unwrap();
            let down_pcm = pair.pop().unwrap();
            samples.push((down_pcm, up_pcm));

            // "untouched" describes the press recording being an unmodified exclusive original
            // (a derived release for press-only community packs does not change that).
            let rendered_untouched = !spec.variant && !up_fallback;
            if rendered_untouched {
                untouched_final += 1;
            }
            provenance.push(serde_json::json!({
                "key_id": i, "code": code,
                "down_source": down_code,
                "down_source_key_id": spec.source_key,
                "up_source": up_code.clone().unwrap_or_else(|| "derived-from-press".to_string()),
                "up_recorded": !derived,
                "up_derived": derived,
                "up_fallback": up_fallback,
                "factor": (spec.factor * 1_000_000.0).round() / 1_000_000.0,
                "custom_variant": !rendered_untouched,
                "untouched": rendered_untouched,
                "strokes": stroke_info
            }));
        }
        let variant_count = KEY_COUNT - untouched_final;
        if untouched_final + variant_count != KEY_COUNT {
            return Err(format!("{id}: accounting mismatch"));
        }
        if down_hashes.len() != KEY_COUNT || up_hashes.len() != KEY_COUNT {
            return Err(format!("{id}: uniqueness check failed"));
        }
        let round3 = |v: f32| (v * 1000.0).round() / 1000.0;
        let stats = serde_json::json!({
            "down_min_rms": round3(d_min_rms), "down_max_rms": round3(d_max_rms), "down_peak": round3(d_peak),
            "up_min_rms": round3(u_min_rms), "up_max_rms": round3(u_max_rms), "up_peak": round3(u_peak),
            "down_min_ms": (d_min_ms * 10.0).round() / 10.0, "down_max_ms": (d_max_ms * 10.0).round() / 10.0,
            "up_min_ms": (u_min_ms * 10.0).round() / 10.0, "up_max_ms": (u_max_ms * 10.0).round() / 10.0,
            "down_total_ms": (d_total_ms * 10.0).round() / 10.0, "up_total_ms": (u_total_ms * 10.0).round() / 10.0
        });
        eprintln!(
            "packgen: {id}: unique down={} up={} untouched={untouched_final} variants={variant_count} recorded_release_keys={recorded_release_keys} derived_release_keys={} silent-source-fallbacks={:?} up-fallbacks={:?} down_rms={:.3}..{:.3} down_peak_max={:.3}",
            down_hashes.len(), up_hashes.len(), derived_release_codes.len(), silent_source_fallbacks, up_fallback_codes, d_min_rms, d_max_rms, d_peak
        );

        // Serialize .clackpack: header + directory + data.
        let mut data: Vec<i16> = Vec::new();
        let mut directory: Vec<(u32, u32, u32, u32)> = Vec::with_capacity(KEY_COUNT);
        for (down, up) in &samples {
            let d_off = data.len() as u32;
            let d_len = down.len() as u32;
            data.extend_from_slice(down);
            let u_off = data.len() as u32;
            let u_len = up.len() as u32;
            data.extend_from_slice(up);
            directory.push((d_off, d_len, u_off, u_len));
        }
        let mut bytes: Vec<u8> = Vec::with_capacity(HEADER_LEN + KEY_COUNT * DIR_ENTRY_LEN + data.len() * 2);
        bytes.extend_from_slice(MAGIC);
        bytes.extend_from_slice(&FORMAT_VERSION.to_le_bytes());
        bytes.extend_from_slice(&TARGET_RATE.to_le_bytes());
        bytes.extend_from_slice(&(KEY_COUNT as u32).to_le_bytes());
        bytes.extend_from_slice(&0u32.to_le_bytes());
        for (i, (d_off, d_len, u_off, u_len)) in directory.iter().enumerate() {
            bytes.extend_from_slice(&(i as u32).to_le_bytes());
            bytes.extend_from_slice(&d_off.to_le_bytes());
            bytes.extend_from_slice(&d_len.to_le_bytes());
            bytes.extend_from_slice(&u_off.to_le_bytes());
            bytes.extend_from_slice(&u_len.to_le_bytes());
            bytes.extend_from_slice(&0u32.to_le_bytes());
        }
        for s in &data {
            bytes.extend_from_slice(&s.to_le_bytes());
        }
        let out_path = root.join(format!("assets/packs/{id}.clackpack"));
        fs::write(&out_path, &bytes).map_err(|e| format!("write {}: {e}", out_path.display()))?;
        let total_ms = 1000.0 * data.len() as f64 / TARGET_RATE as f64;
        eprintln!(
            "packgen: [{}/{}] {id}: src_rate={primary_sr} audio_files={} keys={KEY_COUNT} untouched={untouched_final} variants={variant_count} out={} bytes ({} s of PCM) -> {}",
            pack_idx + 1, packs.len(), audios.len(), bytes.len(), format!("{:.2}", total_ms / 1000.0), out_path.display()
        );
        if bytes.len() > 8_000_000 {
            all_ok = false;
            eprintln!("packgen: WARNING: {id} is unexpectedly large: {} bytes", bytes.len());
        }

        // Generated Rust metadata for this pack.
        generated_infos.push_str(&format!(
            "    PackInfo {{\n        id: \"{id}\",\n        name: \"{name}\",\n        short: \"{short}\",\n        kind: SwitchKind::{kind},\n        subtitle: \"{subtitle}\",\n        description: \"{description}\",\n        accent_hex: \"{accent_hex}\",\n        accent_rgb: 0x{accent:06X},\n        untouched_keys: {untouched_final},\n        variant_keys: {variant_count},\n        upstream_name: \"{upstream_name}\",\n        data: include_bytes!(\"../assets/packs/{id}.clackpack\"),\n    }},\n",
            accent_hex = accent_hex.to_uppercase(),
        ));

        // Build report entry.
        let pack_author = pack["author"].as_str().unwrap_or("");
        let pack_license = pack["license"].as_str().unwrap_or("");
        let pack_source_url = pack["source_url"].as_str().unwrap_or("");
        let report = serde_json::json!({
            "id": id, "name": name, "upstream_dir": upstream_dir, "upstream_name": upstream_name,
            "author": pack_author, "license": pack_license, "source_url": pack_source_url,
            "source_audio_files": audios.len(),
            "source_sample_rates": audios.iter().map(|a| a.rate).collect::<Vec<_>>(),
            "source_sample_rate": primary_sr,
            "format_sample_rate": TARGET_RATE, "key_count": KEY_COUNT,
            "untouched_original_keys": untouched_final, "custom_variant_keys": variant_count,
            "recorded_release_keys": recorded_release_keys,
            "derived_release_keys": derived_release_codes.clone(),
            "silent_source_fallback_keys": silent_source_fallbacks,
            "release_fallback_keys": up_fallback_codes,
            "down_unique_waveforms": down_hashes.len(), "up_unique_waveforms": up_hashes.len(),
            "stats": stats,
            "bytes": bytes.len(),
            "keys": provenance
        });
        report_packs.push(report);
    }

    // Write generated Rust file.
    let commit = meta["source_commit"].as_str().unwrap_or("");
    let credit = meta["source_credit"].as_str().unwrap_or("");
    let generated = format!(
        "// @generated by tools/packgen from config/packs.json + config/keys.txt + pinned upstream recordings.\n// Do not edit by hand. Re-run scripts/build-packs.ps1 after changing packs.\n// Included inside crate::packs, so PackInfo and SwitchKind are already in scope.\n\npub const SOURCE_COMMIT: &str = \"{commit}\";\npub const SOURCE_CREDIT: &str = \"{credit}\";\n\npub static PACK_INFOS: [PackInfo; {count}] = [\n{infos}];\n",
        count = packs.len(),
        infos = generated_infos,
    );
    let gen_path = root.join("src/generated_packs.rs");
    fs::write(&gen_path, generated).map_err(|e| format!("write {}: {e}", gen_path.display()))?;

    let report_json = serde_json::json!({
        "tool": "tools/packgen",
        "source_project": meta["source_project"],
        "source_commit": meta["source_commit"],
        "source_credit": meta["source_credit"],
        "format": {
            "magic": "CLKPK01\\0", "version": FORMAT_VERSION, "header_bytes": HEADER_LEN,
            "directory_entry_bytes": DIR_ENTRY_LEN, "key_count": KEY_COUNT,
            "storage_sample_rate": TARGET_RATE, "sample_format": "i16 LE mono",
            "policy": "exclusive healthy original press slices untouched; duplicate/missing keys get unique varispeed family variants; silent press/release slices are replaced from a healthy neighbour"
        },
        "leveling": {
            "target_rms_down": RMS_DOWN_TARGET, "peak_cap": PEAK_CAP,
            "gain_clamp": [GAIN_MIN, GAIN_MAX], "fade_in_ms": 1.0, "fade_out_ms": 4.0,
            "health_thresholds": {"down_rms": MIN_DOWN_RMS, "down_peak": MIN_DOWN_PEAK, "up_rms": MIN_UP_RMS, "up_peak": MIN_UP_PEAK}
        },
        "all_checks_passed": all_ok,
        "packs": report_packs
    });
    let report_path = root.join("logs/pack-build-report.json");
    let mut pretty = serde_json::to_string_pretty(&report_json).map_err(|e| e.to_string())?;
    pretty.push('\n');
    fs::write(&report_path, pretty).map_err(|e| format!("write {}: {e}", report_path.display()))?;
    println!("packgen: wrote {} packs, generated metadata, and build report", packs.len());
    if !all_ok {
        return Err("one or more pack checks failed".into());
    }
    Ok(())
}

// Keep a small helper for future scripts.
#[allow(dead_code)]
fn _write_all(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let mut f = File::create(path)?;
    f.write_all(data)
}
