//! Linux audio engine: low-latency shared-mode playback through PulseAudio (libpulse-simple,
//! also served by PipeWire's pulse compatibility layer) with an ALSA (libasound) fallback.
//!
//! The shared libraries are loaded at runtime with `dlopen`, so the binary has no hard link
//! dependency on either one. One dedicated audio thread owns the output stream for its whole
//! lifetime: it mixes active voices in fixed 5 ms chunks (48 kHz stereo S16LE, 240 frames) and
//! blocks in the backend write, which paces the loop in real time.
//!
//! The mixer, command handling, preview taps, stale-event dropping and statistics mirror the
//! Windows WASAPI engine in `src/audio.rs`.

use std::collections::VecDeque;
use std::ffi::{c_char, c_int, c_long, c_uint, c_ulong, c_void, CString};
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::packs::{self, LoadedPack};
use crate::ring::SpscRing;
use crate::trace::Tracer;

pub const MAX_VOICES: usize = 64;
pub const PREVIEW_TAP_DELAY_MS: u32 = 45;

const LINUX_RATE: u32 = 48_000;
const LINUX_CHANNELS: u32 = 2;
/// Frames per mixer iteration / backend write: 240 frames = 5 ms at 48 kHz.
const CHUNK_FRAMES: u32 = 240;
/// Nominal PulseAudio buffer (tlength, 25 ms of S16LE stereo) reported as the engine latency.
const PULSE_BUFFER_FRAMES: u32 = 1200;
const PULSE_TLENGTH_BYTES: u32 = PULSE_BUFFER_FRAMES * LINUX_CHANNELS * 2;
const PULSE_MINREQ_BYTES: u32 = CHUNK_FRAMES * LINUX_CHANNELS * 2;
/// ALSA latency request in microseconds and the matching reported buffer (30 ms).
const ALSA_LATENCY_US: c_uint = 30_000;
const ALSA_BUFFER_FRAMES: u32 = 1440;

/// A physical key event captured by the evdev / XInput2 input thread.
#[derive(Clone, Copy)]
pub struct KeyEvent {
    pub key_id: u16,
    pub down: bool,
    pub at: Instant,
}

pub enum AudioCmd {
    /// Replace the active pack (already at the current device rate in the normal path).
    SetPack { pack: Arc<LoadedPack>, index: usize },
    /// On-screen keyboard click: press on mouse-down, release on mouse-up.
    PreviewDown { key_id: u16 },
    PreviewUp { key_id: u16 },
    /// "Hear preview" button: press now and release after ~45 ms.
    PreviewTap { key_id: u16 },
}

/// Lock-free/shared engine state read by the UI and tests.
pub struct AudioShared {
    pub volume: AtomicU32,
    pub muted: AtomicBool,
    pub init_done: AtomicBool,
    pub device_ok: AtomicBool,
    pub pack_switches: AtomicU64,
    pub sample_rate: AtomicU32,
    pub channels: AtomicU32,
    pub buffer_frames: AtomicU32,
    pub period_frames: AtomicU32,
    pub low_latency: AtomicBool,
    pub format_tag: AtomicU32,
    pub bits_per_sample: AtomicU32,
    pub render_buffers: AtomicU64,
    pub mix_frames: AtomicU64,
    pub phy_down: AtomicU64,
    pub phy_up: AtomicU64,
    pub previews: AtomicU64,
    pub dropped_events: AtomicU64,
    pub restarts: AtomicU32,
    pub voices_active: AtomicU32,
    pub voices_peak: AtomicU32,
    pub last_trigger_us: AtomicU32,
    pub max_trigger_us: AtomicU32,
    pub trigger_sum_us: AtomicU64,
    pub trigger_count: AtomicU64,
    pub last_mix_us: AtomicU32,
    pub max_mix_us: AtomicU32,
    pub last_buffer_peak_milli: AtomicU32,
    pub last_buffer_nonzero_frames: AtomicU32,
    pub nonzero_buffers: AtomicU64,
}

impl AudioShared {
    fn new(volume: u32, muted: bool) -> Self {
        Self {
            volume: AtomicU32::new(volume.min(100)),
            muted: AtomicBool::new(muted),
            init_done: AtomicBool::new(false),
            device_ok: AtomicBool::new(false),
            pack_switches: AtomicU64::new(0),
            sample_rate: AtomicU32::new(0),
            channels: AtomicU32::new(0),
            buffer_frames: AtomicU32::new(0),
            period_frames: AtomicU32::new(0),
            low_latency: AtomicBool::new(false),
            format_tag: AtomicU32::new(0),
            bits_per_sample: AtomicU32::new(0),
            render_buffers: AtomicU64::new(0),
            mix_frames: AtomicU64::new(0),
            phy_down: AtomicU64::new(0),
            phy_up: AtomicU64::new(0),
            previews: AtomicU64::new(0),
            dropped_events: AtomicU64::new(0),
            restarts: AtomicU32::new(0),
            voices_active: AtomicU32::new(0),
            voices_peak: AtomicU32::new(0),
            last_trigger_us: AtomicU32::new(0),
            max_trigger_us: AtomicU32::new(0),
            trigger_sum_us: AtomicU64::new(0),
            trigger_count: AtomicU64::new(0),
            last_mix_us: AtomicU32::new(0),
            max_mix_us: AtomicU32::new(0),
            last_buffer_peak_milli: AtomicU32::new(0),
            last_buffer_nonzero_frames: AtomicU32::new(0),
            nonzero_buffers: AtomicU64::new(0),
        }
    }

    pub fn set_volume_pct(&self, v: u32) {
        self.volume.store(v.min(100), Ordering::Relaxed);
    }

    pub fn set_muted(&self, muted: bool) {
        self.muted.store(muted, Ordering::Relaxed);
    }

    pub fn is_muted(&self) -> bool {
        self.muted.load(Ordering::Relaxed)
    }

    /// Engine buffer queue duration in milliseconds (0.0 until the device is open).
    pub fn latency_ms(&self) -> f32 {
        let rate = self.sample_rate.load(Ordering::Relaxed);
        if rate == 0 {
            return 0.0;
        }
        self.buffer_frames.load(Ordering::Relaxed) as f32 * 1000.0 / rate as f32
    }

    pub fn period_ms(&self) -> f32 {
        let rate = self.sample_rate.load(Ordering::Relaxed);
        if rate == 0 {
            return 0.0;
        }
        self.period_frames.load(Ordering::Relaxed) as f32 * 1000.0 / rate as f32
    }

    pub fn master_gain(&self) -> f32 {
        let v = self.volume.load(Ordering::Relaxed).min(100) as f32 / 100.0;
        v * v
    }

    pub fn reset_stats(&self) {
        for a in [
            &self.render_buffers,
            &self.mix_frames,
            &self.phy_down,
            &self.phy_up,
            &self.previews,
            &self.dropped_events,
            &self.trigger_sum_us,
            &self.trigger_count,
            &self.nonzero_buffers,
            &self.pack_switches,
        ] {
            a.store(0, Ordering::Relaxed);
        }
        for a in [
            &self.restarts,
            &self.voices_peak,
            &self.last_trigger_us,
            &self.max_trigger_us,
            &self.last_mix_us,
            &self.max_mix_us,
            &self.last_buffer_peak_milli,
            &self.last_buffer_nonzero_frames,
        ] {
            a.store(0, Ordering::Relaxed);
        }
        // voices_active is intentionally left alone (owned by the running stream).
    }
}

/// Handle owned by the UI thread.
pub struct AudioEngine {
    pub shared: Arc<AudioShared>,
    pub ring: Arc<SpscRing<KeyEvent, 1024>>,
    cmd_tx: Sender<AudioCmd>,
    shutdown: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl AudioEngine {
    pub fn spawn(volume: u32, muted: bool, tracer: Tracer) -> Self {
        let shared = Arc::new(AudioShared::new(volume, muted));
        let ring = Arc::new(SpscRing::<KeyEvent, 1024>::new());
        let (cmd_tx, cmd_rx) = mpsc::channel::<AudioCmd>();
        let shutdown = Arc::new(AtomicBool::new(false));
        let shared_t = Arc::clone(&shared);
        let ring_t = Arc::clone(&ring);
        let shutdown_t = Arc::clone(&shutdown);
        let tracer_t = tracer.clone();
        let join = thread::Builder::new()
            .name("clackwave-audio".to_string())
            .spawn(move || audio_thread(shared_t, cmd_rx, ring_t, shutdown_t, tracer_t))
            .expect("failed to spawn audio thread");
        Self { shared, ring, cmd_tx, shutdown, join: Some(join) }
    }

    pub fn send(&self, cmd: AudioCmd) {
        let _ = self.cmd_tx.send(cmd);
    }

    /// Wait until the first audio-device open attempt has finished (success or failure).
    pub fn wait_init(&self, timeout: Duration) -> bool {
        let start = Instant::now();
        while !self.shared.init_done.load(Ordering::Acquire) {
            if start.elapsed() >= timeout {
                return false;
            }
            thread::sleep(Duration::from_millis(2));
        }
        true
    }

    pub fn shutdown(&mut self) {
        self.shutdown.store(true, Ordering::Release);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

impl Drop for AudioEngine {
    fn drop(&mut self) {
        self.shutdown();
    }
}

// ---------------------------------------------------------------------------
// Backends loaded with dlopen
// ---------------------------------------------------------------------------

unsafe fn load_sym<T: Copy>(handle: *mut c_void, name: &str) -> Result<T, String> {
    let c = CString::new(name).map_err(|_| "bad symbol name".to_string())?;
    let p = libc::dlsym(handle, c.as_ptr());
    if p.is_null() {
        return Err(format!("symbol {name} not found"));
    }
    Ok(std::mem::transmute_copy(&p))
}

fn dlerror_string() -> String {
    unsafe {
        let e = libc::dlerror();
        if e.is_null() {
            "unknown dlopen error".to_string()
        } else {
            std::ffi::CStr::from_ptr(e).to_string_lossy().into_owned()
        }
    }
}

#[repr(C)]
struct PaSampleSpec {
    format: c_int,
    channels: u8,
    rate: u32,
}

#[repr(C)]
struct PaBufferAttr {
    maxlength: u32,
    tlength: u32,
    prebuf: u32,
    minreq: u32,
    fragsize: u32,
}

type PaSimpleNew = unsafe extern "C" fn(
    *const c_char,
    *const c_char,
    c_int,
    *const c_char,
    *const c_char,
    *const PaSampleSpec,
    *const c_void,
    *const PaBufferAttr,
    *mut c_int,
) -> *mut c_void;
type PaSimpleWrite = unsafe extern "C" fn(*mut c_void, *const c_void, usize, *mut c_int) -> c_int;
type PaSimpleDrain = unsafe extern "C" fn(*mut c_void, *mut c_int) -> c_int;
type PaSimpleFree = unsafe extern "C" fn(*mut c_void);

struct PulseSink {
    lib: *mut c_void,
    simple: *mut c_void,
    write: PaSimpleWrite,
    drain: PaSimpleDrain,
    free: PaSimpleFree,
}

impl PulseSink {
    fn open() -> Result<Self, String> {
        unsafe {
            let lib_name = CString::new("libpulse-simple.so.0").unwrap();
            let lib = libc::dlopen(lib_name.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL);
            if lib.is_null() {
                return Err(format!("dlopen libpulse-simple.so.0: {}", dlerror_string()));
            }
            let res = (|| -> Result<Self, String> {
                let new_fn: PaSimpleNew = load_sym(lib, "pa_simple_new")?;
                let write: PaSimpleWrite = load_sym(lib, "pa_simple_write")?;
                let drain: PaSimpleDrain = load_sym(lib, "pa_simple_drain")?;
                let free: PaSimpleFree = load_sym(lib, "pa_simple_free")?;
                let spec = PaSampleSpec {
                    format: 3, // PA_SAMPLE_S16LE
                    channels: LINUX_CHANNELS as u8,
                    rate: LINUX_RATE,
                };
                let attr = PaBufferAttr {
                    maxlength: u32::MAX,
                    tlength: PULSE_TLENGTH_BYTES,
                    prebuf: u32::MAX,
                    minreq: PULSE_MINREQ_BYTES,
                    fragsize: u32::MAX,
                };
                let app = CString::new("Clackwave").unwrap();
                let stream = CString::new("clackwave").unwrap();
                let mut err: c_int = 0;
                let mut simple = new_fn(
                    ptr::null(),
                    app.as_ptr(),
                    1, // PA_STREAM_PLAYBACK
                    ptr::null(),
                    stream.as_ptr(),
                    &spec,
                    ptr::null(),
                    &attr,
                    &mut err,
                );
                if simple.is_null() {
                    // Retry with server-default buffering attributes before giving up.
                    err = 0;
                    simple = new_fn(
                        ptr::null(),
                        app.as_ptr(),
                        1,
                        ptr::null(),
                        stream.as_ptr(),
                        &spec,
                        ptr::null(),
                        ptr::null(),
                        &mut err,
                    );
                }
                if simple.is_null() {
                    return Err(format!("pa_simple_new failed (error {err})"));
                }
                Ok(Self { lib, simple, write, drain, free })
            })();
            if res.is_err() {
                libc::dlclose(lib);
            }
            res
        }
    }

    fn write_bytes(&mut self, bytes: &[u8]) -> Result<(), String> {
        unsafe {
            let mut err: c_int = 0;
            let rc = (self.write)(self.simple, bytes.as_ptr() as *const c_void, bytes.len(), &mut err);
            if rc < 0 {
                return Err(format!("pa_simple_write failed (error {err})"));
            }
            Ok(())
        }
    }

    fn drain(&mut self) {
        unsafe {
            let mut err: c_int = 0;
            let _ = (self.drain)(self.simple, &mut err);
        }
    }
}

impl Drop for PulseSink {
    fn drop(&mut self) {
        unsafe {
            (self.free)(self.simple);
            libc::dlclose(self.lib);
        }
    }
}

type SndPcmOpen = unsafe extern "C" fn(*mut *mut c_void, *const c_char, c_int, c_int) -> c_int;
type SndPcmSetParams = unsafe extern "C" fn(*mut c_void, c_int, c_int, c_uint, c_uint, c_int, c_uint) -> c_int;
type SndPcmWritei = unsafe extern "C" fn(*mut c_void, *const c_void, c_ulong) -> c_long;
type SndPcmRecover = unsafe extern "C" fn(*mut c_void, c_int, c_int) -> c_int;
type SndPcmDrain = unsafe extern "C" fn(*mut c_void) -> c_int;
type SndPcmClose = unsafe extern "C" fn(*mut c_void) -> c_int;

struct AlsaSink {
    lib: *mut c_void,
    pcm: *mut c_void,
    writei: SndPcmWritei,
    recover: SndPcmRecover,
    drain: SndPcmDrain,
    close: SndPcmClose,
}

impl AlsaSink {
    fn open() -> Result<Self, String> {
        unsafe {
            let lib_name = CString::new("libasound.so.2").unwrap();
            let lib = libc::dlopen(lib_name.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL);
            if lib.is_null() {
                return Err(format!("dlopen libasound.so.2: {}", dlerror_string()));
            }
            let res = (|| -> Result<Self, String> {
                let open_fn: SndPcmOpen = load_sym(lib, "snd_pcm_open")?;
                let set_params: SndPcmSetParams = load_sym(lib, "snd_pcm_set_params")?;
                let writei: SndPcmWritei = load_sym(lib, "snd_pcm_writei")?;
                let recover: SndPcmRecover = load_sym(lib, "snd_pcm_recover")?;
                let drain: SndPcmDrain = load_sym(lib, "snd_pcm_drain")?;
                let close: SndPcmClose = load_sym(lib, "snd_pcm_close")?;
                let dev = CString::new("default").unwrap();
                let mut pcm: *mut c_void = ptr::null_mut();
                let rc = open_fn(&mut pcm, dev.as_ptr(), 0 /* SND_PCM_STREAM_PLAYBACK */, 0);
                if rc < 0 || pcm.is_null() {
                    return Err(format!("snd_pcm_open(default) failed (code {rc})"));
                }
                let rc = set_params(
                    pcm,
                    2, // SND_PCM_FORMAT_S16_LE
                    3, // SND_PCM_ACCESS_RW_INTERLEAVED
                    LINUX_CHANNELS,
                    LINUX_RATE,
                    1, // soft resample allowed
                    ALSA_LATENCY_US,
                );
                if rc < 0 {
                    let _ = close(pcm);
                    return Err(format!("snd_pcm_set_params failed (code {rc})"));
                }
                Ok(Self { lib, pcm, writei, recover, drain, close })
            })();
            if res.is_err() {
                libc::dlclose(lib);
            }
            res
        }
    }

    fn write_frames(&mut self, frames: usize, bytes: &[i16]) -> Result<(), String> {
        unsafe {
            let mut remaining = frames;
            let mut offset = 0usize;
            let mut retries = 0;
            while remaining > 0 {
                let rc = (self.writei)(self.pcm, bytes.as_ptr().add(offset) as *const c_void, remaining as c_ulong);
                if rc < 0 {
                    retries += 1;
                    if retries > 3 {
                        return Err(format!("snd_pcm_writei failed (code {rc})"));
                    }
                    let r = (self.recover)(self.pcm, rc as c_int, 1);
                    if r < 0 {
                        return Err(format!("snd_pcm_recover failed (code {r})"));
                    }
                    continue;
                }
                if rc == 0 {
                    retries += 1;
                    if retries > 3 {
                        return Err("snd_pcm_writei wrote zero frames repeatedly".to_string());
                    }
                    continue;
                }
                let done = rc as usize;
                remaining -= done;
                offset += done * LINUX_CHANNELS as usize;
            }
            Ok(())
        }
    }

    fn drain(&mut self) {
        unsafe {
            let _ = (self.drain)(self.pcm);
        }
    }
}

impl Drop for AlsaSink {
    fn drop(&mut self) {
        unsafe {
            (self.close)(self.pcm);
            libc::dlclose(self.lib);
        }
    }
}

enum Sink {
    Pulse(PulseSink),
    Alsa(AlsaSink),
}

impl Sink {
    fn backend_name(&self) -> &'static str {
        match self {
            Sink::Pulse(_) => "pulse",
            Sink::Alsa(_) => "alsa",
        }
    }

    fn write_chunk(&mut self, samples: &[i16], frames: usize) -> Result<(), String> {
        match self {
            Sink::Pulse(p) => {
                // Little-endian host (x86_64): i16 slice memory is S16LE bytes.
                let bytes =
                    unsafe { std::slice::from_raw_parts(samples.as_ptr() as *const u8, samples.len() * 2) };
                p.write_bytes(bytes)
            }
            Sink::Alsa(a) => a.write_frames(frames, samples),
        }
    }

    fn drain(&mut self) {
        match self {
            Sink::Pulse(p) => p.drain(),
            Sink::Alsa(a) => a.drain(),
        }
    }
}

struct LinuxDevice {
    sink: Sink,
    rate: u32,
    channels: u32,
    buffer_frames: u32,
    period_frames: u32,
    block_align: u32,
}

fn open_device() -> Result<LinuxDevice, String> {
    match PulseSink::open() {
        Ok(p) => Ok(LinuxDevice {
            sink: Sink::Pulse(p),
            rate: LINUX_RATE,
            channels: LINUX_CHANNELS,
            buffer_frames: PULSE_BUFFER_FRAMES,
            period_frames: CHUNK_FRAMES,
            block_align: LINUX_CHANNELS * 2,
        }),
        Err(pulse_err) => match AlsaSink::open() {
            Ok(a) => Ok(LinuxDevice {
                sink: Sink::Alsa(a),
                rate: LINUX_RATE,
                channels: LINUX_CHANNELS,
                buffer_frames: ALSA_BUFFER_FRAMES,
                period_frames: CHUNK_FRAMES,
                block_align: LINUX_CHANNELS * 2,
            }),
            Err(alsa_err) => Err(format!("PulseAudio: {pulse_err}; ALSA: {alsa_err}")),
        },
    }
}

// ---------------------------------------------------------------------------
// Audio thread (same structure as the Windows engine)
// ---------------------------------------------------------------------------

fn sleep_interruptible(shutdown: &AtomicBool, total_ms: u64) -> bool {
    let mut left = total_ms;
    while left > 0 {
        if shutdown.load(Ordering::Acquire) {
            return true;
        }
        let step = left.min(25);
        thread::sleep(Duration::from_millis(step));
        left -= step;
    }
    shutdown.load(Ordering::Acquire)
}

fn audio_thread(
    shared: Arc<AudioShared>,
    cmd_rx: Receiver<AudioCmd>,
    ring: Arc<SpscRing<KeyEvent, 1024>>,
    shutdown: Arc<AtomicBool>,
    tracer: Tracer,
) {
    tracer.line(&format!(
        "audio: thread start backend=linux rate={LINUX_RATE} chunk_frames={CHUNK_FRAMES}"
    ));
    let mut active_pack: Option<Arc<LoadedPack>> = None;
    let mut first_attempt = true;
    let mut attempt = 0u32;

    loop {
        if shutdown.load(Ordering::Acquire) {
            break;
        }
        attempt += 1;
        match open_device() {
            Ok(mut dev) => {
                shared.sample_rate.store(dev.rate, Ordering::Relaxed);
                shared.channels.store(dev.channels, Ordering::Relaxed);
                shared.buffer_frames.store(dev.buffer_frames, Ordering::Relaxed);
                shared.period_frames.store(dev.period_frames, Ordering::Relaxed);
                shared.low_latency.store(true, Ordering::Relaxed);
                shared.format_tag.store(1, Ordering::Relaxed); // WAVE_FORMAT_PCM
                shared.bits_per_sample.store(16, Ordering::Relaxed);
                shared.device_ok.store(true, Ordering::Release);
                shared.init_done.store(true, Ordering::Release);
                first_attempt = false;
                tracer.line(&format!(
                    "audio: device open backend={} rate={} ch={} fmt=S16LE bits=16 period_frames={} buffer_frames={} buffer_ms={:.2}",
                    dev.sink.backend_name(),
                    dev.rate,
                    dev.channels,
                    dev.period_frames,
                    dev.buffer_frames,
                    shared.latency_ms()
                ));

                // If the device reopened at a different rate, rebuild the active pack off the
                // playback path (no stream is running yet).
                if let Some(pack) = &active_pack {
                    if pack.rate != dev.rate {
                        match packs::load_pack_arc(pack.index, dev.rate) {
                            Ok(new_pack) => {
                                tracer.line(&format!(
                                    "audio: reloaded pack {} at {} Hz after device reopen",
                                    pack.index, dev.rate
                                ));
                                active_pack = Some(new_pack);
                            }
                            Err(e) => tracer.line(&format!("audio: pack reload failed: {e}")),
                        }
                    }
                }

                let outcome = run_stream(&mut dev, &mut active_pack, &shared, &cmd_rx, &ring, &shutdown, &tracer);
                shared.device_ok.store(false, Ordering::Release);
                shared.voices_active.store(0, Ordering::Relaxed);
                match outcome {
                    Ok(()) => break, // orderly shutdown
                    Err(e) => {
                        tracer.line(&format!("audio: stream error: {e}"));
                        shared.restarts.fetch_add(1, Ordering::Relaxed);
                        if sleep_interruptible(&shutdown, 350) {
                            break;
                        }
                    }
                }
            }
            Err(e) => {
                shared.device_ok.store(false, Ordering::Release);
                shared.sample_rate.store(0, Ordering::Relaxed);
                if first_attempt {
                    shared.init_done.store(true, Ordering::Release);
                    first_attempt = false;
                }
                tracer.line(&format!("audio: open attempt {attempt} failed: {e}"));
                if sleep_interruptible(&shutdown, 600) {
                    break;
                }
            }
        }
    }
    tracer.line("audio: thread exit");
}

struct Voice {
    pack: Arc<LoadedPack>,
    sample_idx: usize,
    pos: usize,
    len: usize,
}

struct PendingUp {
    due_frame: u64,
    key_id: u16,
}

struct StreamState {
    voices: Vec<Voice>,
    pending_ups: VecDeque<PendingUp>,
    mono: Vec<f32>,
    /// Interleaved S16 output chunk (CHUNK_FRAMES * channels samples).
    out: Vec<i16>,
    total_frames: u64,
}

impl StreamState {
    fn new(max_frames: usize, channels: usize) -> Self {
        Self {
            voices: Vec::with_capacity(MAX_VOICES),
            pending_ups: VecDeque::with_capacity(8),
            mono: vec![0.0f32; max_frames.max(1)],
            out: vec![0i16; max_frames.max(1) * channels.max(1)],
            total_frames: 0,
        }
    }
}

fn note_trigger_latency(shared: &AudioShared, at: Instant) {
    let us = at.elapsed().as_micros().min(u32::MAX as u128) as u32;
    shared.last_trigger_us.store(us, Ordering::Relaxed);
    shared.trigger_sum_us.fetch_add(us as u64, Ordering::Relaxed);
    shared.trigger_count.fetch_add(1, Ordering::Relaxed);
    let mut maxv = shared.max_trigger_us.load(Ordering::Relaxed);
    while us > maxv {
        match shared.max_trigger_us.compare_exchange_weak(maxv, us, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => break,
            Err(v) => maxv = v,
        }
    }
}

fn trigger_voice(state: &mut StreamState, pack: &Arc<LoadedPack>, key_id: u16, stroke: usize) -> bool {
    let sample_idx = key_id as usize * 2 + stroke;
    let Some(sample) = pack.samples.get(sample_idx) else { return false };
    if sample.data.is_empty() {
        return false;
    }
    if state.voices.len() >= MAX_VOICES {
        // Only reachable with synthetic input: drop the oldest voice to make room.
        state.voices.remove(0);
    }
    state.voices.push(Voice {
        pack: Arc::clone(pack),
        sample_idx,
        pos: 0,
        len: sample.data.len(),
    });
    true
}

fn drain_commands(
    rate: u32,
    active_pack: &mut Option<Arc<LoadedPack>>,
    state: &mut StreamState,
    shared: &AudioShared,
    cmd_rx: &Receiver<AudioCmd>,
    tracer: &Tracer,
) {
    loop {
        match cmd_rx.try_recv() {
            Ok(cmd) => match cmd {
                AudioCmd::SetPack { pack, index } => {
                    if pack.rate != rate {
                        match packs::load_pack_arc(index, rate) {
                            Ok(reloaded) => {
                                if tracer.enabled() {
                                    tracer.line(&format!(
                                        "audio: SetPack {} reloaded at {} Hz (sent {})",
                                        index, rate, pack.rate
                                    ));
                                }
                                *active_pack = Some(reloaded);
                                shared.pack_switches.fetch_add(1, Ordering::Relaxed);
                            }
                            Err(e) => {
                                if tracer.enabled() {
                                    tracer.line(&format!("audio: SetPack reload failed: {e}"));
                                }
                            }
                        }
                    } else {
                        if tracer.enabled() {
                            tracer.line(&format!(
                                "audio: SetPack {} rate={} keys={}",
                                index,
                                pack.rate,
                                pack.samples.len()
                            ));
                        }
                        *active_pack = Some(pack);
                        shared.pack_switches.fetch_add(1, Ordering::Relaxed);
                    }
                }
                AudioCmd::PreviewDown { key_id } => {
                    if !shared.muted.load(Ordering::Relaxed) {
                        if let Some(pack) = active_pack.as_ref() {
                            if trigger_voice(state, pack, key_id, 0) {
                                shared.previews.fetch_add(1, Ordering::Relaxed);
                            }
                        }
                    }
                }
                AudioCmd::PreviewUp { key_id } => {
                    if !shared.muted.load(Ordering::Relaxed) {
                        if let Some(pack) = active_pack.as_ref() {
                            if trigger_voice(state, pack, key_id, 1) {
                                shared.previews.fetch_add(1, Ordering::Relaxed);
                            }
                        }
                    }
                }
                AudioCmd::PreviewTap { key_id } => {
                    if !shared.muted.load(Ordering::Relaxed) {
                        if let Some(pack) = active_pack.as_ref() {
                            if trigger_voice(state, pack, key_id, 0) {
                                shared.previews.fetch_add(1, Ordering::Relaxed);
                            }
                            let delay_frames = (PREVIEW_TAP_DELAY_MS as u64 * rate as u64) / 1000;
                            if state.pending_ups.len() >= 16 {
                                state.pending_ups.pop_front();
                            }
                            state.pending_ups.push_back(PendingUp {
                                due_frame: state.total_frames + delay_frames,
                                key_id,
                            });
                        }
                    }
                }
            },
            Err(TryRecvError::Empty) | Err(TryRecvError::Disconnected) => break,
        }
    }
}

fn drain_ring_and_pending(
    ring: &SpscRing<KeyEvent, 1024>,
    active_pack: &Option<Arc<LoadedPack>>,
    state: &mut StreamState,
    shared: &AudioShared,
    tracer: &Tracer,
) {
    let muted = shared.muted.load(Ordering::Relaxed);
    while let Some(ev) = ring.pop() {
        if muted {
            continue;
        }
        // Events that waited through an audio-device outage are stale: drop them instead of
        // replaying a burst of old clicks on reconnect.
        if ev.at.elapsed() > Duration::from_millis(150) {
            continue;
        }
        let Some(pack) = active_pack.as_ref() else { continue };
        note_trigger_latency(shared, ev.at);
        if ev.down {
            if trigger_voice(state, pack, ev.key_id, 0) {
                shared.phy_down.fetch_add(1, Ordering::Relaxed);
                if tracer.enabled() {
                    tracer.line(&format!(
                        "play key_id={} code={} stroke=down pack={} latency_us={}",
                        ev.key_id,
                        crate::keys::key_code(ev.key_id).unwrap_or("?"),
                        pack.index,
                        shared.last_trigger_us.load(Ordering::Relaxed)
                    ));
                }
            }
        } else if trigger_voice(state, pack, ev.key_id, 1) {
            shared.phy_up.fetch_add(1, Ordering::Relaxed);
            if tracer.enabled() {
                tracer.line(&format!(
                    "play key_id={} code={} stroke=up pack={} latency_us={}",
                    ev.key_id,
                    crate::keys::key_code(ev.key_id).unwrap_or("?"),
                    pack.index,
                    shared.last_trigger_us.load(Ordering::Relaxed)
                ));
            }
        }
    }

    // Scheduled preview releases ("Hear preview" button).
    while let Some(front) = state.pending_ups.front() {
        if front.due_frame > state.total_frames {
            break;
        }
        let key_id = front.key_id;
        state.pending_ups.pop_front();
        if !muted {
            if let Some(pack) = active_pack.as_ref() {
                if trigger_voice(state, pack, key_id, 1) {
                    shared.previews.fetch_add(1, Ordering::Relaxed);
                }
            }
        }
    }
}

/// Transparent below 0.925; smoothly saturates toward 0.995 above it so stacked voices never
/// reach digital full scale. Single voices (peaks <= 0.92) pass through untouched.
#[inline]
fn soft_clip(x: f32) -> f32 {
    let a = x.abs();
    if a <= 0.925 {
        x
    } else {
        let y = 0.925 + 0.07 * ((a - 0.925) / 0.07).tanh();
        if x >= 0.0 { y } else { -y }
    }
}

fn write_output_s16(channels: usize, mono: &[f32], out: &mut [i16]) {
    for (f, &v) in mono.iter().enumerate() {
        let s = (v * 32767.0).round().clamp(-32768.0, 32767.0) as i16;
        let base = f * channels;
        for c in 0..channels {
            out[base + c] = s;
        }
    }
}

fn run_stream(
    dev: &mut LinuxDevice,
    active_pack: &mut Option<Arc<LoadedPack>>,
    shared: &AudioShared,
    cmd_rx: &Receiver<AudioCmd>,
    ring: &SpscRing<KeyEvent, 1024>,
    shutdown: &AtomicBool,
    tracer: &Tracer,
) -> Result<(), String> {
    let channels = dev.channels as usize;
    let frames = (dev.period_frames as usize).min(state_capacity_hint());
    let mut state = StreamState::new(frames, channels);
    let chunk = frames;

    loop {
        if shutdown.load(Ordering::Acquire) {
            dev.sink.drain();
            return Ok(());
        }

        // UI commands first (pack switch, previews), then physical key events.
        drain_commands(dev.rate, active_pack, &mut state, shared, cmd_rx, tracer);
        drain_ring_and_pending(ring, active_pack, &mut state, shared, tracer);

        if shared.muted.load(Ordering::Relaxed) {
            state.voices.clear();
            state.pending_ups.clear();
        }

        // Fast path: no voices => write silence without touching the mixer.
        if state.voices.is_empty() {
            for s in state.out[..chunk * channels].iter_mut() {
                *s = 0;
            }
            dev.sink.write_chunk(&state.out[..chunk * channels], chunk)?;
            state.total_frames = state.total_frames.wrapping_add(chunk as u64);
            shared.voices_active.store(0, Ordering::Relaxed);
            shared.last_buffer_peak_milli.store(0, Ordering::Relaxed);
            shared.last_buffer_nonzero_frames.store(0, Ordering::Relaxed);
            shared.render_buffers.fetch_add(1, Ordering::Relaxed);
            shared.mix_frames.fetch_add(chunk as u64, Ordering::Relaxed);
            continue;
        }

        let mix_start = Instant::now();
        {
            let mono = &mut state.mono[..chunk];
            mono.fill(0.0);
            for voice in state.voices.iter_mut() {
                let remaining = voice.len.saturating_sub(voice.pos);
                if remaining == 0 {
                    continue;
                }
                let n = remaining.min(chunk);
                let sample = &voice.pack.samples[voice.sample_idx].data;
                let src = &sample[voice.pos..voice.pos + n];
                for (m, &s) in mono[..n].iter_mut().zip(src.iter()) {
                    *m += s as f32 * (1.0 / 32768.0);
                }
                voice.pos += n;
            }
        }
        // Drop finished voices.
        state.voices.retain(|v| v.pos < v.len);

        // Master volume + soft limiter, then convert to interleaved S16.
        let gain = shared.master_gain();
        let mono = &mut state.mono[..chunk];
        let mut peak = 0.0f32;
        let mut nonzero = 0u32;
        for m in mono.iter_mut() {
            let v = soft_clip(*m * gain);
            *m = v;
            let a = v.abs();
            if a > peak {
                peak = a;
            }
            if a > 1e-4 {
                nonzero += 1;
            }
        }
        write_output_s16(channels, mono, &mut state.out[..chunk * channels]);
        dev.sink.write_chunk(&state.out[..chunk * channels], chunk)?;

        let elapsed_us = mix_start.elapsed().as_micros().min(u32::MAX as u128) as u32;
        shared.last_mix_us.store(elapsed_us, Ordering::Relaxed);
        let mut max_mix = shared.max_mix_us.load(Ordering::Relaxed);
        while elapsed_us > max_mix {
            match shared.max_mix_us.compare_exchange_weak(max_mix, elapsed_us, Ordering::Relaxed, Ordering::Relaxed) {
                Ok(_) => break,
                Err(v) => max_mix = v,
            }
        }
        let active = state.voices.len() as u32;
        shared.voices_active.store(active, Ordering::Relaxed);
        let mut peak_seen = shared.voices_peak.load(Ordering::Relaxed);
        while active > peak_seen {
            match shared.voices_peak.compare_exchange_weak(peak_seen, active, Ordering::Relaxed, Ordering::Relaxed) {
                Ok(_) => break,
                Err(v) => peak_seen = v,
            }
        }
        shared.last_buffer_peak_milli.store((peak * 1000.0).round() as u32, Ordering::Relaxed);
        shared.last_buffer_nonzero_frames.store(nonzero, Ordering::Relaxed);
        if nonzero > 0 {
            shared.nonzero_buffers.fetch_add(1, Ordering::Relaxed);
        }
        shared.render_buffers.fetch_add(1, Ordering::Relaxed);
        shared.mix_frames.fetch_add(chunk as u64, Ordering::Relaxed);
        state.total_frames = state.total_frames.wrapping_add(chunk as u64);
    }
}

fn state_capacity_hint() -> usize {
    CHUNK_FRAMES as usize
}
