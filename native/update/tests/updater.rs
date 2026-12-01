//! The updater against a local HTTP server: a newer version is downloaded, verified and handed to the installer; a
//! tampered one fails and says why; nothing newer leaves it at None.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use capikoma_update::{Channel, Config, State, Updater};
use std::io::{BufRead, BufReader, Cursor, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

struct Keys {
    pk: String,
    sk: minisign::SecretKey,
}

fn keys() -> Keys {
    let kp = minisign::KeyPair::generate_unencrypted_keypair().unwrap();
    Keys { pk: STANDARD.encode(kp.pk.to_box().unwrap().to_string()), sk: kp.sk }
}

impl Keys {
    fn sign(&self, data: &[u8], version: &str) -> String {
        let trusted = format!("timestamp:1762272000\tfile:Capikoma_{version}_x64-setup.exe\tversion:{version}");
        STANDARD.encode(minisign::sign(None, &self.sk, Cursor::new(data), Some(&trusted), None).unwrap().to_string())
    }
}

fn manifest(base: &str, version: &str, sig: &str) -> Vec<u8> {
    serde_json::json!({"version": version, "notes": "Bienvenida nativa", "pub_date": "2026-11-04T18:00:00Z",
        "platforms": {"test-os": {"url": format!("{base}/{version}/Capikoma_{version}_x64-setup.exe"), "signature": sig}}})
    .to_string()
    .into_bytes()
}

fn config(base: &str, pk: &str, dir: &str, ran: Arc<Mutex<Option<PathBuf>>>) -> Config {
    let mut c = Config::capikoma("2.0.2", || {});
    c.manifest_url = format!("{base}/latest.json");
    c.public_key = pk.into();
    c.platform = "test-os".into();
    c.first_check = Duration::from_millis(50);
    c.download_dir = std::env::temp_dir().join(format!("capikoma-update-test-{dir}-{}", std::process::id()));
    c.restart = Arc::new(move |p| {
        *ran.lock().unwrap() = Some(p.to_path_buf());
        Err("prueba: no se reinicia".into())
    });
    c
}

fn wait(up: &Updater, what: &str, f: impl Fn(&State) -> bool) -> State {
    let t = Instant::now();
    loop {
        let s = up.state();
        if f(&s) {
            return s;
        }
        assert!(t.elapsed() < Duration::from_secs(10), "{what}: still {s:?}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn newer_version_is_downloaded_verified_and_installed_on_click() {
    let k = keys();
    let setup = b"MZ capikoma 3.0.0 setup".repeat(50_000);
    let srv =
        serve_with(|base| vec![("/latest.json", manifest(base, "3.0.0", &k.sign(&setup, "3.0.0"))), ("/3.0.0/Capikoma_3.0.0_x64-setup.exe", setup.clone())]);
    let ran = Arc::new(Mutex::new(None));
    let up = Updater::start(config(&srv, &k.pk, "good", ran.clone()));
    let s = wait(&up, "ready", |s| matches!(s, State::Ready { .. }));
    assert_eq!(s, State::Ready { version: "3.0.0".into(), notes: "Bienvenida nativa".into() });
    assert!(up.last_check().is_some(), "the check's time kept");
    // (installing on quit runs the setup only on Windows; elsewhere it says no and leaves the ready version)
    assert_eq!(up.install_on_quit(), cfg!(windows));
    assert!(matches!(up.state(), State::Ready { .. }));
    up.install();
    let s = wait(&up, "installer run", |s| matches!(s, State::Failed { .. }));
    assert_eq!(s, State::Failed { why: "No pude instalar la actualización: prueba: no se reinicia".into() });
    let path = ran.lock().unwrap().clone().expect("installer handed over");
    assert_eq!(path.file_name().unwrap(), "Capikoma_3.0.0_x64-setup.exe");
    assert_eq!(std::fs::read(&path).unwrap(), setup);
    // after a failed install, install() downloads again and retries
    *ran.lock().unwrap() = None;
    up.install();
    wait(&up, "second try", |_| ran.lock().unwrap().is_some());
}

#[test]
fn tampered_download_fails_and_says_why() {
    let k = keys();
    let setup = b"MZ capikoma 3.0.0 setup".to_vec();
    let mut evil = setup.clone();
    evil[3] ^= 1;
    let srv =
        serve_with(|base| vec![("/latest.json", manifest(base, "3.0.0", &k.sign(&setup, "3.0.0"))), ("/3.0.0/Capikoma_3.0.0_x64-setup.exe", evil.clone())]);
    let ran = Arc::new(Mutex::new(None));
    let up = Updater::start(config(&srv, &k.pk, "evil", ran.clone()));
    let s = wait(&up, "failed", |s| matches!(s, State::Failed { .. }));
    assert_eq!(s, State::Failed { why: "No pude descargar la actualización: la firma no corresponde al archivo descargado".into() });
    up.install();
    std::thread::sleep(Duration::from_millis(300));
    assert!(ran.lock().unwrap().is_none(), "a bad file never reaches the installer");
}

// scripts/native-rollback.sh: what a manifest pointing back really does.
#[test]
fn a_rollback_never_moves_an_app_back_and_forgets_the_version_it_had_ready() {
    let k = keys();
    let bad = b"MZ capikoma 3.25.0 setup".to_vec();
    let good = b"MZ capikoma 3.24.0 setup".to_vec();
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    let published = |version: &str, setup: &[u8]| {
        vec![("/latest.json", manifest(&base, version, &k.sign(setup, version))), ("/3.25.0/Capikoma_3.25.0_x64-setup.exe", bad.clone())]
    };
    let files = Arc::new(Mutex::new(published("3.25.0", &bad)));
    let serving = files.clone();
    std::thread::spawn(move || {
        for s in l.incoming() {
            let Ok(s) = s else { continue };
            let now = serving.lock().unwrap().clone();
            answer(s, &now);
        }
    });

    // on the good version, with the bad one downloaded and ready
    let ran = Arc::new(Mutex::new(None));
    let mut c = config(&base, &k.pk, "below", ran.clone());
    c.current_version = "3.24.0".into();
    let below = Updater::start(c);
    wait(&below, "the bad one ready", |s| matches!(s, State::Ready { .. }));
    // already on the bad version
    let mut c = config(&base, &k.pk, "on-bad", ran.clone());
    c.current_version = "3.25.0".into();
    let on_bad = Updater::start(c);
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(on_bad.state(), State::None, "on it: nothing to do");

    *files.lock().unwrap() = published("3.24.0", &good);
    // the ready one can still be installed until the next look (30 min at most); after it, gone
    below.check_now();
    wait(&below, "forgotten", |s| *s == State::None);
    below.install();
    assert!(!below.install_on_quit(), "nothing left to install on quit");
    // the older version is no update for the app already on the bad one: it stays
    on_bad.check_now();
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(on_bad.state(), State::None);
    on_bad.install();
    std::thread::sleep(Duration::from_millis(200));
    assert!(ran.lock().unwrap().is_none(), "no installer run");
}

// The channel against the same stand-in: experimental.json beside latest.json.
fn channel_config(base: &str, pk: &str, dir: &str, ran: Arc<Mutex<Option<PathBuf>>>, current: &str, channel: Channel) -> Config {
    let mut c = config(base, pk, dir, ran);
    c.experimental_url = format!("{base}/experimental.json");
    c.current_version = current.into();
    c.channel = channel;
    c
}

#[test]
fn experimental_downloads_and_verifies_its_version_and_stable_ignores_it() {
    let k = keys();
    let (old, new) = (b"MZ 3.26.0".to_vec(), b"MZ 3.27.0".to_vec());
    let srv = serve_with(|base| {
        vec![
            ("/latest.json", manifest(base, "3.26.0", &k.sign(&old, "3.26.0"))),
            ("/experimental.json", manifest(base, "3.27.0", &k.sign(&new, "3.27.0"))),
            ("/3.26.0/Capikoma_3.26.0_x64-setup.exe", old.clone()),
            ("/3.27.0/Capikoma_3.27.0_x64-setup.exe", new.clone()),
        ]
    });
    let ran = Arc::new(Mutex::new(None));
    let on = Updater::start(channel_config(&srv, &k.pk, "exp-on", ran.clone(), "3.26.0", Channel::Experimental));
    let s = wait(&on, "the experimental one ready", |s| matches!(s, State::Ready { .. }));
    assert!(matches!(s, State::Ready { ref version, .. } if version == "3.27.0"));
    on.install();
    wait(&on, "installer run", |_| ran.lock().unwrap().is_some());
    assert_eq!(std::fs::read(ran.lock().unwrap().as_ref().unwrap()).unwrap(), new);
    assert_eq!(on.stable_version().as_deref(), Some("3.26.0"));

    let off = Updater::start(channel_config(&srv, &k.pk, "exp-off", ran.clone(), "3.26.0", Channel::Stable));
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(off.state(), State::None, "stable doesn't see it");
}

#[test]
fn an_experimental_version_with_a_bad_signature_says_why_and_never_installs() {
    let k = keys();
    let setup = b"MZ 3.27.0".to_vec();
    let mut evil = setup.clone();
    evil[3] ^= 1;
    let srv = serve_with(|base| {
        vec![
            ("/latest.json", manifest(base, "3.26.0", "x")),
            ("/experimental.json", manifest(base, "3.27.0", &k.sign(&setup, "3.27.0"))),
            ("/3.27.0/Capikoma_3.27.0_x64-setup.exe", evil.clone()),
        ]
    });
    let ran = Arc::new(Mutex::new(None));
    let up = Updater::start(channel_config(&srv, &k.pk, "exp-bad", ran.clone(), "3.26.0", Channel::Experimental));
    let s = wait(&up, "failed", |s| matches!(s, State::Failed { .. }));
    assert_eq!(s, State::Failed { why: "No pude descargar la actualización: la firma no corresponde al archivo descargado".into() });
    up.install();
    std::thread::sleep(Duration::from_millis(300));
    assert!(ran.lock().unwrap().is_none());
}

#[test]
fn experimental_with_no_manifest_yet_follows_stable() {
    let k = keys();
    let old = b"MZ 3.26.0".to_vec();
    let srv = serve_with(|base| vec![("/latest.json", manifest(base, "3.26.0", &k.sign(&old, "3.26.0"))), ("/3.26.0/Capikoma_3.26.0_x64-setup.exe", old.clone())]);
    let up = Updater::start(channel_config(&srv, &k.pk, "exp-none", Arc::new(Mutex::new(None)), "3.25.0", Channel::Experimental));
    let s = wait(&up, "stable's ready", |s| matches!(s, State::Ready { .. }));
    assert!(matches!(s, State::Ready { ref version, .. } if version == "3.26.0"));
}

#[test]
fn back_on_stable_the_app_stays_and_forgets_the_experimental_one_it_had_ready() {
    let k = keys();
    let new = b"MZ 3.27.0".to_vec();
    let srv = serve_with(|base| {
        vec![
            ("/latest.json", manifest(base, "3.26.0", "x")),
            ("/experimental.json", manifest(base, "3.27.0", &k.sign(&new, "3.27.0"))),
            ("/3.27.0/Capikoma_3.27.0_x64-setup.exe", new.clone()),
        ]
    });
    let ran = Arc::new(Mutex::new(None));
    // with the experimental one downloaded, on a version stable hasn't reached
    let up = Updater::start(channel_config(&srv, &k.pk, "back", ran.clone(), "3.26.0", Channel::Experimental));
    wait(&up, "ready", |s| matches!(s, State::Ready { .. }));
    up.set_channel(Channel::Stable);
    wait(&up, "forgotten", |s| *s == State::None);
    assert!(!up.install_on_quit());
    up.install();
    std::thread::sleep(Duration::from_millis(200));
    assert!(ran.lock().unwrap().is_none());
    // and running 3.27.0 itself: stable older is no update
    let mut c = channel_config(&srv, &k.pk, "ahead", ran.clone(), "3.27.0", Channel::Experimental);
    c.channel = Channel::Stable;
    let ahead = Updater::start(c);
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(ahead.state(), State::None);
    assert_eq!(ahead.stable_version().as_deref(), Some("3.26.0"), "the app can say it waits for it");
}

#[test]
fn up_to_date_and_offline() {
    let k = keys();
    let srv = serve_with(|base| vec![("/latest.json", manifest(base, "2.0.2", "x"))]);
    let up = Updater::start(config(&srv, &k.pk, "same", Arc::new(Mutex::new(None))));
    assert!(!up.install_on_quit(), "nothing ready: nothing to install on quit");
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(up.state(), State::None);
    up.check_now();
    wait(&up, "asked check done", |s| *s == State::None);

    let gone = Updater::start(config("http://127.0.0.1:9", &k.pk, "off", Arc::new(Mutex::new(None))));
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(gone.state(), State::None, "a check on the timer fails quietly");
    gone.check_now();
    let s = wait(&gone, "asked check failed", |s| matches!(s, State::Failed { .. }));
    let State::Failed { why } = s else { unreachable!() };
    assert!(why.starts_with("No pude buscar actualizaciones: sin conexión con 127.0.0.1:9"), "{why}");
}

/// Binds first so the files can name the server's own address.
fn serve_with(files: impl FnOnce(&str) -> Vec<(&'static str, Vec<u8>)>) -> String {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    let files = files(&base);
    std::thread::spawn(move || {
        for s in l.incoming() {
            let Ok(s) = s else { continue };
            answer(s, &files);
        }
    });
    base
}

fn answer(mut s: std::net::TcpStream, files: &[(&'static str, Vec<u8>)]) {
    let mut r = BufReader::new(s.try_clone().unwrap());
    let mut line = String::new();
    r.read_line(&mut line).unwrap();
    loop {
        let mut h = String::new();
        if r.read_line(&mut h).unwrap() == 0 || h == "\r\n" {
            break;
        }
    }
    let path = line.split(' ').nth(1).unwrap_or("");
    match files.iter().find(|(p, _)| *p == path) {
        Some((_, body)) => {
            write!(s, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).unwrap();
            s.write_all(body).unwrap();
        }
        None => write!(s, "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap(),
    }
}
