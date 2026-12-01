//! Pincel IA's strokes as the app shows them: what a person painted stays tinted on the canvas until its pixels change
//! (Capishot's own tint goes with the release; a stroke ended during a run waits in Capishot's queue, its own undo step).
//! Pure: `editor.rs` feeds it.

use serde_json::Value;
use std::collections::VecDeque;

/// A stroke, in the page's px.
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub points: Vec<[f64; 2]>,
    pub size: f32,
}

#[derive(Debug, Default)]
pub struct Strokes {
    /// Being painted.
    live: Option<Mark>,
    /// Capishot has these, in order: running and waiting behind it.
    running: VecDeque<Mark>,
}

impl Strokes {
    pub fn press(&mut self, at: [f64; 2], size: f32) {
        self.live = Some(Mark { points: vec![at], size });
    }

    pub fn moved(&mut self, at: [f64; 2]) {
        if let Some(m) = self.live.as_mut()
            && m.points.last().is_none_or(|p| (p[0] - at[0]).hypot(p[1] - at[1]) >= 1.0)
        {
            m.points.push(at);
        }
    }

    /// Being painted.
    pub fn painting(&self) -> bool {
        self.live.is_some()
    }

    /// The button let go, and whether Capishot took the stroke (else a pan, a pick).
    pub fn release(&mut self, ran: bool) {
        let Some(m) = self.live.take() else { return };
        if ran {
            self.running.push_back(m);
        }
    }

    /// A stroke's job ended: its pixels are on the page, the next one's is running.
    pub fn one_done(&mut self) {
        self.running.pop_front();
    }

    /// No job on the page now, or stopped: nothing is on its way.
    pub fn clear(&mut self) {
        self.running.clear();
    }

    /// Something of it hasn't reached the pixels yet.
    pub fn pending(&self) -> bool {
        !self.running.is_empty()
    }

    /// What the canvas shows tinted (not what is being painted: Capishot tints that one).
    pub fn shown(&self) -> impl Iterator<Item = &Mark> {
        self.running.iter()
    }
}

/// Which of the two ways a removal went, by what Capishot answers: a stroke says its `damage`, a selection its `region`.
pub fn tool_id(result: &Value) -> &'static str {
    if result.get("damage").is_some() { "edit.removeAi.stroke" } else { "edit.removeAi" }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn stroke(s: &mut Strokes, at: f64) {
        s.press([at, 0.0], 30.0);
        s.moved([at + 5.0, 0.0]);
    }

    #[test]
    fn a_stroke_is_one_even_round_band_without_spikes() {
        // (the owner: Pincel IA's strokes showed as odd spiky vectors while they were worked on)
        let m = Mark { points: vec![[0.0, 0.0], [100.0, 0.0], [0.0, 4.0]], size: 20.0 };
        let (rgba, w, _, bbox) = crate::editor::stroke_union(&[&m], eframe::egui::Color32::from_rgba_premultiplied(100, 0, 0, 115)).unwrap();
        let at = |x: f64, y: f64| {
            let (px, py) = ((x - bbox[0]) as usize, (y - bbox[1]) as usize);
            rgba[(py * w + px) * 4 + 3]
        };
        assert_eq!(at(50.0, 0.0), 115, "inside the band");
        assert_eq!(at(-8.0, 0.0), 115, "a round end");
        assert_eq!(at(50.0, 14.0), 0, "outside the band");
        assert_eq!(at(109.0, 2.0), 115, "the turn is round");
        assert_eq!(at(110.6, 3.0), 0, "and has no spike past the brush");
        assert_eq!(*rgba.iter().skip(3).step_by(4).max().unwrap(), 115, "overlaps are no darker");
    }

    #[test]
    fn each_stroke_stays_tinted_until_its_job_ends() {
        let mut s = Strokes::default();
        stroke(&mut s, 0.0);
        assert!(s.painting() && !s.pending());
        s.release(true);
        // (two more while it runs: Capishot's queue has them)
        stroke(&mut s, 10.0);
        s.release(true);
        stroke(&mut s, 20.0);
        s.release(true);
        assert_eq!(s.shown().count(), 3);
        s.one_done();
        assert_eq!(s.shown().next().unwrap().points[0], [10.0, 0.0], "the first is on the page");
        s.clear();
        assert!(!s.pending());
    }

    #[test]
    fn a_press_that_was_no_stroke_leaves_nothing() {
        let mut s = Strokes::default();
        stroke(&mut s, 0.0);
        s.release(false);
        assert!(!s.pending() && !s.painting());
        // (nothing being painted: a release is nobody's)
        s.release(true);
        assert!(!s.pending());
    }

    #[test]
    fn a_stroke_and_a_selection_are_told_apart() {
        assert_eq!(tool_id(&json!({"damage": [1, 2, 3, 4], "ms": 5})), "edit.removeAi.stroke");
        assert_eq!(tool_id(&json!({"region": [1, 2, 3, 4], "ms": 5})), "edit.removeAi");
    }
}
