//! What frames the signed-in screens: the top bar (the sidebar's toggle, the logo back to the welcome, where the
//! person is, Copiar enlace, Buscar, Configuración and the account's menu), the quiet line at the bottom (what runs, who
//! is around, Trabajos) and the toasts in the bottom right corner.

use eframe::egui::{self, RichText};

use crate::app::CapikomaApp;
use crate::state::{Cmd, State};
use crate::theme::{self, Size};
use crate::translate::balance;
use crate::update::{self, Bar, UpdateState, Updates};

/// The most a page's name takes in the top bar.
/// Where what stays up while the person works goes (toasts, notices, Trabajos): under Foreground. Capishot's canvas takes
/// any interactable Foreground or Tooltip area as something a press only dismisses (`overlay_guard`): with one on screen
/// no stroke ever started. Menus and popups, that a press does close, stay in Foreground.
pub const BESIDE_THE_PAGE: egui::Order = egui::Order::Middle;

const PAGE_CRUMB_W: f32 = 260.0;

pub fn top(app: &mut CapikomaApp, ui: &mut egui::Ui) -> Vec<Cmd> {
    let mut cmds = vec![];
    let frame = egui::Frame::new().fill(theme::panel()).inner_margin(egui::Margin::symmetric(10, 6)).stroke(egui::Stroke::new(1.0, theme::line()));
    egui::Panel::top("top").frame(frame).exact_size(44.0).show(ui, |ui| {
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let s = &mut app.state;
            let tip = if s.side_shown() { "Ocultar el panel (Ctrl+B)" } else { "Mostrar el panel (Ctrl+B)" };
            if theme::Btn::icon_only("panel-left", tip).show(ui).clicked() {
                cmds.extend(s.toggle_side());
            }
            // (ui.interact, not Response::interact: egui drops the keyboard's focus from what only the latter registers,
            // and Tab never gets past it)
            let mark = theme::logo(ui, 24.0);
            let logo = ui.interact(mark.rect, mark.id.with("logo"), egui::Sense::click());
            theme::ring(ui, &logo);
            logo.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, "Inicio"));
            if logo.on_hover_text("Inicio").on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && s.close_config() {
                s.welcome();
            }
            ui.add_space(6.0);
            // where the person is: Obras, or the work / its chapter / the page
            match s.nav.work.clone() {
                None => {
                    ui.label(RichText::new("Obras").font(theme::semi(theme::fs_lg())));
                }
                Some(w) => {
                    let obras = ui.add(egui::Label::new(RichText::new("Obras").size(theme::fs_md()).color(theme::muted())).sense(egui::Sense::click()));
                    theme::ring(ui, &obras);
                    crumb_hover(ui, &obras);
                    if obras.on_hover_text("Todas las obras").on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && s.close_config() {
                        s.go_library();
                    }
                    ui.label(RichText::new("/").size(theme::fs_md()).color(theme::raise2()));
                    let name = s.title(&w);
                    let at_page = s.screen == crate::state::Screen::Page;
                    // (each place above the one shown is a link to it)
                    let link = |ui: &mut egui::Ui, text: &str, tip: &str, on: bool| {
                        let l = egui::Label::new(RichText::new(text).size(theme::fs_md()).color(if on { theme::muted() } else { theme::text() }));
                        if !on {
                            ui.add(l);
                            return false;
                        }
                        let r = ui.add(l.sense(egui::Sense::click()));
                        theme::ring(ui, &r);
                        crumb_hover(ui, &r);
                        r.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
                    };
                    if link(ui, &crate::ui::library::ellipsize(&name, 40), "Los capítulos de la obra", s.nav.chapter.is_some() || s.config.is_some())
                        && s.close_config()
                    {
                        s.go_work();
                    }
                    if let Some(ch) = s.nav.chapter.clone() {
                        // (each folder of its path a link of its own, the chapter last)
                        let parts = crate::library::crumbs(&ch);
                        for (i, (seg, path)) in parts.iter().enumerate() {
                            ui.label(RichText::new("/").size(theme::fs_md()).color(theme::raise2()));
                            if i + 1 < parts.len() {
                                if link(ui, seg, &format!("La carpeta {path} en la obra"), true) && s.close_config() {
                                    cmds.extend(s.go_folder(path));
                                }
                            } else if link(ui, seg, "Las páginas del capítulo", at_page || s.config.is_some()) && s.close_config() {
                                s.close_page();
                            }
                        }
                    }
                    if let Some(pg) = s.open_page().filter(|_| at_page).map(|g| g.page.clone()) {
                        ui.label(RichText::new("/").size(theme::fs_md()).color(theme::raise2()));
                        // (the page: a click lists the chapter's pages)
                        // (a long name doesn't push the rest of the bar away; whole on hover)
                        let r = ui
                            .allocate_ui(egui::vec2(PAGE_CRUMB_W, ui.available_height()), |ui| {
                                ui.add(egui::Label::new(RichText::new(&pg).size(theme::fs_md()).color(theme::text())).sense(egui::Sense::click()).truncate())
                            })
                            .inner;
                        theme::ring(ui, &r);
                        crumb_hover(ui, &r);
                        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Las páginas del capítulo"));
                        let rect = r.rect;
                        if r.on_hover_text(format!("{pg}: las páginas del capítulo")).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                            s.toggle_pages_menu(rect.left_bottom().into(), (rect.left(), rect.top(), rect.width(), rect.height()));
                        }
                        // (from the page, without going back to the work: its settings, and Exportar this page or its chapter)
                        ui.add_space(4.0);
                        let items = vec![
                            theme::Btn::icon_only("sliders-horizontal", "Configuración de la obra: reglas, ajustes y fuentes"),
                            theme::Btn::icon_only("download", "Exportar esta página o el capítulo: PNG, JPG o PSD, con texto, limpia, escalada o raw")
                                .disabled(crate::export::UNAVAILABLE),
                            // (the chapter's pages from up here too, the owner's ask: Anterior and Siguiente by the page's name)
                            theme::Btn::icon_only("chevron-left", "Página anterior (flecha izquierda o RePág)"),
                            theme::Btn::icon_only("chevron-right", "Página siguiente (flecha derecha o AvPág)"),
                        ];
                        match theme::buttons(ui, items) {
                            Some(0) => {
                                let server = app.client.base().to_string();
                                cmds.extend(app.state.open_work_config(&server, &w, None));
                            }
                            Some(1) if crate::export::UNAVAILABLE.is_none() => {
                                if let Some(ch) = app.state.nav.chapter.clone() {
                                    cmds.extend(app.state.ask_export(&w, &ch, Some(&pg)));
                                }
                            }
                            Some(2) => crate::ui::page::step(app, -1),
                            Some(3) => crate::ui::page::step(app, 1),
                            _ => {}
                        }
                    }
                }
            }
            theme::at_right(ui, "top-bar", |ui| {
                let s = &mut app.state;
                ui.spacing_mut().item_spacing.x = 4.0;
                cmds.extend(offline_bar(s, ui));
                cmds.extend(update_bar(app.updates.as_ref(), s, ui));
                ui.add_space(6.0);
                if theme::Btn::icon_only("search", "Buscar (Ctrl+K)").show(ui).clicked() {
                    s.open_finder();
                }
                // (Recargar: what the screen shows asked again, the pictures that failed too; on a page, the page)
                if theme::Btn::icon_only("refresh-cw", "Recargar lo que ves (F5)").show(ui).clicked() || ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::F5)) {
                    crate::telemetry::record(crate::telemetry::Ev::new("tool").s("tool", "reload"));
                    app.images.forget_failed();
                    let s = &mut app.state;
                    cmds.extend(s.reload());
                    if s.screen == crate::state::Screen::Page {
                        cmds.extend(s.reload_page());
                        app.editor.failed = None;
                    }
                }
                let s = &mut app.state;
                if theme::Btn::icon_only("settings", "Configuración").show(ui).clicked() {
                    if s.config.is_some() {
                        let _ = s.close_config();
                    } else {
                        cmds.extend(s.open_config(app.client.base(), None));
                    }
                }
                if let Some(l) = s.here_link()
                    && theme::Btn::icon_only("link", "Copiar enlace a este lugar").show(ui).clicked()
                {
                    ui.ctx().copy_text(l.link());
                    s.toast("Enlace copiado", false);
                }
                ui.add_space(4.0);
                cmds.extend(scan_picker(app, ui));
                let s = &mut app.state;
                let user = s.me.as_ref().and_then(|m| m.user.clone());
                let name = user.as_ref().map(|u| u.username.clone()).unwrap_or_else(|| if s.on_pc { "En tu PC".into() } else { "Administrador".into() });
                let seed = user.as_ref().and_then(|u| u.slug.clone()).unwrap_or_else(|| name.clone());
                let pic = user.as_ref().and_then(|u| u.image_url.clone()).filter(|u| !u.is_empty());
                let av = crate::ui::faces::avatar(app, ui, &name, &seed, pic.as_deref(), 28.0);
                let s = &mut app.state;
                theme::ring(ui, &av);
                av.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Tu cuenta"));
                let av = av.on_hover_text(format!("{name}: tu cuenta"));
                egui::Popup::menu(&av).align(egui::RectAlign::BOTTOM_END).gap(6.0).show(|ui| {
                    ui.set_min_width(200.0);
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.add_space(2.0);
                    ui.label(RichText::new(&name).font(theme::semi(theme::fs_md())));
                    ui.add_space(6.0);
                    if app.updates.supported() {
                        let busy = matches!(app.updates.state(), UpdateState::Checking | UpdateState::Downloading { .. } | UpdateState::Installing { .. });
                        if theme::menu_item(ui, "refresh-cw", "Buscar actualizaciones", busy.then_some("Ya está en marcha"), false) {
                            app.updates.check_now();
                        }
                    }
                    if s.on_pc && user.is_none() {
                        // (Capikoma on this PC with no account: the paid AI asks for one)
                        if theme::menu_item(ui, "log-in", "Entrar con tu cuenta", None, false) {
                            cmds.push(Cmd::SignInForPc);
                        }
                    } else if theme::menu_item(ui, "log-out", "Salir", None, false) {
                        cmds.extend(s.sign_out());
                    }
                });
                cmds.extend(crate::ui::capibot::top_face(app, ui));
            });
        });
    });
    cmds
}

/// The most the scan's name takes in the top bar.
const SCAN_NAME_W: f32 = 180.0;
/// The side of a scan's logo in the bar and in its list.
const SCAN_LOGO: f32 = 20.0;

/// The scan the person is on: its logo, name and balance, a list with a search field to change to another.
fn scan_picker(app: &mut CapikomaApp, ui: &mut egui::Ui) -> Vec<Cmd> {
    let mut cmds = vec![];
    let Some(me) = app.state.me.as_ref().filter(|m| m.user.is_some() && !m.scans.is_empty()) else { return cmds };
    let scans = me.scans.clone();
    let current = me.current_scan().cloned();
    // (the name in the text's colour, the balance quieter beside it: two things, read apart)
    let is_debt = current.as_ref().is_some_and(|s| s.puede_gastar && s.saldo_usd.unwrap_or(0.0) < 0.0);
    let font = egui::FontId::proportional(theme::fs_md());
    let text = current.as_ref().map_or_else(|| "Elige un scan".to_string(), |s| s.nombre.clone());
    let money = current.as_ref().and_then(scan_balance).unwrap_or_default();
    let money_g = ui.painter().layout_no_wrap(money.clone(), egui::FontId::proportional(theme::fs_sm()), theme::muted());
    let money_w = if money.is_empty() { 0.0 } else { money_g.size().x + 10.0 };
    let galley = ui.painter().layout_no_wrap(text.clone(), font.clone(), theme::text());
    let text_w = galley.size().x.min(SCAN_NAME_W);
    let (rect, r) = ui.allocate_exact_size(egui::vec2(SCAN_LOGO + 8.0 + text_w + money_w + 4.0 + 14.0 + 16.0, 32.0), egui::Sense::click());
    if r.hovered() || r.is_pointer_button_down_on() {
        ui.painter().rect_filled(rect, egui::CornerRadius::same(theme::radius().saturating_sub(2)), theme::raise());
    }
    theme::ring(ui, &r);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Cambiar de scan o grupo"));
    let logo = egui::Rect::from_center_size(egui::pos2(rect.left() + 8.0 + SCAN_LOGO / 2.0, rect.center().y), egui::Vec2::splat(SCAN_LOGO));
    if let Some(s) = &current {
        scan_logo(app, ui, s, logo);
    }
    let x = logo.right() + 8.0;
    theme::text_fit(ui.painter(), egui::pos2(x, rect.center().y), egui::Align2::LEFT_CENTER, &text, font, theme::text(), SCAN_NAME_W);
    if !money.is_empty() {
        let c = if is_debt { theme::err() } else { theme::muted() };
        ui.painter().text(egui::pos2(x + text_w + 10.0, rect.center().y), egui::Align2::LEFT_CENTER, &money, egui::FontId::proportional(theme::fs_sm()), c);
    }
    theme::icon("chevron-down", 14.0, theme::muted())
        .paint_at(ui, egui::Rect::from_center_size(egui::pos2(rect.right() - 11.0, rect.center().y), egui::Vec2::splat(14.0)));
    let r = r.on_hover_text("Cambiar de scan o grupo").on_hover_cursor(egui::CursorIcon::PointingHand);
    let qid = r.id.with("q");
    egui::Popup::menu(&r).align(egui::RectAlign::BOTTOM_END).gap(6.0).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        ui.set_width(320.0);
        ui.spacing_mut().item_spacing.y = 4.0;
        let mut q = ui.data(|d| d.get_temp::<String>(qid)).unwrap_or_default();
        let edit = theme::edit(
            ui,
            egui::TextEdit::singleline(&mut q)
                .hint_text("Buscar un scan o grupo")
                .margin(egui::Margin::symmetric(12, 0))
                .align(egui::Align2::LEFT_CENTER)
                .min_size(egui::vec2(0.0, 30.0))
                .desired_width(ui.available_width()),
        );
        if !edit.has_focus() && q.is_empty() {
            edit.request_focus();
        }
        ui.data_mut(|d| d.insert_temp(qid, q.clone()));
        ui.add_space(4.0);
        let needle = q.trim().to_lowercase();
        let list: Vec<_> = scans.iter().filter(|s| needle.is_empty() || s.nombre.to_lowercase().contains(&needle)).collect();
        if list.is_empty() {
            ui.label(RichText::new("Ningún scan ni grupo coincide").size(theme::fs_sm()).color(theme::muted()));
        }
        egui::ScrollArea::vertical().max_height(320.0).auto_shrink([false, true]).show(ui, |ui| {
            for s in list {
                if scan_row(app, ui, s, current.as_ref().map(|c| c.id) == Some(s.id)) {
                    cmds.extend(app.state.choose_scan(s.id));
                    ui.data_mut(|d| d.remove::<String>(qid));
                    ui.close();
                }
            }
        });
        // (the scan it's on: its Capikoma balance, topped up from its earnings in Capibara, and what it spent)
        if let Some(s) = current.as_ref().filter(|s| s.puede_gastar) {
            ui.add_space(2.0);
            let (r, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 1.0), egui::Sense::hover());
            ui.painter().rect_filled(r, 0.0, theme::line2());
            ui.add_space(2.0);
            if s.recarga_url.is_some() && theme::menu_item(ui, "wallet", "Recargar", None, false) {
                if let Some(url) = &s.recarga_url {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                }
                app.state.recargar();
                ui.close();
            }
            let line = if s.grupo { crate::billing::RECARGA_GROUP_LINE } else { crate::billing::RECARGA_LINE };
            ui.horizontal(|ui| {
                ui.add_space(34.0);
                ui.add(egui::Label::new(RichText::new(line).size(theme::fs_sm()).color(theme::muted())).wrap());
            });
            ui.add_space(2.0);
            if theme::menu_item(ui, "receipt", if s.grupo { "Facturación del grupo" } else { "Facturación del scan" }, None, false) {
                cmds.extend(app.state.open_billing(s));
                ui.close();
            }
        }
        ui.add_space(2.0);
        let (r, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 1.0), egui::Sense::hover());
        ui.painter().rect_filled(r, 0.0, theme::line2());
        ui.add_space(2.0);
        if let Some(s) = current.as_ref().filter(|s| s.grupo)
            && theme::menu_item(ui, "users", "Miembros e invitaciones", None, false)
        {
            cmds.extend(app.state.open_group_people(s));
            ui.close();
        }
        if theme::menu_item(ui, "user-plus", "Crear o unirme a un grupo", None, false) {
            app.state.open_group_join();
            ui.close();
        }
    });
    ui.add_space(4.0);
    cmds
}

/// `Capibara Originals, US$0.06`, its Capikoma balance (`Debe US$0.42` below zero); without `puedeGastar`, only the name.
pub fn scan_label(s: &crate::api::Scan) -> String {
    match scan_balance(s) {
        Some(b) => format!("{}, {b}", s.nombre),
        None => s.nombre.clone(),
    }
}

/// The balance said, when the person may see it.
fn scan_balance(s: &crate::api::Scan) -> Option<String> {
    s.puede_gastar.then(|| balance(s.saldo_usd.unwrap_or(0.0)))
}

fn scan_logo(app: &mut CapikomaApp, ui: &egui::Ui, s: &crate::api::Scan, rect: egui::Rect) {
    let t = s.logo.as_deref().filter(|l| !l.is_empty()).and_then(|l| crate::ui::faces::pic(&mut app.images, &app.client, ui.ctx(), l));
    crate::ui::faces::paint_person(ui, rect, &s.nombre, &s.id.to_string(), t.as_ref());
}

/// A scan in the list: logo, name, balance. Without permission: greyed, says so, can't be chosen. -> chosen.
fn scan_row(app: &mut CapikomaApp, ui: &mut egui::Ui, s: &crate::api::Scan, on: bool) -> bool {
    let chosen_ok = s.usable();
    let (rect, r) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 34.0), if chosen_ok { egui::Sense::click() } else { egui::Sense::hover() });
    if on || (r.hovered() && chosen_ok) {
        ui.painter().rect_filled(rect, egui::CornerRadius::same(theme::radius().saturating_sub(2)), if on { theme::raise2() } else { theme::raise() });
    }
    theme::ring(ui, &r);
    let logo = egui::Rect::from_center_size(egui::pos2(rect.left() + 8.0 + SCAN_LOGO / 2.0, rect.center().y), egui::Vec2::splat(SCAN_LOGO));
    scan_logo(app, ui, s, logo);
    if !chosen_ok {
        ui.painter().rect_filled(logo, egui::CornerRadius::same(10), theme::panel().gamma_multiply(0.6));
    }
    let name_color = if chosen_ok { theme::text() } else { theme::muted() };
    let (right, right_color) = if !s.puede_usar {
        ("Sin permiso".to_string(), theme::muted())
    } else {
        (scan_balance(s).unwrap_or_default(), if s.saldo_usd.unwrap_or(0.0) < 0.0 { theme::err() } else { theme::muted() })
    };
    let f = egui::FontId::proportional(theme::fs_sm());
    let bal = ui.painter().layout_no_wrap(right.clone(), f.clone(), right_color);
    let right_w = bal.size().x;
    ui.painter().text(egui::pos2(rect.right() - 8.0, rect.center().y), egui::Align2::RIGHT_CENTER, &right, f.clone(), right_color);
    // (a Group says so after its name, quieter: Capikoma's own team, not a scan of Capibara)
    let mark = ui.painter().layout_no_wrap(if s.grupo { "Grupo".into() } else { String::new() }, f.clone(), theme::muted());
    let mark_w = if s.grupo { mark.size().x + 8.0 } else { 0.0 };
    let name_w = (rect.width() - SCAN_LOGO - 8.0 - 8.0 - right_w - 24.0 - mark_w).max(40.0);
    let name = theme::text_fit(
        ui.painter(),
        egui::pos2(logo.right() + 8.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        &s.nombre,
        egui::FontId::proportional(theme::fs_md()),
        name_color,
        name_w,
    );
    if s.grupo {
        ui.painter().galley(egui::pos2(name.right() + 8.0, rect.center().y - mark.size().y / 2.0), mark, theme::muted());
    }
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, chosen_ok, if s.grupo { format!("{} (grupo)", s.nombre) } else { s.nombre.clone() }));
    let r = if chosen_ok {
        r.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        r.on_hover_text("No tienes permiso para usar Capikoma en este scan")
    };
    chosen_ok && r.clicked()
}

/// The server not answering, at the right of the top bar (never over the content, nothing moves): said once, with
/// Reintentar; what was loaded stays on screen, and the app asks again by itself every 15 s.
fn offline_bar(s: &mut State, ui: &mut egui::Ui) -> Vec<Cmd> {
    let Some(o) = s.offline.clone() else { return vec![] };
    let mut cmds = vec![];
    ui.add(theme::icon("cloud-off", 15.0, theme::stale()));
    let r = ui.label(RichText::new("Sin conexión con el servidor").size(theme::fs_sm()).color(theme::stale()));
    r.on_hover_text("Ves lo último que llegó. Capikoma vuelve a intentarlo solo cada 15 s.");
    ui.add_space(2.0);
    if theme::Btn::secondary("Reintentar").size(Size::Sm).loading(o.retrying).show(ui).clicked() {
        cmds = s.retry();
    }
    ui.add_space(8.0);
    cmds
}

/// Capikoma's own update, quiet at the right of the top bar: how far the download is, then Reiniciar para actualizar
/// (with Al cerrar Capikoma next to it), or what went wrong with Reintentar. Never a dialog: the work goes on.
fn update_bar(up: &dyn Updates, s: &mut State, ui: &mut egui::Ui) -> Vec<Cmd> {
    let mut cmds = vec![];
    match update::bar(&up.state(), s.prefs.install_on_quit) {
        Bar::Hidden => {}
        Bar::Checking => {
            ui.add(egui::Spinner::new().size(13.0).color(theme::muted()));
            ui.label(RichText::new("Buscando actualizaciones").size(theme::fs_sm()).color(theme::muted()));
        }
        Bar::Downloading(v, pct) => {
            // (the words and a thin bar under them, as wide as the words)
            let r = ui.label(RichText::new(format!("Descargando {v}, {pct} %")).size(theme::fs_sm()).color(theme::muted()));
            let bar = egui::Rect::from_min_size(egui::pos2(r.rect.left(), r.rect.bottom() + 2.0), egui::vec2(r.rect.width(), 2.0));
            ui.painter().rect_filled(bar, egui::CornerRadius::same(1), theme::raise2());
            ui.painter().rect_filled(
                egui::Rect::from_min_size(bar.min, egui::vec2(bar.width() * f32::from(pct) / 100.0, 2.0)),
                egui::CornerRadius::same(1),
                theme::accent_fill(),
            );
            r.on_hover_text("Capikoma descarga la versión nueva mientras trabajas. Cuando esté lista, reinicias cuando quieras.");
        }
        Bar::Ready(v, on_quit) => {
            let tip = format!("Instalar Capikoma {v}: se cierra y vuelve a abrirse en unos segundos");
            let quit = if on_quit {
                theme::Btn::quiet("Se instala al cerrar").tip("Elegiste instalarla al cerrar Capikoma. Clic: esperar a que reinicies")
            } else {
                theme::Btn::quiet(update::ON_QUIT).tip("Instalarla cuando cierres Capikoma, sin reiniciar ahora")
            };
            match theme::buttons(ui, vec![theme::Btn::primary(update::RESTART).icon("download").size(Size::Sm).tip(&tip), quit.size(Size::Sm)]) {
                Some(0) => up.install(),
                Some(_) => cmds.extend(s.set_install_on_quit(!on_quit)),
                None => {}
            }
        }
        Bar::Installing(v) => {
            ui.add(egui::Spinner::new().size(13.0).color(theme::muted()));
            ui.label(RichText::new(format!("Instalando {v}")).size(theme::fs_sm()).color(theme::muted()));
        }
        Bar::Failed(tip) => {
            ui.add(theme::icon("triangle-alert", 14.0, theme::stale())).on_hover_text(&tip);
            ui.label(RichText::new("No se pudo actualizar").size(theme::fs_sm()).color(theme::muted())).on_hover_text(&tip);
            if theme::Btn::secondary("Reintentar").icon("refresh-cw").size(Size::Sm).tip(&tip).show(ui).clicked() {
                up.check_now();
            }
        }
    }
    cmds
}

/// Once after an update, under the top bar's right end: Capikoma se actualizó a X, its highlights, Ver novedades.
/// It sits over nothing that matters and goes with its x; no dialog.
pub fn updated_notice(s: &mut State, ctx: &egui::Context) {
    let Some(v) = s.updated_to.clone() else { return };
    let items = crate::changelog::of(crate::changelog::CHANGELOG, &v).map(|e| e.items).unwrap_or_default();
    let (mut see, mut close) = (false, false);
    egui::Area::new(egui::Id::unique("updated-notice")).anchor(egui::Align2::RIGHT_TOP, [-12.0, 52.0]).order(BESIDE_THE_PAGE).show(ctx, |ui| {
        egui::Frame::new()
            .fill(theme::raise())
            .stroke(egui::Stroke::new(1.0, theme::line2()))
            .corner_radius(egui::CornerRadius::same(theme::radius() + 2))
            .shadow(ui.visuals().popup_shadow)
            .inner_margin(egui::Margin::symmetric(16, 14))
            .show(ui, |ui| {
                ui.set_width(330.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("Capikoma se actualizó a {v}")).font(theme::semi(theme::fs_lg())));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        close = theme::Btn::icon_only("x", "Cerrar").size(Size::Sm).show(ui).clicked();
                    });
                });
                ui.add_space(4.0);
                crate::ui::welcome::news_items(ui, &crate::changelog::highlights(&items, 3), theme::fs_sm());
                ui.add_space(8.0);
                see = theme::Btn::secondary("Ver novedades")
                    .icon("sparkles")
                    .size(Size::Sm)
                    .tip("Todo lo que trae esta versión, en el inicio")
                    .show(ui)
                    .clicked();
            });
    });
    if see {
        s.see_news();
    } else if close {
        s.dismiss_updated();
    }
}

/// The bottom line's height.
pub const LINE_H: f32 = 30.0;

/// One quiet line: on the left what runs now, the last job that ended for a moment, or that the live stream is
/// reconnecting; on the right who is around (a click: the PCs) and Trabajos.
pub fn jobs_line(app: &mut CapikomaApp, ui: &mut egui::Ui) -> Vec<Cmd> {
    let mut cmds = vec![];
    let frame = egui::Frame::new().fill(theme::panel()).inner_margin(egui::Margin::symmetric(14, 2)).stroke(egui::Stroke::new(1.0, theme::line()));
    egui::Panel::bottom("jobs").frame(frame).exact_size(LINE_H).show(ui, |ui| {
        // (from the right: Trabajos, who is around, and what runs in what is left; Trabajos last, so Tab reads the line)
        let w = crate::ui::jobs::button_width(&app.state, ui);
        let all = ui.available_rect_before_wrap();
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add_space(w + 8.0);
            cmds.extend(activity(app, ui));
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                let (text, color) = line(&app.state);
                ui.add(egui::Label::new(RichText::new(text).size(theme::fs_sm()).color(color)).truncate());
            });
        });
        let at = egui::Rect::from_min_max(egui::pos2(all.right() - w, all.top()), all.max);
        ui.scope_builder(egui::UiBuilder::new().max_rect(at).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
            crate::ui::jobs::button(&mut app.state, ui)
        });
    });
    cmds
}

/// Who is around and what waits for a GPU, in the work open or the whole studio; a click opens En línea (ui/online.rs).
fn activity(app: &mut CapikomaApp, ui: &mut egui::Ui) -> Vec<Cmd> {
    let work = app.state.nav.work.clone().filter(|_| app.state.config.is_none());
    let line = {
        let s = &app.state;
        let Some(a) = &s.online else { return vec![] };
        a.line(work.as_deref(), crate::library::now_ms(), &|w| s.title(w))
    };
    if line.text.is_empty() {
        return vec![];
    }
    let faces = crate::ui::faces::faces_at(app, work.as_deref(), None, None);
    let font = egui::FontId::proportional(theme::fs_sm());
    let color = if line.starved { theme::stale() } else { theme::muted() };
    // (as wide as it says, at most half of the line: what runs keeps the rest)
    let words = ui.fonts_mut(|f| f.layout_no_wrap(line.text.clone(), font.clone(), color)).size().x;
    let stack = crate::ui::faces::width(faces.len(), 20.0, 60.0);
    let need = words + if stack > 0.0 { stack + 6.0 } else { 0.0 } + if line.starved { 20.0 } else { 0.0 };
    let (rect, r) = ui.allocate_exact_size(egui::vec2(need.min(ui.available_width() * 0.5), 26.0), egui::Sense::click());
    theme::ring(ui, &r);
    let y = rect.center().y;
    let drawn = crate::ui::faces::stack(app, ui, &faces, egui::pos2(rect.right(), y), 20.0, 60.0);
    let mut right = drawn.map_or(rect.right(), |d| d.left() - 6.0);
    if line.starved {
        let at = egui::Rect::from_center_size(egui::pos2(right - 7.0, y), egui::Vec2::splat(14.0));
        theme::icon("triangle-alert", 14.0, theme::stale()).paint_at(ui, at);
        right -= 20.0;
    }
    let width = (right - rect.left()).max(0.0);
    theme::text_fit(ui.painter(), egui::pos2(right, y), egui::Align2::RIGHT_CENTER, &line.text, font, if r.hovered() { theme::text() } else { color }, width);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Quién está en línea, abajo"));
    if r.on_hover_text(&line.tip).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
        crate::ui::online::toggle(ui.ctx(), egui::pos2(rect.right(), rect.top() - 6.0), true);
    }
    vec![]
}

pub fn line(s: &State) -> (String, egui::Color32) {
    match s.save_word {
        crate::unsent::Word::Waiting => return ("Sin guardar: se enviará al volver la conexión".into(), theme::stale()),
        crate::unsent::Word::Saving => return ("Guardando".into(), theme::muted()),
        _ => {}
    }
    let j = &s.jobs;
    // (an editor's own saves aren't work to show)
    let rows = crate::jobs::active_rows(&j.active);
    if let Some(first) = rows.first() {
        let more = rows.len() - 1;
        let what = format!("{} en {} {}", first.what(), first.chapter, first.page);
        return (if more > 0 { format!("{what}, y {more} más en cola") } else { what }, theme::text());
    }
    if let Some((e, _)) = j.ended.as_ref().filter(|(e, _)| !crate::pagestate::quiet_save(e)) {
        return match e.state {
            crate::api::JobState::Done => (format!("Listo: {} en {} {}", e.what(), e.chapter, e.page), theme::muted()),
            _ => (
                format!(
                    "Falló: {} en {} {}.{}",
                    e.what(),
                    e.chapter,
                    e.page,
                    e.error.as_deref().and_then(crate::wording::job_error_es).map(|m| format!(" {m}")).unwrap_or_default()
                ),
                theme::err(),
            ),
        };
    }
    if j.down_since.is_some() {
        return ("Reconectando con el servidor".into(), theme::muted());
    }
    if s.save_word == crate::unsent::Word::Saved {
        return ("Guardado".into(), theme::muted());
    }
    (String::new(), theme::muted())
}

/// The newest toasts, at most three, the newest on top, in the bottom right corner of what the person looks at: on
/// the page, left of its side panel and above its strip, so they never cover a control.
/// How much of the canvas's foot Selección de texto's bar takes.
const PIECES_BAR_H: f32 = 60.0;

pub fn toasts(s: &mut State, ctx: &egui::Context) {
    let lifted = std::mem::take(&mut s.pieces_bar);
    if s.toasts.is_empty() {
        return;
    }
    let (right, bottom) = if s.screen == crate::state::Screen::Page && s.config.is_none() {
        // (Selección de texto's bar sits on the canvas's foot, over this order: above it)
        (crate::ui::page::SIDE_W + 16.0, LINE_H + 122.0 + 12.0 + if lifted { PIECES_BAR_H } else { 0.0 })
    } else {
        (16.0, LINE_H + 12.0)
    };
    // (the Trabajos panel open: beside it; Capibot's conversation docked: left of it, as Trabajos)
    let right = right + chat_room(s);
    let right = if s.jobs.panel.open { right.max(crate::ui::jobs::W + 28.0 + chat_room(s)) } else { right };
    let (mut close, mut undo, mut open, mut again) = (None, None, None, None);
    // (no balance: the scan the person is on, to top it up from the toast)
    let scan = s.me.as_ref().and_then(|m| m.scans.iter().find(|x| Some(x.id) == m.scan).cloned());
    let mut recargo = false;
    // (only an error's or a Deshacer has something to press: the others leave the pointer to the canvas under the window)
    let press = s.toasts_shown().any(|(_, t)| t.error || t.undo.is_some() || t.open.is_some() || t.retry.is_some());
    egui::Area::new(egui::Id::unique("toasts")).anchor(egui::Align2::RIGHT_BOTTOM, [-right, -bottom]).order(BESIDE_THE_PAGE).interactable(press).show(
        ctx,
        |ui| {
            for (i, t) in s.toasts_shown() {
                egui::Frame::new()
                    .fill(theme::raise())
                    .stroke(egui::Stroke::new(1.0, theme::line2()))
                    .corner_radius(egui::CornerRadius::same(theme::radius()))
                    .inner_margin(egui::Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.set_max_width(340.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(t.shown()).size(theme::fs_md()).color(if t.error { theme::err() } else { theme::text() }));
                            if let Some(id) = t.undo
                                && theme::Btn::secondary("Deshacer").show(ui).clicked()
                            {
                                undo = Some(id);
                            }
                            if let Some(path) = &t.open
                                && theme::Btn::secondary("Abrir la carpeta").icon("folder-open").show(ui).clicked()
                            {
                                open = Some((i, path.clone()));
                            }
                            if let Some(cmds) = &t.retry
                                && theme::Btn::secondary("Reintentar").icon("refresh-cw").size(theme::Size::Sm).show(ui).clicked()
                            {
                                again = Some((i, cmds.clone()));
                            }
                            if t.recargar
                                && let Some(sc) = scan.as_ref()
                                && crate::ui::billing::recargar_button(ui, sc, theme::Size::Sm)
                            {
                                (close, recargo) = (Some(i), true);
                            }
                            if (t.error || t.open.is_some()) && theme::Btn::icon_only("x", "Cerrar").show(ui).clicked() {
                                close = Some(i);
                            }
                        });
                    });
                ui.add_space(6.0);
            }
        },
    );
    if let Some(i) = close {
        s.toasts.remove(i);
    }
    if let Some((i, cmds)) = again {
        s.toasts.remove(i);
        s.retry_cmds.extend(cmds);
    }
    if recargo {
        s.recargar();
    }
    if let Some(id) = undo {
        s.undo(id);
    }
    if let Some((i, path)) = open {
        s.toasts.remove(i);
        if !crate::platform::reveal(&path) {
            s.toast(format!("No se pudo abrir la carpeta. Está en {path}"), true);
        }
    }
}

/// What Capibot's conversation takes at the window's right while it's docked: the floating panels go left of it.
pub fn chat_room(s: &State) -> f32 {
    if s.capibot_chat.open && s.nav.work.is_some() { crate::ui::capibot::CHAT_W } else { 0.0 }
}

/// A place in the top bar under the pointer: underlined, so it reads as the link it is.
fn crumb_hover(ui: &egui::Ui, r: &egui::Response) {
    if r.hovered() {
        ui.painter().hline(r.rect.x_range(), r.rect.bottom() - 1.0, egui::Stroke::new(1.0, theme::text()));
    }
}
