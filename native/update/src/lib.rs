//! Capikoma's updates, native: looks for a newer version right at start, every 5 min and when asked
//! ([`Updater::check_now`]); a new one is downloaded and its signature checked quietly, then [`Updater::install`] runs
//! its installer in update mode and the app closes (the installer starts the new one). Anything that fails leaves the
//! running app as it is and [`State::Failed`] says why.
//!
//! ```ignore
//! let up = capikoma_update::Updater::start(capikoma_update::Config::capikoma(env!("CARGO_PKG_VERSION"), move || ctx.request_repaint()));
//! match up.state() { State::Ready { version, .. } => /* "Actualizar a {version}" -> up.install() */, _ => {} }
//! ```

pub mod manifest;
pub mod signature;
pub mod state;

pub use manifest::{Channel, Manifest, Release};
pub use state::State;

use state::{Event, Machine};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

/// Where every installed Capikoma (native) asks for the latest version.
pub const MANIFEST_URL: &str = "https://r2.capichan.com/capikoma/native/latest.json";
/// Where a PC on the Experimental channel also asks ([`manifest::pick`]).
pub const EXPERIMENTAL_URL: &str = "https://r2.capichan.com/capikoma/native/experimental.json";

/// Hands the downloaded, verified installer over; on success the process ends (it never returns Ok in the app).
pub type Restart = Arc<dyn Fn(&Path) -> Result<(), String> + Send + Sync>;

#[derive(Clone)]
pub struct Config {
    pub manifest_url: String,
    pub experimental_url: String,
    /// The channel at start ([`Updater::set_channel`] later).
    pub channel: Channel,
    pub current_version: String,
    pub public_key: String,
    pub platform: String,
    pub first_check: Duration,
    pub every: Duration,
    pub download_dir: PathBuf,
    /// Called after every change of state (the UI repaints).
    pub on_change: Arc<dyn Fn() + Send + Sync>,
    pub restart: Restart,
    /// What the installed files beside the app are (`bundle.txt` beside capikoma.exe, the installer writes it): a
    /// release of the app alone for the same bundle is taken the fast way. None: always the installer.
    pub bundle: Option<String>,
}

impl Config {
    pub fn capikoma(current_version: &str, on_change: impl Fn() + Send + Sync + 'static) -> Self {
        Config {
            manifest_url: MANIFEST_URL.into(),
            experimental_url: EXPERIMENTAL_URL.into(),
            channel: Channel::Stable,
            current_version: current_version.into(),
            public_key: signature::PUBLIC_KEY.into(),
            platform: manifest::platform_key(),
            first_check: Duration::ZERO,
            every: Duration::from_secs(5 * 60),
            download_dir: std::env::temp_dir().join("capikoma-update"),
            on_change: Arc::new(on_change),
            restart: Arc::new(run_installer),
            bundle: installed_bundle(),
        }
    }
}

enum Cmd {
    Check,
    Install,
}

struct Inner {
    cfg: Config,
    m: Mutex<Machine>,
    /// The verified installer of the release in `m`.
    file: Mutex<Option<PathBuf>>,
    install_when_ready: AtomicBool,
    /// When the last check ended.
    last: Mutex<Option<std::time::SystemTime>>,
    channel: Mutex<Channel>,
    /// The version the stable manifest said last.
    stable: Mutex<Option<String>>,
}

#[derive(Clone)]
pub struct Updater {
    inner: Arc<Inner>,
    tx: mpsc::Sender<Cmd>,
}

impl Updater {
    /// Starts the checks on their own thread.
    pub fn start(cfg: Config) -> Self {
        remove_replaced_exe();
        let (tx, rx) = mpsc::channel();
        let channel = cfg.channel;
        let inner = Arc::new(Inner {
            cfg,
            channel: Mutex::new(channel),
            stable: Mutex::new(None),
            m: Mutex::new(Machine::default()),
            file: Mutex::new(None),
            install_when_ready: AtomicBool::new(false),
            last: Mutex::new(None),
        });
        let worker = inner.clone();
        std::thread::Builder::new().name("capikoma-update".into()).spawn(move || worker.run(rx)).expect("update thread");
        Updater { inner, tx }
    }

    pub fn state(&self) -> State {
        self.inner.m.lock().unwrap().state.clone()
    }

    /// Looks now (the person asked: Checking shows, a failure says why).
    pub fn check_now(&self) {
        let _ = self.tx.send(Cmd::Check);
    }

    /// The person changed channel: it counts from now, and it looks at once (a version ready from the other channel that
    /// this one doesn't offer is forgotten; the running one stays, nobody goes back).
    pub fn set_channel(&self, channel: Channel) {
        let mut now = self.inner.channel.lock().unwrap();
        if *now != channel {
            *now = channel;
            let _ = self.tx.send(Cmd::Check);
        }
    }

    pub fn channel(&self) -> Channel {
        *self.inner.channel.lock().unwrap()
    }

    /// What Stable says now, when it was read: an app back on Stable ahead of it waits for it.
    pub fn stable_version(&self) -> Option<String> {
        self.inner.stable.lock().unwrap().clone()
    }

    /// Installs the ready version and restarts; one found but not downloaded yet installs as soon as it is.
    pub fn install(&self) {
        let _ = self.tx.send(Cmd::Install);
    }

    /// When the last check (on the timer or asked) ended, whatever it found; None before the first.
    pub fn last_check(&self) -> Option<std::time::SystemTime> {
        *self.inner.last.lock().unwrap()
    }

    /// The app is closing: runs the ready version's installer in update mode without starting Capikoma again, on
    /// this thread (the app exits right after). False when nothing is ready or the installer didn't start.
    pub fn install_on_quit(&self) -> bool {
        if !matches!(self.state(), State::Ready { .. }) {
            return false;
        }
        let Some(path) = self.inner.file.lock().unwrap().clone() else { return false };
        match run_installer_on_quit(&path) {
            Ok(()) => true,
            Err(why) => {
                log::warn!("actualizaciones: {why}");
                false
            }
        }
    }
}

impl Inner {
    fn apply(&self, e: Event) {
        self.m.lock().unwrap().apply(e);
        (self.cfg.on_change)();
    }

    fn run(&self, rx: mpsc::Receiver<Cmd>) {
        let mut next = Instant::now() + self.cfg.first_check;
        loop {
            match rx.recv_timeout(next.saturating_duration_since(Instant::now())) {
                Ok(Cmd::Check) => self.check(true),
                Ok(Cmd::Install) => self.install(),
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    self.check(false);
                    next = Instant::now() + self.cfg.every;
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    fn check(&self, asked: bool) {
        if self.m.lock().unwrap().busy() {
            return;
        }
        self.apply(Event::CheckStarted { asked });
        let read = |url: &str| fetch_text(url).and_then(|t| Manifest::parse(&t));
        let channel = *self.channel.lock().unwrap();
        let stable = read(&self.cfg.manifest_url);
        if let Ok(m) = &stable {
            *self.stable.lock().unwrap() = Some(m.version.clone());
        }
        let experimental = (channel == Channel::Experimental).then(|| read(&self.cfg.experimental_url));
        if let Some(Err(why)) = &experimental {
            log::info!("actualizaciones: el canal experimental no respondió ({why})");
        }
        let found = manifest::pick(channel, &stable, experimental.as_ref(), &self.cfg.current_version, &self.cfg.platform);
        *self.last.lock().unwrap() = Some(std::time::SystemTime::now());
        match found {
            Ok(Some(r)) => {
                let have =
                    self.file.lock().unwrap().is_some() && matches!(self.m.lock().unwrap().state, State::Ready { ref version, .. } if *version == r.version);
                self.apply(Event::Found(r));
                if !have {
                    self.download();
                }
            }
            Ok(None) => {
                *self.file.lock().unwrap() = None;
                self.apply(Event::UpToDate);
            }
            Err(why) => {
                log::warn!("actualizaciones: {why}");
                self.apply(Event::CheckFailed { why, asked });
            }
        }
    }

    fn download(&self) {
        let Some(r) = self.m.lock().unwrap().release.clone() else { return };
        *self.file.lock().unwrap() = None;
        self.apply(Event::DownloadStarted);
        match self.fetch_verified(&r) {
            Ok(path) => {
                *self.file.lock().unwrap() = Some(path);
                self.apply(Event::Downloaded);
                if self.install_when_ready.swap(false, Ordering::SeqCst) {
                    self.install();
                }
            }
            Err(why) => {
                log::warn!("actualizaciones: {why}");
                self.install_when_ready.store(false, Ordering::SeqCst);
                self.apply(Event::DownloadFailed(why));
            }
        }
    }

    fn fetch_verified(&self, r: &Release) -> Result<PathBuf, String> {
        // (the app alone when this install has the files it needs beside it: seconds, no installer)
        if let Some(a) = r.app.as_ref().filter(|a| self.cfg.bundle.as_deref() == Some(a.bundle.as_str())) {
            return self.fetch_app(r, a);
        }
        if r.url.is_empty() {
            return Err(format!("la versión {} todavía no tiene instalador para esta PC: vuelve a buscar en unos minutos", r.version));
        }
        let mut last = u8::MAX;
        let data = fetch_bytes(&r.url, |pct| {
            if pct != last {
                last = pct;
                self.apply(Event::Progress(pct));
            }
        })?;
        signature::verify(&data, &r.signature, &self.cfg.public_key, &r.version)?;
        let dir = &self.cfg.download_dir;
        let _ = std::fs::remove_dir_all(dir);
        std::fs::create_dir_all(dir).map_err(|e| format!("no pude crear {} ({e})", dir.display()))?;
        let name = r.url.rsplit('/').next().filter(|n| !n.is_empty() && !n.contains(['\\', ':'])).unwrap_or("Capikoma-setup.exe");
        let path = dir.join(name);
        std::fs::write(&path, &data).map_err(|e| format!("no pude guardar {} ({e})", path.display()))?;
        Ok(path)
    }

    /// A release's capikoma.exe alone: downloaded, its signature checked, decoded, saved as `capikoma.exe` in the
    /// download folder (what `run_installer` swaps in instead of running an installer).
    fn fetch_app(&self, r: &Release, a: &manifest::AppOnly) -> Result<PathBuf, String> {
        let mut last = u8::MAX;
        let data = fetch_bytes(&a.url, |pct| {
            if pct != last {
                last = pct;
                self.apply(Event::Progress(pct));
            }
        })?;
        signature::verify(&data, &a.signature, &self.cfg.public_key, &r.version)?;
        let exe = unzstd(&data)?;
        let dir = &self.cfg.download_dir;
        let _ = std::fs::remove_dir_all(dir);
        std::fs::create_dir_all(dir).map_err(|e| format!("no pude crear {} ({e})", dir.display()))?;
        let path = dir.join(APP_EXE);
        std::fs::write(&path, &exe).map_err(|e| format!("no pude guardar {} ({e})", path.display()))?;
        Ok(path)
    }

    fn install(&self) {
        let state = self.m.lock().unwrap().state.clone();
        match state {
            State::Ready { .. } => {}
            State::Available { .. } | State::Failed { .. } if self.m.lock().unwrap().release.is_some() => {
                self.install_when_ready.store(true, Ordering::SeqCst);
                return self.download();
            }
            _ => return,
        }
        let Some(path) = self.file.lock().unwrap().clone() else { return };
        self.apply(Event::InstallStarted);
        if let Err(why) = (self.cfg.restart)(&path) {
            log::warn!("actualizaciones: {why}");
            *self.file.lock().unwrap() = None;
            self.apply(Event::InstallFailed(why));
        }
    }
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_body(Some(Duration::from_secs(600)))
        .user_agent(concat!("capikoma-update/", env!("CARGO_PKG_VERSION")))
        .build()
        .into()
}

fn fetch_text(url: &str) -> Result<String, String> {
    let mut resp = agent().get(url).call().map_err(|e| why_http(url, e))?;
    resp.body_mut().read_to_string().map_err(|e| why_http(url, e))
}

/// The whole file, telling the percentage as it comes.
fn fetch_bytes(url: &str, mut pct: impl FnMut(u8)) -> Result<Vec<u8>, String> {
    let mut resp = agent().get(url).call().map_err(|e| why_http(url, e))?;
    let total = resp.body().content_length().filter(|&n| n > 0);
    let mut reader = resp.body_mut().with_config().limit(2 << 30).reader();
    let mut data = Vec::with_capacity(total.unwrap_or(0).min(1 << 30) as usize);
    let mut buf = vec![0u8; 256 << 10];
    pct(0);
    loop {
        let n = reader.read(&mut buf).map_err(|e| format!("la descarga se cortó ({e})"))?;
        if n == 0 {
            break;
        }
        data.extend_from_slice(&buf[..n]);
        if let Some(t) = total {
            pct((data.len() as u64 * 100 / t).min(100) as u8);
        }
    }
    if total.is_some_and(|t| t != data.len() as u64) {
        return Err("la descarga llegó incompleta".into());
    }
    pct(100);
    Ok(data)
}

fn why_http(url: &str, e: ureq::Error) -> String {
    match e {
        ureq::Error::StatusCode(code) => format!("{url} respondió {code}"),
        e => format!("sin conexión con {} ({e})", url.split('/').nth(2).unwrap_or(url)),
    }
}

/// The installer in update mode (the flags Capikoma Desktop 2.0.x's Tauri updater passes too): progress only, the
/// Start menu entry kept, the app started again at the end. Then this process ends so the files are free.
/// The installer breaks away from the app's job (Capishot's sessions close with the app, the installer must not): a
/// process already in a job that forbids it starts the installer as a plain child.
#[cfg(windows)]
fn spawn_installer(setup: &Path, args: &[&str]) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
    let run = |flags: u32| std::process::Command::new(setup).args(args).creation_flags(flags).spawn();
    run(CREATE_BREAKAWAY_FROM_JOB).or_else(|_| run(0)).map(|_| ()).map_err(|e| format!("no se pudo abrir el instalador ({e})"))
}

#[cfg(windows)]
pub fn run_installer(setup: &Path) -> Result<(), String> {
    if is_app_alone(setup) {
        // (its path before the swap: after it, the running exe's own path is capikoma.exe.old)
        let me = std::env::current_exe().map_err(|e| format!("no sé dónde está Capikoma ({e})"))?;
        swap_app(setup)?;
        // (out of the app's job like the installer: started inside it, the new app was closed with this one and
        // «Reiniciar para actualizar» left nothing open)
        spawn_installer(&me, &[]).map_err(|_| "no se pudo volver a abrir Capikoma".to_string())?;
        std::process::exit(0);
    }
    spawn_installer(setup, &["/P", "/UPDATE", "/R"])?;
    std::process::exit(0);
}

/// The file a release of the app alone is saved as.
const APP_EXE: &str = "capikoma.exe";

/// A download that is the app alone (not an installer).
#[cfg_attr(not(windows), allow(dead_code))]
fn is_app_alone(path: &Path) -> bool {
    path.file_name().is_some_and(|n| n == APP_EXE)
}

/// The app alone put in place of the running one: Windows lets a running exe be renamed, not overwritten, so the
/// running one becomes capikoma.exe.old (gone at the next start, `remove_replaced_exe`) and the new one takes its name.
#[cfg(windows)]
fn swap_app(new: &Path) -> Result<(), String> {
    let me = std::env::current_exe().map_err(|e| format!("no sé dónde está Capikoma ({e})"))?;
    let old = me.with_extension("exe.old");
    let _ = std::fs::remove_file(&old);
    std::fs::rename(&me, &old).map_err(|e| format!("no pude apartar la versión que corre ({e})"))?;
    if let Err(e) = std::fs::copy(new, &me) {
        let _ = std::fs::rename(&old, &me);
        return Err(format!("no pude poner la versión nueva ({e})"));
    }
    Ok(())
}

/// zstd decoded (pure Rust).
fn unzstd(data: &[u8]) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let mut d = ruzstd::decoding::StreamingDecoder::new(data).map_err(|e| format!("la descarga no es un zstd ({e})"))?;
    let mut out = Vec::with_capacity(data.len() * 4);
    d.read_to_end(&mut out).map_err(|e| format!("no se pudo descomprimir la versión nueva ({e})"))?;
    Ok(out)
}

/// `bundle.txt` beside the running app, what its installer wrote (none: an install older than the app-alone way).
pub fn installed_bundle() -> Option<String> {
    let me = std::env::current_exe().ok()?;
    std::fs::read_to_string(me.with_file_name("bundle.txt")).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

#[cfg(not(windows))]
pub fn run_installer(_setup: &Path) -> Result<(), String> {
    Err("en este sistema Capikoma aún no se actualiza solo: descarga la versión nueva de capichan.com/capikoma".into())
}

/// The installer in update mode without /R: the app is closing and stays closed (the person chose to update on quit).
#[cfg(windows)]
fn run_installer_on_quit(setup: &Path) -> Result<(), String> {
    if is_app_alone(setup) {
        return swap_app(setup);
    }
    spawn_installer(setup, &["/P", "/UPDATE"])
}

#[cfg(not(windows))]
fn run_installer_on_quit(setup: &Path) -> Result<(), String> {
    run_installer(setup)
}

/// The installer can't overwrite a file in use, so it renames it to <name>.old (the app, Capishot's command line, the
/// DirectML DLLs beside them); gone at the next start.
fn remove_replaced_exe() {
    #[cfg(windows)]
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::fs::remove_file(exe.with_extension("exe.old"));
        if let Some(dir) = exe.parent() {
            for f in ["capishot-cli.exe.old", "onnxruntime.dll.old", "DirectML.dll.old"] {
                let _ = std::fs::remove_file(dir.join(f));
            }
        }
    }
}

#[cfg(test)]
mod app_alone_tests {
    use super::*;

    #[test]
    fn the_app_alone_comes_back_whole_from_zstd() {
        let exe: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
        let packed = ruzstd::encoding::compress_to_vec(&exe[..], ruzstd::encoding::CompressionLevel::Fastest);
        assert!(packed.len() < exe.len());
        assert_eq!(unzstd(&packed).unwrap(), exe);
        assert!(unzstd(b"not zstd").is_err());
        assert!(is_app_alone(Path::new("/tmp/x/capikoma.exe")) && !is_app_alone(Path::new("/tmp/x/Capikoma_3.76.0_x64-setup.exe")));
    }
}
