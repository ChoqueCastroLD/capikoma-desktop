//! The page's crumb in the top bar: a small list of the chapter's pages, with their state marks and the current one
//! marked (a filter when there are many), walked with the arrows, Enter opens, Esc or a click elsewhere closes.

use eframe::egui::{self, RichText, Vec2};

use crate::app::CapikomaApp;
use crate::library;
use crate::theme;

/// Pages from which the list has a filter.
const FILTER_FROM: usize = 13;
const W: f32 = 280.0;
const ROW: f32 = 30.0;

/// The keys, before the page sees them: an arrow here isn't the next page.
pub fn keys(app: &mut CapikomaApp, ctx: &egui::Context) {
    if app.state.pages_menu.is_none() {
        return;
    }
    let names: Vec<String> = app.state.nav.pages.ready().map(|c| c.pages.iter().map(|p| p.page.clone()).collect()).unwrap_or_default();
    let (up, down, enter, esc) = ctx.input_mut(|i| {
        i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowLeft);
        i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight);
        (
            i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp),
            i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown),
            i.consume_key(egui::Modifiers::NONE, egui::Key::Enter),
            i.consume_key(egui::Modifiers::NONE, egui::Key::Escape),
        )
    });
    let Some(m) = app.state.pages_menu.as_mut() else { return };
    let found = library::pages_matching(&names, &m.q);
    let last = found.len().saturating_sub(1);
    m.sel = m.sel.min(last);
    if up {
        m.sel = m.sel.saturating_sub(1);
    }
    if down {
        m.sel = (m.sel + 1).min(last);
    }
    m.follow |= up || down;
    let chosen = found.get(m.sel).copied();
    if esc {
        app.state.pages_menu = None;
    } else if enter && let Some(i) = chosen {
        open(app, i);
    }
}

fn open(app: &mut CapikomaApp, i: usize) {
    app.state.pages_menu = None;
    app.state.pick_page(i);
    app.view = Default::default();
}

pub fn menu(app: &mut CapikomaApp, ctx: &egui::Context) {
    let Some(m) = app.state.pages_menu.clone() else { return };
    let (Some(p), Some(ch)) = (app.state.nav.work.clone(), app.state.nav.chapter.clone()) else { return };
    let Some(pages) = app.state.nav.pages.ready().map(|c| c.pages.clone()) else { return };
    let names: Vec<String> = pages.iter().map(|g| g.page.clone()).collect();
    let marks = super::page::page_marks(app, &p, &ch);
    let on = app.state.nav.page;
    let found = library::pages_matching(&names, &m.q);
    let mut chosen = None;
    let area =
        egui::Area::new(egui::Id::unique("pages-menu")).order(egui::Order::Foreground).fixed_pos(egui::pos2(m.at.0, m.at.1)).constrain(true).show(ctx, |ui| {
            egui::Frame::new()
                .fill(theme::raise())
                .stroke(egui::Stroke::new(1.0, theme::line2()))
                .corner_radius(egui::CornerRadius::same(theme::radius()))
                .shadow(ui.visuals().popup_shadow)
                .inner_margin(egui::Margin::same(4))
                .show(ui, |ui| {
                    ui.set_width(W);
                    ui.spacing_mut().item_spacing.y = 0.0;
                    if pages.len() >= FILTER_FROM {
                        let Some(mm) = app.state.pages_menu.as_mut() else { return };
                        let r = theme::edit(
                            ui,
                            egui::TextEdit::singleline(&mut mm.q)
                                .hint_text("Filtrar páginas")
                                .desired_width(W - 12.0)
                                .font(egui::FontId::proportional(theme::fs_md())),
                        );
                        r.request_focus();
                        ui.add_space(4.0);
                    }
                    if found.is_empty() {
                        ui.add_space(8.0);
                        ui.vertical_centered(|ui| ui.label(RichText::new("Ninguna página coincide.").size(theme::fs_sm()).color(theme::muted())));
                        ui.add_space(8.0);
                    }
                    egui::ScrollArea::vertical()
                        .id_salt("pages-menu-rows")
                        .max_height(ROW * 10.0)
                        .min_scrolled_height(ROW.min(ROW * found.len() as f32) * found.len().min(10) as f32)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            for (row, &i) in found.iter().enumerate() {
                                let (rect, r) = ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW), egui::Sense::click());
                                let sel = row == m.sel;
                                if sel || r.hovered() {
                                    ui.painter().rect_filled(
                                        rect,
                                        egui::CornerRadius::same(theme::radius().saturating_sub(2)),
                                        if sel { theme::raise2() } else { theme::panel2() },
                                    );
                                }
                                let y = rect.center().y;
                                let current = on == Some(i);
                                if current {
                                    theme::icon("check", 14.0, theme::accent())
                                        .paint_at(ui, egui::Rect::from_center_size(egui::pos2(rect.left() + 14.0, y), Vec2::splat(14.0)));
                                }
                                let font = if current { theme::semi(theme::fs_md()) } else { egui::FontId::proportional(theme::fs_md()) };
                                let t = theme::text_fit(
                                    ui.painter(),
                                    egui::pos2(rect.left() + 28.0, y - 2.0),
                                    egui::Align2::LEFT_CENTER,
                                    &pages[i].page,
                                    font,
                                    theme::text(),
                                    W - 110.0,
                                );
                                if let Some(mk) = marks.get(i) {
                                    // (the strip's marks: the hairline under the name, the icons at the right)
                                    super::page::mark_steps(
                                        ui,
                                        egui::Rect::from_min_max(egui::pos2(t.left(), t.bottom() - 3.0), egui::pos2(t.left() + 56.0, t.bottom() - 2.0)),
                                        mk,
                                    );
                                    super::page::mark_icons(
                                        ui,
                                        egui::Rect::from_min_max(egui::pos2(rect.right() - 60.0, y - 7.0), egui::pos2(rect.right() - 8.0, y + 7.0)),
                                        mk,
                                    );
                                }
                                if sel && m.follow {
                                    r.scroll_to_me(None);
                                }
                                let tip = marks.get(i).map(|mk| mk.words.clone()).unwrap_or_default();
                                let r = if tip.is_empty() { r } else { r.on_hover_text(tip) };
                                if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                    chosen = Some(i);
                                }
                            }
                        });
                });
        });
    if let Some(mm) = app.state.pages_menu.as_mut() {
        mm.follow = false;
    }
    if let Some(i) = chosen {
        open(app, i);
        return;
    }
    // (a press anywhere else closes it; on its own crumb, the crumb's click does)
    let press = ctx.input(|i| i.pointer.any_pressed().then(|| i.pointer.latest_pos()).flatten());
    if let Some(at) = press
        && !area.response.rect.contains(at)
        && !egui::Rect::from_min_size(egui::pos2(m.crumb.0, m.crumb.1), egui::vec2(m.crumb.2, m.crumb.3)).contains(at)
    {
        app.state.pages_menu = None;
    }
}
