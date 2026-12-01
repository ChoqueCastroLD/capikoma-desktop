//! Capikoma's own updates as the welcome screen sees them. The updater (native/update, crate `capikoma-update`) runs
//! on its own thread; the app only reads its state each frame and asks it to look or to install. It runs on Windows;
//! elsewhere [`NoUpdates`] stands for it (the browser: a page load is the newest version; Linux and Mac: a new
//! version is installed by hand).

/// What the updater says (capikoma_update::State, field for field).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateState {
    /// Up to date, or not looked yet.
    None,
    /// Looking because the person asked.
    Checking,
    Available {
        version: String,
        notes: String,
    },
    Downloading {
        version: String,
        notes: String,
        pct: u8,
    },
    /// Downloaded and its signature good: install() restarts into it.
    Ready {
        version: String,
        notes: String,
    },
    Installing {
        version: String,
    },
    Failed {
        why: String,
    },
}

/// Which versions this PC takes (Configuración, Preferencias): Experimental gets each one before Stable does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Channel {
    #[default]
    Stable,
    Experimental,
}

impl Channel {
    pub fn wire(self) -> &'static str {
        match self {
            Channel::Stable => "stable",
            Channel::Experimental => "experimental",
        }
    }
}

static EXPERIMENTAL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The channel this PC is on, for what reads it off the UI's thread (the usage data).
pub fn channel_now() -> Channel {
    if EXPERIMENTAL.load(std::sync::atomic::Ordering::Relaxed) { Channel::Experimental } else { Channel::Stable }
}

/// The person's channel from now on (and at start).
pub fn set_channel(up: &dyn Updates, channel: Channel) {
    EXPERIMENTAL.store(channel == Channel::Experimental, std::sync::atomic::Ordering::Relaxed);
    up.set_channel(channel);
}

/// What Preferencias says when the running version is ahead of the channel the person went back to.
pub fn ahead_of_stable(channel: Channel, running: &str, stable: Option<&str>) -> Option<String> {
    (channel == Channel::Stable && stable.is_some_and(|s| newer(running, s))).then(|| format!("Sigues en {running} hasta que Estable la alcance."))
}

/// The updater: cheap to read every frame (a lock and a clone), its work on its own thread.
pub trait Updates {
    fn state(&self) -> UpdateState;
    fn check_now(&self);
    /// Installs the ready version and restarts; one still downloading installs as soon as it is ready.
    fn install(&self);
    /// This build updates itself (false in the browser).
    fn supported(&self) -> bool;
    /// When the last look for a new version ended (ms since 1970), whatever it found.
    fn last_check(&self) -> Option<u64> {
        None
    }
    /// The app is closing: the ready version is installed without opening Capikoma again. True if it started.
    fn install_on_quit(&self) -> bool {
        false
    }
    /// The channel to read from now on.
    fn set_channel(&self, _channel: Channel) {}
    /// What the stable manifest said last, once read.
    fn stable_version(&self) -> Option<String> {
        None
    }
}

/// The updater for this build: started on Windows (it also deletes the exe the last update set aside), none elsewhere.
pub fn start(ctx: &eframe::egui::Context, channel: Channel) -> Box<dyn Updates> {
    EXPERIMENTAL.store(channel == Channel::Experimental, std::sync::atomic::Ordering::Relaxed);
    #[cfg(windows)]
    {
        let ctx = ctx.clone();
        let mut cfg = capikoma_update::Config::capikoma(crate::version(), move || ctx.request_repaint());
        cfg.channel = to_update(channel);
        // (the GPU worker stops cleanly first: the task under way ends, no new one is taken)
        cfg.restart = std::sync::Arc::new(|setup: &std::path::Path| {
            if let Some(m) = crate::worker::machine() {
                m.stop_for_install();
            }
            capikoma_update::run_installer(setup)
        });
        let u = capikoma_update::Updater::start(cfg);
        let tray = u.clone();
        crate::desk::set_check(move || tray.check_now());
        Box::new(u)
    }
    #[cfg(not(windows))]
    {
        let _ = ctx;
        Box::new(NoUpdates)
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn to_update(channel: Channel) -> capikoma_update::Channel {
    match channel {
        Channel::Stable => capikoma_update::Channel::Stable,
        Channel::Experimental => capikoma_update::Channel::Experimental,
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Updates for capikoma_update::Updater {
    fn state(&self) -> UpdateState {
        from(capikoma_update::Updater::state(self))
    }
    fn check_now(&self) {
        capikoma_update::Updater::check_now(self)
    }
    fn install(&self) {
        capikoma_update::Updater::install(self)
    }
    fn supported(&self) -> bool {
        true
    }
    fn last_check(&self) -> Option<u64> {
        capikoma_update::Updater::last_check(self).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis() as u64)
    }
    fn install_on_quit(&self) -> bool {
        // (the GPU worker takes no new task; the one under way ends with the app, as on any quit, and the installer
        // moves the files still in use aside)
        if let Some(m) = crate::worker::machine() {
            m.pause();
        }
        capikoma_update::Updater::install_on_quit(self)
    }
    fn set_channel(&self, channel: Channel) {
        capikoma_update::Updater::set_channel(self, to_update(channel))
    }
    fn stable_version(&self) -> Option<String> {
        capikoma_update::Updater::stable_version(self)
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn from(s: capikoma_update::State) -> UpdateState {
    use capikoma_update::State as S;
    match s {
        S::None => UpdateState::None,
        S::Checking => UpdateState::Checking,
        S::Available { version, notes } => UpdateState::Available { version, notes },
        S::Downloading { version, notes, pct } => UpdateState::Downloading { version, notes, pct },
        S::Ready { version, notes } => UpdateState::Ready { version, notes },
        S::Installing { version } => UpdateState::Installing { version },
        S::Failed { why } => UpdateState::Failed { why },
    }
}

/// No updater: nothing to show, nothing to do.
pub struct NoUpdates;

impl Updates for NoUpdates {
    fn state(&self) -> UpdateState {
        UpdateState::None
    }
    fn check_now(&self) {}
    fn install(&self) {}
    fn supported(&self) -> bool {
        false
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Restart into the ready version now.
    Install,
    /// Install it when Capikoma closes (Preferencias' setting, turned on or off).
    OnQuit(bool),
    Retry,
}

/// What the welcome shows for a state: a title, the new version's notes, how far the download is, its buttons (the
/// first one the main) and a line under them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct View {
    pub title: Option<String>,
    pub notes: Vec<String>,
    /// 0..=1 while downloading, with its words ("Descargando, 42 %").
    pub progress: Option<(f32, String)>,
    /// (label, what it does); empty: nothing to do but wait.
    pub buttons: Vec<(String, Action)>,
    /// (text, an error)
    pub line: Option<(String, bool)>,
    /// What went wrong in the updater's words (the tooltip of an explained error).
    pub detail: Option<String>,
}

pub const RESTART: &str = "Reiniciar para actualizar";
pub const ON_QUIT: &str = "Al cerrar Capikoma";

/// `on_quit`: the person chose to install updates when Capikoma closes.
pub fn view(s: &UpdateState, on_quit: bool) -> View {
    let new = |v: &str| Some(format!("Capikoma {v} está disponible"));
    let notes = crate::changelog::items;
    match s {
        UpdateState::None => View::default(),
        UpdateState::Checking => View { line: Some(("Buscando una versión nueva".into(), false)), ..View::default() },
        UpdateState::Available { version, notes: n } => View {
            title: new(version),
            notes: notes(n),
            progress: Some((0.0, "Preparando la descarga".into())),
            line: Some(("Se descarga sola mientras trabajas.".into(), false)),
            ..View::default()
        },
        UpdateState::Downloading { version, notes: n, pct } => View {
            title: new(version),
            notes: notes(n),
            progress: Some((f32::from((*pct).min(100)) / 100.0, format!("Descargando, {} %", (*pct).min(100)))),
            line: Some(("Se descarga sola mientras trabajas.".into(), false)),
            ..View::default()
        },
        UpdateState::Ready { version, notes: n } => View {
            title: Some(format!("Capikoma {version} está listo")),
            notes: notes(n),
            buttons: if on_quit {
                vec![(RESTART.into(), Action::Install), ("Ahora no".into(), Action::OnQuit(false))]
            } else {
                vec![(RESTART.into(), Action::Install), (ON_QUIT.into(), Action::OnQuit(true))]
            },
            line: Some((
                if on_quit {
                    "Se instala cuando cierres Capikoma. Tu trabajo ya está guardado en el servidor."
                } else {
                    "Capikoma se cierra y vuelve a abrirse en unos segundos. Tu trabajo ya está guardado en el servidor."
                }
                .into(),
                false,
            )),
            ..View::default()
        },
        UpdateState::Installing { version } => View {
            title: Some(format!("Instalando Capikoma {version}")),
            progress: Some((1.0, "Capikoma se cierra y vuelve a abrirse".into())),
            ..View::default()
        },
        UpdateState::Failed { why } => View {
            title: Some("No se pudo actualizar".into()),
            buttons: vec![("Reintentar".into(), Action::Retry)],
            line: Some((explain(why), true)),
            detail: Some(why.clone()),
            ..View::default()
        },
    }
}

/// What the top bar shows: nothing while up to date, a quiet line while downloading, the way to restart when ready.
#[derive(Debug, Clone, PartialEq)]
pub enum Bar {
    Hidden,
    Checking,
    /// (version, pct)
    Downloading(String, u8),
    /// (version, installs when Capikoma closes)
    Ready(String, bool),
    Installing(String),
    /// (the explanation, the updater's words)
    /// What went wrong, said for a person (the raw reason goes to the log).
    Failed(String),
}

pub fn bar(s: &UpdateState, on_quit: bool) -> Bar {
    match s {
        UpdateState::None => Bar::Hidden,
        UpdateState::Checking => Bar::Checking,
        UpdateState::Available { version, .. } => Bar::Downloading(version.clone(), 0),
        UpdateState::Downloading { version, pct, .. } => Bar::Downloading(version.clone(), (*pct).min(100)),
        UpdateState::Ready { version, .. } => Bar::Ready(version.clone(), on_quit),
        UpdateState::Installing { version } => Bar::Installing(version.clone()),
        UpdateState::Failed { why } => Bar::Failed(explain(why)),
    }
}

/// The updater's reason said for a person: what happened and that nothing changed.
pub fn explain(why: &str) -> String {
    let w = why.to_lowercase();
    if w.contains("sin conexión") {
        "No hay conexión con capichan.com. Revisa tu internet y reintenta; tu versión sigue igual.".into()
    } else if w.contains("firma") || w.contains("signature") {
        "La descarga no pasó la comprobación de que es nuestra, así que no se instaló nada. Reintenta.".into()
    } else if w.contains("se cortó") || w.contains("incompleta") {
        "La descarga se cortó a medias. Reintenta: empieza de nuevo.".into()
    } else if w.contains("respondió 404") {
        "La versión nueva aún no está publicada del todo. Reintenta en unos minutos.".into()
    } else if w.contains("respondió") {
        "El servidor de actualizaciones no respondió bien. Reintenta en unos minutos.".into()
    } else if w.contains("no pude guardar") || w.contains("no pude crear") {
        "No hay espacio o permiso para guardar la descarga en esta PC. Libera espacio y reintenta.".into()
    } else if w.contains("instalador") || w.contains("instalar") {
        "El instalador no pudo abrirse. Reintenta, o descarga Capikoma de capichan.com/capikoma.".into()
    } else {
        why.to_string()
    }
}

/// A button's action carried out; Some(on) when the install-on-quit setting changes (the app keeps it).
pub fn act(up: &dyn Updates, a: Action) -> Option<bool> {
    match a {
        Action::Install => up.install(),
        Action::Retry => up.check_now(),
        Action::OnQuit(on) => return Some(on),
    }
    None
}

/// The app closes: the ready version goes in now if the person chose so. True if the installer started.
pub fn on_quit(up: &dyn Updates, on_quit: bool) -> bool {
    on_quit && matches!(up.state(), UpdateState::Ready { .. }) && up.install_on_quit()
}

/// The version to announce once after an update: the one running, when the last one this PC ran was older (the first
/// run after an install announces nothing).
pub fn updated_to(seen: Option<&str>, running: &str) -> Option<String> {
    let seen = seen?.trim();
    (!seen.is_empty() && newer(running, seen)).then(|| running.to_string())
}

fn newer(a: &str, b: &str) -> bool {
    let p = |v: &str| v.split('.').map(|n| n.trim().parse::<u32>().unwrap_or(0)).collect::<Vec<_>>();
    p(a) > p(b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[test]
    fn back_on_stable_it_says_it_waits() {
        assert_eq!(ahead_of_stable(Channel::Stable, "3.27.0", Some("3.26.0")).as_deref(), Some("Sigues en 3.27.0 hasta que Estable la alcance."));
        assert_eq!(ahead_of_stable(Channel::Stable, "3.27.0", Some("3.27.0")), None, "caught up");
        assert_eq!(ahead_of_stable(Channel::Stable, "3.27.0", None), None, "not read yet");
        assert_eq!(ahead_of_stable(Channel::Experimental, "3.27.0", Some("3.26.0")), None, "where it belongs");
    }

    #[test]
    fn the_channel_is_kept_by_name_and_stable_is_the_default() {
        assert_eq!(serde_json::to_string(&Channel::Experimental).unwrap(), r#""experimental""#);
        assert_eq!(serde_json::from_str::<Channel>(r#""stable""#).unwrap(), Channel::Stable);
        assert_eq!(Channel::default(), Channel::Stable);
    }

    fn v(s: UpdateState) -> View {
        view(&s, false)
    }

    #[test]
    fn each_state_on_screen() {
        assert_eq!(v(UpdateState::None), View::default());
        assert_eq!(v(UpdateState::Checking).line, Some(("Buscando una versión nueva".into(), false)));

        let a = v(UpdateState::Available { version: "3.5.0".into(), notes: "- Más rápido\n- Arregla el zoom".into() });
        assert_eq!(a.title.as_deref(), Some("Capikoma 3.5.0 está disponible"));
        assert_eq!(a.notes, ["Más rápido", "Arregla el zoom"]);
        assert!(a.buttons.is_empty(), "nothing to click while it downloads by itself");

        let d = v(UpdateState::Downloading { version: "3.5.0".into(), notes: String::new(), pct: 42 });
        assert_eq!(d.progress, Some((0.42, "Descargando, 42 %".into())));
        assert_eq!(v(UpdateState::Downloading { version: "1".into(), notes: String::new(), pct: 250 }).progress.unwrap().0, 1.0);

        let r = v(UpdateState::Ready { version: "3.5.0".into(), notes: "Una".into() });
        assert_eq!(r.title.as_deref(), Some("Capikoma 3.5.0 está listo"));
        assert_eq!(r.buttons, [(RESTART.to_string(), Action::Install), (ON_QUIT.to_string(), Action::OnQuit(true))]);
        assert!(!r.line.unwrap().1);

        let i = v(UpdateState::Installing { version: "3.5.0".into() });
        assert!(i.buttons.is_empty() && i.progress.is_some());

        let f = v(UpdateState::Failed { why: "No pude descargar la actualización: la firma no corresponde al archivo descargado".into() });
        assert_eq!(f.buttons, [("Reintentar".to_string(), Action::Retry)]);
        let (line, err) = f.line.unwrap();
        assert!(err && line.starts_with("La descarga no pasó la comprobación"), "{line}");
        assert!(f.detail.unwrap().contains("firma"), "the updater's words kept for the tooltip");
    }

    #[test]
    fn install_on_quit_chosen() {
        let r = view(&UpdateState::Ready { version: "3.5.0".into(), notes: String::new() }, true);
        assert_eq!(r.buttons[0].1, Action::Install, "restarting now stays the main action");
        assert_eq!(r.buttons[1], ("Ahora no".to_string(), Action::OnQuit(false)));
        assert!(r.line.unwrap().0.starts_with("Se instala cuando cierres Capikoma"));
        assert_eq!(bar(&UpdateState::Ready { version: "3.5.0".into(), notes: String::new() }, true), Bar::Ready("3.5.0".into(), true));
    }

    #[test]
    fn the_top_bar_for_each_state() {
        assert_eq!(bar(&UpdateState::None, false), Bar::Hidden);
        assert_eq!(bar(&UpdateState::Checking, false), Bar::Checking);
        assert_eq!(bar(&UpdateState::Available { version: "3.5.0".into(), notes: String::new() }, false), Bar::Downloading("3.5.0".into(), 0));
        assert_eq!(bar(&UpdateState::Downloading { version: "3.5.0".into(), notes: String::new(), pct: 120 }, false), Bar::Downloading("3.5.0".into(), 100));
        assert_eq!(bar(&UpdateState::Ready { version: "3.5.0".into(), notes: String::new() }, false), Bar::Ready("3.5.0".into(), false));
        assert_eq!(bar(&UpdateState::Installing { version: "3.5.0".into() }, false), Bar::Installing("3.5.0".into()));
        let Bar::Failed(said) = bar(&UpdateState::Failed { why: "No pude buscar actualizaciones: sin conexión con r2.capichan.com (x)".into() }, false) else {
            panic!()
        };
        assert!(said.starts_with("No hay conexión con capichan.com") && !said.contains("r2.capichan.com"));
    }

    #[test]
    fn errors_explained() {
        assert!(explain("No pude descargar la actualización: la descarga se cortó (reset)").starts_with("La descarga se cortó"));
        assert!(explain("No pude buscar actualizaciones: https://x/latest.json respondió 404").starts_with("La versión nueva aún no"));
        assert!(explain("No pude buscar actualizaciones: https://x respondió 502").starts_with("El servidor de actualizaciones"));
        assert!(explain("No pude instalar la actualización: no se pudo abrir el instalador (5)").starts_with("El instalador no pudo abrirse"));
        assert_eq!(explain("algo raro"), "algo raro");
        // (the app's copy rules: no dashes standing in for punctuation)
        for w in ["sin conexión", "firma", "se cortó", "respondió 404", "respondió 500", "no pude guardar", "instalar"] {
            let e = explain(w);
            assert!(!e.contains('—') && !e.contains(" - "), "{e}");
        }
    }

    struct Rec(RefCell<Vec<&'static str>>, UpdateState);
    impl Updates for Rec {
        fn state(&self) -> UpdateState {
            self.1.clone()
        }
        fn check_now(&self) {
            self.0.borrow_mut().push("check");
        }
        fn install(&self) {
            self.0.borrow_mut().push("install");
        }
        fn supported(&self) -> bool {
            true
        }
        fn install_on_quit(&self) -> bool {
            self.0.borrow_mut().push("on quit");
            true
        }
    }

    #[test]
    fn actions_reach_the_updater() {
        let r = Rec(RefCell::new(vec![]), UpdateState::None);
        assert_eq!(act(&r, Action::Install), None);
        assert_eq!(act(&r, Action::Retry), None);
        assert_eq!(act(&r, Action::OnQuit(true)), Some(true), "the setting goes to the app, not the updater");
        assert_eq!(*r.0.borrow(), ["install", "check"]);
    }

    #[test]
    fn installs_on_quit_only_when_chosen_and_ready() {
        let ready = UpdateState::Ready { version: "3.5.0".into(), notes: String::new() };
        assert!(!on_quit(&Rec(RefCell::new(vec![]), ready.clone()), false), "not chosen");
        assert!(!on_quit(&Rec(RefCell::new(vec![]), UpdateState::Downloading { version: "3.5.0".into(), notes: String::new(), pct: 9 }), true));
        let r = Rec(RefCell::new(vec![]), ready);
        assert!(on_quit(&r, true));
        assert_eq!(*r.0.borrow(), ["on quit"]);
    }

    #[test]
    fn announced_once_after_an_update() {
        assert_eq!(updated_to(Some("3.2.3"), "3.5.0").as_deref(), Some("3.5.0"));
        assert_eq!(updated_to(Some("3.5.0"), "3.5.0"), None, "the same version: already announced");
        assert_eq!(updated_to(None, "3.5.0"), None, "a first install announces nothing");
        assert_eq!(updated_to(Some("3.10.0"), "3.5.0"), None, "an older one (a downgrade) neither");
        assert_eq!(updated_to(Some("3.4.9"), "3.10.0").as_deref(), Some("3.10.0"), "numbers, not letters");
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn the_updaters_states_carried_over() {
        use capikoma_update::State as S;
        let (v, n) = (|| "3.0.1".to_string(), || "- Más rápido".to_string());
        assert_eq!(from(S::None), UpdateState::None);
        assert_eq!(from(S::Checking), UpdateState::Checking);
        assert_eq!(from(S::Available { version: v(), notes: n() }), UpdateState::Available { version: v(), notes: n() });
        assert_eq!(from(S::Downloading { version: v(), notes: n(), pct: 7 }), UpdateState::Downloading { version: v(), notes: n(), pct: 7 });
        assert_eq!(from(S::Ready { version: v(), notes: n() }), UpdateState::Ready { version: v(), notes: n() });
        assert_eq!(from(S::Installing { version: v() }), UpdateState::Installing { version: v() });
        assert_eq!(from(S::Failed { why: "x".into() }), UpdateState::Failed { why: "x".into() });
    }
}
