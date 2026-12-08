//! What opens over the library: the quick finder (Ctrl+K), a work's or a chapter's right-click menu, the dialogs
//! (Renombrar, Eliminar with its confirmation, Nueva obra with its raws) and, over any screen, the window's close
//! asked with retouches not saved.

use eframe::egui::{self, FontId, RichText, Vec2};

use crate::app::CapikomaApp;
use crate::library::{self, Place};
use crate::pagemenu::Act;
use crate::platform;
use crate::state::{Cmd, Dialog, Target};
use crate::theme::{self, Seg};

pub(super) fn modal_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(theme::panel())
        .stroke(egui::Stroke::new(1.0, theme::line2()))
        .corner_radius(egui::CornerRadius::same(theme::radius() + 2))
        .inner_margin(egui::Margin::same(20))
        .shadow(egui::Shadow { offset: [0, 10], blur: 30, spread: 0, color: egui::Color32::from_black_alpha(115) })
}

pub(super) const BACKDROP: egui::Color32 = egui::Color32::from_rgba_premultiplied(0, 0, 0, 120);

// ---- Ctrl+K

pub fn finder(app: &mut CapikomaApp, ctx: &egui::Context) -> Vec<Cmd> {
    let Some(f) = app.state.finder.clone() else { return vec![] };
    let places = app.state.places();
    let here = app.state.nav.work.clone().unwrap_or_default();
    let found: Vec<Place> = library::matches(&places, &f.q, &here, 12).into_iter().cloned().collect();
    let mut sel = f.sel.min(found.len().saturating_sub(1));
    let (mut go, mut close) = (None, false);
    ctx.input_mut(|i| {
        // (the field keeps the keyboard: Tab walks the results as the arrows do; Shift+Tab asked first, a plain Tab also
        // matches it)
        if i.consume_key(egui::Modifiers::SHIFT, egui::Key::Tab) || i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp) {
            sel = sel.saturating_sub(1);
        }
        if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown) || i.consume_key(egui::Modifiers::NONE, egui::Key::Tab) {
            sel = (sel + 1).min(found.len().saturating_sub(1));
        }
        if i.consume_key(egui::Modifiers::NONE, egui::Key::Enter) {
            go = found.get(sel).cloned();
        }
        // (Esc is taken in ui/mod.rs, before the page)
    });
    let screen = ctx.content_rect();
    let mut q = f.q.clone();
    let r = egui::Modal::new(egui::Id::unique("finder"))
        .backdrop_color(BACKDROP)
        .frame(modal_frame().inner_margin(egui::Margin::same(8)))
        .area(egui::Modal::default_area(egui::Id::unique("finder-area")).anchor(egui::Align2::CENTER_TOP, [0.0, screen.height() * 0.14]))
        .show(ctx, |ui| {
            ui.set_width(560.0);
            ui.horizontal(|ui| {
                ui.add_space(6.0);
                ui.add(theme::icon("search", 16.0, theme::muted()));
                let te = ui.add(
                    egui::TextEdit::singleline(&mut q)
                        .id_salt("finder-q")
                        .hint_text(RichText::new("Obra, capítulo o página: dn 3 p12").color(theme::muted()))
                        .frame(egui::Frame::NONE)
                        .font(FontId::proportional(theme::fs_lg()))
                        .desired_width(510.0),
                );
                te.request_focus();
            });
            ui.add_space(4.0);
            ui.separator();
            if found.is_empty() {
                ui.add_space(6.0);
                // (under the field's words, not the window's edge)
                ui.horizontal(|ui| {
                    ui.add_space(26.0);
                    ui.vertical(|ui| {
                        ui.label(RichText::new(format!("Nada coincide con «{}».", q.trim())).color(theme::text()).size(theme::fs_md()));
                        ui.label(
                            RichText::new("Busca por el nombre de una obra, un capítulo o una página: dn 3 p12.").color(theme::muted()).size(theme::fs_sm()),
                        );
                    });
                });
                ui.add_space(8.0);
            }
            ui.spacing_mut().item_spacing.y = 0.0;
            for (i, p) in found.iter().enumerate() {
                let (rect, r) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 34.0), egui::Sense::CLICK);
                if i == sel || r.hovered() {
                    ui.painter().rect_filled(
                        rect,
                        egui::CornerRadius::same(theme::radius().saturating_sub(2)),
                        if i == sel { theme::raise2() } else { theme::raise() },
                    );
                }
                let icon = if !p.page.is_empty() {
                    "images"
                } else if !p.chapter.is_empty() {
                    "folder"
                } else if p.recent.is_some() {
                    "history"
                } else {
                    "book-open"
                };
                theme::icon(icon, 15.0, theme::muted())
                    .paint_at(ui, egui::Rect::from_center_size(egui::pos2(rect.left() + 18.0, rect.center().y), Vec2::splat(15.0)));
                let painter = ui.painter();
                let t = theme::text_fit(
                    painter,
                    egui::pos2(rect.left() + 36.0, rect.center().y),
                    egui::Align2::LEFT_CENTER,
                    &p.title,
                    theme::semi(theme::fs_md()),
                    theme::text(),
                    300.0,
                );
                theme::facts_in(
                    painter,
                    egui::pos2(t.right() + 10.0, rect.center().y - theme::fs_sm() / 2.0 - 1.0),
                    &[p.chapter.clone(), p.page.clone()],
                    theme::fs_sm(),
                    theme::muted(),
                    rect.right() - t.right() - 18.0,
                );
                if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    go = Some(p.clone());
                }
            }
        });
    if r.should_close() {
        close = true;
    }
    if let Some(f) = &mut app.state.finder {
        if f.q != q {
            sel = 0;
        }
        f.q = q;
        f.sel = sel;
    }
    if let Some(p) = go {
        return app.state.go(&p.work, &p.chapter, &p.page);
    }
    if close {
        app.state.finder = None;
    }
    vec![]
}

// ---- the right-click menu

/// What a menu item does: a work's, a folder's or a chapter's (`Do`), or a page's.
#[derive(Clone, PartialEq)]
enum Pick {
    Lib(Do),
    Page(Act),
}

/// A row of the menu: what it does, its icon, its words, why not now.
type Row = (Pick, &'static str, String, Option<String>);

/// The right-click menu's width.
const MENU_W: f32 = 260.0;

/// What a menu item does.
#[derive(Clone, Copy, PartialEq)]
enum Do {
    Open,
    AddChapter,
    NewFolder,
    Rename,
    Move,
    Archive,
    Delete,
    Configure,
    Link,
    Export,
    /// The whole work as one `.koma` (to keep, or pass to someone).
    ExportWork,
    Publish,
}

/// A menu item: what it does, its icon, its label, why not now.
type Item = (Do, &'static str, &'static str, Option<&'static str>);

/// The items of a work's, a folder's or a chapter's menu (web/item-actions.js, with what the app does; None between
/// groups).
fn items_of(s: &crate::state::State, t: &Target) -> Vec<Option<Item>> {
    let moves = |work: &str, path: &str, folder: bool, busy: Option<&'static str>| {
        let all = s.project(work).map(|p| library::all_folders(&p.chapters, &p.folders)).unwrap_or_default();
        let none = library::move_targets(path, &all, folder).is_empty().then_some("No hay otra carpeta: crea una con Nueva carpeta");
        Some((Do::Move, "folder-input", "Mover a…", busy.or(none)))
    };
    match t {
        Target::Work(w) => {
            let busy = s.busy_on(w, None);
            let mut v = vec![
                Some((Do::Open, "book-open", "Abrir", None)),
                None,
                Some((Do::AddChapter, "plus", "Añadir capítulo", None)),
                Some((Do::NewFolder, "folder-plus", "Nueva carpeta", None)),
                Some((Do::Configure, "settings", "Configuración de la obra", None)),
                None,
                Some((Do::Rename, "pencil", "Renombrar", None)),
                Some((Do::Link, "link", "Copiar enlace", None)),
                Some((Do::ExportWork, "download", "Exportar la obra (.koma)", crate::export::UNAVAILABLE)),
            ];
            v.push(Some((Do::Archive, "archive", "Archivar", busy)));
            v.push(Some((Do::Delete, "trash-2", "Eliminar", busy)));
            v
        }
        Target::Folder { work, path } => {
            let busy = s.busy_in(work, path);
            vec![
                Some((Do::NewFolder, "folder-plus", "Nueva carpeta dentro", None)),
                Some((Do::Rename, "pencil", "Renombrar", busy)),
                moves(work, path, true, busy),
                None,
                Some((Do::Delete, "trash-2", "Eliminar", busy)),
            ]
        }
        Target::Chapter { work, chapter } => {
            let busy = s.busy_on(work, Some(chapter));
            vec![
                Some((Do::Open, "book-open", "Abrir", None)),
                None,
                Some((Do::Rename, "pencil", "Renombrar", busy)),
                moves(work, chapter, false, busy),
                Some((Do::Link, "link", "Copiar enlace", None)),
                Some((Do::Export, "download", "Exportar el capítulo", crate::export::UNAVAILABLE)),
                // (only for whom Capibara lets upload chapters of the work's scan)
                s.may_publish(work).then_some((Do::Publish, "cloud", "Subir a Capibara", busy)),
                None,
                Some((Do::Delete, "trash-2", "Eliminar", busy)),
            ]
        }
        // (a page's: pagemenu.rs, the same wherever the page is shown)
        Target::Page { .. } => vec![],
    }
}

pub fn menu(app: &mut CapikomaApp, ctx: &egui::Context) -> Vec<Cmd> {
    let Some(m) = app.state.menu.clone() else { return vec![] };
    let s = &app.state;
    let title = match &m.target {
        Target::Work(w) => s.title(w),
        Target::Folder { work, path } => format!("{} / {path}", s.title(work)),
        Target::Chapter { work, chapter } => format!("{} / {chapter}", s.title(work)),
        Target::Page { chapter, page, .. } => format!("{}, {page}", library::leaf(chapter)),
    };
    // (one row: what it does, its icon, its words, why not now; None between groups)
    let items: Vec<Option<Row>> = match &m.target {
        Target::Page { work, chapter, page } => {
            s.page_items(work, chapter, page).into_iter().map(|i| i.map(|i| (Pick::Page(i.act), i.icon, i.label, i.why))).collect()
        }
        t => items_of(s, t).into_iter().map(|i| i.map(|(what, icon, label, why)| (Pick::Lib(what), icon, label.to_string(), why.map(str::to_string)))).collect(),
    };
    let mut cmds = vec![];
    let mut close = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    let mut chosen = None;
    // the arrows and Tab walk what can be chosen, Enter chooses (nothing reaches the list behind)
    let can: Vec<Pick> = items.iter().flatten().filter(|(_, _, _, why)| why.is_none()).map(|(what, ..)| what.clone()).collect();
    let sel_id = egui::Id::unique("ctx-menu-sel");
    let mut sel = ctx.data(|d| d.get_temp::<usize>(sel_id));
    ctx.input_mut(|i| {
        if i.consume_key(egui::Modifiers::SHIFT, egui::Key::Tab) || i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp) {
            sel = Some(sel.map_or(can.len().saturating_sub(1), |s| (s + can.len().max(1) - 1) % can.len().max(1)));
        }
        if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown) || i.consume_key(egui::Modifiers::NONE, egui::Key::Tab) {
            sel = Some(sel.map_or(0, |s| (s + 1) % can.len().max(1)));
        }
        if i.consume_key(egui::Modifiers::NONE, egui::Key::Enter) {
            chosen = sel.and_then(|s| can.get(s).cloned());
        }
    });
    if let Some(s) = sel {
        ctx.data_mut(|d| d.insert_temp(sel_id, s));
    }
    let on_now = sel.and_then(|s| can.get(s).cloned());
    let area =
        egui::Area::new(egui::Id::unique("ctx-menu")).order(egui::Order::Foreground).fixed_pos(egui::pos2(m.at.0, m.at.1)).constrain(true).show(ctx, |ui| {
            modal_frame().inner_margin(egui::Margin::same(4)).show(ui, |ui| {
                ui.set_width(MENU_W);
                ui.spacing_mut().item_spacing.y = 0.0;
                let (rect, _) = ui.allocate_exact_size(Vec2::new(MENU_W, 26.0), egui::Sense::hover());
                theme::text_fit(
                    ui.painter(),
                    egui::pos2(rect.left() + 10.0, rect.center().y),
                    egui::Align2::LEFT_CENTER,
                    &title,
                    theme::semi(theme::fs_sm()),
                    theme::muted(),
                    rect.width() - 16.0,
                );
                for it in &items {
                    match it {
                        None => {
                            ui.add_space(3.0);
                            let (sep, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), egui::Sense::hover());
                            ui.painter().line_segment([sep.left_center(), sep.right_center()], egui::Stroke::new(1.0, theme::line()));
                            ui.add_space(3.0);
                        }
                        Some((what, icon, label, why)) => {
                            let danger = matches!(what, Pick::Lib(Do::Delete) | Pick::Page(Act::Delete));
                            if theme::menu_item_on(ui, icon, label, why.as_deref(), danger, on_now.as_ref() == Some(what)) {
                                chosen = Some(what.clone());
                            }
                        }
                    }
                }
            });
        });
    if let Some(Pick::Page(act)) = &chosen
        && let Target::Page { work, chapter, page } = &m.target
    {
        close = true;
        if *act == Act::Link {
            ctx.copy_text(crate::link::Place { work: work.clone(), chapter: chapter.clone(), page: page.clone(), ..Default::default() }.link());
            app.state.toast("Enlace copiado", false);
        }
        cmds = app.state.page_act(work, chapter, page, act);
    } else if let Some(Pick::Lib(what)) = chosen {
        close = true;
        let server = app.client.base().to_string();
        let s = &mut app.state;
        cmds = match (what, &m.target) {
            (Do::Open, Target::Work(w)) => s.go(w, "", ""),
            (Do::Open, Target::Chapter { work, chapter }) => s.go(work, chapter, ""),
            (Do::Configure, Target::Work(w)) => s.open_work_config(&server, w, Some(crate::config::Section::Rules)),
            (Do::Link, t) => {
                let place = |work: &str, chapter: &str, page: &str| crate::link::Place {
                    work: work.into(),
                    chapter: chapter.into(),
                    page: page.into(),
                    ..Default::default()
                };
                let l = match t {
                    Target::Work(w) => place(w, "", ""),
                    Target::Folder { work, .. } => place(work, "", ""),
                    Target::Chapter { work, chapter } => place(work, chapter, ""),
                    Target::Page { work, chapter, page } => place(work, chapter, page),
                };
                ctx.copy_text(l.link());
                s.toast("Enlace copiado", false);
                vec![]
            }
            (Do::Export, Target::Chapter { work, chapter }) => s.ask_export(work, chapter, None),
            (Do::ExportWork, Target::Work(w)) => vec![Cmd::KomaOut(w.clone())],
            (Do::Publish, Target::Chapter { work, chapter }) => s.ask_publish(work, chapter),
            (Do::AddChapter, Target::Work(w)) => s.add_chapter(w),
            (Do::NewFolder, Target::Work(w)) => {
                s.ask_folder(w, "");
                vec![]
            }
            (Do::NewFolder, Target::Folder { work, path }) => {
                s.ask_folder(work, path);
                vec![]
            }
            (Do::Rename, Target::Work(w)) => {
                s.ask_rename(w, None);
                vec![]
            }
            (Do::Rename, Target::Folder { work, path }) => {
                s.ask_rename_folder(work, path);
                vec![]
            }
            (Do::Rename, Target::Chapter { work, chapter }) => {
                s.ask_rename(work, Some(chapter));
                vec![]
            }
            (Do::Move, Target::Folder { work, path }) => {
                s.ask_move(work, path, true);
                vec![]
            }
            (Do::Move, Target::Chapter { work, chapter }) => {
                s.ask_move(work, chapter, false);
                vec![]
            }
            (Do::Archive, Target::Work(w)) => s.archive(w, true),
            (Do::Delete, Target::Work(w)) => {
                s.ask_delete(w, None);
                vec![]
            }
            (Do::Delete, Target::Folder { work, path }) => {
                s.ask_delete_folder(work, path);
                vec![]
            }
            (Do::Delete, Target::Chapter { work, chapter }) => {
                s.ask_delete(work, Some(chapter));
                vec![]
            }
            _ => vec![],
        };
    }
    // (a click anywhere else closes it)
    // (by where the press was, not by what's hovered: over the page's canvas the menu's area doesn't count as hovered,
    // and the press on an item closed it before its click)
    let outside = ctx.input(|i| i.pointer.press_origin()).is_some_and(|at| !area.response.rect.contains(at));
    if ctx.input(|i| i.pointer.any_pressed()) && outside {
        let opened_now = ctx.input(|i| i.pointer.secondary_pressed());
        if !opened_now {
            close = true;
        }
    }
    if close && app.state.menu.as_ref() == Some(&m) {
        app.state.menu = None;
        ctx.data_mut(|d| d.remove::<usize>(sel_id));
    }
    cmds
}

// ---- files held over the window and dropped on it

/// What the window says while files are held over it, without moving anything; and the files dropped, once all are in
/// (a drop of several can span two frames).
/// The screen veiled, saying what dropping would do.
fn veil(ctx: &egui::Context, words: String) {
    let screen = ctx.content_rect();
    let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("drop-veil")));
    p.rect_filled(screen, egui::CornerRadius::ZERO, BACKDROP);
    p.rect_stroke(screen.shrink(10.0), egui::CornerRadius::same(theme::radius() + 2), egui::Stroke::new(2.0, theme::accent()), egui::StrokeKind::Inside);
    let text = p.layout_no_wrap(words, FontId::proportional(theme::fs_lg()), theme::text());
    let at = screen.center() - text.size() / 2.0;
    p.rect_filled(egui::Rect::from_min_size(at, text.size()).expand2(Vec2::new(18.0, 12.0)), egui::CornerRadius::same(theme::radius() + 2), theme::panel());
    p.galley(at, text, theme::text());
}

pub fn drops(app: &mut CapikomaApp, ctx: &egui::Context) -> Vec<Cmd> {
    let (held, arrived) = ctx.input(|i| (!i.raw.hovered_files.is_empty(), i.raw.dropped_files.clone()));
    // (Configuración, Fuentes: a package of fonts is for the tags' sheet)
    let in_fonts = app.state.config.as_ref().is_some_and(|c| c.section == crate::config::Section::Fonts);
    if in_fonts {
        if held {
            veil(ctx, "Suelta para traer etiquetas y fuentes de un .capishot".to_string());
        }
        for f in &arrived {
            let d = crate::platform::Dropped::from(f);
            let lower = d.name.to_lowercase();
            if lower.ends_with(".capishot") || lower.ends_with(".capiproj") {
                super::work_tags::dropped(app, ctx, &d);
            }
        }
        return vec![];
    }
    let full = app.state.screen == crate::state::Screen::Page && app.editor.full();
    if held
        && !full
        && let Some(words) = app.state.drop_words()
    {
        veil(ctx, words);
    }
    let waiting = !app.state.shelf.drops.is_empty();
    // (the tile under held files is said again each frame; gone once nothing is held or waiting)
    if !held && arrived.is_empty() && !waiting {
        app.state.shelf.over_tile = None;
    }
    if !full {
        app.state.shelf.drops.extend(arrived.iter().map(crate::platform::Dropped::from));
    }
    // (the frame they arrive in only keeps them; the next one takes them all)
    if !arrived.is_empty() || !waiting {
        if !app.state.shelf.drops.is_empty() {
            ctx.request_repaint();
        }
        return vec![];
    }
    let files = std::mem::take(&mut app.state.shelf.drops);
    app.state.dropped(files)
}

// ---- the dialogs

pub fn dialog(app: &mut CapikomaApp, ctx: &egui::Context) -> Vec<Cmd> {
    let Some(d) = app.state.dialog.clone() else { return vec![] };
    let mut cmds = vec![];
    let (mut ok, mut cancel) = (false, false);
    let title_of = |s: &crate::state::State, w: &str| s.title(w);
    let r = egui::Modal::new(egui::Id::unique("dialog")).backdrop_color(BACKDROP).frame(modal_frame()).show(ctx, |ui| {
        let busy = match &d {
            Dialog::Rename { busy, .. } | Dialog::Delete { busy, .. } | Dialog::NewFolder { busy, .. } | Dialog::Move { busy, .. } => *busy,
            Dialog::NewWork(f) => f.busy || f.upload.is_some() || f.picking,
            Dialog::Export(_) | Dialog::Replica(_) | Dialog::Translate(_) | Dialog::Glossary(_) | Dialog::Translating { .. } | Dialog::FontChoice(_) | Dialog::Token(_) | Dialog::Billing(_) | Dialog::Group(_) | Dialog::GroupJoin(_) | Dialog::Capibot(_) | Dialog::Page(_) | Dialog::Publish(_) | Dialog::DoAll { .. } => false,
        };
        match d.clone() {
            Dialog::Export(sheet) => {
                (ok, cancel) = super::export::sheet(&mut app.state, ui, &sheet, &mut cmds);
            }
            Dialog::Replica(sheet) => {
                (ok, cancel) = super::replica::sheet(app, ui, &sheet, &mut cmds);
            }
            Dialog::Translate(sheet) => {
                (ok, cancel) = super::translate::sheet(app, ui, &sheet, &mut cmds);
            }
            Dialog::Billing(view) => {
                cancel = super::billing::window(app, ui, &view, &mut cmds);
            }
            Dialog::Group(view) => {
                cancel = super::group::window(app, ui, &view, &mut cmds);
            }
            Dialog::Publish(view) => {
                cancel = super::publish::window(app, ui, &view, &mut cmds);
            }
            Dialog::GroupJoin(j) => {
                cancel = super::group::join_window(app, ui, &j, &mut cmds);
            }
            Dialog::Capibot(sheet) => {
                (ok, cancel) = super::capibot::sheet(app, ui, &sheet, &mut cmds);
            }
            Dialog::Glossary(review) => {
                (ok, cancel) = super::glossary::window(app, ui, &review, &mut cmds);
            }
            Dialog::Translating { work, chapter } => {
                (ok, cancel) = super::progress::run_window(app, ui, &work, &chapter, &mut cmds);
            }
            Dialog::FontChoice(sheet) => {
                (ok, cancel) = super::font_find::sheet(app, ui, &sheet);
            }
            Dialog::Token(sheet) => {
                (ok, cancel) = super::tokens::sheet(&mut app.state, ui, &sheet);
            }
            Dialog::Page(a) => {
                (ok, cancel) = page_ask(app, ui, &a);
            }
            Dialog::DoAll { work, chapter, pages, langs } => {
                ui.set_width(460.0);
                ui.label(RichText::new("Hacer todo en el capítulo").font(theme::semi(theme::fs_xl())));
                ui.add_space(4.0);
                ui.label(RichText::new(format!("{} / {chapter}", title_of(&app.state, &work))).size(theme::fs_sm()).color(theme::muted()));
                ui.add_space(10.0);
                let n = pages.len();
                // (Económico by default: Sonnet reads, DeepSeek translates, about US$0.02 a page and a little more a language)
                let most = n as f64 * (0.02 + 0.005 * langs.saturating_sub(1) as f64);
                ui.add(
                    egui::Label::new(
                        RichText::new(format!(
                            "Cada una de las {} se lee en orden de lectura, se traduce a cada idioma de la obra, se limpia y se escribe en sus globos. Lo que cada página ya tiene se respeta. Corre en el servidor: lo ves en Trabajos.",
                            crate::library::plural(n, "página", "páginas")
                        ))
                        .size(theme::fs_md()),
                    )
                    .wrap(),
                );
                ui.add_space(8.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(format!("Unos US${most:.2} del saldo de Capikoma del scan en modo Económico (Configuración, Prompts). Limpiar y escribir no cuestan."))
                            .size(theme::fs_sm())
                            .color(theme::muted()),
                    )
                    .wrap(),
                );
                (ok, cancel) = buttons(ui, "Hacer todo", busy, false, ok);
            }
            Dialog::Rename { work, chapter, folder, mut text, err, .. } => {
                ui.set_width(420.0);
                let head = match (&chapter, folder) {
                    (_, true) => "Renombrar la carpeta",
                    (Some(_), false) => "Renombrar el capítulo",
                    (None, false) => "Renombrar la obra",
                };
                ui.label(RichText::new(head).font(theme::semi(theme::fs_xl())));
                ui.add_space(4.0);
                let sub = match &chapter {
                    Some(c) if folder => format!("{} / {c}: sus capítulos van con ella", title_of(&app.state, &work)),
                    Some(c) => format!("{} / {c}", title_of(&app.state, &work)),
                    None => "El título que se ve en Capikoma. La carpeta de la obra y sus enlaces no cambian.".into(),
                };
                ui.label(RichText::new(sub).size(theme::fs_sm()).color(theme::muted()));
                ui.add_space(10.0);
                let r = theme::field(ui, "Nombre", &mut text, "", &err, 420.0);
                if !busy {
                    theme::autofocus(ui, &r);
                }
                ok |= r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if let Some(Dialog::Rename { text: t, .. }) = &mut app.state.dialog {
                    *t = text;
                }
                (ok, cancel) = buttons(ui, "Renombrar", busy, false, ok);
            }
            Dialog::Delete { work, chapter, folder, mut typed, err, .. } => {
                ui.set_width(440.0);
                let name = title_of(&app.state, &work);
                match &chapter {
                    Some(f) if folder => {
                        ui.label(RichText::new("Eliminar la carpeta").font(theme::semi(theme::fs_xl())));
                        ui.add_space(6.0);
                        let text = match app.state.chapters_in(&work, f) {
                            0 => format!("La carpeta vacía {f} de {name} se elimina."),
                            n => format!(
                                "{f} de {name} tiene {}: van a la papelera de la obra con ella y se pueden recuperar.",
                                library::plural(n, "capítulo", "capítulos")
                            ),
                        };
                        ui.label(RichText::new(text).size(theme::fs_md()));
                        error(ui, &err);
                    }
                    Some(c) => {
                        ui.label(RichText::new("Eliminar el capítulo").font(theme::semi(theme::fs_xl())));
                        ui.add_space(6.0);
                        ui.label(RichText::new(format!("{c} de {name} y sus páginas van a la papelera del servidor.")).size(theme::fs_md()));
                        error(ui, &err);
                    }
                    None => {
                        ui.label(RichText::new("Eliminar la obra").font(theme::semi(theme::fs_xl())));
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(format!(
                                "{name} y todo lo que tiene (capítulos, PSD, historial) va a la papelera del servidor; para recuperarla hay que pedírselo al soporte de Capikoma."
                            ))
                            .size(theme::fs_md()),
                        );
                        ui.add_space(10.0);
                        let r = theme::field(ui, &format!("Escribe «{}» para confirmar", name.trim()), &mut typed, "", &err, 440.0);
                        if !busy {
                            theme::autofocus(ui, &r);
                        }
                        ok |= r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        if let Some(Dialog::Delete { typed: t, .. }) = &mut app.state.dialog {
                            *t = typed;
                        }
                    }
                }
                (ok, cancel) = buttons(ui, "Eliminar", busy, true, ok);
            }
            Dialog::NewWork(f) => {
                ui.set_width(480.0);
                let (o, c, more) = new_work(app, ui, &f);
                (ok, cancel) = (o, c);
                cmds.extend(more);
            }
            Dialog::NewFolder { work, parent, mut text, err, .. } => {
                ui.set_width(420.0);
                ui.label(RichText::new("Nueva carpeta").font(theme::semi(theme::fs_xl())));
                ui.add_space(4.0);
                let sub = if parent.is_empty() {
                    format!("En {}, para poner capítulos (por ejemplo vol2).", title_of(&app.state, &work))
                } else {
                    format!("Dentro de {} / {parent}.", title_of(&app.state, &work))
                };
                ui.label(RichText::new(sub).size(theme::fs_sm()).color(theme::muted()));
                ui.add_space(10.0);
                let r = theme::field(ui, "Nombre", &mut text, "vol2", &err, 420.0);
                if !busy {
                    theme::autofocus(ui, &r);
                }
                ok |= r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if let Some(Dialog::NewFolder { text: t, .. }) = &mut app.state.dialog {
                    *t = text;
                }
                (ok, cancel) = buttons(ui, "Crear", busy, false, ok);
            }
            Dialog::Move { work, path, folder, targets, to, err, .. } => {
                ui.set_width(420.0);
                ui.label(RichText::new(if folder { "Mover la carpeta" } else { "Mover el capítulo" }).font(theme::semi(theme::fs_xl())));
                ui.add_space(4.0);
                ui.label(RichText::new(format!("{} / {path}, a:", title_of(&app.state, &work))).size(theme::fs_sm()).color(theme::muted()));
                ui.add_space(8.0);
                let mut pick = to.clone();
                // the arrows walk the places, Enter moves (unless a button has the keyboard: it is the button's)
                let at = pick.as_ref().and_then(|p| targets.iter().position(|t| t == p));
                let last = targets.len().saturating_sub(1);
                ui.input_mut(|i| {
                    if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown) {
                        pick = targets.get(at.map_or(0, |a| (a + 1).min(last))).cloned();
                    }
                    if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp) {
                        pick = targets.get(at.map_or(0, |a| a.saturating_sub(1))).cloned();
                    }
                });
                ok |= ui.memory(|m| m.focused().is_none()) && ui.input(|i| i.key_pressed(egui::Key::Enter));
                egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    for t in &targets {
                        let on = pick.as_ref() == Some(t);
                        let (rect, r) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 30.0), egui::Sense::CLICK);
                        if on || r.hovered() {
                            ui.painter().rect_filled(rect, egui::CornerRadius::same(theme::radius().saturating_sub(2)), if on { theme::raise2() } else { theme::raise() });
                        }
                        let depth = if t.is_empty() { 0 } else { t.matches('/').count() };
                        let x = rect.left() + 10.0 + depth as f32 * 14.0;
                        let ic = if t.is_empty() { "book-open" } else { "folder" };
                        theme::icon(ic, 15.0, theme::muted()).paint_at(ui, egui::Rect::from_center_size(egui::pos2(x + 8.0, rect.center().y), Vec2::splat(15.0)));
                        let label = if t.is_empty() { "Arriba de todo".to_string() } else { library::leaf(t).to_string() };
                        ui.painter().text(egui::pos2(x + 24.0, rect.center().y), egui::Align2::LEFT_CENTER, label, FontId::proportional(theme::fs_md()), theme::text());
                        let r = r.on_hover_text(if t.is_empty() { "Fuera de toda carpeta".to_string() } else { t.clone() });
                        if r.clicked() {
                            pick = Some(t.clone());
                        }
                        ok |= r.double_clicked();
                    }
                });
                if let Some(Dialog::Move { to: t, .. }) = &mut app.state.dialog {
                    *t = pick;
                }
                error(ui, &err);
                (ok, cancel) = buttons(ui, "Mover", busy, false, ok);
            }
        }
    });
    if r.should_close() || (!egui::Popup::is_any_open(ctx) && ctx.input(|i| i.key_pressed(egui::Key::Escape))) {
        cancel = true;
    }
    if ok {
        cmds.extend(app.state.confirm());
    } else if cancel {
        cmds.extend(app.state.close_dialog());
    }
    cmds
}

/// A page's question before its action (Quitar…, Reemplazar la raw, Eliminar), or Mover's choice: before or after a
/// page of the chapter, or at a position.
fn page_ask(app: &mut CapikomaApp, ui: &mut egui::Ui, a: &crate::pagemenu::Ask) -> (bool, bool) {
    use crate::pagemenu::{Act, Where};
    ui.set_width(440.0);
    let mut ok = false;
    if matches!(a.act, Act::ToChapter | Act::SplitHere) {
        let mut b = a.clone();
        let names: Vec<String> = app.state.nav.pages.ready().map(|c| c.pages.iter().map(|p| p.page.clone()).collect()).unwrap_or_default();
        let from = names.iter().position(|p| *p == a.page).unwrap_or(0);
        let (head, words) = if a.act == Act::SplitHere {
            (
                "Nuevo capítulo desde aquí".to_string(),
                format!(
                    "{} y {} después pasan a un capítulo nuevo, en el mismo orden, con sus textos, limpiezas, notas y aprobaciones.",
                    a.page,
                    library::plural(names.len().saturating_sub(from + 1), "la página", "las páginas")
                ),
            )
        } else {
            (format!("Mover {} a otro capítulo", a.page), "Va con sus textos, limpieza, notas y aprobaciones. Si el capítulo no existe, se crea.".to_string())
        };
        ui.label(RichText::new(head).font(theme::semi(theme::fs_xl())));
        ui.add_space(6.0);
        ui.label(RichText::new(words).size(theme::fs_md()));
        ui.add_space(10.0);
        let chapters: Vec<String> = app.state.project(&a.work).map(|p| p.chapters.clone()).unwrap_or_default();
        let r = theme::field(ui, "Capítulo", &mut b.other, "Por ejemplo, c002", "", 260.0);
        theme::autofocus(ui, &r);
        ok |= r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let others: Vec<&String> = chapters.iter().filter(|c| **c != a.chapter).take(8).collect();
        if !others.is_empty() {
            ui.horizontal_wrapped(|ui| {
                for c in others {
                    if ui.small_button(library::leaf(c)).clicked() {
                        b.other = c.clone();
                    }
                }
            });
        }
        error(ui, &b.err);
        if b != *a
            && let Some(Dialog::Page(d)) = &mut app.state.dialog
        {
            **d = b;
        }
        return buttons(ui, "Mover", false, false, ok);
    }
    if a.act != Act::Move {
        let (head, words, button) = crate::pagemenu::asked(&a.act, &a.page);
        ui.label(RichText::new(head).font(theme::semi(theme::fs_xl())));
        ui.add_space(6.0);
        ui.label(RichText::new(words).size(theme::fs_md()));
        error(ui, &a.err);
        return buttons(ui, button, false, matches!(a.act, Act::Delete | Act::ClearText(_) | Act::ClearClean | Act::ClearUpscale), false);
    }
    let names: Vec<String> = app.state.nav.pages.ready().map(|c| c.pages.iter().map(|p| p.page.clone()).collect()).unwrap_or_default();
    let mut b = a.clone();
    ui.label(RichText::new(format!("Mover {}", a.page)).font(theme::semi(theme::fs_xl())));
    ui.add_space(4.0);
    let at = names.iter().position(|p| *p == a.page).map_or(0, |i| i + 1);
    ui.label(RichText::new(format!("Ahora es la {at} de {}. También se mueve arrastrándola en el capítulo.", names.len())).size(theme::fs_sm()).color(theme::muted()));
    ui.add_space(10.0);
    let items = [
        (Seg::Text("Antes de"), "Delante de la página que elijas", b.how == Where::Before),
        (Seg::Text("Después de"), "Detrás de la página que elijas", b.how == Where::After),
        (Seg::Text("En la posición"), "En el lugar que escribas, contando desde 1", b.how == Where::At),
    ];
    match theme::group_of(ui, &items, 28.0) {
        Some(0) => b.how = Where::Before,
        Some(1) => b.how = Where::After,
        Some(2) => b.how = Where::At,
        _ => {}
    }
    ui.add_space(8.0);
    if b.how == Where::At {
        let r = theme::field(ui, &format!("Posición (1 a {})", names.len()), &mut b.pos, "1", "", 140.0);
        ok |= r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
    } else {
        egui::ComboBox::from_id_salt("page-move-other").width(220.0).selected_text(b.other.clone()).show_ui(ui, |ui| {
            for n in names.iter().filter(|n| **n != a.page) {
                ui.selectable_value(&mut b.other, n.clone(), n);
            }
        });
    }
    error(ui, &b.err);
    if b != *a
        && let Some(Dialog::Page(d)) = &mut app.state.dialog
    {
        b.err = if b.how != a.how || b.other != a.other { String::new() } else { b.err };
        **d = b;
    }
    let (o, c) = buttons(ui, "Mover", false, false, ok);
    (o, c)
}

// ---- closing with retouches not saved

fn error(ui: &mut egui::Ui, err: &str) {
    ui.add_space(6.0);
    theme::error_line(ui, err);
}

/// Cancelar and the main button, as one group at the bottom right; (main clicked, cancelled).
fn buttons(ui: &mut egui::Ui, main: &str, busy: bool, danger: bool, mut ok: bool) -> (bool, bool) {
    let mut cancel = false;
    ui.add_space(6.0);
    ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), theme::H), egui::Layout::right_to_left(egui::Align::Center), |ui| {
        let kind = if danger { theme::Kind::Danger } else { theme::Kind::Primary };
        match theme::buttons(ui, vec![theme::Btn::secondary("Cancelar").tip("Esc"), theme::Btn::new(kind, main).loading(busy)]) {
            Some(0) => cancel = true,
            Some(_) => ok = true,
            None => {}
        }
    });
    (ok, cancel)
}

/// "2 capítulos, 40 páginas, 80 MB".
fn plan_words(g: &crate::state::NewWork) -> String {
    let pages: usize = g.plan.iter().map(|c| c.pages.len()).sum();
    let bytes: u64 = g.plan.iter().map(|c| c.bytes).sum();
    format!("{}, {}, {}", library::plural(g.plan.len(), "capítulo", "capítulos"), library::plural(pages, "página", "páginas"), library::bytes_es(bytes))
}

/// Nueva obra's form with files dropped: what will go up after it is made.
fn plan_line(ui: &mut egui::Ui, g: &crate::state::NewWork) {
    if g.picking {
        ui.horizontal(|ui| {
            ui.add(egui::Spinner::new().size(14.0).color(theme::muted()));
            ui.label(RichText::new("Leyendo los archivos").size(theme::fs_sm()).color(theme::muted()));
        });
    } else if !g.plan.is_empty() {
        ui.label(RichText::new(format!("Listos para subir: {}", plan_words(g))).size(theme::fs_sm()).color(theme::text()));
    } else {
        return;
    }
    ui.add_space(4.0);
}

const SOURCES: [(&str, &str); 6] = [("en", "Inglés"), ("ja", "Japonés"), ("es", "Español"), ("pt", "Portugués"), ("ko", "Coreano"), ("zh", "Chino")];
const LANGS: [&str; 3] = ["es", "en", "pt"];

/// Nueva obra: the web's form (name, the raw's language, the base language, the languages it is translated to, colour
/// or black and white), then its raws picked and uploaded.
fn new_work(app: &mut CapikomaApp, ui: &mut egui::Ui, f: &crate::state::NewWork) -> (bool, bool, Vec<Cmd>) {
    let mut cmds = vec![];
    let mut g = f.clone();
    ui.label(RichText::new(if g.adding { "Añadir capítulo" } else { "Nueva obra" }).font(theme::semi(theme::fs_xl())));
    ui.add_space(10.0);
    let (ok, cancel);
    if g.id.is_none() {
        // (the missing name is said under its field; any other error under the form)
        let name_err = if g.err == crate::state::NO_WORK_NAME { g.err.clone() } else { String::new() };
        let r = theme::field(ui, "Nombre de la obra", &mut g.name, "Por ejemplo, Steel Ball Run", &name_err, 480.0);
        if r.changed() && !name_err.is_empty() {
            g.err.clear();
        }
        if !g.busy {
            theme::autofocus(ui, &r);
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 18.0;
            ui.vertical(|ui| {
                ui.label(RichText::new("Idioma del raw").size(theme::fs_sm()).color(theme::muted()));
                let cur = SOURCES.iter().find(|(k, _)| *k == g.source).map(|(_, l)| *l).unwrap_or("Inglés");
                let r = theme::combo(ui, egui::ComboBox::from_id_salt("nw-src").selected_text(cur).width(150.0), |ui| {
                    for (k, l) in SOURCES {
                        ui.selectable_value(&mut g.source, k.to_string(), l);
                    }
                });
                let keys: Vec<&str> = SOURCES.iter().map(|(k, _)| *k).collect();
                if let Some(k) = theme::wheel_pick(ui, &r.response, &keys, &g.source.as_str()) {
                    g.source = k.to_string();
                }
            });
            ui.vertical(|ui| {
                ui.label(RichText::new("Se traduce a").size(theme::fs_sm()).color(theme::muted()));
                let up: Vec<String> = LANGS.iter().map(|l| l.to_uppercase()).collect();
                let items: Vec<_> =
                    LANGS.iter().zip(&up).map(|(l, u)| (Seg::Text(u.as_str()), "Clic: ponerlo o quitarlo", g.langs.iter().any(|x| x == l))).collect();
                if let Some(i) = theme::group(ui, &items) {
                    let l = LANGS[i].to_string();
                    if let Some(at) = g.langs.iter().position(|x| *x == l) {
                        // (one stays: a work is translated to something)
                        if g.langs.len() > 1 {
                            g.langs.remove(at);
                        }
                    } else {
                        g.langs.push(l);
                    }
                    if !g.langs.contains(&g.base) {
                        g.base = g.langs[0].clone();
                    }
                }
            });
        });
        // (the rest has good defaults: folded, for whoever needs it)
        ui.add_space(8.0);
        let more_id = egui::Id::unique("nw-more");
        let more = ui.ctx().data(|d| d.get_temp::<bool>(more_id).unwrap_or(false));
        if theme::Btn::quiet("Más opciones").icon(if more { "chevron-up" } else { "chevron-down" }).size(theme::Size::Sm).show(ui).clicked() {
            ui.ctx().data_mut(|d| d.insert_temp(more_id, !more));
        }
        if more {
            ui.add_space(4.0);
            if g.langs.len() > 1 {
                ui.label(RichText::new("Se traduce primero a").size(theme::fs_sm()).color(theme::muted()))
                    .on_hover_text("Los otros idiomas se traducen desde este");
                let up: Vec<String> = g.langs.iter().map(|l| l.to_uppercase()).collect();
                let items: Vec<_> = g.langs.iter().zip(&up).map(|(l, u)| (Seg::Text(u.as_str()), "", g.base == *l)).collect();
                if let Some(i) = theme::group(ui, &items) {
                    g.base = g.langs[i].clone();
                }
                ui.add_space(8.0);
            }
            ui.label(RichText::new("Páginas").size(theme::fs_sm()).color(theme::muted()));
            let c = g.color;
            match theme::group(
                ui,
                &[
                    (Seg::Text("Detectar"), "Capikoma mira cada página", c.is_none()),
                    (Seg::Text("A color"), "", c == Some(true)),
                    (Seg::Text("Blanco y negro"), "", c == Some(false)),
                ],
            ) {
                Some(0) => g.color = None,
                Some(1) => g.color = Some(true),
                Some(2) => g.color = Some(false),
                _ => {}
            }
            // (what it upscales: decided with the work, so nobody working on it has to guess)
            ui.add_space(8.0);
            ui.label(RichText::new("Escalado").size(theme::fs_sm()).color(theme::muted()))
                .on_hover_text("Qué se escala con IA en sus páginas. Después se cambia en Configuración de la obra");
            {
                use crate::api::EscaladoOf;
                let e = g.escalado;
                ui.horizontal(|ui| {
                    let items = [
                        (Seg::Text("No se escala"), "Las páginas se quedan al tamaño de la raw", e == EscaladoOf::No),
                        (Seg::Text("La raw, antes de limpiar"), "Se escala en Base; cada página que llega se pone en cola", e == EscaladoOf::Raw),
                        (Seg::Text("La limpia, después de limpiar"), "Se escala en Limpieza, con la página limpia", e == EscaladoOf::Clean),
                    ];
                    if let Some(i) = theme::group(ui, &items) {
                        g.escalado = [EscaladoOf::No, EscaladoOf::Raw, EscaladoOf::Clean][i];
                    }
                    if g.escalado != EscaladoOf::No {
                        ui.add_space(8.0);
                        if let Some(i) = theme::group(
                            ui,
                            &[(Seg::Text("2x"), "Dos veces más grande", g.scale == 2), (Seg::Text("4x"), "Cuatro veces más grande", g.scale == 4)],
                        ) {
                            g.scale = [2, 4][i];
                        }
                    }
                });
                let what = match g.escalado {
                    EscaladoOf::No => "Las páginas se quedan al tamaño de la raw. Nadie puede escalarlas.".to_string(),
                    EscaladoOf::Raw => format!("Cada página que llega se pone en cola para escalarse {}x en una PC del estudio.", g.scale),
                    EscaladoOf::Clean => format!("Cada página se escala {}x en Limpieza, cuando está limpia.", g.scale),
                };
                ui.label(RichText::new(what).size(theme::fs_sm()).color(theme::muted()));
            }
            // (its tags can be another work's: the same fonts and looks from the first page)
            let works: Vec<(String, String)> =
                app.state.home_works().iter().map(|w| (w.id.clone(), w.title.clone().filter(|t| !t.is_empty()).unwrap_or_else(|| w.id.clone()))).collect();
            if !works.is_empty() {
                ui.add_space(8.0);
                ui.label(RichText::new("Etiquetas y fuentes").size(theme::fs_sm()).color(theme::muted()));
                let shown = g
                    .tags_from
                    .as_ref()
                    .and_then(|id| works.iter().find(|(w, _)| w == id))
                    .map_or_else(|| "Las de una obra nueva".to_string(), |(_, t)| format!("Las de {t}"));
                theme::combo(ui, egui::ComboBox::from_id_salt("nw-tags").selected_text(shown).width(320.0), |ui| {
                    ui.selectable_value(&mut g.tags_from, None, "Las de una obra nueva");
                    for (id, t) in &works {
                        ui.selectable_value(&mut g.tags_from, Some(id.clone()), format!("Las de {t}"));
                    }
                });
            }
        }
        ui.add_space(8.0);
        plan_line(ui, &g);
        error(ui, if name_err.is_empty() { &g.err } else { "" });
        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        (ok, cancel) = buttons(ui, "Crear", g.busy, false, enter);
    } else {
        let lead = if g.adding {
            format!("A {}: las imágenes sueltas son un capítulo; cada carpeta con imágenes, y cada ZIP o CBZ, otro.", g.name)
        } else {
            format!("La obra «{}» está creada. Añade sus raws: las imágenes sueltas son un capítulo; cada carpeta con imágenes, y cada ZIP o CBZ, otro.", g.name)
        };
        ui.label(RichText::new(lead).size(theme::fs_md()));
        ui.add_space(10.0);
        if g.upload.is_none() {
            let mut items = vec![theme::Btn::secondary("Elegir archivos").icon("file-up").tip("Imágenes JPG, PNG o WebP, o un ZIP o CBZ por capítulo")];
            if platform::PICKS_FOLDERS {
                items.push(
                    theme::Btn::secondary("Elegir carpeta").icon("folder-plus").tip("Cada carpeta con imágenes, y cada ZIP o CBZ dentro, es un capítulo"),
                );
            }
            ui.horizontal(|ui| {
                match theme::buttons(ui, items) {
                    Some(0) => cmds.extend(app.state.pick(false)),
                    Some(1) => cmds.extend(app.state.pick(true)),
                    _ => {}
                }
                if g.picking {
                    ui.add(egui::Spinner::new().size(16.0).color(theme::muted()));
                    ui.label(RichText::new("Leyendo los archivos").size(theme::fs_sm()).color(theme::muted()));
                }
            });
        }
        ui.add_space(8.0);
        if !g.plan.is_empty() {
            ui.label(RichText::new(plan_words(&g)).size(theme::fs_md()));
            ui.add_space(4.0);
            // (each chapter's name is edited in place; one the work has says what to do with it)
            let mut edits: Vec<(usize, Option<String>, Option<library::Existing>)> = vec![];
            let locked = g.upload.is_some();
            egui::ScrollArea::vertical().max_height(200.0).show(ui, |ui| {
                for (i, c) in g.plan.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.add(theme::icon("folder", 14.0, theme::muted()));
                        let mut name = c.name.clone();
                        let r = ui.add_enabled(
                            !locked,
                            egui::TextEdit::singleline(&mut name)
                                .desired_width(170.0)
                                .font(egui::FontId::proportional(theme::fs_md()))
                                .id_salt(("plan-name", i)),
                        );
                        if r.changed() {
                            edits.push((i, Some(name), None));
                        }
                        r.on_hover_text("El nombre del capítulo (con «/» queda dentro de carpetas)");
                        let first = c.pages.first().map(|p| p.1.as_str()).unwrap_or("");
                        let last = c.pages.last().map(|p| p.1.as_str()).unwrap_or("");
                        // (a long file name keeps its start: the row stays inside the window, the whole names on hover)
                        let short =
                            |n: &str| if n.chars().count() > 30 { format!("{}…", n.chars().take(29).collect::<String>().trim_end()) } else { n.to_string() };
                        let range = if first == last { short(first) } else { format!("{} a {}", short(first), short(last)) };
                        let whole = if first == last { first.to_string() } else { format!("{first} a {last}") };
                        ui.label(
                            RichText::new(format!("{}, {range}", library::plural(c.pages.len(), "página", "páginas")))
                                .size(theme::fs_sm())
                                .color(theme::muted()),
                        )
                        .on_hover_text(whole);
                        if c.exists {
                            ui.add_enabled_ui(!locked, |ui| {
                                let r = theme::combo(
                                    ui,
                                    egui::ComboBox::from_id_salt(("plan-mode", i))
                                        .selected_text(RichText::new(format!("Ya existe: {}", c.mode.es().to_lowercase())).size(theme::fs_sm())),
                                    |ui| {
                                        for m in library::Existing::ALL {
                                            if ui.selectable_label(c.mode == m, m.es()).clicked() {
                                                edits.push((i, None, Some(m)));
                                            }
                                        }
                                    },
                                )
                                .response
                                .on_hover_text("La obra ya tiene este capítulo: qué hacer con él");
                                if let Some(m) = theme::wheel_pick(ui, &r, &library::Existing::ALL, &c.mode) {
                                    edits.push((i, None, Some(m)));
                                }
                            });
                        }
                    });
                }
            });
            for (i, to, m) in edits {
                app.state.edit_plan(i, to.as_deref(), m);
            }
        }
        if !g.ignored.is_empty() {
            ui.add_space(4.0);
            let n = g.ignored.len();
            egui::CollapsingHeader::new(
                RichText::new(format!("{} que no se {}", library::plural(n, "archivo", "archivos"), if n == 1 { "sube" } else { "suben" }))
                    .size(theme::fs_sm())
                    .color(theme::muted()),
            )
            .id_salt("nw-ignored")
            .show(ui, |ui| {
                egui::ScrollArea::vertical().id_salt("nw-ignored-list").max_height(110.0).show(ui, |ui| {
                    for why in g.ignored.iter().take(200) {
                        ui.label(RichText::new(why).size(theme::fs_sm()).color(theme::muted()));
                    }
                    if n > 200 {
                        ui.label(RichText::new(format!("y {} más", n - 200)).size(theme::fs_sm()).color(theme::muted()));
                    }
                });
            });
        }
        if let Some(u) = &g.upload {
            ui.add_space(8.0);
            let frac = if u.total == 0 { 1.0 } else { (u.done + u.failed) as f32 / u.total as f32 };
            ui.label(RichText::new(format!("Subiendo {} de {}", u.done + u.failed, u.total)).size(theme::fs_sm()).color(theme::muted()));
            let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 6.0), egui::Sense::hover());
            ui.painter().rect_filled(rect, egui::CornerRadius::same(3), theme::panel2());
            ui.painter().rect_filled(
                egui::Rect::from_min_size(rect.min, Vec2::new(rect.width() * frac, 6.0)),
                egui::CornerRadius::same(3),
                theme::accent_fill(),
            );
            if u.failed > 0 {
                ui.label(RichText::new(format!("{} sin subir", library::plural(u.failed, "página", "páginas"))).size(theme::fs_sm()).color(theme::err()));
            }
            ui.ctx().request_repaint_after(web_time::Duration::from_millis(200));
        }
        error(ui, &g.err);
        (ok, cancel) = buttons(ui, "Subir", g.upload.is_some() || g.picking, false, false);
    }
    if let Some(Dialog::NewWork(cur)) = &mut app.state.dialog {
        // (only what the form edits: answers that arrived this frame stay)
        cur.name = g.name;
        cur.source = g.source;
        cur.base = g.base;
        cur.langs = g.langs;
        cur.color = g.color;
        cur.tags_from = g.tags_from;
        cur.escalado = g.escalado;
        cur.scale = g.scale;
    }
    (ok, cancel, cmds)
}
