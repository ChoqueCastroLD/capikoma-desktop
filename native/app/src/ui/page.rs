//! A page: the bar over it (back, the page before and after, the steps of the page, its views, zoom), the page's
//! view from the server with zoom (wheel, pinch, buttons) and pan (drag), the chapter's pages as a strip under it, and
//! the side panel of the step open (page_side.rs).

use eframe::egui::{self, RichText, Vec2};

use crate::app::{CapikomaApp, Standin, Tex};
use crate::pagestate::{self, Step, StepState};
use crate::state::Cmd;
use crate::theme::{self, Seg};

/// The width the page is asked at: sharp on a big screen, light enough to switch pages fast.
/// The height of a tool's options over the canvas (Capishot's own bar).
const TOOL_OPTIONS_H: f32 = 36.0;
const PAGE_W: u32 = 2000;
/// The width the editor's pictures are asked at: as big as they are (the web's).
const FULL_W: u32 = 8000;
const ZOOM_MIN: f32 = 0.05;
const ZOOM_MAX: f32 = 8.0;
/// The strip's thumbnails: their height, in points.
const THUMB_H: f32 = 84.0;
/// The side panel's width.
pub const SIDE_W: f32 = 404.0;

/// Zoom and pan of the page shown. `zoom` None: the page fits the view.
#[derive(Default, Clone, Debug, PartialEq)]
pub struct View {
    pub zoom: Option<f32>,
    pub pan: Vec2,
}

impl View {
    /// The scale the image is drawn at in a view of `area` (fit unless zoomed).
    pub fn scale(&self, img: Vec2, area: Vec2) -> f32 {
        self.zoom.unwrap_or_else(|| fit(img, area))
    }

    /// The camera it means on a document of `size`, on a screen of `ppp`: (device pixels per pixel, the point in the canvas's
    /// middle). None: fit, as a new document does by itself.
    pub fn camera(&self, size: Vec2, ppp: f32) -> Option<(f32, [f32; 2])> {
        let z = self.zoom?;
        Some((z * ppp, [size.x / 2.0 - self.pan.x / z, size.y / 2.0 - self.pan.y / z]))
    }

    /// Zoom by `factor` keeping the image point under `at` (relative to the view's centre) where it is.
    pub fn zoom_at(&mut self, factor: f32, at: Vec2, img: Vec2, area: Vec2) {
        let old = self.scale(img, area);
        let new = (old * factor).clamp(ZOOM_MIN, ZOOM_MAX);
        self.pan = at - (at - self.pan) * (new / old);
        self.zoom = Some(new);
    }
}

/// The fit in points per pixel, on a 1x screen (a picture with no document); `fit_page` for a page's.
pub fn fit(img: Vec2, area: Vec2) -> f32 {
    crate::panes::fit_zoom([img.x, img.y], area, 1.0).max(ZOOM_MIN)
}

/// What a page's picture is drawn at to stand where its document will: `live` is the size of the document in the live pane
/// (the raw may be smaller than the page, and Fit stops at 100% of its own pixels).
fn fit_page(page: Vec2, live: Vec2, area: Vec2, ppp: f32) -> f32 {
    crate::panes::fit_zoom([live.x, live.y], area, ppp) / ppp * live.x / page.x.max(1.0)
}

pub fn draw(app: &mut CapikomaApp, ui: &mut egui::Ui) -> Vec<Cmd> {
    let mut cmds = vec![];
    let (Some(p), Some(ch), Some(pg)) = (app.state.nav.work.clone(), app.state.nav.chapter.clone(), app.state.open_page().cloned()) else { return cmds };
    let count = app.state.nav.pages.ready().map(|c| c.pages.len()).unwrap_or(0);
    let at = app.state.nav.page.unwrap_or(0);
    let steps = app.state.steps();
    let states: Vec<StepState> = steps.iter().map(|s| app.state.step_state(s)).collect();
    let key = format!("{p}/{ch}/{}", pg.page);
    // (from here on `open` is this page's or nothing)
    {
        let (client, ctx) = (app.client.clone(), ui.ctx().clone());
        app.editor.on_page(&client, &ctx, &key);
    }
    let ready = app.editor.open.is_some();
    if ready && std::mem::take(&mut app.editor.after_open.full) {
        app.editor.set_full(true, capishot_theme(app));
    }

    // ---- Capishot completo: its whole interface on the page's documents, Volver a Capikoma over it
    if app.editor.full() {
        if !ready {
            app.editor.set_full(false, capishot_theme(app));
        } else {
            let bar = egui::Frame::new().fill(theme::bg()).inner_margin(egui::Margin::symmetric(14, 8));
            egui::Panel::top("full-bar").frame(bar).show(ui, |ui| {
                ui.horizontal(|ui| {
                    let back = theme::Btn::secondary("Volver a Capikoma").icon("chevron-left").tip("Volver a la página en Capikoma, con lo hecho aquí");
                    if back.show(ui).clicked() {
                        app.editor.set_full(false, capishot_theme(app));
                    }
                    ui.add_space(8.0);
                    ui.label(RichText::new(format!("Capishot completo, página {}", pg.page)).size(theme::fs_sm()).color(theme::muted()));
                });
            });
            egui::CentralPanel::default().frame(egui::Frame::new().fill(theme::bg())).show(ui, |ui| {
                let rect = ui.available_rect_before_wrap();
                let client = app.client.clone();
                let asked = app.editor.ui(ui, rect, &client);
                app.window(ui.ctx(), asked);
            });
            return cmds;
        }
    }

    // ---- the bar over the page: back, page n of N with its arrows, the steps; the views and zoom on the right
    let bar = egui::Frame::new().fill(theme::bg()).inner_margin(egui::Margin::symmetric(14, 8));
    egui::Panel::top("page-bar").frame(bar).show(ui, |ui| {
        let fit = bar_fit(app, ui, &steps, &states, at, count);
        ui.horizontal(|ui| {
            if theme::group(ui, &[(Seg::Icon("chevron-left"), "Volver al capítulo", false)]).is_some() {
                app.state.close_page();
            }
            // (Anterior and Siguiente are by the page's name in the top bar: once, not twice)
            ui.add_space(8.0);
            if fit < BAR_NO_COUNT {
                ui.label(RichText::new(format!("{} de {count}", at + 1)).size(theme::fs_sm()).color(theme::muted()));
            }
            ui.add_space(12.0);
            if let Some(id) = step_tabs(ui, &steps, &states, &app.state.pg.step, fit) {
                app.view = View::default();
                app.state.set_step(&id, true);
            }
            // (who else is on this very page, people and agents, Capibot too: beside the steps, where there's room)
            if let Some((p, ch, pg)) = crate::pagestate::split_key(&app.state.pg.key) {
                let faces = crate::ui::faces::faces_at(app, Some(&p), Some(&ch), Some(&pg));
                if !faces.is_empty() {
                    ui.add_space(10.0);
                    let w = crate::ui::faces::width(faces.len(), 24.0, 72.0);
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(w, 24.0), egui::Sense::hover());
                    crate::ui::faces::stack(app, ui, &faces, egui::pos2(rect.right(), rect.center().y), 24.0, 72.0);
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // (the page in Capishot's canvas: its own zoom)
                let ppp = ui.ctx().pixels_per_point();
                let pct = app.editor.zoom().or(app.picture_zoom.map(|z| z * ppp)).map_or_else(|| "Ajustada".into(), |z| format!("{:.0} %", z * 100.0));
                match theme::group(
                    ui,
                    &[
                        (Seg::Icon("zoom-out"), "Alejar (Ctrl y -)", false),
                        (Seg::Icon("zoom-in"), "Acercar (Ctrl y +)", false),
                        (Seg::Icon("maximize"), "Ajustar a la vista (0)", app.view.zoom.is_none()),
                    ],
                ) {
                    Some(0) => zoom_out(app),
                    Some(1) => zoom_in(app),
                    Some(2) => zoom_fit(app),
                    _ => {}
                }
                // (a fixed width: the zoom changing doesn't move the buttons beside it)
                if fit < BAR_NO_ZOOM {
                    ui.add_sized([58.0, 20.0], egui::Label::new(RichText::new(pct).size(theme::fs_sm()).color(theme::muted())).selectable(false));
                }
                ui.add_space(8.0);
                let name = if fit < BAR_ICONS { "Capishot completo" } else { "" };
                // (it needs the page's documents: asked before they're ready, it opens as soon as they are)
                let tip = if ready {
                    "Todos los menús, paneles y herramientas de Capishot sobre esta página (F)"
                } else {
                    "La página se está abriendo: Capishot completo entra en cuanto termine (F)"
                };
                let b = theme::Btn::secondary(name).icon("app-window").tip(tip);
                if (if app.editor.after_open.full { b.tint(theme::accent()) } else { b }).show(ui).clicked() {
                    if ready {
                        app.editor.set_full(true, capishot_theme(app));
                    } else {
                        app.editor.after_open.full = !app.editor.after_open.full;
                    }
                }
                ui.add_space(8.0);
                let hidden = app.state.prefs.panels_hidden;
                let tip = if hidden { "Mostrar la tira y el panel (O)" } else { "Ocultar la tira y el panel: la página en todo el espacio (O)" };
                let b = theme::Btn::secondary("").icon("expand").tip(tip);
                if (if hidden { b.tint(theme::accent()) } else { b }).show(ui).clicked() {
                    cmds.extend(app.state.toggle_panels());
                }
                ui.add_space(8.0);
                cmds.extend(panes_bar(app, ui, fit));
            });
        });
    });

    review_pick(app);
    cmds.extend(review_chip(app, ui.ctx()));
    // ---- keys: arrows switch pages, 0 fits, 1 to 9 choose a step, F opens Capishot completo (never while typing,
    // in a field or with Capishot's type tool)
    // (Ctrl+S: nothing to save by hand, it only doesn't wait)
    if ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::S)) {
        let (client, ctx) = (app.client.clone(), ui.ctx().clone());
        app.editor.save_now(&client, &ctx);
    }
    // (Ctrl+0, Ctrl++ and Ctrl+-: wherever the pointer is, as the bar's buttons)
    let (more, less, whole) = ui.input_mut(|i| {
        (
            i.consume_key(egui::Modifiers::COMMAND, egui::Key::Plus) | i.consume_key(egui::Modifiers::COMMAND, egui::Key::Equals),
            i.consume_key(egui::Modifiers::COMMAND, egui::Key::Minus),
            i.consume_key(egui::Modifiers::COMMAND, egui::Key::Num0),
        )
    });
    if more {
        zoom_in(app);
    }
    if less {
        zoom_out(app);
    }
    if whole {
        zoom_fit(app);
    }
    let typing = ui.ctx().memory(|m| m.focused().is_some())
        || app.editor.writing()
        || app.state.pages_menu.is_some()
        || app.state.dialog.is_some()
        || app.state.finder.is_some();
    if typing {
        app.editor.moving.store(false, std::sync::atomic::Ordering::Relaxed);
    }
    if !typing {
        // (Ctrl+Z and Ctrl+Y as the panel's buttons say, wherever the pointer is; Ctrl+Mayús+Z too)
        if ready && !app.editor.perspective_open() {
            let (back, again) = ui.input_mut(|i| {
                let again =
                    i.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, egui::Key::Z) | i.consume_key(egui::Modifiers::COMMAND, egui::Key::Y);
                (i.consume_key(egui::Modifiers::COMMAND, egui::Key::Z), again)
            });
            // (while Quitar con IA or a fill runs on the page its document is theirs: an undo in the middle closed the
            // app; said, as the panel's buttons say it, and taken once it ends)
            if (back || again) && app.editor.long_busy() {
                app.state.toast("Espera a que termine lo que está corriendo para deshacer".to_string(), false);
            } else {
                if back {
                    app.editor.undo(false);
                }
                if again {
                    app.editor.undo(true);
                }
            }
        }
        cmds.extend(super::flow::keys(app, ui));
        // (Alt+↑ / Alt+↓: Revisión's problems, from any step; while typing they're Capishot's leading)
        if !app.state.review_stops().is_empty() {
            let (up, down) = ui.input_mut(|i| (i.consume_key(egui::Modifiers::ALT, egui::Key::ArrowUp), i.consume_key(egui::Modifiers::ALT, egui::Key::ArrowDown)));
            if up {
                cmds.extend(app.state.review_next(-1));
            }
            if down {
                cmds.extend(app.state.review_next(1));
            }
        }
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::SHIFT, egui::Key::O)) {
            cmds.extend(app.state.toggle_strip());
        }
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::O)) {
            cmds.extend(app.state.toggle_panels());
        }
        // (H: the hand again, from any tool of the panel)
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::H)) {
            let live = app.state.nav.layer.clone();
            let (a, b) = (app.editor.set_clean_tool(None), app.editor.set_text_tool(None, &live));
            if let Err(e) = a.and(b) {
                app.editor.saved = Some((false, e));
            }
        }
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::F)) {
            if ready {
                app.editor.set_full(true, capishot_theme(app));
            } else {
                app.editor.after_open.full = true;
            }
        }
        // (in Limpieza, D is the colours')
        if app.state.step().id != "clean"
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::D))
            && app.state.panes_shown(&pane_views(app)).len() > 1
        {
            cmds.extend(app.state.toggle_stacked());
        }
        // (a text selected: the arrows are its, not the pages')
        let moving = super::type_panel::keys(app, ui);
        // (Supr and Retroceso on Limpieza's selection: Restaurar de la base; nothing selected, nothing)
        let delete = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Delete) | i.consume_key(egui::Modifiers::NONE, egui::Key::Backspace));
        if delete
            && app.state.pg.step == "clean"
            && app.editor.has_selection()
            && let Err(e) = app.editor.restore_selection()
        {
            app.editor.saved = Some((false, e));
        }
        let (left, right, zero) = ui.input(|i| (i.key_pressed(egui::Key::ArrowLeft), i.key_pressed(egui::Key::ArrowRight), i.key_pressed(egui::Key::Num0)));
        if left && !moving {
            step(app, -1);
        }
        if right && !moving {
            step(app, 1);
        }
        if zero {
            zoom_fit(app);
        }
        const NUMS: [egui::Key; 9] = [
            egui::Key::Num1,
            egui::Key::Num2,
            egui::Key::Num3,
            egui::Key::Num4,
            egui::Key::Num5,
            egui::Key::Num6,
            egui::Key::Num7,
            egui::Key::Num8,
            egui::Key::Num9,
        ];
        // (with Buscar fuente's options on the panel, the digits choose among them)
        let picking = !app.editor.panel.find.options.is_empty();
        if let Some(i) = NUMS.iter().position(|k| ui.input(|inp| inp.modifiers.is_none() && inp.key_pressed(*k))).filter(|_| !picking)
            && let Some(s) = steps.get(i)
        {
            app.state.set_step(&s.id, true);
        }
    }

    // ---- the chapter's pages, as a strip under the page, and the step's side panel; hidden, the panel still runs out of
    // sight: its keys choose the tools and its saves go
    let side_cmds = if app.state.prefs.panels_hidden || app.state.prefs.side_folded {
        if !app.state.prefs.panels_hidden {
            // (folded to a rail, the owner's ask: the page wider, the panel a click away)
            if app.state.prefs.strip_at == pagestate::StripAt::Bottom {
                cmds.extend(strip(app, ui, &p, &ch));
            }
            let rail = egui::Frame::new().fill(theme::panel()).inner_margin(egui::Margin::symmetric(4, 8)).stroke(egui::Stroke::new(1.0, theme::line()));
            egui::Panel::right("page-side-rail").frame(rail).exact_size(36.0).resizable(false).show(ui, |ui| {
                if theme::Btn::icon_only("panel-right-open", "Mostrar el panel").size(theme::Size::Sm).show(ui).clicked() {
                    app.state.prefs.side_folded = false;
                    cmds.push(Cmd::KeepPrefs);
                }
            });
        }
        let area = ui.available_rect_before_wrap();
        let away = egui::Rect::from_min_size(egui::pos2(area.right() + 1.0, area.top()), Vec2::new(SIDE_W, area.height()));
        super::page_side::draw(app, &mut ui.new_child(egui::UiBuilder::new().max_rect(away).invisible()))
    } else {
        if app.state.prefs.strip_at == pagestate::StripAt::Bottom {
            cmds.extend(strip(app, ui, &p, &ch));
        }
        let side = egui::Frame::new()
            .fill(theme::panel())
            .inner_margin(egui::Margin { left: 12, right: 12, top: 8, bottom: 8 })
            .stroke(egui::Stroke::new(1.0, theme::line()));
        // (in a child of its own: a row that runs past the panel for one frame, its width still last frame's, doesn't move the
        // panel, and with it the canvas under the press that frame carries)
        let drawn = |ui: &mut egui::Ui| {
            let (at, layout) = (ui.max_rect(), *ui.layout());
            let _t = crate::telemetry::stage(crate::telemetry::Part::Panel);
            super::page_side::draw(app, &mut ui.new_child(egui::UiBuilder::new().max_rect(at).layout(layout)))
        };
        egui::Panel::right("page-side").frame(side).exact_size(SIDE_W).resizable(false).show(ui, drawn).inner
    };
    cmds.extend(side_cmds);

    // ---- the page
    cmds.extend(super::flow::run_tick(app));
    for k in std::mem::take(&mut app.state.ops_elsewhere) {
        app.editor.forget_ahead(&k);
    }
    // (this page on screen: the next two and the one before, for the next key's turn)
    if app.editor.open.as_ref().is_some_and(|o| o.ready.is_some()) {
        let (client, ctx) = (app.client.clone(), ui.ctx().clone());
        pictures_around(app, ui, &p, &ch, at);
        let (want, asks) = pages_around(app, &p, &ch, at);
        app.editor.read_ahead(&client, &ctx, &want);
        cmds.extend(asks);
    }
    text_pieces_bar(app, ui);
    cmds.extend(canvas(app, ui, &p, &ch, &pg, at));
    cmds
}

/// Selección de texto in hand: its options over the canvas, as Capishot has them (the bar on the canvas is the other half).
fn text_pieces_bar(app: &mut CapikomaApp, ui: &mut egui::Ui) {
    #[cfg(not(target_arch = "wasm32"))]
    if app.editor.open.is_some() && app.editor.clean_tool == Some(crate::editor::CleanTool::TextPieces) && app.state.step().id == "clean" {
        app.state.pieces_bar = true;
        // (Esc with Opciones open is for Opciones: Capishot's bar on the canvas takes it as Hecho)
        if egui::Popup::is_any_open(ui.ctx()) && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            egui::Popup::close_all(ui.ctx());
        }
        let frame = egui::Frame::new().fill(theme::bg()).inner_margin(egui::Margin::symmetric(14, 0));
        let said = egui::Panel::top("text-pieces-options").frame(frame).exact_size(TOOL_OPTIONS_H).show(ui, |ui| {
            ui.style_mut().spacing.scroll = egui::style::ScrollStyle { bar_width: 4.0, ..egui::style::ScrollStyle::floating() };
            egui::ScrollArea::horizontal()
                .id_salt("text-pieces-options")
                .auto_shrink([false, false])
                .show(ui, |ui| ui.horizontal_centered(|ui| app.editor.text_pieces_options(ui)).inner)
                .inner
        });
        if let Some(said) = said.inner {
            app.state.toast(said, false);
        }
    }
}

/// The views this page can show in a pane (panes.rs `available`).
pub fn pane_views(app: &CapikomaApp) -> Vec<String> {
    crate::panes::available(app.state.pg.data.ready().map(|d| d.real_up()), &app.state.langs().1)
}

/// The bar's views (each one's button turns its pane on or off, Shift+click or a double click shows only it), the
/// panes' direction. Each step remembers the columns chosen.
fn panes_bar(app: &mut CapikomaApp, ui: &mut egui::Ui, fit: usize) -> Vec<Cmd> {
    let mut cmds = vec![];
    let exists = pane_views(app);
    let tabs = app.state.pane_tabs();
    let shown = app.state.panes_shown(&exists);
    let many = shown.len() > 1;
    // (with room, in words; else the icon says it and the tooltip the rest)
    let wide = fit < BAR_ICONS;
    let stacked = app.state.prefs.panes_stacked;
    let tip_dir = match (stacked, app.state.step().id == "clean") {
        (true, false) => "Paneles apilados. Clic para verlos lado a lado (D)",
        (false, false) => "Paneles lado a lado. Clic para apilarlos (D)",
        (true, true) => "Paneles apilados. Clic para verlos lado a lado",
        (false, true) => "Paneles lado a lado. Clic para apilarlos",
    };
    let why_dir = (!many).then_some("Con dos paneles o más");
    let (ic_dir, say_dir) = if stacked { ("rows-2", "Apilado") } else { ("columns-2", "Lado a lado") };
    if theme::Btn::secondary(if wide { say_dir } else { "" }).icon(ic_dir).tip(tip_dir).disabled(why_dir).show(ui).clicked() {
        cmds.extend(app.state.toggle_stacked());
    }
    ui.add_space(8.0);
    let names: Vec<String> = tabs.iter().map(|l| view_label(app, l)).collect();
    let narrow = fit >= BAR_VIEW_ICONS;
    let tips: Vec<String> = tabs
        .iter()
        .map(|l| {
            let there = if exists.contains(l) { "" } else { " Esta página no la tiene." };
            format!("{}: mostrar u ocultar. Mayús+clic o doble clic: solo esta.{there}", view_tip(app, l))
        })
        .collect();
    let items: Vec<(Seg, &str, bool)> = names
        .iter()
        .zip(&tabs)
        .zip(&tips)
        .map(|((n, l), t)| {
            let seg = match view_icon(l).filter(|_| narrow) {
                Some(ic) => Seg::Icon(ic),
                None if exists.contains(l) => Seg::Text(n.as_str()),
                None => Seg::Faint(n.as_str()),
            };
            (seg, t.as_str(), shown.contains(l))
        })
        .collect();
    if let Some(i) = theme::group(ui, &items) {
        let solo = ui.input(|k| k.modifiers.shift || k.pointer.button_double_clicked(egui::PointerButton::Primary));
        cmds.extend(app.state.toggle_pane(&tabs[i], solo, &exists));
    }
    cmds
}

/// A view's button on this page: Upscale says how many times ("Upscale 2x").
fn view_label(app: &CapikomaApp, l: &str) -> String {
    match (l, app.state.pg.data.ready()) {
        ("up", Some(d)) => match (d.raw_size, d.up_size) {
            (Some(r), Some(u)) if u[0] as f64 > r[0] as f64 * 1.01 => format!("Escalada {}", crate::flow::times_short(u[0] as f64 / r[0] as f64)),
            _ => layer_name(l),
        },
        _ => layer_name(l),
    }
}

/// What a view is on this page: the base's state on Upscale, an upscale on its way on Raw.
fn view_tip(app: &CapikomaApp, l: &str) -> String {
    let d = app.state.pg.data.ready();
    match l {
        "up" if d.is_some_and(|d| d.real_up()) => {
            d.map(|d| crate::flow::scaled_words(d.raw_size, d.up_size, d.base_source.as_deref())).unwrap_or_default()
        }
        "raw" => match app.state.pg.page_jobs().iter().find(|j| j.active() && j.is_upscale()) {
            Some(j) => format!("{}. {}", layer_tip(l), crate::flow::upscale_now_words(j)),
            None => layer_tip(l),
        },
        _ => layer_tip(l),
    }
}

/// A view's icon when the bar has no room for its word (a language keeps its two letters).
fn view_icon(l: &str) -> Option<&'static str> {
    match l {
        "raw" => Some("images"),
        "up" => Some("sparkles"),
        "clean" => Some("eraser"),
        _ => None,
    }
}

// What gives way when the bar doesn't fit, in order: the words of the views' direction and Capishot completo, the zoom's
// percent, the words of the other steps, the views' words, the open step's words, the page's "1 de 8".
const BAR_ICONS: usize = 1;
const BAR_NO_ZOOM: usize = 2;
const BAR_OTHER_STEPS: usize = 3;
const BAR_VIEW_ICONS: usize = 4;
const BAR_ALL_STEPS: usize = 5;
const BAR_NO_COUNT: usize = 6;

/// The first level whose width fits; the last if none does.
fn first_that_fits(widths: &[f32], avail: f32) -> usize {
    widths.iter().position(|w| *w <= avail).unwrap_or(widths.len().saturating_sub(1))
}

/// The bar's level at this width, from what each of its parts measures now.
fn bar_fit(app: &CapikomaApp, ui: &egui::Ui, steps: &[Step], states: &[StepState], at: usize, count: usize) -> usize {
    let on = &app.state.pg.step;
    let steps_w = |level: usize| {
        let looks = step_looks(steps, states, on, level);
        let items: Vec<(Seg, &str, bool)> =
            steps.iter().zip(&looks).map(|(s, (ic, tint, label, tip))| (Seg::IconText(ic, *tint, label.as_str()), tip.as_str(), s.id == *on)).collect();
        theme::group_width(ui, &items)
    };
    let exists = pane_views(app);
    let tabs = app.state.pane_tabs();
    let views_w = |level: usize| {
        let names: Vec<String> = tabs.iter().map(|l| view_label(app, l)).collect();
        let items: Vec<(Seg, &str, bool)> = tabs
            .iter()
            .zip(&names)
            .map(|(l, n)| {
                let seg = match view_icon(l).filter(|_| level >= BAR_VIEW_ICONS) {
                    Some(ic) => Seg::Icon(ic),
                    None if exists.contains(l) => Seg::Text(n.as_str()),
                    None => Seg::Faint(n.as_str()),
                };
                (seg, "", false)
            })
            .collect();
        theme::group_width(ui, &items)
    };
    let word = |ic: &str, w: &str, level: usize| theme::Btn::secondary(if level < BAR_ICONS { w } else { "" }).icon(ic).measure(ui).x;
    let page_word = ui.painter().layout_no_wrap(format!("{} de {count}", at + 1), egui::FontId::proportional(theme::fs_sm()), theme::muted()).size().x;
    let back = theme::group_width(ui, &[(Seg::Icon("chevron-left"), "", false)]);
    let arrows = theme::group_width(ui, &[(Seg::Icon("chevron-left"), "", false), (Seg::Icon("chevron-right"), "", false)]);
    let zoom = theme::group_width(ui, &[(Seg::Icon("zoom-out"), "", false), (Seg::Icon("zoom-in"), "", false), (Seg::Icon("maximize"), "", false)]);
    let gap = ui.spacing().item_spacing.x;
    let widths: Vec<f32> = (0..=BAR_NO_COUNT)
        .map(|level| {
            let count_w = if level < BAR_NO_COUNT { page_word + gap } else { 0.0 };
            let zoom_w = if level < BAR_NO_ZOOM { 58.0 + gap } else { 0.0 };
            // (the widgets' own gaps, the spaces the bar leaves on purpose, and a margin of air between both sides)
            back + 8.0
                + arrows
                + count_w
                + 12.0
                + steps_w(level)
                + 24.0
                + views_w(level)
                + 8.0
                + word("columns-2", "Lado a lado", level)
                + 8.0
                + word("app-window", "Capishot completo", level)
                + 8.0
                + word("expand", "", level)
                + 8.0
                + zoom_w
                + zoom
                + gap * 9.0
        })
        .collect();
    first_that_fits(&widths, ui.available_width())
}

/// Capishot completo's colours: the app's theme, or Capishot's own (Preferencias).
fn capishot_theme(app: &CapikomaApp) -> capishot_host::view::FullTheme {
    if app.state.prefs.capishot_theme { capishot_host::view::FullTheme::Capishot } else { capishot_host::view::FullTheme::Host }
}

/// Each step's look on the bar: its state's icon (running, waiting for Manga LaMa, approved, done, or its own), its words
/// with its open notes counted (none when the bar has no room: the tooltip says all of it), its tooltip.
fn step_looks(steps: &[Step], states: &[StepState], on: &str, fit: usize) -> Vec<(&'static str, egui::Color32, String, String)> {
    let mut looks = vec![];
    for (i, (s, st)) in steps.iter().zip(states).enumerate() {
        let (ic, tint) = if st.running {
            (theme::AT_WORK, theme::text())
        } else if st.waiting > 0 {
            ("clock", theme::stale())
        } else if st.approved {
            ("badge-check", theme::ok())
        } else if st.done {
            ("circle-check", theme::st_ok())
        } else {
            (s.icon, if s.id == on { theme::text() } else { theme::muted() })
        };
        let words = fit < BAR_OTHER_STEPS || (s.id == on && fit < BAR_ALL_STEPS);
        // (narrow: each keeps its initial, a language step its code, so the tabs never read as the same icon four times)
        let label = match (words, st.notes) {
            (false, _) => step_short(s),
            (true, 0) => s.label.clone(),
            (true, n) => format!("{}  {n}", s.label),
        };
        let tip = format!(
            "{} ({}): {}{}{}{}",
            s.title,
            i + 1,
            s.what,
            if st.approved {
                ", aprobado"
            } else if st.done {
                ", hecho, sin aprobar"
            } else {
                ""
            },
            match st.waiting {
                0 => String::new(),
                1 => ", 1 fragmento espera Manga LaMa".into(),
                n => format!(", {n} fragmentos esperan Manga LaMa"),
            },
            match st.notes {
                0 => String::new(),
                1 => ", 1 comentario abierto".into(),
                n => format!(", {n} comentarios abiertos"),
            }
        );
        looks.push((ic, tint, label, tip));
    }
    looks
}

/// A step in a letter or two when the bar is narrow: Base B, Limpieza L, a language its code, Revisión R.
pub fn step_short(s: &Step) -> String {
    match &s.lang {
        Some(l) => l.to_uppercase(),
        None => s.label.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default(),
    }
}

/// The steps as tabs. -> the step clicked.
fn step_tabs(ui: &mut egui::Ui, steps: &[Step], states: &[StepState], on: &str, fit: usize) -> Option<String> {
    let looks = step_looks(steps, states, on, fit);
    let items: Vec<(Seg, &str, bool)> =
        steps.iter().zip(&looks).map(|(s, (ic, tint, label, tip))| (Seg::IconText(ic, *tint, label.as_str()), tip.as_str(), s.id == on)).collect();
    theme::group(ui, &items).map(|i| steps[i].id.clone())
}

/// The chapter's pages as thumbnails in a row (dragged with the mouse or scrolled), the open one marked; a click opens
/// it. Folded (its button, Mayús+O): a thin row of the pages' names, their steps' hairlines and who is on each.
fn strip(app: &mut CapikomaApp, ui: &mut egui::Ui, p: &str, ch: &str) -> Vec<Cmd> {
    let mut cmds = vec![];
    let Some(pages) = app.state.nav.pages.ready().map(|c| c.pages.clone()) else { return cmds };
    let frame = egui::Frame::new().fill(theme::bg()).inner_margin(egui::Margin::symmetric(14, 8)).stroke(egui::Stroke::new(1.0, theme::line()));
    let marks = page_marks(app, p, ch);
    let folded = app.state.prefs.strip_folded;
    let fold_tip = if folded { "Mostrar la tira de páginas (Mayús+O)" } else { "Plegar la tira de páginas: la página gana su alto (Mayús+O)" };
    let high = if folded { FOLDED_H } else { THUMB_H + 38.0 };
    egui::Panel::bottom("page-strip").frame(frame).exact_size(high).show(ui, |ui| {
        ui.horizontal(|ui| {
            // (the fold, always at the strip's left, where it is in both states)
            let b = theme::Btn::icon_only(if folded { "chevron-up" } else { "chevron-down" }, fold_tip).size(theme::Size::Sm);
            if b.show(ui).clicked() {
                cmds.extend(app.state.toggle_strip());
            }
            egui::ScrollArea::horizontal().scroll_source(egui::scroll_area::ScrollSource::ALL).auto_shrink([false, true]).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    for (i, s) in pages.iter().enumerate() {
                        if folded {
                            mini_tile(app, ui, p, ch, i, &s.page, &marks[i]);
                        } else {
                            ui.vertical(|ui| tile(app, ui, p, ch, i, s, &marks[i], THUMB_H));
                        }
                    }
                });
            });
        });
    });
    cmds
}

/// The strip as a tab of the side panel (Preferencias, Tira de páginas: Panel derecho): the same tiles in a grid.
pub fn pages_tab(app: &mut CapikomaApp, ui: &mut egui::Ui) {
    let Some((p, ch, _)) = crate::pagestate::split_key(&app.state.pg.key) else { return };
    let Some(pages) = app.state.nav.pages.ready().map(|c| c.pages.clone()) else { return };
    let marks = page_marks(app, &p, &ch);
    let high = THUMB_H * 1.25;
    let cols = ((ui.available_width() + 10.0) / (high * 0.75 + 10.0)).floor().max(1.0) as usize;
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        for (row, chunk) in pages.chunks(cols).enumerate() {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                for (k, s) in chunk.iter().enumerate() {
                    let i = row * cols + k;
                    ui.allocate_ui_with_layout(Vec2::new(high * 0.75, high + 24.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                        tile(app, ui, &p, &ch, i, s, &marks[i], high);
                    });
                }
            });
            ui.add_space(6.0);
        }
    });
}

/// How tall the strip is folded: a row of names with their marks.
const FOLDED_H: f32 = 40.0;

/// A page folded in the strip: its name, its steps' hairline and the faces on it; the open one marked; a click opens it.
fn mini_tile(app: &mut CapikomaApp, ui: &mut egui::Ui, p: &str, ch: &str, i: usize, page: &str, m: &pagestate::PageMark) {
    let on = app.state.nav.page == Some(i);
    let font = egui::FontId::proportional(theme::fs_xs());
    let g = ui.painter().layout_no_wrap(crate::follow::page_short(page), font, if on { theme::text() } else { theme::muted() });
    let face = 14.0;
    let w = (g.size().x + 12.0 + face).max(48.0);
    let (rect, r) = ui.allocate_exact_size(Vec2::new(w, 22.0), egui::Sense::click());
    if on || r.hovered() {
        ui.painter().rect_filled(rect, theme::radius(), if on { theme::raise2() } else { theme::raise() });
    }
    ui.painter().galley(egui::pos2(rect.left() + 5.0, rect.center().y - g.size().y / 2.0 - 2.0), g, theme::text());
    // (the hairline under it, as under a thumbnail)
    mark_steps(ui, egui::Rect::from_min_max(rect.left_top() + Vec2::new(4.0, 0.0), egui::pos2(rect.right() - 4.0, rect.bottom() - 7.0)), m);
    crate::ui::faces::at(app, ui, (p, Some(ch), Some(page)), egui::pos2(rect.right() - 2.0, rect.center().y - 2.0), face, face);
    theme::ring(ui, &r);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, page));
    let tip = format!("{page}\n{}", m.words).trim().to_string();
    let r = r.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand);
    if r.clicked() {
        app.state.pick_page(i);
        app.view = View::default();
    }
    page_menu(app, &r, p, ch, page);
}

/// Files held over a page's tile (the grid's, the strip's): one image dropped there is its raw (overlays::drops).
pub(super) fn over_tile(app: &mut CapikomaApp, ui: &egui::Ui, r: &egui::Response, p: &str, ch: &str, page: &str) {
    let files = ui.input(|i| !i.raw.hovered_files.is_empty() || !i.raw.dropped_files.is_empty());
    let at = ui.input(|i| i.pointer.latest_pos());
    if files && at.is_some_and(|at| r.rect.contains(at)) {
        app.state.shelf.over_tile = Some((p.to_string(), ch.to_string(), page.to_string()));
        ui.painter().rect_stroke(r.rect.expand(3.0), 6.0, egui::Stroke::new(2.0, theme::accent()), egui::StrokeKind::Outside);
    }
}

/// The page's menu (pagemenu.rs) on a right click, or the menu key, on its place in the strip.
fn page_menu(app: &mut CapikomaApp, r: &egui::Response, p: &str, ch: &str, page: &str) {
    let at = if r.secondary_clicked() {
        r.interact_pointer_pos()
    } else if r.has_focus() && crate::ui::library::asks_menu_on(&r.ctx) {
        Some(r.rect.left_bottom())
    } else {
        None
    };
    if let Some(at) = at {
        app.state.menu = Some(crate::state::CtxMenu {
            target: crate::state::Target::Page { work: p.to_string(), chapter: ch.to_string(), page: page.to_string() },
            at: (at.x, at.y),
        });
    }
}

/// One page's thumbnail `h` tall with its name, its marks and the faces on it; the open one framed; a click opens it.
#[allow(clippy::too_many_arguments)]
fn tile(app: &mut CapikomaApp, ui: &mut egui::Ui, p: &str, ch: &str, i: usize, ps: &crate::api::PageStatus, m: &pagestate::PageMark, h: f32) {
    let at = app.state.nav.page;
    let w = theme::thumb_w(ui, h * 0.75);
    let s = ps.page.as_str();
    let url = app.page_url(p, ch, ps, "raw", w);
    let ctx = ui.ctx().clone();
    let tex = match app.images.get(&app.client, &ctx, &url) {
        Tex::Ready(t) => Some(t.clone()),
        _ => None,
    };
    let size = tex.as_ref().map(|t| t.size_vec2()).unwrap_or(Vec2::new(3.0, 4.0));
    let tw = (h * size.x / size.y).clamp(h * 0.4, h * 1.6);
    ui.spacing_mut().item_spacing.y = 8.0;
    let (rect, r) = ui.allocate_exact_size(Vec2::new(tw, h), egui::Sense::click());
    over_tile(app, ui, &r, p, ch, s);
    // (out of the strip's sight: its room kept, nothing drawn; of a chapter of 40 pages a handful show)
    let font = egui::FontId::proportional(theme::fs_xs());
    if !ui.is_rect_visible(rect.expand(8.0)) {
        let high = ui.fonts_mut(|f| f.row_height(&font));
        ui.allocate_exact_size(egui::vec2(rect.width(), high), egui::Sense::hover());
        return;
    }
    let painter = ui.painter();
    painter.rect_filled(rect, 4.0, theme::panel2());
    if let Some(t) = &tex {
        painter.image(t.id(), rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
    }
    let on = at == Some(i);
    if on || r.hovered() {
        painter.rect_stroke(
            rect.expand(2.0),
            5.0,
            egui::Stroke::new(if on { 2.0 } else { 1.0 }, if on { theme::accent() } else { theme::line2() }),
            egui::StrokeKind::Outside,
        );
    }
    mark_steps(ui, rect, m);
    let tr = app.state.translate_state(p, ch, s).cloned();
    if let Some(st) = &tr {
        super::translate::paint_mark(ui, rect, st);
    }
    // (a very tall page's thumbnail: smaller circles, so two still fit)
    let face = if tw < 44.0 { 14.0 } else { 18.0 };
    crate::ui::faces::at(app, ui, (p, Some(ch), Some(s)), egui::pos2(rect.right() - 3.0, rect.top() + face / 2.0 + 3.0), face, rect.width() - 6.0);
    // (a long name fades in its tile's width, the marks keep their room; whole on hover)
    let high = ui.fonts_mut(|f| f.row_height(&font));
    let (row, _) = ui.allocate_exact_size(egui::vec2(rect.width(), high), egui::Sense::hover());
    let room = (rect.width() - m.room()).max(rect.width() * 0.5);
    let (name, cut) = theme::name_faded(ui, row.min, s, font, if on { theme::text() } else { theme::muted() }, room, theme::bg());
    mark_icons(ui, egui::Rect::from_min_max(egui::pos2(name.right() + 4.0, name.top()), egui::pos2(rect.right(), name.bottom())), m);
    // (a page just opened, by the arrows or an agent followed: its thumbnail comes into the strip)
    if on && matches!(app.state.pg.data, crate::state::Load::Loading) {
        r.scroll_to_me(Some(egui::Align::Center));
    }
    // (its name is painted to fade: the tile says it to whoever can't see that)
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, s));
    let mut tip = if cut { format!("{}\n{}", s, m.words) } else { m.words.clone() };
    if let Some(st) = &tr {
        tip = format!("{tip}\n{}", st.words()).trim().to_string();
    }
    let r = r.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand);
    if r.clicked() {
        app.state.pick_page(i);
        app.view = View::default();
    }
    page_menu(app, &r, p, ch, s);
}

/// Every page's state: what the chapter says of them and the jobs at work (the live stream's, and the open page's).
pub fn page_marks(app: &CapikomaApp, p: &str, ch: &str) -> Vec<pagestate::PageMark> {
    let Some(c) = app.state.nav.pages.ready() else { return vec![] };
    let all = app.state.steps();
    let jobs: Vec<&crate::api::Job> =
        app.state.jobs.active.values().chain(app.state.pg.jobs.values().filter(|j| j.active())).filter(|j| j.project == p && j.chapter == ch).collect();
    c.pages
        .iter()
        .map(|s| {
            let mine: Vec<&crate::api::Job> = jobs.iter().copied().filter(|j| j.page == s.page).collect();
            let open = app.state.nav.page.and_then(|i| c.pages.get(i)).is_some_and(|o| o.page == s.page);
            // (the open page as it is now, the others as api/chapter last said)
            let here: Option<pagestate::Counts> = app
                .state
                .pg
                .data
                .ready()
                .filter(|_| open)
                .and_then(|d| d.layers.as_ref())
                .map(|l| l.groups.iter().map(|(g, v)| (g.clone(), v.children.len())).collect());
            let counts = here.as_ref().or_else(|| c.counts.get(&s.page));
            pagestate::page_mark(s, counts, c.reviews.get(&s.page), c.open_notes.get(&s.page).copied().unwrap_or(0), &mine, &all)
        })
        .collect()
}

/// A hairline under the thumbnail, clear of the open page's frame, a piece per step: approved in the step bar's green, done in its quieter one, what's
/// missing barely there. Nothing on a page that hasn't started.
pub fn mark_steps(ui: &egui::Ui, thumb: egui::Rect, m: &pagestate::PageMark) {
    if !m.started() {
        return;
    }
    let n = m.steps.len() as f32;
    let gap = 2.0;
    let w = (thumb.width() - gap * (n - 1.0)) / n;
    for (i, s) in m.steps.iter().enumerate() {
        let x = thumb.left() + i as f32 * (w + gap);
        let c = match s {
            pagestate::Mark::Approved => theme::ok(),
            pagestate::Mark::Done => theme::st_ok().gamma_multiply(0.7),
            pagestate::Mark::Missing => theme::line2(),
        };
        ui.painter().rect_filled(egui::Rect::from_min_size(egui::pos2(x, thumb.bottom() + 5.0), Vec2::new(w, 2.0)), 0.0, c);
    }
}

/// Beside the page's name, on the right, what the hairline can't say: at work, waiting, approved, its comments.
pub fn mark_icons(ui: &egui::Ui, row: egui::Rect, m: &pagestate::PageMark) {
    const S: f32 = 11.0;
    let mut x = row.right();
    let y = row.center().y;
    // (the open comments: how many, beside their icon)
    if m.notes > 0 {
        let g = ui.painter().layout_no_wrap(m.notes.to_string(), egui::FontId::proportional(theme::fs_xs()), theme::stale());
        if x - g.size().x - S >= row.left() {
            x -= g.size().x;
            ui.painter().galley(egui::pos2(x, y - g.size().y / 2.0), g, theme::stale());
            x -= 2.0;
            theme::icon("message-square", S, theme::stale()).paint_at(ui, egui::Rect::from_center_size(egui::pos2(x - S / 2.0, y), Vec2::splat(S)));
            x -= S + 3.0;
        }
    }
    let mut put = |ui: &egui::Ui, name: &str, tint: egui::Color32| {
        if x - S >= row.left() {
            theme::paint_state_icon(ui, name, egui::Rect::from_center_size(egui::pos2(x - S / 2.0, y), Vec2::splat(S)), tint);
            x -= S + 3.0;
        }
    };
    if m.running {
        put(ui, theme::AT_WORK, theme::text());
    } else if m.queued {
        put(ui, "clock", theme::stale());
    } else if m.approved {
        put(ui, "badge-check", theme::ok());
    }
    // (scaled: how many times, small, its words in the tooltip)
    if let Some(t) = &m.scaled {
        let g = ui.painter().layout_no_wrap(t.clone(), egui::FontId::proportional(theme::fs_xs()), theme::muted());
        if x - g.size().x >= row.left() {
            ui.painter().galley(egui::pos2(x - g.size().x, y - g.size().y / 2.0), g, theme::muted());
        }
    }
}

/// The page in Capishot's canvas once its documents are open (a page with its PSD), in as many panes as views are on:
/// the active one live, the others drawn at its camera (panes_view.rs); meanwhile, and for a page with only its raw,
/// the server's pictures of the views.
fn canvas(app: &mut CapikomaApp, ui: &mut egui::Ui, p: &str, ch: &str, pg: &crate::api::PageStatus, at: usize) -> Vec<Cmd> {
    let key = format!("{p}/{ch}/{}", pg.page);
    // (its data first: it says which pictures, their signatures, the fonts its texts use; an answer that failed doesn't hold it up)
    if pg.mask && !matches!(app.state.pg.data, crate::state::Load::Loading) {
        let data = app.state.pg.data.ready().cloned();
        let urls = editor_urls(app, p, ch, &pg.page, pg, data.as_deref());
        let ctx = ui.ctx().clone();
        app.editor.want(&app.client, &ctx, &key, pg.stamp, urls, data.as_deref());
    }
    let (client, ctx) = (app.client.clone(), ui.ctx().clone());
    let opened = app.editor.receive(&client, &ctx);
    let open = app.editor.open.is_some();
    if opened {
        // (what the person did on the picture, now on the documents)
        let ppp = ui.ctx().pixels_per_point();
        if let Some(size) = app.editor.page_size()
            && let Some((zoom, center)) = std::mem::take(&mut app.view).camera(Vec2::new(size.0 as f32, size.1 as f32), ppp)
        {
            app.editor.carry_view(zoom, center);
        }
        app.picture_zoom = None;
    }
    if !app.state.pg.ops_in.is_empty() && open {
        let ops = std::mem::take(&mut app.state.pg.ops_in);
        app.editor.apply_ops(&ops);
    }
    let exists = pane_views(app);
    let shown = app.state.panes_shown(&exists);
    let area = ui.available_rect_before_wrap();
    let rects = crate::panes::rects(area, shown.len(), app.state.prefs.panes_stacked);
    let mut live = crate::panes::active(&app.state.nav.layer, &shown, &exists);
    // a press on another pane makes it the active one before Capishot reads this frame's input, so that press is its
    // first work there; a tool in hand stays on its pane, whichever was clicked
    let held = app.editor.clean_tool.is_some() || app.editor.text_tool().is_some() || app.editor.paste.is_some();
    if open && !held && ui.input(|i| i.pointer.any_pressed()) {
        let hit = shown.iter().zip(&rects).find(|(v, r)| exists.contains(*v) && ui.rect_contains_pointer(**r));
        if let Some((v, _)) = hit {
            live = v.clone();
        }
    }
    app.state.nav.layer = live.clone();
    // (the Limpieza's tools are for the clean view, the Textos' for a language: another view live, the hand again)
    if live != "clean" && app.editor.clean_tool.is_some() {
        let _ = app.editor.set_clean_tool(None);
    }
    if app.editor.was_live != live && !app.state.langs().1.contains(&live) && app.editor.text_tool().is_some() {
        let _ = app.editor.set_text_tool(None, &live);
    }
    app.editor.was_live.clone_from(&live);
    let panes: Vec<(String, egui::Rect)> = shown.iter().cloned().zip(rects.iter().copied()).collect();
    if open {
        app.editor.among_panes(panes.len(), ui.rect_contains_pointer(area));
        {
            let _t = crate::telemetry::stage(crate::telemetry::Part::Show);
            app.editor.show(&live);
        }
        let mut cmds = after_open(app, &exists);
        if app.editor.shown().is_some() {
            let rect = panes.iter().find(|(v, _)| *v == live).map_or(area, |(_, r)| *r);
            super::follow::tick(app, ui, rect, &key);
            // (before Capishot: with the tool in hand a press on the page is the tool's)
            super::font_find::over_panes(app, ui, area, &panes, p, ch, &pg.page);
            super::genfill::over_pane(app, ui, rect);
            let client = app.client.clone();
            let asked = {
                let _t = crate::telemetry::stage(crate::telemetry::Part::Canvas);
                app.editor.ui(ui, rect, &client)
            };
            app.window(ui.ctx(), asked);
            // (its document drawn in pieces at first, see-through meanwhile: the server's picture of the view over it
            // until Capishot says it is complete)
            if app.editor.live_incomplete() {
                let data = app.state.pg.data.ready().cloned();
                let url = picture_of_page(app, p, ch, &pg.page, picture_of(pg, &live), PAGE_W, pg.stamp, data.as_deref());
                let last = format!("{p}/{ch}/{}/{live}", pg.page);
                let ctx = ui.ctx().clone();
                if let Standin::Shown(t) = app.images.standin(&app.client, &ctx, url.as_deref(), &last)
                    && let Some(q) = app.editor.pane_page_quad(&live, rect)
                {
                    crate::panes_view::draw_quad(ui, rect, t.id(), q);
                }
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
            }
            super::follow::overlay(app, ui, rect, &key);
            let ctx = ui.ctx().clone();
            {
                let _t = crate::telemetry::stage(crate::telemetry::Part::Panes);
                app.editor.panes_tick(&ctx, &panes, &live);
            }
            {
                let _t = crate::telemetry::stage(crate::telemetry::Part::Others);
                for (view, r) in panes.iter().filter(|(v, _)| *v != live) {
                    other_pane(app, ui, p, ch, pg, view, *r, exists.contains(view));
                }
            }
            pane_marks(app, ui, pg, &panes, &live, &exists);
            super::type_panel::highlight(app, ui, &panes);
            super::type_panel::cut_marks(app, ui, &panes);
            cmds.extend(super::flow::overlay(app, ui, &panes, &live));
            super::masks::overlay(app, ui, &panes, &live);
            return cmds;
        }
        return cmds;
    }
    pictures(app, ui, p, ch, pg, at, &panes, &exists, &live);
    pane_marks(app, ui, pg, &panes, &live, &exists);
    vec![]
}

/// What was asked while the page's documents got ready, now that they are: the tool taken with its key, the click with a guion
/// entry waiting.
fn after_open(app: &mut CapikomaApp, exists: &[String]) -> Vec<Cmd> {
    let mut cmds = vec![];
    let lang = app.state.nav.layer.clone();
    if let Some(t) = app.editor.after_open.clean_tool.take() {
        cmds.extend(app.state.work_in_pane("clean", exists));
        if let Err(e) = app.editor.set_clean_tool(Some(t)) {
            app.editor.saved = Some((false, e));
        }
    }
    if let Some(t) = app.editor.after_open.text_tool.take()
        && let Err(e) = app.editor.set_text_tool(Some(t), &lang)
    {
        app.state.toast(e, true);
    }
    if let Some(f) = app.editor.after_open.click.take()
        && let Some((w, h)) = app.editor.page_size()
    {
        let at = [f[0] * f64::from(w), f[1] * f64::from(h)];
        if let Some(paste) = app.editor.paste.take() {
            app.editor.placed_entry = paste.index;
            match app.editor.paste_at(at, None, &paste) {
                Ok(true) => app.editor.told.push((false, "No había globo ahí: quedó como texto donde hiciste clic".into())),
                Ok(false) => {}
                Err(e) => app.editor.told.push((true, format!("No se pudo pegar la entrada: {e}"))),
            }
        } else if app.editor.link_arm.is_some() {
            app.editor.link_click(at);
        }
    }
    cmds
}

/// A picture of the page by what it shows, for a whole page's size: the raw, the upscale and the clean view by the signature of
/// their pixels (a save that only touched texts is the same picture; None until the page's data says it), anything else by
/// the page's stamp.
#[allow(clippy::too_many_arguments)]
fn picture_of_page(app: &CapikomaApp, p: &str, ch: &str, pg: &str, layer: &str, w: u32, stamp: u64, data: Option<&crate::api::PageData>) -> Option<String> {
    let v = match layer {
        "raw" | "up" | "clean" => data?.views[layer].as_str().map_or_else(|| stamp.to_string(), str::to_string),
        _ => stamp.to_string(),
    };
    Some(app.picture_url(p, ch, pg, layer, w, &v))
}

/// What Capishot's canvas needs of a page.
fn editor_urls(app: &CapikomaApp, p: &str, ch: &str, pg_name: &str, pg: &crate::api::PageStatus, data: Option<&crate::api::PageData>) -> crate::editor::Urls {
    let pic = |layer: &str| picture_of_page(app, p, ch, pg_name, layer, FULL_W, pg.stamp, data).unwrap_or_else(|| app.page_url(p, ch, pg, layer, FULL_W));
    let up = data.is_some_and(crate::api::PageData::real_up);
    crate::editor::Urls {
        kit: app.client.url("api/kit", &[("p", p.to_string()), ("ch", ch.to_string()), ("pg", pg.page.clone()), ("v", pg.stamp.to_string())]),
        raw: pic("raw"),
        clean: (pg.clean != crate::api::Stage::Missing).then(|| pic("clean")),
        up: up.then(|| pic("up")),
        fonts: data.map_or(vec![], crate::api::PageData::text_fonts),
    }
}

/// The pages a key away from page `at`, the next first (A and N go that way), those with a PSD: what the editor reads ahead
/// of those whose data is here (it says if the base is an upscale), and the data asked of the others.
fn pages_around(app: &mut CapikomaApp, p: &str, ch: &str, at: usize) -> (Vec<(String, crate::editor::Urls)>, Vec<Cmd>) {
    let near: Vec<crate::api::PageStatus> = app
        .state
        .nav
        .pages
        .ready()
        .map_or(vec![], |c| crate::flow::around(at, c.pages.len()).into_iter().filter_map(|i| c.pages.get(i).cloned()).filter(|s| s.mask).collect());
    let keys: Vec<String> = near.iter().map(|s| format!("{p}/{ch}/{}", s.page)).collect();
    app.state.ahead_pages.retain(|k, _| keys.contains(k));
    let (mut want, mut asks) = (vec![], vec![]);
    for (s, key) in near.iter().zip(keys) {
        // (the data a step behind the chapter's list: asked again)
        match app.state.ahead_pages.get(&key).map(|d| d.as_ref().map(|d| d.status.as_ref().map_or(0, |x| x.stamp))) {
            Some(None) => {}
            Some(Some(stamp)) if stamp >= s.stamp => {
                let d = app.state.ahead_pages.get(&key).cloned().flatten();
                want.push((key, editor_urls(app, p, ch, &s.page, s, d.as_ref())));
            }
            _ => {
                app.state.ahead_pages.insert(key.clone(), None);
                asks.push(Cmd::PageAhead { key, p: p.to_string(), ch: ch.to_string(), pg: s.page.clone() });
            }
        }
    }
    (want, asks)
}

/// A pane that isn't the live canvas: the view at the live canvas's camera (the server's picture until its own is
/// ready), its wheel and, with a tool in hand on the live pane, its drag move them all; a guion entry waiting for its
/// balloon goes where it's clicked here too.
#[allow(clippy::too_many_arguments)]
fn other_pane(app: &mut CapikomaApp, ui: &mut egui::Ui, p: &str, ch: &str, pg: &crate::api::PageStatus, view: &str, rect: egui::Rect, there: bool) {
    ui.painter().rect_filled(rect, 0.0, theme::host_theme().pasteboard);
    // (a colour picker's dropper takes from this pane too, as from the live one: the raw's letters' colour from the raw)
    if there {
        app.editor.dropper_pane(ui.ctx(), view, rect);
    }
    let resp = ui.interact(rect, egui::Id::unique(("pane", view)), egui::Sense::click_and_drag());
    let ppp = ui.ctx().pixels_per_point();
    if resp.hovered() {
        let (zoom, scroll, pointer) = ui.input(|i| (i.zoom_delta(), i.smooth_scroll_delta, i.pointer.hover_pos()));
        let factor = zoom * (scroll.y / 400.0).exp();
        if (factor - 1.0).abs() > 1e-4
            && let Some(at) = pointer
        {
            app.editor.zoom_in_pane(rect, at, factor, ppp);
        }
    }
    if resp.dragged() {
        app.editor.pan_panes(resp.drag_delta(), ppp);
    }
    if app.editor.link_arm.is_some() && resp.hovered() {
        crate::editor::hint_label(ui.ctx(), crate::editor::LINK_HINT);
    }
    if resp.clicked()
        && app.editor.link_arm.is_some()
        && let Some(at) = resp.interact_pointer_pos().and_then(|q| app.editor.page_point_in_pane(rect, q))
    {
        app.editor.link_click(at);
    } else if resp.clicked()
        && let Some(paste) = app.editor.paste.clone()
        && let Some(at) = resp.interact_pointer_pos().and_then(|q| app.editor.page_point_in_pane(rect, q))
    {
        app.editor.paste = None;
        match app.editor.paste_at(at, None, &paste) {
            Ok(true) => app.editor.told.push((false, "No había globo ahí: quedó como texto donde hiciste clic".into())),
            Ok(false) => {}
            Err(e) => app.editor.told.push((true, format!("No se pudo pegar la entrada: {e}"))),
        }
    } else if resp.clicked()
        && let Some(at) = resp.interact_pointer_pos().and_then(|q| app.editor.page_point_in_pane(rect, q))
    {
        // (a tool in hand on the live pane: a click here picks the text all the same)
        app.editor.pick_at(at);
    }
    if !there {
        return;
    }
    // (the shadow Capishot's canvas gives the page, for the pane beside it)
    if let Some(q) = app.editor.pane_page_quad(view, rect) {
        let shadow = egui::Shadow { blur: 22, spread: 0, offset: [0, 2], color: egui::Color32::from_black_alpha(70) };
        ui.painter_at(rect).add(shadow.as_shape(egui::Rect::from_points(&q), 0));
    }
    if !app.editor.draw_pane(ui, view, rect) {
        let data = app.state.pg.data.ready().cloned();
        let url = picture_of_page(app, p, ch, &pg.page, picture_of(pg, view), PAGE_W, pg.stamp, data.as_deref());
        let ctx = ui.ctx().clone();
        let last = format!("{p}/{ch}/{}/{view}", pg.page);
        if let Standin::Shown(t) = app.images.standin(&app.client, &ctx, url.as_deref(), &last)
            && let Some(q) = app.editor.pane_page_quad(view, rect)
        {
            crate::panes_view::draw_quad(ui, rect, t.id(), q);
        }
    }
}

/// The server's picture that stands for view `view` of a page: a language with no render yet is its cleaning, a
/// cleaning not made yet its raw.
fn picture_of<'a>(pg: &crate::api::PageStatus, view: &'a str) -> &'a str {
    use crate::api::Stage::Missing;
    let clean = if pg.clean != Missing { "clean" } else { "raw" };
    match view {
        "raw" | "up" => view,
        "clean" => clean,
        l if pg.langs.iter().any(|x| x.lang == l && x.render != Missing) => view,
        _ => clean,
    }
}

/// With several panes: a small label on each (which view, how up to date), the active one's line, the note of a view
/// the page doesn't have.
fn pane_marks(app: &CapikomaApp, ui: &egui::Ui, pg: &crate::api::PageStatus, panes: &[(String, egui::Rect)], live: &str, exists: &[String]) {
    for (view, r) in panes {
        if !exists.contains(view) {
            ui.painter().rect_filled(*r, 0.0, theme::host_theme().pasteboard);
            let say = format!("Esta página no tiene {}", layer_name(view));
            ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, say, egui::FontId::proportional(theme::fs_sm()), theme::muted());
        }
    }
    super::guion_link::mark_in_panes(app, ui, panes);
    let data = app.state.pg.data.ready();
    let open = app.editor.open.as_ref().is_some_and(|o| o.key == app.state.pg.key);
    // (what isn't there yet says what it shows meanwhile, also alone)
    let empty = |view: &str| match view {
        "raw" | "up" => None,
        "clean" => (data.is_none_or(|d| d.count("clean") == 0 && d.in_base.names.is_empty()) && !app.editor.retouched()).then_some("todavía igual a la base"),
        l if open && app.editor.texts_in(l) > 0 => None,
        l => data.is_none_or(|d| d.count(&format!("lang_{l}")) == 0).then_some("todavía sin textos"),
    };
    for (i, (view, r)) in panes.iter().enumerate() {
        if panes.len() < 2 && empty(view).is_none() {
            continue;
        }
        // (the line between panes: whole points, on the second's edge)
        if i > 0 {
            let line = egui::Stroke::new(1.0, theme::line());
            if (r.left() - panes[i - 1].1.left()).abs() > 0.5 {
                ui.painter().vline(r.left(), r.y_range(), line);
            } else {
                ui.painter().hline(r.x_range(), r.top(), line);
            }
        }
        let on = view == live;
        let stale = match view.as_str() {
            "clean" => pg.clean == crate::api::Stage::Stale,
            "up" => pg.up == crate::api::Stage::Stale,
            l => pg.langs.iter().any(|x| x.lang == l && x.render == crate::api::Stage::Stale),
        };
        let name = match empty(view) {
            Some(why) => format!("{} ({why})", layer_name(view)),
            None if stale => format!("{}, sin actualizar", layer_name(view)),
            None => layer_name(view),
        };
        let font = if on { theme::semi(theme::fs_xs()) } else { egui::FontId::proportional(theme::fs_xs()) };
        let g = ui.painter().layout_no_wrap(name, font, if on { theme::text() } else { theme::muted() });
        let tag = egui::Rect::from_min_size(r.left_top() + Vec2::new(8.0, 8.0), g.size() + Vec2::new(12.0, 6.0));
        ui.painter().rect_filled(tag, 4.0, theme::panel().gamma_multiply(0.9));
        ui.painter().galley(tag.left_top() + Vec2::new(6.0, 3.0), g, theme::text());
        if on && panes.len() > 1 {
            ui.painter().rect_stroke(*r, 0.0, egui::Stroke::new(1.0, theme::accent().gamma_multiply(0.8)), egui::StrokeKind::Inside);
        }
    }
}

/// The pictures of the pages around, for the next key's turn: shown at once, also where their documents aren't read ahead yet.
fn pictures_around(app: &mut CapikomaApp, ui: &egui::Ui, p: &str, ch: &str, at: usize) {
    let exists = pane_views(app);
    let shown = app.state.panes_shown(&exists);
    let around: Vec<crate::api::PageStatus> =
        app.state.nav.pages.ready().map_or(vec![], |c| crate::flow::around(at, c.pages.len()).into_iter().filter_map(|i| c.pages.get(i).cloned()).collect());
    let ctx = ui.ctx().clone();
    for near in &around {
        let key = format!("{p}/{ch}/{}", near.page);
        let data = app.state.ahead_pages.get(&key).cloned().flatten();
        for view in &shown {
            let url = picture_of_page(app, p, ch, &near.page, picture_of(near, view), PAGE_W, near.stamp, data.as_ref());
            let last = format!("{key}/{view}");
            let _ = app.images.standin(&app.client, &ctx, url.as_deref(), &last);
        }
    }
}

/// While its documents get ready (or for good, a page with only its raw): each pane holds the server's picture of its view, all
/// at one zoom and pan (`app.view`), right where the documents will take over: its zoom and pan go on to them. A click with a
/// guion entry waiting is done then; any other press says why nothing answers.
#[allow(clippy::too_many_arguments)]
fn pictures(
    app: &mut CapikomaApp,
    ui: &mut egui::Ui,
    p: &str,
    ch: &str,
    pg: &crate::api::PageStatus,
    at: usize,
    panes: &[(String, egui::Rect)],
    exists: &[String],
    live: &str,
) {
    pictures_around(app, ui, p, ch, at);
    let data = app.state.pg.data.ready().cloned();
    let ctx = ui.ctx().clone();
    let texs: Vec<Option<Standin>> = panes
        .iter()
        .map(|(view, _)| {
            exists.contains(view).then(|| {
                let url = picture_of_page(app, p, ch, &pg.page, picture_of(pg, view), PAGE_W, pg.stamp, data.as_deref());
                let last = format!("{p}/{ch}/{}/{view}", pg.page);
                app.images.standin(&app.client, &ctx, url.as_deref(), &last)
            })
        })
        .collect();
    // (every pane the same size on screen, the page's: the raw's picture may have fewer pixels)
    let img = data
        .as_deref()
        .and_then(crate::api::PageData::page_size)
        .map(|[w, h]| Vec2::new(w as f32, h as f32))
        .or_else(|| texs.iter().flatten().find_map(|t| if let Standin::Shown(t) = t { Some(t.size_vec2()) } else { None }));
    // (the raw live, smaller than the page: Fit is its own)
    let live_size = data.as_ref().and_then(|d| d.raw_size).filter(|_| live == "raw").map(|[w, h]| Vec2::new(w as f32, h as f32));
    let ppp = ui.ctx().pixels_per_point();
    // (the canvas keeps its rulers' strip when it's alone on a page with documents)
    let rulers = pg.mask && panes.len() == 1;
    let waiting_on_doc = pg.mask;
    let mut said = false;
    for ((view, rect), tex) in panes.iter().zip(texs) {
        let canvas = crate::panes::canvas_rect(*rect, rulers);
        let resp = ui.interact(*rect, egui::Id::unique(("picture", view)), egui::Sense::click_and_drag());
        ui.painter().rect_filled(*rect, 0.0, theme::host_theme().pasteboard);
        if let Some(Standin::Failed(e)) = &tex {
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                format!("No se pudo cargar esta vista: {e}"),
                egui::FontId::proportional(theme::fs_sm()),
                theme::muted(),
            );
        }
        let Some(img) = img else {
            if matches!(tex, Some(Standin::Waiting)) {
                egui::Spinner::new().size(20.0).color(theme::muted()).paint_at(ui, egui::Rect::from_center_size(rect.center(), Vec2::splat(20.0)));
            }
            continue;
        };
        let fit_scale = if waiting_on_doc { fit_page(img, live_size.unwrap_or(img), canvas.size(), ppp) } else { fit(img, canvas.size()) };
        if resp.dragged() {
            app.view.zoom.get_or_insert(fit_scale);
            app.view.pan += resp.drag_delta();
        }
        if resp.double_clicked() {
            app.view = View::default();
        }
        if resp.hovered() {
            let (zoom, scroll, pointer) = ui.input(|i| (i.zoom_delta(), i.smooth_scroll_delta, i.pointer.hover_pos()));
            let at = pointer.map(|p| p - canvas.center()).unwrap_or_default();
            // (a wheel zooms, as in Capishot; a pinch too)
            let factor = zoom * (scroll.y / 400.0).exp();
            if (factor - 1.0).abs() > 1e-4 {
                app.view.zoom.get_or_insert(fit_scale);
                app.view.zoom_at(factor, at, img, canvas.size());
            }
        }
        let s = app.view.zoom.unwrap_or(fit_scale);
        app.picture_zoom = waiting_on_doc.then_some(s);
        let r = egui::Rect::from_center_size(canvas.center() + app.view.pan, img * s);
        if waiting_on_doc {
            let shadow = egui::Shadow { blur: 22, spread: 0, offset: [0, 2], color: egui::Color32::from_black_alpha(70) };
            ui.painter_at(*rect).add(shadow.as_shape(r, 0));
        }
        match &tex {
            Some(Standin::Shown(t)) => {
                ui.painter_at(*rect).image(t.id(), r, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
                app.editor.picture_shown();
            }
            // (its place held, the sheet's colour: what's coming comes there)
            Some(Standin::Waiting) => {
                ui.painter_at(*rect).rect_filled(r, 0.0, theme::panel2());
                egui::Spinner::new().size(20.0).color(theme::muted()).paint_at(ui, egui::Rect::from_center_size(r.center(), Vec2::splat(20.0)));
            }
            _ => {}
        }
        // ---- the press that can't be answered yet: waits, or says so
        let armed = app.editor.paste.is_some() || app.editor.link_arm.is_some();
        if waiting_on_doc && armed && resp.hovered() {
            let said = if let Some(e) = &app.editor.paste {
                format!("Texto en globo: {}", e.text.chars().take(28).collect::<String>())
            } else {
                crate::editor::LINK_HINT.to_string()
            };
            crate::editor::hint_label(ui.ctx(), &said);
        }
        if waiting_on_doc && resp.clicked() {
            if armed {
                if let Some(q) = resp.interact_pointer_pos() {
                    let f = (q - r.min) / r.size();
                    app.editor.after_open.click = Some([f64::from(f.x), f64::from(f.y)]);
                }
            } else {
                said = true;
            }
        }
    }
    if said {
        let now = ui.input(|i| i.time);
        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique("page-opening-said"), now));
    }
    let when = ui.ctx().data(|d| d.get_temp::<f64>(egui::Id::unique("page-opening-said")));
    if when.is_some_and(|w| ui.input(|i| i.time) - w < 2.0) {
        crate::editor::hint_label(ui.ctx(), OPENING_SAID);
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
    }
}

/// What a press on the page says while its documents get ready.
pub const OPENING_SAID: &str = "La página se está abriendo: en un momento responde";

fn zoom_in(app: &mut CapikomaApp) {
    if app.editor.shown().is_some() {
        app.editor.zoom_by(1.25);
    } else {
        app.view.zoom = Some((app.view.zoom.or(app.picture_zoom).unwrap_or(ZOOM_MIN).max(ZOOM_MIN) * 1.25).min(ZOOM_MAX));
    }
}

fn zoom_out(app: &mut CapikomaApp) {
    if app.editor.shown().is_some() {
        app.editor.zoom_by(1.0 / 1.25);
    } else {
        app.view.zoom = Some(app.view.zoom.or(app.picture_zoom).unwrap_or(ZOOM_MIN).max(ZOOM_MIN) / 1.25);
    }
}

fn zoom_fit(app: &mut CapikomaApp) {
    app.view = View::default();
    if app.editor.shown().is_some() {
        app.editor.fit();
    }
}

pub(crate) fn step(app: &mut CapikomaApp, by: isize) {
    if app.state.step_page(by) {
        app.view = View::default();
    }
}

/// A view's name on its button: Raw, Escalada, Limpia, the language's code in capitals.
pub fn layer_name(l: &str) -> String {
    match l {
        "raw" => "Raw".into(),
        "up" => "Escalada".into(),
        "clean" => "Limpia".into(),
        l => l.to_uppercase(),
    }
}

fn layer_tip(l: &str) -> String {
    match l {
        "raw" => "La página como llegó".into(),
        "up" => "La base escalada con IA".into(),
        "clean" => "La página sin su texto original".into(),
        l => format!("La página con sus textos en {}", l.to_uppercase()),
    }
}

/// The item a Revisión problem went to, selected once its step is open: its clean layer on Limpieza, its text (the
/// guion's entry of that item) on Textos. Given up after a while.
fn review_pick(app: &mut CapikomaApp) {
    let Some((n, clean, at)) = app.state.pg.review_nav.pick else { return };
    if crate::library::now_ms().saturating_sub(at) > crate::review_nav::PICK_MS {
        app.state.pg.review_nav.pick = None;
        return;
    }
    let step = app.state.pg.step.clone();
    let done = if clean && step == "clean" {
        app.editor.select_in_group("clean", |name| crate::flow::fragment_n(name) == Some(n))
    } else if !clean && step == "texts" {
        let layer = app.state.pg.guion.entries.iter().find(|e| (e.n == Some(n) || e.item == Some(n)) && e.layer.is_some()).and_then(|e| e.layer.clone());
        layer.is_some_and(|l| app.editor.select_path(&l))
    } else {
        false
    };
    if done {
        app.state.pg.review_nav.pick = None;
    }
}

/// Off Revisión, while going through its problems: where in the list, Anterior, Siguiente, back to the list.
fn review_chip(app: &mut CapikomaApp, ctx: &egui::Context) -> Vec<Cmd> {
    let mut cmds = vec![];
    let Some(i) = app.state.pg.review_nav.at else { return cmds };
    let stops = app.state.review_stops();
    if app.state.pg.step == "review" || stops.is_empty() || i >= stops.len() {
        return cmds;
    }
    let s = stops[i].clone();
    egui::Area::new(egui::Id::unique("review-chip")).order(egui::Order::Foreground).anchor(egui::Align2::CENTER_TOP, [0.0, 104.0]).show(ctx, |ui| {
        egui::Frame::new().fill(theme::raise()).stroke(egui::Stroke::new(1.0, theme::line2())).corner_radius(theme::radius() + 2).inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("Problema {} de {}, texto {}", i + 1, stops.len(), s.n)).size(theme::fs_sm()));
                ui.add_space(6.0);
                match theme::group(ui, &[
                    (Seg::Icon("chevron-up"), "Problema anterior (Alt y flecha arriba)", false),
                    (Seg::Icon("chevron-down"), "Problema siguiente (Alt y flecha abajo)", false),
                    (Seg::Text("Revisión"), "Volver a la lista de la Revisión", false),
                    (Seg::Icon("x"), "Dejar de recorrer los problemas", false),
                ]) {
                    Some(0) => cmds.extend(app.state.review_next(-1)),
                    Some(1) => cmds.extend(app.state.review_next(1)),
                    Some(2) => app.state.set_step("review", true),
                    Some(_) => app.state.pg.review_nav.at = None,
                    None => {}
                }
            });
        });
    });
    cmds
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_view_moved_is_a_camera_on_the_page() {
        let size = Vec2::new(1000.0, 2000.0);
        assert_eq!(View::default().camera(size, 1.0), None, "fit, as a new document");
        let v = View { zoom: Some(0.5), pan: Vec2::new(100.0, -50.0) };
        // (the page's middle 100 points right of the canvas's: its point in the canvas's middle is 200 pixels left)
        assert_eq!(v.camera(size, 2.0), Some((1.0, [300.0, 1100.0])));
    }

    #[test]
    fn zoom_keeps_the_point_under_the_pointer() {
        let (img, area) = (Vec2::new(1000.0, 2000.0), Vec2::new(540.0, 1040.0));
        let mut v = View::default();
        assert_eq!(v.scale(img, Vec2::new(540.0, 1040.0)), 0.5);
        let at = Vec2::new(100.0, -50.0);
        // the image point under `at` before: (at - pan) / scale
        let before = (at - v.pan) / v.scale(img, area);
        v.zoom_at(2.0, at, img, area);
        assert_eq!(v.zoom, Some(1.0));
        let after = (at - v.pan) / v.scale(img, area);
        assert!((before - after).length() < 1e-4);
        v.zoom_at(1000.0, at, img, area);
        assert_eq!(v.zoom, Some(ZOOM_MAX));
    }

    #[test]
    fn the_bar_gives_way_in_order() {
        assert_eq!(first_that_fits(&[900.0, 800.0, 700.0], 1000.0), 0);
        assert_eq!(first_that_fits(&[900.0, 800.0, 700.0], 800.0), 1);
        assert_eq!(first_that_fits(&[900.0, 800.0, 700.0], 750.0), 2);
        assert_eq!(first_that_fits(&[900.0, 800.0, 700.0], 100.0), 2, "the last, if none fits");
    }

    #[test]
    fn layer_names() {
        assert_eq!([layer_name("raw"), layer_name("up"), layer_name("clean"), layer_name("es")], ["Raw", "Escalada", "Limpia", "ES"]);
    }
}
