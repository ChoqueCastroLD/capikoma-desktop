//! The welcome, at every start: the brand and what Capikoma is, then the account on the left (the sign-in with Capibara,
//! the code, or signed in: Seguir donde lo dejaste with the page, the works opened lately, Ir a las obras), and on the
//! right the update when there is one, what this version brings and a few quiet facts (the server and how fast it
//! answers, the account, this PC's GPU, the studio now). Same look as the sign-in: the columns on the background, no
//! card around the form.

use eframe::egui::{self, Align, Layout, RichText, Vec2};

use crate::app::CapikomaApp;
use crate::changelog;
use crate::library;
use crate::models::{self, Line};
use crate::state::{Cmd, Here, Reach, Screen, jobs_es, names_es};
use crate::theme::{self, Btn, Size};
use crate::ui::login::{self, W as LEFT};
use crate::update;

const RIGHT: f32 = 400.0;
const GAP: f32 = 72.0;
/// The height of the place the update or the Novedades take.
const SLOT_H: f32 = 340.0;
/// An update's rows, each in its spot across its states: title, progress, buttons, line.
const UP_TITLE_H: f32 = 30.0;
const UP_PROGRESS_H: f32 = 26.0;
const UP_BUTTONS_H: f32 = 40.0;
const UP_LINE_H: f32 = 38.0;
/// Items of the version's news shown before Ver todas.
const NEWS: usize = 4;

pub fn draw(app: &mut CapikomaApp, ui: &mut egui::Ui) -> Vec<Cmd> {
    let (mut cmds, mut more, mut more_notice) = (vec![], vec![], vec![]);
    let (avail_w, avail_h) = (ui.available_width(), ui.available_height());
    let wide = avail_w >= LEFT + GAP + RIGHT + 64.0;
    // (the block a little above the middle, where the eye starts; its height from the frame before, the right side's
    // when there are two: the left side grows and shrinks as the form changes, and nothing should jump with it)
    let hid = egui::Id::unique("welcome-height");
    let h = ui.ctx().data(|d| d.get_temp::<f32>(hid)).unwrap_or(480.0);
    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        // (a short window keeps what is left for the tallest form: Salir in view)
        let top_of = |h: f32| ((avail_h - h) * 0.4).min(avail_h - 740.0).max(32.0);
        if !wide {
            ui.add_space(top_of(h));
        }
        let top = ui.cursor().top();
        if wide {
            let margin = ((avail_w - LEFT - GAP - RIGHT) / 2.0).floor();
            // (each column centred on its own height, so the form's steps and the update's states don't move each other)
            let hleft = egui::Id::unique("welcome-height-left");
            let tl = top_of(ui.ctx().data(|d| d.get_temp::<f32>(hleft)).unwrap_or(h));
            let tr = top_of(h);
            ui.with_layout(Layout::left_to_right(Align::Min), |ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.add_space(margin);
                let l = column(ui, LEFT, |ui| {
                    ui.add_space(tl);
                    cmds = left(app, ui);
                })
                .response
                .rect;
                ui.ctx().data_mut(|d| d.insert_temp(hleft, l.height() - tl));
                ui.add_space(GAP);
                let r = column(ui, RIGHT, |ui| {
                    ui.add_space(tr);
                    more = right(app, ui);
                })
                .response
                .rect;
                ui.ctx().data_mut(|d| d.insert_temp(hid, r.height() - tr));
                // (a quiet rule between the two sides, as tall as the taller one)
                let x = l.right() + GAP / 2.0;
                ui.painter().vline(x, l.top() + tl.min(tr)..=l.bottom().max(r.bottom()), egui::Stroke::new(1.0, theme::line()));
            });
        } else {
            let w = (avail_w - 48.0).min(RIGHT);
            ui.with_layout(Layout::left_to_right(Align::Min), |ui| {
                ui.add_space(((avail_w - w) / 2.0).floor());
                column(ui, w, |ui| {
                    cmds = left(app, ui);
                    ui.add_space(40.0);
                    more = right(app, ui);
                });
            });
        }
        if !wide {
            let used = ui.cursor().top() - top;
            ui.ctx().data_mut(|d| d.insert_temp(hid, used));
        }
        ui.add_space(32.0);
        more_notice = super::usage::notice(app, ui);
    });
    cmds.extend(more);
    cmds.extend(more_notice);
    cmds
}

fn column<R>(ui: &mut egui::Ui, w: f32, add: impl FnOnce(&mut egui::Ui) -> R) -> egui::InnerResponse<R> {
    ui.allocate_ui_with_layout(Vec2::new(w, 0.0), Layout::top_down(Align::Min), |ui| {
        ui.set_width(w);
        ui.spacing_mut().item_spacing.x = 8.0;
        add(ui)
    })
}

/// What Capikoma is, in one line under its name.
pub const WHAT: &str = "Traduce, limpia y letrea manga con tu estudio.";

fn left(app: &mut CapikomaApp, ui: &mut egui::Ui) -> Vec<Cmd> {
    ui.horizontal(|ui| {
        theme::logo(ui, 52.0);
        ui.add_space(6.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.add_space(3.0);
            ui.label(RichText::new("Capikoma").font(theme::semi(26.0)));
            ui.label(RichText::new(WHAT).size(theme::fs_sm()).color(theme::muted()));
        });
    });
    ui.add_space(36.0);
    if app.state.screen == Screen::Welcome { signed_in(app, ui) } else { login::account(&mut app.state, ui) }
}

/// Signed in: Hola, the page left last time on this PC (Enter), the works opened lately, then all of them.
fn signed_in(app: &mut CapikomaApp, ui: &mut egui::Ui) -> Vec<Cmd> {
    // (Enter opens the obvious next thing: the page left last time, else the works; not while a field has the keyboard,
    // read before the name's field, which lets go of it on the Enter that saves)
    let enter = ui.memory(|m| m.focused().is_none()) && ui.input(|i| i.key_pressed(egui::Key::Enter));
    let mut cmds = hello(&mut app.state, ui);
    ui.add_space(14.0);
    // (works still on the official server: Descargar mis obras before anything else)
    if app.state.pc_offer && !app.state.on_pc {
        let w = ui.available_width();
        cmds.extend(super::to_pc::card(app, ui, w));
        ui.add_space(18.0);
    }
    // (the cleaning models coming down in the background: said, never in the way)
    models_line(ui);
    // (the scan's Capibot at work: its face from the first screen, the same as the top bar's, its conversation a click away)
    if let Some(r) = app.state.capibot.as_ref().and_then(|s| s.live()).cloned() {
        ui.horizontal(|ui| {
            cmds.extend(crate::ui::capibot::top_face(app, ui));
            crate::ui::capibot::line_one_row(ui, &r, theme::muted());
        });
        ui.add_space(14.0);
    }
    // (a place's link that opened the app: there)
    if app.state.link.is_some() {
        return app.state.follow_link();
    }
    // (the place left here is offered only while it's in the scan the person is on)
    let works = app.state.works.ready();
    let last = app.state.last.clone().filter(|h| works.is_none_or(|l| l.iter().any(|w| w.id == h.work)));
    {
        if let Some(h) = &last {
            if resume_card(app, ui, h).clicked() || enter {
                cmds = app.state.resume();
            }
            ui.add_space(18.0);
        }
        cmds.extend(recent_row(app, ui, last.as_ref().map(|h| h.work.as_str())));
    }
    let w = ui.available_width();
    let go = if last.is_some() {
        Btn::secondary("Ir a las obras").icon("library").size(Size::Lg).width(w).tip("Todas las obras del estudio")
    } else {
        Btn::primary("Ir a las obras").icon("library").size(Size::Lg).width(w).tip("Enter")
    };
    if go.show(ui).clicked() || (enter && last.is_none()) {
        app.state.go_library();
    }
    ui.add_space(24.0);
    // (Capikoma on this PC with no account: nothing to leave; the account is for the paid AI)
    let no_account = app.state.on_pc && app.state.me.as_ref().is_none_or(|m| m.user.is_none());
    if no_account {
        if Btn::secondary("Entrar con tu cuenta").icon("log-in").tip("Para la IA de pago: tus obras siguen en tu PC").show(ui).clicked() {
            cmds.push(Cmd::SignInForPc);
        }
    } else if Btn::secondary("Salir").icon("log-out").tip("Cerrar la sesión en esta PC").show(ui).clicked() {
        cmds = app.state.sign_out();
    }
    cmds
}

/// Hola and the name the studio sees: the pencil edits it right here (Enter saves, Esc leaves it).
fn hello(s: &mut crate::state::State, ui: &mut egui::Ui) -> Vec<Cmd> {
    let mut cmds = vec![];
    let name = s.me.as_ref().and_then(|m| m.user.as_ref()).map(|u| u.username.clone()).unwrap_or_default();
    let Some(e) = &mut s.name_edit else {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            login::title(ui, &if name.is_empty() { "Hola".to_string() } else { format!("Hola, {name}") });
            if !name.is_empty() && Btn::icon_only("pencil", "Cambiar tu nombre: el que ve el estudio").size(Size::Sm).show(ui).clicked() {
                s.name_edit = Some(crate::state::NameEdit { text: name.clone(), fresh: true, ..Default::default() });
            }
        });
        return cmds;
    };
    let (mut save, mut leave) = (false, false);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.label(RichText::new("Hola,").font(theme::semi(theme::fs_2xl())));
        let w = (ui.available_width() - 72.0).max(120.0);
        let r =
            theme::edit(ui, egui::TextEdit::singleline(&mut e.text).font(theme::semi(theme::fs_lg())).char_limit(60).desired_width(w).hint_text("Tu nombre"));
        if e.fresh {
            e.fresh = false;
            r.request_focus();
        }
        save = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        leave = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        save |= Btn::icon_only("check", "Guardar (Enter)").loading(e.busy).show(ui).clicked();
        leave |= Btn::icon_only("x", "Cancelar (Esc)").show(ui).clicked();
    });
    // (its error in its own line, only while editing)
    ui.label(RichText::new(&e.err).size(theme::fs_sm()).color(theme::err()));
    if leave {
        s.name_edit = None;
    } else if save && !e.busy {
        let text = e.text.trim().to_string();
        if text.is_empty() {
            e.err = "Escribe tu nombre.".into();
        } else if text == name {
            s.name_edit = None;
        } else {
            e.err.clear();
            e.busy = true;
            cmds.push(Cmd::SaveName(text));
        }
    }
    cmds
}

/// The cleaning models while they come down (or failed): one quiet line with its share, Reintentar after a failure.
/// Nothing when they're here, nothing that waits for them.
fn models_line(ui: &mut egui::Ui) {
    let Some(v) = models::now() else { return };
    let rows: Vec<&models::Row> = v.rows.iter().take(2).collect();
    if rows.iter().all(|r| r.line == Line::Ready) {
        return;
    }
    let failed = rows.iter().find_map(|r| if let Line::Failed(f) = &r.line { Some(f.clone()) } else { None });
    let share = rows.iter().find_map(|r| if let Line::Downloading(f) = r.line { Some(f) } else { None });
    let (text, c) = match (&failed, share) {
        (Some(f), _) => (format!("No se pudieron bajar las herramientas de limpieza: {f}"), theme::err()),
        (None, Some(f)) => {
            (format!("Bajando las herramientas de limpieza con IA, {} %. Puedes trabajar mientras.", (f * 100.0).floor() as u32), theme::muted())
        }
        (None, None) => ("Bajando las herramientas de limpieza con IA. Puedes trabajar mientras.".to_string(), theme::muted()),
    };
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(text).size(theme::fs_sm()).color(c));
        if failed.is_some() && Btn::quiet("Reintentar").icon("refresh-cw").size(Size::Sm).show(ui).clicked() {
            models::download_cleaning();
        }
    });
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(500));
    ui.add_space(10.0);
}

/// Seguir donde lo dejaste: the page's picture, the work, its chapter and page, and when; one click (or Enter).
fn resume_card(app: &mut CapikomaApp, ui: &mut egui::Ui, h: &Here) -> egui::Response {
    let w = ui.available_width();
    let (thumb_w, thumb_h) = (58.0, 82.0);
    let (rect, r) = ui.allocate_exact_size(Vec2::new(w, thumb_h + 20.0), egui::Sense::click());
    let says = [h.chapter.as_str(), h.page.as_deref().unwrap_or_default()].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(", ");
    let r = r.on_hover_text(format!("{says}\nEnter")).on_hover_cursor(egui::CursorIcon::PointingHand);
    let p = ui.painter().clone();
    let fill = if r.hovered() || r.is_pointer_button_down_on() { theme::raise() } else { theme::panel2() };
    p.rect(rect, egui::CornerRadius::same(theme::radius() + 2), fill, egui::Stroke::new(1.0, theme::line2()), egui::StrokeKind::Inside);
    if r.has_focus() && theme::keyboard_focus(ui.ctx()) {
        p.rect_stroke(rect.expand(2.0), egui::CornerRadius::same(theme::radius() + 4), egui::Stroke::new(2.0, theme::focus()), egui::StrokeKind::Outside);
    }
    let pic = egui::Rect::from_min_size(rect.min + Vec2::splat(10.0), Vec2::new(thumb_w, thumb_h));
    match last_pic(app, ui, h, thumb_w) {
        Some(url) => crate::ui::sidebar::cover_pic(app, ui, &url, pic),
        None => {
            p.rect_filled(pic, egui::CornerRadius::same(3), theme::raise());
        }
    }
    let x = pic.right() + 14.0;
    let tw = rect.right() - x - 36.0;
    let mut y = rect.top() + 16.0;
    p.text(egui::pos2(x, y), egui::Align2::LEFT_TOP, "Seguir donde lo dejaste", egui::FontId::proportional(theme::fs_sm()), theme::muted());
    y += theme::fs_sm() + 6.0;
    let t = theme::text_fit(&p, egui::pos2(x, y), egui::Align2::LEFT_TOP, &h.title, theme::semi(theme::fs_lg()), theme::text(), tw);
    y = t.bottom() + 5.0;
    let place = [Some(h.chapter.clone()).filter(|c| !c.is_empty()), h.page.clone()].into_iter().flatten().collect::<Vec<_>>();
    let when = library::ago_es(h.at, library::now_ms());
    let parts: Vec<String> = place.into_iter().chain((!when.is_empty()).then_some(when)).collect();
    theme::facts_in(&p, egui::pos2(x, y), &parts, theme::fs_sm(), theme::muted(), tw);
    // (where the click goes)
    let ic = theme::icon("arrow-right", 18.0, if r.hovered() { theme::text() } else { theme::muted() });
    ic.paint_at(ui, egui::Rect::from_center_size(egui::pos2(rect.right() - 22.0, rect.center().y), Vec2::splat(18.0)));
    r
}

/// The picture of the page left (its raw), or the work's cover when it was a chapter.
fn last_pic(app: &CapikomaApp, ui: &egui::Ui, h: &Here, css: f32) -> Option<String> {
    let w = theme::thumb_w(ui, css);
    let (path, q) = match &h.page {
        Some(pg) => crate::api::img_path(&h.work, &h.chapter, pg, "raw", w, h.v),
        None => {
            let c = app.state.works.ready()?.iter().find(|x| x.id == h.work)?.cover.clone()?;
            crate::api::img_path(&h.work, &c.ch, &c.pg, "raw", w, c.v)
        }
    };
    Some(app.client.url(&path, &q))
}

/// The works opened lately on this PC (not the one in the card above), as a row of small covers; a click opens one.
fn recent_row(app: &mut CapikomaApp, ui: &mut egui::Ui, skip: Option<&str>) -> Vec<Cmd> {
    let Some(works) = app.state.works.ready() else { return vec![] };
    let shown: Vec<(String, String, Option<String>)> = app
        .state
        .prefs
        .recent
        .iter()
        .filter(|r| Some(r.work.as_str()) != skip)
        .filter_map(|r| works.iter().find(|w| w.id == r.work))
        .take(4)
        .map(|w| {
            let url = w.cover.as_ref().map(|c| {
                let (path, q) = crate::api::img_path(&w.id, &c.ch, &c.pg, "raw", theme::thumb_w(ui, 72.0), c.v);
                app.client.url(&path, &q)
            });
            (w.id.clone(), w.name().to_string(), url)
        })
        .collect();
    if shown.is_empty() {
        return vec![];
    }
    let mut open = None;
    ui.label(RichText::new("Abiertas hace poco").size(theme::fs_sm()).color(theme::muted()));
    ui.add_space(2.0);
    let (cw, ch, gap) = (72.0, 100.0, 10.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for (id, name, url) in &shown {
            let (rect, r) = ui.allocate_exact_size(Vec2::new(cw, ch + 22.0), egui::Sense::click());
            let pic = egui::Rect::from_min_size(rect.min, Vec2::new(cw, ch));
            match url {
                Some(u) => crate::ui::sidebar::cover_pic(app, ui, u, pic),
                None => {
                    ui.painter().rect_filled(pic, egui::CornerRadius::same(3), theme::panel2());
                }
            }
            if r.hovered() {
                ui.painter().rect_stroke(pic, egui::CornerRadius::same(3), egui::Stroke::new(1.0, theme::line2()), egui::StrokeKind::Outside);
            }
            if r.has_focus() && theme::keyboard_focus(ui.ctx()) {
                ui.painter().rect_stroke(pic.expand(2.0), egui::CornerRadius::same(5), egui::Stroke::new(2.0, theme::focus()), egui::StrokeKind::Outside);
            }
            let c = if r.hovered() { theme::name_hover() } else { theme::muted() };
            theme::text_fit(
                ui.painter(),
                egui::pos2(rect.left(), pic.bottom() + 5.0),
                egui::Align2::LEFT_TOP,
                name,
                egui::FontId::proportional(theme::fs_sm()),
                c,
                cw,
            );
            if r.on_hover_text(name).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                open = Some(id.clone());
            }
        }
    });
    ui.add_space(16.0);
    match open {
        Some(id) => app.state.open_work(&id),
        None => vec![],
    }
}

/// The right column: one place of a fixed height holds the update when there is one and what this version brings when
/// there isn't, so nothing in the column moves as an update comes or goes.
fn right(app: &mut CapikomaApp, ui: &mut egui::Ui) -> Vec<Cmd> {
    let mut cmds = vec![];
    let up = update::view(&app.updates.state(), app.state.prefs.install_on_quit);
    let w = ui.available_width();
    ui.allocate_ui_with_layout(Vec2::new(w, SLOT_H), Layout::top_down(Align::Min), |ui| {
        ui.set_min_size(Vec2::new(w, SLOT_H));
        ui.set_max_height(SLOT_H);
        egui::ScrollArea::vertical().id_salt("welcome-slot").max_height(SLOT_H).auto_shrink([false, false]).show(ui, |ui| {
            if up.title.is_some() {
                update_block(app, ui, &up, &mut cmds);
            } else if app.state.first_run {
                intro(ui);
            } else {
                news(app, ui);
            }
        });
    });
    ui.add_space(14.0);
    rule(ui);
    ui.add_space(14.0);
    facts(app, ui, up.title.is_none().then_some(up.line).flatten());
    cmds
}

fn rule(ui: &mut egui::Ui) {
    let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), egui::Sense::hover());
    ui.painter().hline(r.x_range(), r.center().y, egui::Stroke::new(1.0, theme::line()));
}

/// The first time on this PC: what Capikoma is and how a chapter goes, instead of what changed since a version the
/// person never had.
fn intro(ui: &mut egui::Ui) {
    ui.label(RichText::new("Así se hace un capítulo").font(theme::semi(theme::fs_xl())));
    ui.add_space(4.0);
    ui.label(RichText::new("Tú, tu equipo y la IA, en la misma página a la vez.").size(theme::fs_sm()).color(theme::muted()));
    ui.add_space(12.0);
    news_items(
        ui,
        &[
            "**Sube la raw.** Arrastra las páginas, una carpeta o un ZIP a la obra.".to_string(),
            "**Limpia.** La IA borra las letras y redibuja el fondo; tú retocas lo que haga falta.".to_string(),
            "**Traduce.** Escribe el guion globo por globo, o deja que la IA lo proponga y corrígelo.".to_string(),
            "**Letrea y revisa.** El texto entra en sus globos con las fuentes de la obra, y apruebas la página.".to_string(),
            "**O que lo haga Capibot.** El agente de Capikoma hace el capítulo entero; le pones un tope de gasto y le hablas mientras trabaja.".to_string(),
        ],
        theme::fs_md(),
    );
}

/// This version's news: "Capikoma se actualizó a X" the first time after an update, its date, the first items and
/// Ver todas for the rest.
fn news(app: &mut CapikomaApp, ui: &mut egui::Ui) {
    let Some(mut e) = changelog::current() else { return };
    let fresh = app.state.updated_to.as_deref() == Some(e.version.as_str());
    // (Estable can jump over versions Experimental saw one by one: all of what's new since the last one here)
    if let Some(from) = app.state.updated_from.as_deref().filter(|_| fresh) {
        e.items = changelog::since(from, &e.version);
    }
    let title = if fresh { format!("Capikoma se actualizó a {}", e.version) } else { format!("Novedades de la versión {}", e.version) };
    ui.label(RichText::new(title).font(theme::semi(theme::fs_xl())));
    if !e.date.is_empty() {
        ui.label(RichText::new(changelog::date_es(&e.date)).size(theme::fs_sm()).color(theme::muted()));
    }
    ui.add_space(10.0);
    let all = app.state.news_all || e.items.len() <= NEWS + 1;
    news_items(ui, if all { &e.items } else { &e.items[..NEWS] }, theme::fs_md());
    if !all {
        ui.add_space(2.0);
        let more = format!("Ver las {} novedades", e.items.len());
        if Btn::quiet(&more).icon("chevron-down").size(Size::Sm).show(ui).clicked() {
            app.state.news_all = true;
        }
    }
}

/// A version's items: each after a small mark, its lead or its **marked** words heavier, wrapped under itself.
pub fn news_items(ui: &mut egui::Ui, list: &[String], size: f32) {
    for it in list {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let (r, _) = ui.allocate_exact_size(Vec2::new(14.0, size + 4.0), egui::Sense::hover());
            ui.painter().circle_filled(egui::pos2(r.left() + 3.0, r.center().y), 2.0, theme::accent());
            let mut job = egui::text::LayoutJob::default();
            for (t, heavy) in changelog::spans(it) {
                let font = if heavy { theme::semi(size) } else { egui::FontId::proportional(size) };
                job.append(
                    &t,
                    0.0,
                    egui::TextFormat { font_id: font, color: if heavy { theme::text() } else { theme::text().gamma_multiply(0.86) }, ..Default::default() },
                );
            }
            job.wrap.max_width = ui.available_width();
            ui.add(egui::Label::new(job).wrap());
        });
        ui.add_space(4.0);
    }
}

/// A row of the update's place: `h` points high whatever is in it (nothing, in the states that don't have it).
fn fixed_row(ui: &mut egui::Ui, h: f32, add: impl FnOnce(&mut egui::Ui)) {
    let w = ui.available_width();
    ui.allocate_ui_with_layout(Vec2::new(w, h), Layout::top_down(Align::Min), |ui| {
        ui.set_min_size(Vec2::new(w, h));
        ui.set_max_height(h);
        add(ui);
    });
}

/// A new version, in the Novedades' place: its title, how far the download is, Reiniciar para actualizar with Al cerrar
/// Capikoma, the line under them (an error explained, the updater's words in its tooltip), each in its reserved spot;
/// then its notes.
fn update_block(app: &mut CapikomaApp, ui: &mut egui::Ui, up: &update::View, cmds: &mut Vec<Cmd>) {
    fixed_row(ui, UP_TITLE_H, |ui| {
        if let Some(t) = &up.title {
            ui.add(egui::Label::new(RichText::new(t).font(theme::semi(theme::fs_xl()))).truncate());
        }
    });
    fixed_row(ui, UP_PROGRESS_H, |ui| {
        if let Some((p, words)) = &up.progress {
            let w = ui.available_width();
            let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 4.0), egui::Sense::hover());
            ui.painter().rect_filled(rect, egui::CornerRadius::same(2), theme::raise2());
            ui.painter().rect_filled(egui::Rect::from_min_size(rect.min, Vec2::new(w * p, 4.0)), egui::CornerRadius::same(2), theme::accent_fill());
            ui.add_space(2.0);
            ui.label(RichText::new(words).size(theme::fs_sm()).color(theme::muted()));
        }
    });
    fixed_row(ui, UP_BUTTONS_H, |ui| {
        if up.buttons.is_empty() {
            return;
        }
        let items = up
            .buttons
            .iter()
            .enumerate()
            .map(|(i, (label, a))| {
                let b = if i == 0 { Btn::primary(label) } else { Btn::secondary(label) };
                let b = match a {
                    update::Action::Install => b.icon("download").tip("Enter"),
                    update::Action::Retry => b.icon("refresh-cw"),
                    update::Action::OnQuit(true) => b.tip("Instalarla cuando cierres Capikoma, sin reiniciar ahora"),
                    update::Action::OnQuit(false) => b.tip("Esperar a que reinicies"),
                };
                b.size(Size::Lg)
            })
            .collect();
        let mut clicked = theme::buttons(ui, items);
        // (Enter restarts into a ready version when nothing else has the keyboard and nobody is signed in to go on)
        let ready = up.buttons.first().is_some_and(|(_, a)| *a == update::Action::Install);
        if ready && !app.state.signed_in() && ui.memory(|m| m.focused().is_none()) && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            clicked = Some(0);
        }
        if let Some(i) = clicked
            && let Some(on) = update::act(app.updates.as_ref(), up.buttons[i].1)
        {
            cmds.extend(app.state.set_install_on_quit(on));
        }
    });
    fixed_row(ui, UP_LINE_H, |ui| {
        if let Some((text, err)) = &up.line {
            let r = ui.add(egui::Label::new(RichText::new(text).size(theme::fs_sm()).color(if *err { theme::err() } else { theme::muted() })).wrap());
            if let Some(d) = &up.detail {
                r.on_hover_text(d);
            }
        }
    });
    if !up.notes.is_empty() {
        ui.add_space(4.0);
        news_items(ui, &up.notes, theme::fs_sm());
    }
}

/// The quiet facts, in two columns: what it is, how it is.
fn facts(app: &mut CapikomaApp, ui: &mut egui::Ui, checking: Option<(String, bool)>) {
    let s = &app.state;
    let host = app.client.base().split_once("://").map_or(app.client.base(), |(_, h)| h).to_string();
    let (reach, reach_c) = match &s.reach {
        Reach::Unknown => ("comprobando".to_string(), theme::muted()),
        Reach::Ms(ms) => (format!("responde en {} ms", (*ms).max(1)), theme::muted()),
        Reach::Down(_) => ("sin respuesta".to_string(), theme::err()),
    };
    // (the server is said only when it doesn't answer: otherwise it's a detail nobody needs on the welcome)
    let mut rows: Vec<(&str, Vec<(String, egui::Color32)>)> = vec![];
    if matches!(s.reach, Reach::Down(_)) {
        rows.push(("Servidor", vec![(host, theme::text()), (reach, reach_c)]));
    }
    // (this PC's card, and what its worker does for the studio)
    // (lending this PC's GPU to a studio needs an account: without one here, nothing to say about its token)
    let here = crate::ui::config::here().filter(|h| !((s.on_pc || s.pc_coming) && h.line.starts_with("Falta el token")));
    match (&app.gpu, &here) {
        (Some(g), Some(h)) => rows.push(("GPU", vec![(g.clone(), theme::text()), (h.line.clone(), crate::ui::config::here_color(h))])),
        (Some(g), None) => rows.push(("GPU", vec![(g.clone(), theme::text())])),
        (None, Some(h)) => rows.push(("GPU", vec![(h.line.clone(), crate::ui::config::here_color(h))])),
        (None, None) => {}
    }
    if s.signed_in() {
        rows.push(("Estudio", vec![(jobs_es(s.jobs.active.len()), theme::text())]));
        if let Some(a) = &s.online {
            let (people, agents) = a.others();
            rows.push(("En línea", vec![(if people.is_empty() { "Nadie más ahora".into() } else { names_es(&people) }, theme::text())]));
            if !agents.is_empty() {
                rows.push(("Agentes", vec![(names_es(&agents), theme::text())]));
            }
        }
    }
    let mut check = false;
    // (each fact as tall as its text, one or two lines, and the same air under it: these are facts, not controls)
    const KEY_W: f32 = 66.0;
    const AIR: f32 = 8.0;
    ui.spacing_mut().interact_size.y = theme::fs_sm();
    ui.spacing_mut().item_spacing.y = 0.0;
    let key = |ui: &mut egui::Ui, k: &str, align: Align| {
        ui.allocate_ui_with_layout(Vec2::new(KEY_W, 0.0), Layout::left_to_right(align), |ui| {
            ui.set_min_width(KEY_W);
            ui.label(RichText::new(k).size(theme::fs_sm()).color(theme::muted()));
        });
    };
    ui.horizontal(|ui| {
        key(ui, "Versión", Align::Center);
        ui.label(RichText::new(crate::version()).size(theme::fs_sm()));
        if app.state.prefs.update_channel == update::Channel::Experimental {
            ui.label(RichText::new("Canal experimental").size(theme::fs_sm()).color(theme::muted()));
        }
        // (the reload stays where it is whatever the updater is doing; what it says goes after it, in the row's free end)
        if app.updates.supported() {
            ui.add_space(-6.0);
            let when = app.updates.last_check().map(|t| library::ago_es(t, library::now_ms()));
            let tip = match when {
                Some(w) => format!("Buscar actualizaciones (la última vez: {w})"),
                None => "Buscar actualizaciones".to_string(),
            };
            let busy = checking.is_some().then_some("Ya está buscando");
            check = Btn::icon_only("refresh-cw", &tip).size(Size::Sm).disabled(busy).show(ui).clicked();
        }
        if let Some((t, err)) = &checking {
            ui.label(RichText::new(t).size(theme::fs_sm()).color(if *err { theme::err() } else { theme::muted() }));
        }
    });
    ui.add_space(AIR);
    for (k, vals) in rows {
        ui.horizontal_top(|ui| {
            key(ui, k, Align::TOP);
            let mut job = egui::text::LayoutJob::default();
            for (i, (v, c)) in vals.into_iter().enumerate() {
                // (a second value is the first one's state: after a comma)
                let v = if i == 0 { v } else { format!(", {v}") };
                job.append(&v, 0.0, egui::TextFormat::simple(egui::FontId::proportional(theme::fs_sm()), c));
            }
            ui.allocate_ui(Vec2::new(RIGHT - 90.0, 0.0), |ui| ui.add(egui::Label::new(job).wrap()));
        });
        ui.add_space(AIR);
    }
    if check {
        app.updates.check_now();
    }
}
