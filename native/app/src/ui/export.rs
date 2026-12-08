//! Exportar el capítulo: the sheet (language, format, where, what isn't ready) and its job's row in Trabajos.

use eframe::egui::{self, RichText, Vec2};

use crate::export::{self, Dest, Export, Format, Sheet, Stage};
use crate::state::{Cmd, Dialog, Load, State};
use crate::theme::{self, Btn, Seg, Size};

/// The sheet's labels' column.
const LABEL_W: f32 = 104.0;
const W: f32 = 500.0;
/// The room for the line on what isn't ready: two lines at most.
const LINE_H: f32 = 36.0;

fn row(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        ui.set_min_height(theme::H);
        ui.allocate_ui_with_layout(Vec2::new(LABEL_W, theme::H), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.set_min_width(LABEL_W);
            ui.label(RichText::new(label).size(theme::fs_md()).color(theme::muted()));
        });
        add(ui);
    });
    ui.add_space(6.0);
}

/// The sheet's inside. -> Exportar was pressed.
pub fn sheet(s: &mut State, ui: &mut egui::Ui, d: &Sheet, cmds: &mut Vec<Cmd>) -> (bool, bool) {
    ui.set_width(W);
    let head = if d.page.is_some() { "Exportar la página" } else { "Exportar el capítulo" };
    ui.label(RichText::new(head).font(theme::semi(theme::fs_xl())));
    ui.add_space(2.0);
    let title = s.title(&d.work);
    let place = match &d.page {
        Some(p) => format!("{title} / {} / {p}", d.chapter),
        None => format!("{title} / {}", d.chapter),
    };
    ui.add(egui::Label::new(RichText::new(&place).size(theme::fs_sm()).color(theme::muted())).truncate());
    ui.add_space(12.0);
    let mut sent = d.clone();
    let mut changed = false;
    match &d.info {
        Load::Failed(e) => {
            ui.label(RichText::new(format!("No se pudo leer el capítulo. {e}")).size(theme::fs_md()).color(theme::err()));
            ui.add_space(8.0);
            if Btn::secondary("Reintentar").icon("refresh-cw").show(ui).clicked() {
                sent.info = Load::Loading;
                changed = true;
                cmds.push(Cmd::ExportRead { work: d.work.clone(), chapter: d.chapter.clone() });
            }
        }
        Load::Ready(info) => {
            // (from a page: this one or its chapter, as last chosen)
            if let Some(here) = &d.here {
                row(ui, "Exportar", |ui| {
                    let items = [
                        (Seg::Text("Esta página"), "Solo esta página, en un archivo", d.page.is_some()),
                        (Seg::Text("El capítulo"), "Todas las páginas del capítulo, en orden", d.page.is_none()),
                    ];
                    if let Some(i) = theme::group(ui, &items) {
                        sent.page = (i == 0).then(|| here.clone());
                        changed = true;
                    }
                });
            }
            if d.format != Format::Psd && d.format != Format::Koma {
                row(ui, "Capa", |ui| {
                    let opts = export::langs_of(&info.project);
                    let items: Vec<(Seg, &str, bool)> = opts.iter().map(|(l, name)| (Seg::Text(name), "", *l == d.lang)).collect();
                    if let Some(i) = theme::group(ui, &items) {
                        sent.lang = opts[i].0.clone();
                        changed = true;
                    }
                });
            }
            row(ui, "Formato", |ui| {
                let items = [
                    (Seg::Text("PNG"), "Sin pérdida, los píxeles tal cual", d.format == Format::Png),
                    (Seg::Text("JPG"), "Calidad alta, archivos más livianos", d.format == Format::Jpg),
                    (Seg::Text("WebP"), "Lo más liviano sin pérdida visible, como se sube a Capibara", d.format == Format::Webp),
                    (
                        Seg::Text("PSD"),
                        "Los PSD de las páginas tal como están, con sus capas y todos los idiomas, para terminarlos en Photoshop o Capishot",
                        d.format == Format::Psd,
                    ),
                    (
                        Seg::Text(".koma"),
                        "Todo el trabajo en un archivo: PSD, raws, guion, etiquetas. Para guardarlo o pasárselo a otra persona; se abre con Importar .koma",
                        d.format == Format::Koma,
                    ),
                ];
                if let Some(i) = theme::group(ui, &items) {
                    sent.format = [Format::Png, Format::Jpg, Format::Webp, Format::Psd, Format::Koma][i];
                    changed = true;
                }
            });
            if d.format != Format::Psd && d.format != Format::Koma {
                row(ui, "Optimizar", |ui| {
                    let webp = d.format == Format::Webp;
                    let mut on = d.optimize || webp;
                    let words = match d.format {
                        Format::Png => "Comprimir más, los mismos píxeles",
                        Format::Jpg => "La calidad más baja que no se nota",
                        _ => "Siempre, en WebP",
                    };
                    let tip = "Cada página tan liviana como se pueda sin que se note: al menos 45 dB de PSNR y 0,99 de SSIM contra la página, \
                               al mismo tamaño. Tarda unos segundos por página, en el servidor";
                    if theme::check(ui, &mut on, words, !webp).on_hover_text(tip).changed() {
                        sent.optimize = on;
                        changed = true;
                    }
                });
            }
            if d.page.is_none() && d.format != Format::Koma {
                row(ui, "Guardar como", |ui| {
                    let items = [
                        (Seg::Text("Carpeta"), "Una carpeta con 001, 002, 003, lista para revisar y subir", d.dest == Dest::Folder),
                        (
                            Seg::Text("ZIP"),
                            "Un solo archivo para enviar. Es un CBZ con otro nombre: los lectores y las webs de subida lo leen igual",
                            d.dest == Dest::Zip,
                        ),
                    ];
                    if let Some(i) = theme::group(ui, &items) {
                        sent.dest = [Dest::Folder, Dest::Zip][i];
                        changed = true;
                    }
                });
            }
            row(ui, "Dónde", |ui| {
                let shown = if d.parent.is_empty() { "Elige una carpeta".to_string() } else { d.parent.clone() };
                let room = ui.available_width() - 92.0;
                ui.allocate_ui_with_layout(Vec2::new(room, theme::H), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.add(egui::Label::new(RichText::new(&shown).size(theme::fs_md())).truncate()).on_hover_text(&shown);
                });
                if Btn::secondary("Cambiar").size(Size::Sm).tip("Elegir otra carpeta").show(ui).clicked() {
                    cmds.push(Cmd::ExportPick(d.parent.clone()));
                }
            });
            // (reserved: a choice that brings the line doesn't push the buttons around)
            ui.add_space(4.0);
            let nr = d.not_ready();
            let line = d.empty_why().map(str::to_string).or_else(|| export::not_ready_line(&nr, d.format));
            ui.allocate_ui_with_layout(Vec2::new(W, LINE_H), egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.set_min_height(LINE_H);
                if let Some(line) = line {
                    let col = if d.empty_why().is_some() { theme::err() } else { theme::text() };
                    ui.add(egui::Label::new(RichText::new(line).size(theme::fs_sm()).color(col)).wrap());
                }
            });
        }
        _ => {
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().size(14.0).color(theme::muted()));
                ui.label(RichText::new("Leyendo el capítulo").size(theme::fs_md()).color(theme::muted()));
            });
            ui.add_space(12.0);
        }
    }
    theme::error_line(ui, &d.err);
    ui.add_space(6.0);
    let main = if d.info.ready().is_some() && export::not_ready_line(&d.not_ready(), d.format).is_some() { "Exportar igual" } else { "Exportar" };
    let why_not = match &d.info {
        Load::Ready(_) => d.empty_why(),
        Load::Failed(_) => Some("No se pudo leer el capítulo"),
        _ => Some("Leyendo el capítulo"),
    };
    let (mut ok, mut cancel) = (false, false);
    ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), theme::H), egui::Layout::right_to_left(egui::Align::Center), |ui| {
        match theme::buttons(ui, vec![Btn::secondary("Cancelar").tip("Esc"), Btn::primary(main).icon("download").disabled(why_not)]) {
            Some(0) => cancel = true,
            Some(_) => ok = why_not.is_none(),
            None => {}
        }
    });
    if changed && let Some(Dialog::Export(x)) = &mut s.dialog {
        **x = sent;
    }
    (ok, cancel)
}

/// An export's row in Trabajos: what it does, how far, Cancelar or Reintentar.
pub fn job_row(ui: &mut egui::Ui, e: &Export, cmds: &mut Vec<Cmd>) {
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(16.0), egui::Sense::hover());
        match e.stage {
            Stage::Running => {
                ui.put(rect, egui::Spinner::new().size(14.0).color(theme::muted()));
            }
            Stage::Failed(_) => theme::icon("triangle-alert", 15.0, theme::err()).paint_at(ui, rect),
            Stage::Saving => theme::icon("clock", 15.0, theme::muted()).paint_at(ui, rect),
        }
        ui.vertical(|ui| {
            ui.set_width(super::jobs::W - 24.0 - 12.0 - 16.0 - 8.0 - 230.0);
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.add(egui::Label::new(RichText::new(e.doing()).font(theme::semi(theme::fs_md()))).truncate());
            let facts = format!("{}, {}", e.place, e.format.word());
            ui.add(egui::Label::new(RichText::new(&facts).size(theme::fs_sm()).color(theme::muted())).truncate()).on_hover_text(&facts);
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let items = if e.failed() {
                vec![
                    Btn::secondary("Reintentar").icon("refresh-cw").size(Size::Sm).tip("Sigue desde la página donde se detuvo"),
                    Btn::secondary("Cancelar").size(Size::Sm).tip("Dejarlo y borrar lo ya exportado"),
                ]
            } else {
                vec![Btn::secondary("Cancelar").size(Size::Sm).tip("Detener y borrar lo ya exportado")]
            };
            let failed = e.failed();
            match theme::buttons(ui, items) {
                Some(0) if failed => cmds.push(Cmd::ExportAgain(e.id)),
                Some(_) => cmds.push(Cmd::ExportStop(e.id)),
                None => {}
            }
        });
    });
    if let Stage::Failed(why) = &e.stage {
        ui.add(egui::Label::new(RichText::new(why).size(theme::fs_sm()).color(theme::err())).wrap());
    } else if e.items.len() > 1 {
        ui.add_space(4.0);
        let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 4.0), egui::Sense::hover());
        let r = egui::CornerRadius::same(2);
        ui.painter().rect_filled(rect, r, theme::panel2());
        let w = rect.width() * e.done as f32 / e.items.len().max(1) as f32;
        ui.painter().rect_filled(egui::Rect::from_min_size(rect.min, Vec2::new(w, 4.0)), r, theme::accent());
    }
    ui.add_space(6.0);
    let y = ui.cursor().top();
    ui.painter().hline(ui.max_rect().x_range(), y, egui::Stroke::new(1.0, theme::line()));
}
