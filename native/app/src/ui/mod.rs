//! The screens. Each draws from the state and answers with the calls the person's actions need.

pub mod agent_shots;
pub mod base;
pub mod billing;
pub mod group;
pub mod capibot;
pub mod chrome;
pub mod color;
pub mod config;
pub mod crumbs;
pub mod export;
pub mod faces;
pub mod flow;
pub mod follow;
pub mod font_find;
pub mod genfill;
pub mod regen;
pub mod glossary;
pub mod guion_link;
pub mod jobs;
pub mod library;
pub mod login;
pub mod masks;
pub mod online;
pub mod overlays;
pub mod page;
pub mod page_side;
pub mod progress;
pub mod publish;
pub mod reading;
mod rawscript;
pub mod replica;
pub mod rules;
pub mod textos;
pub mod sidebar;
pub mod tokens;
pub mod tools;
pub mod translate;
pub mod type_panel;
pub mod to_pc;
pub mod usage;
pub mod welcome;
pub mod work_tags;

use eframe::egui;

use crate::app::CapikomaApp;
use crate::state::{Cmd, Screen};
use crate::theme;

pub fn draw(app: &mut CapikomaApp, ui: &mut egui::Ui) -> Vec<Cmd> {
    // (first: while Buscar texto con IA reads, the keys are its cover's)
    reading::cover(app, ui.ctx());
    let bg = egui::Frame::new().fill(theme::bg());
    let cmds = match app.state.screen.clone() {
        Screen::Boot => {
            egui::CentralPanel::default().frame(bg).show(ui, |ui| {
                ui.centered_and_justified(|ui| ui.add(egui::Spinner::new().size(22.0).color(theme::muted())));
            });
            vec![]
        }
        Screen::Login | Screen::Code | Screen::NoPermission | Screen::NoGroup | Screen::CantCheck | Screen::Welcome => {
            // (Configuración opened from the welcome's notice of Datos de uso)
            egui::CentralPanel::default().frame(bg).show(ui, |ui| if app.state.config.is_some() { config::draw(app, ui) } else { welcome::draw(app, ui) }).inner
        }
        Screen::Library | Screen::Page => {
            let ctx = ui.ctx().clone();
            // Ctrl+K finds a place, Ctrl+B shows or hides the sidebar
            let (find, side) =
                ctx.input_mut(|i| (i.consume_key(egui::Modifiers::COMMAND, egui::Key::K), i.consume_key(egui::Modifiers::COMMAND, egui::Key::B)));
            let mut cmds = vec![];
            crumbs::keys(app, &ctx);
            // (Esc: Buscar first, over everything; taken before the page, whose canvas and tools would have it)
            if app.state.finder.is_some() && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
                app.state.finder = None;
            }
            // (Esc: then the Trabajos panel, but a text being typed on the page ends first: Esc there is Capishot's end of
            // the typing, and the panel open beside it took it, leaving the new text unnamed and unsaved)
            if app.state.jobs.panel.open
                && app.state.dialog.is_none()
                && app.state.finder.is_none()
                && !app.editor.writing()
                && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
            {
                jobs::toggle(&mut app.state);
            }
            if find && app.state.dialog.is_none() {
                app.state.open_finder();
            }
            if side {
                cmds.extend(app.state.toggle_side());
            }
            cmds.extend(chrome::top(app, ui));
            cmds.extend(chrome::jobs_line(app, ui));
            // (the Trabajos panel right after its line: Tab from its button goes into it, not round the sidebar)
            cmds.extend(jobs::panel(&mut app.state, &ctx));
            if app.state.side_shown() && app.state.config.is_none() {
                cmds.extend(sidebar::draw(app, ui));
            }
            cmds.extend(capibot::panel(app, ui));
            let inner = egui::CentralPanel::default()
                .frame(bg)
                .show(ui, |ui| {
                    if app.state.config.is_some() {
                        config::draw(app, ui)
                    } else if app.state.screen == Screen::Page {
                        page::draw(app, ui)
                    } else {
                        library::draw(app, ui)
                    }
                })
                .inner;
            cmds.extend(inner);
            crumbs::menu(app, &ctx);
            cmds.extend(overlays::menu(app, &ctx));
            cmds.extend(overlays::finder(app, &ctx));
            cmds.extend(overlays::dialog(app, &ctx));
            chrome::updated_notice(&mut app.state, &ctx);
            cmds
        }
    };
    let cmds = {
        let mut cmds = cmds;
        cmds.extend(overlays::drops(app, ui.ctx()));
        cmds
    };
    // A screen that says you can't go in shows nothing from work: a toast left from the last session would read as part of it.
    if matches!(app.state.screen, Screen::NoPermission | Screen::NoGroup | Screen::CantCheck) {
        app.state.toasts.clear();
    }
    chrome::toasts(&mut app.state, ui.ctx());
    follow::notices(app, ui.ctx());
    let online_cmds = online::list(app, ui.ctx());
    let mut cmds = cmds;
    cmds.extend(online_cmds);
    cmds.append(&mut app.state.retry_cmds);
    tools::selection_bar(app, ui.ctx());
    genfill::bar(app, ui.ctx());
    regen::window(app, ui.ctx());
    tools::perspective_bar(app, ui.ctx());
    tools::angle_bar(app, ui.ctx());
    cmds.extend(tools::modal(app, ui.ctx()));
    cmds
}
