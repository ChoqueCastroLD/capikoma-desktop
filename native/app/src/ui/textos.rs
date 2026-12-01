//! The Textos step's side panel. On top, always in sight: the tools (Seleccionar, Texto, Buscar fuente, undo and redo) and
//! the entry in progress as a card (its tag, its words to edit, «1 de 3», placed or not, Anterior and Siguiente). Under them
//! what scrolls: the guion as a list as tall as its entries (it folds), the tags in one row of chips, and four sections that
//! fold, each remembered on this PC: Estilo, Color y efectos, Máscaras, Etiqueta. The step's actions (Aprobar y seguir,
//! Próxima pendiente, Comentar, and Con IA, Comentarios, Revertir) under the step's head, first, where every other step has
//! them (the owner, 2026-11-15: at the foot here, at the top elsewhere, wasn't consistent).

use eframe::egui::{self, CornerRadius, RichText, Stroke, Vec2};

use crate::app::CapikomaApp;
use crate::guion;
use crate::library::plural;
use crate::pagestate::{self, Step};
use crate::state::Cmd;
use crate::theme::{self, Btn, Size};

const GAP: f32 = 4.0;
/// A section's title row.
const HEAD_H: f32 = 26.0;
/// The actions' bar.
const BAR_H: f32 = 30.0;
/// The least the guion's box shows (two rows), and what it shows before it has measured its entries.
const MIN_BOX: f32 = 48.0;
const FIRST_BOX: f32 = 140.0;
/// The guion's line of what it has, over its box.
const GUION_HEAD: f32 = 26.0;

/// The sections, by the name they're kept by.
pub const ESTILO: &str = "estilo";
pub const COLOR: &str = "color";
pub const MASCARAS: &str = "mascaras";
/// Folded until the person opens them: what a text needs most is Estilo.
pub const FOLDED_FIRST: [&str; 3] = [COLOR, MASCARAS, ETIQUETA];
pub const ETIQUETA: &str = "etiqueta";
pub const GUION: &str = "guion";

/// What a section is: its key, its title, its icon.
const SECTIONS: [(&str, &str, &str); 4] =
    [(ESTILO, "Estilo", "type"), (COLOR, "Color y efectos", "palette"), (MASCARAS, "Máscaras", "square-dashed"), (ETIQUETA, "Etiqueta", "bookmark-plus")];

pub fn panel(app: &mut CapikomaApp, ui: &mut egui::Ui, s: &Step, st: &pagestate::StepState, panel_h: f32) -> Vec<Cmd> {
    let mut cmds = vec![];
    let lang = s.lang.clone().unwrap_or_default();
    let open = app.editor.open.as_ref().is_some_and(|o| o.key == app.state.pg.key);
    let opening = !open && super::page_side::opening_now(app);
    // (a short window: the rows lose their labels)
    app.editor.panel.compact = panel_h < super::page_side::TALL_PANEL;
    // ---- first, as on every step: its actions
    cmds.extend(actions(app, ui, s, st.done));
    ui.add_space(GAP);
    // ---- on top, fixed: the tools and the entry in progress
    if open || opening {
        let r = ui.scope(|ui| {
            if opening {
                ui.disable();
            }
            cmds.extend(super::page_side::text_tools(app, ui, &lang));
        });
        if opening {
            super::page_side::opening_note(ui, r.response.rect);
        }
    }
    // ---- what's under them scrolls
    let room = ui.available_height().max(60.0);
    let w = ui.available_width();
    let finding = open && app.editor.panel.find.on;
    let out = egui::ScrollArea::vertical().id_salt("text-block").max_width(w).max_height(room).min_scrolled_height(room).auto_shrink([false, false]).show(ui, |ui| {
        // (the scrollbar's room when it has one: it would lie over what's at the row's end)
        let inner = if app.editor.panel.block_scrolls { w - 10.0 } else { w };
        ui.set_width(inner);
        ui.set_max_width(inner);
        app.editor.panel.block_rows.clear();
        if finding {
            // (Buscar fuente: its options in the guion's place, nothing of the page covered)
            super::font_find::list(app, ui, &lang);
            return;
        }
        // ---- the guion, as tall as its entries until the rest needs the room
        let rest = app.editor.panel.block_h;
        // (the raw's script takes the room of a dozen lines: its box has no entries of its own to measure)
        let natural = if app.editor.panel.raw { 300.0 } else { app.editor.panel.guion_h.unwrap_or(FIRST_BOX) };
        let most = (room - rest - GUION_HEAD - GAP).max(MIN_BOX);
        let boxed = natural.clamp(MIN_BOX, most.max(MIN_BOX));
        let folded = app.state.prefs.textos_folded.contains(GUION);
        let zone = if folded { GUION_HEAD } else { GUION_HEAD + GAP + boxed };
        let top = ui.cursor().top();
        ui.allocate_ui_with_layout(Vec2::new(inner, zone), egui::Layout::top_down(egui::Align::Min), |ui| {
            cmds.extend(super::page_side::guion_editor(app, ui, s, zone, folded));
        });
        // (the raw's words for the balloon the caret is in, when the raw was read on this PC: what the person
        // translates from, in sight under the guion)
        if !folded && !app.editor.panel.raw && !app.editor.panel.list {
            raw_line(app, ui);
        }
        let guion_bottom = ui.cursor().top();
        // ---- the tags, then the sections
        offer_in_sight(app, &lang);
        if open || opening {
            ui.add_space(GAP + 2.0);
            ui.scope(|ui| {
                if opening {
                    ui.disable();
                }
                super::type_panel::tags_row(app, ui, &lang);
                // (the folded ones next to each other share one row: what's open has the room)
                let mut folded: Vec<(&str, &str, &str)> = vec![];
                for (i, (key, title, icon)) in SECTIONS.into_iter().enumerate() {
                    if app.state.prefs.textos_folded.contains(key) {
                        folded.push((key, title, icon));
                        if i + 1 < SECTIONS.len() {
                            continue;
                        }
                    }
                    if !folded.is_empty() {
                        folded_row(app, ui, &std::mem::take(&mut folded), &lang);
                    }
                    if app.state.prefs.textos_folded.contains(key) {
                        continue;
                    }
                    let summary = summary(app, key, &lang);
                    if !section_head(app, ui, key, title, icon, summary.as_deref()) {
                        continue;
                    }
                    match key {
                        ESTILO => cmds.extend(super::type_panel::style_rows(app, ui, &lang)),
                        COLOR => super::type_panel::effect_rows(app, ui, &lang),
                        MASCARAS => cmds.extend(masks_rows(app, ui, &lang)),
                        _ => super::type_panel::tag_rows(app, ui, &lang),
                    }
                }
            });
        } else {
            cmds.extend(super::page_side::tools_coming(app, ui));
        }
        // (what the rest took, for the guion's room next frame)
        app.editor.panel.block_h = ui.cursor().top() - guion_bottom + (guion_bottom - top - zone).max(0.0);
    });
    let scrolls = out.content_size.y > out.inner_rect.height() + 1.0;
    if scrolls != app.editor.panel.block_scrolls {
        app.editor.panel.block_scrolls = scrolls;
        ui.ctx().request_discard("the panel's middle started or stopped scrolling");
    }
    app.editor.panel.block_view = out.inner_rect;
    cmds
}

/// A style changed from the panel and the text now differs from its tag: Etiqueta, folded, opens (kept), so its offer
/// (Guardar en, Volver a, Nueva etiqueta) is in sight right after the change. Folded again by the person, it stays so until
/// the next change.
fn offer_in_sight(app: &mut CapikomaApp, lang: &str) {
    if app.editor.panel.offer_wait == 0 {
        return;
    }
    app.editor.panel.offer_wait -= 1;
    if !super::type_panel::on(app, lang).differs.any() {
        return;
    }
    app.editor.panel.offer_wait = 0;
    if app.state.prefs.textos_folded.contains(ETIQUETA) {
        app.state.fold_textos(ETIQUETA);
        app.keep_prefs();
    }
}

/// What a folded section says beside its title: what's on, so nothing hides behind a fold.
fn summary(app: &CapikomaApp, key: &str, lang: &str) -> Option<String> {
    match key {
        MASCARAS => {
            let n = app.editor.masks_on_page().len();
            (n > 0).then(|| plural(n, "máscara", "máscaras"))
        }
        COLOR => {
            let look = app.editor.text_look(lang);
            let mut on = vec![];
            if look.stroke.is_some() {
                on.push("contorno");
            }
            if look.extra.stroke2.is_some() {
                on.push("contorno 2");
            }
            if look.shadow.is_some() {
                on.push("sombra");
            }
            if look.extra.glow.is_some() {
                on.push("resplandor");
            }
            if look.extra.opacity < 99.5 {
                on.push("opacidad");
            }
            (!on.is_empty()).then(|| on.join(", "))
        }
        ESTILO => {
            // (several chosen: what it changes is all of them)
            if let crate::editor::Target::Texts(ids) = app.editor.target(lang)
                && ids.len() > 1
            {
                return Some(format!("{} textos", ids.len()));
            }
            let look = app.editor.text_look(lang);
            (!look.font.is_empty()).then(|| crate::config::font_name(&look.font).to_string())
        }
        _ => None,
    }
}

/// Folded sections side by side, one row: each a button that opens it, what's on said in its tooltip.
fn folded_row(app: &mut CapikomaApp, ui: &mut egui::Ui, list: &[(&str, &str, &str)], lang: &str) {
    ui.add_space(GAP);
    let (line, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), egui::Sense::hover());
    ui.painter().hline(line.x_range(), line.center().y, Stroke::new(1.0, theme::line()));
    let mut open = None;
    ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), HEAD_H), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        for (key, title, _) in list {
            let tip = match summary(app, key, lang) {
                Some(sum) => format!("Abrir {}: {sum}", title.to_lowercase()),
                None => format!("Abrir {}", title.to_lowercase()),
            };
            if Btn::quiet(title).icon("chevron-right").size(Size::Sm).tip(&tip).show(ui).clicked() {
                open = Some(key.to_string());
            }
        }
    });
    if let Some(k) = open {
        app.state.fold_textos(&k);
        app.keep_prefs();
    }
}

/// A section's title: a row that folds and opens it (kept on this PC). -> it's open.
fn section_head(app: &mut CapikomaApp, ui: &mut egui::Ui, key: &str, title: &str, icon: &str, summary: Option<&str>) -> bool {
    let open = !app.state.prefs.textos_folded.contains(key);
    ui.add_space(GAP);
    let (rect, r) = ui.allocate_exact_size(Vec2::new(ui.available_width(), HEAD_H), egui::Sense::click());
    super::type_panel::in_sight(&r);
    // (a hairline over it: the sections read apart without boxes)
    ui.painter().hline(rect.x_range(), rect.top(), Stroke::new(1.0, theme::line()));
    if r.hovered() {
        ui.painter().rect_filled(rect.shrink2(Vec2::new(0.0, 1.0)), CornerRadius::same(theme::radius().saturating_sub(2)), theme::raise());
    }
    let chev = egui::Rect::from_center_size(egui::pos2(rect.left() + 9.0, rect.center().y), Vec2::splat(14.0));
    theme::icon(if open { "chevron-down" } else { "chevron-right" }, 14.0, theme::muted()).paint_at(ui, chev);
    let ic = egui::Rect::from_center_size(egui::pos2(rect.left() + 28.0, rect.center().y), Vec2::splat(15.0));
    theme::icon(icon, 15.0, theme::muted()).paint_at(ui, ic);
    let g = ui.painter().layout_no_wrap(title.to_string(), theme::semi(theme::fs_md()), theme::text());
    let tx = rect.left() + 42.0;
    let title_w = g.size().x;
    ui.painter().galley(egui::pos2(tx, rect.center().y - g.size().y / 2.0), g, theme::text());
    if let Some(sum) = summary {
        let room = rect.right() - (tx + title_w + 10.0) - 4.0;
        if room > 30.0 {
            let g = ui.painter().layout_no_wrap(sum.to_string(), egui::FontId::proportional(theme::fs_xs()), theme::muted());
            let clip = egui::Rect::from_min_max(egui::pos2(tx + title_w + 10.0, rect.top()), egui::pos2(rect.right() - 4.0, rect.bottom()));
            let x = (rect.right() - 4.0 - g.size().x).max(clip.left());
            ui.painter().with_clip_rect(clip).galley(egui::pos2(x, rect.center().y - g.size().y / 2.0), g, theme::muted());
        }
    }
    theme::ring(ui, &r);
    let label = title.to_string();
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
    let r = r.on_hover_text(if open { format!("Plegar {}", title.to_lowercase()) } else { format!("Abrir {}", title.to_lowercase()) });
    if r.clicked() {
        app.state.fold_textos(key);
        app.keep_prefs();
        return !open;
    }
    open
}

/// Máscaras: the page's masks (the text shows only inside a positive one, never inside a negative one), each with its name,
/// kind, whether it's shown, which texts it takes; Nueva máscara draws one on the page. And the opacity brush.
fn masks_rows(app: &mut CapikomaApp, ui: &mut egui::Ui, lang: &str) -> Vec<Cmd> {
    super::masks::rows(app, ui, lang)
}

/// The step's actions: its flow (Aprobar y seguir, Próxima pendiente, Comentar) and the rest as icons (Con IA, Comentarios,
/// Revertir, Trabajos), one bar.
fn actions(app: &mut CapikomaApp, ui: &mut egui::Ui, s: &Step, done: bool) -> Vec<Cmd> {
    let mut cmds = vec![];
    ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), BAR_H), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let room = super::type_panel::end_room(ui, "foot");
        ui.allocate_ui_with_layout(Vec2::new(room, BAR_H), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.set_min_width(room);
            cmds.extend(super::flow::next_row(app, ui, s, true));
        });
        let end = ui.horizontal(|ui| {
            cmds.extend(super::page_side::line_buttons(app, ui, s, done, false));
        });
        super::type_panel::end_keep(ui, "foot", end.response.rect.width());
    });
    cmds
}

/// Under the guion: the raw script's entry for the one the caret is in (the k-th for the k-th, as Letrear takes them).
fn raw_line(app: &mut CapikomaApp, ui: &mut egui::Ui) {
    let g = &app.state.pg.guion;
    if !g.loaded {
        return;
    }
    let names: Vec<String> = app.state.pg.tags().iter().map(|t| t.name.clone()).collect();
    let tags = app.state.pg.tags().to_vec();
    let sp = g.spans(&tags);
    let Some(k) = guion::entry_at(&sp, g.caret).or((!sp.entries.is_empty()).then_some(0)) else { return };
    let mine = sp.entries[k].text.trim().to_string();
    let (server, key) = (app.client.base().to_string(), app.state.page_key().unwrap_or_default());
    app.editor.raw.show(&server, &key);
    let raw = &app.editor.raw.text;
    if raw.trim().is_empty() {
        return;
    }
    let Some(words) = guion::spans(raw, &names).entries.get(k).map(|r| r.text.trim().to_string()).filter(|t| !t.is_empty() && t != "?" && *t != mine) else { return };
    ui.add(egui::Label::new(RichText::new(format!("Raw: {words}")).size(theme::fs_xs()).color(theme::muted())).truncate())
        .on_hover_text(format!("El texto del raw de este globo, leído en tu PC:\n{words}"));
}
