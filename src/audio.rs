//! Low-latency WASAPI audio engine.
//!
//! One dedicated audio thread owns the WASAPI client and render client for its whole lifetime.
//! Shared mode, event-driven, requesting IAudioClient3's minimum engine period when available
//! (falling back to classic shared-mode event-driven WASAPI otherwise). The thread waits on the
//! buffer-ready event, drains the lock-free input ring and UI command channel, mixes active
//! voices into a preallocated mono scratch buffer, and converts it to the device mix format.
//!
//! No allocation, locking, formatting, or syscalls happen in the mixing path. Voices borrow an
//! `Arc<LoadedPack>` (cheap clone at trigger time) and advance an index into pre-resampled i16
//! samples. Master volume and mute are atomics read once per callback.

use std::collections::VecDeque;
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use windows::core::{w, Interface};
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Media::Audio::{
    eConsole, eRender, IAudioClient, IAudioClient3, IAudioRenderClient, IMMDevice, IMMDeviceEnumerator,
    MMDeviceEnumerator, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_EVENTCALLBACK, WAVEFORMATEX,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED,
};
use windows::Win32::System::Threading::{
    AvRevertMmThreadCharacteristics, AvSetMmThreadCharacteristicsW, AvSetMmThreadPriority, CreateEventW,
    WaitForSingleObject, AVRT_PRIORITY_CRITICAL,
};

use crate::packs::{self, LoadedPack};
use crate::ring::SpscRing;
use crate::trace::Tracer;

pub const MAX_VOICES: usize = 64;
pub const PREVIEW_TAP_DELAY_MS: u32 = 45;

/// A physical key event captured by the Raw Input thread.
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
// Device format and stream open
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OutFormat {
    Float32,
    Pcm16,
    Pcm24,
    Pcm32,
}

impl OutFormat {
    fn bytes_per_sample(self) -> usize {
        match self {
            OutFormat::Float32 | OutFormat::Pcm32 => 4,
            OutFormat::Pcm16 => 2,
            OutFormat::Pcm24 => 3,
        }
    }
    fn tag(self) -> u32 {
        match self {
            OutFormat::Float32 => 3,
            _ => 1,
        }
    }
    fn bits(self) -> u32 {
        (self.bytes_per_sample() * 8) as u32
    }
}

const SUBTYPE_PCM: [u8; 16] =
    [0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71];
const SUBTYPE_FLOAT: [u8; 16] =
    [0x03, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71];

struct DeviceStream {
    client: IAudioClient,
    render: IAudioRenderClient,
    event: HANDLE,
    buffer_frames: u32,
    period_frames: u32,
    rate: u32,
    channels: u32,
    format: OutFormat,
    block_align: u32,
    low_latency: bool,
    started: bool,
    /// WASAPI endpoint id of the device this stream was opened on (to detect default-device changes).
    endpoint_id: String,
}

/// Copy a NUL-terminated UTF-16 string from a COM-allocated buffer pointer.
unsafe fn pwstr_to_string(p: *const u16) -> String {
    if p.is_null() {
        return String::new();
    }
    let mut len = 0usize;
    while *p.add(len) != 0 {
        len += 1;
    }
    String::from_utf16_lossy(std::slice::from_raw_parts(p, len))
}

/// WASAPI endpoint id of an audio device (empty string if unavailable).
fn device_endpoint_id(device: &IMMDevice) -> String {
    unsafe {
        match device.GetId() {
            Ok(id) => {
                let s = pwstr_to_string(id.0);
                CoTaskMemFree(Some(id.0 as *const core::ffi::c_void));
                s
            }
            Err(_) => String::new(),
        }
    }
}

/// Id of the current default console render endpoint, or None when unavailable.
fn default_render_device_id() -> Option<String> {
    unsafe {
        let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
        let id = device_endpoint_id(&device);
        if id.is_empty() { None } else { Some(id) }
    }
}

impl Drop for DeviceStream {
    fn drop(&mut self) {
        unsafe {
            if self.started {
                let _ = self.client.Stop();
            }
            let _ = CloseHandle(self.event);
        }
    }
}

fn open_device() -> Result<DeviceStream, String> {
    unsafe {
        let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
            .map_err(|e| format!("MMDeviceEnumerator: {e}"))?;
        let device = enumerator
            .GetDefaultAudioEndpoint(eRender, eConsole)
            .map_err(|e| format!("GetDefaultAudioEndpoint: {e}"))?;
        let client: IAudioClient = device
            .Activate(CLSCTX_ALL, None)
            .map_err(|e| format!("Activate IAudioClient: {e}"))?;
        let fmt_ptr = client.GetMixFormat().map_err(|e| format!("GetMixFormat: {e}"))?;
        let result = open_device_inner(&device, client, fmt_ptr);
        CoTaskMemFree(Some(fmt_ptr as *const core::ffi::c_void));
        result
    }
}

unsafe fn open_device_inner(
    device: &IMMDevice,
    client: IAudioClient,
    fmt_ptr: *mut WAVEFORMATEX,
) -> Result<DeviceStream, String> {
    let fmt = &*fmt_ptr;
    let mut wtag = fmt.wFormatTag;
    if wtag == 0xFFFE {
        // WAVEFORMATEXTENSIBLE: SubFormat GUID starts at byte offset 24.
        let bytes = std::slice::from_raw_parts((fmt_ptr as *const u8).add(24), 16);
        if bytes == SUBTYPE_FLOAT {
            wtag = 3;
        } else if bytes == SUBTYPE_PCM {
            wtag = 1;
        } else {
            return Err("unsupported extensible mix subformat".into());
        }
    }
    let bits = fmt.wBitsPerSample;
    let channels = fmt.nChannels as u32;
    let rate = fmt.nSamplesPerSec;
    let block_align = fmt.nBlockAlign as u32;
    if channels == 0 || channels > 16 || rate < 8_000 || rate > 384_000 {
        return Err(format!("unreasonable mix format: {channels} ch, {rate} Hz"));
    }
    let format = match (wtag, bits) {
        (3, 32) => OutFormat::Float32,
        (1, 16) => OutFormat::Pcm16,
        (1, 24) => OutFormat::Pcm24,
        (1, 32) => OutFormat::Pcm32,
        _ => return Err(format!("unsupported mix format tag {wtag}, {bits} bits")),
    };
    let expected_align = channels * format.bytes_per_sample() as u32;
    if block_align != expected_align {
        return Err(format!("unexpected mix block alignment {block_align} (expected {expected_align})"));
    }

    let event = CreateEventW(None, false, false, None).map_err(|e| format!("CreateEventW: {e}"))?;

    // 1) Prefer IAudioClient3 shared-mode low-latency period.
    let mut chosen: Option<IAudioClient> = None;
    let mut low_latency = false;
    let mut period_frames = 0u32;
    if let Ok(c3) = client.cast::<IAudioClient3>() {
        let mut default_period = 0u32;
        let mut fundamental = 0u32;
        let mut min_period = 0u32;
        let mut max_period = 0u32;
        if c3
            .GetSharedModeEnginePeriod(fmt_ptr, &mut default_period, &mut fundamental, &mut min_period, &mut max_period)
            .is_ok()
            && fundamental > 0
        {
            let _ = default_period;
            let mut period = min_period.max(fundamental);
            if period % fundamental != 0 {
                period = ((period + fundamental - 1) / fundamental) * fundamental;
            }
            if period > max_period {
                period = (max_period / fundamental) * fundamental;
            }
            if period >= min_period && period <= max_period && period > 0 {
                if c3
                    .InitializeSharedAudioStream(AUDCLNT_STREAMFLAGS_EVENTCALLBACK, period, fmt_ptr, None)
                    .is_ok()
                {
                    low_latency = true;
                    period_frames = period;
                    chosen = Some(client.clone());
                }
            }
        }
    }

    // 2) Fallback: classic shared-mode event-driven stream (default engine period/buffer).
    if chosen.is_none() {
        let fresh: IAudioClient = device
            .Activate(CLSCTX_ALL, None)
            .map_err(|e| format!("Activate fallback IAudioClient: {e}"))?;
        fresh
            .Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_EVENTCALLBACK, 0, 0, fmt_ptr, None)
            .map_err(|e| format!("IAudioClient::Initialize shared: {e}"))?;
        chosen = Some(fresh);
        low_latency = false;
        period_frames = 0;
    }
    let final_client = chosen.unwrap();
    final_client.SetEventHandle(event).map_err(|e| format!("SetEventHandle: {e}"))?;
    let buffer_frames = final_client.GetBufferSize().map_err(|e| format!("GetBufferSize: {e}"))?;
    if buffer_frames == 0 {
        return Err("WASAPI reported a zero-sized buffer".into());
    }
    let render: IAudioRenderClient = final_client
        .GetService()
        .map_err(|e| format!("GetService IAudioRenderClient: {e}"))?;
    let endpoint_id = device_endpoint_id(device);
    Ok(DeviceStream {
        client: final_client,
        render,
        event,
        buffer_frames,
        period_frames,
        rate,
        channels,
        format,
        block_align,
        low_latency,
        started: false,
        endpoint_id,
    })
}

// ---------------------------------------------------------------------------
// Audio thread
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
    unsafe {
        let hr = CoInitializeEx(Some(ptr::null()), COINIT_MULTITHREADED);
        if hr.is_err() {
            tracer.line(&format!("audio: CoInitializeEx failed hr=0x{:08x}", hr.0));
        }
        let mut task_index = 0u32;
        let mmcss = match AvSetMmThreadCharacteristicsW(w!("Pro Audio"), &mut task_index) {
            Ok(handle) => {
                let _ = AvSetMmThreadPriority(handle, AVRT_PRIORITY_CRITICAL);
                Some(handle)
            }
            Err(_) => None,
        };
        tracer.line(&format!("audio: thread start mmcss={}", mmcss.is_some()));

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
                    shared.low_latency.store(dev.low_latency, Ordering::Relaxed);
                    shared.format_tag.store(dev.format.tag(), Ordering::Relaxed);
                    shared.bits_per_sample.store(dev.format.bits(), Ordering::Relaxed);
                    shared.device_ok.store(true, Ordering::Release);
                    shared.init_done.store(true, Ordering::Release);
                    first_attempt = false;
                    tracer.line(&format!(
                        "audio: device open rate={} ch={} fmt={:?} tag={} bits={} period_frames={} buffer_frames={} low_latency={} buffer_ms={:.2}",
                        dev.rate,
                        dev.channels,
                        dev.format,
                        if dev.format.tag() == 3 { 3 } else { 1 },
                        dev.format.bits(),
                        dev.period_frames,
                        dev.buffer_frames,
                        dev.low_latency,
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

        if let Some(handle) = mmcss {
            let _ = AvRevertMmThreadCharacteristics(handle);
        }
        CoUninitialize();
        tracer.line("audio: thread exit");
    }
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
    total_frames: u64,
}

impl StreamState {
    fn new(max_frames: usize) -> Self {
        Self {
            voices: Vec::with_capacity(MAX_VOICES),
            pending_ups: VecDeque::with_capacity(8),
            mono: vec![0.0f32; max_frames.max(1)],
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
                            tracer.line(&format!("audio: SetPack {} rate={} keys={}", index, pack.rate, pack.samples.len()));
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
        // Events that waited through an audio-device outage (stream error / device switch) are
        // stale: drop them instead of replaying a burst of old clicks on reconnect.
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

fn write_output(format: OutFormat, channels: usize, mono: &[f32], data: *mut u8) {
    unsafe {
    match format {
        OutFormat::Float32 => {
            let out = data as *mut f32;
            for (f, &v) in mono.iter().enumerate() {
                let base = f * channels;
                for c in 0..channels {
                    *out.add(base + c) = v;
                }
            }
        }
        OutFormat::Pcm16 => {
            let out = data as *mut i16;
            for (f, &v) in mono.iter().enumerate() {
                let s = (v * 32767.0).round().clamp(-32768.0, 32767.0) as i16;
                let base = f * channels;
                for c in 0..channels {
                    *out.add(base + c) = s;
                }
            }
        }
        OutFormat::Pcm24 => {
            for (f, &v) in mono.iter().enumerate() {
                let s = (v * 8_388_607.0).round().clamp(-8_388_608.0, 8_388_607.0) as i32;
                let bytes = s.to_le_bytes();
                for c in 0..channels {
                    let p = data.add((f * channels + c) * 3);
                    *p = bytes[0];
                    *p.add(1) = bytes[1];
                    *p.add(2) = bytes[2];
                }
            }
        }
        OutFormat::Pcm32 => {
            let out = data as *mut i32;
            for (f, &v) in mono.iter().enumerate() {
                let s = (v * 2_147_483_647.0).round().clamp(-2_147_483_648.0, 2_147_483_647.0) as i32;
                let base = f * channels;
                for c in 0..channels {
                    *out.add(base + c) = s;
                }
            }
        }
    }
    }
}

fn hresult_err(context: &str, e: windows::core::Error) -> String {
    format!("{context}: {e}")
}

fn run_stream(
    dev: &mut DeviceStream,
    active_pack: &mut Option<Arc<LoadedPack>>,
    shared: &AudioShared,
    cmd_rx: &Receiver<AudioCmd>,
    ring: &SpscRing<KeyEvent, 1024>,
    shutdown: &AtomicBool,
    tracer: &Tracer,
) -> Result<(), String> {
    unsafe {
        // Prefill silence and start the stream so playback never waits on stream creation.
        let initial = dev.buffer_frames;
        let ptr = dev.render.GetBuffer(initial).map_err(|e| hresult_err("GetBuffer(initial)", e))?;
        ptr::write_bytes(ptr, 0, initial as usize * dev.block_align as usize);
        dev.render
            .ReleaseBuffer(initial, 0)
            .map_err(|e| hresult_err("ReleaseBuffer(initial)", e))?;
        dev.client.Start().map_err(|e| hresult_err("IAudioClient::Start", e))?;
        dev.started = true;

        let mut state = StreamState::new(dev.buffer_frames as usize);
        let channels = dev.channels as usize;
        let bytes_per_frame = dev.block_align as usize;
        // Follow default-device switches (headphones, USB, Bluetooth, HDMI) even while the old
        // endpoint is still healthy. Checked about once per second on this thread.
        let mut last_device_check = Instant::now();

        loop {
            if shutdown.load(Ordering::Acquire) {
                let _ = dev.client.Stop();
                dev.started = false;
                return Ok(());
            }
            if last_device_check.elapsed() >= Duration::from_millis(900) {
                last_device_check = Instant::now();
                if !dev.endpoint_id.is_empty() {
                    if let Some(cur) = default_render_device_id() {
                        if cur != dev.endpoint_id {
                            let _ = dev.client.Stop();
                            dev.started = false;
                            return Err("default audio output device changed".into());
                        }
                    }
                }
            }
            let wr = WaitForSingleObject(dev.event, 200);
            if shutdown.load(Ordering::Acquire) {
                let _ = dev.client.Stop();
                dev.started = false;
                return Ok(());
            }
            if wr != WAIT_OBJECT_0 {
                continue;
            }

            // UI commands first (pack switch, previews), then physical key events.
            drain_commands(dev.rate, active_pack, &mut state, shared, cmd_rx, tracer);
            drain_ring_and_pending(ring, active_pack, &mut state, shared, tracer);

            if shared.muted.load(Ordering::Relaxed) {
                state.voices.clear();
                state.pending_ups.clear();
            }

            let padding = dev.client.GetCurrentPadding().map_err(|e| hresult_err("GetCurrentPadding", e))?;
            let frames = dev.buffer_frames.saturating_sub(padding).min(dev.buffer_frames);
            if frames == 0 {
                continue;
            }
            let frames_usize = frames as usize;
            let data_ptr = dev.render.GetBuffer(frames).map_err(|e| hresult_err("GetBuffer", e))?;

            // Fast path: no voices => write silence without touching the mixer.
            if state.voices.is_empty() {
                ptr::write_bytes(data_ptr, 0, frames_usize * bytes_per_frame);
                dev.render
                    .ReleaseBuffer(frames, 0)
                    .map_err(|e| hresult_err("ReleaseBuffer(silence)", e))?;
                state.total_frames = state.total_frames.wrapping_add(frames as u64);
                shared.voices_active.store(0, Ordering::Relaxed);
                shared.last_buffer_peak_milli.store(0, Ordering::Relaxed);
                shared.last_buffer_nonzero_frames.store(0, Ordering::Relaxed);
                shared.render_buffers.fetch_add(1, Ordering::Relaxed);
                shared.mix_frames.fetch_add(frames as u64, Ordering::Relaxed);
                continue;
            }

            let mix_start = Instant::now();
            // Mix active voices into the mono scratch buffer.
            {
                let mono = &mut state.mono[..frames_usize];
                mono.fill(0.0);
                for voice in state.voices.iter_mut() {
                    let remaining = voice.len.saturating_sub(voice.pos);
                    if remaining == 0 {
                        continue;
                    }
                    let n = remaining.min(frames_usize);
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

            // Master volume + soft limiter, then write to the device format.
            let gain = shared.master_gain();
            let mono = &mut state.mono[..frames_usize];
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
            write_output(dev.format, channels, mono, data_ptr);
            dev.render.ReleaseBuffer(frames, 0).map_err(|e| hresult_err("ReleaseBuffer", e))?;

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
            shared.mix_frames.fetch_add(frames as u64, Ordering::Relaxed);
            state.total_frames = state.total_frames.wrapping_add(frames as u64);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn soft_clip_is_transparent_below_threshold_and_bounded() {
        for x in [-0.925f32, -0.5, 0.0, 0.25, 0.92] {
            assert!((soft_clip(x) - x).abs() < 1e-7, "soft clip altered {x}");
        }
        assert!(soft_clip(1.5f32) > 0.95 && soft_clip(1.5f32) < 0.9951);
        assert!(soft_clip(-1.5f32) < -0.95 && soft_clip(-1.5f32) > -0.9951);
        assert!(soft_clip(100.0f32) <= 0.9951);
        for x in [0.96f32, 1.0, 1.7, 3.0] {
            assert!((soft_clip(x) + soft_clip(-x)).abs() < 1e-6);
        }
    }

    #[test]
    fn volume_curve_endpoints() {
        let s = AudioShared::new(75, false);
        assert!((s.master_gain() - 0.5625).abs() < 1e-6);
        s.set_volume_pct(100);
        assert!((s.master_gain() - 1.0).abs() < 1e-6);
        s.set_volume_pct(0);
        assert_eq!(s.master_gain(), 0.0);
        s.set_volume_pct(250);
        assert_eq!(s.volume.load(Ordering::Relaxed), 100, "volume is clamped");
    }

    #[test]
    fn output_writers_produce_expected_sample_layout() {
        let mono = [0.5f32, -0.25, 0.0];
        // Stereo float32
        let mut buf = [0u8; 24];
        write_output(OutFormat::Float32, 2, &mono, buf.as_mut_ptr());
        let f: &[f32] = unsafe { std::slice::from_raw_parts(buf.as_ptr() as *const f32, 6) };
        assert_eq!(f, &[0.5, 0.5, -0.25, -0.25, 0.0, 0.0]);
        // Stereo PCM16
        let mut buf16 = [0u8; 12];
        write_output(OutFormat::Pcm16, 2, &mono, buf16.as_mut_ptr());
        let s: &[i16] = unsafe { std::slice::from_raw_parts(buf16.as_ptr() as *const i16, 6) };
        assert_eq!(s[0], 16384);
        assert_eq!(s[1], 16384);
        assert!(s[2] < 0 && s[3] < 0);
        assert_eq!(s[4], 0);
        // Stereo PCM24: 0.5 => 4194304 (0x400000), 3 bytes little-endian per sample.
        let mut buf24 = [0u8; 18];
        write_output(OutFormat::Pcm24, 2, &[0.5f32, 0.0, 0.0], buf24.as_mut_ptr());
        assert_eq!(&buf24[0..6], &[0x00, 0x00, 0x40, 0x00, 0x00, 0x40]);
        // Mono PCM32
        let mut buf32 = [0u8; 12];
        write_output(OutFormat::Pcm32, 1, &mono, buf32.as_mut_ptr());
        let i: &[i32] = unsafe { std::slice::from_raw_parts(buf32.as_ptr() as *const i32, 3) };
        assert!((i[0] - 1_073_741_824).abs() <= 1);
    }
}
