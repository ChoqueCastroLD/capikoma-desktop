//! «Subir a Capibara» (publish.rs): the window, in steps. Obra en Capibara, Capítulo, Revisión, Subida.

use eframe::egui::{self, RichText, Vec2};

use crate::app::CapikomaApp;
use crate::publish::{Call, POLL, Step, View, fmt_number};
use crate::state::{Cmd, Dialog};
use crate::theme::{self, Btn, Seg, Size};

const W: f32 = 600.0;

fn muted(ui: &mut egui::Ui, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).size(theme::fs_sm()).color(theme::muted())).wrap());
}

fn waiting(ui: &mut egui::Ui, text: &str) {
    ui.horizontal(|ui| {
        ui.add(egui::Spinner::new().size(14.0).color(theme::muted()));
        ui.label(RichText::new(text).size(theme::fs_md()).color(theme::muted()));
    });
}

/// The window. -> closed.
pub fn window(app: &mut CapikomaApp, ui: &mut egui::Ui, v: &View, cmds: &mut Vec<Cmd>) -> bool {
    ui.set_width(W);
    let mut w = v.clone();
    let mut calls: Vec<Call> = vec![];
    let mut close = false;
    // (another step: the window measured again, as tall as this step; it kept the tallest step's height, mostly empty)
    let ctx = ui.ctx().clone();
    let was = egui::Id::unique("publish-step");
    if ctx.data(|d| d.get_temp::<u8>(was)) != Some(w.step as u8) {
        ctx.data_mut(|d| d.insert_temp(was, w.step as u8));
        let id = egui::Id::unique("dialog");
        if let Some(mut st) = egui::AreaState::load(&ctx, id) {
            st.size = None;
            ctx.memory_mut(|m| m.areas_mut().set_state(egui::LayerId::new(egui::Order::Foreground, id), st));
        }
        ctx.request_repaint();
    }
    ui.label(RichText::new("Subir a Capibara").font(theme::semi(theme::fs_xl())));
    let (n, of) = match w.step {
        Step::Work => (1, "la obra en Capibara Traductor"),
        Step::Chapter => (2, "el capítulo"),
        Step::Review => (3, "la revisión"),
        Step::Upload => (4, "la subida"),
    };
    muted(ui, &format!("{}, {}. Paso {n} de 4: {of}.", app.state.title(&w.work), w.chapter));
    // (what goes up where: the language, the work there and the chapter's number, the owner's «a qué idioma, en qué ficha»)
    if w.step == Step::Upload {
        let there = w.chosen.as_ref().map(|(_, t)| t.clone()).or_else(|| ["workTitle", "work"].iter().find_map(|k| w.status["ficha"][k].as_str().map(str::to_string)));
        let mut line = crate::rules::lang_name(&w.lang);
        if let Some(t) = there.filter(|t| !t.is_empty()) {
            line += &format!(" a «{t}» en Capibara Traductor");
        }
        if !w.number.is_empty() {
            line += &format!(", capítulo {}", w.number);
        }
        ui.label(RichText::new(line).font(theme::semi(theme::fs_md())));
    }
    ui.add_space(10.0);
    // ---- the language, always: each language goes on its own, and one chosen while another goes up waits in the work's
    // queue (the owner's «que no se oculten para poder encolar subidas mientras una está en progreso»)
    if w.langs.len() > 1 {
        let names: Vec<String> = w.langs.iter().map(|l| l.to_uppercase()).collect();
        let items: Vec<(Seg, &str, bool)> = names.iter().zip(&w.langs).map(|(n, l)| (Seg::Text(n), "Idioma que se sube", *l == w.lang)).collect();
        if let Some(i) = theme::group(ui, &items)
            && w.langs[i] != w.lang
        {
            let l = w.langs[i].clone();
            calls.extend(w.set_lang(&l));
        }
        ui.add_space(10.0);
    }
    match w.step {
        Step::Work => work_step(ui, &mut w, &mut calls, &mut close),
        Step::Chapter => chapter_step(ui, &mut w, &mut calls),
        Step::Review => review_step(ui, &mut w, &mut calls),
        Step::Upload => upload_step(ui, &mut w, &mut calls, &mut close),
    }
    if let Some(e) = &w.err {
        ui.add_space(8.0);
        theme::error_line(ui, e);
    }
    // (while it uploads or waits in the queue, its progress is asked again)
    if w.step == Step::Upload && (w.running() || w.waiting()) && !w.busy {
        if w.polled.is_none_or(|t| t.elapsed() >= POLL) {
            calls.push(Call::Status);
        } else {
            ui.ctx().request_repaint_after(POLL);
        }
    }
    if let Some(Dialog::Publish(x)) = &mut app.state.dialog {
        **x = w;
    }
    cmds.extend(app.state.publish_cmds(calls));
    close
}

fn work_step(ui: &mut egui::Ui, w: &mut View, calls: &mut Vec<Call>, close: &mut bool) {
    match &w.works {
        None if w.busy => waiting(ui, "Leyendo las obras del scan en Capibara Traductor"),
        None => {
            if Btn::secondary("Reintentar").icon("refresh-cw").size(Size::Sm).show(ui).clicked() {
                calls.extend(View::start());
            }
        }
        Some(list) if list.is_empty() => muted(ui, "Este scan no tiene obras en Capibara Traductor. Créala en el panel del scan y vuelve aquí."),
        Some(_) => {
            theme::field(ui, "Buscar", &mut w.search, "Título de la obra", "", W);
            ui.add_space(8.0);
            let shown = w.shown_works();
            egui::ScrollArea::vertical().max_height(320.0).auto_shrink([false, true]).show(ui, |ui| {
                for (id, title, lang) in &shown {
                    let on = w.chosen.as_ref().is_some_and(|c| c.0 == *id);
                    let words = if lang.is_empty() { title.clone() } else { format!("{title}  ({})", lang.to_uppercase()) };
                    if ui.add_sized(Vec2::new(W, 32.0), egui::Button::selectable(on, RichText::new(words).size(theme::fs_md()))).clicked() {
                        w.chosen = Some((*id, title.clone()));
                    }
                }
                if shown.is_empty() {
                    muted(ui, "Ninguna obra tiene esas palabras.");
                }
            });
        }
    }
    ui.add_space(14.0);
    let next = Btn::primary("Siguiente").icon("arrow-right").disabled(w.chosen.is_none().then_some("Elige la obra en Capibara Traductor"));
    match ui.horizontal(|ui| theme::buttons(ui, vec![next, Btn::secondary("Cancelar")])).inner {
        Some(0) => w.step = Step::Chapter,
        Some(_) => *close = true,
        None => {}
    }
}

fn chapter_step(ui: &mut egui::Ui, w: &mut View, calls: &mut Vec<Call>) {
    if let Some((_, t)) = &w.chosen {
        muted(ui, &format!("En «{t}»"));
        ui.add_space(8.0);
    }
    ui.horizontal_top(|ui| {
        ui.allocate_ui(Vec2::new(140.0, 64.0), |ui| ui.vertical(|ui| theme::field(ui, "Número", &mut w.number, "12", "", 120.0)));
        ui.allocate_ui(Vec2::new(140.0, 64.0), |ui| ui.vertical(|ui| theme::field(ui, "Volumen", &mut w.volume, "Opcional", "", 120.0)));
    });
    theme::field(ui, "Título", &mut w.title, "Opcional", "", W);
    ui.add_space(10.0);
    ui.label(RichText::new("Páginas").font(theme::semi(theme::fs_md())));
    muted(ui, "Quita las que no van (créditos de otro equipo, páginas en blanco) y di por qué.");
    ui.add_space(4.0);
    egui::ScrollArea::vertical().max_height(300.0).auto_shrink([false, true]).show(ui, |ui| {
        for p in w.pages.iter_mut() {
            ui.horizontal(|ui| {
                let mut on = !p.out;
                theme::check(ui, &mut on, &p.page, true);
                p.out = !on;
                if p.out {
                    ui.add(egui::TextEdit::singleline(&mut p.reason).hint_text("Por qué no va").desired_width(260.0));
                }
            });
        }
    });
    ui.add_space(14.0);
    let missing = w.chapter_missing();
    let next = Btn::primary("Siguiente").icon("arrow-right").disabled(missing).loading(w.busy);
    match ui.horizontal(|ui| theme::buttons(ui, vec![next, Btn::secondary("Atrás")])).inner {
        Some(0) => {
            w.reviewed = false;
            calls.push(Call::Save);
        }
        Some(_) => w.step = Step::Work,
        None => {}
    }
}

fn review_step(ui: &mut egui::Ui, w: &mut View, calls: &mut Vec<Call>) {
    let going: Vec<_> = w.pages.iter().filter(|p| !p.out).collect();
    let title = if w.title.trim().is_empty() { String::new() } else { format!(": {}", w.title.trim()) };
    ui.label(RichText::new(format!("Capítulo {}{title}, {} páginas", w.number_value().map(fmt_number).unwrap_or_default(), going.len())).size(theme::fs_md()));
    let fix = w.to_fix();
    if !fix.is_empty() {
        // (a count first, then the pages in a short scrolling list: a chapter of 60 unapproved pages filled the window
        // past its buttons and nothing could be pressed)
        ui.add_space(6.0);
        let stale = fix.iter().filter(|p| !p.ready).count();
        let unapproved = fix.iter().filter(|p| p.ready && !p.approved).count();
        let mut parts = vec![];
        if unapproved > 0 {
            parts.push(format!("{unapproved} {} sin aprobar", if unapproved == 1 { "página" } else { "páginas" }));
        }
        if stale > 0 {
            parts.push(format!("{stale} con la imagen sin poner al día"));
        }
        ui.label(RichText::new(parts.join(", ")).size(theme::fs_sm()).color(theme::err()));
        egui::ScrollArea::vertical().id_salt("publish-fix").max_height(120.0).auto_shrink([false, true]).show(ui, |ui| {
            for p in &fix {
                let why = match (p.ready, p.approved) {
                    (false, _) => "su imagen no está al día",
                    (true, false) => "sin aprobar",
                    _ => "",
                };
                ui.label(RichText::new(format!("{}: {why}", p.page)).size(theme::fs_sm()).color(theme::muted()));
            }
        });
    }
    let out: Vec<_> = w.pages.iter().filter(|p| p.out).collect();
    if !out.is_empty() {
        ui.add_space(6.0);
        let list: Vec<String> = out.iter().map(|p| if p.reason.trim().is_empty() { p.page.clone() } else { format!("{} ({})", p.page, p.reason.trim()) }).collect();
        muted(ui, &format!("No van: {}", list.join(", ")));
    }
    if let Some((up, of)) = w.cut {
        ui.add_space(8.0);
        muted(ui, &format!("La subida anterior quedó cortada en {up} de {of} páginas: Subir sigue desde ahí."));
    }
    ui.add_space(10.0);
    // (what then, chosen before it goes: the owner's «Publicar y avisar al terminar de subir»)
    ui.label(RichText::new("Al terminar de subir").font(theme::semi(theme::fs_md())));
    ui.add_space(4.0);
    let then_ = [("", "Dejar como borrador", "Nadie lo ve en Capibara Traductor hasta que lo publiques"), ("publicar", "Publicar sin avisar", "Sale publicado al terminar, sin avisar a nadie"), ("avisar", "Publicar y avisar", "Sale publicado al terminar y se avisa a quienes siguen la obra")];
    let segs: Vec<(Seg, &str, bool)> = then_.iter().map(|(k, l, tip)| (Seg::Text(l), *tip, w.then == *k)).collect();
    if let Some(i) = theme::group(ui, &segs) {
        w.then = then_[i].0.to_string();
    }
    ui.add_space(4.0);
    muted(ui, match w.then.as_str() {
        "avisar" => "Al terminar sale publicado y se avisa a quienes siguen la obra.",
        "publicar" => "Al terminar sale publicado, sin avisar a nadie.",
        _ => "Sube como borrador: nadie lo ve en Capibara Traductor hasta que lo publiques.",
    });
    muted(ui, "Si se está subiendo otro capítulo de la obra, este espera en la cola y sube después, solo.");
    ui.add_space(6.0);
    let mut ticked = w.reviewed;
    theme::check(ui, &mut ticked, "Revisé el capítulo y está listo para subir", !w.busy);
    w.reviewed = ticked;
    ui.add_space(14.0);
    let up = Btn::primary("Subir").icon("upload").disabled((!w.reviewed).then_some("Marca que revisaste el capítulo")).loading(w.busy);
    match ui.horizontal(|ui| theme::buttons(ui, vec![up, Btn::secondary("Atrás")])).inner {
        Some(0) => calls.push(Call::Save),
        Some(_) => w.step = Step::Chapter,
        None => {}
    }
}

fn upload_step(ui: &mut egui::Ui, w: &mut View, calls: &mut Vec<Call>, close: &mut bool) {
    if w.status.is_null() {
        waiting(ui, "Leyendo cómo va");
        return;
    }
    let (done, total) = (w.status["done"].as_u64().unwrap_or(0), w.status["total"].as_u64().unwrap_or(0).max(1));
    ui.label(RichText::new(w.progress_line()).size(theme::fs_md()));
    if !w.up() {
        ui.add_space(6.0);
        ui.add(egui::ProgressBar::new(done as f32 / total as f32).desired_width(W).desired_height(6.0));
    }
    // (what it does now, and that it goes on without this window)
    if let Some(d) = w.doing() {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.add(egui::Spinner::new().size(12.0).color(theme::muted()));
            muted(ui, d);
        });
        ui.add_space(4.0);
        muted(ui, "Cada página se pasa a WebP antes de subirla. Sigue en el servidor aunque cierres esta ventana.");
    }
    if w.langs.len() > 1 && (w.up() || w.running() || w.waiting()) {
        ui.add_space(6.0);
        muted(ui, if w.up() {
            "Cada idioma se sube aparte: elige otro arriba para subirlo."
        } else {
            "Cada idioma se sube aparte: elige otro arriba y queda en la cola, sube cuando termine este."
        });
    }
    queue_list(ui, w, calls);
    ui.add_space(14.0);
    let draft = w.status["status"] == "BORRADOR";
    let mut items = vec![];
    if draft {
        items.push(Btn::primary("Publicar y avisar").icon("send").tip("Sale publicado y se avisa a quienes siguen la obra").loading(w.busy));
        items.push(Btn::secondary("Publicar sin avisar").loading(w.busy));
    } else if !w.up() && !w.running() {
        items.push(Btn::primary("Seguir subiendo").icon("refresh-cw").tip("Sigue desde la página donde se cortó").loading(w.busy));
    } else if w.running() {
        items.push(Btn::secondary("Detener").icon("pause").tip("Para en seguida; lo subido queda y al seguir empieza ahí").loading(w.busy));
    }
    items.push(Btn::secondary("Cerrar"));
    let last = items.len() - 1;
    match ui.horizontal(|ui| theme::buttons(ui, items)).inner {
        Some(i) if i == last => *close = true,
        Some(0) if draft => calls.push(Call::Publish(true)),
        Some(1) if draft => calls.push(Call::Publish(false)),
        Some(0) if w.running() => calls.push(Call::Stop),
        Some(0) => calls.push(Call::Upload),
        _ => {}
    }
}

/// The work's uploads: the one going now and the queue, each sooner or out at a click (the owner's «una cola que pueda
/// administrar yo»).
fn queue_list(ui: &mut egui::Ui, w: &mut View, calls: &mut Vec<Call>) {
    if w.queue.len() < 2 && !w.waiting() {
        return;
    }
    ui.add_space(12.0);
    ui.label(RichText::new("Cola de subidas de esta obra").font(theme::semi(theme::fs_md())));
    ui.add_space(4.0);
    let mut place = 0;
    egui::ScrollArea::vertical().id_salt("publish-queue").max_height(180.0).auto_shrink([false, true]).show(ui, |ui| {
        for it in w.queue.clone() {
            let ch = it["ch"].as_str().unwrap_or("").to_string();
            let lang = it["lang"].as_str().unwrap_or("").to_string();
            let (done, total) = (it["done"].as_u64().unwrap_or(0), it["total"].as_u64().unwrap_or(0));
            let then = match it["then"].as_str().unwrap_or("") {
                "avisar" => ", luego publicar y avisar",
                "publicar" => ", luego publicar",
                _ => "",
            };
            ui.horizontal(|ui| {
                if it["running"] == true {
                    ui.add(egui::Spinner::new().size(12.0).color(theme::muted()));
                    ui.label(RichText::new(format!("{ch} ({}): subiendo, {done} de {total}{then}", lang.to_uppercase())).size(theme::fs_sm()));
                } else {
                    place += 1;
                    ui.label(RichText::new(format!("{place}. {ch} ({}): en espera{then}", lang.to_uppercase())).size(theme::fs_sm()));
                    if place > 1 && Btn::icon_only("chevron-up", "Que suba antes").size(Size::Sm).show(ui).clicked() {
                        calls.push(Call::QueueOp(ch.clone(), lang.clone(), "up".into()));
                    }
                    if Btn::icon_only("x", "Sacarlo de la cola").size(Size::Sm).show(ui).clicked() {
                        calls.push(Call::QueueOp(ch.clone(), lang.clone(), "remove".into()));
                    }
                }
            });
        }
    });
}
