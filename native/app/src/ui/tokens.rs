//! Nuevo token and Editar: the small sheet; created, its secret shown once.

use eframe::egui::{self, RichText, Vec2};

use crate::state::{Cmd, Dialog, State};
use crate::theme::{self, Btn, Seg};
use crate::tokens::{self, Sheet, Works};

const W: f32 = 700.0;
/// The works' list's height: the sheet stays on a small window.
const WORKS_H: f32 = 92.0;

fn label(ui: &mut egui::Ui, text: &str) {
    ui.add_space(6.0);
    ui.label(RichText::new(text).font(theme::semi(theme::fs_md())));
    ui.add_space(2.0);
}

fn muted(ui: &mut egui::Ui, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).size(theme::fs_sm()).color(theme::muted())).wrap());
}

/// Once made: the warning and one button. The token itself isn't drawn: it can't end up in a screenshot.
fn made(s: &mut State, ui: &mut egui::Ui, d: &Sheet) -> bool {
    ui.set_width(W);
    ui.label(RichText::new("Token creado").font(theme::semi(theme::fs_xl())));
    ui.add_space(6.0);
    ui.add(
        egui::Label::new(
            RichText::new(format!("Cópialo ahora: «{}» no se vuelve a mostrar. Si lo pierdes, revócalo y crea otro.", d.name)).size(theme::fs_md()),
        )
        .wrap(),
    );
    ui.add_space(4.0);
    muted(ui, "Pégaselo a tu agente cuando te lo pida. Quien lo tenga puede hacer lo que este token permite: no lo pegues en ningún otro lado.");
    ui.add_space(12.0);
    let mut done = false;
    ui.horizontal(|ui| {
        let copy = if d.copied { Btn::secondary("Copiado") } else { Btn::primary("Copiar el token") };
        if copy.icon(if d.copied { "check" } else { "copy" }).tip("Copiar el token para pegárselo a tu agente").show(ui).clicked()
            && let Some(secret) = &d.made
        {
            ui.ctx().copy_text(secret.clone());
            if let Some(Dialog::Token(x)) = &mut s.dialog {
                x.copied = true;
            }
            s.toast("Token copiado: pégaselo a tu agente", false);
        }
        theme::at_right(ui, "token-made-done", |ui| {
            done = Btn::secondary("Listo").tip("Cerrar: el token ya no se vuelve a mostrar").show(ui).clicked();
        });
    });
    done
}

/// The sheet's inside. -> (save pressed, cancel pressed).
pub fn sheet(s: &mut State, ui: &mut egui::Ui, d: &Sheet) -> (bool, bool) {
    if d.made.is_some() {
        return (false, made(s, ui, d));
    }
    ui.set_width(W);
    let mut f = d.clone();
    ui.label(RichText::new(if d.editing.is_some() { "Editar el token" } else { "Nuevo token" }).font(theme::semi(theme::fs_xl())));
    if d.editing.is_some() {
        ui.add_space(2.0);
        muted(ui, "Cambia en vivo, con el mismo token: su agente sigue sin que le des otro.");
    }
    ui.add_space(8.0);
    let mut save = false;
    // (the buttons always in sight: what doesn't fit on a small window scrolls)
    let room = (ui.ctx().content_rect().height() - 150.0).max(240.0);
    egui::ScrollArea::vertical().id_salt("token-sheet").max_height(room).auto_shrink([false, true]).show(ui, |ui| {
        ui.set_width(W - 14.0);
        ui.spacing_mut().item_spacing.y = 2.0;
        // ---- its name, its end
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(Vec2::new(W - 290.0, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.set_width(W - 290.0);
                let r = theme::field(ui, "Nombre", &mut f.name, "Claude en mi PC", &d.err, W - 290.0);
                save = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            });
            ui.add_space(12.0);
            ui.vertical(|ui| {
                ui.set_min_width(240.0);
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                ui.label(RichText::new("Caduca").size(theme::fs_sm()).color(theme::muted()));
                ui.add_space(4.0);
                if d.editing.is_none() {
                    let items = [(Seg::Text("Nunca"), "", d.days == 0), (Seg::Text("7 días"), "", d.days == 7), (Seg::Text("30 días"), "", d.days == 30)];
                    if let Some(i) = theme::group(ui, &items) {
                        f.days = [0, 7, 30][i];
                    }
                } else {
                    ui.label(RichText::new(tokens::ends_es(d.expires, crate::library::now_ms()).unwrap_or_else(|| "Nunca".into())).size(theme::fs_md()));
                }
            });
        });
        // ---- the works
        label(ui, "Obras");
        let items = [
            (Seg::Text("Todas"), "Todas las obras que puedes abrir, ahora y las que te den después", d.works == Works::All),
            (Seg::Text("Elegir"), "Solo las que marques", d.works == Works::Chosen),
        ];
        if let Some(i) = theme::group(ui, &items) {
            f.works = if i == 0 { Works::All } else { Works::Chosen };
        }
        ui.add_space(6.0);
        if d.works == Works::All {
            muted(ui, "Todas las obras que puedes abrir, también las nuevas y las que te den después. Nunca más que lo que tu cuenta tiene.");
        } else {
            let works: Vec<(String, String)> = s.home_works().iter().map(|w| (w.id.clone(), w.title.clone().unwrap_or_else(|| w.id.clone()))).collect();
            theme::edit(ui, egui::TextEdit::singleline(&mut f.search).hint_text("Buscar una obra").desired_width(W - 14.0));
            ui.add_space(4.0);
            egui::ScrollArea::vertical().id_salt("token-works").max_height(WORKS_H).auto_shrink([false, true]).show(ui, |ui| {
                ui.set_width(W - 28.0);
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.spacing_mut().interact_size.y = 24.0;
                let list = tokens::found(&works, &d.search);
                if list.is_empty() {
                    muted(ui, "Ninguna obra con ese nombre.");
                }
                for (id, title) in list {
                    let mut on = f.picked.contains(id);
                    if theme::check(ui, &mut on, title, true).changed() {
                        if on {
                            f.picked.insert(id.clone());
                        } else {
                            f.picked.remove(id);
                        }
                    }
                }
            });
            ui.add_space(4.0);
            theme::check(ui, &mut f.new_works, "También las obras nuevas que cree", true).on_hover_text(
                "Las obras que tú crees después de este token cuentan solas. Una obra que otra persona crea, o que te dan después, hay que marcarla aquí.",
            );
        }
        // ---- the permissions
        label(ui, "Permisos");
        let (perms, presets) = (s.tokens.perms.clone(), s.tokens.presets.clone());
        let lit = d.preset(&s.tokens).map(|p| p.id.clone());
        let items: Vec<(Seg, &str, bool)> =
            presets.iter().map(|p| (Seg::Text(&p.name), "Marca los permisos de este perfil", lit.as_deref() == Some(p.id.as_str()))).collect();
        if let Some(i) = theme::group(ui, &items) {
            f.use_preset(&presets[i]);
        }
        ui.add_space(6.0);
        for p in &perms {
            ui.horizontal(|ui| {
                ui.spacing_mut().interact_size.y = 22.0;
                let mut on = p.always || d.perms.contains(&p.id);
                ui.allocate_ui_with_layout(Vec2::new(186.0, 22.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.set_min_width(186.0);
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                    if theme::check(ui, &mut on, &p.name, !p.always).changed() {
                        if on {
                            f.perms.insert(p.id.clone());
                        } else {
                            f.perms.remove(&p.id);
                        }
                    }
                });
                ui.allocate_ui(Vec2::new(W - 14.0 - 200.0, 22.0), |ui| muted(ui, &p.says));
            });
        }
    });
    ui.add_space(14.0);
    let mut cancel = false;
    ui.horizontal(|ui| {
        theme::at_right(ui, "token-sheet-buttons", |ui| {
            let items = vec![
                Btn::secondary("Cancelar").tip("Cerrar sin guardar"),
                Btn::primary(if d.editing.is_some() { "Guardar" } else { "Crear token" })
                    .icon(if d.editing.is_some() { "check" } else { "key-round" })
                    .loading(d.busy)
                    .tip(if d.editing.is_some() { "Guardar los cambios en este token" } else { "Crear el token: se muestra una sola vez" }),
            ];
            match theme::buttons(ui, items) {
                Some(0) => cancel = true,
                Some(_) => save = true,
                None => {}
            }
        });
    });
    if f != *d
        && let Some(Dialog::Token(x)) = &mut s.dialog
    {
        // (what was missing has just been touched)
        f.err.clear();
        **x = f;
    }
    (save, cancel)
}

/// Opens the sheet for a new token with these works ticked, reading the words first if they aren't here.
pub fn open_new(s: &mut State, works: &[String]) -> Vec<Cmd> {
    let cmds = s.tokens_refresh(false);
    s.dialog = Some(Dialog::Token(Box::new(Sheet::new(&s.tokens, works))));
    cmds
}
