//! Revisar el glosario: the window between Traducir and the pages. While the chapter is read, a quiet progress with
//! Cancelar; then the table, Término, Actual and Propuesta, those the translator would change first, then the new ones,
//! the unchanged folded; per row accept, keep, edit in place or remove; Agregar término; the bulk choices; what approving
//! does, counted; Aprobar y traducir. The table and what it sends are glossary.rs's.

use eframe::egui::{self, FontId, RichText, Vec2};

use crate::app::CapikomaApp;
use crate::glossary::{Effect, Kind, Phase, Review, Row, changed_span};
use crate::state::{Cmd, Dialog};
use crate::theme::{self, Btn, Seg, Size};

/// The window's size the first time, and the least it takes.
const FIRST: [f32; 2] = [1040.0, 660.0];
const LEAST: [f32; 2] = [760.0, 440.0];
/// A row: its cells, and under them the line for its context or its error (always there: nothing moves).
const CELLS_H: f32 = 30.0;
const UNDER_H: f32 = 17.0;
const ROW_H: f32 = CELLS_H + UNDER_H + 6.0;
const MARK_W: f32 = 64.0;
const ACTS_W: f32 = 104.0;
const GAP: f32 = 10.0;

/// What a row's controls asked.
enum Act {
    Accept(usize),
    Keep(usize),
    Remove(usize),
    Restore(usize),
    Editing,
    Edit(usize, String, String),
}

/// The window's inside. -> (approved, cancelled).
pub fn window(app: &mut CapikomaApp, ui: &mut egui::Ui, d: &Review, cmds: &mut Vec<Cmd>) -> (bool, bool) {
    let screen = ui.ctx().content_rect().size();
    let most = Vec2::new((screen.x - 80.0).max(LEAST[0]), (screen.y - 80.0).max(LEAST[1]));
    let size = Vec2::from(app.state.prefs.glossary_size.unwrap_or(FIRST)).max(Vec2::from(LEAST)).min(most);
    let mut rv = d.clone();
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
    inner.set_clip_rect(rect.expand(4.0));
    let (ok, cancel) = inside(app, &mut inner, &mut rv, cmds);
    // ---- the corner that sizes it, remembered for the next time
    let grip = egui::Rect::from_min_size(rect.right_bottom() + Vec2::new(4.0, 4.0), Vec2::splat(14.0));
    let r = ui
        .interact(grip, egui::Id::unique("glossary-grip"), egui::Sense::drag())
        .on_hover_cursor(egui::CursorIcon::ResizeNwSe)
        .on_hover_text("Arrastra para cambiar el tamaño");
    let tint = if r.hovered() || r.dragged() { theme::text() } else { theme::muted() };
    for k in [4.0, 8.0, 12.0] {
        ui.painter().line_segment([grip.right_bottom() - Vec2::new(k, 0.0), grip.right_bottom() - Vec2::new(0.0, k)], egui::Stroke::new(1.0, tint));
    }
    if r.dragged() {
        let now = (size + r.drag_delta()).max(Vec2::from(LEAST)).min(most);
        app.state.prefs.glossary_size = Some([now.x.round(), now.y.round()]);
    }
    if r.drag_stopped() {
        cmds.push(Cmd::KeepPrefs);
    }
    if let Some(Dialog::Glossary(x)) = &mut app.state.dialog {
        **x = rv;
    }
    (ok, cancel)
}

fn inside(app: &mut CapikomaApp, ui: &mut egui::Ui, rv: &mut Review, cmds: &mut Vec<Cmd>) -> (bool, bool) {
    let (mut ok, mut cancel) = (false, false);
    let full = ui.available_rect_before_wrap();
    // (the same window as Traducir con IA's, its step said: the title doesn't change under the person)
    ui.label(RichText::new("Traducir con IA").font(theme::semi(theme::fs_xl())));
    ui.add_space(2.0);
    ui.label(RichText::new("Paso 1 de 2: glosario").font(theme::semi(theme::fs_md())));
    ui.add_space(2.0);
    let sub = match &rv.phase {
        Phase::Ready | Phase::Sending if !rv.empty() => {
            format!("{}. Lo que apruebes queda en el glosario de la obra y la traducción lo usa. {}", rv.sheet.chapter, rv.cost_line())
        }
        _ => format!("{}. Antes de traducir, la IA lee el capítulo y propone los nombres y términos para el glosario.", rv.sheet.chapter),
    };
    ui.add(egui::Label::new(RichText::new(sub).size(theme::fs_sm()).color(theme::muted())).truncate());
    ui.add_space(12.0);
    // (the bottom line's room: its gap above, its buttons, a little air under them)
    let foot_h = theme::H + 22.0;
    let body_h = (full.bottom() - ui.cursor().top() - foot_h).max(120.0);
    match rv.phase.clone() {
        Phase::Reading => {
            // (each page as it's read, moving: not a spinner over an empty window)
            let secs = rv.started.elapsed().as_secs();
            let order = super::progress::chapter_order(app, &rv.sheet.work, &rv.sheet.chapter, rv.pages.keys().cloned().collect());
            let pages: Vec<(String, crate::translate::PState)> =
                order.into_iter().map(|p| { let s = rv.pages.get(&p).cloned().unwrap_or(crate::translate::PState::Queued); (p, s) }).collect();
            let (work, chapter) = (rv.sheet.work.clone(), rv.sheet.chapter.clone());
            ui.allocate_ui(Vec2::new(ui.available_width(), body_h), |ui| {
                if pages.is_empty() {
                    middle(ui, body_h, |ui| {
                        ui.add(egui::Spinner::new().size(22.0).color(theme::muted()));
                        ui.add_space(10.0);
                        ui.label(RichText::new(format!("Preparando la lectura del capítulo, {secs} s")).size(theme::fs_md()).color(theme::muted()));
                    });
                } else {
                    super::progress::board(app, ui, "Leyendo el capítulo", &work, &chapter, &pages, &Default::default(), secs);
                }
            });
            ui.ctx().request_repaint_after(web_time::Duration::from_millis(250));
            footer(ui, "", |ui| {
                if theme::buttons(ui, vec![Btn::secondary("Cancelar").tip("Esc: deja de leer; lo que ya costó la lectura se cobra igual")]).is_some() {
                    cancel = true;
                }
            });
        }
        Phase::Failed(why) => {
            middle(ui, body_h, |ui| {
                theme::icon("triangle-alert", 22.0, theme::err())
                    .paint_at(ui, egui::Rect::from_center_size(ui.cursor().center_top() + Vec2::new(0.0, 11.0), Vec2::splat(22.0)));
                ui.add_space(30.0);
                ui.label(RichText::new("No se pudo leer el capítulo").font(theme::semi(theme::fs_lg())));
                ui.add_space(2.0);
                ui.add(egui::Label::new(RichText::new(&why).size(theme::fs_md()).color(theme::muted())).wrap());
                if rv.charge > 0.0 {
                    ui.label(RichText::new(rv.cost_line()).size(theme::fs_sm()).color(theme::muted()));
                }
            });
            footer(ui, "", |ui| {
                match theme::buttons(
                    ui,
                    vec![Btn::secondary("Cancelar").tip("Esc"), Btn::primary("Reintentar").icon("rotate-ccw").tip("Leer el capítulo otra vez")],
                ) {
                    Some(0) => cancel = true,
                    Some(_) => cmds.extend(app.state.glossary_again()),
                    None => {}
                }
            });
        }
        Phase::Ready | Phase::Sending if rv.empty() => {
            middle(ui, body_h, |ui| {
                ui.label(RichText::new("No hay nada que revisar").font(theme::semi(theme::fs_lg())));
                ui.add_space(2.0);
                ui.label(
                    RichText::new("La lectura no encontró nombres ni términos y la obra todavía no tiene glosario.").size(theme::fs_md()).color(theme::muted()),
                );
                ui.label(RichText::new(rv.cost_line()).size(theme::fs_sm()).color(theme::muted()));
                ui.add_space(10.0);
                if Btn::quiet("Agregar término").icon("plus").size(Size::Sm).tip("Un nombre o término que quieras fijar antes de traducir").show(ui).clicked()
                {
                    rv.add();
                }
            });
            ok |= enter(ui);
            footer(ui, "", |ui| {
                match theme::buttons(
                    ui,
                    vec![Btn::secondary("Cancelar").tip("Esc"), Btn::primary("Traducir").paid().icon("languages").tip("Paso 2 de 2: traducción (Enter)").loading(rv.phase == Phase::Sending)],
                ) {
                    Some(0) => cancel = true,
                    Some(_) => ok = true,
                    None => {}
                }
            });
        }
        Phase::Ready | Phase::Sending => {
            toolbar(ui, rv);
            ui.add_space(10.0);
            let table_h = (full.bottom() - ui.cursor().top() - foot_h).max(100.0);
            table(ui, rv, table_h);
            // (Ctrl+Z with no cell typing: the last row change undone)
            let typing = ui.memory(|m| m.focused().is_some());
            if !typing && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Z)) {
                rv.undo();
            }
            ok |= enter(ui);
            let bad = rv.problems().len();
            let count = match bad {
                0 => rv.count_line(),
                1 => format!("{} Corrige 1 fila antes de aprobar.", rv.count_line()),
                n => format!("{} Corrige {n} filas antes de aprobar.", rv.count_line()),
            };
            let busy = rv.phase == Phase::Sending;
            let can_undo = !rv.undo.is_empty();
            let mut undo = false;
            footer(ui, &count, |ui| {
                match theme::buttons(
                    ui,
                    vec![
                        Btn::secondary("Cancelar").tip("Esc: no se traduce; lo que costó la lectura ya se cobró"),
                        Btn::primary("Aprobar y traducir").paid().icon("languages").tip("Paso 2 de 2: traducción (Enter)").loading(busy),
                    ],
                ) {
                    Some(0) => cancel = true,
                    Some(_) => ok = true,
                    None => {}
                }
                ui.add_space(8.0);
                if Btn::quiet("Deshacer")
                    .icon("undo-2")
                    .size(Size::Sm)
                    .tip("Ctrl+Z: el último cambio de una fila")
                    .disabled((!can_undo).then_some("Nada que deshacer"))
                    .show(ui)
                    .clicked()
                {
                    undo = true;
                }
            });
            if undo {
                rv.undo();
            }
        }
    }
    (ok, cancel)
}

/// Enter with no cell typing: approve.
fn enter(ui: &egui::Ui) -> bool {
    ui.memory(|m| m.focused().is_none()) && ui.input(|i| i.key_pressed(egui::Key::Enter))
}

/// A state's words centred in the room the table would take.
fn middle(ui: &mut egui::Ui, h: f32, add: impl FnOnce(&mut egui::Ui)) {
    let w = ui.available_width();
    ui.allocate_ui_with_layout(Vec2::new(w, h), egui::Layout::top_down(egui::Align::Center), |ui| {
        ui.set_min_size(Vec2::new(w, h));
        ui.add_space((h * 0.32).max(20.0));
        ui.set_max_width(w.min(560.0));
        add(ui);
    });
}

/// The bottom line: what approving does on the left, the buttons on the right (laid right to left).
fn footer(ui: &mut egui::Ui, said: &str, add: impl FnOnce(&mut egui::Ui)) {
    let (said, fix) = said.split_once(" Corrige ").map_or((said.to_string(), String::new()), |(a, b)| (a.to_string(), format!("Corrige {b}")));
    ui.add_space(8.0);
    ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), theme::H), egui::Layout::right_to_left(egui::Align::Center), |ui| {
        add(ui);
        if !said.is_empty() {
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.label(RichText::new(&said).size(theme::fs_md()).color(theme::text()));
                if !fix.is_empty() {
                    ui.label(RichText::new(&fix).size(theme::fs_md()).color(theme::err()));
                }
            });
        }
    });
}

fn toolbar(ui: &mut egui::Ui, rv: &mut Review) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let te = theme::edit(ui, egui::TextEdit::singleline(&mut rv.search).id_salt("glossary-search").desired_width(240.0).hint_text("Buscar un término"));
        te.widget_info(|| egui::WidgetInfo::labeled(egui::Role::SearchInput, true, "Buscar un término"));
        if rv.langs.len() > 1 {
            ui.add_space(6.0);
            let names: Vec<String> = rv.langs.iter().map(|l| l.to_uppercase()).collect();
            let items: Vec<(Seg, &str, bool)> =
                names.iter().zip(&rv.langs).map(|(n, l)| (Seg::Text(n.as_str()), "Las traducciones en este idioma", *l == rv.lang)).collect();
            if let Some(i) = theme::group(ui, &items) {
                rv.lang = rv.langs[i].clone();
            }
        }
        let proposes = rv.rows.iter().any(|r| matches!(r.kind, Kind::Changed | Kind::New));
        let mut bulk = None;
        theme::at_right(ui, "glossary-bulk", |ui| {
            let why = (!proposes).then_some("La lectura no propone cambios");
            bulk = theme::buttons(
                ui,
                vec![
                    Btn::secondary("Mantener el glosario actual")
                        .size(Size::Sm)
                        .tip("Nada de lo propuesto entra; los términos nuevos quedan fuera")
                        .disabled(why),
                    Btn::secondary("Aceptar todas las propuestas")
                        .size(Size::Sm)
                        .icon("check")
                        .tip("Cada término nuevo entra y cada cambio propuesto se acepta")
                        .disabled(why),
                ],
            );
        });
        match bulk {
            Some(0) => rv.keep_all(),
            Some(_) => rv.accept_all(),
            None => {}
        }
    });
}

/// The columns' widths: the marker, Término, Actual, Propuesta, the row's buttons.
fn widths(w: f32) -> [f32; 5] {
    let rest = (w - MARK_W - ACTS_W - GAP * 4.0).max(300.0);
    [MARK_W, rest * 0.34, rest * 0.31, rest * 0.35, ACTS_W]
}

fn table(ui: &mut egui::Ui, rv: &mut Review, h: f32) {
    let w = ui.available_width();
    let cols = widths(w - 14.0);
    // ---- the header, outside the scroll: it stays
    let lang = rv.lang.clone();
    let several = rv.langs.len() > 1;
    let heads = [
        String::new(),
        "Término".to_string(),
        if several { format!("Actual, {}", lang.to_uppercase()) } else { "Actual".into() },
        if several { format!("Propuesta, {}", lang.to_uppercase()) } else { "Propuesta".into() },
        String::new(),
    ];
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = GAP;
        for (t, cw) in heads.iter().zip(cols) {
            ui.allocate_ui_with_layout(Vec2::new(cw, 18.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.set_min_width(cw);
                ui.add_space(2.0);
                ui.add(egui::Label::new(RichText::new(t).size(theme::fs_sm()).color(theme::muted())).truncate());
            });
        }
    });
    ui.add_space(3.0);
    let y = ui.cursor().top();
    ui.painter().hline(ui.max_rect().x_range(), y, egui::Stroke::new(1.0, theme::line()));
    ui.add_space(2.0);
    let [changed, new, same, added] = rv.parts();
    let problems = rv.problems();
    let searching = !rv.search.trim().is_empty();
    let mut acts = vec![];
    let mut fold = false;
    let mut add = false;
    let focus = rv.focus.take();
    egui::ScrollArea::vertical().id_salt("glossary-rows").max_height(h - 30.0).min_scrolled_height(h - 30.0).auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        if changed.is_empty() && new.is_empty() && same.is_empty() && searching {
            ui.add_space(12.0);
            ui.label(RichText::new(format!("Ningún término tiene «{}».", rv.search.trim())).size(theme::fs_md()).color(theme::muted()));
        }
        for i in changed.iter().chain(&new) {
            row(ui, rv, *i, &cols, &lang, problems.get(i), focus == Some(*i), &mut acts);
        }
        if !same.is_empty() {
            if !changed.is_empty() || !new.is_empty() {
                ui.add_space(6.0);
            }
            let open = rv.same_open || searching;
            let n = same.len();
            let words = if n == 1 { "1 término sin cambios".to_string() } else { format!("{n} términos sin cambios") };
            let (rect, r) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 32.0), egui::Sense::click());
            if r.hovered() {
                ui.painter().rect_filled(rect, egui::CornerRadius::same(theme::radius().saturating_sub(2)), theme::raise());
            }
            theme::icon(if open { "chevron-down" } else { "chevron-right" }, 15.0, theme::muted())
                .paint_at(ui, egui::Rect::from_center_size(egui::pos2(rect.left() + 14.0, rect.center().y), Vec2::splat(15.0)));
            ui.painter().text(
                egui::pos2(rect.left() + 30.0, rect.center().y),
                egui::Align2::LEFT_CENTER,
                &words,
                FontId::proportional(theme::fs_md()),
                theme::muted(),
            );
            let r = r.on_hover_text(if open { "Plegar" } else { "Ver los términos que se quedan como están" });
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &words));
            if r.clicked() && !searching {
                fold = true;
            }
            if open {
                for i in &same {
                    row(ui, rv, *i, &cols, &lang, problems.get(i), focus == Some(*i), &mut acts);
                }
            }
        }
        if !added.is_empty() {
            ui.add_space(6.0);
        }
        for i in &added {
            row(ui, rv, *i, &cols, &lang, problems.get(i), focus == Some(*i), &mut acts);
        }
        ui.add_space(8.0);
        if Btn::quiet("Agregar término").icon("plus").size(Size::Sm).tip("Una fila nueva al final").show(ui).clicked() {
            add = true;
        }
        ui.add_space(8.0);
    });
    if fold {
        rv.same_open = !rv.same_open;
    }
    for a in acts {
        match a {
            Act::Accept(i) => rv.accept(i),
            Act::Keep(i) => rv.keep_current(i),
            Act::Remove(i) => rv.remove(i),
            Act::Restore(i) => rv.restore(i),
            Act::Editing => rv.editing(),
            Act::Edit(i, l, t) => rv.edit(i, &l, t),
        }
    }
    if add {
        rv.search.clear();
        rv.add();
    }
}

/// The marker of a row: its word and colour, by what it is and what it will do.
fn marker(r: &Row) -> (&'static str, egui::Color32) {
    match (r.kind, r.removed) {
        (_, true) if r.had() => ("Se quita", theme::err()),
        (_, true) => ("Fuera", theme::muted()),
        (Kind::Changed, _) => ("Cambia", theme::accent()),
        (Kind::New, _) => ("Nuevo", theme::ok()),
        (Kind::Added, _) => ("Tuyo", theme::ok()),
        (Kind::Same, _) if r.effect() == Effect::Changes => ("Editado", theme::accent()),
        (Kind::Same, _) => ("Igual", theme::muted()),
    }
}

#[allow(clippy::too_many_arguments)]
fn row(ui: &mut egui::Ui, rv: &Review, i: usize, cols: &[f32; 5], lang: &str, problem: Option<&(String, String)>, focus: bool, acts: &mut Vec<Act>) {
    let r = &rv.rows[i];
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, ROW_H), egui::Sense::hover());
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(Vec2::new(0.0, 3.0))).layout(egui::Layout::left_to_right(egui::Align::Min)));
    let ui = &mut child;
    ui.spacing_mut().item_spacing.x = GAP;
    let x: Vec<f32> = cols
        .iter()
        .scan(rect.left(), |at, cw| {
            let here = *at;
            *at += cw + GAP;
            Some(here)
        })
        .collect();
    let cell = |k: usize, h: f32| egui::Rect::from_min_size(egui::pos2(x[k], rect.top() + 3.0), Vec2::new(cols[k], h));
    let p = ui.painter().clone();
    p.hline(rect.x_range(), rect.bottom() - 0.5, egui::Stroke::new(1.0, theme::line().gamma_multiply(0.6)));
    // ---- the marker
    let (word, tint) = marker(r);
    p.text(cell(0, CELLS_H).left_center(), egui::Align2::LEFT_CENTER, word, theme::semi(theme::fs_xs()), tint);
    let bad_original = problem.filter(|(f, _)| f == "original").map(|p| p.1.clone());
    let bad_words = problem.filter(|(f, _)| f == "traduccion").map(|p| p.1.clone());
    let struck = |c: egui::Color32| egui::TextFormat {
        font_id: FontId::proportional(theme::fs_md()),
        color: c,
        strikethrough: egui::Stroke::new(1.0, c),
        ..Default::default()
    };
    // ---- Término: written by the person on a row of their own, else as it is
    if r.kind == Kind::Added && !r.removed {
        let mut t = r.original.clone();
        let mut sub = ui.new_child(egui::UiBuilder::new().max_rect(cell(1, CELLS_H)).layout(egui::Layout::left_to_right(egui::Align::Center)));
        let te = theme::edit(
            &mut sub,
            egui::TextEdit::singleline(&mut t).id_salt(("gl-orig", i)).desired_width(cols[1] - 12.0).hint_text("El original, como en la raw"),
        );
        te.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Término"));
        if bad_original.is_some() {
            sub.painter().rect_stroke(
                te.rect.expand(1.0),
                egui::CornerRadius::same(theme::radius()),
                egui::Stroke::new(1.0, theme::err()),
                egui::StrokeKind::Outside,
            );
        }
        if focus {
            te.request_focus();
            te.scroll_to_me(Some(egui::Align::Center));
        }
        if te.gained_focus() {
            acts.push(Act::Editing);
        }
        if te.changed() {
            acts.push(Act::Edit(i, String::new(), t));
        }
    } else {
        let c = if r.removed { theme::muted() } else { theme::text() };
        let job = if r.removed {
            egui::text::LayoutJob::single_section(r.original.clone(), struck(c))
        } else {
            egui::text::LayoutJob::simple_singleline(r.original.clone(), theme::semi(theme::fs_md()), c)
        };
        let g = ui.fonts_mut(|f| f.layout_job(job));
        let at = cell(1, CELLS_H);
        p.with_clip_rect(at).galley(egui::pos2(at.left() + 2.0, at.center().y - g.size().y / 2.0), g, c);
        if focus {
            ui.scroll_to_rect(rect, Some(egui::Align::Center));
        }
    }
    // ---- under it: the error, or its context and page
    let under = egui::Rect::from_min_size(egui::pos2(x[1], rect.top() + 3.0 + CELLS_H + 2.0), Vec2::new(cols[1] + GAP + cols[2] + GAP + cols[3], UNDER_H));
    if let Some(e) = bad_original.clone().or(bad_words.clone()) {
        p.with_clip_rect(under).text(
            under.left_center() + Vec2::new(2.0, 0.0),
            egui::Align2::LEFT_CENTER,
            e,
            FontId::proportional(theme::fs_xs()),
            theme::err(),
        );
    } else {
        let mut said = r.context.clone();
        if let Some(pg) = &r.page {
            said = if said.is_empty() { format!("Aparece en {pg}") } else { format!("{said}. Aparece en {pg}") };
        }
        if !said.is_empty() {
            p.with_clip_rect(under).text(
                under.left_center() + Vec2::new(2.0, 0.0),
                egui::Align2::LEFT_CENTER,
                said,
                FontId::proportional(theme::fs_xs()),
                theme::muted(),
            );
        }
    }
    // ---- Actual: the glossary's words, crossed out when they go
    let now = r.current.get(lang).cloned().unwrap_or_default();
    let at = cell(2, CELLS_H);
    if now.is_empty() {
        p.text(
            egui::pos2(at.left() + 2.0, at.center().y),
            egui::Align2::LEFT_CENTER,
            "Sin término",
            FontId::proportional(theme::fs_sm()),
            theme::muted().gamma_multiply(0.8),
        );
    } else {
        let goes = r.removed || r.chosen.get(lang).is_some_and(|c| c.trim() != now.trim());
        let job = if goes {
            egui::text::LayoutJob::single_section(now.clone(), struck(theme::muted()))
        } else {
            egui::text::LayoutJob::simple_singleline(now.clone(), FontId::proportional(theme::fs_md()), theme::text())
        };
        let g = ui.fonts_mut(|f| f.layout_job(job));
        p.with_clip_rect(at).galley(egui::pos2(at.left() + 2.0, at.center().y - g.size().y / 2.0), g, theme::muted());
    }
    // ---- Propuesta: what will be written, typed in place; the part that changes lit
    let at = cell(3, CELLS_H);
    let chosen = r.chosen.get(lang).cloned().unwrap_or_default();
    if r.removed {
        let g = ui.fonts_mut(|f| f.layout_job(egui::text::LayoutJob::single_section(chosen.clone(), struck(theme::muted()))));
        p.with_clip_rect(at).galley(egui::pos2(at.left() + 2.0, at.center().y - g.size().y / 2.0), g, theme::muted());
    } else {
        let mut t = chosen.clone();
        let was = now.clone();
        let lit = theme::accent().gamma_multiply(0.28);
        let mut layouter = |ui: &egui::Ui, buf: &dyn egui::TextBuffer, wrap: f32| {
            let text = buf.as_str();
            let plain = egui::TextFormat { font_id: FontId::proportional(theme::fs_md()), color: theme::text(), ..Default::default() };
            let mut job = egui::text::LayoutJob { wrap: egui::text::TextWrapping { max_width: wrap, max_rows: 1, ..Default::default() }, ..Default::default() };
            match changed_span(&was, text).filter(|_| !was.is_empty()) {
                Some((a, b)) => {
                    let byte = |c: usize| text.char_indices().nth(c).map_or(text.len(), |(i, _)| i);
                    let (a, b) = (byte(a), byte(b));
                    job.append(&text[..a], 0.0, plain.clone());
                    job.append(&text[a..b], 0.0, egui::TextFormat { background: lit, ..plain.clone() });
                    job.append(&text[b..], 0.0, plain);
                }
                None => job.append(text, 0.0, plain),
            }
            ui.fonts_mut(|f| f.layout_job(job))
        };
        let mut sub = ui.new_child(egui::UiBuilder::new().max_rect(at).layout(egui::Layout::left_to_right(egui::Align::Center)));
        let hint = if r.had() { "Sin traducción" } else { "La traducción" };
        let edited = r.edited.contains(lang);
        let te = theme::edit(
            &mut sub,
            egui::TextEdit::singleline(&mut t).id_salt(("gl-tr", i, lang.to_string())).desired_width(cols[3] - 34.0).hint_text(hint).layouter(&mut layouter),
        );
        let name = format!("Propuesta de {}", r.original);
        te.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, &name));
        if bad_words.is_some() {
            sub.painter().rect_stroke(
                te.rect.expand(1.0),
                egui::CornerRadius::same(theme::radius()),
                egui::Stroke::new(1.0, theme::err()),
                egui::StrokeKind::Outside,
            );
        }
        if focus && r.kind != Kind::Added {
            te.request_focus();
        }
        // (the mark's room is always there: a cell edited doesn't get narrower)
        let (ic, resp) = sub.allocate_exact_size(Vec2::splat(16.0), egui::Sense::hover());
        if edited {
            theme::icon("pencil", 13.0, theme::accent()).paint_at(&sub, ic);
            resp.on_hover_text("Editado a mano");
        }
        if te.gained_focus() {
            acts.push(Act::Editing);
        }
        if te.changed() {
            acts.push(Act::Edit(i, lang.to_string(), t));
        }
    }
    // ---- the row's buttons
    let mut sub = ui.new_child(egui::UiBuilder::new().max_rect(cell(4, CELLS_H)).layout(egui::Layout::left_to_right(egui::Align::Center)));
    sub.spacing_mut().item_spacing.x = 2.0;
    let on = theme::accent();
    let off = theme::muted();
    if r.removed {
        let tip = if r.had() { "Volver a ponerlo en el glosario" } else { "Agregarlo otra vez" };
        if Btn::icon_only("rotate-ccw", tip).size(Size::Sm).show(&mut sub).clicked() {
            acts.push(Act::Restore(i));
        }
        return;
    }
    match r.kind {
        Kind::Changed => {
            if Btn::icon_only("check", "Aceptar la propuesta").size(Size::Sm).tint(if r.takes_proposal() { on } else { off }).show(&mut sub).clicked() {
                acts.push(Act::Accept(i));
            }
            if Btn::icon_only("undo-2", "Mantener la actual").size(Size::Sm).tint(if r.keeps_current() { on } else { off }).show(&mut sub).clicked() {
                acts.push(Act::Keep(i));
            }
            if Btn::icon_only("trash-2", "Quitarlo del glosario").size(Size::Sm).show(&mut sub).clicked() {
                acts.push(Act::Remove(i));
            }
        }
        Kind::New => {
            if Btn::icon_only("check", "Aceptar la propuesta").size(Size::Sm).tint(if r.takes_proposal() { on } else { off }).show(&mut sub).clicked() {
                acts.push(Act::Accept(i));
            }
            if Btn::icon_only("trash-2", "No agregarlo").size(Size::Sm).show(&mut sub).clicked() {
                acts.push(Act::Remove(i));
            }
        }
        Kind::Same => {
            if r.effect() == Effect::Changes && Btn::icon_only("undo-2", "Mantener la actual").size(Size::Sm).show(&mut sub).clicked() {
                acts.push(Act::Keep(i));
            }
            if Btn::icon_only("trash-2", "Quitarlo del glosario").size(Size::Sm).show(&mut sub).clicked() {
                acts.push(Act::Remove(i));
            }
        }
        Kind::Added => {
            if Btn::icon_only("trash-2", "Quitar esta fila").size(Size::Sm).show(&mut sub).clicked() {
                acts.push(Act::Remove(i));
            }
        }
    }
}
