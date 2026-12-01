//! Base's panel: what the page is (raw or scaled, how, on its way), what its work upscales and Volver al tamaño de la raw;
//! where the work upscales the raw, Escalar con IA with the usual in sight, the rest in Más opciones and an image
//! upscaled elsewhere. The logic in `crate::base` and `crate::flow`.

use eframe::egui::{self, RichText, Vec2};

use crate::api::{EscaladoOf, PageData};
use crate::app::{CapikomaApp, FlowCmd};
use crate::base::{self, Apply, Choice, Fit, Model, Reduce};
use crate::flow::{self, BaseAct};
use crate::pagestate::split_key;
use crate::state::Cmd;
use crate::theme::{self, Btn, Seg, Size};

/// The labels' column, as the Textos panel's.
const LABEL_W: f32 = 84.0;
const OPTION_H: f32 = 22.0;

/// A row: its label in the column, its control after it. Under `tip` the label says what the row is for.
fn row<R>(ui: &mut egui::Ui, label: &str, tip: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.add_space(3.0);
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(Vec2::new(LABEL_W, OPTION_H), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.set_min_size(Vec2::new(LABEL_W, OPTION_H));
            ui.add(egui::Label::new(RichText::new(label).size(theme::fs_sm()).color(theme::muted())).selectable(false)).on_hover_text(tip);
        });
        add(ui)
    })
    .inner
}

fn title(ui: &mut egui::Ui, words: &str) {
    ui.add_space(10.0);
    ui.label(RichText::new(words).font(theme::semi(theme::fs_md())));
}

fn size_words(s: [u32; 2]) -> String {
    format!("{} x {}", s[0], s[1])
}

/// A short field with its words when empty.
fn number_field(ui: &mut egui::Ui, text: &mut String, hint: &str, width: f32, tip: &str) {
    let r = theme::edit(
        ui,
        egui::TextEdit::singleline(text)
            .hint_text(hint)
            .desired_width(width)
            .min_size(Vec2::new(width, OPTION_H))
            .align(egui::Align2::LEFT_CENTER)
            .margin(egui::Margin::symmetric(4, 2)),
    );
    r.on_hover_text(tip);
}

/// From the head to the button: what the page is, what the work upscales and, where it upscales the raw, the usual way
/// to do it. The job's row goes under it (`page_side`).
pub fn card(app: &mut CapikomaApp, ui: &mut egui::Ui, pd: &PageData) -> Vec<Cmd> {
    let mut cmds = vec![];
    let e = &pd.escalado;
    let raw_rule = e.of == EscaladoOf::Raw;
    let real = app.state.pg.flow.real.as_ref().map(|r| r.0).filter(|_| raw_rule);
    let scale = e.scale();
    ui.add_space(8.0);
    // ---- what the page is, at a glance, and an upscale on its way
    ui.label(RichText::new(flow::scaled_words(pd.raw_size, pd.up_size, pd.base_source.as_deref())).font(theme::semi(theme::fs_md())));
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 14.0;
        ui.label(RichText::new(flow::raw_words(pd.raw_size)).size(theme::fs_sm()).color(theme::muted()));
        if pd.page_size() != pd.raw_size {
            ui.label(RichText::new(flow::size_words(pd.page_size())).size(theme::fs_sm()).color(theme::muted()));
        }
    });
    if let Some(j) = app.state.pg.page_jobs().iter().find(|j| j.active() && j.is_upscale()) {
        ui.add_space(2.0);
        ui.label(RichText::new(flow::upscale_now_words(j)).size(theme::fs_sm()).color(theme::stale()));
    }
    // ---- what the work upscales, its owner's: a page made under another rule keeps what it has
    ui.add_space(4.0);
    let other = flow::other_rule(e, pd.raw_size, pd.up_size, pd.base_source.as_deref());
    // (a page already at its work's scale: its first line says it all, the scale once)
    let at_rule = raw_rule
        && !other
        && matches!((pd.raw_size, pd.up_size), (Some(r), Some(u)) if u[0] == r[0] * scale as u32)
        && pd.base_source.as_deref() != Some("upscale_clean");
    let rule = if other { format!("Se escaló con otra regla de la obra y se queda así. {}", flow::escalado_words(e)) } else { flow::escalado_words(e) };
    if !at_rule {
        ui.add(egui::Label::new(RichText::new(rule).size(theme::fs_sm()).color(theme::muted())).wrap()).on_hover_text(flow::ESCALADO_WHO);
    }
    // ---- the one way back
    if !flow::base_is_raw(pd.raw_size, pd.up_size, pd.base_source.as_deref()) && pd.raw_size.is_some() {
        ui.add_space(6.0);
        if ui
            .horizontal(|ui| theme::buttons(ui, vec![Btn::secondary("Volver al tamaño de la raw").icon("undo-2").size(Size::Sm).tip(flow::BACK_TO_RAW_TIP)]))
            .inner
            .is_some()
        {
            let here = app.state.pg.flow.here.unwrap_or(crate::worker::here_ready().is_ok());
            cmds.extend(asked(app, pd, BaseAct::UseRaw, scale, here, real.is_some()));
        }
        if app.state.pg.flow.confirm == Some(BaseAct::UseRaw) {
            let here = app.state.pg.flow.here.unwrap_or(true);
            cmds.extend(confirm(app, ui, pd, BaseAct::UseRaw, scale, here, real.is_some()));
        }
    }
    if app.state.pg.flow.offer_chapter && app.state.pg.flow.confirm.is_none() {
        ui.add_space(6.0);
        let shown = ui
            .horizontal(|ui| {
                theme::buttons(
                    ui,
                    vec![
                        Btn::secondary("Todo el capítulo")
                            .size(Size::Sm)
                            .tip("Volver al tamaño de la raw en cada página del capítulo que no esté así. Va a Trabajos, cada página con su Cancelar"),
                    ],
                )
            })
            .inner;
        if shown.is_some() {
            app.state.pg.flow.offer_chapter = false;
            cmds.extend(whole_chapter(app));
        }
    }
    if !raw_rule {
        return cmds;
    }
    // (done the work's way: nothing to choose, Más opciones still there for another way)
    if at_rule && app.state.pg.flow.choice.as_ref().is_none_or(|c| *c == Choice::default()) {
        ui.add_space(6.0);
        let why = "La página ya tiene la escala de la obra";
        let out = crate::ui::tools::Row::action(crate::tools::Tool::Upscale).primary(true).disabled(Some(why)).show(ui);
        crate::ui::tools::line(ui, Some(why), theme::muted());
        if out.help {
            cmds.extend(app.state.open_help(crate::tools::Tool::Upscale));
        }
        return cmds;
    }
    let raw = pd.raw_size.unwrap_or([1, 1]);
    let (real, here) = upscale_rows(app, ui, pd, raw, &mut cmds);
    // ---- the press: the only thing here that makes the page bigger
    ui.add_space(6.0);
    let choice = app.state.pg.flow.choice.clone().unwrap_or_default();
    let problem = choice.problem(real.is_some());
    let reduce = choice.fields(scale, real.is_some())["reduce"].as_str().unwrap_or("").to_string();
    // (the same again would only start over)
    let waiting = app.state.pg.page_jobs().iter().any(|j| j.active() && j.is_upscale() && flow::upscale_is(j, scale, false, &reduce));
    let busy = app.state.pg.acting.as_deref() == Some("upscale") || waiting;
    // (a page already the work's upscale of its raw: the same again would only redo it)
    let plain = reduce.is_empty() && choice.fit == Fit::Model;
    let done =
        plain && matches!((pd.raw_size, pd.up_size), (Some(r), Some(u)) if u[0] == r[0] * scale as u32) && pd.base_source.as_deref() != Some("upscale_clean");
    let done_why = "La página ya tiene la escala de la obra".to_string();
    let out_press =
        crate::ui::tools::Row::action(crate::tools::Tool::Upscale).primary(true).loading(busy).disabled(problem.or(done.then_some(done_why.as_str()))).show(ui);
    // (grey with its reason in sight, not only on hover)
    if !busy {
        crate::ui::tools::line(ui, problem.or(done.then_some(done_why.as_str())), theme::muted());
    }
    if out_press.help {
        cmds.extend(app.state.open_help(crate::tools::Tool::Upscale));
    } else if out_press.picked {
        cmds.extend(asked(app, pd, BaseAct::Upscale, scale, here, real.is_some()));
    }
    if let Some(a @ BaseAct::Upscale) = app.state.pg.flow.confirm {
        cmds.extend(confirm(app, ui, pd, a, scale, here, real.is_some()));
    }
    cmds
}

/// What an upscale of this page comes to, the same in Base (the raw) and in Limpieza (the clean): what the raw really
/// measures (read once on the server, asked once a page) and its warning, Reducir when it was found, the work's scale
/// with the size it ends at, and where it runs. `input`: the picture it upscales. -> the real size found, and here or not.
pub fn upscale_rows(app: &mut CapikomaApp, ui: &mut egui::Ui, pd: &PageData, input: [u32; 2], cmds: &mut Vec<Cmd>) -> (Option<[u32; 2]>, bool) {
    let key = app.state.pg.key.clone();
    if app.state.pg.flow.real_of != key
        && let Some((p, ch, pg)) = split_key(&key)
    {
        app.state.pg.flow.real_of.clone_from(&key);
        app.state.pg.flow.real = None;
        cmds.push(Cmd::Flow(FlowCmd::RealSize { key: key.clone(), p, ch, pg }));
    }
    let found = app.state.pg.flow.real;
    let real = found.as_ref().map(|r| r.0);
    // (the work's saved upscale, the first time on the panel)
    if app.state.pg.flow.choice.is_none() {
        let saved = &pd.upscale["saved"];
        app.state.pg.flow.choice = Some(if saved.is_object() { Choice::of_saved(saved) } else { Choice::default() });
    }
    let scale = pd.escalado.scale();
    if let Some((size, factor)) = found {
        ui.add_space(4.0);
        ui.add(egui::Label::new(RichText::new(base::warning(factor, size)).size(theme::fs_sm()).color(theme::stale())).wrap());
    }
    ui.add_space(6.0);
    // ---- reducing: in sight only when the raw needs it
    let choice = app.state.pg.flow.choice.get_or_insert_default();
    if let Some(r) = real {
        let mut on = choice.reduce_on(true) == Reduce::Real;
        row(
            ui,
            "Reducir",
            "Pasa la imagen a su tamaño real antes del modelo, con un promedio de cada píxel; así el modelo ve el dibujo y no los bloques",
            |ui| {
                if theme::check(ui, &mut on, "A su tamaño real antes de escalar", true)
                    .on_hover_text(format!("Reduce a {} antes del modelo", size_words(r)))
                    .changed()
                {
                    choice.reduce = Some(if on { Reduce::Real } else { Reduce::No });
                }
            },
        );
    }
    // ---- how much (the work's), and the size it ends at
    let raw = pd.raw_size.unwrap_or([1, 1]);
    let (_, out) = base::sizes(choice, input, raw, real, scale);
    // (past what opens the server scales less: said before, with what it does instead)
    let big = base::too_big(out, raw, scale);
    let fit = base::fitting_scale(raw[0], raw[1], scale);
    let (shown, out) = if big.is_some() && fit < scale { (fit, [raw[0] * fit as u32, raw[1] * fit as u32]) } else { (scale, out) };
    row(ui, "Escala", flow::ESCALADO_WHO, |ui| {
        let words = if shown == scale { format!("{scale}x, la de la obra") } else { format!("{shown}x en esta página (la obra: {scale}x)") };
        ui.label(RichText::new(words).size(theme::fs_sm()));
        ui.add_space(6.0);
        ui.label(RichText::new(format!("Resultado {}", size_words(out))).size(theme::fs_sm()))
            .on_hover_text("El tamaño que tendrá la página. La limpieza y los textos la siguen en su lugar");
    });
    if let Some(why) = big {
        ui.add_space(2.0);
        ui.add(egui::Label::new(RichText::new(why).size(theme::fs_sm()).color(theme::stale())).wrap());
    }
    // ---- where
    let here_ok = crate::worker::here_ready();
    let here = app.state.pg.flow.here.unwrap_or(here_ok.is_ok());
    row(ui, "Dónde", "Qué PC lo hace", |ui| {
        let tip_here = match &here_ok {
            Ok(()) => "En la GPU de esta PC".to_string(),
            Err(why) => format!("No se puede en esta PC: {why}"),
        };
        let items = [(Seg::Text("Esta PC"), tip_here.as_str(), here), (Seg::Text("Estudio"), "En la GPU de una PC del estudio", !here)];
        match theme::group_of(ui, &items, OPTION_H) {
            Some(0) if here_ok.is_ok() => app.state.pg.flow.here = Some(true),
            Some(1) => app.state.pg.flow.here = Some(false),
            _ => {}
        }
    });
    (real, here)
}

/// Más opciones, under an upscale's press in Base and in Limpieza: closed unless this person left it open.
pub fn more_options(app: &mut CapikomaApp, ui: &mut egui::Ui, pd: &PageData) -> Vec<Cmd> {
    let mut cmds = vec![];
    let real = app.state.pg.flow.real.as_ref().map(|r| r.0);
    ui.add_space(6.0);
    let open = app.state.prefs.base_more;
    if Btn::quiet("Más opciones")
        .icon(if open { "chevron-down" } else { "chevron-right" })
        .size(Size::Sm)
        .tip("Reducir por un factor, el modelo, el contenido, el dispositivo, el tile, el tamaño final y a qué páginas")
        .show(ui)
        .clicked()
    {
        app.state.prefs.base_more = !open;
        cmds.push(Cmd::KeepPrefs);
    }
    if app.state.prefs.base_more {
        cmds.extend(more(app, ui, pd.escalado.scale(), real));
    }
    cmds
}

/// What the page has over its base that a new base has to carry.
fn has_work(pd: &PageData) -> bool {
    pd.real_up()
        || pd.count("clean") > 0
        || pd.layers.as_ref().is_some_and(|l| l.groups.iter().any(|(g, v)| g.starts_with("lang_") && !v.children.is_empty()))
        || pd.history.iter().any(|e| e.tags.iter().any(|t| t == "base"))
}

fn asked(app: &mut CapikomaApp, pd: &PageData, a: BaseAct, scale: u64, here: bool, real: bool) -> Vec<Cmd> {
    let many = app.state.pg.flow.choice.as_ref().is_some_and(|c| c.apply != Apply::Page);
    if has_work(pd) || a == BaseAct::UpscaleClean || many {
        app.state.pg.flow.confirm = Some(a);
        vec![]
    } else {
        app.state.pg.flow.offer_chapter = a == BaseAct::UseRaw;
        act(app, a, scale, here, real)
    }
}

/// Under the job's row, where the work upscales the raw: Más opciones, closed unless this person left it open, and a base
/// upscaled elsewhere.
pub fn rest(app: &mut CapikomaApp, ui: &mut egui::Ui, pd: &PageData) -> Vec<Cmd> {
    let mut cmds = vec![];
    if pd.escalado.of != EscaladoOf::Raw {
        return cmds;
    }
    let scale = pd.escalado.scale();
    let real = app.state.pg.flow.real.as_ref().map(|r| r.0);
    cmds.extend(more_options(app, ui, pd));
    // ---- a base upscaled elsewhere
    title(ui, "Otra base");
    ui.add_space(3.0);
    let here = app.state.pg.flow.here.unwrap_or(crate::worker::here_ready().is_ok());
    if ui.horizontal(|ui| theme::buttons(ui, vec![Btn::secondary("Subir imagen escalada").icon("upload").size(Size::Sm).tip("Una imagen de esta página ya escalada en otro programa. Si mide 2, 3 o 4 veces la raw la página toma su tamaño; si no, se ajusta al de ahora")])).inner.is_some() {
        cmds.extend(asked(app, pd, BaseAct::Upload, scale, here, real.is_some()));
    }
    if app.state.pg.flow.confirm == Some(BaseAct::Upload) {
        cmds.extend(confirm(app, ui, pd, BaseAct::Upload, scale, here, real.is_some()));
    }
    cmds
}

/// Más opciones: only what `image.upscaleAi` and the worker really run. (Capishot's `quality` isn't here: its fast is the
/// model Rápido.)
fn more(app: &mut CapikomaApp, ui: &mut egui::Ui, scale: u64, real: Option<[u32; 2]>) -> Vec<Cmd> {
    let mut cmds = vec![];
    let pages: Vec<String> = app.state.nav.pages.ready().map(|c| c.pages.iter().map(|s| s.page.clone()).collect()).unwrap_or_default();
    let c = app.state.pg.flow.choice.get_or_insert_default();
    // ---- reduce
    let now = c.reduce_on(real.is_some());
    row(ui, "Reducir antes", "Lo que entra al modelo: una raw agrandada con píxeles sale mejor en su tamaño real", |ui| {
        let no_real = "Esta raw no parece agrandada con píxeles";
        let items = [
            (Seg::Text("No"), "Entra tal cual", now == Reduce::No),
            (Seg::Text("Al tamaño real"), if real.is_some() { "Al tamaño que se encontró en la raw" } else { no_real }, now == Reduce::Real),
            (Seg::Text("Factor"), "Las veces que tú digas, de 1 a 16", now == Reduce::Factor),
        ];
        match theme::group_of(ui, &items, OPTION_H) {
            Some(0) => c.reduce = Some(Reduce::No),
            Some(1) if real.is_some() || c.apply != Apply::Page => c.reduce = Some(Reduce::Real),
            Some(2) => c.reduce = Some(Reduce::Factor),
            _ => {}
        }
        if now == Reduce::Factor {
            number_field(ui, &mut c.factor, "3,28", 44.0, "Las veces que se reduce antes del modelo");
        }
    });
    // ---- model
    row(ui, "Modelo", c.model.what_for(), |ui| {
        let combo = egui::ComboBox::from_id_salt("base-model").selected_text(c.model.name()).width(210.0);
        let r = theme::combo(ui, combo, |ui| {
            for m in Model::ALL {
                ui.selectable_value(&mut c.model, m, m.name()).on_hover_text(m.what_for());
            }
        });
        if let Some(m) = theme::wheel_pick(ui, &r.response, &Model::ALL, &c.model) {
            c.model = m;
        }
    });
    // ---- content
    let pinned = c.model != Model::Auto;
    row(ui, "Contenido", "Si la página es en color o en grises. Solo decide con el modelo Automático", |ui| {
        let (auto, colour, gray) = (c.content.is_empty() || c.content == "auto", c.content == "color", c.content == "grayscale");
        let why = "Lo fija el modelo";
        let items = [
            (Seg::Text("Automático"), if pinned { why } else { "Lo mira en la página" }, auto),
            (Seg::Text("Color"), if pinned { why } else { "La página es en color" }, colour),
            (Seg::Text("Grises"), if pinned { why } else { "La página es en grises" }, gray),
        ];
        ui.add_enabled_ui(!pinned, |ui| {
            if let Some(i) = theme::group_of(ui, &items, OPTION_H) {
                c.content = ["", "color", "grayscale"][i].to_string();
            }
        });
    });
    // ---- device
    let shown = |d: &str| match d {
        "directml" => "DirectML",
        "wgpu" => "wgpu",
        "cpu" => "CPU",
        _ => "Automático",
    };
    row(ui, "Dispositivo", "Dónde corre en esa PC. Automático: DirectML en Windows y, si falla, wgpu. Nombrado: ahí o da error", |ui| {
        let combo = egui::ComboBox::from_id_salt("base-device").selected_text(shown(&c.device)).width(120.0);
        const DEVICES: [&str; 4] = ["", "directml", "wgpu", "cpu"];
        let r = theme::combo(ui, combo, |ui| {
            for d in DEVICES {
                ui.selectable_value(&mut c.device, d.to_string(), shown(d));
            }
        });
        if let Some(d) = theme::wheel_pick(ui, &r.response, &DEVICES, &c.device.as_str()) {
            c.device = d.to_string();
        }
    });
    // ---- tile
    row(
        ui,
        "Tile",
        "Los trozos en que el modelo parte la página, en píxeles de entrada, de 32 a 1024. Más chico usa menos memoria de video y tarda más; vacío, el del modelo",
        |ui| {
            number_field(ui, &mut c.tile, "Automático", 96.0, "De 32 a 1024; vacío, el del modelo");
        },
    );
    // ---- final size
    row(ui, "Tamaño final", "Un reescalado después del modelo, no más detalle: la página toma esta medida", |ui| {
        let combo = egui::ComboBox::from_id_salt("base-fit").selected_text(c.fit.name()).width(130.0);
        let r = theme::combo(ui, combo, |ui| {
            for f in Fit::ALL {
                ui.selectable_value(&mut c.fit, f, f.name());
            }
        });
        if let Some(f) = theme::wheel_pick(ui, &r.response, &Fit::ALL, &c.fit) {
            c.fit = f;
        }
        if matches!(c.fit, Fit::Height | Fit::Width) {
            number_field(ui, &mut c.fit_px, "px", 56.0, "La medida en píxeles; la otra sigue la forma de la página");
        }
    });
    // ---- pages
    row(ui, "Aplicar a", "Cada página con su propio tamaño real", |ui| {
        let items = [
            (Seg::Text("Esta página"), "Solo esta", c.apply == Apply::Page),
            (Seg::Text("Capítulo"), "Cada página del capítulo, con estas opciones. Van a Trabajos, cada una con su Cancelar", c.apply == Apply::Chapter),
            (Seg::Text("Elegidas"), "Las páginas que marques abajo", c.apply == Apply::Chosen),
        ];
        if let Some(i) = theme::group_of(ui, &items, OPTION_H) {
            c.apply = [Apply::Page, Apply::Chapter, Apply::Chosen][i];
        }
    });
    if c.apply == Apply::Chosen {
        ui.add_space(2.0);
        egui::ScrollArea::vertical().id_salt("base-pages").max_height(96.0).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                for p in &pages {
                    let mut on = c.chosen.contains(p);
                    if theme::check(ui, &mut on, p, true).changed() {
                        if on {
                            c.chosen.insert(p.clone());
                        } else {
                            c.chosen.remove(p);
                        }
                    }
                }
            });
        });
    }
    // ---- saved for the work
    ui.add_space(6.0);
    let saving = Btn::quiet("Guardar como predeterminado de la obra")
        .icon("save")
        .size(Size::Sm)
        .tip("Todas las páginas de la obra empiezan con estas opciones, y las que llegan se escalan con ellas. No escala nada ahora")
        .show(ui)
        .clicked();
    if saving && let Some((p, _, _)) = split_key(&app.state.pg.key) {
        let body = c.saved_fields(scale, real.is_some());
        crate::telemetry::record(crate::telemetry::Ev::new("flow").s("what", "upscale_defaults"));
        cmds.push(Cmd::Flow(FlowCmd::SaveUpscale { p, body }));
    }
    cmds
}

/// Why this page's clean can't be upscaled now.
pub fn clean_blocked(pd: &PageData, scale: u64) -> Option<String> {
    let w = |s: Option<[u32; 2]>| s.map_or(0, |x| x[0]);
    flow::clean_upscale_blocked(pd.count("clean"), pd.redraw.len(), w(pd.up_size), w(pd.raw_size), scale)
}

/// What replaces the base, asked once in place: one line, and Todo el capítulo where the act is the kind a whole chapter
/// wants.
pub fn confirm(app: &mut CapikomaApp, ui: &mut egui::Ui, pd: &PageData, a: BaseAct, scale: u64, here: bool, real: bool) -> Vec<Cmd> {
    let mut cmds = vec![];
    ui.add_space(6.0);
    let [w, h] = pd.raw_size.unwrap_or_default();
    ui.add(egui::Label::new(RichText::new(flow::base_confirm(a, w, h, !pd.in_base.names.is_empty())).size(theme::fs_sm()).color(theme::stale())).wrap());
    ui.add_space(4.0);
    let clean = a == BaseAct::UpscaleClean;
    let first = match a {
        BaseAct::UpscaleClean => "Escalar",
        BaseAct::UseRaw => "Volver a la raw",
        _ => "Reemplazar",
    };
    let mut items = vec![Btn::danger(first).size(Size::Sm).tip("Reemplazar la base de esta página")];
    if a == BaseAct::UseRaw {
        items.push(
            Btn::secondary("Todo el capítulo")
                .size(Size::Sm)
                .tip("Volver al tamaño de la raw en cada página del capítulo que no esté así. Va a Trabajos, cada página con su Cancelar"),
        );
    }
    if clean {
        items.push(
            Btn::secondary("Todo el capítulo")
                .size(Size::Sm)
                .tip("Cada página del capítulo con limpieza y nada esperando, por su cuenta. Van a Trabajos, cada una con su Cancelar"),
        );
    }
    items.push(Btn::secondary("Cancelar").size(Size::Sm).tip("Dejar la base como está"));
    let n = items.len();
    let picked = ui.horizontal(|ui| theme::buttons(ui, items)).inner;
    match picked {
        Some(0) => {
            app.state.pg.flow.confirm = None;
            cmds.extend(act(app, a, scale, here, real));
        }
        Some(i) if i + 1 == n => app.state.pg.flow.confirm = None,
        Some(_) => {
            app.state.pg.flow.confirm = None;
            cmds.extend(if clean { clean_chapter(app, scale, here, real) } else { whole_chapter(app) });
        }
        None => {}
    }
    cmds
}

/// The pages a press goes to.
fn pages_of(app: &CapikomaApp, pg: String) -> Vec<String> {
    let all = || -> Vec<String> { app.state.nav.pages.ready().map(|c| c.pages.iter().map(|s| s.page.clone()).collect()).unwrap_or_default() };
    match app.state.pg.flow.choice.as_ref().map_or(Apply::Page, |c| c.apply) {
        Apply::Page => vec![pg],
        Apply::Chapter => all(),
        Apply::Chosen => app.state.pg.flow.choice.as_ref().map(|c| c.chosen.iter().cloned().collect()).unwrap_or_default(),
    }
}

fn fields(app: &CapikomaApp, scale: u64, real: bool) -> serde_json::Value {
    app.state.pg.flow.choice.clone().unwrap_or_default().fields(scale, real)
}

/// Escalar la limpia on the whole chapter: each page on its own; the server leaves out those that can't.
fn clean_chapter(app: &mut CapikomaApp, scale: u64, here: bool, real: bool) -> Vec<Cmd> {
    let Some((p, ch, _)) = split_key(&app.state.pg.key) else { return vec![] };
    let pages: Vec<String> = app.state.nav.pages.ready().map(|c| c.pages.iter().map(|s| s.page.clone()).collect()).unwrap_or_default();
    crate::telemetry::record(crate::telemetry::Ev::new("flow").s("what", "upscale_clean_chapter").n("scale", scale as f64));
    let up = fields(app, scale, real);
    vec![Cmd::Flow(FlowCmd::Upscale { p, ch, pages, scale, only: here.then(crate::worker::my_token).flatten(), clean: true, up })]
}

/// Volver al tamaño de la raw on the whole chapter.
fn whole_chapter(app: &mut CapikomaApp) -> Vec<Cmd> {
    let Some((p, ch, _)) = split_key(&app.state.pg.key) else { return vec![] };
    crate::telemetry::record(crate::telemetry::Ev::new("flow").s("what", "base_raw_chapter"));
    vec![Cmd::Flow(FlowCmd::RawChapter { p, ch })]
}

pub fn act(app: &mut CapikomaApp, a: BaseAct, scale: u64, here: bool, real: bool) -> Vec<Cmd> {
    let Some((p, ch, pg)) = split_key(&app.state.pg.key) else { return vec![] };
    match a {
        BaseAct::Upscale | BaseAct::UpscaleClean => {
            let clean = a == BaseAct::UpscaleClean;
            app.state.pg.acting = Some("upscale".into());
            let up = fields(app, scale, real);
            let what = match (clean, here) {
                (false, true) => "upscale_here",
                (false, false) => "upscale_studio",
                (true, true) => "upscale_clean_here",
                (true, false) => "upscale_clean_studio",
            };
            let reduced = !up["reduce"].as_str().unwrap_or("").is_empty();
            crate::telemetry::record(crate::telemetry::Ev::new("flow").s("what", what).n("scale", scale as f64).n("reduced", f64::from(u8::from(reduced))));
            let pages = pages_of(app, pg);
            vec![Cmd::Flow(FlowCmd::Upscale { p, ch, pages, scale, only: here.then(crate::worker::my_token).flatten(), clean, up })]
        }
        BaseAct::Upload => {
            crate::telemetry::record(crate::telemetry::Ev::new("flow").s("what", "base_upload"));
            vec![Cmd::Flow(FlowCmd::UploadBase { p, ch, pg })]
        }
        BaseAct::UseRaw => {
            crate::telemetry::record(crate::telemetry::Ev::new("flow").s("what", "base_raw"));
            vec![Cmd::Edit { p, ch, pg, ops: serde_json::json!([{"op": "rebase", "source": "raw"}]) }]
        }
    }
}
