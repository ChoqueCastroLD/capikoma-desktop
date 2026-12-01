//! Configuración (config.rs): its sections on the left, the one picked on the right in a column that reads well. The
//! gear's, and Configuración de la obra with the work's name on top and no way to pick another. Lists are rows divided
//! by lines, not cards; each action next to what it acts on; what is copied once (an agent's link and its prompt) shown
//! in place with Copiar.

use eframe::egui::{self, RichText, Vec2};

use crate::app::CapikomaApp;
use crate::config::{self, Section};
use crate::state::{Cmd, Load, SCALES, date_es};
use crate::theme::{self, Seg};

const NAV_W: f32 = 210.0;
const BODY_W: f32 = 720.0;

pub fn draw(app: &mut CapikomaApp, ui: &mut egui::Ui) -> Vec<Cmd> {
    let mut cmds = vec![];
    // (Esc: an open list closes first, Configuración after)
    // (Esc is first for what's open in the tags' block)
    let block_holds = super::color::picker_is_open(ui.ctx())
        || app.worktags.naming.is_some()
        || app.worktags.renaming.is_some()
        || app.worktags.sheet.is_some()
        || app.worktags.exporting.is_some();
    if !block_holds && !egui::Popup::is_any_open(ui.ctx()) && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
        app.state.close_config();
        return cmds;
    }
    let Some(c) = &app.state.config else { return cmds };
    let (section, paid) = (c.section, c.paid_ai);
    let operator = app.state.operator();
    // (Configuración de la obra: the work's name, its own sections, and no way to pick another)
    let work_title = c.of_work.then(|| c.work.clone()).flatten().map(|w| app.state.title(&w));
    // the sections
    egui::Panel::left("cfg-nav")
        .frame(egui::Frame::new().fill(theme::panel()).inner_margin(egui::Margin::symmetric(10, 14)).stroke(egui::Stroke::new(1.0, theme::line())))
        .exact_size(NAV_W)
        .resizable(false)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let title = work_title.clone().unwrap_or_else(|| "Configuración".to_string());
                ui.add(egui::Label::new(RichText::new(&title).font(theme::semi(theme::fs_xl()))).truncate()).on_hover_text(&title);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if theme::Btn::icon_only("x", "Cerrar (Esc)").show(ui).clicked() {
                        app.state.close_config();
                    }
                });
            });
            ui.add_space(10.0);
            let groups = if work_title.is_some() { vec![("Esta obra", config::WORK_SECTIONS.to_vec())] } else { config::groups(paid, operator) };
            for (group, items) in groups {
                ui.add_space(6.0);
                ui.label(RichText::new(group).size(theme::fs_sm()).color(theme::muted()));
                ui.add_space(2.0);
                for s in items {
                    if nav_row(ui, s.icon(), s.label(), s == section) {
                        cmds.extend(app.state.config_go(s));
                    }
                }
            }
        });
    egui::CentralPanel::default().frame(egui::Frame::new().fill(theme::bg()).inner_margin(egui::Margin::symmetric(28, 18))).show(ui, |ui| {
        // (Reglas keeps its tabs and Guardar in sight over a long glossary)
        if section == Section::Rules {
            ui.set_max_width(super::rules::WIDE);
            ui.label(RichText::new(section.label()).font(theme::semi(theme::fs_xl())));
            ui.add_space(8.0);
            cmds.extend(super::rules::top(app, ui));
        }
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            // (Telemetría's tables take the whole width, Reglas' glossary more than a column)
            match section {
                Section::Telemetry => {}
                Section::Rules => ui.set_max_width(super::rules::WIDE),
                _ => ui.set_max_width(BODY_W),
            }
            if section != Section::Rules {
                ui.label(RichText::new(section.label()).font(theme::semi(theme::fs_xl())));
                ui.add_space(8.0);
            }
            let more = match section {
                Section::Account => account(app, ui),
                Section::Pcs => pcs(app, ui),
                Section::Agents => agents(app, ui),
                Section::Credits => credits(app, ui),
                Section::Rules => super::rules::body(app, ui),
                Section::Fonts => fonts(app, ui),
                Section::WorkFonts => work_fonts(app, ui),
                Section::Settings => settings(app, ui),
                Section::Prefs => prefs(app, ui),
                Section::Telemetry => super::usage::telemetry(app, ui),
                Section::Health => super::usage::health(app, ui),
                Section::Prompts => prompts(app, ui),
            };
            cmds.extend(more);
            ui.add_space(24.0);
        });
    });
    cmds
}

fn nav_row(ui: &mut egui::Ui, icon: &str, label: &str, on: bool) -> bool {
    let (rect, r) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 30.0), egui::Sense::click());
    theme::ring(ui, &r);
    if on || r.hovered() {
        ui.painter().rect_filled(rect, egui::CornerRadius::same(theme::radius().saturating_sub(2)), if on { theme::raise2() } else { theme::raise() });
    }
    let color = if on { theme::text() } else { theme::muted() };
    theme::icon(icon, 15.0, color).paint_at(ui, egui::Rect::from_center_size(egui::pos2(rect.left() + 16.0, rect.center().y), Vec2::splat(15.0)));
    ui.painter().text(egui::pos2(rect.left() + 32.0, rect.center().y), egui::Align2::LEFT_CENTER, label, egui::FontId::proportional(theme::fs_md()), color);
    r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

fn intro(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).size(theme::fs_md()).color(theme::muted()));
    ui.add_space(10.0);
}

pub(super) fn head(ui: &mut egui::Ui, icon: &str, text: &str, n: Option<usize>) {
    ui.add_space(14.0);
    ui.horizontal(|ui| {
        ui.add(theme::icon(icon, 15.0, theme::muted()));
        ui.label(RichText::new(text).font(theme::semi(theme::fs_lg())));
        if let Some(n) = n {
            ui.label(RichText::new(n.to_string()).size(theme::fs_md()).color(theme::muted()));
        }
    });
    ui.add_space(4.0);
}

/// A row of a list: what it is on the left, its actions on the right, a line under it.
fn row(ui: &mut egui::Ui, left: impl FnOnce(&mut egui::Ui), right: impl FnOnce(&mut egui::Ui)) {
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.set_max_width(BODY_W - 260.0);
            left(ui)
        });
        // (laid in reading order: Tab goes through them as they read; the row as high as they are)
        let mut high = 0.0;
        let salt = format!("{:?}", ui.next_auto_id());
        theme::at_right(ui, &salt, |ui| {
            right(ui);
            high = ui.min_rect().height();
        });
        ui.allocate_space(Vec2::new(0.0, high));
    });
    ui.add_space(6.0);
    let y = ui.cursor().top();
    ui.painter().hline(ui.max_rect().x_range(), y, egui::Stroke::new(1.0, theme::line()));
}

/// A plain button with its icon (red when it removes).
pub(super) fn muted(ui: &mut egui::Ui, text: impl Into<String>) {
    ui.label(RichText::new(text.into()).size(theme::fs_sm()).color(theme::muted()));
}

pub(super) fn loading<T>(ui: &mut egui::Ui, l: &Load<T>) -> bool {
    match l {
        Load::Ready(_) => false,
        Load::Failed(e) => {
            ui.label(RichText::new(e).size(theme::fs_md()).color(theme::err()));
            true
        }
        _ => {
            ui.add(egui::Spinner::new().size(18.0).color(theme::muted()));
            true
        }
    }
}

/// A read-only text with Copiar beside it (a link shown once).
fn copy_line(ui: &mut egui::Ui, text: &str, tip: &str, said: &str) -> Option<String> {
    let mut out = None;
    ui.horizontal(|ui| {
        let mut t = text.to_string();
        theme::edit(ui, egui::TextEdit::singleline(&mut t).desired_width(BODY_W - 140.0).font(egui::FontId::monospace(theme::fs_sm())));
        if theme::Btn::primary("Copiar").icon("copy").tip(tip).show(ui).clicked() {
            ui.ctx().copy_text(text.to_string());
            out = Some(said.to_string());
        }
    });
    out
}

/// Every work's (id, title).
fn titles_of(app: &CapikomaApp) -> Vec<(String, String)> {
    app.state.home_works().iter().map(|w| (w.id.clone(), w.title.clone().unwrap_or_else(|| w.id.clone()))).collect()
}

// ---- Cuenta

/// The account's face and name: hovering the face shows the camera, a click picks a photo; what was picked shows in its
/// place with Guardar and Cancelar, Quitar la foto when there is one, what went wrong under them.
fn face(app: &mut CapikomaApp, ui: &mut egui::Ui, user: &crate::api::User) -> Vec<Cmd> {
    const SIZE: f32 = 64.0;
    let mut cmds = vec![];
    let seed = user.slug.clone().unwrap_or_else(|| user.username.clone());
    let pic = user.image_url.clone().filter(|u| !u.is_empty());
    let Some(c) = &mut app.state.config else { return cmds };
    let avail = c.photo_ok != Some(false);
    let draft =
        c.photo.as_mut().map(|d| d.tex.get_or_insert_with(|| ui.ctx().load_texture("photo-draft", d.image.clone(), egui::TextureOptions::LINEAR)).clone());
    let drafting = draft.is_some();
    ui.horizontal(|ui| {
        let r = match &draft {
            Some(t) => {
                let (rect, r) = ui.allocate_exact_size(Vec2::splat(SIZE), egui::Sense::click());
                crate::ui::faces::paint_person(ui, rect, &user.username, &seed, Some(t));
                r.on_hover_cursor(egui::CursorIcon::PointingHand)
            }
            None => crate::ui::faces::avatar(app, ui, &user.username, &seed, pic.as_deref(), SIZE),
        };
        theme::ring(ui, &r);
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, avail, "Cambiar la foto"));
        if avail && (r.hovered() || r.has_focus()) {
            let c = r.rect.center();
            ui.painter().circle_filled(c, SIZE / 2.0, egui::Color32::from_black_alpha(130));
            theme::icon("camera", 22.0, egui::Color32::WHITE).paint_at(ui, egui::Rect::from_center_size(c, Vec2::splat(22.0)));
        }
        let r = r.on_hover_text(if avail { "Cambiar la foto" } else { crate::photo::NOT_YET });
        if r.clicked() && avail {
            cmds.push(Cmd::PickPhoto);
        }
        ui.vertical(|ui| {
            ui.add_space(12.0);
            ui.label(RichText::new(&user.username).font(theme::semi(theme::fs_lg())));
            muted(ui, "Tu cuenta de Capibara Traductor");
        });
    });
    let Some(c) = &mut app.state.config else { return cmds };
    let saving = matches!(c.busy, Some(config::What::SavePhoto | config::What::RemovePhoto));
    let quitar = pic.is_some() && avail;
    if drafting || quitar {
        ui.add_space(8.0);
        let mut items = vec![];
        let mut acts = vec![];
        if drafting {
            items.push(theme::Btn::primary("Guardar").icon("save").loading(saving).tip("Usar esta foto"));
            acts.push("save");
            items.push(theme::Btn::secondary("Cancelar").tip("Dejar la foto como estaba"));
            acts.push("cancel");
        }
        if quitar {
            items.push(theme::Btn::secondary("Quitar la foto").loading(saving && !drafting).tip("Volver a tus iniciales"));
            acts.push("remove");
        }
        ui.horizontal(|ui| match theme::buttons(ui, items).map(|i| acts[i]) {
            Some("save") => cmds.extend(c.save_photo().into_iter().map(Cmd::Cfg)),
            Some("cancel") => {
                c.photo = None;
                c.photo_err.clear();
            }
            Some(_) => cmds.extend(c.remove_photo().into_iter().map(Cmd::Cfg)),
            None => {}
        });
    }
    if !c.photo_err.is_empty() {
        ui.add_space(4.0);
        theme::error_line(ui, &c.photo_err.clone());
    }
    cmds
}

fn account(app: &mut CapikomaApp, ui: &mut egui::Ui) -> Vec<Cmd> {
    let mut cmds = vec![];
    let s = &mut app.state;
    let me = s.me.clone().unwrap_or_default();
    let Some(user) = me.user.clone() else {
        intro(ui, "Entraste con la contraseña del servidor: no hay una cuenta que cambiar aquí.");
        if theme::Btn::secondary("Salir").icon("log-out").tip("Cerrar la sesión en esta PC").show(ui).clicked() {
            cmds.extend(s.sign_out());
        }
        return cmds;
    };
    cmds.extend(face(app, ui, &user));
    ui.add_space(12.0);
    let s = &mut app.state;
    let Some(c) = &mut s.config else { return cmds };
    let mut save = false;
    // (the field in a column of its own width: its error line takes the column, not the row)
    ui.allocate_ui(Vec2::new(340.0, 90.0), |ui| {
        let r = theme::field(ui, "Tu nombre", &mut c.name, "Ana", "", 320.0);
        // (Enter or leaving the field saves it; Esc leaves it as it was)
        if r.lost_focus() {
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                c.name = user.username.clone();
            } else {
                save = c.busy.is_none();
            }
        }
    });
    ui.add_space(12.0);
    if save && c.name.trim() != user.username {
        let r = c.save_name();
        cmds.extend(s.config_calls(r));
    }
    let Some(c) = &mut s.config else { return cmds };
    head(ui, "log-out", "Sesiones", None);
    intro(ui, "Salir en todas las PCs cierra tu sesión aquí y en cualquier otra PC o navegador donde la hayas abierto.");
    let mut out = None;
    ui.horizontal(|ui| {
        match theme::buttons(
            ui,
            vec![
                theme::Btn::secondary("Salir").icon("log-out").tip("Cerrar la sesión en esta PC"),
                theme::Btn::danger("Salir en todas las PCs").tip("Cerrar la sesión en todas tus PCs y navegadores"),
            ],
        ) {
            Some(0) => out = Some(false),
            Some(1) => out = Some(true),
            _ => {}
        }
    });
    match out {
        Some(false) => cmds.extend(s.sign_out()),
        Some(true) => cmds.extend(c.sign_out_all().into_iter().map(Cmd::Cfg)),
        None => {}
    }
    cmds
}

// ---- Estudio, Personas

// ---- Estudio, Invitaciones

// ---- Estudio, Lista de espera

// ---- Estudio, PCs con GPU

/// This PC's worker as the screens show it (none in the browser and in the tests).
pub fn here() -> Option<crate::worker::Here> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        crate::worker::machine().map(|m| m.here())
    }
    #[cfg(target_arch = "wasm32")]
    None
}

/// The colour of the worker's line: working in the text's colour, a problem in red, the rest quiet.
pub fn here_color(h: &crate::worker::Here) -> egui::Color32 {
    use crate::worker::Kind;
    match h.kind {
        Kind::Working => theme::text(),
        Kind::Problem => theme::err(),
        _ => theme::muted(),
    }
}

/// Este equipo: what this PC's worker does, where its AI runs, whose tasks it takes, Pausar or Reanudar, and how
/// the app lives on the desktop (the tray, starting with Windows).
#[cfg(target_arch = "wasm32")]
fn this_pc(_: &mut CapikomaApp, _: &mut egui::Ui) {}

#[cfg(not(target_arch = "wasm32"))]
fn this_pc(app: &mut CapikomaApp, ui: &mut egui::Ui) {
    use crate::worker::Scope;
    let Some(m) = crate::worker::machine() else { return };
    let h = m.here();
    head(ui, "cpu", "Esta PC", None);
    let mut said: Option<Result<String, String>> = None;
    row(
        ui,
        |ui| {
            let name = app.gpu.clone().unwrap_or_else(|| "Esta PC".into());
            ui.label(RichText::new(name).font(theme::semi(theme::fs_md())));
            ui.horizontal_wrapped(|ui| {
                // (a fact goes whole to the next line, never cut in two)
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                ui.spacing_mut().item_spacing.x = 14.0;
                if !h.runs_on.is_empty() {
                    muted(ui, format!("Manga LaMa en {}", h.runs_on));
                }
                if !h.device.is_empty() && h.runs_on != "CPU" {
                    muted(ui, &h.device);
                }
                muted(
                    ui,
                    format!(
                        "Hoy: {}, {}",
                        crate::library::plural(h.today.0 as usize, "fragmento", "fragmentos"),
                        crate::library::plural(h.today.1 as usize, "upscale", "upscales")
                    ),
                );
            });
            ui.label(RichText::new(&h.line).size(theme::fs_md()).color(here_color(&h)));
        },
        |ui| {
            let (icon, label, tip) = if h.paused {
                ("play", "Reanudar", "Volver a tomar trabajo de GPU")
            } else {
                ("pause", "Pausar", "No tomar más trabajo de GPU: termina el que está haciendo")
            };
            let off = (h.scope == Scope::Off).then_some("Apagado: no toma trabajo de GPU");
            if theme::Btn::secondary(label).icon(icon).tip(tip).disabled(off).show(ui).clicked() {
                let paused = m.toggle_pause();
                said = Some(Ok(if paused { "Worker en pausa".into() } else { "Worker reanudado".into() }));
            }
        },
    );
    ui.add_space(8.0);
    muted(ui, "Toma trabajo de");
    ui.add_space(2.0);
    let items: Vec<_> = Scope::ALL.iter().map(|s| (Seg::Text(s.label()), s.tip(), *s == h.scope)).collect();
    if let Some(i) = theme::group(ui, &items) {
        let s = Scope::ALL[i];
        if s != h.scope {
            said = Some(m.set_scope(s).map(|()| format!("Esta PC: {}", s.label())));
        }
    }
    muted(ui, "Nunca toma trabajo mientras usas la IA en esta PC ni mientras la app sube páginas.");
    if crate::desk::has_tray() {
        ui.add_space(10.0);
        let mut close = h.close_to_tray;
        if theme::check(ui, &mut close, "Al cerrar la ventana, seguir en segundo plano", true)
            .on_hover_text("El worker sigue en el icono junto al reloj; Salir, en su menú, cierra Capikoma")
            .changed()
        {
            said = Some(m.set_close_to_tray(close).map(|()| String::new()));
        }
        let mut auto = h.autostart;
        if theme::check(ui, &mut auto, "Iniciar con Windows", true).changed() {
            said = Some(m.set_autostart(auto).map(|()| String::new()));
        }
        let mut bg = h.start_background;
        if theme::check(ui, &mut bg, "Iniciar en segundo plano", h.autostart).on_hover_text("Al iniciar con Windows, sin abrir la ventana").changed() {
            said = Some(m.set_start_background(bg).map(|()| String::new()));
        }
        muted(ui, "Ctrl+Shift+H pasa la app a segundo plano.");
    }
    match said {
        Some(Ok(t)) if !t.is_empty() => app.state.toast(t, false),
        Some(Err(e)) => {
            log::warn!("worker settings: {e}");
            app.state.toast("No se pudo guardar el ajuste en esta PC. Prueba de nuevo.", true);
        }
        _ => {}
    }
}

fn ago_es(ms: u64) -> String {
    let s = crate::library::now_ms().saturating_sub(ms) / 1000;
    if s < 60 { format!("hace {s} s") } else { format!("hace {} min", s / 60) }
}

fn pcs(app: &mut CapikomaApp, ui: &mut egui::Ui) -> Vec<Cmd> {
    let mut cmds = vec![];
    intro(
        ui,
        "La limpieza con IA (Manga LaMa) y el escalado usan la tarjeta gráfica de las PCs del scan, nunca el servidor. Basta con tener Capikoma abierto en una PC con GPU: toma páginas sola y devuelve el resultado. Con varias PCs, el trabajo se reparte.",
    );
    this_pc(app, ui);
    let admin = app.state.me.as_ref().is_some_and(|m| m.admin);
    let names = titles_of(app);
    let title = |w: &str| names.iter().find(|n| n.0 == w).map_or_else(|| w.to_string(), |n| n.1.clone());
    let waiting = app.state.online.as_ref().map(|a| a.waiting.clone()).unwrap_or_default();
    let Some(c) = &mut app.state.config else { return cmds };
    // ---- one list: each PC once, connected or not, with its token's Revocar (it used to be two lists with the same PC)
    head(ui, "cpu", if admin { "PCs" } else { "Tus PCs" }, None);
    muted(ui, "Cada PC entra con su token, que Capikoma crea al entrar con tu cuenta en ella. Conectada: dio señales en el último minuto y medio. Se actualiza sola.");
    if loading(ui, &c.gpu) || loading(ui, &c.gpu_tokens) {
        return cmds;
    }
    let st = c.gpu.ready().cloned().unwrap_or_default();
    let toks = c.gpu_tokens.ready().cloned().unwrap_or_default();
    let busy = c.busy.is_some();
    let mut revoke = None;
    let name_of = |w: &crate::config::GpuWorker| w.name.trim_start_matches("gpu:").to_string();
    let mut rows: Vec<(String, Option<&crate::config::GpuWorker>, Option<&crate::config::GpuToken>)> =
        toks.iter().map(|t| (t.name.clone(), st.workers.iter().find(|w| name_of(w) == t.name), Some(t))).collect();
    for w in &st.workers {
        if !rows.iter().any(|(n, _, _)| *n == name_of(w)) {
            rows.push((name_of(w), Some(w), None));
        }
    }
    // (the connected first)
    rows.sort_by_key(|(n, w, _)| (w.is_none(), n.to_lowercase()));
    if rows.is_empty() {
        muted(ui, "Ninguna todavía. Abre Capikoma en una PC con GPU y entra con tu cuenta.");
    }
    for (name, w, tok) in &rows {
        let doing = w.and_then(|w| w.doing.as_deref()).filter(|d| !d.is_empty()).map(config::doing_es);
        row(
            ui,
            |ui| {
                ui.label(RichText::new(name).font(theme::semi(theme::fs_md())));
                ui.horizontal_wrapped(|ui| {
                    // (a fact goes whole to the next line, never cut in two)
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                    ui.spacing_mut().item_spacing.x = 14.0;
                    match w {
                        Some(w) => {
                            ui.label(RichText::new("Conectada").size(theme::fs_sm()).color(theme::ok()));
                            if let Some(d) = &w.device {
                                muted(ui, d);
                            }
                        }
                        None => muted(ui, "Sin conectar"),
                    }
                    if let Some(t) = tok {
                        muted(ui, format!("Token del {}", date_es(t.created)));
                        if !t.by.is_empty() {
                            muted(ui, format!("De {}", t.by));
                        }
                    }
                });
            },
            |ui| {
                ui.horizontal(|ui| {
                    if let Some(t) = tok
                        && theme::Btn::danger("Revocar").icon("trash-2").tip("Revocar: esa PC deja de poder pedir trabajo").loading(busy).show(ui).clicked()
                    {
                        revoke = Some(t.id.clone());
                    }
                    match (&doing, w) {
                        (Some((what, at)), _) => {
                            ui.vertical(|ui| {
                                ui.label(RichText::new(what).size(theme::fs_md()));
                                if let Some((work, where_)) = at {
                                    muted(ui, format!("{} ({})", where_, title(work)));
                                }
                            });
                        }
                        (None, Some(_)) => muted(ui, "Esperando trabajo"),
                        (None, None) => {}
                    }
                });
            },
        );
    }
    head(ui, "clock", "Lo que espera una GPU", None);
    muted(
        ui,
        format!(
            "{} con Manga LaMa, {}{}",
            crate::library::plural(st.redraws as usize, "página", "páginas"),
            crate::library::plural(st.upscales as usize, "upscale", "upscales"),
            if st.leased > 0 { format!(", {} en curso", st.leased) } else { String::new() }
        ),
    );
    let mut waits: Vec<(String, String, u64)> = waiting.iter().flat_map(|(w, chs)| chs.iter().map(move |(ch, n)| (w.clone(), ch.clone(), *n))).collect();
    waits.sort_by_key(|w| std::cmp::Reverse(w.2));
    for (w, ch, n) in &waits {
        row(
            ui,
            |ui| {
                ui.label(RichText::new(title(w)).font(theme::semi(theme::fs_md())));
                muted(ui, ch);
            },
            |ui| muted(ui, crate::library::plural(*n as usize, "página", "páginas")),
        );
    }
    if !waits.is_empty() && st.workers.is_empty() {
        ui.label(RichText::new("Nadie las toma: conecta una PC con Capikoma.").size(theme::fs_md()).color(theme::stale()));
    }
    // ---- a token by hand: only for a program of its own, folded
    ui.add_space(10.0);
    let mut make = false;
    egui::CollapsingHeader::new(RichText::new("Crear un token a mano").size(theme::fs_md())).id_salt("gpu-token-by-hand").show(ui, |ui| {
        muted(ui, "Solo para un programa que pida trabajo de GPU por su cuenta. Una PC con Capikoma no lo necesita: el suyo se crea al entrar.");
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let r = theme::edit(ui, egui::TextEdit::singleline(&mut c.gpu_name).hint_text("Nombre del programa").desired_width(260.0))
                .on_hover_text("Para reconocerlo en esta lista");
            make |= r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            make |= theme::Btn::primary("Nuevo token").icon("plus").tip("Crear un token de GPU").loading(busy).show(ui).clicked();
        });
    });
    let made = c.gpu_made.clone();
    if let Some((name, tok)) = made {
        ui.add_space(6.0);
        muted(ui, format!("El token de {name}. Cópialo ahora: no se vuelve a mostrar."));
        if let Some(t) = copy_line(ui, &tok, "Copiar el token", "Token copiado") {
            app.state.toast(t, false);
        }
    }
    let Some(c) = &mut app.state.config else { return cmds };
    if let Some(id) = revoke {
        cmds.extend(c.revoke_gpu_token(&id).into_iter().map(Cmd::Cfg));
    }
    if make {
        let r = c.make_gpu_token();
        cmds.extend(app.state.config_calls(r));
    }
    cmds
}

// ---- Estudio, API para agentes

fn agents(app: &mut CapikomaApp, ui: &mut egui::Ui) -> Vec<Cmd> {
    let mut cmds = vec![];
    intro(
        ui,
        "Un agente de IA (Claude en tu PC, por ejemplo) trabaja en las páginas de las obras que elijas con las herramientas de Capikoma. Le das un token con sus obras y permisos, y puedes cambiarlos cuando quieras. Cuando llegue, Capikoma te avisa y puedes seguirlo: la vista va a su página, a su paso y a la zona donde trabaja. Lo que hace queda guardado (se puede revertir).",
    );
    let Some(c) = &app.state.config else { return cmds };
    let mut acted: Option<(String, &'static str)> = None;
    {
        head(ui, "bot", "Trabajando ahora", None);
        muted(ui, "Pausar hace esperar su próxima llamada; Detener rechaza sus llamadas y para sus trabajos hasta que lo dejes seguir.");
        if !loading(ui, &c.live) {
            let now = crate::library::now_ms();
            let live = c.live.ready().cloned().unwrap_or_default();
            // (the last hour's, as the web lists them)
            let live: Vec<_> = live.into_iter().filter(|a| now.saturating_sub(a.last) < 3_600_000).collect();
            if live.is_empty() {
                muted(ui, "Ningún agente trabajando en la última hora.");
            }
            for a in &live {
                let place = a.key.splitn(2, '/').collect::<Vec<_>>();
                row(
                    ui,
                    |ui| {
                        ui.label(RichText::new(if a.name.is_empty() { "Agente" } else { &a.name }).font(theme::semi(theme::fs_md())));
                        ui.horizontal_wrapped(|ui| {
                            // (a fact goes whole to the next line, never cut in two)
                            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                            ui.spacing_mut().item_spacing.x = 14.0;
                            muted(ui, a.state_es(now));
                            muted(ui, format!("Visto {}", ago_es(a.last)));
                            match place.as_slice() {
                                [w, rest] => muted(ui, format!("{} / {}", app.state.title(w), rest)),
                                _ => muted(ui, "Sin página"),
                            }
                        });
                    },
                    |ui| {
                        let mut items = vec![];
                        if a.stopped || a.paused {
                            items.push(theme::Btn::secondary("Seguir").icon("play").tip("Dejarlo seguir"));
                        } else {
                            items.push(theme::Btn::secondary("Pausar").icon("pause").tip("Pausar: su próxima llamada espera"));
                        }
                        if !a.stopped {
                            items.push(theme::Btn::danger("Detener").icon("ban").tip("Detener: sus llamadas se rechazan y sus trabajos se paran"));
                        }
                        if let Some(i) = theme::buttons(ui, items) {
                            let act = match (i, a.stopped || a.paused) {
                                (0, true) => "resume",
                                (0, false) => "pause",
                                _ => "cancel",
                            };
                            acted = Some((a.token.clone(), act));
                        }
                    },
                );
            }
        }
    }
    if let Some((tok, act)) = acted
        && let Some(c) = &mut app.state.config
    {
        cmds.extend(c.agent_act(&tok, act).into_iter().map(Cmd::Cfg));
    }
    let admin = app.state.me.as_ref().is_some_and(|m| m.admin);
    cmds.extend(tokens_section(app, ui, admin));
    cmds
}

/// The message for an agent, and the tokens: each with what it may do, and Nuevo token.
fn tokens_section(app: &mut CapikomaApp, ui: &mut egui::Ui, admin: bool) -> Vec<Cmd> {
    let mut cmds = vec![];
    // (it says last used and how many calls: it moves while an agent works)
    let stale = app.state.tokens.asked.is_none_or(|t| t.elapsed().as_secs() >= 10);
    if stale {
        cmds.extend(app.state.tokens_refresh(true));
    }
    ui.ctx().request_repaint_after(std::time::Duration::from_secs(10));
    let t = &app.state.tokens;
    match &t.list {
        crate::state::Load::Failed(e) => {
            muted(ui, format!("No se pudo leer la lista. {e}"));
            return cmds;
        }
        crate::state::Load::Ready(_) => {}
        _ => {
            ui.add(egui::Spinner::new().color(theme::muted()));
            return cmds;
        }
    }
    let list = t.list.ready().cloned().unwrap_or_default();
    let now = crate::library::now_ms();
    let mut revoke = None;
    let mut edit = None;
    head(ui, "key-round", if admin { "Tokens" } else { "Tus tokens" }, Some(list.len()));
    if theme::Btn::primary("Nuevo token").icon("plus").tip("Crear un token para tu agente: eliges sus obras y permisos").show(ui).clicked() {
        cmds.extend(super::tokens::open_new(&mut app.state, &[]));
    }
    ui.add_space(8.0);
    if list.is_empty() {
        muted(ui, "Ninguno todavía. Tu agente te va a pedir uno.");
    }
    for tok in &list {
        row(
            ui,
            |ui| {
                ui.label(RichText::new(&tok.name).font(theme::semi(theme::fs_md())));
                ui.horizontal_wrapped(|ui| {
                    // (a fact goes whole to the next line, never cut in two)
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                    ui.spacing_mut().item_spacing.x = 14.0;
                    muted(ui, crate::tokens::works_es(tok, |p| app.state.title(p)));
                    let perms = crate::tokens::perms_es(&app.state.tokens, tok);
                    muted(ui, perms);
                    if admin && !tok.by.is_empty() && tok.by != "human" {
                        muted(ui, format!("De {}", tok.by));
                    }
                    muted(ui, if tok.used > 0 { format!("Usado {}", crate::library::ago_es(tok.used, now)) } else { "Sin usar".into() });
                    muted(ui, crate::library::plural(tok.calls as usize, "llamada", "llamadas"));
                    if let Some(e) = crate::tokens::ends_es(tok.expires, now) {
                        muted(ui, e);
                    }
                });
            },
            |ui| {
                let items = vec![
                    theme::Btn::secondary("Editar").icon("pencil").tip("Cambiar su nombre, obras y permisos: su agente sigue con el mismo token"),
                    theme::Btn::danger("Revocar").icon("trash-2").tip("Revocar: ese token deja de funcionar y sus trabajos se detienen"),
                ];
                match theme::buttons(ui, items) {
                    Some(0) => edit = Some(tok.clone()),
                    Some(_) => revoke = Some(tok.id.clone()),
                    None => {}
                }
            },
        );
    }
    head(ui, "bot", "Conectar un agente", None);
    let server = app.client.base().to_string();
    super::follow::prompt_box(app, ui, &server, &[], None);
    if let Some(tok) = edit {
        app.state.dialog = Some(crate::state::Dialog::Token(Box::new(crate::tokens::Sheet::edit(&tok))));
    }
    if let Some(id) = revoke {
        cmds.push(Cmd::TokenRevoke { id });
    }
    cmds
}

// ---- Estudio, Créditos

fn credits(app: &mut CapikomaApp, ui: &mut egui::Ui) -> Vec<Cmd> {
    intro(
        ui,
        "Cada scan tiene su saldo de Capikoma: lo recarga desde sus ganancias en Capibara Traductor y cada llamada de IA en sus obras se descuenta de ahí (Traducir con IA, Relleno generativo, lectura, revisiones, agentes). Aquí un operador ajusta un saldo a mano, con el motivo: así se hace una devolución. El upscale y Manga LaMa corren en una PC del estudio y son gratis.",
    );
    let Some(c) = &app.state.config else { return vec![] };
    if loading(ui, &c.credits) {
        return vec![];
    }
    let operator = app.state.operator();
    let busy = c.busy.is_some();
    let mut typed = c.grant.clone();
    let mut grant: Option<i64> = None;
    for w in c.credits.ready().cloned().unwrap_or_default() {
        row(
            ui,
            |ui| {
                ui.horizontal(|ui| {
                    ui.add(theme::icon("wallet", 15.0, theme::muted()));
                    ui.label(RichText::new(&w.name).size(theme::fs_md()));
                });
            },
            |ui| {
                let colour = if w.left < 0.0 { theme::err() } else { theme::text() };
                ui.label(RichText::new(crate::translate::balance(w.left)).font(theme::semi(theme::fs_md())).color(colour));
                if operator {
                    let (amount, note) = typed.entry(w.scan).or_default();
                    theme::edit(ui, egui::TextEdit::singleline(amount).hint_text("US$").desired_width(70.0)).on_hover_text("Monto a sumar (negativo: quitar)");
                    theme::edit(ui, egui::TextEdit::singleline(note).hint_text("Motivo").desired_width(160.0))
                        .on_hover_text("Queda en la facturación del scan");
                    if theme::Btn::secondary("Ajustar")
                        .icon("plus")
                        .tip("Sumar o quitar este monto del saldo de Capikoma del scan")
                        .loading(busy)
                        .show(ui)
                        .clicked()
                    {
                        grant = Some(w.scan);
                    }
                }
            },
        );
    }
    let Some(c) = &mut app.state.config else { return vec![] };
    c.grant = typed;
    if let Some(scan) = grant {
        let r = c.grant(scan);
        return app.state.config_calls(r);
    }
    vec![]
}

// ---- Obra: the work picked, Reglas and Ajustes

fn settings(app: &mut CapikomaApp, ui: &mut egui::Ui) -> Vec<Cmd> {
    let mut cmds = vec![];
    let Some(c) = &mut app.state.config else { return cmds };
    if c.work.is_none() || loading(ui, &c.settings) {
        return cmds;
    }
    let s = c.settings.ready().cloned().unwrap_or_default();
    let mut rows = vec![];
    if c.paid_ai {
        rows.push((
            "paid_ai",
            "IA de pago",
            "Lectura y traducción con IA, revisiones de Claude y el agente que aplica correcciones. Apagada, nada en esta obra gasta el saldo de Capikoma del scan.",
            s.paid_ai,
        ));
        rows.push((
            "final_check",
            "Revisión final de Claude",
            "Al terminar una página con IA, Claude la mira en cada idioma y deja un comentario por problema.",
            s.final_check,
        ));
        rows.push((
            "sfx_ai",
            "Retoque de SFX con IA",
            "Opcional. Al tipear con IA, mira cada onomatopeya dibujada en partes o inclinada junto a la raw y la acomoda en tamaño, ángulo y lugar. Suma unos centavos por página.",
            s.sfx_ai,
        ));
    }
    rows.push(("agents", "Agentes", "El agente de la página y los agentes de afuera (API para agentes) pueden trabajar en esta obra.", s.agents));
    let busy = c.busy.is_some();
    let mut flip = None;
    for (k, t, d, on) in rows {
        row(
            ui,
            |ui| {
                ui.label(RichText::new(t).font(theme::semi(theme::fs_md())));
                ui.label(RichText::new(d).size(theme::fs_sm()).color(theme::muted()));
            },
            |ui| {
                let mut v = on;
                if theme::check(ui, &mut v, "", !busy).on_hover_text(if on { "Apagar" } else { "Encender" }).changed() {
                    flip = Some((k, v));
                }
            },
        );
    }
    if let Some((k, v)) = flip {
        cmds.extend(c.set_setting(k, v).into_iter().map(Cmd::Cfg));
    }
    // ---- the work's escalado: what is upscaled on its pages, decided here for everyone working on it
    cmds.extend(escalado(c, ui, &s.escalado, !busy).into_iter().map(Cmd::Cfg));
    cmds
}

/// The work's escalado: what is upscaled, at what scale and with what model. Only the step it names offers it, and the
/// server refuses the rest.
fn escalado(c: &mut config::Config, ui: &mut egui::Ui, now: &crate::api::Escalado, can: bool) -> Vec<config::Call> {
    use crate::api::{Escalado, EscaladoOf};
    use crate::base::Model;
    let mut to: Option<Escalado> = None;
    let what = match now.of {
        EscaladoOf::No => "Las páginas se quedan al tamaño de la raw. Nadie puede escalarlas, ni personas ni agentes.",
        EscaladoOf::Raw => "Se escala la raw en Base, antes de limpiar. Cada página que llega se pone en cola para una PC del estudio.",
        EscaladoOf::Clean => "Se escala la página limpia en Limpieza, cuando termina la limpieza. La limpieza pasa a ser parte de la base.",
    };
    row(
        ui,
        |ui| {
            ui.label(RichText::new("Escalado").font(theme::semi(theme::fs_md())));
            ui.add(
                egui::Label::new(RichText::new(format!("{what} Las páginas ya escaladas se quedan como están.")).size(theme::fs_sm()).color(theme::muted()))
                    .wrap(),
            );
        },
        |ui| {
            let items = [
                (Seg::Text("No se escala"), "Ninguna página se escala", now.of == EscaladoOf::No),
                (Seg::Text("La raw"), "Se escala la raw, antes de limpiar: en Base", now.of == EscaladoOf::Raw),
                (Seg::Text("La limpia"), "La página limpia, después de limpiar: en Limpieza", now.of == EscaladoOf::Clean),
            ];
            ui.add_enabled_ui(can, |ui| {
                if let Some(i) = theme::group_of(ui, &items, 26.0) {
                    to = Some(Escalado { of: [EscaladoOf::No, EscaladoOf::Raw, EscaladoOf::Clean][i], ..now.clone() });
                }
            });
        },
    );
    if now.of != EscaladoOf::No {
        let x = now.scale();
        row(
            ui,
            |ui| {
                ui.label(RichText::new("Escala").font(theme::semi(theme::fs_md())));
                ui.add(egui::Label::new(RichText::new(ESCALA_COST).size(theme::fs_sm()).color(theme::muted())).wrap());
            },
            |ui| {
                ui.add_enabled_ui(can, |ui| {
                    if let Some(i) =
                        theme::group_of(ui, &[(Seg::Text("2x"), "Dos veces más grande", x == 2), (Seg::Text("4x"), "Cuatro veces más grande", x == 4)], 26.0)
                    {
                        let scale = [2, 4][i];
                        to = Some(Escalado { scale, model: Model::of_id(&now.model).id(scale), ..now.clone() });
                    }
                });
            },
        );
        let m = Model::of_id(&now.model);
        row(
            ui,
            |ui| {
                ui.label(RichText::new("Modelo").font(theme::semi(theme::fs_md())));
                ui.add(egui::Label::new(RichText::new(m.what_for()).size(theme::fs_sm()).color(theme::muted())).wrap());
            },
            |ui| {
                ui.add_enabled_ui(can, |ui| {
                    let combo = egui::ComboBox::from_id_salt("cfg-up-model").selected_text(m.name()).width(220.0);
                    let r = theme::combo(ui, combo, |ui| {
                        for k in Model::ALL {
                            if ui.selectable_label(k == m, k.name()).on_hover_text(k.what_for()).clicked() {
                                to = Some(Escalado { model: k.id(x), ..now.clone() });
                            }
                        }
                    });
                    if let Some(k) = theme::wheel_pick(ui, &r.response, &Model::ALL, &m) {
                        to = Some(Escalado { model: k.id(x), ..now.clone() });
                    }
                });
            },
        );
    }
    match to {
        Some(e) if e != *now => {
            crate::telemetry::record(
                crate::telemetry::Ev::new("flow").s("what", "escalado").s("of", ["no", "raw", "clean"][e.of as usize]).n("scale", e.scale() as f64),
            );
            c.set_escalado(e)
        }
        _ => vec![],
    }
}

/// What an upscale costs, measured on a 1725 x 2475 page against the same at 2x (tests/base.rs what_x2_costs).
const ESCALA_COST: &str = "Corre en la GPU de una PC del estudio. A 2x cada página tarda la mitad más en abrir y usa unos 370 MB más de memoria.";

/// The fonts of this work's tags (Configuración de la obra).
fn work_fonts(app: &mut CapikomaApp, ui: &mut egui::Ui) -> Vec<Cmd> {
    let Some(work) = app.state.config.as_ref().and_then(|c| c.work.clone()) else { return vec![] };
    let operator = app.state.operator();
    super::work_tags::block(app, ui, &work, operator)
}

/// The shared font library (the gear's): everyone reads it and sorts its categories, the operators add and remove.
fn fonts(app: &mut CapikomaApp, ui: &mut egui::Ui) -> Vec<Cmd> {
    let mut cmds = vec![];
    let owner = app.state.operator();
    let Some(c) = &app.state.config else { return cmds };
    if loading(ui, &c.fonts) {
        return cmds;
    }
    let lib = c.fonts.ready().cloned().unwrap_or_default();
    // (each preview in its own font once loaded; at most a page of the library at a time)
    let ctx = ui.ctx().clone();
    let shown: Vec<config::LibFont> = config::fonts_matching(&lib, &c.font_q, &c.font_tag).into_iter().cloned().collect();
    let busy = c.busy.is_some();
    head(ui, "library", "Biblioteca", Some(lib.len()));
    // (each person reads what they may do: the operators the buttons they have, the rest who fills the library)
    muted(
        ui,
        if owner {
            "Todas las fuentes de Capikoma, para todos los scans. Las categorías sirven para encontrarlas (diálogo, gritos, a mano). Una fuente quitada va a una papelera del servidor y los textos que la usan conservan sus píxeles."
        } else {
            "Todas las fuentes de Capikoma, para todos los scans; las categorías sirven para encontrarlas. Las suben los operadores de Capikoma: si te falta una, pídesela."
        },
    );
    ui.add_space(4.0);
    let mut tags: Vec<String> = lib.iter().flat_map(|f| f.tags.clone()).collect();
    tags.sort();
    tags.dedup();
    let (mut q, mut tag, mut folder, limit) = (c.font_q.clone(), c.font_tag.clone(), c.font_folder.clone(), c.font_shown);
    let mut upload = false;
    ui.horizontal(|ui| {
        ui.add(theme::icon("search", 15.0, theme::muted()));
        theme::edit(ui, egui::TextEdit::singleline(&mut q).hint_text("Buscar por nombre o categoría").desired_width(220.0));
        let shown = if tag.is_empty() { "Todas las categorías".to_string() } else { tag.clone() };
        let r = theme::combo(ui, egui::ComboBox::from_id_salt("font-tag").selected_text(shown).width(150.0), |ui| {
            ui.selectable_value(&mut tag, String::new(), "Todas las categorías");
            for t in &tags {
                ui.selectable_value(&mut tag, t.clone(), t);
            }
        });
        let all: Vec<String> = std::iter::once(String::new()).chain(tags.iter().cloned()).collect();
        if let Some(t) = theme::wheel_pick(ui, &r.response, &all, &tag) {
            tag = t;
        }
        if owner {
            theme::edit(ui, egui::TextEdit::singleline(&mut folder).hint_text("Carpeta: Subidas").desired_width(150.0))
                .on_hover_text("Carpeta de la biblioteca donde quedan (dentro de fuentes/)");
            upload = theme::Btn::secondary("Subir fuentes").icon("upload").tip("Subir archivos .ttf u .otf a la biblioteca").loading(busy).show(ui).clicked();
        }
    });
    let mut tag_edit = c.tag_edit.clone();
    let mut save_tags: Option<String> = None;
    let mut del: Option<String> = None;
    let asked = c.font_del.clone();
    if shown.is_empty() {
        muted(ui, "Ninguna fuente coincide.");
    }
    for f in shown.iter().take(limit) {
        let fam = app.fonts.family(&app.client, &ctx, &f.file);
        let typed = tag_edit.entry(f.file.clone()).or_insert_with(|| f.tags.join(", "));
        row(
            ui,
            |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(config::font_name(&f.file)).font(theme::semi(theme::fs_md())));
                    muted(ui, format!("{} KB", (f.bytes / 1024).max(1)));
                });
                if let Some(fam) = fam {
                    ui.label(RichText::new(config::FONT_SAMPLE).font(egui::FontId::new(theme::fs_lg(), fam)));
                }
                if asked.as_deref() == Some(f.file.as_str()) {
                    ui.label(RichText::new("Sale de la biblioteca: los textos que la usan conservan sus píxeles, pero Capishot la marcará como faltante. Pulsa Quitar otra vez para confirmar.").size(theme::fs_sm()).color(theme::stale()));
                }
            },
            |ui| {
                if owner {
                    let r = theme::edit(ui, egui::TextEdit::singleline(typed).hint_text("categorías, separadas por comas").desired_width(200.0))
                        .on_hover_text("Categorías de esta fuente: Enter o salir del campo para guardar");
                    if r.lost_focus() {
                        save_tags = Some(f.file.clone());
                    }
                } else if !f.tags.is_empty() {
                    muted(ui, f.tags.join(", "));
                }
                if owner && theme::Btn::icon_only("trash-2", "Quitar de la biblioteca (va a la papelera del servidor)").show(ui).clicked() {
                    del = Some(f.file.clone());
                }
            },
        );
    }
    let more = shown.len().saturating_sub(limit);
    let mut show_more = false;
    if more > 0 {
        ui.add_space(6.0);
        show_more = theme::Btn::secondary(&format!("Mostrar {} más de {more}", more.min(config::FONTS_PAGE)))
            .icon("chevron-down")
            .tip("Mostrar más resultados")
            .show(ui)
            .clicked();
    }
    let Some(c) = &mut app.state.config else { return cmds };
    if q != c.font_q || tag != c.font_tag {
        c.font_shown = config::FONTS_PAGE;
    } else if show_more {
        c.font_shown += config::FONTS_PAGE;
    }
    (c.font_q, c.font_tag, c.font_folder, c.tag_edit) = (q, tag, folder, tag_edit);
    if let Some(f) = save_tags {
        cmds.extend(c.save_tags(&f).into_iter().map(Cmd::Cfg));
    }
    if let Some(f) = del {
        if c.font_del.as_deref() == Some(f.as_str()) {
            cmds.extend(c.delete_font(&f).into_iter().map(Cmd::Cfg));
        } else {
            c.font_del = Some(f);
        }
    }
    if upload {
        cmds.push(Cmd::PickFonts { folder: c.font_folder.clone() });
    }
    cmds
}

// ---- Preferencias: this app's own

fn prefs(app: &mut CapikomaApp, ui: &mut egui::Ui) -> Vec<Cmd> {
    let mut cmds = vec![];
    // (the size first: it changes how everything below reads)
    head(ui, "monitor-smartphone", "Tamaño", None);
    muted(ui, "El tamaño de todo en esta app: letras, botones y paneles.");
    ui.add_space(4.0);
    let labels: Vec<String> = SCALES.iter().map(|s| format!("{} %", (s * 100.0).round())).collect();
    let cur = app.state.prefs.scale;
    let items: Vec<_> = SCALES.iter().zip(&labels).map(|(s, l)| (Seg::Text(l.as_str()), "", (s - cur).abs() < 0.001)).collect();
    if let Some(i) = theme::group(ui, &items) {
        cmds.extend(app.state.set_scale(SCALES[i]));
    }
    looks(app, ui);
    head(ui, "images", "Tira de páginas", None);
    muted(ui, "Dónde van las páginas del capítulo mientras trabajas en una. Abajo se pliega con su botón o con Mayús+O.");
    ui.add_space(4.0);
    {
        use crate::pagestate::StripAt;
        let at = app.state.prefs.strip_at;
        let items = [
            (Seg::Text("Abajo"), "Bajo la página, como una tira", at == StripAt::Bottom),
            (Seg::Text("Panel derecho"), "Una pestaña más del panel de la página, junto a Paso y Agente", at == StripAt::Side),
            (Seg::Text("Oculta"), "Sin tira: las páginas se cambian con las flechas o desde la miga de pan", at == StripAt::Hidden),
        ];
        if let Some(i) = theme::group(ui, &items) {
            cmds.extend(app.state.set_strip_at([StripAt::Bottom, StripAt::Side, StripAt::Hidden][i]));
        }
    }
    head(ui, "images", "Caché", None);
    let cache = app.state.config.as_ref().and_then(|c| c.cache);
    match cache {
        Some((n, b)) => {
            muted(
                ui,
                format!(
                    "Las miniaturas y las páginas que ya viste se guardan en esta PC para abrirlas al instante: {}, {}.",
                    crate::library::plural(n, "imagen", "imágenes"),
                    crate::library::bytes_es(b)
                ),
            );
            ui.add_space(4.0);
            if theme::Btn::secondary("Vaciar caché")
                .icon("trash-2")
                .tip("Borrar las miniaturas y las páginas guardadas: vuelven del servidor a medida que las ves")
                .disabled((n == 0).then_some("No hay imágenes guardadas"))
                .show(ui)
                .clicked()
            {
                match crate::platform::cache_clear() {
                    Ok(()) => {
                        app.state.toast("Caché vaciada", false);
                    }
                    Err(e) => {
                        log::warn!("cache: {e}");
                        app.state.toast("No se pudo vaciar la caché: algún archivo está en uso. Cierra las páginas abiertas y prueba de nuevo.", true);
                    }
                }
                if let Some(c) = &mut app.state.config {
                    c.cache = crate::platform::cache_size();
                }
            }
        }
        None => muted(ui, "En el navegador, las imágenes las guarda el propio navegador."),
    }
    head(ui, "refresh-cw", "Actualizaciones", None);
    ui.label(RichText::new(crate::title()).size(theme::fs_md()));
    if app.updates.supported() {
        muted(
            ui,
            "Capikoma busca versiones nuevas en capichan.com cada media hora, las descarga mientras trabajas y comprueba que son nuestras. Se instalan cuando pulsas Reiniciar para actualizar, arriba o en el inicio.",
        );
        ui.add_space(4.0);
        let st = app.updates.state();
        let v = crate::update::view(&st, app.state.prefs.install_on_quit);
        let last = app.updates.last_check().map(|t| crate::library::ago_es(t, crate::library::now_ms()));
        let line = match (&st, v.title, v.line) {
            (crate::update::UpdateState::Failed { .. }, _, Some((l, _))) => l,
            (crate::update::UpdateState::Checking, _, Some((l, _))) => l,
            (_, Some(t), _) => t,
            _ => match &last {
                Some(w) => format!("Tienes la última versión. Buscada {w}."),
                None => "Todavía no buscó una versión nueva desde que abriste Capikoma.".into(),
            },
        };
        muted(ui, line);
        ui.add_space(4.0);
        let checking = matches!(st, crate::update::UpdateState::Checking | crate::update::UpdateState::Downloading { .. });
        if theme::Btn::secondary("Buscar actualizaciones").icon("refresh-cw").tip("Buscar una versión nueva ahora").loading(checking).show(ui).clicked() {
            app.updates.check_now();
        }
        ui.add_space(6.0);
        let mut on = app.state.prefs.install_on_quit;
        if theme::check(ui, &mut on, "Instalar las actualizaciones al cerrar Capikoma", true)
            .on_hover_text("Una versión ya descargada se instala cuando cierras la app, sin que tengas que reiniciar")
            .changed()
        {
            cmds.extend(app.state.set_install_on_quit(on));
        }
        ui.add_space(8.0);
        let channel = app.state.prefs.update_channel;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Canal de actualizaciones").size(theme::fs_md()));
            use crate::update::Channel;
            let items = [
                (theme::Seg::Text("Estable"), "Las versiones cuando ya pasaron por Experimental", channel == Channel::Stable),
                (theme::Seg::Text("Experimental"), "Cada versión apenas sale", channel == Channel::Experimental),
            ];
            if let Some(i) = theme::group(ui, &items) {
                let to = if i == 0 { Channel::Stable } else { Channel::Experimental };
                if to != channel {
                    cmds.extend(app.state.set_update_channel(to));
                    crate::update::set_channel(app.updates.as_ref(), to);
                }
            }
        });
        let stable = app.updates.stable_version();
        let quiet = crate::update::ahead_of_stable(app.state.prefs.update_channel, crate::version(), stable.as_deref());
        muted(ui, quiet.as_deref().unwrap_or("Experimental: recibes cada versión antes, puede traer errores."));
    } else if cfg!(target_arch = "wasm32") {
        muted(ui, "En el navegador siempre usas la última versión: llega al abrir la página.");
    } else {
        muted(ui, "En este sistema las versiones nuevas se instalan a mano.");
    }
    super::usage::prefs(ui);
    head(ui, "app-window", "Capishot completo", None);
    muted(ui, "Con todos los menús, paneles y herramientas de Capishot, sobre la misma página. Se abre desde la página o con la tecla F.");
    ui.add_space(4.0);
    let mut own = app.state.prefs.capishot_theme;
    if theme::check(ui, &mut own, "Con el tema de Capishot", true)
        .on_hover_text("Sin marcar, Capishot completo usa los colores del tema de Capikoma elegido arriba")
        .changed()
    {
        cmds.extend(app.state.set_capishot_theme(own));
    }
    head(ui, "link", "Servidor", None);
    ui.label(RichText::new(app.client.base()).size(theme::fs_md()).monospace());
    head(ui, "info", "Acerca de", None);
    muted(ui, "El editor de páginas es Capishot (capishot-host, de ArtCraft Team y los autores de PhotoCraft), con licencia MIT o Apache 2.0.");
    ui.add_space(4.0);
    egui::CollapsingHeader::new(RichText::new("Licencias").size(theme::fs_md())).id_salt("licencias").show(ui, |ui| {
        for (name, text) in
            [("MIT", include_str!("../../assets/licenses/capishot-LICENSE-MIT")), ("Apache 2.0", include_str!("../../assets/licenses/capishot-LICENSE-APACHE"))]
        {
            ui.label(RichText::new(format!("Capishot, licencia {name}")).font(theme::semi(theme::fs_md())));
            egui::ScrollArea::vertical().id_salt(name).max_height(180.0).show(ui, |ui| {
                ui.label(RichText::new(text).size(theme::fs_sm()).color(theme::muted()));
            });
            ui.add_space(6.0);
        }
    });
    muted(ui, "Para usar otro servidor, abre Capikoma con --url o con la variable CAPIKOMA_URL. Cada servidor guarda su propia sesión.");
    // (what few people touch, folded)
    ui.add_space(10.0);
    egui::CollapsingHeader::new(RichText::new("Avanzado").font(theme::semi(theme::fs_lg()))).id_salt("prefs-advanced").show(ui, |ui| profiles(app, ui));
    cmds
}

/// Apariencia: every theme as a small picture of itself (its ground, a panel, its words and its main button), the
/// one in use outlined; a click puts it on the whole app and the canvas at once.
fn looks(app: &mut CapikomaApp, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    head(ui, "palette", "Apariencia", None);
    muted(
        ui,
        "El tema cambia toda la app y el lienzo de Capishot a la vez. Son los temas de Capishot: también sirven los que hagas o descargues para Capishot.",
    );
    ui.add_space(6.0);
    let current = app.look.theme.clone();
    let mut chosen = None;
    let per_row = ((ui.available_width() + 10.0) / 142.0).floor().max(1.0) as usize;
    // (light and dark apart, each under its word: by how light the theme's ground is)
    let (dark, light): (Vec<_>, Vec<_>) = app.look.choices().into_iter().partition(|(_, c)| {
        let bg = c.palette().bg;
        0.2126 * f32::from(bg.r()) + 0.7152 * f32::from(bg.g()) + 0.0722 * f32::from(bg.b()) < 128.0
    });
    for (word, group) in [("Oscuros", dark), ("Claros", light)] {
        if group.is_empty() {
            continue;
        }
        ui.label(RichText::new(word).size(theme::fs_sm()).color(theme::muted()));
        ui.add_space(2.0);
        for row in group.chunks(per_row) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                for (id, c) in row {
                    if swatch(ui, c, *id == current).clicked() {
                        chosen = Some(id.clone());
                    }
                }
            });
            ui.add_space(2.0);
        }
        ui.add_space(6.0);
    }
    if let Some(id) = chosen.filter(|id| *id != current) {
        app.set_theme(&ctx, &id);
    }
    ui.add_space(8.0);
    let custom = app.look.themes.iter().any(|t| t.id == current);
    let name = app.look.choice().name();
    let mut items = vec![
        theme::Btn::secondary("Importar tema").icon("upload").tip("Un archivo .theme.capishot: queda en esta PC y en uso"),
        theme::Btn::secondary("Exportar este tema").icon("download").tip("Guardar el tema en uso como .theme.capishot, para Capishot o para otra PC"),
    ];
    if custom {
        items.push(theme::Btn::danger("Eliminar tema").icon("trash-2").tip("Eliminar este tema importado de esta PC: vuelve el de Capikoma"));
    }
    match ui.horizontal(|ui| theme::buttons(ui, items)).inner {
        Some(0) => app.pick_theme(),
        Some(1) => app.export_theme(&current),
        Some(2) => app.delete_theme(&ctx, &current),
        _ => {}
    }
    ui.add_space(2.0);
    muted(ui, format!("En uso: {name}. Se recuerda en esta PC; el servidor todavía no guarda el tema de cada cuenta."));
}

/// A theme drawn small with its own palette, its name under it.
fn swatch(ui: &mut egui::Ui, c: &theme::Choice, on: bool) -> egui::Response {
    let p = c.palette();
    let (rect, r) = ui.allocate_exact_size(Vec2::new(132.0, 96.0), egui::Sense::click());
    theme::ring(ui, &r);
    let pic = egui::Rect::from_min_size(rect.min, Vec2::new(rect.width(), 70.0));
    let painter = ui.painter();
    let round = egui::CornerRadius::same(p.radius.min(8));
    painter.rect(pic, round, p.bg, egui::Stroke::new(1.0, p.line2), egui::StrokeKind::Inside);
    let side = egui::Rect::from_min_max(pic.min + Vec2::splat(1.0), egui::pos2(pic.left() + 34.0, pic.bottom() - 1.0));
    painter.rect_filled(side, egui::CornerRadius { nw: round.nw, sw: round.sw, ne: 0, se: 0 }, p.panel);
    for (i, w) in [18.0, 14.0, 20.0].into_iter().enumerate() {
        let y = side.top() + 12.0 + i as f32 * 9.0;
        painter.hline(side.left() + 7.0..=side.left() + 7.0 + w, y, egui::Stroke::new(2.0, if i == 0 { p.text } else { p.muted }));
    }
    let x = side.right() + 10.0;
    painter.text(egui::pos2(x, pic.top() + 8.0), egui::Align2::LEFT_TOP, "Aa", theme::semi(15.0), p.text);
    painter.hline(x..=x + 64.0, pic.top() + 33.0, egui::Stroke::new(2.0, p.muted));
    let btn = egui::Rect::from_min_size(egui::pos2(x, pic.bottom() - 22.0), Vec2::new(46.0, 14.0));
    painter.rect_filled(btn, egui::CornerRadius::same(p.radius.min(7)), p.accent_fill);
    painter.hline(btn.left() + 10.0..=btn.right() - 10.0, btn.center().y, egui::Stroke::new(2.0, p.on_accent));
    painter.rect_filled(
        egui::Rect::from_min_size(egui::pos2(btn.right() + 8.0, btn.top()), Vec2::new(30.0, 14.0)),
        egui::CornerRadius::same(p.radius.min(7)),
        p.panel2,
    );
    if on || r.hovered() {
        let ring = if on { theme::focus() } else { theme::line2() };
        painter.rect_stroke(pic.expand(2.0), egui::CornerRadius::same(p.radius.min(8) + 2), egui::Stroke::new(2.0, ring), egui::StrokeKind::Outside);
    }
    let name = c.name();
    theme::text_fit(
        painter,
        egui::pos2(rect.left(), pic.bottom() + 8.0),
        egui::Align2::LEFT_TOP,
        &name,
        if on { theme::semi(theme::fs_sm()) } else { egui::FontId::proportional(theme::fs_sm()) },
        if on { theme::text() } else { theme::muted() },
        rect.width(),
    );
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, &name));
    r.on_hover_text(format!("Usar el tema {name}")).on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Perfil: the profile in use, the ones kept on this PC (Usar, Eliminar), Guardar como perfil, and the file:
/// Importar, Exportar (a .proj.capishot that Capishot opens too) and Restablecer.
fn profiles(app: &mut CapikomaApp, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    head(ui, "sliders-horizontal", "Perfil", None);
    muted(
        ui,
        "Un perfil lleva el tema, los atajos, el espacio de trabajo y las preferencias de Capishot, y las de Capikoma: el panel de obras, la vista y el orden de la biblioteca, el panel de la página, el tamaño y el de la ventana. Es un archivo .proj.capishot: Capishot también lo abre.",
    );
    ui.add_space(4.0);
    let in_use = app.look.profile.clone();
    ui.label(
        RichText::new(if in_use.is_empty() { "En uso: el de Capikoma, como viene".to_string() } else { format!("En uso: {in_use}") }).size(theme::fs_md()),
    );
    let mut switch = None;
    let mut delete = None;
    for p in &app.look.profiles {
        row(
            ui,
            |ui| {
                ui.label(RichText::new(&p.name).size(theme::fs_md()).color(theme::text()));
            },
            |ui| match theme::buttons(
                ui,
                vec![
                    theme::Btn::danger("Eliminar").size(theme::Size::Sm).tip("Eliminar este perfil de esta PC"),
                    theme::Btn::secondary("Usar")
                        .size(theme::Size::Sm)
                        .tip("Poner este perfil en uso")
                        .disabled((p.name == in_use).then_some("Ya está en uso")),
                ],
            ) {
                Some(0) => delete = Some(p.name.clone()),
                Some(1) => switch = Some(p.name.clone()),
                _ => {}
            },
        );
    }
    if let Some(n) = switch {
        app.switch_profile(&ctx, &n);
    }
    if let Some(n) = delete {
        app.delete_profile(&n);
    }
    ui.add_space(8.0);
    let id = egui::Id::unique("cfg-profile-name");
    let mut name: String = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    ui.horizontal(|ui| {
        let field = egui::Frame::new()
            .fill(theme::panel2())
            .stroke(egui::Stroke::new(1.0, theme::line2()))
            .corner_radius(egui::CornerRadius::same(theme::radius()))
            .inner_margin(egui::Margin::symmetric(10, 0))
            .show(ui, |ui| theme::edit(ui, egui::TextEdit::singleline(&mut name).hint_text("Nombre del perfil").frame(egui::Frame::NONE).desired_width(220.0)));
        theme::field_ring(ui, field.response.rect, field.inner.has_focus());
        let enter = field.inner.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let why = name.trim().is_empty().then_some("Escribe un nombre para el perfil");
        if theme::Btn::secondary("Guardar como perfil")
            .icon("save")
            .tip("Guardar en esta PC el tema y las preferencias de ahora con este nombre")
            .disabled(why)
            .show(ui)
            .clicked()
            || enter && why.is_none()
        {
            app.save_profile(&ctx, &name);
            name.clear();
        }
    });
    ui.data_mut(|d| d.insert_temp(id, name));
    ui.add_space(8.0);
    let picked = ui
        .horizontal(|ui| {
            theme::buttons(
                ui,
                vec![
                    theme::Btn::secondary("Importar perfil")
                        .icon("upload")
                        .tip("Un archivo .proj.capishot de Capikoma o de Capishot: queda en esta PC y en uso"),
                    theme::Btn::secondary("Exportar perfil").icon("download").tip("Guardar el perfil de ahora como .proj.capishot"),
                    theme::Btn::secondary("Restablecer")
                        .icon("rotate-ccw")
                        .tip("El tema de Capikoma y todas las preferencias como vienen; los perfiles guardados se quedan"),
                ],
            )
        })
        .inner;
    match picked {
        Some(0) => app.pick_profile(),
        Some(1) => app.export_profile(&ctx),
        Some(2) => app.reset_look(&ctx),
        _ => {}
    }
}


// ---- Tu scan: Prompts

/// The scan's AI: Rápido or Económico, its own translating prompt (Capikoma's to start from, Restaurar back to it), and
/// Probar on Capikoma's sample page or the person's picture before saving.
fn prompts(app: &mut CapikomaApp, ui: &mut egui::Ui) -> Vec<Cmd> {
    use crate::theme::{Btn, Size};
    let mut cmds = vec![];
    let Some(c) = &mut app.state.config else { return cmds };
    if loading(ui, &c.prompts) {
        return cmds;
    }
    let v = c.prompts.ready().cloned().unwrap_or_default();
    let busy = c.busy.is_some();
    ui.label(
        RichText::new(format!(
            "De {}: el modo y el prompt de traducción que usan Traducir con IA, el flujo automático, Capibot y los agentes en todas las obras del scan.",
            v["nombre"].as_str().unwrap_or("tu scan")
        ))
        .size(theme::fs_sm())
        .color(theme::muted()),
    );
    ui.add_space(14.0);
    // ---- the mode
    ui.label(RichText::new("Modo").font(theme::semi(theme::fs_md())));
    ui.add_space(4.0);
    let modes: Vec<(String, String, String)> = v["modes"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|m| (m["id"].as_str().unwrap_or("").to_string(), m["nombre"].as_str().unwrap_or("").to_string(), m["que"].as_str().unwrap_or("").to_string()))
        .collect();
    ui.horizontal(|ui| {
        for (id, name, _) in &modes {
            let on = c.prompt_mode == *id;
            if Btn::new(if on { theme::Kind::SegOn } else { theme::Kind::Seg }, name).size(Size::Sm).show(ui).clicked() {
                c.prompt_mode = id.clone();
            }
        }
    });
    if let Some((_, _, what)) = modes.iter().find(|m| m.0 == c.prompt_mode) {
        ui.label(RichText::new(what).size(theme::fs_sm()).color(theme::muted()));
    }
    ui.add_space(16.0);
    // ---- the translating prompt
    ui.horizontal(|ui| {
        ui.label(RichText::new("Prompt de traducción").font(theme::semi(theme::fs_md())));
        let own = !c.prompt_is_default();
        ui.label(RichText::new(if own { "propio del scan" } else { "el de Capikoma" }).size(theme::fs_sm()).color(if own { theme::accent() } else { theme::muted() }));
    });
    ui.label(RichText::new("Cómo traduce la IA: tono, tuteo o voseo, signos, nombres, lo que no se traduce. Se suma a las Reglas de cada obra.").size(theme::fs_sm()).color(theme::muted()));
    ui.add_space(6.0);
    let most = v["most"].as_u64().unwrap_or(20000) as usize;
    egui::ScrollArea::vertical().id_salt("prompt-text").max_height(300.0).show(ui, |ui| {
        ui.add(egui::TextEdit::multiline(&mut c.prompt_text).desired_width(f32::INFINITY).desired_rows(14).char_limit(most).font(egui::TextStyle::Monospace));
    });
    ui.add_space(6.0);
    let changed = c.prompts_changed();
    let mut go_save = false;
    ui.horizontal(|ui| {
        let mut items = vec![theme::Btn::primary("Guardar").tip("El modo y el prompt quedan para todo el scan").loading(c.busy == Some(crate::config::What::SavePrompts))];
        if !changed || busy {
            items[0] = items[0].clone().disabled(Some(if busy { "Guardando…" } else { "No hay cambios que guardar" }));
        }
        if theme::buttons(ui, items).is_some() {
            go_save = true;
        }
        if !c.prompt_is_default() && Btn::quiet("Restaurar el de Capikoma").size(Size::Sm).tip("Vuelve al prompt que trae Capikoma (lo guardas con Guardar)").show(ui).clicked() {
            c.prompt_default();
        }
        if changed {
            ui.label(RichText::new("Sin guardar").size(theme::fs_sm()).color(theme::stale()));
        }
    });
    if go_save {
        let calls = c.save_prompts();
        return app.state.config_calls(Ok(calls));
    }
    ui.add_space(18.0);
    // ---- Probar
    ui.label(RichText::new("Probar").font(theme::semi(theme::fs_md())));
    ui.label(
        RichText::new("Lee y traduce una página con el prompt y el modo de arriba, sin guardar nada. Cuesta unos centavos del saldo del scan.")
            .size(theme::fs_sm())
            .color(theme::muted()),
    );
    ui.add_space(6.0);
    let testing = matches!(c.prompt_test, Load::Loading);
    let mut sample = false;
    let mut pick = false;
    ui.horizontal(|ui| {
        if Btn::secondary("Con la página de ejemplo").icon("play").size(Size::Sm).loading(testing).disabled(testing.then_some("Ya está probando")).show(ui).clicked() {
            sample = true;
        }
        if Btn::secondary("Con una imagen tuya…").icon("upload").size(Size::Sm).disabled(testing.then_some("Ya está probando")).show(ui).clicked() {
            pick = true;
        }
    });
    if sample {
        let call = c.test_prompt(None);
        cmds.push(Cmd::Cfg(call));
    }
    if pick {
        let call = c.test_prompt(None);
        cmds.push(Cmd::PickPromptImage(Box::new(call)));
    }
    ui.add_space(8.0);
    match &c.prompt_test {
        Load::Loading => {
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().size(14.0).color(theme::muted()));
                ui.label(RichText::new("Leyendo y traduciendo la página…").size(theme::fs_sm()).color(theme::muted()));
            });
        }
        Load::Failed(e) => {
            ui.label(RichText::new(e).size(theme::fs_sm()).color(theme::err()));
        }
        Load::Ready(r) if r["cancelled"] != true => {
            let items = r["items"].as_array().cloned().unwrap_or_default();
            ui.label(
                RichText::new(format!(
                    "{} textos en {} s, modo {}, US${:.4}",
                    items.len(),
                    r["secs"].as_f64().unwrap_or(0.0),
                    if r["mode"] == "economico" { "Económico" } else { "Rápido" },
                    r["cobrado"].as_f64().unwrap_or(0.0)
                ))
                .size(theme::fs_sm())
                .color(theme::muted()),
            );
            ui.add_space(4.0);
            egui::Grid::new("prompt-test").num_columns(2).spacing([16.0, 6.0]).striped(true).show(ui, |ui| {
                ui.label(RichText::new("Original").size(theme::fs_sm()).color(theme::muted()));
                ui.label(RichText::new("Español").size(theme::fs_sm()).color(theme::muted()));
                ui.end_row();
                for it in &items {
                    ui.add(egui::Label::new(RichText::new(it["source"].as_str().unwrap_or("")).size(theme::fs_sm())).wrap());
                    ui.add(egui::Label::new(RichText::new(it["es"].as_str().unwrap_or("")).size(theme::fs_sm())).wrap());
                    ui.end_row();
                }
            });
        }
        _ => {}
    }
    if testing {
        ui.ctx().request_repaint_after(web_time::Duration::from_millis(200));
    }
    cmds
}
