//! The one thread that does anything: low priority, it drains the queue, adds the PC and the histograms, and every minute
//! (or 200 events) writes a compressed batch to a bounded spool on disk and sends what the spool holds. A server down or
//! refusing is never seen: the batch stays for later. Closing waits at most [`CLOSE_WAIT`] for a last send, the panic
//! hook writes one small file (sent next run).

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::Receiver;
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::{ACTIVE_MS, ADAPTER, CLIENT, Ev, FOCUS_MS, HIST, NET_FAILED, SLOT_NAMES, SLOT_NET, SLOTS, WINDOW, category, device, hw, now_ms, on, record, scrub};

/// The spool's limit: past it the oldest go.
pub const SPOOL_MAX: u64 = 2 * 1024 * 1024;
pub const BATCH_EVENTS: usize = 200;
pub const BATCH_EVERY: Duration = Duration::from_secs(60);
const BEAT_EVERY: Duration = Duration::from_secs(300);
const TICK: Duration = Duration::from_secs(1);
const WATCH_EVERY: Duration = Duration::from_secs(5);
/// Closing waits this long for the last batch, at most.
pub const CLOSE_WAIT: Duration = Duration::from_millis(500);
/// Panic files one run writes (a panic Capishot's view catches can come again every frame).
const PANICS_PER_RUN: usize = 3;

static THREAD: OnceLock<std::thread::Thread> = OnceLock::new();
static CLOSING: AtomicBool = AtomicBool::new(false);
static CLOSED: (Mutex<bool>, Condvar) = (Mutex::new(false), Condvar::new());

fn dir() -> Option<PathBuf> {
    crate::platform::cache_dir().map(|d| d.join("telemetry"))
}

/// How the app was started.
fn how() -> &'static str {
    let mut how = "normal";
    for a in std::env::args().skip(1) {
        if a == "--background" {
            how = "autostart";
        } else if a.starts_with("capikoma://") {
            return "enlace";
        }
    }
    how
}

/// Telemetry started (once, from `main`): the recorder, the panic hook, the thread. Never fails the app.
pub fn start() {
    let k = super::kept();
    super::since_start_ms();
    let Some(rx) = super::install(!k.off) else { return };
    let first_run = k.install.is_empty();
    let install = if first_run { random_id() } else { k.install.clone() };
    if first_run {
        super::keep(&super::Kept { install: install.clone(), ..k.clone() });
    }
    install_panic_hook();
    capikoma_core::state::on_task(|t| {
        let mut e = Ev::new("task").id("kind", t.kind).n("secs", t.secs).s("device", device(t.device, false)).s(
            "result",
            if t.cancelled {
                "cancelled"
            } else if t.error.is_some() {
                "failed"
            } else {
                "ok"
            },
        );
        if let Some(w) = t.error.filter(|_| !t.cancelled) {
            e = e.s("cat", category(w));
        }
        if t.kind == "upscale" {
            e = e.id("model", &t.note.model).n("scale", t.note.scale as f64).n("tiles", t.note.tiles as f64).b("fell_back", t.note.fell_back);
        }
        if t.size.0 > 0 {
            e = e.n("w", t.size.0 as f64).n("h", t.size.1 as f64);
        }
        if t.items > 0 {
            e = e.n("n", t.items as f64);
        }
        record(e);
    });
    let started = std::thread::Builder::new().name("telemetry".into()).spawn(move || {
        lower_priority();
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(rx, install, first_run)));
        done();
    });
    if let Ok(h) = started {
        let _ = THREAD.set(h.thread().clone());
    }
}

/// Look at the switch now, not at the next tick.
pub fn wake() {
    if let Some(t) = THREAD.get() {
        t.unpark();
    }
}

fn done() {
    if let Ok(mut d) = CLOSED.0.lock() {
        *d = true;
    }
    CLOSED.1.notify_all();
}

/// While this lives the app is closing: its drop waits for the last batch, [`CLOSE_WAIT`] at most from now.
#[must_use]
pub struct Closing(Option<Instant>);

pub fn closing() -> Closing {
    if !on() || THREAD.get().is_none() {
        return Closing(None);
    }
    super::watch::end();
    CLOSING.store(true, Relaxed);
    wake();
    Closing(Some(Instant::now()))
}

impl Drop for Closing {
    fn drop(&mut self) {
        let Some(from) = self.0 else { return };
        let Ok(mut d) = CLOSED.0.lock() else { return };
        while !*d {
            let Some(left) = CLOSE_WAIT.checked_sub(from.elapsed()).filter(|l| !l.is_zero()) else { return };
            match CLOSED.1.wait_timeout(d, left) {
                Ok((g, _)) => d = g,
                Err(_) => return,
            }
        }
    }
}

fn run(rx: Receiver<Ev>, install: String, first_run: bool) {
    let session = random_id();
    let spool = dir().map(|d| Spool::new(d.join("spool"), SPOOL_MAX));
    let opened = Instant::now();
    let mut batch: Vec<Value> = vec![];
    let mut told_open = false;
    let (mut last_batch, mut last_beat, mut last_watch) = (Instant::now(), Instant::now(), Instant::now());
    let mut retry_at: Option<Instant> = None;
    let mut backoff = BATCH_EVERY;
    let mut pc_told = false;
    let mut watcher = Watchers::default();
    loop {
        std::thread::park_timeout(if on() { TICK } else { Duration::from_secs(30) });
        let closing = CLOSING.load(Relaxed);
        if !on() {
            // off: nothing kept, nothing sent
            while rx.try_recv().is_ok() {}
            batch.clear();
            for s in 0..SLOTS {
                HIST.take(s);
            }
            told_open = false;
            pc_told = false;
            if let Some(d) = dir() {
                let _ = std::fs::remove_dir_all(d);
            }
            if closing {
                return;
            }
            continue;
        }
        if !told_open {
            told_open = true;
            batch.push(stamp(json!({"k": "session_open", "how": how(), "first_run": first_run})));
            batch.extend(old_panics());
        }
        while let Ok(e) = rx.try_recv() {
            batch.push(e.json());
        }
        // the PC: read here, once the window told what draws (a moment after it opens, at most)
        if !pc_told && (ADAPTER.get().is_some() || opened.elapsed() > Duration::from_secs(10)) {
            pc_told = true;
            batch.push(stamp(pc_facts()));
        }
        if last_watch.elapsed() >= WATCH_EVERY {
            last_watch = Instant::now();
            watcher.look(&mut batch);
        }
        let beat = last_beat.elapsed() >= BEAT_EVERY;
        if beat || closing {
            last_beat = Instant::now();
            histograms(&mut batch);
            batch.push(stamp(session_numbers(if closing { "session_close" } else { "session_beat" }, opened)));
        }
        if !batch.is_empty() && (batch.len() >= BATCH_EVENTS || last_batch.elapsed() >= BATCH_EVERY || closing) {
            last_batch = Instant::now();
            if let Some(s) = &spool {
                while !batch.is_empty() {
                    let part: Vec<Value> = batch.drain(..batch.len().min(500)).collect();
                    if let Some(gz) = envelope(&install, &session, &part) {
                        s.put(&gz);
                    }
                }
            } else {
                batch.clear();
            }
            retry_at = None;
        }
        if retry_at.is_none_or(|t| Instant::now() >= t)
            && let Some(s) = &spool
        {
            match send_spool(s) {
                Sent::All | Sent::NoOneToSendAs => {
                    backoff = BATCH_EVERY;
                    retry_at = Some(Instant::now() + BATCH_EVERY);
                }
                Sent::Later => {
                    retry_at = Some(Instant::now() + backoff);
                    backoff = (backoff * 2).min(Duration::from_secs(900));
                }
            }
        }
        if closing {
            return;
        }
    }
}

fn stamp(mut v: Value) -> Value {
    v["t"] = now_ms().into();
    let a = super::account();
    if a != 0 {
        v["a"] = a.into();
    }
    v
}

fn session_numbers(k: &str, opened: Instant) -> Value {
    let win = WINDOW.load(Relaxed);
    json!({
        "k": k,
        "secs": opened.elapsed().as_secs(),
        "focus": FOCUS_MS.load(Relaxed) / 1000,
        "active": ACTIVE_MS.load(Relaxed) / 1000,
        "rss_mb": hw::process_mb(),
        "win_w": win >> 32,
        "win_h": win & 0xffff_ffff,
        "dropped": super::recorder().map_or(0, super::Recorder::dropped),
    })
}

/// The frame histograms and the server's answers since the last time.
fn histograms(out: &mut Vec<Value>) {
    for (slot, name) in SLOT_NAMES.iter().enumerate() {
        let Some((hist, n)) = HIST.take(slot) else { continue };
        if slot == SLOT_NET {
            out.push(stamp(json!({"k": "net", "hist": hist, "n": n, "failed": NET_FAILED.swap(0, Relaxed)})));
        } else {
            out.push(stamp(json!({"k": "frames", "screen": name, "hist": hist, "frames": n})));
        }
    }
}

fn pc_facts() -> Value {
    let f = hw::read(crate::worker::models_dir().as_deref());
    let a = ADAPTER.get().cloned().unwrap_or_default();
    json!({
        "k": "pc",
        "os": f.os,
        "lang": f.lang,
        "arch": std::env::consts::ARCH,
        "cpu": f.cpu,
        "cores": f.cores,
        "ram_mb": f.ram_mb,
        "gpu": hw::text(&a.name),
        "gpu_type": a.kind,
        "backend": a.backend,
        "driver": f.driver.clone().filter(|d| !d.is_empty()).unwrap_or_else(|| hw::text(&a.driver)),
        "vram_mb": f.vram_for(&a.name),
        "directml": crate::platform::directml(),
        "monitors": f.monitors,
        "disk_mb": f.disk_mb,
        "battery": f.battery,
    })
}

/// A batch as it goes: its install, session and version, compressed.
pub fn envelope(install: &str, session: &str, events: &[Value]) -> Option<Vec<u8>> {
    let body = serde_json::to_vec(
        &json!({"install": install, "session": session, "app": crate::version(), "channel": crate::update::channel_now().wire(), "events": events}),
    )
    .ok()?;
    let mut gz = flate2::write::GzEncoder::new(Vec::with_capacity(body.len() / 4), flate2::Compression::default());
    gz.write_all(&body).ok()?;
    gz.finish().ok()
}

// ---- the spool

/// Batches waiting on disk, one file each, the oldest going past the limit.
pub struct Spool {
    dir: PathBuf,
    max: u64,
    n: std::sync::atomic::AtomicU64,
}

impl Spool {
    pub fn new(dir: PathBuf, max: u64) -> Spool {
        Spool { dir, max, n: Default::default() }
    }

    pub fn files(&self) -> Vec<(PathBuf, u64)> {
        let Ok(rd) = std::fs::read_dir(&self.dir) else { return vec![] };
        let mut v: Vec<(PathBuf, u64)> =
            rd.flatten().filter(|e| e.path().extension().is_some_and(|x| x == "gz")).filter_map(|e| Some((e.path(), e.metadata().ok()?.len()))).collect();
        v.sort();
        v
    }

    pub fn put(&self, gz: &[u8]) {
        if gz.len() as u64 > self.max || std::fs::create_dir_all(&self.dir).is_err() {
            return;
        }
        let name = format!("{:013}-{:06}.gz", now_ms(), self.n.fetch_add(1, Relaxed));
        let f = self.dir.join(&name);
        let tmp = f.with_extension("part");
        if std::fs::write(&tmp, gz).and_then(|()| std::fs::rename(&tmp, &f)).is_err() {
            let _ = std::fs::remove_file(&tmp);
            return;
        }
        let files = self.files();
        let mut total: u64 = files.iter().map(|(_, n)| n).sum();
        for (p, n) in files {
            if total <= self.max {
                break;
            }
            let _ = std::fs::remove_file(p);
            total -= n;
        }
    }

    pub fn bytes(&self) -> u64 {
        self.files().iter().map(|(_, n)| n).sum()
    }
}

/// What a send said.
#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Outcome {
    /// Taken (or refused for what it is: it would never go).
    Gone,
    /// For later: no connection, the server busy or the session gone.
    Keep,
}

/// The spool sent, oldest first, while the server takes them. -> whether all went.
pub fn drain(spool: &Spool, mut send: impl FnMut(&[u8]) -> Outcome) -> bool {
    for (p, _) in spool.files() {
        let Ok(b) = std::fs::read(&p) else {
            let _ = std::fs::remove_file(&p);
            continue;
        };
        match send(&b) {
            Outcome::Gone => {
                let _ = std::fs::remove_file(&p);
            }
            Outcome::Keep => return false,
        }
    }
    true
}

enum Sent {
    All,
    NoOneToSendAs,
    Later,
}

/// As whom this PC sends: the session, else the worker's token.
fn credentials() -> Option<(&'static str, String)> {
    if let Some(c) = CLIENT.get().and_then(crate::api::Client::session) {
        return Some(("cookie", c));
    }
    let token = crate::worker::machine().map(|_| capikoma_core::state::get().control().settings.token.clone()).filter(|t| !t.trim().is_empty())?;
    Some(("authorization", format!("Bearer {}", token.trim())))
}

fn send_spool(spool: &Spool) -> Sent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    let Some(client) = CLIENT.get() else { return Sent::NoOneToSendAs };
    if spool.files().is_empty() {
        return Sent::All;
    }
    let Some((header, value)) = credentials() else { return Sent::NoOneToSendAs };
    let agent = AGENT.get_or_init(|| ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(3)).timeout(Duration::from_secs(8)).build());
    let url = client.url("api/telemetry", &[]);
    let ok = drain(spool, |gz| {
        let r = agent.post(&url).set("content-type", "application/json").set("content-encoding", "gzip").set(header, &value).send_bytes(gz);
        match r {
            Ok(_) => Outcome::Gone,
            // (refused for what it is: sent again it would be refused again)
            Err(ureq::Error::Status(400 | 413, _)) => Outcome::Gone,
            Err(_) => Outcome::Keep,
        }
    });
    if ok { Sent::All } else { Sent::Later }
}

// ---- what is looked at from here, not from a frame: the worker's state and the models' download

#[derive(Default)]
struct Watchers {
    worker: Option<(&'static str, bool)>,
    models: Option<Instant>,
    models_start: u64,
}

impl Watchers {
    fn look(&mut self, out: &mut Vec<Value>) {
        if let Some(m) = crate::worker::machine() {
            let h = m.here();
            let now = (
                match h.scope {
                    crate::worker::Scope::All => "todo",
                    crate::worker::Scope::Capibara => "capibara",
                    crate::worker::Scope::Scan => "scan",
                    crate::worker::Scope::Mine => "yo",
                    crate::worker::Scope::Off => "off",
                },
                h.paused,
            );
            if self.worker != Some(now) {
                self.worker = Some(now);
                out.push(stamp(json!({"k": "worker", "scope": now.0, "paused": now.1, "on": now.0 != "off"})));
            }
        }
        use capikoma_core::models::{Have, store};
        let s = store().snapshot();
        match (s.busy(), self.models) {
            (true, None) => {
                self.models = Some(Instant::now());
                self.models_start = s.done_bytes();
            }
            (false, Some(at)) => {
                self.models = None;
                let secs = at.elapsed().as_secs_f64();
                let bytes = s.done_bytes().saturating_sub(self.models_start);
                let failed: Vec<&str> = s.have.iter().filter_map(|h| if let Have::Failed { why, .. } = h { Some(category(why)) } else { None }).collect();
                let mut e = json!({"k": "model", "secs": secs, "bytes": bytes, "mbps": bytes as f64 / 1e6 / secs.max(0.001), "failed": failed.len()});
                if let Some(c) = failed.first() {
                    e["cat"] = (*c).into();
                }
                out.push(stamp(e));
            }
            _ => {}
        }
    }
}

// ---- panics: one small file, sent next run

fn panics_dir() -> Option<PathBuf> {
    dir().map(|d| d.join("panics"))
}

/// The window couldn't start (no graphics device, a backend that failed): kept like a panic, sent by the next start
/// that works, with the backend that was tried.
pub fn start_failed(why: &str, backend: &str) {
    if !on() {
        return;
    }
    let rec = json!({"k": "panic", "t": now_ms(), "where": super::id(&format!("start:{backend}")), "msg": scrub(why), "bt": ""});
    if let Some(d) = panics_dir()
        && std::fs::create_dir_all(&d).is_ok()
    {
        let _ = std::fs::write(d.join(format!("{}-{}.json", now_ms(), std::process::id())), rec.to_string());
    }
}

/// A panic as it is kept: where (the file's name and line), its message and backtrace without paths.
pub fn panic_record(file: &str, line: u32, msg: &str, backtrace: &str) -> Value {
    let name = file.rsplit(['/', '\\']).next().unwrap_or(file);
    json!({"k": "panic", "t": now_ms(), "where": super::id(&format!("{name}:{line}")), "msg": scrub(msg), "bt": strip_backtrace(backtrace)})
}

/// A backtrace's frames: names kept, `at <path>:<line>` reduced to the file's name, 40 frames at most.
pub fn strip_backtrace(bt: &str) -> String {
    let mut out = vec![];
    for l in bt.lines().take(80) {
        let t = l.trim();
        if let Some(at) = t.strip_prefix("at ") {
            let name = at.rsplit(['/', '\\']).next().unwrap_or(at);
            out.push(format!("  at {name}"));
        } else if !t.contains(['/', '\\', '@', '"']) {
            out.push(t.to_string());
        }
    }
    out.join("\n").chars().take(3000).collect()
}

fn install_panic_hook() {
    if on()
        && let Some(d) = panics_dir()
    {
        let _ = OOM_DIR.set(d);
    }
    static WRITTEN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        before(info);
        let said = info.payload().downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| info.payload().downcast_ref::<String>().cloned()).unwrap_or_default();
        crate::textsearch::panicked(&said);
        if !on() || WRITTEN.fetch_add(1, Relaxed) >= PANICS_PER_RUN {
            return;
        }
        let msg = info.payload().downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| info.payload().downcast_ref::<String>().cloned()).unwrap_or_default();
        let (file, line) = info.location().map_or(("?", 0), |l| (l.file(), l.line()));
        let bt = std::backtrace::Backtrace::force_capture().to_string();
        let rec = panic_record(file, line, &msg, &bt);
        if let Some(d) = panics_dir()
            && std::fs::create_dir_all(&d).is_ok()
        {
            let _ = std::fs::write(d.join(format!("{}-{}.json", now_ms(), std::process::id())), rec.to_string());
        }
    }));
}

/// Where a failed allocation is written (set at start: when memory runs out, finding it may not be possible).
static OOM_DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// An allocation that failed (Rust aborts the process right after, with no panic): its size, the process's memory and
/// where it was asked from, kept like a panic and sent by the next start. Best effort: with memory gone it may not get
/// written; a single huge request (the usual case) leaves room for it. Called by main's allocator, once.
pub fn oom(size: usize) {
    let Some(d) = OOM_DIR.get() else { return };
    let bt = std::backtrace::Backtrace::force_capture().to_string();
    let msg = format!("memory allocation of {size} bytes failed ({} MB in use)", hw::process_mb());
    let mut rec = panic_record("oom", 0, &msg, &bt);
    rec["where"] = json!(super::id("oom"));
    let _ = std::fs::create_dir_all(d);
    let _ = std::fs::write(d.join(format!("{}-{}.json", now_ms(), std::process::id())), rec.to_string());
}

/// The panics of past runs, their files gone.
fn old_panics() -> Vec<Value> {
    let Some(d) = panics_dir() else { return vec![] };
    read_panics(&d)
}

pub fn read_panics(d: &Path) -> Vec<Value> {
    let Ok(rd) = std::fs::read_dir(d) else { return vec![] };
    let mut out = vec![];
    for e in rd.flatten().take(20) {
        if let Some(v) = std::fs::read(e.path()).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()) {
            out.push(v);
        }
        let _ = std::fs::remove_file(e.path());
    }
    out
}

/// 16 hex digits nobody else has: from the OS's random seed of std's hasher.
fn random_id() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u64(now_ms());
    h.write_u32(std::process::id());
    format!("{:016x}", h.finish())
}

#[cfg(windows)]
fn lower_priority() {
    use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_LOWEST};
    // SAFETY: the pseudo-handle of this thread, always valid.
    unsafe {
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_LOWEST);
    }
}

#[cfg(not(windows))]
fn lower_priority() {}
