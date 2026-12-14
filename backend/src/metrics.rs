//! Counter runtime sederhana (dibaca lewat /api/stats).

use std::sync::atomic::{AtomicU64, Ordering};

pub static FRAMES_IN: AtomicU64 = AtomicU64::new(0);
pub static FRAMES_DROPPED: AtomicU64 = AtomicU64::new(0);
pub static INFERENCES: AtomicU64 = AtomicU64::new(0);
pub static PLATES_LOGGED: AtomicU64 = AtomicU64::new(0);
pub static GATE_SKIPPED: AtomicU64 = AtomicU64::new(0);

pub fn bump(counter: &AtomicU64) {
    counter.fetch_add(1, Ordering::Relaxed);
}

pub fn snapshot() -> serde_json::Value {
    serde_json::json!({
        "frames_in": FRAMES_IN.load(Ordering::Relaxed),
        "frames_dropped": FRAMES_DROPPED.load(Ordering::Relaxed),
        "inferences": INFERENCES.load(Ordering::Relaxed),
        "plates_logged": PLATES_LOGGED.load(Ordering::Relaxed),
        "gate_skipped": GATE_SKIPPED.load(Ordering::Relaxed),
    })
}
