//! Watching an outside agent: its notices, its card and calls in the Agente tab, its box on the page and the view
//! flying where it works (the logic in crate::follow), and the prompt that connects one.

use eframe::egui::{self, Color32, RichText, Vec2};

use crate::app::CapikomaApp;
use crate::follow::{self, Flight, Watched};
use crate::library::{ago_es, now_ms, plural};
use crate::state::Cmd;
use crate::theme::{self, Btn, Size};
use crate::wording;

// (hues far apart from each other, so two agents never look alike; none pale: their box goes over white pages)
const HUES: [f32; 10] = [205.0, 150.0, 28.0, 265.0, 180.0, 330.0, 8.0, 235.0, 290.0, 120.0];

fn hash(s: &str) -> u32 {
    s.bytes().fold(2166136261u32, |h, b| (h ^ u32::from(b)).wrapping_mul(16777619))
}

/// An agent's colour, from its link's id: the same in its face, its box and its name.
pub fn color(id: &str) -> Color32 {
    let h = HUES[hash(id) as usize % HUES.len()];
    egui::ecolor::Hsva::new(h / 360.0, 0.72, 0.8, 1.0).into()
}

/// An agent's face: a circle in its colour with the eyes its id gives it.
pub fn face(ui: &mut egui::Ui, id: &str, d: f32) -> egui::Response {
    let (rect, r) = ui.allocate_exact_size(Vec2::splat(d), egui::Sense::hover());
    paint_face(ui.painter(), rect.center(), d / 2.0, id);
    r
}

pub fn paint_face(p: &egui::Painter, c: egui::Pos2, r: f32, id: &str) {
    p.circle_filled(c, r, color(id));
    let ink = Color32::from_rgb(21, 21, 27);
    let (x, y) = (r * 0.42, -r * 0.08);
    match (hash(id) >> 8) % 3 {
        // two round eyes and a small smile (never a bar across the circle: that reads as a «no» sign)
        0 => {
            for dx in [-x, x] {
                p.circle_filled(c + Vec2::new(dx, y), r * 0.15, ink);
            }
            let pts: Vec<egui::Pos2> = (0..=8).map(|k| {
                let a = std::f32::consts::PI * (0.2 + 0.6 * k as f32 / 8.0);
                c + Vec2::new(0.0, r * 0.05) + Vec2::angled(a) * (r * 0.32)
            }).collect();
            p.add(egui::Shape::line(pts, egui::Stroke::new((r * 0.12).max(1.2), ink)));
        }
        1 => {
            p.circle_filled(c + Vec2::new(-x, y), r * 0.16, ink);
            p.circle_filled(c + Vec2::new(x, y), r * 0.16, ink);
        }
        _ => {
            for dx in [-x, x] {
                p.rect_filled(egui::Rect::from_center_size(c + Vec2::new(dx, y), Vec2::new(r * 0.42, r * 0.2)), r * 0.1, ink);
            }
        }
    }
}

fn muted(ui: &mut egui::Ui, text: impl Into<String>) {
    ui.add(egui::Label::new(RichText::new(text.into()).size(theme::fs_sm()).color(theme::muted())).wrap());
}

// ---- the view

/// Before the canvas draws: the person's hand on the view lets go of the agent; the view flies to the zone asked; a
/// job's picture of the page goes in.
pub fn tick(app: &mut CapikomaApp, ui: &mut egui::Ui, rect: egui::Rect, key: &str) {
    // ---- the job's cleaning so far
    if !app.editor.live_busy()
        && let Some((k, v)) = app.state.watch.preview.take()
        && k == key
        && let Some((p, ch, pg)) = crate::pagestate::split_key(&k)
    {
        let (path, q) = crate::api::img_path(&p, &ch, &pg, "live", 0, v);
        let url = app.client.url(&path, &q);
        let (client, ctx) = (app.client.clone(), ui.ctx().clone());
        app.editor.live_clean(&client, &ctx, url);
    }
    let Some((doc, now)) = app.editor.cam() else { return };
    if std::mem::take(&mut app.state.watch.fit) {
        app.editor.fit();
        app.state.watch.flight = None;
        app.state.watch.cam = None;
        return;
    }
    // ---- moved by the person: the camera isn't where this code left it, with their hand on something
    let acted = ui.input(|i| i.pointer.any_down() || i.pointer.any_released() || i.smooth_scroll_delta != Vec2::ZERO || i.zoom_delta() != 1.0 || !i.keys_down.is_empty());
    if app.state.watch.follow.on
        && acted
        && let Some((d, left)) = app.state.watch.cam
        && d == doc
        && moved(left, now)
    {
        app.state.follow_manual();
    }
    // ---- a new zone: from where the view is now
    let w = &mut app.state.watch;
    let ppp = ui.ctx().pixels_per_point();
    if w.target.as_ref().is_some_and(|(k, _)| k == key)
        && let Some(size) = app.editor.shown_size()
        && let Some(raw) = app.state.pg.data.ready().and_then(|d| d.raw_size)
        && let Some((_, z)) = w.target.take()
    {
        let s = size[0] / raw[0] as f32;
        let zone = [z[0] as f32 * s, z[1] as f32 * s, z[2] as f32 * s, z[3] as f32 * s];
        let canvas = [rect.width() * ppp, rect.height() * ppp];
        w.flight = Some(Flight { from: now, to: follow::camera_for(zone, canvas, size, now), t: 0.0 });
    }
    // ---- flying
    let mut at = now;
    if let Some(f) = w.flight.as_mut() {
        f.t += ui.input(|i| i.stable_dt) * 1000.0;
        at = f.at(f.t);
        app.editor.set_cam(at);
        if f.done() {
            w.flight = None;
        }
        ui.ctx().request_repaint();
    }
    w.cam = Some((doc, at));
}

fn moved(a: follow::Cam, b: follow::Cam) -> bool {
    (a.zoom / b.zoom - 1.0).abs() > 1e-3 || (a.center[0] - b.center[0]).abs() > 0.5 || (a.center[1] - b.center[1]).abs() > 0.5
}

/// After the canvas draws: each agent's box on this page with its name, the zone hovered in the list, and who the
/// view is following.
pub fn overlay(app: &mut CapikomaApp, ui: &mut egui::Ui, rect: egui::Rect, key: &str) {
    let Some((_, cam)) = app.editor.cam() else { return };
    let (Some(size), Some(raw)) = (app.editor.shown_size(), app.state.pg.data.ready().and_then(|d| d.raw_size)) else { return };
    let ppp = ui.ctx().pixels_per_point();
    let s = size[0] / raw[0] as f32;
    let to_screen = |x: f64, y: f64| rect.center() + Vec2::new((x as f32 * s - cam.center[0]) * cam.zoom / ppp, (y as f32 * s - cam.center[1]) * cam.zoom / ppp);
    let p = ui.painter_at(rect);
    let ctx = ui.ctx().clone();
    let now = now_ms();
    let boxes: Vec<(String, String, follow::Rect)> = app.state.watch.boxes(key, now).into_iter().map(|(a, z)| (a.id.clone(), a.name.clone(), z)).collect();
    for (id, name, z) in boxes {
        // (it moves to its new zone; in raw px, so the view flying doesn't drag it)
        let eid = egui::Id::unique(("agent-box", id.as_str()));
        let anim = |i: usize, v: f64| f64::from(ctx.animate_value_with_time(eid.with(i), v as f32, 0.3));
        let (x0, y0, x1, y1) = (anim(0, z[0]), anim(1, z[1]), anim(2, z[2]), anim(3, z[3]));
        let r = egui::Rect::from_min_max(to_screen(x0, y0), to_screen(x1, y1));
        let c = color(&id);
        p.rect_filled(r, 3.0, c.gamma_multiply(0.08));
        p.rect_stroke(r, 3.0, egui::Stroke::new(2.0, c), egui::StrokeKind::Outside);
        p.rect_stroke(r.expand(2.0), 4.0, egui::Stroke::new(1.0, Color32::WHITE.gamma_multiply(0.8)), egui::StrokeKind::Outside);
        // (its name over the box, inside the view when the box is at the edge)
        let g = p.layout_no_wrap(name, theme::semi(theme::fs_sm()), Color32::from_rgb(21, 21, 27));
        let tag = Vec2::new(g.size().x + 26.0, g.size().y + 6.0);
        let at = egui::pos2(r.left().clamp(rect.left() + 4.0, (rect.right() - tag.x - 4.0).max(rect.left())), (r.top() - tag.y - 3.0).max(rect.top() + 4.0));
        let t = egui::Rect::from_min_size(at, tag);
        p.rect_filled(t, 4.0, c);
        p.circle_filled(t.left_center() + Vec2::new(11.0, 0.0), 6.0, Color32::from_rgb(21, 21, 27));
        paint_face(&p, t.left_center() + Vec2::new(11.0, 0.0), 5.0, &id);
        p.galley(t.left_top() + Vec2::new(21.0, 3.0), g, Color32::from_rgb(21, 21, 27));
    }
    if let Some((k, z)) = &app.state.watch.hover
        && k == key
    {
        let r = egui::Rect::from_min_max(to_screen(z[0], z[1]), to_screen(z[2], z[3]));
        p.rect_filled(r, 3.0, theme::accent().gamma_multiply(0.12));
        p.rect_stroke(r, 3.0, egui::Stroke::new(2.0, theme::accent()), egui::StrokeKind::Outside);
    }
    // (the item a Revisión problem went to: its box, a moment, fading)
    if let Some((z, until)) = app.state.pg.review_nav.flash {
        if now < until {
            let left = (until - now) as f32 / crate::review_nav::FLASH_MS as f32;
            let r = egui::Rect::from_min_max(to_screen(z[0], z[1]), to_screen(z[2], z[3]));
            p.rect_filled(r, 3.0, theme::accent().gamma_multiply(0.14 * left));
            p.rect_stroke(r.expand(3.0), 4.0, egui::Stroke::new(2.5, theme::accent().gamma_multiply(left.max(0.2))), egui::StrokeKind::Outside);
            ctx.request_repaint();
        } else {
            app.state.pg.review_nav.flash = None;
        }
    }
    live(app, ui, rect, key, &to_screen);
    following_bar(app, ui, rect);
}

/// The AI's work on this page as it goes: the texts it read (and their translation), each letter being cleaned and
/// then clean, each text as it is set, and the step it is on (the owner: progress visible, live).
fn live(app: &mut CapikomaApp, ui: &mut egui::Ui, rect: egui::Rect, key: &str, to_screen: &dyn Fn(f64, f64) -> egui::Pos2) {
    let now = now_ms();
    let Some(l) = app.state.watch.live.clone() else { return };
    if l.key != key {
        return;
    }
    if l.ended.is_some_and(|e| now.saturating_sub(e) > 4000) {
        app.state.watch.live = None;
        return;
    }
    let p = ui.painter_at(rect);
    let ctx = ui.ctx().clone();
    let pulse = ((now % 1200) as f32 / 1200.0 * std::f32::consts::TAU).sin() * 0.5 + 0.5;
    let r_of = |z: follow::Rect| egui::Rect::from_min_max(to_screen(z[0], z[1]), to_screen(z[2], z[3]));
    let ink = Color32::from_rgb(21, 21, 27);
    // (what the reading found, until its text is set: a quiet frame and its words)
    let typed: Vec<u64> = l.typed.iter().map(|x| x.n).collect();
    for b in l.read.iter().filter(|b| !typed.contains(&b.n)) {
        let r = r_of(b.zone);
        p.rect_stroke(r, 3.0, egui::Stroke::new(1.0, Color32::WHITE.gamma_multiply(0.7)), egui::StrokeKind::Outside);
        p.rect_stroke(r.expand(1.0), 3.0, egui::Stroke::new(1.0, ink.gamma_multiply(0.6)), egui::StrokeKind::Outside);
        if b.done && !b.text.is_empty() {
            let g = p.layout(b.text.replace('\n', " "), egui::FontId::proportional(theme::fs_sm()), ink, r.width().max(90.0));
            let at = egui::Rect::from_min_size(r.left_bottom() + Vec2::new(0.0, 3.0), g.size() + Vec2::new(8.0, 4.0));
            p.rect_filled(at, 3.0, Color32::from_rgb(250, 250, 245).gamma_multiply(0.92));
            p.galley(at.left_top() + Vec2::new(4.0, 2.0), g, ink);
        }
    }
    // (each letter being cleaned: red, breathing; once clean, green that fades)
    for c in &l.cleaning {
        let r = r_of(c.zone);
        if c.done {
            let a = 1.0 - (now.saturating_sub(c.at) as f32 / 1500.0).min(1.0);
            if a > 0.0 {
                p.rect_filled(r, 3.0, Color32::from_rgb(60, 200, 120).gamma_multiply(0.25 * a));
                p.rect_stroke(r, 3.0, egui::Stroke::new(2.0, Color32::from_rgb(60, 200, 120).gamma_multiply(a)), egui::StrokeKind::Outside);
            }
        } else {
            p.rect_filled(r, 3.0, Color32::from_rgb(240, 70, 90).gamma_multiply(0.10 + 0.15 * pulse));
            p.rect_stroke(r, 3.0, egui::Stroke::new(2.0, Color32::from_rgb(240, 70, 90).gamma_multiply(0.6 + 0.4 * pulse)), egui::StrokeKind::Outside);
        }
    }
    // (each text as it is set: its box lit, fading)
    for x in &l.typed {
        let a = 1.0 - (now.saturating_sub(x.at) as f32 / 2500.0).min(1.0);
        if a > 0.0 {
            let r = r_of(x.zone);
            p.rect_stroke(r.expand(2.0), 4.0, egui::Stroke::new(2.0, theme::accent().gamma_multiply(a)), egui::StrokeKind::Outside);
            p.rect_filled(r, 3.0, theme::accent().gamma_multiply(0.08 * a));
        }
    }
    // (the step, with how far the clean is)
    let (done, all) = l.cleaned();
    let mut line = l.step.clone();
    if all > 0 && done < all as usize && line == "Limpiando" {
        line = format!("Limpiando {done} de {all}");
    }
    if !l.typed.is_empty() && line == "Poniendo los textos" {
        line = format!("Poniendo los textos ({})", l.typed.len());
    }
    let g = p.layout_no_wrap(line, theme::semi(theme::fs_sm()), theme::text());
    let chip = egui::Rect::from_min_size(rect.left_bottom() + Vec2::new(12.0, -g.size().y - 22.0), g.size() + Vec2::new(30.0, 12.0));
    p.rect_filled(chip, theme::radius() as f32, theme::raise());
    p.rect_stroke(chip, theme::radius() as f32, egui::Stroke::new(1.0, theme::line2()), egui::StrokeKind::Inside);
    if l.ended.is_none() {
        p.circle_filled(chip.left_center() + Vec2::new(12.0, 0.0), 3.5 + 1.5 * pulse, theme::accent());
    } else {
        p.circle_filled(chip.left_center() + Vec2::new(12.0, 0.0), 4.0, Color32::from_rgb(60, 200, 120));
    }
    p.galley(chip.left_top() + Vec2::new(22.0, 6.0), g, theme::text());
    ctx.request_repaint_after(std::time::Duration::from_millis(50));
}

/// Over the canvas while following: who, and one click to stop.
fn following_bar(app: &mut CapikomaApp, ui: &mut egui::Ui, rect: egui::Rect) {
    let f = &app.state.watch.follow;
    if !f.on {
        return;
    }
    let Some(a) = f.agent.as_deref().and_then(|a| app.state.watch.get(a)).cloned() else { return };
    let mut stop = false;
    egui::Area::new(egui::Id::unique("following-bar")).fixed_pos(rect.left_top() + Vec2::new(10.0, 10.0)).order(egui::Order::Middle).show(ui.ctx(), |ui| {
        egui::Frame::new()
            .fill(theme::raise())
            .stroke(egui::Stroke::new(1.0, theme::line2()))
            .corner_radius(egui::CornerRadius::same(theme::radius()))
            .inner_margin(egui::Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    face(ui, &a.id, 18.0);
                    ui.label(RichText::new(format!("Siguiendo a {}", a.name)).size(theme::fs_sm()));
                    ui.add_space(6.0);
                    stop = Btn::quiet("Dejar de seguir").size(Size::Sm).tip("La vista se queda donde está (o mueve la vista tú)").show(ui).clicked();
                });
            });
    });
    if stop {
        app.state.unfollow();
    }
}

// ---- the notices

/// An agent arrived or ended: a quiet notice beside the work, left of the page's side panel.
pub fn notices(app: &mut CapikomaApp, ctx: &egui::Context) {
    if app.state.watch.notices.is_empty() {
        return;
    }
    let on_page = app.state.screen == crate::state::Screen::Page && app.state.config.is_none();
    let right = if on_page { crate::ui::page::SIDE_W + 16.0 } else { 16.0 };
    // (Capibot's conversation open: left of it too)
    let right = right + if app.state.capibot_chat.open && app.state.nav.work.is_some() { super::capibot::CHAT_W } else { 0.0 };
    let list = app.state.watch.notices.clone();
    let (mut follow, mut review, mut close) = (None, None, None);
    let frame = egui::Frame::new().fill(theme::raise()).stroke(egui::Stroke::new(1.0, theme::line2())).corner_radius(egui::CornerRadius::same(theme::radius()));
    let mut open = app.state.watch.notices_open;
    let mut close_all = false;
    egui::Area::new(egui::Id::unique("agent-notices")).anchor(egui::Align2::RIGHT_TOP, [-right, 104.0]).order(super::chrome::BESIDE_THE_PAGE).show(ctx, |ui| {
        if let [n] = list.as_slice() {
            frame.inner_margin(egui::Margin::symmetric(12, 10)).show(ui, |ui| {
                ui.set_width(320.0);
                ui.horizontal(|ui| {
                    face(ui, &n.agent, 22.0);
                    ui.label(RichText::new(&n.title).font(theme::semi(theme::fs_md())));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if Btn::icon_only("x", "Cerrar").size(Size::Sm).show(ui).clicked() {
                            close = Some(n.agent.clone());
                        }
                    });
                });
                ui.add_space(2.0);
                ui.add(egui::Label::new(RichText::new(&n.text).size(theme::fs_sm()).color(theme::muted())).wrap());
                ui.add_space(6.0);
                if n.ended {
                    if Btn::primary("Revisar").size(Size::Sm).icon("scan-search").tip("Ir a la Revisión de la última página que cambió").show(ui).clicked() {
                        review = Some(n.agent.clone());
                    }
                } else if Btn::secondary("Seguir").size(Size::Sm).icon("locate-fixed").tip("La vista va a su página, a su paso y a la zona donde trabaja").show(ui).clicked() {
                    follow = Some(n.agent.clone());
                }
            });
            return;
        }
        // (more than one: a line that opens their list, each agent in a row)
        frame.inner_margin(egui::Margin::symmetric(6, 4)).show(ui, |ui| {
            ui.set_width(if open { 320.0 } else { 220.0 });
            ui.horizontal(|ui| {
                let line = crate::follow::notices_line(&list);
                let tip = if open { "Cerrar la lista" } else { "Ver quiénes son" };
                if Btn::quiet(&line).icon(if open { "chevron-down" } else { "bot" }).size(Size::Sm).tip(tip).show(ui).clicked() {
                    open = !open;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    close_all = Btn::icon_only("x", "Cerrar todos").size(Size::Sm).show(ui).clicked();
                });
            });
            if !open {
                return;
            }
            for n in &list {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.add_space(4.0);
                    face(ui, &n.agent, 18.0);
                    // (Revisar or Seguir and its x at the right)
                    let right = 130.0;
                    ui.allocate_ui(Vec2::new((ui.available_width() - right - 6.0).max(40.0), 26.0), |ui| {
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            ui.add(egui::Label::new(RichText::new(&n.title).size(theme::fs_sm())).truncate());
                            ui.add(egui::Label::new(RichText::new(n.text.lines().last().unwrap_or_default()).size(theme::fs_xs()).color(theme::muted())).truncate()).on_hover_text(&n.text);
                        });
                    });
                    theme::at_right(ui, &format!("notice-{}", n.agent), |ui| {
                        let act = if n.ended { Btn::secondary("Revisar").icon("scan-search").tip("Ir a la Revisión de la última página que cambió") } else { Btn::secondary("Seguir").icon("locate-fixed").tip("La vista va a su página, a su paso y a la zona donde trabaja") };
                        if act.size(Size::Sm).show(ui).clicked() {
                            if n.ended {
                                review = Some(n.agent.clone());
                            } else {
                                follow = Some(n.agent.clone());
                            }
                        }
                        if Btn::icon_only("x", "Cerrar").size(Size::Sm).show(ui).clicked() {
                            close = Some(n.agent.clone());
                        }
                    });
                });
            }
        });
    });
    app.state.watch.notices_open = open;
    if close_all {
        app.state.watch.notices.clear();
    }
    let mut cmds = vec![];
    if let Some(a) = follow {
        cmds.extend(app.state.follow(&a));
    }
    if let Some(a) = review {
        cmds.extend(app.state.review_agent(&a));
    }
    if let Some(a) = close {
        app.state.watch.notices.retain(|n| n.agent != a);
    }
    if app.state.watch.notices.len() < 2 {
        app.state.watch.notices_open = false;
    }
    if !cmds.is_empty() {
        app.run(ctx, cmds);
    }
}

// ---- the Agente tab

/// Conectar un agente and Usar Capibot, on top of the tab and out of its scroll: always in sight, however long the cards.
pub fn panel_top(app: &mut CapikomaApp, ui: &mut egui::Ui) -> Vec<Cmd> {
    let Some(work) = app.state.nav.work.clone() else { return vec![] };
    let working = app.state.watch.on_work(&work).iter().any(|a| !a.ended && !a.stopped && !a.revoked);
    let cmds = connect(app, ui, &work, working);
    ui.separator();
    cmds
}

/// The agents on this work: each one's card and calls; connecting one.
pub fn panel(app: &mut CapikomaApp, ui: &mut egui::Ui) -> Vec<Cmd> {
    let mut cmds = vec![];
    let Some(work) = app.state.nav.work.clone() else { return cmds };
    app.state.watch.hover = None;
    for id in app.agent_shots.begin(ui.ctx(), ui.cursor().top()) {
        app.state.watch.shot_gone(id);
    }
    let list: Vec<Watched> = app.state.watch.on_work(&work).into_iter().cloned().collect();
    let f = app.state.watch.follow.clone();
    if !f.on
        && let Some(a) = f.agent.as_deref().and_then(|a| app.state.watch.get(a)).filter(|a| !a.ended).cloned()
    {
        ui.horizontal_wrapped(|ui| {
            muted(ui, format!("Dejaste de seguir a {}", a.name));
            if Btn::secondary("Seguir").size(Size::Sm).icon("locate-fixed").tip("La vista vuelve a ir donde trabaja").show(ui).clicked() {
                cmds.extend(app.state.follow(&a.id));
            }
        });
        ui.add_space(8.0);
    }
    for (i, a) in list.iter().enumerate() {
        if i > 0 {
            ui.add_space(12.0);
            ui.separator();
            ui.add_space(6.0);
        }
        cmds.extend(card(app, ui, a));
    }
    if list.is_empty() {
        muted(ui, "Ningún agente trabaja en esta obra ahora. Conecta el tuyo y lo ves trabajar aquí, en vivo.");
        ui.add_space(8.0);
    }
    let listed = list.iter().flat_map(Watched::rows).map(|c| c.id).collect();
    app.agent_shots.keep_only(&listed);
    big_shot(app, ui.ctx());
    cmds
}

/// An agent's card: who it is, how it is, the buttons, its calls.
fn card(app: &mut CapikomaApp, ui: &mut egui::Ui, a: &Watched) -> Vec<Cmd> {
    let mut cmds = vec![];
    let now = now_ms();
    ui.horizontal(|ui| {
        if a.capibot() {
            // (Capikoma's own agent: its own face, the same on every run and every screen)
            let (rect, r) = ui.allocate_exact_size(Vec2::splat(26.0), egui::Sense::hover());
            super::capibot::paint_face(ui, rect);
            r.on_hover_text("Capibot, el agente propio de Capikoma");
        } else {
            face(ui, &a.id, 26.0);
        }
        let editing = app.state.watch.rename.as_ref().filter(|(i, _)| *i == a.id).map(|(_, n)| n.clone());
        if let Some(mut name) = editing {
            let r = theme::edit(ui, egui::TextEdit::singleline(&mut name).desired_width(180.0).font(egui::FontId::proportional(theme::fs_md())));
            r.request_focus();
            let (enter, esc) = ui.input(|i| (i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Escape)));
            if enter {
                cmds.extend(app.state.rename_agent(&a.id, &name));
                app.state.watch.rename = None;
            } else if esc {
                app.state.watch.rename = None;
            } else {
                app.state.watch.rename = Some((a.id.clone(), name));
            }
        } else {
            ui.add(egui::Label::new(RichText::new(&a.name).font(theme::semi(theme::fs_lg())).color(theme::text())).truncate());
            // (Capibot keeps its name)
            if !a.capibot() && Btn::icon_only("pencil", "Cambiar su nombre: se ve así en todas partes").size(Size::Sm).show(ui).clicked() {
                app.state.watch.rename = Some((a.id.clone(), a.name.clone()));
            }
        }
    });
    let state = a.state_es(now);
    let model = a.model();
    let mut line = state.to_string();
    if !model.is_empty() {
        line.push_str(&format!(", {model}"));
    }
    if a.key.contains('/') && a.key != app.state.pg.key {
        line.push_str(&format!(", en {}", follow::place_es(&a.key)));
    }
    // (Capibot: one line, what it's on and what it spent of its cap; who started it and when are in its conversation)
    let run = a.capibot().then(|| app.state.capibot.as_ref().and_then(|s| s.run.clone()).filter(|r| r.token == a.id)).flatten();
    if let Some(r) = &run {
        line.push_str(&format!(", {}", r.spent_short()));
    }
    ui.label(RichText::new(line).size(theme::fs_md()));
    if !a.capibot() {
        let mut who = String::new();
        if !a.by.is_empty() && a.by != "human" {
            who.push_str(&format!("Lo conectó {}. ", a.by));
        }
        let since = ago_es(a.since, now);
        who.push_str(&if since == "ahora" { "Acaba de llegar".to_string() } else { format!("Llegó {since}") });
        who.push_str(&format!(", {}", plural(a.calls as usize, "llamada", "llamadas")));
        muted(ui, who);
    }
    // (what it was refused and its token still lacks: the person sees it and gives it in one click, on the same token)
    let tok = app.state.tokens.list.ready().and_then(|l| l.iter().find(|t| t.id == a.id)).cloned();
    // (the list's words when the person has it: they change as soon as the token does)
    let scope = tok.as_ref().map_or(a.scope.as_str(), |t| t.scope.as_str());
    // (Capibot's token is made for one run and gone after it: its permissions say nothing a person can act on)
    if !scope.is_empty() && !a.revoked && !a.capibot() {
        muted(ui, format!("Usa el token «{}»: {scope}", a.name));
    }
    let lacks: Vec<String> = a.denied.iter().filter(|p| tok.as_ref().is_none_or(|t| !t.perms.contains(p))).cloned().collect();
    if !lacks.is_empty() && !a.revoked {
        if tok.is_none() && app.state.tokens.asked.is_none_or(|t| t.elapsed().as_secs() >= 5) {
            cmds.extend(app.state.tokens_refresh(true));
        }
        let names = app.state.tokens.names(&lacks).join(" y ");
        ui.horizontal_wrapped(|ui| {
            ui.add(theme::icon("lock", 15.0, theme::stale()));
            ui.add(egui::Label::new(RichText::new(format!("Le falta {names}")).size(theme::fs_sm())).wrap());
            if let Some(tok) = &tok
                && Btn::secondary("Dar permiso").icon("key-round").size(Size::Sm).tip("Abrir su token con ese permiso marcado: sigue sin que le des otro").show(ui).clicked()
            {
                let mut sheet = crate::tokens::Sheet::edit(tok);
                sheet.perms.extend(lacks.iter().cloned());
                app.state.dialog = Some(crate::state::Dialog::Token(Box::new(sheet)));
            }
        });
    }
    if !a.verdict.is_empty() {
        let good = a.verdict.starts_with("bueno");
        ui.horizontal_wrapped(|ui| {
            ui.add(theme::icon(if good { "circle-check" } else { "triangle-alert" }, 15.0, if good { theme::ok() } else { theme::stale() }));
            ui.add(egui::Label::new(RichText::new(wording::agent_verdict_es(&a.verdict)).size(theme::fs_sm())).wrap());
        });
    }
    if !a.said.is_empty() {
        muted(ui, a.said.clone());
    }
    if a.capibot() {
        // (its open question lives in its conversation: here one line, never the question twice)
        if a.asks.iter().any(|q| q.state == "waiting" && now < q.until) {
            ui.add_space(4.0);
            let open = app.state.capibot_chat.open;
            ui.horizontal_wrapped(|ui| {
                ui.add(theme::icon("message-circle", 15.0, theme::accent()));
                ui.label(RichText::new(if open { "Te hizo una pregunta: respóndela en su conversación, a la derecha." } else { "Te hizo una pregunta." }).size(theme::fs_md()));
                if !open && Btn::primary("Responder").icon("message-square").size(Size::Sm).show(ui).clicked() {
                    cmds.extend(app.state.capibot_chat_toggle(true));
                }
            });
        }
    } else {
        cmds.extend(asks(app, ui, a, now));
    }
    ui.add_space(6.0);
    // ---- the buttons
    let followed = app.state.watch.follow.on && app.state.watch.follow.agent.as_deref() == Some(a.id.as_str());
    let held = a.paused || a.stopped;
    if a.revoked {
        // (nothing to hold or resume: its calls are refused for good)
    } else if a.ended {
        if Btn::primary("Revisar").icon("scan-search").size(Size::Sm).tip("Ir a la Revisión de la última página que cambió").show(ui).clicked() {
            cmds.extend(app.state.review_agent(&a.id));
        }
    } else {
        let mut items = vec![
        if followed {
            Btn::primary("Siguiendo").icon("locate-fixed").size(Size::Sm).tip("La vista va donde trabaja: clic para dejar de seguirlo")
        } else {
            Btn::secondary("Seguir").icon("locate-fixed").size(Size::Sm).tip("La vista va a su página, a su paso y a la zona donde trabaja")
        },
        if held {
            Btn::secondary("Reanudar").icon("play").size(Size::Sm).tip("Que siga trabajando")
        } else {
            Btn::secondary("Pausar").icon("pause").size(Size::Sm).tip("Su próxima llamada espera hasta que lo reanudes")
        },
    ];
    // (Capibot: Detener ends its run, its conversation says so; an outside agent's Cancelar refuses its calls until resumed)
    let run = a.capibot().then(|| app.state.capibot.as_ref().and_then(|s| s.run.clone()).filter(|r| r.live() && r.token == a.id)).flatten();
    if a.capibot() {
        items.push(Btn::secondary("Conversación").icon("message-square").size(Size::Sm).tip("Lo que dice mientras trabaja: escríbele para preguntarle o cambiar lo que hace"));
        if run.is_some() {
            items.push(Btn::danger("Detener").icon("ban").size(Size::Sm).tip("Termina su corrida: lo que ya hizo queda hecho"));
        }
    } else if !a.stopped {
        items.push(Btn::danger("Cancelar").icon("ban").size(Size::Sm).tip("Sus llamadas se rechazan y sus trabajos se detienen, hasta que lo reanudes"));
    }
        match ui.horizontal(|ui| theme::buttons(ui, items)).inner {
            Some(0) if followed => app.state.unfollow(),
            Some(0) => cmds.extend(app.state.follow(&a.id)),
            Some(1) => cmds.extend(app.state.agent_control(&a.token, if held { "resume" } else { "pause" })),
            Some(2) if a.capibot() => cmds.extend(app.state.capibot_chat_toggle(true)),
            Some(3) if a.capibot() => {
                if let Some(r) = &run {
                    cmds.extend(app.state.capibot_stop(r.id));
                }
            }
            Some(2) => cmds.extend(app.state.agent_control(&a.token, "cancel")),
            _ => {}
        }
    }
    // ---- its calls, the newest first
    if !a.feed.is_empty() {
        ui.add_space(8.0);
        let now = now_ms();
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.spacing_mut().interact_size.y = 18.0;
        for c in a.rows() {
            let top = ui.cursor().top();
            app.agent_shots.tops.push((c.id, top));
            cmds.extend(call_row(app, ui, c, now));
            call_preview(app, ui, c, now);
        }
        if !a.all && a.left() > 0 {
            // (folded: the newest few; the rest one click away)
            ui.add_space(4.0);
            if Btn::quiet(&format!("Ver todas ({})", a.feed.len())).icon("chevron-down").size(Size::Sm).tip("Sus llamadas, de la más nueva a la más vieja").show(ui).clicked()
                && let Some(x) = app.state.watch.agents.iter_mut().find(|x| x.id == a.id)
            {
                x.all = true;
            }
        } else if a.left() > 0 {
            ui.add_space(4.0);
            if Btn::quiet(&format!("Cargar {} más", a.left().min(follow::PAGE))).size(Size::Sm).show(ui).clicked()
                && let Some(x) = app.state.watch.agents.iter_mut().find(|x| x.id == a.id)
            {
                x.pages += 1;
            }
        } else if a.calls as usize > a.feed.len() {
            ui.add_space(4.0);
            muted(ui, format!("Aquí están las últimas {} llamadas que vio esta app. Las anteriores no se guardan.", a.feed.len()));
        }
    }
    cmds
}

/// Its questions (`preguntar`): an open one with its options, one click answers it for everyone; the others, what came
/// of them.
fn asks(app: &mut CapikomaApp, ui: &mut egui::Ui, a: &Watched, now: u64) -> Vec<Cmd> {
    let mut cmds = vec![];
    for q in a.asks.iter().rev().take(3) {
        let open = q.state == "waiting" && now < q.until;
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.add(theme::icon("message-circle", 15.0, if open { theme::accent() } else { theme::muted() }));
            ui.add(egui::Label::new(RichText::new(&q.question).size(theme::fs_md()).color(if open { theme::text() } else { theme::muted() })).wrap());
        });
        // (Relleno generativo's squares, each shown on the page before the yes)
        if open && !q.squares.is_empty() {
            let words: Vec<(String, String)> = (1..=q.squares.len()).map(|i| (format!("Ver el {i}"), format!("Muestra en la página el cuadrado {i} que rellenaría"))).collect();
            let items: Vec<Btn> = words.iter().map(|(l, t)| Btn::quiet(l).icon("square-dashed").size(Size::Sm).tip(t)).collect();
            if let Some(i) = ui.horizontal_wrapped(|ui| theme::buttons(ui, items)).inner {
                cmds.extend(app.state.go_to_square(&q.key, q.squares[i]));
            }
        }
        if open {
            let left = q.until.saturating_sub(now).div_ceil(60_000).max(1);
            let cautious = q.options.get(q.cautious).cloned().unwrap_or_default();
            let items: Vec<Btn> = q.options.iter().enumerate().map(|(i, o)| (if i == q.cautious { Btn::secondary(o) } else { Btn::primary(o) }).size(Size::Sm)).collect();
            if let Some(i) = ui.horizontal_wrapped(|ui| theme::buttons(ui, items)).inner {
                cmds.extend(app.state.agent_answer(q.id, i));
            }
            muted(ui, format!("Si nadie responde en {left} min, sigue con «{cautious}»."));
        }
        if !open {
            let chosen = q.choice.and_then(|i| q.options.get(i)).cloned().unwrap_or_default();
            let said = match (q.state.as_str(), &q.by) {
                ("answered", Some(by)) => format!("{by} respondió «{chosen}»"),
                ("answered", None) => format!("Respondiste «{chosen}»"),
                _ => format!("Nadie respondió: siguió con «{chosen}»"),
            };
            muted(ui, said);
        }
        // (an agent's glossary review: approved here, in the app's own review)
        let in_app = q.state == "answered" && q.choice.and_then(|i| q.options.get(i)).is_some_and(|o| o.to_lowercase().contains("app"));
        if q.review.is_some() && (open || in_app) {
            let b = Btn::secondary("Revisar glosario").icon("languages").size(Size::Sm).tip("La revisión del glosario que hizo el agente: al aprobarla se traduce el capítulo y el agente sigue");
            if b.show(ui).clicked() {
                cmds.extend(app.state.glossary_of_agent(q));
            }
        }
    }
    cmds
}

/// A call's row: how it went, what it does, how long; a click goes where it worked.
fn call_row(app: &mut CapikomaApp, ui: &mut egui::Ui, c: &follow::Call, now: u64) -> Vec<Cmd> {
    let mut cmds = vec![];
    let tint = match c.state.as_str() {
        "bad" => theme::err(),
        "denied" => theme::stale(),
        "lost" | "canceled" => theme::muted(),
        _ => theme::text(),
    };
    let (ic, ic_tint) = match c.state.as_str() {
        "run" => (theme::AT_WORK, tint),
        "ok" => ("check", theme::ok()),
        "denied" => ("lock", theme::stale()),
        "lost" => ("circle-dashed", theme::muted()),
        "canceled" => ("x", theme::muted()),
        _ => ("triangle-alert", theme::err()),
    };
    let right = match c.state.as_str() {
        // (how long it's been at it, from 2 s on)
        "run" => Some(now.saturating_sub(c.at) / 1000).filter(|s| *s >= 2).map_or(String::new(), |s| format!("{s} s")),
        "lost" => "sin noticias".to_string(),
        "canceled" => "cancelada".to_string(),
        _ if c.ms > 0 => format!("{:.1} s", c.ms as f32 / 1000.0),
        _ => String::new(),
    };
    let row = egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(6, 3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                theme::state_icon(ui, ic, 14.0, ic_tint);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let r = ui.label(RichText::new(right).size(theme::fs_xs()).color(theme::muted()));
                    if c.state == "lost" {
                        r.on_hover_text("Nunca llegó cómo terminó esta llamada, por ejemplo porque el servidor se reinició. No quiere decir que fallara.");
                    }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.add(egui::Label::new(RichText::new(&c.what).size(theme::fs_sm()).color(tint)).truncate());
                    });
                });
            });
        })
        .response;
    let goes = c.zone.is_some() || c.step.is_some() || c.key != app.state.pg.key;
    if goes {
        let r = ui.interact(row.rect, egui::Id::unique(("agent-call", c.id)), egui::Sense::click());
        // (the row is the button, named by its call: a press by the keyboard or a reader reaches it, not only the pointer)
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &c.what));
        if r.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            if let Some(z) = c.zone {
                app.state.watch.hover = Some((c.key.clone(), z));
            }
        }
        if r.clicked() {
            cmds.extend(app.state.go_to_call(c));
        }
    }
    cmds
}

/// The height of a call's pictures on the list: always this, so the list doesn't jump as they arrive.
const SHOT_H: f32 = 96.0;
/// The line of Antes and Después over a change's pictures.
const SHOT_LABEL_H: f32 = 16.0;

/// Under a call's row: its picture, its before and after, or the first words of what it writes. Nothing, with no space,
/// when it has none or the server no longer does.
fn call_preview(app: &mut CapikomaApp, ui: &mut egui::Ui, c: &follow::Call, now: u64) {
    let keeps = now.saturating_sub(c.at) < follow::SHOT_KEEP_MS;
    let Some(shot) = c.shot.filter(|_| keeps) else {
        if !c.says.is_empty() {
            says_line(ui, &c.says);
        }
        return;
    };
    let w = ui.available_width() - 12.0;
    let labels = if shot == follow::Shot::Change { SHOT_LABEL_H } else { 0.0 };
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), labels + SHOT_H + 8.0), egui::Sense::hover());
    let clip = ui.clip_rect();
    let near = rect.intersects(clip.expand2(Vec2::new(0.0, clip.height())));
    if !near {
        return;
    }
    let ppp = ui.ctx().pixels_per_point();
    let kinds = shot.kinds();
    let gap = 6.0;
    let each = (w - gap * (kinds.len() - 1) as f32) / kinds.len() as f32;
    let client = app.client.clone();
    let ctx = ui.ctx().clone();
    let mut open = false;
    for (i, which) in kinds.iter().enumerate() {
        let left = rect.left() + 6.0 + (each + gap) * i as f32;
        let room = egui::Rect::from_min_size(egui::pos2(left, rect.top() + labels), Vec2::new(each, SHOT_H));
        if labels > 0.0 {
            let label = if *which == "before" { "Antes" } else { "Después" };
            ui.painter().text(egui::pos2(left, rect.top() + labels / 2.0), egui::Align2::LEFT_CENTER, label, egui::FontId::proportional(theme::fs_xs()), theme::muted());
        }
        let px = [(each * ppp).ceil() as u32, (SHOT_H * ppp).ceil() as u32];
        match app.agent_shots.get(&client, &ctx, c.id, which, near, px) {
            Some(tex) => {
                let at = super::agent_shots::fitted(&tex, room);
                egui::Image::from_texture(egui::load::SizedTexture::from_handle(&tex)).corner_radius(egui::CornerRadius::same(theme::radius())).paint_at(ui, at);
                app.agent_shots.rects.insert((c.id, which), at);
                let r = ui.interact(at, egui::Id::unique(("agent-shot", c.id, *which)), egui::Sense::click()).on_hover_text("Ver más grande");
                if r.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::ZoomIn);
                }
                open |= r.clicked();
            }
            // (the room it will take, quiet)
            None => {
                ui.painter().rect_filled(room, theme::radius(), theme::raise());
            }
        }
    }
    if open {
        app.agent_shots.open_big(&client, &ctx, c.id, &c.what, kinds.to_vec());
    }
}

/// The first words of what a call writes, at most two lines, under its row's words.
fn says_line(ui: &mut egui::Ui, says: &str) {
    let w = ui.available_width();
    let mut job = egui::text::LayoutJob::simple(says.to_string(), egui::FontId::proportional(theme::fs_sm()), theme::muted(), w - 32.0);
    job.wrap.max_rows = 2;
    let g = ui.painter().layout_job(job);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, g.size().y + 4.0), egui::Sense::hover());
    ui.painter().galley(rect.left_top() + Vec2::new(26.0, 0.0), g, theme::muted());
}

/// A call's pictures bigger, in the app's own sheet: Esc, the x or outside it closes.
fn big_shot(app: &mut CapikomaApp, ctx: &egui::Context) {
    let Some(big) = &app.agent_shots.big else { return };
    let (what, kinds) = (big.what.clone(), big.kinds.clone());
    let screen = ctx.content_rect();
    let mut close = false;
    let r = egui::Modal::new(egui::Id::unique("agent-shot-big")).backdrop_color(super::overlays::BACKDROP).frame(super::overlays::modal_frame()).show(ctx, |ui| {
        let w = (screen.width() - 120.0).min(1000.0 * kinds.len() as f32);
        let h = (screen.height() - 170.0).max(160.0);
        ui.set_width(w);
        ui.horizontal(|ui| {
            ui.add(egui::Label::new(RichText::new(&what).font(theme::semi(theme::fs_md()))).truncate());
            theme::at_right(ui, "agent-shot-big-close", |ui| {
                close = Btn::icon_only("x", "Cerrar").size(Size::Sm).show(ui).clicked();
            });
        });
        ui.add_space(8.0);
        let gap = 12.0;
        let each = (w - gap * (kinds.len() - 1) as f32) / kinds.len() as f32;
        let (rect, _) = ui.allocate_exact_size(Vec2::new(w, h + SHOT_LABEL_H), egui::Sense::hover());
        for (i, which) in kinds.iter().enumerate() {
            let left = rect.left() + (each + gap) * i as f32;
            let room = egui::Rect::from_min_size(egui::pos2(left, rect.top() + SHOT_LABEL_H), Vec2::new(each, h));
            if kinds.len() > 1 {
                let label = if *which == "before" { "Antes" } else { "Después" };
                ui.painter().text(egui::pos2(left, rect.top() + SHOT_LABEL_H / 2.0), egui::Align2::LEFT_CENTER, label, egui::FontId::proportional(theme::fs_xs()), theme::muted());
            }
            match app.agent_shots.big_pic(which) {
                Some(Some(tex)) => {
                    let at = egui::Rect::from_center_size(room.center(), super::agent_shots::fitted(&tex, room).size());
                    egui::Image::from_texture(egui::load::SizedTexture::from_handle(&tex)).paint_at(ui, at);
                }
                // (it just left the server: nothing to show, the sheet says so)
                Some(None) => {
                    ui.painter().text(room.center(), egui::Align2::CENTER_CENTER, "Esta imagen ya no está", egui::FontId::proportional(theme::fs_sm()), theme::muted());
                }
                None => {
                    ui.painter().rect_filled(room, theme::radius(), theme::raise());
                }
            }
        }
    });
    if close || r.should_close() {
        app.agent_shots.big = None;
    }
}

/// Conectar un agente: the message for this work and page, copied (it holds no secret), and the next step: the agent will
/// ask for a token, with Nuevo token right here if the person has none for this work.
fn connect(app: &mut CapikomaApp, ui: &mut egui::Ui, work: &str, working: bool) -> Vec<Cmd> {
    let mut cmds = vec![];
    cmds.extend(app.state.tokens_refresh(false));
    let names = vec![app.state.title(work)];
    let at = crate::pagestate::split_key(&app.state.pg.key).map(|(_, c, p)| (c, p));
    let at = at.as_ref().map(|(c, p)| (c.as_str(), p.as_str()));
    let server = app.client.base().to_string();
    // (Capibot: what it's on in the scan, and using it, beside the outside agent's message)
    cmds.extend(super::capibot::state_lines(app, ui, work));
    let chapter = at.map(|(c, _)| c.to_string());
    let page = at.map(|(_, p)| p.to_string());
    if app.state.watch.connecting.as_deref() != Some(work) {
        let b = if working { Btn::secondary("Conectar otro agente") } else { Btn::secondary("Conectar un agente") };
        let paid = super::billing::paid_off(app, work);
        let capibot_off = if chapter.is_none() { Some("Abre un capítulo para usar Capibot".to_string()) } else { paid.as_ref().map(|o| o.why.clone()) };
        let items = vec![b.icon("link").tip("Copia el mensaje para tu agente. No lleva ninguna clave: el agente te pedirá un token"), super::capibot::button(working).disabled(capibot_off.as_deref())];
        match ui.horizontal(|ui| theme::buttons(ui, items)).inner {
            Some(0) => {
                ui.ctx().copy_text(crate::config::agent_prompt(&server, &names, at));
                app.state.toast("Mensaje copiado: pégalo en tu agente", false);
                app.state.watch.connecting = Some(work.to_string());
            }
            Some(1) => {
                if let Some(ch) = &chapter {
                    cmds.extend(app.state.open_capibot(work, ch, page.as_deref()));
                }
            }
            _ => {}
        }
        if let Some(o) = paid.as_ref().filter(|_| chapter.is_some()) {
            super::billing::paid_off_line(&mut app.state, ui, o);
        }
    } else {
        ui.label(RichText::new("Pega el mensaje en tu agente").font(theme::semi(theme::fs_md())));
        ui.add_space(2.0);
        muted(ui, "Ya está copiado. Después te va a pedir un token.");
        ui.add_space(6.0);
        prompt_box(app, ui, &server, &names, at);
    }
    ui.add_space(8.0);
    let n = app.state.tokens.opening(work);
    if app.state.tokens.list.ready().is_some() {
        muted(ui, match n {
            0 => "Todavía no tienes un token para esta obra.".to_string(),
            1 => "Tienes un token para esta obra.".to_string(),
            n => format!("Tienes {n} tokens para esta obra."),
        });
        ui.add_space(4.0);
        let b = if n == 0 { Btn::primary("Nuevo token") } else { Btn::secondary("Nuevo token") };
        if b.icon("key-round").tip("Crear un token con esta obra marcada").show(ui).clicked() {
            cmds.extend(super::tokens::open_new(&mut app.state, &[work.to_string()]));
        }
    }
    cmds
}

/// The message for an outside agent: safe to paste anywhere. One button copies it, and it shows.
pub fn prompt_box(app: &mut CapikomaApp, ui: &mut egui::Ui, server: &str, names: &[String], at: Option<(&str, &str)>) {
    muted(ui, "Pégalo tal cual en tu agente (Claude, DeepSeek, GPT u otro): te pide un token si no lo tiene, pregunta lo que falte del trabajo y empieza. No lleva ninguna clave.");
    ui.add_space(6.0);
    if Btn::secondary("Copiar el mensaje").icon("copy").tip("Copiarlo para pegarlo en tu agente").show(ui).clicked() {
        ui.ctx().copy_text(crate::config::agent_prompt(server, names, at));
        app.state.toast("Mensaje copiado: pégalo en tu agente", false);
    }
    ui.add_space(6.0);
    let mut prompt = crate::config::agent_prompt(server, names, at);
    egui::ScrollArea::vertical().id_salt("agent-prompt").max_height(180.0).show(ui, |ui| {
        theme::edit(ui, egui::TextEdit::multiline(&mut prompt).desired_width(ui.available_width()).font(egui::FontId::monospace(theme::fs_sm())).interactive(true));
    });
}

