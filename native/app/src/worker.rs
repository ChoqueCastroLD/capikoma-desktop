//! This PC's GPU worker inside the app (it replaces Capikoma Desktop 2.0.x's): `worker/core`'s loop on its own
//! thread asks the server for the studio's GPU tasks (Manga LaMa, upscales), runs them with the `capishot-cli.exe`
//! installed beside the app (DirectML, else the GPU through wgpu, else the processor) and sends the results back.
//!
//! - It signs in with a token the app makes with the person's session (`api/gpu/tokens`, as 2.0.x's window did), made
//!   again when another account signs in or the app talks to another server.
//! - Its settings are 2.0.x's `capikoma.json` in `%LOCALAPPDATA%\Capikoma` (`CAPIKOMA_DATA` for tests): an install
//!   that had Desktop 2.0.x keeps its scope, device and token. The models download there once.
//! - «Toma trabajo de»: Todo Capikoma, Scans de Capibara, Mi scan o grupo, Solo yo, Apagado; Pausar; it never takes a task while the person's own AI runs here
//!   (`work::local`) or while the app holds it ([`hold`]: pages going up); the task under way always ends.
//!
//! The screens read a [`Here`] each frame. The worker runs on the desktop only; in the browser and in the tests
//! there is none ([`machine`] is None).

use std::sync::OnceLock;

/// Whose GPU tasks this PC takes, «Toma trabajo de» (worker/core's Scope, for the screens of every build).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    All,
    Capibara,
    Scan,
    Mine,
    Off,
}

impl Scope {
    pub const ALL: [Scope; 5] = [Scope::All, Scope::Capibara, Scope::Scan, Scope::Mine, Scope::Off];

    pub fn label(self) -> &'static str {
        match self {
            Scope::All => "Todo Capikoma",
            Scope::Capibara => "Scans de Capibara",
            Scope::Scan => "Mi scan o grupo",
            Scope::Mine => "Solo yo",
            Scope::Off => "Apagado",
        }
    }

    pub fn tip(self) -> &'static str {
        match self {
            Scope::All => "Páginas de cualquier scan y de obras sin scan. Quien la usa ve «Una PC de la comunidad» y esta PC solo ve la página que limpia",
            Scope::Capibara => "Páginas de cualquier scan de Capibara. Quien la usa ve «Una PC de la comunidad» y esta PC solo ve la página que limpia",
            Scope::Scan => "Solo las obras de tus scans",
            Scope::Mine => "Solo lo tuyo: las obras que tienes abiertas, los trabajos que empezaste y los upscales que pediste",
            Scope::Off => "No toma trabajo de nadie",
        }
    }
}

/// What the screens show of the worker, read each frame.
#[derive(Clone, Debug, PartialEq)]
pub struct Here {
    /// What it does, in one line ("Esperando trabajo", "Trabajando en Hiyoku p027, 1 de 3 fragmentos").
    pub line: String,
    /// The kind of that line, for its colour and the sidebar's few words.
    pub kind: Kind,
    /// Where Manga LaMa ran last, as Capishot named it ("NVIDIA GeForce RTX 3060 (DirectML)"), else where it is asked
    /// to run.
    pub device: String,
    /// "DirectML", "GPU sin DirectML" or "CPU" (empty before Capishot is ready).
    pub runs_on: &'static str,
    pub scope: Scope,
    pub paused: bool,
    /// Today: fragments and upscales done here.
    pub today: (u64, u64),
    /// Today: seconds the GPU worked on them.
    pub today_secs: f64,
    pub close_to_tray: bool,
    pub autostart: bool,
    pub start_background: bool,
    /// Why it isn't asking for work, when it isn't.
    pub rest: Option<Rest>,
    /// The work and page it is on.
    pub on: Option<(String, String)>,
    /// What it ended since the app opened, the newest last.
    pub did: Vec<Did>,
}

/// A task this PC ended (worker/core's Did, for the screens of every build).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Did {
    /// An upscale, else Manga LaMa's fragments.
    pub upscale: bool,
    pub work: String,
    pub chapter: String,
    pub page: String,
    /// When it ended (ms).
    pub at: u64,
    /// Why it failed.
    pub error: Option<String>,
    pub cancelled: bool,
}

/// Why this PC takes nothing now (Kind::Resting).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rest {
    Paused,
    Off,
    /// The person's own AI runs here: it goes first.
    OwnAi,
    /// The app is uploading pages.
    Uploading,
    /// "Solo cuando la PC está inactiva", and it's in use.
    InUse,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Starting,
    Waiting,
    Working,
    /// Paused, Apagado, or waiting for the person's AI, the app or an idle PC.
    Resting,
    Problem,
}

impl Here {
    /// The few words the sidebar adds to the studio's line, when there is something to say.
    pub fn brief(&self) -> Option<&'static str> {
        match self.kind {
            Kind::Working => Some("este equipo trabajando"),
            Kind::Problem => Some("este equipo con un problema"),
            _ if self.paused => Some("este equipo en pausa"),
            _ if self.scope == Scope::Off => Some("este equipo apagado"),
            _ => None,
        }
    }
}

/// Whether the worker needs a new token: none yet, or the one it has was made for another server or account.
pub fn needs_token(has: &str, made_for: (&str, &str), now: (&str, &str)) -> bool {
    let tidy = |s: &str| s.trim().trim_end_matches('/').to_string();
    has.trim().is_empty() || tidy(made_for.0) != tidy(now.0) || made_for.1 != now.1
}

/// The name this PC's token gets in Configuración › PCs con GPU: "Capikoma en <PC>".
pub fn token_name(host: Option<&str>) -> String {
    match host.map(str::trim).filter(|h| !h.is_empty()) {
        Some(h) => format!("Capikoma en {h}"),
        None => "Capikoma".into(),
    }
}

/// This PC's worker can take an upscale now, or why not.
pub fn here_ready() -> Result<(), String> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let Some(m) = machine() else { return Err("su trabajador no está conectado".into()) };
        let h = m.here();
        if h.paused {
            return Err("su trabajador está en pausa".into());
        }
        if h.kind == Kind::Problem {
            return Err(h.line);
        }
        Ok(())
    }
    #[cfg(target_arch = "wasm32")]
    Err("el navegador no corre el escalado".into())
}

/// This PC's token, as the server knows it (`Token.id`): an upscale asked for "Este equipo" waits for its worker.
pub fn my_token() -> Option<String> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        machine().and_then(Machine::token_id)
    }
    #[cfg(target_arch = "wasm32")]
    None
}

/// A token's id: what the server took from it when it made it (gpu.rs `new_token`).
pub fn token_id(plain: &str) -> Option<String> {
    plain.strip_prefix("vw_").and_then(|t| t.get(..8)).map(str::to_string)
}

/// Where the AI models live on this PC, one copy for the GPU worker (capishot-cli), the editor's Quitar con IA
/// (Capishot's model store) and the welcome's download (`capikoma_core::models`): `models/` in the app's data (`%LOCALAPPDATA%\Capikoma\models` on Windows, kept by
/// updates and uninstalls). None in the browser.
pub fn models_dir() -> Option<std::path::PathBuf> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        Some(capikoma_core::models::dir())
    }
    #[cfg(target_arch = "wasm32")]
    None
}

static MACHINE: OnceLock<Machine> = OnceLock::new();

/// The worker of this run, when there is one (started by the desktop app's `main`).
pub fn machine() -> Option<&'static Machine> {
    MACHINE.get()
}

/// The work held while the guard lives: no new task is taken (the app uploading pages, its own AI).
pub fn hold() -> Hold {
    #[cfg(not(target_arch = "wasm32"))]
    {
        Hold(Some(capikoma_core::state::hold()))
    }
    #[cfg(target_arch = "wasm32")]
    Hold(None)
}

/// The work held while the person's own AI runs in the app (the editor's Quitar con IA): it goes first, and a task
/// that arrives meanwhile waits for it (they never share the GPU).
pub fn hold_for_ai() -> Hold {
    #[cfg(not(target_arch = "wasm32"))]
    {
        Hold(Some(capikoma_core::state::hold_for_own_ai()))
    }
    #[cfg(target_arch = "wasm32")]
    Hold(None)
}

pub struct Hold(#[allow(dead_code)] Option<Guard>);

#[cfg(not(target_arch = "wasm32"))]
type Guard = capikoma_core::state::Hold;
#[cfg(target_arch = "wasm32")]
type Guard = ();

#[cfg(target_arch = "wasm32")]
pub struct Machine;

#[cfg(not(target_arch = "wasm32"))]
pub use engine::Machine;

#[cfg(not(target_arch = "wasm32"))]
mod engine {
    use super::{Here, Kind, MACHINE, Scope};
    use capikoma_core::config::{self, Settings};
    use capikoma_core::state::{self, Conn, Shared};
    use capikoma_core::{say, sys, work};
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    /// The key in capikoma.json that says whose the token is (the account that made it).
    const ACCOUNT: &str = "account";
    /// How long an update waits for the task under way before it installs anyway (the server gives an unfinished
    /// task to another PC).
    const INSTALL_WAIT: Duration = Duration::from_secs(120);

    pub struct Machine {
        sh: &'static Shared,
        dir: PathBuf,
    }

    impl Machine {
        /// The worker started on its own thread, for `server` (the app's): settings read (2.0.x's taken as they
        /// are), Capishot's sessions tied to this process, the loop running. Once per process.
        pub fn start(server: &str) -> &'static Machine {
            MACHINE.get_or_init(|| {
                state::set_app("Capikoma", crate::version());
                let dir = config::data_dir();
                let (mut s, notes) = Settings::load(&dir);
                // (a token is a server's: another server starts without one)
                let server = server.trim().trim_end_matches('/').to_string();
                if s.server != server {
                    s.server = server;
                    s.token.clear();
                    s.other.remove(ACCOUNT);
                    let _ = s.save(&dir);
                }
                sys::close_children_with_me();
                let sh = state::init(s, Some(dir.join("capikoma.log")), false);
                for n in notes {
                    say!("{n}");
                }
                let d = dir.clone();
                let started = std::thread::Builder::new().name("gpu-worker".into()).spawn(move || {
                    work::serve(&d);
                });
                if let Err(e) = started {
                    sh.set_conn(Conn::Stopped(format!("el worker no pudo arrancar ({e})")));
                }
                Machine { sh, dir }
            })
        }

        /// The screens drawn again on each change of the worker.
        pub fn on_change(&self, f: impl Fn() + Send + 'static) {
            self.sh.on_repaint(Box::new(f));
        }

        pub fn here(&self) -> Here {
            let st = self.sh.status().clone();
            let c = self.sh.control().clone();
            let kind = match &st.conn {
                Conn::Starting(_) => Kind::Starting,
                Conn::Waiting => Kind::Waiting,
                Conn::Working { .. } => Kind::Working,
                Conn::Paused | Conn::Off | Conn::Yielding | Conn::Held | Conn::NotIdle => Kind::Resting,
                Conn::Setup(_) | Conn::Offline { .. } | Conn::Stopped(_) => Kind::Problem,
            };
            let runs_on = match st.lama {
                "directml" => "DirectML",
                "wgpu" => "GPU sin DirectML",
                "cpu" => "CPU",
                _ => "",
            };
            let rest = match &st.conn {
                Conn::Paused => Some(super::Rest::Paused),
                Conn::Off => Some(super::Rest::Off),
                Conn::Yielding => Some(super::Rest::OwnAi),
                Conn::Held => Some(super::Rest::Uploading),
                Conn::NotIdle => Some(super::Rest::InUse),
                _ => None,
            };
            let on = match &st.conn {
                Conn::Working { p, pg, .. } => Some((p.clone(), pg.clone())),
                _ => None,
            };
            let did = st
                .did
                .iter()
                .map(|d| super::Did {
                    upscale: d.kind == "upscale",
                    work: d.p.clone(),
                    chapter: d.ch.clone(),
                    page: d.pg.clone(),
                    at: d.at,
                    error: d.error.clone(),
                    cancelled: d.cancelled,
                })
                .collect();
            Here {
                rest,
                on,
                did,
                line: st.line(),
                kind,
                device: st.device.clone(),
                runs_on,
                scope: match c.settings.scope {
                    config::Scope::All => Scope::All,
                    config::Scope::Capibara => Scope::Capibara,
                    config::Scope::Scan => Scope::Scan,
                    config::Scope::Mine => Scope::Mine,
                    config::Scope::Off => Scope::Off,
                },
                paused: c.paused,
                today: (st.today.fragments, st.today.upscales),
                today_secs: st.today.gpu_secs,
                close_to_tray: c.settings.close_to_tray,
                autostart: c.settings.autostart,
                start_background: c.settings.start_background,
            }
        }

        /// Whether the worker needs a token made by `account` (signed in now on the app's server).
        pub fn needs_token(&self, account: &str) -> bool {
            let c = self.sh.control();
            let s = &c.settings;
            let made_by = s.other.get(ACCOUNT).and_then(|v| v.as_str()).unwrap_or_default();
            super::needs_token(&s.token, (&s.server, made_by), (&s.server, account))
        }

        /// This PC's token's id, once it has one.
        pub fn token_id(&self) -> Option<String> {
            super::token_id(&self.sh.control().settings.token)
        }

        /// The token made for this PC by `account`: the worker signs in with it.
        pub fn connect(&self, token: &str, account: &str) -> Result<(), String> {
            let (token, account) = (token.trim().to_string(), account.to_string());
            self.change(move |s| {
                s.token = token;
                s.other.insert(ACCOUNT.into(), account.into());
            })?;
            say!("Este equipo entró con la cuenta de la app");
            Ok(())
        }

        pub fn set_scope(&self, scope: Scope) -> Result<(), String> {
            let sc = match scope {
                Scope::All => config::Scope::All,
                Scope::Capibara => config::Scope::Capibara,
                Scope::Scan => config::Scope::Scan,
                Scope::Mine => config::Scope::Mine,
                Scope::Off => config::Scope::Off,
            };
            self.change(|s| s.scope = sc)
        }

        /// Pauses or resumes taking tasks (the task under way ends). -> paused.
        pub fn toggle_pause(&self) -> bool {
            let paused = {
                let mut c = self.sh.control();
                c.paused = !c.paused;
                c.paused
            };
            say!("{}", if paused { "En pausa: termino lo que estoy haciendo y no tomo más" } else { "Reanudado" });
            self.sh.poke();
            paused
        }

        pub fn set_close_to_tray(&self, on: bool) -> Result<(), String> {
            self.change(|s| s.close_to_tray = on)
        }

        pub fn set_start_background(&self, on: bool) -> Result<(), String> {
            self.change(|s| s.start_background = on)
        }

        /// Starting with Windows, in Windows' own list and in the settings.
        pub fn set_autostart(&self, on: bool) -> Result<(), String> {
            crate::desk::autostart(on)?;
            self.change(|s| s.autostart = on)
        }

        /// A change to the settings, saved; one that needs it starts the work again.
        pub fn change(&self, f: impl FnOnce(&mut Settings)) -> Result<(), String> {
            let saved = {
                let mut c = self.sh.control();
                let old = c.settings.clone();
                f(&mut c.settings);
                c.settings.tidy();
                if c.settings.restarts_work(&old) {
                    c.generation += 1;
                }
                c.settings.save(&self.dir)
            };
            self.sh.poke();
            saved
        }

        /// No new task from now on, until the app starts again (not the person's Pausar).
        pub fn pause(&self) {
            self.sh.control().paused = true;
            self.sh.poke();
        }

        /// Before an update installs: no new task, and the one under way ends first (at most [`INSTALL_WAIT`]). The
        /// Capishot sessions close with the process (its job), the installer doesn't (it breaks away).
        pub fn stop_for_install(&self) {
            self.pause();
            say!("Se instala una versión nueva: termino la tarea en curso y no tomo más");
            let until = Instant::now() + INSTALL_WAIT;
            while self.sh.status().busy() && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(250));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_token_is_made_once_per_server_and_account() {
        assert!(needs_token("", ("https://x/capikoma", "ana"), ("https://x/capikoma", "ana")));
        assert!(!needs_token("vw_1", ("https://x/capikoma/", "ana"), ("https://x/capikoma", "ana")));
        assert!(needs_token("vw_1", ("https://x/capikoma", "ana"), ("https://x/capikoma", "luis")), "another account signed in");
        assert!(needs_token("vw_1", ("https://x/capikoma", "ana"), ("http://127.0.0.1:7901/capikoma", "ana")), "another server");
        // (2.0.x's token, whose account the file doesn't say: made again once, by whoever signs in)
        assert!(needs_token("vw_1", ("https://x/capikoma", ""), ("https://x/capikoma", "ana")));
    }

    #[test]
    fn the_sidebar_says_only_what_matters() {
        let h = Here {
            rest: None,
            on: None,
            did: vec![],
            line: "Esperando trabajo".into(),
            kind: Kind::Waiting,
            device: String::new(),
            runs_on: "DirectML",
            scope: Scope::Scan,
            paused: false,
            today: (0, 0),
            today_secs: 0.0,
            close_to_tray: true,
            autostart: false,
            start_background: false,
        };
        assert_eq!(h.brief(), None);
        assert_eq!(Here { kind: Kind::Working, ..h.clone() }.brief(), Some("este equipo trabajando"));
        assert_eq!(Here { kind: Kind::Resting, paused: true, ..h.clone() }.brief(), Some("este equipo en pausa"));
        assert_eq!(Here { kind: Kind::Resting, scope: Scope::Off, ..h.clone() }.brief(), Some("este equipo apagado"));
        assert_eq!(Here { kind: Kind::Problem, paused: true, ..h }.brief(), Some("este equipo con un problema"));
        assert_eq!(token_name(Some("ESTUDIO-PC ")), "Capikoma en ESTUDIO-PC");
        assert_eq!(token_name(None), "Capikoma");
        assert_eq!(token_id("vw_0123456789abcdef").as_deref(), Some("01234567"), "the server's Token.id");
        assert_eq!(token_id(""), None);
        assert_eq!(token_id("otro"), None);
    }
}
