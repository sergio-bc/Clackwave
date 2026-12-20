//! Embedded sound pack metadata, pack file parsing, offline resampling and loader.
//!
//! `.clackpack` layout (little-endian):
//!   header   24 bytes: magic "CLKPK01\0", u32 version=1, u32 sample_rate, u32 key_count, u32 reserved
//!   directory key_count * 24 bytes: u32 key_id, u32 down_off, u32 down_len, u32 up_off, u32 up_len, u32 flags
//!                        (offsets/lengths are in samples relative to the start of the data section)
//!   data     i16 mono samples
//! The directory entry index equals the registry key ID (0..KEY_COUNT-1).

use std::sync::Arc;

use crate::keys::KEY_COUNT;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwitchKind {
    Linear,
    Tactile,
    Clicky,
    Creamy,
    Thocky,
    Silent,
    Novelty,
}

impl SwitchKind {
    pub fn label(self) -> &'static str {
        match self {
            SwitchKind::Linear => "Linear",
            SwitchKind::Tactile => "Tactile",
            SwitchKind::Clicky => "Clicky",
            SwitchKind::Creamy => "Creamy",
            SwitchKind::Thocky => "Thocky",
            SwitchKind::Silent => "Silent",
            SwitchKind::Novelty => "Novelty",
        }
    }
}

#[derive(Clone, Copy)]
pub struct PackInfo {
    pub id: &'static str,
    pub name: &'static str,
    pub short: &'static str,
    pub kind: SwitchKind,
    pub subtitle: &'static str,
    pub description: &'static str,
    pub accent_hex: &'static str,
    pub accent_rgb: u32,
    pub untouched_keys: u16,
    pub variant_keys: u16,
    pub upstream_name: &'static str,
    pub data: &'static [u8],
}

include!("generated_packs.rs");

pub const PACK_MAGIC: &[u8; 8] = b"CLKPK01\0";
pub const PACK_VERSION: u32 = 1;
pub const PACK_HEADER_LEN: usize = 24;
pub const PACK_DIR_ENTRY_LEN: usize = 24;

pub fn pack_count() -> usize {
    PACK_INFOS.len()
}

pub fn default_pack_index() -> usize {
    PACK_INFOS.iter().position(|p| p.id == "red").unwrap_or(0)
}

pub fn pack_index_by_id(id: &str) -> Option<usize> {
    PACK_INFOS.iter().position(|p| p.id == id)
}

/// Write an `0xAARRGGBB` color from a `0xRRGGBB` value.
pub fn argb(rgb: u32, alpha: u8) -> u32 {
    ((alpha as u32) << 24) | (rgb & 0x00FF_FFFF)
}

/// Scale an RGB color's channels toward white (`t` in 0..=1) or black (`t` negative).
pub fn tint_color(rgb: u32, t: f32) -> u32 {
    let r = ((rgb >> 16) & 0xFF) as f32;
    let g = ((rgb >> 8) & 0xFF) as f32;
    let b = (rgb & 0xFF) as f32;
    let f = |c: f32| -> u32 {
        let v = if t >= 0.0 { c + (255.0 - c) * t } else { c * (1.0 + t) };
        v.round().clamp(0.0, 255.0) as u32
    };
    (f(r) << 16) | (f(g) << 8) | f(b)
}

#[derive(Clone, Copy, Debug)]
pub struct PackHeader {
    pub version: u32,
    pub sample_rate: u32,
    pub key_count: u32,
}

fn rd_u32(data: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([data[off], data[off + 1], data[off + 2], data[off + 3]])
}

/// Validate a pack header (and overall directory size) without copying samples.
pub fn inspect_pack(data: &[u8]) -> Result<PackHeader, String> {
    if data.len() < PACK_HEADER_LEN {
        return Err("pack file is shorter than its header".into());
    }
    if &data[0..8] != PACK_MAGIC {
        return Err("bad pack magic".into());
    }
    let version = rd_u32(data, 8);
    let sample_rate = rd_u32(data, 12);
    let key_count = rd_u32(data, 16);
    if version != PACK_VERSION {
        return Err(format!("unsupported pack version {version}"));
    }
    if sample_rate < 8_000 || sample_rate > 384_000 {
        return Err(format!("implausible pack sample rate {sample_rate}"));
    }
    if key_count as usize != KEY_COUNT {
        return Err(format!("pack has {key_count} keys, expected {KEY_COUNT}"));
    }
    let dir_end = PACK_HEADER_LEN + key_count as usize * PACK_DIR_ENTRY_LEN;
    if data.len() < dir_end {
        return Err("pack directory is truncated".into());
    }
    Ok(PackHeader { version, sample_rate, key_count })
}

/// One decoded mono PCM sample buffer (already at the playback device sample rate).
pub struct Sample {
    pub data: Box<[i16]>,
}

impl Sample {
    pub fn len(&self) -> usize {
        self.data.len()
    }
    pub fn is_empty(&self) -> bool {
        self.data.is_empty()
    }
}

/// Active pack loaded in memory for a specific output sample rate.
/// `samples` is indexed by `key_id * 2 + stroke` (0 = down, 1 = up).
pub struct LoadedPack {
    pub index: usize,
    pub rate: u32,
    pub samples: Vec<Sample>,
}

// ---------------------------------------------------------------------------
// Offline windowed-sinc resampler (only used when loading a pack)
// ---------------------------------------------------------------------------

const TAPS_PER_SIDE: usize = 8;
const PHASES: usize = 256;

pub struct ResampleKernel {
    table: Vec<f32>,
    step_q: u64,
    out_len: usize,
}

impl ResampleKernel {
    pub fn new(in_len: usize, src_rate: u32, dst_rate: u32) -> Self {
        let step = src_rate as f64 / dst_rate as f64;
        let out_len = ((in_len as f64) * dst_rate as f64 / src_rate as f64).round().max(1.0) as usize;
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
        ResampleKernel {
            table,
            step_q: (step * 4_294_967_296.0).round() as u64,
            out_len,
        }
    }

    pub fn resample_i16(&self, input: &[i16]) -> Vec<i16> {
        let taps = 2 * TAPS_PER_SIDE;
        let in_len = input.len() as i64;
        let mut out = Vec::with_capacity(self.out_len);
        for n in 0..self.out_len {
            let pos_q = (n as u64).wrapping_mul(self.step_q);
            let mut i = (pos_q >> 32) as i64;
            let frac_q = pos_q & 0xFFFF_FFFF;
            let mut phase = ((frac_q as u128 * PHASES as u128 + (1u128 << 31)) >> 32) as usize;
            if phase >= PHASES {
                // Rounded phase wrapped to 1.0: carry into the integer sample position.
                phase -= PHASES;
                i += 1;
            }
            let row = &self.table[phase * taps..phase * taps + taps];
            let mut acc = 0.0f32;
            for (t, &w) in row.iter().enumerate() {
                let idx = i + t as i64 - (TAPS_PER_SIDE as i64 - 1);
                if idx >= 0 && idx < in_len {
                    acc += input[idx as usize] as f32 * w;
                }
            }
            out.push(acc.round().clamp(-32768.0, 32767.0) as i16);
        }
        out
    }
}

/// Load a pack from its embedded bytes, resampling all slices to `dst_rate` if needed.
pub fn load_pack(index: usize, dst_rate: u32) -> Result<LoadedPack, String> {
    let info = PACK_INFOS.get(index).ok_or_else(|| format!("unknown pack index {index}"))?;
    let data = info.data;
    let header = inspect_pack(data).map_err(|e| format!("pack '{}': {e}", info.id))?;
    if dst_rate < 8_000 || dst_rate > 384_000 {
        return Err(format!("invalid output sample rate {dst_rate}"));
    }
    let key_count = KEY_COUNT;
    let data_start = PACK_HEADER_LEN + key_count * PACK_DIR_ENTRY_LEN;
    let total_samples = (data.len() - data_start) / 2;
    let src_rate = header.sample_rate;
    // One kernel table (rate ratio only) is shared by all 254 slices of this pack.
    let mut kernel: Option<ResampleKernel> = None;
    let mut down_entries: Vec<(usize, usize)> = Vec::with_capacity(key_count);
    let mut up_entries: Vec<(usize, usize)> = Vec::with_capacity(key_count);
    for i in 0..key_count {
        let off = PACK_HEADER_LEN + i * PACK_DIR_ENTRY_LEN;
        let key_id = rd_u32(data, off);
        if key_id as usize != i {
            return Err(format!("pack '{}': directory entry {i} names key {key_id}", info.id));
        }
        let d_off = rd_u32(data, off + 4) as usize;
        let d_len = rd_u32(data, off + 8) as usize;
        let u_off = rd_u32(data, off + 12) as usize;
        let u_len = rd_u32(data, off + 16) as usize;
        if d_len == 0 || u_len == 0 {
            return Err(format!("pack '{}': key {i} has an empty sound", info.id));
        }
        if d_off.checked_add(d_len).map_or(true, |end| end > total_samples)
            || u_off.checked_add(u_len).map_or(true, |end| end > total_samples)
        {
            return Err(format!("pack '{}': key {i} slice is out of bounds", info.id));
        }
        down_entries.push((d_off, d_len));
        up_entries.push((u_off, u_len));
    }

    // Decode one slice and resample it if the device rate differs from the pack rate.
    fn decode_slice(
        data: &[u8],
        data_start: usize,
        total_samples: usize,
        off: usize,
        len: usize,
        dst_rate: u32,
        src_rate: u32,
        kernel: &mut Option<ResampleKernel>,
    ) -> Result<Box<[i16]>, String> {
        let _ = total_samples;
        let mut raw = Vec::with_capacity(len);
        let base = data_start + off * 2;
        for i in 0..len {
            let p = base + i * 2;
            raw.push(i16::from_le_bytes([data[p], data[p + 1]]));
        }
        if src_rate == dst_rate {
            return Ok(raw.into_boxed_slice());
        }
        // Build the kernel once per pack load (the table and step only depend on the rate
        // ratio; out_len is computed from this slice's length).
        let k = kernel.get_or_insert_with(|| ResampleKernel::new(0, src_rate, dst_rate));
        // resample_i16 uses self.out_len precomputed for input 1; recompute quickly for len.
        let step = src_rate as f64 / dst_rate as f64;
        let out_len = ((raw.len() as f64) / step).round().max(1.0) as usize;
        let taps = 2 * TAPS_PER_SIDE;
        let in_len = raw.len() as i64;
        let mut out = Vec::with_capacity(out_len);
        for n in 0..out_len {
            let pos_q = (n as u64).wrapping_mul(k.step_q);
            let mut i = (pos_q >> 32) as i64;
            let frac_q = pos_q & 0xFFFF_FFFF;
            let mut phase = ((frac_q as u128 * PHASES as u128 + (1u128 << 31)) >> 32) as usize;
            if phase >= PHASES {
                phase -= PHASES;
                i += 1;
            }
            let row = &k.table[phase * taps..phase * taps + taps];
            let mut acc = 0.0f32;
            for (t, &w) in row.iter().enumerate() {
                let idx = i + t as i64 - (TAPS_PER_SIDE as i64 - 1);
                if idx >= 0 && idx < in_len {
                    acc += raw[idx as usize] as f32 * w;
                }
            }
            out.push(acc.round().clamp(-32768.0, 32767.0) as i16);
        }
        // Windowed-sinc interpolation can overshoot slightly on very sharp transients. If a
        // resampled slice would touch full scale, scale the whole slice down a little so the
        // output never clips or hard-clamps; the waveform shape is preserved.
        let peak = out.iter().fold(0i32, |a, &s| a.max((s as i32).abs()));
        if peak > 31_000 {
            let scale = 30_000.0f32 / peak as f32;
            for s in out.iter_mut() {
                *s = (*s as f32 * scale).round().clamp(-32767.0, 32767.0) as i16;
            }
        }
        Ok(out.into_boxed_slice())
    }

    let mut samples = Vec::with_capacity(key_count * 2);
    for i in 0..key_count {
        let (d_off, d_len) = down_entries[i];
        let (u_off, u_len) = up_entries[i];
        let down = decode_slice(data, data_start, total_samples, d_off, d_len, dst_rate, src_rate, &mut kernel)?;
        let up = decode_slice(data, data_start, total_samples, u_off, u_len, dst_rate, src_rate, &mut kernel)?;
        samples.push(Sample { data: down });
        samples.push(Sample { data: up });
    }
    Ok(LoadedPack { index, rate: dst_rate, samples })
}

/// Convenience used by the audio thread when the output device reopens at a new rate.
pub fn load_pack_arc(index: usize, dst_rate: u32) -> Result<Arc<LoadedPack>, String> {
    load_pack(index, dst_rate).map(Arc::new)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn metadata_and_pack_headers_are_valid() {
        assert_eq!(pack_count(), PACK_INFOS.len());
        assert!(pack_count() >= 21, "expected a large built-in pack library");
        let first_six: Vec<&str> = PACK_INFOS.iter().take(6).map(|p| p.id).collect();
        assert_eq!(first_six, ["red", "blue", "brown", "black", "topre", "crystal"]);
        assert!(PACK_INFOS[default_pack_index()].id == "red");
        assert!(PACK_INFOS[default_pack_index()].name == "Red Switch");
        for (i, info) in PACK_INFOS.iter().enumerate() {
            let h = inspect_pack(info.data).unwrap_or_else(|e| panic!("{}: {e}", info.id));
            assert_eq!(h.version, PACK_VERSION);
            assert_eq!(h.key_count as usize, KEY_COUNT);
            assert!((8_000..=384_000).contains(&h.sample_rate));
            assert_eq!((info.untouched_keys as usize) + (info.variant_keys as usize), KEY_COUNT, "{}", info.id);
            assert!(info.variant_keys > 0, "{} must have custom per-key variants", info.id);
            // Every pack declares only unique ids.
            assert_eq!(pack_index_by_id(info.id), Some(i));
        }
    }

    #[test]
    fn every_pack_loads_all_keys_with_distinct_down_and_up_waveforms() {
        for (idx, info) in PACK_INFOS.iter().enumerate() {
            let loaded = load_pack(idx, 48_000).unwrap_or_else(|e| panic!("{}: {e}", info.id));
            assert_eq!(loaded.samples.len(), KEY_COUNT * 2);
            assert_eq!(loaded.rate, 48_000);
            let mut down_seen: HashSet<&[i16]> = HashSet::new();
            let mut up_seen: HashSet<&[i16]> = HashSet::new();
            for key in 0..KEY_COUNT {
                let d = &loaded.samples[key * 2].data;
                let u = &loaded.samples[key * 2 + 1].data;
                assert!(!d.is_empty() && !u.is_empty(), "{} key {key}", info.id);
                let d_peak = d.iter().fold(0i32, |a, &s| a.max((s as i32).abs()));
                let u_peak = u.iter().fold(0i32, |a, &s| a.max((s as i32).abs()));
                // Audible press, never clipped; release may be naturally quieter.
                assert!(d_peak >= 1200, "{} key {key} press too quiet ({d_peak})", info.id);
                assert!(d_peak < 32000, "{} key {key} press clipped ({d_peak})", info.id);
                assert!(u_peak < 32000, "{} key {key} release clipped ({u_peak})", info.id);
                assert!(down_seen.insert(d), "{} key {key} duplicates another press waveform", info.id);
                assert!(up_seen.insert(u), "{} key {key} duplicates another release waveform", info.id);
            }
            assert_eq!(down_seen.len(), KEY_COUNT);
            assert_eq!(up_seen.len(), KEY_COUNT);
        }
    }

    #[test]
    fn corrupt_or_truncated_pack_data_is_rejected() {
        assert!(inspect_pack(&[]).is_err());
        assert!(inspect_pack(b"NOTAPACK").is_err());
        let good = PACK_INFOS[0].data;
        let mut bad_magic = good.to_vec();
        bad_magic[0] = b'X';
        assert!(inspect_pack(&bad_magic).is_err());
        let mut bad_count = good.to_vec();
        bad_count[16] = 5;
        assert!(inspect_pack(&bad_count).is_err());
        assert!(inspect_pack(&good[..PACK_HEADER_LEN + 10]).is_err());
    }

    #[test]
    fn resampler_preserves_sine_frequency_and_amplitude() {
        // 1 kHz sine at 44.1 kHz -> 48 kHz: amplitude should stay near 0.5, zero-crossings at 1 kHz.
        let src_rate = 44_100u32;
        let dst_rate = 48_000u32;
        let src: Vec<i16> = (0..4410)
            .map(|i| {
                let t = i as f64 / src_rate as f64;
                ((2.0 * std::f64::consts::PI * 1000.0 * t).sin() * 0.5 * 32767.0).round() as i16
            })
            .collect();
        let k = ResampleKernel::new(src.len(), src_rate, dst_rate);
        let out = k.resample_i16(&src);
        let expected_len = ((src.len() as f64) * dst_rate as f64 / src_rate as f64).round() as usize;
        assert_eq!(out.len(), expected_len);
        // Compare against an ideal 1 kHz sine at 48 kHz (skip 32 edge samples).
        let mut max_err = 0f64;
        let mut rms_err = 0f64;
        let mut n = 0usize;
        for (i, &v) in out.iter().enumerate().take(out.len() - 32).skip(32) {
            let t = i as f64 / dst_rate as f64;
            let ideal = (2.0 * std::f64::consts::PI * 1000.0 * t).sin() * 0.5 * 32767.0;
            let err = (v as f64 - ideal).abs();
            max_err = max_err.max(err);
            rms_err += err * err;
            n += 1;
        }
        let rms_err = (rms_err / n as f64).sqrt();
        assert!(rms_err < 25.0, "resampler RMS error too high: {rms_err:.2} LSB");
        assert!(max_err < 120.0, "resampler max error too high: {max_err:.2} LSB");
    }

    #[test]
    fn resampler_handles_downsampling_and_dc() {
        // Constant DC input should remain constant (unity-normalized kernel weights).
        let src = vec![12000i16; 1000];
        let k = ResampleKernel::new(src.len(), 48_000, 44_100);
        let out = k.resample_i16(&src);
        assert_eq!(out.len(), ((1000.0f64) * 44_100.0 / 48_000.0).round() as usize);
        for &v in out.iter().skip(16).take(out.len() - 32) {
            assert!((v as i32 - 12000).abs() <= 2, "DC droop: {v}");
        }
    }

    #[test]
    fn color_helpers() {
        assert_eq!(argb(0xFF4B4B, 0x80), 0x80FF4B4B);
        assert_eq!(tint_color(0x000000, 0.5), 0x808080);
        assert_eq!(tint_color(0xFFFFFF, -0.5), 0x808080);
        assert_eq!(tint_color(0xFF0000, 0.0), 0xFF0000);
        assert_eq!(tint_color(0xFF0000, 1.0), 0xFFFFFF);
        assert_eq!(tint_color(0xFF8000, -1.0), 0x000000);
    }
}
