//! Usage data: who opened the app and when, the PC, how long tools take, without costing the app anything. Recording
//! from the UI thread is a push into a bounded queue (a full queue drops: nothing waits, no I/O) or a counter; frame
//! times are counted in fixed histograms, never an event per frame. One low-priority thread (`thread.rs`) batches,
//! compresses and sends; what can't go now waits in a bounded spool on disk. Preferencias › Datos de uso turns it off, at
//! once. In the browser nothing starts: every call here returns on its first line.
//!
//! An event can't carry a person's content by its type: its words are `&'static str` of the app's own, or a Capishot id
//! through [`id`] (letters, digits and a few marks, else "otro"); an error is only its [`category`]. A panic's message
//! goes through [`scrub`].

use std::borrow::Cow;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, SyncSender, TrySendError, sync_channel};

use eframe::egui;
use web_time::Instant;

#[cfg(not(target_arch = "wasm32"))]
pub mod hw;
#[cfg(not(target_arch = "wasm32"))]
pub mod thread;
pub mod watch;

pub use watch::seen;

/// Events waiting for the thread at most.
pub const QUEUE: usize = 1024;

const S: usize = 3;
const N: usize = 12;
const B: usize = 2;

/// One event: its kind and a few words, numbers and flags, inline (nothing to allocate).
#[derive(Clone, Debug)]
pub struct Ev {
    pub t: u64,
    pub a: u64,
    pub k: &'static str,
    s: [(&'static str, Cow<'static, str>); S],
    n: [(&'static str, f64); N],
    b: [(&'static str, bool); B],
}

impl Ev {
    pub fn new(k: &'static str) -> Ev {
        Ev { t: 0, a: 0, k, s: [const { ("", Cow::Borrowed("")) }; S], n: [("", 0.0); N], b: [("", false); B] }
    }

    /// One of the app's own words.
    pub fn s(self, k: &'static str, v: &'static str) -> Ev {
        self.word(k, Cow::Borrowed(v))
    }

    /// A name from outside the app's code (Capishot's tool or command, a step): only as [`id`] lets it through.
    pub fn id(self, k: &'static str, v: &str) -> Ev {
        self.word(k, Cow::Owned(id(v)))
    }

    fn word(mut self, k: &'static str, v: Cow<'static, str>) -> Ev {
        if let Some(f) = self.s.iter_mut().find(|f| f.0.is_empty()) {
            *f = (k, v);
        }
        self
    }

    pub fn n(mut self, k: &'static str, v: f64) -> Ev {
        let free = self.n.iter_mut().find(|f| f.0.is_empty());
        // (one number too many goes without a word: page_open's last four did, and its count with them)
        debug_assert!(free.is_some(), "more than {N} numbers on {}: {k} is lost", self.k);
        if let Some(f) = free {
            *f = (k, v);
        }
        self
    }

    pub fn b(mut self, k: &'static str, v: bool) -> Ev {
        if let Some(f) = self.b.iter_mut().find(|f| f.0.is_empty()) {
            *f = (k, v);
        }
        self
    }

    pub fn json(&self) -> serde_json::Value {
        let mut m = serde_json::Map::new();
        m.insert("t".into(), self.t.into());
        m.insert("k".into(), self.k.into());
        if self.a != 0 {
            m.insert("a".into(), self.a.into());
        }
        for (k, v) in self.s.iter().filter(|f| !f.0.is_empty()) {
            m.insert((*k).into(), v.as_ref().into());
        }
        for (k, v) in self.n.iter().filter(|f| !f.0.is_empty()) {
            // (times to the millisecond: nothing reads further)
            m.insert((*k).into(), ((v * 1000.0).round() / 1000.0).into());
        }
        for (k, v) in self.b.iter().filter(|f| !f.0.is_empty()) {
            m.insert((*k).into(), (*v).into());
        }
        m.into()
    }
}

/// The switch, the account, the queue.
pub struct Recorder {
    on: AtomicBool,
    account: AtomicU64,
    dropped: AtomicU64,
    tx: SyncSender<Ev>,
}

impl Recorder {
    pub fn new(cap: usize, on: bool) -> (Recorder, Receiver<Ev>) {
        let (tx, rx) = sync_channel(cap);
        (Recorder { on: AtomicBool::new(on), account: AtomicU64::new(0), dropped: AtomicU64::new(0), tx }, rx)
    }

    /// The event stamped and queued. Never waits: with the switch off nothing happens, a full queue drops it.
    #[inline]
    pub fn record(&self, mut e: Ev) -> bool {
        if !self.on.load(Relaxed) {
            return false;
        }
        e.t = now_ms();
        e.a = self.account.load(Relaxed);
        match self.tx.try_send(e) {
            Ok(()) => true,
            Err(TrySendError::Full(_) | TrySendError::Disconnected(_)) => {
                self.dropped.fetch_add(1, Relaxed);
                false
            }
        }
    }

    pub fn on(&self) -> bool {
        self.on.load(Relaxed)
    }

    pub fn dropped(&self) -> u64 {
        self.dropped.load(Relaxed)
    }
}

static REC: OnceLock<Recorder> = OnceLock::new();

pub fn now_ms() -> u64 {
    web_time::SystemTime::now().duration_since(web_time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// Recording now (off: every call below returns at once).
#[inline]
pub fn on() -> bool {
    REC.get().is_some_and(Recorder::on)
}

#[inline]
pub fn record(e: Ev) {
    if let Some(r) = REC.get() {
        r.record(e);
    }
}

/// The account signed in (0: none), on every event from now on.
pub fn set_account(id: u64) {
    if let Some(r) = REC.get() {
        r.account.store(id, Relaxed);
    }
}

pub fn account() -> u64 {
    REC.get().map_or(0, |r| r.account.load(Relaxed))
}

/// This build sends usage data (the browser's doesn't).
pub fn available() -> bool {
    cfg!(not(target_arch = "wasm32"))
}

/// A name of Capishot's or a step's, as it may go: anything that isn't a plain id is "otro".
pub fn id(v: &str) -> String {
    if !v.is_empty() && v.len() <= 60 && v.bytes().all(|b| b.is_ascii_alphanumeric() || b".:_+-".contains(&b)) { v.to_string() } else { "otro".into() }
}

/// What kind of failure a message tells: the message itself never goes.
pub fn category(msg: &str) -> &'static str {
    let m = msg.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| m.contains(w));
    if has(&["cancel"]) {
        "cancelado"
    } else if has(&["out of memory", "memoria", "oom", "allocation"]) {
        "memoria"
    } else if has(&["no space", "espacio", "disco", "disk", "os error", "permiso denegado", "permission denied", "access is denied"]) {
        "disco"
    } else if has(&["conexión", "conectar", "connection", "timed out", "timeout", "tardó demasiado", "dns", "network", "offline", "red "]) {
        "red"
    } else if has(&["gpu", "directml", "wgpu", "device lost", "adapter", "d3d", "vulkan", "onnx"]) {
        "gpu"
    } else if has(&["modelo", "model", "weights", "safetensors", "lama"]) {
        "modelo"
    } else if has(&["sesión", "session", "401", "403", "acceso", "no autoriz", "forbidden", "login"]) {
        "acceso"
    } else if has(&["servidor", "server", "500", "502", "503", "504", "respuesta inesperada"]) {
        "servidor"
    } else if has(&["psd", "decod", "imagen", "image", "png", "jpeg", "webp"]) {
        "imagen"
    } else if has(&["fuente", "font"]) {
        "fuente"
    } else if has(&["guardar", "guardó", "save"]) {
        "guardar"
    } else if has(&["firma", "signature", "dañado", "hash", "corrupt"]) {
        "archivo"
    } else {
        "otro"
    }
}

/// A panic's words without what could be a person's: only plain lowercase words and numbers stay (the code's own
/// wording); names, paths, addresses and whatever a panic quotes are left out.
pub fn scrub(msg: &str) -> String {
    let plain = |w: &str| {
        let w = w.trim_end_matches([':', ',', '.', ';', ')']).trim_start_matches('(');
        w.len() <= 24 && (w.bytes().all(|b| b.is_ascii_lowercase() || b == b'_') || w.bytes().all(|b| b.is_ascii_digit()))
    };
    let mut out = String::new();
    for (i, line) in msg.lines().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        let mut hidden = false;
        for w in line.split(' ') {
            let ok = plain(w);
            // (several words left out in a row are one mark)
            if !ok && hidden {
                continue;
            }
            hidden = !ok;
            if !out.is_empty() && !out.ends_with('\n') {
                out.push(' ');
            }
            out.push_str(if ok { w } else { "(oculto)" });
        }
        if out.len() > 1000 {
            break;
        }
    }
    out.chars().take(1000).collect()
}

/// A work's id as it goes: its folder's name can say its title, so only a hash of it.
pub fn work_hash(work: &str) -> String {
    let h = work.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3));
    format!("{h:016x}")
}

// ---- frame times and server replies: counters, read by the thread every few minutes

/// 4 buckets per power of two, from 64 µs to about 4 s (the server has the same: `bucket_ms`).
pub const BUCKETS: usize = 64;
pub const SLOTS: usize = 7;
pub const SLOT_NAMES: [&str; SLOTS] = ["inicio", "biblioteca", "pagina", "capishot", "configuracion", "entrada", "servidor"];
pub const SLOT_NET: usize = 6;

pub struct Hist(pub [[AtomicU32; BUCKETS]; SLOTS]);

pub static HIST: Hist = Hist([const { [const { AtomicU32::new(0) }; BUCKETS] }; SLOTS]);

#[inline]
pub fn bucket(us: u64) -> usize {
    let us = us.max(64);
    let o = 63 - us.leading_zeros() as usize;
    (((o - 6) * 4) + ((us >> (o - 2)) & 3) as usize).min(BUCKETS - 1)
}

impl Hist {
    #[inline]
    pub fn add(&self, slot: usize, us: u64) {
        self.0[slot % SLOTS][bucket(us)].fetch_add(1, Relaxed);
    }

    /// The slot's counts since the last time, as `[[bucket, count], …]`, emptied (None: nothing counted).
    pub fn take(&self, slot: usize) -> Option<(Vec<[u32; 2]>, u64)> {
        let mut out = vec![];
        let mut total = 0;
        for (i, c) in self.0[slot % SLOTS].iter().enumerate() {
            let n = c.swap(0, Relaxed);
            if n > 0 {
                out.push([i as u32, n]);
                total += n as u64;
            }
        }
        (!out.is_empty()).then_some((out, total))
    }
}

static SLOT: AtomicU32 = AtomicU32::new(0);
pub static NET_FAILED: AtomicU64 = AtomicU64::new(0);
/// Since the session started (the thread reads them): in front of the person, and being used.
pub static FOCUS_MS: AtomicU64 = AtomicU64::new(0);
pub static ACTIVE_MS: AtomicU64 = AtomicU64::new(0);
pub static WINDOW: AtomicU64 = AtomicU64::new(0);
/// The last input seen, in ms since the app started.
pub(crate) static INPUT_AT: AtomicU64 = AtomicU64::new(0);

fn started() -> Instant {
    static T: OnceLock<Instant> = OnceLock::new();
    *T.get_or_init(Instant::now)
}

pub(crate) fn since_start_ms() -> u64 {
    started().elapsed().as_millis() as u64
}

pub(crate) fn set_slot(slot: usize) {
    SLOT.store(slot as u32, Relaxed);
}

/// A frame of the app: counted in the screen's histogram when it ends, or at once when eframe measured the last one
/// (`cpu`: its whole CPU time, painting included).
#[must_use]
pub struct Frame(Option<Instant>);

#[inline]
pub fn frame(ctx: &egui::Context, cpu: Option<f32>) -> Frame {
    if !on() {
        return Frame(None);
    }
    if ctx.input(|i| !i.events.is_empty()) {
        INPUT_AT.store(since_start_ms(), Relaxed);
    }
    match cpu {
        Some(s) => {
            HIST.add(SLOT.load(Relaxed) as usize, (s as f64 * 1e6) as u64);
            Frame(None)
        }
        None => Frame(Some(Instant::now())),
    }
}

impl Drop for Frame {
    #[inline]
    fn drop(&mut self) {
        if let Some(t) = self.0 {
            HIST.add(SLOT.load(Relaxed) as usize, t.elapsed().as_micros() as u64);
        }
    }
}

// ---- a frame that hung: where it went

/// The parts of a frame timed (`stage`), in µs, and how many frames over [`HITCH_MS`] were said this run.
static STAGES: [AtomicU64; 7] = [const { AtomicU64::new(0) }; 7];
static HITCHES: AtomicU64 = AtomicU64::new(0);
/// The canvas's part of this frame: Capishot's view alone (µs) and the document events it brought.
pub(crate) static VIEW_US: AtomicU64 = AtomicU64::new(0);
pub(crate) static VIEW_EVENTS: AtomicU64 = AtomicU64::new(0);
/// A frame this long is said, with its parts (the owner: the page hangs changing page or pane, 2026-11-14).
pub const HITCH_MS: f64 = 100.0;
const STAGE_KEYS: [&str; 7] = ["t_tick", "t_show", "t_canvas", "t_panes", "t_others", "t_panel", "t_draw"];

/// The parts of the app's frame that are timed.
#[derive(Clone, Copy)]
pub enum Part {
    /// editor.tick: Capishot's events, documents opened, retouches sent.
    Tick,
    /// editor.show: the live pane's view put on the canvas (a language's layers, the raw).
    Show,
    /// editor.ui: the live canvas, Capishot's view drawn.
    Canvas,
    /// panes_tick: the other panes' pictures asked for and taken in.
    Panes,
    /// The other panes drawn.
    Others,
    /// The side panel (Textos, Limpieza…).
    Panel,
    /// ui::draw, all of it.
    Draw,
}

/// A part of this frame, timed until it's dropped.
#[must_use]
pub struct Stage(usize, Instant);

#[inline]
pub fn stage(p: Part) -> Stage {
    Stage(p as usize, Instant::now())
}

impl Drop for Stage {
    #[inline]
    fn drop(&mut self) {
        STAGES[self.0].fetch_add(self.1.elapsed().as_micros() as u64, Relaxed);
    }
}

/// The frame ended after `ms`: over [`HITCH_MS`], said with its parts (20 a run at most); the parts start again.
/// `path`: how Capishot draws the page (`gpu`, or why not: Capishot's reason's kind).
pub fn frame_end(ms: f64, views: usize, path: &'static str) {
    let parts: Vec<u64> = STAGES.iter().map(|s| s.swap(0, Relaxed)).collect();
    let (view_us, events) = (VIEW_US.swap(0, Relaxed), VIEW_EVENTS.swap(0, Relaxed));
    if ms < HITCH_MS || !on() || HITCHES.fetch_add(1, Relaxed) >= 20 {
        return;
    }
    let mut e = Ev::new("hitch")
        .n("ms", ms)
        .n("views", views as f64)
        .n("t_view", view_us as f64 / 1000.0)
        .n("events", events as f64)
        .id("screen", screen_now())
        .s("path", path);
    for (k, us) in STAGE_KEYS.iter().zip(parts) {
        e = e.n(k, us as f64 / 1000.0);
    }
    record(e);
}

/// The screen being drawn (as the frames' histograms name it).
fn screen_now() -> &'static str {
    SLOT_NAMES.get(SLOT.load(Relaxed) as usize).copied().unwrap_or("?")
}

/// A call to the server ended: its time and whether it was the server or the way that failed.
#[inline]
pub fn server_reply(at: Instant, ok: bool) {
    if on() {
        HIST.add(SLOT_NET, at.elapsed().as_micros() as u64);
        if !ok {
            NET_FAILED.fetch_add(1, Relaxed);
        }
    }
}

// ---- what the app calls where things happen

/// Capishot's job that loads Manga LaMa (`Host::warm_ai`).
pub const WARM: &str = "ai.warm";

/// Capishot's report of a frame: its AI runs (which tool, a stroke of Pincel IA told from a selection, how long, on which device, how it ended), its other jobs by
/// command name only, its failures by category. `size`: the page's, asked only when an AI run ended.
pub fn capishot(events: &[capishot_host::Event], view: &[capishot_host::view::ViewEvent], wall_ms: Option<f64>, size: impl Fn() -> Option<(u32, u32)>) {
    use capishot_host::JobEnd;
    use capishot_host::view::ViewEvent;
    if !on() {
        return;
    }
    for e in view {
        if let ViewEvent::Failed { message } = e {
            record(Ev::new("view_failed").s("cat", category(message)));
        }
    }
    for e in events {
        let capishot_host::Event::JobFinished { command, end, .. } = e else { continue };
        let (result, cat) = match end {
            JobEnd::Done { .. } => ("ok", None),
            JobEnd::Failed { error } => ("failed", Some(category(error))),
            JobEnd::Cancelled => ("cancelled", None),
        };
        if !command.contains("Ai") && !command.contains("AI") && command != WARM {
            let mut ev = Ev::new("job").id("cmd", command).s("result", result);
            if let Some(c) = cat {
                ev = ev.s("cat", c);
            }
            record(ev);
            continue;
        }
        let tool = if let JobEnd::Done { result: r } = end { crate::airemove::tool_id(r) } else { "" };
        let tool = if command == WARM {
            "edit.removeAi.warm"
        } else if command.contains("removeAi") && !tool.is_empty() {
            tool
        } else {
            command
        };
        let mut ev = Ev::new("ai").id("tool", tool).s("result", result);
        // (`secs`: the model's, as Capishot says; `ms`: all a person waits, from the stroke's end or the press)
        if let Some(ms) = wall_ms {
            ev = ev.n("ms", ms);
        }
        if let JobEnd::Done { result: r } = end {
            ev = ev
                .s("device", device(r["device"].as_str().unwrap_or_default(), r["cpu"].as_bool().unwrap_or(false)))
                .b("fell_back", r["fellBack"].as_bool().unwrap_or(false));
            if let Some(ms) = r["ms"].as_f64() {
                ev = ev.n("secs", ms / 1000.0);
            }
        }
        if let Some(c) = cat {
            ev = ev.s("cat", c);
        }
        if let Some((w, h)) = size() {
            ev = ev.n("w", w as f64).n("h", h as f64);
        }
        record(ev);
    }
}

/// Where something ran, from what Capishot says of it ("NVIDIA GeForce RTX 3060 (DirectML)", "cpu").
pub fn device(said: &str, cpu: bool) -> &'static str {
    let s = said.to_lowercase();
    if cpu || s.contains("cpu") || s.contains("procesador") {
        "cpu"
    } else if s.contains("directml") {
        "directml"
    } else if s.is_empty() {
        "desconocido"
    } else {
        "gpu"
    }
}

/// An error shown to the person: only its kind.
pub fn shown(text: &str) {
    if on() {
        record(Ev::new("error").s("cat", category(text)));
    }
}

/// Saved or not, and how long it took (`what`: the clean's retouches, the guion).
pub fn saved(what: &'static str, at: Instant, error: Option<&str>) {
    if !on() {
        return;
    }
    let mut ev = Ev::new("save").s("what", what).n("secs", at.elapsed().as_secs_f64()).s("result", if error.is_some() { "failed" } else { "ok" });
    if let Some(e) = error {
        ev = ev.s("cat", category(e));
    }
    record(ev);
}

/// When the save under way started (a retouch's: its answer arrives on a later frame).
static SAVE_AT: AtomicU64 = AtomicU64::new(0);

pub fn clean_save_started() {
    if on() {
        SAVE_AT.store(since_start_ms(), Relaxed);
    }
}

pub fn clean_saved(error: Option<&str>) {
    if !on() {
        return;
    }
    let secs = since_start_ms().saturating_sub(SAVE_AT.load(Relaxed)) as f64 / 1000.0;
    let mut ev = Ev::new("save").s("what", "limpieza").n("secs", secs).s("result", if error.is_some() { "failed" } else { "ok" });
    if let Some(e) = error {
        ev = ev.s("cat", category(e));
    }
    record(ev);
}

/// A write of the guion relinked by a guess: how many texts took words, by which step. No words.
pub fn relinked(texts: usize, step: &str) {
    record(Ev::new("guion_relink").n("texts", texts as f64).id("step", step));
}

/// One replica of the type: what was chosen, how many texts and pages, how long. No words or names.
#[allow(clippy::too_many_arguments)]
pub fn replica(sheet: bool, how: &'static str, replace_all: bool, scope: &'static str, texts: usize, pages: usize, failed: usize, ms: f64) {
    record(
        Ev::new("replica")
            .s("what", how)
            .s("scope", scope)
            .s(
                "stage",
                if replace_all {
                    "replace_all"
                } else if sheet {
                    "pair"
                } else {
                    "guion"
                },
            )
            .n("texts", texts as f64)
            .n("n", pages as f64)
            .n("failed", failed as f64)
            .n("ms", ms),
    );
}

/// A capikoma:// link arrived at the open app.
pub fn link() {
    record(Ev::new("link"));
}

// ---- the wgpu adapter and the client, handed over once (read on the thread)

#[derive(Clone, Debug, Default)]
pub struct Adapter {
    pub name: String,
    pub backend: String,
    pub driver: String,
    pub kind: String,
}

pub(crate) static ADAPTER: OnceLock<Adapter> = OnceLock::new();
pub(crate) static CLIENT: OnceLock<crate::api::Client> = OnceLock::new();

/// What the window was given to draw with and the server's client, once the app has them.
pub fn connect(client: &crate::api::Client, rs: Option<&eframe::egui_wgpu::RenderState>) {
    if REC.get().is_none() {
        return;
    }
    let _ = CLIENT.set(client.clone());
    if let Some(i) = rs.map(|r| r.adapter.get_info()) {
        let driver = if i.driver_info.is_empty() { i.driver.clone() } else { i.driver_info.clone() };
        let _ = ADAPTER.set(Adapter { name: i.name, backend: format!("{:?}", i.backend), driver, kind: format!("{:?}", i.device_type) });
    }
}

// ---- the switch, kept on this PC

/// What is kept on this PC (`usage` beside the app's other choices).
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Kept {
    #[serde(default)]
    pub install: String,
    #[serde(default)]
    pub off: bool,
    /// The one-line notice was shown.
    #[serde(default)]
    pub told: bool,
}

const KEPT: (&str, &str) = ("usage", "capikoma");

/// This PC's short code, said in the window's title: the first 6 characters of its install id, the same that
/// telemetry sends, so a person with a crash or an error can say it and their sessions are found. None until telemetry
/// has given this install its id (off from the first run: no id, no code).
pub fn pc_code() -> Option<String> {
    static CODE: OnceLock<Option<String>> = OnceLock::new();
    CODE.get_or_init(|| code_of(&kept().install)).clone()
}

/// An install id's short code: its first 6 characters in capitals.
pub fn code_of(install: &str) -> Option<String> {
    let c: String = install.chars().filter(char::is_ascii_alphanumeric).take(6).collect::<String>().to_uppercase();
    (c.len() == 6).then_some(c)
}

pub fn kept() -> Kept {
    crate::platform::load_kept(KEPT.0, KEPT.1).and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default()
}

fn keep(k: &Kept) {
    if let Ok(j) = serde_json::to_string(k) {
        crate::platform::save_kept(KEPT.0, KEPT.1, &j);
    }
}

/// Datos de uso on or off, from now on: off nothing more is recorded, what waits is thrown away.
pub fn set_enabled(on: bool) {
    let mut k = kept();
    k.off = !on;
    keep(&k);
    if let Some(r) = REC.get() {
        r.on.store(on, Relaxed);
    }
    #[cfg(not(target_arch = "wasm32"))]
    thread::wake();
}

/// Datos de uso says it is on.
pub fn enabled() -> bool {
    REC.get().map_or_else(|| !kept().off, Recorder::on)
}

/// The welcome's one-line notice is still to be seen on this PC, this run.
pub fn notice_due() -> bool {
    static DUE: OnceLock<AtomicBool> = OnceLock::new();
    available() && REC.get().is_some() && DUE.get_or_init(|| AtomicBool::new(!kept().told)).load(Relaxed)
}

/// The notice was seen: the next run doesn't show it.
pub fn notice_told() {
    static DONE: AtomicBool = AtomicBool::new(false);
    if !DONE.swap(true, Relaxed) {
        keep(&Kept { told: true, ..kept() });
    }
}

#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(crate) fn recorder() -> Option<&'static Recorder> {
    REC.get()
}

/// The recorder installed, once per process (the desktop's `main`, through `thread::start`). -> its queue's receiver.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(crate) fn install(on: bool) -> Option<Receiver<Ev>> {
    if REC.get().is_some() {
        return None;
    }
    let (r, rx) = Recorder::new(QUEUE, on);
    REC.set(r).ok().map(|()| rx)
}

#[cfg(test)]
mod tests;

/// A call that never got its answer (`ApiError::net`): which kind of call, how it failed and the innermost cause, in
/// words of a fixed list (never its address: a path names a work). The one way to see why a page doesn't open on a PC
/// the server sees nothing wrong from.
pub fn net_failed(e: &reqwest::Error) {
    let path = e.url().map(|u| u.path().to_string()).unwrap_or_default();
    let part = if path.contains("/api/kit") {
        "kit"
    } else if path.contains("/img") {
        "img"
    } else if path.contains("/fonts/") {
        "fonts"
    } else if path.contains("/api/events") {
        "events"
    } else {
        "api"
    };
    let kind = if e.is_timeout() {
        "timeout"
    } else if e.is_body() {
        "body"
    } else if e.is_decode() {
        "decode"
    } else if e.is_request() {
        "request"
    } else {
        "other"
    };
    #[cfg(not(target_arch = "wasm32"))]
    let kind = if e.is_connect() { "connect" } else { kind };
    // (the innermost cause's words, as a class)
    let mut inner = String::new();
    let mut src: Option<&dyn std::error::Error> = std::error::Error::source(e);
    while let Some(x) = src {
        inner = x.to_string().to_lowercase();
        src = x.source();
    }
    let cause = [
        ("reset", "reset"),
        ("refused", "refused"),
        ("aborted", "aborted"),
        ("closed", "closed"),
        ("eof", "eof"),
        ("broken pipe", "broken_pipe"),
        ("certificate", "tls"),
        ("tls", "tls"),
        ("ssl", "tls"),
        ("dns", "dns"),
        ("resolve", "dns"),
        ("lookup", "dns"),
        ("timed out", "timeout"),
        ("unreachable", "unreachable"),
        ("proxy", "proxy"),
        ("http2", "http2"),
        ("h2", "http2"),
    ]
    .iter()
    .find(|(w, _)| inner.contains(w))
    .map_or(if inner.is_empty() { "none" } else { "other" }, |(_, c)| c);
    // (an «api» call by its route's fixed words, never a work's or page's name: «api.gpu.next», «api.jobs»; the owner's PC
    // said 135 «api decode eof» in two days and nothing more. Three words fit an event: the route takes «where»'s place)
    let route: String = path
        .split('/')
        .skip_while(|s| *s != "api")
        .take(4)
        .take_while(|s| !s.is_empty() && s.len() <= 16 && s.chars().all(|c| c.is_ascii_lowercase() || c == '_' || c == '-'))
        .collect::<Vec<_>>()
        .join(".");
    let ev = Ev::new("error");
    let ev = if part == "api" && !route.is_empty() { ev.id("where", &route) } else { ev.s("where", part) };
    record(ev.s("kind", kind).s("cat", cause));
}
