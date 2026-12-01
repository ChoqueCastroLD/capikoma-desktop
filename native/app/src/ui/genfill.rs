//! Relleno generativo over the canvas: the zone drawn and adjusted by the pointer, any shape of rectangle, in the page's
//! pixels (genfill.rs says what it may be), and its bar under it with what to paint, the price and Generar.

use eframe::egui::{self, Color32, Pos2, Rect, RichText, Sense, Stroke, Vec2};

use crate::app::CapikomaApp;
use crate::editor::CleanTool;
use crate::genfill::{self, Held, Zone};
use crate::theme::{self, Btn, Size};

const HANDLE: f32 = 9.0;
const BAR_W: f32 = 430.0;
/// How far a press goes before it's a new zone.
const DRAG_FROM: f32 = 4.0;

fn on(app: &CapikomaApp) -> bool {
    app.state.screen == crate::state::Screen::Page
        && app.state.config.is_none()
        && !app.editor.full()
        && app.state.step().id == "clean"
        && app.editor.clean_tool == Some(CleanTool::GenFill)
}

fn doc_of(app: &CapikomaApp, rect: Rect, at: Pos2) -> Option<[f64; 2]> {
    let (w, h) = app.editor.page_size()?;
    let f = app.editor.frac_in_pane(rect, at)?;
    Some([f[0] * f64::from(w), f[1] * f64::from(h)])
}

fn screen_of(app: &CapikomaApp, rect: Rect, z: Zone) -> Option<Rect> {
    let (w, h) = app.editor.page_size()?;
    let (w, h) = (f64::from(w), f64::from(h));
    let a = app.editor.frac_point(rect, [f64::from(z.x) / w, f64::from(z.y) / h])?;
    let b = app.editor.frac_point(rect, [f64::from(z.x + z.w) / w, f64::from(z.y + z.h) / h])?;
    Some(Rect::from_two_pos(a, b))
}

fn corner_hit(sq: Rect, at: Pos2) -> Option<usize> {
    [sq.left_top(), sq.right_top(), sq.right_bottom(), sq.left_bottom()].iter().position(|c| Rect::from_center_size(*c, Vec2::splat(HANDLE + 6.0)).contains(at))
}

/// The tool's area over the live clean pane, before Capishot reads this frame's press.
pub fn over_pane(app: &mut CapikomaApp, ui: &egui::Ui, rect: Rect) {
    if !on(app) {
        app.editor.genfill.held = None;
        return;
    }
    let ctx = ui.ctx().clone();
    let free = app.state.dialog.is_none() && !app.editor.genfill.busy();
    if free && !ctx.egui_wants_keyboard_input() && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
        app.editor.genfill.zone = None;
        app.editor.genfill.held = None;
        app.editor.genfill.error = None;
    }
    egui::Area::new(egui::Id::unique("gen-fill-page")).order(egui::Order::Middle).fixed_pos(rect.min).constrain(false).show(&ctx, |ui| {
        let r = ui.allocate_response(rect.size(), Sense::click_and_drag());
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Relleno generativo sobre la página"));
        pointer(app, ui, &r, rect);
        draw(app, ui, rect);
    });
}

fn pointer(app: &mut CapikomaApp, ui: &egui::Ui, r: &egui::Response, rect: Rect) {
    let ctx = ui.ctx().clone();
    let ppp = ctx.pixels_per_point();
    let Some(at) = ctx.pointer_latest_pos() else { return };
    // ---- the wheel and the hand, as with the canvas's own tools
    if r.hovered() {
        let (zoom, scroll) = ui.input(|i| (i.zoom_delta(), i.smooth_scroll_delta));
        let factor = zoom * (scroll.y / 400.0).exp();
        if (factor - 1.0).abs() > 1e-4 {
            app.editor.zoom_in_pane(rect, at, factor, ppp);
        }
    }
    if ui.input(|i| i.pointer.middle_down() || i.key_down(egui::Key::Space)) {
        app.editor.pan_panes(ui.input(|i| i.pointer.delta()), ppp);
        ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
        return;
    }
    let Some((pw, ph)) = app.editor.page_size() else { return };
    let page = (pw, ph);
    let busy = app.editor.genfill.busy();
    let Some(doc) = doc_of(app, rect, at) else { return };
    let square = app.editor.genfill.zone;
    let sq_screen = square.and_then(|s| screen_of(app, rect, s));
    let hit = sq_screen.and_then(|sq| corner_hit(sq, at));
    if r.hovered() && !busy && ui.input(|i| i.pointer.primary_pressed()) {
        let held = match (hit, square.zip(sq_screen)) {
            (Some(i), Some((s, _))) => Held::Corner(genfill::anchor_of(s, i)),
            (_, Some((s, sq))) if sq.contains(at) => Held::Move([doc[0] - f64::from(s.x), doc[1] - f64::from(s.y)]),
            _ => Held::New([doc[0].clamp(0.0, f64::from(pw)), doc[1].clamp(0.0, f64::from(ph))]),
        };
        app.editor.genfill.held = Some(held);
        app.editor.genfill.error = None;
    }
    if r.hovered() && !busy {
        ctx.set_cursor_icon(match (hit, sq_screen.is_some_and(|sq| sq.contains(at))) {
            (Some(0 | 2), _) => egui::CursorIcon::ResizeNwSe,
            (Some(_), _) => egui::CursorIcon::ResizeNeSw,
            (None, true) => egui::CursorIcon::Grab,
            _ => egui::CursorIcon::Crosshair,
        });
    }
    let g = &mut app.editor.genfill;
    match g.held {
        Some(Held::New(from)) if r.dragged() || ui.input(|i| i.pointer.primary_down()) => {
            // (a press that hasn't really moved draws nothing yet)
            let far = ui.input(|i| i.pointer.press_origin()).is_some_and(|o| o.distance(at) >= DRAG_FROM);
            if far {
                g.zone = Some(genfill::from_drag(from, doc, page));
            }
        }
        Some(Held::Corner(anchor)) => {
            g.zone = Some(genfill::resized(anchor, doc, page));
        }
        Some(Held::Move(off)) => {
            if let Some(s) = g.zone {
                g.zone = Some(genfill::moved(s, [doc[0] - off[0] - f64::from(s.x), doc[1] - off[1] - f64::from(s.y)], page));
            }
        }
        _ => {}
    }
    if ui.input(|i| i.pointer.primary_released()) {
        g.held = None;
    }
}

fn draw(app: &CapikomaApp, ui: &egui::Ui, rect: Rect) {
    let Some(z) = app.editor.genfill.zone else { return };
    let Some(sq) = screen_of(app, rect, z) else { return };
    let painter = ui.painter().with_clip_rect(rect);
    let bad = app.editor.page_size().is_none_or(|p| genfill::zone_problem(z, p).is_some());
    let ink = if bad { theme::err() } else { theme::accent() };
    painter.rect_stroke(sq, 0.0, Stroke::new(3.0, Color32::from_black_alpha(90)), egui::StrokeKind::Outside);
    painter.rect_stroke(sq, 0.0, Stroke::new(1.5, ink), egui::StrokeKind::Outside);
    for c in [sq.left_top(), sq.right_top(), sq.right_bottom(), sq.left_bottom()] {
        let b = Rect::from_center_size(c, Vec2::splat(HANDLE));
        painter.rect_filled(b, 1.0, Color32::WHITE);
        painter.rect_stroke(b, 1.0, Stroke::new(1.0, ink), egui::StrokeKind::Inside);
    }
}

/// What keeps Generar off, in the words of the line it says it in.
fn why_off(app: &CapikomaApp, work: &str, zone: Zone) -> Option<String> {
    if let Some(Err(e)) = &app.editor.genfill.info {
        return Some(e.clone());
    }
    if app.editor.genfill.info.as_ref().and_then(|i| i.as_ref().ok()).is_some_and(|i| !i.configured) {
        return Some("El Relleno generativo no está configurado en este servidor.".to_string());
    }
    if let Some(why) = super::translate::why_off(app, work) {
        return Some(why);
    }
    genfill::zone_problem(zone, app.editor.page_size()?)
}

/// The bar under the zone: what to paint, the price and Generar. Draws over everything: its own Area.
pub fn bar(app: &mut CapikomaApp, ctx: &egui::Context) {
    if !on(app) {
        return;
    }
    let Some(square) = app.editor.genfill.zone else { return };
    let model_side = app.editor.page_size().and_then(|p| genfill::square_for(square, p)).map(|s| s.side);
    let Some((work, _, _)) = crate::pagestate::split_key(&app.state.pg.key) else { return };
    let Some(xf) = app.editor.xform else { return };
    let area = xf.canvas_rect();
    let Some(sel) = pane_square(app, area, square) else { return };
    if !sel.intersects(area) {
        return;
    }
    const GAP: f32 = 8.0;
    let id = egui::Id::unique("gen-fill-bar");
    let height = ctx.data(|d| d.get_temp::<Vec2>(id)).map_or(112.0, |v| v.y);
    let y = if sel.bottom() + GAP + height <= area.bottom() {
        sel.bottom() + GAP
    } else if sel.top() - GAP - height >= area.top() {
        sel.top() - GAP - height
    } else {
        area.bottom() - height - GAP
    };
    let x = (sel.center().x - BAR_W / 2.0).clamp(area.left() + GAP, (area.right() - BAR_W - GAP).max(area.left() + GAP));
    let frame = egui::Frame::new()
        .fill(theme::panel())
        .stroke(Stroke::new(1.0, theme::line2()))
        .corner_radius(egui::CornerRadius::same(theme::radius() + 2))
        .inner_margin(egui::Margin::same(8))
        .shadow(egui::Shadow { offset: [0, 4], blur: 12, spread: 0, color: Color32::from_black_alpha(70) });
    let busy = app.editor.genfill.busy();
    let why = why_off(app, &work, square);
    let payer = super::translate::payer(app, &work).ok();
    let scan_name = payer.as_ref().map(|s| s.nombre.clone());
    let topup = payer.filter(crate::translate::needs_topup);
    let info = app.editor.genfill.info.as_ref().and_then(|i| i.as_ref().ok()).cloned();
    let r = egui::Area::new(id).order(egui::Order::Foreground).fixed_pos(egui::pos2(x, y)).show(ctx, |ui| {
        frame.show(ui, |ui| {
            ui.set_width(BAR_W - 16.0);
            ui.spacing_mut().item_spacing.y = 6.0;
            ui.add_enabled_ui(!busy, |ui| {
                let edit = egui::TextEdit::singleline(&mut app.editor.genfill.prompt)
                    .hint_text("Qué pintar aquí (opcional)")
                    .char_limit(genfill::PROMPT_MAX)
                    .desired_width(f32::INFINITY);
                let field = ui.add(edit);
                field.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Qué pintar aquí"));
                field.on_hover_text("Vacío: quita las letras y continúa el dibujo de alrededor. Se pinta con el estilo de la página y sin letras.");
            });
            let mut generate = false;
            let mut close = false;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let mut said = format!("{} × {} px", square.w, square.h);
                if let Some(p) = info.as_ref().and_then(|i| model_side.and_then(|s| genfill::estimate(i, s))) {
                    said.push_str(&format!("  Unos {}", crate::translate::money(p)));
                    if let Some(n) = &scan_name {
                        said.push_str(&format!(" {}", crate::billing::from_balance(n)));
                    }
                }
                // (the buttons first, from the right; the size and price wrap in what they leave: "Generar igual" is wider, and
                // the price ran under it)
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let warned = app.editor.genfill.pattern.is_some_and(|(s, _)| s == square);
                    let label = if busy {
                        "Generando"
                    } else if warned {
                        "Generar igual"
                    } else {
                        "Generar"
                    };
                    close = Btn::icon_only("x", if busy { "Cancelar y cerrar" } else { "Cerrar" }).size(Size::Sm).show(ui).clicked();
                    generate = Btn::primary(label)
                        .icon("sparkles")
                        .size(Size::Sm)
                        .tip("Pintar esta selección con IA")
                        .disabled(why.as_deref())
                        .loading(busy)
                        .show(ui)
                        .clicked();
                    ui.add_space(4.0);
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.add(egui::Label::new(RichText::new(said).size(theme::fs_sm()).color(theme::muted())).wrap());
                    });
                });
            });
            // (the line kept for what it's doing or why it can't: nothing moves when it appears)
            let (text, colour): (Option<String>, Color32) = if busy {
                let secs = app.editor.genfill.seconds().unwrap_or(0);
                (Some(format!("Generando, {secs} s. Suele tardar unos 15 s. Con la X se cancela.")), theme::muted())
            } else if let Some(e) = &app.editor.genfill.error {
                (Some(e.clone()), theme::err())
            } else if let Some((_, share)) = app.editor.genfill.pattern.filter(|(s, _)| *s == square) {
                (Some(genfill::pattern_said(share)), theme::stale())
            } else if let Some(w) = &why {
                (Some(w.clone()), theme::err())
            } else {
                (None, theme::muted())
            };
            match (&topup, &text) {
                // (no balance: how to top up, with Recargar right there)
                (Some(s), Some(t)) => {
                    ui.horizontal(|ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            super::billing::recargar(&mut app.state, ui, s, Size::Sm);
                            ui.add(egui::Label::new(RichText::new(t).size(theme::fs_sm()).color(colour)).wrap());
                        });
                    });
                }
                _ => super::tools::line(ui, text.as_deref(), colour),
            }
            if generate {
                let ok = why.is_none();
                app.editor.gen_start(ok, ctx);
            }
            if close {
                if app.editor.genfill.busy() {
                    app.editor.gen_cancel();
                } else {
                    app.editor.genfill.zone = None;
                    app.editor.genfill.error = None;
                }
            }
            if app.editor.genfill.busy() {
                ctx.request_repaint_after(std::time::Duration::from_millis(250));
            }
        });
    });
    ctx.data_mut(|d| d.insert_temp(id, r.response.rect.size()));
}

/// The zone on screen, for the bar (through the canvas's transform, which doesn't need the pane's rect).
fn pane_square(app: &CapikomaApp, area: Rect, z: Zone) -> Option<Rect> {
    let xf = app.editor.xform?;
    let sel = xf.doc_rect([f64::from(z.x), f64::from(z.y), f64::from(z.w), f64::from(z.h)]);
    (area.width() > 0.0).then_some(sel)
}
