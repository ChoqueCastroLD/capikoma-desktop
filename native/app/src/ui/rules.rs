//! Configuración, Reglas (rules.rs): the work's rules as controls, in tabs, with one Guardar for the screen. Obra's
//! values each with a line on what it does; Traducción and Estilo as lists of rules; the glossary as a table; the
//! file itself last, for what the form doesn't hold. A refused value says why next to it.

use eframe::egui::{self, RichText, Vec2};

use crate::app::CapikomaApp;
use crate::rules::{self, Bold, Form, Rules, Tab, Term};
use crate::state::{Cmd, Load};
use crate::theme::{self, Btn, Seg, Size};

/// The column Obra's controls read well in.
const FIELD_W: f32 = 720.0;
/// The widest the screen goes (the glossary's table).
pub const WIDE: f32 = 1120.0;

/// The part that doesn't scroll: the work, the tabs, Guardar and what someone else saved.
pub fn top(app: &mut CapikomaApp, ui: &mut egui::Ui) -> Vec<Cmd> {
    let mut cmds = vec![];
    let busy = app.state.config.as_ref().is_some_and(|c| c.busy.is_some());
    let Some(c) = &mut app.state.config else { return cmds };
    if c.work.is_none() || super::config::loading(ui, &c.rules) {
        return cmds;
    }
    let Load::Ready(r) = &mut c.rules else { return cmds };
    // (back to what's saved: nothing is refused any more)
    if !r.changed() {
        r.problems.clear();
        r.conflicts.clear();
    }
    super::config::muted(ui, "Lo que la IA y los agentes leen de esta obra en cada página. Los PSD ya hechos no cambian.");
    ui.add_space(10.0);
    let save_key = ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::S));
    let n = r.form.as_ref().map_or(0, |f| f.glosario.len());
    let glos = if n > 0 { format!("Glosario {n}") } else { "Glosario".into() };
    let form_off = r.broken.is_some().then_some("El archivo tiene un error: corrígelo en Avanzado");
    let mut save = false;
    let row = egui::Rect::from_min_size(ui.cursor().min, Vec2::new(ui.available_width().min(WIDE), 34.0));
    ui.allocate_rect(row, egui::Sense::hover());
    ui.scope_builder(egui::UiBuilder::new().max_rect(row).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
        let labels: Vec<String> = Tab::ALL.iter().map(|t| if *t == Tab::Glosario { glos.clone() } else { t.label().to_string() }).collect();
        let items: Vec<(Seg, &str, bool)> = Tab::ALL
            .iter()
            .zip(&labels)
            .map(|(t, l)| (if form_off.is_some() && *t != Tab::Archivo { Seg::Faint(l.as_str()) } else { Seg::Text(l.as_str()) }, tab_tip(*t), r.tab == *t))
            .collect();
        if let Some(i) = theme::group(ui, &items)
            && (form_off.is_none() || Tab::ALL[i] == Tab::Archivo)
        {
            r.tab = Tab::ALL[i];
        }
        theme::at_right(ui, "rules-save", |ui| {
            let changed = r.changed();
            let undo = r.discarded.is_some() && !changed;
            let mut btns = vec![
                if undo {
                    Btn::secondary("Recuperar").icon("undo-2").tip("Recuperar los cambios descartados")
                } else {
                    Btn::secondary("Descartar").icon("rotate-ccw").tip("Volver a lo guardado").disabled((!changed).then_some("Sin cambios"))
                },
                Btn::primary("Guardar").icon("save").tip("Guardar las reglas, Ctrl+S").loading(busy).disabled((!changed).then_some("Sin cambios que guardar")),
            ];
            if busy {
                btns[0] = std::mem::replace(&mut btns[0], Btn::secondary("")).disabled(Some("Guardando"));
            }
            let said = if changed {
                "Cambios sin guardar"
            } else if undo {
                "Cambios descartados"
            } else {
                ""
            };
            ui.label(RichText::new(said).size(theme::fs_md()).color(if changed { theme::text() } else { theme::muted() }));
            ui.add_space(10.0);
            match theme::buttons(ui, btns) {
                Some(0) if undo => r.undiscard(),
                Some(0) => r.discard(),
                Some(1) => save = true,
                _ => {}
            }
        });
    });
    // (what someone else saved meanwhile: theirs, or mine over it)
    if let Some((p, _)) = r.conflicts.first() {
        let what = rules::path_name(p);
        let more = r.conflicts.len() - 1;
        ui.add_space(8.0);
        let row = egui::Rect::from_min_size(ui.cursor().min, Vec2::new(ui.available_width().min(WIDE), 30.0));
        ui.allocate_rect(row, egui::Sense::hover());
        ui.scope_builder(egui::UiBuilder::new().max_rect(row).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
            theme::icon("triangle-alert", 15.0, theme::stale())
                .paint_at(ui, egui::Rect::from_min_size(ui.cursor().min + Vec2::new(0.0, 3.0), Vec2::splat(15.0)));
            ui.add_space(20.0);
            let and = if more > 0 { format!(" y {more} valor{} más", if more == 1 { "" } else { "es" }) } else { String::new() };
            ui.label(RichText::new(format!("Otra persona cambió {what}{and} mientras lo editabas.")).size(theme::fs_md()));
            theme::at_right(ui, "rules-conflict", |ui| {
                match theme::buttons(
                    ui,
                    vec![
                        Btn::secondary("Usar lo suyo").tip("Tus cambios en eso se descartan; los demás quedan"),
                        Btn::secondary("Guardar lo mío").tip("Lo tuyo queda en lugar de lo suyo"),
                    ],
                ) {
                    Some(0) => r.take_theirs(),
                    Some(1) => {
                        r.keep_mine();
                        save = true;
                    }
                    _ => {}
                }
            });
        });
    }
    ui.add_space(12.0);
    if (save || (save_key && r.changed())) && !busy {
        cmds.extend(c.save_rules().into_iter().map(Cmd::Cfg));
    }
    cmds
}

fn tab_tip(t: Tab) -> &'static str {
    match t {
        Tab::Obra => "Título, idiomas y cómo se letrea",
        Tab::Traduccion => "Las reglas al traducir esta obra",
        Tab::Estilo => "Cómo se escribe cada idioma",
        Tab::Glosario => "Nombres y términos que siempre se traducen igual",
        Tab::Archivo => "El archivo rules.yaml tal cual",
    }
}

/// The tab's content (in the screen's scroll).
pub fn body(app: &mut CapikomaApp, ui: &mut egui::Ui) -> Vec<Cmd> {
    let keys = !theme::keyboard_focus(ui.ctx());
    let (recent, work_colours) = (app.state.prefs.recent_colors.clone(), vec![]);
    let Some(c) = &mut app.state.config else { return vec![] };
    // (the translator's suggestions on the tab of what they'd change: terms on Glosario, how a pair speaks on Traducción)
    let kind = c.rules.ready().and_then(|r| match r.tab {
        Tab::Glosario => Some("glossary"),
        Tab::Traduccion => Some("voice"),
        _ => None,
    });
    let busy = match &c.busy {
        Some(crate::config::What::SaySuggestion(_, id, _)) => Some(id.clone()),
        _ => None,
    };
    if let Some(k) = kind
        && let Some((id, accept)) = super::translate::suggestions(ui, &c.suggestions, k, busy.as_deref())
    {
        let calls = c.say_suggestion(&id, accept);
        return calls.into_iter().map(Cmd::Cfg).collect();
    }
    let Load::Ready(r) = &mut c.rules else { return vec![] };
    if r.tab != Tab::Archivo && r.file_changed() {
        super::config::muted(ui, "Cambiaste el archivo en Avanzado: guárdalo o descártalo para volver al formulario.");
        return vec![];
    }
    if r.tab != Tab::Archivo && r.form_changed() {
        r.discarded = None;
    }
    match r.tab {
        Tab::Obra => obra(ui, r, &recent, &work_colours, keys),
        Tab::Traduccion => {
            super::config::muted(
                ui,
                "Lo que se tiene en cuenta al traducir esta obra, una regla por línea: qué se traduce y qué no, el tono, lo que ya se decidió.",
            );
            ui.add_space(10.0);
            let problems = r.problems.clone();
            if let Some(f) = &mut r.form {
                lines(ui, "traduccion", &mut f.traduccion, &problems, "Añadir regla");
            }
        }
        Tab::Estilo => estilo(ui, r),
        Tab::Glosario => glosario(ui, r),
        Tab::Archivo => archivo(ui, r),
    }
    vec![]
}

/// A value's name and what it does, its control under them, and its error's line.
fn value_head(ui: &mut egui::Ui, name: &str, what: &str) {
    ui.label(RichText::new(name).font(theme::semi(theme::fs_md())));
    ui.add_space(-2.0);
    ui.label(RichText::new(what).size(theme::fs_sm()).color(theme::muted()));
    ui.add_space(4.0);
}

fn choice<T: PartialEq + Copy>(ui: &mut egui::Ui, now: &mut T, opts: &[(T, &str, &str)]) {
    let items: Vec<(Seg, &str, bool)> = opts.iter().map(|(v, l, tip)| (Seg::Text(l), *tip, *now == *v)).collect();
    if let Some(i) = theme::group(ui, &items) {
        *now = opts[i].0;
    }
}

fn obra(ui: &mut egui::Ui, r: &mut Rules, recent: &[[u8; 3]], work: &[[u8; 3]], keys: bool) {
    let problems = r.problems.clone();
    let err = |k: &str| problems.get(k).map(String::as_str).unwrap_or("").to_string();
    let Some(f) = &mut r.form else { return };
    ui.set_max_width(FIELD_W);

    value_head(ui, "Título", "Cómo se llama la obra en la biblioteca y en sus páginas.");
    let bad = !err("obra.titulo").is_empty();
    let te = theme::edit(ui, egui::TextEdit::singleline(&mut f.titulo).id_salt("rules-title").desired_width(420.0).hint_text("El título de la obra"));
    te.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Título de la obra"));
    if bad {
        ui.painter().rect_stroke(
            te.rect.expand(1.0),
            egui::CornerRadius::same(theme::radius()),
            egui::Stroke::new(1.0, theme::err()),
            egui::StrokeKind::Outside,
        );
    }
    err_line(ui, &err("obra.titulo"));

    value_head(ui, "Idioma original", "El de la raw: con él se decide el orden de lectura y si la raw se lee con OCR.");
    let shown = if f.original.is_empty() { "Sin decir".to_string() } else { rules::lang_name(&f.original) };
    let mut to = None;
    let cr = theme::combo(ui, egui::ComboBox::from_id_salt("rules-original").selected_text(shown).width(220.0), |ui| {
        let mut opts: Vec<(&str, String)> = rules::ORIGINALS.iter().map(|(c, n)| (*c, n.to_string())).collect();
        if !f.original.is_empty() && !opts.iter().any(|(c, _)| *c == f.original) {
            opts.push((f.original.as_str(), rules::lang_name(&f.original)));
        }
        for (c, n) in opts {
            if ui.selectable_label(f.original == c, n).clicked() {
                to = Some(c.to_string());
            }
        }
    });
    let codes: Vec<String> = rules::ORIGINALS.iter().map(|(c, _)| c.to_string()).collect();
    if let Some(c) = theme::wheel_pick(ui, &cr.response, &codes, &f.original) {
        to = Some(c);
    }
    if let Some(c) = to {
        f.original = c;
    }
    err_line(ui, &err("obra.idioma_original"));

    value_head(ui, "Idiomas", "A qué idiomas se traduce: cada uno tiene sus textos en el PSD.");
    let items: Vec<(Seg, &str, bool)> = rules::LANGS.iter().map(|(c, n)| (Seg::Text(n), "Traducir a este idioma", f.idiomas.iter().any(|x| x == c))).collect();
    if let Some(i) = theme::group(ui, &items) {
        let c = rules::LANGS[i].0.to_string();
        if let Some(at) = f.idiomas.iter().position(|x| *x == c) {
            f.idiomas.remove(at);
        } else {
            f.idiomas.push(c);
        }
        if !f.idiomas.contains(&f.base)
            && let Some(first) = rules::LANGS.iter().map(|(c, _)| c.to_string()).find(|c| f.idiomas.contains(c))
        {
            f.base = first;
        }
    }
    err_line(ui, &err("obra.idiomas"));

    value_head(ui, "Idioma base", "Los otros idiomas se traducen desde este, no desde la raw.");
    let langs: Vec<(String, String)> =
        rules::LANGS.iter().filter(|(c, _)| f.idiomas.iter().any(|x| x == c)).map(|(c, n)| (c.to_string(), n.to_string())).collect();
    if langs.is_empty() {
        super::config::muted(ui, "Elige primero los idiomas de la obra.");
    } else {
        let items: Vec<(Seg, &str, bool)> =
            langs.iter().map(|(c, n)| (Seg::Text(n.as_str()), "El idioma desde el que se traducen los otros", f.base == *c)).collect();
        if let Some(i) = theme::group(ui, &items) {
            f.base = langs[i].0.clone();
        }
    }
    err_line(ui, &err("obra.idioma_base"));

    let bold_what = match f.bold {
        Bold::Auto => "Automática: negrita suave sobre el dibujo y en globos translúcidos; en globos lisos, no.",
        Bold::Yes => "Negrita suave en todos los textos.",
        Bold::No => "Sin negrita, salvo donde las letras de la raw son claramente más gruesas.",
    };
    value_head(ui, "Negrita", bold_what);
    choice(
        ui,
        &mut f.bold,
        &[
            (Bold::Auto, "Automática", "Según dónde va cada texto"),
            (Bold::Yes, "Sí", "En todos los textos"),
            (Bold::No, "No", "Solo donde la raw es más gruesa"),
        ],
    );
    err_line(ui, &err("obra.negrita"));

    value_head(ui, "Contorno", "Un borde alrededor de las letras para leerlas sobre el dibujo, en px de la raw. 0: sin contorno.");
    ui.horizontal(|ui| {
        ui.add_sized(
            [72.0, 28.0],
            egui::DragValue::new(&mut f.contorno)
                .range(0.0..=20.0)
                .speed(0.1)
                .custom_formatter(|n, _| if n.fract() == 0.0 { format!("{n:.0} px") } else { format!("{n:.1} px") })
                .custom_parser(|t| t.trim().trim_end_matches("px").trim().replace(',', ".").parse().ok()),
        )
        .on_hover_text("Arrastra o escribe el grosor");
        if f.contorno > 0.0 {
            ui.add_space(8.0);
            let (rect, sw) = ui.allocate_exact_size(Vec2::new(40.0, 28.0), egui::Sense::click());
            let c = f.contorno_color;
            ui.painter().rect(
                rect.shrink2(Vec2::new(2.0, 3.0)),
                egui::CornerRadius::same(3),
                egui::Color32::from_rgb(c[0], c[1], c[2]),
                egui::Stroke::new(1.0, theme::line2()),
                egui::StrokeKind::Outside,
            );
            let sw = sw.on_hover_text("Color del contorno").on_hover_cursor(egui::CursorIcon::PointingHand);
            sw.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Color del contorno"));
            let out = super::color::popup(&sw, super::color::Ask { which: "rules-outline", now: c, none: None, fill: None, recent, work, keys });
            if let Some(c) = out.color {
                f.contorno_color = c;
            }
            ui.add_space(6.0);
            super::config::muted(ui, if f.contorno_color == [255, 255, 255] { "Blanco".to_string() } else { rules::hex(f.contorno_color) });
        }
    });
    err_line(ui, &format!("{}{}", err("obra.contorno"), err("obra.contorno_color")));

    let dir_what = match f.sentido.as_str() {
        "rtl" => "De derecha a izquierda, como un manga.",
        "ltr" => "De izquierda a derecha, como un webtoon o un cómic.",
        _ => "Automático: de izquierda a derecha si el original es coreano o chino; si no, de derecha a izquierda.",
    };
    value_head(ui, "Orden de lectura", &format!("El orden de los globos al leer una página. {dir_what}"));
    let mut dir = f.sentido.clone();
    choice_str(
        ui,
        &mut dir,
        &[("", "Automático", "Por el idioma original"), ("rtl", "Derecha a izquierda", "Manga"), ("ltr", "Izquierda a derecha", "Webtoon, cómic")],
    );
    f.sentido = dir;
    err_line(ui, &err("obra.sentido"));

    let sfx_what = match f.sfx.as_str() {
        "traducir" => "Completo: se limpian y se letrean traducidas, con la forma y el color de la raw.",
        "nota" => "Nota: se dejan dibujadas y la traducción va al lado, en chico.",
        "dejar" => "Se dejan como están dibujadas.",
        _ => "Automático: lo que digan las reglas de traducción; si no dicen nada, se traducen cuando la raw está en alfabeto latino.",
    };
    value_head(ui, "Onomatopeyas del dibujo", sfx_what);
    let mut sfx = f.sfx.clone();
    choice_str(
        ui,
        &mut sfx,
        &[
            ("", "Automático", "Por las reglas y la raw"),
            ("traducir", "Completo", "Limpiar y letrear traducidas como la raw"),
            ("nota", "Nota", "Dejarlas y poner la traducción al lado, en chico"),
            ("dejar", "Dejar como están", "No se tocan"),
        ],
    );
    f.sfx = sfx;
    err_line(ui, &err("obra.sfx"));
    // (a language of its own: one in full, another with notes, with one cleaning)
    if f.idiomas.len() > 1 {
        for l in f.idiomas.clone() {
            let mut v = f.sfx_langs.get(&l).cloned().unwrap_or_default();
            ui.add_space(4.0);
            ui.label(egui::RichText::new(format!("En {}", crate::rules::lang_name(&l))).size(theme::fs_sm()).color(theme::muted()));
            choice_str(
                ui,
                &mut v,
                &[("", "Como la obra", "Lo de arriba"), ("traducir", "Completo", "Limpiar y letrear traducidas"), ("nota", "Nota", "La traducción al lado, en chico"), ("dejar", "Dejar", "No se tocan")],
            );
            if v.is_empty() {
                f.sfx_langs.remove(&l);
            } else {
                f.sfx_langs.insert(l, v);
            }
        }
        err_line(ui, &err("obra.sfx_idiomas"));
    }
}

/// The line under a value: its error, or the same room empty (nothing moves when one shows).
fn err_line(ui: &mut egui::Ui, error: &str) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), theme::fs_sm() + 14.0), egui::Sense::hover());
    if !error.is_empty() {
        ui.painter().text(rect.left_top() + Vec2::new(0.0, 3.0), egui::Align2::LEFT_TOP, error, egui::FontId::proportional(theme::fs_sm()), theme::err());
    }
}

fn choice_str(ui: &mut egui::Ui, now: &mut String, opts: &[(&str, &str, &str)]) {
    let items: Vec<(Seg, &str, bool)> = opts.iter().map(|(v, l, tip)| (Seg::Text(l), *tip, now == v)).collect();
    if let Some(i) = theme::group(ui, &items) {
        *now = opts[i].0.to_string();
    }
}

/// A list of rules: each in place, moved up or down, taken out; one more at the end.
fn lines(ui: &mut egui::Ui, id: &str, list: &mut Vec<String>, problems: &std::collections::BTreeMap<String, String>, add: &str) {
    ui.set_max_width(FIELD_W);
    let mut act = None;
    let n = list.len();
    for (i, l) in list.iter_mut().enumerate() {
        let bad = problems.get(&format!("{id}.{i}")).cloned().unwrap_or_default();
        ui.horizontal(|ui| {
            let w = FIELD_W - 104.0;
            let r = theme::edit(
                ui,
                egui::TextEdit::multiline(l).id(egui::Id::unique((id, i, "rules-line"))).desired_width(w).desired_rows(1).hint_text(if bad.is_empty() {
                    "Una regla"
                } else {
                    bad.as_str()
                }),
            );
            if !bad.is_empty() {
                ui.painter().rect_stroke(
                    r.rect.expand(1.0),
                    egui::CornerRadius::same(theme::radius()),
                    egui::Stroke::new(1.0, theme::err()),
                    egui::StrokeKind::Outside,
                );
            }
            ui.add_space(6.0);
            let btns = vec![
                Btn::icon_only("chevron-up", "Subir").size(Size::Sm).disabled((i == 0).then_some("Ya es la primera")),
                Btn::icon_only("chevron-down", "Bajar").size(Size::Sm).disabled((i + 1 == n).then_some("Ya es la última")),
                Btn::icon_only("trash-2", "Quitar esta regla").size(Size::Sm),
            ];
            if let Some(b) = theme::buttons(ui, btns) {
                act = Some((i, b));
            }
        });
        ui.add_space(4.0);
    }
    match act {
        Some((i, 0)) => list.swap(i, i - 1),
        Some((i, 1)) => list.swap(i, i + 1),
        Some((i, _)) => {
            list.remove(i);
        }
        None => {}
    }
    ui.add_space(4.0);
    if Btn::secondary(add).icon("plus").show(ui).clicked() {
        list.push(String::new());
        let at = list.len() - 1;
        ui.ctx().memory_mut(|m| m.request_focus(egui::Id::unique((id, at, "rules-line"))));
    }
}

fn estilo(ui: &mut egui::Ui, r: &mut Rules) {
    super::config::muted(ui, "Cómo se escribe cada idioma en esta obra: tratamiento, números, risas, signos.");
    let problems = r.problems.clone();
    let Some(f) = &mut r.form else { return };
    for l in f.style_langs() {
        super::config::head(ui, "languages", &rules::lang_name(&l), None);
        let list = f.estilo.entry(l.clone()).or_default();
        lines(ui, &format!("estilo.{l}"), list, &problems, "Añadir regla");
        ui.add_space(6.0);
    }
    // (a language left with no rules isn't written as an empty list)
    f.estilo.retain(|_, v| !v.is_empty());
}

/// The glossary rows a search shows (all with none).
fn shown_rows(f: &Form, q: &str) -> Vec<usize> {
    (0..f.glosario.len()).filter(|i| q.trim().is_empty() || f.glosario[*i].holds(q.trim())).collect()
}

fn glosario(ui: &mut egui::Ui, r: &mut Rules) {
    let Some(f) = &r.form else { return };
    let total = f.glosario.len();
    let langs = f.term_langs();
    if total == 0 {
        ui.add_space(12.0);
        ui.label(RichText::new("Todavía no hay términos").font(theme::semi(theme::fs_lg())));
        ui.add_space(2.0);
        super::config::muted(
            ui,
            "El glosario mantiene iguales los nombres y términos en todos los capítulos: la IA y los agentes usan estas traducciones tal cual en cada página.",
        );
        super::config::muted(
            ui,
            "Empieza por los nombres de los personajes y los lugares. Los agentes añaden los que encuentran; lo que escribe una persona no lo cambian.",
        );
        ui.add_space(12.0);
        if Btn::primary("Añadir el primer término").icon("plus").show(ui).clicked()
            && let Some(f) = &mut r.form
        {
            f.glosario.push(Term::new());
            r.focus = Some(0);
        }
        return;
    }
    super::config::muted(
        ui,
        "La IA y los agentes usan estas traducciones tal cual en cada página. Un agente que encuentra un término nuevo lo añade al final; lo que ya está no lo cambia.",
    );
    ui.add_space(10.0);
    let mut add = false;
    ui.horizontal(|ui| {
        let te = theme::edit(ui, egui::TextEdit::singleline(&mut r.search).id_salt("rules-search").desired_width(280.0).hint_text("Buscar en el glosario"));
        te.widget_info(|| egui::WidgetInfo::labeled(egui::Role::SearchInput, true, "Buscar en el glosario"));
        ui.add_space(10.0);
        let shown = r.form.as_ref().map_or(0, |f| shown_rows(f, &r.search).len());
        let count = if r.search.trim().is_empty() { format!("{total} término{}", if total == 1 { "" } else { "s" }) } else { format!("{shown} de {total}") };
        super::config::muted(ui, count);
        theme::at_right(ui, "rules-add", |ui| add = Btn::secondary("Añadir término").icon("plus").tip("Una fila nueva al final").show(ui).clicked());
    });
    if add && let Some(f) = &mut r.form {
        f.glosario.push(Term::new());
        r.focus = Some(f.glosario.len() - 1);
        r.search.clear();
    }
    ui.add_space(8.0);
    // (the columns: the original, each language, the context, the row's x)
    let w = ui.available_width().min(WIDE);
    let x_w = 34.0;
    let gap = 8.0;
    let cols = 2 + langs.len();
    let unit = (w - x_w - gap * cols as f32) / (cols as f32 + 0.6);
    let widths: Vec<f32> = std::iter::once(unit).chain(langs.iter().map(|_| unit)).chain(std::iter::once(unit * 1.6)).collect();
    let one_lang = langs.len() == 1;
    let heads: Vec<String> = std::iter::once("Original".to_string())
        .chain(langs.iter().map(|l| if one_lang { "Traducción".to_string() } else { format!("Traducción, {}", rules::lang_name(l).to_lowercase()) }))
        .chain(std::iter::once("Contexto".to_string()))
        .collect();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for (h, cw) in heads.iter().zip(&widths) {
            ui.add_sized([*cw, 18.0], egui::Label::new(RichText::new(h).size(theme::fs_sm()).color(theme::muted())).truncate());
        }
    });
    ui.add_space(2.0);
    let y = ui.cursor().top();
    ui.painter().hline(ui.max_rect().left()..=ui.max_rect().left() + w, y, egui::Stroke::new(1.0, theme::line()));
    ui.add_space(4.0);
    let rows = r.form.as_ref().map(|f| shown_rows(f, &r.search)).unwrap_or_default();
    if rows.is_empty() {
        ui.add_space(8.0);
        super::config::muted(ui, format!("Ningún término tiene «{}».", r.search.trim()));
    }
    let mut remove = None;
    let focus = r.focus.take();
    let problems: Vec<(usize, String, String)> = rows
        .iter()
        .flat_map(|&i| {
            [(i, "original".to_string(), r.term_problem(i, "original").to_string()), (i, "traduccion".to_string(), r.term_problem(i, "traduccion").to_string())]
        })
        .collect();
    let bad = |i: usize, col: &str| problems.iter().find(|(j, c, _)| *j == i && c == col).map(|p| p.2.clone()).unwrap_or_default();
    let Some(f) = &mut r.form else { return };
    let base = f.base.clone();
    for i in rows {
        let t = &mut f.glosario[i];
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            let e = bad(i, "original");
            let r0 = cell(ui, &mut t.original, ("gl-o", i), widths[0], if e.is_empty() { "Original" } else { &e }, &e, &format!("Original, fila {}", i + 1));
            if focus == Some(i) {
                r0.request_focus();
                r0.scroll_to_me(Some(egui::Align::Center));
            }
            for (k, l) in langs.iter().enumerate() {
                let e = if *l == base { bad(i, "traduccion") } else { String::new() };
                let base_words = t.in_lang(&base).to_string();
                let hint = if !e.is_empty() {
                    e.clone()
                } else if *l == base {
                    "Traducción".into()
                } else if base_words.is_empty() {
                    "Igual que el idioma base".into()
                } else {
                    base_words
                };
                let mut v = t.tr.get(l).cloned().unwrap_or_default();
                let name = format!("Traducción {}, fila {}", rules::lang_name(l).to_lowercase(), i + 1);
                if cell(ui, &mut v, ("gl-t", i, k), widths[1 + k], &hint, &e, &name).changed() {
                    t.tr.insert(l.clone(), v);
                }
            }
            cell(ui, &mut t.contexto, ("gl-c", i), widths[widths.len() - 1], "Cuándo se usa, por qué", "", &format!("Contexto, fila {}", i + 1));
            if Btn::icon_only("trash-2", "Quitar este término").size(Size::Sm).show(ui).clicked() {
                remove = Some(i);
            }
        });
        // (what's wrong with the row, in words under it: the red cells say where)
        let said: Vec<String> = ["original", "traduccion"].iter().map(|c| bad(i, c)).filter(|e| !e.is_empty()).collect();
        if !said.is_empty() {
            ui.label(RichText::new(said.join(" ")).size(theme::fs_sm()).color(theme::err()));
        }
        ui.add_space(3.0);
    }
    if let Some(i) = remove {
        f.glosario.remove(i);
    }
}

/// A glossary cell: a field without its own label (the column says it), red when refused.
fn cell(ui: &mut egui::Ui, text: &mut String, id: impl std::hash::Hash + std::fmt::Debug, w: f32, hint: &str, error: &str, name: &str) -> egui::Response {
    let hint_col = if error.is_empty() { theme::muted() } else { theme::err() };
    let r = theme::edit(ui, egui::TextEdit::singleline(text).id_salt(id).desired_width(w - 12.0).hint_text(RichText::new(hint).color(hint_col)));
    let name = name.to_string();
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, &name));
    if !error.is_empty() {
        ui.painter().rect_stroke(
            r.rect.expand(1.0),
            egui::CornerRadius::same(theme::radius()),
            egui::Stroke::new(1.0, theme::err()),
            egui::StrokeKind::Outside,
        );
        return r.on_hover_text(error);
    }
    r
}

fn archivo(ui: &mut egui::Ui, r: &mut Rules) {
    if let Some(e) = &r.broken {
        ui.label(RichText::new(format!("El archivo tiene un error y el formulario no puede mostrarlo: {e}")).size(theme::fs_md()).color(theme::err()));
        ui.add_space(6.0);
    }
    super::config::muted(
        ui,
        "El archivo rules.yaml tal cual, para lo que el formulario no tiene: las voces de los personajes, el typeo, los títulos de capítulo. Se valida al guardar.",
    );
    ui.add_space(8.0);
    let locked = r.form_changed();
    if locked {
        super::config::muted(ui, "Guarda o descarta los cambios del formulario para editar el archivo.");
        ui.add_space(6.0);
    }
    let w = ui.available_width().min(WIDE);
    let mut shown = if locked { r.text.clone() } else { std::mem::take(&mut r.file) };
    // (a box of its own the height of the screen: a long glossary scrolls inside it)
    let high = (ui.ctx().content_rect().height() - ui.cursor().top() - 70.0).max(320.0);
    egui::ScrollArea::vertical().id_salt("rules-file-scroll").max_height(high).auto_shrink([false, true]).show(ui, |ui| {
        let te = theme::edit(
            ui,
            egui::TextEdit::multiline(&mut shown).id_salt("rules-file").code_editor().desired_width(w - 16.0).desired_rows(24).interactive(!locked),
        );
        te.widget_info(|| egui::WidgetInfo::labeled(egui::Role::MultilineTextInput, true, "El archivo de reglas"));
    });
    if !locked {
        r.file = shown;
    }
    theme::error_line(ui, r.problem("archivo"));
}
