//! Capikoma's app: the same code on the desktop and in the browser (wasm32).

pub mod airemove;
pub mod api;
pub mod app;
pub mod archive;
pub mod changelog;
pub mod capibot;
pub mod review_nav;
pub mod config;
pub mod desk;
pub mod editor;
pub mod export;
pub mod base;
pub mod billing;
pub mod flow;
pub mod follow;
pub mod fonts;
pub mod groups;
pub mod guion;
/// Two guions put together by entries: the server's own file, so both merge alike.
pub mod guionmerge;
pub mod jobs;
mod icons_data;
pub mod library;
pub mod link;
#[cfg(not(target_arch = "wasm32"))]
pub mod localserver;
#[cfg(not(target_arch = "wasm32"))]
pub mod migrate;
pub mod liveops;
pub mod look;
pub mod masks;
pub mod opacity;
pub mod models;
pub mod organize;
pub mod pagemenu;
pub mod pagestate;
pub mod publish;
pub mod panes;
pub mod pcfonts;
pub mod panes_view;
pub mod photo;
pub mod piccache;
pub mod platform;
pub mod rawscript;
pub mod replica;
pub mod retouch;
pub mod rules;
pub mod presence;
pub mod state;
pub mod telemetry;
pub mod text_edit;
pub mod select_tool;
pub mod textshape;
pub mod textsearch;
pub mod textstyle;
pub mod fontfind;
pub mod fontpack;
pub mod fontpreview;
pub mod genfill;
pub mod regen;
pub mod glossary;
pub mod theme;
pub mod tokens;
pub mod tools;
pub mod translate;
pub mod ui;
pub mod unsent;
pub mod update;
pub mod window;
pub mod wording;
pub mod worker;
pub mod worktags;

pub use app::CapikomaApp;

/// The window's title: the name and the version running.
mod version;
pub use version::version;

/// The window's title.
pub fn title() -> String {
    format!("Capikoma {}", version())
}

/// The app's part of the window's title: its version and this PC's code (what a person reads out when they ask for
/// help; telemetry finds their sessions by it), or the version alone before telemetry gave this install its id.
pub fn app_title() -> String {
    match telemetry::pc_code() {
        Some(c) => format!("{} | PC {c}", title()),
        None => title(),
    }
}
