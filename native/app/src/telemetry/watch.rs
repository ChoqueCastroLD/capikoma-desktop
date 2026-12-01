//! What the app's state says, looked at a few times a second from the frame (comparing fields, never per frame): the
//! account, the tool in hand, the step, Capishot completo, the panes, a page's open times, the ops, being offline, the
//! updater. Each change becomes an event; nothing here is on the screens' code path.

use std::cell::RefCell;
use std::sync::atomic::Ordering::Relaxed;

use eframe::egui;
use web_time::{Duration, Instant};

use super::{ACTIVE_MS, Ev, FOCUS_MS, INPUT_AT, WINDOW, category, on, record, set_account, set_slot, since_start_ms, work_hash};
use crate::CapikomaApp;
use crate::state::Screen;
use crate::update::UpdateState;

const LOOK_EVERY: Duration = Duration::from_millis(250);
const UPDATES_EVERY: Duration = Duration::from_secs(1);
const COUNTS_EVERY: Duration = Duration::from_secs(60);
/// Focused but no input for this long is not "in use".
const IDLE_MS: u64 = 60_000;

/// The histogram a frame of the app goes to.
fn slot(app: &CapikomaApp) -> usize {
    if app.state.config.is_some() {
        return 4;
    }
    match app.state.screen {
        Screen::Welcome => 0,
        Screen::Library => 1,
        Screen::Page if app.editor.full() => 3,
        Screen::Page => 2,
        _ => 5,
    }
}

thread_local! {
    static WATCH: RefCell<Option<Watch>> = const { RefCell::new(None) };
}

/// Called at the end of each frame: the histogram for the next frame, and every quarter of a second a look at the state.
#[inline]
pub fn seen(app: &CapikomaApp, ctx: &egui::Context) {
    if !on() {
        return;
    }
    set_slot(slot(app));
    let now = Instant::now();
    WATCH.with(|w| {
        let mut w = w.borrow_mut();
        let w = w.get_or_insert_with(|| Watch::new(now));
        if now.saturating_duration_since(w.looked) >= LOOK_EVERY {
            w.look(app, ctx, now);
        }
    });
}

/// The app closes: what is under way told with its time so far.
pub fn end() {
    let now = Instant::now();
    WATCH.with(|w| {
        if let Some(w) = w.borrow_mut().as_mut() {
            w.end(now);
        }
    });
}

#[derive(Default, PartialEq, Clone)]
struct Panes {
    side: bool,
    agent: bool,
}

struct Watch {
    looked: Instant,
    updates_looked: Option<Instant>,
    first: bool,
    tool: Option<(String, Instant)>,
    step: Option<(String, Instant)>,
    full: Option<Instant>,
    offline: Option<Instant>,
    panes: Option<Panes>,
    page_told: Option<(String, u64)>,
    failed_told: Option<(String, u64)>,
    /// The ops of the page document open, as last counted.
    ops_doc: u64,
    ops_seen: (u64, u64),
    /// Texts sent and ops received since the last count told.
    counts: (u64, u64),
    counts_at: Instant,
    updates: Funnel,
}

impl Watch {
    fn new(now: Instant) -> Watch {
        Watch {
            looked: now - LOOK_EVERY,
            updates_looked: None,
            first: true,
            tool: None,
            step: None,
            full: None,
            offline: None,
            panes: None,
            page_told: None,
            failed_told: None,
            ops_doc: 0,
            ops_seen: (0, 0),
            counts: (0, 0),
            counts_at: now,
            updates: Funnel::default(),
        }
    }

    fn look(&mut self, app: &CapikomaApp, ctx: &egui::Context, now: Instant) {
        let gap = now.saturating_duration_since(self.looked).as_millis() as u64;
        self.looked = now;
        if self.first {
            self.first = false;
            record(Ev::new("start").n("ms", since_start_ms() as f64));
            if app.state.updated_to.is_some() {
                record(Ev::new("updated"));
            }
        }
        // in front of the person, and being used (a look far from the last: the time between counts as it is now)
        let (focused, size) = ctx.input(|i| (i.focused, i.viewport().inner_rect.map(|r| (r.width() * i.pixels_per_point, r.height() * i.pixels_per_point))));
        if focused {
            FOCUS_MS.fetch_add(gap, Relaxed);
            if since_start_ms().saturating_sub(INPUT_AT.load(Relaxed)) < IDLE_MS {
                ACTIVE_MS.fetch_add(gap, Relaxed);
            }
        }
        if let Some((w, h)) = size {
            WINDOW.store(((w as u64) << 32) | h as u64, Relaxed);
        }
        set_account(app.state.me.as_ref().and_then(|m| m.user.as_ref()).map_or(0, |u| u.id));

        let on_page = app.state.screen == Screen::Page;
        // the tool in hand
        let tool = app.editor.cap.host.tool();
        if self.tool.as_ref().is_none_or(|(t, _)| t != tool) {
            if let Some((t, at)) = self.tool.take() {
                record(Ev::new("tool").id("tool", &t).n("secs", now.saturating_duration_since(at).as_secs_f64()));
            }
            self.tool = Some((tool.to_string(), now));
        }
        // the step
        let step = on_page.then_some(app.state.pg.step.as_str()).filter(|s| !s.is_empty());
        if self.step.as_ref().map(|(s, _)| s.as_str()) != step {
            if let Some((s, at)) = self.step.take() {
                record(Ev::new("step").id("step", &s).n("secs", now.saturating_duration_since(at).as_secs_f64()));
            }
            self.step = step.map(|s| (s.to_string(), now));
        }
        // Capishot completo
        match (app.editor.full(), self.full) {
            (true, None) => self.full = Some(now),
            (false, Some(at)) => {
                record(Ev::new("full").n("secs", now.saturating_duration_since(at).as_secs_f64()));
                self.full = None;
            }
            _ => {}
        }
        // the panes
        let panes = Panes { side: app.state.side_shown(), agent: on_page && app.state.prefs.page_tab == crate::pagestate::Side::Agent };
        if let Some(was) = self.panes.as_ref().filter(|p| **p != panes) {
            if was.side != panes.side {
                record(Ev::new("pane").s("pane", "panel").b("on", panes.side));
            }
            if was.agent != panes.agent {
                record(Ev::new("pane").s("pane", "agente").b("on", panes.agent));
            }
        }
        self.panes = Some(panes);
        // a page's open: once its final frame is known
        if let Some(o) = &app.editor.open {
            if let Some(last) = o.ms.final_frame
                && self.page_told.as_ref().is_none_or(|(k, s)| *k != o.key || *s != o.stamp)
            {
                self.page_told = Some((o.key.clone(), o.stamp));
                let work = o.key.split('/').next().unwrap_or_default();
                record(
                    Ev::new("page_open")
                        .id("work", &work_hash(work))
                        .n("picture", o.ms.picture.unwrap_or(o.ms.live))
                        .n("live", o.ms.live)
                        .n("kit", o.ms.kit)
                        .n("parts", f64::from(o.ms.parts))
                        .n("hits", f64::from(o.ms.hits))
                        .n("font_files", f64::from(o.ms.font_files))
                        .n("download", o.ms.download)
                        .n("fonts", o.ms.fonts)
                        .n("decode", o.ms.decode)
                        .n("build", o.ms.build)
                        .n("first", o.ms.first_frame.unwrap_or(last))
                        .n("final", last),
                );
            }
            // the texts sent and the live ops taken
            if self.ops_doc != o.page.0 {
                self.ops_doc = o.page.0;
                self.ops_seen = (0, 0);
            }
            let (sent, taken) = (o.sent_ops as u64, o.in_place.0 as u64);
            self.counts.0 += sent.saturating_sub(self.ops_seen.0);
            self.counts.1 += taken.saturating_sub(self.ops_seen.1);
            self.ops_seen = (sent, taken);
        }
        if let Some((k, s, why)) = &app.editor.failed
            && self.failed_told.as_ref().is_none_or(|(tk, ts)| tk != k || ts != s)
        {
            self.failed_told = Some((k.clone(), *s));
            record(Ev::new("page_open").s("result", "failed").s("cat", category(why)));
        }
        if now.saturating_duration_since(self.counts_at) >= COUNTS_EVERY {
            self.tell_counts(now);
        }
        // the server out of reach
        match (app.state.offline.is_some(), self.offline) {
            (true, None) => self.offline = Some(now),
            (false, Some(at)) => {
                record(Ev::new("offline").n("secs", now.saturating_duration_since(at).as_secs_f64()));
                self.offline = None;
            }
            _ => {}
        }
        // the updater (its state is a lock and a clone: once a second)
        if app.updates.supported() && self.updates_looked.is_none_or(|t| now.saturating_duration_since(t) >= UPDATES_EVERY) {
            self.updates_looked = Some(now);
            for e in self.updates.see(&app.updates.state(), app.updates.last_check(), now) {
                record(e);
            }
        }
    }

    fn tell_counts(&mut self, now: Instant) {
        if self.counts != (0, 0) {
            record(
                Ev::new("counts")
                    .n("texts", self.counts.0 as f64)
                    .n("ops_in", self.counts.1 as f64)
                    .n("secs", now.saturating_duration_since(self.counts_at).as_secs_f64()),
            );
            self.counts = (0, 0);
        }
        self.counts_at = now;
    }

    fn end(&mut self, now: Instant) {
        if let Some((t, at)) = self.tool.take() {
            record(Ev::new("tool").id("tool", &t).n("secs", now.saturating_duration_since(at).as_secs_f64()));
        }
        if let Some((s, at)) = self.step.take() {
            record(Ev::new("step").id("step", &s).n("secs", now.saturating_duration_since(at).as_secs_f64()));
        }
        if let Some(at) = self.full.take() {
            record(Ev::new("full").n("secs", now.saturating_duration_since(at).as_secs_f64()));
        }
        if let Some(at) = self.offline.take() {
            record(Ev::new("offline").n("secs", now.saturating_duration_since(at).as_secs_f64()));
        }
        self.tell_counts(now);
    }
}

/// The updater's way, event by event: looked, found, downloading, downloaded, installing, failed, with the download's
/// time.
#[derive(Default)]
pub struct Funnel {
    was: Stage,
    down_at: Option<Instant>,
    checked: Option<u64>,
}

#[derive(Default, PartialEq, Clone, Copy)]
enum Stage {
    #[default]
    Quiet,
    Found,
    Downloading,
    Ready,
    Installing,
    Failed,
}

impl Funnel {
    pub fn see(&mut self, st: &UpdateState, last_check: Option<u64>, now: Instant) -> Vec<Ev> {
        let mut out = vec![];
        if last_check.is_some() && last_check != self.checked {
            self.checked = last_check;
            out.push(Ev::new("update").s("stage", "check"));
        }
        let (stage, version, why) = match st {
            UpdateState::None | UpdateState::Checking => (Stage::Quiet, "", ""),
            UpdateState::Available { version, .. } => (Stage::Found, version.as_str(), ""),
            UpdateState::Downloading { version, .. } => (Stage::Downloading, version.as_str(), ""),
            UpdateState::Ready { version, .. } => (Stage::Ready, version.as_str(), ""),
            UpdateState::Installing { version } => (Stage::Installing, version.as_str(), ""),
            UpdateState::Failed { why } => (Stage::Failed, "", why.as_str()),
        };
        if stage == self.was {
            return out;
        }
        let was = self.was;
        self.was = stage;
        match stage {
            Stage::Quiet => {}
            Stage::Found => out.push(Ev::new("update").s("stage", "found").id("to", version)),
            Stage::Downloading => {
                self.down_at = Some(now);
                // (a version found and downloading at once is both, whichever the updater showed)
                if was != Stage::Found {
                    out.push(Ev::new("update").s("stage", "found").id("to", version));
                }
                out.push(Ev::new("update").s("stage", "download").id("to", version));
            }
            Stage::Ready => {
                let mut e = Ev::new("update").s("stage", "downloaded").id("to", version);
                if let Some(at) = self.down_at.take() {
                    e = e.n("secs", now.saturating_duration_since(at).as_secs_f64());
                }
                out.push(e);
            }
            Stage::Installing => out.push(Ev::new("update").s("stage", "install").id("to", version)),
            Stage::Failed => out.push(Ev::new("update").s("stage", "failed").s("cat", category(why))),
        }
        out
    }
}
