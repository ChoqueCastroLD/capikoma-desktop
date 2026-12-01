//! Trabajos: the button at the right of the bottom line (what runs here and in the person's scan, its errors, and
//! whether this PC is on another scan's page), and its panel above it, over what is there (nothing moves): a summary,
//! the filters Todo, Corriendo, En cola and Con error, Detener todo apart, then Esta PC (what this PC does and did, with
//! Pausar and Apagado), Mi scan o grupo (by work and chapter, foldable, which PC is on each) and Con error (the reason,
//! Reintentar). Live: what ends leaves by itself.

use eframe::egui::{self, RichText, Vec2};

use crate::api::{Job, JobState};
use crate::jobs::{self, Filter};
use crate::library;
use crate::state::{Cmd, Load, State};
use crate::theme::{self, Btn, Seg, Size};

pub const W: f32 = 640.0;

/// The button in the bottom line.
pub fn button(s: &mut State, ui: &mut egui::Ui) {
    let (label, tip) = words(s);
    if look(s, &label).tip(&tip).show(ui).clicked() {
        toggle(s);
    }
}

/// The button's width as it says now.
pub fn button_width(s: &State, ui: &egui::Ui) -> f32 {
    look(s, &words(s).0).measure(ui).x
}

fn errors(s: &State) -> usize {
    s.jobs.errors.len() + s.exports.errors().count() + s.replicas.values().filter(|j| j.failed()).count() + usize::from(translate_failed(s))
}

fn translate_failed(s: &State) -> bool {
    s.translate.as_ref().is_some_and(|r| r.ended && (!r.failed().is_empty() || r.error.is_some()))
}

fn translating(s: &State) -> bool {
    s.translate.as_ref().is_some_and(|r| !r.ended)
}

/// Whether a work is one this person sees (their scan's or group's).
fn ours(s: &State, work: &str) -> bool {
    s.works.ready().is_some_and(|w| w.iter().any(|w| w.id == work))
}

/// This PC's worker, on another scan's page now.
fn busy_for_another(s: &State) -> bool {
    super::config::here().is_some_and(|h| jobs::busy_for_another(&h, &|w| ours(s, w)))
}

const TIP: &str = "Lo que hace esta PC, lo que corre en tu scan o grupo y lo que falló";

fn words(s: &State) -> (String, String) {
    let n = errors(s);
    if n > 0 {
        return match n {
            1 => ("Trabajos, 1 con error".to_string(), "Un trabajo falló: ábrelo para ver qué pasó".to_string()),
            n => (format!("Trabajos, {n} con error"), format!("{n} trabajos fallaron: ábrelos para ver qué pasó")),
        };
    }
    let rows = jobs::active_rows(&s.jobs.active);
    let exports: Vec<_> = s.exports.active().collect();
    let copies: Vec<_> = s.replicas.values().filter(|j| j.running).collect();
    let mine = rows.len() + exports.len() + copies.len() + usize::from(translating(s));
    let other = busy_for_another(s);
    // (one thing going: what it does; more: how many, this PC's page of another scan among them)
    let base = match (mine, other) {
        (0, false) => "Trabajos".to_string(),
        (1, false) if translating(s) => s.translate.as_ref().map(|r| r.doing()).unwrap_or_default(),
        (1, false) if !exports.is_empty() => exports[0].doing(),
        (1, false) if !copies.is_empty() => copies[0].doing(),
        (1, false) => jobs::upscale_button(&s.jobs.active).unwrap_or_else(|| jobs::doing_es(rows[0])),
        (n, o) => library::plural(n + usize::from(o), "trabajo", "trabajos"),
    };
    if other {
        (
            format!("{base}, esta PC en otro scan"),
            "Esta PC trabaja en una página de otro scan, por Toma trabajo de. Lo de tu scan o grupo sigue en el panel".to_string(),
        )
    } else {
        (base, TIP.to_string())
    }
}

fn look<'a>(s: &State, label: &'a str) -> Btn<'a> {
    let b = if errors(s) == 0 { Btn::quiet(label) } else { Btn::danger(label).icon("triangle-alert") };
    b.size(Size::Sm)
}

/// The panel opens on Todo.
pub fn toggle(s: &mut State) {
    let p = &mut s.jobs.panel;
    p.open = !p.open;
    p.stopping = false;
    p.for_export = false;
    if p.open {
        p.filter = Filter::All;
    }
}

/// What the panel lists of the person's scan or group, with the filter on: the jobs that run or wait, by work and
/// chapter; the failed ones apart.
struct Lists {
    active: Vec<Job>,
    errors: Vec<Job>,
    exports: Vec<crate::export::Export>,
    export_errors: Vec<crate::export::Export>,
    copies: Vec<crate::replica::Job>,
    copy_errors: Vec<crate::replica::Job>,
    translate: Option<crate::translate::Run>,
    translate_error: Option<crate::translate::Run>,
    agents: Vec<crate::api::AgentAt>,
}

fn lists(s: &State) -> Lists {
    let f = s.jobs.panel.filter;
    let tr_bad = translate_failed(s);
    Lists {
        active: jobs::active_rows(&s.jobs.active).into_iter().filter(|j| f.shows(j.state == JobState::Running)).cloned().collect(),
        errors: if matches!(f, Filter::All | Filter::Errors) { s.jobs.errors.values().rev().cloned().collect() } else { vec![] },
        exports: s.exports.active().filter(|_| f.shows(true)).cloned().collect(),
        export_errors: s.exports.errors().filter(|_| matches!(f, Filter::All | Filter::Errors)).cloned().collect(),
        copies: s.replicas.values().filter(|j| !j.failed() && f.shows(j.running)).cloned().collect(),
        copy_errors: s.replicas.values().filter(|j| j.failed() && matches!(f, Filter::All | Filter::Errors)).cloned().collect(),
        translate: s.translate.clone().filter(|r| !tr_bad && f.shows(!r.ended)),
        translate_error: s.translate.clone().filter(|_| tr_bad && matches!(f, Filter::All | Filter::Errors)),
        agents: if f.shows(true) { agents_here(s) } else { vec![] },
    }
}

/// The counts on the filters and the summary.
fn counts(s: &State) -> jobs::Counts {
    let rows = jobs::active_rows(&s.jobs.active);
    let running = |j: &&&Job| j.state == JobState::Running;
    let scaling = rows.iter().filter(|j| running(j) && j.is_upscale()).count();
    let free_pcs = s.online.as_ref().map(|a| a.workers.iter().filter(|x| x.kind != "browser" && x.free()).count());
    jobs::Counts {
        scaling,
        working: rows.iter().filter(running).count() - scaling
            + s.exports.active().count()
            + s.replicas.values().filter(|j| j.running).count()
            + usize::from(translating(s)),
        queued: rows.iter().filter(|j| !running(j)).count(),
        errors: errors(s),
        free_pcs,
    }
}

pub fn panel(s: &mut State, ctx: &egui::Context) -> Vec<Cmd> {
    if !s.jobs.panel.open {
        return vec![];
    }
    let mut cmds = vec![];
    let max_h = (ctx.content_rect().height() * 0.62).max(240.0);
    // (beside Capibot's conversation when it's docked, never over its composer)
    let right = 12.0 + super::chrome::chat_room(s);
    egui::Area::new(egui::Id::unique("jobs-panel"))
        .order(super::chrome::BESIDE_THE_PAGE)
        .anchor(egui::Align2::RIGHT_BOTTOM, [-right, -(super::chrome::LINE_H + 8.0)])
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(theme::raise())
                .stroke(egui::Stroke::new(1.0, theme::line2()))
                .corner_radius(egui::CornerRadius::same(theme::radius() + 2))
                .shadow(ui.visuals().popup_shadow)
                .inner_margin(egui::Margin::same(12))
                .show(ui, |ui| {
                    ui.set_width(W);
                    head(s, ui, &mut cmds);
                    ui.add_space(4.0);
                    ui.label(RichText::new(jobs::summary_es(counts(s))).size(theme::fs_sm()).color(theme::muted()));
                    ui.add_space(6.0);
                    let l = lists(s);
                    let here = super::config::here();
                    let f = s.jobs.panel.filter;
                    // (Esta PC: on Todo always, on Corriendo while it works)
                    let show_pc = here.as_ref().is_some_and(|h| f == Filter::All || (f == Filter::Running && h.on.is_some()));
                    let scan_any = !l.active.is_empty() || !l.exports.is_empty() || !l.copies.is_empty() || l.translate.is_some() || !l.agents.is_empty();
                    let err_any = !l.errors.is_empty() || !l.export_errors.is_empty() || !l.copy_errors.is_empty() || l.translate_error.is_some();
                    if !show_pc && !scan_any && !err_any {
                        let none = match f {
                            Filter::Errors => "Ningún trabajo con error.",
                            Filter::Running => "Nada corriendo.",
                            Filter::Queued => "Nada en cola.",
                            Filter::All => "Nada corriendo ni en cola.",
                        };
                        ui.add_space(14.0);
                        ui.vertical_centered(|ui| ui.label(RichText::new(none).size(theme::fs_md()).color(theme::muted())));
                        ui.add_space(14.0);
                        return;
                    }
                    // (min_scrolled_height: an anchored area offers only the height it had the frame before, and it would never grow)
                    egui::ScrollArea::vertical().id_salt("jobs-rows").max_height(max_h).min_scrolled_height(max_h).auto_shrink([false, true]).show(ui, |ui| {
                        // (room for the scrollbar beside the buttons)
                        egui::Frame::new().inner_margin(egui::Margin { right: 12, ..Default::default() }).show(ui, |ui| {
                            if let Some(h) = here.as_ref().filter(|_| show_pc) {
                                this_pc(s, ui, h);
                            }
                            if scan_any || f == Filter::All {
                                section(ui, "Mi scan o grupo");
                                for a in &l.agents {
                                    agent_row(s, ui, a, &mut cmds);
                                }
                                if let Some(r) = &l.translate {
                                    translate_row(s, ui, r, &mut cmds);
                                }
                                for e in &l.exports {
                                    super::export::job_row(ui, e, &mut cmds);
                                }
                                for j in &l.copies {
                                    super::replica::job_row(ui, j, &mut cmds);
                                }
                                if !scan_any {
                                    quiet(ui, "Nada corriendo ni en cola en tus obras.");
                                }
                                grouped(s, ui, "s", &l.active, &mut cmds);
                            }
                            if err_any {
                                section(ui, "Con error");
                                if let Some(r) = &l.translate_error {
                                    translate_row(s, ui, r, &mut cmds);
                                }
                                for e in &l.export_errors {
                                    super::export::job_row(ui, e, &mut cmds);
                                }
                                for j in &l.copy_errors {
                                    super::replica::job_row(ui, j, &mut cmds);
                                }
                                grouped(s, ui, "e", &l.errors, &mut cmds);
                            }
                        });
                    });
                });
        });
    cmds
}

fn translate_row(s: &mut State, ui: &mut egui::Ui, r: &crate::translate::Run, cmds: &mut Vec<Cmd>) {
    match super::translate::job_row(ui, r, cmds) {
        Some(super::translate::Do::Stop) => cmds.extend(s.translate_stop()),
        Some(super::translate::Do::Drop) => s.translate_drop(),
        Some(super::translate::Do::Retry(pg)) => cmds.extend(s.translate_retry(&pg)),
        Some(super::translate::Do::Resume) => cmds.extend(s.translate_resume()),
        None => {}
    }
}

/// A group's title: Esta PC, Mi scan o grupo, Con error.
fn section(ui: &mut egui::Ui, title: &str) {
    ui.add_space(10.0);
    ui.label(RichText::new(title).font(theme::semi(theme::fs_md())));
    ui.add_space(2.0);
}

fn quiet(ui: &mut egui::Ui, text: &str) {
    ui.add_space(4.0);
    ui.label(RichText::new(text).size(theme::fs_sm()).color(theme::muted()));
}

/// Esta PC: what its worker does now and what it did since the app opened (another scan's page says only that), with
/// Pausar or Reanudar and Apagado.
fn this_pc(s: &mut State, ui: &mut egui::Ui, h: &crate::worker::Here) {
    use crate::worker::Scope;
    ui.horizontal(|ui| {
        ui.label(RichText::new("Esta PC").font(theme::semi(theme::fs_md())));
        ui.add_space(6.0);
        ui.label(RichText::new(format!("Toma trabajo de {}", h.scope.label())).size(theme::fs_sm()).color(theme::muted()));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let off = h.scope == Scope::Off;
            let pause = if h.paused {
                Btn::secondary("Reanudar").icon("play").size(Size::Sm).tip("Volver a tomar trabajo de GPU")
            } else {
                Btn::secondary("Pausar").icon("pause").size(Size::Sm).tip("No tomar más trabajo de GPU: termina el que está haciendo")
            };
            let power = if off {
                Btn::secondary("Encender").icon("power").size(Size::Sm).tip("Toma trabajo de Mi scan o grupo otra vez")
            } else {
                Btn::secondary("Apagado").icon("power").size(Size::Sm).tip("No tomar trabajo de nadie hasta que lo enciendas")
            };
            let items = if off { vec![power] } else { vec![power, pause] };
            #[cfg(not(target_arch = "wasm32"))]
            if let (Some(i), Some(m)) = (theme::buttons(ui, items), crate::worker::machine()) {
                let said = match (off, i) {
                    (true, _) => m.set_scope(Scope::Scan).map(|()| format!("Esta PC: {}", Scope::Scan.label())),
                    (false, 0) => m.set_scope(Scope::Off).map(|()| format!("Esta PC: {}", Scope::Off.label())),
                    _ => Ok(if m.toggle_pause() { "Worker en pausa".into() } else { "Worker reanudado".into() }),
                };
                match said {
                    Ok(t) => s.toast(&t, false),
                    Err(e) => s.toast(&e, true),
                }
            }
            #[cfg(target_arch = "wasm32")]
            let _ = (items, &s);
        });
    });
    let title = |w: &str| s.title(w);
    let is_ours = |w: &str| ours(s, w);
    let f = s.jobs.panel.filter;
    match jobs::now_es(h, &is_ours, &title) {
        Some(now) => pc_line(ui, "spin", &now, None),
        None if f == Filter::All => pc_line(ui, if h.paused { "pause" } else { "" }, &h.line, None),
        None => {}
    }
    if f != Filter::All {
        return;
    }
    let now = library::now_ms();
    for d in h.did.iter().rev().filter(|d| s.jobs.panel.listed(d.at, d.error.is_some())) {
        let what = jobs::did_es(d, ours(s, &d.work), &title);
        let when = library::ago_es(d.at, now);
        let (icon, why) = match &d.error {
            Some(e) => ("triangle-alert", Some(crate::wording::job_error_es(e).unwrap_or_else(|| e.clone()))),
            None if d.cancelled => ("ban", None),
            None => ("check", None),
        };
        pc_line(ui, icon, &format!("{what}, {when}"), why.as_deref());
    }
}

/// One line of Esta PC: its icon (a spinner while it works), its words, why it failed.
fn pc_line(ui: &mut egui::Ui, icon: &str, text: &str, why: Option<&str>) {
    ui.add_space(2.0);
    ui.horizontal(|ui| {
        ui.set_min_height(24.0);
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(16.0), egui::Sense::hover());
        match icon {
            "spin" => {
                ui.put(rect, egui::Spinner::new().size(14.0).color(theme::muted()));
            }
            "" => {}
            "triangle-alert" => theme::icon(icon, 15.0, theme::err()).paint_at(ui, rect),
            i => theme::icon(i, 15.0, theme::muted()).paint_at(ui, rect),
        }
        ui.add(egui::Label::new(RichText::new(text).size(theme::fs_md()).color(if icon == "spin" { theme::text() } else { theme::muted() })).truncate())
            .on_hover_text(text);
    });
    if let Some(w) = why {
        ui.add_space(-4.0);
        ui.horizontal(|ui| {
            ui.add_space(24.0);
            ui.add(egui::Label::new(RichText::new(w).size(theme::fs_sm()).color(theme::err())).wrap());
        });
    }
}

/// Jobs by work and chapter, each foldable by its title (`sect` keeps Mi scan o grupo's folds apart from Con error's).
fn grouped(s: &mut State, ui: &mut egui::Ui, sect: &str, list: &[Job], cmds: &mut Vec<Cmd>) {
    for (work, chapters) in jobs::by_place(list) {
        let wkey = format!("{sect}:{work}");
        let n: usize = chapters.iter().map(|(_, l)| l.len()).sum();
        if fold_row(s, ui, &wkey, &s.title(&work), n, 0.0) {
            continue;
        }
        for (ch, rows) in chapters {
            let ckey = format!("{wkey}/{ch}");
            if fold_row(s, ui, &ckey, &ch, rows.len(), 18.0) {
                continue;
            }
            for j in rows {
                ui.horizontal(|ui| {
                    ui.add_space(18.0);
                    ui.vertical(|ui| row(s, ui, j, cmds));
                });
            }
        }
    }
}

/// A group's name for the screen readers (and the tests): «Obra: 3 trabajos».
pub fn group_label(title: &str, n: usize) -> String {
    format!("{title}: {}", library::plural(n, "trabajo", "trabajos"))
}

/// A work's or chapter's title with how many, a click folds it. -> folded.
fn fold_row(s: &mut State, ui: &mut egui::Ui, key: &str, title: &str, n: usize, indent: f32) -> bool {
    let folded = s.jobs.panel.folded.contains(key);
    let (rect, r) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 28.0), egui::Sense::click());
    if r.hovered() {
        ui.painter().rect_filled(rect, egui::CornerRadius::same(theme::radius().saturating_sub(2)), theme::raise2());
    }
    theme::ring(ui, &r);
    let x = rect.left() + indent;
    theme::icon(if folded { "chevron-right" } else { "chevron-down" }, 14.0, theme::muted())
        .paint_at(ui, egui::Rect::from_center_size(egui::pos2(x + 10.0, rect.center().y), Vec2::splat(14.0)));
    let t = ui.painter().text(egui::pos2(x + 24.0, rect.center().y), egui::Align2::LEFT_CENTER, title, theme::semi(theme::fs_md()), theme::text());
    ui.painter().text(
        egui::pos2(t.right() + 8.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        n.to_string(),
        egui::FontId::proportional(theme::fs_sm()),
        theme::muted(),
    );
    let r = r.on_hover_text(if folded { "Mostrar" } else { "Plegar" });
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, group_label(title, n)));
    if r.clicked() {
        s.jobs.panel.fold(key);
    }
    folded
}

/// The agents working in the work on screen (Capibot first), as who is where says them.
fn agents_here(s: &State) -> Vec<crate::api::AgentAt> {
    let Some(work) = s.nav.work.as_deref() else { return vec![] };
    let Some(a) = &s.online else { return vec![] };
    let mut l: Vec<crate::api::AgentAt> = a.agents_at(Some(work), None, library::now_ms()).into_iter().cloned().collect();
    l.sort_by_key(|a| !a.capibot);
    l
}

/// An agent at work: its face, its name, where it is and what it does; Capibot with its spending. Seguir takes the view
/// to it; Capibot's conversation opens from its row.
fn agent_row(s: &mut State, ui: &mut egui::Ui, a: &crate::api::AgentAt, cmds: &mut Vec<Cmd>) {
    let run = a.capibot.then(|| s.capibot.as_ref().and_then(|c| c.run.clone()).filter(|r| r.live() && r.token == a.id)).flatten();
    ui.horizontal(|ui| {
        ui.set_min_height(34.0);
        let (rect, r) = ui.allocate_exact_size(Vec2::splat(24.0), egui::Sense::hover());
        if a.capibot {
            super::capibot::paint_face(ui, rect);
        } else {
            super::follow::paint_face(ui.painter(), rect.center(), 12.0, if a.id.is_empty() { &a.name } else { &a.id });
        }
        let tip = crate::presence::agent_tip(a);
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, format!("Aquí: {tip}")));
        ui.add_space(4.0);
        ui.vertical(|ui| {
            ui.label(RichText::new(if a.name.is_empty() { "Agente" } else { &a.name }).font(theme::semi(theme::fs_md())));
            let place = crate::presence::where_es(&a.project, &a.chapter, &a.page, true, &|w| w.to_string());
            let mut line = tip.clone();
            if !place.is_empty() {
                line.push_str(&format!(", en {place}"));
            }
            if let Some(r) = &run {
                line.push_str(&format!(". {}", r.spent_short()));
            }
            ui.add(egui::Label::new(RichText::new(line).size(theme::fs_sm()).color(theme::muted())).truncate());
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let mut items = vec![Btn::icon_only("locate-fixed", "Seguir: la vista va a su página").size(Size::Sm)];
            if a.capibot {
                items.push(Btn::icon_only("message-square", "Su conversación").size(Size::Sm));
            }
            match theme::buttons(ui, items) {
                Some(0) => cmds.extend(s.follow(&a.id)),
                Some(_) => cmds.extend(s.capibot_chat_toggle(true)),
                None => {}
            }
        });
    });
}

fn head(s: &mut State, ui: &mut egui::Ui, cmds: &mut Vec<Cmd>) {
    let active: Vec<u64> = jobs::active_rows(&s.jobs.active).iter().map(|j| j.id).collect();
    let here: Vec<u64> = s.exports.active().map(|e| e.id).collect();
    let copies: Vec<u64> = s.replicas.values().filter(|j| j.running).map(|j| j.id).collect();
    let c = counts(s);
    let f = s.jobs.panel.filter;
    let words: Vec<String> = Filter::ALL
        .iter()
        .map(|x| match x {
            Filter::All => x.label().to_string(),
            Filter::Running => format!("{} {}", x.label(), c.scaling + c.working),
            Filter::Queued => format!("{} {}", x.label(), c.queued),
            Filter::Errors => format!("{} {}", x.label(), c.errors),
        })
        .collect();
    ui.horizontal(|ui| {
        let items: Vec<_> = Filter::ALL.iter().zip(&words).map(|(x, w)| (Seg::Text(w), x.tip(), *x == f)).collect();
        if let Some(i) = theme::group(ui, &items) {
            s.jobs.panel.filter = Filter::ALL[i];
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if Btn::icon_only("x", "Cerrar (Esc)").size(Size::Sm).show(ui).clicked() {
                toggle(s);
                return;
            }
            // (Limpiar: what ended and what failed off the list; what runs or waits is never touched)
            ui.add_space(16.0);
            let now = library::now_ms();
            let did = crate::worker::machine().map(|m| m.here().did).unwrap_or_default();
            let done = did.iter().filter(|d| d.error.is_none() && s.jobs.panel.listed(d.at, false)).count();
            let failed = did.iter().filter(|d| d.error.is_some() && s.jobs.panel.listed(d.at, true)).count() + s.jobs.errors.len();
            if done + failed == 0 {
                s.jobs.panel.clearing = false;
            } else if s.jobs.panel.clearing {
                let mut items = vec![Btn::quiet("No limpiar").size(Size::Sm)];
                let mut acts = vec![(false, false)];
                if done > 0 && failed > 0 {
                    items.push(Btn::secondary("Todo").size(Size::Sm).tip("Quita de la lista lo terminado y lo fallido"));
                    acts.push((true, true));
                }
                if failed > 0 {
                    items.push(Btn::secondary("Los fallidos").size(Size::Sm).tip("Quita de la lista lo que falló"));
                    acts.push((false, true));
                }
                if done > 0 {
                    items.push(Btn::secondary("Lo terminado").size(Size::Sm).tip("Quita de la lista lo que terminó bien"));
                    acts.push((true, false));
                }
                if let Some(i) = theme::buttons(ui, items) {
                    let (d, fl) = acts[i];
                    s.jobs.panel.clear(d, fl, now);
                    if fl {
                        s.jobs.errors.clear();
                    }
                }
                return;
            } else if Btn::secondary("Limpiar").icon("eraser").size(Size::Sm).tip("Quita de la lista lo terminado o lo fallido. Lo que corre o espera sigue").show(ui).clicked() {
                s.jobs.panel.clearing = true;
                s.jobs.panel.stopping = false;
            }
            // (Detener todo kept apart from closing and from the filters)
            ui.add_space(8.0);
            let n = active.len() + here.len() + copies.len();
            if n < 2 || f == Filter::Errors {
                s.jobs.panel.stopping = false;
                return;
            }
            // (what stops can't be taken back: asked here, in its place)
            if s.jobs.panel.stopping {
                match theme::buttons(ui, vec![Btn::danger("Detener todo").size(Size::Sm), Btn::quiet("No, dejarlos").size(Size::Sm)]) {
                    Some(0) => {
                        s.jobs.panel.stopping = false;
                        if !active.is_empty() {
                            cmds.push(Cmd::StopJobs(active.clone()));
                        }
                        cmds.extend(here.iter().map(|id| Cmd::ExportStop(*id)));
                        cmds.extend(copies.iter().map(|id| Cmd::ReplicaStop(*id)));
                    }
                    Some(_) => s.jobs.panel.stopping = false,
                    None => {}
                }
                ui.label(RichText::new(format!("Se cancelan {n} trabajos.")).size(theme::fs_sm()).color(theme::muted()));
            } else if Btn::secondary("Detener todo")
                .icon("ban")
                .size(Size::Sm)
                .tip("Cancela todo lo que corre y lo que espera en tu scan o grupo")
                .show(ui)
                .clicked()
            {
                s.jobs.panel.stopping = true;
            }
        });
    });
}

/// How an upscale stands for this app, in words.
pub fn upscale_row(s: &State, j: &Job) -> jobs::UpscaleRow {
    let here = super::config::here();
    let mine = crate::worker::my_token();
    let workers = s.online.as_ref().map_or(&[][..], |a| a.workers.as_slice());
    let title = |w: &str| s.title(w);
    jobs::upscale_row(
        j,
        &jobs::Watching {
            my_pc: mine.as_deref(),
            here: here.as_ref(),
            workers,
            title: &title,
            ahead: jobs::upscales_ahead(&s.jobs.active, j),
            now: library::now_ms(),
        },
    )
}

/// What an upscale does, under its title: its bar, its line, the time left. The time's line keeps its room while the bar
/// is there, so the row doesn't jump when it arrives.
pub fn upscale_lines(ui: &mut egui::Ui, id: u64, r: &jobs::UpscaleRow) {
    if let Some(share) = r.bar {
        ui.add_space(3.0);
        let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 4.0), egui::Sense::hover());
        let shown = ui.ctx().animate_value_with_time(egui::Id::unique(("upscale-bar", id)), share, 0.4);
        let round = egui::CornerRadius::same(2);
        ui.painter().rect_filled(rect, round, theme::line2());
        ui.painter().rect_filled(egui::Rect::from_min_size(rect.min, Vec2::new(rect.width() * shown, rect.height())), round, theme::accent());
        ui.add_space(3.0);
    }
    if !r.detail.is_empty() {
        ui.add(egui::Label::new(RichText::new(&r.detail).size(theme::fs_sm()).color(theme::muted())).truncate()).on_hover_text(&r.detail);
    }
    if r.bar.is_some() {
        ui.label(RichText::new(r.left.as_deref().unwrap_or(" ")).size(theme::fs_sm()).color(theme::muted()));
    }
}

fn row(s: &mut State, ui: &mut egui::Ui, j: &Job, cmds: &mut Vec<Cmd>) {
    let up = j.is_upscale().then(|| upscale_row(s, j));
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(16.0), egui::Sense::hover());
        match j.state {
            _ if up.as_ref().is_some_and(|u| !u.moving) => theme::icon("clock", 15.0, theme::muted()).paint_at(ui, rect),
            JobState::Running => {
                ui.put(rect, egui::Spinner::new().size(14.0).color(theme::muted()));
            }
            JobState::Failed => theme::icon("triangle-alert", 15.0, theme::err()).paint_at(ui, rect),
            _ => theme::icon("clock", 15.0, theme::muted()).paint_at(ui, rect),
        }
        ui.vertical(|ui| {
            ui.set_width(W - 24.0 - 12.0 - 16.0 - 8.0 - 230.0 - 18.0);
            ui.spacing_mut().item_spacing.y = 1.0;
            let what = up.as_ref().map_or_else(|| format!("{}: {}", jobs::state_es(j.state), jobs::doing_es(j)), |u| u.title.clone());
            ui.add(egui::Label::new(RichText::new(what).font(theme::semi(theme::fs_md()))).truncate());
            if let Some(u) = &up {
                upscale_lines(ui, j.id, u);
            }
            // (its work and chapter are the group's title above it)
            let place = &j.page;
            let at = if j.ended > 0 { j.ended } else { j.created };
            let when = if at > 0 { format!(", {}", library::ago_es(at, library::now_ms())) } else { String::new() };
            // (which PC is on it, when it isn't an upscale: those say it in their title)
            let on = if up.is_none() && j.state == JobState::Running {
                let mine = crate::worker::my_token();
                let workers = s.online.as_ref().map_or(&[][..], |a| a.workers.as_slice());
                jobs::pc_on(j, workers, mine.as_deref()).map(|pc| format!(", en {pc}")).unwrap_or_default()
            } else {
                String::new()
            };
            let facts = format!("{place}, {}{when}{on}", jobs::by_es(&j.by));
            ui.add(egui::Label::new(RichText::new(&facts).size(theme::fs_sm()).color(theme::muted())).truncate()).on_hover_text(&facts);
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let here = s.open_page().filter(|_| s.screen == crate::state::Screen::Page).is_some_and(|p| p.page == j.page)
                && s.nav.work.as_deref() == Some(&j.project)
                && s.nav.chapter.as_deref() == Some(&j.chapter);
            let log_on = s.jobs.panel.logs.contains_key(&j.id);
            let mut items = vec![];
            let mut acts = vec![];
            if !here {
                items.push(Btn::secondary("Ir").icon("arrow-right").size(Size::Sm).tip("Abrir la página de este trabajo"));
                acts.push("go");
            }
            if j.active() {
                items.push(Btn::secondary("Cancelar").size(Size::Sm).tip("Cancelar este trabajo"));
                acts.push("cancel");
            } else {
                items.push(Btn::secondary("Reintentar").icon("refresh-cw").size(Size::Sm).tip("Volver a ponerlo en cola, desde el paso que falló"));
                acts.push("retry");
            }
            items.push(Btn::secondary("Registro").size(Size::Sm).tip(if log_on { "Ocultar el registro" } else { "Ver lo que escribió este trabajo" }));
            acts.push("log");
            match theme::buttons(ui, items).map(|i| acts[i]) {
                Some("go") => {
                    s.jobs.panel.open = false;
                    cmds.extend(s.go(&j.project.clone(), &j.chapter.clone(), &j.page.clone()));
                }
                Some("log") => {
                    if s.jobs.panel.toggle_log(j.id) {
                        cmds.push(Cmd::JobLog(j.id));
                    }
                }
                Some(what) => cmds.push(Cmd::JobAction { id: j.id, what: what.to_string() }),
                None => {}
            }
        });
    });
    if let Some(e) = j.error.as_deref() {
        let words = crate::wording::job_error_es(e).unwrap_or_else(|| crate::wording::JOB_FAILED.into());
        // (under the title, past the icon)
        ui.horizontal(|ui| {
            ui.add_space(24.0);
            ui.add(egui::Label::new(RichText::new(words).size(theme::fs_sm()).color(theme::err())).wrap());
        });
    }
    match s.jobs.panel.logs.get(&j.id) {
        Some(Load::Ready(log)) => {
            let text = if log.is_empty() { "Sin registro." } else { log.as_str() };
            egui::Frame::new().fill(theme::panel2()).corner_radius(egui::CornerRadius::same(theme::radius())).inner_margin(egui::Margin::same(8)).show(
                ui,
                |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt(("job-log", j.id))
                        .max_height(160.0)
                        .min_scrolled_height(160.0)
                        .stick_to_bottom(true)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.add(egui::Label::new(RichText::new(text).monospace().size(theme::fs_xs()).color(theme::muted())).wrap().selectable(true));
                        });
                },
            );
        }
        Some(Load::Failed(e)) => {
            ui.label(RichText::new(e).size(theme::fs_sm()).color(theme::err()));
        }
        Some(_) => {
            ui.add(egui::Spinner::new().size(14.0).color(theme::muted()));
        }
        None => {}
    }
    ui.add_space(6.0);
    let y = ui.cursor().top();
    ui.painter().hline(ui.max_rect().x_range(), y, egui::Stroke::new(1.0, theme::line()));
}
