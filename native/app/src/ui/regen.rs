//! Regenerar con IA's window (regen.rs runs it): what to do (a preset, Limpiar textos y SFX first, or the person's own
//! words), the model with what it charges and takes, the note on failed tries, and Generar.

use eframe::egui::{self, Color32, RichText, Vec2};

use crate::app::CapikomaApp;
use crate::regen;
use crate::theme::{self, Btn, Size};

const W: f32 = 560.0;

/// Whether the window can be on: the page open in its cleaning stage.
fn on(app: &CapikomaApp) -> bool {
    app.state.screen == crate::state::Screen::Page && app.state.config.is_none() && app.state.step().id == "clean" && app.editor.open.is_some()
}

/// What keeps Generar off, in the words of the line that says it.
fn why_off(app: &CapikomaApp, work: &str) -> Option<String> {
    match &app.editor.regen.info {
        None => return Some("Consultando los modelos".into()),
        Some(Err(e)) => return Some(e.clone()),
        Some(Ok(i)) if !i.configured => return Some("Regenerar con IA no está configurado en este servidor.".into()),
        _ => {}
    }
    if let Some(why) = super::translate::why_off(app, work) {
        return Some(why);
    }
    if app.editor.regen.prompt.trim().is_empty() {
        return Some("Escribe qué quieres que haga el modelo".into());
    }
    None
}

pub fn window(app: &mut CapikomaApp, ctx: &egui::Context) {
    if !app.editor.regen.open {
        return;
    }
    if !on(app) {
        if !app.editor.regen.busy() {
            app.editor.regen.open = false;
        }
        return;
    }
    let Some((work, _, _)) = crate::pagestate::split_key(&app.state.pg.key) else { return };
    let busy = app.editor.regen.busy();
    if !busy && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
        app.editor.regen.open = false;
        return;
    }
    let why = why_off(app, &work);
    let payer = super::translate::payer(app, &work).ok();
    let scan_name = payer.as_ref().map(|s| s.nombre.clone());
    let topup = payer.filter(crate::translate::needs_topup);
    let long = app.editor.page_size().map_or(0, |(w, h)| w.max(h));
    let info = app.editor.regen.info_ok().cloned();
    let screen = ctx.content_rect();
    let mut generate = false;
    let mut close = false;
    egui::Modal::new(egui::Id::unique("regen-window")).backdrop_color(super::overlays::BACKDROP).frame(super::overlays::modal_frame()).show(ctx, |ui| {
        ui.set_width(W.min(screen.width() - 80.0));
        ui.horizontal(|ui| {
            ui.add(theme::icon("sparkles", 20.0, theme::text()));
            ui.add_space(4.0);
            ui.label(RichText::new("Regenerar con IA").font(theme::semi(theme::fs_xl())));
        });
        ui.add_space(4.0);
        ui.add(
            egui::Label::new(
                RichText::new("Una IA vuelve a dibujar la página entera. Solo lo que cambie se pone sobre la página, en una capa que se deshace con Ctrl+Z; lo demás conserva sus píxeles, su tamaño y su resolución.")
                    .size(theme::fs_md())
                    .color(theme::muted()),
            )
            .wrap(),
        );
        egui::ScrollArea::vertical().max_height((screen.height() - 240.0).max(200.0)).auto_shrink([false, true]).show(ui, |ui| {
            ui.add_enabled_ui(!busy, |ui| {
                // ---- what to do
                ui.add_space(10.0);
                ui.label(RichText::new("Qué hacer").font(theme::semi(theme::fs_md())));
                ui.add_space(4.0);
                if let Some(i) = &info {
                    let custom = i.presets.len();
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                        for (k, p) in i.presets.iter().enumerate() {
                            if ui.selectable_label(app.editor.regen.preset == k, RichText::new(&p.label).size(theme::fs_sm())).clicked() {
                                app.editor.regen.pick_preset(k);
                            }
                        }
                        if ui.selectable_label(app.editor.regen.preset == custom, RichText::new("Personalizado").size(theme::fs_sm())).clicked() {
                            app.editor.regen.preset = custom;
                        }
                    });
                    ui.add_space(6.0);
                    let before = app.editor.regen.prompt.clone();
                    let edit = egui::TextEdit::multiline(&mut app.editor.regen.prompt)
                        .hint_text("Qué debe hacer el modelo con la página")
                        .char_limit(regen::PROMPT_MAX)
                        .desired_rows(4)
                        .desired_width(f32::INFINITY);
                    let field = ui.add(edit);
                    field.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Qué debe hacer el modelo"));
                    // (the preset's words changed by hand: the person's own now)
                    if app.editor.regen.prompt != before && app.editor.regen.preset_info().is_some_and(|p| p.prompt != app.editor.regen.prompt) {
                        app.editor.regen.preset = custom;
                    }
                    if app.editor.regen.preset_info().is_some_and(|p| p.from == "base") {
                        ui.add_space(2.0);
                        ui.label(RichText::new("Parte de la página con sus letras originales, para traducirlas.").size(theme::fs_sm()).color(theme::muted()));
                    }
                }
                // ---- the model
                ui.add_space(12.0);
                ui.label(RichText::new("Modelo").font(theme::semi(theme::fs_md())));
                ui.add_space(4.0);
                if let Some(i) = &info {
                    let picked = app.editor.regen.picked().map(|m| m.id.clone()).unwrap_or_default();
                    for m in &i.models {
                        let (_, charge) = m.for_page(long, i.big_from);
                        let sel = m.id == picked;
                        let frame = egui::Frame::new()
                            .fill(if sel { theme::accent().gamma_multiply(0.12) } else { Color32::TRANSPARENT })
                            .stroke(egui::Stroke::new(1.0, if sel { theme::accent() } else { theme::line2() }))
                            .corner_radius(egui::CornerRadius::same(theme::radius()))
                            .inner_margin(egui::Margin::symmetric(10, 6));
                        let r = frame
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(&m.label).font(theme::semi(theme::fs_md())));
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        ui.label(
                                            RichText::new(format!("Unos {} · unos {} s", crate::translate::money(charge), m.secs)).size(theme::fs_sm()).color(theme::muted()),
                                        );
                                    });
                                });
                                ui.add(egui::Label::new(RichText::new(&m.said).size(theme::fs_sm()).color(theme::muted())).wrap());
                            })
                            .response
                            .interact(egui::Sense::click());
                        r.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, sel, &m.label));
                        if r.clicked() {
                            app.editor.regen.model = m.id.clone();
                        }
                        ui.add_space(4.0);
                    }
                    ui.add_space(4.0);
                    ui.add(egui::Label::new(RichText::new(regen::failed_note(i.back)).size(theme::fs_sm()).color(theme::muted())).wrap());
                } else if let Some(Err(e)) = &app.editor.regen.info {
                    super::tools::line(ui, Some(e), theme::err());
                } else {
                    super::tools::line(ui, Some("Consultando los modelos"), theme::muted());
                }
            });
        });
        ui.add_space(10.0);
        // ---- the line kept for what it's doing or why not, then the buttons
        let model = app.editor.regen.picked().cloned();
        let (text, colour): (Option<String>, Color32) = if busy {
            let secs = app.editor.regen.seconds().unwrap_or(0);
            let usual = model.as_ref().map(|m| format!(" Suele tardar unos {} s.", m.secs)).unwrap_or_default();
            (Some(format!("Generando, {secs} s.{usual}")), theme::muted())
        } else if let Some(e) = &app.editor.regen.error {
            (Some(e.clone()), theme::err())
        } else if let Some(w) = &why {
            (Some(w.clone()), theme::err())
        } else {
            let price = model.as_ref().zip(info.as_ref()).map(|(m, i)| m.for_page(long, i.big_from).1);
            let from = scan_name.as_deref().map(|n| format!(" {}", crate::billing::from_balance(n))).unwrap_or_default();
            (price.map(|p| format!("Se cobran unos {}{from}, según lo que cueste de verdad.", crate::translate::money(p))), theme::muted())
        };
        match (&topup, &text) {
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
        ui.add_space(8.0);
        ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), theme::H), egui::Layout::right_to_left(egui::Align::Center), |ui| {
            generate = Btn::primary(if busy { "Generando" } else { "Generar" })
                .paid()
                .icon("sparkles")
                .tip("Regenerar la página con el modelo elegido")
                .disabled(why.as_deref())
                .loading(busy)
                .show(ui)
                .clicked();
            close = Btn::secondary(if busy { "Cancelar" } else { "Cerrar" }).tip(if busy { "Nada se pone en la página" } else { "Esc" }).show(ui).clicked();
        });
    });
    if generate && why.is_none() {
        app.editor.regen_start(ctx);
    }
    if close {
        if app.editor.regen.busy() {
            app.editor.regen_cancel();
        }
        app.editor.regen.open = false;
    }
    if busy {
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
    }
}
