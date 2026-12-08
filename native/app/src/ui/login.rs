//! The way in, on the welcome's account side: an email (or a Capibara Traductor username), a code by mail, and the
//! screens for someone signed in who can't work yet (Crea tu grupo for an account with no scan). No card: the form
//! sits on the background.

use eframe::egui::{self, RichText};
use web_time::Instant;

use crate::state::{Cmd, Screen, State};
use crate::theme;

pub const W: f32 = 340.0;

/// Where Capikoma is downloaded.
const SITE_URL: &str = "https://capichan.com/capikoma";

/// The account's side of the welcome: the form, the code, or why someone signed in can't work yet.
pub fn account(s: &mut State, ui: &mut egui::Ui) -> Vec<Cmd> {
    match s.screen {
        Screen::Code => code(s, ui),
        Screen::NoPermission => standing(
            s,
            ui,
            "Necesitas permiso",
            "Tu cuenta no tiene permiso para usar Capikoma en ningún scan. El dueño de tu scan te lo da en Capibara Traductor. Cuando lo tengas, pulsa Volver a comprobar.",
        ),
        Screen::NoGroup => group(s, ui),
        Screen::CantCheck => standing(s, ui, "No se pudo comprobar tu cuenta", "No se pudo hablar con Capibara Traductor. Intenta de nuevo en unos minutos."),
        _ => form(s, ui),
    }
}

pub fn title(ui: &mut egui::Ui, t: &str) {
    ui.label(RichText::new(t).font(theme::semi(theme::fs_2xl())));
    ui.add_space(2.0);
}

/// Signed in without access: what's missing, Volver a comprobar (the app also asks by itself every minute) and Salir.
fn standing(s: &mut State, ui: &mut egui::Ui, head: &str, body: &str) -> Vec<Cmd> {
    title(ui, head);
    ui.add(egui::Label::new(RichText::new(body).color(theme::muted())).wrap());
    ui.add_space(18.0);
    match theme::buttons(
        ui,
        vec![
            theme::Btn::primary("Volver a comprobar").icon("refresh-cw"),
            theme::Btn::secondary("Salir").icon("log-out").tip("Cerrar la sesión en esta PC"),
        ],
    ) {
        Some(0) => vec![Cmd::Me],
        Some(_) => s.sign_out(),
        None => vec![],
    }
}

fn form(s: &mut State, ui: &mut egui::Ui) -> Vec<Cmd> {
    title(ui, "Entra en Capikoma");
    ui.add(egui::Label::new(RichText::new("Te mandamos un código a tu correo, sin contraseña. Con cuenta de Capibara Traductor, usa su correo o tu usuario.").color(theme::muted())).wrap());
    ui.add_space(16.0);
    let r = theme::field(ui, "Correo o usuario de Capibara", &mut s.login.email, "tu@correo.com", &s.login.email_err.clone(), W);
    let mut go = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
    ui.add_space(4.0);
    // (no server, or this version refused: said above the button, which waits; the way out is a click)
    let down = matches!(s.reach, crate::state::Reach::Down(_));
    let too_old = s.login.form_err == crate::wording::UPDATE_APP;
    let why_not = if too_old {
        Some("Esta versión ya no puede entrar")
    } else if down {
        Some("Sin conexión con Capikoma")
    } else {
        None
    };
    if too_old {
        go = false;
        ui.label(RichText::new("Esta versión de Capikoma ya no puede entrar. Descarga la nueva e instálala encima: tus obras siguen en el servidor.").color(theme::stale()));
        ui.add_space(6.0);
        if theme::Btn::primary("Descargar la versión nueva").icon("download").size(theme::Size::Lg).width(W).show(ui).clicked() {
            crate::platform::open_site(SITE_URL);
        }
    } else {
        if down {
            ui.label(RichText::new("No hay conexión con Capikoma. Revisa tu internet: la app vuelve a probar sola.").color(theme::stale()));
            ui.add_space(6.0);
        }
        go &= why_not.is_none();
        go |= theme::Btn::primary("Mandarme el código").size(theme::Size::Lg).width(W).loading(s.login.busy).disabled(why_not).tip("Enter").show(ui).clicked();
        theme::error_line(ui, &s.login.form_err);
    }
    // (no account needed: Capikoma on this PC opens by itself once its tools are here; the sign-in is for the paid AI)
    if s.pc_coming {
        ui.add_space(10.0);
        ui.add(egui::Label::new(RichText::new("¿Sin cuenta? Capikoma se está preparando en tu PC: en un momento entras sin cuenta.").color(theme::muted())).wrap());
    }
    if s.pc_signin {
        ui.add_space(10.0);
        if link(ui, "Seguir sin cuenta") {
            return vec![Cmd::BackToPc];
        }
    }
    if go { s.send_code() } else { vec![] }
}

/// Words that act, in the accent's colour.
pub fn link(ui: &mut egui::Ui, text: &str) -> bool {
    let r = ui
        .add(egui::Label::new(RichText::new(text).size(theme::fs_sm()).color(theme::accent())).sense(egui::Sense::click()))
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, text));
    theme::ring(ui, &r);
    r.clicked()
}

fn code(s: &mut State, ui: &mut egui::Ui) -> Vec<Cmd> {
    let mut cmds = vec![];
    title(ui, "Revisa tu correo");
    // (one paragraph: the account in the text's colour, wrapped with the sentence)
    let mut job = egui::text::LayoutJob::default();
    let f = |c| egui::TextFormat { font_id: egui::FontId::proportional(theme::fs_md()), color: c, ..Default::default() };
    job.append("Te mandamos un código para ", 0.0, f(theme::muted()));
    job.append(s.login.email.trim(), 0.0, f(theme::text()));
    job.append(". Escríbelo aquí.", 0.0, f(theme::muted()));
    job.wrap.max_width = W;
    ui.label(job);
    ui.add_space(16.0);
    let bad = !s.login.code_err.is_empty();
    let shown = egui::Frame::new()
        .fill(theme::panel2())
        .stroke(egui::Stroke::new(1.0, if bad { theme::err() } else { theme::line2() }))
        .corner_radius(egui::CornerRadius::same(theme::radius()))
        .inner_margin(egui::Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.add(
                egui::TextEdit::singleline(&mut s.login.code)
                    .frame(egui::Frame::NONE)
                    .font(theme::semi(30.0))
                    .char_limit(16)
                    .hint_text(RichText::new("XXXX-XXXX").font(theme::semi(30.0)).color(theme::raise2()))
                    .desired_width(W - 30.0)
                    .interactive(!s.login.busy),
            )
        });
    let edit = shown.inner;
    theme::field_ring(ui, shown.response.rect, edit.has_focus() && !bad);
    if s.login.code.is_empty() && !s.login.busy {
        theme::autofocus(ui, &edit);
    }
    // (Esc: back to the account, as Usar otra cuenta)
    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        s.other_email();
        return cmds;
    }
    if edit.changed() {
        // (the caret after what was typed, also when the dash comes in before it)
        let mut st = egui::TextEdit::load_state(ui.ctx(), edit.id);
        let caret = st.as_ref().and_then(|st| st.cursor.char_range()).map_or(s.login.code.chars().count(), |r| r.primary.index.into());
        let at = crate::state::code_caret(&s.login.code, caret);
        cmds = s.code_typed();
        if let Some(st) = st.as_mut() {
            st.cursor.set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(at))));
            st.clone().store(ui.ctx(), edit.id);
        }
    }
    theme::error_line(ui, &s.login.code_err);
    ui.add_space(6.0);
    let wait = s.login.resend_in(Instant::now());
    let again = if wait > 0 { format!("Reenviar en {wait} s") } else { "Reenviar el código".to_string() };
    let why = (wait > 0).then(|| format!("Podrás pedir otro código en {wait} s"));
    let items = vec![theme::Btn::secondary(&again).icon("send").disabled(why.as_deref()), theme::Btn::secondary("Usar otra cuenta")];
    match theme::buttons(ui, items) {
        Some(0) => cmds = s.resend(),
        Some(1) => s.other_email(),
        _ => {}
    }
    // (a Capikoma code went to an email this server never saw from Capibara: its owner may have a Capibara account)
    if s.login.way == "capikoma" && !s.login.capibara {
        ui.add_space(10.0);
        if link(ui, "Es el correo de mi cuenta de Capibara Traductor") {
            cmds = s.use_capibara();
        }
    }
    cmds
}

/// Crea tu grupo: an account with no scan works in a Group, made here with just its name.
fn group(s: &mut State, ui: &mut egui::Ui) -> Vec<Cmd> {
    title(ui, "Crea tu grupo");
    ui.add(egui::Label::new(RichText::new(format!("{} Tú serás su dueño.", crate::ui::group::WHAT)).color(theme::muted())).wrap());
    ui.add_space(16.0);
    let r = theme::field(ui, "Nombre del grupo", &mut s.login.group, "Mi grupo", &s.login.group_err.clone(), W);
    if s.login.group.is_empty() && s.login.join.is_empty() && !s.login.busy {
        theme::autofocus(ui, &r);
    }
    if r.changed() {
        s.login.group_err.clear();
    }
    let go = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
    ui.add_space(4.0);
    let items = vec![
        theme::Btn::primary("Crear el grupo").icon("users").loading(s.login.busy && s.login.join.is_empty()).tip("Enter"),
        theme::Btn::secondary("Salir").icon("log-out").tip("Cerrar la sesión en esta PC"),
    ];
    let mut cmds = match theme::buttons(ui, items) {
        Some(0) => s.create_group(),
        Some(_) => s.sign_out(),
        None if go => s.create_group(),
        None => vec![],
    };
    // (someone invited by a link: it joins instead)
    ui.add_space(20.0);
    let r = theme::field(ui, "¿Te invitaron a un grupo? Pega el enlace", &mut s.login.join, "Pega aquí el enlace", &s.login.join_err.clone(), W);
    if r.changed() {
        s.login.join_err.clear();
    }
    let go = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
    ui.add_space(4.0);
    if theme::Btn::secondary("Unirme").icon("user-plus").loading(s.login.busy && !s.login.join.is_empty()).show(ui).clicked() || go {
        cmds = s.join_from_login();
    }
    cmds
}
