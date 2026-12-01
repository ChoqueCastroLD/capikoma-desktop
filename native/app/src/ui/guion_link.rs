//! Enlazar: an entry of the guion and a text of the page, by hand. The chain beside each entry (arms, then a click on a
//! text; lit, it marks its text and a press unlinks), Enlazar en orden in the guion's header, the mark of a text without
//! an entry in the Textos list. Which entry holds which text is the server's (script.rs): here, what is pressed.

use eframe::egui::{self, CornerRadius, Stroke, Vec2};

use crate::api::{ScriptEntry, Tag};
use crate::app::CapikomaApp;
use crate::guion;
use crate::pagestate::HandLink;
use crate::state::Cmd;
use crate::theme::{self, Btn, Size};

use super::tools;

/// What the guion's frame did with its chains: the panel acts on it after the guion's borrow ends.
pub struct Chains {
    armed: Option<usize>,
    /// Pressed: the entry, its words, its text if it has one and whether that one left the guion's words.
    pressed: Option<(usize, String, Option<String>, bool)>,
    /// The chain under the pointer: its text.
    over: Option<String>,
}

impl Chains {
    pub fn new(armed: Option<usize>) -> Chains {
        Chains { armed, pressed: None, over: None }
    }

    /// Entry `k` is the one waiting for its text.
    pub fn waits(&self, k: usize) -> bool {
        self.armed == Some(k)
    }

    /// Entry `k`'s chain: lit when it has a text, in the warning's colour when its text stopped following.
    #[allow(clippy::too_many_arguments)]
    pub fn show(&mut self, ui: &mut egui::Ui, rect: egui::Rect, id: egui::Id, k: usize, srv: Option<&ScriptEntry>, words: &str, strong: bool) {
        let layer = srv.and_then(|e| e.layer.as_deref());
        let edited = srv.is_some_and(|e| e.edited);
        let waits = self.armed == Some(k);
        let name = format!("Enlazar: entrada {}", k + 1);
        let tip = match (layer, edited, srv.and_then(|e| e.layer_text.as_deref())) {
            _ if waits => "Enlazar: haz clic en el texto de la página. Otro clic aquí o Esc cancela".to_string(),
            (Some(_), true, Some(t)) => format!(
                "Su texto se cambió en la página y no sigue al guion: «{}». Clic: vuelve a seguirlo, con las palabras del guion",
                t.split_whitespace().collect::<Vec<_>>().join(" ")
            ),
            (Some(_), true, None) => "Su texto se cambió en la página y no sigue al guion. Clic: vuelve a seguirlo, con las palabras del guion".to_string(),
            (Some(_), false, _) => "Enlazada: su texto sigue al guion. Clic: quita el enlace, el texto se queda en la página".to_string(),
            (None, ..) => "Enlazar: luego haz clic en un texto de la página".to_string(),
        };
        let tint = if waits || (layer.is_some() && !edited) {
            Some(theme::accent())
        } else if edited {
            Some(theme::stale())
        } else {
            None
        };
        let r = tools::mini(ui, rect, id, tools::Mini { icon: "link", name: &name, tip: &tip, strong: strong || layer.is_some(), tint });
        if r.hovered() {
            self.over = layer.map(str::to_string);
        }
        if r.clicked() {
            self.pressed = Some((k, words.to_string(), layer.map(str::to_string), edited));
        }
    }

    /// What was pressed, done.
    pub fn done(self, app: &mut CapikomaApp, lang: &str) -> Vec<Cmd> {
        if app.editor.mark_text != self.over {
            app.editor.mark_text = self.over;
            app.state.toasts.len();
        }
        let Some((k, words, layer, edited)) = self.pressed else { return vec![] };
        match layer {
            // (its text had stopped following: it follows again, the guion's words win)
            Some(l) if edited => app.state.hand_links(vec![HandLink { k, words, layer: Some(l) }]),
            Some(_) => app.state.hand_links(vec![HandLink { k, words, layer: None }]),
            None if self.armed == Some(k) => {
                app.editor.link_arm = None;
                vec![]
            }
            None => {
                let exists = super::page::pane_views(app);
                let cmds = app.state.work_in_pane(lang, &exists);
                app.editor.show(lang);
                let _ = app.editor.set_text_tool(None, lang);
                app.editor.paste = None;
                app.editor.link_arm = Some(k);
                cmds
            }
        }
    }
}

/// Each frame of the guion's panel: Esc, and the click Enlazar waited for.
pub fn each_frame(app: &mut CapikomaApp, ui: &egui::Ui, tags: &[Tag]) -> Vec<Cmd> {
    if app.state.pg.help.is_none() && app.editor.link_arm.is_some() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        app.editor.link_arm = None;
    }
    let Some((k, layer)) = app.editor.link_picked.take() else { return vec![] };
    let g = &app.state.pg.guion;
    let Some(words) = g.spans(tags).entries.get(k).map(|e| e.text.clone()) else { return vec![] };
    app.state.hand_links(vec![HandLink { k, words, layer: Some(layer) }])
}

/// The room Enlazar en orden takes in the guion's header (its words at the small size, and the button's padding); as an
/// icon, `IN_ORDER_ICON_W`.
pub const IN_ORDER_W: f32 = 118.0;
pub const IN_ORDER_ICON_W: f32 = 28.0;
/// The icons at the header's end before they were measured once.
pub const END_W: f32 = 132.0;

/// There are unplaced entries and texts without an entry.
pub fn in_order_offered(app: &CapikomaApp, tags: &[Tag], lang: &str) -> bool {
    let g = &app.state.pg.guion;
    let (unplaced, free) = g.free(&g.spans(tags), &app.editor.text_layers(lang));
    !unplaced.is_empty() && !free.is_empty()
}

/// Enlazar en orden, by the guion's count.
pub fn in_order_button(app: &mut CapikomaApp, ui: &mut egui::Ui, tags: &[Tag], lang: &str, placed: usize, entries: usize, compact: bool) -> Vec<Cmd> {
    let g = &app.state.pg.guion;
    let sp = g.spans(tags);
    let (unplaced, free) = g.free(&sp, &app.editor.text_layers(lang));
    let tip = format!(
        "{placed} de {entries} colocadas. Las {} sin colocar toman los {} textos sin entrada, en orden de lectura, una por una. Las palabras del guion mandan",
        unplaced.len(),
        free.len()
    );
    // (a narrow line: its icon, named in its tooltip (and the same name for the keyboard and the tests); the words when they fit)
    let b = if compact { Btn::icon_only("link", "Enlazar en orden") } else { Btn::quiet("Enlazar en orden").tip(&tip) };
    if !b.size(Size::Sm).show(ui).clicked() {
        return vec![];
    }
    let (pairs, entries_out, texts_out) = guion::in_order(&unplaced, &free);
    let links = pairs.into_iter().map(|(k, layer)| HandLink { k, words: sp.entries[k].text.clone(), layer: Some(layer.to_string()) }).collect();
    app.state.pg.guion.order_said = Some((entries_out, texts_out));
    app.state.hand_links(links)
}

/// The names of the texts in `rows` that no entry holds (none before the page has a guion: nothing to tell apart).
pub fn without_entry(app: &CapikomaApp, lang: &str, rows: &[crate::textstyle::Row]) -> Vec<String> {
    let g = &app.state.pg.guion;
    if !g.loaded || g.version.unwrap_or(0) == 0 {
        return vec![];
    }
    rows.iter().map(|r| r.name.clone()).filter(|name| !g.entries.iter().any(|e| e.layer.as_deref() == Some(&format!("lang_{lang}/{name}")))).collect()
}

/// A row of the Textos list: a text without an entry has a quiet mark, its tooltip says so.
pub fn apart_mark(ui: &egui::Ui, rect: egui::Rect, r: egui::Response, apart: bool) -> egui::Response {
    if !apart {
        return r;
    }
    let at = egui::Rect::from_center_size(egui::pos2(rect.right() - 36.0, rect.center().y), Vec2::splat(12.0));
    theme::icon("unlink", 12.0, theme::muted().gamma_multiply(0.7)).paint_at(ui, at);
    r.on_hover_text("Sin entrada en el guion. Si pegas sus palabras en el guion se enlaza sola; también con Enlazar")
}

/// The text of the chain under the pointer, marked in every pane.
pub fn mark_in_panes(app: &CapikomaApp, ui: &egui::Ui, panes: &[(String, egui::Rect)]) {
    let Some(b) = app.editor.mark_text.as_deref().and_then(|l| app.editor.text_bounds(l)) else { return };
    let Some(size) = app.editor.page_size_of() else { return };
    let pad = 4.0;
    for (_, rect) in panes {
        let corner = |x: f64, y: f64| app.editor.pane_point(*rect, size, [x, y]);
        let (Some(a), Some(c)) = (corner(b[0], b[1]), corner(b[0] + b[2], b[1] + b[3])) else { continue };
        let r = egui::Rect::from_two_pos(a, c).expand(pad);
        let p = ui.painter_at(*rect);
        p.rect_filled(r, CornerRadius::same(3), theme::accent_fill().gamma_multiply(0.25));
        p.rect_stroke(r, CornerRadius::same(3), Stroke::new(1.5, theme::accent()), egui::StrokeKind::Outside);
    }
}
