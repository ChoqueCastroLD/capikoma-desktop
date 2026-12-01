//! The chapter's flow on the page: one key to go on (A, N), the base's card, Revertir and Versiones, the comments on the
//! page (C, their marks), the Limpieza's card (its AI text by text, the fragments). Hooks
//! in `page.rs` and `page_side.rs`; the logic in `crate::flow`.

use eframe::egui::{self, Color32, RichText, Stroke, Vec2};

use crate::api::{NoteStatus, PageData};
use crate::app::CapikomaApp;
use crate::editor::CleanTool;
use crate::flow::{self, After, BaseAct, CleanRun, Draft};
use crate::library::{ago_es, now_ms, plural};
use crate::pagestate::{self, Step, split_key};
use crate::state::Cmd;
use crate::theme::{self, Btn, Size};

/// The keys of the flow (never while typing or in a field; `page.rs` asks).
pub fn keys(app: &mut CapikomaApp, ui: &egui::Ui) -> Vec<Cmd> {
    let mut cmds = vec![];
    let key = |ui: &egui::Ui, k: egui::Key| ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, k));
    if key(ui, egui::Key::A) {
        cmds.extend(approve_and_go(app));
    }
    if key(ui, egui::Key::N) {
        next_with_work(app);
    }
    if key(ui, egui::Key::C) {
        draw_comment(app);
    }
    if key(ui, egui::Key::G) && app.state.pg.step == "clean" {
        hold_tool(app, CleanTool::Bubble, &mut cmds);
    }
    if key(ui, egui::Key::PageUp) {
        turn(app, -1);
    }
    if key(ui, egui::Key::PageDown) {
        turn(app, 1);
    }
    if app.state.pg.flow.drawing && key(ui, egui::Key::Escape) {
        app.state.pg.flow.drawing = false;
    }
    cmds
}

/// Buttons together in a row of their own (in a column they'd take the height left, centred in it).
fn line(ui: &mut egui::Ui, items: Vec<Btn<'_>>) -> Option<usize> {
    ui.horizontal(|ui| theme::buttons(ui, items)).inner
}

fn turn(app: &mut CapikomaApp, by: isize) {
    if app.state.step_page(by) {
        app.view = Default::default();
    }
}

fn draw_comment(app: &mut CapikomaApp) {
    let f = &mut app.state.pg.flow;
    f.drawing = !f.drawing;
    f.draft = None;
}

/// A: the step approved if it has something done, then the next one; on the last, the page approved and the next page.
pub fn approve_and_go(app: &mut CapikomaApp) -> Vec<Cmd> {
    let mut cmds = vec![];
    let s = app.state.step();
    let st = app.state.step_state(&s);
    crate::telemetry::record(crate::telemetry::Ev::new("flow").s("what", "approve_next"));
    if !s.rev.is_empty() && st.done && !st.approved {
        cmds.extend(app.state.approve(&s.rev, true));
    }
    match flow::after_approve(&app.state.steps(), &s.id) {
        After::Step(id) => {
            app.state.set_step(&id, true);
            // (Hacer todo on this page: the next part runs)
            cmds.extend(app.state.guided_next());
        }
        After::NextPage => {
            // (Hacer todo is page by page: the next one starts when the person asks)
            if app.state.pg.guided.take().is_some() {
                app.state.toast("Página hecha. En la siguiente, pulsa Hacer todo cuando quieras seguir.", true);
            }
            let all_ok = app.state.steps().iter().filter(|x| !x.rev.is_empty()).all(|x| {
                let st = app.state.step_state(x);
                st.approved || !st.done
            });
            if !all_ok {
                cmds.extend(app.state.approve_page());
            }
            if app.state.step_page(1) {
                app.view = Default::default();
                // (reviewing page after page stays in Revisión with its views, the owner's ES PT EN; only from the
                // other steps the next page starts over at the first)
                let first = if s.id == "review" { Some(s.id.clone()) } else { app.state.steps().first().map(|x| x.id.clone()) };
                if let Some(first) = first {
                    app.state.set_step(&first, true);
                }
            } else {
                app.state.toast("Era la última página del capítulo", false);
            }
        }
    }
    cmds
}

/// N: the next page with work to do, by the strip's state.
pub fn next_with_work(app: &mut CapikomaApp) {
    let (Some(p), Some(ch), Some(at)) = (app.state.nav.work.clone(), app.state.nav.chapter.clone(), app.state.nav.page) else { return };
    let marks = super::page::page_marks(app, &p, &ch);
    crate::telemetry::record(crate::telemetry::Ev::new("flow").s("what", "next_work"));
    match flow::next_with_work(&marks, at) {
        Some(i) => {
            app.state.pick_page(i);
            app.view = Default::default();
        }
        None => app.state.toast("No quedan más páginas con trabajo en este capítulo", false),
    }
}

/// Under the step's head: Aprobar y seguir (Siguiente paso or página once the step is approved: nothing left to approve), Próxima
/// pendiente, Revertir, Comentar.
/// `short`: Comentar as its icon (the texts' bar, where Con IA, Comentarios and Revertir share the row).
pub fn next_row(app: &mut CapikomaApp, ui: &mut egui::Ui, s: &Step, short: bool) -> Vec<Cmd> {
    let mut cmds = vec![];
    let last = s.id == "review";
    let approved = app.state.step_state(s).approved;
    let (go, tip_a) = match (approved, last) {
        (true, true) => ("Siguiente página", "La página ya está aprobada: pasa a la siguiente (A)"),
        (true, false) => ("Siguiente paso", "Este paso ya está aprobado: pasa al siguiente (A)"),
        (false, true) => ("Aprobar y seguir", "Aprueba la página y pasa a la siguiente (A)"),
        (false, false) => ("Aprobar y seguir", "Aprueba este paso si tiene algo hecho y pasa al siguiente (A)"),
    };
    let target = revert_of(app, s).map(|(at, who)| {
        format!("Revertir: {} vuelve a como estaba {} ({who}). Los demás pasos no cambian; otra vez va más atrás.", s.title, ago_es(at, now_ms()))
    });
    let mut row = vec![
        Btn::primary(go).size(Size::Sm).tip(tip_a),
        Btn::secondary("Próxima pendiente").size(Size::Sm).tip("La próxima página de este capítulo que falta aprobar (N)"),
        if short {
            Btn::icon_only("message-square-plus", "Comentar: dibuja un recuadro en la página (C)").size(Size::Sm)
        } else {
            Btn::secondary("Comentar").size(Size::Sm).tip("Comentar: dibuja un recuadro en la página (C)")
        },
    ];
    // (on a text's step Revertir is among the icons at the bar's end)
    if let Some(t) = target.as_ref().filter(|_| s.lang.is_none()) {
        row.push(Btn::icon_only("undo-2", t).size(Size::Sm));
    }
    match line(ui, row) {
        Some(0) => cmds.extend(approve_and_go(app)),
        Some(1) => next_with_work(app),
        Some(2) => draw_comment(app),
        Some(_) => cmds.extend(revert(app, s, ui.ctx())),
        None => {}
    }
    cmds
}

/// Revertir as a quiet button (the thin line under the guion).
pub fn revert_button(app: &mut CapikomaApp, ui: &mut egui::Ui, s: &Step, words: bool) -> Vec<Cmd> {
    let Some((at, who)) = revert_of(app, s) else { return vec![] };
    let tip = format!("Revertir: {} vuelve a como estaba {} ({who}). Los demás pasos no cambian; otra vez va más atrás.", s.title, ago_es(at, now_ms()));
    let b = if words { Btn::quiet("Revertir").icon("undo-2").tip(&tip) } else { Btn::icon_only("undo-2", &tip) };
    if b.size(Size::Sm).show(ui).clicked() {
        return revert(app, s, ui.ctx());
    }
    vec![]
}

fn revert_of(app: &CapikomaApp, s: &Step) -> Option<(u64, String)> {
    if s.group.is_empty() {
        return None;
    }
    let pd = app.state.pg.data.ready()?;
    let all: Vec<String> = app.state.steps().iter().filter(|x| !x.group.is_empty()).map(|x| x.group.clone()).collect();
    // (a cleaning inside the base comes back with the base's Revertir, not on its own over it)
    flow::revert_target(&pd.history, &s.group, &all)
        .filter(|e| s.group != "clean" || pd.in_base.names.is_empty() || e.at > pd.in_base.at)
        .map(|e| (e.at, flow::version_who(e)))
}

fn revert(app: &mut CapikomaApp, s: &Step, ctx: &egui::Context) -> Vec<Cmd> {
    let Some((p, ch, pg)) = split_key(&app.state.pg.key) else { return vec![] };
    crate::telemetry::record(crate::telemetry::Ev::new("flow").s("what", "revert"));
    // (what isn't sent yet goes first: Revertir goes back from it)
    let client = app.client.clone();
    app.editor.save_now(&client, ctx);
    app.state.toast(format!("Revirtiendo {}", s.title.to_lowercase()), false);
    vec![Cmd::Edit { p, ch, pg, ops: serde_json::json!([{"op": "revert", "group": s.group}]) }]
}

/// A thin line that opens: `open` toggled by a click on it.
fn thin_line(ui: &mut egui::Ui, icon: &str, text: &str, open: &mut bool) {
    ui.add_space(8.0);
    let b = Btn::quiet(text).icon(if *open { "chevron-down" } else { icon }).size(Size::Sm).tip(if *open { "Cerrar" } else { "Abrir" });
    if b.show(ui).clicked() {
        *open = !*open;
    }
}

/// Versiones de la página: who, when and what, with Restaurar.
pub fn versions(app: &mut CapikomaApp, ui: &mut egui::Ui, pd: &PageData) -> Vec<Cmd> {
    let mut cmds = vec![];
    let list: Vec<crate::api::HistoryEntry> = pd.history.iter().filter(|e| e.id.ends_with(".psd")).cloned().collect();
    if list.is_empty() {
        return cmds;
    }
    let mut open = app.state.pg.flow.versions_open;
    thin_line(ui, "history", &format!("Versiones de la página ({})", list.len()), &mut open);
    app.state.pg.flow.versions_open = open;
    if !open {
        return cmds;
    }
    let steps = app.state.steps();
    let now = now_ms();
    for e in &list {
        ui.horizontal(|ui| {
            // (the words whole, on two lines if they need them; the button keeps its room)
            let words = format!("{}, {}, {}", ago_es(e.at, now), flow::version_who(e), flow::version_what(e, &steps));
            ui.allocate_ui(Vec2::new(ui.available_width() - 90.0, 0.0), |ui| {
                ui.add(egui::Label::new(RichText::new(&words).size(theme::fs_sm()).color(theme::muted())).wrap());
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if Btn::quiet("Restaurar").size(Size::Sm).tip("Toda la página vuelve a esta versión; la de ahora queda en la lista").show(ui).clicked()
                    && let Some((p, ch, pg)) = split_key(&app.state.pg.key)
                {
                    let (client, ctx) = (app.client.clone(), ui.ctx().clone());
                    app.editor.save_now(&client, &ctx);
                    crate::telemetry::record(crate::telemetry::Ev::new("flow").s("what", "restore"));
                    cmds.push(Cmd::Flow(crate::app::FlowCmd::Restore { p, ch, pg, id: e.id.clone() }));
                }
            });
        });
    }
    cmds
}

/// A tool of the Limpieza in hand, in its pane.
fn hold_tool(app: &mut CapikomaApp, t: CleanTool, cmds: &mut Vec<Cmd>) {
    let exists = super::page::pane_views(app);
    cmds.extend(app.state.work_in_pane("clean", &exists));
    if let Err(e) = app.editor.set_clean_tool(Some(t)) {
        app.editor.saved = Some((false, e));
    }
}

/// A fragment's row: its height, and each of its two icons' square.
const FRAGMENT_H: f32 = 22.0;

/// Limpieza's first move, above its tools: Limpiar con IA, text by text (its progress and Detener while it runs).
pub fn clean_ai(app: &mut CapikomaApp, ui: &mut egui::Ui, pd: &PageData) -> Vec<Cmd> {
    let mut cmds = vec![];
    // ---- Limpiar con IA, text by text
    let children = pd.layers.as_ref().and_then(|l| l.groups.get("clean")).map_or(&[][..], |g| g.children.as_slice());
    let (mut list, _) = flow::fragments(children, &pd.redraw);
    let key = app.state.pg.key.clone();
    list.retain(|f| !app.state.fragment_going(&key, &f.name));
    let todo = flow::texts_to_clean(&pd.mask, &list, &pd.in_base.names);
    if let Some(r) = app.state.pg.flow.run.clone() {
        ui.horizontal(|ui| {
            ui.add(egui::Spinner::new().size(12.0).color(theme::muted()));
            let words = if r.stopping { "Terminando el texto en curso".to_string() } else { format!("Limpiando con IA, {} de {}", r.done() + 1, r.total) };
            ui.label(RichText::new(words).size(theme::fs_sm()).color(theme::muted()));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if Btn::secondary("Detener")
                    .icon("x")
                    .size(Size::Sm)
                    .tip("Parar después del texto que está limpiando")
                    .disabled(r.stopping.then_some("Ya se está deteniendo"))
                    .show(ui)
                    .clicked()
                    && let Some(run) = app.state.pg.flow.run.as_mut()
                {
                    run.stopping = true;
                }
            });
        });
    } else if pd.mask["fragments"].as_array().is_none_or(Vec::is_empty) {
        // (nothing marked yet: the page read first, its texts marked and cleaned, the Limpieza's part of Hacer todo)
        let reading = app.state.pg.acting.as_deref() == Some("ai:auto_clean") || app.state.pg.page_jobs().iter().any(|j| j.active() && crate::tools::kind_of(j) == Some(crate::tools::JobKind::Auto));
        let work = crate::pagestate::split_key(&key).map(|(w, _, _)| w).unwrap_or_default();
        let off = super::billing::claude_off(app, &work).map(|o| o.why);
        // (the paid way and the free one side by side, one row)
        let half = (ui.available_width() - 6.0) / 2.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let b = Btn::primary("Leer y limpiar").paid()
                .icon("wand-sparkles")
                .tip("Leer y limpiar con IA: la IA lee la página, marca cada texto y lo limpia; lo ves en la página a medida que pasa. Unos US$0.04 del saldo del scan")
                .width(half)
                .disabled(off.as_deref())
                .loading(reading);
            if b.show(ui).clicked() && !reading {
                crate::telemetry::record(crate::telemetry::Ev::new("flow").s("what", "read_clean_ai"));
                cmds.extend(app.state.ai("auto_clean"));
            }
            local_clean(app, ui, half);
        });
        local_clean_line(app, ui);
    } else {
        let why = todo.is_empty().then_some("Todos los textos marcados ya están limpios");
        let label = format!("Limpiar con IA{}", if todo.is_empty() { String::new() } else { format!(" ({})", todo.len()) });
        // (the first thing a fresh page wants: the main button, the whole width, while there's something to clean)
        let tip = "Cada texto marcado se limpia por separado y lo ves en la página a medida que pasa";
        let half = (ui.available_width() - 6.0) / 2.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let b = if todo.is_empty() { Btn::secondary(&label) } else { Btn::primary(&label) }
                .icon("wand-sparkles")
                .tip(tip)
                .width(half)
                .disabled(why);
            if b.show(ui).clicked() {
                crate::telemetry::record(crate::telemetry::Ev::new("flow").s("what", "clean_ai").n("texts", todo.len() as f64));
                app.state.pg.flow.run = Some(CleanRun { total: todo.len(), todo: todo.clone(), ..CleanRun::default() });
            }
            local_clean(app, ui, half);
        });
        local_clean_line(app, ui);
    }
    cmds
}

/// The Limpieza's card under its tools: the fragments, Escalar la limpia.
pub fn clean_card(app: &mut CapikomaApp, ui: &mut egui::Ui, pd: &PageData) -> Vec<Cmd> {
    let mut cmds = vec![];
    let children = pd.layers.as_ref().and_then(|l| l.groups.get("clean")).map_or(&[][..], |g| g.children.as_slice());
    let (mut list, hand) = flow::fragments(children, &pd.redraw);
    let key = app.state.pg.key.clone();
    list.retain(|f| !app.state.fragment_going(&key, &f.name));
    ui.add_space(10.0);
    // ---- Escalar la limpia: where the person is when they finish cleaning, in a work that upscales the clean page, with
    // Base's same choices
    if pd.escalado.of == crate::api::EscaladoOf::Clean {
        let scale = pd.escalado.scale();
        let input = pd.up_size.or(pd.raw_size).unwrap_or([1, 1]);
        let (real, here) = super::base::upscale_rows(app, ui, pd, input, &mut cmds);
        ui.add_space(6.0);
        let problem = app.state.pg.flow.choice.as_ref().and_then(|c| c.problem(real.is_some()));
        let blocked = super::base::clean_blocked(pd, scale);
        let on_way = app.state.pg.page_jobs().iter().find(|j| j.active() && j.is_upscale()).map(|j| flow::upscale_now_words(j));
        let busy = (app.state.pg.acting.as_deref() == Some("upscale") || on_way.is_some()).then_some("Ya se está escalando");
        let label = format!("Escalar la limpia {scale}x");
        let tip = format!("La página limpia, sin textos, escalada con IA a {scale}x, la escala de la obra; la limpieza pasa a ser parte de la base");
        if Btn::secondary(&label).icon("images").size(Size::Sm).tip(&tip).disabled(busy.or(blocked.as_deref()).or(problem)).show(ui).clicked() {
            app.state.pg.flow.confirm = Some(BaseAct::UpscaleClean);
        }
        if let Some(why) = on_way.or(blocked) {
            ui.label(RichText::new(why).size(theme::fs_sm()).color(theme::muted()));
        }
        if app.state.pg.flow.confirm == Some(BaseAct::UpscaleClean) {
            cmds.extend(super::base::confirm(app, ui, pd, BaseAct::UpscaleClean, scale, here, real.is_some()));
        }
        cmds.extend(super::base::more_options(app, ui, pd));
    }
    // ---- what's inside the base can't be redone on its own, and says so
    if !pd.in_base.names.is_empty() {
        ui.add_space(6.0);
        let words = format!("Dentro de la base: {}. Ya no se rehacen por separado; Revertir en Base las devuelve.", flow::in_base_words(&pd.in_base.names));
        ui.add(egui::Label::new(RichText::new(words).size(theme::fs_sm()).color(theme::muted())).wrap());
    }
    // ---- the fragments
    if list.is_empty() && hand.is_empty() {
        return cmds;
    }
    ui.add_space(8.0);
    // (its fold beside its title: opening or closing it, it doesn't run away under the pointer)
    let long = list.len() > flow::FOLD_PAST;
    let open = app.state.pg.flow.fragments_open;
    ui.horizontal(|ui| {
        ui.label(RichText::new(plural(list.len(), "fragmento", "fragmentos")).font(theme::semi(theme::fs_sm())));
        if long {
            let label = if open { "Ver menos".to_string() } else { format!("Ver todos ({})", list.len()) };
            theme::at_right(ui, "fragments-fold", |ui| {
                if Btn::quiet(&label)
                    .icon(if open { "chevron-up" } else { "chevron-down" })
                    .size(Size::Sm)
                    .tip(if open { "Solo los primeros" } else { "La lista entera" })
                    .show(ui)
                    .clicked()
                {
                    app.state.pg.flow.fragments_open = !open;
                }
            });
        }
    });
    let size = pd.up_size.or(pd.raw_size).unwrap_or([1, 1]);
    let (w, h) = (f64::from(size[0].max(1)), f64::from(size[1].max(1)));
    let mut hover = None;
    let busy = app.state.pg.flow.run.is_some();
    let shown = if long && !open { flow::FOLDED } else { list.len() };
    let gap = ui.spacing().item_spacing.y;
    let rows = |ui: &mut egui::Ui, app: &mut CapikomaApp, cmds: &mut Vec<Cmd>, hover: &mut Option<[f64; 4]>| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for f in &list[..shown] {
            let name = match f.n {
                Some(n) => format!("Texto {n}"),
                None => "Limpieza subida".to_string(),
            };
            let words = f.n.and_then(|n| flow::fragment_words(&pd.mask, n));
            let (rect, r) = ui.allocate_exact_size(Vec2::new(ui.available_width(), FRAGMENT_H), egui::Sense::hover());
            let over = ui.rect_contains_pointer(rect);
            if over {
                ui.painter().rect_filled(rect, egui::CornerRadius::same(theme::radius().saturating_sub(2)), theme::raise());
                *hover = f.bounds.map(|[x, y, bw, bh]| [x / w, y / h, bw / w, bh / h]);
            }
            // ---- its number and words, or its name; what waits, a clock
            let mut x = rect.left() + 4.0;
            let right = rect.right() - 2.0 * FRAGMENT_H - 2.0;
            let font = egui::FontId::proportional(theme::fs_sm());
            let (number, line) = match (&words, f.n) {
                (Some(t), Some(n)) => (Some(n.to_string()), t.clone()),
                _ => (None, name.clone()),
            };
            if let Some(n) = number {
                let g = ui.painter().layout_no_wrap(n, font.clone(), theme::muted());
                ui.painter().galley(egui::pos2(x, rect.center().y - g.size().y / 2.0), g, theme::muted());
                x += 22.0;
            }
            if f.waiting {
                theme::icon("clock", 12.0, theme::stale()).paint_at(ui, egui::Rect::from_center_size(egui::pos2(x + 6.0, rect.center().y), Vec2::splat(12.0)));
                x += 16.0;
            }
            let mut job = egui::text::LayoutJob::simple_singleline(line, font, theme::text());
            job.wrap = egui::text::TextWrapping::truncate_at_width((right - x).max(10.0));
            let g = ui.fonts_mut(|fonts| fonts.layout_job(job));
            ui.painter().galley(egui::pos2(x, rect.center().y - g.size().y / 2.0), g, theme::text());
            let said = match (&words, f.waiting) {
                (Some(t), true) => format!("{name}: {t}. Espera a Manga LaMa"),
                (Some(t), false) => format!("{name}: {t}"),
                (None, true) => format!("{name}: espera a Manga LaMa"),
                (None, false) => name.clone(),
            };
            r.on_hover_text(said);
            // ---- its two acts, quiet until the pointer is on the row
            let (tip_rm, tip_redo) =
                (format!("Quitar la limpieza de {name}: vuelve lo que había debajo"), format!("Rehacer {name}: Manga LaMa lo limpia otra vez"));
            let at = |k: f32| egui::Rect::from_min_size(egui::pos2(rect.right() - k * FRAGMENT_H, rect.top()), Vec2::splat(FRAGMENT_H)).shrink(1.0);
            let mini = |ui: &mut egui::Ui, k: f32, icon: &'static str, tip: &str, salt: &str| {
                let m = crate::ui::tools::Mini { icon, name: tip, tip, strong: over, tint: None };
                crate::ui::tools::mini(ui, at(k), egui::Id::unique(("fragment", salt.to_string(), f.name.clone())), m)
            };
            // (while Limpiar con IA runs, one thing at a time: only Quitar)
            if !busy && mini(ui, 2.0, "refresh-cw", &tip_redo, "redo").clicked() {
                cmds.extend(frag_op(app, serde_json::json!({"op": "reclean", "name": f.name, "method": "ai", "local": true}), "redo"));
            }
            if mini(ui, 1.0, "trash-2", &tip_rm, "rm").clicked()
                && let Some((p, ch, pg)) = split_key(&app.state.pg.key)
            {
                crate::telemetry::record(crate::telemetry::Ev::new("flow").s("what", "remove"));
                app.state.delete_later(format!("Limpieza de {name} quitada"), crate::organize::Later::Fragment { p, ch, pg, name: f.name.clone() });
            }
        }
        ui.spacing_mut().item_spacing.y = gap;
    };
    // (the whole of a long list scrolls in its own place: what's under it stays where it is)
    if long && open {
        egui::ScrollArea::vertical()
            .id_salt("fragments")
            .max_height(10.0 * FRAGMENT_H)
            .auto_shrink([false, true])
            .show(ui, |ui| rows(ui, app, &mut cmds, &mut hover));
    } else {
        rows(ui, app, &mut cmds, &mut hover);
    }
    if !hand.is_empty() {
        ui.add(
            egui::Label::new(
                RichText::new(format!("{} a mano: Revertir los quita juntos", plural(hand.len(), "retoque", "retoques")))
                    .size(theme::fs_xs())
                    .color(theme::muted()),
            )
            .wrap(),
        );
    }
    app.state.pg.flow.hover = hover;
    cmds
}

fn frag_op(app: &mut CapikomaApp, op: serde_json::Value, what: &'static str) -> Vec<Cmd> {
    let Some((p, ch, pg)) = split_key(&app.state.pg.key) else { return vec![] };
    crate::telemetry::record(crate::telemetry::Ev::new("flow").s("what", what));
    vec![Cmd::Edit { p, ch, pg, ops: serde_json::json!([op]) }]
}

/// Each frame on the page: Limpiar con IA goes on with its next text when the one under way ended.
pub fn run_tick(app: &mut CapikomaApp) -> Vec<Cmd> {
    let Some(run) = app.state.pg.flow.run.as_ref() else { return vec![] };
    let now = now_ms();
    let at_work = app.state.pg.page_jobs().iter().any(|j| j.active());
    // (its job comes a moment after it's asked)
    if run.now.is_some() && (at_work || now.saturating_sub(run.asked_ms) < 1500) {
        return vec![];
    }
    let Some((p, ch, pg)) = split_key(&app.state.pg.key) else { return vec![] };
    let run = app.state.pg.flow.run.as_mut().unwrap();
    match run.next(now) {
        Some(n) => vec![Cmd::Edit { p, ch, pg, ops: serde_json::json!([{"op": "clean_fragment", "n": n, "local": true}]) }],
        None => {
            let (done, stopped) = (run.total - run.todo.len(), run.stopping);
            app.state.pg.flow.run = None;
            app.state.toast(
                if stopped {
                    format!("Limpiar con IA detenido: {}", plural(done, "texto", "textos"))
                } else {
                    format!("Limpiar con IA terminó: {}", plural(done, "texto", "textos"))
                },
                false,
            );
            vec![]
        }
    }
}

/// Whether a pane's view is a language's (its texts over the clean).
pub fn lang_view(view: &str) -> bool {
    !matches!(view, "raw" | "clean" | "up" | "base")
}

/// Over a text whose clean still waits for Manga LaMa (the raw's letters under it), on every language view: a quiet
/// dashed edge and "Esperando limpieza" in small type at its top, the text itself left as it is.
pub fn waiting_mark(painter: &egui::Painter, bx: egui::Rect) {
    if bx.width() < 4.0 || bx.height() < 4.0 {
        return;
    }
    let edge = Stroke::new(1.0, theme::muted().gamma_multiply(0.9));
    for (a, b) in
        [(bx.left_top(), bx.right_top()), (bx.right_top(), bx.right_bottom()), (bx.right_bottom(), bx.left_bottom()), (bx.left_bottom(), bx.left_top())]
    {
        painter.add(egui::Shape::dashed_line(&[a, b], edge, 4.0, 3.0));
    }
    let g = painter.layout_no_wrap("Esperando limpieza".into(), egui::FontId::proportional(theme::fs_xs()), theme::text());
    let size = g.size() + Vec2::new(8.0, 4.0);
    // (above the spot, or inside its top when the pane's edge is there)
    let above = bx.top() - size.y - 2.0;
    let min = if above >= painter.clip_rect().top() { egui::pos2(bx.left(), above) } else { bx.left_top() + Vec2::splat(2.0) };
    let at = egui::Rect::from_min_size(min, size);
    painter.rect_filled(at, 3.0, theme::panel().gamma_multiply(0.92));
    painter.galley(at.min + Vec2::new(4.0, 2.0), g, theme::text());
}

/// A page's fraction on screen in pane `rect`.
fn on_pane(app: &CapikomaApp, rect: egui::Rect, fx: f64, fy: f64) -> Option<egui::Pos2> {
    app.editor.pane_point(rect, [1, 1], [fx, fy])
}

/// Over the panes, in every one: the open comments' numbered marks (a click goes to its step), the box of the one selected
/// and of the fragment under the pointer in the list; with C, the box being drawn and its comment typed in place.
pub fn overlay(app: &mut CapikomaApp, ui: &mut egui::Ui, panes: &[(String, egui::Rect)], live: &str) -> Vec<Cmd> {
    let mut cmds = vec![];
    if app.editor.xform.is_none() {
        return cmds;
    }
    let mut notes = app.state.pg.data.ready().map(|d| d.notes.clone()).unwrap_or_default();
    notes.retain(|n| !app.state.note_going(&n.id));
    let selected = app.state.pg.flow.selected.clone();
    let hover = app.state.pg.flow.hover;
    let ctx = ui.ctx().clone();
    let mut go: Option<(String, String)> = None;
    let spots = app.state.pg.data.ready().map(|d| crate::editor::waiting_spots(&d.redraw)).unwrap_or_default();
    let size = app.editor.page_size().map(|(w, h)| (f64::from(w.max(1)), f64::from(h.max(1))));
    for (view, rect) in panes {
        let painter = ui.painter_at(*rect);
        if let (true, Some((pw, ph))) = (lang_view(view), size) {
            for [x, y, w, h] in &spots {
                if let (Some(a), Some(b)) = (on_pane(app, *rect, x / pw, y / ph), on_pane(app, *rect, (x + w) / pw, (y + h) / ph)) {
                    waiting_mark(&painter, egui::Rect::from_two_pos(a, b));
                }
            }
        }
        if let Some([x, y, w, h]) = hover
            && let (Some(a), Some(b)) = (on_pane(app, *rect, x, y), on_pane(app, *rect, x + w, y + h))
        {
            painter.rect_stroke(egui::Rect::from_two_pos(a, b).expand(2.0), 2.0, Stroke::new(2.0, theme::accent()), egui::StrokeKind::Outside);
        }
        for (i, n) in flow::marks(&notes) {
            let [x, y, w, h] = n.rect.unwrap_or_default();
            let (Some(a), Some(b)) = (on_pane(app, *rect, x, y), on_pane(app, *rect, x + w, y + h)) else { continue };
            let bx = egui::Rect::from_two_pos(a, b);
            let on = selected.as_deref() == Some(&n.id);
            if on {
                painter.rect_stroke(bx, 2.0, Stroke::new(2.0, theme::stale()), egui::StrokeKind::Outside);
            }
            let c = egui::pos2(bx.right(), bx.top());
            if !rect.contains(c) {
                continue;
            }
            // (its own small area: a click on a mark is the mark's, a tool in hand doesn't paint under it)
            let id = egui::Id::unique(("note-mark", view, &n.id));
            let area = egui::Area::new(id).order(egui::Order::Middle).fixed_pos(c - Vec2::splat(11.0)).show(&ctx, |ui| {
                let (r, resp) = ui.allocate_exact_size(Vec2::splat(22.0), egui::Sense::click());
                let fill = if on { theme::stale() } else { Color32::from_rgb(0x2a, 0x24, 0x1c) };
                ui.painter().circle(r.center(), 10.0, fill, Stroke::new(1.5, Color32::WHITE));
                ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, i.to_string(), theme::semi(theme::fs_xs()), Color32::WHITE);
                resp.on_hover_text(&n.text).on_hover_cursor(egui::CursorIcon::PointingHand)
            });
            if area.inner.clicked() {
                go = Some((n.id.clone(), n.step.clone()));
            }
        }
    }
    if let Some((id, step)) = go {
        let (b, l) = app.state.langs();
        let note = notes.iter().find(|n| n.id == id);
        let target = note.map(|n| pagestate::note_step(n, &b, &l)).unwrap_or(step);
        app.state.set_step(&target, true);
        app.state.pg.flow.comments_open = true;
        app.state.pg.flow.selected = Some(id);
    }
    // ---- the box being drawn: over everything of the page, so no tool gets the drag
    let Some(rect) = panes.iter().find(|(v, _)| v == live).map(|(_, r)| *r) else { return cmds };
    if app.state.pg.flow.drawing {
        let start_id = egui::Id::unique("note-box-start");
        egui::Area::new(egui::Id::unique("note-draw")).order(egui::Order::Middle).fixed_pos(rect.min).show(&ctx, |ui| {
            let (r, resp) = ui.allocate_exact_size(rect.size(), egui::Sense::drag());
            ui.painter().rect_filled(r, 0.0, Color32::from_black_alpha(18));
            let g = ui.painter().layout_no_wrap(
                "Dibuja un recuadro donde va el comentario (Esc cancela)".into(),
                egui::FontId::proportional(theme::fs_sm()),
                theme::text(),
            );
            let tag = egui::Rect::from_center_size(egui::pos2(r.center().x, r.top() + 24.0), g.size() + Vec2::new(16.0, 8.0));
            ui.painter().rect_filled(tag, 4.0, theme::panel());
            ui.painter().galley(tag.left_top() + Vec2::new(8.0, 4.0), g, theme::text());
            let resp = resp.on_hover_cursor(egui::CursorIcon::Crosshair);
            if resp.drag_started()
                && let Some(p) = resp.interact_pointer_pos()
            {
                ui.ctx().memory_mut(|m| m.data.insert_temp(start_id, p));
            }
            let start: Option<egui::Pos2> = ui.ctx().memory(|m| m.data.get_temp(start_id));
            if let (Some(a), Some(b)) = (start, resp.interact_pointer_pos().or(ui.ctx().pointer_latest_pos())) {
                if resp.dragged() {
                    ui.painter().rect_stroke(egui::Rect::from_two_pos(a, b), 2.0, Stroke::new(2.0, theme::stale()), egui::StrokeKind::Outside);
                }
                if resp.drag_stopped() {
                    ui.ctx().memory_mut(|m| m.data.remove_temp::<egui::Pos2>(start_id));
                    let frac = |q: egui::Pos2| app.editor.frac_in_pane(rect, q);
                    if let (Some(fa), Some(fb)) = (frac(a), frac(b))
                        && let Some(bx) = flow::box_of(fa, fb)
                    {
                        app.state.pg.flow.drawing = false;
                        app.state.pg.flow.draft = Some(Draft { rect: bx, text: String::new() });
                    }
                }
            }
        });
    }
    // ---- its comment, typed beside the box
    if let Some(d) = app.state.pg.flow.draft.clone() {
        let [x, y, w, h] = d.rect;
        if let (Some(a), Some(b)) = (on_pane(app, rect, x, y), on_pane(app, rect, x + w, y + h)) {
            let bx = egui::Rect::from_two_pos(a, b);
            ui.painter_at(rect).rect_stroke(bx, 2.0, Stroke::new(2.0, theme::stale()), egui::StrokeKind::Outside);
            let w = 300.0;
            let pos = egui::pos2(
                (bx.right() + 8.0).min(rect.right() - w - 8.0).max(rect.left() + 8.0),
                bx.top().clamp(rect.top() + 8.0, (rect.bottom() - 140.0).max(rect.top() + 8.0)),
            );
            let (mut send, mut drop) = (false, false);
            egui::Area::new(egui::Id::unique("note-draft")).order(egui::Order::Middle).fixed_pos(pos).show(&ctx, |ui| {
                egui::Frame::new()
                    .fill(theme::panel())
                    .stroke(Stroke::new(1.0, theme::line2()))
                    .corner_radius(egui::CornerRadius::same(theme::radius()))
                    .inner_margin(egui::Margin::same(10))
                    .show(ui, |ui| {
                        ui.set_width(w - 20.0);
                        let mut text = d.text.clone();
                        let edit = ui.add(
                            egui::TextEdit::multiline(&mut text)
                                .id(egui::Id::unique("note-draft-text"))
                                .desired_rows(3)
                                .desired_width(f32::INFINITY)
                                .hint_text("Qué hay que cambiar aquí"),
                        );
                        theme::autofocus(ui, &edit);
                        if let Some(f) = app.state.pg.flow.draft.as_mut() {
                            f.text.clone_from(&text);
                        }
                        ui.add_space(6.0);
                        let why = text.trim().is_empty().then_some("Escribe el comentario");
                        match line(
                            ui,
                            vec![
                                Btn::primary("Guardar").size(Size::Sm).tip("Guardar el comentario (Ctrl+Enter)").disabled(why),
                                Btn::secondary("Cancelar").size(Size::Sm).tip("Sin comentario (Esc)"),
                            ],
                        ) {
                            Some(0) => send = true,
                            Some(_) => drop = true,
                            None => {}
                        }
                        send |= why.is_none() && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter));
                        drop |= ui.input(|i| i.key_pressed(egui::Key::Escape));
                    });
            });
            if send && let Some((p, ch, pg)) = split_key(&app.state.pg.key) {
                let step = app.state.pg.step.clone();
                crate::telemetry::record(crate::telemetry::Ev::new("flow").s("what", "comment"));
                cmds.push(Cmd::Flow(crate::app::FlowCmd::AddNote { p, ch, pg, layer: live.to_string(), step, rect: d.rect, text: d.text.trim().to_string() }));
                app.state.pg.flow.draft = None;
                app.state.pg.flow.comments_open = true;
            }
            if drop {
                app.state.pg.flow.draft = None;
            }
        }
    }
    cmds
}

/// A comment's Editar and Eliminar, beside its Resuelto and Responder.
pub fn note_edit(app: &mut CapikomaApp, ui: &mut egui::Ui, n: &crate::api::Note) -> Vec<Cmd> {
    let mut cmds = vec![];
    let editing = app.state.pg.flow.editing.as_ref().is_some_and(|(id, _)| *id == n.id);
    if editing {
        if let Some((_, text)) = app.state.pg.flow.editing.as_mut() {
            let r = ui.add(egui::TextEdit::multiline(text).desired_rows(2).desired_width(f32::INFINITY));
            theme::autofocus(ui, &r);
        }
        let why = app.state.pg.flow.editing.as_ref().is_some_and(|(_, t)| t.trim().is_empty()).then_some("Escribe el comentario");
        match line(
            ui,
            vec![
                Btn::primary("Guardar").size(Size::Sm).tip("Guardar el comentario").disabled(why),
                Btn::secondary("Cancelar").size(Size::Sm).tip("Dejarlo como está"),
            ],
        ) {
            Some(0) => {
                if let (Some((_, text)), Some((p, _, _))) = (app.state.pg.flow.editing.take(), split_key(&app.state.pg.key)) {
                    cmds.push(Cmd::Flow(crate::app::FlowCmd::NoteText { p, id: n.id.clone(), text: text.trim().to_string() }));
                }
            }
            Some(_) => app.state.pg.flow.editing = None,
            None => {}
        }
        return cmds;
    }
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        match theme::buttons(
            ui,
            vec![Btn::icon_only("trash-2", "Eliminar el comentario").size(Size::Sm), Btn::icon_only("pencil", "Editar el comentario").size(Size::Sm)],
        ) {
            Some(0) => {
                if let Some((p, _, _)) = split_key(&app.state.pg.key) {
                    crate::telemetry::record(crate::telemetry::Ev::new("flow").s("what", "comment_delete"));
                    app.state.delete_later("Comentario eliminado".into(), crate::organize::Later::Note { p, id: n.id.clone() });
                }
            }
            Some(_) => app.state.pg.flow.editing = Some((n.id.clone(), n.text.clone())),
            None => {}
        }
    });
    cmds
}

/// Whether a note is the one its mark selected.
pub fn is_selected(app: &CapikomaApp, n: &crate::api::Note) -> bool {
    n.status == NoteStatus::Open && app.state.pg.flow.selected.as_deref() == Some(&n.id)
}

/// Limpiar en tu PC beside the paid button, `w` wide: the same clean with this PC's models, free. While it runs it
/// turns into a spinner with its stage.
fn local_clean(app: &mut CapikomaApp, ui: &mut egui::Ui, w: f32) {
    let running = app.editor.local_clean.is_some();
    let b = Btn::secondary("Limpiar en tu PC")
        .local()
        .icon("eraser")
        .tip("Busca los textos con el modelo de tu PC y los limpia: los de globos lisos al instante, el resto con Manga LaMa. No gasta saldo")
        .width(w)
        .loading(running);
    if b.show(ui).clicked() && !running {
        crate::telemetry::record(crate::telemetry::Ev::new("flow").s("what", "clean_local"));
        #[cfg(not(target_arch = "wasm32"))]
        if let Err(e) = app.editor.clean_local() {
            app.editor.local_clean_said = Some((true, e));
        }
    }
}

/// Under the two clean buttons: what Limpiar en tu PC does now and for how long, or what it ended in.
fn local_clean_line(app: &mut CapikomaApp, ui: &mut egui::Ui) {
    let line = match app.editor.local_clean.clone() {
        Some((stage, since)) => Some((false, format!("{}  ({:.0} s)", stage.words(), since.elapsed().as_secs_f32()))),
        None => app.editor.local_clean_said.clone(),
    };
    if let Some((bad, words)) = line {
        ui.add(egui::Label::new(RichText::new(words).size(theme::fs_xs()).color(if bad { theme::err() } else { theme::muted() })).wrap());
    }
}
