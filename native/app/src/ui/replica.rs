//! Replicar tipeo: the button and the quiet offer in Textos, the sheet, the job's row in Trabajos. What goes where is
//! replica.rs's; here, what is chosen and when it's done on the open page.

use eframe::egui::{self, RichText, Vec2};

use crate::api::ScriptView;
use crate::app::CapikomaApp;
use crate::replica::{self, Choice, Ent, GuionHow, Job, Other, Plan, Sheet, Txt};
use crate::state::{Cmd, Dialog};
use crate::theme::{self, Btn, Seg, Size};

const W: f32 = 540.0;
const LABEL_W: f32 = 104.0;
/// The room of the line that says what will happen: three lines at most, a choice that changes it moves nothing.
const LINE_H: f32 = 54.0;

/// The button's tooltip.
pub const TIP: &str = "Replicar tipeo: copia el lugar y la forma de los textos de otro idioma";

/// A replica waiting for the guion it's written over, on the open page.
#[derive(Clone, Debug, PartialEq)]
pub struct Wait {
    pub key: String,
    pub from: String,
    pub to: String,
    pub copied_from: Option<usize>,
    pub src_ents: Vec<Ent>,
    pub sheet_on: bool,
    pub replace_all: bool,
    /// The guion before and after, when it was written.
    pub guion: Option<(String, String)>,
    pub how: &'static str,
    pub at: web_time::Instant,
}

/// One replica's place in the page's history: its guion goes with its Ctrl+Z.
#[derive(Clone, Debug, PartialEq)]
pub struct GuionStep {
    pub at: u64,
    pub done: bool,
    pub before: String,
    pub after: String,
}

/// The other languages with what they have here: None while their guiones are being read.
fn others(app: &CapikomaApp, to: &str) -> Option<Vec<Other>> {
    let (key, read) = app.state.pg.others_guion.as_ref()?;
    if *key != format!("{}/{to}", app.state.pg.key) {
        return None;
    }
    let (base, langs) = app.state.langs();
    let empty = ScriptView::default();
    let mut all: Vec<String> = langs;
    if !all.contains(&base) {
        all.insert(0, base);
    }
    Some(
        all.into_iter()
            .filter(|l| l != to)
            .map(|l| {
                let texts = app.editor.texts_in(&l);
                let guion = read.iter().find(|(x, _)| *x == l).map_or(&empty, |(_, v)| v).clone();
                Other { lang: l, texts, guion }
            })
            .collect(),
    )
}

/// Each frame of Textos: the other languages' guiones read once a page, a replica waiting for its guion done.
pub fn tick(app: &mut CapikomaApp, lang: &str) -> Vec<Cmd> {
    let mut cmds = vec![];
    let want = format!("{}/{lang}", app.state.pg.key);
    if app.state.pg.others_asked != want {
        app.state.pg.others_asked = want;
        cmds.extend(read_cmd(app, lang));
    }
    let g = &app.state.pg.guion;
    if app.editor.panel.replica_wait.as_ref().is_some_and(|w| w.key != app.state.pg.key) {
        app.editor.panel.replica_wait = None;
    }
    if !g.saving
        && g.pending.is_none()
        && g.retry_at.is_none()
        && g.loaded
        && g.lang == lang
        && app.editor.open.as_ref().is_some_and(|o| o.key == app.state.pg.key)
        && let Some(w) = app.editor.panel.replica_wait.take()
    {
        if g.err.is_empty() {
            here(app, w);
        } else {
            let e = g.err.clone();
            app.state.toast(format!("No se pudo replicar: el guion no se guardó. {e}"), true);
        }
    }
    undo_of_guion(app);
    cmds
}

fn read_cmd(app: &CapikomaApp, to: &str) -> Vec<Cmd> {
    let Some((p, ch, pg)) = crate::pagestate::split_key(&app.state.pg.key) else { return vec![] };
    let (base, mut langs) = app.state.langs();
    if !langs.contains(&base) {
        langs.push(base);
    }
    langs.retain(|l| l != to);
    vec![Cmd::ReplicaRead { p, ch, pg, to: to.to_string(), langs }]
}

/// Ctrl+Z went past a replica that wrote the guion: the guion back; a redo likewise.
fn undo_of_guion(app: &mut CapikomaApp) {
    if app.editor.panel.replica_steps.is_empty() {
        return;
    }
    let now: Vec<Option<bool>> = app.editor.panel.replica_steps.iter().map(|st| app.editor.history_has(st.at)).collect();
    let mut write = None;
    for (st, has) in app.editor.panel.replica_steps.iter_mut().zip(&now) {
        if st.done && *has == Some(false) {
            st.done = false;
            write = Some(st.before.clone());
        } else if !st.done && *has == Some(true) {
            st.done = true;
            write = Some(st.after.clone());
        }
    }
    if let Some(t) = write {
        let g = &mut app.state.pg.guion;
        g.text = t;
        g.caret = 0;
        g.move_caret = Some(0);
        app.state.guion_typed();
    }
}

/// The replica on the open page, one Ctrl+Z.
fn here(app: &mut CapikomaApp, w: Wait) {
    if !w.sheet_on {
        finish(app, &w, 0, 0);
        return;
    }
    let Some(page) = app.editor.open.as_ref().map(|o| o.page) else { return };
    let texts = app.editor.texts_of(page);
    let ents: Vec<Ent> = app.state.pg.guion.entries.iter().map(Ent::from).collect();
    let p = replica::plan(
        &replica::txts(&replica::in_order(&texts, &w.from)),
        &w.src_ents,
        &replica::txts(&replica::in_order(&texts, &w.to)),
        &ents,
        w.copied_from,
        w.replace_all,
    );
    let rooms = replica::rooms_of(&app.state.pg.guion.items);
    let tags = app.state.pg.tags().to_vec();
    let (families, faces) = super::type_panel::names_owned(app);
    let ask = replica::Ask { to: &w.to, tags: &tags, names: textstyle_names(&families, &faces), rooms: &rooms };
    let mut out = Err("no se hizo nada".to_string());
    let was = app.editor.history_pos();
    let r = app.editor.cap.host.group(Some(page), |h| {
        out = replica::lay_all(h, page, &p, &w.from, &texts, &ask);
        Ok(())
    });
    if let Err(e) = r {
        out = Err(e.to_string());
    }
    match out {
        Ok(done) => {
            let lang = w.to.clone();
            // (what it made was the last active layer: nothing of it stays selected)
            app.editor.deselect_text(&lang);
            for (e, layer) in &done.links {
                let Some(id) = ents.get(*e).map(|x| x.id.clone()).filter(|i| !i.is_empty()) else { continue };
                if p.items.iter().any(|i| i.entry == Some(*e) && matches!(i.put, replica::Put::New(_))) {
                    app.editor.link_when_made(&lang, id, layer);
                } else {
                    app.editor.links.push((lang.clone(), id, Some(layer.clone())));
                }
            }
            let loose = done.loose.iter().filter_map(|k| ents.get(*k)).filter(|e| !e.id.is_empty()).map(|e| (lang.clone(), e.id.clone(), None));
            if done.made > 0 {
                app.editor.loose_links.extend(loose);
            } else {
                app.editor.links.extend(loose);
            }
            if let Some((before, after)) = w.guion.clone() {
                let at = app.editor.history_state();
                app.editor.panel.replica_steps.push(GuionStep { at, done: true, before, after });
            }
            finish(app, &w, done.made + done.moved, done.small.len());
        }
        Err(e) => {
            // (what it got to do is one step: it goes back whole)
            if app.editor.history_pos() > was {
                app.editor.undo(false);
            }
            app.state.toast(format!("No se pudo replicar: {e}"), true);
        }
    }
}

fn textstyle_names<'a>(
    families: &'a std::collections::HashMap<String, String>,
    faces: &'a std::collections::HashMap<String, String>,
) -> crate::textstyle::Names<'a> {
    crate::textstyle::Names { families, faces }
}

fn finish(app: &mut CapikomaApp, w: &Wait, texts: usize, small: usize) {
    crate::telemetry::replica(w.sheet_on, w.how, w.replace_all, "page", texts, 1, 0, w.at.elapsed().as_secs_f64() * 1000.0);
    let (from, to) = (w.from.to_uppercase(), w.to.to_uppercase());
    let said = if w.sheet_on {
        format!("{} de {from} replicados en {to}.", if texts == 1 { "1 texto".to_string() } else { format!("{texts} textos") })
    } else {
        format!("Guion de {from} copiado en {to}.")
    };
    match replica::small_said(small) {
        Some(s) => app.state.toast(format!("{said} {s}"), false),
        None => app.state.toast(said, false),
    }
}

/// Offered plainly here: this language has no placed texts and another has. -> the source's language and how many.
pub fn offered(app: &CapikomaApp, lang: &str) -> Option<(String, usize)> {
    if app.editor.texts_in(lang) > 0 {
        return None;
    }
    let (base, langs) = app.state.langs();
    let mut best: Option<(String, usize)> = None;
    for l in langs.iter().chain([&base]).filter(|l| *l != lang) {
        let n = app.editor.texts_in(l);
        if n > 0 && (best.as_ref().is_none_or(|b| n > b.1) || (*l == base && best.as_ref().is_some_and(|b| n == b.1))) {
            best = Some((l.clone(), n));
        }
    }
    best
}

/// The quiet line with its button: in the list's free space and under the guion. -> pressed.
pub fn offer_line(ui: &mut egui::Ui, from: &str, n: usize) -> bool {
    let said = format!("{} de {} en esta página", if n == 1 { "1 texto".to_string() } else { format!("{n} textos") }, from.to_uppercase());
    let mut pressed = false;
    ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), 18.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.label(RichText::new(said).size(theme::fs_xs()).color(theme::muted()));
        pressed = Btn::quiet("Replicar tipeo").size(Size::Sm).tip("Copia el lugar y la forma de sus textos a este idioma; tú eliges qué").show(ui).clicked();
    });
    pressed
}

/// Why the button is off, when it is.
pub fn why_off(app: &CapikomaApp, lang: &str) -> Option<&'static str> {
    if app.editor.open.is_none() {
        return Some("La página aún se está abriendo");
    }
    let read = others(app, lang);
    let some = match read {
        Some(o) => o.iter().any(Other::has_some),
        None => offered(app, lang).is_some(),
    };
    let reading = app.state.pg.others_guion.as_ref().is_none_or(|(k, _)| *k != format!("{}/{lang}", app.state.pg.key));
    (!some && !reading).then_some(replica::NOTHING)
}

/// The sheet open on language `to`.
pub fn open(app: &mut CapikomaApp, to: &str) -> Vec<Cmd> {
    let Some((p, ch, pg)) = crate::pagestate::split_key(&app.state.pg.key) else { return vec![] };
    app.state.dialog = Some(Dialog::Replica(Box::new(Sheet::new(&p, &ch, &pg, to))));
    read_cmd(app, to)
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

/// What this page's plan would be with the sheet's choices (for its line, its guion not written yet).
fn plan_now(app: &CapikomaApp, d: &Sheet, source: &Other) -> (Plan, usize, usize, bool) {
    let empty = std::collections::HashMap::new();
    let texts = app.editor.open.as_ref().map_or(&empty, |o| &o.texts);
    let src_ents: Vec<Ent> = source.guion.entries.iter().map(Ent::from).collect();
    let mine: Vec<Ent> = app.state.pg.guion.entries.iter().map(Ent::from).collect();
    let how = replica::page_how(d.guion, !mine.is_empty(), !src_ents.is_empty());
    let bare: Vec<Ent> = src_ents.iter().map(|e| Ent { layer: None, ..e.clone() }).collect();
    let (ents, copied_from) = match how {
        GuionHow::Off => (mine, None),
        GuionHow::Copy | GuionHow::Replace => (bare, Some(0)),
        GuionHow::Append => {
            let had = mine.len();
            (mine.into_iter().chain(bare).collect(), Some(had))
        }
    };
    let src: Vec<Txt> = replica::txts(&replica::in_order(texts, &d.from));
    let have: Vec<Txt> = replica::txts(&replica::in_order(texts, &d.to));
    let n = ents.len();
    (replica::plan(&src, &src_ents, &have, &ents, copied_from, d.replace_all), src.len(), n, copied_from.is_some())
}

/// The sheet's inside. -> (Replicar was pressed and asked, cancelled).
pub fn sheet(app: &mut CapikomaApp, ui: &mut egui::Ui, d: &Sheet, cmds: &mut Vec<Cmd>) -> (bool, bool) {
    ui.set_width(W);
    let to_u = d.to.to_uppercase();
    ui.label(RichText::new(format!("Replicar tipeo a {to_u}")).font(theme::semi(theme::fs_xl())));
    ui.add_space(12.0);
    let mut sent = d.clone();
    let list = others(app, &d.to);
    let Some(list) = list else {
        ui.horizontal(|ui| {
            ui.add(egui::Spinner::new().size(14.0).color(theme::muted()));
            ui.label(RichText::new("Leyendo los otros idiomas").size(theme::fs_md()).color(theme::muted()));
        });
        ui.add_space(12.0);
        let cancel = Btn::secondary("Cancelar").tip("Esc").show(ui).clicked();
        return (false, cancel);
    };
    let usable: Vec<&Other> = list.iter().filter(|o| o.has_some()).collect();
    if d.from.is_empty() || !usable.iter().any(|o| o.lang == d.from) {
        let (base, _) = app.state.langs();
        sent.from = replica::best_source(&list, &base).unwrap_or_default();
    }
    let source = list.iter().find(|o| o.lang == sent.from).cloned().unwrap_or_default();
    let mine_has = !app.state.pg.guion.entries.is_empty();
    let source_has = source.entries() > 0;
    let n_mine = app.editor.texts_in(&d.to);
    row(ui, "Desde", |ui| {
        let names: Vec<String> = usable.iter().map(|o| o.lang.to_uppercase()).collect();
        let tips: Vec<String> = usable
            .iter()
            .map(|o| {
                format!(
                    "{} en esta página, {} en su guion",
                    if o.texts == 1 { "1 texto".to_string() } else { format!("{} textos", o.texts) },
                    if o.entries() == 1 { "1 entrada".to_string() } else { format!("{} entradas", o.entries()) }
                )
            })
            .collect();
        let items: Vec<(Seg, &str, bool)> = usable.iter().enumerate().map(|(i, o)| (Seg::Text(&names[i]), tips[i].as_str(), o.lang == sent.from)).collect();
        if let Some(i) = theme::group(ui, &items) {
            sent.from = usable[i].lang.clone();
        }
    });
    row(ui, "Qué replicar", |ui| {
        let mut on = d.sheet_on;
        theme::check(ui, &mut on, "Los textos en la hoja", true).on_hover_text(
            "El lugar y la forma de cada texto: posición, caja, elipse, contorno, giro, perspectiva, tamaño, interlineado y lo que difiere de su etiqueta",
        );
        sent.sheet_on = on;
    });
    row(ui, "", |ui| {
        if mine_has {
            ui.label(RichText::new("Los textos del guion").size(theme::fs_md())).on_hover_text(format!("{to_u} ya tiene su guion: no cambia si no lo eliges"));
            let items = [
                (Seg::Text("No tocarlo"), "Tu guion queda igual", d.guion == GuionHow::Off),
                (Seg::Text("Añadir al final"), "Las entradas de otro idioma van después de las tuyas", d.guion == GuionHow::Append),
                (Seg::Text("Reemplazar"), "Tu guion se reemplaza. Un Ctrl+Z lo trae de vuelta", d.guion == GuionHow::Replace),
            ];
            if source_has && let Some(i) = theme::group(ui, &items) {
                sent.guion = [GuionHow::Off, GuionHow::Append, GuionHow::Replace][i];
            }
            if !source_has {
                ui.label(RichText::new(format!("{} no tiene guion", sent.from.to_uppercase())).size(theme::fs_sm()).color(theme::muted()));
            }
        } else {
            let mut on = d.guion == GuionHow::Copy;
            let why = if source_has {
                "Sus entradas, con etiquetas y comentarios, para traducir sobre ellas".to_string()
            } else {
                format!("{} no tiene guion", sent.from.to_uppercase())
            };
            theme::check(ui, &mut on, "Los textos del guion", source_has).on_hover_text(&why).on_disabled_hover_text(&why);
            sent.guion = if on && source_has { GuionHow::Copy } else { GuionHow::Off };
        }
    });
    if sent.sheet_on && n_mine > 0 {
        let word = if n_mine == 1 { format!("1 texto de {to_u} colocado") } else { format!("{n_mine} textos de {to_u} colocados") };
        row(ui, "Ya hay", |ui| {
            ui.label(RichText::new(word).size(theme::fs_md()));
            ui.add_space(8.0);
            let mut on = d.replace_all;
            theme::check(ui, &mut on, "Reemplazar todo", true).on_hover_text(
                "Borra todos sus textos de esta página antes de copiar. Sin esto, cada uno va al sitio de su pareja con sus palabras y los demás se quedan",
            );
            sent.replace_all = on;
        });
    } else {
        sent.replace_all = false;
    }
    row(ui, "Alcance", |ui| {
        let items = [
            (Seg::Text("Esta página"), "Un Ctrl+Z la deshace", !d.all),
            (Seg::Text("Todo el capítulo"), replica::NO_CHAPTER.unwrap_or("Cada página con sus números, en Trabajos"), d.all),
        ];
        if let Some(i) = theme::group(ui, &items)
            && replica::NO_CHAPTER.is_none()
        {
            sent.all = i == 1;
            if sent.all && d.pages.is_none() {
                let pages: Vec<String> = app.state.chapter_pages().into_iter().map(|p| p.page).collect();
                cmds.push(Cmd::ReplicaPages { work: d.work.clone(), chapter: d.chapter.clone(), pages });
            }
        }
    });
    // ---- the line
    let (p, n_src, n_ents, copied) = plan_now(app, &sent, &source);
    let mut line = if sent.sheet_on {
        replica::line(&p, n_src, n_ents, &sent.from, &d.to, copied)
    } else if sent.guion == GuionHow::Off {
        "Elige qué replicar.".to_string()
    } else {
        format!("El guion de {} se copia a {to_u}; la página no cambia.", sent.from.to_uppercase())
    };
    if sent.all {
        line = match sent.pages_with() {
            Some((with, all)) => format!(
                "Esta página: {line} Todo el capítulo: {with} de {all} páginas tienen textos de {}, cada una con sus números.",
                sent.from.to_uppercase()
            ),
            None => format!("Esta página: {line} Contando las páginas del capítulo."),
        };
    }
    ui.add_space(2.0);
    let risky = sent.replace_all || sent.guion == GuionHow::Replace;
    if d.asked && risky {
        let place = if sent.all { "todo el capítulo" } else { "esta página" };
        let what = match (sent.replace_all, sent.guion == GuionHow::Replace) {
            (true, true) => format!("Se reemplazan los textos de {to_u} en {place} y su guion."),
            (true, false) => format!("Se reemplazan los textos de {to_u} en {place}."),
            _ => format!("Se reemplaza el guion de {to_u}{}.", if sent.all { " en cada página" } else { "" }),
        };
        let undo = if sent.all { "En las otras páginas no hay Ctrl+Z: queda Versiones." } else { "Un Ctrl+Z lo trae de vuelta." };
        line = format!("{what} {undo}");
    }
    ui.allocate_ui_with_layout(Vec2::new(W, LINE_H), egui::Layout::top_down(egui::Align::Min), |ui| {
        ui.set_min_height(LINE_H);
        ui.add(egui::Label::new(RichText::new(line).size(theme::fs_sm()).color(if d.asked && risky { theme::stale() } else { theme::text() })).wrap());
    });
    ui.add_space(6.0);
    let why_not =
        (!sent.sheet_on && sent.guion == GuionHow::Off).then_some("Elige qué replicar").or(if sent.from.is_empty() { Some(replica::NOTHING) } else { None });
    let main = if d.asked && risky { "Sí, reemplazar" } else { "Replicar" };
    let (mut ok, mut cancel) = (false, false);
    ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), theme::H), egui::Layout::right_to_left(egui::Align::Center), |ui| {
        let b = if d.asked && risky { Btn::danger(main) } else { Btn::primary(main).icon("copy") };
        match theme::buttons(ui, vec![Btn::secondary("Cancelar").tip("Esc"), b.disabled(why_not)]) {
            Some(0) => cancel = true,
            Some(_) if why_not.is_none() => {
                if risky && !d.asked {
                    sent.asked = true;
                } else {
                    ok = true;
                }
            }
            _ => {}
        }
    });
    if !risky {
        sent.asked = false;
    }
    if sent != *d
        && let Some(Dialog::Replica(x)) = &mut app.state.dialog
    {
        **x = sent.clone();
    }
    if ok {
        cmds.extend(start(app, &sent, &source));
    }
    (false, cancel)
}

/// The sheet's Replicar: the sheet closes, the job for the other pages starts, this page goes when its guion is written.
fn start(app: &mut CapikomaApp, d: &Sheet, source: &Other) -> Vec<Cmd> {
    let mut cmds = vec![];
    app.state.dialog = None;
    let g = &app.state.pg.guion;
    let mine_has = !g.entries.is_empty();
    let src_ents: Vec<Ent> = source.guion.entries.iter().map(Ent::from).collect();
    let how = replica::page_how(d.guion, mine_has, !src_ents.is_empty());
    let source_text = source.guion.text.clone().unwrap_or_default();
    let write = replica::guion_after(how, &g.text, g.entries.len(), &source_text);
    let what = match (how, d.sheet_on) {
        (GuionHow::Off, _) => "sheet",
        (GuionHow::Copy, true) => "sheet_copy",
        (GuionHow::Append, true) => "sheet_append",
        (GuionHow::Replace, true) => "sheet_replace",
        (GuionHow::Copy, false) => "copy",
        (GuionHow::Append, false) => "append",
        (GuionHow::Replace, false) => "replace",
    };
    let before = g.text.clone();
    // (what was just typed counts)
    cmds.extend(app.state.flush_guion());
    let mut w = Wait {
        key: app.state.pg.key.clone(),
        from: d.from.clone(),
        to: d.to.clone(),
        copied_from: None,
        src_ents,
        sheet_on: d.sheet_on,
        replace_all: d.replace_all,
        guion: None,
        how: what,
        at: web_time::Instant::now(),
    };
    if let Some((text, from)) = write {
        w.copied_from = Some(from);
        w.guion = Some((before, text.clone()));
        let g = &mut app.state.pg.guion;
        g.text = text;
        g.caret = 0;
        g.move_caret = Some(0);
        app.state.guion_typed();
        cmds.extend(app.state.flush_guion());
    }
    app.editor.panel.replica_wait = Some(w);
    if d.all {
        let pages: Vec<String> = app.state.chapter_pages().into_iter().map(|p| p.page).filter(|p| *p != d.page).collect();
        if !pages.is_empty() {
            let (_, faces) = super::type_panel::names_owned(app);
            let choice = Choice { from: d.from.clone(), to: d.to.clone(), sheet_on: d.sheet_on, guion: d.guion, replace_all: d.replace_all };
            cmds.extend(app.state.replica_job(&d.work, &d.chapter, pages, choice, faces, what));
        }
    }
    cmds
}

/// A replica's row in Trabajos: what it does, how far, Cancelar or Reintentar.
pub fn job_row(ui: &mut egui::Ui, j: &Job, cmds: &mut Vec<Cmd>) {
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(16.0), egui::Sense::hover());
        if j.failed() {
            theme::icon("triangle-alert", 15.0, theme::err()).paint_at(ui, rect);
        } else {
            ui.put(rect, egui::Spinner::new().size(14.0).color(theme::muted()));
        }
        ui.vertical(|ui| {
            ui.set_width(super::jobs::W - 24.0 - 12.0 - 16.0 - 8.0 - 230.0);
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.add(egui::Label::new(RichText::new(j.doing()).font(theme::semi(theme::fs_md()))).truncate());
            let facts = format!("{}, {} textos", j.chapter, j.texts);
            ui.add(egui::Label::new(RichText::new(&facts).size(theme::fs_sm()).color(theme::muted())).truncate()).on_hover_text(&facts);
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let failed = j.failed();
            let items = if failed {
                vec![
                    Btn::secondary("Reintentar").icon("refresh-cw").size(Size::Sm).tip("Otra vez las páginas que fallaron"),
                    Btn::secondary("Quitar").size(Size::Sm).tip("Dejarlo: lo ya replicado se queda"),
                ]
            } else {
                vec![Btn::secondary("Cancelar").size(Size::Sm).tip("Detener: lo ya replicado se queda")]
            };
            match theme::buttons(ui, items) {
                Some(0) if failed => cmds.push(Cmd::ReplicaAgain(j.id)),
                Some(_) => cmds.push(Cmd::ReplicaStop(j.id)),
                None => {}
            }
        });
    });
    if j.failed() {
        let why = j.errors.iter().map(|(p, e)| format!("{p}: {e}")).collect::<Vec<_>>().join("\n");
        ui.add(egui::Label::new(RichText::new(why).size(theme::fs_sm()).color(theme::err())).wrap());
    } else {
        ui.add_space(4.0);
        let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 4.0), egui::Sense::hover());
        let r = egui::CornerRadius::same(2);
        ui.painter().rect_filled(rect, r, theme::panel2());
        let w = rect.width() * j.done as f32 / j.pages.len().max(1) as f32;
        ui.painter().rect_filled(egui::Rect::from_min_size(rect.min, Vec2::new(w, 4.0)), r, theme::accent());
    }
    ui.add_space(6.0);
    let y = ui.cursor().top();
    ui.painter().hline(ui.max_rect().x_range(), y, egui::Stroke::new(1.0, theme::line()));
}
