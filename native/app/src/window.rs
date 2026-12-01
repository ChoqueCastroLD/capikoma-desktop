//! The window as it was left: its size, its place on the screen and whether it was maximized, kept on this PC
//! (`<config>/window/app.json`) and asked for at the next start. Kept in the system's points (the app's zoom taken
//! out), so a change of the screen's scale (DPI) or of the app's size doesn't grow or shrink it.

use eframe::egui;
use serde::{Deserialize, Serialize};

/// The smallest window the library, its sidebar and a dialog fit in.
pub const MIN: [f32; 2] = [960.0, 600.0];
/// The first start's size.
pub const FIRST: [f32; 2] = [1280.0, 820.0];

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Kept {
    /// Where the window's inside starts (points), None when it wasn't known.
    pub pos: Option<[f32; 2]>,
    pub size: [f32; 2],
    pub maximized: bool,
}

impl Kept {
    /// What was kept, made safe to ask for: never under the minimum, never absurdly large, and a place that put it
    /// out of every screen (a monitor unplugged since) dropped for the system's own.
    pub fn sane(self) -> Kept {
        let size = [self.size[0].clamp(MIN[0], 7680.0), self.size[1].clamp(MIN[1], 4320.0)];
        let ok = |p: [f32; 2]| p[0].is_finite() && p[1].is_finite() && p[0] > -size[0] + 80.0 && p[1] > -20.0 && p[0] < 7680.0 && p[1] < 4320.0;
        Kept { pos: self.pos.filter(|p| ok(*p)), size, maximized: self.maximized }
    }

    /// The window as the frame sees it now (None until the system told its size).
    pub fn now(ctx: &egui::Context) -> Option<Kept> {
        let z = ctx.zoom_factor();
        ctx.input(|i| {
            let v = i.viewport();
            let r = v.inner_rect?;
            Some(Kept { pos: Some([r.min.x * z, r.min.y * z]), size: [r.width() * z, r.height() * z], maximized: v.maximized.unwrap_or(false) })
        })
    }

    /// The window to open: what was kept, or the first start's.
    pub fn viewport(kept: Option<Kept>, vb: egui::ViewportBuilder) -> egui::ViewportBuilder {
        let k = kept.map(Kept::sane);
        let vb = vb.with_min_inner_size(MIN).with_inner_size(k.map_or(FIRST, |k| k.size));
        match k {
            Some(Kept { pos: Some(p), maximized, .. }) => vb.with_position(p).with_maximized(maximized),
            Some(k) => vb.with_maximized(k.maximized),
            None => vb,
        }
    }
}

/// What changed since it was last written: kept when it rests (a drag or a resize writes once, at its end).
#[derive(Default)]
pub struct Keeper {
    last: Option<Kept>,
    changed: Option<web_time::Instant>,
}

impl Keeper {
    /// Called each frame: -> the window to keep, once it held still for a moment after a change. A maximized window
    /// keeps the size and place it had before, so un-maximizing at the next start goes back to it.
    pub fn frame(&mut self, now: Option<Kept>, at: web_time::Instant) -> Option<Kept> {
        let mut now = now?;
        if now.maximized
            && let Some(l) = self.last
        {
            now = Kept { maximized: true, ..l };
        }
        if self.last != Some(now) {
            let first = self.last.is_none();
            self.last = Some(now);
            self.changed = (!first).then_some(at);
            return None;
        }
        let rested = self.changed.is_some_and(|c| at.duration_since(c) >= std::time::Duration::from_millis(600));
        if rested {
            self.changed = None;
            return Some(now);
        }
        None
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn load() -> Option<Kept> {
    serde_json::from_str(&crate::platform::load_kept("window", "app")?).ok()
}

#[cfg(not(target_arch = "wasm32"))]
pub fn save(k: Kept) {
    if let Ok(j) = serde_json::to_string(&k) {
        crate::platform::save_kept("window", "app", &j);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_kept_window_is_made_safe() {
        let k = Kept { pos: Some([100.0, 80.0]), size: [300.0, 200.0], maximized: false }.sane();
        assert_eq!(k.size, MIN, "never under the minimum");
        assert_eq!(k.pos, Some([100.0, 80.0]));
        let off = Kept { pos: Some([9000.0, 50.0]), size: [1400.0, 900.0], maximized: true }.sane();
        assert_eq!(off.pos, None, "a screen unplugged since: the system places it");
        assert!(off.maximized);
        let left = Kept { pos: Some([-1900.0, 10.0]), size: [1600.0, 900.0], maximized: false }.sane();
        assert_eq!(left.pos, None, "out to the left");
        let second = Kept { pos: Some([-1500.0, 10.0]), size: [1600.0, 900.0], maximized: false }.sane();
        assert_eq!(second.pos, Some([-1500.0, 10.0]), "a screen on the left still shows it");
        let nan = Kept { pos: Some([f32::NAN, 0.0]), size: [1e9, 1e9], maximized: false }.sane();
        assert_eq!((nan.pos, nan.size), (None, [7680.0, 4320.0]));
    }

    #[test]
    fn kept_once_it_rests_and_maximized_keeps_the_size_before() {
        let t = web_time::Instant::now();
        let mut k = Keeper::default();
        let a = Kept { pos: Some([10.0, 10.0]), size: [1200.0, 800.0], maximized: false };
        assert_eq!(k.frame(None, t), None);
        assert_eq!(k.frame(Some(a), t), None, "the first frame is what was asked for");
        assert_eq!(k.frame(Some(a), t + Duration::from_secs(5)), None, "nothing changed");
        let b = Kept { size: [1300.0, 820.0], ..a };
        assert_eq!(k.frame(Some(b), t + Duration::from_secs(6)), None, "still being dragged");
        assert_eq!(k.frame(Some(b), t + Duration::from_millis(6300)), None);
        assert_eq!(k.frame(Some(b), t + Duration::from_millis(6700)), Some(b), "at rest");
        assert_eq!(k.frame(Some(b), t + Duration::from_secs(8)), None, "written once");
        let max = Kept { pos: Some([0.0, 0.0]), size: [1920.0, 1040.0], maximized: true };
        k.frame(Some(max), t + Duration::from_secs(9));
        assert_eq!(k.frame(Some(max), t + Duration::from_secs(10)), Some(Kept { maximized: true, ..b }));
    }
}
