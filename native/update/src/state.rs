//! What the UI shows about updates, and how it moves. Pure: the updater's thread feeds it events.
//!
//! A newer version found is downloaded and checked right away, quietly (Available -> Downloading -> Ready), so the
//! person's click restarts at once. A failure says why and leaves the running app as it was; a check nobody asked for
//! that fails (offline, R2 down) changes nothing on screen.

use crate::manifest::Release;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    /// Up to date, or not looked yet.
    None,
    /// Looking because the person asked (the checks on a timer don't show).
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

#[derive(Debug, Clone)]
pub enum Event {
    CheckStarted { asked: bool },
    Found(Release),
    UpToDate,
    CheckFailed { why: String, asked: bool },
    DownloadStarted,
    Progress(u8),
    Downloaded,
    DownloadFailed(String),
    InstallStarted,
    InstallFailed(String),
}

#[derive(Debug, Clone)]
pub struct Machine {
    pub state: State,
    /// The newest release found (kept through a failure so install() can try again).
    pub release: Option<Release>,
    before_check: Option<State>,
}

impl Default for Machine {
    fn default() -> Self {
        Machine { state: State::None, release: None, before_check: None }
    }
}

impl Machine {
    /// Busy downloading or installing: no check, no second download.
    pub fn busy(&self) -> bool {
        matches!(self.state, State::Downloading { .. } | State::Installing { .. })
    }

    pub fn apply(&mut self, e: Event) {
        let notes = |r: &Release| (r.version.clone(), r.notes.clone());
        match e {
            Event::CheckStarted { asked } => {
                if !self.busy() && asked && matches!(self.state, State::None | State::Failed { .. }) {
                    self.before_check = Some(std::mem::replace(&mut self.state, State::Checking));
                }
            }
            Event::Found(r) => {
                self.before_check = None;
                if self.busy() {
                    return;
                }
                let same_ready = matches!(&self.state, State::Ready { version, .. } if *version == r.version);
                if !same_ready {
                    let (version, notes) = notes(&r);
                    self.state = State::Available { version, notes };
                }
                self.release = Some(r);
            }
            Event::UpToDate => {
                self.before_check = None;
                if !self.busy() {
                    self.state = State::None;
                    self.release = None;
                }
            }
            Event::CheckFailed { why, asked } => {
                let before = self.before_check.take();
                if self.busy() {
                    return;
                }
                if asked {
                    self.state = State::Failed { why: format!("No pude buscar actualizaciones: {why}") };
                } else if let Some(s) = before {
                    self.state = s;
                }
            }
            Event::DownloadStarted => {
                if let Some(r) = &self.release {
                    let (version, notes) = notes(r);
                    self.state = State::Downloading { version, notes, pct: 0 };
                }
            }
            Event::Progress(p) => {
                if let State::Downloading { pct, .. } = &mut self.state {
                    *pct = p.min(100);
                }
            }
            Event::Downloaded => {
                if let Some(r) = &self.release {
                    let (version, notes) = notes(r);
                    self.state = State::Ready { version, notes };
                }
            }
            Event::DownloadFailed(why) => self.state = State::Failed { why: format!("No pude descargar la actualización: {why}") },
            Event::InstallStarted => {
                if let State::Ready { version, .. } = &self.state {
                    self.state = State::Installing { version: version.clone() };
                }
            }
            Event::InstallFailed(why) => self.state = State::Failed { why: format!("No pude instalar la actualización: {why}") },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rel(v: &str) -> Release {
        Release { version: v.into(), notes: format!("notas {v}"), url: format!("https://x/{v}.exe"), signature: "s".into(), app: None }
    }

    #[test]
    fn found_downloads_then_installs() {
        let mut m = Machine::default();
        m.apply(Event::CheckStarted { asked: false });
        assert_eq!(m.state, State::None, "a check on the timer doesn't show");
        m.apply(Event::Found(rel("3.0.0")));
        assert_eq!(m.state, State::Available { version: "3.0.0".into(), notes: "notas 3.0.0".into() });
        m.apply(Event::DownloadStarted);
        m.apply(Event::Progress(40));
        assert_eq!(m.state, State::Downloading { version: "3.0.0".into(), notes: "notas 3.0.0".into(), pct: 40 });
        assert!(m.busy());
        m.apply(Event::Found(rel("3.0.1")));
        assert!(matches!(m.state, State::Downloading { pct: 40, .. }), "a check meanwhile waits");
        m.apply(Event::Progress(250));
        assert!(matches!(m.state, State::Downloading { pct: 100, .. }));
        m.apply(Event::Downloaded);
        assert_eq!(m.state, State::Ready { version: "3.0.0".into(), notes: "notas 3.0.0".into() });
        m.apply(Event::Found(rel("3.0.0")));
        assert!(matches!(m.state, State::Ready { .. }), "the same version found again stays ready");
        m.apply(Event::InstallStarted);
        assert_eq!(m.state, State::Installing { version: "3.0.0".into() });
    }

    #[test]
    fn a_newer_one_replaces_the_ready_one() {
        let mut m = Machine::default();
        m.apply(Event::Found(rel("3.0.0")));
        m.apply(Event::DownloadStarted);
        m.apply(Event::Downloaded);
        m.apply(Event::Found(rel("3.1.0")));
        assert_eq!(m.state, State::Available { version: "3.1.0".into(), notes: "notas 3.1.0".into() });
        assert_eq!(m.release.as_ref().unwrap().version, "3.1.0");
    }

    #[test]
    fn asked_checks_show_and_say_why() {
        let mut m = Machine::default();
        m.apply(Event::CheckStarted { asked: true });
        assert_eq!(m.state, State::Checking);
        m.apply(Event::UpToDate);
        assert_eq!(m.state, State::None);
        m.apply(Event::CheckStarted { asked: true });
        m.apply(Event::CheckFailed { why: "sin conexión".into(), asked: true });
        assert_eq!(m.state, State::Failed { why: "No pude buscar actualizaciones: sin conexión".into() });
    }

    #[test]
    fn quiet_failures_change_nothing() {
        let mut m = Machine::default();
        m.apply(Event::CheckStarted { asked: false });
        m.apply(Event::CheckFailed { why: "sin conexión".into(), asked: false });
        assert_eq!(m.state, State::None);
        m.apply(Event::Found(rel("3.0.0")));
        m.apply(Event::DownloadStarted);
        m.apply(Event::Downloaded);
        m.apply(Event::CheckStarted { asked: true });
        assert!(matches!(m.state, State::Ready { .. }), "asking again while ready keeps the button");
        m.apply(Event::CheckFailed { why: "x".into(), asked: false });
        assert!(matches!(m.state, State::Ready { .. }));
    }

    #[test]
    fn download_or_install_failure_keeps_the_release_for_a_retry() {
        let mut m = Machine::default();
        m.apply(Event::Found(rel("3.0.0")));
        m.apply(Event::DownloadStarted);
        m.apply(Event::DownloadFailed("la firma no corresponde al archivo descargado".into()));
        assert_eq!(m.state, State::Failed { why: "No pude descargar la actualización: la firma no corresponde al archivo descargado".into() });
        assert!(!m.busy());
        assert_eq!(m.release.as_ref().unwrap().version, "3.0.0");
        m.apply(Event::DownloadStarted);
        m.apply(Event::Downloaded);
        m.apply(Event::InstallStarted);
        m.apply(Event::InstallFailed("no se pudo abrir el instalador".into()));
        assert!(matches!(m.state, State::Failed { .. }));
        m.apply(Event::InstallStarted);
        assert!(matches!(m.state, State::Failed { .. }), "installs only what is ready");
    }

    #[test]
    fn withdrawn_release_goes_back_to_none() {
        let mut m = Machine::default();
        m.apply(Event::Found(rel("3.0.0")));
        m.apply(Event::UpToDate);
        assert_eq!(m.state, State::None);
        assert!(m.release.is_none());
    }
}
