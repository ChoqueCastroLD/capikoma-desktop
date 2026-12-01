//! The page's panes (web/app.js shownLayers, toggleLayer; capi-stage.js layout): each view turned on has its pane, in
//! tab order, side by side or stacked, each step remembering its own columns. One pane is the active one: Capishot's live canvas is there, the others are the same document drawn
//! at the same camera (panes_view.rs). No drawing here.

use eframe::egui::{Rect, pos2, vec2};

use crate::pagestate::Step;
use crate::state::{Cmd, State};

/// The views a page can show, in tab order, whether this page has them yet or not: no Upscale for a page whose base is
/// the raw itself (it would be the raw twice), unknown until its data is here.
pub fn tabs(real_up: Option<bool>, langs: &[String]) -> Vec<String> {
    let mut v = vec!["raw".to_string()];
    if real_up != Some(false) {
        v.push("up".into());
    }
    v.push("clean".into());
    v.extend(langs.iter().cloned());
    v
}

/// The columns a step starts with: what it works on, next to the raw; Limpieza next to the upscale when the page has one. (The
/// person's own choice for the step, once made, is kept: `pane_columns`.)
pub fn step_columns(s: &Step, real_up: bool, langs: &[String]) -> Vec<String> {
    let raw = "raw".to_string();
    match s.id.as_str() {
        "base" if real_up => vec![raw, "up".into()],
        "base" => vec![raw],
        "clean" if real_up => vec!["up".into(), "clean".into()],
        "clean" => vec![raw, "clean".into()],
        _ => match &s.lang {
            Some(l) => vec![raw, l.clone()],
            None => std::iter::once(raw).chain(langs.iter().cloned()).collect(),
        },
    }
}

/// The views a page can show now. Limpia and each language always can: with no cleaning yet Limpia is the base, ready
/// to be cleaned; with no texts yet a language is the cleaning, ready for its first text. Only an upscale can be missing.
pub fn available(real_up: Option<bool>, langs: &[String]) -> Vec<String> {
    let mut v = vec!["raw".to_string()];
    if real_up == Some(true) {
        v.push("up".into());
    }
    v.push("clean".into());
    v.extend(langs.iter().cloned());
    v
}

/// The pane a step works in, when it's on; else the last one on.
pub fn step_pane(s: &Step, base: &str, shown: &[String]) -> Option<String> {
    let want = match s.id.as_str() {
        "base" => "up",
        "clean" => "clean",
        "review" => base,
        _ => s.lang.as_deref().unwrap_or(base),
    };
    if s.id == "base" && !shown.iter().any(|v| v == want) {
        return shown.iter().find(|v| *v == "raw").or(shown.last()).cloned();
    }
    shown.iter().find(|v| *v == want).or(shown.last()).cloned()
}

/// What stands in when none of the views turned on exists on this page: the best the page has.
pub fn best_view(langs: &[String], exists: &[String]) -> String {
    langs.iter().map(String::as_str).chain(["up", "clean", "raw"]).find(|l| exists.iter().any(|e| e == l)).unwrap_or("raw").to_string()
}

/// The panes on screen: the views turned on, in tab order. One this page doesn't have keeps its pane (with a note), so
/// the layout doesn't jump while paging; only when none exists does the best available one stand in.
pub fn shown(on: &[String], tabs: &[String], langs: &[String], exists: &[String]) -> Vec<String> {
    let v: Vec<String> = tabs.iter().filter(|t| on.contains(t)).cloned().collect();
    if v.iter().any(|l| exists.contains(l)) { v } else { vec![best_view(langs, exists)] }
}

/// Clicking view `l`: `solo` (Shift+click, a double click) shows only it; else it goes on or off, at least one stays.
/// -> the columns now, None when nothing changes.
pub fn toggled(shown: &[String], l: &str, solo: bool) -> Option<Vec<String>> {
    if solo {
        return (shown != [l]).then(|| vec![l.to_string()]);
    }
    if shown.iter().any(|v| v == l) {
        return (shown.len() > 1).then(|| shown.iter().filter(|v| *v != l).cloned().collect());
    }
    Some(shown.iter().map(String::as_str).chain([l]).map(str::to_string).collect())
}

/// The pane that takes the edits: the one wanted while it's on and exists, else the last one on that exists.
pub fn active(want: &str, shown: &[String], exists: &[String]) -> String {
    let there = |v: &String| exists.contains(v);
    shown
        .iter()
        .find(|v| *v == want && there(v))
        .or_else(|| shown.iter().rev().find(|v| there(v)))
        .or(shown.first())
        .cloned()
        .unwrap_or_else(|| "raw".to_string())
}

/// The panes' rects in `area`, side by side or stacked, each the same size, on whole points.
pub fn rects(area: Rect, n: usize, stacked: bool) -> Vec<Rect> {
    let n = n.max(1);
    (0..n)
        .map(|i| {
            let cut = |from: f32, len: f32, i: usize| (from + len * i as f32 / n as f32).round();
            if stacked {
                Rect::from_min_max(pos2(area.left(), cut(area.top(), area.height(), i)), pos2(area.right(), cut(area.top(), area.height(), i + 1)))
            } else {
                Rect::from_min_max(pos2(cut(area.left(), area.width(), i), area.top()), pos2(cut(area.left(), area.width(), i + 1), area.bottom()))
            }
        })
        .collect()
}

/// Capishot's rulers' width (its canvas starts past them, with one pane).
pub const RULER: f32 = 16.0;

/// The rect Capishot's canvas will draw in, in pane `pane`: past its rulers, shown with one pane alone.
pub fn canvas_rect(pane: Rect, rulers: bool) -> Rect {
    if rulers { Rect::from_min_max(pane.min + vec2(RULER, RULER), pane.max) } else { pane }
}

/// Capishot's Fit (view_xform.rs fit_view): device pixels per pixel of a document of `size` in a canvas of `area` points,
/// never past 100%. A page's picture stands where its document will, so nothing moves when it takes over.
pub fn fit_zoom(size: [f32; 2], area: eframe::egui::Vec2, ppp: f32) -> f32 {
    (((area.x - 40.0) / size[0].max(1.0)).min((area.y - 40.0) / size[1].max(1.0)) * ppp).min(1.0)
}

/// The camera that keeps document point `at` under screen offset `from_center` (points from the canvas's centre) at
/// `zoom` (device pixels per document pixel), in a view turned `rotation` degrees.
pub fn center_keeping(at: [f64; 2], from_center: eframe::egui::Vec2, zoom: f32, rotation: f32, ppp: f32) -> [f32; 2] {
    let d = unrotated(from_center, rotation) * (ppp / zoom);
    [at[0] as f32 - d.x, at[1] as f32 - d.y]
}

/// A screen offset as document axes, in a view turned `rotation` degrees.
pub fn unrotated(v: eframe::egui::Vec2, rotation: f32) -> eframe::egui::Vec2 {
    let (s, c) = (-rotation).to_radians().sin_cos();
    vec2(v.x * c - v.y * s, v.x * s + v.y * c)
}

impl State {
    fn real_up(&self) -> Option<bool> {
        self.pg.data.ready().map(|d| d.real_up())
    }

    /// The bar's views, in order.
    pub fn pane_tabs(&self) -> Vec<String> {
        tabs(self.real_up(), &self.langs().1)
    }

    /// The panes on screen, given the views this page has.
    pub fn panes_shown(&self, exists: &[String]) -> Vec<String> {
        shown(&self.nav.columns, &self.pane_tabs(), &self.langs().1, exists)
    }

    /// The step's columns: the person's for it, else what it starts with. Before the page's data the ones on screen stay
    /// when the step has none of its own: nothing jumps.
    pub fn pick_columns(&mut self, s: &Step) {
        let tabs = self.pane_tabs();
        if let Some(c) =
            self.prefs.pane_columns.get(&s.id).map(|c| c.iter().filter(|v| tabs.contains(v)).cloned().collect::<Vec<_>>()).filter(|c| !c.is_empty())
        {
            self.nav.columns = c;
        } else if let Some(up) = self.real_up() {
            self.nav.columns = step_columns(s, up, &self.langs().1);
        }
    }

    /// The step keeps the columns chosen, across pages and runs. (A page without an upscale doesn't take it away from
    /// the choice: the next page that has one shows it.)
    fn keep_columns(&mut self) -> Vec<Cmd> {
        let step = self.step().id;
        let up = self.real_up() == Some(false) && self.prefs.pane_columns.get(&step).is_some_and(|c| c.iter().any(|v| v == "up"));
        let mut c = self.nav.columns.clone();
        if up {
            c.insert(1.min(c.len()), "up".into());
        }
        self.prefs.pane_columns.insert(step, c);
        vec![Cmd::KeepPrefs]
    }

    /// A click on a view's button (`solo`: Shift+click or a double click).
    pub fn toggle_pane(&mut self, l: &str, solo: bool, exists: &[String]) -> Vec<Cmd> {
        let Some(c) = toggled(&self.panes_shown(exists), l, solo) else { return vec![] };
        self.nav.columns = c;
        self.keep_columns()
    }

    /// Lado a lado or Apilado.
    pub fn toggle_stacked(&mut self) -> Vec<Cmd> {
        self.prefs.panes_stacked = !self.prefs.panes_stacked;
        vec![Cmd::KeepPrefs]
    }

    /// A tool that acts on view `v` (Limpia, a language) was taken: its pane is on and active, whichever was clicked last.
    pub fn work_in_pane(&mut self, v: &str, exists: &[String]) -> Vec<Cmd> {
        self.nav.layer = v.to_string();
        let shown = self.panes_shown(exists);
        if shown.iter().any(|x| x == v) {
            return vec![];
        }
        self.nav.columns = toggled(&shown, v, false).unwrap_or(shown);
        self.keep_columns()
    }

    /// The step's columns and the pane it works in.
    pub(crate) fn step_panes(&mut self, s: &Step) {
        self.pick_columns(s);
        let (b, l) = self.langs();
        let shown = self.panes_shown(&available(self.real_up(), &l));
        if let Some(v) = step_pane(s, &b, &shown) {
            self.nav.layer = v;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pagestate::steps;

    fn v(l: &[&str]) -> Vec<String> {
        l.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn each_step_has_its_columns() {
        let langs = v(&["es", "en"]);
        let all = steps("es", &langs);
        let cols = |id: &str, up: bool| step_columns(all.iter().find(|s| s.id == id).unwrap(), up, &langs);
        assert_eq!(cols("base", true), ["raw", "up"]);
        assert_eq!(cols("base", false), ["raw"]);
        // (Limpieza beside the upscale, the raw only with none; the rest beside the raw; Limpia stays off on Textos)
        assert_eq!(cols("clean", true), ["up", "clean"]);
        assert_eq!(cols("clean", false), ["raw", "clean"]);
        for up in [true, false] {
            assert_eq!(cols("texts", up), ["raw", "es"]);
            assert_eq!(cols("tr:en", up), ["raw", "en"]);
            assert_eq!(cols("review", up), ["raw", "es", "en"]);
        }
    }

    #[test]
    fn each_step_works_in_its_pane() {
        let langs = v(&["es", "en"]);
        let all = steps("es", &langs);
        let pane = |id: &str, sh: &[&str]| step_pane(all.iter().find(|s| s.id == id).unwrap(), "es", &v(sh));
        assert_eq!(pane("base", &["raw", "up"]).as_deref(), Some("up"));
        assert_eq!(pane("base", &["raw"]).as_deref(), Some("raw"));
        assert_eq!(pane("clean", &["up", "clean"]).as_deref(), Some("clean"));
        assert_eq!(pane("texts", &["up", "es"]).as_deref(), Some("es"));
        assert_eq!(pane("tr:en", &["es", "en"]).as_deref(), Some("en"));
        assert_eq!(pane("review", &["up", "es", "en"]).as_deref(), Some("es"));
        // (Fijas without the step's view: the last one)
        assert_eq!(pane("clean", &["raw", "es"]).as_deref(), Some("es"));
    }

    #[test]
    fn the_tabs_and_the_order() {
        let langs = v(&["es", "en"]);
        assert_eq!(tabs(Some(true), &langs), ["raw", "up", "clean", "es", "en"]);
        assert_eq!(tabs(Some(false), &langs), ["raw", "clean", "es", "en"]);
        assert_eq!(tabs(None, &langs), ["raw", "up", "clean", "es", "en"]);
        // (in tab order, whatever order they were turned on)
        let t = tabs(Some(true), &langs);
        assert_eq!(shown(&v(&["es", "raw"]), &t, &langs, &t), ["raw", "es"]);
    }

    #[test]
    fn toggle_and_solo() {
        let sh = v(&["raw", "clean"]);
        assert_eq!(toggled(&sh, "es", false).unwrap(), ["raw", "clean", "es"]);
        assert_eq!(toggled(&sh, "clean", false).unwrap(), ["raw"]);
        assert_eq!(toggled(&sh, "clean", true).unwrap(), ["clean"]);
        assert_eq!(toggled(&sh, "es", true).unwrap(), ["es"]);
        // (at least one stays; solo on the only one changes nothing)
        assert_eq!(toggled(&v(&["raw"]), "raw", false), None);
        assert_eq!(toggled(&v(&["raw"]), "raw", true), None);
    }

    #[test]
    fn a_missing_view_keeps_its_pane() {
        let langs = v(&["es", "en"]);
        let t = tabs(Some(false), &langs);
        let exists = v(&["raw", "clean"]);
        // (the pane stays while one of them exists)
        assert_eq!(shown(&v(&["raw", "es"]), &t, &langs, &exists), ["raw", "es"]);
        // (none exists: the best available stands in)
        assert_eq!(shown(&v(&["es", "en"]), &t, &langs, &exists), ["clean"]);
        assert_eq!(shown(&v(&["es"]), &t, &langs, &v(&["raw"])), ["raw"]);
        assert_eq!(shown(&v(&["clean"]), &t, &langs, &v(&["raw", "en"])), ["en"]);
    }

    #[test]
    fn the_active_pane() {
        let exists = v(&["raw", "clean"]);
        assert_eq!(active("raw", &v(&["raw", "clean"]), &exists), "raw");
        // (off, or missing here: the last one that exists)
        assert_eq!(active("es", &v(&["raw", "clean"]), &exists), "clean");
        assert_eq!(active("es", &v(&["raw", "es"]), &exists), "raw");
    }

    #[test]
    fn the_rects_share_the_area_exactly() {
        let area = Rect::from_min_size(pos2(10.0, 20.0), vec2(1000.0, 601.0));
        let col = rects(area, 3, false);
        assert_eq!((col[0].left(), col[2].right()), (10.0, 1010.0));
        assert_eq!(col[0].right(), col[1].left());
        assert_eq!((col[1].top(), col[1].bottom()), (20.0, 621.0));
        let row = rects(area, 2, true);
        assert_eq!((row[0].top(), row[1].bottom()), (20.0, 621.0));
        assert_eq!(row[0].bottom(), row[1].top());
        assert_eq!(row[1].left(), 10.0);
    }

    #[test]
    fn the_fit_is_capishots() {
        let (size, area) = ([3450.0, 4950.0], vec2(640.0, 840.0));
        assert!((fit_zoom(size, area, 1.0) - 800.0 / 4950.0).abs() < 1e-6);
        assert!((fit_zoom(size, area, 2.0) - 1600.0 / 4950.0).abs() < 1e-6, "in device pixels");
        assert_eq!(fit_zoom([100.0, 100.0], vec2(2000.0, 2000.0), 1.0), 1.0, "never past 100%");
        let r = Rect::from_min_size(pos2(10.0, 20.0), vec2(500.0, 400.0));
        assert_eq!(canvas_rect(r, false), r);
        assert_eq!(canvas_rect(r, true), Rect::from_min_size(pos2(26.0, 36.0), vec2(484.0, 384.0)));
    }

    #[test]
    fn the_camera_keeps_the_point() {
        // no rotation: 200 points right of the centre at zoom 0.5 on a 1x screen is 400 document pixels
        let c = center_keeping([1000.0, 500.0], vec2(200.0, 0.0), 0.5, 0.0, 1.0);
        assert_eq!(c, [600.0, 500.0]);
        // a quarter turn clockwise: screen right is document up
        let c = center_keeping([1000.0, 500.0], vec2(200.0, 0.0), 0.5, 90.0, 1.0);
        assert!((c[0] - 1000.0).abs() < 1e-2 && (c[1] - 900.0).abs() < 1e-2, "{c:?}");
    }

    fn state_on_a_page() -> State {
        let mut s = State::default();
        s.nav.work = Some("w".into());
        s.pg.step = "clean".into();
        s
    }

    #[test]
    fn each_step_remembers_its_columns() {
        let mut s = state_on_a_page();
        s.nav.columns = v(&["raw"]);
        let exists = v(&["raw", "clean"]);
        assert_eq!(s.toggle_pane("clean", false, &exists), vec![Cmd::KeepPrefs]);
        assert_eq!(s.prefs.pane_columns["clean"], ["raw", "clean"]);
        let all = s.steps();
        let clean = all.iter().find(|x| x.id == "clean").unwrap();
        s.nav.columns = vec![];
        s.pick_columns(clean);
        assert_eq!(s.nav.columns, ["raw", "clean"], "the step's come back");
        // (another step isn't touched by it)
        assert!(!s.prefs.pane_columns.contains_key("base"));
    }

    #[test]
    fn what_a_page_can_show() {
        let langs = v(&["es"]);
        // (Limpia and the language always: nothing to wait for; an upscale only when it's there)
        assert_eq!(available(Some(false), &langs), ["raw", "clean", "es"]);
        assert_eq!(available(None, &langs), ["raw", "clean", "es"]);
        assert_eq!(available(Some(true), &langs), ["raw", "up", "clean", "es"]);
    }

    #[test]
    fn a_tool_brings_its_pane() {
        let mut s = state_on_a_page();
        s.nav.columns = v(&["raw"]);
        s.nav.layer = "raw".into();
        let exists = v(&["raw", "clean"]);
        s.work_in_pane("clean", &exists);
        assert_eq!(s.nav.columns, ["raw", "clean"]);
        assert_eq!(s.nav.layer, "clean");
        s.nav.layer = "raw".into();
        s.work_in_pane("clean", &exists);
        assert_eq!((s.nav.columns.len(), s.nav.layer.as_str()), (2, "clean"), "already on: only active");
    }
}
