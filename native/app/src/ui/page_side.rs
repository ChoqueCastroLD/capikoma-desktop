//! The page's side panel (web/app.js renderStepCard, guion-panel.js, agent-chat.js): the step open with what it has
//! done, its approval, its jobs and the AI actions the server offers on it; the guion in the Texto steps; the review
//! of the page and its notes in Revisión; the outside agents on the page in Agente.

use eframe::egui::{self, Color32, FontFamily, FontId, RichText, Stroke, Vec2};

use crate::api::{JobState, Note, NoteStatus};
use crate::app::CapikomaApp;
use crate::editor::{CleanTool, TextTool};
use crate::guion::{self, Look};
use crate::library::{ago_es, now_ms, plural};
use crate::pagestate::{self, Side, Step};
use crate::state::{Cmd, Load};
use crate::theme::{self, Btn, Seg, Size};
use crate::tools::{self as tools_catalog, Tool};
use crate::ui::tools::{self, Row};
use crate::wording;

/// The panel's rhythm: between its lines, a list's rows, its blocks; the height of a line with buttons.
const GAP: f32 = 4.0;
const GRID_GAP: f32 = 2.0;
/// The line of the tool's options, and the one under the actions.
const OPTIONS_H: f32 = 24.0;
const SECTION: f32 = 8.0;
const LINE: f32 = 28.0;
/// A group's segments in the panel.
const SEG_H: f32 = 24.0;
/// The guion's icons' column: three of ICON_W side by side, and ICONS_PAD clear of the scroll bar at the edge.
const ICONS_W: f32 = 62.0;
const ICON_W: f32 = 20.0;
const ICONS_PAD: f32 = 2.0;
/// The room left of the guion's text for each entry's pin (two digits), and the pin's gap to the text. The gutter starts
/// at the frame's edge and the icons end by it (GUION_EDGE): the text keeps the width it had before the pins.
const GUTTER_W: f32 = 16.0;
const GUTTER_GAP: f32 = 4.0;
const GUION_EDGE: i8 = 3;
/// The blank line between two entries of the guion.
const GUION_GAP: f32 = 5.0;
/// The least the guion and its two lines take: a few rows, it scrolls inside itself.
const MIN_GUION: f32 = 96.0;
/// A panel at least this tall (1366x768 and up): six entries of the guion, and the block scrolls under them. Shorter, the block
/// has no labels, the foot only its icons and the guion MIN_GUION.
pub(super) const TALL_PANEL: f32 = 500.0;
/// Under this its line about the caret gives way to two more rows of the guion.
const WITH_LINE: f32 = 118.0;

pub fn draw(app: &mut CapikomaApp, ui: &mut egui::Ui) -> Vec<Cmd> {
    let mut cmds = vec![];
    app.editor.panel.lang = app.state.step().lang.clone();
    // (the steps say what's on the page now: the texts in the editor, not those of when the page was read)
    if app.editor.open.as_ref().is_some_and(|o| o.key == app.state.pg.key) {
        let (_, langs) = app.state.langs();
        let now: std::collections::HashMap<String, usize> = langs.iter().map(|l| (format!("lang_{l}"), app.editor.texts_in(l))).collect();
        if let Load::Ready(d) = &mut app.state.pg.data
            && d.live != now
        {
            std::sync::Arc::make_mut(d).live = now;
        }
    }
    // (the page's masks as its data says them, once a page)
    if let Load::Ready(d) = &app.state.pg.data {
        let (key, list) = (app.state.pg.key.clone(), d.masks.clone());
        app.editor.masks_of_page(&key, &list);
    }
    // (on every step: a tag changed a moment before reaches the server wherever the person went)
    let work = app.state.pg.key.split('/').next().unwrap_or_default().to_string();
    cmds.extend(super::type_panel::tick(app, ui, &work));
    // (nothing in the panel makes it wider)
    ui.set_max_width(ui.available_width());
    ui.spacing_mut().item_spacing.y = GAP;
    // (the pages' tab only while the strip goes in the panel)
    let tab = match app.state.prefs.page_tab {
        Side::Pages if app.state.prefs.strip_at != crate::pagestate::StripAt::Side => Side::Step,
        t => t,
    };
    match tab {
        Side::Step => cmds.extend(step_card(app, ui)),
        Side::Pages => {
            ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), LINE), egui::Layout::right_to_left(egui::Align::Center), |ui| {
                cmds.extend(tabs(app, ui));
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.add(theme::icon("images", 18.0, theme::text()));
                    ui.label(RichText::new("Páginas del capítulo").font(theme::semi(theme::fs_md())));
                });
            });
            super::page::pages_tab(app, ui);
        }
        Side::Agent => {
            ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), LINE), egui::Layout::right_to_left(egui::Align::Center), |ui| {
                cmds.extend(tabs(app, ui));
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.add(theme::icon("bot", 18.0, theme::text()));
                    ui.label(RichText::new("Agentes en esta página").font(theme::semi(theme::fs_md())));
                });
            });
            cmds.extend(super::follow::panel_top(app, ui));
            let mut list = egui::ScrollArea::vertical().auto_shrink([false, false]);
            if let Some(y) = app.agent_shots.scroll_to.take() {
                list = list.vertical_scroll_offset(y);
            }
            let out = list.show(ui, |ui| {
                ui.set_width(ui.available_width());
                cmds.extend(super::follow::panel(app, ui));
            });
            let reading = app.agent_shots.keep_place(ui.ctx(), out.state.clamped_offset().y, out.inner_rect);
            app.state.watch.set_reading(reading);
        }
    }
    cmds
}

/// Paso or Agente, two small tabs at the end of the panel's first line.
fn tabs(app: &mut CapikomaApp, ui: &mut egui::Ui) -> Vec<Cmd> {
    let n_agents = app.state.pg.agents.iter().filter(|a| !a.stopped).count();
    let count = n_agents.to_string();
    let side = app.state.prefs.page_tab;
    let agent = if n_agents > 0 { Seg::IconText("bot", theme::muted(), &count) } else { Seg::Icon("bot") };
    let mut items = vec![
        (Seg::Icon("list"), "Paso: lo que tiene este paso de la página y lo que se puede hacer en él", side == Side::Step),
        (agent, "Agente: los agentes que trabajan en esta página, en vivo", side == Side::Agent),
    ];
    // (Preferencias put the strip here: its tab beside them)
    if app.state.prefs.strip_at == crate::pagestate::StripAt::Side {
        items.push((Seg::Icon("images"), "Páginas: las del capítulo, con sus pasos y quién está en cada una", side == Side::Pages));
    }
    match theme::group_of(ui, &items, SEG_H) {
        Some(0) => app.state.set_page_tab(Side::Step),
        Some(1) => app.state.set_page_tab(Side::Agent),
        Some(2) => app.state.set_page_tab(Side::Pages),
        _ => vec![],
    }
}

/// The step's one line: icon, title and what it has, Aprobar, its i, the panel's tabs.
fn head(app: &mut CapikomaApp, ui: &mut egui::Ui, s: &Step, all: &[Step], pd: &crate::api::PageData, st: &pagestate::StepState) -> Vec<Cmd> {
    let mut cmds = vec![];
    let busy = app.state.pg.acting.as_deref() == Some(&format!("review:{}", s.rev));
    // (laid and tabbed in reading order: the group at the end by the width it took last frame)
    ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), LINE), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let room = super::type_panel::end_room(ui, "head");
        ui.allocate_ui_with_layout(Vec2::new(room, LINE), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.set_min_width(room);
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.add(theme::icon(s.icon, 18.0, theme::text()));
            let status = pagestate::step_status(s, all, pd);
            let mut job = egui::text::LayoutJob::default();
            job.append(&s.title, 0.0, egui::TextFormat { font_id: theme::semi(theme::fs_md()), color: theme::text(), ..Default::default() });
            job.append(
                &format!(", {status}"),
                0.0,
                egui::TextFormat { font_id: FontId::proportional(theme::fs_sm()), color: theme::muted(), ..Default::default() },
            );
            ui.add(egui::Label::new(job).truncate()).on_hover_text(format!("{}, {status}", s.title));
        });
        let end = ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if !s.rev.is_empty() && st.done {
                let (ic, label, tip) = if st.approved {
                    ("badge-check", "Aprobado", "Aprobado: clic para quitar la aprobación. No cambia de paso")
                } else {
                    ("circle", "Aprobar", "Aprobar este paso y quedarse en él. Aprobar y seguir, abajo, además pasa al siguiente")
                };
                let b = Btn::quiet(label).icon(ic).tint(if st.approved { theme::ok() } else { theme::muted() }).size(Size::Sm).tip(tip).loading(busy);
                if b.show(ui).clicked() {
                    cmds.extend(app.state.approve(&s.rev, !st.approved));
                }
            }
            let tip = format!("Ayuda: {}", s.title);
            if Btn::icon_only("info", &tip).size(Size::Sm).show(ui).clicked() {
                app.state.pg.step_help = true;
            }
            cmds.extend(tabs(app, ui));
            if Btn::icon_only("panel-right-close", "Plegar el panel: la página más ancha").size(Size::Sm).show(ui).clicked() {
                app.state.prefs.side_folded = true;
                cmds.push(crate::state::Cmd::KeepPrefs);
            }
        });
        super::type_panel::end_keep(ui, "head", end.response.rect.width());
    });
    cmds
}

/// A section's title: its icon and words, and room for its buttons on the right.
fn title(ui: &mut egui::Ui, icon: &str, text: &str) {
    ui.add_space(SECTION);
    let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), egui::Sense::hover());
    ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1.0, theme::line()));
    ui.add_space(SECTION - 2.0);
    ui.horizontal(|ui| {
        ui.add(theme::icon(icon, 15.0, theme::muted()));
        ui.label(RichText::new(text).font(theme::semi(theme::fs_md())));
    });
}

fn muted(ui: &mut egui::Ui, text: impl Into<String>) {
    ui.add(egui::Label::new(RichText::new(text.into()).size(theme::fs_sm()).color(theme::muted())).wrap());
}

fn step_card(app: &mut CapikomaApp, ui: &mut egui::Ui) -> Vec<Cmd> {
    let mut cmds = vec![];
    let s = app.state.step();
    let all = app.state.steps();
    let pd = match app.state.pg.data.clone() {
        Load::Ready(d) => d,
        Load::Failed(e) => {
            cmds.extend(tabs(app, ui));
            // (gone from the server: deleted or moved by someone else; retrying can't bring it back)
            if e.starts_with("Eso ya no existe") {
                muted(ui, "Esta página ya no está en el capítulo: alguien la borró o la movió.");
                ui.add_space(6.0);
                if Btn::primary("Volver al capítulo").icon("arrow-left").show(ui).clicked() {
                    app.state.close_page();
                }
                return cmds;
            }
            muted(ui, format!("No se pudo leer la página: {e}"));
            if Btn::secondary("Reintentar").icon("refresh-cw").tip("Leer la página otra vez").show(ui).clicked()
                && let Some((p, ch, pg)) = pagestate::split_key(&app.state.pg.key)
            {
                app.state.pg.data = Load::Loading;
                cmds.push(Cmd::PageData { p, ch, pg, quiet: false });
            }
            return cmds;
        }
        _ => {
            cmds.extend(tabs(app, ui));
            ui.add(egui::Spinner::new().size(18.0).color(theme::muted()));
            return cmds;
        }
    };
    let st = app.state.step_state(&s);
    let panel_h = ui.available_height();
    cmds.extend(head(app, ui, &s, &all, &pd, &st));
    // ---- the step's flow: the same place on every step (on the texts' steps, in their foot)
    if s.lang.is_none() {
        cmds.extend(super::flow::next_row(app, ui, &s, false));
    }
    let open = app.editor.open.as_ref().is_some_and(|o| o.key == app.state.pg.key);
    if s.id != "clean" && st.waiting > 0 {
        waiting_line(app, ui, st.waiting);
    }
    // ---- the Textos: textos.rs
    if s.lang.is_some() {
        cmds.extend(super::textos::panel(app, ui, &s, &st, panel_h));
        return cmds;
    }
    if s.id == "clean" && st.waiting > 0 {
        waiting_line(app, ui, st.waiting);
    }
    // ---- Limpieza: its tools, the room left for what comes under them, and the rest folded in one thin line
    if s.id == "clean" {
        let h = (ui.available_height() - 28.0 - GAP).max(80.0);
        egui::ScrollArea::vertical()
            .id_salt("clean-tools")
            .max_width(ui.available_width())
            .max_height(h)
            .min_scrolled_height(h)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                // (the scrollbar's room, always: the fragments under the grids make it scroll, and it would lie over their i's)
                let w = ui.available_width() - 12.0;
                ui.set_width(w);
                ui.set_max_width(w);
                if open {
                    cmds.extend(super::flow::clean_ai(app, ui, &pd));
                    ui.add_space(10.0);
                    cmds.extend(clean_tools(app, ui));
                    cmds.extend(super::flow::clean_card(app, ui, &pd));
                } else if opening_now(app) {
                    let area = ui.scope(|ui| {
                        ui.disable();
                        cmds.extend(clean_tools(app, ui));
                    });
                    opening_note(ui, area.response.rect);
                    cmds.extend(super::flow::next_row(app, ui, &s, false));
                } else {
                    cmds.extend(tools_coming(app, ui));
                }
                cmds.extend(super::flow::versions(app, ui, &pd));
            });
        cmds.extend(folded_line(app, ui, &s, st.done, true));
        return cmds;
    }
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        ui.set_width(ui.available_width());
        if s.id == "base" {
            cmds.extend(super::base::card(app, ui, &pd));
        }
        cmds.extend(jobs(app, ui, &s, true));
        if s.id == "base" {
            cmds.extend(super::base::rest(app, ui, &pd));
        }
        cmds.extend(ai_actions(app, ui, &s, st.done, true));
        if s.id == "review" {
            cmds.extend(review(app, ui, &all));
        }
        cmds.extend(notes(app, ui, &s, true));
        cmds.extend(super::flow::versions(app, ui, &pd));
    });
    cmds
}

/// Under the step's title, only while texts wait for a PC: who is on it, or a way to turn this PC on for it.
fn waiting_line(app: &mut CapikomaApp, ui: &mut egui::Ui, n: usize) {
    let some_pc = app.state.online.as_ref().is_some_and(|a| !a.workers.is_empty());
    // (on the texts' steps: what it does to them, short: the guion needs the room)
    let line = if app.state.pg.step == "clean" { crate::tools::waiting_line(n, some_pc) } else { crate::tools::waiting_text_line(n) };
    let color = if some_pc { theme::muted() } else { theme::stale() };
    // (on the texts' steps one line: what it means in its tooltip)
    let why = (app.state.pg.step != "clean").then_some("La letra de la raw sigue debajo hasta que se limpie");
    let show = |ui: &mut egui::Ui| {
        let r = ui.add(egui::Label::new(RichText::new(&line).size(theme::fs_sm()).color(color)).wrap());
        if let Some(w) = why {
            r.on_hover_text(w);
        }
    };
    if some_pc {
        show(ui);
        return;
    }
    ui.horizontal_top(|ui| {
        let here = crate::worker::machine().is_some();
        let label = if here { "Encender esta PC" } else { "Conectar una PC" };
        let b = Btn::secondary(label).icon("cpu").size(Size::Sm).tip(if here { "Esta PC toma el trabajo del estudio" } else { "Configuración, PCs con GPU: cómo poner una PC con tarjeta gráfica a limpiar para el scan" });
        ui.set_max_width(ui.available_width());
        let room = (ui.available_width() - b.measure(ui).x - 8.0).max(60.0);
        ui.allocate_ui(Vec2::new(room, 26.0), |ui| {
            ui.set_width(room);
            show(ui);
        });
        if b.show(ui).clicked() {
            match turn_on_here() {
                Some(r) => {
                    if let Err(e) = r {
                        app.state.toast(e, true);
                    }
                }
                None => {
                    let base = app.client.base().to_string();
                    let cmds = app.state.open_config(&base, Some(crate::config::Section::Pcs));
                    let ctx = ui.ctx().clone();
                    app.run(&ctx, cmds);
                }
            }
        }
    });
}

/// This PC's worker taking the studio's work, when this build has one.
fn turn_on_here() -> Option<Result<(), String>> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let m = crate::worker::machine()?;
        let paused = m.here().paused;
        let r = m.set_scope(crate::worker::Scope::Scan);
        if paused {
            m.toggle_pause();
        }
        Some(r)
    }
    #[cfg(target_arch = "wasm32")]
    {
        None
    }
}

/// The page's documents are on their way, nothing has failed: the tools are in their place, disabled, until they're here. What
/// needs the page's pixels or its type layers waits; what's only in the panel doesn't (the guion, the tags' names, the list).
pub(super) fn opening_now(app: &CapikomaApp) -> bool {
    let key = &app.state.pg.key;
    app.state.open_page().is_some_and(|p| p.mask) && app.editor.failed.as_ref().is_none_or(|(k, _, _)| k != key)
}

/// Why they don't answer, painted over them so nothing moves when it goes: in a corner of the block, and whole on hover.
pub(super) fn opening_note(ui: &mut egui::Ui, block: egui::Rect) {
    const WORDS: &str = "Abriendo la página";
    let font = egui::FontId::proportional(theme::fs_xs());
    let g = ui.painter().layout_no_wrap(WORDS.to_string(), font, theme::muted());
    let size = g.size() + Vec2::new(30.0, 8.0);
    let tag = egui::Rect::from_min_size(egui::pos2(block.right() - size.x, block.bottom() - size.y), size);
    ui.painter().rect_filled(tag, theme::radius(), theme::panel());
    egui::Spinner::new()
        .size(12.0)
        .color(theme::muted())
        .paint_at(ui, egui::Rect::from_center_size(egui::pos2(tag.left() + 12.0, tag.center().y), Vec2::splat(12.0)));
    ui.painter().galley(egui::pos2(tag.left() + 22.0, tag.top() + 4.0), g, theme::muted());
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
    ui.interact(block, egui::Id::unique("opening-note"), egui::Sense::hover()).on_hover_text(
        "Estas herramientas necesitan la página abierta: se activan en cuanto termine. Una tecla de herramienta pulsada ahora se aplica entonces",
    );
}

/// Where the tools will be while the page gets ready, in one line: its PSD being made (the server starts that when a
/// page without one is opened: `api/page`), its documents opening; what went wrong, with Reintentar.
pub(super) fn tools_coming(app: &mut CapikomaApp, ui: &mut egui::Ui) -> Vec<Cmd> {
    let mut cmds = vec![];
    let key = app.state.pg.key.clone();
    let has_psd = app.state.open_page().is_some_and(|p| p.mask);
    let init = app.state.pg.page_jobs().into_iter().find(|j| j.steps.first().and_then(|s| s["tool"].as_str()) == Some("init")).cloned();
    title(ui, "spray-can", "Herramientas");
    ui.add_space(4.0);
    let failed = app.editor.failed.as_ref().filter(|(k, _, _)| *k == key).map(|(_, _, e)| format!("No se pudo abrir la página: {e}"));
    let init_failed = init.as_ref().filter(|j| !has_psd && j.state == JobState::Failed);
    // (a page past what opens: said in words, with the upscale that opens; Fire Punch's p065-066 at 4x)
    let big = failed.as_ref().and_then(|_| app.state.pg.data.ready()).and_then(|d| Some((d.up_size?, d.raw_size?)))
        .filter(|(up, _)| u64::from(up[0]) * u64::from(up[1]) > crate::base::OPEN_MAX_PX);
    if let (Some(_), Some((up, raw))) = (&failed, big) {
        let fit = crate::base::fitting_scale(raw[0], raw[1], 4);
        let px = u64::from(up[0]) * u64::from(up[1]) / 1_000_000;
        let max = crate::base::OPEN_MAX_PX / 1_000_000;
        if fit >= 2 {
            muted(ui, format!(
                "La página mide {} x {} ({px} millones de píxeles) y Capikoma abre páginas de hasta {max} millones. Escálala de nuevo a {fit}x ({} x {}) desde la raw: la página toma ese tamaño y lo que tenga encima la sigue.",
                up[0], up[1], raw[0] * fit as u32, raw[1] * fit as u32
            ));
        } else {
            muted(ui, format!("La página mide {} x {} ({px} millones de píxeles) y Capikoma abre páginas de hasta {max} millones. Usa la raw en Base: la página vuelve a su tamaño.", up[0], up[1]));
        }
        ui.add_space(4.0);
        let here = crate::worker::here_ready().is_ok();
        let go = fit >= 2
            && Btn::primary(&format!("Escalar a {fit}x"))
                .icon("maximize")
                .size(Size::Sm)
                .tip(if here { "En la GPU de esta PC" } else { "En la GPU de una PC del estudio" })
                .show(ui)
                .clicked();
        if go && let Some((p, ch, pg)) = crate::pagestate::split_key(&key) {
            app.editor.failed = None;
            cmds.push(Cmd::Flow(crate::app::FlowCmd::Upscale {
                p,
                ch,
                pages: vec![pg],
                scale: fit,
                only: here.then(crate::worker::my_token).flatten(),
                clean: false,
                up: serde_json::json!({"refit": true}),
            }));
        }
    } else if let Some(e) = failed {
        muted(ui, e);
        ui.add_space(4.0);
        if Btn::secondary("Reintentar").icon("refresh-cw").size(Size::Sm).tip("Volver a abrir la página").show(ui).clicked() {
            app.editor.failed = None;
        }
    } else if let Some(j) = init_failed {
        muted(ui, format!("No se pudo preparar la página: {}", j.error.clone().unwrap_or_default()));
        ui.add_space(4.0);
        if Btn::secondary("Reintentar").icon("refresh-cw").size(Size::Sm).tip("Volver a preparar la página").show(ui).clicked() {
            cmds.extend(app.state.job_action(j.id, "retry"));
        }
    } else {
        ui.horizontal(|ui| {
            ui.add(egui::Spinner::new().size(14.0).color(theme::muted()));
            let words = if has_psd {
                "Abriendo la página: las herramientas aparecen al terminar"
            } else {
                "Preparando la página: las herramientas aparecen al terminar"
            };
            ui.add(egui::Label::new(RichText::new(words).size(theme::fs_sm()).color(theme::muted())).wrap());
        });
    }
    cmds
}

/// Limpieza's tools for hours of work, all in sight: two grids of tools (Capishot's, on the clean view in the canvas), one
/// place for the options of the tool in hand, what acts on the selection, then undo and redo. What they do goes to the
/// server by itself.
fn clean_tools(app: &mut CapikomaApp, ui: &mut egui::Ui) -> Vec<Cmd> {
    let mut cmds = vec![];
    let live = app.editor.open.is_some();
    if live {
        if let Err(e) = app.editor.sync_clean_tool() {
            app.editor.saved = Some((false, e));
        }
        // (Manga LaMa ready for the first stroke, off the frame)
        app.editor.warm_lama();
    }
    let on = app.editor.clean_tool.or(app.editor.after_open.clean_tool);
    let spacing = std::mem::replace(&mut ui.spacing_mut().item_spacing.y, GRID_GAP);
    // (a row is at least this high, whatever it holds)
    let row_h = std::mem::replace(&mut ui.spacing_mut().interact_size.y, tools::CELL_H);
    if tools::key_pressed(app, ui, "X") {
        app.editor.swap_colors();
    }
    if tools::key_pressed(app, ui, "D") {
        app.editor.default_colors();
    }
    // ---- keys: Ctrl+D as over the canvas; Shift+M is looked at before M
    let free = app.state.pg.help.is_none() && !app.state.pg.step_help && ui.ctx().memory(|m| m.focused().is_none());
    if free && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::D)) {
        app.editor.deselect();
    }
    let mut pick: Option<CleanTool> = None;
    let mut pressed = false;
    for t in [
        CleanTool::Ellipse,
        CleanTool::Select,
        CleanTool::Lasso,
        CleanTool::TextPieces,
        CleanTool::Wand,
        CleanTool::RemoveAi,
        CleanTool::Brush,
        CleanTool::Eraser,
        CleanTool::Clone,
        CleanTool::Eyedropper,
        CleanTool::Line,
    ] {
        if Tool::of_clean(t).help().key.is_some_and(|k| tools::key_pressed(app, ui, k)) {
            pick = Some(t);
            pressed = true;
        }
    }
    // ---- Seleccionar and Pintar
    let in_hand = on.map(Tool::of_clean);
    if tools::group_label(ui, "Seleccionar", None) {
        cmds.extend(app.state.open_group(tools_catalog::SELECTING, in_hand));
    }
    let paid_off = crate::pagestate::split_key(&app.state.pg.key).is_some_and(|(w, _, _)| super::billing::paid_off(app, &w).is_some());
    grid(ui, &CleanTool::SELECTING, on, &mut pick, false);
    ui.add_space(SECTION - GRID_GAP);
    let clone_hint = (on == Some(CleanTool::Clone) && !app.editor.clone_source_set()).then_some("Alt y clic toma el origen");
    if tools::group_label(ui, "Pintar", clone_hint) {
        cmds.extend(app.state.open_group(tools_catalog::PAINTING, in_hand));
    }
    grid(ui, &CleanTool::PAINTING, on, &mut pick, paid_off);
    ui.add_space(SECTION - GRID_GAP);
    if tools::group_label(ui, "Dibujar", None) {
        cmds.extend(app.state.open_group(tools_catalog::DRAWING, in_hand));
    }
    grid(ui, &CleanTool::DRAWING, on, &mut pick, false);
    ui.add_space(SECTION - GRID_GAP);
    if tools::group_label(ui, "Retocar", None) {
        cmds.extend(app.state.open_group(tools_catalog::RETOUCHING, in_hand));
    }
    grid(ui, &CleanTool::RETOUCHING, on, &mut pick, false);
    // (its key pressed before the page's documents are here: taken as soon as they are)
    if !live && let Some(t) = pick.take() {
        app.editor.after_open.clean_tool = Some(t);
    }
    // (Restaurar on a selection acts on it, whatever is in hand)
    let restoring = pick == Some(CleanTool::Restore) && app.editor.has_selection();
    if pick == Some(CleanTool::Restore) {
        crate::telemetry::record(crate::telemetry::Ev::new("flow").s("what", "restore_base"));
    }
    if restoring {
        if let Err(e) = app.editor.restore_selection() {
            app.editor.saved = Some((false, e));
        }
    } else if let Some(t) = pick {
        let want = if on == Some(t) && !pressed { None } else { Some(t) };
        if want.is_some() {
            let exists = super::page::pane_views(app);
            cmds.extend(app.state.work_in_pane("clean", &exists));
        }
        if let Err(e) = app.editor.set_clean_tool(want) {
            app.editor.saved = Some((false, e));
        }
    }
    let on = app.editor.clean_tool.or(app.editor.after_open.clean_tool);
    // ---- the options of the tool in hand: always here, one line, so nothing under it moves
    ui.add_space(GRID_GAP);
    options_line(app, ui, on);
    ui.add_space(SECTION - GRID_GAP);
    // ---- what acts on the selection
    if tools::group_label(ui, "Sobre la selección", None) {
        cmds.extend(app.state.open_group(tools_catalog::ON_SELECTION, Some(Tool::ContentFill)));
    }
    let selection = app.editor.has_selection();
    let lama = app.editor.lama();
    let downloading = matches!(lama, crate::editor::Lama::Downloading(_));
    let ai_busy = app.editor.ai_busy() || app.editor.pending_remove || app.editor.strokes.pending();
    let filling = app.editor.fill_progress();
    let busy = ai_busy || filling.is_some();
    // (the model's download alone is no removal: its own line below says it)
    let removing = app.editor.pending_remove || (ai_busy && !downloading);
    let wait = "Espera a que termine lo que está corriendo";
    let no_sel = |words: &'static str| {
        if busy {
            Some(wait)
        } else if !selection {
            Some(words)
        } else {
            None
        }
    };
    let why_ai = if removing {
        None
    } else if downloading {
        Some("Espera a que Manga LaMa termine de descargarse")
    } else {
        no_sel("Selecciona o pinta lo que quieres quitar")
    };
    let w = ((ui.available_width() - 2.0 * GRID_GAP) / 3.0).floor();
    let (mut do_fill, mut do_ai, mut do_stroke) = (false, false, false);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = GRID_GAP;
        let (fill, ai, stroke) = (Tool::ContentFill, Tool::RemoveAi, Tool::Stroke);
        let kind = if selection { theme::Kind::Primary } else { theme::Kind::Secondary };
        do_fill = Btn::new(kind, fill.short())
            .icon(fill.help().icon)
            .size(Size::Sm)
            .width(w)
            .tip(fill.help().tip)
            .disabled(no_sel("Selecciona lo que quieres rellenar").filter(|_| filling.is_none()))
            .loading(filling.is_some())
            .show(ui)
            .clicked();
        do_ai =
            Btn::secondary(ai.short()).icon(ai.help().icon).size(Size::Sm).width(w).tip(ai.help().tip).disabled(why_ai).loading(removing).show(ui).clicked();
        do_stroke = Btn::secondary(stroke.short())
            .icon(stroke.help().icon)
            .size(Size::Sm)
            .width(w)
            .tip(stroke.help().tip)
            .disabled(no_sel("Selecciona la forma que quieres contornear"))
            .show(ui)
            .clicked();
    });
    let acted = if do_fill {
        app.editor.fill_selection()
    } else if do_ai {
        app.editor.remove_selection()
    } else if do_stroke {
        app.editor.stroke_selection()
    } else {
        Ok(())
    };
    if let Err(e) = acted {
        app.editor.saved = Some((false, e));
    }
    // one line for the three, always its height: what they are doing, why they can't yet, or Contornear's width
    let says_download = downloading && (app.editor.pending_remove || on == Some(CleanTool::RemoveAi));
    ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), OPTIONS_H), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.set_min_height(OPTIONS_H);
        if let Some(f) = filling {
            ui.add_space(2.0);
            ui.label(RichText::new(format!("Rellenando, {:.0} %", f * 100.0)).size(theme::fs_sm()).color(theme::muted()));
            if Btn::quiet("Cancelar").size(Size::Sm).tip("Detener el relleno: la página queda como estaba").show(ui).clicked() {
                app.editor.fill_cancel();
            }
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
        } else if let (true, crate::editor::Lama::Downloading(share)) = (says_download, &lama) {
            let pct = share.map(|f| format!(", {:.0} %", f * 100.0)).unwrap_or_default();
            tools::line(ui, Some(&format!("Descargando Manga LaMa (100 MB, una sola vez){pct}")), theme::muted());
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
        } else if removing {
            let share = app.editor.ai_progress().filter(|p| *p > 0.0).map(|p| format!(", {:.0} %", p * 100.0)).unwrap_or_default();
            ui.add_space(2.0);
            ui.label(RichText::new(format!("Manga LaMa está trabajando en esta PC{share}")).size(theme::fs_sm()).color(theme::muted()));
            if Btn::quiet("Cancelar").size(Size::Sm).tip("Detener Quitar con IA: la página queda como estaba").show(ui).clicked() {
                app.editor.ai_cancel();
            }
        } else if !selection {
            tools::line(ui, Some("Selecciona lo que quieres rellenar, quitar o contornear"), theme::muted());
        } else {
            let mut width = app.editor.stroke_width;
            if tools::slider(ui, "Grosor", &mut width, 1.0..=50.0, " px", "El ancho de la línea de Contornear", false, ui.available_width()) {
                app.editor.stroke_width = width;
            }
        }
    });
    ui.add_space(SECTION - GRID_GAP);
    // ---- the whole page redrawn by an image model, at any time (its window says what and with which model)
    tools::group_label(ui, "Toda la página", None);
    let regen_busy = app.editor.regen.busy();
    let regen_off = crate::pagestate::split_key(&app.state.pg.key).and_then(|(w, _, _)| super::billing::paid_off(app, &w)).map(|_| "Necesita IA de pago");
    if Btn::secondary(if regen_busy { "Regenerando con IA" } else { "Regenerar con IA" })
        .icon("sparkles")
        .size(Size::Sm)
        .width(ui.available_width())
        .tip("Una IA vuelve a dibujar la página entera: quita textos y SFX, o los traduce, con el modelo que elijas")
        .disabled(if live { regen_off } else { Some("Espera a que abra la página") })
        .loading(regen_busy)
        .show(ui)
        .clicked()
    {
        app.editor.regen.show();
    }
    ui.add_space(SECTION - GRID_GAP);
    // ---- undo and redo (what's done goes to the server by itself), the colours at its other end
    ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), LINE), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = GAP;
        undo_redo(app, ui);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            colors(app, ui);
        });
    });
    // (what the last removal said)
    match &app.editor.saved {
        Some((ok, text)) => tools::line(ui, Some(text), if *ok { theme::muted() } else { theme::err() }),
        _ => tools::line(ui, None, theme::muted()),
    }
    ui.spacing_mut().item_spacing.y = spacing;
    ui.spacing_mut().interact_size.y = row_h;
    cmds
}

/// A grid of two columns of tools; one left alone takes the whole row (Buscar texto con IA's long name fits there).
fn grid(ui: &mut egui::Ui, list: &[CleanTool], on: Option<CleanTool>, pick: &mut Option<CleanTool>, paid_off: bool) {
    let half = ((ui.available_width() - GRID_GAP) / 2.0).floor();
    for pair in list.chunks(2) {
        let w = if pair.len() == 1 { half * 2.0 + GRID_GAP } else { half };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = GRID_GAP;
            for t in pair {
                // (a paid one greyed when it can't be paid; still picked, to read why under it)
                if tools::cell(ui, Tool::of_clean(*t), on == Some(*t), w, paid_off && *t == CleanTool::GenFill) {
                    *pick = Some(*t);
                }
            }
        });
    }
}

/// The options of the tool in hand, in the same line whichever it is.
fn options_line(app: &mut CapikomaApp, ui: &mut egui::Ui, on: Option<CleanTool>) {
    ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), OPTIONS_H), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.set_min_height(OPTIONS_H);
        ui.spacing_mut().item_spacing.x = GRID_GAP;
        let half = ((ui.available_width() - GRID_GAP) / 2.0).floor();
        match on {
            Some(CleanTool::Wand) => {
                let mut tol = app.editor.wand_tolerance;
                if tools::slider(ui, "Tolerancia", &mut tol, 0.0..=255.0, "", "Cuánto puede cambiar el color de la zona", false, half + 40.0) {
                    app.editor.wand_tolerance = tol;
                }
                ui.checkbox(&mut app.editor.wand_contiguous, RichText::new("Contiguo").size(theme::fs_sm())).on_hover_text("Solo lo que está unido a tu clic");
            }
            Some(CleanTool::Blur | CleanTool::Smudge) => {
                let (mut size, mut strength) = (app.editor.brush_size(), app.editor.strength());
                if tools::slider(ui, "Tamaño", &mut size, 1.0..=300.0, " px", "También con [ y ]", true, half) {
                    app.editor.set_brush_size(size);
                }
                if tools::slider(ui, "Fuerza", &mut strength, 1.0..=100.0, " %", "Cuánto cambia cada pasada", false, half) {
                    app.editor.set_strength(strength);
                }
            }
            Some(CleanTool::Line) => {
                let mut w = app.editor.line_weight();
                if tools::slider(ui, "Grosor", &mut w, 1.0..=100.0, " px", "El ancho de la línea, con el color de frente", true, half) {
                    app.editor.set_line_weight(w);
                }
                tools::line(ui, Some("Mayús la endereza"), theme::muted());
            }
            Some(CleanTool::Rect) => tools::line(ui, Some("Arrastra: lleno con el color de frente. Mayús, cuadrado"), theme::muted()),
            Some(CleanTool::Bucket) => tools::line(ui, Some("Clic en la zona: se llena con el color de frente"), theme::muted()),
            Some(CleanTool::Gradient) => tools::line(ui, Some("Arrastra: del color de frente al de fondo"), theme::muted()),
            Some(CleanTool::Patch) => tools::line(ui, Some("Rodea lo que tapas y arrástralo a una parte limpia"), theme::muted()),
            Some(CleanTool::PolyLasso) => tools::line(ui, Some("Clic en cada esquina; doble clic la cierra"), theme::muted()),
            Some(CleanTool::Quick) => {
                let mut size = app.editor.brush_size();
                if tools::slider(ui, "Tamaño", &mut size, 1.0..=300.0, " px", "También con [ y ]", true, half) {
                    app.editor.set_brush_size(size);
                }
                tools::line(ui, Some("Mayús añade, Alt quita"), theme::muted());
            }
            Some(t) if t.sized() => {
                let (mut size, mut hard) = (app.editor.brush_size(), app.editor.brush_hardness() * 100.0);
                if tools::slider(ui, "Tamaño", &mut size, 1.0..=300.0, " px", "También con [ y ]", true, half) {
                    app.editor.set_brush_size(size);
                }
                if tools::slider(ui, "Dureza", &mut hard, 0.0..=100.0, " %", "Lo definido que es el borde del trazo", false, half) {
                    app.editor.set_brush_hardness(hard / 100.0);
                }
            }
            Some(CleanTool::Eyedropper) => tools::line(ui, Some("Haz clic en la página: su color pasa a ser el de frente"), theme::muted()),
            Some(CleanTool::GenFill) => match crate::pagestate::split_key(&app.state.pg.key).and_then(|(w, _, _)| super::billing::paid_off(app, &w)) {
                // (it's paid: why it can't be used, in sight, before a square is drawn)
                Some(o) => super::billing::paid_off_line(&mut app.state, ui, &o),
                None => tools::line(
                    ui,
                    Some(if app.editor.genfill.zone.is_none() {
                        "Arrastra una zona sobre la página, de cualquier forma"
                    } else {
                        "Se mueve arrastrándolo y cambia de tamaño por sus esquinas"
                    }),
                    theme::muted(),
                ),
            },
            Some(CleanTool::TextPieces) => {
                let said = if app.editor.open.is_some() { app.editor.find_text_pieces() } else { None };
                tools::line(
                    ui,
                    Some(said.as_deref().unwrap_or("Abajo en la página eliges cómo limpiar cada pieza. Clic derecho en un bloque: sus opciones")),
                    theme::muted(),
                );
            }
            Some(_) => tools::line(ui, Some("Mayús añade, Alt quita, Ctrl+D deselecciona"), theme::muted()),
            None => tools::line(ui, Some("Elige una herramienta"), theme::muted()),
        }
    });
}

fn undo_redo(app: &mut CapikomaApp, ui: &mut egui::Ui) {
    match theme::group_of(ui, &[(Seg::Icon("undo-2"), "Deshacer (Ctrl+Z)", false), (Seg::Icon("redo-2"), "Rehacer (Ctrl+Y)", false)], SEG_H) {
        Some(0) => {
            app.editor.undo(false);
        }
        Some(1) => {
            app.editor.undo(true);
        }
        _ => {}
    }
}

/// The current colours, from the right: X and D as two small buttons, then frente over fondo, each a click from its picker.
fn colors(app: &mut CapikomaApp, ui: &mut egui::Ui) {
    let (fg, bg) = app.editor.colors();
    if Btn::icon_only("rotate-ccw", "Restablecer a negro y blanco (D)").size(Size::Sm).show(ui).clicked() {
        app.editor.default_colors();
    }
    if Btn::icon_only("arrow-left-right", "Intercambiar frente y fondo (X)").size(Size::Sm).show(ui).clicked() {
        app.editor.swap_colors();
    }
    ui.add_space(6.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(28.0, 22.0), egui::Sense::hover());
    let back = egui::Rect::from_min_size(rect.min + Vec2::new(11.0, 6.0), Vec2::splat(15.0));
    let front = egui::Rect::from_min_size(rect.min + Vec2::new(0.0, 1.0), Vec2::splat(15.0));
    let square = |ui: &mut egui::Ui, r: egui::Rect, c: [u8; 3], name: &str, which: &'static str| {
        let resp = ui.interact(r, egui::Id::unique(("swatch", which)), egui::Sense::click());
        ui.painter().rect(r, egui::CornerRadius::same(3), Color32::from_rgb(c[0], c[1], c[2]), Stroke::new(1.0, theme::line2()), egui::StrokeKind::Outside);
        theme::ring(ui, &resp);
        let label = name.to_owned();
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
        let hex = format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2]);
        resp.on_hover_text(format!("{name}, {hex}: clic para elegirlo")).on_hover_cursor(egui::CursorIcon::PointingHand)
    };
    // (frente is drawn last, over fondo)
    let b = square(ui, back, bg, "Color de fondo", "background");
    let f = square(ui, front, fg, "Color de frente", "foreground");
    picker(app, &f, "foreground", fg);
    picker(app, &b, "background", bg);
}

/// A swatch's colour picker.
fn picker(app: &mut CapikomaApp, swatch: &egui::Response, which: &str, now: [u8; 3]) {
    let (recent, work) = super::type_panel::color_lists(app);
    let keys = !app.editor.writing();
    let out = super::color::popup(swatch, super::color::Ask { which, now, none: None, fill: None, recent: &recent, work: &work, keys });
    if let Some(c) = out.color {
        app.editor.set_color(which, c);
    }
    if let Some(c) = out.settled {
        super::type_panel::color_settled(app, c);
    }
}

/// The Textos' tools in one row: Seleccionar and Texto, with their history, undo and redo, and one i for them all.
pub(super) fn text_tools(app: &mut CapikomaApp, ui: &mut egui::Ui, lang: &str) -> Vec<Cmd> {
    let mut cmds = vec![];
    let live = app.editor.open.is_some();
    if live {
        app.editor.sync_text_tool(lang);
    }
    app.editor.new_text_tag = super::type_panel::lit_tag(app);
    let on = app.editor.text_tool().or(app.editor.after_open.text_tool);
    let armed = app.editor.paste.is_some();
    let mut pick: Option<(TextTool, bool)> = None;
    if tools::key_pressed(app, ui, "V") {
        pick = Some((TextTool::Select, true));
    }
    if tools::key_pressed(app, ui, "T") {
        pick = Some((TextTool::Type, true));
    }
    if tools::key_pressed(app, ui, "B") {
        pick = Some((TextTool::Find, true));
    }
    ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), super::type_panel::ROW_H + 2.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let items = [
            (
                Seg::Text("Seleccionar"),
                "Seleccionar (V): elige un texto, arrástralo, gíralo y cambia su caja, su elipse o su contorno con sus asas",
                on == Some(TextTool::Select) && !armed,
            ),
            (
                Seg::Text("Texto"),
                "Texto (T): clic en un texto para escribir en él, o donde no hay ninguno para uno nuevo",
                on == Some(TextTool::Type) && !armed,
            ),
            (
                Seg::Icon("search"),
                "Buscar fuente (B): clic en la base toma 256 x 256 alrededor, arrastrar toma ese rectángulo. Da cinco fuentes parecidas, sin IA",
                on == Some(TextTool::Find) && !armed,
            ),
        ];
        match theme::group_of(ui, &items, SEG_H) {
            Some(0) => pick = Some((TextTool::Select, false)),
            Some(1) => pick = Some((TextTool::Type, false)),
            Some(2) => pick = Some((TextTool::Find, false)),
            _ => {}
        }
        // (undo, redo and the i at the row's end, still in reading order)
        ui.add_space((super::type_panel::end_room(ui, "tools") - 4.0).max(0.0));
        let end = ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            match super::type_panel::icons_group(ui, &[("undo-2", "Deshacer (Ctrl+Z)", false), ("redo-2", "Rehacer (Ctrl+Y)", false)]) {
                Some(0) => {
                    app.editor.undo(false);
                }
                Some(1) => {
                    app.editor.undo(true);
                }
                _ => {}
            }
            if Btn::icon_only("info", "Ayuda: Herramientas de texto").size(Size::Sm).show(ui).clicked() {
                cmds.extend(app.state.open_help(Tool::TextTools));
            }
        });
        super::type_panel::end_keep(ui, "tools", end.response.rect.width());
    });
    // (its key pressed before the page's documents are here: taken as soon as they are)
    if !live && let Some((t, _)) = pick.take() {
        app.editor.after_open.text_tool = Some(t);
    }
    if let Some((t, pressed)) = pick {
        app.editor.paste = None;
        let want = if on == Some(t) && !pressed { None } else { Some(t) };
        if want.is_some() {
            let exists = super::page::pane_views(app);
            cmds.extend(app.state.work_in_pane(lang, &exists));
        }
        if let Err(e) = app.editor.set_text_tool(want, lang) {
            app.state.toast(e, true);
        }
    }
    cmds
}

/// Letrear en tu PC, asked: the raw's places first (read now when this page has none kept), then the guion's entries
/// queued, each to its place, for the editor to set one a frame.
fn letter_local(app: &mut CapikomaApp, ui: &mut egui::Ui, sp: &guion::Spans, tags: &[crate::api::Tag], lang: &str) -> Vec<Cmd> {
    letter_local_said(app, ui);
    if app.editor.letter_wait.as_deref() != Some(lang) {
        return vec![];
    }
    let server = app.client.base().to_string();
    let key = app.state.page_key().unwrap_or_default();
    app.editor.raw.show(&server, &key);
    let items: Vec<(u64, [f64; 4], bool)> = app.state.pg.guion.items.iter().filter_map(|i| Some((i.n, i.bx?, i.kind == "sfx"))).collect();
    app.editor.raw.poll(&server, &items);
    if app.editor.raw.running() {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
        return vec![];
    }
    if app.editor.raw.places.is_empty() {
        // (no places kept: the raw read once for them; a reading that found nothing or failed ends the wait)
        #[cfg(not(target_arch = "wasm32"))]
        if app.editor.raw.said.is_none() {
            app.editor.raw.places_only = true;
            app.editor.read_raw(ui.ctx());
            if app.editor.raw.running() {
                return vec![];
            }
        }
        let why = app.editor.raw.said.take().map_or("No se pudo leer el raw".to_string(), |(_, w)| w);
        app.editor.letter_wait = None;
        app.editor.local_letter_said = Some((key, true, format!("{why}: sin los textos del raw no se sabe dónde va cada entrada")));
        return vec![];
    }
    // (how this language does its sound effects, by the work's rules: read once, a few seconds at most)
    let work = crate::pagestate::split_key(&key).map(|(p, _, _)| p).unwrap_or_default();
    if !app.editor.work_rules.contains_key(&work) {
        let asked = app.editor.rules_asked.as_ref().is_some_and(|(w, _, _)| *w == work);
        if !asked {
            let (tx, rx) = std::sync::mpsc::channel();
            let (c, w, ctx) = (app.client.clone(), work.clone(), ui.ctx().clone());
            crate::platform::spawn(async move {
                let _ = tx.send(c.rules(&w).await.ok());
                ctx.request_repaint();
            });
            app.editor.rules_asked = Some((work.clone(), std::time::Instant::now(), rx));
            return vec![];
        }
        let (got, late) = match app.editor.rules_asked.as_ref() {
            Some((_, since, rx)) => (rx.try_recv().ok(), since.elapsed().as_secs_f32() > 6.0),
            None => (None, true),
        };
        match got {
            Some(v) => {
                app.editor.work_rules.insert(work.clone(), v.unwrap_or(serde_json::Value::Null));
                app.editor.rules_asked = None;
            }
            None if late => app.editor.rules_asked = None,
            None => {
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
                return vec![];
            }
        }
    }
    // (the library's manifest and the tags' fonts on their way first, a few seconds at most: a tag's font the page doesn't
    // know yet would be lettered in the default one)
    {
        let client = app.client.clone();
        app.editor.panel.want_fonts(&client, ui.ctx(), &work);
        for t in tags.iter().filter(|t| !t.font.is_empty()) {
            app.editor.panel.fetch_font(&client, ui.ctx(), t.font.trim_start_matches("fonts/"));
        }
        let since = *app.editor.fonts_since.get_or_insert_with(std::time::Instant::now);
        if app.editor.panel.lib.ready().is_none() && since.elapsed().as_secs_f32() < 8.0 {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
            return vec![];
        }
        app.editor.fonts_since = None;
    }
    let sfx = app.editor.work_rules.get(&work).map_or(crate::rules::SfxMode::Full, |v| crate::rules::sfx_mode(v, lang));
    let note_tag = ["NOTA", "TEXTO"].iter().find_map(|n| tags.iter().find(|t| t.name.eq_ignore_ascii_case(n))).cloned();
    app.editor.letter_wait = None;
    let g = &app.state.pg.guion;
    let places = app.editor.raw.places.clone();
    let entries: Vec<usize> = (0..sp.entries.len()).filter(|&k| !sp.entries[k].text.trim().is_empty()).collect();
    // (a «[?]» is a text the reading couldn't make out: the person's to write, its place kept in the count)
    let unread = |k: usize| sp.entries[k].text.trim() == crate::rawscript::UNREAD;
    let queue: std::collections::VecDeque<_> = entries
        .iter()
        .zip(&places)
        .filter(|(k, _)| !unread(**k))
        .map(|(&k, r)| {
            let e = &sp.entries[k];
            let server = g.server(sp, k);
            let p = crate::editor::Paste {
                text: e.text.trim().to_string(),
                lang: lang.to_string(),
                tag: tags.iter().find(|t| t.name.eq_ignore_ascii_case(&e.tag_name)).cloned(),
                item: server.and_then(|x| x.n),
                entry: server.map(|x| x.id.clone()).filter(|id| !id.is_empty()),
                index: Some(k),
                size: None,
                room: None,
                font: None,
                color: None,
                tilt: 0.0,
                outline: None,
                pitch: None,
                fill: false,
                balloon: None,
                oval: false,
            };
            (p, r.clone(), e.tag_name.eq_ignore_ascii_case(crate::rawscript::SFX))
        })
        // (a sound drawn in pieces, «SHU … NK»: its translation shared out, each part lettered at its piece)
        .flat_map(|(p, r, sound)| {
            if !sound || r.pieces.len() < 2 || p.text == crate::rawscript::UNREAD {
                return vec![(p, r, sound)];
            }
            let counts: Vec<usize> = r.pieces.iter().map(|(_, n)| *n).collect();
            // (read as nonsense: every piece left as drawn, none lettered half right)
            let parts = if crate::rawscript::garbled(&p.text) { vec![p.text.clone(); counts.len()] } else { crate::rawscript::split_sound(&p.text, &counts) };
            r.pieces
                .iter()
                .zip(parts)
                .enumerate()
                .map(|(i, ((rect, _), part))| {
                    let mut q = p.clone();
                    q.text = part;
                    if i > 0 {
                        q.entry = None;
                        q.item = None;
                    }
                    (q, crate::rawscript::Spot { rect: *rect, pieces: vec![], ..r.clone() }, sound)
                })
                .collect()
        })
        .collect();
    let exists = super::page::pane_views(app);
    let cmds = app.state.work_in_pane(lang, &exists);
    app.editor.show(lang);
    let _ = app.editor.set_text_tool(None, lang);
    app.editor.paste = None;
    crate::telemetry::record(crate::telemetry::Ev::new("flow").s("what", "letter_local"));
    // (each sound's font: Buscar fuente on the raw's letters, the library's nearest; no AI, nothing paid)
    let fonts = if sfx == crate::rules::SfxMode::Full { sounds_fonts(app, &queue, ui.ctx()) } else { None };
    app.editor.local_letter = Some(crate::editor::LocalLetter {
        of: queue.len(),
        queue,
        since: std::time::Instant::now(),
        loose: 0,
        failed: 0,
        uneven: (entries.len() != places.len()).then_some((entries.len(), places.len())),
        fonts,
        others: places.iter().map(|p| p.rect).collect(),
        sfx,
        note_tag,
        raw: None,
    });
    cmds
}

/// Buscar fuente asked for each sound of `queue`, off the frame: its answers come as (the queue's index, the nearest
/// family); None when there is no sound.
fn sounds_fonts(
    app: &CapikomaApp,
    queue: &std::collections::VecDeque<(crate::editor::Paste, crate::rawscript::Spot, bool)>,
    ctx: &egui::Context,
) -> Option<(crate::editor::SoundFonts, usize)> {
    let (sw, sh) = app.editor.page_size()?;
    let (p, ch, pg) = crate::pagestate::split_key(&app.state.pg.key)?;
    let sounds: Vec<(usize, [f64; 4], String)> = queue
        .iter()
        .enumerate()
        .filter(|(_, e)| e.2)
        .map(|(k, (paste, spot, _))| {
            let r = spot.rect.map(f64::from);
            (k, [r[0] / f64::from(sw), r[1] / f64::from(sh), (r[2] - r[0]) / f64::from(sw), (r[3] - r[1]) / f64::from(sh)], paste.text.clone())
        })
        .collect();
    if sounds.is_empty() {
        return None;
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let n = sounds.len();
    // (a font the page has as it is; one from the library comes with its file, loaded into the page before the paste)
    let have: std::collections::HashSet<String> = app.editor.open.as_ref().map(|o| o.families.values().map(|f| crate::fonts::key(f)).collect()).unwrap_or_default();
    // (among the library's sound fonts only, its onomatopoeia folders: the nearest of those is always a sound's font, where
    // the nearest of all can be a script, and none near enough left the tag's one font for every sound)
    let sound_families: Vec<String> = app
        .editor
        .panel
        .lib
        .ready()
        .map(|l| {
            let mut f: Vec<String> = l
                .families
                .iter()
                .filter(|(file, _)| file.starts_with("ONOMATOPEYAS/") || file.starts_with("5. Onomatopeyas/"))
                .map(|(_, fam)| fam.clone())
                .collect();
            f.sort();
            f.dedup();
            f
        })
        .unwrap_or_default();
    for (k, frac, words) in sounds {
        let (c, tx, ctx, p, ch, pg, have, sound_families) = (app.client.clone(), tx.clone(), ctx.clone(), p.clone(), ch.clone(), pg.clone(), have.clone(), sound_families.clone());
        crate::platform::spawn(async move {
            let mut body = serde_json::json!({"view": "raw", "frac": frac, "k": 1, "skip": 0, "words": words, "prefer": [], "plain": false});
            if !sound_families.is_empty() {
                body["families"] = serde_json::json!(sound_families);
            }
            // (only a close match: «Parecida» or better; a far one is worse than the tag's own font)
            let family = c
                .font_find(&p, &ch, &pg, &body)
                .await
                .ok()
                .and_then(|a| a.options.into_iter().next())
                .filter(|o| o.distance < if sound_families.is_empty() { 1.4 } else { 6.0 });
            let found = match family {
                Some(o) if have.contains(&crate::fonts::key(&o.family)) => Some((o.family, None)),
                Some(o) => match o.file.clone() {
                    Some(file) => {
                        let file = file.trim_start_matches("fonts/").to_string();
                        let name = crate::fonts::cache_name(&format!("fonts/{file}"));
                        let bytes = match crate::platform::font_get(&name) {
                            Some(b) => Some(b),
                            None => c.bytes(&c.font_url(&file)).await.ok().inspect(|b| crate::platform::font_put(&name, b)),
                        };
                        bytes.map(|b| (o.family, Some((file, b))))
                    }
                    None => None,
                },
                None => None,
            };
            let _ = tx.send((k, found));
            ctx.request_repaint();
        });
    }
    Some((rx, n))
}

/// What Letrear en tu PC does or did on this page, in a quiet line.
fn letter_local_said(app: &mut CapikomaApp, ui: &mut egui::Ui) {
    let key = app.state.page_key().unwrap_or_default();
    let line = if let Some(l) = &app.editor.local_letter {
        Some((false, format!("Letreando en tu PC: {} de {}", l.of - l.queue.len() + 1, l.of)))
    } else if app.editor.letter_wait.is_some() {
        Some((false, "Leyendo el raw en tu PC para saber dónde va cada texto".to_string()))
    } else {
        app.editor.local_letter_said.as_ref().filter(|(k, _, _)| *k == key).map(|(_, bad, w)| (*bad, w.clone()))
    };
    if let Some((bad, words)) = line {
        ui.add(egui::Label::new(RichText::new(words).size(theme::fs_xs()).color(if bad { theme::err() } else { theme::muted() })).wrap());
    }
}

/// The Texto en globo of entry `k`: its words, or only those selected in it.
pub(super) fn arm_entry(app: &mut CapikomaApp, sp: &guion::Spans, tags: &[crate::api::Tag], k: usize, sel: Option<std::ops::Range<usize>>) -> Vec<Cmd> {
    let g = &app.state.pg.guion;
    let e = &sp.entries[k];
    let words = sel
        .filter(|r| r.start >= e.text_start && r.end <= e.end && r.start < r.end)
        .and_then(|r| g.text.get(r))
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty());
    let tag = tags.iter().find(|t| t.name.eq_ignore_ascii_case(&e.tag_name)).cloned();
    let server = g.server(sp, k);
    let p = crate::editor::Paste {
        text: words.unwrap_or_else(|| e.text.clone()),
        lang: g.lang.clone(),
        tag,
        item: server.and_then(|x| x.n),
        entry: server.map(|x| x.id.clone()).filter(|id| !id.is_empty()),
        index: Some(k),
        size: None,
        room: None,
        font: None,
        color: None,
        tilt: 0.0,
        outline: None,
        pitch: None,
        fill: false,
        balloon: None,
        oval: false,
    };
    let lang = p.lang.clone();
    let exists = super::page::pane_views(app);
    let cmds = app.state.work_in_pane(&lang, &exists);
    app.editor.show(&lang);
    let _ = app.editor.set_text_tool(None, &lang);
    app.editor.paste = Some(p);
    app.editor.link_arm = None;
    cmds
}

/// The page's texts drawn without their font (fonts.rs): a few quiet words, which layer and which font on hover.
fn fonts_note(app: &CapikomaApp, ui: &mut egui::Ui) {
    let Some(o) = app.editor.open.as_ref().filter(|o| o.key == app.state.pg.key) else { return };
    let Some(line) = crate::fonts::missing_line(&o.missing) else { return };
    let mut tip: Vec<String> = o.missing.iter().map(|m| format!("{}: {}", m.layer, m.fonts.join(", "))).collect();
    for (f, why) in &o.fonts_failed {
        tip.push(if f.is_empty() { format!("Las fuentes de la obra no se pudieron leer: {why}") } else { format!("{f} no se pudo descargar: {why}") });
    }
    ui.scope(|ui| {
        ui.set_max_width((ui.available_width() - 34.0).max(0.0));
        ui.add(egui::Label::new(RichText::new(line).size(theme::fs_xs()).color(theme::stale())).truncate()).on_hover_text(tip.join("\n"));
    });
}

/// The jobs of this page on this step (Revisión: all of them): what runs and waits, and the last one if it failed (what
/// ended well leaves by itself),
/// with Cancelar and Reintentar.
fn jobs(app: &mut CapikomaApp, ui: &mut egui::Ui, s: &Step, titled: bool) -> Vec<Cmd> {
    let mut cmds = vec![];
    let (b, l) = app.state.langs();
    let list: Vec<crate::api::Job> = app
        .state
        .pg
        .page_jobs()
        .into_iter()
        .filter(|j| !pagestate::quiet_save(j))
        .filter(|j| j.active() || j.state == JobState::Failed)
        .filter(|j| s.id == "review" || pagestate::job_steps(j, &b, &l).contains(&s.id))
        .take(4)
        .cloned()
        .collect();
    if list.is_empty() {
        return cmds;
    }
    if titled {
        title(ui, "history", "Trabajos");
    }
    let now = now_ms();
    for (i, j) in list.iter().enumerate() {
        let up = j.is_upscale().then(|| super::jobs::upscale_row(&app.state, j));
        ui.horizontal(|ui| {
            let (ic, tint) = match j.state {
                _ if up.as_ref().is_some_and(|u| !u.moving) => ("clock", theme::muted()),
                _ if up.is_some() => (theme::AT_WORK, theme::text()),
                JobState::Running => (theme::AT_WORK, theme::text()),
                JobState::Queued => ("clock", theme::muted()),
                JobState::Done => ("circle-check", theme::ok()),
                JobState::Failed => ("triangle-alert", theme::err()),
                JobState::Canceled => ("x", theme::muted()),
            };
            theme::state_icon(ui, ic, 15.0, tint);
            match &up {
                Some(u) => {
                    ui.add(egui::Label::new(RichText::new(&u.title).size(theme::fs_sm())).truncate());
                }
                None => {
                    ui.label(RichText::new(j.what()).size(theme::fs_sm()));
                    let when = if j.ended > 0 { format!("  {}", ago_es(j.ended, now)) } else { String::new() };
                    ui.label(RichText::new(format!("{}{when}", pagestate::job_state_es(j))).size(theme::fs_sm()).color(theme::muted()));
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let busy = app.state.pg.acting.as_deref() == Some(&format!("job:{}", j.id));
                if j.active() && Btn::quiet("Cancelar").size(Size::Sm).tip("Detener este trabajo").loading(busy).show(ui).clicked() {
                    cmds.extend(app.state.job_action(j.id, "cancel"));
                }
                if i == 0
                    && j.state == JobState::Failed
                    && Btn::secondary("Reintentar").icon("refresh-cw").size(Size::Sm).tip("Volver a correr el mismo trabajo").loading(busy).show(ui).clicked()
                {
                    cmds.extend(app.state.job_action(j.id, "retry"));
                }
            });
        });
        if let Some(u) = &up {
            super::jobs::upscale_lines(ui, j.id, u);
        }
        if j.state == JobState::Failed
            && i == 0
            && let Some(e) = &j.error
        {
            ui.add(
                egui::Label::new(
                    RichText::new(wording::job_error_es(e).unwrap_or_else(|| wording::JOB_FAILED.into())).size(theme::fs_xs()).color(theme::muted()),
                )
                .wrap(),
            );
        }
    }
    cmds
}

/// The step's AI actions that need no canvas, as rows: Capikoma's paid AI, only when the server has it on (as in the web).
fn ai_actions(app: &mut CapikomaApp, ui: &mut egui::Ui, s: &Step, done: bool, titled: bool) -> Vec<Cmd> {
    let mut cmds = vec![];
    let paid = app.state.pg.paid_ai == Some(true);
    let running = app.state.step_state(s).running;
    let acting = app.state.pg.acting.clone().unwrap_or_default();
    let busy = running || acting.starts_with("ai:");
    let open = app.state.pg.data.ready().map(|d| d.notes.iter().filter(|n| n.status == NoteStatus::Open).count()).unwrap_or(0);
    let mut items: Vec<(&str, Tool)> = match s.id.as_str() {
        "texts" if paid && done => vec![("retype", Tool::Rewrite), ("check", Tool::CheckAi)],
        "texts" if paid => vec![("retype", Tool::Write)],
        _ if paid && s.id.starts_with("tr:") && done => vec![("translate", Tool::Retranslate), ("check", Tool::CheckAi)],
        _ if paid && s.id.starts_with("tr:") => vec![("translate", Tool::Translate)],
        "review" if paid => vec![("ai_review", Tool::ReviewDeep), ("ai_fix", Tool::ApplyFixes)],
        _ => vec![],
    };
    // (Hacer todo: the whole page at once, first in every step)
    if paid {
        items.insert(0, ("auto", Tool::DoAll));
    }
    if items.is_empty() {
        return cmds;
    }
    if titled {
        title(ui, "wand-sparkles", "Con IA");
        ui.add_space(4.0);
    }
    let spacing = std::mem::replace(&mut ui.spacing_mut().item_spacing.y, GRID_GAP);
    let wait = "Espera a que termine lo que este paso tiene corriendo";
    // (no permission to spend or no balance: every one grey, the reason once under them, Recargar beside it)
    // (every action here reads or writes with Claude: off, said, while its key is refused)
    let off = crate::pagestate::split_key(&app.state.pg.key).and_then(|(w, _, _)| super::billing::claude_off(app, &w));
    let mut line: Option<String> = None;
    for (what, tool) in items {
        let fix_label = format!("{} ({open})", tool.help().name);
        let why_not = match what {
            _ if off.is_some() => off.as_ref().map(|o| o.why.as_str()),
            _ if busy => Some(wait),
            "ai_fix" if open == 0 => Some("No hay comentarios abiertos que corregir"),
            _ => None,
        };
        let mut row = Row::action(tool).disabled(why_not).loading(acting == format!("ai:{what}") || acting == what);
        if what == "ai_fix" && open > 0 {
            row = row.label(&fix_label);
        }
        let out = row.show(ui);
        if out.help {
            cmds.extend(app.state.open_help(tool));
        } else if out.picked {
            cmds.extend(if what == "auto" { app.state.do_all() } else { app.state.ai(what) });
        }
        if line.is_none() {
            line = why_not.map(str::to_string);
        }
    }
    match &off {
        Some(o) => super::billing::paid_off_line(&mut app.state, ui, o),
        None => tools::line(ui, line.as_deref(), theme::muted()),
    }
    ui.spacing_mut().item_spacing.y = spacing;
    cmds
}

/// The guion of the step's language, taking all the height left: one editor that is also the list of entries, each tag
/// in its tag's font and colour in a column of its own, the words of each entry aligned after it, placed entries muted,
/// notes dimmed; saved as it is typed. Beside each entry's first line, in a column of their own that follows its scroll,
/// Copiar and Texto en globo. Under it, the caret's entry and its item; then Con IA, Comentarios and Trabajos folded in
/// one thin line.
pub(super) fn guion_editor(app: &mut CapikomaApp, ui: &mut egui::Ui, s: &Step, zone: f32, folded: bool) -> Vec<Cmd> {
    let mut cmds = vec![];
    if !app.state.pg.guion.loaded {
        if app.state.pg.guion.err.is_empty() {
            ui.add(egui::Spinner::new().size(16.0).color(theme::muted()));
        } else {
            muted(ui, &app.state.pg.guion.err);
            if Btn::secondary("Reintentar").icon("refresh-cw").tip("Leer el guion otra vez").show(ui).clicked() {
                app.state.pg.guion.lang.clear();
            }
        }
        return cmds;
    }
    let tags = app.state.pg.tags().to_vec();
    let previews = app.state.prefs.guion_fonts;
    let ctx = ui.ctx().clone();
    // (off: not asked for, so the work's fonts aren't even loaded for the guion)
    let families: Vec<Option<FontFamily>> = tags.iter().map(|t| if previews { app.fonts.family(&app.client, &ctx, &t.font) } else { None }).collect();
    // ---- the label line: where the later tabs go; what it has; the fonts' toggle
    let (n_entries, n_placed) = {
        let g = &app.state.pg.guion;
        let sp = g.spans(&tags);
        (sp.entries.len(), g.placed(&sp).into_iter().filter(|p| *p).count())
    };
    let mut toggled = false;
    let mut fold = false;
    ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), 26.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let lang = s.lang.as_deref().unwrap_or_default();
        // (the guion folds: the card above says the entry in progress)
        let tip = if folded { "Abrir el guion" } else { "Plegar el guion: la tarjeta de arriba sigue con la entrada en curso" };
        fold = Btn::icon_only(if folded { "chevron-right" } else { "chevron-down" }, tip).size(Size::Sm).show(ui).clicked();
        // (one place while it opens: the page's data; then its documents)
        let n_texts =
            if app.editor.open.is_some() { app.editor.texts_in(lang) } else { app.state.pg.data.ready().map_or(0, |d| d.count(&format!("lang_{lang}"))) };
        // (what the line holds, by the room the icons at its end took last frame: those always, then Enlazar en orden, the
        // count, the fonts' toggle and the fonts' note in what's left; nothing past the panel's edge at any width)
        let gap = ui.spacing().item_spacing.x;
        let (with_toggle, without) = {
            let ends = |salt: &str| -> Option<f32> { ui.ctx().data(|d| d.get_temp(ui.scope_id().with(("row-end", salt)))) };
            let with_toggle = ends("guion-3").unwrap_or(super::guion_link::END_W);
            (with_toggle, ends("guion-2").unwrap_or(with_toggle - 30.0))
        };
        // (the switch itself gives way first: its words shorten so the icons, and Enlazar en orden's, stay in the panel)
        let offered = n_entries > 0 && !app.editor.panel.list && super::guion_link::in_order_offered(app, &tags, lang);
        let in_order = if offered { super::guion_link::IN_ORDER_ICON_W + gap } else { 0.0 };
        let list = super::type_panel::switch(app, ui, lang, n_texts, ui.available_width() - with_toggle - gap - in_order);
        let mut room = ui.available_width() - without - gap;
        if n_entries > 0 && !list {
            let offered = offered && super::guion_link::in_order_offered(app, &tags, lang);
            // (its words when they fit beside the rest, else its icon)
            let compact = room < super::guion_link::IN_ORDER_W + gap;
            if offered {
                room -= if compact { super::guion_link::IN_ORDER_ICON_W } else { super::guion_link::IN_ORDER_W } + gap;
            }
            let count = format!("{n_placed} de {n_entries} en la página");
            let count_w = ui.fonts_mut(|f| f.layout_no_wrap(count.clone(), egui::FontId::proportional(theme::fs_xs()), theme::muted()).size().x);
            if room >= count_w + gap {
                room -= count_w + gap;
                ui.label(RichText::new(count).size(theme::fs_xs()).color(theme::muted())).on_hover_text(format!(
                    "{}, {}",
                    plural(n_entries, "entrada", "entradas"),
                    plural(n_placed, "colocada", "colocadas")
                ));
            }
            if offered {
                cmds.extend(super::guion_link::in_order_button(app, ui, &tags, lang, n_placed, n_entries, compact));
            }
        }
        // (the fonts' toggle when there's room for it beside the rest)
        let toggle_fits = room >= with_toggle - without;
        if toggle_fits {
            room -= with_toggle - without;
        }
        if room > 40.0 {
            ui.scope(|ui| {
                ui.set_max_width(room);
                fonts_note(app, ui);
            });
        }
        let salt = if toggle_fits { "guion-3" } else { "guion-2" };
        ui.add_space((super::type_panel::end_room(ui, salt) - ui.spacing().item_spacing.x).max(0.0));
        let end = ui.horizontal(|ui| {
            if toggle_fits {
                let tip = if previews {
                    "Ver etiquetas y fuentes con la fuente de la app (si una fuente pesada va lenta)"
                } else {
                    "Ver etiquetas y fuentes con su fuente"
                };
                toggled = Btn::icon_only("type", tip).size(Size::Sm).tint(if previews { theme::accent() } else { theme::muted() }).show(ui).clicked();
            }
            cmds.extend(super::translate::button(app, ui));
            let off = super::replica::why_off(app, lang);
            if Btn::icon_only("copy", off.unwrap_or(super::replica::TIP)).size(Size::Sm).disabled(off).show(ui).clicked() && off.is_none() {
                cmds.extend(super::replica::open(app, lang));
            }
            if Btn::icon_only("info", "Ayuda: Guion y textos de la página").size(Size::Sm).show(ui).clicked() {
                cmds.extend(app.state.open_help(Tool::Guion));
            }
        });
        super::type_panel::end_keep(ui, salt, end.response.rect.width());
    });
    if toggled {
        app.state.prefs.guion_fonts = !previews;
        cmds.push(Cmd::KeepPrefs);
    }
    if fold {
        app.state.fold_textos(super::textos::GUION);
        cmds.push(Cmd::KeepPrefs);
    }
    if folded {
        return cmds;
    }
    // ---- the editor: what's left of its zone over the line that says where the caret is
    let lang = s.lang.clone().unwrap_or_default();
    // (the entry's line is the card's now: only the list of texts keeps its own, and an error or an offer comes under the box)
    let with_line = zone >= WITH_LINE && app.editor.panel.list;
    let height = (zone - 26.0 - GAP - if with_line { 18.0 + GAP } else { 0.0 }).max(MIN_GUION - 26.0 - GAP);
    let width = ui.available_width();
    cmds.extend(super::guion_link::each_frame(app, ui, &tags));
    // ---- behind the switch, the raw's script in the guion's place
    if app.editor.panel.raw {
        cmds.extend(super::rawscript::panel(app, ui, height));
        return cmds;
    }
    // ---- or the list of texts
    if app.editor.panel.list {
        let (base, _) = app.state.langs();
        cmds.extend(super::type_panel::text_list(app, ui, &lang, &base, height));
        let g = &app.state.pg.guion;
        let err = g.err.clone();
        // (short enough to be read whole at the panel's width; the whole of it on hover)
        let line = if err.is_empty() { "Flechas: mover. Supr: borrar. Esc: soltar".to_string() } else { err };
        if with_line {
            ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), 18.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                let tip = if g.err.is_empty() { "Clic: selecciona. Flechas: mueve (Mayús, de 10 en 10). Supr: elimina. Esc: suelta" } else { line.as_str() };
                ui.add(egui::Label::new(RichText::new(&line).size(theme::fs_xs()).color(theme::muted())).truncate()).on_hover_text(tip);
            });
        }
        return cmds;
    }
    let marks = super::type_panel::guion_marks(app);
    let mut back_to: Option<String> = None;
    // (a page lettered without a guion isn't shown the example as if it were empty: its line under the box offers the guion)
    let hint = match super::type_panel::texts_without_guion(app) {
        0 => "GRITO: ¡Oye!\n\nNARRACIÓN: Entonces él se alejó...\n\nUna entrada sin etiqueta es TEXTO".to_string(),
        1 => "Esta página tiene 1 texto y aún no tiene guion".to_string(),
        n => format!("Esta página tiene {n} textos y aún no tiene guion"),
    };
    let g = &mut app.state.pg.guion;
    let id = egui::Id::unique(("guion", &g.lang));
    if let Some(at) = g.move_caret_after.take() {
        g.move_caret = Some(at);
    }
    if let Some(at) = g.move_caret.take()
        && let Some(mut es) = egui::text_edit::TextEditState::load(&ctx, id)
    {
        let c = egui::text::CCursor::new(g.text[..at.min(g.text.len())].chars().count());
        es.cursor.set_char_range(Some(egui::text::CCursorRange::one(c)));
        es.store(&ctx, id);
    }
    enter_keys(&ctx, id, g);
    let entries = g.entries.clone();
    let armed = app.editor.paste.as_ref().and_then(|p| p.index);
    let mut layouter = |ui: &egui::Ui, buf: &dyn egui::TextBuffer, wrap: f32| guion_layout(ui, buf.as_str(), wrap, &tags, &families, &entries, &marks);
    let frame = egui::Frame::new()
        .fill(theme::panel2())
        .stroke(Stroke::new(1.0, theme::line2()))
        .corner_radius(egui::CornerRadius::same(theme::radius()))
        .inner_margin(egui::Margin::symmetric(GUION_EDGE, 4));
    let inner = (height - 8.0).max(40.0);
    let copied_id = egui::Id::unique("guion-copied");
    let now = ctx.input(|i| i.time);
    let copied = ctx.data(|d| d.get_temp::<(usize, f64)>(copied_id)).filter(|(_, at)| now - *at < 1.2);
    if copied.is_some() {
        ctx.request_repaint_after(std::time::Duration::from_millis(200));
    }
    let (mut copy_k, mut arm_k) = (None, None);
    let mut chain = super::guion_link::Chains::new(app.editor.link_arm);
    let clip = ui.clip_rect();
    let out = frame
        .show(ui, |ui| {
            ui.set_width(width - 2.0 * f32::from(GUION_EDGE));
            let out = egui::ScrollArea::vertical()
                .id_salt("guion-scroll")
                .max_height(inner)
                .min_scrolled_height(inner)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let band = ui.painter().add(egui::Shape::Noop);
                    let text_w = (ui.available_width() - ICONS_W - GUTTER_W).max(80.0);
                    let out = ui
                        .horizontal_top(|ui| {
                            // (the pins' gutter: painted beside the text, never part of it)
                            ui.spacing_mut().item_spacing.x = 0.0;
                            ui.add_space(GUTTER_W);
                            egui::TextEdit::multiline(&mut g.text)
                                .id(id)
                                .frame(egui::Frame::NONE)
                                .margin(egui::Margin::ZERO)
                                .desired_width(text_w)
                                .min_size(Vec2::new(text_w, 40.0))
                                .hint_text(RichText::new(&hint).color(theme::muted()))
                                .layouter(&mut layouter)
                                .show(ui)
                        })
                        .inner;
                    // ---- each entry's icons, beside its first line
                    let sp = guion::spans(&g.text, &tags.iter().map(|t| t.name.clone()).collect::<Vec<_>>());
                    let hover = ui.ctx().pointer_hover_pos();
                    let row_h = theme::fs_md() + 5.0;
                    let right = out.galley_pos.x + text_w + ICONS_W;
                    let caret_k = guion::entry_at(&sp, g.caret);
                    let pins = g.entry_pins(&tags);
                    let placed_now = g.placed(&sp);
                    let chars_of = |b: usize| g.text[..b.min(g.text.len())].chars().count();
                    for (k, e) in sp.entries.iter().enumerate() {
                        let first = out.galley.pos_from_cursor(egui::text::CCursor::new(chars_of(e.start)));
                        let top = out.galley_pos.y + first.top();
                        let bottom = out.galley_pos.y + out.galley.pos_from_cursor(egui::text::CCursor::new(chars_of(e.end))).bottom();
                        // ---- its pin, the item it is for, in the gutter beside its first line
                        if let Some(n) = pins.get(k).copied().flatten() {
                            let at = egui::pos2(out.galley_pos.x - GUTTER_GAP, out.galley_pos.y + first.center().y);
                            let r =
                                ui.painter().text(at, egui::Align2::RIGHT_CENTER, n.to_string(), egui::FontId::proportional(theme::fs_xs()), theme::muted());
                            ui.interact(r.expand(2.0), id.with(("pin", k)), egui::Sense::hover())
                                .on_hover_text(format!("Va en el texto {n} de la página. Enlazar lo cambia"));
                        }
                        if armed == Some(k) || chain.waits(k) {
                            let r = egui::Rect::from_min_max(egui::pos2(out.galley_pos.x - 4.0, top - 1.0), egui::pos2(right, bottom + 1.0));
                            ui.painter().set(
                                band,
                                egui::Shape::rect_filled(
                                    r,
                                    egui::CornerRadius::same(theme::radius().saturating_sub(2)),
                                    theme::accent_fill().gamma_multiply(0.25),
                                ),
                            );
                        }
                        let over = hover.is_some_and(|p| p.y >= top && p.y < bottom.max(top + row_h));
                        let strong = over || caret_k == Some(k) || armed == Some(k);
                        let at = |i: f32| egui::Rect::from_min_size(egui::pos2(right - ICONS_PAD - (i + 1.0) * ICON_W, top - 1.0), Vec2::new(ICON_W, row_h));
                        let n = k + 1;
                        // (left to right, as Tab reads them: Enlazar, Copiar, Texto en globo)
                        let srv = placed_now[k].then(|| g.entries.get(k)).flatten();
                        chain.show(ui, at(2.0), id.with(("chain", k)), k, srv, &e.text, strong);
                        let done_now = copied.is_some_and(|(c, _)| c == k);
                        let (ic, tint) = if done_now { ("check", Some(theme::ok())) } else { ("copy", None) };
                        let name = format!("Copiar: entrada {n}");
                        let m = tools::Mini { icon: ic, name: &name, tip: "Copiar las palabras de esta entrada, sin la etiqueta", strong, tint };
                        if tools::mini(ui, at(1.0), id.with(("copy", k)), m).clicked() {
                            copy_k = Some(k);
                        }
                        let tint = (armed == Some(k)).then(theme::accent);
                        let name = format!("Texto en globo: entrada {n}");
                        let m =
                            tools::Mini { icon: "message-circle", name: &name, tip: "Texto en globo: luego haz clic en el globo de la página", strong, tint };
                        if tools::mini(ui, at(0.0), id.with(("balloon", k)), m).clicked() {
                            arm_k = Some(k);
                        }
                        // ---- its text has left its tag: painted, nothing of it is in the guion's text
                        if let Some(what) = marked(&marks, &g.entries, &sp, k) {
                            let anchor = e.tag.as_ref().map_or(e.start, |t| t.end);
                            let spot = out.galley.pos_from_cursor(egui::text::CCursor::new(chars_of(anchor)));
                            let c = egui::pos2(out.galley_pos.x + spot.left() - MARK_W / 2.0, out.galley_pos.y + spot.center().y);
                            ui.painter().text(c, egui::Align2::CENTER_CENTER, "*", theme::semi(theme::fs_md()), theme::stale());
                            let r = ui.interact(egui::Rect::from_center_size(c, Vec2::new(MARK_W + 2.0, row_h)), id.with(("mark", k)), egui::Sense::click());
                            let shown = guion::tag_shown(&e.tag_name);
                            let label = format!("Difiere de {shown}");
                            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
                            let r = r
                                .on_hover_text(format!(
                                    "Este texto difiere de {shown} en: {what}.\nClic: volver a {shown}. Ctrl+Z lo trae de vuelta"
                                ))
                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                            if r.clicked() {
                                back_to = g.entries[k].layer.clone();
                            }
                        }
                    }
                    out
                });
            app.editor.panel.rows_view = out.inner_rect.intersect(clip);
            out.inner
        })
        .inner;
    // (how tall its entries are: the box is that tall next frame, until the rest of the panel needs the room)
    app.editor.panel.guion_h = Some(out.galley.size().y + 8.0);
    if let Some(layer) = back_to {
        super::type_panel::back_to_tag(app, &layer);
    }
    // ---- the caret and what is selected
    let g = &mut app.state.pg.guion;
    if let Some(r) = out.cursor_range {
        let byte = |t: &str, c: usize| t.char_indices().nth(c).map(|(b, _)| b).unwrap_or(t.len());
        g.caret = byte(&g.text, r.primary.index.0);
        let (a, b) = (byte(&g.text, r.primary.index.0), byte(&g.text, r.secondary.index.0));
        g.sel = (a != b).then(|| a.min(b)..a.max(b));
    }
    let changed = out.response.changed();
    let sp = g.spans(&tags);
    // ---- a click on a placed entry selects its text
    if out.response.clicked()
        && g.sel.is_none()
        && let Some(layer) = guion::entry_at(&sp, g.caret).and_then(|k| g.server(&sp, k)).and_then(|e| e.layer.clone())
    {
        app.editor.select_path(&layer);
    }
    let g = &mut app.state.pg.guion;
    if let Some(k) = copy_k {
        ctx.copy_text(sp.entries[k].text.clone());
        ctx.data_mut(|d| d.insert_temp(copied_id, (k, now)));
    }
    // ---- Texto en globo: a click on the icon or P arms; again on the armed one, or Esc, stops; placed, the next one
    let sel = g.sel.clone();
    let press_p = tools::key_pressed(app, ui, "P");
    let g = &app.state.pg.guion;
    let caret_entry = guion::entry_at(&sp, g.caret);
    if app.state.pg.help.is_none() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        app.editor.paste = None;
    }
    cmds.extend(chain.done(app, &lang));
    if let Some(k) = arm_k {
        if armed == Some(k) {
            app.editor.paste = None;
        } else {
            cmds.extend(arm_entry(app, &sp, &tags, k, sel.clone()));
        }
    } else if press_p && let Some(k) = caret_entry {
        cmds.extend(arm_entry(app, &sp, &tags, k, sel.clone()));
    }
    if let Some(k) = app.editor.placed_entry.take() {
        let placed = app.state.pg.guion.placed(&sp);
        match crate::tools::next_unplaced(&placed, k, &sp.entries.iter().map(|e| e.text.trim().is_empty()).collect::<Vec<_>>()) {
            Some(n) => cmds.extend(arm_entry(app, &sp, &tags, n, None)),
            None => app.state.toast("Ya están colocadas todas las entradas", false),
        }
    }
    // ---- the caret's entry: its item on the page, or why it has none; while armed, what to do
    let g = &app.state.pg.guion;
    // (the line in the words its row has room for, and all of it for its tooltip)
    let mut whole = None;
    let line = if app.editor.link_arm.is_some() {
        "Enlazar: haz clic en el texto de la página. Esc cancela".to_string()
    } else if app.editor.paste.is_some() {
        "Texto en globo: haz clic en el globo de la página. Esc termina".to_string()
    } else {
        match guion::entry_at(&sp, g.caret) {
            Some(k) => {
                let e = &sp.entries[k];
                let srv = g.server(&sp, k);
                let what = match srv {
                    // (its text's own words on this page: `edited`, one meaning everywhere: the page says other words than its entry)
                    Some(x) if x.layer.is_some() && x.edited => "la página dice otras palabras, el guion no cambia".into(),
                    Some(x) if x.layer.is_some() => "colocada".into(),
                    Some(x) if x.why.is_some() => wording::no_item_es(x.item),
                    Some(x) if x.n.is_some() => format!("va en el texto {}", x.n.unwrap_or_default()),
                    Some(_) => "todavía no está en la página".into(),
                    None => "se enlaza al guardar".into(),
                };
                let head = format!("Entrada {} de {}, {}: {what}", k + 1, sp.entries.len(), guion::tag_shown(&e.tag_name));
                match g.room(k) {
                    Some(r) => {
                        whole = Some(format!("{head}. {}", wording::room_es(r.lines, r.chars, &e.text)));
                        format!("{head}. {}", wording::room_short_es(r.lines, r.chars, &e.text))
                    }
                    None => head,
                }
            }
            None if sp.entries.is_empty() => "Una entrada por globo, de arriba abajo; una línea en blanco las separa".into(),
            None => "Pon el cursor en una entrada para ver su texto en la página".into(),
        }
    };
    let err = g.err.clone();
    if changed {
        app.state.guion_typed();
    }
    // (the entry in progress is the card's; here only what the box's moment asks: an error, Enlazar or Texto en globo armed, an offer)
    let armed_now = app.editor.link_arm.is_some() || app.editor.paste.is_some();
    if err.is_empty() && !armed_now {
        // (a translation of this page under way, or none and an empty guion)
        if super::translate::offer_line(app, ui, &mut cmds) {
            return cmds;
        }
        // (a guion and no text of it on the page: lettered in one click with no paid AI, as the raw has it)
        let none_typed = app.state.pg.data.ready().is_some_and(|d| d.count(&format!("lang_{lang}")) == 0);
        if none_typed && !app.state.pg.guion.text.trim().is_empty() {
            let busy = app.state.pg.acting.as_deref() == Some("letter");
            let mut go = false;
            let mut local_go = false;
            ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), 22.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                go = Btn::secondary("Letrear el guion")
                    .icon("type")
                    .size(Size::Sm)
                    .loading(busy)
                    .tip("Pone cada entrada en su globo como en la raw: fuente, tamaño, lugar y la etiqueta de cada una. Sin costo")
                    .show(ui)
                    .clicked();
                local_go = Btn::quiet("Letrear en tu PC")
                    .local()
                    .size(Size::Sm)
                    .loading(app.editor.local_letter.is_some() || app.editor.letter_wait.is_some())
                    .tip("Pone cada entrada donde el raw tiene su texto, en tu PC y a la vista, sin servidor ni saldo. Si falta, lee antes el raw")
                    .show(ui)
                    .clicked();
            });
            if go && !busy {
                cmds.extend(app.state.letter_guion(&lang));
            }
            if local_go && app.editor.local_letter.is_none() {
                app.editor.letter_wait = Some(lang.clone());
                app.editor.local_letter_said = None;
            }
            cmds.extend(letter_local(app, ui, &sp, &tags, &lang));
            // (another language already lettered here: its places and shapes copied, beside lettering from scratch)
            if let Some((from, n)) = super::replica::offered(app, &lang)
                && super::replica::offer_line(ui, &from, n)
            {
                cmds.extend(super::replica::open(app, &lang));
            }
            return cmds;
        }
        letter_local_said(app, ui);
        // (another language has its texts here and this one none, until a text is placed)
        if let Some((from, n)) = super::replica::offered(app, &lang)
            && super::replica::offer_line(ui, &from, n)
        {
            cmds.extend(super::replica::open(app, &lang));
        }
        return cmds;
    }
    ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), 18.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        if err.is_empty() {
            ui.add(egui::Label::new(RichText::new(&line).size(theme::fs_xs()).color(theme::accent())).truncate())
                .on_hover_text(whole.as_deref().unwrap_or(&line));
        } else {
            ui.add(egui::Label::new(RichText::new(&err).size(theme::fs_xs()).color(theme::err())).truncate()).on_hover_text(&err);
            if Btn::quiet("Reintentar").size(Size::Sm).tip("Guardar el guion otra vez").show(ui).clicked() {
                app.state.guion_typed();
            }
        }
    });
    cmds
}

/// Enter and Shift+Enter in the guion's box, as the box's own typing before it sees them (guion::enter_key): one undo step
/// each. Nothing while an IME composes.
fn enter_keys(ctx: &egui::Context, id: egui::Id, g: &mut pagestate::Guion) {
    let composing_id = id.with("composing");
    let mut composing = ctx.data(|d| d.get_temp::<bool>(composing_id)).unwrap_or(false);
    let focused = ctx.memory(|m| m.has_focus(id));
    let enter = |e: &egui::Event| matches!(e, egui::Event::Key { key: egui::Key::Enter, pressed: true, modifiers, .. } if modifiers.is_none() || modifiers.shift_only());
    let mut pressed = None;
    ctx.input_mut(|i| {
        if !focused {
            return;
        }
        for e in &i.events {
            match e {
                egui::Event::Ime(egui::ImeEvent::Preedit { text, .. }) => composing = !text.is_empty(),
                egui::Event::Ime(_) => composing = false,
                egui::Event::Key { modifiers, .. } if enter(e) && !composing => {
                    pressed.get_or_insert(modifiers.shift);
                }
                _ => {}
            }
        }
        i.events.retain(|e| !enter(e));
    });
    ctx.data_mut(|d| d.insert_temp(composing_id, composing));
    // (what the key wrote is a step of its own: what is typed next isn't part of it)
    let mark_id = id.with("enter-step");
    if ctx.data_mut(|d| d.remove_temp::<bool>(mark_id)).is_some()
        && let Some(mut es) = egui::text_edit::TextEditState::load(ctx, id)
        && let Some(r) = es.cursor.char_range()
    {
        let mut u = es.undoer();
        u.add_undo(&(r, g.text.clone()));
        es.set_undoer(u);
        es.store(ctx, id);
    }
    let Some(shift) = pressed else { return };
    let Some(mut es) = egui::text_edit::TextEditState::load(ctx, id) else { return };
    let Some(r) = es.cursor.char_range() else { return };
    let byte = |c: usize| g.text.char_indices().nth(c).map_or(g.text.len(), |(b, _)| b);
    let (a, b) = (byte(r.primary.index.0), byte(r.secondary.index.0));
    let key = guion::enter_key(&g.text, a.min(b)..a.max(b), shift);
    if key.insert.is_empty() && a == b && key.caret.is_none() {
        return;
    }
    let mut u = es.undoer();
    u.add_undo(&(r, g.text.clone()));
    es.set_undoer(u);
    es.store(ctx, id);
    ctx.input_mut(|i| match key.insert {
        "" if a != b => {
            i.events.push(egui::Event::Key { key: egui::Key::Delete, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE })
        }
        "" => {}
        words => i.events.push(egui::Event::Paste(words.to_string())),
    });
    g.move_caret_after = key.caret;
    ctx.data_mut(|d| d.insert_temp(mark_id, true));
}

/// Under the guion, one thin line: Con IA, Comentarios and Trabajos, each opening upward.
pub(super) fn folded_line(app: &mut CapikomaApp, ui: &mut egui::Ui, s: &Step, done: bool, words: bool) -> Vec<Cmd> {
    let mut cmds = vec![];
    ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), 28.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        cmds.extend(line_buttons(app, ui, s, done, words));
    });
    cmds
}

/// Con IA, Comentarios, Revertir and Trabajos, in the row they're put in (as words, or as icons).
pub(super) fn line_buttons(app: &mut CapikomaApp, ui: &mut egui::Ui, s: &Step, done: bool, words: bool) -> Vec<Cmd> {
    let mut cmds = vec![];
    let (b, l) = app.state.langs();
    let n_notes = app.state.step_state(s).notes;
    let n_jobs = app.state.pg.page_jobs().into_iter().filter(|j| pagestate::job_steps(j, &b, &l).contains(&s.id)).take(4).count();
    let paid = app.state.pg.paid_ai == Some(true) && s.lang.is_some();
    {
        ui.spacing_mut().item_spacing.x = 4.0;
        let notes_label = if n_notes > 0 { format!("Comentarios ({n_notes})") } else { "Comentarios".to_string() };
        let jobs_label = format!("Trabajos ({n_jobs})");
        let up = |ui: &mut egui::Ui, r: &egui::Response, body: &mut dyn FnMut(&mut egui::Ui)| {
            egui::Popup::menu(r).align(egui::RectAlign::TOP_START).gap(4.0).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
                ui.set_width(340.0);
                // (an anchored popup is offered last frame's height only: without this minimum it never grows)
                egui::ScrollArea::vertical().max_height(360.0).min_scrolled_height(300.0).auto_shrink([false, true]).show(ui, |ui| {
                    ui.set_max_width(ui.available_width());
                    body(ui)
                });
            });
            let _ = ui;
        };
        if paid {
            let tip = "Con IA: lo que la IA puede hacer en este paso";
            let b = if words { Btn::quiet("Con IA").paid().icon("wand-sparkles").tip(tip) } else { Btn::icon_only("wand-sparkles", tip) };
            let r = b.size(Size::Sm).show(ui);
            up(ui, &r, &mut |ui| cmds.extend(ai_actions(app, ui, s, done, false)));
        }
        let tip = "Comentarios de este paso";
        let b = if words { Btn::quiet(&notes_label).icon("message-square").tip(tip) } else { Btn::icon_only("message-square", &notes_label) };
        let r = b.size(Size::Sm).show(ui);
        // (a mark clicked on the page: its comment, open)
        if std::mem::take(&mut app.state.pg.flow.comments_open) {
            egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&r));
        }
        up(ui, &r, &mut |ui| cmds.extend(notes(app, ui, s, false)));
        if s.lang.is_some() {
            cmds.extend(super::flow::revert_button(app, ui, s, words));
        }
        if n_jobs > 0 {
            let tip = "Trabajos: lo que corre o acaba de correr en este paso";
            let b = if words { Btn::quiet(&jobs_label).icon("history").tip(tip) } else { Btn::icon_only("history", &jobs_label) };
            let r = b.size(Size::Sm).show(ui);
            up(ui, &r, &mut |ui| cmds.extend(jobs(app, ui, s, false)));
        }
    }
    cmds
}

/// The room of a mark on the guion.
const MARK_W: f32 = 8.0;

/// What entry `k`'s mark says, while the text on screen is still what the server read (its words and its tag).
fn marked<'a>(marks: &'a [Option<String>], entries: &[crate::api::ScriptEntry], sp: &guion::Spans, k: usize) -> Option<&'a str> {
    let (e, s) = (entries.get(k)?, sp.entries.get(k)?);
    (e.text == s.text && guion::norm_tag(&e.tag) == guion::norm_tag(&s.tag_name)).then(|| marks.get(k)?.as_deref()).flatten()
}

/// The guion's text laid out: tags in a column of their width (the tag's font, or the app's with the preview off), the
/// words after it and their wrapped and following lines under them; every line one height, the blank line between
/// entries a thin gap. egui has no hanging indent, so the galley's rows are moved: wrapped text is measured a column
/// narrower, the rows after an entry's first put a column to the right.
fn guion_layout(
    ui: &egui::Ui,
    text: &str,
    wrap: f32,
    tags: &[crate::api::Tag],
    families: &[Option<FontFamily>],
    entries: &[crate::api::ScriptEntry],
    marks: &[Option<String>],
) -> std::sync::Arc<egui::Galley> {
    let names: Vec<String> = tags.iter().map(|t| t.name.clone()).collect();
    let sp = guion::spans(text, &names);
    let placed: Vec<bool> = (0..sp.entries.len()).map(|k| entries.get(k).is_some_and(|e| e.text == sp.entries[k].text && e.layer.is_some())).collect();
    let line_h = theme::fs_md() + 5.0;
    let plain = egui::TextFormat { font_id: FontId::proportional(theme::fs_md()), color: theme::text(), line_height: Some(line_h), ..Default::default() };
    let gap = egui::TextFormat { font_id: FontId::proportional(2.0), line_height: Some(GUION_GAP), ..plain.clone() };
    let format_of = |look: Look| -> egui::TextFormat {
        match look {
            Look::Plain => plain.clone(),
            Look::Placed => egui::TextFormat { color: theme::muted(), ..plain.clone() },
            Look::Note => egui::TextFormat { color: theme::muted().gamma_multiply(0.7), italics: true, ..plain.clone() },
            Look::Unknown => egui::TextFormat { color: theme::stale(), underline: Stroke::new(1.0, theme::stale().gamma_multiply(0.6)), ..plain.clone() },
            Look::Tag(i) => {
                let t = &tags[i];
                let rgb = guion::rgb(&t.color).unwrap_or([0, 0, 0]);
                let paper = guion::needs_paper(t);
                let family = families.get(i).cloned().flatten();
                egui::TextFormat {
                    font_id: FontId::new(theme::fs_md(), family.unwrap_or(FontFamily::Proportional)),
                    color: Color32::from_rgb(rgb[0], rgb[1], rgb[2]),
                    background: if paper { Color32::from_rgb(0xf4, 0xf1, 0xea) } else { Color32::TRANSPARENT },
                    italics: t.italic,
                    ..plain.clone()
                }
            }
        }
    };
    // ---- the tags' column: as wide as the widest tag on the page, never most of the line
    let width_of = |t: &str, f: &egui::TextFormat| ui.fonts_mut(|fonts| fonts.layout_no_wrap(t.to_owned(), f.font_id.clone(), Color32::WHITE).size().x);
    let looks = guion::looks(text, &sp, tags, &placed);
    // (the room of each entry's mark, right after its tag: a space in the layout, nothing in the text)
    let room_at: Vec<usize> = (0..sp.entries.len())
        .filter(|k| marked(marks, entries, &sp, *k).is_some())
        .map(|k| sp.entries[k].tag.as_ref().map_or(sp.entries[k].start, |t| t.end))
        .collect();
    let head_w = |e: &guion::Span| -> f32 {
        e.tag.as_ref().map_or(0.0, |r| {
            let look = looks.iter().find(|(x, _)| x == r).map_or(Look::Plain, |(_, l)| l.clone());
            let mark = if room_at.contains(&r.end) { MARK_W } else { 0.0 };
            width_of(&text[r.clone()], &format_of(look)) + width_of(text.get(r.end..e.text_start).unwrap_or(""), &plain) + mark
        })
    };
    let widest = sp.entries.iter().map(&head_w).fold(0.0_f32, f32::max);
    let col = if widest > 0.0 && widest + 2.0 <= wrap * 0.4 { widest + 2.0 } else { 0.0 };
    let mut job = egui::text::LayoutJob::default();
    for (r, look) in looks.iter().cloned() {
        let f = format_of(look);
        // (cut where an entry's words start, for the room up to the column; and at each blank line's newline)
        let mut cuts: Vec<usize> =
            sp.entries.iter().filter(|e| e.tag.is_some() && e.text_start > r.start && e.text_start < r.end).map(|e| e.text_start).collect();
        let bytes = text.as_bytes();
        for i in r.clone() {
            if bytes[i] == b'\n' && i > 0 && bytes[i - 1] == b'\n' {
                cuts.push(i);
                cuts.push(i + 1);
            }
        }
        cuts.push(r.start);
        cuts.push(r.end);
        cuts.sort_unstable();
        cuts.dedup();
        for w in cuts.windows(2) {
            let (a, b) = (w[0], w[1]);
            let part = &text[a..b];
            let blank = part == "\n" && a > 0 && bytes[a - 1] == b'\n';
            let lead =
                if col > 0.0 { sp.entries.iter().find(|e| e.tag.is_some() && e.text_start == a).map_or(0.0, |e| (col - head_w(e)).max(0.0)) } else { 0.0 };
            let lead = lead + if room_at.contains(&a) { MARK_W } else { 0.0 };
            job.append(part, lead, if blank { gap.clone() } else { f.clone() });
        }
    }
    job.wrap.max_width = (wrap - col).max(40.0);
    let mut galley = ui.fonts_mut(|f| f.layout_job(job));
    if col > 0.0 {
        // ---- the rows after an entry's first, under its words
        let mut starts: Vec<(usize, usize, bool)> = vec![];
        let (mut at_char, mut last) = (0usize, 0usize);
        for e in &sp.entries {
            at_char += text[last..e.start].chars().count();
            let s = at_char;
            at_char += text[e.start..e.end].chars().count();
            last = e.end;
            starts.push((s, at_char, e.tag.is_some()));
        }
        let g = std::sync::Arc::make_mut(&mut galley);
        let mut c = 0usize;
        let mut widest_x = g.rect.max.x;
        for row in &mut g.rows {
            let inside = starts.iter().any(|(s, e, tagged)| *tagged && c > *s && c <= *e);
            if inside && !row.row.glyphs.is_empty() {
                row.pos.x += col;
                widest_x = widest_x.max(row.pos.x + row.row.size.x);
            }
            c += row.row.glyphs.len() + usize::from(row.ends_with_newline);
        }
        g.rect.max.x = widest_x;
        g.mesh_bounds.max.x = g.mesh_bounds.max.x.max(widest_x);
    }
    galley
}

/// Revisión: every step at a glance with its approval, Aprobar la página, and the verdict of the last review an agent
/// made of the page.
fn review(app: &mut CapikomaApp, ui: &mut egui::Ui, all: &[Step]) -> Vec<Cmd> {
    let mut cmds = vec![];
    let Some(pd) = app.state.pg.data.ready().cloned() else { return cmds };
    title(ui, "badge-check", "Los pasos");
    let mut any_done = false;
    let mut all_ok = true;
    let mut waiting = 0;
    for x in all.iter().filter(|x| x.id != "review") {
        let st = app.state.step_state(x);
        waiting += st.waiting;
        if !x.rev.is_empty() && st.done {
            any_done = true;
            all_ok &= st.approved;
        }
        ui.horizontal(|ui| {
            // (the same icons as the steps' bar above: waiting for a PC is said here too, approved or not)
            let (ic, tint) = if st.running {
                (theme::AT_WORK, theme::text())
            } else if st.waiting > 0 {
                ("clock", theme::stale())
            } else if st.approved {
                ("badge-check", theme::ok())
            } else if st.done {
                ("circle-check", theme::st_ok())
            } else {
                ("circle", theme::muted())
            };
            theme::state_icon(ui, ic, 15.0, tint);
            let r =
                ui.add(egui::Label::new(RichText::new(&x.title).size(theme::fs_sm())).sense(egui::Sense::click())).on_hover_text(format!("Ir a {}", x.title));
            if r.clicked() {
                app.state.set_step(&x.id, true);
            }
            if st.notes > 0 {
                ui.label(RichText::new(plural(st.notes, "comentario", "comentarios")).size(theme::fs_sm()).color(theme::stale()));
            }
            // (a long status is cut, the approval keeps its room: the panel never grows past its width)
            let mut status = pagestate::step_status(x, all, &pd);
            if st.waiting > 0 {
                status.push_str(&format!(", {} esperando", st.waiting));
            }
            ui.scope(|ui| {
                ui.set_max_width((ui.available_width() - 28.0).max(0.0));
                ui.add(egui::Label::new(RichText::new(&status).size(theme::fs_sm()).color(theme::muted())).truncate()).on_hover_text(&status);
            });
            if st.done && !x.rev.is_empty() {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let tip = if st.approved { "Aprobado: clic para quitar" } else { "Aprobar este paso" };
                    let b = Btn::icon_only(if st.approved { "badge-check" } else { "circle" }, tip)
                        .tint(if st.approved { theme::ok() } else { theme::muted() })
                        .size(Size::Sm);
                    if b.show(ui).clicked() {
                        cmds.extend(app.state.approve(&x.rev, !st.approved));
                    }
                });
            }
        });
    }
    ui.add_space(4.0);
    if any_done && all_ok {
        ui.horizontal(|ui| {
            ui.add(theme::icon("badge-check", 16.0, theme::ok()));
            // (approved with a text still waiting to be cleaned: approved, not done)
            let words = if waiting > 0 { format!("Aprobada, {} por limpiar", plural(waiting, "texto", "textos")) } else { "Página lista".to_string() };
            ui.label(RichText::new(words).font(theme::semi(theme::fs_md())).color(if waiting > 0 { theme::stale() } else { theme::ok() }));
            if Btn::quiet("Quitar la aprobación").size(Size::Sm).tip("La página vuelve a estar sin aprobar").show(ui).clicked() {
                cmds.extend(app.state.approve_page());
            }
        });
    } else {
        let busy = app.state.pg.acting.as_deref() == Some("approve-page");
        // (the primary is Aprobar y seguir, above: this one approves and stays)
        let b = Btn::secondary("Aprobar la página")
            .size(Size::Sm)
            .tip("Aprobar todos los pasos hechos y quedarse en esta página")
            .disabled((!any_done).then_some("Todavía no hay pasos hechos para aprobar"))
            .loading(busy);
        if b.show(ui).clicked() {
            cmds.extend(app.state.approve_page());
        }
    }
    // ---- the page's review: its verdict, each item with its problems and their fixes
    title(ui, "scan-search", "Revisión de la página");
    let rv = app.state.pg.review.clone();
    let stale = app.state.pg.review_stale;
    let busy = matches!(rv, Some(Load::Loading));
    ui.add_space(4.0);
    let row = Row::action(Tool::ReviewPage).loading(busy).show(ui);
    if row.picked {
        cmds.extend(app.state.review_page());
    }
    if row.help {
        cmds.extend(app.state.open_help(Tool::ReviewPage));
    }
    tools::line(ui, (stale && !busy).then_some("La página cambió desde esta revisión"), theme::muted());
    match &rv {
        Some(Load::Ready(r)) => {
            let bad: Vec<&crate::api::ReviewItem> = r.items.iter().filter(|i| !i.ok || !i.problems.is_empty()).collect();
            let stops = crate::review_nav::stops(r);
            let at = app.state.pg.review_nav.at;
            ui.horizontal(|ui| {
                let good = r.verdict == "bueno";
                ui.add(theme::icon(if good { "circle-check" } else { "triangle-alert" }, 16.0, if good { theme::ok() } else { theme::stale() }));
                ui.label(RichText::new(wording::verdict_es(&r.verdict)).font(theme::semi(theme::fs_md())));
                ui.label(RichText::new(format!("{} de {} textos con problemas", bad.len(), r.items.len())).size(theme::fs_sm()).color(theme::muted()));
            });
            // ---- going through them: Anterior, Siguiente, where it is
            if !stops.is_empty() {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let where_ = at.map_or_else(|| format!("{} problemas", stops.len()), |i| format!("{} de {}", i + 1, stops.len()));
                    match theme::group(ui, &[(Seg::Icon("chevron-up"), "Problema anterior (Alt y flecha arriba)", false), (Seg::Icon("chevron-down"), "Problema siguiente (Alt y flecha abajo)", false)]) {
                        Some(0) => cmds.extend(app.state.review_next(-1)),
                        Some(_) => cmds.extend(app.state.review_next(1)),
                        None => {}
                    }
                    ui.label(RichText::new(where_).size(theme::fs_sm()).color(theme::muted()));
                });
            }
            let fixing = app.state.pg.acting.as_deref() == Some("review-fix");
            let mut k = 0;
            for it in bad {
                ui.add_space(6.0);
                let tip = format!("Ir al texto {} en la página", it.n);
                if Btn::quiet(&format!("Ítem {}", it.n)).icon("locate-fixed").size(Size::Sm).tip(&tip).show(ui).clicked()
                    && let Some(i) = crate::review_nav::stop_of(&stops, it.n, "")
                {
                    cmds.extend(app.state.review_go(i));
                }
                for pr in &it.problems {
                    let (what, measure, fix) = wording::problem_es(pr, it.n, &it.measures);
                    let calls = crate::review_nav::fix_calls(pr);
                    match problem_row(ui, &pr.severity, &what, &measure, &fix, at == Some(k), calls.is_some(), fixing) {
                        Some(Pick::Go) => cmds.extend(app.state.review_go(k)),
                        Some(Pick::Fix) => cmds.extend(app.state.review_fix(calls.unwrap_or_default())),
                        None => {}
                    }
                    k += 1;
                }
                if it.problems.is_empty() {
                    k += 1;
                }
            }
            if !r.page.is_empty() {
                ui.add_space(6.0);
                ui.label(RichText::new("La página").font(theme::semi(theme::fs_sm())));
                for pr in &r.page {
                    let (what, fix) = wording::page_problem_es(pr);
                    let first = k;
                    let current = at.is_some_and(|i| i >= first && i < first + pr.items.len());
                    if problem_row(ui, &pr.severity, &what, "", &fix, current, false, fixing).is_some()
                        && !pr.items.is_empty()
                    {
                        cmds.extend(app.state.review_go(first));
                    }
                    // (one chip an item it names: each goes to its own)
                    if !pr.items.is_empty() {
                        ui.horizontal_wrapped(|ui| {
                            for (j, n) in pr.items.iter().enumerate() {
                                let label = format!("Texto {n}");
                                let tip = format!("Ir al texto {n}");
                                let b = Btn::secondary(&label).size(Size::Sm).tip(&tip);
                                let b = if at == Some(first + j) { b.tint(theme::accent()) } else { b };
                                if b.show(ui).clicked() {
                                    cmds.extend(app.state.review_go(first + j));
                                }
                            }
                        });
                    }
                    k += pr.items.len();
                }
            }
        }
        Some(Load::Failed(e)) => muted(ui, format!("No se pudo revisar: {e}")),
        _ => {}
    }
    // ---- the last review an agent made of the page
    let verdicts: Vec<(String, String)> = app.state.pg.agents.iter().filter(|a| !a.verdict.is_empty()).map(|a| (a.name.clone(), a.verdict.clone())).collect();
    if !verdicts.is_empty() {
        title(ui, "scan-search", "Revisión del agente");
        for (who, v) in verdicts {
            ui.horizontal_wrapped(|ui| {
                let good = v.starts_with("bueno");
                ui.add(theme::icon(if good { "circle-check" } else { "triangle-alert" }, 15.0, if good { theme::ok() } else { theme::stale() }));
                ui.label(RichText::new(wording::agent_verdict_es(&v)).font(theme::semi(theme::fs_sm())));
                ui.label(RichText::new(who).size(theme::fs_sm()).color(theme::muted()));
            });
        }
    }
    cmds
}

/// What a click on a problem asks: go to its item, or run its fix.
enum Pick {
    Go,
    Fix,
}

/// A problem of the review: what is wrong and its measure, then what to do; the whole of it a click that goes to its
/// item (the one open, marked), and Arreglar beside it when its fix is exact calls.
#[allow(clippy::too_many_arguments)]
fn problem_row(ui: &mut egui::Ui, severity: &str, what: &str, measure: &str, fix: &str, current: bool, fixable: bool, fixing: bool) -> Option<Pick> {
    let sev = if severity == "minor" { theme::stale() } else { theme::err() };
    let mut pick = None;
    let top = ui.cursor().min;
    let inner = egui::Frame::new().inner_margin(egui::Margin::symmetric(6, 4)).corner_radius(theme::radius()).fill(if current { theme::raise2() } else { Color32::TRANSPARENT }).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.add(egui::Label::new(RichText::new(what).size(theme::fs_sm()).color(sev)).wrap().selectable(false));
        if !measure.is_empty() {
            ui.add(egui::Label::new(RichText::new(measure).size(theme::fs_sm())).wrap().selectable(false));
        }
        ui.add(egui::Label::new(RichText::new(fix).size(theme::fs_xs()).color(theme::muted())).wrap().selectable(false));
        if fixable && Btn::secondary("Arreglar").icon("wand-sparkles").size(Size::Sm).tip("Aplica el arreglo que da la revisión, tal cual").loading(fixing).show(ui).clicked() {
            pick = Some(Pick::Fix);
        }
    });
    let rect = egui::Rect::from_min_max(top, inner.response.rect.max);
    let r = ui.interact(rect, ui.scope_id().with(("problem", top.x as i32, top.y as i32)), egui::Sense::click());
    if r.hovered() && !current {
        ui.painter().rect_stroke(rect, theme::radius(), egui::Stroke::new(1.0, theme::line2()), egui::StrokeKind::Inside);
    }
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, what));
    if pick.is_none() && r.on_hover_text("Ir a este problema en la página").on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
        pick = Some(Pick::Go);
    }
    pick
}

/// The notes of the step (Revisión: every one of the page, the problems its reviews found and what was done about
/// them): open first, with Resuelto, Descartar, Reabrir and a reply.
fn notes(app: &mut CapikomaApp, ui: &mut egui::Ui, s: &Step, titled: bool) -> Vec<Cmd> {
    let mut cmds = vec![];
    let review = s.id == "review";
    let (b, l) = app.state.langs();
    let all = app.state.steps();
    let mut list: Vec<Note> =
        app.state.pg.data.ready().map(|d| d.notes.iter().filter(|n| review || pagestate::note_step(n, &b, &l) == s.id).cloned().collect()).unwrap_or_default();
    list.retain(|n| !app.state.note_going(&n.id));
    list.sort_by(|a, b| (a.status != NoteStatus::Open).cmp(&(b.status != NoteStatus::Open)).then(b.created.cmp(&a.created)));
    if list.is_empty() {
        return cmds;
    }
    // (no heading over nothing: the button beside Aprobar y seguir and C add the first one)
    if titled {
        title(ui, "message-square-plus", if review { "Comentarios de la página" } else { "Comentarios" });
    }
    let now = now_ms();
    for (i, n) in list.iter().enumerate() {
        if i > 0 {
            ui.add_space(6.0);
            let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), egui::Sense::hover());
            ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1.0, theme::line().gamma_multiply(0.7)));
            ui.add_space(4.0);
        }
        let open = n.status == NoteStatus::Open;
        if super::flow::is_selected(app, n) {
            let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 2.0), egui::Sense::hover());
            ui.painter().hline(r.x_range(), r.center().y, Stroke::new(2.0, theme::stale()));
            resp.scroll_to_me(Some(egui::Align::Center));
        }
        ui.horizontal(|ui| {
            if review {
                let step = pagestate::note_step(n, &b, &l);
                let name = all.iter().find(|x| x.id == step).map(|x| x.title.clone()).unwrap_or_default();
                if Btn::quiet(&name).size(Size::Sm).tip("Ir al paso del comentario").show(ui).clicked() {
                    app.state.set_step(&step, true);
                }
            }
            ui.label(RichText::new(pagestate::author_es(n)).size(theme::fs_sm()).color(theme::muted()));
            ui.label(RichText::new(ago_es(n.created, now)).size(theme::fs_sm()).color(theme::muted()));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new(pagestate::note_status_es(n.status)).size(theme::fs_sm()).color(if open { theme::stale() } else { theme::muted() }));
            });
        });
        ui.add(egui::Label::new(RichText::new(&n.text).size(theme::fs_md()).color(if open { theme::text() } else { theme::muted() })).wrap());
        if !n.reply.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Respuesta:").size(theme::fs_sm()).color(theme::muted()));
                ui.add(egui::Label::new(RichText::new(&n.reply).size(theme::fs_sm())).wrap());
            });
        }
        let replying = app.state.pg.reply.as_ref().is_some_and(|(id, _)| *id == n.id);
        if replying {
            if let Some((_, text)) = &mut app.state.pg.reply {
                ui.add(egui::TextEdit::multiline(text).desired_rows(2).desired_width(f32::INFINITY).hint_text("Lo que hiciste, o por qué no"));
            }
            match theme::group(ui, &[(Seg::Text("Guardar"), "Guardar la respuesta", false), (Seg::Text("Cancelar"), "", false)]) {
                Some(0) => cmds.extend(app.state.send_reply()),
                Some(1) => app.state.pg.reply = None,
                _ => {}
            }
            continue;
        }
        let items: Vec<(Seg, &str, bool)> = if open {
            vec![
                (Seg::Icon("check"), "Marcar como resuelto", false),
                (Seg::Icon("x"), "Descartar", false),
                (Seg::Icon("message-square-plus"), "Responder", false),
            ]
        } else {
            vec![(Seg::Icon("undo-2"), "Volver a abrirlo", false), (Seg::Icon("message-square-plus"), "Responder", false)]
        };
        // (being edited: its field and buttons, nothing else)
        if app.state.pg.flow.editing.as_ref().is_some_and(|(id, _)| *id == n.id) {
            cmds.extend(super::flow::note_edit(app, ui, n));
            continue;
        }
        let picked = ui.horizontal(|ui| {
            let g = theme::group(ui, &items);
            cmds.extend(super::flow::note_edit(app, ui, n));
            g
        });
        match (open, picked.inner) {
            (true, Some(0)) => cmds.extend(app.state.note_status(&n.id, NoteStatus::Done)),
            (true, Some(1)) => cmds.extend(app.state.note_status(&n.id, NoteStatus::Dismissed)),
            (false, Some(0)) => cmds.extend(app.state.note_status(&n.id, NoteStatus::Open)),
            (true, Some(2)) | (false, Some(1)) => app.state.pg.reply = Some((n.id.clone(), n.reply.clone())),
            _ => {}
        }
    }
    cmds
}
