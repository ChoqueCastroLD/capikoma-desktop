//! The left sidebar of the library (web/sidebar.js): Buscar (Ctrl+K), Recientes, the works as a tree (a work opens
//! into its folders and chapters, a folder into what it holds, a chapter into its pages) with how far each is, and at the bottom the studio's GPU and
//! Configuración. Shown or hidden with its button or Ctrl+B (remembered); over a page only when asked for.

use eframe::egui::{self, FontId, Vec2};

use crate::app::{CapikomaApp, Tex};
use crate::library::{self, Key, Row};
use crate::state::{Cmd, CtxMenu, Keys, Load, Target};
use crate::theme;

pub const WIDTH: f32 = 248.0;
const ROW: f32 = 28.0;

pub fn draw(app: &mut CapikomaApp, ui: &mut egui::Ui) -> Vec<Cmd> {
    let mut cmds = vec![];
    let frame = egui::Frame::new().fill(theme::panel()).inner_margin(egui::Margin::symmetric(8, 10)).stroke(egui::Stroke::new(1.0, theme::line()));
    egui::Panel::left("side").frame(frame).exact_size(WIDTH).resizable(false).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        // Buscar
        let (rect, r) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 32.0), egui::Sense::click());
        theme::ring(ui, &r);
        let p = ui.painter();
        p.rect(
            rect,
            egui::CornerRadius::same(theme::radius()),
            if r.hovered() { theme::raise() } else { theme::panel2() },
            egui::Stroke::new(1.0, theme::line2()),
            egui::StrokeKind::Inside,
        );
        theme::icon("search", 15.0, theme::muted())
            .paint_at(ui, egui::Rect::from_center_size(egui::pos2(rect.left() + 16.0, rect.center().y), Vec2::splat(15.0)));
        ui.painter().text(
            egui::pos2(rect.left() + 32.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            "Buscar",
            FontId::proportional(theme::fs_md()),
            theme::muted(),
        );
        ui.painter().text(
            egui::pos2(rect.right() - 10.0, rect.center().y),
            egui::Align2::RIGHT_CENTER,
            "Ctrl K",
            FontId::proportional(theme::fs_xs()),
            theme::muted(),
        );
        if r.on_hover_text("Ir a una obra, un capítulo o una página (Ctrl+K)").on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            app.state.open_finder();
        }
        ui.add_space(8.0);

        let foot = 72.0 + ROW;
        let h = (ui.available_height() - foot).max(60.0);
        egui::ScrollArea::vertical().id_salt("side-tree").max_height(h).auto_shrink([false, false]).show(ui, |ui| {
            cmds.extend(recent(app, ui));
            cmds.extend(tree(app, ui));
        });

        // the studio's GPU and Configuración, at the bottom
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
            if row_button(ui, "settings", "Configuración", "Configuración del estudio y de la obra").clicked() {
                cmds.extend(app.state.open_config(app.client.base(), None));
            }
            let studio = app.state.online.as_ref().map(|a| a.gpu_line()).unwrap_or_else(|| "GPU: cargando".into());
            let free = studio.contains("libre");
            // (this PC's worker adds a few words when it does something worth seeing)
            let here = crate::ui::config::here();
            let line = match here.as_ref().and_then(|h| h.brief()) {
                Some(b) => format!("{studio}, {b}"),
                None => studio,
            };
            let tip = match &here {
                Some(h) => format!("GPU del scan: las PCs con el worker de Capikoma conectadas ahora.\nEsta PC: {}", h.line),
                None => "GPU del scan: las PCs con el worker de Capikoma conectadas ahora".into(),
            };
            let (rect, r) = ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW), egui::Sense::hover());
            theme::icon("cpu", 15.0, if free { theme::ok() } else { theme::muted() })
                .paint_at(ui, egui::Rect::from_center_size(egui::pos2(rect.left() + 16.0, rect.center().y), Vec2::splat(15.0)));
            theme::text_fit(
                ui.painter(),
                egui::pos2(rect.left() + 32.0, rect.center().y),
                egui::Align2::LEFT_CENTER,
                &line,
                FontId::proportional(theme::fs_sm()),
                theme::muted(),
                rect.width() - 40.0,
            );
            r.on_hover_text(tip);
            crate::ui::online::row(app, ui, ROW);
        });
    });
    cmds
}

/// A plain row: an icon and its words.
/// A face in the works' tree.
const FACE: f32 = 16.0;

fn row_button(ui: &mut egui::Ui, icon: &str, label: &str, tip: &str) -> egui::Response {
    let (rect, r) = ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW), egui::Sense::click());
    theme::ring(ui, &r);
    if r.hovered() {
        ui.painter().rect_filled(rect, egui::CornerRadius::same(theme::radius().saturating_sub(2)), theme::raise());
    }
    theme::icon(icon, 15.0, theme::muted()).paint_at(ui, egui::Rect::from_center_size(egui::pos2(rect.left() + 16.0, rect.center().y), Vec2::splat(15.0)));
    ui.painter().text(egui::pos2(rect.left() + 32.0, rect.center().y), egui::Align2::LEFT_CENTER, label, FontId::proportional(theme::fs_md()), theme::text());
    r.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn heading(ui: &mut egui::Ui, text: &str) {
    ui.add_space(6.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 20.0), egui::Sense::hover());
    ui.painter().text(egui::pos2(rect.left() + 8.0, rect.center().y), egui::Align2::LEFT_CENTER, text, theme::semi(theme::fs_sm()), theme::muted());
}

fn recent(app: &mut CapikomaApp, ui: &mut egui::Ui) -> Vec<Cmd> {
    let s = &app.state;
    let known = |w: &str| s.works.ready().is_some_and(|ws| ws.iter().any(|x| x.id == w));
    let list: Vec<_> = s.prefs.recent.iter().filter(|h| known(&h.work)).cloned().collect();
    if list.is_empty() {
        return vec![];
    }
    heading(ui, "Recientes");
    let mut cmds = vec![];
    for h in list {
        let (rect, r) = ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW), egui::Sense::click());
        theme::ring(ui, &r);
        let cur = app.state.nav.work.as_deref() == Some(&h.work) && app.state.nav.chapter.as_deref() == Some(&h.chapter);
        if r.hovered() || cur {
            ui.painter().rect_filled(rect, egui::CornerRadius::same(theme::radius().saturating_sub(2)), if cur { theme::raise2() } else { theme::raise() });
        }
        theme::icon("history", 15.0, theme::muted())
            .paint_at(ui, egui::Rect::from_center_size(egui::pos2(rect.left() + 16.0, rect.center().y), Vec2::splat(15.0)));
        let title = app.state.title(&h.work);
        let p = ui.painter();
        let where_ = [library::leaf(&h.chapter).to_string(), h.page.clone().unwrap_or_default()];
        let fw = where_.iter().filter(|t| !t.is_empty()).map(|t| t.chars().count() as f32 * 6.5 + 14.0).sum::<f32>();
        let t = theme::text_fit(
            p,
            egui::pos2(rect.left() + 32.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            &title,
            FontId::proportional(theme::fs_md()),
            theme::text(),
            rect.width() - 40.0 - fw,
        );
        theme::facts_in(
            p,
            egui::pos2(t.right() + 8.0, rect.center().y - theme::fs_sm() / 2.0 - 1.0),
            &where_,
            theme::fs_sm(),
            theme::muted(),
            rect.right() - t.right() - 16.0,
        );
        let tip = format!("Continuar en {title} / {} {}", h.chapter, h.page.clone().unwrap_or_default());
        if r.on_hover_text(tip.trim()).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            app.state.home.keys = Keys::Tree;
            cmds.extend(app.state.go(&h.work, &h.chapter, h.page.as_deref().unwrap_or("")));
        }
    }
    cmds
}

fn tree(app: &mut CapikomaApp, ui: &mut egui::Ui) -> Vec<Cmd> {
    let mut cmds = vec![];
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        ui.label(egui::RichText::new("Obras").font(theme::semi(theme::fs_sm())).color(theme::muted()));
        theme::at_right(ui, "tree-reload", |ui| {
            // (the works, their chapters, folders and pages asked again: one an agent or another PC made appears)
            if theme::Btn::icon_only("refresh-cw", "Recargar las obras, capítulos y páginas").size(theme::Size::Sm).show(ui).clicked() {
                cmds.extend(app.state.reload());
            }
        });
    });
    let rows = app.state.tree();
    if rows.is_empty() {
        let t = match &app.state.works {
            Load::Ready(_) => "Todavía no hay obras",
            Load::Failed(_) => "No se pudo cargar",
            _ => "Cargando",
        };
        // (under the heading's words)
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            ui.label(egui::RichText::new(t).size(theme::fs_sm()).color(theme::muted()));
        });
        return cmds;
    }
    // the arrows move between the rows; right and left open and shut a work or a chapter; Enter opens
    let focus = app.state.home.tree_focus.filter(|i| *i < rows.len());
    if app.state.home.keys == Keys::Tree && keys_free(app, ui) {
        let k = ui.input(|i| {
            [(egui::Key::ArrowUp, Key::Up), (egui::Key::ArrowDown, Key::Down), (egui::Key::ArrowLeft, Key::Left), (egui::Key::ArrowRight, Key::Right)]
                .into_iter()
                .find(|(k, _)| i.key_pressed(*k))
                .map(|(_, d)| d)
        });
        if k.is_some() {
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique("tree-follow"), true));
        }
        match (k, focus) {
            (None, _) => {}
            (Some(k @ (Key::Up | Key::Down)), _) | (Some(k), None) => {
                app.state.home.tree_focus = library::step_focus(focus, rows.len(), 1, k).or(focus);
            }
            (Some(k), Some(i)) => {
                let open_it = k == Key::Right;
                match &rows[i] {
                    Row::Work(w) if app.state.prefs.open_works.contains(w) != open_it => cmds.extend(app.state.toggle_work(w)),
                    Row::Folder { work, path } if app.state.folder_shut(work, path) == open_it => cmds.extend(app.state.toggle_folder(work, path)),
                    Row::Chapter { work, chapter } if app.state.home.peek.contains(&(work.clone(), chapter.clone())) != open_it => {
                        cmds.extend(app.state.toggle_chapter(work, chapter))
                    }
                    // (left on a page, a shut chapter or a shut folder: up to what holds it)
                    Row::Page { .. } | Row::Chapter { .. } | Row::Folder { .. } if !open_it => {
                        let d = rows[i].depth();
                        app.state.home.tree_focus = rows[..i].iter().rposition(|r| r.depth() < d);
                    }
                    _ => {}
                }
            }
        }
        // (with the row holding the keyboard, Enter is its click)
        if ui.memory(|m| m.focused().is_none())
            && ui.input(|i| i.key_pressed(egui::Key::Enter))
            && let Some(i) = focus
        {
            cmds.extend(open_row(app, &rows[i]));
        }
    }
    let focus = app.state.home.tree_focus;
    let rows = app.state.tree();
    for (i, row) in rows.iter().enumerate() {
        // (one stop for Tab: the current row, else the first; the arrows stay with the tree)
        let stop = focus == Some(i) || (focus.is_none() && i == 0);
        let (rect, r) = ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW), theme::roving(stop));
        let follow = focus == Some(i) && ui.ctx().data_mut(|d| d.remove_temp::<bool>(egui::Id::unique("tree-follow"))).unwrap_or(false);
        theme::roving_focus(ui, &r, follow);
        if r.gained_focus() {
            app.state.home.keys = Keys::Tree;
            app.state.home.tree_focus = Some(i);
        }
        theme::ring(ui, &r);
        if !ui.is_rect_visible(rect) {
            if r.clicked() {
                cmds.extend(open_row(app, row));
            }
            continue;
        }
        let s = &app.state;
        let depth = row.depth();
        let (label, count, open, cur, tip) = match row {
            Row::Work(w) => {
                let st = s.project(w).map(library::work_stages);
                let title = s.title(w);
                (
                    title.clone(),
                    st.as_ref().map(library::count_es).unwrap_or_default(),
                    Some(s.prefs.open_works.contains(w)),
                    s.nav.work.as_deref() == Some(w) && s.nav.chapter.is_none(),
                    format!("{title}: sus capítulos"),
                )
            }
            Row::Chapter { work, chapter } => {
                let st = s.project(work).and_then(|p| p.summary.get(chapter).map(|c| library::stages(c, &p.langs)));
                let cur = s.nav.work.as_deref() == Some(work) && s.nav.chapter.as_deref() == Some(chapter);
                let open = s.home.peek.contains(&(work.clone(), chapter.clone()));
                (library::leaf(chapter).to_string(), st.as_ref().map(library::count_es).unwrap_or_default(), Some(open), cur, format!("{chapter}: sus páginas"))
            }
            Row::Page { work, chapter, page } => {
                let cur = s.screen == crate::state::Screen::Page
                    && s.nav.work.as_deref() == Some(work)
                    && s.nav.chapter.as_deref() == Some(chapter)
                    && s.open_page().is_some_and(|p| &p.page == page);
                (page.clone(), String::new(), None, cur, format!("Abrir {page}"))
            }
            Row::Folder { work, path } => {
                let st = s.project(work).map(|p| library::folder_stages(p, path));
                let shut = s.folder_shut(work, path);
                (
                    library::leaf(path).to_string(),
                    st.as_ref().map(library::count_es).unwrap_or_default(),
                    Some(!shut),
                    false,
                    format!("{} la carpeta {path}", if shut { "Abrir" } else { "Cerrar" }),
                )
            }
        };
        let focused = focus == Some(i) && s.home.keys == Keys::Tree;
        if matches!(row, Row::Page { .. }) {
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &tip));
        }
        let held = r.has_focus();
        let menu_on = s.menu.as_ref().is_some_and(|m| target_of(row).as_ref() == Some(&m.target));
        let p = ui.painter();
        if cur || r.hovered() || menu_on {
            p.rect_filled(rect, egui::CornerRadius::same(theme::radius().saturating_sub(2)), if cur { theme::raise2() } else { theme::raise() });
        }
        if focused && !held {
            p.rect_stroke(
                rect.shrink(0.5),
                egui::CornerRadius::same(theme::radius().saturating_sub(2)),
                egui::Stroke::new(1.0, theme::accent()),
                egui::StrokeKind::Inside,
            );
        }
        let x0 = rect.left() + 4.0 + depth as f32 * 14.0;
        let mut x = x0;
        if let Some(open) = open {
            let chev = egui::Rect::from_center_size(egui::pos2(x + 9.0, rect.center().y), Vec2::splat(14.0));
            theme::icon(if open { "chevron-down" } else { "chevron-right" }, 14.0, theme::muted()).paint_at(ui, chev);
            x += 20.0;
        } else {
            x += 20.0;
        }
        if let Row::Work(w) = row {
            let cover = s.works.ready().and_then(|ws| ws.iter().find(|x| &x.id == w)).and_then(|w| w.cover.clone());
            let r18 = egui::Rect::from_min_size(egui::pos2(x, rect.center().y - 9.0), Vec2::new(12.0, 18.0));
            match cover {
                Some(c) => {
                    let (path, q) = crate::api::img_path(w, &c.ch, &c.pg, "raw", theme::thumb_w(ui, 12.0), c.v);
                    let url = app.client.url(&path, &q);
                    cover_pic(app, ui, &url, r18);
                }
                None => theme::icon("book-open", 13.0, theme::muted()).paint_at(ui, r18.expand2(Vec2::new(1.0, -2.5))),
            }
            x += 20.0;
        }
        if let Row::Folder { work, path } = row {
            let ic = if app.state.folder_shut(work, path) { "folder" } else { "folder-open" };
            theme::icon(ic, 14.0, theme::muted()).paint_at(ui, egui::Rect::from_center_size(egui::pos2(x + 7.0, rect.center().y), Vec2::splat(14.0)));
            x += 20.0;
        }
        let p = ui.painter();
        let cw = if count.is_empty() {
            0.0
        } else {
            p.text(egui::pos2(rect.right() - 8.0, rect.center().y), egui::Align2::RIGHT_CENTER, &count, FontId::proportional(theme::fs_xs()), theme::muted())
                .width()
                + 10.0
        };
        let font = if depth == 0 { theme::semi(theme::fs_md()) } else { FontId::proportional(theme::fs_md()) };
        // (who's in a work: before its count)
        let who = if let Row::Work(w) = row { crate::ui::faces::faces_at(app, Some(w), None, None) } else { vec![] };
        let who_w = if who.is_empty() { 0.0 } else { crate::ui::faces::width(who.len(), FACE, FACE * 3.0) + 6.0 };
        theme::text_fit(
            p,
            egui::pos2(x, rect.center().y),
            egui::Align2::LEFT_CENTER,
            &label,
            font,
            if cur { theme::text() } else { theme::text().gamma_multiply(0.88) },
            rect.right() - 8.0 - cw - who_w - x,
        );
        crate::ui::faces::stack(app, ui, &who, egui::pos2(rect.right() - 8.0 - cw, rect.center().y), FACE, FACE * 3.0);
        // (the chevron opens or shuts; the rest of the row goes there)
        let on_chev = open.is_some() && r.interact_pointer_pos().is_some_and(|p| p.x < x0 + 20.0);
        let r = r.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand);
        if r.clicked() {
            app.state.home.keys = Keys::Tree;
            app.state.home.tree_focus = Some(i);
            if on_chev {
                cmds.extend(match row {
                    Row::Work(w) => app.state.toggle_work(w),
                    Row::Folder { work, path } => app.state.toggle_folder(work, path),
                    Row::Chapter { work, chapter } => app.state.toggle_chapter(work, chapter),
                    Row::Page { .. } => vec![],
                });
            } else {
                cmds.extend(open_row(app, row));
            }
        }
        if r.secondary_clicked()
            && let (Some(t), Some(pos)) = (target_of(row), r.interact_pointer_pos())
        {
            app.state.home.keys = Keys::Tree;
            app.state.home.tree_focus = Some(i);
            app.state.menu = Some(CtxMenu { target: t, at: (pos.x, pos.y) });
        }
        if focused && app.state.home.keys == Keys::Tree {
            // (the focused row kept in view as the arrows move)
            if ui.input(|i| i.key_pressed(egui::Key::ArrowDown) || i.key_pressed(egui::Key::ArrowUp)) {
                ui.scroll_to_rect(rect, None);
            }
            if super::library::asks_menu(ui)
                && let Some(t) = target_of(row)
            {
                app.state.menu = Some(CtxMenu { target: t, at: (rect.left() + 40.0, rect.bottom()) });
            }
        }
    }
    cmds
}

pub fn target_of(row: &Row) -> Option<Target> {
    match row {
        Row::Work(w) => Some(Target::Work(w.clone())),
        Row::Folder { work, path } => Some(Target::Folder { work: work.clone(), path: path.clone() }),
        Row::Chapter { work, chapter } => Some(Target::Chapter { work: work.clone(), chapter: chapter.clone() }),
        Row::Page { work, chapter, page } => Some(Target::Page { work: work.clone(), chapter: chapter.clone(), page: page.clone() }),
    }
}

fn open_row(app: &mut CapikomaApp, row: &Row) -> Vec<Cmd> {
    match row {
        Row::Work(w) => app.state.go(w, "", ""),
        // (a folder opens and shuts where it is)
        Row::Folder { work, path } => app.state.toggle_folder(work, path),
        Row::Chapter { work, chapter } => app.state.go(work, chapter, ""),
        Row::Page { work, chapter, page } => app.state.go(work, chapter, page),
    }
}

/// The keyboard is free for the arrows: no field typed in, no dialog, finder or menu over the screen.
pub fn keys_free(app: &CapikomaApp, ui: &egui::Ui) -> bool {
    app.state.finder.is_none() && app.state.dialog.is_none() && app.state.menu.is_none() && theme::keys_for_lists(ui.ctx())
}

/// A small cover, filled (cropped to its box).
pub fn cover_pic(app: &mut CapikomaApp, ui: &egui::Ui, url: &str, rect: egui::Rect) {
    let ctx = ui.ctx().clone();
    match app.images.get(&app.client, &ctx, url) {
        Tex::Ready(t) => {
            let s = t.size_vec2();
            let (bw, bh) = (rect.width() / s.x, rect.height() / s.y);
            let k = bw.max(bh);
            let (u, v) = ((rect.width() / (s.x * k)).min(1.0), (rect.height() / (s.y * k)).min(1.0));
            let uv = egui::Rect::from_center_size(egui::pos2(0.5, 0.5), Vec2::new(u, v));
            ui.painter().image(t.id(), rect, uv, egui::Color32::WHITE);
        }
        _ => {
            ui.painter().rect_filled(rect, egui::CornerRadius::same(2), theme::panel2());
        }
    }
}
