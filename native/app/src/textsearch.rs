//! Buscar texto con IA (Shin3, Capishot's `select.detectText`): where it runs. On DirectML it shares the card with the
//! window's drawing; on a card with little memory, Shin3's giant mode took it away (Windows reset it, TDR) and Capishot's
//! renderer panicked creating a buffer («Failed to create staging buffer», egui-wgpu renderer.rs:984). So after a lost
//! card on this PC, or on a small one, the page is read on the processor: slower, never the window's card.

#[cfg(not(target_arch = "wasm32"))]
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

/// Capishot's command that reads the page.
pub const DETECT: &str = "select.detectText";

/// Less video memory than this (MB): the card is too small for the model beside the page's drawing.
pub const SMALL_VRAM_MB: u64 = 6144;

/// A panic that is the window's card going away (device lost, a reset, a buffer it no longer can make).
pub fn gpu_lost_said(msg: &str) -> bool {
    let m = msg.to_ascii_lowercase();
    ["device lost", "devicelost", "device is lost", "parent device is lost", "failed to create staging buffer", "out of memory", "outofmemory"]
        .iter()
        .any(|w| m.contains(w))
}

/// Whether the page is read on the processor: a lost card before, or a small one (`vram`: MB, when known).
pub fn on_cpu(lost_before: bool, vram: Option<u64>) -> bool {
    lost_before || vram.is_some_and(|mb| mb < SMALL_VRAM_MB)
}

#[cfg(not(target_arch = "wasm32"))]
fn lost_file() -> Option<std::path::PathBuf> {
    crate::platform::cache_dir().map(|d| d.join("gpu-lost"))
}

/// The card went away in this run (the panic hook): kept for the next runs.
#[cfg(not(target_arch = "wasm32"))]
pub fn panicked(msg: &str) {
    if gpu_lost_said(msg) {
        mark_lost(msg);
    }
}

/// For a while on this PC the page is read on the processor (`why`: what the card said): the app's version is kept with
/// it, see `still_lost`.
#[cfg(not(target_arch = "wasm32"))]
pub fn mark_lost(why: &str) {
    if let Some(f) = lost_file() {
        let text = format!("{}\n{}", crate::version::version(), why.chars().take(300).collect::<String>());
        let _ = std::fs::create_dir_all(f.parent().unwrap_or(&f)).and_then(|_| std::fs::write(&f, text));
    }
}

/// How long a lost card keeps Buscar texto con IA on the processor.
pub const LOST_FOR_SECS: u64 = 24 * 3600;

/// Whether a card lost before still keeps the reading on the processor: in the same version of the app, and for
/// LOST_FOR_SECS. A card lost once kept it on the processor for good, an 8 GB card too (the owner's, after one crash).
pub fn still_lost(note: &str, age_secs: u64, version: &str) -> bool {
    note.lines().next() == Some(version) && age_secs < LOST_FOR_SECS
}

#[cfg(not(target_arch = "wasm32"))]
pub fn lost_before() -> bool {
    let Some(f) = lost_file() else { return false };
    let Ok(note) = std::fs::read_to_string(&f) else { return false };
    let age = std::fs::metadata(&f).ok().and_then(|m| m.modified().ok()).and_then(|t| t.elapsed().ok()).map_or(u64::MAX, |d| d.as_secs());
    let lost = still_lost(&note, age, crate::version::version());
    if !lost {
        let _ = std::fs::remove_file(&f);
    }
    lost
}

/// 0: not read yet, u64::MAX: read, unknown.
#[cfg(not(target_arch = "wasm32"))]
static VRAM: AtomicU64 = AtomicU64::new(0);

/// The card's video memory in MB, read once off the frame (None until read, or when the system doesn't say).
#[cfg(not(target_arch = "wasm32"))]
pub fn vram() -> Option<u64> {
    static ASKED: std::sync::Once = std::sync::Once::new();
    ASKED.call_once(|| {
        std::thread::spawn(|| {
            let f = crate::telemetry::hw::read(None);
            let name = crate::telemetry::ADAPTER.get().map(|a| a.name.clone()).unwrap_or_default();
            VRAM.store(f.vram_for(&name).unwrap_or(u64::MAX), Relaxed);
        });
    });
    match VRAM.load(Relaxed) {
        0 | u64::MAX => None,
        mb => Some(mb),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lost_card_or_a_small_one_reads_on_the_processor() {
        assert!(gpu_lost_said("Failed to create staging buffer for index data"));
        assert!(gpu_lost_said("wgpu error: Validation Error\n\nCaused by:\n  Parent device is lost"));
        assert!(gpu_lost_said("Device lost: DXGI_ERROR_DEVICE_REMOVED"));
        assert!(!gpu_lost_said("index out of bounds: the len is 3 but the index is 3"));
        assert!(on_cpu(true, Some(12288)));
        assert!(on_cpu(false, Some(4096)));
        assert!(!on_cpu(false, Some(8192)));
        assert!(!on_cpu(false, None));
    }

    #[test]
    fn a_lost_card_keeps_the_processor_a_day_and_in_its_version_only() {
        assert!(still_lost("3.76.30\nFailed to create staging buffer", 3600, "3.76.30"));
        assert!(!still_lost("3.76.30\nFailed to create staging buffer", LOST_FOR_SECS + 1, "3.76.30"));
        assert!(!still_lost("3.76.30\nx", 60, "3.76.31"));
        assert!(!still_lost("Failed to create staging buffer", 60, "3.76.30"), "an older note, with no version");
    }
}
