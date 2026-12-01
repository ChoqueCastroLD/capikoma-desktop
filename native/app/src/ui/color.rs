//! The one colour picker: fill, outline, shadow, Limpieza's frente and fondo. The square and its hue, the colour and the one
//! before it, its code and its numbers in one row, this PC's recent colours and the work's, the dropper. On a fill also Sólido,
//! Lineal and Radial with their stops bar and angle. Not an egui Popup: Capishot takes the press that closes a popup, and any
//! press in the 0.4 s after one, as only that (overlay_guard); here the press on the page closes the picker and is the stroke
//! too. Over the panel, under the modals.

use eframe::egui::{self, Color32, CornerRadius, RichText, Stroke, Vec2};

use crate::guion;
use crate::textstyle::Gradient;
use crate::theme::{self, Btn, Seg, Size};

/// Its width inside its frame: the square and the hue fill it.
const W: f32 = 300.0;
const HUE_W: f32 = 18.0;
const SQUARE_H: f32 = 150.0;
const CHIP: f32 = 18.0;
const FIELD_H: f32 = 26.0;
const BAR_H: f32 = 16.0;
/// How many colours each list keeps: one row each.
pub const LIST: usize = 10;
/// The name before a list of colours.
const LIST_NAME_W: f32 = 56.0;

/// A picker's question.
pub struct Ask<'a> {
    /// Tells this picker's typed code from another's.
    pub which: &'a str,
    pub now: [u8; 3],
    /// One way of saying none, under the rest: its words and tip.
    pub none: Option<(&'a str, &'a str)>,
    /// A fill: its gradient now. `Err`: why it can't have one here.
    pub fill: Option<Result<Option<&'a Gradient>, &'a str>>,
    /// The recent colours and the work's.
    pub recent: &'a [[u8; 3]],
    pub work: &'a [[u8; 3]],
    /// Letters are the picker's (no text is being written).
    pub keys: bool,
}

/// What was asked of it this frame.
#[derive(Default)]
pub struct Out {
    pub color: Option<[u8; 3]>,
    /// The way of saying none was pressed.
    pub none: bool,
    pub gradient: Option<Option<Gradient>>,
    /// A colour was settled on: for the recent ones.
    pub settled: Option<[u8; 3]>,
}

/// A colour's picker's area (one at a time).
pub fn picker_id() -> egui::Id {
    egui::Id::unique("color-picker")
}

fn dropper_id() -> egui::Id {
    egui::Id::unique("color-dropper")
}

fn taken_id() -> egui::Id {
    egui::Id::unique("color-dropper-taken")
}

fn canvas_id() -> egui::Id {
    egui::Id::unique("color-dropper-canvas")
}

/// The swatch whose picker is open, and the frame it was last drawn in.
fn open_one(ctx: &egui::Context) -> Option<(egui::Id, u64)> {
    ctx.data(|d| d.get_temp::<(egui::Id, u64)>(picker_id())).filter(|(_, frame)| ctx.cumulative_frame_nr() <= frame + 1)
}

/// A colour's picker is open.
pub fn picker_is_open(ctx: &egui::Context) -> bool {
    open_one(ctx).is_some()
}

/// The dropper's in hand: the page gives the colour under the pointer.
pub fn dropper_on(ctx: &egui::Context) -> bool {
    picker_is_open(ctx) && ctx.data(|d| d.get_temp::<bool>(dropper_id())).unwrap_or(false)
}

/// The dropper took a colour from the page: the picker reads it next frame.
pub fn dropper_took(ctx: &egui::Context, c: [u8; 3]) {
    ctx.data_mut(|d| d.insert_temp(taken_id(), Some(c)));
    ctx.request_repaint();
}

/// Where the page is on screen, for a press on it not to close the picker while the dropper's in hand: every pane the
/// dropper takes from this frame, together.
pub fn dropper_canvas(ctx: &egui::Context, rect: egui::Rect) {
    let frame = ctx.cumulative_frame_nr();
    ctx.data_mut(|d| {
        let all = match d.get_temp::<(u64, egui::Rect)>(canvas_id()) {
            Some((f, r)) if f == frame => r.union(rect),
            _ => rect,
        };
        d.insert_temp(canvas_id(), (frame, all));
    });
}

fn close(ctx: &egui::Context) {
    ctx.data_mut(|d| {
        d.remove::<(egui::Id, u64)>(picker_id());
        d.insert_temp(dropper_id(), false);
    });
}

fn used(tool: &'static str) {
    crate::telemetry::record(crate::telemetry::Ev::new("text_tool").s("tool", tool));
}

fn col(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

pub fn hex(c: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

fn rgb_of(h: f32, s: f32, v: f32) -> [u8; 3] {
    let i = (h.rem_euclid(1.0) * 6.0).floor();
    let f = h.rem_euclid(1.0) * 6.0 - i;
    let (p, q, t) = (v * (1.0 - s), v * (1.0 - f * s), v * (1.0 - (1.0 - f) * s));
    let (r, g, b) = match i as u8 % 6 {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    };
    [r, g, b].map(|x| (x * 255.0).round() as u8)
}

fn hsv_of(c: [u8; 3]) -> [f32; 3] {
    let [r, g, b] = c.map(|v| f32::from(v) / 255.0);
    let (hi, lo) = (r.max(g).max(b), r.min(g).min(b));
    let d = hi - lo;
    let h = if d <= 0.0 {
        0.0
    } else if hi == r {
        ((g - b) / d).rem_euclid(6.0) / 6.0
    } else if hi == g {
        ((b - r) / d + 2.0) / 6.0
    } else {
        ((r - g) / d + 4.0) / 6.0
    };
    [h, if hi > 0.0 { d / hi } else { 0.0 }, hi]
}

/// A code as a person types it: with or without its #, three or six digits.
fn parse_hex(t: &str) -> Option<[u8; 3]> {
    let t = t.trim().trim_start_matches('#');
    let v = u32::from_str_radix(t, 16).ok()?;
    match t.len() {
        6 => Some([(v >> 16) as u8, (v >> 8) as u8, v as u8]),
        3 => Some([((v >> 8) & 15) as u8 * 17, ((v >> 4) & 15) as u8 * 17, (v & 15) as u8 * 17]),
        _ => None,
    }
}

/// `stops` across `rect`, left to right.
pub fn paint_stops(p: &egui::Painter, rect: egui::Rect, stops: &[(f32, String)]) {
    let mut m = egui::Mesh::default();
    let mut add = |x: f32, c: Color32| {
        let i = m.vertices.len() as u32;
        m.colored_vertex(egui::pos2(x, rect.top()), c);
        m.colored_vertex(egui::pos2(x, rect.bottom()), c);
        if i >= 2 {
            m.add_triangle(i - 2, i - 1, i);
            m.add_triangle(i - 1, i, i + 1);
        }
    };
    let color = |h: &str| col(guion::rgb(h).unwrap_or([0, 0, 0]));
    if let Some((_, h)) = stops.first() {
        add(rect.left(), color(h));
    }
    for (at, h) in stops {
        add(rect.left() + rect.width() * at.clamp(0.0, 1.0), color(h));
    }
    if let Some((_, h)) = stops.last() {
        add(rect.right(), color(h));
    }
    p.add(m);
}

/// A gradient's colour at `at`, between its stops.
pub(super) fn stops_at(stops: &[(f32, String)], at: f32) -> [u8; 3] {
    let c = |h: &str| guion::rgb(h).unwrap_or([0, 0, 0]);
    let Some((first, last)) = stops.first().zip(stops.last()) else { return [0, 0, 0] };
    if at <= first.0 {
        return c(&first.1);
    }
    for w in stops.windows(2) {
        if at <= w[1].0 {
            let t = if w[1].0 > w[0].0 { (at - w[0].0) / (w[1].0 - w[0].0) } else { 0.0 };
            let (a, b) = (c(&w[0].1), c(&w[1].1));
            return [0, 1, 2].map(|i| (f32::from(a[i]) + (f32::from(b[i]) - f32::from(a[i])) * t).round() as u8);
        }
    }
    c(&last.1)
}

/// The square and the hue: painted from `hsv`, dragged into it. -> changed.
fn square_and_hue(ui: &mut egui::Ui, hsv: &mut [f32; 3]) -> bool {
    let mut changed = false;
    let gap = 6.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(W, SQUARE_H), egui::Sense::hover());
    let sq = egui::Rect::from_min_max(rect.min, egui::pos2(rect.right() - HUE_W - gap, rect.bottom()));
    let hue = egui::Rect::from_min_max(egui::pos2(rect.right() - HUE_W, rect.top()), rect.max);
    let r = ui.interact(sq, egui::Id::unique("color-square"), egui::Sense::click_and_drag());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Slider, true, "Saturación y brillo"));
    if let Some(at) = r.interact_pointer_pos().filter(|_| r.is_pointer_button_down_on()) {
        hsv[1] = ((at.x - sq.left()) / sq.width()).clamp(0.0, 1.0);
        hsv[2] = 1.0 - ((at.y - sq.top()) / sq.height()).clamp(0.0, 1.0);
        changed = true;
    }
    let r = ui.interact(hue, egui::Id::unique("color-hue"), egui::Sense::click_and_drag());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Slider, true, "Tono"));
    if let Some(at) = r.interact_pointer_pos().filter(|_| r.is_pointer_button_down_on()) {
        hsv[0] = (((at.y - hue.top()) / hue.height()).clamp(0.0, 1.0)).min(0.999);
        changed = true;
    }
    // ---- the square: the hue to white across, to black down
    let p = ui.painter();
    const N: usize = 24;
    let mut m = egui::Mesh::default();
    for j in 0..=N {
        for i in 0..=N {
            let (u, v) = (i as f32 / N as f32, j as f32 / N as f32);
            m.colored_vertex(sq.min + Vec2::new(u * sq.width(), v * sq.height()), col(rgb_of(hsv[0], u, 1.0 - v)));
        }
    }
    let at = |i: usize, j: usize| (j * (N + 1) + i) as u32;
    for j in 0..N {
        for i in 0..N {
            m.add_triangle(at(i, j), at(i + 1, j), at(i, j + 1));
            m.add_triangle(at(i + 1, j), at(i, j + 1), at(i + 1, j + 1));
        }
    }
    p.add(m);
    let dot = sq.min + Vec2::new(hsv[1] * sq.width(), (1.0 - hsv[2]) * sq.height());
    p.circle_stroke(dot, 5.0, Stroke::new(1.5, Color32::WHITE));
    p.circle_stroke(dot, 6.0, Stroke::new(1.0, Color32::BLACK));
    // ---- the hue, top to bottom
    let mut m = egui::Mesh::default();
    const H: usize = 36;
    for j in 0..=H {
        let t = j as f32 / H as f32;
        let c = col(rgb_of(t, 1.0, 1.0));
        m.colored_vertex(egui::pos2(hue.left(), hue.top() + t * hue.height()), c);
        m.colored_vertex(egui::pos2(hue.right(), hue.top() + t * hue.height()), c);
        if j > 0 {
            let i = (j * 2) as u32;
            m.add_triangle(i - 2, i - 1, i);
            m.add_triangle(i - 1, i, i + 1);
        }
    }
    p.add(m);
    let y = hue.top() + hsv[0] * hue.height();
    let mark = egui::Rect::from_center_size(egui::pos2(hue.center().x, y), Vec2::new(HUE_W + 2.0, 4.0));
    p.rect(mark, CornerRadius::same(1), Color32::WHITE, Stroke::new(1.0, Color32::BLACK), egui::StrokeKind::Middle);
    changed
}

/// One number of the colour, its letter in the field's row.
fn channel(ui: &mut egui::Ui, name: &str, v: &mut u8) -> bool {
    let (whole, tip) = match name {
        "R" => ("Rojo", "Rojo, de 0 a 255"),
        "G" => ("Verde", "Verde, de 0 a 255"),
        _ => ("Azul", "Azul, de 0 a 255"),
    };
    ui.label(RichText::new(name).size(theme::fs_xs()).color(theme::muted()));
    let mut n = i32::from(*v);
    ui.spacing_mut().interact_size = Vec2::new(44.0, FIELD_H);
    let r = ui.add_sized([44.0, FIELD_H], egui::DragValue::new(&mut n).range(0..=255).speed(1.0)).on_hover_text(tip);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::SpinButton, true, whole));
    if r.changed() {
        *v = n.clamp(0, 255) as u8;
        return true;
    }
    false
}

/// A row of colours to take, its name at the start. -> the one pressed.
fn chips(ui: &mut egui::Ui, name: &str, list: &[[u8; 3]]) -> Option<[u8; 3]> {
    let mut hit = None;
    ui.allocate_ui_with_layout(Vec2::new(W, CHIP), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        let (lab, _) = ui.allocate_exact_size(Vec2::new(LIST_NAME_W, CHIP), egui::Sense::hover());
        ui.painter().text(egui::pos2(lab.left(), lab.center().y), egui::Align2::LEFT_CENTER, name, egui::FontId::proportional(theme::fs_xs()), theme::muted());
        for c in list.iter().take(LIST) {
            let (rect, r) = ui.allocate_exact_size(Vec2::splat(CHIP), egui::Sense::click());
            ui.painter().rect(rect, CornerRadius::same(3), col(*c), Stroke::new(1.0, theme::line2()), egui::StrokeKind::Inside);
            theme::ring(ui, &r);
            let label = format!("{name} {}", hex(*c));
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
            if r.on_hover_text(hex(*c)).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                hit = Some(*c);
            }
        }
    });
    hit
}

/// The stops bar: a press on a stop takes it and drags it, one elsewhere adds one, Supr or the x takes it out. -> changed.
fn stops_bar(ui: &mut egui::Ui, g: &mut Gradient, chosen: &mut usize, keys: bool) -> bool {
    let mut changed = false;
    let (full, _) = ui.allocate_exact_size(Vec2::new(W, BAR_H + 4.0), egui::Sense::hover());
    let bar = egui::Rect::from_min_max(full.min + Vec2::new(5.0, 2.0), egui::pos2(full.right() - 31.0, full.bottom() - 2.0));
    let hit_rect = bar.expand2(Vec2::new(5.0, 2.0));
    let r = ui.interact(hit_rect, egui::Id::unique("color-stops"), egui::Sense::click_and_drag());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Slider, true, "Colores del degradado"));
    // (in thousandths: textstyle.rs reads them so, whatever a PSD did to them)
    let pos_of = |x: f32| (((x - bar.left()) / bar.width()).clamp(0.0, 1.0) * 1000.0).round() / 1000.0;
    let x_of = |t: f32| bar.left() + bar.width() * t;
    if r.is_pointer_button_down_on()
        && ui.input(|i| i.pointer.any_pressed())
        && let Some(at) = r.interact_pointer_pos()
    {
        let near = g.stops.iter().enumerate().map(|(i, s)| (i, (x_of(s.0) - at.x).abs())).min_by(|a, b| a.1.total_cmp(&b.1));
        match near {
            Some((i, d)) if d <= 7.0 => *chosen = i,
            _ => {
                let t = pos_of(at.x);
                let c = hex(stops_at(&g.stops, t));
                let i = g.stops.iter().position(|s| s.0 > t).unwrap_or(g.stops.len());
                g.stops.insert(i, (t, c));
                *chosen = i;
                changed = true;
                used("gradient_stop_add");
            }
        }
    }
    if r.dragged()
        && r.drag_delta().x != 0.0
        && let Some(at) = r.interact_pointer_pos()
    {
        let c = g.stops[(*chosen).min(g.stops.len() - 1)].1.clone();
        let t = pos_of(at.x);
        g.stops.remove((*chosen).min(g.stops.len() - 1));
        let i = g.stops.iter().position(|s| s.0 > t).unwrap_or(g.stops.len());
        g.stops.insert(i, (t, c));
        *chosen = i;
        changed = true;
    }
    let p = ui.painter();
    p.rect(bar, CornerRadius::same(2), Color32::TRANSPARENT, Stroke::new(1.0, theme::line2()), egui::StrokeKind::Outside);
    paint_stops(p, bar, &g.stops);
    for (i, (t, h)) in g.stops.iter().enumerate() {
        let c = col(guion::rgb(h).unwrap_or([0, 0, 0]));
        let m = egui::Rect::from_center_size(egui::pos2(x_of(*t), bar.center().y), Vec2::new(9.0, bar.height() + 4.0));
        p.rect(
            m,
            CornerRadius::same(2),
            c,
            Stroke::new(if i == *chosen { 2.0 } else { 1.0 }, if i == *chosen { theme::accent() } else { Color32::WHITE }),
            egui::StrokeKind::Middle,
        );
    }
    let x = egui::Rect::from_min_size(egui::pos2(full.right() - 22.0, full.top()), Vec2::new(22.0, full.height()));
    let can = g.stops.len() > 2;
    let mut out = false;
    ui.scope_builder(egui::UiBuilder::new().max_rect(x), |ui| {
        let why = "Un degradado tiene al menos dos colores";
        out = Btn::icon_only("x", "Quitar este color del degradado (Supr)").size(Size::Sm).disabled((!can).then_some(why)).show(ui).clicked();
    });
    out |= can && keys && ui.ctx().memory(|m| m.focused().is_none()) && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Delete));
    if out && can {
        g.stops.remove((*chosen).min(g.stops.len() - 1));
        *chosen = (*chosen).min(g.stops.len() - 1);
        changed = true;
    }
    changed
}

/// A colour's picker under what opens it. -> what was asked of it.
pub fn popup(swatch: &egui::Response, ask: Ask<'_>) -> Out {
    let ctx = swatch.ctx.clone();
    let mut out = Out::default();
    let mut open = open_one(&ctx).is_some_and(|(id, _)| id == swatch.id);
    if swatch.clicked() {
        open = !open;
    }
    if !open {
        if open_one(&ctx).is_some_and(|(id, _)| id == swatch.id) {
            close(&ctx);
        }
        return out;
    }
    let state = egui::Id::unique(("color-state", swatch.id));
    if open_one(&ctx).is_none_or(|(id, _)| id != swatch.id) {
        // (just opened: what it was, to compare; the first stop in hand)
        ctx.data_mut(|d| {
            d.insert_temp(state.with("was"), ask.now);
            d.insert_temp(state.with("stop"), 0usize);
            d.insert_temp(dropper_id(), false);
        });
    }
    // ---- a press outside (its swatch's is the click above) and Esc close it, on that very press; the dropper goes first
    let on = dropper_on(&ctx);
    let canvas = ctx.data(|d| d.get_temp::<(u64, egui::Rect)>(canvas_id())).map(|(_, r)| r).filter(|_| on);
    let area = egui::AreaState::load(&ctx, picker_id()).map(|a| a.rect());
    let inside = |at: egui::Pos2| area.is_some_and(|r| r.contains(at)) || swatch.rect.contains(at) || canvas.is_some_and(|r| r.contains(at));
    let outside = ctx.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|at| !inside(at)));
    let esc = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    if esc && on && !outside {
        ctx.data_mut(|d| d.insert_temp(dropper_id(), false));
    } else if outside || esc {
        close(&ctx);
        ctx.memory_mut(|m| {
            if let Some(f) = m.focused() {
                m.surrender_focus(f);
            }
        });
        return out;
    }
    let frame = ctx.cumulative_frame_nr();
    ctx.data_mut(|d| d.insert_temp(picker_id(), (swatch.id, frame)));
    // ---- the key of the dropper (the tools' I waits while a picker is open)
    let free = ask.keys && ctx.memory(|m| m.focused().is_none());
    let mut toggle = free && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::I));
    let on = dropper_on(&ctx);
    // ---- what it's editing: the colour, or a gradient's stop in hand
    let gradient = ask.fill.and_then(|f| f.ok()).flatten();
    let mut g = gradient.cloned();
    let mut chosen = ctx.data(|d| d.get_temp::<usize>(state.with("stop"))).unwrap_or(0);
    if let Some(g) = &g {
        chosen = chosen.min(g.stops.len().saturating_sub(1));
    }
    let shown = g.as_ref().and_then(|g| g.stops.get(chosen)).and_then(|s| guion::rgb(&s.1)).unwrap_or(ask.now);
    let mut color: Option<[u8; 3]> = None;
    if let Some(Some(c)) = ctx.data_mut(|d| d.remove_temp::<Option<[u8; 3]>>(taken_id())) {
        color = Some(c);
        out.settled = Some(c);
    }
    let was = ctx.data(|d| d.get_temp::<[u8; 3]>(state.with("was"))).unwrap_or(ask.now);
    // (a hue and a saturation aren't in a black or a white: kept while the colour is still theirs)
    let mut hsv = ctx.data(|d| d.get_temp::<[f32; 3]>(state.with("hsv"))).filter(|h| rgb_of(h[0], h[1], h[2]) == shown).unwrap_or_else(|| hsv_of(shown));
    let mut changed_g = false;
    let order = if on {
        egui::Order::Tooltip
    } else if swatch.layer_id.order > egui::Order::Middle {
        swatch.layer_id.order
    } else {
        egui::Order::Middle
    };
    // (beside the panel it opens from when there's no room under it: what's being changed stays in sight)
    let tall = ctx.data(|d| d.get_temp::<f32>(state.with("h"))).unwrap_or(330.0);
    let screen = ctx.content_rect();
    let below = swatch.rect.left_bottom() + Vec2::new(0.0, 4.0);
    // (where it opened, while it stays open: a row it grows after the first change mustn't move it from under the pointer)
    let frame = ctx.cumulative_frame_nr();
    let kept = ctx.data(|d| d.get_temp::<(egui::Pos2, u64)>(state.with("pos"))).filter(|(_, f)| frame <= f + 1).map(|(p, _)| p);
    let pos = kept.unwrap_or_else(|| {
        if below.y + tall <= screen.bottom() - 4.0 && below.x + W + 20.0 <= screen.right() {
            below
        } else {
            egui::pos2(
                (screen.right() - super::page::SIDE_W).min(swatch.rect.left()) - W - 24.0,
                (swatch.rect.top() - 40.0).min(screen.bottom() - tall - 8.0).max(screen.top() + 4.0),
            )
        }
    });
    ctx.data_mut(|d| d.insert_temp(state.with("pos"), (pos, frame)));
    let shown_area = egui::Area::new(picker_id()).order(order).constrain(true).fixed_pos(pos).show(&ctx, |ui| {
        egui::Frame::popup(ui.style()).show(ui, |ui| {
            ui.set_width(W);
            ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
            // ---- a fill: what kind, its angle
            if let Some(fill) = ask.fill {
                let (solid, linear, radial) = (g.is_none(), g.as_ref().is_some_and(|g| !g.radial()), g.as_ref().is_some_and(Gradient::radial));
                let why = fill.err();
                ui.allocate_ui_with_layout(Vec2::new(W, FIELD_H + 6.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let seg = |words| if why.is_some() { Seg::Faint(words) } else { Seg::Text(words) };
                    let items = [
                        (Seg::Text("Sólido"), "Un solo color", solid),
                        (seg("Lineal"), why.unwrap_or("Un degradado de lado a lado de todo el texto"), linear),
                        (seg("Radial"), why.unwrap_or("Un degradado del centro hacia afuera de todo el texto"), radial),
                    ];
                    let hit = theme::group_of(ui, &items, FIELD_H);
                    match hit {
                        Some(0) if !solid => {
                            g = None;
                            changed_g = true;
                        }
                        Some(k @ (1 | 2)) if why.is_none() && !(if k == 1 { linear } else { radial }) => {
                            let kind = if k == 1 { "linear" } else { "radial" }.to_string();
                            let other = if hsv_of(ask.now)[2] > 0.5 && hsv_of(ask.now)[1] < 0.3 { [0, 0, 0] } else { [255, 255, 255] };
                            let made = g.take().map_or_else(
                                || Gradient { kind: kind.clone(), angle: 90.0, stops: vec![(0.0, hex(ask.now)), (1.0, hex(other))] },
                                |mut was| {
                                    was.kind = kind.clone();
                                    was
                                },
                            );
                            g = Some(made);
                            changed_g = true;
                            used(if k == 1 { "gradient_linear" } else { "gradient_radial" });
                        }
                        _ => {}
                    }
                    if let Some(gr) = g.as_mut().filter(|g| !g.radial()) {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.spacing_mut().interact_size = Vec2::new(46.0, FIELD_H);
                            let r =
                                ui.add_sized([46.0, FIELD_H], egui::DragValue::new(&mut gr.angle).range(-180.0..=180.0).speed(1.0).max_decimals(0).suffix("°"));
                            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::SpinButton, true, "Ángulo del degradado"));
                            if r.on_hover_text("Ángulo del degradado: 0 de izquierda a derecha, 90 de abajo arriba").changed() {
                                changed_g = true;
                            }
                            ui.label(RichText::new("Ángulo").size(theme::fs_xs()).color(theme::muted()));
                        });
                    }
                });
            }
            if let Some(gr) = g.as_mut() {
                if stops_bar(ui, gr, &mut chosen, ask.keys) {
                    changed_g = true;
                }
                ui.ctx().data_mut(|d| d.insert_temp(state.with("stop"), chosen));
            }
            // ---- the colour, by eye
            let now = g.as_ref().and_then(|g| g.stops.get(chosen)).and_then(|s| guion::rgb(&s.1)).unwrap_or(shown);
            if now != shown {
                hsv = hsv_of(now);
            }
            if square_and_hue(ui, &mut hsv) {
                color = Some(rgb_of(hsv[0], hsv[1], hsv[2]));
            }
            // ---- the one before it, this one, the dropper
            ui.allocate_ui_with_layout(Vec2::new(W, FIELD_H + 2.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                let (rect, _) = ui.allocate_exact_size(Vec2::new(W - 34.0, FIELD_H + 2.0), egui::Sense::hover());
                let half = rect.width() / 2.0;
                let before = egui::Rect::from_min_size(rect.min, Vec2::new(half, rect.height()));
                let current = egui::Rect::from_min_size(rect.min + Vec2::new(half, 0.0), Vec2::new(half, rect.height()));
                let tag = |ui: &egui::Ui, r: egui::Rect, c: [u8; 3], words: &str| {
                    ui.painter().rect_filled(r, CornerRadius::ZERO, col(c));
                    let ink = if hsv_of(c)[2] > 0.6 && (hsv_of(c)[1] < 0.5 || (c[0] > 180 && c[1] > 180)) { Color32::BLACK } else { Color32::WHITE };
                    ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, words, egui::FontId::proportional(theme::fs_xs()), ink);
                };
                tag(ui, before, was, "Antes");
                tag(ui, current, color.unwrap_or(now), "Ahora");
                ui.painter().rect_stroke(rect, CornerRadius::same(2), Stroke::new(1.0, theme::line2()), egui::StrokeKind::Inside);
                let r = ui.interact(before, egui::Id::unique("color-before"), egui::Sense::click());
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Antes"));
                if r.on_hover_text("El color de antes: clic para volver a él").on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    color = Some(was);
                    out.settled = Some(was);
                }
                ui.add_space(6.0);
                if Btn::icon_only("pipette", "Cuentagotas (I): clic en la página para tomar su color. Esc lo suelta; el selector sigue abierto")
                    .size(Size::Sm)
                    .tint(if on { theme::accent() } else { theme::muted() })
                    .show(ui)
                    .clicked()
                {
                    toggle = true;
                }
            });
            // ---- the same in numbers
            let id = egui::Id::unique(("hex", ask.which));
            let code = format!("{:02X}{:02X}{:02X}", now[0], now[1], now[2]);
            let mut typed = ui.ctx().data(|d| d.get_temp::<(String, String)>(id)).filter(|(from, _)| *from == code).map_or(code.clone(), |(_, t)| t);
            ui.allocate_ui_with_layout(Vec2::new(W, FIELD_H), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                ui.label(RichText::new("HEX").size(theme::fs_xs()).color(theme::muted()));
                let r = ui.add_sized([84.0, FIELD_H], egui::TextEdit::singleline(&mut typed).char_limit(7)).on_hover_text("El código del color, como #FF8800");
                if r.changed()
                    && let Some(c) = parse_hex(&typed)
                {
                    color = Some(c);
                    out.settled = Some(c);
                }
                ui.add_space(4.0);
                let mut rgb = color.unwrap_or(now);
                let mut hit = false;
                hit |= channel(ui, "R", &mut rgb[0]);
                hit |= channel(ui, "G", &mut rgb[1]);
                hit |= channel(ui, "B", &mut rgb[2]);
                if hit {
                    color = Some(rgb);
                }
            });
            ui.ctx().data_mut(|d| d.insert_temp(id, (code, typed)));
            // ---- recent and the work's; a list with nothing isn't there
            if !ask.recent.is_empty()
                && let Some(c) = chips(ui, "Recientes", ask.recent)
            {
                color = Some(c);
                out.settled = Some(c);
            }
            if !ask.work.is_empty()
                && let Some(c) = chips(ui, "La obra", ask.work)
            {
                color = Some(c);
                out.settled = Some(c);
            }
            if let Some((words, tip)) = ask.none
                && Btn::secondary(words).size(Size::Sm).tip(tip).show(ui).clicked()
            {
                out.none = true;
                close(ui.ctx());
            }
        });
    });
    ctx.data_mut(|d| d.insert_temp(state.with("h"), shown_area.response.rect.height()));
    if toggle {
        let next = !on;
        ctx.data_mut(|d| d.insert_temp(dropper_id(), next));
        if next {
            used("color_dropper");
        }
    }
    // ---- what it comes to
    if let Some(c) = color {
        hsv = if rgb_of(hsv[0], hsv[1], hsv[2]) == c { hsv } else { hsv_of(c) };
        if let Some(gr) = g.as_mut() {
            if let Some(s) = gr.stops.get_mut(chosen) {
                s.1 = hex(c);
                changed_g = true;
            }
        } else {
            out.color = Some(c);
        }
        ctx.data_mut(|d| d.insert_temp(state.with("pending"), Some(c)));
    }
    ctx.data_mut(|d| d.insert_temp(state.with("hsv"), hsv));
    if changed_g {
        out.gradient = Some(g);
    }
    // (a drag's end, not each of its frames, is a colour settled on)
    if !ctx.input(|i| i.pointer.any_down()) {
        let held = ctx.data_mut(|d| d.remove_temp::<Option<[u8; 3]>>(state.with("pending"))).flatten();
        out.settled = out.settled.or(held);
    }
    out
}

/// `c` first among the recent colours.
pub fn remember(list: &mut Vec<[u8; 3]>, c: [u8; 3]) {
    list.retain(|x| *x != c);
    list.insert(0, c);
    list.truncate(LIST);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hsv_and_back_is_the_same_colour() {
        for c in [[0, 0, 0], [255, 255, 255], [255, 0, 0], [12, 200, 77], [128, 128, 128], [1, 2, 3], [250, 180, 30]] {
            let [h, s, v] = hsv_of(c);
            assert_eq!(rgb_of(h, s, v), c);
        }
    }

    #[test]
    fn a_code_as_a_person_types_it() {
        assert_eq!(parse_hex("#FF8800"), Some([255, 136, 0]));
        assert_eq!(parse_hex("ff8800"), Some([255, 136, 0]));
        assert_eq!(parse_hex("f80"), Some([255, 136, 0]));
        assert_eq!(parse_hex("ff88"), None);
        assert_eq!(parse_hex("zzzzzz"), None);
    }

    #[test]
    fn a_stop_added_takes_the_colour_it_lands_on() {
        let s = vec![(0.0, "#000000".to_string()), (1.0, "#ffffff".to_string())];
        assert_eq!(stops_at(&s, 0.5), [128, 128, 128]);
        assert_eq!(stops_at(&s, -1.0), [0, 0, 0]);
        assert_eq!(stops_at(&s, 2.0), [255, 255, 255]);
    }

    #[test]
    fn recent_colours_have_no_repeats_and_an_end() {
        let mut l = vec![];
        for i in 0..20u8 {
            remember(&mut l, [i, 0, 0]);
        }
        remember(&mut l, [15, 0, 0]);
        assert_eq!(l.len(), LIST);
        assert_eq!(l[0], [15, 0, 0]);
        assert_eq!(l.iter().filter(|c| **c == [15, 0, 0]).count(), 1);
    }
}
