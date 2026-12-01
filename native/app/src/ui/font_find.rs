//! Buscar fuente, the tool of the Herramientas row: on the page, a click takes a square of the base and a drag that
//! rectangle, and the zone stays with its handles; in the panel, five fonts by Capishot's finder (fontfind.rs) drawn with their
//! look, hovering one shows it on the selected text uncommitted, choosing one opens "Qué hago con esta fuente".

use eframe::egui::{self, Color32, Pos2, Rect, RichText, Sense, Stroke, Vec2};

use crate::app::CapikomaApp;
use crate::fontfind::{self, Ask, DRAG_FROM, Filter, Held, Sheet};
use crate::state::Dialog;
use crate::theme::{self, Btn, Seg, Size};

use super::type_panel::{self, SaveTo};

const HANDLE: f32 = 8.0;
const PICTURE_H: f32 = 46.0;
const GAP_H: f32 = 22.0;
const CROP_H: f32 = 84.0;
/// How long a search goes before the panel says why: the first after a server start builds the index.
const SLOW: f64 = 1.5;
/// Qué hago con esta fuente: three cards a row, and the before and after's boxes.
const SHEET_W: f32 = 600.0;
const CARD_H: f32 = 64.0;
const PREVIEW_BOX_H: f32 = 84.0;

fn lang_of(app: &CapikomaApp) -> String {
    app.state.nav.layer.clone()
}

fn pane_at(panes: &[(String, Rect)], at: Pos2) -> Option<&(String, Rect)> {
    panes.iter().find(|(_, r)| r.contains(at))
}

/// The words a zone shows its options with: the selected text's; else the text on that zone, which is its guion entry's.
fn zone_words(app: &CapikomaApp, lang: &str, zone: fontfind::Frac) -> String {
    use crate::editor::Target;
    let Some(o) = app.editor.open.as_ref() else { return String::new() };
    let from_id = |id: &u64| o.texts.get(id).map(|s| s.text.clone());
    let picked = match app.editor.target(lang) {
        Target::Texts(ids) => ids.first().and_then(from_id),
        Target::Words(id, _) => from_id(&id),
        Target::Next => None,
    };
    if let Some(t) = picked {
        return fontfind::words_of(&t);
    }
    let Some((w, h)) = app.editor.page_size() else { return String::new() };
    let (w, h) = (f64::from(w), f64::from(h));
    let (x0, y0, x1, y1) = (zone[0] * w, zone[1] * h, (zone[0] + zone[2]) * w, (zone[1] + zone[3]) * h);
    let pre = format!("lang_{lang}/");
    let mut best: Option<(f64, &str, &str)> = None;
    for s in o.texts.values().filter(|s| s.path.starts_with(&pre)) {
        let [bx, by, bw, bh] = s.bounds;
        let share = ((x1.min(bx + bw) - x0.max(bx)).max(0.0) * (y1.min(by + bh) - y0.max(by)).max(0.0)) / (bw * bh).max(1.0);
        // (the same share: the same text every time)
        if share > 0.5 && best.is_none_or(|(b, p, _)| share > b || (share == b && s.path.as_str() < p)) {
            best = Some((share, &s.path, &s.text));
        }
    }
    best.map_or_else(String::new, |(_, _, t)| fontfind::words_of(t))
}

/// A search on the zone in place; `skip`: the options kept, "5 más".
fn search(app: &mut CapikomaApp, ctx: &egui::Context, work: &str, chapter: &str, page: &str, skip: usize) {
    let lang = lang_of(app);
    preview_off(app);
    let Some(zone) = app.editor.panel.find.zone else { return };
    let words = zone_words(app, &lang, zone);
    let prefer = type_panel::work_families(app);
    let client = app.client.clone();
    app.editor.panel.find.search(&client, ctx, &Ask { work, chapter, page, words: &words, prefer: &prefer, skip });
}

/// The tool's area over every pane, before Capishot and the panes read this frame's press.
pub fn over_panes(app: &mut CapikomaApp, ui: &egui::Ui, area: Rect, panes: &[(String, Rect)], work: &str, chapter: &str, page: &str) {
    let ctx = ui.ctx().clone();
    app.editor.panel.find.here = Some((work.to_string(), chapter.to_string(), page.to_string()));
    if let Some((ms, n)) = app.editor.panel.find.take_in(&ctx) {
        crate::telemetry::record(crate::telemetry::Ev::new("flow").s("what", "font_find").n("ms", ms).n("n", n as f64));
    }
    if !app.editor.panel.find.on {
        return;
    }
    // (only Textos has its row: on another step the tool ends)
    if app.state.step().lang.is_none() || app.state.step().id == "review" {
        preview_off(app);
        let lang = lang_of(app);
        if let Err(e) = app.editor.set_text_tool(None, &lang) {
            log::warn!("Buscar fuente: {e}");
        }
        return;
    }
    let free = app.state.dialog.is_none();
    if free && !ctx.egui_wants_keyboard_input() && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
        preview_off(app);
        let lang = lang_of(app);
        if let Err(e) = app.editor.set_text_tool(Some(crate::editor::TextTool::Select), &lang) {
            app.state.toast(e, true);
        }
        return;
    }
    egui::Area::new(egui::Id::unique("font-find-page")).order(egui::Order::Foreground).fixed_pos(area.min).constrain(false).show(&ctx, |ui| {
        let r = ui.allocate_response(area.size(), Sense::click_and_drag());
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Buscar fuente sobre la página"));
        pointer(app, ui, &r, panes, work, chapter, page);
        draw(app, ui, &r, panes);
    });
}

fn handle_rect(p: Pos2) -> Rect {
    Rect::from_center_size(p, Vec2::splat(HANDLE))
}

fn pointer(app: &mut CapikomaApp, ui: &egui::Ui, r: &egui::Response, panes: &[(String, Rect)], work: &str, chapter: &str, page: &str) {
    let ctx = ui.ctx().clone();
    let ppp = ctx.pixels_per_point();
    let Some(at) = ctx.pointer_latest_pos() else { return };
    let Some((view, rect)) = pane_at(panes, at).cloned().or_else(|| app.editor.panel.find.held.and_then(|_| panes.first().cloned())) else { return };
    // ---- the wheel and the hand, as with Seleccionar
    if r.hovered() {
        let (zoom, scroll) = ui.input(|i| (i.zoom_delta(), i.smooth_scroll_delta));
        let factor = zoom * (scroll.y / 400.0).exp();
        if (factor - 1.0).abs() > 1e-4 {
            app.editor.zoom_in_pane(rect, at, factor, ppp);
        }
    }
    let hand = ui.input(|i| i.pointer.middle_down() || i.key_down(egui::Key::Space));
    if hand {
        app.editor.pan_panes(ui.input(|i| i.pointer.delta()), ppp);
        ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
        return;
    }
    let Some(f) = app.editor.frac_in_pane(rect, at) else { return };
    let f = [f[0].clamp(0.0, 1.0), f[1].clamp(0.0, 1.0)];
    let find = &mut app.editor.panel.find;
    // ---- a press: on a handle, that handle; anywhere else, a new zone
    if r.hovered() && ui.input(|i| i.pointer.primary_pressed()) {
        let hit = find
            .zone
            .and_then(|z| fontfind::handles(z).iter().position(|h| app_point(&app.editor, rect, *h).is_some_and(|p| handle_rect(p).expand(3.0).contains(at))));
        let find = &mut app.editor.panel.find;
        find.held = Some(hit.map_or(Held::New { from: f, at }, Held::Handle));
        // (the base under the press; a view with the page's work on it reads the raw under it)
        find.view = if view == "up" { "up".into() } else { "raw".into() };
    }
    let find = &mut app.editor.panel.find;
    match find.held {
        Some(Held::Handle(i)) => {
            if let Some(z) = find.zone {
                find.zone = Some(fontfind::adjust(z, i, f));
            }
        }
        Some(Held::New { from, at: from_at }) if from_at.distance(at) >= DRAG_FROM => {
            find.zone = Some(fontfind::drag_zone(from, f));
        }
        _ => {}
    }
    if !ui.input(|i| i.pointer.primary_released()) {
        return;
    }
    let Some(held) = app.editor.panel.find.held.take() else { return };
    if let Held::New { from, at: from_at } = held
        && from_at.distance(at) < DRAG_FROM
    {
        let raw = app.state.pg.data.ready().and_then(|d| d.raw_size).or_else(|| app.editor.page_size().map(|(w, h)| [w, h])).unwrap_or([1000, 1000]);
        app.editor.panel.find.zone = Some(fontfind::click_zone(from, raw));
    }
    search(app, &ctx, work, chapter, page, 0);
}

fn app_point(editor: &crate::editor::Editor, rect: Rect, f: [f64; 2]) -> Option<Pos2> {
    editor.frac_point(rect, f)
}

fn draw(app: &CapikomaApp, ui: &egui::Ui, r: &egui::Response, panes: &[(String, Rect)]) {
    let find = &app.editor.panel.find;
    let ctx = ui.ctx();
    let at = ctx.pointer_latest_pos().filter(|_| r.hovered());
    let mut over_handle = false;
    for (_, rect) in panes {
        let painter = ui.painter().with_clip_rect(*rect);
        let Some(z) = find.zone else { continue };
        let (Some(a), Some(b)) = (app.editor.frac_point(*rect, [z[0], z[1]]), app.editor.frac_point(*rect, [z[0] + z[2], z[1] + z[3]])) else { continue };
        let zone = Rect::from_two_pos(a, b);
        painter.rect_stroke(zone, 0.0, Stroke::new(3.0, Color32::from_black_alpha(90)), egui::StrokeKind::Outside);
        painter.rect_stroke(zone, 0.0, Stroke::new(1.5, theme::accent()), egui::StrokeKind::Outside);
        for h in fontfind::handles(z) {
            let Some(p) = app.editor.frac_point(*rect, h) else { continue };
            let box_ = handle_rect(p);
            painter.rect_filled(box_, 1.0, Color32::WHITE);
            painter.rect_stroke(box_, 1.0, Stroke::new(1.0, theme::accent()), egui::StrokeKind::Inside);
            over_handle |= at.is_some_and(|q| box_.expand(3.0).contains(q));
        }
    }
    // ---- the square a click would take
    if let (Some(q), None, false) = (at, find.held, over_handle)
        && let Some((_, rect)) = pane_at(panes, q)
        && let Some(f) = app.editor.frac_in_pane(*rect, q)
    {
        let raw = app.state.pg.data.ready().and_then(|d| d.raw_size).or_else(|| app.editor.page_size().map(|(w, h)| [w, h])).unwrap_or([1000, 1000]);
        let z = fontfind::click_zone(f, raw);
        if let (Some(a), Some(b)) = (app.editor.frac_point(*rect, [z[0], z[1]]), app.editor.frac_point(*rect, [z[0] + z[2], z[1] + z[3]])) {
            ui.painter().with_clip_rect(*rect).rect_stroke(
                Rect::from_two_pos(a, b),
                0.0,
                Stroke::new(1.0, theme::accent().gamma_multiply(0.7)),
                egui::StrokeKind::Outside,
            );
        }
    }
    if at.is_some() {
        ctx.set_cursor_icon(if over_handle { egui::CursorIcon::Grab } else { egui::CursorIcon::Crosshair });
        ctx.request_repaint();
    }
}

// ---- the panel

/// The preview on what's selected let go: one step undone, and out of Ctrl+Y.
pub fn preview_off(app: &mut CapikomaApp) {
    if app.editor.panel.find.previewed.take().is_none() {
        return;
    }
    app.editor.undo(false);
    app.editor.forget_undone();
}

/// The look of option `i` on this page, from `from`.
fn look_of(app: &CapikomaApp, i: usize, from: &crate::textstyle::Look) -> Option<crate::textstyle::Look> {
    let find = &app.editor.panel.find;
    let (page_w, _) = app.editor.page_size()?;
    Some(find.options.get(i)?.said.look(from, find.base_w, page_w, app.editor.page_dpi()))
}

fn preview_on(app: &mut CapikomaApp, lang: &str, i: usize) {
    use crate::editor::Target;
    let target = app.editor.target(lang);
    let Target::Texts(ids) = target else { return };
    // (a step undone waits for Ctrl+Y: the preview would take it away)
    if app.editor.has_undone() {
        return;
    }
    let old = app.editor.text_look(lang);
    let Some(new) = look_of(app, i, &old) else { return };
    fetch(app, i);
    app.editor.begin_step();
    let done = app.editor.look_on(&ids, None, &old, &new, "font-find-preview");
    app.editor.end_step();
    match done {
        Ok(()) => app.editor.panel.find.previewed = Some(i),
        Err(e) => log::warn!("a font's preview: {e}"),
    }
}

/// Option `i`'s font file on its way to this page.
fn fetch(app: &mut CapikomaApp, i: usize) {
    let Some(file) = app.editor.panel.find.options.get(i).and_then(|o| o.said.file.clone()) else { return };
    let client = app.client.clone();
    let ctx = app.editor.panel.ctx.clone();
    if let Some(ctx) = ctx {
        app.editor.panel.fetch_font(&client, &ctx, &file);
    }
}

fn open_sheet(app: &mut CapikomaApp, i: usize) {
    preview_off(app);
    app.state.dialog = Some(Dialog::FontChoice(Box::new(Sheet::new(i))));
}

fn plain_line(ui: &mut egui::Ui, words: &str) {
    ui.add(egui::Label::new(RichText::new(words).size(theme::fs_sm()).color(theme::muted())).wrap());
}

/// The tool's place in the panel: where the Texto block goes while it's in hand.
pub fn list(app: &mut CapikomaApp, ui: &mut egui::Ui, lang: &str) {
    let Some((work, chapter, page)) = app.editor.panel.find.here.clone() else { return };
    let ctx = ui.ctx().clone();
    let row_w = ui.available_width() - 12.0;
    egui::ScrollArea::vertical().id_salt("font-find-list").auto_shrink([false, false]).show(ui, |ui| {
        ui.set_width(row_w);
        options(app, ui, lang, &ctx, row_w, &work, &chapter, &page);
    });
}

#[allow(clippy::too_many_arguments)]
fn options(app: &mut CapikomaApp, ui: &mut egui::Ui, lang: &str, ctx: &egui::Context, row_w: f32, work: &str, chapter: &str, page: &str) {
    // ---- what it looks at
    let (mut filter, mut plain) = (app.editor.panel.find.filter, app.editor.panel.find.plain);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let items = [
            (Seg::Text("Toda la biblioteca"), "Busca en todas las fuentes del estudio", filter == Filter::All),
            (Seg::Text("De la obra"), "Solo las fuentes que esta obra ya usa", filter == Filter::Work),
        ];
        match theme::group_of(ui, &items, 26.0) {
            Some(0) => filter = Filter::All,
            Some(1) => filter = Filter::Work,
            _ => {}
        }
        let tip = "Las mismas fuentes sin contorno, degradado ni sombra";
        let b = Btn::secondary("Sin efectos").size(Size::Sm).tip(tip);
        if (if plain { b.tint(theme::accent()) } else { b }).show(ui).clicked() {
            plain = !plain;
        }
    });
    let find = &mut app.editor.panel.find;
    if filter != find.filter || plain != find.plain {
        (find.filter, find.plain) = (filter, plain);
        find.options.clear();
        search(app, ctx, work, chapter, page, 0);
    }
    ui.add_space(8.0);
    let find = &app.editor.panel.find;
    // ---- what's said instead of a list
    if find.zone.is_none() {
        plain_line(ui, "Haz clic en las letras de la página o arrastra un rectángulo a su alrededor. Se lee la base, nunca lo tipeado.");
        return;
    }
    if let Some(e) = find.error.clone() {
        plain_line(ui, &format!("No se pudo buscar: {e}"));
        return;
    }
    if let Some(since) = find.busy {
        ui.horizontal(|ui| {
            ui.add(egui::Spinner::new().size(14.0).color(theme::muted()));
            let slow = since.elapsed().as_secs_f64() > SLOW;
            ui.label(
                RichText::new(if slow { "Preparando la biblioteca de fuentes: solo tarda tras reiniciar el servidor" } else { "Buscando" })
                    .size(theme::fs_sm())
                    .color(theme::muted()),
            );
        });
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
        ui.add_space(6.0);
    }
    if find.empty {
        plain_line(ui, "Aquí no se ven letras. Prueba con un rectángulo más ajustado.");
        return;
    }
    // ---- the zone, to compare
    if let Some(t) = &find.crop {
        let s = t.size_vec2();
        let k = (row_w / s.x).min(CROP_H / s.y);
        let (rect, _) = ui.allocate_exact_size(Vec2::new(row_w, s.y * k), Sense::hover());
        ui.painter().image(t.id(), Rect::from_min_size(rect.min, s * k), Rect::from_min_max(Pos2::ZERO, egui::pos2(1.0, 1.0)), Color32::WHITE);
        ui.add_space(6.0);
    }
    if find.options.first().is_some_and(|o| o.said.mixed) {
        plain_line(ui, "Hay letras de varios tamaños: estas opciones son para las más grandes.");
        ui.add_space(4.0);
    }
    // ---- the options
    let work_fonts = type_panel::work_families(app);
    let mut hover = None;
    let mut chosen = None;
    let find = &app.editor.panel.find;
    for (i, o) in find.options.iter().enumerate() {
        let lines = if o.gap.is_some() { 2.0 } else { 1.0 };
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(row_w, PICTURE_H + 20.0 * lines + if o.gap.is_some() { GAP_H } else { 0.0 } + 6.0), Sense::click());
        let of_work = work_fonts.iter().any(|f| f == &o.said.family);
        let name = format!("Opción {}: {}", i + 1, o.said.family);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name.clone()));
        if resp.hovered() {
            ui.painter().rect_filled(rect, theme::radius() as f32, theme::panel2());
            hover = Some(i);
        }
        let mut y = rect.top() + 2.0;
        if let Some(t) = &o.tex {
            let s = t.size_vec2();
            let k = (row_w - 8.0) / s.x;
            let pic = Rect::from_min_size(egui::pos2(rect.left() + 4.0, y), Vec2::new(row_w - 8.0, (s.y * k).min(PICTURE_H)));
            ui.painter().image(t.id(), pic, Rect::from_min_max(Pos2::ZERO, egui::pos2(1.0, 1.0)), Color32::WHITE);
        }
        y += PICTURE_H + 2.0;
        // ---- its key, its name, how close; the marks at the end
        let line = |ui: &egui::Ui, y: f32, x: f32, words: &str, color: Color32, end: bool| {
            let align = if end { egui::Align2::RIGHT_TOP } else { egui::Align2::LEFT_TOP };
            ui.painter().text(egui::pos2(x, y), align, words, egui::FontId::proportional(theme::fs_xs()), color)
        };
        let key = line(ui, y, rect.left() + 4.0, &format!("{}", i + 1), theme::muted(), false);
        let sure = fontfind::sure_words(o.said.distance);
        let mark = if of_work { format!("{sure}, de la obra") } else { sure.to_string() };
        let end = line(ui, y, rect.right() - 4.0, &mark, if of_work { theme::accent() } else { theme::muted() }, true);
        let room = end.left() - key.right() - 16.0;
        let shown = crate::ui::library::ellipsize(&o.said.family, (room / 6.2).max(8.0) as usize);
        line(ui, y, key.right() + 8.0, &shown, theme::text(), false);
        y += 18.0;
        if let Some(words) = fontfind::lacks_words(&o.said.lacks) {
            let caps = if o.said.caps_only { ". Solo mayúsculas" } else { "" };
            line(ui, y, rect.left() + 4.0, &format!("{words}{caps}"), theme::err(), false);
            if let Some(g) = &o.gap {
                let s = g.size_vec2();
                let k = GAP_H / s.y;
                let pic = Rect::from_min_size(egui::pos2(rect.left() + 4.0, y + 18.0), Vec2::new((s.x * k).min(row_w - 8.0), GAP_H));
                ui.painter().image(g.id(), pic, Rect::from_min_max(Pos2::ZERO, egui::pos2(pic.width() / (s.x * k), 1.0)), Color32::WHITE);
            }
        } else if o.said.caps_only {
            line(ui, y, rect.left() + 4.0, "Solo mayúsculas", theme::muted(), false);
        }
        if resp.clicked() {
            chosen = Some(i);
        }
    }
    // ---- 1 to 5
    // (a button pressed keeps the focus: only a field being written takes the digits)
    if chosen.is_none() && app.state.dialog.is_none() && !ctx.egui_wants_keyboard_input() {
        const KEYS: [egui::Key; 5] = [egui::Key::Num1, egui::Key::Num2, egui::Key::Num3, egui::Key::Num4, egui::Key::Num5];
        let n = app.editor.panel.find.options.len();
        chosen = KEYS.iter().take(n).position(|k| ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, *k)));
    }
    let more = app.editor.panel.find.more;
    let busy = app.editor.panel.find.busy.is_some();
    if more > 0 && !app.editor.panel.find.options.is_empty() {
        ui.add_space(4.0);
        let n = more.min(fontfind::PAGE);
        if Btn::secondary(&format!("{n} más")).size(Size::Sm).disabled(busy.then_some("Buscando")).tip("Las siguientes de la lista").show(ui).clicked() {
            let skip = app.editor.panel.find.options.len();
            search(app, ctx, work, chapter, page, skip);
        }
    }
    // ---- the preview follows the pointer, on a text selected
    let want = if app.state.dialog.is_none() { hover } else { None };
    if app.editor.panel.find.previewed != want {
        preview_off(app);
        if let Some(i) = want {
            preview_on(app, lang, i);
        }
    }
    app.editor.panel.find.hover = hover;
    if let Some(i) = chosen {
        open_sheet(app, i);
    }
}

// ---- Qué hago con esta fuente

/// The sheet: the font, a before and after on a real text of the page, the work's tags as cards (each name in its own
/// font, how many texts of the page follow it) with Nueva etiqueta as one more, and what's applied in one row. It grows
/// with what it holds: no scroll of its own. -> (done, cancelled).
pub fn sheet(app: &mut CapikomaApp, ui: &mut egui::Ui, d: &Sheet) -> (bool, bool) {
    use crate::editor::Target;
    ui.set_width(SHEET_W);
    let lang = lang_of(app);
    let Some(o) = app.editor.panel.find.options.get(d.at).map(|o| (o.said.clone(), o.tex.clone())) else { return (false, true) };
    let (said, tex) = o;
    let mut s = d.clone();
    ui.label(RichText::new("Qué hago con esta fuente").font(theme::semi(theme::fs_xl())));
    ui.add_space(8.0);
    if let Some(t) = &tex {
        let k = (SHEET_W / t.size_vec2().x).min(1.0);
        ui.image((t.id(), t.size_vec2() * k));
        ui.add_space(2.0);
    }
    ui.label(RichText::new(&said.family).size(theme::fs_md()).color(theme::muted()));
    ui.add_space(10.0);
    // ---- the tags as cards; the one hovered or chosen is what the before shows
    let tags: Vec<crate::api::Tag> = app.state.pg.tags().to_vec();
    let target = app.editor.target(&lang);
    let mut hovered: Option<String> = None;
    ui.label(RichText::new("Guardarla en una etiqueta").size(theme::fs_sm()).color(theme::muted()));
    ui.add_space(4.0);
    let cols = 3usize;
    let gap = 8.0;
    let card_w = ((SHEET_W - gap * (cols - 1) as f32) / cols as f32).floor();
    let mut cells: Vec<Option<&crate::api::Tag>> = tags.iter().map(Some).collect();
    cells.push(None);
    for row in cells.chunks(cols) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for cell in row {
                let (on, r) = match cell {
                    Some(tag) => {
                        let on = s.save && !s.new && s.update.as_deref() == Some(tag.name.as_str());
                        (on, tag_card(app, ui, tag, on, card_w))
                    }
                    None => {
                        let on = s.save && s.new;
                        (on, new_card(ui, &mut s.name, on, card_w))
                    }
                };
                if r.hovered() {
                    hovered = cell.map(|t| t.name.clone());
                }
                if r.clicked() {
                    match cell {
                        // (the card chosen again: not saved in any tag)
                        _ if on => s.save = false,
                        Some(tag) => {
                            s.save = true;
                            s.new = false;
                            s.update = Some(tag.name.clone());
                        }
                        None => {
                            s.save = true;
                            s.new = true;
                        }
                    }
                }
            }
        });
        ui.add_space(gap);
    }
    // ---- before and after, on a real text of the page
    let shown = hovered.or_else(|| s.update.clone().filter(|_| s.save && !s.new));
    let before_file = match shown.as_deref().and_then(|n| tags.iter().find(|t| t.name == n)) {
        Some(tag) => type_panel::sample_file(app, tag),
        None => current_file(app, &lang, &target),
    };
    let words = sample_words(app, &lang, &target);
    ui.add_space(2.0);
    let half = ((SHEET_W - gap) / 2.0).floor();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for (label, file) in [("Antes", before_file.clone()), ("Después", said.file.clone())] {
            let (rect, _) = ui.allocate_exact_size(Vec2::new(half, PREVIEW_BOX_H), egui::Sense::hover());
            ui.painter().rect_filled(rect, theme::radius(), theme::panel2());
            ui.painter().text(rect.left_top() + Vec2::new(10.0, 8.0), egui::Align2::LEFT_TOP, label, egui::FontId::proportional(theme::fs_xs()), theme::muted());
            let room = egui::Rect::from_min_max(rect.left_top() + Vec2::new(10.0, 24.0), rect.right_bottom() - Vec2::new(10.0, 8.0));
            match file.as_deref().and_then(|f| app.editor.panel.previews.get(f, &words)) {
                Some(t) => {
                    let k = (room.width() / t.size_vec2().x).min(room.height() / t.size_vec2().y).min(1.0);
                    let at = egui::Rect::from_min_size(egui::pos2(room.left(), room.center().y - t.size_vec2().y * k / 2.0), t.size_vec2() * k);
                    ui.painter().image(t.id(), at, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), theme::text());
                }
                None => {
                    ui.painter().text(room.left_center(), egui::Align2::LEFT_CENTER, &words, egui::FontId::proportional(theme::fs_lg()), theme::muted());
                }
            }
        }
    });
    ui.add_space(10.0);
    // ---- what's applied, in one row
    let selected = !matches!(target, Target::Next);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        ui.checkbox(&mut s.apply, if selected { "Aplicar al texto seleccionado" } else { "Aplicar a los próximos textos" });
        ui.add_enabled_ui(s.save, |ui| {
            let items = [
                (Seg::Text("Solo la fuente"), "La etiqueta cambia de fuente y conserva lo demás", !s.whole),
                (Seg::Text("Todo el estilo"), "También el color, el contorno, el degradado y la sombra", s.whole),
            ];
            match theme::group_of(ui, &items, 26.0) {
                Some(0) => s.whole = false,
                Some(1) => s.whole = true,
                _ => {}
            }
        });
    });
    let tags: Vec<String> = tags.iter().map(|t| t.name.clone()).collect();
    ui.add_space(8.0);
    // (its line is always there: what's chosen doesn't move the buttons)
    let joins = !type_panel::work_families(app).iter().any(|f| f == &said.family);
    let names = tags.clone();
    let missing = s.missing(|n| names.iter().any(|t| crate::guion::norm_tag(t) == crate::guion::norm_tag(n)));
    let note = if joins { format!("{} se suma a las fuentes de la obra.", said.family) } else { "Ya es una fuente de la obra.".to_string() };
    let mut done = false;
    let mut cancel = false;
    // (the note and the buttons in one row: what's missing on hover of Hecho)
    ui.allocate_ui_with_layout(Vec2::new(SHEET_W, theme::H), egui::Layout::right_to_left(egui::Align::Center), |ui| {
        match theme::buttons(ui, vec![Btn::secondary("Cancelar").tip("Esc"), Btn::primary("Hecho").disabled(missing).tip("Un Ctrl+Z lo deshace todo")]) {
            Some(0) => cancel = true,
            Some(_) => done = missing.is_none(),
            None => {}
        }
        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.add(egui::Label::new(RichText::new(note).size(theme::fs_sm()).color(theme::muted())).truncate());
        });
    });
    if done {
        if let Some(file) = said.file.clone() {
            let client = app.client.clone();
            let ctx = ui.ctx().clone();
            app.editor.panel.fetch_font(&client, &ctx, &file);
        }
        let old = app.editor.text_look(&lang);
        if let Some(look) = look_of(app, d.at, &old) {
            let save =
                s.save.then(|| (if s.new { SaveTo::New(s.name.trim().to_string()) } else { SaveTo::Update(s.update.clone().unwrap_or_default()) }, s.whole));
            type_panel::choose_look(app, &lang, s.apply, &look, said.file.as_deref(), save);
        }
        return (false, true);
    }
    if s != *d
        && let Some(Dialog::FontChoice(x)) = &mut app.state.dialog
    {
        **x = s;
    }
    (false, cancel)
}

/// A tag as a card: its name in its own font, how many texts of the page follow it. -> its response.
fn tag_card(app: &mut CapikomaApp, ui: &mut egui::Ui, tag: &crate::api::Tag, on: bool, w: f32) -> egui::Response {
    let (rect, r) = ui.allocate_exact_size(Vec2::new(w, CARD_H), egui::Sense::click());
    card_ground(ui, rect, on, r.hovered());
    let name = crate::guion::tag_shown(&tag.name);
    let file = type_panel::sample_file(app, tag);
    let room = egui::Rect::from_min_max(rect.left_top() + Vec2::new(10.0, 8.0), egui::pos2(rect.right() - 10.0, rect.top() + 36.0));
    match file.and_then(|f| app.editor.panel.previews.get(&f, &name)) {
        Some(t) => {
            let k = (room.width() / t.size_vec2().x).min(room.height() / t.size_vec2().y).min(1.0);
            let at = egui::Rect::from_min_size(egui::pos2(room.left(), room.center().y - t.size_vec2().y * k / 2.0), t.size_vec2() * k);
            ui.painter().image(t.id(), at, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), theme::text());
        }
        None => {
            ui.painter().text(room.left_center(), egui::Align2::LEFT_CENTER, &name, theme::semi(theme::fs_lg()), theme::text());
        }
    }
    let n = type_panel::followers(app, &tag.name);
    let said = match n {
        0 => "Ningún texto de esta página".to_string(),
        1 => "1 texto de esta página".to_string(),
        n => format!("{n} textos de esta página"),
    };
    ui.painter().text(rect.left_bottom() + Vec2::new(10.0, -10.0), egui::Align2::LEFT_BOTTOM, said, egui::FontId::proportional(theme::fs_xs()), theme::muted());
    theme::ring(ui, &r);
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, format!("Guardarla en {name}")));
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Nueva etiqueta as one more card; chosen, its name is written right there.
fn new_card(ui: &mut egui::Ui, name: &mut String, on: bool, w: f32) -> egui::Response {
    let (rect, r) = ui.allocate_exact_size(Vec2::new(w, CARD_H), egui::Sense::click());
    card_ground(ui, rect, on, r.hovered());
    if on {
        let field = egui::Rect::from_min_max(rect.left_top() + Vec2::new(8.0, 8.0), egui::pos2(rect.right() - 8.0, rect.top() + 34.0));
        let e = ui.put(field, egui::TextEdit::singleline(name).hint_text("Nombre: GRITO, CARTEL").desired_width(field.width()));
        e.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Nombre de la etiqueta nueva"));
        if name.is_empty() && !e.has_focus() {
            e.request_focus();
        }
        ui.painter().text(rect.left_bottom() + Vec2::new(10.0, -10.0), egui::Align2::LEFT_BOTTOM, "Etiqueta nueva", egui::FontId::proportional(theme::fs_xs()), theme::muted());
    } else {
        let at = egui::Rect::from_center_size(egui::pos2(rect.left() + 20.0, rect.center().y), Vec2::splat(16.0));
        theme::icon("plus", 16.0, theme::muted()).paint_at(ui, at);
        ui.painter().text(egui::pos2(at.right() + 8.0, rect.center().y), egui::Align2::LEFT_CENTER, "Nueva etiqueta", egui::FontId::proportional(theme::fs_md()), theme::text());
    }
    theme::ring(ui, &r);
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, "Guardarla en una etiqueta nueva"));
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn card_ground(ui: &egui::Ui, rect: egui::Rect, on: bool, hover: bool) {
    let fill = if on { theme::raise2() } else if hover { theme::raise() } else { theme::panel2() };
    let line = if on { egui::Stroke::new(1.5, theme::accent()) } else { egui::Stroke::new(1.0, theme::line()) };
    ui.painter().rect(rect, theme::radius(), fill, line, egui::StrokeKind::Inside);
}

/// The text the before and after show: the selected one's first line, else the page's first text's; a few words.
fn sample_words(app: &CapikomaApp, lang: &str, target: &crate::editor::Target) -> String {
    use crate::editor::Target;
    let open = app.editor.open.as_ref();
    let from_id = |id: &u64| open.and_then(|o| o.texts.get(id)).map(|s| s.text.clone());
    let text = match target {
        Target::Texts(ids) => ids.first().and_then(from_id),
        Target::Words(id, _) => from_id(id),
        Target::Next => None,
    }
    .or_else(|| open.and_then(|o| crate::replica::in_order(&o.texts, lang).first().map(|(_, s)| s.text.clone())))
    .unwrap_or_else(|| "¡Oye, espera!".to_string());
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let cut: String = line.chars().take(28).collect();
    if cut.chars().count() < line.chars().count() { format!("{}…", cut.trim_end()) } else { cut }
}

/// The font file of what's selected now (or of the page's first text): the before when no tag is shown.
fn current_file(app: &CapikomaApp, lang: &str, target: &crate::editor::Target) -> Option<String> {
    use crate::editor::Target;
    let open = app.editor.open.as_ref()?;
    let id = match target {
        Target::Texts(ids) => ids.first().copied(),
        Target::Words(id, _) => Some(*id),
        Target::Next => None,
    }
    .or_else(|| crate::replica::in_order(&open.texts, lang).first().map(|(id, _)| *id))?;
    let family = open.texts.get(&id)?.font.clone();
    type_panel::file_of_family(app, &family)
}
