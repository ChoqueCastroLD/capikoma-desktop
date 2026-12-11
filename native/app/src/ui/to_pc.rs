//! Tus obras en tu PC: the notice that asks a person still on the official server to bring their works down (Descargar mis
//! obras, with how far it is), and once they are here, where they live with a way to open the folder.

use eframe::egui::{self, RichText};

use crate::CapikomaApp;
use crate::state::Cmd;
use crate::theme::{self, Btn, Size};

/// The notice, on the welcome and over the works, while the person's works are still on the official server.
pub fn card(app: &mut CapikomaApp, ui: &mut egui::Ui, w: f32) -> Vec<Cmd> {
    let mut cmds = vec![];
    if !app.state.pc_offer || app.state.on_pc {
        return cmds;
    }
    let t = app.state.to_pc.clone();
    egui::Frame::new()
        .fill(theme::panel2())
        .stroke(egui::Stroke::new(1.0, theme::line2()))
        .corner_radius(egui::CornerRadius::same(theme::radius()))
        .inner_margin(egui::Margin::symmetric(18, 14))
        .show(ui, |ui| {
            ui.set_width(w - 36.0);
            ui.spacing_mut().item_spacing.y = 6.0;
            ui.label(RichText::new("Tus obras ahora viven en tu PC").font(theme::semi(theme::fs_lg())));
            ui.add(
                egui::Label::new(
                    RichText::new(
                        "Capikoma ya no guarda las obras en el servidor. Descárgalas una vez: se abren desde tus archivos, en Documentos\\Capikoma, y sigues trabajando igual. Tu cuenta queda para tu scan y la IA de pago.",
                    )
                    .color(theme::muted()),
                )
                .wrap(),
            );
            ui.add_space(4.0);
            match &t {
                // (under way: how far, the work coming down now)
                Some(t) if t.error.is_empty() => {
                    let part = if t.total > 0 { t.done as f32 / t.total as f32 } else { 0.0 };
                    ui.add(egui::ProgressBar::new(part).desired_width(w - 36.0).desired_height(6.0));
                    let line = if t.total > 0 {
                        format!("{} de {} obras. {}", t.done, t.total, t.work)
                    } else {
                        t.work.clone()
                    };
                    ui.label(RichText::new(line).size(theme::fs_sm()).color(theme::muted()));
                    ui.label(RichText::new("Puedes seguir trabajando mientras baja.").size(theme::fs_sm()).color(theme::muted()));
                }
                _ => {
                    let again = t.as_ref().is_some_and(|t| !t.error.is_empty());
                    if Btn::primary(if again { "Reintentar" } else { "Descargar mis obras" }).icon("download").size(Size::Lg).show(ui).clicked() {
                        cmds.push(Cmd::DownloadWorks);
                    }
                    if let Some(t) = t.as_ref().filter(|t| !t.error.is_empty()) {
                        theme::error_line(ui, &t.error);
                    }
                }
            }
        });
    cmds
}

/// On this PC: where the works live, and the folder a click away.
pub fn here_line(app: &CapikomaApp, ui: &mut egui::Ui) {
    if !app.state.on_pc {
        return;
    }
    let dir = crate::localserver::library();
    ui.horizontal(|ui| {
        ui.label(RichText::new(format!("En tu PC: {}", dir.display())).size(theme::fs_sm()).color(theme::muted()));
        if super::login::link(ui, "Abrir la carpeta") {
            crate::platform::reveal(&dir.display().to_string());
        }
    });
}
