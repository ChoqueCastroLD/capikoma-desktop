//! The page screen's state (web/app.js's steps, guion-panel.js, agent-chat.js and agent-follow.js): the step open
//! and what each step has done, the guion being written, the page's notes and jobs, the outside agents on it and the
//! agents' sessions on it (follow.rs has them all and Seguir). Server answers in, calls out, as in state.rs; no drawing here.

use std::collections::BTreeMap;
use std::ops::Range;

use web_time::{Duration, Instant};

use crate::api::{AgentSession, Event, Job, JobState, Note, NoteStatus, PageData, Room, ScriptEntry, ScriptItem, ScriptView, Tag};
use crate::guion;
use crate::state::{Cmd, Load, Screen, State};

/// A step of a page: Base, Limpieza, Textos (the base language), each other language, Revisión.
#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    /// `base`, `clean`, `texts`, `tr:<lang>`, `review`.
    pub id: String,
    pub label: String,
    pub title: String,
    pub icon: &'static str,
    /// Its PSD group (`clean`, `lang_es`), none for Base and Revisión.
    pub group: String,
    /// What its approval is kept as (`up`, `clean`, a language), none for Revisión.
    pub rev: String,
    /// The language it letters.
    pub lang: Option<String>,
    pub what: String,
}

pub fn steps(base: &str, langs: &[String]) -> Vec<Step> {
    let b = base.to_uppercase();
    let mut out = vec![
        Step {
            id: "base".into(),
            label: "Base".into(),
            title: "Base".into(),
            icon: "images",
            group: "base".into(),
            rev: "up".into(),
            lang: None,
            what: "La página en alta resolución: va debajo de todo en el PSD.".into(),
        },
        Step {
            id: "clean".into(),
            label: "Limpieza".into(),
            title: "Limpieza".into(),
            icon: "spray-can",
            group: "clean".into(),
            rev: "clean".into(),
            lang: None,
            what: "Borrar el texto original: una capa por fragmento, con el mismo número que su texto.".into(),
        },
        Step {
            id: "texts".into(),
            label: format!("Textos {b}"),
            title: format!("Textos {b}"),
            icon: "type",
            group: format!("lang_{base}"),
            rev: base.to_string(),
            lang: Some(base.to_string()),
            what: format!("Los textos en {b}, en capas editables. De ellos salen los demás idiomas."),
        },
    ];
    for l in langs.iter().filter(|l| *l != base) {
        let u = l.to_uppercase();
        out.push(Step {
            id: format!("tr:{l}"),
            label: u.clone(),
            title: format!("Traducción {u}"),
            icon: "languages",
            group: format!("lang_{l}"),
            rev: l.clone(),
            lang: Some(l.clone()),
            what: format!("Los textos en {u}, traducidos desde {b} con las reglas y el glosario de la obra."),
        });
    }
    out.push(Step {
        id: "review".into(),
        label: "Revisión".into(),
        title: "Revisión".into(),
        icon: "badge-check",
        group: String::new(),
        rev: String::new(),
        lang: None,
        what: "Lo que falta, los comentarios abiertos y las aprobaciones de la página.".into(),
    });
    out
}

/// The step a note is about (older notes: by the view they were drawn on).
pub fn note_step(n: &Note, base: &str, langs: &[String]) -> String {
    if !n.step.is_empty() {
        return if n.step == "mask" { "clean".into() } else { n.step.clone() };
    }
    match n.layer.as_str() {
        "clean" => "clean".into(),
        "up" | "raw" => "base".into(),
        l if l == base => "texts".into(),
        l if langs.iter().any(|x| x == l) => format!("tr:{l}"),
        _ => "review".into(),
    }
}

/// The steps a job works on (web/app.js jobSteps, without the pipeline's live trace).
pub fn job_steps(j: &Job, base: &str, langs: &[String]) -> Vec<String> {
    let Some(st) = j.steps.get(j.current).or(j.steps.first()) else { return vec![] };
    let tr = || langs.iter().filter(|l| *l != base).map(|l| format!("tr:{l}")).collect::<Vec<_>>();
    let lang_step = |l: &str| if l == base { "texts".to_string() } else { format!("tr:{l}") };
    match st["tool"].as_str().unwrap_or("") {
        "auto" | "auto-to" => vec!["base".into(), "clean".into(), "texts".into()],
        "translate" => tr(),
        "translate-to" => st["arg"].as_array().into_iter().flatten().filter_map(|l| l.as_str()).filter(|l| *l != "redo").map(lang_step).collect(),
        "init" => vec!["base".into()],
        "edit" => {
            let mut out: Vec<String> = vec![];
            for o in st["arg"].as_array().into_iter().flatten() {
                let op = o["op"].as_str().unwrap_or("");
                let group = o["group"].as_str().unwrap_or("");
                let add: Vec<String> = match op {
                    "clean" | "clean_fragment" | "reclean" | "redraw" | "raster" | "match_fragments" => vec!["clean".into()],
                    _ if group == "clean" => vec!["clean".into()],
                    "rebase" => vec!["base".into()],
                    "retype" | "check" | "fit" | "highlights" => {
                        let ls: Vec<String> =
                            o["langs"].as_array().map(|a| a.iter().filter_map(|l| l.as_str().map(str::to_string)).collect()).unwrap_or_else(|| langs.to_vec());
                        ls.iter().map(|l| lang_step(l)).collect()
                    }
                    "address_notes" => vec!["texts".into()],
                    "ai_review" | "ai_fix" => vec!["review".into()],
                    _ => match group.strip_prefix("lang_") {
                        Some(l) => vec![lang_step(l)],
                        None if group == "base" => vec!["base".into()],
                        None => vec![],
                    },
                };
                for a in add {
                    if !out.contains(&a) {
                        out.push(a);
                    }
                }
            }
            out
        }
        _ => vec![],
    }
}

/// A step at a glance: done, its work running, approved, its open notes, its fragments waiting for Manga LaMa.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StepState {
    pub done: bool,
    pub running: bool,
    pub approved: bool,
    pub notes: usize,
    pub waiting: usize,
}

pub fn step_state(s: &Step, all: &[Step], pd: &PageData, jobs: &[&Job], base: &str, langs: &[String]) -> StepState {
    let notes = pd.notes.iter().filter(|n| n.status == NoteStatus::Open && note_step(n, base, langs) == s.id).count();
    let running = jobs.iter().any(|j| j.active() && job_steps(j, base, langs).contains(&s.id));
    let approved = if s.rev.is_empty() {
        let done: Vec<&Step> = all.iter().filter(|x| !x.rev.is_empty() && step_done(x, pd)).collect();
        !done.is_empty() && done.iter().all(|x| pd.approved(&x.rev))
    } else {
        pd.approved(&s.rev)
    };
    let done = if s.id == "review" { approved } else { step_done(s, pd) };
    // (the clean's, and the texts' over it: they show with "Esperando limpieza" over them until it lands)
    let waiting = if s.id == "base" { 0 } else { crate::editor::waiting_count(&pd.redraw) };
    StepState { done, running, approved, notes, waiting }
}

fn step_done(s: &Step, pd: &PageData) -> bool {
    match s.id.as_str() {
        "base" => pd.status.as_ref().is_some_and(|st| st.mask),
        "review" => false,
        "clean" => pd.count("clean") > 0 || !pd.in_base.names.is_empty(),
        _ => pd.count(&s.group) > 0,
    }
}

/// How far a step of a page is, as the chapter's list tells it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Missing,
    Done,
    Approved,
}

/// A page's state on the strip: each step (without Base, which every page with its PSD has, and Revisión, which says
/// nothing of its own), what's at work on it, its open comments, and all of that in words.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PageMark {
    pub steps: Vec<Mark>,
    pub running: bool,
    pub queued: bool,
    pub notes: usize,
    /// Every step approved.
    pub approved: bool,
    pub words: String,
    /// Bigger than its raw: "2x".
    pub scaled: Option<String>,
}

impl PageMark {
    /// What its icons take beside a page's name in the strip.
    pub fn room(&self) -> f32 {
        let icons = [self.running, self.queued, self.approved].iter().filter(|on| **on).count();
        icons as f32 * 15.0 + if self.notes > 0 { 30.0 } else { 0.0 } + if self.scaled.is_some() { 22.0 } else { 0.0 }
    }

    /// Nothing done and nothing going on: the thumbnail shows nothing.
    pub fn silent(&self) -> bool {
        !self.started() && !self.running && !self.queued && self.notes == 0
    }

    pub fn started(&self) -> bool {
        self.steps.iter().any(|m| *m != Mark::Missing)
    }
}

/// A group's layers on a page.
pub type Counts = BTreeMap<String, usize>;

/// A page's mark (`all`: the work's steps; web/app.js stepState): its layers as last read (`counts`; none yet: nothing
/// is claimed), its approvals and comments from `api/chapter`, the jobs on it.
pub fn page_mark(
    st: &crate::api::PageStatus,
    counts: Option<&Counts>,
    reviews: Option<&BTreeMap<String, String>>,
    notes: usize,
    jobs: &[&Job],
    all: &[Step],
) -> PageMark {
    let approved = |rev: &str| reviews.and_then(|r| r.get(rev)).is_some_and(|v| v == "approved");
    let steps: Vec<(&Step, Mark)> = all
        .iter()
        .filter(|s| s.id != "base" && s.id != "review")
        .map(|s| {
            let done = counts.and_then(|c| c.get(&s.group)).is_some_and(|n| *n > 0);
            (
                s,
                if approved(&s.rev) {
                    Mark::Approved
                } else if done {
                    Mark::Done
                } else {
                    Mark::Missing
                },
            )
        })
        .collect();
    let every = !steps.is_empty() && steps.iter().all(|(_, m)| *m == Mark::Approved);
    let running = jobs.iter().any(|j| j.state == JobState::Running);
    let queued = jobs.iter().any(|j| j.state == JobState::Queued);
    let list = |m: Mark, say: fn(&Step) -> String| -> Vec<String> { steps.iter().filter(|(_, x)| *x == m).map(|(s, _)| say(s)).collect() };
    let mut parts: Vec<String> = vec![];
    // (a page with a PSD whose layers aren't read yet: only what's known is said)
    let known = counts.is_some() || !st.mask;
    if every {
        parts.push("aprobada".into());
    } else if known && steps.iter().all(|(_, m)| *m == Mark::Missing) {
        parts.push("sin empezar".into());
    } else {
        parts.extend(list(Mark::Approved, |s| format!("{} {}", s.title, participle(s, "aprobad"))));
        parts.extend(list(Mark::Done, |s| format!("{} {} sin aprobar", s.title, participle(s, "hech"))));
        if known {
            let mut missing = list(Mark::Missing, |s| s.title.clone());
            missing.push("Revisión".into());
            let n = missing.len();
            parts.push(format!("{} {}", if n == 1 { "falta" } else { "faltan" }, join_y(&missing)));
        }
    }
    if running {
        parts.push(jobs.iter().find(|j| j.state == JobState::Running).map_or_else(String::new, |j| format!("en curso: {}", j.what().to_lowercase())));
    } else if queued {
        parts.push("un trabajo en cola".into());
    }
    match notes {
        0 => {}
        1 => parts.push("1 comentario abierto".into()),
        n => parts.push(format!("{n} comentarios abiertos")),
    }
    let scaled = st.scaled.as_ref().map(|s| s.short());
    if let (Some(x), Some(s)) = (&scaled, &st.scaled) {
        parts.push(if s.from == "clean" { format!("limpia escalada {x}") } else { format!("escalada {x} desde la raw") });
    }
    PageMark {
        steps: steps.iter().map(|(_, m)| *m).collect(),
        running,
        queued,
        notes,
        approved: every,
        words: if parts.is_empty() { st.page.clone() } else { format!("{}: {}", st.page, parts.join(", ")) },
        scaled,
    }
}

/// A participle agreeing with the step: Limpieza aprobada, Textos ES aprobados, Traducción EN aprobada.
fn participle(s: &Step, stem: &str) -> String {
    format!("{stem}{}", if s.id == "texts" { "os" } else { "a" })
}

/// `a`, `a y b`, `a, b y c`.
fn join_y(l: &[String]) -> String {
    match l.split_last() {
        None => String::new(),
        Some((last, [])) => last.clone(),
        Some((last, rest)) => format!("{} y {last}", rest.join(", ")),
    }
}

/// What a step says of itself under its title (web/app.js stepStatus).
pub fn step_status(s: &Step, all: &[Step], pd: &PageData) -> String {
    let n = pd.count(&s.group);
    match s.id.as_str() {
        "base" if !step_done(s, pd) => "Preparando el PSD de la página".into(),
        "base" => crate::flow::scaled_words(pd.raw_size, pd.up_size, pd.base_source.as_deref()),
        "clean" => match (n, pd.in_base.names.is_empty()) {
            (0, true) => "Sin limpiar".to_string(),
            (0, false) => "Dentro de la base".to_string(),
            (n, true) => crate::library::plural(n, "limpio", "limpios"),
            (n, false) => format!("{}, y lo de antes en la base", crate::library::plural(n, "limpio", "limpios")),
        },
        "review" => {
            let revs: Vec<&Step> = all.iter().filter(|x| !x.rev.is_empty()).collect();
            format!("{} de {} pasos aprobados", revs.iter().filter(|x| pd.approved(&x.rev)).count(), revs.len())
        }
        _ if n == 0 => "Vacío".into(),
        _ => crate::library::plural(n, "texto", "textos"),
    }
}

/// The side panel's tab (a preference: the same on every page).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    #[default]
    Step,
    Agent,
    /// The chapter's pages, when the strip goes in the panel (Preferencias).
    Pages,
}

/// Where the page's strip of pages goes (Preferencias): under the page, as a tab of the side panel, or nowhere.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StripAt {
    #[default]
    Bottom,
    Side,
    Hidden,
}

/// An editor's own save (jobs-view.js editorSave: its kit, its retouches), which the person already sees on the page: not
/// listed among the page's jobs unless it failed.
pub fn quiet_save(j: &Job) -> bool {
    let [st] = &j.steps[..] else { return false };
    j.state != JobState::Failed
        && st["tool"] == "edit"
        // (a stroke or a text changed is a `live` op since the realtime edits: an editor's save as much as the kit)
        && st["arg"].as_array().is_some_and(|a| !a.is_empty() && a.iter().all(|o| matches!(o["op"].as_str(), Some("merge_kit" | "clean_image" | "live"))))
}

/// The guion being written: the page's in the open step's language.
#[derive(Debug, Clone, Default)]
pub struct Guion {
    pub lang: String,
    pub loaded: bool,
    pub text: String,
    pub version: Option<u64>,
    /// The server's text at `version`, as it was last taken: what someone else's edit is merged against while the
    /// person types.
    pub synced: Option<String>,
    /// The server's entries, linked to their items and layers.
    pub entries: Vec<ScriptEntry>,
    /// The page's items with the room each has at the raw's size.
    pub items: Vec<ScriptItem>,
    /// Typed and not sent yet: since then.
    pub pending: Option<Instant>,
    pub saving: bool,
    pub err: String,
    /// The caret (byte offset), as the editor last had it.
    pub caret: usize,
    /// Where the caret goes after someone else's edit (the editor takes it on its next frame).
    pub move_caret: Option<usize>,
    /// Where Enter leaves it, a frame after what it wrote.
    pub move_caret_after: Option<usize>,
    /// The words selected in the editor (byte offsets), when any.
    pub sel: Option<Range<usize>>,
    /// Entries pasted on the page (entry id -> its layer) or unlinked (null) and not written yet.
    pub placed: serde_json::Map<String, serde_json::Value>,
    /// A chip changed a tag in the text since the last write (or its Ctrl+Z): the texts have their look already.
    pub keep_look: bool,
    /// The tags' names retags have said: the entries read by them while a write is on its way.
    pub said_tags: Vec<String>,
    /// Entries written for a text that had none: (their words, its layer): linked once the server has given them an id.
    pub link_new: Vec<(String, String)>,
    /// Enlazar's links not written yet.
    pub links: Vec<HandLink>,
    /// The `placed` and links of the write on its way: a write that fails hands them back.
    pub sent: Option<(serde_json::Map<String, serde_json::Value>, Vec<HandLink>)>,
    /// What the toast says when the write on its way links by Enlazar en orden: how many of each stayed out.
    pub order_said: Option<(usize, usize)>,
    /// A guess's Deshacer on screen: (its toast's id, the version it works from).
    pub undo: Option<(u64, u64)>,
    /// Deshacer pressed: the version it asks to take back, as soon as nothing is on its way.
    pub undo_now: Option<u64>,
    /// The server wasn't reached: the same write goes again then.
    pub retry_at: Option<Instant>,
    /// The entries' pins where they sit in `pins_text` (guion::Pin): never in the text, shown in the editor's gutter.
    pub pins: Vec<guion::Pin>,
    /// The text `pins` are placed in: the text typed since moves them (`sync_pins`).
    pub pins_text: String,
    /// Entries cut with their pins: pasted again, they bring them back.
    pub cut_pins: Vec<(String, u64)>,
}

/// An entry linked by hand: by its place in the guion and its words, as they were when pressed.
#[derive(Debug, Clone, PartialEq)]
pub struct HandLink {
    pub k: usize,
    pub words: String,
    /// None: unlinked, the text stays.
    pub layer: Option<String>,
}

/// The entry a link was pressed on: at its place, or found by its words if the text moved since.
fn linked_entry(spans: &guion::Spans, l: &HandLink) -> Option<usize> {
    Some(l.k).filter(|k| spans.entries.get(*k).is_some_and(|s| s.text == l.words)).or_else(|| spans.entries.iter().position(|s| s.text == l.words))
}

/// The pause after the last key before the guion is saved.
pub const SAVE_AFTER: Duration = Duration::from_millis(400);

impl Guion {
    pub fn spans(&self, tags: &[Tag]) -> guion::Spans {
        guion::spans(&self.text, &tags.iter().map(|t| t.name.clone()).collect::<Vec<_>>())
    }

    /// The server's entry `k`, when it is still the same entry (its words alike).
    pub fn server(&self, spans: &guion::Spans, k: usize) -> Option<&ScriptEntry> {
        self.entries.get(k).filter(|e| spans.entries.get(k).is_some_and(|s| s.text == e.text))
    }

    /// The room of entry `k`'s item, its item as the server last linked it (kept while the entry is being typed).
    pub fn room(&self, k: usize) -> Option<Room> {
        let n = self.entries.get(k)?.n?;
        self.items.iter().find(|it| it.n == n)?.room
    }

    pub fn placed(&self, spans: &guion::Spans) -> Vec<bool> {
        (0..spans.entries.len()).map(|k| self.server(spans, k).is_some_and(|e| e.layer.is_some())).collect()
    }

    /// The places of the entries with no text, and the layers ("group/name") of `texts` (the page's, in reading order) no
    /// entry holds: what Enlazar en orden has to work with.
    pub fn free(&self, spans: &guion::Spans, texts: &[String]) -> (Vec<usize>, Vec<String>) {
        let unplaced: Vec<usize> = self.placed(spans).iter().enumerate().filter(|(_, p)| !**p).map(|(k, _)| k).collect();
        let free = texts.iter().filter(|t| !self.entries.iter().any(|e| e.layer.as_ref() == Some(*t))).cloned().collect();
        (unplaced, free)
    }

    /// `links` as the server takes them: each entry found again by its words if the text moved since it was pressed.
    fn links_json(&self, spans: &guion::Spans) -> Vec<serde_json::Value> {
        self.links.iter().filter_map(|l| Some(serde_json::json!({"entry": linked_entry(spans, l)?, "layer": l.layer}))).collect()
    }

    /// The pins moved by what was typed since they were placed.
    fn sync_pins(&mut self, names: &[String]) {
        if self.pins_text != self.text {
            self.pins = guion::repin(&self.pins_text, &self.text, names, &self.pins, &mut self.cut_pins);
            self.pins_text.clone_from(&self.text);
        }
    }

    /// Each entry's pin (its item), in the entries' order.
    pub fn entry_pins(&mut self, tags: &[Tag]) -> Vec<Option<u64>> {
        let names: Vec<String> = tags.iter().map(|t| t.name.clone()).collect();
        self.sync_pins(&names);
        guion::entry_pins(&guion::spans(&self.text, &names), &self.pins)
    }

    /// The entry of link `l` pinned to item `n` (none: no pin), as Enlazar does before the server says it.
    fn set_pin(&mut self, tags: &[Tag], l: &HandLink, n: Option<u64>) {
        let names: Vec<String> = tags.iter().map(|t| t.name.clone()).collect();
        self.sync_pins(&names);
        let sp = guion::spans(&self.text, &names);
        let Some(e) = linked_entry(&sp, l).and_then(|k| sp.entries.get(k)) else { return };
        self.pins.retain(|(p, _)| !(*p >= e.start && *p <= e.end));
        if let Some(n) = n {
            self.pins.push((e.text_start, n));
        }
    }

    /// Something typed here the server doesn't have yet: not sent, on its way, or waiting to go again after the server
    /// wasn't reached.
    fn unsent(&self) -> bool {
        self.pending.is_some() || self.saving || self.retry_at.is_some()
    }

    /// The server's answer (read, saved, or someone's live edit): its entries always; its text unless the person typed
    /// after it left (their own save is on its way).
    pub fn take(&mut self, v: ScriptView) {
        self.entries = v.entries;
        // (a live edit's op carries no items: the rooms stay those last read)
        if !v.items.is_empty() {
            self.items = v.items;
        }
        self.loaded = true;
        let version = v.base_version.or(Some(v.version));
        match v.text {
            Some(t) => {
                // (typed after it left: what the other changed comes in by entries, beside what is being typed; with
                // nothing typed, theirs as it is)
                let typing = self.unsent();
                let (now, clean) = match (&self.synced, typing) {
                    (Some(base), true) => {
                        let m = crate::guionmerge::merge3(base, &self.text, &t);
                        (m.text, m.clean)
                    }
                    (None, true) => (self.text.clone(), true),
                    (_, false) => (t.clone(), true),
                };
                if now != self.text {
                    let at = guion::keep_cursor(&self.text, &now, self.caret);
                    if typing {
                        self.pins_merged(&now, &t);
                    }
                    self.text = now;
                    self.caret = at;
                    self.move_caret = Some(at);
                }
                // (an entry both changed, kept as it is typed here: the write still leaves from the version before
                // theirs, so the server sees it replaces their words and tells them)
                if clean {
                    self.synced = Some(t);
                    self.version = version;
                }
            }
            None => self.version = version,
        }
        // (a write of ours on its way: its tags are the entries' until it answers, a chip doesn't blink)
        if self.unsent() {
            self.keep_said_tags();
        } else {
            // (the pins are the server's, as its entries say them; typed after it left, they stay ours)
            let names: Vec<String> = self.entries.iter().map(|e| e.tag.clone()).chain(self.said_tags.iter().cloned()).collect();
            let pins: Vec<Option<u64>> = self.entries.iter().map(|e| e.item).collect();
            self.pins = guion::pins_at(&guion::spans(&self.text, &names), &pins);
            self.pins_text.clone_from(&self.text);
        }
    }

    /// The pins for `now`, the text here with someone's edit (`theirs`, the server's text for `self.entries`) merged in
    /// while this is typed: the ones here moved to it, and each entry that came in with their words takes the pin the
    /// server says for it.
    fn pins_merged(&mut self, now: &str, theirs: &str) {
        let names: Vec<String> = self.entries.iter().map(|e| e.tag.clone()).chain(self.said_tags.iter().cloned()).collect();
        self.pins = guion::repin(&self.pins_text, now, &names, &self.pins, &mut self.cut_pins);
        self.pins_text = now.to_string();
        let sp = guion::spans(now, &names);
        let here = guion::entry_pins(&sp, &self.pins);
        let said = guion::spans(theirs, &names);
        for (e, _) in sp.entries.iter().zip(&here).filter(|(_, pin)| pin.is_none()) {
            let n = said.entries.iter().zip(&self.entries).find(|(s, _)| s.text == e.text && s.tag_name == e.tag_name).and_then(|(_, server)| server.item);
            if let Some(n) = n.filter(|n| !self.pins.iter().any(|(_, m)| m == n)) {
                self.pins.push((e.text_start, n));
            }
        }
    }

    /// Each entry's tag as the text here says it.
    fn keep_said_tags(&mut self) {
        let names: Vec<String> = self.entries.iter().map(|e| e.tag.clone()).chain(self.said_tags.iter().cloned()).collect();
        let sp = guion::spans(&self.text, &names);
        for (e, s) in self.entries.iter_mut().zip(&sp.entries) {
            e.tag.clone_from(&s.tag_name);
        }
    }
}

/// A guion's author as a sentence names them: an agent by its name, the administrator's password as someone else.
fn guion_author(by: &str) -> String {
    match by.strip_prefix("agente:") {
        Some(agent) => format!("el agente {agent}"),
        None if by.is_empty() || by == "human" => "otra persona".to_string(),
        None => by.to_string(),
    }
}

/// How often the agents on the page are asked again (their sessions' counts and verdicts).
pub const AGENTS_EVERY: Duration = Duration::from_secs(20);

/// The page screen.
#[derive(Debug, Default)]
pub struct PageScreen {
    /// The page open (`project/chapter/page`), the one the rest is about.
    pub key: String,
    pub step: String,
    /// Shared: the side panel holds it for its frame without copying the page's data (it was a copy each frame).
    pub data: Load<std::sync::Arc<PageData>>,
    pub guion: Guion,
    /// The other languages' guiones (Replicar tipeo): ("page/language it's for", each).
    pub others_guion: Option<(String, Vec<(String, ScriptView)>)>,
    pub others_asked: String,
    /// The work's tags (its Fuentes), by work.
    pub tags: Option<(String, Vec<Tag>)>,
    /// The chapter's jobs (this page's are shown), by id.
    pub jobs: BTreeMap<u64, Job>,
    pub agents: Vec<AgentSession>,
    pub agents_at: Option<Instant>,
    /// The page's live ops come and not yet put in its open documents (the editor takes them each frame).
    pub ops_in: Vec<serde_json::Value>,
    pub paid_ai: Option<bool>,
    /// Why Claude can't be used now (the server's key refused): Hacer todo, reading and writing with AI off, said.
    pub claude_down: Option<String>,
    /// The note being answered and the reply typed.
    pub reply: Option<(String, String)>,
    /// An action sent and not answered yet (its buttons wait).
    pub acting: Option<String>,
    /// Hacer todo by parts on this page (its key): each step's AI part runs when the person gets to the step, after
    /// approving the one before. Off on another page.
    pub guided: Option<String>,
    /// The page's review, once asked (Revisión), and whether the page changed since.
    pub review: Option<Load<crate::api::Review>>,
    pub review_stale: bool,
    /// Going through its problems (review_nav.rs).
    pub review_nav: crate::review_nav::Nav,
    /// The chapter's flow on this page (flow.rs).
    pub flow: crate::flow::Flow,
    /// When the review being measured was asked (ms).
    pub review_since: Option<u64>,
    /// The tool whose help is open.
    pub help: Option<crate::tools::Tool>,
    /// The tools of the group whose help is open, to go through them.
    pub help_group: Option<&'static [crate::tools::Tool]>,
    /// The step's own help is open (the header's i).
    pub step_help: bool,
    /// The work's last jobs, read when a tool that queues them shows its help.
    pub tool_jobs: Load<Vec<Job>>,
    /// The tag just deleted, while its Deshacer lasts: (the toast's id, the work, the list before).
    pub tag_gone: Option<(u64, String, Vec<Tag>)>,
    /// The panel has a change of the tags waiting to go (it comes before what the tags' event reads).
    pub tags_saving: bool,
    /// A Deshacer brought tags back: the panel tells the server.
    pub tags_restored: bool,
}

impl PageScreen {
    /// The work's tags, each with the font it letters with: one with none, TEXTO's.
    pub fn tags(&self) -> std::borrow::Cow<'_, [Tag]> {
        let list = self.tags.as_ref().map(|(_, t)| t.as_slice()).unwrap_or(&[]);
        crate::textstyle::with_fonts(list)
    }

    /// This page's jobs, the newest first.
    pub fn page_jobs(&self) -> Vec<&Job> {
        let mut v: Vec<&Job> = self.jobs.values().filter(|j| self.key == format!("{}/{}/{}", j.project, j.chapter, j.page)).collect();
        v.sort_by_key(|j| std::cmp::Reverse(j.id));
        v
    }
}

/// `project/chapter/page` split (the chapter may have folders: the page is the last part, the work the first).
pub fn split_key(key: &str) -> Option<(String, String, String)> {
    let (p, rest) = key.split_once('/')?;
    let (ch, pg) = rest.rsplit_once('/')?;
    Some((p.into(), ch.into(), pg.into()))
}

impl State {
    /// The base language and every language of the work open.
    pub fn langs(&self) -> (String, Vec<String>) {
        let p = self.nav.project.ready();
        let base = p.map(|p| p.base_lang.clone()).filter(|b| !b.is_empty()).unwrap_or_else(|| "es".into());
        (base, p.map(|p| p.langs.clone()).unwrap_or_default())
    }

    pub fn steps(&self) -> Vec<Step> {
        let (b, l) = self.langs();
        steps(&b, &l)
    }

    pub fn step(&self) -> Step {
        let all = self.steps();
        all.iter().find(|s| s.id == self.pg.step).cloned().unwrap_or_else(|| all[0].clone())
    }

    /// The open page's key.
    pub fn page_key(&self) -> Option<String> {
        let pg = self.open_page()?;
        Some(format!("{}/{}/{}", self.nav.work.as_ref()?, self.nav.chapter.as_ref()?, pg.page))
    }

    pub fn step_state(&self, s: &Step) -> StepState {
        let (b, l) = self.langs();
        let jobs = self.pg.page_jobs();
        self.pg.data.ready().map(|pd| step_state(s, &self.steps(), pd, &jobs, &b, &l)).unwrap_or_default()
    }

    /// Every frame on the page: a page newly open is read (its state, guion, jobs, agents), the guion typed is saved
    /// after its pause, the agents asked again now and then.
    pub fn page_due(&mut self, now: Instant) -> Vec<Cmd> {
        if self.screen != Screen::Page {
            // (the guion typed goes; the page screen is read again when a page opens)
            let cmds = self.flush_guion();
            self.pg.key.clear();
            return cmds;
        }
        let Some(key) = self.page_key() else { return vec![] };
        let (p, ch, pg) = split_key(&key).unwrap_or_default();
        let mut cmds = vec![];
        if self.pg.key != key {
            // (the save waiting goes to the page it was typed on)
            cmds.extend(self.flush_guion());
            let keep = std::mem::take(&mut self.pg);
            self.pg = PageScreen {
                key: key.clone(),
                step: if keep.step.is_empty() { "base".into() } else { keep.step },
                tags: keep.tags,
                jobs: keep.jobs,
                paid_ai: keep.paid_ai,
                // (read ahead: the panel is there with the page; asked again all the same)
                data: self.ahead_pages.remove(&key).flatten().map_or(Load::Loading, |d| Load::Ready(std::sync::Arc::new(d))),
                ..PageScreen::default()
            };
            if self.pg.data.ready().is_some() {
                let id = self.pg.step.clone();
                self.set_step(&id, false);
            }
            cmds.push(Cmd::PageData { p: p.clone(), ch: ch.clone(), pg: pg.clone(), quiet: false });
            cmds.push(Cmd::PageJobs(p.clone(), ch.clone()));
            cmds.push(Cmd::Agents(key.clone()));
            self.pg.agents_at = Some(now);
            // (each page: someone else may have changed them)
            cmds.push(Cmd::Tags(p.clone()));
            // (each page: whether the AI is there can change, a key refused or put right)
            cmds.push(Cmd::PaidAi);
        }
        // (a Texto step reads its language's guion; Reintentar forgets the language to read it again)
        if let Some(l) = self.step().lang
            && self.pg.guion.lang != l
            && self.pg.guion.pending.is_none()
            && !self.pg.guion.saving
        {
            self.pg.guion = Guion { lang: l.clone(), ..Guion::default() };
            cmds.push(Cmd::Script { p: p.clone(), ch: ch.clone(), pg: pg.clone(), lang: l });
        }
        if self.pg.guion.pending.is_some_and(|t| now.saturating_duration_since(t) >= SAVE_AFTER) && !self.pg.guion.saving {
            cmds.extend(self.flush_guion());
        }
        // (the server wasn't reached: it goes by itself when it's back)
        if self.pg.guion.retry_at.is_some_and(|t| now >= t) {
            cmds.extend(self.flush_guion());
        }
        // (Deshacer: what was typed since goes with it)
        if !self.pg.guion.saving
            && let Some(version) = self.pg.guion.undo_now.take()
        {
            self.pg.guion.pending = None;
            self.pg.guion.saving = true;
            cmds.push(Cmd::UndoScript { p: p.clone(), ch: ch.clone(), pg: pg.clone(), lang: self.pg.guion.lang.clone(), version });
        }
        if self.pg.agents_at.is_some_and(|t| now.saturating_duration_since(t) >= AGENTS_EVERY) {
            self.pg.agents_at = Some(now);
            cmds.push(Cmd::Agents(key));
        }
        cmds
    }

    /// The guion typed, sent now.
    pub fn flush_guion(&mut self) -> Vec<Cmd> {
        let g = &mut self.pg.guion;
        // (one that didn't reach the server counts: leaving the page, it goes with the page's ops)
        if (g.pending.is_none() && g.retry_at.is_none()) || g.saving {
            return vec![];
        }
        g.retry_at = None;
        let Some((p, ch, pg)) = split_key(&self.pg.key) else { return vec![] };
        let tags = self.pg.tags.as_ref().map_or(vec![], |(_, t)| t.iter().map(|t| t.name.clone()).collect::<Vec<_>>());
        let g = &mut self.pg.guion;
        g.pending = None;
        g.saving = true;
        let link = g.links_json(&guion::spans(&g.text, &tags));
        let placed = std::mem::take(&mut g.placed);
        g.sent = Some((placed.clone(), std::mem::take(&mut g.links)));
        g.sync_pins(&tags);
        let pins = guion::entry_pins(&guion::spans(&g.text, &tags), &g.pins);
        vec![Cmd::PutScript {
            p,
            ch,
            pg,
            lang: g.lang.clone(),
            text: g.text.clone(),
            pins,
            base: g.version,
            placed,
            link,
            keep_look: std::mem::take(&mut g.keep_look),
        }]
    }

    /// Enlazar: `links` written now with the guion as it is.
    pub fn hand_links(&mut self, links: Vec<HandLink>) -> Vec<Cmd> {
        if !self.pg.guion.loaded {
            return vec![];
        }
        // (its pin is its text's item from now, none unlinked: in the gutter before the server answers)
        let tags = self.pg.tags.as_ref().map_or(vec![], |(_, t)| t.clone());
        let g = &mut self.pg.guion;
        for l in &links {
            let n = l.layer.as_deref().and_then(|x| crate::flow::fragment_n(x.rsplit('/').next().unwrap_or(x))).filter(|n| g.items.iter().any(|it| it.n == *n));
            g.set_pin(&tags, l, n);
        }
        g.links.extend(links);
        g.pending = Some(Instant::now());
        g.err.clear();
        self.flush_guion()
    }

    /// What a write said it did: one line for the telemetry, the toast with its Deshacer.
    fn relinked(&mut self, r: &crate::api::Relinked) {
        crate::telemetry::relinked(r.texts, &r.step);
        let order = self.pg.guion.order_said.take();
        let Some(version) = r.undo else { return };
        let n = r.texts;
        let said = match (order, n) {
            (Some((entries, texts)), _) => crate::wording::linked_in_order(r, entries, texts),
            (None, 0) => return,
            (None, 1) => "El texto tomó las palabras de la entrada".to_string(),
            (None, n) => format!("{n} textos de la página tomaron las palabras nuevas"),
        };
        let id = self.undo_toast(said);
        self.pg.guion.undo = Some((id, version));
    }

    /// Deshacer's answer: the guion back, or why not.
    pub fn script_undone(&mut self, key: String, lang: String, r: crate::api::Res<ScriptView>) {
        if key != self.pg.key || lang != self.pg.guion.lang {
            return;
        }
        let g = &mut self.pg.guion;
        g.saving = false;
        match r {
            Ok(v) => g.take(v),
            Err(e) => self.toast(format!("No se pudo deshacer: {e}"), true),
        }
    }

    /// Entry `entry` of the guion in `lang` pasted on the page as `layer` (None: its layer gone, an undone paste): the
    /// guion written with it, so the entry follows its layer and shows placed.
    pub fn link_entry(&mut self, lang: &str, entry: String, layer: Option<String>) -> Vec<Cmd> {
        self.link_entries(vec![(lang.to_string(), entry, layer)])
    }

    /// Several at once, in one write (a replica's: told one by one, the server could take a new text for an entry still
    /// without its link).
    pub fn link_entries(&mut self, links: Vec<(String, String, Option<String>)>) -> Vec<Cmd> {
        let g = &mut self.pg.guion;
        let mut any = false;
        for (lang, entry, layer) in links {
            if g.lang == lang && g.loaded {
                g.placed.insert(entry, layer.map_or(serde_json::Value::Null, serde_json::Value::String));
                any = true;
            }
        }
        if !any {
            return vec![];
        }
        g.pending = Some(Instant::now());
        // (a write on its way: this one goes when it answers)
        self.flush_guion()
    }

    /// The person typed in the guion.
    pub fn guion_typed(&mut self) {
        self.pg.guion.pending = Some(Instant::now());
        self.pg.guion.err.clear();
    }

    /// The person chose a step (`own`: not the follow's move): its first view, its side panel.
    pub fn set_step(&mut self, id: &str, own: bool) {
        if own {
            self.follow_manual();
        }
        self.pg.step = id.to_string();
        self.pg.reply = None;
        let s = self.step();
        if self.open_page().is_some() {
            self.step_panes(&s);
        }
    }

    // ---- what comes from the server

    pub fn page_data(&mut self, key: String, r: crate::api::Res<PageData>) -> Vec<Cmd> {
        if key != self.pg.key {
            return vec![];
        }
        match r {
            Ok(d) => {
                let first = self.pg.data.ready().is_none();
                self.pg.data = Load::Ready(std::sync::Arc::new(d));
                // (the step's own view once the page's views are known)
                if first {
                    let id = self.pg.step.clone();
                    self.set_step(&id, false);
                }
            }
            Err(e) if e.signed_out() => return self.update(crate::state::Msg::SignedOut),
            Err(e) if self.pg.data.ready().is_none() => self.pg.data = Load::Failed(e.to_string()),
            Err(_) => {}
        }
        vec![]
    }

    pub fn script(&mut self, key: String, lang: String, r: crate::api::Res<ScriptView>, saved: bool) -> Vec<Cmd> {
        if key != self.pg.key || lang != self.pg.guion.lang {
            return vec![];
        }
        let g = &mut self.pg.guion;
        if saved {
            g.saving = false;
            // (a write that failed hands back what it carried: the next one takes it)
            g.retry_at = None;
            if r.is_ok() {
                g.sent = None;
            } else if let Some((placed, links)) = g.sent.take() {
                for (id, l) in placed {
                    g.placed.entry(id).or_insert(l);
                }
                let later = std::mem::replace(&mut g.links, links);
                g.links.extend(later);
            }
            if let Err(e) = &r
                && crate::unsent::Answer::of(Some(e.status)) == crate::unsent::Answer::Later
            {
                g.retry_at = Some(Instant::now() + crate::unsent::RETRY);
            }
        }
        if let Some(rel) = r.as_ref().ok().filter(|_| saved).and_then(|v| v.relinked.clone()) {
            self.relinked(&rel);
        }
        let g = &mut self.pg.guion;
        match r {
            Ok(v) => {
                g.err.clear();
                // (the same entries changed by two people at once: the text that stayed is the last one's, and both are
                // told; what each changed elsewhere is in the guion, put together by entries)
                let over = v.notice.as_ref().and_then(|n| n["by"].as_str().map(str::to_string));
                g.take(v);
                if let Some(by) = over.filter(|_| saved) {
                    self.toast(format!("Tú y {} cambiaron la misma parte del guion a la vez: quedó tu texto", guion_author(&by)), false);
                }
                // (an entry written for a text that had none: linked now that it has an id)
                let links: Vec<(String, String)> = std::mem::take(&mut self.pg.guion.link_new);
                let mut out = vec![];
                // (two texts with the same words take one entry each: an entry linked in this loop isn't taken again)
                let mut used: Vec<String> = vec![];
                for (words, layer) in links {
                    let g = &self.pg.guion;
                    // (the words alone may have linked it)
                    if g.entries.iter().any(|e| e.layer.as_deref() == Some(&layer)) {
                        continue;
                    }
                    match g
                        .entries
                        .iter()
                        .find(|e| !e.id.is_empty() && e.layer.is_none() && !used.contains(&e.id) && e.text.split_whitespace().eq(words.split_whitespace()))
                        .map(|e| e.id.clone())
                    {
                        Some(id) => {
                            used.push(id.clone());
                            out.extend(self.link_entry(&lang, id, Some(layer)));
                        }
                        None => self.pg.guion.link_new.push((words, layer)),
                    }
                }
                if !out.is_empty() {
                    return out;
                }
            }
            Err(e) => {
                g.err = if saved { format!("No se guardó: {e}") } else { format!("No se pudo leer el guion: {e}") };
            }
        }
        // (typed while it was saving: that goes now)
        if saved && self.pg.guion.pending.is_some() { self.flush_guion() } else { vec![] }
    }

    pub fn page_jobs(&mut self, r: crate::api::Res<Vec<Job>>) {
        if let Ok(js) = r {
            for j in js {
                self.pg.jobs.insert(j.id, j);
            }
        }
    }

    pub fn agents(&mut self, key: String, r: crate::api::Res<Vec<AgentSession>>) {
        if let Ok(a) = r {
            self.watch.sessions(&a);
            if key == self.pg.key {
                self.pg.agents = a;
            }
        }
    }

    /// An action answered: said in a toast, the page read again.
    pub fn acted(&mut self, said: String, r: crate::api::Res<()>) -> Vec<Cmd> {
        self.pg.acting = None;
        match r {
            Ok(()) => {
                if !said.is_empty() {
                    self.toast(said, false);
                }
                self.reload_page()
            }
            Err(e) if e.signed_out() => self.update(crate::state::Msg::SignedOut),
            Err(e) => {
                self.toast(e.to_string(), true);
                vec![]
            }
        }
    }

    pub fn reload_page(&self) -> Vec<Cmd> {
        match split_key(&self.pg.key) {
            Some((p, ch, pg)) => vec![Cmd::PageData { p, ch, pg, quiet: true }],
            None => vec![],
        }
    }

    /// A live event, as the open page follows it.
    pub fn page_event(&mut self, e: &Event) -> Vec<Cmd> {
        if self.pg.key.is_empty() {
            return vec![];
        }
        let Some((p, ch, pg)) = split_key(&self.pg.key) else { return vec![] };
        match e {
            Event::Job(j) if j.project == p && j.chapter == ch => {
                let ended = !j.active() && self.pg.jobs.get(&j.id).is_some_and(Job::active);
                self.pg.jobs.insert(j.id, j.clone());
                if ended && j.page == pg { self.reload_page() } else { vec![] }
            }
            Event::Page(k) if *k == self.pg.key => {
                self.pg.review_stale = self.pg.review.is_some();
                let mut cmds = vec![Cmd::PageData { p: p.clone(), ch: ch.clone(), pg: pg.clone(), quiet: true }];
                let g = &self.pg.guion;
                if g.loaded && g.pending.is_none() && !g.saving {
                    cmds.push(Cmd::Script { p, ch, pg, lang: g.lang.clone() });
                }
                cmds
            }
            // (a neighbour read ahead doesn't have them)
            Event::Ops(k, ..) if *k != self.pg.key => {
                self.ops_elsewhere.push(k.clone());
                vec![]
            }
            Event::Ops(k, scripts, ops) if *k == self.pg.key => {
                self.pg.ops_in.extend(ops.iter().cloned());
                for (lang, v) in scripts {
                    if *lang == self.pg.guion.lang {
                        self.pg.guion.take(v.clone());
                        // (someone's write replaced what this person had just written in the same entries: said)
                        let me = self.me.as_ref().and_then(|m| m.user.as_ref()).map_or("human", crate::api::User::handle);
                        if v.by != me && v.notice.as_ref().is_some_and(|n| n["by"] == me) {
                            self.toast(format!("{} cambió la misma parte del guion a la vez que tú: quedó su texto", guion_author(&v.by)), true);
                        }
                    }
                }
                vec![]
            }
            Event::Agent(k, d) if *k == self.pg.key => {
                // (its card's own words come with the agents' list: a new one asked for at once)
                let new = !self.pg.agents.iter().any(|a| a.token == d.token);
                if let (Some(a), Some(v)) = (self.pg.agents.iter_mut().find(|a| a.token == d.token), &d.verdict) {
                    a.verdict = v.clone();
                }
                if new { vec![Cmd::Agents(k.clone())] } else { vec![] }
            }
            _ => vec![],
        }
    }

    // ---- what the person does

    pub fn approve(&mut self, rev: &str, on: bool) -> Vec<Cmd> {
        let Some((p, ch, pg)) = split_key(&self.pg.key) else { return vec![] };
        self.pg.acting = Some(format!("review:{rev}"));
        vec![Cmd::Review { p, ch, pg, rev: rev.to_string(), approved: on }]
    }

    /// Every step done approved (or, all approved, the approval taken off).
    pub fn approve_page(&mut self) -> Vec<Cmd> {
        let Some(pd) = self.pg.data.ready() else { return vec![] };
        let done: Vec<String> = self.steps().into_iter().filter(|s| !s.rev.is_empty() && step_done(s, pd)).map(|s| s.rev).collect();
        if done.is_empty() {
            return vec![];
        }
        let all = done.iter().all(|r| pd.approved(r));
        let Some((p, ch, pg)) = split_key(&self.pg.key) else { return vec![] };
        self.pg.acting = Some("approve-page".into());
        done.into_iter()
            .filter(|r| pd.approved(r) == all)
            .map(|rev| Cmd::Review { p: p.clone(), ch: ch.clone(), pg: pg.clone(), rev, approved: !all })
            .collect()
    }

    pub fn note_status(&mut self, id: &str, st: NoteStatus) -> Vec<Cmd> {
        let Some(p) = self.nav.work.clone() else { return vec![] };
        // (shown at once; the page's event brings the server's)
        if let Some(Load::Ready(pd)) = Some(&mut self.pg.data)
            && let Some(n) = std::sync::Arc::make_mut(pd).notes.iter_mut().find(|n| n.id == id)
        {
            n.status = st;
        }
        vec![Cmd::NoteEdit { p, id: id.to_string(), status: Some(st), reply: None }]
    }

    pub fn send_reply(&mut self) -> Vec<Cmd> {
        let Some((id, text)) = self.pg.reply.take() else { return vec![] };
        let Some(p) = self.nav.work.clone() else { return vec![] };
        if let Load::Ready(pd) = &mut self.pg.data
            && let Some(n) = std::sync::Arc::make_mut(pd).notes.iter_mut().find(|n| n.id == id)
        {
            n.reply = text.trim().to_string();
        }
        vec![Cmd::NoteEdit { p, id, status: None, reply: Some(text.trim().to_string()) }]
    }

    pub fn job_action(&mut self, id: u64, what: &str) -> Vec<Cmd> {
        self.pg.acting = Some(format!("job:{id}"));
        vec![Cmd::JobAction { id, what: what.to_string() }]
    }

    /// Letrear el guion: the page's guion in `lang` set in its balloons as the raw has them (type_auto: fonts, sizes,
    /// places and tags; no paid AI), the clean left as it is.
    pub fn letter_guion(&mut self, lang: &str) -> Vec<Cmd> {
        let Some((p, ch, pg)) = split_key(&self.pg.key) else { return vec![] };
        self.pg.acting = Some("letter".into());
        vec![Cmd::Edit { p, ch, pg, ops: serde_json::json!([{"op": "ai_tools", "calls": [{"name": "type_auto", "input": {"lang": lang}}]}]) }]
    }

    /// One of the step's AI actions (Capikoma's paid AI, when the server has it on): `auto_clean`, `retype`, `check`,
    /// `translate`, `ai_review`, `ai_fix`.
    pub fn ai(&mut self, what: &str) -> Vec<Cmd> {
        let Some((p, ch, pg)) = split_key(&self.pg.key) else { return vec![] };
        let s = self.step();
        let (b, _) = self.langs();
        let lang = s.lang.clone().unwrap_or_else(|| b.clone());
        self.pg.acting = Some(format!("ai:{what}"));
        let ops = |o: serde_json::Value| Cmd::Edit { p: p.clone(), ch: ch.clone(), pg: pg.clone(), ops: serde_json::json!([o]) };
        let redo = self.pg.data.ready().is_some_and(|d| d.count(&s.group) > 0);
        match what {
            "retype" => vec![ops(serde_json::json!({"op": "retype", "langs": [lang]}))],
            "check" => vec![ops(serde_json::json!({"op": "check", "langs": [lang]}))],
            "ai_review" => vec![ops(serde_json::json!({"op": "ai_review"}))],
            "ai_fix" => vec![ops(serde_json::json!({"op": "ai_fix"}))],
            // (Limpieza's part of Hacer todo: the page read, its letters marked and cleaned)
            "auto_clean" => vec![Cmd::RunSteps { p, ch, pg, steps: vec!["auto:clean".into()] }],
            "translate" => vec![Cmd::RunSteps { p, ch, pg, steps: vec![format!("translate:{lang}{}", if redo { ",redo" } else { "" })] }],
            _ => {
                self.pg.acting = None;
                vec![]
            }
        }
    }

    /// Hacer todo's part of step `s`: what its AI does there (None: nothing, as Base and Revisión).
    pub fn part_of(s: &Step) -> Option<&'static str> {
        match s.id.as_str() {
            "clean" => Some("auto_clean"),
            "texts" => Some("retype"),
            id if id.starts_with("tr:") => Some("translate"),
            _ => None,
        }
    }

    /// Hacer todo: by parts, on this page. Its AI part of the step the person is on runs now (from Base, Limpieza's);
    /// approving a step runs the next one's (`guided_next`).
    pub fn do_all(&mut self) -> Vec<Cmd> {
        self.pg.guided = Some(self.pg.key.clone());
        let mut s = self.step();
        if Self::part_of(&s).is_none()
            && let Some(next) = self.steps().into_iter().skip_while(|x| x.id != s.id).find(|x| Self::part_of(x).is_some())
        {
            self.set_step(&next.id, true);
            s = next;
        }
        self.guided_part(&s)
    }

    /// The step just reached by Aprobar y seguir, with Hacer todo on: its part runs, unless it has its work already.
    pub fn guided_next(&mut self) -> Vec<Cmd> {
        if self.pg.guided.as_deref() != Some(self.pg.key.as_str()) {
            return vec![];
        }
        let s = self.step();
        if self.step_state(&s).done {
            return vec![];
        }
        self.guided_part(&s)
    }

    fn guided_part(&mut self, s: &Step) -> Vec<Cmd> {
        match Self::part_of(s) {
            Some(what) => {
                self.toast(format!("Hacer todo: {} con IA. Cuando termine, revísalo y apruébalo para seguir.", s.label), true);
                self.ai(what)
            }
            None => vec![],
        }
    }

    /// Revisar la página: the review measured now.
    pub fn review_page(&mut self) -> Vec<Cmd> {
        let Some((p, ch, pg)) = split_key(&self.pg.key) else { return vec![] };
        if matches!(self.pg.review, Some(Load::Loading)) {
            return vec![];
        }
        self.pg.review = Some(Load::Loading);
        self.pg.review_since = Some(crate::library::now_ms());
        vec![Cmd::ReviewPage { p, ch, pg }]
    }

    pub fn agent_control(&mut self, token: &str, action: &str) -> Vec<Cmd> {
        vec![Cmd::AgentControl { token: token.to_string(), action: action.to_string() }]
    }
}

/// A job's state in a word.
pub fn job_state_es(j: &Job) -> &'static str {
    match j.state {
        JobState::Queued => "en cola",
        JobState::Running => "en curso",
        JobState::Done => "hecho",
        JobState::Failed => "falló",
        JobState::Canceled => "cancelado",
    }
}

/// Who a note is by, as the web says it.
pub fn author_es(n: &Note) -> String {
    match n.author.as_str() {
        "ai" => "IA".into(),
        "check" => "revisión final de Claude".into(),
        "ai-review" if n.severity == "high" => "revisión a fondo de la IA, importante".into(),
        "ai-review" => "revisión a fondo de la IA".into(),
        "human" | "" => "humano".into(),
        a => a.strip_prefix("agente:").unwrap_or(a).to_string(),
    }
}

pub fn note_status_es(s: NoteStatus) -> &'static str {
    match s {
        NoteStatus::Open => "abierto",
        NoteStatus::Done => "resuelto",
        NoteStatus::Dismissed => "descartado",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_editors_save_is_not_a_job_unless_it_failed() {
        let job = |state, steps| Job { state, steps, ..job(serde_json::json!({}), JobState::Done) };
        let kit = vec![serde_json::json!({"tool": "edit", "arg": [{"op": "merge_kit", "path": "k.psd"}]})];
        assert!(quiet_save(&job(JobState::Done, kit.clone())));
        assert!(quiet_save(&job(JobState::Running, vec![serde_json::json!({"tool": "edit", "arg": [{"op": "clean_image"}]})])));
        // (a stroke or a text changed live)
        assert!(quiet_save(&job(JobState::Done, vec![serde_json::json!({"tool": "edit", "arg": [{"op": "live", "ops": []}]})])));
        assert!(!quiet_save(&job(JobState::Failed, kit)));
        // another edit, a whole run: listed
        assert!(!quiet_save(&job(JobState::Done, vec![serde_json::json!({"tool": "edit", "arg": [{"op": "text"}]})])));
        assert!(!quiet_save(&job(JobState::Done, vec![serde_json::json!({"tool": "auto"})])));
    }
    use crate::api::{Layers, PageStatus, Stage};

    fn pd(clean: usize, es: usize) -> PageData {
        let group = |n: usize| crate::api::Group { children: (0..n).map(|i| serde_json::json!({"name": format!("fragment_{i}_1")})).collect() };
        PageData {
            status: Some(PageStatus { page: "p001".into(), raw: true, mask: true, clean: Stage::Ok, up: Stage::Ok, langs: vec![], stamp: 1, scaled: None }),
            raw_size: Some([800, 1200]),
            up_size: Some([1600, 2400]),
            layers: Some(Layers { groups: [("clean".to_string(), group(clean)), ("lang_es".to_string(), group(es))].into() }),
            ..PageData::default()
        }
    }

    fn job(tool: serde_json::Value, state: JobState) -> Job {
        Job {
            id: 1,
            project: "w".into(),
            log: String::new(),
            chapter: "c1".into(),
            page: "p001".into(),
            steps: vec![tool],
            current: 0,
            state,
            error: None,
            by: String::new(),
            started: 0,
            created: 0,
            ended: 0,
            gpu: None,
        }
    }

    #[test]
    fn steps_of_a_work() {
        let langs = ["es", "en", "pt"].map(String::from).to_vec();
        let ids: Vec<String> = steps("es", &langs).into_iter().map(|s| s.id).collect();
        assert_eq!(ids, ["base", "clean", "texts", "tr:en", "tr:pt", "review"]);
        let labels: Vec<String> = steps("es", &langs).into_iter().map(|s| s.label).collect();
        assert_eq!(labels, ["Base", "Limpieza", "Textos ES", "EN", "PT", "Revisión"]);
    }

    #[test]
    fn step_state_done_running_approved_notes() {
        let langs = ["es", "en"].map(String::from).to_vec();
        let all = steps("es", &langs);
        let mut d = pd(3, 0);
        d.notes = vec![
            Note { id: "a".into(), step: "clean".into(), status: NoteStatus::Open, ..Note::default() },
            Note { id: "b".into(), layer: "clean".into(), status: NoteStatus::Open, ..Note::default() },
            Note { id: "c".into(), step: "clean".into(), status: NoteStatus::Done, ..Note::default() },
        ];
        d.redraw = vec![serde_json::json!({"n": 2})];
        let edit = job(serde_json::json!({"tool": "edit", "arg": [{"op": "retype", "langs": ["es"]}]}), JobState::Running);
        let st = |id: &str, d: &PageData, jobs: &[&Job]| step_state(all.iter().find(|s| s.id == id).unwrap(), &all, d, jobs, "es", &langs);
        assert_eq!(st("clean", &d, &[]), StepState { done: true, running: false, approved: false, notes: 2, waiting: 1 });
        assert_eq!(st("texts", &d, &[&edit]), StepState { done: false, running: true, waiting: 1, ..StepState::default() });
        assert_eq!(st("base", &d, &[]).waiting, 0);
        // (typed before its clean: both say it waits, its text shows with the marker over it)
        let mut typed = d.clone();
        typed.redraw = vec![serde_json::json!({"n": 2, "typed": true, "box": [0, 0, 9, 9]})];
        assert_eq!(st("clean", &typed, &[]).waiting, 1);
        assert_eq!(st("texts", &typed, &[]).waiting, 1);
        assert!(st("base", &d, &[]).done);
        // (Revisión: done when every step done is approved)
        assert!(!st("review", &d, &[]).done);
        d.reviews = [("up".to_string(), "approved".to_string()), ("clean".to_string(), "approved".to_string())].into();
        assert!(st("review", &d, &[]).done);
        assert_eq!(step_status(&all[1], &all, &d), "3 limpios");
        assert_eq!(step_status(&all[2], &all, &d), "Vacío");
        assert_eq!(step_status(&all[0], &all, &d), "Escalada 2x desde la raw");
        assert_eq!(step_status(all.last().unwrap(), &all, &d), "2 de 4 pasos aprobados");
        // (a job's steps by its tool)
        assert_eq!(job_steps(&job(serde_json::json!({"tool": "translate"}), JobState::Queued), "es", &langs), ["tr:en"]);
        assert_eq!(job_steps(&job(serde_json::json!({"tool": "edit", "arg": [{"op": "ai_review"}]}), JobState::Queued), "es", &langs), ["review"]);
    }

    #[test]
    fn a_pages_mark_from_its_steps_and_in_words() {
        use crate::api::{LangStatus, PageStatus};
        let langs = ["es", "en"].map(String::from).to_vec();
        let all = steps("es", &langs);
        // (a page just prepared: the server has every view, its groups empty)
        let page = PageStatus {
            page: "p009".into(),
            raw: true,
            mask: true,
            clean: Stage::Ok,
            up: Stage::Ok,
            langs: vec![LangStatus { lang: "es".into(), render: Stage::Ok }, LangStatus { lang: "en".into(), render: Stage::Ok }],
            stamp: 1,
            scaled: None,
        };
        let revs = |l: &[&str]| -> BTreeMap<String, String> { l.iter().map(|r| (r.to_string(), "approved".to_string())).collect() };
        let has = |l: &[&str]| -> Counts { l.iter().map(|g| (g.to_string(), 3)).collect() };
        let mark = |c: &Counts, r: Option<&BTreeMap<String, String>>, n: usize, j: &[&Job]| page_mark(&page, Some(c), r, n, j, &all);
        let a = Mark::Approved;
        // prepared, nothing in its groups; or its layers not read yet: nothing to say, nothing claimed
        let none = mark(&Counts::from([("clean".to_string(), 0), ("lang_es".to_string(), 0)]), None, 0, &[]);
        assert!(none.silent());
        assert_eq!(none.words, "p009: sin empezar");
        let unread = page_mark(&page, None, None, 0, &[], &all);
        assert!(unread.silent());
        assert_eq!(unread.words, "p009", "nothing claimed before its layers are read");
        assert_eq!(page_mark(&page, None, Some(&revs(&["clean"])), 0, &[], &all).words, "p009: Limpieza aprobada");
        assert_eq!(page_mark(&PageStatus { mask: false, ..page.clone() }, None, None, 0, &[], &all).words, "p009: sin empezar", "no PSD: surely nothing");
        // some approved, the rest to do
        let some = mark(&has(&["clean"]), Some(&revs(&["clean"])), 0, &[]);
        assert_eq!(some.steps, [a, Mark::Missing, Mark::Missing]);
        assert_eq!(some.words, "p009: Limpieza aprobada, faltan Textos ES, Traducción EN y Revisión");
        assert!(!some.silent() && !some.approved);
        // done, not approved
        let done = mark(&has(&["clean", "lang_es"]), Some(&revs(&["clean"])), 0, &[]);
        assert_eq!(done.steps, [a, Mark::Done, Mark::Missing]);
        assert_eq!(done.words, "p009: Limpieza aprobada, Textos ES hechos sin aprobar, faltan Traducción EN y Revisión");
        // every step approved (Base not asked)
        let full = mark(&has(&["clean", "lang_es", "lang_en"]), Some(&revs(&["clean", "es", "en"])), 0, &[]);
        assert!(full.approved);
        assert_eq!(full.words, "p009: aprobada");
        // a state of `review` is no approval
        let looked = BTreeMap::from([("clean".to_string(), "review".to_string())]);
        assert_eq!(mark(&has(&["clean"]), Some(&looked), 0, &[]).steps[0], Mark::Done);
        // a job at work, one waiting, comments
        let run = job(serde_json::json!({"tool": "translate"}), JobState::Running);
        let wait = job(serde_json::json!({"tool": "translate"}), JobState::Queued);
        let busy = mark(&Counts::new(), None, 2, &[&run, &wait]);
        assert!(busy.running && busy.queued && !busy.silent());
        assert_eq!(busy.words, "p009: sin empezar, en curso: traducir, 2 comentarios abiertos");
        assert_eq!(mark(&Counts::new(), None, 1, &[&wait]).words, "p009: sin empezar, un trabajo en cola, 1 comentario abierto");
    }

    #[test]
    fn notes_find_their_step() {
        let langs = ["es", "en"].map(String::from).to_vec();
        let n = |step: &str, layer: &str| Note { step: step.into(), layer: layer.into(), ..Note::default() };
        assert_eq!(note_step(&n("mask", ""), "es", &langs), "clean");
        assert_eq!(note_step(&n("", "up"), "es", &langs), "base");
        assert_eq!(note_step(&n("", "es"), "es", &langs), "texts");
        assert_eq!(note_step(&n("", "en"), "es", &langs), "tr:en");
        assert_eq!(note_step(&n("", ""), "es", &langs), "review");
    }

    #[test]
    fn a_key_splits_with_its_folders() {
        assert_eq!(split_key("w/vol1/c3/p002"), Some(("w".into(), "vol1/c3".into(), "p002".into())));
    }

    #[test]
    fn the_guion_keeps_what_is_typed() {
        let mut g = Guion { lang: "es".into(), text: "GRITO: hola".into(), caret: 11, ..Guion::default() };
        let v = |t: &str| ScriptView { text: Some(t.into()), version: 3, ..ScriptView::default() };
        // (someone else's edit: in place, the caret on its character)
        g.take(v("TEXTO: ya\n\nGRITO: hola"));
        assert_eq!((g.text.as_str(), g.caret, g.move_caret, g.version), ("TEXTO: ya\n\nGRITO: hola", 22, Some(22), Some(3)));
        // (typed since, in another entry than theirs: both, the caret still on its character)
        g.text = "TEXTO: ya\n\nGRITO: hola, tú".into();
        g.caret = g.text.len();
        g.pending = Some(Instant::now());
        g.take(v("TEXTO: ya no\n\nGRITO: hola"));
        assert_eq!((g.text.as_str(), g.caret), ("TEXTO: ya no\n\nGRITO: hola, tú", "TEXTO: ya no\n\nGRITO: hola, tú".len()));
        // (the same entry by both: what is being typed here stays, and the write will leave from the version before
        // theirs, for the server to tell them)
        let v4 = |t: &str| ScriptView { text: Some(t.into()), version: 4, ..ScriptView::default() };
        assert_eq!(g.version, Some(3));
        g.take(v4("TEXTO: ya no\n\nGRITO: adiós"));
        assert_eq!((g.text.as_str(), g.version), ("TEXTO: ya no\n\nGRITO: hola, tú", Some(3)));
        // (an entry they added after it comes in all the same)
        g.take(v4("TEXTO: ya no\n\nGRITO: adiós\n\nNOTA: nueva"));
        assert_eq!(g.text, "TEXTO: ya no\n\nGRITO: hola, tú\n\nNOTA: nueva");
        // (the save on its way and nothing typed after: the same)
        g.pending = None;
        g.saving = true;
        g.take(v4("TEXTO: ya no\n\nGRITO: adiós\n\nNOTA: nueva\n\nNOTA: otra"));
        assert_eq!(g.text, "TEXTO: ya no\n\nGRITO: hola, tú\n\nNOTA: nueva\n\nNOTA: otra");
        // (the write didn't reach the server and waits to go again: what was typed is still only here, and stays)
        g.saving = false;
        g.retry_at = Some(Instant::now());
        g.take(v4("TEXTO: ya no\n\nGRITO: adiós\n\nNOTA: nueva\n\nNOTA: otra\n\nNOTA: una más"));
        assert_eq!(g.text, "TEXTO: ya no\n\nGRITO: hola, tú\n\nNOTA: nueva\n\nNOTA: otra\n\nNOTA: una más");
        g.retry_at = None;
        // (nothing of this person's on its way: the server's text as it is)
        g.saving = false;
        g.take(v4("otra cosa"));
        assert_eq!((g.text.as_str(), g.version), ("otra cosa", Some(4)));
    }

    #[test]
    fn the_pins_are_the_servers_and_move_with_what_is_typed() {
        let tags: Vec<Tag> = ["TEXTO", "GRITO"].map(|name| Tag { name: name.into(), ..Tag::default() }).to_vec();
        let entry = |text: &str, item: Option<u64>| ScriptEntry { text: text.into(), tag: "TEXTO".into(), item, ..ScriptEntry::default() };
        let v = |t: &str, entries: Vec<ScriptEntry>| ScriptView { text: Some(t.into()), version: 3, entries, ..ScriptView::default() };
        let mut g = Guion { lang: "es".into(), loaded: true, ..Guion::default() };
        // (as read: the text has no numbers, the entries say them)
        g.take(v("uno\n\ndos", vec![entry("uno", Some(3)), entry("dos", Some(4))]));
        assert_eq!(g.entry_pins(&tags), [Some(3), Some(4)]);
        // (a new entry typed between the two: none of its own, theirs stay)
        g.text = "uno\n\nnueva\n\ndos".into();
        g.pending = Some(Instant::now());
        assert_eq!(g.entry_pins(&tags), [Some(3), None, Some(4)]);
        // (someone's edit while this is typed: their new entry comes in with its pin, the ones here stay)
        g.take(v("uno\n\ndos\n\ntres", vec![entry("uno", Some(3)), entry("dos", Some(4)), entry("tres", Some(7))]));
        assert_eq!(g.text, "uno\n\nnueva\n\ndos\n\ntres");
        assert_eq!(g.entry_pins(&tags), [Some(3), None, Some(4), Some(7)]);
        // (their live edit with nothing typed here: the text and its pins are theirs)
        g.pending = None;
        g.take(v("GRITO: ya\n\notra", vec![entry("ya", None), entry("otra", Some(9))]));
        assert_eq!(g.entry_pins(&tags), [None, Some(9)]);
        assert_eq!(g.text, "GRITO: ya\n\notra");
        // (Enlazar: the entry pinned to its text's item at once, unlinking clears it)
        g.items = vec![crate::api::ScriptItem { n: 2, ..Default::default() }];
        g.set_pin(&tags, &HandLink { k: 0, words: "ya".into(), layer: None }, Some(2));
        assert_eq!(g.entry_pins(&tags), [Some(2), Some(9)]);
        g.set_pin(&tags, &HandLink { k: 1, words: "otra".into(), layer: None }, None);
        assert_eq!(g.entry_pins(&tags), [Some(2), None]);
    }

    #[test]
    fn hacer_todo_goes_part_by_part_on_its_page() {
        let mut s = State { screen: Screen::Page, ..State::default() };
        s.nav.project = Load::Ready(crate::api::Project {
            id: "w".into(),
            langs: vec!["es".into(), "en".into()],
            base_lang: "es".into(),
            chapters: vec!["c1".into()],
            folders: vec![],
            rules_title: None,
            summary: Default::default(),
        });
        s.pg.key = "w/c1/p001".into();
        s.pg.step = "base".into();
        let parts = |s: &State| s.steps().iter().map(State::part_of).collect::<Vec<_>>();
        assert_eq!(parts(&s), [None, Some("auto_clean"), Some("retype"), Some("translate"), None]);
        // (from Base: the Limpieza's part, on this page only)
        let cmds = s.do_all();
        assert_eq!(s.pg.step, "clean");
        assert!(matches!(&cmds[..], [Cmd::RunSteps { steps, .. }] if steps == &["auto:clean".to_string()]), "{cmds:?}");
        assert_eq!(s.pg.guided.as_deref(), Some("w/c1/p001"));
        // (the next step reached by Aprobar y seguir: its part; on another page, nothing)
        s.set_step("texts", true);
        assert!(matches!(&s.guided_next()[..], [Cmd::Edit { ops, .. }] if ops[0]["op"] == "retype"));
        s.pg.key = "w/c1/p002".into();
        assert!(s.guided_next().is_empty(), "page by page");
    }

    #[test]
    fn a_page_opened_reads_its_state_then_saves_the_guion() {
        let mut s = State { screen: Screen::Page, ..State::default() };
        s.nav.work = Some("w".into());
        s.nav.chapter = Some("c1".into());
        s.nav.project = Load::Ready(crate::api::Project {
            id: "w".into(),
            langs: vec!["es".into(), "en".into()],
            base_lang: "es".into(),
            chapters: vec!["c1".into()],
            folders: vec![],
            rules_title: None,
            summary: Default::default(),
        });
        s.nav.pages = Load::Ready(crate::api::Chapter { pages: vec![pd(0, 0).status.unwrap()], ..Default::default() });
        s.nav.page = Some(0);
        let now = Instant::now();
        let c = s.page_due(now);
        assert!(c.contains(&Cmd::PageData { p: "w".into(), ch: "c1".into(), pg: "p001".into(), quiet: false }));
        assert!(c.contains(&Cmd::Agents("w/c1/p001".into())) && c.contains(&Cmd::Tags("w".into())) && c.contains(&Cmd::PaidAi));
        assert!(s.page_due(now).is_empty(), "once");
        s.set_step("texts", true);
        let c = s.page_due(now);
        assert_eq!(c, [Cmd::Script { p: "w".into(), ch: "c1".into(), pg: "p001".into(), lang: "es".into() }]);
        s.script("w/c1/p001".into(), "es".into(), Ok(ScriptView { text: Some(String::new()), version: 4, ..ScriptView::default() }), false);
        s.pg.guion.text = "GRITO: ¡Oye!".into();
        s.guion_typed();
        assert!(s.page_due(now).is_empty(), "not before its pause");
        let c = s.page_due(Instant::now() + SAVE_AFTER);
        assert_eq!(
            c,
            [Cmd::PutScript {
                p: "w".into(),
                ch: "c1".into(),
                pg: "p001".into(),
                lang: "es".into(),
                text: "GRITO: ¡Oye!".into(),
                pins: vec![None],
                base: Some(4),
                keep_look: false,
                placed: Default::default(),
                link: vec![]
            }]
        );
        // (a live edit of the page's guion arrives while it saves: the person's entry stays, theirs comes in beside it)
        s.page_event(&Event::Ops("w/c1/p001".into(), vec![("es".into(), ScriptView { text: Some("x".into()), version: 5, ..ScriptView::default() })], vec![]));
        assert_eq!(s.pg.guion.text, "GRITO: ¡Oye!\n\nx");
        // an entry pasted on the page: written with its layer once the write on its way answers; an undo unlinks it
        assert!(s.link_entry("es", "e1".into(), Some("lang_es/fragment_1_1".into())).is_empty(), "a write on its way");
        assert!(s.link_entry("en", "e9".into(), None).is_empty(), "another language's guion isn't open");
        let c = s.script("w/c1/p001".into(), "es".into(), Ok(ScriptView { text: Some("GRITO: ¡Oye!\n\nx".into()), version: 6, ..ScriptView::default() }), true);
        let placed: serde_json::Map<String, serde_json::Value> = [("e1".to_string(), serde_json::json!("lang_es/fragment_1_1"))].into_iter().collect();
        assert_eq!(
            c,
            [Cmd::PutScript {
                p: "w".into(),
                ch: "c1".into(),
                pg: "p001".into(),
                lang: "es".into(),
                text: "GRITO: ¡Oye!\n\nx".into(),
                pins: vec![None, None],
                base: Some(6),
                keep_look: false,
                placed,
                link: vec![]
            }]
        );
        s.script("w/c1/p001".into(), "es".into(), Ok(ScriptView { text: Some("GRITO: ¡Oye!\n\nx".into()), version: 7, ..ScriptView::default() }), true);
        let c = s.link_entry("es", "e1".into(), None);
        assert!(matches!(&c[..], [Cmd::PutScript { placed, .. }] if placed["e1"].is_null()), "{c:?}");
        // (it failed: the unlink waits for the next write)
        s.script("w/c1/p001".into(), "es".into(), Err(crate::api::ApiError { status: 0, error: "sin red".into(), left: 0 }), true);
        assert!(s.pg.guion.placed["e1"].is_null());
        s.script("w/c1/p001".into(), "es".into(), Ok(ScriptView { text: Some("GRITO: ¡Oye!\n\nx".into()), version: 8, ..ScriptView::default() }), false);
        // ---- Enlazar: by the entry's place; the same entry found by its words if the text moved
        let l = HandLink { k: 0, words: "¡Oye!".into(), layer: Some("lang_es/fragment_2_1".into()) };
        s.pg.guion.text = "nueva\n\nGRITO: ¡Oye!".into();
        let c = s.hand_links(vec![l]);
        assert!(matches!(&c[..], [Cmd::PutScript { link, .. }] if link == &vec![serde_json::json!({"entry": 1, "layer": "lang_es/fragment_2_1"})]), "{c:?}");
        // (the write says each entry's pin apart from the text: the linked one's is its text's item when the page has it)
        assert!(matches!(&c[..], [Cmd::PutScript { pins, text, .. }] if pins == &vec![None, None] && !text.contains('|')), "{c:?}");
        // ---- a guess's answer: its toast with Deshacer, the way back asked once nothing is on its way
        let rel = crate::api::Relinked { texts: 6, step: "order".into(), undo: Some(9) };
        s.script("w/c1/p001".into(), "es".into(), Ok(ScriptView { text: Some("x".into()), version: 9, relinked: Some(rel), ..ScriptView::default() }), true);
        assert_eq!(s.toasts.last().unwrap().text, "6 textos de la página tomaron las palabras nuevas");
        let id = s.toasts.last().unwrap().undo.unwrap();
        s.undo(id);
        assert!(s.toasts.iter().all(|t| t.undo.is_none()));
        let c = s.page_due(Instant::now());
        assert!(c.iter().any(|c| matches!(c, Cmd::UndoScript { version: 9, .. })), "{c:?}");
        s.script_undone("w/c1/p001".into(), "es".into(), Ok(ScriptView { text: Some("antes".into()), version: 10, ..ScriptView::default() }));
        assert_eq!(s.pg.guion.text, "antes");
        // (nothing guessed: nothing said, a text taken back one by one neither)
        let n = s.toasts.len();
        let rel = crate::api::Relinked { texts: 1, step: "order".into(), undo: None };
        s.pg.guion.saving = true;
        s.script(
            "w/c1/p001".into(),
            "es".into(),
            Ok(ScriptView { text: Some("antes".into()), version: 11, relinked: Some(rel), ..ScriptView::default() }),
            true,
        );
        assert_eq!(s.toasts.len(), n);
    }
}
