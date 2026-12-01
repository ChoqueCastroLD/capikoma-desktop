//! Capibot on the screens: its lines where it's started (the Agente tab), Usar Capibot (the window that starts it: a
//! range of the chapter's real pages, what it would do there, the part, the mode, the cap and the price), its face,
//! and its conversation, a panel docked at the right of the work's screens: what it says as it works, its questions
//! with their buttons, what the people write, its spending and its cap in the head, Pausar and Detener. Between runs
//! the panel shows the last conversation and what's written there opens the window. What's chosen is capibot.rs's.

use eframe::egui::{self, Color32, RichText, Vec2};

use crate::app::CapikomaApp;
use crate::capibot::{self, Chat, MODOS, NAME, PARTES, Run, Said, Sheet};
use crate::state::{Cmd, Dialog};
use crate::theme::{self, Btn, Seg, Size};

const W: f32 = 540.0;
const LABEL_W: f32 = 104.0;
/// The room of what it would do, and of the price or why it can't start: a choice that changes them moves nothing.
const PLAN_H: f32 = 40.0;
const PRICE_H: f32 = 52.0;
/// The conversation panel's width, its head's and its composer's heights.
pub const CHAT_W: f32 = 384.0;
const HEAD_H: f32 = 58.0;
const AVATAR: f32 = 28.0;
/// Under the composer: why a message didn't go, or what talking costs, always in the same room.
const NOTE_H: f32 = 34.0;
/// Messages of the same sender within this long go together, under one face and name.
const GROUP_MS: u64 = 120_000;

fn muted(ui: &mut egui::Ui, text: impl Into<String>) {
    ui.add(egui::Label::new(RichText::new(text.into()).size(theme::fs_sm()).color(theme::muted())).wrap());
}

/// Capibot's face: the same on every screen and every run (its mark on its colour), never a letter in a circle.
pub fn paint_face(ui: &egui::Ui, rect: egui::Rect) {
    let r = rect.width() / 2.0;
    ui.painter().circle_filled(rect.center(), r, theme::accent());
    let inner = egui::Rect::from_center_size(rect.center(), Vec2::splat(rect.width() * 0.62));
    theme::icon("bot", inner.width(), Color32::WHITE).paint_at(ui, inner);
}

/// The ring round its face while it works: a quarter of a ring going round (transform only, repainted while it works).
pub fn paint_ring(ui: &egui::Ui, c: egui::Pos2, r: f32) {
    let t = ui.input(|i| i.time) as f32;
    let a0 = t * 4.0;
    let pts: Vec<egui::Pos2> = (0..=24).map(|k| c + Vec2::angled(a0 + k as f32 / 24.0 * std::f32::consts::FRAC_PI_2 * 1.4) * r).collect();
    ui.painter().circle_stroke(c, r, egui::Stroke::new(2.0, theme::accent().gamma_multiply(0.25)));
    ui.painter().add(egui::Shape::line(pts, egui::Stroke::new(2.0, theme::accent())));
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
}

/// What it's doing while it works, under its last message: its words and three quiet dots that move (opacity only),
/// never a silent wait. None: it isn't working, or it waits for an answer (its question says so).
pub fn busy_words(r: &Run, asks: bool) -> Option<String> {
    if !r.live() || r.state != "running" || asks {
        return None;
    }
    let b = r.busy.trim();
    Some(if b.is_empty() { "Preparando".to_string() } else { b.to_string() })
}

fn busy_line(ui: &mut egui::Ui, words: &str) {
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        // (under the messages' words, not their faces)
        ui.add_space(AVATAR + 16.0);
        ui.label(RichText::new(words).size(theme::fs_sm()).color(theme::muted()));
        let (rect, _) = ui.allocate_exact_size(Vec2::new(22.0, 12.0), egui::Sense::hover());
        let t = ui.input(|i| i.time) as f32;
        for k in 0..3 {
            // (each dot fades in and out a third of a turn after the one before)
            let a = 0.25 + 0.6 * (0.5 + 0.5 * (t * 3.2 - k as f32 * 0.9).sin());
            ui.painter().circle_filled(egui::pos2(rect.left() + 4.0 + k as f32 * 7.0, rect.center().y + 2.0), 2.0, theme::muted().gamma_multiply(a));
        }
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(50));
    });
}

/// While the scan has a Capibot run going: its face in the top bar, right of the person's, on every screen; a ring that
/// turns while it works, a dot while it waits for an answer. Pressed: its conversation (on its work).
pub fn top_face(app: &mut CapikomaApp, ui: &mut egui::Ui) -> Vec<Cmd> {
    let Some(r) = app.state.capibot.as_ref().and_then(|s| s.live()).cloned() else { return vec![] };
    let c = &app.state.capibot_chat;
    let asks = c.run.as_ref().is_some_and(|x| x.id == r.id) && open_ask(c);
    let working = r.state == "running" && !asks;
    let side = 28.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(side + 6.0), egui::Sense::click());
    let face = egui::Rect::from_center_size(rect.center(), Vec2::splat(side - 4.0));
    paint_face(ui, face);
    if working {
        paint_ring(ui, rect.center(), side / 2.0 + 1.0);
    }
    if asks {
        let dot = rect.right_top() + Vec2::new(-5.0, 5.0);
        ui.painter().circle_filled(dot, 4.5, theme::panel());
        ui.painter().circle_filled(dot, 3.5, theme::stale());
    }
    theme::ring(ui, &resp);
    let tip = if asks {
        format!("{NAME} te hizo una pregunta: abre su conversación")
    } else {
        format!("{NAME}: {}. Abre su conversación", r.now_es().to_lowercase())
    };
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, NAME));
    if !resp.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
        return vec![];
    }
    // (on its work: another work, or none open, goes there first)
    let mut cmds = vec![];
    if app.state.nav.work.as_deref() != Some(r.project.as_str()) && !r.project.is_empty() {
        let _ = app.state.close_config();
        cmds.extend(app.state.open_work(&r.project));
    }
    cmds.extend(app.state.capibot_chat_toggle(true));
    cmds
}

/// A run's line in one row (the welcome's): when it doesn't fit, its work's title is the part cut, with an ellipsis and the
/// whole title on hover, so what it does and the chapter stay to read (who asked too, when there's room for it).
pub fn line_one_row(ui: &mut egui::Ui, r: &Run, color: Color32) {
    let line = r.line();
    let text = |s: &str| RichText::new(s).size(theme::fs_md()).color(color);
    let width = |ui: &egui::Ui, s: &str| egui::WidgetText::from(text(s)).into_galley(ui, Some(egui::TextWrapMode::Extend), f32::INFINITY, egui::TextStyle::Body).size().x;
    let room = ui.available_width();
    let at = (!r.title.is_empty()).then(|| line.find(&r.title)).flatten();
    let Some(at) = at.filter(|_| width(ui, &line) > room) else {
        ui.add(egui::Label::new(text(&line)).truncate());
        return;
    };
    let (pre, post) = (&line[..at], &line[at + r.title.len()..]);
    // (with who asked, else without it: the welcome's column has room for the title's first words and the chapter only)
    let least = 6.0 * width(ui, "M…");
    let short = post.split(" (lo pidió").next().unwrap_or(post);
    let post = if room - width(ui, pre) - width(ui, post) >= least { post } else { short };
    let keep = room - width(ui, pre) - width(ui, post) - 1.0;
    // (too narrow even for a few letters of it: the whole line cut at its end)
    if keep < least / 2.0 {
        ui.add(egui::Label::new(text(&line)).truncate());
        return;
    }
    ui.spacing_mut().item_spacing.x = 0.0;
    ui.add(egui::Label::new(text(pre)).extend());
    let h = ui.spacing().interact_size.y;
    ui.allocate_ui_with_layout(Vec2::new(keep, h), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.set_max_width(keep);
        // (cut after its last whole word that fits, else inside a word; the whole title on hover and for a screen reader)
        let words: Vec<&str> = r.title.split_whitespace().collect();
        let cut = (1..words.len()).rev().map(|n| format!("{}…", words[..n].join(" ").trim_end_matches([',', ':', ';', '.', '-']))).find(|t| width(ui, t) <= keep);
        let resp = match cut {
            Some(t) => ui.add(egui::Label::new(text(&t)).sense(egui::Sense::hover())).on_hover_text(&r.title),
            None => ui.add(egui::Label::new(text(&r.title)).truncate()),
        };
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &r.title));
    });
    ui.add(egui::Label::new(text(post)).extend());
}

/// It asked something nobody answered yet (its face shows a dot, not a ring).
fn open_ask(c: &Chat) -> bool {
    let now = crate::library::now_ms();
    c.said.iter().any(|m| m.ask.as_ref().is_some_and(|a| a.choice.is_none() && (a.until == 0 || now < a.until)))
}

/// The scan's Capibot on this work, a few lines where it's started: what it's on and for whom, its spending, the
/// conversation and Detener; waiting in line; or how it ended.
pub fn state_lines(app: &mut CapikomaApp, ui: &mut egui::Ui, work: &str) -> Vec<Cmd> {
    let mut cmds = app.state.capibot_due();
    let Some(r) = app.state.capibot.as_ref().filter(|s| s.work == work).and_then(|s| s.run.clone()) else { return cmds };
    let ended_long_ago = !r.live() && crate::library::now_ms().saturating_sub(r.at) > 3_600_000;
    if ended_long_ago {
        return cmds;
    }
    // (running with its card on the list above: the card already says all this)
    if r.live() && app.state.watch.get(&r.token).is_some_and(|a| !a.ended) {
        return cmds;
    }
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(18.0), egui::Sense::hover());
        paint_face(ui, rect);
        ui.add(egui::Label::new(RichText::new(r.line()).size(theme::fs_md()).color(if r.end == "cap" || r.end == "balance" { theme::stale() } else { theme::text() })).wrap());
    });
    if r.live() {
        if !r.doing.is_empty() {
            muted(ui, format!("Ahora: {}", crate::wording::agent_call_es(&r.doing)));
        }
        muted(ui, r.spent_es());
        let items = vec![
            Btn::secondary("Conversación").icon("message-square").size(Size::Sm).tip("Lo que dice mientras trabaja: escríbele para preguntarle o cambiar lo que hace"),
            Btn::secondary("Detener").icon("ban").size(Size::Sm).tip("Lo que ya hizo queda hecho"),
        ];
        match ui.horizontal(|ui| theme::buttons(ui, items)).inner {
            Some(0) => cmds.extend(app.state.capibot_chat_toggle(true)),
            Some(_) => cmds.extend(app.state.capibot_stop(r.id)),
            None => {}
        }
    } else {
        if !r.said.is_empty() && r.end == "done" {
            muted(ui, r.said.lines().next().unwrap_or("").to_string());
        } else if r.end == "restart" {
            muted(ui, r.said.trim_start_matches("Se detuvo porque el servidor se reinició.").trim().to_string());
        }
        let mut items = vec![Btn::secondary("Conversación").icon("message-square").size(Size::Sm).tip("Lo que dijo y lo que le escribieron en esa corrida")];
        let resume = r.end == "restart" && !r.left.is_empty();
        if resume {
            items.push(Btn::primary("Seguir con las que faltan").icon("bot").size(Size::Sm).tip("Abre Usar Capibot con las páginas que no alcanzó a hacer"));
        }
        match ui.horizontal(|ui| theme::buttons(ui, items)).inner {
            Some(0) => cmds.extend(app.state.capibot_chat_toggle(true)),
            Some(_) => cmds.extend(app.state.capibot_resume(&r)),
            None => {}
        }
    }
    ui.add_space(8.0);
    cmds
}

/// Usar Capibot, beside Conectar un agente.
pub fn button<'a>(working: bool) -> Btn<'a> {
    let b = if working { Btn::secondary("Usar Capibot") } else { Btn::primary("Usar Capibot") };
    b.icon("bot").tip("El agente propio de Capikoma: trabaja en el servidor y se paga del saldo de Capikoma del scan")
}

fn row(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        ui.set_min_height(theme::H);
        ui.allocate_ui_with_layout(Vec2::new(LABEL_W, theme::H), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.set_min_width(LABEL_W);
            ui.label(RichText::new(label).size(theme::fs_md()).color(theme::muted()));
        });
        add(ui);
    });
    ui.add_space(6.0);
}

/// What it's busy on in the scan, and the takeover: Detener eso y usarlo aquí, then its confirmation.
fn busy(ui: &mut egui::Ui, d: &Sheet, r: &Run, sent: &mut Sheet) -> (bool, bool) {
    ui.add(egui::Label::new(RichText::new(r.line()).size(theme::fs_md())).wrap());
    ui.add_space(4.0);
    if !r.doing.is_empty() {
        muted(ui, format!("Ahora: {}", crate::wording::agent_call_es(&r.doing)));
    }
    muted(ui, format!("Pidió {} en modo {}. {}.", r.pages_es(), if r.modo == "calidad" { "Máxima calidad" } else { "Rápido" }, r.spent_es()));
    ui.add_space(10.0);
    muted(ui, "Hay un solo Capibot por scan. Para usarlo aquí, deja lo que está haciendo: las páginas que ya hizo quedan hechas.");
    ui.add_space(12.0);
    let (mut go, mut cancel) = (false, false);
    let (yes, tip) = (format!("Sí, detenerlo y usarlo en {}", d.chapter), format!("Pide confirmación: {NAME} deja {}, {}", r.title, r.chapter));
    ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), theme::H), egui::Layout::right_to_left(egui::Align::Center), |ui| {
        let items = if d.confirm {
            vec![Btn::secondary("Volver"), Btn::danger(&yes).icon("bot").disabled(d.sending.then_some("Empezando"))]
        } else {
            vec![Btn::secondary("Cancelar").tip("Esc"), Btn::danger("Detener eso y usarlo aquí").icon("ban").tip(&tip)]
        };
        match theme::buttons(ui, items) {
            Some(0) if d.confirm => sent.confirm = false,
            Some(0) => cancel = true,
            Some(_) if d.confirm => go = true,
            Some(_) => sent.confirm = true,
            None => {}
        }
    });
    if d.confirm {
        ui.add_space(6.0);
        ui.add(egui::Label::new(RichText::new(format!("¿Detener a {NAME} en {}, {}? Lo pidió {}.", r.title, r.chapter, r.by)).size(theme::fs_sm()).color(theme::stale())).wrap());
    }
    (go, cancel)
}

/// The window. -> (_, closed)
pub fn sheet(app: &mut CapikomaApp, ui: &mut egui::Ui, d: &Sheet, cmds: &mut Vec<Cmd>) -> (bool, bool) {
    ui.set_width(W);
    ui.label(RichText::new("Usar Capibot").font(theme::semi(theme::fs_xl())));
    ui.add_space(2.0);
    muted(ui, format!("{}, {}. El agente propio de Capikoma: trabaja en el servidor con las mismas herramientas que tu agente, te cuenta lo que hace en su conversación y le puedes escribir.", app.state.title(&d.work), d.chapter));
    ui.add_space(14.0);
    let mut sent = d.clone();
    if let Some(r) = d.busy.clone() {
        let (go, cancel) = busy(ui, d, &r, &mut sent);
        if go {
            keep(app, sent, d, cmds);
            cmds.extend(app.state.capibot_start(true, false));
            return (false, false);
        }
        keep(app, sent, d, cmds);
        return (false, cancel);
    }
    let pages = app.state.capibot_pages();
    // ---- one page, the one open or the one picked: never a chapter at once (the owner's rule)
    if sent.from.is_empty() {
        sent.from = pages.first().cloned().unwrap_or_default();
    }
    row(ui, "Página", |ui| {
        super::translate::page_pick(ui, "cb-from", &mut sent.from, "La página", &pages);
    });
    sent.to.clone_from(&sent.from);
    // ---- what it would do there, from the pages' state
    let priced = d.priced_now(&pages);
    let plan = d.plan.clone().filter(|_| priced);
    let nothing = plan.as_ref().is_some_and(|p| p.nothing());
    ui.allocate_ui_with_layout(Vec2::new(W, PLAN_H), egui::Layout::top_down(egui::Align::Min), |ui| {
        ui.set_min_height(PLAN_H);
        match &plan {
            Some(p) if nothing => {
                ui.add(egui::Label::new(RichText::new(&p.said).size(theme::fs_md()).color(theme::text())).wrap());
                muted(ui, "No queda nada que hacer en estas páginas. Revisar el capítulo las revisa y te dice qué encontró, sin cambiar nada.");
            }
            Some(p) => {
                ui.add(egui::Label::new(RichText::new(format!("Lo que haría: {}.", p.said.trim_end_matches('.'))).size(theme::fs_md()).color(theme::text())).wrap());
                if p.todo < p.total {
                    muted(ui, "Las páginas ya terminadas no las toca.");
                }
            }
            None => muted(ui, "Mirando cómo están las páginas"),
        }
    });
    ui.add_space(6.0);
    if !nothing {
        row(ui, "Qué hace", |ui| {
            let items: Vec<(Seg, &str, bool)> = PARTES.iter().map(|(id, name, tip)| (Seg::Text(name), *tip, d.parte == *id)).collect();
            if let Some(i) = theme::group(ui, &items) {
                sent.parte = PARTES[i].0.into();
            }
        });
        row(ui, "Modo", |ui| {
            let items: Vec<(Seg, &str, bool)> = MODOS.iter().map(|(id, name, tip)| (Seg::Text(name), *tip, d.modo == *id)).collect();
            if let Some(i) = theme::group(ui, &items) {
                sent.modo = MODOS[i].0.into();
            }
        });
    }
    row(ui, "Tope de gasto", |ui| {
        ui.label(RichText::new("US$").size(theme::fs_md()).color(theme::muted()));
        let hint = if nothing { d.estimate.as_ref().map(|e| format!("{:.2}", crate::capibot::review_cap(e.review))).unwrap_or_default() } else { d.cap_hint() };
        ui.add(egui::TextEdit::singleline(&mut sent.cap).desired_width(80.0).hint_text(hint).font(egui::FontId::proportional(theme::fs_md())))
            .on_hover_text("Se detiene solo al llegar aquí. Vacío: el doble del costo estimado");
    });
    if !d.note.is_empty() {
        row(ui, "Le dices", |ui| {
            ui.add(egui::Label::new(RichText::new(format!("«{}»", d.note)).size(theme::fs_md())).truncate()).on_hover_text("Lo que escribiste en su conversación: lo lee antes de empezar");
        });
    }
    muted(ui, "Nunca escala páginas por su cuenta. Pregunta antes de gastar en algo que no pediste o de pisar tu trabajo: la pregunta sale en su conversación.");
    ui.add_space(8.0);
    // ---- the price, or why it can't start, in a room of its own
    let scan = super::translate::payer(app, &d.work);
    let scan_name = scan.as_ref().map(|s| s.nombre.clone()).unwrap_or_default();
    let off = super::billing::paid_off(app, &d.work);
    let (said, is_err) = if !d.err.is_empty() {
        (d.err.clone(), true)
    } else if scan.is_err() {
        ("Entra con tu cuenta de un scan: Capibot se paga del saldo de Capikoma del scan de la obra.".to_string(), true)
    } else if let Some(o) = &off {
        (o.why.clone(), true)
    } else {
        match &d.estimate {
            Some(e) if priced && nothing => (format!("Revisar cuesta unos US${:.2} {}.", e.review, crate::billing::from_balance(&scan_name)), false),
            Some(e) if priced => (capibot::price_line(e, &scan_name), false),
            _ => ("Calculando el costo".to_string(), false),
        }
    };
    let topup = scan.as_ref().ok().filter(|s| d.topup || crate::translate::needs_topup(s)).cloned();
    ui.allocate_ui_with_layout(Vec2::new(W, PRICE_H), egui::Layout::right_to_left(egui::Align::Min), |ui| {
        ui.set_min_height(PRICE_H);
        if let Some(s) = &topup {
            super::billing::recargar(&mut app.state, ui, s, Size::Sm);
            ui.add_space(8.0);
        }
        ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.add(egui::Label::new(RichText::new(said).size(theme::fs_sm()).color(if is_err { theme::err() } else { theme::muted() })).wrap());
        });
    });
    ui.add_space(6.0);
    let why_not = if scan.is_err() {
        Some("Esta obra no tiene un scan que pague")
    } else if let Some(o) = &off {
        Some(o.why.as_str())
    } else if topup.is_some() {
        Some("El scan no tiene saldo de Capikoma")
    } else if !priced || d.plan.is_none() {
        Some("Mirando cómo están las páginas")
    } else if d.sending {
        Some("Empezando")
    } else {
        None
    };
    let (mut go, mut cancel) = (false, false);
    ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), theme::H), egui::Layout::right_to_left(egui::Align::Center), |ui| {
        let main = if nothing {
            Btn::primary("Revisar el capítulo").paid().icon("scan-search").tip("Solo revisa las páginas y te cuenta qué encontró en su conversación. No cambia nada si no se lo pides").disabled(why_not)
        } else {
            Btn::primary("Empezar").paid().icon("bot").disabled(why_not)
        };
        match theme::buttons(ui, vec![Btn::secondary("Cancelar").tip("Esc"), main]) {
            Some(0) => cancel = true,
            Some(_) => go = true,
            None => {}
        }
    });
    keep(app, sent, d, cmds);
    if go {
        cmds.extend(app.state.capibot_start(false, nothing));
    }
    (false, cancel)
}

/// What the person changed: kept, and the estimate asked again when it depends on it.
fn keep(app: &mut CapikomaApp, sent: Sheet, d: &Sheet, cmds: &mut Vec<Cmd>) {
    if sent != *d
        && let Some(Dialog::Capibot(x)) = &mut app.state.dialog
    {
        if sent.cap != d.cap {
            x.err.clear();
        }
        **x = sent;
    }
    cmds.extend(app.state.capibot_price());
}

// ---- the conversation

/// A message's time, quiet: `14:05`.
fn clock(ms: u64) -> String {
    chrono::DateTime::from_timestamp_millis(ms as i64).map(|d| d.with_timezone(&chrono::Local).format("%H:%M").to_string()).unwrap_or_default()
}

/// The panel, docked at the right of a work's screens while it's open.
pub fn panel(app: &mut CapikomaApp, ui: &mut egui::Ui) -> Vec<Cmd> {
    if !app.state.capibot_chat.open || app.state.nav.work.is_none() || app.state.config.is_some() {
        return vec![];
    }
    let mut cmds = app.state.capibot_chat_due();
    cmds.extend(app.state.capibot_due());
    let frame = egui::Frame::new().fill(theme::panel()).stroke(egui::Stroke::new(1.0, theme::line()));
    egui::Panel::right("capibot-chat").frame(frame).exact_size(CHAT_W).resizable(false).show(ui, |ui| {
        let c = app.state.capibot_chat.clone();
        cmds.extend(head(app, ui, &c));
        ui.painter().hline(ui.max_rect().x_range(), ui.cursor().top(), egui::Stroke::new(1.0, theme::line()));
        if c.memory_open {
            cmds.extend(memory(app, ui, &c));
            return;
        }
        let composer_h = 44.0 + NOTE_H + 20.0;
        let body_h = (ui.available_height() - composer_h).max(80.0);
        ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), body_h), egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.set_min_height(body_h);
            cmds.extend(messages(app, ui, &c));
        });
        cmds.extend(composer(app, ui, &c));
    });
    cmds
}

/// The head: its face, where it is, its spending against its cap, Pausar and Detener, and Cerrar.
fn head(app: &mut CapikomaApp, ui: &mut egui::Ui, c: &Chat) -> Vec<Cmd> {
    let mut cmds = vec![];
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), HEAD_H), egui::Sense::hover());
    let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(Vec2::new(14.0, 10.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
    let ui = &mut inner;
    let (face, _) = ui.allocate_exact_size(Vec2::splat(32.0), egui::Sense::hover());
    paint_face(ui, face.shrink(3.0));
    let run = c.run.clone();
    if run.as_ref().and_then(|r| busy_words(r, open_ask(c))).is_some() {
        paint_ring(ui, face.center(), 15.0);
    }
    ui.add_space(8.0);
    // (where it is, and what it spent of its cap: the second line, never over its name)
    let now = run.as_ref().map_or_else(|| "Sin corridas en esta obra".to_string(), |r| format!("{}, {}", r.now_es(), r.spent_short()));
    let near = run.as_ref().is_some_and(|r| r.live() && r.cap > 0.0 && r.charged >= 0.8 * r.cap);
    let spent_tip = run.as_ref().map(|r| format!("Lo que lleva cobrado del saldo de Capikoma de {}, de su tope de US${:.2}. Se detiene solo al llegar.", r.scan_name, r.cap)).unwrap_or_default();
    // (its buttons keep their room at the right: the two lines truncate before them, never under them)
    let buttons_w = if run.as_ref().is_some_and(Run::live) { 4.0 * 30.0 + 14.0 } else { 2.0 * 30.0 + 4.0 };
    let text_w = (ui.available_width() - buttons_w).max(60.0);
    ui.allocate_ui_with_layout(Vec2::new(text_w, HEAD_H - 20.0), egui::Layout::top_down(egui::Align::Min), |ui| {
        ui.set_max_width(text_w);
        ui.add_space(2.0);
        ui.label(RichText::new(NAME).font(theme::semi(theme::fs_md())).color(theme::text()));
        ui.add(egui::Label::new(RichText::new(now).size(theme::fs_sm()).color(if near { theme::stale() } else { theme::muted() })).truncate()).on_hover_text(spent_tip);
    });
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        if Btn::icon_only("x", "Cerrar la conversación").size(Size::Sm).show(ui).clicked() {
            cmds.extend(app.state.capibot_chat_toggle(false));
        }
        let b = Btn::icon_only("book-open", "Memoria de Capibot: lo que recuerda de este scan").size(Size::Sm);
        if (if c.memory_open { b.tint(theme::accent()) } else { b }).show(ui).clicked() {
            cmds.extend(app.state.capibot_memory_toggle(!c.memory_open));
        }
        let Some(r) = run.filter(Run::live) else { return };
        ui.add_space(6.0);
        // (its session's hand, as the card's Pausar: the next call waits)
        let session = app.state.watch.agents.iter().find(|a| a.capibot() && a.id == r.token && !a.ended).map(|a| (a.token.clone(), a.paused || a.stopped));
        let mut items = vec![Btn::icon_only("ban", "Detener: lo que ya hizo queda hecho").size(Size::Sm)];
        if let Some((_, held)) = &session {
            items.insert(0, if *held { Btn::icon_only("play", "Reanudar").size(Size::Sm) } else { Btn::icon_only("pause", "Pausar: su próxima llamada espera hasta que lo reanudes").size(Size::Sm) });
        }
        let n = items.len();
        match theme::buttons(ui, items) {
            Some(i) if i + 1 == n => cmds.extend(app.state.capibot_stop(r.id)),
            Some(_) => {
                if let Some((token, held)) = session {
                    cmds.extend(app.state.agent_control(&token, if held { "resume" } else { "pause" }));
                }
            }
            None => {}
        }
    });
    cmds
}

/// The messages, the newest at the bottom; it stays at the bottom while the person is there.
fn messages(app: &mut CapikomaApp, ui: &mut egui::Ui, c: &Chat) -> Vec<Cmd> {
    let mut cmds = vec![];
    if c.said.is_empty() && let Some(w) = c.run.as_ref().and_then(|r| busy_words(r, open_ask(c))) {
        busy_line(ui, &w);
        return cmds;
    }
    if c.said.is_empty() {
        ui.add_space(24.0);
        let words = if !c.loaded {
            "Cargando la conversación"
        } else if c.run.is_none() {
            "Capibot todavía no trabajó en esta obra. Escribe abajo qué quieres que haga y se abre Usar Capibot con eso."
        } else {
            "Todavía no dijo nada."
        };
        ui.horizontal(|ui| {
            ui.add_space(16.0);
            ui.add(egui::Label::new(RichText::new(words).size(theme::fs_md()).color(theme::muted())).wrap());
        });
        return cmds;
    }
    let live = c.live();
    let now = crate::library::now_ms();
    egui::ScrollArea::vertical().id_salt("capibot-chat").stick_to_bottom(true).auto_shrink([false, false]).show(ui, |ui| {
        egui::Frame::new().inner_margin(egui::Margin { left: 14, right: 16, top: 10, bottom: 10 }).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let mut last: Option<&Said> = None;
            // (the page it's about, said once where it changes: not under every line)
            let mut page = String::new();
            for m in &c.said {
                let together = last.is_some_and(|l| l.kind != "note" && m.kind != "note" && l.capibots() == m.capibots() && l.who == m.who && m.at.saturating_sub(l.at) < GROUP_MS);
                let new_page = m.kind != "person" && !m.page.is_empty() && m.page != page;
                if new_page {
                    page = m.page.clone();
                }
                cmds.extend(message(app, ui, m, together, new_page, live, now));
                last = Some(m);
            }
            if let Some(w) = c.run.as_ref().and_then(|r| busy_words(r, open_ask(c))) {
                busy_line(ui, &w);
            }
        });
    });
    cmds
}

fn message(app: &mut CapikomaApp, ui: &mut egui::Ui, m: &Said, together: bool, new_page: bool, live: bool, now: u64) -> Vec<Cmd> {
    let mut cmds = vec![];
    if m.kind == "note" {
        // (the run's own: it started, it ended; quiet, in the middle)
        ui.add_space(8.0);
        ui.vertical_centered(|ui| {
            ui.add(egui::Label::new(RichText::new(&m.text).size(theme::fs_xs()).color(theme::muted())).wrap());
            ui.label(RichText::new(clock(m.at)).size(theme::fs_xs()).color(theme::muted()));
        });
        ui.add_space(8.0);
        return cmds;
    }
    ui.add_space(if together { 2.0 } else { 10.0 });
    ui.horizontal_top(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::new(AVATAR, if together { 1.0 } else { AVATAR }), egui::Sense::hover());
        if !together {
            if m.capibots() {
                paint_face(ui, rect);
            } else {
                let pic = m.image.as_deref().and_then(|u| super::faces::pic(&mut app.images, &app.client, ui.ctx(), u));
                super::faces::paint_person(ui, rect, &m.who, &m.who, pic.as_ref());
            }
        }
        ui.add_space(8.0);
        ui.vertical(|ui| {
            ui.set_width(ui.available_width());
            if !together {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&m.who).font(theme::semi(theme::fs_sm())).color(theme::text()));
                    ui.label(RichText::new(clock(m.at)).size(theme::fs_xs()).color(theme::muted()));
                });
            }
            ui.add(egui::Label::new(RichText::new(&m.text).size(theme::fs_md()).color(theme::text())).wrap());
            if new_page {
                let tip = format!("Ir a {}", m.page);
                if Btn::quiet(&m.page).size(Size::Sm).tip(&tip).show(ui).clicked()
                    && let Some(r) = &app.state.capibot_chat.run
                {
                    let key = format!("{}/{}/{}", r.project, r.chapter, m.page);
                    cmds.extend(app.state.follow_to(&key));
                }
            }
            if let Some(a) = &m.ask {
                cmds.extend(ask(app, ui, a, live, now));
            }
            if let Some(id) = m.memory {
                cmds.extend(remembered(app, ui, id));
            }
        });
    });
    cmds
}

/// Under «Lo recordaré…»: Ver opens its memory, Deshacer forgets that note; undone, it says so in the same room.
fn remembered(app: &mut CapikomaApp, ui: &mut egui::Ui, id: u64) -> Vec<Cmd> {
    let mut cmds = vec![];
    ui.add_space(4.0);
    if app.state.capibot_chat.undone.contains(&id) {
        ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), 26.0), egui::Layout::left_to_right(egui::Align::Center), |ui| muted(ui, "Deshecho: no lo recordará."));
        return cmds;
    }
    let items = vec![
        Btn::secondary("Ver").icon("book-open").size(Size::Sm).tip("Abre la memoria de Capibot de este scan"),
        Btn::secondary("Deshacer").icon("undo-2").size(Size::Sm).tip("Lo olvida: no lo tendrá en cuenta en las próximas corridas"),
    ];
    match ui.horizontal(|ui| theme::buttons(ui, items)).inner {
        Some(0) => cmds.extend(app.state.capibot_memory_toggle(true)),
        Some(_) => cmds.extend(app.state.capibot_memory_undo(id)),
        None => {}
    }
    cmds
}

/// Its question: one button an option while it's open and the run lives; then who chose what, or what it took alone.
fn ask(app: &mut CapikomaApp, ui: &mut egui::Ui, a: &capibot::Ask, live: bool, now: u64) -> Vec<Cmd> {
    let mut cmds = vec![];
    ui.add_space(6.0);
    let opt = |i: usize| a.options.get(i).cloned().unwrap_or_default();
    match a.choice {
        Some(i) => muted(ui, format!("{} eligió «{}».", if a.by.is_empty() { "Alguien" } else { &a.by }, opt(i))),
        None if a.until > 0 && now >= a.until => muted(ui, format!("Nadie respondió: siguió con «{}».", opt(a.cautious))),
        None if !live => muted(ui, "Quedó sin respuesta."),
        None => {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                for (i, o) in a.options.iter().enumerate() {
                    if Btn::secondary(o).size(Size::Sm).show(ui).clicked() {
                        cmds.extend(app.state.agent_answer(a.id, i));
                    }
                }
            });
            ui.add_space(2.0);
            if a.until > now {
                let mins = (a.until - now).div_ceil(60_000).max(1);
                muted(ui, format!("Si nadie responde en {mins} min, sigue con «{}».", opt(a.cautious)));
            }
        }
    }
    cmds
}

/// What the person writes: Enter sends, Mayús y Enter is a new line. Under it, always in the same room, why it didn't
/// go or what talking costs.
fn composer(app: &mut CapikomaApp, ui: &mut egui::Ui, c: &Chat) -> Vec<Cmd> {
    let mut cmds = vec![];
    ui.painter().hline(ui.max_rect().x_range(), ui.cursor().top(), egui::Stroke::new(1.0, theme::line()));
    egui::Frame::new().inner_margin(egui::Margin { left: 14, right: 14, top: 10, bottom: 6 }).show(ui, |ui| {
        let live = c.live();
        let hint = if live { "Escríbele a Capibot" } else { "Escribe qué quieres que haga" };
        let mut draft = c.draft.clone();
        let mut send = false;
        ui.horizontal(|ui| {
            let w = ui.available_width() - theme::H - 8.0;
            let r = theme::edit(ui, egui::TextEdit::multiline(&mut draft).desired_rows(2).desired_width(w).hint_text(hint).font(egui::FontId::proportional(theme::fs_md())).return_key(None));
            let enter = r.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter) && !i.modifiers.shift);
            if enter {
                // (the Enter that sends isn't a new line)
                draft = draft.trim_end_matches('\n').to_string();
                send = true;
            }
            if r.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter) && i.modifiers.shift) {
                draft.push('\n');
            }
            let tip = if live { "Enviar (Enter)" } else { "Abrir Usar Capibot con esto (Enter)" };
            let why_not = if c.sending { Some("Enviando") } else if draft.trim().is_empty() { Some("Escribe algo primero") } else { None };
            let b = Btn::icon_only("send", tip).disabled(why_not);
            if b.show(ui).clicked() {
                send = true;
            }
        });
        if draft != c.draft {
            app.state.capibot_chat.draft = draft;
            app.state.capibot_chat.err.clear();
        }
        let scan = c.run.as_ref().map(|r| r.scan_name.clone()).filter(|s| !s.is_empty());
        let (note, err) = if !c.err.is_empty() {
            (c.err.clone(), true)
        } else if live {
            (format!("Hablarle también usa el saldo de {}.", scan.as_deref().unwrap_or("tu scan")), false)
        } else {
            ("No está trabajando: lo que escribas abre Usar Capibot, con su tope y su precio.".to_string(), false)
        };
        ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), NOTE_H), egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.set_min_height(NOTE_H);
            ui.add_space(4.0);
            ui.add(egui::Label::new(RichText::new(note).size(theme::fs_xs()).color(if err { theme::err() } else { theme::muted() })).wrap());
        });
        if send {
            cmds.extend(app.state.capibot_send());
        }
    });
    cmds
}

// ---- its memory of the scan

/// A note's date, quiet: `12 nov, 14:05`.
fn day(ms: u64) -> String {
    const M: [&str; 12] = ["ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sep", "oct", "nov", "dic"];
    chrono::DateTime::from_timestamp_millis(ms as i64)
        .map(|d| {
            let d = d.with_timezone(&chrono::Local);
            use chrono::{Datelike, Timelike};
            format!("{} {}, {:02}:{:02}", d.day(), M[d.month0() as usize], d.hour(), d.minute())
        })
        .unwrap_or_default()
}

/// Memoria de Capibot: what it keeps of what the scan's people told it, each note with who and when, editable and
/// deletable (deleted, forgotten).
fn memory(app: &mut CapikomaApp, ui: &mut egui::Ui, c: &Chat) -> Vec<Cmd> {
    let mut cmds = vec![];
    egui::Frame::new().inner_margin(egui::Margin { left: 16, right: 16, top: 12, bottom: 12 }).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            if Btn::icon_only("chevron-left", "Volver a la conversación").size(Size::Sm).show(ui).clicked() {
                cmds.extend(app.state.capibot_memory_toggle(false));
            }
            ui.label(RichText::new("Memoria de Capibot").font(theme::semi(theme::fs_lg())));
        });
        ui.add_space(4.0);
        let scan = c.memory.as_ref().map(|m| m.scan_name.clone()).filter(|s| !s.is_empty()).unwrap_or_else(|| "este scan".into());
        muted(ui, format!("Lo que Capibot aprendió de lo que le dijeron en {scan}. Lo tiene en cuenta en cada corrida de este scan, nunca en otro. Para enseñarle algo, díselo en la conversación; borrar una nota la olvida."));
        ui.add_space(6.0);
        // (why a change didn't go, in its own room)
        ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), 18.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.set_min_height(18.0);
            if !c.memory_err.is_empty() {
                ui.label(RichText::new(&c.memory_err).size(theme::fs_xs()).color(theme::err()));
            }
        });
        let Some(m) = &c.memory else {
            muted(ui, "Cargando");
            return;
        };
        if m.notes.is_empty() {
            ui.add_space(12.0);
            muted(ui, "Todavía no recuerda nada. Cuando le corrijas algo que vale para la próxima vez, o le digas «recuerda que…», lo anota aquí.");
            return;
        }
        egui::ScrollArea::vertical().id_salt("capibot-memory").auto_shrink([false, false]).show(ui, |ui| {
            for (i, n) in m.notes.iter().rev().enumerate() {
                if i > 0 {
                    let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 13.0), egui::Sense::hover());
                    ui.painter().hline(r.x_range(), r.center().y, egui::Stroke::new(1.0, theme::line()));
                }
                let editing = c.editing.as_ref().filter(|(id, _)| *id == n.id).map(|(_, t)| t.clone());
                if let Some(mut t) = editing {
                    let r = theme::edit(ui, egui::TextEdit::multiline(&mut t).desired_rows(2).desired_width(f32::INFINITY).font(egui::FontId::proportional(theme::fs_md())));
                    if r.changed() {
                        app.state.capibot_chat.editing = Some((n.id, t));
                    }
                    ui.add_space(4.0);
                    match ui.horizontal(|ui| theme::buttons(ui, vec![Btn::primary("Guardar").size(Size::Sm), Btn::secondary("Cancelar").size(Size::Sm)])).inner {
                        Some(0) => cmds.extend(app.state.capibot_memory_save()),
                        Some(_) => app.state.capibot_chat.editing = None,
                        None => {}
                    }
                    continue;
                }
                ui.horizontal_top(|ui| {
                    let w = ui.available_width() - 2.0 * theme::H - 8.0;
                    ui.vertical(|ui| {
                        ui.set_width(w);
                        ui.add(egui::Label::new(RichText::new(&n.text).size(theme::fs_md())).wrap());
                        let place = if n.work.is_empty() { String::new() } else { format!(", en {}", if n.title.is_empty() { &n.work } else { &n.title }) };
                        ui.label(RichText::new(format!("{}, {}{place}", n.by, day(n.at))).size(theme::fs_xs()).color(theme::muted()));
                    });
                    let edit_tip = format!("Editar: «{}»", n.text.chars().take(40).collect::<String>());
                    let del_tip = format!("Borrar: «{}»", n.text.chars().take(40).collect::<String>());
                    match theme::buttons(ui, vec![Btn::icon_only("pencil", &edit_tip).size(Size::Sm), Btn::icon_only("trash-2", &del_tip).size(Size::Sm)]) {
                        Some(0) => app.state.capibot_chat.editing = Some((n.id, n.text.clone())),
                        Some(_) => cmds.extend(app.state.capibot_memory_delete(n.id)),
                        None => {}
                    }
                });
            }
        });
    });
    cmds
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;

    /// The app's fonts first (they count from the next frame), then the line in a row as wide as the welcome's column at its narrowest.
    fn row(r: Run) -> Harness<'static> {
        let mut h = Harness::builder().with_size(Vec2::new(360.0, 60.0)).build_ui(move |ui| {
            let id = egui::Id::unique("test-fonts");
            if !ui.ctx().data(|d| d.get_temp::<bool>(id)).unwrap_or(false) {
                theme::install(ui.ctx());
                ui.ctx().data_mut(|d| d.insert_temp(id, true));
                return;
            }
            ui.horizontal(|ui| line_one_row(ui, &r, theme::muted()));
        });
        h.run_steps(3);
        h
    }

    #[test]
    fn a_long_title_is_the_part_cut() {
        let long = "La increíble historia del cazador de nivel uno que despertó en otro mundo con un sistema roto";
        let run = |title: &str| Run { title: title.into(), chapter: "t01".into(), state: "running".into(), by: "Ana".into(), ..Default::default() };
        let h = row(run(long));
        let title = h.get_by_label(long).rect();
        let after = h.get_by_label(", t01").rect();
        assert!(h.get_by_label("Capibot está trabajando en ").rect().right() <= title.left() + 1.0);
        assert!(title.width() < 200.0 && after.left() >= title.right() - 1.0 && after.right() <= 360.0, "{title:?} {after:?}");
        // (a short one is the line as it is)
        let _ = row(run("SBR")).get_by_label("Capibot está trabajando en SBR, t01 (lo pidió Ana)");
    }
}
