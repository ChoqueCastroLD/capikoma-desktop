//! Revisión's problems as places to go: each problem of «Revisar la página» (and each item a page problem names) is a
//! stop; going to one takes the canvas to its item's box with some room, opens the step it's about (Limpieza for what's
//! seen on the clean, Textos for the letters), selects that item's text or clean layer and flashes its box. Anterior and
//! siguiente walk them (Alt+↑ / Alt+↓, never while typing: there they're Capishot's leading), «2 de 7» says where.
//! A fix the review gives as exact calls (no «…» to fill, nothing tried before) is one click: Arreglar runs them as one
//! job. Pure state here; the list is drawn in ui/page_side.rs, the selection made by ui/page.rs with the editor.

use serde_json::Value;

use crate::api::{Problem, Review};
use crate::state::{Cmd, State};

/// What the review says it sees on the clean (review.py CLEAN_SHOWN, a page's drawing taken, what waits for Manga LaMa):
/// those go to Limpieza.
pub const CLEAN_KINDS: [&str; 12] = ["leftover", "stain", "outside", "ghost", "patch", "blur", "lost_art", "text_left", "seam", "tone", "damage", "waiting"];
/// How long the box flashes, and how long a selection waits for its step to open (ms).
pub const FLASH_MS: u64 = 1400;
pub const PICK_MS: u64 = 5000;
/// The room around an item's box, of its size, at least this many raw px.
const ROOM: f64 = 0.6;
const ROOM_MIN: f64 = 80.0;
/// The tools a one-click fix may call: the ones that set texts the review measures, nothing that deletes or spends.
const FIX_TOOLS: [&str; 6] = ["edit_text", "center_in_balloon", "center_on_original", "letter_items", "tag_from_text", "fit"];

/// One stop of the list: the item, whether it's about the clean, and what it is in a few words.
#[derive(Debug, Clone, PartialEq)]
pub struct Stop {
    pub n: u64,
    pub clean: bool,
    /// The problem's kind (a page problem's, for its items).
    pub kind: String,
}

pub fn about_clean(kind: &str) -> bool {
    CLEAN_KINDS.contains(&kind)
}

/// The stops in the list's order: each problem of each item with problems, then each item each page problem names.
pub fn stops(r: &Review) -> Vec<Stop> {
    let mut out = vec![];
    for it in r.items.iter().filter(|i| !i.ok || !i.problems.is_empty()) {
        for p in &it.problems {
            out.push(Stop { n: it.n, clean: about_clean(&p.kind), kind: p.kind.clone() });
        }
        if it.problems.is_empty() {
            out.push(Stop { n: it.n, clean: false, kind: String::new() });
        }
    }
    for p in &r.page {
        for n in &p.items {
            out.push(Stop { n: *n, clean: about_clean(&p.kind), kind: p.kind.clone() });
        }
    }
    out
}

/// The first stop of item `n` about `kind` (an empty kind: its first).
pub fn stop_of(stops: &[Stop], n: u64, kind: &str) -> Option<usize> {
    stops.iter().position(|s| s.n == n && (kind.is_empty() || s.kind == kind))
}

/// A box with room around it: `[x0, y0, x1, y1]` raw px.
pub fn with_room(b: [f64; 4]) -> [f64; 4] {
    let (w, h) = (b[2] - b[0], b[3] - b[1]);
    let (dx, dy) = ((w * ROOM).max(ROOM_MIN), (h * ROOM).max(ROOM_MIN));
    [(b[0] - dx).max(0.0), (b[1] - dy).max(0.0), b[2] + dx, b[3] + dy]
}

/// A fix that is exact calls, one or a few in a row (`edit_text {"n":4,"dx":-12}`, `… then center_in_balloon {"n":4}`):
/// each a known tool with its whole input, nothing left to fill (`…`). -> the calls, or None (a fix to do by hand).
pub fn fix_calls(p: &Problem) -> Option<Vec<Value>> {
    if p.tried.is_some() || p.fix.contains('…') || p.fix.contains("...") {
        return None;
    }
    let mut rest = p.fix.trim();
    let mut calls = vec![];
    loop {
        let (name, after) = rest.split_once(' ')?;
        if !FIX_TOOLS.contains(&name) {
            return None;
        }
        let mut de = serde_json::Deserializer::from_str(after.trim_start()).into_iter::<Value>();
        let input = de.next()?.ok().filter(Value::is_object)?;
        let used = de.byte_offset();
        calls.push(serde_json::json!({"name": name, "input": input}));
        rest = after.trim_start()[used..].trim_start().trim_end_matches('.').trim();
        if rest.is_empty() {
            return Some(calls);
        }
        rest = rest.strip_prefix("then ").or_else(|| rest.strip_prefix(", then ")).or_else(|| rest.strip_prefix("; "))?.trim_start();
    }
}

/// Where the list is going: the stop open, and what the editor still has to do for it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Nav {
    /// The stop open (`2 de 7` is it + 1).
    pub at: Option<usize>,
    /// The item to select once its step is open: (n, about the clean, asked at ms).
    pub pick: Option<(u64, bool, u64)>,
    /// The item's box flashing: (raw px box, until ms).
    pub flash: Option<([f64; 4], u64)>,
}

impl State {
    /// The review's stops now (none while it isn't measured).
    pub fn review_stops(&self) -> Vec<Stop> {
        match &self.pg.review {
            Some(crate::state::Load::Ready(r)) => stops(r),
            _ => vec![],
        }
    }

    /// To stop `i`: its step, the canvas on its item's box with room, its layer to select, the box flashing.
    pub fn review_go(&mut self, i: usize) -> Vec<Cmd> {
        let all = self.review_stops();
        let Some(s) = all.get(i).cloned() else { return vec![] };
        let now = crate::library::now_ms();
        self.pg.review_nav.at = Some(i);
        let step = if s.clean { "clean" } else { "texts" };
        if self.pg.step != step && self.steps().iter().any(|x| x.id == step) {
            self.set_step(step, true);
        }
        let bx = match &self.pg.review {
            Some(crate::state::Load::Ready(r)) => r.items.iter().find(|it| it.n == s.n).and_then(|it| it.bx),
            _ => None,
        };
        if let Some(b) = bx {
            self.follow_manual();
            self.watch.target = Some((self.pg.key.clone(), with_room(b)));
            self.pg.review_nav.flash = Some((b, now + FLASH_MS));
        }
        self.pg.review_nav.pick = Some((s.n, s.clean, now));
        vec![]
    }

    /// Anterior (-1) or siguiente (+1), round the list; from nowhere, the first or the last.
    pub fn review_next(&mut self, d: i32) -> Vec<Cmd> {
        let n = self.review_stops().len();
        if n == 0 {
            return vec![];
        }
        let i = match self.pg.review_nav.at {
            Some(i) => (i as i64 + d as i64).rem_euclid(n as i64) as usize,
            None if d < 0 => n - 1,
            None => 0,
        };
        self.review_go(i)
    }

    /// Arreglar: the fix's exact calls on the page, as one job; the review is measured again after it (the page's
    /// change marks it stale).
    pub fn review_fix(&mut self, calls: Vec<Value>) -> Vec<Cmd> {
        let Some((p, ch, pg)) = crate::pagestate::split_key(&self.pg.key) else { return vec![] };
        self.pg.acting = Some("review-fix".into());
        vec![Cmd::Edit { p, ch, pg, ops: serde_json::json!([{"op": "ai_tools", "calls": calls}]) }]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::ReviewItem;

    fn pr(kind: &str, fix: &str) -> Problem {
        Problem { kind: kind.into(), fix: fix.into(), severity: "blocker".into(), ..Problem::default() }
    }

    fn review() -> Review {
        Review {
            verdict: "no".into(),
            items: vec![
                ReviewItem { n: 1, ok: true, bx: Some([10.0, 10.0, 50.0, 40.0]), ..ReviewItem::default() },
                ReviewItem { n: 3, ok: false, bx: Some([100.0, 200.0, 300.0, 260.0]), problems: vec![pr("onto_art", ""), pr("font", ""), pr("leftover", "")], ..ReviewItem::default() },
                ReviewItem { n: 4, ok: true, bx: Some([400.0, 50.0, 500.0, 90.0]), ..ReviewItem::default() },
                ReviewItem { n: 7, ok: true, bx: Some([400.0, 500.0, 500.0, 590.0]), ..ReviewItem::default() },
            ],
            page: vec![Problem { kind: "unlike".into(), items: vec![4, 7], ..Problem::default() }],
        }
    }

    #[test]
    fn every_problem_and_every_item_a_page_problem_names_is_a_stop() {
        let s = stops(&review());
        assert_eq!(s.iter().map(|x| (x.n, x.clean)).collect::<Vec<_>>(), [(3, false), (3, false), (3, true), (4, false), (7, false)]);
        assert_eq!(stop_of(&s, 3, "leftover"), Some(2));
        assert_eq!(stop_of(&s, 7, ""), Some(4));
        assert_eq!(stop_of(&s, 9, ""), None);
    }

    #[test]
    fn going_to_a_stop_opens_its_step_flies_to_its_box_and_asks_for_its_layer() {
        let mut st = State::default();
        st.pg.key = "w/c1/p001".into();
        st.pg.step = "review".into();
        st.pg.review = Some(crate::state::Load::Ready(review()));
        st.review_go(2);
        assert_eq!(st.pg.step, "clean", "a leftover is seen on the clean: Limpieza");
        let (k, z) = st.watch.target.clone().unwrap();
        assert_eq!(k, "w/c1/p001");
        assert!(z[0] < 100.0 && z[1] < 200.0 && z[2] > 300.0 && z[3] > 260.0, "with room: {z:?}");
        assert_eq!(st.pg.review_nav.pick.map(|p| (p.0, p.1)), Some((3, true)));
        assert!(st.pg.review_nav.flash.is_some());
        st.review_next(1);
        assert_eq!((st.pg.review_nav.at, st.pg.step.as_str()), (Some(3), "texts"), "the letters: Textos");
        st.review_next(1);
        st.review_next(1);
        assert_eq!(st.pg.review_nav.at, Some(0), "round the list");
        st.review_next(-1);
        assert_eq!(st.pg.review_nav.at, Some(4));
    }

    #[test]
    fn only_an_exact_call_is_one_click() {
        let one = fix_calls(&pr("onto", r#"edit_text {"n":4,"dx":-12,"dy":3}"#)).unwrap();
        assert_eq!(one, vec![serde_json::json!({"name": "edit_text", "input": {"n": 4, "dx": -12, "dy": 3}})]);
        let two = fix_calls(&pr("size", r#"edit_text {"n":4,"size":30} then center_in_balloon {"n":4}"#)).unwrap();
        assert_eq!(two.len(), 2);
        assert!(fix_calls(&pr("size", r#"edit_text {"n":4,"size":…} smaller"#)).is_none(), "something to fill");
        assert!(fix_calls(&pr("font", r#"letter_items {"items":[{"n":4,"text":"…"}]}"#)).is_none());
        assert!(fix_calls(&pr("x", "a mano: muévelo")).is_none());
        assert!(fix_calls(&pr("x", r#"remove_clean {"layer":"clean/x"}"#)).is_none(), "not a tool of the texts");
        assert!(fix_calls(&pr("x", r#"edit_text {"n":4,"dx":3} (and look)"#)).is_none(), "words after it: by hand");
        let tried = Problem { tried: Some("ya se probó".into()), ..pr("onto", r#"edit_text {"n":4,"dx":-12}"#) };
        assert!(fix_calls(&tried).is_none(), "Ya se probó: no button, its hint stays");
    }
}
