//! The side panel's tool rows (icon, name, key, the i) and the modal the i opens, in the app's dialog look.

use eframe::egui::{self, CornerRadius, RichText, Stroke, Vec2};

use crate::app::CapikomaApp;
use crate::state::{Cmd, Load};
use crate::theme::{self, Btn, Kind, Size};
use crate::tools::{self, Takes, Tool};

const ROW_H: f32 = 28.0;
const SIDE: f32 = 10.0;

/// One row of a tool list. `Out::picked` is the whole row's click or Enter, `Out::help` its i's.
#[must_use = "a row does nothing until shown"]
pub struct Row<'a> {
    tool: Tool,
    /// The words when they say more than its name ("Aplicar correcciones (3)").
    label: Option<&'a str>,
    on: bool,
    kind: Kind,
    why_not: Option<&'a str>,
    loading: bool,
}

#[derive(Default)]
pub struct Out {
    pub picked: bool,
    pub help: bool,
}

impl<'a> Row<'a> {
    /// A tool in the hand: no frame until it is hovered or chosen.
    pub fn tool(tool: Tool, on: bool) -> Self {
        Row { tool, label: None, on, kind: Kind::Quiet, why_not: None, loading: false }
    }
    /// An action: framed, as a button is.
    pub fn action(tool: Tool) -> Self {
        Row { tool, label: None, on: false, kind: Kind::Secondary, why_not: None, loading: false }
    }
    pub fn primary(mut self, on: bool) -> Self {
        if on {
            self.kind = Kind::Primary;
        }
        self
    }
    pub fn label(mut self, l: &'a str) -> Self {
        self.label = Some(l);
        self
    }
    pub fn disabled(mut self, why_not: Option<&'a str>) -> Self {
        self.why_not = why_not;
        self
    }
    pub fn loading(mut self, on: bool) -> Self {
        self.loading = on;
        self
    }

    pub fn show(self, ui: &mut egui::Ui) -> Out {
        let h = self.tool.help();
        let enabled = self.why_not.is_none();
        let sense = if enabled && !self.loading { egui::Sense::click() } else { egui::Sense::hover() };
        let (rect, mut r) = ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW_H), sense);
        let name = self.label.unwrap_or(h.name);
        let look = theme::look_of(enabled, self.loading, r.hovered(), r.is_pointer_button_down_on());
        let (fill, line, ink) = theme::paint(if self.on { Kind::SegOn } else { self.kind }, look);
        if ui.is_rect_visible(rect) {
            let corners = CornerRadius::same(theme::radius());
            // (the chosen one: the theme's selected fill, a full line around it and its icon in the accent)
            let line = if self.on { theme::line2() } else { line };
            ui.painter().rect(rect, corners, fill, Stroke::new(if line == egui::Color32::TRANSPARENT { 0.0 } else { 1.0 }, line), egui::StrokeKind::Inside);
            if r.has_focus() && theme::keyboard_focus(ui.ctx()) {
                ui.painter().rect_stroke(
                    rect.expand(2.0),
                    CornerRadius::same(theme::radius() + 2),
                    Stroke::new(2.0, theme::focus()),
                    egui::StrokeKind::Outside,
                );
            }
            let at = egui::Rect::from_center_size(egui::pos2(rect.left() + SIDE + 8.0, rect.center().y), Vec2::splat(16.0));
            if self.loading {
                egui::Spinner::new().size(14.0).color(ink).paint_at(ui, at);
            } else {
                let tint = if self.on && look != theme::Look::Disabled { theme::accent() } else { ink };
                theme::icon(h.icon, 16.0, tint).paint_at(ui, at);
            }
            let font = if self.on { theme::semi(theme::fs_md()) } else { egui::FontId::proportional(theme::fs_md()) };
            let g = ui.painter().layout_no_wrap(name.to_owned(), font, ink);
            ui.painter().galley(egui::pos2(at.right() + 10.0, rect.center().y - g.size().y / 2.0), g, ink);
            // (its key, or what it costs: read before pressing)
            if let Some(k) = h.key.or(self.tool.price()) {
                let quiet = if self.kind == Kind::Primary && !self.on { ink } else { theme::muted() };
                ui.painter().text(
                    egui::pos2(rect.right() - 34.0, rect.center().y),
                    egui::Align2::RIGHT_CENTER,
                    k,
                    egui::FontId::proportional(theme::fs_sm()),
                    quiet,
                );
            }
        }
        let tip = match (self.why_not, self.tool.price().and(h.cost)) {
            (Some(why), _) => why.to_string(),
            (None, Some(cost)) => format!("{}. {cost}", h.tip),
            (None, None) => h.tip.to_string(),
        };
        r = r.on_hover_text(tip);
        if enabled && !self.loading {
            r = r.on_hover_cursor(egui::CursorIcon::PointingHand);
        }
        let label = name.to_owned();
        let selected = self.on;
        r.widget_info(|| egui::WidgetInfo::selected(egui::accesskit::Role::Button, enabled, selected, &label));
        // (the i over the row's end: it gets the click there, and the Tab after the row's)
        let tip = format!("Ayuda: {}", h.name);
        let i_rect = egui::Rect::from_center_size(egui::pos2(rect.right() - 16.0, rect.center().y), Vec2::splat(Size::Sm.h()));
        let mut i = Btn::icon_only("info", &tip).size(Size::Sm);
        if self.kind == Kind::Primary && !self.on && enabled {
            i = i.tint(ink);
        }
        let ir = ui.scope_builder(egui::UiBuilder::new().max_rect(i_rect), |ui| i.show(ui)).inner;
        if ir.clicked() {
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique("tool-help-from"), ir.id));
        }
        Out { picked: r.clicked(), help: ir.clicked() }
    }
}

/// A key pressed for a tool, wherever the pointer is (Capishot takes its own only over the canvas): never while
/// something else has the keyboard. Taken here, so the canvas doesn't get it too. "Mayús+M" is with Shift, "M" without.
pub fn key_pressed(app: &CapikomaApp, ui: &egui::Ui, key: &str) -> bool {
    let (shift, name) = key.strip_prefix("Mayús+").map_or((false, key), |k| (true, k));
    // (with a colour's picker open, I is its dropper)
    let free = app.state.pg.help.is_none()
        && !app.state.pg.step_help
        && !app.editor.writing()
        && ui.ctx().memory(|m| m.focused().is_none())
        && !(key == "I" && super::color::picker_is_open(ui.ctx()));
    free && egui::Key::from_name(name)
        .is_some_and(|k| ui.input_mut(|i| i.modifiers.shift == shift && i.consume_key(if shift { egui::Modifiers::SHIFT } else { egui::Modifiers::NONE }, k)))
}

/// What a [`mini`] button shows.
pub struct Mini<'a> {
    pub icon: &'a str,
    /// For the screen reader (and the tests).
    pub name: &'a str,
    pub tip: &'a str,
    /// At full strength though the pointer isn't on it.
    pub strong: bool,
    /// Its own colour (done, armed).
    pub tint: Option<egui::Color32>,
}

/// A small icon button at a fixed place, no layout: quiet until `strong`.
pub fn mini(ui: &mut egui::Ui, rect: egui::Rect, id: egui::Id, m: Mini<'_>) -> egui::Response {
    let Mini { icon, name, tip, strong, tint } = m;
    let r = ui.interact(rect, id, egui::Sense::click());
    if ui.is_rect_visible(rect) {
        if r.hovered() {
            ui.painter().rect_filled(rect, CornerRadius::same(theme::radius().saturating_sub(2)), theme::raise());
        }
        let ink = tint.unwrap_or(if strong || r.hovered() { theme::text() } else { theme::muted().gamma_multiply(0.55) });
        theme::icon(icon, 14.0, ink).paint_at(ui, egui::Rect::from_center_size(rect.center(), Vec2::splat(14.0)));
        theme::ring(ui, &r);
    }
    let name = name.to_owned();
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
    r.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A slider in `width`: its name, the slider, its value, on one line.
#[allow(clippy::too_many_arguments)]
pub fn slider(ui: &mut egui::Ui, name: &str, value: &mut f32, range: std::ops::RangeInclusive<f32>, suffix: &str, tip: &str, log: bool, width: f32) -> bool {
    ui.allocate_ui_with_layout(Vec2::new(width, 24.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.set_width(width);
        ui.spacing_mut().item_spacing.x = 4.0;
        ui.add_space(2.0);
        let label = ui.painter().layout_no_wrap(name.to_owned(), egui::FontId::proportional(theme::fs_xs()), theme::muted());
        let (lab, _) = ui.allocate_exact_size(Vec2::new(label.size().x, 20.0), egui::Sense::hover());
        ui.painter().galley(egui::pos2(lab.left(), lab.center().y - label.size().y / 2.0), label, theme::muted());
        ui.spacing_mut().interact_size = Vec2::new(40.0, 20.0);
        // (the value's box is about this wide: the slider takes what it leaves, never past `width`)
        ui.spacing_mut().slider_width = (ui.available_width() - 74.0).max(20.0);
        let r = ui.add(egui::Slider::new(value, range).logarithmic(log).suffix(suffix).integer());
        r.on_hover_text(tip).on_disabled_hover_text(tip).changed()
    })
    .inner
}

/// How high a tool's cell is in a grid.
pub const CELL_H: f32 = 26.0;

/// A tool of a grid, `width` wide: its icon, its short name, its key quiet at the right; its long name in the tooltip.
/// -> picked, by the pointer or Enter.
pub fn cell(ui: &mut egui::Ui, tool: Tool, on: bool, width: f32, grey: bool) -> bool {
    let h = tool.help();
    let (rect, r) = ui.allocate_exact_size(Vec2::new(width, CELL_H), egui::Sense::click());
    let look = theme::look_of(true, false, r.hovered(), r.is_pointer_button_down_on());
    let (fill, _, ink) = theme::paint(if on { Kind::SegOn } else { Kind::Quiet }, look);
    let ink = if grey { theme::muted().gamma_multiply(0.7) } else { ink };
    if ui.is_rect_visible(rect) {
        let line = if on { Stroke::new(1.0, theme::line2()) } else { Stroke::NONE };
        ui.painter().rect(rect, CornerRadius::same(theme::radius()), fill, line, egui::StrokeKind::Inside);
        theme::ring(ui, &r);
        let at = egui::Rect::from_center_size(egui::pos2(rect.left() + 16.0, rect.center().y), Vec2::splat(15.0));
        theme::icon(h.icon, 15.0, if on { theme::accent() } else { ink }).paint_at(ui, at);
        let font = if on { theme::semi(theme::fs_sm()) } else { egui::FontId::proportional(theme::fs_sm()) };
        let g = ui.painter().layout_no_wrap(tool.short().to_owned(), font, ink);
        ui.painter().galley(egui::pos2(at.right() + 7.0, rect.center().y - g.size().y / 2.0), g, ink);
        if let Some(k) = h.key {
            ui.painter().text(
                egui::pos2(rect.right() - 8.0, rect.center().y),
                egui::Align2::RIGHT_CENTER,
                k,
                egui::FontId::proportional(theme::fs_xs()),
                theme::muted(),
            );
        }
    }
    let name = tool.short().to_owned();
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, &name));
    let tip = match h.key {
        Some(k) => format!("{} ({k})", h.tip),
        None => h.tip.to_string(),
    };
    r.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// A group's tiny label, a quiet hint beside it when there is one, its i at the end. -> the i pressed.
pub fn group_label(ui: &mut egui::Ui, name: &str, hint: Option<&str>) -> bool {
    let h = 18.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), h), egui::Sense::hover());
    ui.painter().text(
        egui::pos2(rect.left() + 2.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        name,
        egui::FontId::proportional(theme::fs_xs()),
        theme::muted(),
    );
    if let Some(words) = hint {
        ui.painter().text(
            egui::pos2(rect.right() - 24.0, rect.center().y),
            egui::Align2::RIGHT_CENTER,
            words,
            egui::FontId::proportional(theme::fs_xs()),
            theme::text(),
        );
    }
    let tip = format!("Ayuda: {name}");
    let i = egui::Rect::from_center_size(egui::pos2(rect.right() - 9.0, rect.center().y), Vec2::splat(18.0));
    let m = Mini { icon: "info", name: &tip, tip: &tip, strong: true, tint: None };
    let r = mini(ui, i, egui::Id::unique(("group-i", name.to_string())), m);
    if r.clicked() {
        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique("tool-help-from"), r.id));
    }
    r.clicked()
}

/// The ways several texts line up, with their icons and names.
const ALIGNS: [(&str, &str, &str); 6] = [
    ("left", "align-start-vertical", "Alinear bordes izquierdos"),
    ("center", "align-center-vertical", "Alinear centros horizontales"),
    ("right", "align-end-vertical", "Alinear bordes derechos"),
    ("top", "align-start-horizontal", "Alinear bordes superiores"),
    ("middle", "align-center-horizontal", "Alinear centros verticales"),
    ("bottom", "align-end-horizontal", "Alinear bordes inferiores"),
];

/// Seleccionar's small bar under the selected text: its angle to type or drag, and back to 0. With several chosen, under
/// all of them: their angle (they turn together) and the ways to line them up to each other.
pub fn angle_bar(app: &mut CapikomaApp, ctx: &egui::Context) {
    if app.state.screen != crate::state::Screen::Page || app.state.config.is_some() || app.editor.full() {
        return;
    }
    let Some(lang) = app.editor.panel.lang.clone() else { return };
    let ids = match app.editor.select_one(&lang) {
        Some(id) => vec![id],
        None => app.editor.select_several(&lang),
    };
    let Some(&id) = ids.first() else { return };
    let several = ids.len() > 1;
    let (Some(b), Some(xf), Some(angle)) = (app.editor.texts_box(&ids), app.editor.xform, app.editor.text_angle(id)) else { return };
    let bx = egui::Rect::from_two_pos(xf.to_screen([b[0], b[1]]), xf.to_screen([b[2], b[3]]));
    let area = xf.canvas_rect();
    if !bx.intersects(area) {
        return;
    }
    const GAP: f32 = 8.0;
    let area_id = egui::Id::unique("angle-bar");
    let size = ctx.data(|d| d.get_temp::<Vec2>(area_id)).unwrap_or(Vec2::new(96.0, 34.0));
    let y = if bx.bottom() + GAP + size.y <= area.bottom() { bx.bottom() + GAP } else { (bx.top() - GAP - size.y - 30.0).max(area.top() + GAP) };
    let x = (bx.center().x - size.x / 2.0).clamp(area.left() + GAP, (area.right() - size.x - GAP).max(area.left() + GAP));
    let frame = egui::Frame::new()
        .fill(theme::panel())
        .stroke(Stroke::new(1.0, theme::line2()))
        .corner_radius(CornerRadius::same(theme::radius() + 2))
        .inner_margin(egui::Margin::same(3));
    let mut typed = angle;
    let mut to_zero = false;
    let mut align = None;
    let r = egui::Area::new(area_id).order(egui::Order::Middle).fixed_pos(egui::pos2(x, y)).show(ctx, |ui| {
        frame.show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let field = ui.add(egui::DragValue::new(&mut typed).range(-360.0..=360.0).speed(0.5).max_decimals(1).suffix("°"));
                let label = "Ángulo";
                field.widget_info(|| egui::WidgetInfo::labeled(egui::Role::SpinButton, true, label));
                let field = field.on_hover_text("Ángulo del texto: escríbelo o arrástralo");
                if field.changed() {
                    app.editor.panel.held = true;
                }
                let slanted = ids.iter().any(|i| app.editor.text_slanted(*i));
                let why = (angle.abs() < 0.005 && !slanted).then_some("Ya está derecho");
                let tip = if slanted { "Enderezar: vuelve a 0° y quita la inclinación (de trapecio a rectángulo)" } else { "Volver a 0°" };
                to_zero = Btn::icon_only("rotate-ccw", tip).size(Size::Sm).disabled(why).show(ui).clicked();
                if several {
                    ui.add_space(4.0);
                    for (how, icon, name) in ALIGNS {
                        if Btn::icon_only(icon, name).size(Size::Sm).show(ui).clicked() {
                            align = Some(how);
                        }
                    }
                }
            });
        });
    });
    ctx.data_mut(|d| d.insert_temp(area_id, r.response.rect.size()));
    app.editor.panel.handle_rects.push(r.response.rect);
    let to = if to_zero && several {
        for i in &ids {
            if app.editor.text_slanted(*i)
                && let Err(e) = app.editor.set_text_angle(*i, 0.0)
            {
                app.state.toast(format!("No se pudo enderezar el texto: {e}"), true);
            }
        }
        Some(0.0)
    } else if to_zero {
        Some(0.0)
    } else { (typed - angle).abs().gt(&0.005).then_some(typed) };
    if let Some(to) = to {
        let r = if several { app.editor.turn_texts(&ids, to) } else { app.editor.set_text_angle(id, to) };
        if let Err(e) = r {
            app.state.toast(format!("No se pudo girar el texto: {e}"), true);
        }
    }
    if let Some(how) = align
        && let Err(e) = app.editor.align_texts(&ids, how)
    {
        app.state.toast(format!("No se pudieron alinear los textos: {e}"), true);
    }
}

/// Perspectiva's floating bar, just under the transform box and following it (above it when it doesn't fit, always inside the
/// canvas, never over the box): the corners in pairs or each on its own, Aplicar, Cancelar, Quitar; Enter and Esc too.
pub fn perspective_bar(app: &mut CapikomaApp, ctx: &egui::Context) {
    if app.state.screen != crate::state::Screen::Page || app.state.config.is_some() || app.editor.full() || !app.editor.perspective_open() {
        return;
    }
    let (Some(q), Some(xf)) = (app.editor.perspective_quad(), app.editor.xform) else { return };
    let lang = app.editor.panel.lang.clone().unwrap_or_default();
    let selected = app.editor.active_text(&lang);
    let has = selected.is_some_and(|id| app.editor.open.as_ref().and_then(|o| o.texts.get(&id)).is_some_and(|s| s.quad.is_some()));
    let pts = q.map(|p| xf.to_screen(p));
    let bx = egui::Rect::from_points(&pts);
    let area = xf.canvas_rect();
    const GAP: f32 = 10.0;
    let id = egui::Id::unique("perspective-bar");
    let size = ctx.data(|d| d.get_temp::<Vec2>(id)).unwrap_or(Vec2::new(360.0, 44.0));
    let y = if bx.bottom() + GAP + size.y <= area.bottom() {
        bx.bottom() + GAP
    } else if bx.top() - GAP - size.y >= area.top() {
        bx.top() - GAP - size.y
    } else {
        area.bottom() - size.y - GAP
    };
    let x = (bx.center().x - size.x / 2.0).clamp(area.left() + GAP, (area.right() - size.x - GAP).max(area.left() + GAP));
    let frame = egui::Frame::new()
        .fill(theme::panel())
        .stroke(Stroke::new(1.0, theme::line2()))
        .corner_radius(CornerRadius::same(theme::radius() + 2))
        .inner_margin(egui::Margin::same(6))
        .shadow(egui::Shadow { offset: [0, 4], blur: 12, spread: 0, color: egui::Color32::from_black_alpha(70) });
    let free = app.editor.panel.persp_free;
    let enter = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
    let esc = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    let r = egui::Area::new(id).order(egui::Order::Middle).fixed_pos(egui::pos2(x, y)).show(ctx, |ui| {
        frame.show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let items = [
                    (theme::Seg::Text("Perspectiva"), "Las esquinas se mueven en pares", !free),
                    (theme::Seg::Text("Libre"), "Cada esquina se mueve sola", free),
                ];
                match theme::group_of(ui, &items, 24.0) {
                    Some(0) => app.editor.panel.persp_free = false,
                    Some(1) => app.editor.panel.persp_free = true,
                    _ => {}
                }
                if Btn::primary("Aplicar").size(Size::Sm).tip("Dejar el texto así (Enter)").show(ui).clicked() || enter {
                    app.editor.end_perspective(true);
                }
                if Btn::secondary("Cancelar").size(Size::Sm).tip("Dejarlo como estaba (Esc)").show(ui).clicked() || esc {
                    app.editor.end_perspective(false);
                }
                if has && Btn::quiet("Quitar").size(Size::Sm).tip("Volver a dejar el texto plano").show(ui).clicked() {
                    app.editor.end_perspective(false);
                    if let Some(id) = selected
                        && let Err(e) = app.editor.flatten_text(id)
                    {
                        app.state.toast(format!("No se pudo quitar la perspectiva: {e}"), true);
                    }
                }
            });
        });
    });
    ctx.data_mut(|d| d.insert_temp(id, r.response.rect.size()));
}

/// The floating bar by the selection (Limpieza, a selection tool in hand): under it, above it when it doesn't fit, always
/// inside the canvas, following zoom and pan; the same actions as the list's rows.
pub fn selection_bar(app: &mut CapikomaApp, ctx: &egui::Context) {
    if app.state.screen != crate::state::Screen::Page || app.state.config.is_some() || app.editor.full() || app.state.step().id != "clean" {
        return;
    }
    if !app.editor.clean_tool.is_some_and(crate::editor::CleanTool::selects) {
        return;
    }
    // (Selección de texto has Capishot's bar on the canvas)
    if app.editor.clean_tool == Some(crate::editor::CleanTool::TextPieces) {
        return;
    }
    let (Some(b), Some(xf)) = (app.editor.selection_bounds(), app.editor.xform) else { return };
    if app.editor.bar_closed == Some(b) {
        return;
    }
    // (Mayús or Alt held: the next zone is being added or taken off, and it may be right under the bar)
    if ctx.input(|i| i.modifiers.shift || i.modifiers.alt) {
        return;
    }
    let sel = xf.doc_rect([b[0] as f64, b[1] as f64, b[2] as f64, b[3] as f64]);
    let area = xf.canvas_rect();
    if !sel.intersects(area) {
        return;
    }
    const GAP: f32 = 8.0;
    let id = egui::Id::unique("selection-bar");
    let size = ctx.data(|d| d.get_temp::<Vec2>(id)).unwrap_or(Vec2::new(360.0, 46.0));
    let y = if sel.bottom() + GAP + size.y <= area.bottom() {
        sel.bottom() + GAP
    } else if sel.top() - GAP - size.y >= area.top() {
        sel.top() - GAP - size.y
    } else {
        area.bottom() - size.y - GAP
    };
    let x = (sel.center().x - size.x / 2.0).clamp(area.left() + GAP, (area.right() - size.x - GAP).max(area.left() + GAP));
    let busy = app.editor.long_busy();
    let frame = egui::Frame::new()
        .fill(theme::panel())
        .stroke(Stroke::new(1.0, theme::line2()))
        .corner_radius(CornerRadius::same(theme::radius() + 2))
        .inner_margin(egui::Margin::same(6))
        .shadow(egui::Shadow { offset: [0, 4], blur: 12, spread: 0, color: egui::Color32::from_black_alpha(70) });
    let r = egui::Area::new(id).order(egui::Order::Middle).fixed_pos(egui::pos2(x, y)).show(ctx, |ui| {
        frame
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.horizontal(|ui| {
                    let wait = busy.then_some("Espera a que termine lo que está corriendo");
                    let fill = Btn::primary(Tool::ContentFill.help().name)
                        .icon("paint-bucket")
                        .size(Size::Sm)
                        .tip(Tool::ContentFill.help().tip)
                        .disabled(wait)
                        .show(ui);
                    let ai =
                        Btn::secondary(Tool::RemoveAi.help().name).icon("wand-sparkles").size(Size::Sm).tip(Tool::RemoveAi.help().tip).disabled(wait).show(ui);
                    let close = Btn::icon_only("x", "Ocultar esta barra").size(Size::Sm).show(ui);
                    (fill.clicked(), ai.clicked(), close.clicked())
                })
                .inner
            })
            .inner
    });
    ctx.data_mut(|d| d.insert_temp(id, r.response.rect.size()));
    let (fill, ai, close) = r.inner;
    if close {
        app.editor.bar_closed = Some(b);
    }
    let done = if fill {
        app.editor.fill_selection()
    } else if ai {
        app.editor.remove_selection()
    } else {
        Ok(())
    };
    if let Err(e) = done {
        app.editor.saved = Some((false, e));
    }
}

/// The line under an action, in space kept for it: why it can't be done now, or what it is doing.
pub fn line(ui: &mut egui::Ui, text: Option<&str>, color: egui::Color32) {
    let h = theme::fs_sm() + 8.0;
    ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), h), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.set_min_height(h);
        ui.add_space(2.0);
        if let Some(t) = text {
            ui.add(egui::Label::new(RichText::new(t).size(theme::fs_sm()).color(color)).wrap());
        }
    });
}

/// The modal of the tool asked for: what it is for, how it is used, how long it takes, its key.
pub fn modal(app: &mut CapikomaApp, ctx: &egui::Context) -> Vec<Cmd> {
    // (the canvas doesn't take the keys under a modal)
    app.editor.keys_off(app.state.pg.help.is_some() || app.state.pg.step_help);
    let what = if let Some(t) = app.state.pg.help {
        let h = t.help();
        Shown {
            icon: h.icon,
            name: h.name.to_string(),
            purpose: h.purpose.to_string(),
            steps: h.steps,
            takes: Some(takes_line(app, h.takes)),
            cost: h.cost,
            shortcut: Some(h.shortcut),
            hint: h.hint,
        }
    } else if app.state.pg.step_help {
        let s = app.state.step();
        Shown {
            icon: s.icon,
            name: s.title.clone(),
            purpose: s.what.clone(),
            steps: tools::step_steps(&s.id),
            takes: None,
            cost: None,
            shortcut: None,
            hint: None,
        }
    } else {
        focus_back(ctx);
        return vec![];
    };
    let h = what;
    let mut close = false;
    let mut switch_to = None;
    let screen = ctx.content_rect();
    let r = egui::Modal::new(egui::Id::unique("tool-help")).backdrop_color(super::overlays::BACKDROP).frame(super::overlays::modal_frame()).show(ctx, |ui| {
        ui.set_width(460.0_f32.min(screen.width() - 80.0));
        ui.horizontal(|ui| {
            ui.add(theme::icon(h.icon, 20.0, theme::text()));
            ui.add_space(4.0);
            ui.label(RichText::new(&h.name).font(theme::semi(theme::fs_xl())));
        });
        ui.add_space(4.0);
        // (a group's help: its tools, the one in hand first)
        if let Some(list) = app.state.pg.help_group {
            ui.add_space(4.0);
            let items: Vec<(theme::Seg, &str, bool)> =
                list.iter().map(|t| (theme::Seg::Text(t.short()), t.help().name, app.state.pg.help == Some(*t))).collect();
            if let Some(i) = theme::group_of(ui, &items, 24.0) {
                switch_to = Some(list[i]);
            }
        }
        // (the words scroll on a short window, Cerrar stays)
        egui::ScrollArea::vertical().max_height((screen.height() - 200.0).max(160.0)).auto_shrink([false, true]).show(ui, |ui| {
            section(ui, "Para qué sirve");
            words(ui, &h.purpose);
            section(ui, "Cómo se usa");
            for (i, s) in h.steps.iter().enumerate() {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    let (num, _) = ui.allocate_exact_size(Vec2::new(20.0, theme::fs_md() + 4.0), egui::Sense::hover());
                    ui.painter().text(
                        num.left_top(),
                        egui::Align2::LEFT_TOP,
                        format!("{}.", i + 1),
                        egui::FontId::proportional(theme::fs_md()),
                        theme::muted(),
                    );
                    words(ui, s);
                });
                ui.add_space(2.0);
            }
            if let Some(takes) = &h.takes {
                section(ui, "Cuánto tarda");
                words(ui, takes);
            }
            if let Some(c) = h.cost {
                ui.add_space(2.0);
                ui.add(egui::Label::new(RichText::new(c).size(theme::fs_md()).color(theme::muted())).wrap());
            }
            if let Some(keys) = h.shortcut {
                section(ui, "Atajo");
                words(ui, keys);
            }
            if let Some(tip) = h.hint {
                section(ui, "Consejo");
                words(ui, tip);
            }
        });
        ui.add_space(14.0);
        ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), theme::H), egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let c = Btn::secondary("Cerrar").tip("Esc").show(ui);
            // (the focus stays inside: on Cerrar when nothing inside has it)
            if ui.ctx().memory(|m| m.focused().is_none()) {
                c.request_focus();
            }
            close = c.clicked();
        });
    });
    if close || r.should_close() || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        app.state.pg.help = None;
        app.state.pg.help_group = None;
        app.state.pg.step_help = false;
        // (by the keyboard: back to the i it came from)
        if theme::keyboard_focus(ctx) {
            ctx.data_mut(|d| d.insert_temp(egui::Id::unique("tool-help-back"), MODAL_LINGERS));
        } else {
            ctx.memory_mut(|m| {
                if let Some(id) = m.focused() {
                    m.surrender_focus(id);
                }
            });
        }
    }
    match switch_to {
        Some(t) => {
            let group = app.state.pg.help_group;
            let cmds = app.state.open_help(t);
            app.state.pg.help_group = group;
            cmds
        }
        None => vec![],
    }
}

/// What the modal shows: a tool's whole help, or a step's.
struct Shown {
    icon: &'static str,
    name: String,
    purpose: String,
    steps: &'static [&'static str],
    takes: Option<String>,
    cost: Option<&'static str>,
    shortcut: Option<&'static str>,
    hint: Option<&'static str>,
}

/// The frames a closed modal still holds the focus to its layer (egui reads its layer from the frame before).
const MODAL_LINGERS: u8 = 2;

/// A modal closed by the keyboard: its i takes the focus again, once the page's widgets can have it.
fn focus_back(ctx: &egui::Context) {
    let back = egui::Id::unique("tool-help-back");
    let Some(n) = ctx.data(|d| d.get_temp::<u8>(back)) else { return };
    ctx.request_repaint();
    if n > 0 {
        ctx.data_mut(|d| d.insert_temp(back, n - 1));
        return;
    }
    ctx.data_mut(|d| d.remove::<u8>(back));
    if let Some(id) = ctx.data(|d| d.get_temp::<egui::Id>(egui::Id::unique("tool-help-from"))) {
        ctx.memory_mut(|m| m.request_focus(id));
    }
}

fn section(ui: &mut egui::Ui, title: &str) {
    ui.add_space(12.0);
    ui.label(RichText::new(title).font(theme::semi(theme::fs_md())));
    ui.add_space(2.0);
}

fn words(ui: &mut egui::Ui, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).size(theme::fs_md())).wrap());
}

fn takes_line(app: &CapikomaApp, takes: Takes) -> String {
    let s = &app.state;
    match takes {
        Takes::Now(w) => w.to_string(),
        Takes::Here(key, unit) => tools::here_line(s.prefs.tool_times.get(key), unit),
        Takes::Jobs(kind) => match &s.pg.tool_jobs {
            Load::Ready(jobs) => tools::job_line(jobs, kind),
            Load::Failed(e) => format!("No se pudieron leer los trabajos de la obra: {e}"),
            _ => "Buscando los últimos trabajos de la obra".into(),
        },
    }
}
