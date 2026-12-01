//! A chapter's run seen as it goes: its pages' thumbnails in a grid, each one's state drawn over it and moving (read:
//! a line sweeping down; translated: a light passing across; lettered: its text sign beating; done: a check that pops
//! in), and above them a bar with how many are done and about how long is left. Traducir con IA's reading of the
//! chapter and its translating show it, so the person sees the work happen instead of a spinner.

use eframe::egui::{self, RichText, Vec2};
use std::collections::{BTreeMap, HashSet};

use crate::app::CapikomaApp;
use crate::theme;
use crate::translate::PState;

/// The thumbnails' height in the grid.
pub const TILE_H: f32 = 118.0;

/// A page done or not, for the count.
fn finished(s: &PState) -> bool {
    matches!(s, PState::Written | PState::Adjusted | PState::Kept | PState::Failed(_) | PState::Stopped)
}

/// The words over the bar: what the run is doing now, how many of how many, the time.
pub fn headline(doing: &str, done: usize, all: usize, secs: u64) -> String {
    let left = if done > 0 && done < all {
        let each = secs as f64 / done as f64;
        let rest = (each * (all - done) as f64).round() as u64;
        format!(", quedan unos {}", seconds(rest.max(1)))
    } else {
        String::new()
    };
    format!("{doing}: {done} de {all} páginas, {}{left}", seconds(secs))
}

fn seconds(s: u64) -> String {
    if s < 60 { format!("{s} s") } else { format!("{} min {} s", s / 60, s % 60) }
}

/// A run's pages in the chapter's order (the one open, else as named), the chapter's own pages when the run hasn't said
/// them yet.
pub fn chapter_order(app: &CapikomaApp, work: &str, chapter: &str, mut known: Vec<String>) -> Vec<String> {
    if app.state.nav.work.as_deref() == Some(work) && app.state.nav.chapter.as_deref() == Some(chapter) {
        let all: Vec<String> = app.state.chapter_pages().into_iter().map(|p| p.page).collect();
        if known.is_empty() {
            return all;
        }
        let mut out: Vec<String> = all.into_iter().filter(|p| known.contains(p)).collect();
        known.retain(|p| !out.contains(p));
        out.extend(known);
        return out;
    }
    known.sort();
    known
}

/// The bar and the grid. `pages` in the chapter's order; `lettering`: the pages whose type is being set now.
#[allow(clippy::too_many_arguments)]
pub fn board(app: &mut CapikomaApp, ui: &mut egui::Ui, doing: &str, work: &str, chapter: &str, pages: &[(String, PState)], lettering: &HashSet<String>, secs: u64) {
    let all = pages.len().max(1);
    let done = pages.iter().filter(|(_, s)| finished(s)).count();
    ui.label(RichText::new(headline(doing, done, pages.len(), secs)).font(theme::semi(theme::fs_md())));
    ui.add_space(6.0);
    // ---- the bar: its fill eases to where the run is, a light runs along it while it works
    let (bar, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 6.0), egui::Sense::hover());
    let p = ui.painter();
    p.rect_filled(bar, 3.0, theme::line());
    let to = done as f32 / all as f32;
    let now = ui.ctx().animate_value_with_time(egui::Id::unique(("run-bar", work, chapter)), to, 0.6);
    let fill = egui::Rect::from_min_size(bar.min, Vec2::new(bar.width() * now, bar.height()));
    p.rect_filled(fill, 3.0, theme::accent());
    let t = ui.input(|i| i.time);
    if done < pages.len() {
        let w = bar.width() * 0.18;
        let x = bar.left() - w + (bar.width() + w) * ((t * 0.5).fract() as f32);
        let glint = egui::Rect::from_min_size(egui::pos2(x, bar.top()), Vec2::new(w, bar.height())).intersect(bar);
        p.rect_filled(glint, 3.0, theme::accent().gamma_multiply(0.35));
    }
    ui.add_space(12.0);
    // ---- the grid
    let statuses: BTreeMap<String, crate::api::PageStatus> =
        if app.state.nav.work.as_deref() == Some(work) && app.state.nav.chapter.as_deref() == Some(chapter) {
            app.state.chapter_pages().into_iter().map(|ps| (ps.page.clone(), ps)).collect()
        } else {
            BTreeMap::new()
        };
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(10.0, 10.0);
            for (pg, s) in pages {
                tile(app, ui, work, chapter, pg, statuses.get(pg), s, lettering.contains(pg), t);
            }
        });
    });
    if done < pages.len() || !lettering.is_empty() {
        ui.ctx().request_repaint_after(web_time::Duration::from_millis(33));
    }
}

#[allow(clippy::too_many_arguments)]
fn tile(app: &mut CapikomaApp, ui: &mut egui::Ui, work: &str, chapter: &str, pg: &str, ps: Option<&crate::api::PageStatus>, s: &PState, lettering: bool, t: f64) {
    let h = TILE_H;
    let tex = ps.and_then(|ps| {
        let url = app.page_url(work, chapter, ps, "raw", theme::thumb_w(ui, h * 0.75));
        match app.images.get(&app.client, &ui.ctx().clone(), &url) {
            crate::app::Tex::Ready(t) => Some(t.clone()),
            _ => None,
        }
    });
    let size = tex.as_ref().map_or(Vec2::new(3.0, 4.0), |t| t.size_vec2());
    let w = (h * size.x / size.y).clamp(h * 0.45, h * 1.5);
    let (rect, r) = ui.allocate_exact_size(Vec2::new(w, h), egui::Sense::hover());
    let p = ui.painter_at(rect.expand(6.0));
    p.rect_filled(rect, 5.0, theme::panel2());
    if let Some(tx) = &tex {
        p.image(tx.id(), rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
    }
    let phase = (t + (pg.len() as f64) * 0.13) as f32;
    match s {
        PState::Queued => {
            p.rect_filled(rect, 5.0, theme::bg().gamma_multiply(0.62));
        }
        PState::Reading => {
            // (a line sweeping down the page, its trail fading behind it)
            let y = rect.top() + rect.height() * ((phase * 0.7).fract());
            for k in 0..10 {
                let a = 0.30 * (1.0 - k as f32 / 10.0);
                let band = egui::Rect::from_min_max(egui::pos2(rect.left(), (y - k as f32 * 3.0).max(rect.top())), egui::pos2(rect.right(), (y - k as f32 * 3.0 + 3.0).max(rect.top())));
                p.rect_filled(band, 0.0, theme::accent().gamma_multiply(a));
            }
            p.line_segment([egui::pos2(rect.left(), y), egui::pos2(rect.right(), y)], egui::Stroke::new(2.0, theme::accent()));
        }
        PState::Translating => {
            // (a light passing across, the translate sign beating)
            p.rect_filled(rect, 5.0, theme::bg().gamma_multiply(0.25));
            let x = rect.left() - rect.width() * 0.5 + rect.width() * 2.0 * ((phase * 0.6).fract());
            let mut mesh = egui::Mesh::default();
            let c = egui::Color32::from_white_alpha(70);
            let z = egui::Color32::TRANSPARENT;
            let pts = [(x - 26.0, z), (x, c), (x + 26.0, z)];
            for w2 in pts.windows(2) {
                let (x0, c0) = w2[0];
                let (x1, c1) = w2[1];
                let i = mesh.vertices.len() as u32;
                mesh.colored_vertex(egui::pos2(x0 + 20.0, rect.top()), c0);
                mesh.colored_vertex(egui::pos2(x1 + 20.0, rect.top()), c1);
                mesh.colored_vertex(egui::pos2(x1 - 20.0, rect.bottom()), c1);
                mesh.colored_vertex(egui::pos2(x0 - 20.0, rect.bottom()), c0);
                mesh.add_triangle(i, i + 1, i + 2);
                mesh.add_triangle(i, i + 2, i + 3);
            }
            p.add(egui::Shape::mesh(mesh));
            let beat = 1.0 + 0.12 * (phase * 4.0).sin();
            badge(ui, &p, rect, "languages", theme::accent(), beat);
        }
        PState::Written | PState::Adjusted | PState::Kept if lettering => {
            let beat = 1.0 + 0.14 * (phase * 5.0).sin();
            badge(ui, &p, rect, "type", theme::accent(), beat);
        }
        PState::Written | PState::Adjusted | PState::Kept => {
            // (the check pops in once, the first time it's seen)
            let id = egui::Id::unique(("run-done", work, chapter, pg));
            let first = ui.ctx().data_mut(|d| *d.get_temp_mut_or_insert_with(id, || t));
            let k = (((t - first) / 0.35).clamp(0.0, 1.0)) as f32;
            let pop = if k < 1.0 { 1.0 + 0.35 * (k * std::f32::consts::PI).sin() } else { 1.0 };
            badge(ui, &p, rect, "check", theme::ok(), pop * k.max(0.15));
        }
        PState::Failed(why) => {
            p.rect_filled(rect, 5.0, theme::err().gamma_multiply(0.22));
            badge(ui, &p, rect, "triangle-alert", theme::err(), 1.0);
            r.clone().on_hover_text(why);
        }
        PState::Stopped => {
            p.rect_filled(rect, 5.0, theme::bg().gamma_multiply(0.5));
        }
    }
    p.rect_stroke(rect, 5.0, egui::Stroke::new(1.0, theme::line2()), egui::StrokeKind::Inside);
    r.on_hover_text(pg);
}

/// A round sign in a tile's corner, `scale` its size now.
fn badge(ui: &egui::Ui, p: &egui::Painter, rect: egui::Rect, icon: &str, tint: egui::Color32, scale: f32) {
    let r = 11.0 * scale;
    let c = egui::pos2(rect.right() - 15.0, rect.bottom() - 15.0);
    p.circle_filled(c, r, theme::bg());
    p.circle_stroke(c, r, egui::Stroke::new(1.5, tint));
    theme::icon(icon, r * 1.15, tint).paint_at(ui, egui::Rect::from_center_size(c, Vec2::splat(r * 1.15)));
}

/// The pages of a chapter whose type is being set now (a type_auto job queued or running on them).
pub fn lettering_now(app: &CapikomaApp, work: &str, chapter: &str) -> HashSet<String> {
    app.state
        .jobs
        .active
        .values()
        .filter(|j| j.project == work && j.chapter == chapter && j.steps.iter().any(|s| s.to_string().contains("type_auto")))
        .map(|j| j.page.clone())
        .collect()
}

/// Traducir con IA's window while the chapter is translated (and each page lettered): the grid moving, Detener, and
/// Seguir trabajando, which leaves it running (Trabajos and the strip keep following it). -> (ok, cancel).
pub fn run_window(app: &mut CapikomaApp, ui: &mut egui::Ui, work: &str, chapter: &str, cmds: &mut Vec<crate::state::Cmd>) -> (bool, bool) {
    use crate::theme::Btn;
    let screen = ui.ctx().content_rect().size();
    let size = Vec2::new((screen.x - 120.0).clamp(520.0, 980.0), (screen.y - 140.0).clamp(380.0, 720.0));
    let Some(run) = app.state.translate.as_ref().filter(|r| r.work == work && r.chapter == chapter).cloned() else { return (false, true) };
    let lettering = lettering_now(app, work, chapter);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
    ui.label(RichText::new("Traducir con IA").font(theme::semi(theme::fs_xl())));
    ui.add_space(2.0);
    let all_done = run.ended && lettering.is_empty();
    let sub = if all_done {
        format!("{chapter}: listo. Las páginas tienen su guion{}.", if run.sheet.choice.letter { " y sus textos en los globos" } else { "" })
    } else if run.sheet.choice.letter {
        format!("{chapter}: cada página se traduce y se letrea en cuanto está lista. Puedes seguir trabajando: sigue en Trabajos.")
    } else {
        format!("{chapter}: cada página se traduce y su guion queda escrito. Puedes seguir trabajando: sigue en Trabajos.")
    };
    ui.add(egui::Label::new(RichText::new(sub).size(theme::fs_sm()).color(theme::muted())).wrap());
    ui.add_space(12.0);
    let doing = if !run.ended {
        "Traduciendo"
    } else if !lettering.is_empty() {
        "Letreando"
    } else {
        "Listo"
    };
    let foot_h = theme::H + 18.0;
    let body_h = (rect.bottom() - ui.cursor().top() - foot_h).max(160.0);
    ui.allocate_ui(Vec2::new(ui.available_width(), body_h), |ui| {
        board(app, ui, doing, work, chapter, &run.pages, &lettering, run.started.elapsed().as_secs());
    });
    ui.add_space(10.0);
    let (mut ok, mut cancel) = (false, false);
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        let items = if all_done {
            vec![Btn::primary("Listo").tip("Cerrar")]
        } else {
            vec![
                Btn::primary("Seguir trabajando").tip("Cierra esta ventana; la traducción sigue y la ves en Trabajos"),
                Btn::secondary("Detener").tip("Lo ya traducido se queda; se cobra lo gastado hasta aquí").loading(run.stopping),
            ]
        };
        match theme::buttons(ui, items) {
            Some(0) => cancel = true,
            Some(_) => cmds.extend(app.state.translate_stop()),
            None => {}
        }
    });
    if all_done {
        ok = false;
    }
    (ok, cancel)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_headline_says_how_far_and_how_long_is_left() {
        assert_eq!(headline("Traduciendo", 0, 22, 4), "Traduciendo: 0 de 22 páginas, 4 s");
        assert_eq!(headline("Traduciendo", 11, 22, 30), "Traduciendo: 11 de 22 páginas, 30 s, quedan unos 30 s");
        assert_eq!(headline("Leyendo el capítulo", 22, 22, 75), "Leyendo el capítulo: 22 de 22 páginas, 1 min 15 s");
    }
}
