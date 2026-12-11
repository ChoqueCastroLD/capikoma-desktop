//! The library: the works as covers or as a list (filtered, sorted, how far each is), opened with a click, Enter or
//! their menu; the archived works (owners) brought back from Archivadas; a work's screen, its title and progress over
//! its chapters and folders (searched, Por hacer, dragged between folders); a chapter's screen, its progress, Seguir en
//! una página and the next chapter over its pages as thumbnails (opened, dragged to reorder, removed with Deshacer).

use eframe::egui::{self, RichText, Vec2};

use crate::api;
use crate::app::{CapikomaApp, Tex};
use crate::library::{self, Key, Node, Sort, Stages};
use crate::organize::{PageDrag, RowDrag};
use crate::state::{Cmd, CtxMenu, Keys, Load, Target};
use crate::theme::{self, Seg};

/// The preview widths the server keeps ready (images.rs THUMBS): a cover at 320, a page thumbnail at 160.
const THUMB_W: u32 = 160;

pub fn draw(app: &mut CapikomaApp, ui: &mut egui::Ui) -> Vec<Cmd> {
    match (app.state.nav.work.clone(), app.state.nav.chapter.clone()) {
        (None, _) => works(app, ui),
        (Some(w), None) => work(app, ui, &w),
        (Some(w), Some(ch)) => chapter(app, ui, &w, &ch),
    }
}

/// Shift+F10 or the Menu key: the menu of what the keyboard is on.
pub fn asks_menu(ui: &egui::Ui) -> bool {
    asks_menu_on(ui.ctx())
}

pub fn asks_menu_on(ctx: &egui::Context) -> bool {
    ctx.input(|i| (i.modifiers.shift && i.key_pressed(egui::Key::F10)) || i.key_pressed(egui::Key::Menu))
}

/// The arrow pressed, if any.
fn arrow(ui: &egui::Ui) -> Option<Key> {
    ui.input(|i| {
        [(egui::Key::ArrowUp, Key::Up), (egui::Key::ArrowDown, Key::Down), (egui::Key::ArrowLeft, Key::Left), (egui::Key::ArrowRight, Key::Right)]
            .into_iter()
            .find(|(k, _)| i.key_pressed(*k) && !i.modifiers.command)
            .map(|(_, d)| d)
    })
}

/// A small ⋯ over a card or a row, for the mouse (the keyboard has Shift+F10): not a Tab stop. Whether it was clicked.
fn more(ui: &mut egui::Ui, id: egui::Id, center: egui::Pos2, tip: &str, on: bool) -> bool {
    let rect = egui::Rect::from_center_size(center, Vec2::splat(24.0));
    let r = ui.interact(rect, id, egui::Sense::CLICK);
    if r.hovered() {
        ui.painter().rect_filled(rect, egui::CornerRadius::same(theme::radius().saturating_sub(2)), theme::raise2());
    }
    let tint = if r.hovered() || on { theme::text() } else { theme::muted() };
    theme::icon("ellipsis", 16.0, tint).paint_at(ui, egui::Rect::from_center_size(center, Vec2::splat(16.0)));
    r.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// The field the home and a work's list filter with: its frame, the field and whether it holds the keyboard.
fn search_field(ui: &mut egui::Ui, text: &mut String, salt: &str, hint: &str) -> egui::Response {
    let filter = egui::Frame::new()
        .fill(theme::panel2())
        .stroke(egui::Stroke::new(1.0, theme::line2()))
        .corner_radius(egui::CornerRadius::same(theme::radius()))
        .inner_margin(egui::Margin::symmetric(8, 3))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.spacing_mut().interact_size.y = 24.0;
            ui.add(theme::icon("search", 14.0, theme::muted()));
            ui.add(
                egui::TextEdit::singleline(text)
                    .id_salt(salt)
                    .hint_text(RichText::new(hint).color(theme::muted()))
                    .frame(egui::Frame::NONE)
                    .align(egui::Align2::LEFT_CENTER)
                    .min_size(Vec2::new(200.0, 20.0))
                    .desired_width(200.0),
            )
        });
    theme::field_ring(ui, filter.response.rect, filter.inner.has_focus());
    filter.inner
}

/// A picture of the server's in `rect`, fitted, with a quiet placeholder while it comes.
fn picture(app: &mut CapikomaApp, ui: &mut egui::Ui, url: &str, rect: egui::Rect) {
    if !ui.is_rect_visible(rect) {
        return;
    }
    let ctx = ui.ctx().clone();
    match app.images.get(&app.client, &ctx, url) {
        Tex::Ready(t) => {
            let size = t.size_vec2();
            let fit = (rect.width() / size.x).min(rect.height() / size.y);
            let r = egui::Rect::from_center_size(rect.center(), size * fit);
            ui.painter().image(t.id(), r, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
        }
        Tex::Loading => {
            ui.painter().rect_filled(rect, egui::CornerRadius::same(4), theme::panel2());
        }
        Tex::Failed(_) => {
            ui.painter().rect_filled(rect, egui::CornerRadius::same(4), theme::panel2());
            ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, "Sin vista", egui::FontId::proportional(theme::fs_sm()), theme::muted());
        }
    }
}

fn status_text(ui: &mut egui::Ui, text: &str) {
    ui.add_space(40.0);
    ui.vertical_centered(|ui| ui.label(RichText::new(text).color(theme::muted())));
}

/// The widest a guide's lines run.
const GUIDE_W: f32 = 620.0;

/// One step of a guide: its number, what it is, and how it goes.
fn guide_step(ui: &mut egui::Ui, n: usize, title: &str, says: &str) {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let (r, _) = ui.allocate_exact_size(Vec2::new(26.0, theme::fs_md() + 6.0), egui::Sense::hover());
        ui.painter().text(r.left_center(), egui::Align2::LEFT_CENTER, n.to_string(), theme::semi(theme::fs_md()), theme::muted());
        ui.vertical(|ui| {
            ui.set_max_width(GUIDE_W - 26.0);
            ui.label(RichText::new(title).font(theme::semi(theme::fs_md())));
            ui.add(egui::Label::new(RichText::new(says).size(theme::fs_md()).color(theme::muted())).wrap());
        });
    });
    ui.add_space(12.0);
}

/// A scan with no work yet: what to do first and where each thing is, with the first step's button.
fn first_steps(app: &mut CapikomaApp, ui: &mut egui::Ui) {
    let me = app.state.me.as_ref();
    let scan = me.and_then(|m| m.current_scan()).cloned();
    let title = match scan.as_ref().filter(|s| !s.nombre.is_empty()) {
        Some(s) => format!("{} todavía no tiene obras", s.nombre),
        None => "Todavía no hay obras".to_string(),
    };
    // (who pays: the one who may spend is told how to top up; the rest, who to ask)
    let paid = match scan.as_ref() {
        // (a Group: its balance is topped up by Capikoma's operators, no Capibara behind it)
        Some(s) if s.grupo => {
            "Traducir con IA, Capibot y el Relleno generativo se cobran al saldo de Capikoma del grupo, que está arriba junto a su nombre. Por ahora lo recargan a mano los operadores de Capikoma. Sin saldo, todo lo manual y tu propio agente siguen funcionando."
        }
        Some(s) if s.puede_gastar => {
            "Traducir con IA, Capibot y el Relleno generativo se cobran al saldo de Capikoma del scan, que está arriba junto a su nombre. Se recarga desde las ganancias del scan en Capibara Traductor, con Recargar en ese mismo menú. Sin saldo, todo lo manual y tu propio agente siguen funcionando."
        }
        Some(_) => {
            "Traducir con IA, Capibot y el Relleno generativo se cobran al saldo de Capikoma del scan. Tu cuenta no puede gastarlo: el dueño del scan te da ese permiso en Capibara Traductor. Todo lo manual y tu propio agente funcionan sin él."
        }
        None => {
            "Traducir con IA, Capibot y el Relleno generativo se cobran al saldo de Capikoma del scan de cada obra. Todo lo manual y los agentes de afuera funcionan sin saldo."
        }
    };
    egui::ScrollArea::vertical().id_salt("first-steps").auto_shrink(false).show(ui, |ui| {
        egui::Frame::new().inner_margin(egui::Margin { left: 28, right: 28, top: 22, bottom: 28 }).show(ui, |ui| {
            ui.set_max_width(GUIDE_W);
            ui.label(RichText::new(title).font(theme::semi(theme::fs_xl())));
            ui.add_space(4.0);
            ui.add(egui::Label::new(RichText::new("Así se hace un capítulo en Capikoma.").color(theme::muted())).wrap());
            ui.add_space(18.0);
            guide_step(ui, 1, "Crea la obra", "Con su nombre, el idioma de la raw y los idiomas a los que traduces.");
            guide_step(ui, 2, "Añade un capítulo", "Dentro de la obra, suelta en la ventana las imágenes, una carpeta o un ZIP, o usa Añadir capítulo. Las páginas llegan al tamaño de la raw.");
            guide_step(ui, 3, "Trabaja cada página", "Limpieza quita las letras de la raw, Textos pone el guion en los globos y Revisión la aprueba. Manga LaMa limpia en tu PC: se conecta en Configuración, PCs con GPU.");
            guide_step(ui, 4, "O deja que un agente lo haga", "En la pestaña Agente de una página, Usar Capibot limpia y letrea el capítulo en el servidor, y Conectar un agente le da el trabajo al tuyo. Sus permisos están en Configuración, API para agentes.");
            guide_step(ui, 5, if scan.as_ref().is_some_and(|s| s.grupo) { "La IA de pago usa el saldo del grupo" } else { "La IA de pago usa el saldo del scan" }, paid);
            ui.add_space(4.0);
            if theme::Btn::primary("Crear la primera obra").icon("plus").size(theme::Size::Lg).show(ui).clicked() {
                app.state.new_work();
            }
        });
    });
}

/// What couldn't load, why, and Reintentar (which asks the server again and reloads what is on screen).
fn failed(s: &mut crate::state::State, ui: &mut egui::Ui, what: &str, why: &str) -> Vec<Cmd> {
    let mut cmds = vec![];
    ui.add_space(40.0);
    ui.vertical_centered(|ui| {
        ui.label(RichText::new(what).font(theme::semi(theme::fs_md())));
        ui.label(RichText::new(why).size(theme::fs_sm()).color(theme::muted()));
        ui.add_space(10.0);
        if theme::Btn::secondary("Reintentar").icon("refresh-cw").loading(s.offline.as_ref().is_some_and(|o| o.retrying)).show(ui).clicked() {
            cmds = s.retry_all();
        }
    });
    cmds
}

fn works(app: &mut CapikomaApp, ui: &mut egui::Ui) -> Vec<Cmd> {
    let mut cmds = vec![];
    egui::Frame::new().inner_margin(egui::Margin { left: 28, right: 28, top: 18, bottom: 0 }).show(ui, |ui| {
        // (works still on the official server: the notice first; on the PC, where they live)
        let w = ui.available_width().min(720.0);
        if app.state.pc_offer && !app.state.on_pc {
            cmds.extend(super::to_pc::card(app, ui, w));
            ui.add_space(14.0);
        }
        cmds.extend(toolbar(app, ui));
        super::to_pc::here_line(app, ui);
    });
    ui.add_space(10.0);
    if app.state.home.archived {
        cmds.extend(archived(app, ui));
        return cmds;
    }
    let list: Vec<api::Work> = match &app.state.works {
        Load::Ready(_) => app.state.home_works().into_iter().cloned().collect(),
        Load::Failed(e) => {
            let e = e.clone();
            cmds.extend(failed(&mut app.state, ui, "No se pudo cargar la biblioteca.", &e));
            return cmds;
        }
        _ => {
            status_text(ui, "Cargando la biblioteca");
            return cmds;
        }
    };
    if list.is_empty() {
        if app.state.works.ready().is_none_or(|w| w.is_empty()) {
            first_steps(app, ui);
        } else {
            status_text(ui, "Ninguna obra coincide.");
        }
        return cmds;
    }
    let grid = app.state.prefs.grid;
    egui::ScrollArea::vertical().id_salt("home").auto_shrink(false).show(ui, |ui| {
        egui::Frame::new().inner_margin(egui::Margin { left: 28, right: 28, top: 6, bottom: 28 }).show(ui, |ui| {
            let per_row = if grid { grid_cols(ui.available_width()) } else { 1 };
            // the arrows move between the works, Enter opens, Shift+F10 its menu
            if app.state.home.keys == Keys::Works && super::sidebar::keys_free(app, ui) {
                let k = arrow(ui);
                if let Some(k) = k {
                    let k = if grid {
                        k
                    } else {
                        match k {
                            Key::Left => Key::Up,
                            Key::Right => Key::Down,
                            k => k,
                        }
                    };
                    app.state.home.focus = library::step_focus(app.state.home.focus, list.len(), per_row, k).or(app.state.home.focus);
                }
                ui.ctx().data_mut(|d| d.insert_temp(works_follow(), k.is_some() || d.get_temp(works_follow()).unwrap_or(false)));
                if let Some(i) = app.state.home.focus.filter(|i| *i < list.len()) {
                    // (with the row holding the keyboard, Enter is its click)
                    if ui.memory(|m| m.focused().is_none()) && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        cmds.extend(app.state.open_work(&list[i].id));
                    }
                    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        app.state.home.focus = None;
                    }
                }
            }
            if grid { cards(app, ui, &list, per_row, &mut cmds) } else { rows(app, ui, &list, &mut cmds) }
        });
    });
    cmds
}

/// The arrows just moved the current work: its row takes the keyboard's focus this frame.
fn works_follow() -> egui::Id {
    egui::Id::unique("works-follow")
}

/// The works are one stop for Tab: the current one's row (else the first) takes the focus, the arrows stay with the list.
fn work_keys(app: &mut CapikomaApp, ui: &egui::Ui, r: &egui::Response, i: usize) {
    let follow = app.state.home.focus == Some(i) && ui.ctx().data_mut(|d| d.remove_temp::<bool>(works_follow())).unwrap_or(false);
    theme::roving_focus(ui, r, follow);
    if r.gained_focus() {
        app.state.home.keys = Keys::Works;
        app.state.home.focus = Some(i);
    }
    theme::ring(ui, r);
}

/// Covers in columns of at least 150 points (web .wgrid minmax(150px, 1fr)).
const CARD_MIN: f32 = 150.0;
const GAP_X: f32 = 16.0;
const GAP_Y: f32 = 24.0;

fn grid_cols(w: f32) -> usize {
    ((w + GAP_X) / (CARD_MIN + GAP_X)).floor().max(1.0) as usize
}

/// "Obras 9", the filter, Recientes | Nombre, grid | list, Nueva obra.
fn toolbar(app: &mut CapikomaApp, ui: &mut egui::Ui) -> Vec<Cmd> {
    let mut cmds = vec![];
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        ui.label(RichText::new("Obras").font(theme::semi(theme::fs_xl())));
        // (no count until the list is here: not a 0 that isn't true)
        ui.add_space(-8.0);
        let n = app.state.works.ready().map_or(String::new(), |w| w.len().to_string());
        ui.label(RichText::new(n).size(theme::fs_lg()).color(theme::muted()));
        if theme::Btn::icon_only("refresh-cw", "Recargar las obras").size(theme::Size::Sm).show(ui).clicked() {
            cmds.extend(app.state.reload());
        }
        ui.add_space(6.0);
        let r = search_field(ui, &mut app.state.home.q, "home-q", "Filtrar obras");
        if r.changed() {
            app.state.home.focus = None;
        }
        if r.gained_focus() {
            app.state.home.keys = Keys::Works;
        }
        // Esc empties it, Enter opens the first match, the down arrow goes on to the works
        if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            app.state.home.q.clear();
        }
        let first = app.state.home_works().first().map(|w| w.id.clone());
        if r.lost_focus()
            && ui.input(|i| i.key_pressed(egui::Key::Enter))
            && !app.state.home.q.trim().is_empty()
            && let Some(id) = first.as_deref()
        {
            cmds.extend(app.state.open_work(id));
        }
        if r.has_focus() && first.is_some() && ui.input(|i| i.key_pressed(egui::Key::ArrowDown)) {
            r.surrender_focus();
            app.state.home.keys = Keys::Works;
            app.state.home.focus = Some(0);
            ui.ctx().data_mut(|d| d.insert_temp(works_follow(), true));
        }
        let sort = app.state.prefs.sort;
        match theme::group(
            ui,
            &[
                (Seg::Text("Recientes"), "Las que cambiaron hace menos, primero", sort == Sort::Recent),
                (Seg::Text("Nombre"), "Por nombre, de la A a la Z", sort == Sort::Name),
            ],
        ) {
            Some(0) => cmds.extend(app.state.set_sort(Sort::Recent)),
            Some(1) => cmds.extend(app.state.set_sort(Sort::Name)),
            _ => {}
        }
        let grid = app.state.prefs.grid;
        match theme::group(ui, &[(Seg::Icon("layout-grid"), "Ver como portadas", grid), (Seg::Icon("list"), "Ver como lista", !grid)]) {
            Some(0) => cmds.extend(app.state.set_grid(true)),
            Some(1) => cmds.extend(app.state.set_grid(false)),
            _ => {}
        }
        // (owners, with works archived: Obras or Archivadas)
        let n_arch = app.state.archived.as_ref().map_or(0, Vec::len);
        if n_arch > 0 {
            let on = app.state.home.archived;
            let label = format!("Archivadas {n_arch}");
            match theme::group(
                ui,
                &[(Seg::Text("Obras"), "Las obras en curso", !on), (Seg::Text(&label), "Las obras archivadas: nadie las ve en las listas", on)],
            ) {
                Some(0) => cmds.extend(app.state.show_archived(false)),
                Some(1) => cmds.extend(app.state.show_archived(true)),
                _ => {}
            }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if theme::Btn::primary("Nueva obra").icon("plus").tip("Crear una obra nueva").show(ui).clicked() {
                app.state.new_work();
            }
            if theme::Btn::secondary("Importar .koma").icon("upload").tip("Una obra o un capítulo que te pasaron en un archivo .koma: se suma a tus obras, o actualiza la misma obra").show(ui).clicked() {
                cmds.push(Cmd::KomaIn(None));
            }
        });
    });
    cmds
}

/// A work's facts: chapters, percent done, last change; its stages (None while its chapters load).
fn facts_of(app: &CapikomaApp, w: &api::Work) -> (String, Option<String>, String, Option<Stages>) {
    let caps = library::plural(w.chapters, "capítulo", "capítulos");
    let Some(p) = app.state.project(&w.id) else { return (caps, None, String::new(), None) };
    let st = library::work_stages(p);
    let pct = if st.pages > 0 { format!("{}%", st.pct()) } else { "sin páginas".into() };
    (caps, Some(pct), library::ago_es(library::last_change(p), library::now_ms()), Some(st))
}

fn cover_url(app: &CapikomaApp, ui: &egui::Ui, w: &api::Work, css: f32) -> Option<String> {
    let c = w.cover.as_ref()?;
    let (path, q) = api::img_path(&w.id, &c.ch, &c.pg, "raw", theme::thumb_w(ui, css), c.v);
    Some(app.client.url(&path, &q))
}

/// What a click on a work does: open it, or its menu; the keyboard follows the mouse.
fn work_clicks(app: &mut CapikomaApp, r: &egui::Response, i: usize, id: &str, cmds: &mut Vec<Cmd>) {
    if r.clicked() {
        app.state.home.keys = Keys::Works;
        app.state.home.focus = Some(i);
        cmds.extend(app.state.open_work(id));
    }
    if r.secondary_clicked()
        && let Some(pos) = r.interact_pointer_pos()
    {
        app.state.home.keys = Keys::Works;
        app.state.home.focus = Some(i);
        app.state.menu = Some(CtxMenu { target: Target::Work(id.to_string()), at: (pos.x, pos.y) });
    }
}

fn cards(app: &mut CapikomaApp, ui: &mut egui::Ui, list: &[api::Work], per_row: usize, cmds: &mut Vec<Cmd>) {
    let w = (ui.available_width() - GAP_X * (per_row - 1) as f32) / per_row as f32;
    let h = w * 1.5;
    let total = h + 64.0;
    let focus = app.state.home.focus.filter(|_| app.state.home.keys == Keys::Works);
    for (ri, row) in list.chunks(per_row).enumerate() {
        let (line, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), total), egui::Sense::hover());
        if !ui.is_rect_visible(line) {
            // (off screen: nothing asked, nothing drawn; clicks can't land there)
            ui.add_space(GAP_Y - ui.spacing().item_spacing.y);
            continue;
        }
        for (ci, work) in row.iter().enumerate() {
            let i = ri * per_row + ci;
            let rect = egui::Rect::from_min_size(line.min + Vec2::new(ci as f32 * (w + GAP_X), 0.0), Vec2::new(w, total));
            let stop = app.state.home.focus == Some(i) || (app.state.home.focus.is_none() && i == 0);
            let r = ui.interact(rect, ui.scope_id().with(("card", &work.id)), theme::roving(stop));
            work_keys(app, ui, &r, i);
            let img = egui::Rect::from_min_size(rect.min, Vec2::new(w, h));
            let menu_on = app.state.menu.as_ref().is_some_and(|m| m.target == Target::Work(work.id.clone()));
            match cover_url(app, ui, work, w) {
                Some(url) => super::sidebar::cover_pic(app, ui, &url, img),
                None => {
                    ui.painter().rect_filled(img, egui::CornerRadius::same(4), theme::panel2());
                    theme::icon("images", 28.0, theme::muted()).paint_at(ui, egui::Rect::from_center_size(img.center(), Vec2::splat(28.0)));
                }
            }
            let p = ui.painter();
            let hot = r.hovered() || menu_on;
            p.rect_stroke(
                img,
                egui::CornerRadius::same(4),
                egui::Stroke::new(1.0, if hot { theme::line2() } else { theme::line() }),
                egui::StrokeKind::Outside,
            );
            if focus == Some(i) && !r.has_focus() {
                p.rect_stroke(img.expand(3.0), egui::CornerRadius::same(6), egui::Stroke::new(1.5, theme::accent()), egui::StrokeKind::Outside);
            } else if hot {
                p.rect_stroke(img.expand(3.0), egui::CornerRadius::same(6), egui::Stroke::new(1.0, theme::line2()), egui::StrokeKind::Outside);
            }
            super::faces::at(app, ui, (&work.id, None, None), egui::pos2(img.right() - 6.0, img.top() + 18.0), 24.0, w - 12.0);
            let (caps, pct, when, st) = facts_of(app, work);
            let p = ui.painter();
            let name_c = if hot { theme::name_hover() } else { theme::text() };
            theme::text_fit(p, img.left_bottom() + Vec2::new(0.0, 10.0), egui::Align2::LEFT_TOP, work.name(), theme::semi(theme::fs_md()), name_c, w - 26.0);
            let y = img.bottom() + 32.0;
            // (the date on the right, the facts in what's left beside it: never run into each other)
            let when_w = if when.is_empty() {
                0.0
            } else {
                p.text(egui::pos2(img.right(), y), egui::Align2::RIGHT_TOP, &when, egui::FontId::proportional(theme::fs_sm()), theme::muted()).width() + 12.0
            };
            theme::facts_in(p, egui::pos2(img.left(), y), &[caps, pct.unwrap_or_default()], theme::fs_sm(), theme::muted(), w - when_w);
            let bar = egui::Rect::from_min_size(egui::pos2(img.left(), y + 22.0), Vec2::new(w, 4.0));
            theme::stage_bar(p, bar, st.as_ref());
            let tip = match &st {
                Some(st) => format!("Abrir {}\n{}", work.name(), theme::stages_tip(st)),
                None => format!("Abrir {}", work.name()),
            };
            let r = r.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand);
            work_clicks(app, &r, i, &work.id, cmds);
            let dots = egui::pos2(img.right() - 10.0, img.bottom() + 18.0);
            if more(ui, r.id.with("more"), dots, "Acciones de la obra", menu_on) {
                app.state.menu = Some(CtxMenu { target: Target::Work(work.id.clone()), at: (dots.x - 200.0, dots.y + 14.0) });
            }
            if focus == Some(i) && ui.input(|i| i.key_pressed(egui::Key::ArrowDown) || i.key_pressed(egui::Key::ArrowUp)) {
                ui.scroll_to_rect(rect, None);
            }
            if focus == Some(i) && asks_menu(ui) {
                app.state.menu = Some(CtxMenu { target: Target::Work(work.id.clone()), at: (img.left() + 12.0, img.top() + 24.0) });
            }
        }
        ui.add_space(GAP_Y - ui.spacing().item_spacing.y);
    }
}

/// The list: one row a work, its facts in columns under a header.
fn rows(app: &mut CapikomaApp, ui: &mut egui::Ui, list: &[api::Work], cmds: &mut Vec<Cmd>) {
    let width = ui.available_width();
    // columns: the work, chapters, progress, last change
    let cols = [0.0, (width * 0.46).max(260.0), (width * 0.46).max(260.0) + 90.0, width - 150.0];
    let (head, _) = ui.allocate_exact_size(Vec2::new(width, 26.0), egui::Sense::hover());
    let p = ui.painter();
    for (x, t) in cols.iter().zip(["Obra", "Capítulos", "Progreso", "Último cambio"]) {
        p.text(egui::pos2(head.left() + x + 10.0, head.center().y), egui::Align2::LEFT_CENTER, t, theme::semi(theme::fs_sm()), theme::muted());
    }
    p.line_segment([head.left_bottom(), head.right_bottom()], egui::Stroke::new(1.0, theme::line()));
    ui.spacing_mut().item_spacing.y = 0.0;
    let focus = app.state.home.focus.filter(|_| app.state.home.keys == Keys::Works);
    for (i, work) in list.iter().enumerate() {
        let stop = app.state.home.focus == Some(i) || (app.state.home.focus.is_none() && i == 0);
        let (rect, r) = ui.allocate_exact_size(Vec2::new(width, 40.0), theme::roving(stop));
        work_keys(app, ui, &r, i);
        if !ui.is_rect_visible(rect) {
            continue;
        }
        let menu_on = app.state.menu.as_ref().is_some_and(|m| m.target == Target::Work(work.id.clone()));
        let p = ui.painter();
        if r.hovered() || menu_on {
            p.rect_filled(rect, egui::CornerRadius::same(theme::radius().saturating_sub(2)), theme::panel2());
        }
        if focus == Some(i) && !r.has_focus() {
            p.rect_stroke(
                rect.shrink(0.5),
                egui::CornerRadius::same(theme::radius().saturating_sub(2)),
                egui::Stroke::new(1.0, theme::accent()),
                egui::StrokeKind::Inside,
            );
        }
        p.line_segment([rect.left_bottom(), rect.right_bottom()], egui::Stroke::new(1.0, theme::line()));
        let cov = egui::Rect::from_min_size(egui::pos2(rect.left() + 10.0, rect.center().y - 12.0), Vec2::new(16.0, 24.0));
        match cover_url(app, ui, work, 16.0) {
            Some(url) => super::sidebar::cover_pic(app, ui, &url, cov),
            None => theme::icon("book-open", 15.0, theme::muted()).paint_at(ui, cov.expand2(Vec2::new(0.0, -4.5))),
        }
        let (caps, pct, when, st) = facts_of(app, work);
        let p = ui.painter();
        let x = |c: usize| rect.left() + cols[c] + 10.0;
        let hot = r.hovered() || menu_on;
        theme::text_fit(
            p,
            egui::pos2(rect.left() + 36.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            work.name(),
            theme::semi(theme::fs_md()),
            if hot { theme::name_hover() } else { theme::text() },
            cols[1] - 40.0,
        );
        p.text(egui::pos2(x(1), rect.center().y), egui::Align2::LEFT_CENTER, &caps, egui::FontId::proportional(theme::fs_sm()), theme::muted());
        let bar_w = (cols[3] - cols[2] - 70.0).clamp(60.0, 220.0);
        theme::stage_bar(p, egui::Rect::from_min_size(egui::pos2(x(2), rect.center().y - 2.0), Vec2::new(bar_w, 4.0)), st.as_ref());
        if let Some(pct) = &pct {
            p.text(
                egui::pos2(x(2) + bar_w + 10.0, rect.center().y),
                egui::Align2::LEFT_CENTER,
                pct,
                egui::FontId::proportional(theme::fs_sm()),
                theme::muted(),
            );
        }
        p.text(egui::pos2(x(3), rect.center().y), egui::Align2::LEFT_CENTER, &when, egui::FontId::proportional(theme::fs_sm()), theme::muted());
        let tip = match &st {
            Some(st) => format!("Abrir {}\n{}", work.name(), theme::stages_tip(st)),
            None => format!("Abrir {}", work.name()),
        };
        let r = r.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand);
        work_clicks(app, &r, i, &work.id, cmds);
        // (at the end of the work's name column)
        super::faces::at(app, ui, (&work.id, None, None), egui::pos2(rect.left() + cols[1] - 4.0, rect.center().y), 22.0, FACES_W + 24.0);
        let dots = egui::pos2(rect.right() - 16.0, rect.center().y);
        if more(ui, r.id.with("more"), dots, "Acciones de la obra", menu_on) {
            app.state.menu = Some(CtxMenu { target: Target::Work(work.id.clone()), at: (dots.x - 200.0, dots.y + 14.0) });
        }
        if focus == Some(i) && ui.input(|i| i.key_pressed(egui::Key::ArrowDown) || i.key_pressed(egui::Key::ArrowUp)) {
            ui.scroll_to_rect(rect, None);
        }
        if focus == Some(i) && asks_menu(ui) {
            app.state.menu = Some(CtxMenu { target: Target::Work(work.id.clone()), at: (rect.left() + 40.0, rect.bottom()) });
        }
    }
}

/// The archived works, one row each, with Recuperar and Eliminar.
fn archived(app: &mut CapikomaApp, ui: &mut egui::Ui) -> Vec<Cmd> {
    let mut cmds = vec![];
    let list = app.state.archived.clone().unwrap_or_default();
    egui::ScrollArea::vertical().id_salt("archived").auto_shrink(false).show(ui, |ui| {
        egui::Frame::new().inner_margin(egui::Margin { left: 28, right: 28, top: 6, bottom: 28 }).show(ui, |ui| {
            ui.label(
                RichText::new("Nadie las ve en las listas. Sus archivos se guardan tal cual: Recuperar las vuelve a las obras.")
                    .size(theme::fs_sm())
                    .color(theme::muted()),
            );
            ui.add_space(8.0);
            let width = ui.available_width();
            ui.spacing_mut().item_spacing.y = 0.0;
            for a in &list {
                let (rect, r) = ui.allocate_exact_size(Vec2::new(width, 44.0), egui::Sense::hover());
                let p = ui.painter();
                if r.hovered() {
                    p.rect_filled(rect, egui::CornerRadius::same(theme::radius().saturating_sub(2)), theme::panel2());
                }
                p.line_segment([rect.left_bottom(), rect.right_bottom()], egui::Stroke::new(1.0, theme::line()));
                theme::icon("archive", 15.0, theme::muted())
                    .paint_at(ui, egui::Rect::from_center_size(egui::pos2(rect.left() + 18.0, rect.center().y), Vec2::splat(15.0)));
                let p = ui.painter();
                theme::text_fit(
                    p,
                    egui::pos2(rect.left() + 36.0, rect.center().y),
                    egui::Align2::LEFT_CENTER,
                    a.name(),
                    theme::semi(theme::fs_md()),
                    theme::text(),
                    width * 0.5,
                );
                let busy = app.state.busy_on(&a.id, None);
                let mut row =
                    ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(Vec2::new(8.0, 0.0))).layout(egui::Layout::right_to_left(egui::Align::Center)));
                match theme::buttons(
                    &mut row,
                    vec![
                        theme::Btn::secondary("Recuperar").icon("archive-restore").tip("Volver a las obras"),
                        theme::Btn::danger("Eliminar").icon("trash-2").tip("Eliminar la obra para siempre: pide confirmación"),
                    ],
                ) {
                    Some(0) if busy.is_none() => cmds.extend(app.state.archive(&a.id, false)),
                    Some(1) if busy.is_none() => app.state.ask_delete(&a.id, None),
                    Some(_) => app.state.toast(busy.unwrap_or_default(), true),
                    None => {}
                }
            }
            if list.is_empty() {
                status_text(ui, "No hay obras archivadas.");
            }
        });
    });
    cmds
}

pub fn ellipsize(s: &str, n: usize) -> String {
    if s.chars().count() <= n { s.to_string() } else { format!("{}…", s.chars().take(n - 1).collect::<String>().trim_end()) }
}

/// A place's progress under its title: its bar, the percent and the pages.
fn progress_line(ui: &mut egui::Ui, st: &Stages, words: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        let (bar, r) = ui.allocate_exact_size(Vec2::new(240.0, 16.0), egui::Sense::hover());
        theme::stage_bar(ui.painter(), egui::Rect::from_center_size(bar.center(), Vec2::new(240.0, 4.0)), Some(st));
        r.on_hover_text(theme::stages_tip(st));
        ui.label(RichText::new(words).size(theme::fs_sm()).color(theme::muted()));
    });
}

const ROW_H: f32 = 40.0;

/// A work's screen: its title and progress, the search and Por hacer, its chapters and folders.
fn work(app: &mut CapikomaApp, ui: &mut egui::Ui, w: &str) -> Vec<Cmd> {
    let mut cmds = vec![];
    app.state.shelf_for(w);
    let p = match &app.state.nav.project {
        Load::Ready(p) => p.clone(),
        Load::Failed(e) => {
            let e = e.clone();
            return failed(&mut app.state, ui, "No se pudo cargar la obra.", &e);
        }
        _ => {
            status_text(ui, "Cargando la obra");
            return cmds;
        }
    };
    let st = library::work_stages(&p);
    egui::Frame::new().inner_margin(egui::Margin { left: 28, right: 28, top: 18, bottom: 0 }).show(ui, |ui| {
        ui.horizontal(|ui| {
            let right = 300.0;
            let name = app.state.title(w);
            let max = (ui.available_width() - right).max(120.0);
            ui.allocate_ui(Vec2::new(max, 30.0), |ui| {
                ui.add(egui::Label::new(RichText::new(&name).font(theme::semi(theme::fs_xl()))).truncate());
            });
            theme::at_right(ui, "work-head", |ui| {
                let mut more_at = None;
                ui.spacing_mut().item_spacing.x = 8.0;
                if theme::Btn::secondary("Configuración de la obra").icon("settings").tip("Reglas, ajustes y fuentes de esta obra").show(ui).clicked() {
                    let server = app.client.base().to_string();
                    cmds.extend(app.state.open_work_config(&server, w, None));
                }
                match theme::buttons(
                    ui,
                    vec![
                        theme::Btn::icon_only("refresh-cw", "Recargar los capítulos y carpetas"),
                        theme::Btn::icon_only("folder-plus", "Nueva carpeta para poner capítulos (por ejemplo vol2)"),
                        theme::Btn::icon_only("ellipsis", "Más acciones de la obra"),
                    ],
                ) {
                    Some(0) => cmds.extend(app.state.reload()),
                    Some(1) => app.state.ask_folder(w, ""),
                    Some(_) => more_at = Some(ui.min_rect().right_bottom()),
                    None => {}
                }
                // (an empty work has its one big button below, with what to drop: not two of the same)
                let empty = p.chapters.is_empty() && p.folders.is_empty();
                if !empty
                    && theme::Btn::primary("Añadir capítulo")
                    .icon("plus")
                    .tip("Un capítulo nuevo: sus imágenes, una carpeta (cada carpeta con imágenes es un capítulo) o un ZIP o CBZ. También puedes soltarlos en la ventana")
                    .show(ui)
                    .clicked()
                {
                    cmds.extend(app.state.add_chapter(w));
                }
                if let Some(at) = more_at {
                    app.state.menu = Some(CtxMenu { target: Target::Work(w.to_string()), at: (at.x - 220.0, at.y + 4.0) });
                }
            });
        });
        if st.pages > 0 {
            progress_line(ui, &st, &st.line());
        }
        ui.add_space(10.0);
        if !p.chapters.is_empty() {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                let sh = &mut app.state.shelf;
                let r = search_field(ui, &mut sh.q, "chapters-q", "Filtrar capítulos");
                if r.changed() {
                    sh.row = None;
                }
                if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    sh.q.clear();
                }
                let (hits, _) = library::chapter_rows(&p, sh.todo, &sh.q, |_| false);
                let first = hits.iter().find_map(|n| if let Node::Chapter(c) = n { Some(c.clone()) } else { None });
                if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !sh.q.trim().is_empty() && let Some(c) = first {
                    cmds.extend(app.state.go(w, &c, ""));
                }
                let sh = &mut app.state.shelf;
                if r.has_focus() && ui.input(|i| i.key_pressed(egui::Key::ArrowDown)) {
                    r.surrender_focus();
                    sh.row = Some(0);
                    app.state.home.keys = Keys::Chapters;
                    ui.ctx().data_mut(|d| d.insert_temp(list_follow(), true));
                }
                let sh = &mut app.state.shelf;
                if let Some(i) = theme::group(ui, &[(Seg::Text("Todos"), "Todos los capítulos, en sus carpetas", !sh.todo), (Seg::Text("Por hacer"), "Los que tienen páginas sin aprobar", sh.todo)]) {
                    sh.todo = i == 1;
                    sh.row = None;
                }
            });
        }
    });
    ui.add_space(8.0);
    if p.chapters.is_empty() && p.folders.is_empty() {
        egui::Frame::new().inner_margin(egui::Margin { left: 28, right: 28, top: 22, bottom: 28 }).show(ui, |ui| {
            ui.set_max_width(GUIDE_W);
            ui.label(RichText::new("Esta obra todavía no tiene capítulos").font(theme::semi(theme::fs_lg())));
            ui.add_space(4.0);
            ui.add(egui::Label::new(RichText::new("Suelta en la ventana las imágenes de un capítulo, una carpeta (cada carpeta con imágenes es un capítulo) o un ZIP o CBZ. Valen JPG, PNG y WebP, de hasta 100 MB cada una, y llegan al tamaño de la raw: nada se escala sin que lo pidas.").color(theme::muted())).wrap());
            ui.add_space(14.0);
            if theme::Btn::primary("Añadir el primer capítulo").icon("plus").tip("Elegir sus imágenes, una carpeta o un ZIP o CBZ").show(ui).clicked() {
                cmds.extend(app.state.add_chapter(w));
            }
        });
        return cmds;
    }
    let (rows, flat) = library::chapter_rows(&p, app.state.shelf.todo, &app.state.shelf.q, |f| app.state.folder_shut(w, f));
    if rows.is_empty() {
        status_text(ui, "Ningún capítulo coincide.");
        return cmds;
    }
    let (viewport_hit, pointer) = (ui.max_rect(), ui.ctx().pointer_latest_pos());
    egui::ScrollArea::vertical().id_salt(("chapters", w)).auto_shrink(false).show(ui, |ui| {
        egui::Frame::new().inner_margin(egui::Margin { left: 28, right: 28, top: 0, bottom: 28 }).show(ui, |ui| {
            cmds.extend(chapter_list(app, ui, w, &p, &rows, flat, viewport_hit));
        });
    });
    // the row let go: moved; the ghost under the pointer while it is held
    if let Some(d) = app.state.shelf.drag.clone() {
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            app.state.shelf.drag = None;
        } else if ui.input(|i| !i.pointer.any_down()) {
            app.state.shelf.drag = None;
            cmds.extend(app.state.drop_row(w, d));
        } else if let Some(at) = pointer {
            ghost(ui.ctx(), at, if d.folder { "folder" } else { "file-up" }, library::leaf(&d.path));
        }
    }
    cmds
}

/// What is carried, under the pointer.
fn ghost(ctx: &egui::Context, at: egui::Pos2, icon: &str, text: &str) {
    egui::Area::new(egui::Id::unique("carried")).order(egui::Order::Tooltip).fixed_pos(at + Vec2::new(14.0, 10.0)).interactable(false).show(ctx, |ui| {
        egui::Frame::new()
            .fill(theme::raise())
            .stroke(egui::Stroke::new(1.0, theme::line2()))
            .corner_radius(egui::CornerRadius::same(theme::radius()))
            .inner_margin(egui::Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.add(theme::icon(icon, 14.0, theme::muted()));
                    ui.add(egui::Label::new(RichText::new(text).size(theme::fs_md())).extend());
                });
            });
    });
}

/// The arrows just made another row the current one: it takes the keyboard's focus this frame.
fn list_follow() -> egui::Id {
    egui::Id::unique("list-follow")
}

/// The rows of a work's list: one stop for Tab, the arrows walk them; right and left open and shut a folder (left on a
/// chapter goes up to it); Enter opens; Shift+F10 its menu; dragged onto a folder, they move into it.
fn chapter_list(app: &mut CapikomaApp, ui: &mut egui::Ui, w: &str, p: &api::Project, rows: &[Node], flat: bool, list: egui::Rect) -> Vec<Cmd> {
    let mut cmds = vec![];
    let width = ui.available_width();
    ui.spacing_mut().item_spacing.y = 0.0;
    let focus = app.state.shelf.row.filter(|i| *i < rows.len());
    let path_of = |n: &Node| match n {
        Node::Folder(f) => (f.clone(), true),
        Node::Chapter(c) => (c.clone(), false),
    };
    if app.state.home.keys == Keys::Chapters && super::sidebar::keys_free(app, ui) && app.state.shelf.drag.is_none() {
        let k = arrow(ui);
        if k.is_some() {
            ui.ctx().data_mut(|d| d.insert_temp(list_follow(), true));
        }
        match (k, focus) {
            (Some(k @ (Key::Up | Key::Down)), _) | (Some(k), None) => app.state.shelf.row = library::step_focus(focus, rows.len(), 1, k).or(focus),
            (Some(k), Some(i)) => match &rows[i] {
                Node::Folder(f) if app.state.folder_shut(w, f) == (k == Key::Right) => cmds.extend(app.state.toggle_folder(w, f)),
                // (left on what is inside a folder: up to it)
                n if k == Key::Left && !flat => {
                    let d = path_of(n).0.matches('/').count();
                    app.state.shelf.row = rows[..i].iter().rposition(|r| path_of(r).0.matches('/').count() < d && matches!(r, Node::Folder(_))).or(focus);
                }
                _ => {}
            },
            (None, _) => {}
        }
        if let Some(i) = focus {
            if ui.memory(|m| m.focused().is_none()) && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                match &rows[i] {
                    Node::Folder(f) => cmds.extend(app.state.toggle_folder(w, f)),
                    Node::Chapter(c) => cmds.extend(app.state.go(w, c, "")),
                }
            }
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                app.state.shelf.row = None;
            }
        }
    }
    let focus = app.state.shelf.row.filter(|i| *i < rows.len());
    let held = app.state.shelf.drag.clone();
    let pointer = ui.ctx().pointer_latest_pos();
    let mut into = held.as_ref().and(pointer.filter(|p| list.contains(*p))).map(|_| String::new());
    // (the folder under the pointer: a row's own, or its folder's)
    let target = |i: usize, rect: egui::Rect| {
        pointer.is_some_and(|p| rect.contains(p)).then(|| match &rows[i] {
            Node::Folder(f) => f.clone(),
            Node::Chapter(c) => library::parent(c).to_string(),
        })
    };
    let was_into = held.as_ref().and_then(|d| d.into.clone().filter(|f| library::drop_to(&d.path, d.folder, f).is_some()));
    for (i, node) in rows.iter().enumerate() {
        let (path, folder) = path_of(node);
        let stop = focus == Some(i) || (focus.is_none() && i == 0);
        let sense = if flat { theme::roving(stop) } else { theme::roving(stop) | egui::Sense::DRAG };
        let (rect, r) = ui.allocate_exact_size(Vec2::new(width, ROW_H), sense);
        let follow = focus == Some(i) && ui.ctx().data_mut(|d| d.remove_temp::<bool>(list_follow())).unwrap_or(false);
        theme::roving_focus(ui, &r, follow);
        if r.gained_focus() {
            app.state.home.keys = Keys::Chapters;
            app.state.shelf.row = Some(i);
        }
        theme::ring(ui, &r);
        if follow {
            ui.scroll_to_rect(rect, None);
        }
        if held.is_some()
            && let Some(f) = target(i, rect)
        {
            into = Some(f);
        }
        let target_of =
            if folder { Target::Folder { work: w.to_string(), path: path.clone() } } else { Target::Chapter { work: w.to_string(), chapter: path.clone() } };
        if r.drag_started() {
            app.state.shelf.drag = Some(RowDrag { path: path.clone(), folder, into: None });
        }
        let menu_on = app.state.menu.as_ref().is_some_and(|m| m.target == target_of);
        if ui.is_rect_visible(rect) {
            let (sum, st) = if folder {
                let inside: Vec<String> = library::chapters_in(&p.chapters, &path).into_iter().cloned().collect();
                let sum = library::sum_of(&p.summary, &inside);
                let st = library::stages(&sum, &p.langs);
                (sum, st)
            } else {
                let sum = p.summary.get(&path).cloned().unwrap_or_default();
                let st = library::stages(&sum, &p.langs);
                (sum, st)
            };
            let dragged = held.as_ref().is_some_and(|d| d.path == path && d.folder == folder);
            let in_target = was_into.as_deref().is_some_and(|f| match node {
                Node::Folder(x) => x == f,
                Node::Chapter(c) => library::parent(c) == f,
            });
            let corner = egui::CornerRadius::same(theme::radius().saturating_sub(2));
            let pa = ui.painter();
            if in_target {
                pa.rect_filled(rect, corner, theme::accent().gamma_multiply(0.12));
            } else if held.is_none() && (r.hovered() || menu_on) {
                pa.rect_filled(rect, corner, theme::panel2());
            }
            if app.state.home.keys == Keys::Chapters && focus == Some(i) && !r.has_focus() {
                pa.rect_stroke(rect.shrink(0.5), corner, egui::Stroke::new(1.0, theme::accent()), egui::StrokeKind::Inside);
            }
            pa.line_segment([rect.left_bottom(), rect.right_bottom()], egui::Stroke::new(1.0, theme::line()));
            let y = rect.center().y;
            let depth = if flat { 0.0 } else { path.matches('/').count() as f32 };
            let mut x = rect.left() + 10.0 + depth * 18.0;
            let name_c = if dragged {
                theme::muted()
            } else if r.hovered() || menu_on {
                theme::name_hover()
            } else {
                theme::text()
            };
            if folder {
                let shut = app.state.folder_shut(w, &path);
                theme::icon(if shut { "chevron-right" } else { "chevron-down" }, 14.0, theme::muted())
                    .paint_at(ui, egui::Rect::from_center_size(egui::pos2(x + 7.0, y), Vec2::splat(14.0)));
                theme::icon(if shut { "folder" } else { "folder-open" }, 15.0, theme::muted())
                    .paint_at(ui, egui::Rect::from_center_size(egui::pos2(x + 26.0, y), Vec2::splat(15.0)));
                x += 42.0;
            }
            // columns from the right: ⋯, the last change, the bar and its percent
            let (when_x, bar_w) = (rect.right() - 150.0, (width * 0.2).clamp(90.0, 240.0));
            let bar_x = when_x - bar_w - 56.0;
            let pa = ui.painter();
            let label = if flat { path.as_str() } else { library::leaf(&path) };
            let notes_w = if sum.open_notes > 0 { 44.0 } else { 0.0 };
            // (the languages up on Capibara Traductor, the owner's ask: out for readers, or a draft only)
            let up = if folder { vec![] } else { sum.on_capibara(&p.langs) };
            let up_w = if up.is_empty() { 0.0 } else { 10.0 + up.len() as f32 * PUB_W };
            let t = theme::text_fit(
                pa,
                egui::pos2(x, y),
                egui::Align2::LEFT_CENTER,
                label,
                theme::semi(theme::fs_md()),
                name_c,
                (bar_x - x - 16.0 - notes_w - up_w - FACES_W).max(40.0),
            );
            let mut after = t.right();
            if sum.open_notes > 0 {
                theme::icon("message-square-plus", 14.0, theme::muted())
                    .paint_at(ui, egui::Rect::from_center_size(egui::pos2(t.right() + 17.0, y), Vec2::splat(14.0)));
                ui.painter().text(
                    egui::pos2(t.right() + 27.0, y),
                    egui::Align2::LEFT_CENTER,
                    sum.open_notes.to_string(),
                    egui::FontId::proportional(theme::fs_sm()),
                    theme::muted(),
                );
                after += notes_w;
            }
            let mut cx = after + 10.0;
            for (lang, out) in &up {
                pub_chip(ui.painter(), egui::pos2(cx, y), lang, *out);
                cx += PUB_W;
            }
            let pa = ui.painter();
            if st.pages > 0 {
                theme::stage_bar(pa, egui::Rect::from_min_size(egui::pos2(bar_x, y - 2.0), Vec2::new(bar_w, 4.0)), Some(&st));
                pa.text(
                    egui::pos2(bar_x + bar_w + 10.0, y),
                    egui::Align2::LEFT_CENTER,
                    format!("{}%", st.pct()),
                    egui::FontId::proportional(theme::fs_sm()),
                    theme::muted(),
                );
            } else if folder && library::chapters_in(&p.chapters, &path).is_empty() {
                pa.text(egui::pos2(bar_x, y), egui::Align2::LEFT_CENTER, "vacía", egui::FontId::proportional(theme::fs_sm()), theme::muted());
            } else {
                pa.text(egui::pos2(bar_x, y), egui::Align2::LEFT_CENTER, "sin páginas", egui::FontId::proportional(theme::fs_sm()), theme::muted());
            }
            pa.text(
                egui::pos2(when_x, y),
                egui::Align2::LEFT_CENTER,
                library::ago_es(sum.changed, library::now_ms()),
                egui::FontId::proportional(theme::fs_sm()),
                theme::muted(),
            );
            if !folder {
                super::faces::at(app, ui, (w, Some(&path), None), egui::pos2(bar_x - 12.0, y), 20.0, FACES_W);
            }
            let dots = egui::pos2(rect.right() - 16.0, y);
            let tip = if folder { "Acciones de la carpeta" } else { "Acciones del capítulo" };
            if more(ui, r.id.with("more"), dots, tip, menu_on) {
                app.state.menu = Some(CtxMenu { target: target_of.clone(), at: (dots.x - 200.0, dots.y + 14.0) });
            }
        }
        // what it says on hover: where a click goes, how far it is, what is open in it
        let sum = if folder { None } else { p.summary.get(&path) };
        let mut tip = if folder {
            format!("{} la carpeta {path}; arrástrala a otra para moverla", if app.state.folder_shut(w, &path) { "Abrir" } else { "Cerrar" })
        } else {
            format!("Abrir {path}; arrástralo a una carpeta para moverlo")
        };
        if let Some(s) = sum {
            tip = format!("{tip}\n{}", theme::stages_tip(&library::stages(s, &p.langs)));
            if s.open_notes > 0 {
                tip = format!("{tip}\n{}", library::plural(s.open_notes, "comentario abierto", "comentarios abiertos"));
            }
            if let Some(line) = pub_tip(&s.on_capibara(&p.langs)) {
                tip = format!("{tip}\n{line}");
            }
        }
        let r = r.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand);
        if r.clicked() {
            app.state.home.keys = Keys::Chapters;
            app.state.shelf.row = Some(i);
            match node {
                Node::Folder(f) => cmds.extend(app.state.toggle_folder(w, f)),
                Node::Chapter(c) => cmds.extend(app.state.go(w, c, "")),
            }
        }
        if r.secondary_clicked()
            && let Some(pos) = r.interact_pointer_pos()
        {
            app.state.home.keys = Keys::Chapters;
            app.state.shelf.row = Some(i);
            app.state.menu = Some(CtxMenu { target: target_of.clone(), at: (pos.x, pos.y) });
        }
        if app.state.home.keys == Keys::Chapters && focus == Some(i) && asks_menu(ui) {
            app.state.menu = Some(CtxMenu { target: target_of, at: (rect.left() + 40.0, rect.bottom()) });
        }
    }
    if let Some(d) = &mut app.state.shelf.drag {
        d.into = into;
    }
    cmds
}

/// What a chapter's row keeps for who is on it, beside the bar.
const FACES_W: f32 = 48.0;
/// One language's mark of a chapter up on Capibara Traductor, with the gap after it.
const PUB_W: f32 = 30.0;

/// A language up on Capibara Traductor beside a chapter's name: filled when out for readers, outlined when a draft.
fn pub_chip(pa: &egui::Painter, left: egui::Pos2, lang: &str, out: bool) {
    let fg = if out { theme::ok() } else { theme::muted() };
    let g = pa.layout_no_wrap(lang.to_uppercase(), egui::FontId::proportional(theme::fs_xs()), fg);
    let r = egui::Rect::from_min_size(egui::pos2(left.x, left.y - 9.0), Vec2::new(PUB_W - 4.0, 18.0));
    let corner = egui::CornerRadius::same(4);
    if out {
        pa.rect_filled(r, corner, theme::ok().gamma_multiply(0.16));
    } else {
        pa.rect_stroke(r, corner, egui::Stroke::new(1.0, theme::line2()), egui::StrokeKind::Inside);
    }
    pa.galley(r.center() - g.size() / 2.0, g, fg);
}

/// The hover's line for those marks: which languages are out on Capibara Traductor and which are drafts there.
pub fn pub_tip(up: &[(String, bool)]) -> Option<String> {
    let names = |out: bool| up.iter().filter(|(_, o)| *o == out).map(|(l, _)| l.to_uppercase()).collect::<Vec<_>>().join(", ");
    let (out, draft) = (names(true), names(false));
    match (out.is_empty(), draft.is_empty()) {
        (true, true) => None,
        (false, true) => Some(format!("Publicado en Capibara Traductor: {out}")),
        (true, false) => Some(format!("En Capibara Traductor como borrador: {draft}")),
        (false, false) => Some(format!("Publicado en Capibara Traductor: {out}. Como borrador: {draft}")),
    }
}
const TILE_W: f32 = 132.0;
const TILE_H: f32 = 216.0;
const TILE_GAP: egui::Vec2 = egui::vec2(16.0, 14.0);

/// A page's next step as a small chip at the bottom left of its picture.
fn step_chip(ui: &egui::Ui, img: egui::Rect, step: crate::api::PageStep) {
    use crate::api::PageStep;
    let (fg, bg) = match step {
        PageStep::Approved => (theme::ok(), theme::bg()),
        PageStep::ToReview => (theme::accent(), theme::bg()),
        _ => (theme::text(), theme::bg()),
    };
    let p = ui.painter();
    let g = p.layout_no_wrap(step.words().to_string(), egui::FontId::proportional(theme::fs_xs()), fg);
    let r = egui::Rect::from_min_size(img.left_bottom() + Vec2::new(5.0, -g.size().y - 11.0), g.size() + Vec2::new(10.0, 6.0));
    p.rect_filled(r, egui::CornerRadius::same(4), bg.gamma_multiply(0.88));
    p.galley(r.min + Vec2::new(5.0, 3.0), g, fg);
}

/// A chapter's screen: its progress, Seguir en una página, the next chapter, its pages.
fn chapter(app: &mut CapikomaApp, ui: &mut egui::Ui, w: &str, ch: &str) -> Vec<Cmd> {
    let mut cmds = vec![];
    if let Load::Failed(e) = &app.state.nav.pages {
        let e = e.clone();
        return failed(&mut app.state, ui, "No se pudo cargar el capítulo.", &e);
    }
    if app.state.nav.pages.ready().is_none() {
        let back = app.state.fetching.as_ref().is_some_and(|f| f.0 == w && f.1 == ch);
        status_text(ui, if back { "Trayendo el capítulo…" } else { "Cargando el capítulo" });
        return cmds;
    }
    let pages = app.state.shown_pages();
    let names: Vec<String> = pages.iter().map(|p| p.page.clone()).collect();
    let project = app.state.nav.project.ready().cloned();
    let next = project.as_ref().and_then(|p| library::next_chapter(&p.chapters, ch).cloned());
    let resume = library::resume_page(app.state.prefs.left.get(w), ch, &names).map(|(p, left)| (p.clone(), left));
    let sum = project.as_ref().and_then(|p| p.summary.get(ch).map(|s| library::stages(s, &p.langs)));
    egui::Frame::new().inner_margin(egui::Margin { left: 28, right: 28, top: 18, bottom: 0 }).show(ui, |ui| {
        ui.horizontal(|ui| {
            let max = (ui.available_width() - 600.0).max(120.0);
            ui.allocate_ui(Vec2::new(max, 30.0), |ui| {
                ui.add(egui::Label::new(RichText::new(library::leaf(ch)).font(theme::semi(theme::fs_xl()))).truncate());
            });
            theme::at_right(ui, "chapter-head", |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if theme::Btn::icon_only("refresh-cw", "Recargar las páginas").show(ui).clicked() {
                    cmds.extend(app.state.reload());
                }
                let add = theme::Btn::secondary("Añadir páginas").icon("plus").tip("Imágenes al final del capítulo; también puedes soltarlas en la ventana");
                let export = theme::Btn::secondary("Exportar el capítulo")
                    .icon("download")
                    .tip("Las páginas terminadas, en orden, en una carpeta o un ZIP")
                    .disabled(crate::export::UNAVAILABLE);
                // (the AI works a page at a time, from the page: never on a whole chapter, the owner's rule)
                let mut group = vec![add, export];
                // (whom Capibara lets upload chapters of the work's scan: last in the row, after Siguiente)
                let publish = app.state.may_publish(w);
                if let Some(n) = &next {
                    group.push(theme::Btn::secondary("Siguiente capítulo").icon("arrow-right").tip(library::leaf(n)));
                }
                if publish {
                    group.push(theme::Btn::secondary("Subir a Capibara").icon("cloud").tip("El capítulo terminado, a Capibara Traductor como borrador"));
                }
                let at_publish = publish.then(|| group.len() - 1);
                match theme::buttons(ui, group) {
                    Some(0) => cmds.extend(app.state.add_pages(w, ch, None, None)),
                    Some(1) => {
                        if crate::export::UNAVAILABLE.is_none() {
                            cmds.extend(app.state.ask_export(w, ch, None));
                        }
                    }
                    Some(i) if Some(i) == at_publish => cmds.extend(app.state.ask_publish(w, ch)),
                    Some(_) => {
                        if let Some(n) = &next {
                            cmds.extend(app.state.go(w, n, ""));
                        }
                    }
                    None => {}
                }
                if let Some((pg, left)) = &resume {
                    // (a long name doesn't stretch the button: whole on its tip)
                    let short = library::short_name(pg, 28);
                    let words = if *left { format!("Continuar en {short}") } else { format!("Abrir {short}") };
                    if theme::Btn::primary(&words).icon("pencil").tip(if *left { "Donde quedaste" } else { "La primera página" }).show(ui).clicked() {
                        cmds.extend(app.state.go(w, ch, pg));
                    }
                }
            });
        });
        // (going up, the same line says how far: nothing moves)
        match app.state.shelf.adding {
            Some((done, total)) if total > 0 => {
                let st = Stages { pages: total, ok: done, none: total - done, ..Stages::default() };
                progress_line(ui, &st, &format!("Subiendo {} de {total}", done + 1));
                ui.ctx().request_repaint_after(web_time::Duration::from_millis(200));
            }
            Some(_) => progress_line(ui, &Stages::default(), "Leyendo las imágenes"),
            None => {
                let st = sum.unwrap_or_default();
                let parent = library::parent(ch);
                let st = Stages { pages: st.pages.max(names.len()), ..st };
                let words = format!("{}{}", if parent.is_empty() { String::new() } else { format!("{parent}: ") }, st.line());
                progress_line(ui, &st, &words);
            }
        }
    });
    ui.add_space(10.0);
    if names.is_empty() {
        status_text(ui, "Este capítulo no tiene páginas: suelta imágenes aquí o usa Añadir páginas.");
        return cmds;
    }
    egui::ScrollArea::vertical().id_salt(("pages", w, ch)).auto_shrink(false).show(ui, |ui| {
        egui::Frame::new().inner_margin(egui::Margin { left: 28, right: 28, top: 6, bottom: 28 }).show(ui, |ui| {
            cmds.extend(page_grid(app, ui, w, ch, &pages));
        });
    });
    cmds
}

/// The chapter's pages: click opens, the arrows walk them (one stop for Tab), Enter opens, Supr removes, Shift+F10 is the
/// menu; dragged (or Ctrl and the arrows), they change place.
fn page_grid(app: &mut CapikomaApp, ui: &mut egui::Ui, w: &str, ch: &str, pages: &[api::PageStatus]) -> Vec<Cmd> {
    let mut cmds = vec![];
    let per = ((ui.available_width() + TILE_GAP.x) / (TILE_W + TILE_GAP.x)).floor().max(1.0) as usize;
    let names: Vec<String> = pages.iter().map(|p| p.page.clone()).collect();
    let focus = app.state.shelf.tile.filter(|i| *i < names.len());
    let keys = app.state.home.keys == Keys::Pages && super::sidebar::keys_free(app, ui);
    let mut follow = false;
    if keys {
        let moving = ui.input(|i| i.modifiers.command);
        let k = ui.input(|i| {
            [(egui::Key::ArrowUp, Key::Up), (egui::Key::ArrowDown, Key::Down), (egui::Key::ArrowLeft, Key::Left), (egui::Key::ArrowRight, Key::Right)]
                .into_iter()
                .find(|(k, _)| i.key_pressed(*k))
                .map(|(_, d)| d)
        });
        if let Some(k) = k {
            let to = library::step_focus(focus, names.len(), per, k);
            follow = true;
            match (moving, focus, to) {
                (true, Some(i), Some(j)) => {
                    cmds.extend(app.state.order_pages(library::move_to(&names, &names[i], j)));
                    app.state.shelf.tile = Some(j);
                }
                _ => app.state.shelf.tile = to.or(focus),
            }
        }
        if let Some(i) = focus {
            if ui.memory(|m| m.focused().is_none()) && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                cmds.extend(app.state.go(w, ch, &names[i]));
            }
            if ui.input(|i| i.key_pressed(egui::Key::Delete)) {
                app.state.delete_page_later(w, ch, &names[i]);
            }
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                app.state.shelf.tile = None;
            }
        }
    }
    let focus = app.state.shelf.tile.filter(|i| *i < names.len());
    let rows = names.len().div_ceil(per);
    let total = Vec2::new(ui.available_width(), rows as f32 * (TILE_H + TILE_GAP.y));
    let (area, _) = ui.allocate_exact_size(total, egui::Sense::hover());
    let cell = |i: usize| {
        egui::Rect::from_min_size(
            area.min + Vec2::new((i % per) as f32 * (TILE_W + TILE_GAP.x), (i / per) as f32 * (TILE_H + TILE_GAP.y)),
            Vec2::new(TILE_W, TILE_H),
        )
    };
    // while one is carried the others make room: drawn in the order it would leave
    let held = app.state.shelf.page_drag.clone();
    let shown: Vec<usize> = match &held {
        Some(d) => library::move_to(&names, &d.page, d.slot).iter().filter_map(|n| names.iter().position(|x| x == n)).collect(),
        None => (0..names.len()).collect(),
    };
    let pointer = ui.ctx().pointer_latest_pos();
    for (slot, &i) in shown.iter().enumerate() {
        let pg = &pages[i];
        let rect = cell(slot);
        let stop = focus == Some(i) || (focus.is_none() && i == 0);
        let r = ui.interact(rect, ui.scope_id().with(("tile", &pg.page)), theme::roving(stop) | egui::Sense::DRAG);
        theme::roving_focus(ui, &r, follow && focus == Some(i));
        if r.gained_focus() {
            app.state.home.keys = Keys::Pages;
            app.state.shelf.tile = Some(i);
        }
        theme::ring(ui, &r);
        if follow && focus == Some(i) {
            ui.scroll_to_rect(rect, None);
        }
        if r.drag_started() {
            app.state.shelf.page_drag = Some(PageDrag { page: pg.page.clone(), slot });
        }
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &pg.page));
        let carried = held.as_ref().is_some_and(|d| d.page == pg.page);
        super::page::over_tile(app, ui, &r, w, ch, &pg.page);
        let img = egui::Rect::from_min_size(rect.min, Vec2::new(TILE_W, TILE_H - 26.0));
        let target = Target::Page { work: w.to_string(), chapter: ch.to_string(), page: pg.page.clone() };
        let menu_on = app.state.menu.as_ref().is_some_and(|m| m.target == target);
        if carried {
            ui.painter().rect_stroke(img, egui::CornerRadius::same(4), egui::Stroke::new(1.0, theme::accent()), egui::StrokeKind::Inside);
        } else if ui.is_rect_visible(rect) {
            // (the page as far as it got: Spanish when rendered, else the clean page, else the raw)
            let layer = pg.layers().pop().unwrap_or_else(|| "raw".into());
            let url = app.page_url(w, ch, pg, &layer, THUMB_W);
            picture(app, ui, &url, img);
            if (r.hovered() || menu_on) && held.is_none() {
                ui.painter().rect_stroke(img.expand(3.0), egui::CornerRadius::same(6), egui::Stroke::new(1.0, theme::line2()), egui::StrokeKind::Outside);
            }
            if app.state.home.keys == Keys::Pages && focus == Some(i) && !r.has_focus() {
                ui.painter().rect_stroke(img.expand(3.0), egui::CornerRadius::same(6), egui::Stroke::new(1.5, theme::accent()), egui::StrokeKind::Outside);
            }
            super::faces::at(app, ui, (w, Some(ch), Some(&pg.page)), egui::pos2(img.right() - 5.0, img.top() + 16.0), 22.0, TILE_W - 10.0);
            if let Some(st) = app.state.translate_state(w, ch, &pg.page) {
                super::translate::paint_mark(ui, img, st);
            }
            // (what's next for it, at the foot of the picture: the grid answers what to do without opening each page)
            if let (Some(c), Some(base)) = (app.state.nav.pages.ready(), app.state.nav.project.ready().map(|p| p.base_lang.clone())) {
                step_chip(ui, img, c.step_of(&pg.page, if base.is_empty() { "es" } else { &base }));
            }
            // (scaled: how many times, small, before the tile's menu)
            let mut room = rect.right() - 22.0 - img.left();
            if let Some(sc) = &pg.scaled {
                let g = ui.painter().layout_no_wrap(sc.short(), egui::FontId::proportional(theme::fs_xs()), theme::muted());
                let at = egui::pos2(rect.right() - 24.0 - g.size().x, img.bottom() + 13.0 - g.size().y / 2.0);
                room -= g.size().x + 6.0;
                ui.painter().galley(at, g, theme::muted());
            }
            // (a long name fades before the tile's menu; whole on hover)
            theme::name_faded(
                ui,
                img.left_bottom() + Vec2::new(0.0, 7.0),
                &pg.page,
                egui::FontId::proportional(theme::fs_sm()),
                theme::muted(),
                room.max(40.0),
                theme::bg(),
            );
            let dots = egui::pos2(rect.right() - 10.0, img.bottom() + 13.0);
            if more(ui, r.id.with("more"), dots, "Acciones de la página", menu_on) {
                app.state.menu = Some(CtxMenu { target: target.clone(), at: (dots.x - 200.0, dots.y + 14.0) });
            }
        }
        let scaled = pg.scaled.as_ref().map_or(String::new(), |sc| {
            if sc.from == "clean" { format!(" (limpia escalada {})", sc.short()) } else { format!(" (escalada {} desde la raw)", sc.short()) }
        });
        let tr = app.state.translate_state(w, ch, &pg.page).map(|st| format!("\n{}", st.words())).unwrap_or_default();
        let r = r.on_hover_text(format!("Abrir {}{scaled}; arrástrala para cambiarla de lugar{tr}", pg.page)).on_hover_cursor(egui::CursorIcon::PointingHand);
        if r.clicked() {
            app.state.home.keys = Keys::Pages;
            app.state.shelf.tile = Some(i);
            cmds.extend(app.state.go(w, ch, &pg.page));
        }
        if r.secondary_clicked()
            && let Some(pos) = r.interact_pointer_pos()
        {
            app.state.home.keys = Keys::Pages;
            app.state.shelf.tile = Some(i);
            app.state.menu = Some(CtxMenu { target: target.clone(), at: (pos.x, pos.y) });
        }
        if app.state.home.keys == Keys::Pages && focus == Some(i) && asks_menu(ui) {
            app.state.menu = Some(CtxMenu { target, at: (rect.left() + 12.0, rect.top() + 24.0) });
        }
    }
    // the slot under the pointer; let go: the order goes to the server; Esc puts it back
    if let Some(mut d) = app.state.shelf.page_drag.clone() {
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            app.state.shelf.page_drag = None;
        } else if ui.input(|i| !i.pointer.any_down()) {
            app.state.shelf.page_drag = None;
            cmds.extend(app.state.order_pages(library::move_to(&names, &d.page, d.slot)));
        } else if let Some(at) = pointer {
            let col = (((at.x - area.left() + TILE_GAP.x / 2.0) / (TILE_W + TILE_GAP.x)).floor().max(0.0) as usize).min(per - 1);
            let row = ((at.y - area.top() + TILE_GAP.y / 2.0) / (TILE_H + TILE_GAP.y)).floor().max(0.0) as usize;
            d.slot = (row * per + col).min(names.len() - 1);
            ghost(ui.ctx(), at, "images", &d.page);
            // (near the list's edges it scrolls by itself)
            let clip = ui.clip_rect();
            let by = if at.y < clip.top() + 40.0 {
                8.0
            } else if at.y > clip.bottom() - 40.0 {
                -8.0
            } else {
                0.0
            };
            if by != 0.0 {
                ui.scroll_with_delta(Vec2::new(0.0, by));
                ui.ctx().request_repaint();
            }
            app.state.shelf.page_drag = Some(d);
        }
    }
    cmds
}
