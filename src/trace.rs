//! Opt-in diagnostic trace (enabled only by `--trace-file <path>`).
//!
//! Disabled by default: `Tracer` holds an `Option`, so tracing calls cost one branch and no
//! allocation. When enabled for QA, lines record timing and key/sound IDs (never typed text),
//! written synchronously from the calling thread.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

static START: OnceLock<Instant> = OnceLock::new();

pub fn mark_start() {
    let _ = START.set(Instant::now());
}

pub fn elapsed_ms() -> f64 {
    START.get().map(|s| s.elapsed().as_secs_f64() * 1000.0).unwrap_or(0.0)
}

#[derive(Clone, Default)]
pub struct Tracer {
    inner: Option<Arc<TraceInner>>,
}

struct TraceInner {
    file: Mutex<File>,
}

impl Tracer {
    pub fn disabled() -> Self {
        Self { inner: None }
    }

    pub fn to_file(path: &Path) -> Result<Self, String> {
        let file = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(path)
            .map_err(|e| format!("open trace file {}: {e}", path.display()))?;
        Ok(Self { inner: Some(Arc::new(TraceInner { file: Mutex::new(file) })) })
    }

    pub fn enabled(&self) -> bool {
        self.inner.is_some()
    }

    pub fn line(&self, msg: &str) {
        if let Some(inner) = &self.inner {
            if let Ok(mut f) = inner.file.lock() {
                let _ = writeln!(f, "{:.3} {}", elapsed_ms(), msg);
            }
        }
    }
}
