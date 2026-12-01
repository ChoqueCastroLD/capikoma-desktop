//! Buscar texto con IA reading the page: «Buscando texto con IA…» over the window with its progress and Cancelar. The
//! reading runs off the window's thread (a Capishot job); meanwhile nothing reaches the page or the app (no clicks, no
//! keys but Esc, which cancels), so the page can't be edited nor left.

use eframe::egui::{self, RichText};

use crate::app::CapikomaApp;
use crate::state::Screen;
use crate::theme::{self, Btn};

pub const SAID: &str = "Buscando texto con IA…";

/// Over everything while it reads; Cancelar or Esc stop it, the page as it was.
pub fn cover(app: &mut CapikomaApp, ctx: &egui::Context) {
    let reading = if app.state.screen == Screen::Page { app.editor.reading_text() } else { None };
    app.state.reading_text = reading.is_some();
    let Some((_, progress)) = reading else { return };
    let cpu = app.editor.text_search_on_cpu();
    // (what the keyboard does is the cover's: Esc cancels, the rest goes nowhere)
    let esc = ctx.input_mut(|i| {
        let esc = i.consume_key(egui::Modifiers::NONE, egui::Key::Escape);
        i.events.retain(|e| !matches!(e, egui::Event::Key { .. } | egui::Event::Text(_) | egui::Event::Paste(_) | egui::Event::Copy | egui::Event::Cut));
        esc
    });
    let screen = ctx.content_rect();
    let over = app.editor.xform.as_ref().map_or(screen, |x| x.canvas_rect()).intersect(screen);
    let mut cancel = esc;
    egui::Area::new(egui::Id::unique("reading-text")).order(egui::Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
        // (every press lands here, none behind)
        ui.allocate_rect(screen, egui::Sense::click_and_drag());
        ui.painter().rect_filled(screen, 0.0, super::overlays::BACKDROP);
        let card = egui::Rect::from_center_size(over.center(), egui::vec2(340.0, 132.0));
        ui.scope_builder(egui::UiBuilder::new().max_rect(card), |ui| {
            super::overlays::modal_frame().show(ui, |ui| {
                ui.set_width(card.width() - 40.0);
                ui.label(RichText::new(SAID).font(theme::semi(theme::fs_lg())).color(theme::text()));
                ui.add_space(10.0);
                let (bar, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 4.0), egui::Sense::hover());
                ui.painter().rect_filled(bar, 2.0, theme::line());
                // (the model says how far it is only on a page read in pieces: else a stretch that runs along the bar)
                let done = if progress > 0.0 {
                    egui::Rect::from_min_size(bar.min, egui::vec2(bar.width() * progress.min(1.0), bar.height()))
                } else {
                    let t = (ui.input(|i| i.time) * 0.7).fract() as f32;
                    let w = bar.width() * 0.3;
                    egui::Rect::from_min_size(egui::pos2(bar.left() - w + (bar.width() + w) * t, bar.top()), egui::vec2(w, bar.height())).intersect(bar)
                };
                ui.painter().rect_filled(done, 2.0, theme::accent());
                ui.add_space(6.0);
                let said = match (progress > 0.0, cpu) {
                    (true, true) => format!("{} %, en el procesador", (progress * 100.0).round() as u32),
                    (true, false) => format!("{} %", (progress * 100.0).round() as u32),
                    (false, true) => "En el procesador: puede tardar unos segundos".to_string(),
                    (false, false) => "Unos segundos".to_string(),
                };
                ui.label(RichText::new(said).size(theme::fs_sm()).color(theme::muted()));
                ui.add_space(8.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    cancel |= Btn::secondary("Cancelar").tip("Deja de buscar; la página queda como estaba (Esc)").show(ui).clicked();
                });
            });
        });
    });
    if cancel {
        app.editor.cancel_reading();
    }
    ctx.request_repaint();
}
