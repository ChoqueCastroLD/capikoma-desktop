//! Traducir con IA: the button beside the guion and its quiet offer under an empty one, the chapter's button, the sheet
//! (what it will do and its price, Más opciones folded), the run's row in Trabajos, each page's mark in the strip and the
//! grid, and the suggestions from corrections in Reglas. What is chosen and followed is translate.rs's.

use eframe::egui::{self, RichText, Vec2};

use crate::app::CapikomaApp;
use crate::state::{Cmd, Dialog};
use crate::theme::{self, Btn, Seg, Size};
use crate::translate::{self, Model, PState, Run, Sheet, Suggestion};

const W: f32 = 560.0;
const LABEL_W: f32 = 104.0;
/// The room of the line that says what it will do: two lines, a choice that changes it moves nothing.
const LINE_H: f32 = 44.0;
/// The price's room, or why it can't start.
const PRICE_H: f32 = 36.0;

pub const TIP: &str = "Traducir con IA: el guion de esta página desde su raw";

/// Who pays for a run of this work, or why nobody can: the work's scan, as the person sees it.
pub(super) fn payer(app: &CapikomaApp, work: &str) -> Result<crate::api::Scan, String> {
    let Some(me) = app.state.me.as_ref().filter(|m| m.user.is_some()) else { return Err(NO_ACCOUNT.to_string()) };
    let id = app.state.works.ready().and_then(|l| l.iter().find(|w| w.id == work)).and_then(|w| w.scan);
    id.and_then(|id| me.scans.iter().find(|s| s.id == id)).cloned().ok_or_else(|| "Esta obra no pertenece a ninguno de tus scans.".to_string())
}

/// Why the button is off, when it is: what every paid tool asks (billing::paid_off).
pub fn why_off(app: &CapikomaApp, work: &str) -> Option<String> {
    super::billing::paid_off(app, work).map(|o| o.why)
}

/// The run followed, when it's of this chapter and still going.
fn running_here<'a>(app: &'a CapikomaApp, work: &str, chapter: &str) -> Option<&'a Run> {
    app.state.translate.as_ref().filter(|r| r.work == work && r.chapter == chapter && !r.ended)
}

/// The guion's button, in its header's group of icons.
pub fn button(app: &mut CapikomaApp, ui: &mut egui::Ui) -> Vec<Cmd> {
    let Some((p, ch, pg)) = crate::pagestate::split_key(&app.state.pg.key) else { return vec![] };
    let off = why_off(app, &p);
    let going = running_here(app, &p, &ch).map(Run::doing);
    let tip = going.clone().unwrap_or_else(|| TIP.to_string());
    let tint = if going.is_some() { theme::accent() } else { theme::muted() };
    if Btn::icon_only("languages", &tip).size(Size::Sm).tint(tint).disabled(off.as_deref()).show(ui).clicked() && off.is_none() {
        if going.is_some() {
            app.state.jobs.panel.open = true;
            app.state.jobs.panel.filter = crate::jobs::Filter::All;
            return vec![];
        }
        return app.state.ask_translate(&p, &ch, &pg);
    }
    vec![]
}

/// Under an empty guion, where the caret's line goes: this page's state in a run, or the offer. -> it drew.
pub fn offer_line(app: &mut CapikomaApp, ui: &mut egui::Ui, cmds: &mut Vec<Cmd>) -> bool {
    let Some((p, ch, pg)) = crate::pagestate::split_key(&app.state.pg.key) else { return false };
    let state = app.state.translate_state(&p, &ch, &pg).cloned();
    let empty = app.state.pg.guion.loaded && app.state.pg.guion.text.trim().is_empty();
    let lettered = super::type_panel::texts_without_guion(app);
    // (the scan's permission or balance is said here; a server without paid AI or a work of no scan, as before: nothing)
    let off = super::billing::paid_off(app, &p).filter(|_| payer(app, &p).is_ok());
    if state.is_none() && (!empty || (lettered == 0 && off.is_none() && why_off(app, &p).is_some())) {
        return false;
    }
    ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), 18.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        match &state {
            Some(s) if !s.done() => {
                ui.add(egui::Spinner::new().size(11.0).color(theme::muted()));
                ui.label(RichText::new(s.words()).size(theme::fs_xs()).color(theme::muted()));
            }
            Some(PState::Failed(why)) => {
                ui.label(RichText::new(format!("La traducción con IA de esta página falló: {why}")).size(theme::fs_xs()).color(theme::err()));
                if Btn::quiet("Reintentar").size(Size::Sm).tip("Traducir otra vez solo esta página").show(ui).clicked() {
                    cmds.extend(app.state.translate_retry(&pg));
                }
            }
            Some(s) if !empty => {
                ui.label(RichText::new(s.words()).size(theme::fs_xs()).color(theme::muted()));
            }
            // (texts on the page and no guion: said plainly, and the guion made from them)
            _ if lettered > 0 => {
                let said = if lettered == 1 { "1 texto en la página, sin guion".to_string() } else { format!("{lettered} textos en la página, sin guion") };
                ui.label(RichText::new(said).size(theme::fs_xs()).color(theme::muted()));
                if Btn::quiet("Hacer el guion con ellos")
                    .size(Size::Sm)
                    .tip("Una entrada por texto, en orden de lectura y enlazada a su texto")
                    .show(ui)
                    .clicked()
                {
                    super::type_panel::guion_from_texts(app);
                }
            }
            // (Traducir con IA can't be used: why, in sight, and Recargar when it's the balance)
            _ if off.is_some() => {
                let o = off.as_ref().unwrap();
                ui.add(egui::Label::new(RichText::new(format!("Sin guion. Traducir con IA: {}", lower_first(&o.why))).size(theme::fs_xs()).color(theme::stale())).truncate())
                    .on_hover_text(&o.why);
                if let Some(s) = &o.topup {
                    super::billing::recargar(&mut app.state, ui, s, Size::Sm);
                }
                read_raw_offer(app, ui);
            }
            _ => {
                // (a button in sight, not a link beside a note that said what the empty guion above already says)
                if Btn::secondary("Traducir con IA").paid().icon("languages").size(Size::Sm).tip("El guion de esta página, desde su raw").show(ui).clicked() {
                    cmds.extend(app.state.ask_translate(&p, &ch, &pg));
                }
                read_raw_offer(app, ui);
            }
        }
    });
    true
}

/// The free way beside the paid one, under an empty guion: the raw's text read on this PC, to translate by hand.
fn read_raw_offer(app: &mut CapikomaApp, ui: &mut egui::Ui) {
    if Btn::quiet("Leer raw").local().icon("scan-text").size(Size::Sm).tip("Lee el texto del raw en tu PC, sin gastar saldo, para traducirlo a mano").show(ui).clicked() {
        app.editor.panel.raw = true;
        app.editor.panel.list = false;
        #[cfg(not(target_arch = "wasm32"))]
        app.editor.read_raw(ui.ctx());
    }
}

fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or_else(String::new, |f| f.to_lowercase().chain(c).collect())
}

/// A page's mark in the strip and the grid: its icon and tint, while a run follows it.
pub fn mark(s: &PState) -> Option<(&'static str, egui::Color32)> {
    match s {
        PState::Queued => Some(("clock", theme::stale())),
        PState::Reading | PState::Translating => Some((theme::AT_WORK, theme::text())),
        PState::Written | PState::Adjusted => Some(("circle-check", theme::ok())),
        PState::Failed(_) => Some(("triangle-alert", theme::err())),
        PState::Kept | PState::Stopped => None,
    }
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

pub(crate) fn page_pick(ui: &mut egui::Ui, salt: &str, now: &mut String, none: &str, pages: &[String]) {
    let shown = if now.is_empty() { none.to_string() } else { now.clone() };
    theme::combo(ui, egui::ComboBox::from_id_salt(salt).selected_text(shown).width(170.0), |ui| {
        ui.selectable_value(now, String::new(), none);
        for p in pages {
            ui.selectable_value(now, p.clone(), p);
        }
    });
}

/// The sheet's inside. -> (Traducir was pressed, cancelled).
pub fn sheet(app: &mut CapikomaApp, ui: &mut egui::Ui, d: &Sheet, cmds: &mut Vec<Cmd>) -> (bool, bool) {
    ui.set_width(W);
    ui.label(RichText::new("Traducir con IA").font(theme::semi(theme::fs_xl())));
    // (which chapter: it opens over any screen)
    ui.label(RichText::new(format!("{}, {}, {}", app.state.title(&d.work), d.chapter, d.from)).size(theme::fs_sm()).color(theme::muted()));
    ui.add_space(12.0);
    let mut sent = d.clone();
    let pages: Vec<String> = app.state.chapter_pages().into_iter().map(|p| p.page).collect();
    let last = if d.to.is_empty() { pages.last().cloned().unwrap_or_default() } else { d.to.clone() };
    let price = d.price.clone();
    // ---- what it will do, its price, or why not: in rooms of their own
    let payer = payer(app, &d.work);
    let blocked = match &payer {
        Ok(s) => translate::scan_blocked(s),
        Err(e) => Some(e.clone()),
    };
    let scan = payer.as_ref().ok().cloned();
    let (line, said, said_err) = match &price {
        None => ("Contando las páginas que traducir".to_string(), String::new(), false),
        Some(Ok(p)) => {
            let reason = blocked.clone();
            let is_err = reason.is_some();
            // (the price is said even when it can't start: what it would cost is what the person decides on)
            let price = if p.pages > 0 { translate::price_line(p, scan.as_ref().map(|s| s.nombre.as_str())) } else { String::new() };
            let said = match reason {
                Some(r) if !price.is_empty() => format!("{price} {r}"),
                Some(r) => r,
                None => price,
            };
            (translate::line(p, &last, d.choice.model), said, is_err)
        }
        Some(Err(e)) => ("No se pudo calcular el precio.".to_string(), e.clone(), true),
    };
    let risky = d.choice.overwrite;
    let line = if d.asked && risky { "Se reescribe el guion de las páginas elegidas que ya lo tienen. Lo que había se pierde.".to_string() } else { line };
    ui.allocate_ui_with_layout(Vec2::new(W, LINE_H), egui::Layout::top_down(egui::Align::Min), |ui| {
        ui.set_min_height(LINE_H);
        ui.add(egui::Label::new(RichText::new(line).size(theme::fs_md()).color(if d.asked && risky { theme::stale() } else { theme::text() })).wrap());
    });
    // (no balance: how to top up, with Recargar right there)
    let topup = scan.as_ref().filter(|s| blocked.is_some() && translate::needs_topup(s)).cloned();
    ui.allocate_ui_with_layout(Vec2::new(W, PRICE_H), egui::Layout::right_to_left(egui::Align::Min), |ui| {
        ui.set_min_height(PRICE_H);
        if let Some(s) = &topup {
            super::billing::recargar(&mut app.state, ui, s, Size::Sm);
            ui.add_space(8.0);
        }
        ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.add(egui::Label::new(RichText::new(said).size(theme::fs_sm()).color(if said_err { theme::err() } else { theme::muted() })).wrap());
        });
    });
    // ---- the glossary's review and the first reading, in sight
    ui.allocate_ui_with_layout(Vec2::new(W, theme::H), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        let mut on = d.choice.review;
        theme::check(ui, &mut on, "Revisar el glosario antes de traducir", true).on_hover_text(
            "Dos pasos: 1 de 2, la IA lee el capítulo y propone nombres y términos que apruebas o cambias; 2 de 2, se traducen las páginas",
        );
        sent.choice.review = on;
    });
    ui.allocate_ui_with_layout(Vec2::new(W, theme::H), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        let mut on = d.choice.letter;
        theme::check(ui, &mut on, "Letrear cada página al traducirla", true)
            .on_hover_text("Pone los textos en los globos como en la raw: fuente, tamaño, lugar y la etiqueta de cada uno. La limpieza no se toca");
        sent.choice.letter = on;
    });
    ui.allocate_ui_with_layout(Vec2::new(W, theme::H), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        let mut on = d.choice.images;
        theme::check(ui, &mut on, "Leer también las imágenes en la primera lectura", true)
            .on_hover_text("Encuentra sonidos, carteles y títulos dibujados que el texto no trae. Cuesta un poco más");
        sent.choice.images = on;
    });
    ui.add_space(-10.0);
    ui.horizontal(|ui| {
        // (under the checkbox's words, a quiet line)
        ui.add_space(ui.spacing().icon_width + ui.spacing().icon_spacing);
        ui.label(RichText::new("Encuentra sonidos, carteles y títulos dibujados; cuesta un poco más.").size(theme::fs_sm()).color(theme::muted()));
    });
    ui.add_space(10.0);
    // ---- Más opciones, folded
    let more_words = if d.more { "Menos opciones" } else { "Más opciones" };
    if Btn::quiet(more_words)
        .icon(if d.more { "chevron-up" } else { "chevron-down" })
        .size(Size::Sm)
        .tip("Modelo, páginas, idiomas, reescribir y repaso")
        .show(ui)
        .clicked()
    {
        sent.more = !d.more;
    }
    ui.add_space(6.0);
    if d.more {
        row(ui, "Modelo", |ui| {
            let items: Vec<(Seg, &str, bool)> = Model::ALL.iter().map(|m| (Seg::Text(m.name()), m.tip(), d.choice.model == *m)).collect();
            if let Some(i) = theme::group(ui, &items) {
                sent.choice.model = Model::ALL[i];
            }
        });
        // (one page, the one open: never a chapter at once)
        let (base, langs) = app.state.langs();
        let mut all = langs.clone();
        if !all.contains(&base) {
            all.push(base.clone());
        }
        row(ui, "Idiomas", |ui| {
            let mut chosen: Vec<String> = if d.choice.langs.is_empty() { langs.clone() } else { d.choice.langs.clone() };
            for l in &all {
                let mut on = chosen.contains(l);
                let tip = if *l == base {
                    "El idioma de la obra: si la raw está en él, su guion toma las palabras de la raw"
                } else {
                    "Su guion se escribe traducido"
                };
                if theme::check(ui, &mut on, &l.to_uppercase(), true).on_hover_text(tip).changed() {
                    if on {
                        chosen.push(l.clone());
                    } else {
                        chosen.retain(|x| x != l);
                    }
                }
            }
            chosen.sort_by_key(|l| all.iter().position(|x| x == l));
            sent.choice.langs = if chosen == langs { vec![] } else { chosen };
        });
        row(ui, "Guion", |ui| {
            let mut on = d.choice.overwrite;
            theme::check(ui, &mut on, "Reescribir las páginas que ya tienen guion", true).on_hover_text("Sin esto, una página con guion se queda como está");
            sent.choice.overwrite = on;
        });
        row(ui, "Repaso", |ui| {
            let mut on = d.choice.coherence;
            theme::check(ui, &mut on, "Repasar el capítulo entero al final", true)
                .on_hover_text("Una pasada sobre todo el capítulo: los mismos nombres, el tú o el usted de cada pareja, los términos del glosario");
            sent.choice.coherence = on;
        });
    }
    // ---- the suggestions from corrections, a quiet count
    let waiting = price.as_ref().and_then(|p| p.as_ref().ok()).map_or(0, |p| p.suggestions);
    if waiting > 0 {
        ui.allocate_ui_with_layout(Vec2::new(W, 22.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let n = if waiting == 1 { "1 sugerencia".to_string() } else { format!("{waiting} sugerencias") };
            ui.label(RichText::new(format!("{n} de tus correcciones para las Reglas de la obra")).size(theme::fs_sm()).color(theme::muted()));
            if Btn::quiet("Ver").size(Size::Sm).tip("Configuración de la obra, Reglas: aceptar o rechazar cada una").show(ui).clicked() {
                let server = app.client.base().to_string();
                app.state.dialog = None;
                cmds.extend(app.state.open_work_config(&server, &d.work, Some(crate::config::Section::Rules)));
            }
        });
    }
    ui.add_space(8.0);
    let ready = matches!(&price, Some(Ok(p)) if p.pages > 0) && blocked.is_none();
    let why_not = match &price {
        _ if blocked.is_some() => blocked.as_deref(),
        None => Some("Calculando el precio"),
        Some(Err(_)) => Some("No se pudo calcular el precio"),
        Some(Ok(p)) if p.pages == 0 => Some("No hay páginas que traducir"),
        _ => None,
    };
    let (mut go, mut cancel) = (false, false);
    ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), theme::H), egui::Layout::right_to_left(egui::Align::Center), |ui| {
        let main = if d.asked && risky { Btn::danger("Sí, reescribir") } else { Btn::primary("Traducir").paid().icon("languages") };
        match theme::buttons(ui, vec![Btn::secondary("Cancelar").tip("Esc"), main.disabled(why_not)]) {
            Some(0) => cancel = true,
            Some(_) if ready => {
                if risky && !d.asked {
                    sent.asked = true;
                } else {
                    go = true;
                }
            }
            _ => {}
        }
    });
    if !sent.choice.overwrite {
        sent.asked = false;
    }
    if go {
        cmds.extend(app.state.translate_go(sent));
        return (false, false);
    }
    keep(app, sent, d, cmds);
    (false, cancel)
}

/// What the person changed on the sheet: kept, the price asked again when it depends on it.
fn keep(app: &mut CapikomaApp, sent: Sheet, d: &Sheet, cmds: &mut Vec<Cmd>) {
    if sent.key() != d.key() {
        cmds.extend(app.state.translate_price(sent));
    } else if sent != *d
        && let Some(Dialog::Translate(x)) = &mut app.state.dialog
    {
        **x = sent;
    }
}

const NO_ACCOUNT: &str = "La clave de administrador no tiene un scan con saldo de Capikoma. Entra con tu cuenta para traducir con IA.";

/// The run's row in Trabajos: how far, Detener; at its end what failed, each with Reintentar, what it charged, Quitar.
pub fn job_row(ui: &mut egui::Ui, r: &Run, cmds: &mut Vec<Cmd>) -> Option<Do> {
    let mut out = None;
    let failed = r.failed();
    let bad = r.ended && (!failed.is_empty() || r.error.is_some());
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(16.0), egui::Sense::hover());
        if bad {
            theme::icon("triangle-alert", 15.0, theme::err()).paint_at(ui, rect);
        } else {
            ui.put(rect, egui::Spinner::new().size(14.0).color(theme::muted()));
        }
        ui.vertical(|ui| {
            ui.set_width(super::jobs::W - 24.0 - 12.0 - 16.0 - 8.0 - 230.0);
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.add(egui::Label::new(RichText::new(r.doing()).font(theme::semi(theme::fs_md()))).truncate());
            let facts = if r.ended {
                format!("{}, {}, {}", r.chapter, r.sheet.choice.model.name(), r.charged())
            } else {
                format!("{}, {}", r.chapter, r.sheet.choice.model.name())
            };
            ui.add(egui::Label::new(RichText::new(&facts).size(theme::fs_sm()).color(theme::muted())).truncate()).on_hover_text(&facts);
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let items = if r.ended {
                vec![Btn::secondary("Quitar").size(Size::Sm).tip("Dejarlo: lo ya traducido se queda")]
            } else {
                vec![Btn::secondary("Detener").size(Size::Sm).tip("Lo ya traducido se queda; se cobra lo gastado hasta aquí").loading(r.stopping)]
            };
            if theme::buttons(ui, items).is_some() {
                out = Some(if r.ended { Do::Drop } else { Do::Stop });
            }
        });
    });
    if let Some(e) = &r.error {
        ui.add(egui::Label::new(RichText::new(e).size(theme::fs_sm()).color(theme::err())).wrap());
    }
    if r.ended && r.error.is_some() && !failed.is_empty() {
        // (a run cut short: one way on, not a line per page)
        ui.horizontal(|ui| {
            ui.add_space(24.0);
            let n = if failed.len() == 1 { "1 página sin terminar".to_string() } else { format!("{} páginas sin terminar", failed.len()) };
            ui.label(RichText::new(n).size(theme::fs_sm()).color(theme::muted()));
            if Btn::quiet("Seguir con las que faltan").size(Size::Sm).tip("Las mismas páginas otra vez; las que ya tienen guion se quedan").show(ui).clicked()
            {
                out = Some(Do::Resume);
            }
        });
    } else if r.ended {
        const SHOWN: usize = 5;
        for (pg, why) in failed.iter().take(SHOWN) {
            ui.horizontal(|ui| {
                ui.add_space(24.0);
                ui.label(RichText::new(format!("{pg}: {why}")).size(theme::fs_sm()).color(theme::err()));
                if Btn::quiet("Reintentar").size(Size::Sm).tip(&format!("Traducir otra vez solo {pg}")).show(ui).clicked() {
                    out = Some(Do::Retry(pg.clone()));
                }
            });
        }
        if failed.len() > SHOWN {
            ui.horizontal(|ui| {
                ui.add_space(24.0);
                ui.label(RichText::new(format!("y {} más", failed.len() - SHOWN)).size(theme::fs_sm()).color(theme::muted()));
            });
        }
    } else {
        ui.add_space(4.0);
        // (a piece per page, in order: what it has done, what it's at, what waits)
        let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 4.0), egui::Sense::hover());
        let shown: Vec<&PState> = r.pages.iter().map(|(_, s)| s).filter(|s| !matches!(s, PState::Kept)).collect();
        let n = shown.len().max(1) as f32;
        let gap = 2.0;
        let w = (rect.width() - gap * (n - 1.0)) / n;
        for (i, s) in shown.iter().enumerate() {
            let c = match s {
                PState::Written | PState::Adjusted => theme::accent(),
                PState::Failed(_) => theme::err(),
                PState::Reading | PState::Translating => theme::accent().gamma_multiply(0.45),
                _ => theme::panel2(),
            };
            ui.painter().rect_filled(
                egui::Rect::from_min_size(rect.min + Vec2::new(i as f32 * (w + gap), 0.0), Vec2::new(w, 4.0)),
                egui::CornerRadius::same(1),
                c,
            );
        }
        ui.ctx().request_repaint_after(web_time::Duration::from_millis(500));
    }
    ui.add_space(6.0);
    let y = ui.cursor().top();
    ui.painter().hline(ui.max_rect().x_range(), y, egui::Stroke::new(1.0, theme::line()));
    let _ = cmds;
    out
}

/// What the row asked.
pub enum Do {
    Stop,
    Drop,
    Retry(String),
    Resume,
}

/// The suggestions of `kind` (`glossary`, `voice`) at the top of a Reglas tab: each with what changes and how often, the
/// corrections it comes from on hover, Aceptar and Rechazar. -> (its id, accepted) pressed.
pub fn suggestions(ui: &mut egui::Ui, list: &[Suggestion], kind: &str, busy: Option<&str>) -> Option<(String, bool)> {
    let mine: Vec<&Suggestion> = list.iter().filter(|s| s.kind == kind).collect();
    if mine.is_empty() {
        return None;
    }
    let mut out = None;
    let head = if kind == "glossary" {
        "Sugerido por tus correcciones de la traducción con IA"
    } else {
        "Cómo se tratan, sugerido por tus correcciones de la traducción con IA"
    };
    ui.label(RichText::new(head).font(theme::semi(theme::fs_md())));
    ui.add_space(4.0);
    for s in mine {
        ui.horizontal(|ui| {
            ui.set_min_height(theme::H);
            let examples = s.examples.iter().map(|(p, was, now)| format!("{p}: «{was}» pasó a «{now}»")).collect::<Vec<_>>().join("\n");
            ui.label(RichText::new(&s.what).size(theme::fs_md())).on_hover_text(&examples);
            ui.label(RichText::new(s.often()).size(theme::fs_sm()).color(theme::muted())).on_hover_text(&examples);
            theme::at_right(ui, &format!("sug-{}", s.id), |ui| {
                let on = busy == Some(s.id.as_str());
                match theme::buttons(
                    ui,
                    vec![
                        Btn::secondary("Rechazar").size(Size::Sm).tip("No se vuelve a sugerir"),
                        Btn::primary("Aceptar").size(Size::Sm).tip("Se guarda en las Reglas de la obra").loading(on),
                    ],
                ) {
                    Some(0) => out = Some((s.id.clone(), false)),
                    Some(_) => out = Some((s.id.clone(), true)),
                    None => {}
                }
            });
        });
    }
    ui.add_space(8.0);
    let y = ui.cursor().top();
    ui.painter().hline(ui.max_rect().x_range(), y, egui::Stroke::new(1.0, theme::line()));
    ui.add_space(10.0);
    out
}

/// A page's mark on its thumbnail's bottom-left corner, on a disc of the panel's colour so it reads over any picture.
pub fn paint_mark(ui: &egui::Ui, thumb: egui::Rect, s: &PState) {
    let Some((icon, tint)) = mark(s) else { return };
    let r = if thumb.width() < 60.0 { 7.0 } else { 9.0 };
    let c = egui::pos2(thumb.left() + r + 3.0, thumb.bottom() - r - 3.0);
    ui.painter().circle_filled(c, r, theme::bg());
    theme::paint_state_icon(ui, icon, egui::Rect::from_center_size(c, Vec2::splat(r * 1.3)), tint);
    if s.running() {
        ui.ctx().request_repaint_after(web_time::Duration::from_millis(100));
    }
}
