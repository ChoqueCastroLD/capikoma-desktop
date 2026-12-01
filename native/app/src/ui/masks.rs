//! Máscaras in the Textos panel and on the page (masks.rs has the rules): the page's list (create one positive or negative,
//! rename it, change its kind, show or hide it, which texts it takes, delete it), a new one drawn point by point on the page
//! (closed by a click on its first point or Enter), the selected one's points dragged, added on an edge and taken off with a
//! right click. The selected one and its texts lit in every pane.

use eframe::egui::{self, Color32, CornerRadius, RichText, Stroke, Vec2};

use crate::app::CapikomaApp;
use crate::masks::{self, TextMask};
use crate::state::Cmd;
use crate::theme::{self, Btn, Seg, Size};

/// What the mask tool is doing.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Mode {
    #[default]
    Off,
    /// A new one, its points so far.
    Drawing { points: Vec<[f64; 2]>, positive: bool },
    /// The selected one's points by the pointer: the one being dragged.
    Editing { drag: Option<usize> },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tool {
    pub mode: Mode,
    /// The mask chosen in the list (lit on the page).
    pub selected: Option<String>,
    /// Being renamed: its id and what the field says.
    pub renaming: Option<(String, String)>,
}

/// A point this close (screen px) is that point.
const REACH: f32 = 9.0;
const ROW_H: f32 = 28.0;

/// The panel's rows.
pub fn rows(app: &mut CapikomaApp, ui: &mut egui::Ui, lang: &str) -> Vec<Cmd> {
    let cmds = vec![];
    let list = app.editor.masks_on_page().to_vec();
    let drawing = matches!(app.editor.mask_tool.mode, Mode::Drawing { .. });
    ui.add_space(2.0);
    // ---- a new one
    ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), ROW_H), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        if let Mode::Drawing { points, positive } = &app.editor.mask_tool.mode {
            let n = points.len();
            let words = if n < 3 { format!("Clic punto por punto en la página ({n} de 3 o más)") } else { format!("{n} puntos: clic en el primero o Enter la cierra") };
            ui.add(egui::Label::new(RichText::new(words).size(theme::fs_sm()).color(theme::accent())).truncate());
            let kind = if *positive { "positiva" } else { "negativa" };
            if Btn::quiet("Cancelar").size(Size::Sm).tip(&format!("Deja la máscara {kind} sin hacer (Esc)")).show(ui).clicked() {
                app.editor.mask_tool.mode = Mode::Off;
            }
            return;
        }
        let items = vec![
            Btn::secondary("Positiva").icon("plus").size(Size::Sm).tip("Nueva máscara positiva: el texto se ve solo dentro. Haz clic punto por punto en la página"),
            Btn::secondary("Negativa").icon("plus").size(Size::Sm).tip("Nueva máscara negativa: el texto no se ve dentro. Haz clic punto por punto en la página"),
        ];
        if let Some(i) = theme::buttons(ui, items) {
            app.editor.mask_tool.mode = Mode::Drawing { points: vec![], positive: i == 0 };
            app.editor.mask_tool.selected = None;
            let exists = super::page::pane_views(app);
            let _ = app.state.work_in_pane(lang, &exists);
            app.editor.show(lang);
        }
    });
    if list.is_empty() && !drawing {
        ui.add(egui::Label::new(RichText::new("Sin máscaras en esta página").size(theme::fs_xs()).color(theme::muted())));
    }
    // ---- the list
    let mut changed: Option<Vec<TextMask>> = None;
    let texts = page_texts(app);
    for m in &list {
        let on = app.editor.mask_tool.selected.as_deref() == Some(m.id.as_str());
        let r = ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), ROW_H), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if on {
                ui.painter().rect_filled(ui.max_rect(), CornerRadius::same(theme::radius().saturating_sub(2)), theme::accent_fill().gamma_multiply(0.3));
            }
            let tip = if m.shown { "Ocultar: sus textos se ven enteros. Sigue en la lista" } else { "Mostrar: vuelve a tapar sus textos" };
            let b = Btn::icon_only("eye", tip).size(Size::Sm);
            let b = if m.shown { b } else { b.tint(theme::muted().gamma_multiply(0.6)) };
            if b.show(ui).clicked() {
                changed = Some(with(&list, &m.id, |x| x.shown = !x.shown));
            }
            // ---- its name: a click selects it (and edits its points), a double click renames it
            let renaming = app.editor.mask_tool.renaming.as_ref().filter(|(id, _)| *id == m.id).map(|(_, t)| t.clone());
            let room = super::type_panel::end_room(ui, &format!("mask-{}", m.id));
            ui.allocate_ui_with_layout(Vec2::new(room, ROW_H), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.set_min_width(room);
                if let Some(mut t) = renaming {
                    let field = theme::edit(ui, egui::TextEdit::singleline(&mut t).desired_width(room - 8.0));
                    field.request_focus();
                    let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if enter && !t.trim().is_empty() {
                        changed = Some(with(&list, &m.id, |x| x.name = t.trim().to_string()));
                        app.editor.mask_tool.renaming = None;
                    } else if field.lost_focus() {
                        app.editor.mask_tool.renaming = None;
                    } else {
                        app.editor.mask_tool.renaming = Some((m.id.clone(), t));
                    }
                    return;
                }
                let (rect, r) = ui.allocate_exact_size(Vec2::new(room, ROW_H - 4.0), egui::Sense::click());
                let g = ui.painter().layout_no_wrap(m.name.clone(), egui::FontId::proportional(theme::fs_sm()), if m.shown { theme::text() } else { theme::muted() });
                ui.painter().with_clip_rect(rect).galley(egui::pos2(rect.left() + 2.0, rect.center().y - g.size().y / 2.0), g, theme::text());
                theme::ring(ui, &r);
                let label = format!("Máscara {}", m.name);
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
                let r = r.on_hover_text("Clic: elegirla, la ves en la página y mueves sus puntos. Doble clic: renombrar. Clic derecho: a qué textos afecta");
                if r.double_clicked() {
                    app.editor.mask_tool.renaming = Some((m.id.clone(), m.name.clone()));
                } else if r.clicked() {
                    select(app, if on { None } else { Some(m.id.clone()) });
                }
                r.context_menu(|ui| {
                    if let Some(l) = texts_menu(ui, m, &texts, &list) {
                        changed = Some(l);
                    }
                });
            });
            let end = ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let kinds = [
                    (Seg::Text("+"), "Positiva: el texto se ve solo dentro", m.positive()),
                    (Seg::Text("−"), "Negativa: el texto no se ve dentro", !m.positive()),
                ];
                match theme::group_of(ui, &kinds, 22.0) {
                    Some(0) if !m.positive() => changed = Some(with(&list, &m.id, |x| x.kind = "positive".into())),
                    Some(1) if m.positive() => changed = Some(with(&list, &m.id, |x| x.kind = "negative".into())),
                    _ => {}
                }
                let n = m.texts.len();
                let which = if n == 0 { "Todos".to_string() } else { format!("{n}") };
                let tip = if n == 0 { "Afecta a todos los textos de la página: clic para elegir cuáles" } else { "A qué textos afecta: clic para cambiarlo" };
                let r = Btn::quiet(&which).icon("type").size(Size::Sm).tip(tip).show(ui);
                egui::Popup::menu(&r).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
                    if let Some(l) = texts_menu(ui, m, &texts, &list) {
                        changed = Some(l);
                    }
                });
                if Btn::icon_only("trash-2", "Borrar la máscara: sus textos se ven enteros").size(Size::Sm).show(ui).clicked() {
                    changed = Some(list.iter().filter(|x| x.id != m.id).cloned().collect());
                    if on {
                        select(app, None);
                    }
                }
            });
            super::type_panel::end_keep(ui, &format!("mask-{}", m.id), end.response.rect.width());
        });
        let _ = r;
    }
    if let Some(l) = changed {
        let client = app.client.clone();
        let ctx = ui.ctx().clone();
        app.editor.masks_changed(l, &client, &ctx);
    }
    super::type_panel::row_ends(app, ui);
    opacity_rows(app, ui, lang);
    cmds
}

/// Pincel de opacidad: off, a button (and Quitar when the chosen texts have one); on, black or white, its size and hardness,
/// and Listo.
fn opacity_rows(app: &mut CapikomaApp, ui: &mut egui::Ui, lang: &str) {
    app.editor.opacity_check();
    ui.add_space(6.0);
    let on = app.editor.panel.opacity.clone();
    let mut said: Option<Result<(), String>> = None;
    ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), ROW_H), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        match &on {
            None => {
                let mut items = vec![Btn::secondary("Pincel de opacidad").icon("brush").size(Size::Sm).tip(
                    "Pinta la opacidad de los textos elegidos: el negro la baja donde pasas, el blanco la devuelve",
                )];
                let painted = app.editor.opacity_painted(lang);
                if painted {
                    items.push(Btn::secondary("Quitar opacidad").icon("eraser").size(Size::Sm).tip("Quita la opacidad pintada de los textos elegidos"));
                }
                match theme::buttons(ui, items) {
                    Some(0) => said = Some(app.editor.opacity_brush(true, lang)),
                    Some(_) => said = Some(app.editor.opacity_clear(lang)),
                    None => {}
                }
            }
            Some(b) => {
                let kinds = [(Seg::Text("Negro"), "Baja la opacidad donde pintas", !b.white), (Seg::Text("Blanco"), "Devuelve la opacidad donde pintas", b.white)];
                if let Some(i) = theme::group_of(ui, &kinds, 22.0) {
                    app.editor.opacity_color(i == 1);
                }
                let n = b.texts.len();
                let words = if n == 1 { "Pintando 1 texto".to_string() } else { format!("Pintando {n} textos") };
                ui.add(egui::Label::new(RichText::new(words).size(theme::fs_sm()).color(theme::muted())).truncate());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if Btn::secondary("Listo").size(Size::Sm).tip("Deja el pincel: vuelves a Seleccionar").show(ui).clicked() {
                        said = Some(app.editor.opacity_brush(false, lang));
                    }
                });
            }
        }
    });
    if on.is_some() {
        let half = ((ui.available_width() - 6.0) / 2.0).floor();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let (mut size, mut hard) = (app.editor.brush_size(), app.editor.brush_hardness() * 100.0);
            if super::tools::slider(ui, "Tamaño", &mut size, 1.0..=300.0, " px", "También con [ y ]", true, half) {
                app.editor.set_brush_size(size);
            }
            if super::tools::slider(ui, "Dureza", &mut hard, 0.0..=100.0, " %", "Lo definido que es el borde del trazo", false, half) {
                app.editor.set_brush_hardness(hard / 100.0);
            }
        });
    }
    if let Some(Err(e)) = said {
        app.state.toast(e, true);
    }
}

/// The mask chosen (its points editable on the page), or none.
fn select(app: &mut CapikomaApp, id: Option<String>) {
    app.editor.mask_tool.mode = if id.is_some() { Mode::Editing { drag: None } } else { Mode::Off };
    app.editor.mask_tool.selected = id;
}

/// `list` with mask `id` changed by `f`.
fn with(list: &[TextMask], id: &str, f: impl FnOnce(&mut TextMask)) -> Vec<TextMask> {
    let mut out = list.to_vec();
    if let Some(m) = out.iter_mut().find(|m| m.id == id) {
        f(m);
    }
    out
}

/// The page's texts as the menu names them: their layer and a few of their words.
fn page_texts(app: &CapikomaApp) -> Vec<(String, String)> {
    let Some(o) = app.editor.open.as_ref() else { return vec![] };
    let mut out: Vec<(String, String)> = o
        .texts
        .values()
        .map(|s| {
            let words: String = s.text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(28).collect();
            let lang = s.path.split('/').next().unwrap_or_default().trim_start_matches("lang_").to_uppercase();
            (s.path.clone(), format!("{lang} · {words}"))
        })
        .collect();
    out.sort();
    out
}

/// Which texts mask `m` takes: every text of the page, or those ticked. -> the list changed.
fn texts_menu(ui: &mut egui::Ui, m: &TextMask, texts: &[(String, String)], list: &[TextMask]) -> Option<Vec<TextMask>> {
    let mut out = None;
    ui.set_min_width(240.0);
    let mut all = m.texts.is_empty();
    if ui.checkbox(&mut all, "Todos los textos de la página").on_hover_text("Sin ninguno elegido, afecta a todos, también a los que se pongan después").changed() && all {
        out = Some(with(list, &m.id, |x| x.texts.clear()));
    }
    ui.separator();
    egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
        for (path, words) in texts {
            let mut on = m.texts.contains(path);
            if ui.checkbox(&mut on, words).changed() {
                out = Some(with(list, &m.id, |x| {
                    if on {
                        x.texts.push(path.clone());
                    } else {
                        x.texts.retain(|t| t != path);
                    }
                }));
            }
        }
    });
    out
}

/// On the page: every mask's outline while the section is open or one is chosen, the chosen one's points and its texts lit
/// in every pane; drawing a new one and editing the chosen one over the live pane (no tool of the page gets those presses).
pub fn overlay(app: &mut CapikomaApp, ui: &mut egui::Ui, panes: &[(String, egui::Rect)], live: &str) {
    let Some((w, h)) = app.editor.page_size() else { return };
    let size = [w, h];
    let list = app.editor.masks_on_page().to_vec();
    let tool = app.editor.mask_tool.clone();
    let open = !app.state.prefs.textos_folded.contains(super::textos::MASCARAS) && app.state.step().lang.is_some();
    if list.is_empty() && tool.mode == Mode::Off {
        return;
    }
    if !open && tool.selected.is_none() && tool.mode == Mode::Off {
        return;
    }
    let ed = app.editor.clone_view();
    let to_screen = |rect: egui::Rect, p: [f64; 2]| ed.pane_point(rect, size, p);
    for (_, rect) in panes {
        let painter = ui.painter_at(*rect);
        for m in &list {
            let on = tool.selected.as_deref() == Some(m.id.as_str());
            let pts: Vec<egui::Pos2> = m.points.iter().filter_map(|p| to_screen(*rect, *p)).collect();
            if pts.len() < 2 {
                continue;
            }
            let color = if m.positive() { Color32::from_rgb(0x3d, 0xd6, 0x8c) } else { Color32::from_rgb(0xff, 0x5a, 0x6e) };
            let color = if m.shown { color } else { color.gamma_multiply(0.4) };
            painter.add(egui::Shape::closed_line(pts.clone(), Stroke::new(if on { 2.0 } else { 1.0 }, color)));
            if on {
                for p in &pts {
                    painter.circle(*p, 4.0, theme::panel(), Stroke::new(1.5, color));
                }
                // (its texts, lit)
                if let Some(o) = app.editor.open.as_ref() {
                    for s in o.texts.values().filter(|s| m.texts.is_empty() || m.texts.contains(&s.path)) {
                        let [x, y, bw, bh] = s.bounds;
                        if let (Some(a), Some(b)) = (to_screen(*rect, [x, y]), to_screen(*rect, [x + bw, y + bh])) {
                            painter.rect_stroke(egui::Rect::from_two_pos(a, b).expand(2.0), 2.0, Stroke::new(1.0, color.gamma_multiply(0.7)), egui::StrokeKind::Outside);
                        }
                    }
                }
            }
        }
    }
    let Some(rect) = panes.iter().find(|(v, _)| v == live).map(|(_, r)| *r) else { return };
    let ctx = ui.ctx().clone();
    let texts = page_texts(app);
    let doc = |q: egui::Pos2| ed.frac_in_pane(rect, q).map(|f| [f[0] * f64::from(w), f[1] * f64::from(h)]);
    match tool.mode {
        Mode::Off => {}
        Mode::Drawing { points, positive } => {
            let color = if positive { Color32::from_rgb(0x3d, 0xd6, 0x8c) } else { Color32::from_rgb(0xff, 0x5a, 0x6e) };
            let mut done = false;
            let mut pts = points.clone();
            let mut cancel = ctx.input(|i| i.key_pressed(egui::Key::Escape));
            egui::Area::new(egui::Id::unique("mask-draw")).order(egui::Order::Middle).fixed_pos(rect.min).show(&ctx, |ui| {
                let (r, resp) = ui.allocate_exact_size(rect.size(), egui::Sense::click());
                let resp = resp.on_hover_cursor(egui::CursorIcon::Crosshair);
                let screen: Vec<egui::Pos2> = pts.iter().filter_map(|p| to_screen(rect, *p)).collect();
                let hover = ctx.pointer_hover_pos().filter(|p| r.contains(*p));
                if screen.len() > 1 {
                    ui.painter().add(egui::Shape::line(screen.clone(), Stroke::new(2.0, color)));
                }
                if let (Some(last), Some(hp)) = (screen.last(), hover) {
                    ui.painter().line_segment([*last, hp], Stroke::new(1.0, color.gamma_multiply(0.7)));
                }
                for (i, p) in screen.iter().enumerate() {
                    let near_first = i == 0 && screen.len() >= 3 && hover.is_some_and(|h| h.distance(*p) <= REACH);
                    ui.painter().circle(*p, if near_first { 6.0 } else { 4.0 }, theme::panel(), Stroke::new(1.5, color));
                }
                if resp.secondary_clicked() {
                    pts.pop();
                }
                if resp.clicked()
                    && let Some(at) = resp.interact_pointer_pos()
                {
                    if screen.len() >= 3 && screen[0].distance(at) <= REACH {
                        done = true;
                    } else if let Some(p) = doc(at) {
                        pts.push(p);
                    }
                }
            });
            if ctx.input(|i| i.key_pressed(egui::Key::Enter)) && pts.len() >= 3 {
                done = true;
            }
            if ctx.input(|i| i.key_pressed(egui::Key::Backspace)) {
                pts.pop();
            }
            if done {
                let mut l = list.clone();
                let id = masks::free_id(&l, crate::library::now_ms());
                l.push(TextMask { id: id.clone(), name: masks::free_name(&l), kind: if positive { "positive" } else { "negative" }.into(), shown: true, points: pts, texts: vec![] });
                let client = app.client.clone();
                app.editor.masks_changed(l, &client, &ctx);
                select(app, Some(id));
                cancel = false;
            } else if !cancel {
                app.editor.mask_tool.mode = Mode::Drawing { points: pts, positive };
            }
            if cancel {
                app.editor.mask_tool.mode = Mode::Off;
            }
        }
        Mode::Editing { drag } => {
            let Some(m) = tool.selected.as_ref().and_then(|id| list.iter().find(|m| &m.id == id)).cloned() else {
                app.editor.mask_tool = Tool::default();
                return;
            };
            if ctx.input(|i| i.key_pressed(egui::Key::Escape) || i.key_pressed(egui::Key::Enter)) {
                select(app, None);
                return;
            }
            let screen: Vec<egui::Pos2> = m.points.iter().filter_map(|p| to_screen(rect, *p)).collect();
            let mut pts = m.points.clone();
            let mut new_drag = drag;
            let mut commit = false;
            let mut menu_at: Option<bool> = None;
            let mut picked: Option<Vec<TextMask>> = None;
            egui::Area::new(egui::Id::unique("mask-edit")).order(egui::Order::Middle).fixed_pos(rect.min).show(&ctx, |ui| {
                let (_, resp) = ui.allocate_exact_size(rect.size(), egui::Sense::click_and_drag());
                let at = resp.interact_pointer_pos().or(ctx.pointer_hover_pos());
                let near_v = at.and_then(|a| screen.iter().position(|p| p.distance(a) <= REACH));
                let resp = resp.on_hover_cursor(if near_v.is_some() { egui::CursorIcon::Grab } else { egui::CursorIcon::Crosshair });
                if resp.drag_started() {
                    new_drag = near_v;
                }
                if let (Some(i), Some(a)) = (new_drag, at)
                    && resp.dragged()
                    && let Some(p) = doc(a)
                {
                    pts[i] = p;
                }
                if resp.drag_stopped() && new_drag.is_some() {
                    commit = true;
                    new_drag = None;
                }
                if resp.clicked()
                    && let Some(a) = at
                {
                    // (on an edge: a new point there; on nothing of it: the mask let go)
                    let reach = match (doc(a), doc(a + Vec2::new(REACH, 0.0))) {
                        (Some(p), Some(q)) => (q[0] - p[0]).hypot(q[1] - p[1]),
                        _ => 0.0,
                    };
                    match doc(a).and_then(|p| masks::edge_near(&pts, p, reach).map(|i| (i, p))) {
                        Some((i, p)) if near_v.is_none() => {
                            pts.insert(i, p);
                            commit = true;
                        }
                        _ if near_v.is_none() => menu_at = Some(false),
                        _ => {}
                    }
                }
                if resp.secondary_clicked() {
                    match near_v {
                        Some(i) if pts.len() > 3 => {
                            pts.remove(i);
                            commit = true;
                        }
                        _ => menu_at = Some(true),
                    }
                }
                resp.context_menu(|ui| {
                    ui.label(RichText::new(format!("{}: a qué textos afecta", m.name)).size(theme::fs_sm()).strong());
                    if let Some(l) = texts_menu(ui, &m, &texts, &list) {
                        picked = Some(l);
                    }
                });
            });
            if let Some(l) = picked {
                let client = app.client.clone();
                app.editor.masks_changed(l, &client, &ctx);
                return;
            }
            if menu_at == Some(false) && !commit {
                select(app, None);
                return;
            }
            app.editor.mask_tool.mode = Mode::Editing { drag: new_drag };
            if new_drag.is_some() {
                // (while dragged: drawn where the pointer takes it)
                let painter = ui.painter_at(rect);
                let ps: Vec<egui::Pos2> = pts.iter().filter_map(|p| to_screen(rect, *p)).collect();
                painter.add(egui::Shape::closed_line(ps, Stroke::new(2.0, theme::accent())));
                app.editor.masks = with(&list, &m.id, |x| x.points = pts.clone());
            }
            if commit {
                let client = app.client.clone();
                app.editor.masks_changed(with(&list, &m.id, |x| x.points = pts), &client, &ctx);
            }
        }
    }
}
