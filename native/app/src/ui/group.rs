//! A Group's window (groups.rs): its people and what each may do, inviting by email or by its link, removing someone,
//! leaving. And Crear o unirme a un grupo.

use eframe::egui::{self, RichText, Vec2};

use crate::api::{GroupInfo, GroupMember};
use crate::app::CapikomaApp;
use crate::groups::{Join, View};
use crate::state::{Cmd, Dialog, Load};
use crate::theme::{self, Btn, Size};

const W: f32 = 560.0;
const ROW: f32 = 40.0;
const FACE: f32 = 28.0;

/// What a Group is, in one line (Crea tu grupo and Crear o unirme say it too).
pub const WHAT: &str = "Un grupo es tu equipo en Capikoma: sus obras, su saldo y sus fuentes.";

fn muted(ui: &mut egui::Ui, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).size(theme::fs_sm()).color(theme::muted())).wrap());
}

fn section(ui: &mut egui::Ui, title: &str) {
    ui.label(RichText::new(title).font(theme::semi(theme::fs_md())));
    ui.add_space(4.0);
    let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), egui::Sense::hover());
    ui.painter().rect_filled(r, 0.0, theme::line2());
    ui.add_space(4.0);
}

/// The window. -> closed.
pub fn window(app: &mut CapikomaApp, ui: &mut egui::Ui, v: &View, cmds: &mut Vec<Cmd>) -> bool {
    ui.set_width(W);
    ui.label(RichText::new(&v.name).font(theme::semi(theme::fs_xl())));
    ui.add_space(2.0);
    muted(ui, WHAT);
    ui.add_space(14.0);
    match &v.load {
        Load::Ready(g) => {
            // (the link asked for has come: copied now)
            if v.copy
                && let Some(link) = &g.enlace
            {
                ui.ctx().copy_text(link.clone());
                if let Some(Dialog::Group(x)) = &mut app.state.dialog {
                    x.copy = false;
                }
                app.state.toast("Enlace copiado: compártelo con quien quieras invitar", false);
            }
            egui::ScrollArea::vertical().max_height(520.0).auto_shrink([false, true]).show(ui, |ui| {
                members(app, ui, v, g, cmds);
                if g.puede_invitar {
                    ui.add_space(18.0);
                    invite(app, ui, v, g, cmds);
                }
            });
        }
        Load::Failed(e) => {
            ui.label(RichText::new(e).size(theme::fs_md()).color(theme::err()));
            ui.add_space(8.0);
            if Btn::secondary("Reintentar").icon("refresh-cw").size(Size::Sm).show(ui).clicked() {
                if let Some(Dialog::Group(x)) = &mut app.state.dialog {
                    x.load = Load::Loading;
                }
                cmds.push(Cmd::Group(v.id));
            }
        }
        _ => {
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().size(14.0).color(theme::muted()));
                ui.label(RichText::new("Leyendo el grupo").size(theme::fs_md()).color(theme::muted()));
            });
        }
    }
    ui.add_space(16.0);
    let owner = matches!(&v.load, Load::Ready(g) if g.es_dueno);
    let mut close = false;
    ui.horizontal(|ui| {
        // (the owner doesn't leave: the group is theirs)
        if !owner && matches!(v.load, Load::Ready(_)) {
            if v.leaving {
                let items = vec![Btn::danger("Sí, salir del grupo").icon("log-out").loading(v.busy), Btn::secondary("No")];
                match theme::buttons(ui, items) {
                    Some(0) => cmds.extend(app.state.group_leave()),
                    Some(_) => {
                        if let Some(Dialog::Group(x)) = &mut app.state.dialog {
                            x.leaving = false;
                        }
                    }
                    None => {}
                }
                muted(ui, "Dejarás de ver sus obras.");
            } else if Btn::secondary("Salir del grupo").icon("log-out").tip("Dejar este grupo: sus obras ya no se verán en tu cuenta").show(ui).clicked() {
                cmds.extend(app.state.group_leave());
            }
        }
        theme::at_right(ui, "group-close", |ui| {
            close = Btn::secondary("Cerrar").tip("Esc").show(ui).clicked();
        });
    });
    close
}

fn members(app: &mut CapikomaApp, ui: &mut egui::Ui, v: &View, g: &GroupInfo, cmds: &mut Vec<Cmd>) {
    section(ui, &format!("Miembros ({})", g.miembros.len()));
    for m in &g.miembros {
        member(app, ui, v, g, m, cmds);
    }
}

fn member(app: &mut CapikomaApp, ui: &mut egui::Ui, v: &View, g: &GroupInfo, m: &GroupMember, cmds: &mut Vec<Cmd>) {
    let editable = g.es_dueno && !m.es_dueno;
    ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), ROW), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.set_min_height(ROW);
        let (face, _) = ui.allocate_exact_size(Vec2::splat(FACE), egui::Sense::hover());
        let pic = m.image_url.as_deref().and_then(|u| crate::ui::faces::pic(&mut app.images, &app.client, ui.ctx(), u));
        crate::ui::faces::paint_person(ui, face, &m.nombre, &m.id.to_string(), pic.as_ref());
        ui.add_space(4.0);
        ui.add(egui::Label::new(RichText::new(&m.nombre).size(theme::fs_md())).truncate());
        theme::at_right(ui, &format!("member-{}", m.id), |ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            if !editable {
                ui.label(RichText::new(crate::groups::may_said(m)).size(theme::fs_sm()).color(theme::muted()));
                return;
            }
            if v.removing == Some(m.id) {
                let items = vec![Btn::danger("Quitar").size(Size::Sm).loading(v.busy), Btn::secondary("Cancelar").size(Size::Sm)];
                match theme::buttons(ui, items) {
                    Some(0) => cmds.extend(app.state.group_remove(m.id)),
                    Some(_) => {
                        if let Some(Dialog::Group(x)) = &mut app.state.dialog {
                            x.removing = None;
                        }
                    }
                    None => {}
                }
                // (the scroll bar's room)
                ui.add_space(8.0);
                return;
            }
            let (mut usar, mut gastar, mut invitar) = (m.usar, m.gastar, m.invitar);
            let mut changed = theme::check(ui, &mut usar, "Usar", true).on_hover_text("Trabaja en las obras del grupo").changed();
            changed |= theme::check(ui, &mut gastar, "Gastar", true).on_hover_text("Usa la IA de pago con el saldo del grupo").changed();
            changed |= theme::check(ui, &mut invitar, "Invitar", true).on_hover_text("Suma gente al grupo").changed();
            if changed {
                cmds.extend(app.state.group_member(m.id, usar, gastar, invitar));
            }
            if Btn::icon_only("user-x", "Quitar del grupo").size(Size::Sm).show(ui).clicked() {
                cmds.extend(app.state.group_remove(m.id));
            }
        });
    });
}

fn invite(app: &mut CapikomaApp, ui: &mut egui::Ui, v: &View, g: &GroupInfo, cmds: &mut Vec<Cmd>) {
    section(ui, "Invitar");
    muted(ui, "Le llega un correo. Si entra en Capikoma con ese correo, ya estará en el grupo.");
    ui.add_space(8.0);
    let mut email = v.email.clone();
    let mut go = false;
    ui.horizontal(|ui| {
        let r = theme::edit(
            ui,
            egui::TextEdit::singleline(&mut email)
                .hint_text("correo@ejemplo.com")
                .margin(egui::Margin::symmetric(12, 0))
                .align(egui::Align2::LEFT_CENTER)
                .min_size(egui::vec2(0.0, theme::H))
                .desired_width(W - 190.0),
        );
        go = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        go |= Btn::primary("Mandar invitación").icon("send").loading(v.sending).tip("Enter").show(ui).clicked();
    });
    if email != v.email
        && let Some(Dialog::Group(x)) = &mut app.state.dialog
    {
        x.email = email;
        x.email_err.clear();
    }
    theme::error_line(ui, &v.email_err);
    if go {
        cmds.extend(app.state.group_invite_email());
    }
    muted(ui, "O comparte el enlace del grupo. Quien lo pegue en Unirme a un grupo entra. Vale 7 días.");
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        if let Some(link) = &g.enlace {
            ui.add(egui::Label::new(RichText::new(link).size(theme::fs_sm()).color(theme::muted())).truncate());
        }
        theme::at_right(ui, "group-link", |ui| {
            if Btn::secondary("Copiar enlace").icon("link").loading(v.copy).tip("Copiar el enlace de invitación").show(ui).clicked() {
                match &g.enlace {
                    Some(link) => {
                        ui.ctx().copy_text(link.clone());
                        app.state.toast("Enlace copiado: compártelo con quien quieras invitar", false);
                    }
                    None => cmds.extend(app.state.group_link()),
                }
            }
        });
    });
    if g.invitaciones.is_empty() {
        return;
    }
    ui.add_space(14.0);
    section(ui, "Invitaciones por correo esperando");
    for i in &g.invitaciones {
        pending(app, ui, &i.correo, i.vence, i.id, cmds);
    }
}

fn pending(app: &mut CapikomaApp, ui: &mut egui::Ui, who: &str, until: u64, id: u64, cmds: &mut Vec<Cmd>) {
    ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), 36.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.set_min_height(36.0);
        ui.add(egui::Label::new(RichText::new(who).size(theme::fs_md())).truncate());
        theme::at_right(ui, &format!("invite-{id}"), |ui| {
            ui.label(RichText::new(format!("Vence el {}", crate::state::date_es(until))).size(theme::fs_sm()).color(theme::muted()));
            if Btn::icon_only("x", "Quitar la invitación").size(Size::Sm).show(ui).clicked() {
                cmds.extend(app.state.group_revoke(id));
            }
        });
    });
}

/// Crear o unirme a un grupo. -> closed.
pub fn join_window(app: &mut CapikomaApp, ui: &mut egui::Ui, j: &Join, cmds: &mut Vec<Cmd>) -> bool {
    ui.set_width(440.0);
    ui.label(RichText::new("Crear o unirme a un grupo").font(theme::semi(theme::fs_xl())));
    ui.add_space(2.0);
    muted(ui, WHAT);
    ui.add_space(14.0);
    let (mut name, mut link) = (j.name.clone(), j.link.clone());
    let r = theme::field(ui, "Nombre del grupo nuevo", &mut name, "Mi grupo", &j.name_err, 440.0);
    let mut make = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
    make |= Btn::primary("Crear el grupo").icon("users").loading(j.busy && !j.name.trim().is_empty()).tip("Serás su dueño").show(ui).clicked();
    ui.add_space(18.0);
    let r = theme::field(ui, "¿Te invitaron? Pega el enlace", &mut link, "Pega aquí el enlace", &j.link_err, 440.0);
    let mut join = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
    join |= Btn::secondary("Unirme").icon("user-plus").loading(j.busy && j.name.trim().is_empty()).show(ui).clicked();
    if let Some(Dialog::GroupJoin(x)) = &mut app.state.dialog {
        if x.name != name {
            (x.name, x.name_err) = (name, String::new());
        }
        if x.link != link {
            (x.link, x.link_err) = (link, String::new());
        }
    }
    if make {
        cmds.extend(app.state.join_dialog_create());
    } else if join {
        cmds.extend(app.state.join_dialog_join());
    }
    ui.add_space(16.0);
    let mut close = false;
    ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), theme::H), egui::Layout::right_to_left(egui::Align::Center), |ui| {
        close = Btn::secondary("Cerrar").tip("Esc").show(ui).clicked();
    });
    close
}
