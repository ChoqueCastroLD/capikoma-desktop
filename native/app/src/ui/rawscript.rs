//! Guion RAW in Textos, where the guion is: the raw's script read on this PC (rawscript.rs). One button reads; while
//! it works a bar says what runs, how far and for how long, with its Cancelar; then the script, to correct, copy or
//! add to the guion.

use eframe::egui::{self, RichText, Stroke, Vec2};

use crate::app::CapikomaApp;
use crate::rawscript::Lang;
use crate::state::Cmd;
use crate::theme::{self, Btn, Seg, Size};

pub fn panel(app: &mut CapikomaApp, ui: &mut egui::Ui, height: f32) -> Vec<Cmd> {
    let mut cmds = vec![];
    let server = app.client.base().to_string();
    let key = app.state.page_key().unwrap_or_default();
    app.editor.raw.show(&server, &key);
    let items: Vec<(u64, [f64; 4], bool)> =
        app.state.pg.guion.items.iter().filter_map(|i| Some((i.n, i.bx?, i.kind == "sfx"))).collect();
    if app.editor.raw.poll(&server, &items) | app.editor.raw.poll_chapter(&server) | app.editor.raw.poll_translation() {
        ui.ctx().request_repaint();
    }
    // (the translation made on this PC: into the guion, where the person reads it over)
    if let Some(guion) = app.editor.raw.translated.take() {
        let g = &mut app.state.pg.guion;
        if g.loaded {
            let sep = if g.text.trim().is_empty() { "" } else { "\n\n" };
            g.text = format!("{}{sep}{guion}", g.text.trim_end());
            app.state.guion_typed();
            app.editor.panel.raw = false;
        } else {
            app.editor.raw.said = Some((true, "El guion todavía se está cargando: tradúcelo otra vez en un momento".into()));
        }
    }
    let top = ui.cursor().top();
    let options_id = egui::Id::unique("raw-script-options");
    let options = ui.ctx().data(|d| d.get_temp::<bool>(options_id)).unwrap_or(false);
    // ---- the action, or what runs
    let has = !app.editor.raw.text.trim().is_empty();
    let mut add = false;
    ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), 28.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        if let Some(stage) = app.editor.raw.stage.clone() {
            let secs = app.editor.raw.since.map_or(0.0, |t| t.elapsed().as_secs_f32());
            ui.add(egui::Spinner::new().size(14.0).color(theme::accent()));
            let w = (ui.available_width() - 96.0).max(60.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.set_width(w);
                ui.add(egui::Label::new(RichText::new(format!("{}  ({secs:.0} s)", stage.words())).size(theme::fs_sm()).color(theme::text())).truncate());
                ui.add(egui::ProgressBar::new(stage.part()).desired_width(w).desired_height(4.0));
            });
            if Btn::quiet("Cancelar").size(Size::Sm).tip("Detener la lectura").show(ui).clicked() {
                app.editor.raw.cancel();
            }
            // (the seconds move while it works)
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
            return;
        }
        let read = if has { Btn::secondary("Leer de nuevo") } else { Btn::primary("Leer raw") };
        if read.local().icon("scan-text").size(Size::Sm).tip("Lee el texto del raw en tu PC, globo por globo. No gasta saldo").show(ui).clicked() {
            #[cfg(not(target_arch = "wasm32"))]
            app.editor.read_raw(ui.ctx());
            #[cfg(target_arch = "wasm32")]
            {
                app.editor.raw.said = Some((true, "La lectura en tu PC está en la app de escritorio".into()));
            }
        }
        chapter_btn(app, ui);
        if !has {
            options_btn(ui, options_id, options);
        }
        if has {
            if Btn::icon_only("copy", "Copiar el guion del raw").size(Size::Sm).show(ui).clicked() {
                ui.ctx().copy_text(app.editor.raw.text.clone());
                app.editor.raw.said = Some((false, "Guion del raw copiado".into()));
            }
            // (what comes after reading: the two ways to translate, in sight)
            if Btn::secondary("Traducir a mano")
                .icon("pencil")
                .size(Size::Sm)
                .tip("Pone estas entradas en el guion con su etiqueta. Escribe la traducción sobre cada una: el texto del raw de ese globo queda a la vista debajo")
                .show(ui)
                .clicked()
            {
                add = true;
            }
            options_btn(ui, options_id, options);
        }
    });
    if add {
        let raw = app.editor.raw.text.trim().to_string();
        let g = &mut app.state.pg.guion;
        if g.loaded {
            let sep = if g.text.trim().is_empty() { "" } else { "\n\n" };
            g.text = format!("{}{sep}{raw}", g.text.trim_end());
            app.state.guion_typed();
            app.editor.panel.raw = false;
            app.editor.raw.said = None;
        } else {
            app.editor.raw.said = Some((true, "El guion todavía se está cargando".into()));
        }
    }
    // ---- how this work's raws are read (kept by work): behind its button, what it reads by default suits most
    let mut how = app.editor.raw.how;
    if options {
    ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), 26.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let langs = [
            (Seg::Text("Auto"), "El idioma del raw se reconoce solo", how.lang == Lang::Auto),
            (Seg::Text("Japonés"), "El raw está en japonés", how.lang == Lang::Japanese),
            (Seg::Text("Inglés, español"), "El raw está en inglés, español u otro idioma de letras latinas", how.lang == Lang::Latin),
        ];
        if let Some(k) = theme::group_of(ui, &langs, 20.0) {
            how.lang = [Lang::Auto, Lang::Japanese, Lang::Latin][k];
        }
        let ways = [
            (Seg::Text("Manga"), "Los globos se leen de derecha a izquierda", !how.ltr),
            (Seg::Text("Cómic"), "Los globos se leen de izquierda a derecha", how.ltr),
        ];
        if let Some(k) = theme::group_of(ui, &ways, 20.0) {
            how.ltr = k == 1;
        }
    });
    }
    if how != app.editor.raw.how {
        app.editor.raw.how = how;
        crate::rawscript::keep_how(&server, &key, how);
    }
    // ---- the chapter's reading: its page and stage while it runs, then what it ended in and the whole of it to copy
    chapter_line(app, ui, &server);
    // ---- the translation on this PC while it runs: which entry, for how long
    if let Some(t) = &app.editor.raw.translating {
        let (words, part, secs) = (t.words(), t.part(), t.since.elapsed().as_secs_f32());
        let mut stop = false;
        ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), 28.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.add(egui::Spinner::new().size(14.0).color(theme::accent()));
            let w = (ui.available_width() - 96.0).max(60.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.set_width(w);
                ui.add(egui::Label::new(RichText::new(format!("{words}  ({secs:.0} s)")).size(theme::fs_sm()).color(theme::text())).truncate());
                ui.add(egui::ProgressBar::new(part).desired_width(w).desired_height(4.0));
            });
            stop = Btn::quiet("Cancelar").size(Size::Sm).tip("Detener la traducción").show(ui).clicked();
        });
        if stop {
            app.editor.raw.cancel_translation();
        }
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
    }
    // ---- the other ways to translate: on this PC, free; or paid, the page's guion made by the translator
    if has && app.editor.raw.stage.is_none() && app.editor.raw.translating.is_none() {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if Btn::secondary("Traducir en tu PC")
                .local()
                .icon("languages")
                .size(Size::Sm)
                .tip("Traduce estas entradas en tu PC, sin gastar saldo, y las pone en el guion con su etiqueta. Del inglés sale una traducción literal; del japonés, un borrador (pasa por inglés): revísala")
                .show(ui)
                .clicked()
            {
                let (base, _) = app.state.langs();
                #[cfg(not(target_arch = "wasm32"))]
                app.editor.raw.translate_here(&base, ui.ctx(), app.client.clone());
                #[cfg(target_arch = "wasm32")]
                let _ = base;
            }
            if Btn::quiet("Traducir con IA").paid().icon("languages").size(Size::Sm).tip("El traductor escribe el guion de esta página desde su raw. Gasta saldo del scan").show(ui).clicked()
                && let Some((p, ch, pg)) = crate::pagestate::split_key(&app.state.pg.key)
            {
                cmds.extend(app.state.ask_translate(&p, &ch, &pg));
            }
        });
    }
    // ---- what the last reading ended in
    if let Some((bad, words)) = app.editor.raw.said.clone() {
        ui.add(egui::Label::new(RichText::new(words).size(theme::fs_xs()).color(if bad { theme::err() } else { theme::muted() })).truncate());
    }
    // ---- the script: the person's to correct
    let left = (height - (ui.cursor().top() - top) - 4.0).max(40.0);
    let width = ui.available_width();
    let frame = egui::Frame::new()
        .fill(theme::panel2())
        .stroke(Stroke::new(1.0, theme::line2()))
        .corner_radius(egui::CornerRadius::same(theme::radius()))
        .inner_margin(egui::Margin::symmetric(6, 4));
    let mut changed = false;
    frame.show(ui, |ui| {
        ui.set_width(width - 12.0);
        egui::ScrollArea::vertical().id_salt("raw-script").max_height(left - 8.0).min_scrolled_height(left - 8.0).auto_shrink([false, false]).show(ui, |ui| {
            let hint = "Aquí va el texto del raw, en su idioma: una entrada por globo, en orden de lectura.\n\nLeer raw lo lee en tu PC, sin costo.";
            let r = ui.add(
                egui::TextEdit::multiline(&mut app.editor.raw.text)
                    .id(egui::Id::unique(("raw-script", &key)))
                    .hint_text(RichText::new(hint).color(theme::muted()))
                    .frame(egui::Frame::NONE)
                    .desired_width(f32::INFINITY)
                    .desired_rows(3)
                    .font(egui::FontId::proportional(theme::fs_sm())),
            );
            changed = r.changed();
        });
    });
    if changed {
        app.editor.raw.keep(&server);
    }
    cmds
}

/// The button that shows how the raw is read (its language, the side it is read from).
fn options_btn(ui: &mut egui::Ui, id: egui::Id, on: bool) {
    let b = Btn::icon_only("sliders-horizontal", "Idioma del raw y sentido de lectura").size(Size::Sm);
    let b = if on { b.kind(theme::Kind::Secondary) } else { b };
    if b.show(ui).clicked() {
        ui.ctx().data_mut(|d| d.insert_temp(id, !on));
    }
}

/// Todo el capítulo: every page's raw read on this PC, one after another.
fn chapter_btn(app: &mut CapikomaApp, ui: &mut egui::Ui) {
    let busy = app.editor.raw.chapter.is_some();
    let tip = "Leer el raw de todas las páginas del capítulo en tu PC (las que aún no lo tienen). No gasta saldo";
    if Btn::icon_only("book-open", tip).size(Size::Sm).disabled(busy.then_some("Ya se está leyendo el capítulo")).show(ui).clicked() {
        let Some((work, chapter, _)) = crate::pagestate::split_key(&app.state.pg.key) else { return };
        let pages: Vec<(String, u64)> = app.state.chapter_pages().iter().filter(|p| p.raw).map(|p| (p.page.clone(), p.stamp)).collect();
        #[cfg(not(target_arch = "wasm32"))]
        app.editor.read_raw_chapter(&app.client, ui.ctx(), &work, &chapter, &pages);
        #[cfg(target_arch = "wasm32")]
        let _ = (work, chapter, pages);
    }
}

fn chapter_line(app: &mut CapikomaApp, ui: &mut egui::Ui, server: &str) {
    if let Some(c) = &app.editor.raw.chapter {
        let (words, part, secs) = (c.words(), c.part(), c.since.elapsed().as_secs_f32());
        let mut stop = false;
        ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), 28.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.add(egui::Spinner::new().size(14.0).color(theme::accent()));
            let w = (ui.available_width() - 96.0).max(60.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.set_width(w);
                ui.add(egui::Label::new(RichText::new(format!("{words}  ({secs:.0} s)")).size(theme::fs_sm()).color(theme::text())).truncate());
                ui.add(egui::ProgressBar::new(part).desired_width(w).desired_height(4.0));
            });
            stop = Btn::quiet("Cancelar").size(Size::Sm).tip("Detener la lectura del capítulo; lo ya leído se queda").show(ui).clicked();
        });
        if stop {
            app.editor.raw.cancel_chapter();
        }
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
        return;
    }
    let Some((bad, words)) = app.editor.raw.chapter_said.clone() else { return };
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        if !bad && Btn::icon_only("copy", "Copiar el guion del raw de todo el capítulo, página por página").size(Size::Sm).show(ui).clicked()
            && let Some((work, chapter, _)) = crate::pagestate::split_key(&app.state.pg.key)
        {
            let pages: Vec<String> = app.state.chapter_pages().iter().map(|p| p.page.clone()).collect();
            let (text, n) = crate::rawscript::chapter_text(server, &work, &chapter, &pages);
            ui.ctx().copy_text(text);
            app.editor.raw.chapter_said = Some((false, format!("Guion del raw de {n} páginas copiado")));
        }
        ui.add(egui::Label::new(RichText::new(words).size(theme::fs_xs()).color(if bad { theme::err() } else { theme::muted() })).truncate());
    });
}
