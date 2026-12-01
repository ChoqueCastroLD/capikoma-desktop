//! Seleccionar on the canvas: Capishot's Move drags the text (`MoveTarget::Layer`, as the panel asks), and this says which
//! text a press takes and draws the rest over it by its commands: a handle turns the text (`type.edit transform`), resizes
//! its box or ellipse (the letters reflow, the size stays), moves, adds or removes the points of its free contour. Each drag
//! is one Ctrl+Z; the ops go by themselves when it's let go (`Editor::send_texts`).

use capishot_host::ExecOptions;
use capishot_host::view::CanvasTransform;
use eframe::egui::{self, Color32, CornerRadius, Stroke, Vec2};
use serde_json::{Value, json};

use crate::editor::{Editor, Snap, TextTool};
use crate::text_edit::{TextForm, in_area};
use crate::textshape::{self, BOX_HANDLES, Knot};
use crate::textstyle;
use crate::theme;

/// Sides of a square handle, of a contour's point and its midpoints (the screen's), how far above its box the turning one.
const HANDLE: f32 = 8.0;
const POINT: f32 = 9.0;
const MIDDLE: f32 = 7.0;
const TURN_GAP: f32 = 22.0;
/// The smallest box or ellipse a drag leaves.
const MIN_SIDE: f64 = 8.0;

/// What a drag holds.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Held {
    Turn,
    Side(usize),
    Point(usize),
}

/// The drag under way: the text as it started, from where, its Ctrl+Z.
#[derive(Clone, Debug)]
pub struct Grip {
    id: u64,
    held: Held,
    from: Snap,
    start: [f64; 2],
    step: String,
    /// The text as the drag has it now (the panel's copy waits until it's let go): what's drawn.
    shown: Option<Snap>,
}

/// A box being drawn from nothing to choose the texts in it.
#[derive(Clone, Copy, Debug)]
pub struct Marquee {
    from: [f64; 2],
    to: [f64; 2],
    add: bool,
    camera: Option<capishot_host::view::Camera>,
}

/// The canvas's scrollbars say here that the pointer is on them (Capishot, `canvas.rs` over_bars).
fn on_bars_id(idx: usize) -> egui::Id {
    egui::Id::unique(("pc-canvas-bars-hover", idx))
}

/// A text's box in its own space `[x0, y0, x1, y1]`: its box, its contour's, or around its letters.
/// What a point text's letters depend on: its words and what its runs and paragraphs say of their size and shape. Any new
/// size, font or spacing reads them again.
fn letters_key(s: &Snap) -> String {
    use std::fmt::Write;
    let mut k = s.text.clone();
    for r in s.runs.iter().chain(&s.paras) {
        let _ = write!(k, "\n{} {}", r.start, r.end);
        for (name, v) in r.keys.iter().filter(|(name, _)| name.as_str() != "color") {
            let _ = write!(k, " {name}={v}");
        }
    }
    k
}

fn frame_of(s: &Snap, letters: Option<[f64; 4]>) -> [f64; 4] {
    if let Some([x, y, w, h]) = s.shape {
        return [x, y, x + w, y + h];
    }
    let Some(to) = textshape::to_text(s.transform) else { return [0.0; 4] };
    if let Some(k) = &s.area {
        let in_text: Vec<Knot> = k.iter().map(|x| x.map(&to)).collect();
        return textshape::bbox(&in_text);
    }
    // (turned, its bounds on the page are a box around a box: what it was laid out to)
    if let Some(l) = letters {
        return l;
    }
    let [x, y, w, h] = s.bounds;
    let mut t = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    for p in [[x, y], [x + w, y], [x + w, y + h], [x, y + h]] {
        let q = to(p);
        t = [t[0].min(q[0]), t[1].min(q[1]), t[2].max(q[0]), t[3].max(q[1])];
    }
    t
}

/// A place the press may take the text by: what its letters cover and its frame, on the page.
fn place_of(s: &Snap) -> [f64; 4] {
    let f = frame_of(s, None);
    let (mut x0, mut y0, mut x1, mut y1) = (s.bounds[0], s.bounds[1], s.bounds[0] + s.bounds[2], s.bounds[1] + s.bounds[3]);
    for p in [[f[0], f[1]], [f[2], f[1]], [f[2], f[3]], [f[0], f[3]]] {
        let q = textshape::to_doc(s.transform, p);
        (x0, y0, x1, y1) = (x0.min(q[0]), y0.min(q[1]), x1.max(q[0]), y1.max(q[1]));
    }
    [x0, y0, x1 - x0, y1 - y0]
}

impl Editor {
    fn select_in_hand(&self) -> bool {
        self.text_tool() == Some(TextTool::Select) && !self.full() && self.paste.is_none() && !self.perspective_open()
    }

    /// The text of the panel's language under document point `at`, the smallest.
    fn select_under(&self, at: [f64; 2]) -> Option<u64> {
        let o = self.open.as_ref()?;
        let pre = format!("lang_{}/", self.panel.lang.as_deref()?);
        let places: Vec<(u64, [f64; 4])> = o.texts.iter().filter(|(_, s)| s.path.starts_with(&pre)).map(|(id, s)| (*id, place_of(s))).collect();
        textstyle::under(places.iter().map(|(id, b)| (*id, b)), at)
    }

    /// Before the canvas sees a press: the text under it selected (Shift: added), even under the group's other layers, so
    /// Capishot's Move drags that one; on nothing, none.
    pub(crate) fn select_press(&mut self, ui: &egui::Ui, rect: egui::Rect) {
        self.keep_words(ui, rect);
        // (the hand lent to a press on nothing goes back when it's let go)
        if self.panel.parked && !ui.input(|i| i.pointer.primary_down()) {
            self.panel.parked = false;
            if let Err(e) = self.cap.host.set_tool(TextTool::Select.tool()) {
                log::warn!("Seleccionar: {e}");
            }
        }
        // (Capishot completo's Move is Photoshop's; here the press says which)
        let auto = self.full() || self.text_tool() != Some(TextTool::Select);
        self.cap.view.app_mut().ui.tool_options.move_auto_select = auto;
        // (the wheel over a handle is the page's, as over the scrollbars)
        let handles = if self.select_in_hand() { self.panel.handle_rects.clone() } else { vec![] };
        self.cap.view.options_mut().wheel_over = handles;
        if !self.select_in_hand() {
            return;
        }
        let Some(at) = ui.ctx().pointer_hover_pos().filter(|p| rect.contains(*p)) else { return };
        let idx = self.cap.host.session().active_index().unwrap_or(0);
        let on_handle = self.panel.handle_rects.iter().any(|r| r.contains(at));
        let on_bars = ui.ctx().data(|d| d.get_temp::<bool>(on_bars_id(idx))).unwrap_or(false);
        if !ui.input(|i| i.pointer.primary_pressed()) || on_handle || on_bars || ui.input(|i| i.key_down(egui::Key::Space)) {
            return;
        }
        // (a press on what's over the canvas is that thing's)
        if ui.ctx().layer_id_at(at).is_some_and(|l| l.order != egui::Order::Background && l != ui.layer_id()) {
            return;
        }
        let (Some(t), Some(lang)) = (self.xform, self.panel.lang.clone()) else { return };
        let (add, toggle) = ui.input(|i| (i.modifiers.shift, i.modifiers.command || i.modifiers.ctrl));
        let doc = t.to_doc(at);
        match self.select_under(doc) {
            Some(id) if toggle => {
                self.toggle_in_selection(id, &lang);
                // (Capishot's Move with Ctrl would take the one under it alone, its hand would zoom: the hand, the view kept)
                let camera = self.shown().and_then(|d| self.cap.view.camera(d));
                self.panel.marquee = Some(Marquee { from: doc, to: doc, add: true, camera });
                self.park_hand();
            }
            Some(id) if add => self.add_to_selection(id),
            // (in the selection already: all of it moves)
            Some(id) if self.selected_texts(&lang).contains(&id) => {}
            Some(id) => self.select_text(id),
            None => {
                if !add && !toggle {
                    self.deselect_text(&lang);
                }
                // (a drag from nothing draws a box: the texts inside it are chosen; the view stays where it was)
                let camera = self.shown().and_then(|d| self.cap.view.camera(d));
                self.panel.marquee = Some(Marquee { from: doc, to: doc, add: add || toggle, camera });
                self.park_hand();
            }
        }
    }

    /// Ctrl+clic: the text in the selection or out of it.
    fn toggle_in_selection(&mut self, id: u64, lang: &str) {
        let Some(page) = self.page_doc() else { return };
        let ids = self.selected_texts(lang);
        if ids == [id] {
            self.deselect_text(lang);
            return;
        }
        if let Err(e) = self.cap.host.execute_with("layer.select", json!({"layer": id, "mode": "toggle"}), ExecOptions::silent(page)) {
            log::warn!("selecting a text: {e}");
        }
    }

    /// The box drawn from nothing: drawn while it's held (the hand lent for it doesn't move the view), its texts chosen when
    /// it's let go (each whose middle is inside; with Mayús or Ctrl, added to what was chosen).
    fn marquee_tick(&mut self, ui: &egui::Ui, rect: egui::Rect) {
        let Some(mut m) = self.panel.marquee else { return };
        let Some(t) = self.xform else { return };
        if let (Some(d), Some(c)) = (self.shown(), m.camera) {
            self.cap.view.set_camera(d, capishot_host::view::CameraChange::Set { zoom: Some(c.zoom), center: Some(c.center), rotation: None });
        }
        if let Some(p) = ui.ctx().pointer_latest_pos() {
            m.to = t.to_doc(p);
        }
        if ui.input(|i| i.pointer.primary_down()) {
            self.panel.marquee = Some(m);
            let r = egui::Rect::from_two_pos(t.to_screen(m.from), t.to_screen(m.to));
            if r.width() > 2.0 || r.height() > 2.0 {
                let accent = theme::accent();
                let painter = ui.painter_at(rect);
                painter.rect_filled(r, 0.0, accent.gamma_multiply(0.08));
                painter.rect_stroke(r, 0.0, Stroke::new(1.0, accent), egui::StrokeKind::Inside);
            }
            return;
        }
        self.panel.marquee = None;
        let (x0, y0, x1, y1) = (m.from[0].min(m.to[0]), m.from[1].min(m.to[1]), m.from[0].max(m.to[0]), m.from[1].max(m.to[1]));
        // (a click on nothing: nothing chosen, as it was)
        let drawn = egui::Rect::from_two_pos(t.to_screen(m.from), t.to_screen(m.to));
        if drawn.width() < 4.0 && drawn.height() < 4.0 {
            return;
        }
        let Some(lang) = self.panel.lang.clone() else { return };
        let ids = self.texts_in_box([x0, y0, x1, y1], &lang);
        if !m.add && let Some(first) = ids.first() {
            self.select_text(*first);
        }
        let had = self.selected_texts(&lang);
        for id in ids.iter().filter(|id| !had.contains(id)) {
            self.add_to_selection(*id);
        }
    }

    /// The texts of `lang` whose middle is in box `[x0, y0, x1, y1]` of the page, from the top.
    pub fn texts_in_box(&self, b: [f64; 4], lang: &str) -> Vec<u64> {
        let Some(o) = self.open.as_ref() else { return vec![] };
        let pre = format!("lang_{lang}/");
        let mut v: Vec<(u64, [f64; 4])> = o.texts.iter().filter(|(_, s)| s.path.starts_with(&pre)).map(|(id, s)| (*id, place_of(s))).collect();
        v.retain(|(_, p)| {
            let c = [p[0] + p[2] / 2.0, p[1] + p[3] / 2.0];
            c[0] >= b[0] && c[0] <= b[2] && c[1] >= b[1] && c[1] <= b[3]
        });
        v.sort_by(|a, b| a.1[1].total_cmp(&b.1[1]).then(a.1[0].total_cmp(&b.1[0])));
        v.into_iter().map(|(id, _)| id).collect()
    }

    /// A press on nothing: for its length the hand has the canvas (Capishot's Move would drag the language's group).
    fn park_hand(&mut self) {
        match self.cap.host.set_tool("hand") {
            Ok(()) => self.panel.parked = true,
            Err(e) => log::warn!("Seleccionar: {e}"),
        }
    }

    /// A text's frame on the page, turned with it, as every pane marks it: its corners; its perspective's when it has one.
    /// One of Seleccionar's handles is being dragged (its turn, a side, a point).
    pub fn grip_held(&self) -> bool {
        self.panel.grip.is_some()
    }

    pub fn text_quad(&self, id: u64) -> Option<[[f64; 2]; 4]> {
        let s = self.panel.grip.as_ref().filter(|g| g.id == id).and_then(|g| g.shown.as_ref()).or_else(|| self.open.as_ref()?.texts.get(&id))?;
        if let Some(q) = s.quad {
            return Some(q);
        }
        let f = frame_of(s, self.letters_of(id, s));
        Some([[f[0], f[1]], [f[2], f[1]], [f[2], f[3]], [f[0], f[3]]].map(|p| textshape::to_doc(s.transform, p)))
    }

    fn letters_of(&self, id: u64, s: &Snap) -> Option<[f64; 4]> {
        self.panel.letters.as_ref().filter(|(i, k, _)| *i == id && *k == letters_key(s)).map(|(_, _, l)| *l)
    }

    /// Each frame: a turned point text's letters in its own space, read once for each layout it has (`type.info` lays it
    /// out). An upright one's bounds are its frame. Not with something undone: the command would take its redo away.
    pub(crate) fn letters_tick(&mut self, lang: &str) {
        let Some(id) = self.active_text(lang) else { return };
        let Some(s) = self.open.as_ref().and_then(|o| o.texts.get(&id)).cloned() else { return };
        if s.form() != TextForm::Point || textshape::angle_of(s.transform).abs() < 0.01 || self.letters_of(id, &s).is_some() || self.has_undone() {
            return;
        }
        let Some(page) = self.open.as_ref().map(|o| o.page) else { return };
        let Ok(i) = self.cap.host.execute_with("type.info", json!({"layer": id}), ExecOptions::silent(page)) else { return };
        let Some(lines) = i["lines"].as_array().filter(|l| !l.is_empty()) else { return };
        let v = |l: &Value, k: &str| l[k].as_f64().unwrap_or(0.0);
        let (mut x0, mut x1) = (f64::MAX, f64::MIN);
        for l in lines {
            x0 = x0.min(v(l, "x0"));
            x1 = x1.max(v(l, "x1"));
        }
        let (a, b) = (&lines[0], &lines[lines.len() - 1]);
        self.panel.letters = Some((id, letters_key(&s), [x0, v(a, "baseline") - v(a, "ascent"), x1, v(b, "baseline") + v(b, "descent")]));
    }

    /// Whether the text is slanted or stretched (its frame a trapezoid): Volver a 0° squares it again.
    pub fn text_slanted(&self, id: u64) -> bool {
        self.open.as_ref().and_then(|o| o.texts.get(&id)).is_some_and(|s| s.quad.is_none() && textshape::slanted(s.transform))
    }

    /// The selected text's angle, for its field.
    pub fn text_angle(&self, id: u64) -> Option<f64> {
        let s = self.panel.grip.as_ref().filter(|g| g.id == id).and_then(|g| g.shown.as_ref()).or_else(|| self.open.as_ref()?.texts.get(&id))?;
        (s.quad.is_none()).then(|| textshape::angle_of(s.transform))
    }

    /// The text turned to `degrees` about its frame's middle; a press or an Enter's changes are one Ctrl+Z.
    pub fn set_text_angle(&mut self, id: u64, degrees: f64) -> Result<(), String> {
        let Some(page) = self.open.as_ref().map(|o| o.page) else { return Ok(()) };
        let Some(s) = self.open.as_ref().and_then(|o| o.texts.get(&id)).cloned() else { return Ok(()) };
        let f = frame_of(&s, self.letters_of(id, &s));
        let c = textshape::to_doc(s.transform, [(f[0] + f[2]) / 2.0, (f[1] + f[3]) / 2.0]);
        let a = (degrees - textshape::angle_of(s.transform)).to_radians();
        // (back to 0° on a slanted text: upright and square again, a trapezoid back to a rectangle)
        let m = if degrees.abs() < 0.005 && textshape::slanted(s.transform) { textshape::upright(s.transform, c) } else { textshape::turned(s.transform, c, a) };
        let q = json!({"layer": id, "transform": m, "coalesce": self.panel.step_key("turn", id)});
        self.cap.host.execute_with("type.edit", q, ExecOptions::on(page)).map(|_| ()).map_err(|e| e.to_string())
    }

    /// Seleccionar's texts when several are chosen, for the bar that turns and lines them up (none in perspective): none while
    /// something else has the canvas.
    pub fn select_several(&self, lang: &str) -> Vec<u64> {
        if !self.select_in_hand() || self.typing() || self.open.as_ref().is_none_or(|o| o.view != lang) {
            return vec![];
        }
        let ids = self.selected_texts(lang);
        if ids.len() < 2 || ids.iter().any(|id| self.text_angle(*id).is_none()) {
            return vec![];
        }
        ids
    }

    /// The box around texts `ids` on the page `[x0, y0, x1, y1]`, by their frames as drawn.
    pub fn texts_box(&self, ids: &[u64]) -> Option<[f64; 4]> {
        let mut b = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
        for id in ids {
            for p in self.text_quad(*id)? {
                b = [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])];
            }
        }
        (b[0] <= b[2]).then_some(b)
    }

    /// Several texts turned together about the middle of their box, the first to `degrees`; one Ctrl+Z.
    pub fn turn_texts(&mut self, ids: &[u64], degrees: f64) -> Result<(), String> {
        let (Some(page), Some(first)) = (self.open.as_ref().map(|o| o.page), ids.first().copied()) else { return Ok(()) };
        let (Some(b), Some(now)) = (self.texts_box(ids), self.text_angle(first)) else { return Ok(()) };
        let c = [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0];
        let a = (degrees - now).to_radians();
        let key = self.panel.step_key("turn", first);
        for id in ids {
            let Some(s) = self.open.as_ref().and_then(|o| o.texts.get(id)).cloned() else { continue };
            let q = json!({"layer": id, "transform": textshape::turned(s.transform, c, a), "coalesce": key});
            self.cap.host.execute_with("type.edit", q, ExecOptions::on(page)).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// Several texts lined up to their box's side `how` (`left`, `center`, `right`, `top`, `middle`, `bottom`); one Ctrl+Z.
    pub fn align_texts(&mut self, ids: &[u64], how: &str) -> Result<(), String> {
        let Some(page) = self.open.as_ref().map(|o| o.page) else { return Ok(()) };
        let Some(all) = self.texts_box(ids) else { return Ok(()) };
        self.panel.shape_n += 1;
        let key = format!("panel-align-{}", self.panel.shape_n);
        for id in ids {
            let Some(b) = self.texts_box(&[*id]) else { continue };
            let (dx, dy) = match how {
                "left" => (all[0] - b[0], 0.0),
                "center" => ((all[0] + all[2] - b[0] - b[2]) / 2.0, 0.0),
                "right" => (all[2] - b[2], 0.0),
                "top" => (0.0, all[1] - b[1]),
                "middle" => (0.0, (all[1] + all[3] - b[1] - b[3]) / 2.0),
                _ => (0.0, all[3] - b[3]),
            };
            let (dx, dy) = (dx.round(), dy.round());
            if dx == 0.0 && dy == 0.0 {
                continue;
            }
            let q = json!({"layer": id, "move": [dx as i64, dy as i64], "coalesce": key});
            self.cap.host.execute_with("type.edit", q, ExecOptions::on(page)).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// Seleccionar's one text, for the bar with its angle: none while something else has the canvas.
    pub fn select_one(&self, lang: &str) -> Option<u64> {
        if !self.select_in_hand() || self.typing() || self.open.as_ref()?.view != lang {
            return None;
        }
        let ids = self.selected_texts(lang);
        let [id] = ids[..] else { return None };
        self.text_angle(id).map(|_| id)
    }

    /// Words selected with the type tool stay selected through a press on the panel (Capishot lets its selection go at any
    /// press), so a chip or a control reaches them; a click on the page or a key for the text lets them go, and from then the
    /// caret is Capishot's. This runs before the canvas sees the frame's input: the press or key that ends them is seen here
    /// while the words are still selected, and the caret Capishot moves next frame is never put back.
    fn keep_words(&mut self, ui: &egui::Ui, rect: egui::Rect) {
        let Some(page) = self.open.as_ref().map(|o| o.page) else { return };
        let edit = self.cap.view.app().ui.text_edit.as_ref().filter(|e| e.document.is_none_or(|d| d == page.0)).map(|e| (e.layer, e.caret, e.anchor));
        let Some((layer, caret, anchor)) = edit else {
            self.panel.words = None;
            return;
        };
        // (from the press to the frame after the release: Capishot may place the caret on the release)
        let on_page = ui.input(|i| i.pointer.primary_pressed() || i.pointer.primary_down() || i.pointer.primary_released())
            && ui.ctx().pointer_hover_pos().is_some_and(|p| rect.contains(p));
        let typed = ui.ctx().memory(|m| m.focused().is_none())
            && ui.input(|i| {
                i.events.iter().any(|e| matches!(e, egui::Event::Text(_) | egui::Event::Paste(_) | egui::Event::Cut | egui::Event::Key { pressed: true, .. }))
            });
        if on_page || typed {
            self.panel.words = None;
            return;
        }
        if caret != anchor {
            self.panel.words = Some((layer, [caret, anchor]));
            return;
        }
        let Some((id, [c, a])) = self.panel.words else { return };
        if id != layer {
            self.panel.words = None;
        } else if let Some(e) = self.cap.view.app_mut().ui.text_edit.as_mut() {
            e.caret = c;
            e.anchor = a;
        }
    }

    /// After the canvas: the selected text's handles. They're widgets on the canvas's layer, drawn after it: a press on one is
    /// theirs.
    pub(crate) fn select_handles(&mut self, ui: &mut egui::Ui, rect: egui::Rect) {
        self.panel.handle_rects.clear();
        if !self.select_in_hand() {
            self.panel.grip = None;
            self.panel.marquee = None;
            return;
        }
        self.marquee_tick(ui, rect);
        let Some(t) = self.xform else { return };
        let Some(lang) = self.panel.lang.clone() else { return };
        let ids = self.selected_texts(&lang);
        if ids.len() > 1 {
            // (several: each one's frame, thin; they move, turn and line up together)
            let painter = ui.painter_at(rect);
            for id in &ids {
                if let Some(q) = self.text_quad(*id) {
                    painter.add(egui::Shape::closed_line(q.iter().map(|p| t.to_screen(*p)).collect(), Stroke::new(1.0, theme::accent())));
                }
            }
            return;
        }
        let [id] = ids[..] else { return };
        // (mid-drag, as the drag has it)
        let shown = self.panel.grip.as_ref().filter(|g| g.id == id).and_then(|g| g.shown.clone());
        let Some(s) = shown.or_else(|| self.open.as_ref().and_then(|o| o.texts.get(&id)).cloned()) else { return };
        // (a text in perspective is what its corners say: its bar is what changes it)
        if s.quad.is_some() || !self.open.as_ref().is_some_and(|o| o.view == lang) {
            return;
        }
        self.frame_and_handles(ui, rect, t, id, &s);
    }

    fn frame_and_handles(&mut self, ui: &mut egui::Ui, rect: egui::Rect, t: CanvasTransform, id: u64, s: &Snap) {
        let painter = ui.painter_at(rect);
        let accent = theme::accent();
        let form = s.form();
        let f = frame_of(s, self.letters_of(id, s));
        let at = |h: [f64; 2]| t.to_screen(textshape::to_doc(s.transform, [f[0] + (f[2] - f[0]) * h[0], f[1] + (f[3] - f[1]) * h[1]]));
        let corners = [at([0.0, 0.0]), at([1.0, 0.0]), at([1.0, 1.0]), at([0.0, 1.0])];
        let thin = Stroke::new(1.0, accent);
        if form != TextForm::Free {
            painter.add(egui::Shape::closed_line(corners.to_vec(), thin));
        }
        let mut grabbed: Option<(Held, egui::Response)> = None;
        let space = ui.input(|i| i.key_down(egui::Key::Space));
        let base = egui::Id::unique(("select-handle", id));
        // ---- turning: above its top side, along its own up
        let top = at([0.5, 0.0]);
        let up = (top - at([0.5, 1.0])).normalized();
        let up = if up.length() < 0.5 { Vec2::new(0.0, -1.0) } else { up };
        let turn_at = top + up * TURN_GAP;
        painter.line_segment([top, turn_at], thin);
        let turn = egui::Rect::from_center_size(turn_at, Vec2::splat(HANDLE + 2.0));
        painter.circle(turn_at, (HANDLE + 2.0) / 2.0, Color32::WHITE, thin);
        let r = self
            .handle_widget(ui, turn, base.with("turn"), "Girar")
            .on_hover_cursor(egui::CursorIcon::Grab)
            .on_hover_text("Girar: de 15° en 15°, por los ángulos exactos. Mayús: libre");
        grabbed = grabbed.or(self.grip_of(Held::Turn, r, space));
        // ---- its frame, whatever its form: eight handles. They change the room its lines wrap in (a point text becomes a box,
        // a contour stretches with it), its letters as they are; with Mayús or Alt they scale the letters too
        if form == TextForm::Free || form == TextForm::Point {
            painter.add(egui::Shape::closed_line(corners.to_vec(), Stroke::new(1.0, accent.gamma_multiply(if form == TextForm::Free { 0.5 } else { 1.0 }))));
        }
        {
            for (i, h) in BOX_HANDLES.iter().enumerate() {
                let c = at(*h);
                let hr = egui::Rect::from_center_size(c, Vec2::splat(HANDLE));
                painter.rect(hr, CornerRadius::ZERO, Color32::WHITE, thin, egui::StrokeKind::Middle);
                let name = format!("Asa {i} de la forma");
                // (its pointer turns with the text)
                let turned_by = (textshape::angle_of(s.transform) / 45.0).round() as i64;
                let cursor = match (i as i64 + turned_by).rem_euclid(4) {
                    0 => egui::CursorIcon::ResizeNwSe,
                    2 => egui::CursorIcon::ResizeNeSw,
                    1 => egui::CursorIcon::ResizeVertical,
                    _ => egui::CursorIcon::ResizeHorizontal,
                };
                let r = self
                    .handle_widget(ui, hr.expand(2.0), base.with(i), &name)
                    .on_hover_cursor(cursor)
                    .on_hover_text("Arrastra: cambia la caja, la letra queda igual y el texto se reacomoda. Mayús o Alt: escala la letra");
                grabbed = grabbed.or(self.grip_of(Held::Side(i), r, space));
            }
        }
        // ---- the free contour: its line, its points; a middle adds a point, a point's double click removes it
        if let (TextForm::Free, Some(knots)) = (form, s.area.as_ref()) {
            contour(&painter, t, knots, thin);
            for i in 0..knots.len() {
                let m = textshape::segment_middle(knots, i);
                let c = t.to_screen(m);
                let mr = egui::Rect::from_center_size(c, Vec2::splat(MIDDLE));
                painter.circle(c, MIDDLE / 2.0, Color32::from_white_alpha(120), thin);
                let name = format!("Añadir un punto {i}");
                let r =
                    self.handle_widget(ui, mr, base.with(("mid", i)), &name).on_hover_cursor(egui::CursorIcon::Cell).on_hover_text("Clic: un punto más aquí");
                if r.clicked() {
                    self.free_points(id, &textshape::with_point(knots, i));
                }
            }
            for (i, k) in knots.iter().enumerate() {
                let c = t.to_screen(k.anchor);
                let pr = egui::Rect::from_center_size(c, Vec2::splat(POINT));
                painter.rect(pr, CornerRadius::same(1), Color32::WHITE, thin, egui::StrokeKind::Middle);
                let name = format!("Punto {i} del contorno");
                let r = self
                    .handle_widget(ui, pr.expand(2.0), base.with(("point", i)), &name)
                    .on_hover_cursor(egui::CursorIcon::Move)
                    .on_hover_text("Arrástralo. Doble clic: quitarlo");
                if r.double_clicked() {
                    if let Some(less) = textshape::without_point(knots, i) {
                        self.free_points(id, &less);
                    }
                } else {
                    grabbed = grabbed.or(self.grip_of(Held::Point(i), r, space));
                }
            }
        }
        let Some((held, r)) = grabbed else { return };
        let Some(p) = ui.ctx().pointer_interact_pos() else { return };
        let doc = t.to_doc(p);
        if r.drag_started() {
            self.panel.shape_n += 1;
            // (from where it was pressed: a drag starts some pixels later)
            let start = ui.input(|i| i.pointer.press_origin()).map_or(doc, |o| t.to_doc(o));
            self.panel.grip = Some(Grip { id, held, from: s.clone(), start, step: format!("panel-grip-{id}-{}", self.panel.shape_n), shown: None });
        }
        if r.dragged()
            && let Some(g) = self.panel.grip.clone()
        {
            let (shift, alt) = ui.input(|i| (i.modifiers.shift, i.modifiers.alt));
            match self.grip_to(&g, doc, shift, alt) {
                Ok(shown) => {
                    if let Some(now) = self.panel.grip.as_mut() {
                        now.shown = Some(shown);
                    }
                }
                Err(e) => self.told.push((true, format!("No se pudo cambiar el texto: {e}"))),
            }
        }
        // (the angle beside the handle, while it's turned)
        if let Some(a) = self.panel.grip.as_ref().filter(|g| g.held == Held::Turn).and_then(|g| g.shown.as_ref()).map(|s| textshape::angle_of(s.transform)) {
            let words = format!("{}°", (a * 10.0).round() / 10.0);
            egui::Area::new(egui::Id::unique("turn-angle")).order(egui::Order::Tooltip).interactable(false).fixed_pos(p + Vec2::new(16.0, -30.0)).show(
                ui.ctx(),
                |ui| {
                    egui::Frame::popup(ui.style())
                        .inner_margin(egui::Margin::symmetric(6, 2))
                        .show(ui, |ui| ui.label(egui::RichText::new(words).size(theme::fs_sm()).color(theme::text())));
                },
            );
        }
        if r.drag_stopped() {
            // (the box or the contour as it's left: a word wider than it, in its step)
            if let Some(g) = self.panel.grip.take().filter(|g| g.held != Held::Turn)
                && let Some(page) = self.open.as_ref().map(|o| o.page)
                && let Err(e) = crate::text_edit::hyphenate_words(&mut self.cap.host, page, g.id, crate::text_edit::lang_of(&g.from.path), Some(&g.step))
            {
                log::warn!("a word's hyphen: {e}");
            }
        }
    }

    fn handle_widget(&mut self, ui: &mut egui::Ui, r: egui::Rect, id: egui::Id, name: &str) -> egui::Response {
        self.panel.handle_rects.push(r);
        let resp = ui.interact(r, id, egui::Sense::click_and_drag());
        // (the middle button or Space, over a handle too: they pan, and a widget on top of the canvas keeps them from it)
        let pans =
            resp.dragged_by(egui::PointerButton::Middle) || (resp.dragged_by(egui::PointerButton::Primary) && ui.input(|i| i.key_down(egui::Key::Space)));
        if pans
            && let (Some(page), Some(t)) = (self.open.as_ref().map(|o| o.page), self.xform)
            && let Some(c) = self.cap.view.camera(page)
        {
            let d = ui.input(|i| i.pointer.delta());
            let (o, x, y) = (t.to_screen([0.0, 0.0]), t.to_screen([1.0, 0.0]), t.to_screen([0.0, 1.0]));
            let center = [c.center[0] - d.x / (x.x - o.x), c.center[1] - d.y / (y.y - o.y)];
            self.cap.view.set_camera(page, capishot_host::view::CameraChange::Set { zoom: None, center: Some(center), rotation: None });
        }
        let label = name.to_string();
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
        resp
    }

    /// This handle, when it's the one being dragged.
    fn grip_of(&self, held: Held, r: egui::Response, space: bool) -> Option<(Held, egui::Response)> {
        let b = egui::PointerButton::Primary;
        (!space && (r.drag_started_by(b) || r.dragged_by(b) || r.drag_stopped_by(b))).then_some((held, r))
    }

    /// A drag at document point `p`: from how the text started, so it's the same however many frames it took.
    /// `shift` or `alt` on a side: the letters scale with the frame (Mayús at a corner keeps their proportion).
    fn grip_to(&mut self, g: &Grip, p: [f64; 2], shift: bool, alt: bool) -> Result<Snap, String> {
        let s = &g.from;
        let mut shown = s.clone();
        let Some(page) = self.open.as_ref().map(|o| o.page) else { return Ok(shown) };
        self.panel.held = true;
        let m = s.transform;
        let f = frame_of(s, self.letters_of(g.id, s));
        let mut q = match g.held {
            Held::Turn => {
                let c = textshape::to_doc(m, [(f[0] + f[2]) / 2.0, (f[1] + f[3]) / 2.0]);
                let a = (p[1] - c[1]).atan2(p[0] - c[0]) - (g.start[1] - c[1]).atan2(g.start[0] - c[0]);
                // (by steps of the page's own angles; Mayús: free)
                let a = textshape::turn_of(textshape::angle_of(m), a, shift);
                let turned = textshape::turned(m, c, a);
                shown.transform = turned;
                if let (Some(area), Some(to)) = (&s.area, textshape::to_text(m)) {
                    shown.area = Some(area.iter().map(|k| k.map(&to).map(|d| textshape::to_doc(turned, d))).collect());
                }
                json!({"layer": g.id, "transform": turned})
            }
            Held::Side(h) => {
                let to = textshape::to_text(m).ok_or("Ese texto no tiene tamaño")?;
                // (Mayús: a corner keeps the proportion)
                let dragged = if shift { textshape::box_dragged_kept } else { textshape::box_dragged };
                let frame = [f[0], f[1], f[2] - f[0], f[3] - f[1]];
                let [x, y, w, hh] = dragged(frame, h, to(p), MIN_SIDE);
                if shift || alt {
                    // (the letters too: its frame scaled, the opposite side where it was)
                    let scaled = textshape::frame_scaled(m, frame, [x, y, w, hh]);
                    shown.transform = scaled;
                    if let (Some(area), Some(back)) = (&s.area, textshape::to_text(m)) {
                        shown.area = Some(area.iter().map(|k| k.map(&back).map(|d| textshape::to_doc(scaled, d))).collect());
                    }
                    json!({"layer": g.id, "transform": scaled})
                } else if s.form() == TextForm::Point {
                    // (a point text dragged by its frame: a box that size, its lines wrap in it)
                    let [ox, oy] = textshape::to_doc(m, [x, y]);
                    shown.transform[4] = ox.round();
                    shown.transform[5] = oy.round();
                    shown.shape = Some([0.0, 0.0, w.round(), hh.round()]);
                    json!({"layer": g.id, "box": [ox.round(), oy.round(), w.round(), hh.round()]})
                } else if s.form() == TextForm::Free {
                    // (its contour stretched to the new frame)
                    let area = s.area.clone().unwrap_or_default();
                    let fit = |d: [f64; 2]| {
                        let t = to(d);
                        let u = [(t[0] - frame[0]) / frame[2].max(1e-6), (t[1] - frame[1]) / frame[3].max(1e-6)];
                        textshape::to_doc(m, [x + u[0] * w, y + u[1] * hh])
                    };
                    let knots: Vec<Knot> = area.iter().map(|k| k.map(fit)).collect();
                    shown.area = Some(knots.clone());
                    in_area(&json!(g.id), &textshape::knots_json(&knots))
                } else if s.form() == TextForm::Box {
                    let [ox, oy] = textshape::to_doc(m, [x, y]);
                    shown.transform[4] = ox.round();
                    shown.transform[5] = oy.round();
                    shown.shape = Some([0.0, 0.0, w.round(), hh.round()]);
                    // (whole pixels: what the op says and the server's copy keeps)
                    json!({"layer": g.id, "box": [ox.round(), oy.round(), w.round(), hh.round()]})
                } else {
                    let knots: Vec<Knot> = textshape::ellipse_knots([x, y, x + w, y + hh]).iter().map(|k| k.map(|d| textshape::to_doc(m, d))).collect();
                    shown.area = Some(knots.clone());
                    in_area(&json!(g.id), &textshape::knots_json(&knots))
                }
            }
            Held::Point(i) => {
                let Some(knots) = &s.area else { return Ok(shown) };
                let mut knots = knots.clone();
                knots[i] = knots[i].moved([p[0] - g.start[0], p[1] - g.start[1]]);
                shown.area = Some(knots.clone());
                in_area(&json!(g.id), &textshape::knots_json(&knots))
            }
        };
        q["coalesce"] = json!(g.step);
        self.cap.host.execute_with("type.edit", q, ExecOptions::on(page)).map_err(|e| e.to_string())?;
        Ok(shown)
    }

    /// The contour's points replaced, one Ctrl+Z.
    fn free_points(&mut self, id: u64, knots: &[Knot]) {
        let Some(page) = self.open.as_ref().map(|o| o.page) else { return };
        let q: Value = in_area(&json!(id), &textshape::knots_json(knots));
        if let Err(e) = self.cap.host.execute_with("type.edit", q, ExecOptions::on(page)) {
            self.told.push((true, format!("No se pudo cambiar el contorno: {e}")));
        }
    }
}

/// A closed contour drawn through its handles.
fn contour(painter: &egui::Painter, t: CanvasTransform, knots: &[Knot], stroke: Stroke) {
    const STEPS: usize = 16;
    let mut line = Vec::with_capacity(knots.len() * STEPS);
    for i in 0..knots.len() {
        let (a, b) = (&knots[i], &knots[(i + 1) % knots.len()]);
        for k in 0..STEPS {
            let u = k as f64 / STEPS as f64;
            let v = 1.0 - u;
            let c = |p0: f64, p1: f64, p2: f64, p3: f64| v * v * v * p0 + 3.0 * v * v * u * p1 + 3.0 * v * u * u * p2 + u * u * u * p3;
            line.push(t.to_screen([c(a.anchor[0], a.out_ctrl[0], b.in_ctrl[0], b.anchor[0]), c(a.anchor[1], a.out_ctrl[1], b.in_ctrl[1], b.anchor[1])]));
        }
    }
    painter.add(egui::Shape::closed_line(line, stroke));
}
