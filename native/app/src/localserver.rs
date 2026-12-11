//! Capikoma on this PC: the works in a folder of the person's (Documentos\Capikoma), the server that works on them
//! started beside the app on 127.0.0.1 (scripts/local-runtime.sh makes what it runs: the server, Python with the pipeline,
//! the fonts), no account. The paid AI goes to the official server with the person's session there, which charges their
//! scan (aiproxy.rs); without that session the paid tools say so.
//!
//! The runtime comes down once (and when it changes) from R2 to the app's local data folder, by its id.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub const RUNTIME_LATEST: &str = "https://r2.capichan.com/capikoma/native/runtime/latest.json";
/// The official server: its paid AI, and where today's works come from (migrate.rs).
pub const OFFICIAL: &str = crate::platform::DEFAULT_SERVER;

static CHILD: Mutex<Option<std::process::Child>> = Mutex::new(None);
/// The port of the server beside the app, kept when it starts again.
static PORT: Mutex<Option<u16>> = Mutex::new(None);
/// The runtime the running server came from (never deleted under it).
static RUNNING: Mutex<Option<PathBuf>> = Mutex::new(None);

/// The runtime the server beside the app runs from, if it runs.
pub fn running() -> Option<PathBuf> {
    RUNNING.lock().ok().and_then(|g| g.clone())
}

/// Where the runtimes are kept (`<id>/`, and `current` naming the one in use).
pub fn runtimes() -> PathBuf {
    dirs::data_local_dir().unwrap_or_else(std::env::temp_dir).join("Capikoma").join("runtime")
}

/// The person's works: `CAPIKOMA_LIBRARY`, else Documentos\Capikoma.
pub fn library() -> PathBuf {
    if let Some(p) = std::env::var_os("CAPIKOMA_LIBRARY").filter(|p| !p.is_empty()) {
        return PathBuf::from(p);
    }
    dirs::document_dir().or_else(dirs::home_dir).unwrap_or_else(std::env::temp_dir).join("Capikoma")
}

/// The runtime in use, if one is here and whole.
pub fn current() -> Option<PathBuf> {
    let id = std::fs::read_to_string(runtimes().join("current")).ok()?;
    let d = runtimes().join(id.trim());
    d.join("capikoma-server.exe").is_file().then_some(d)
}

/// The newest runtime here: fetched and unpacked when R2 has another id than the one in use. `say`: how far.
pub async fn ensure(say: impl Fn(String)) -> Result<PathBuf, String> {
    let http = reqwest::Client::builder().timeout(std::time::Duration::from_secs(3600)).build().map_err(|e| e.to_string())?;
    let latest: serde_json::Value = match http.get(RUNTIME_LATEST).send().await {
        Ok(r) if r.status().is_success() => r.json().await.map_err(|e| e.to_string())?,
        // (offline: the one here goes on)
        _ => return current().ok_or_else(|| "Capikoma necesita internet la primera vez, para bajar sus herramientas.".to_string()),
    };
    let id = latest["id"].as_str().unwrap_or_default().to_string();
    let url = latest["url"].as_str().unwrap_or_default().to_string();
    if id.is_empty() || url.is_empty() {
        return current().ok_or_else(|| "No se encontraron las herramientas de Capikoma.".to_string());
    }
    let dir = runtimes().join(&id);
    if dir.join("capikoma-server.exe").is_file() {
        set_current(&id);
        return Ok(dir);
    }
    say("Bajando las herramientas de Capikoma".into());
    std::fs::create_dir_all(runtimes()).map_err(|e| e.to_string())?;
    let zip = runtimes().join(format!("{id}.zip.parte"));
    {
        use futures_util::StreamExt;
        let res = http.get(&url).send().await.map_err(|e| e.to_string())?.error_for_status().map_err(|e| e.to_string())?;
        let total = res.content_length().unwrap_or(0);
        let mut f = std::fs::File::create(&zip).map_err(|e| e.to_string())?;
        let mut got = 0u64;
        let mut s = res.bytes_stream();
        while let Some(c) = s.next().await {
            let c = c.map_err(|e| e.to_string())?;
            std::io::Write::write_all(&mut f, &c).map_err(|e| e.to_string())?;
            got += c.len() as u64;
            if total > 0 {
                say(format!("Bajando las herramientas de Capikoma: {} %", got * 100 / total));
            }
        }
    }
    say("Preparando las herramientas".into());
    let tmp = runtimes().join(format!("{id}.parte"));
    let (zip2, tmp2) = (zip.clone(), tmp.clone());
    tokio::task::spawn_blocking(move || unpack(&zip2, &tmp2)).await.map_err(|e| e.to_string())??;
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::rename(&tmp, &dir).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&zip);
    set_current(&id);
    // (the older ones go)
    if let Ok(rd) = std::fs::read_dir(runtimes()) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if e.path().is_dir() && n != id && running().as_deref() != Some(e.path().as_path()) {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
    }
    Ok(dir)
}

fn set_current(id: &str) {
    let _ = std::fs::write(runtimes().join("current"), id);
}

fn unpack(zip: &Path, to: &Path) -> Result<(), String> {
    let mut f = std::fs::File::open(zip).map_err(|e| e.to_string())?;
    let list = crate::archive::list(&mut f, "runtime")?;
    let _ = std::fs::remove_dir_all(to);
    for e in &list {
        let rel = e.path.replace('\\', "/");
        if rel.split('/').any(|s| s == ".." || s.is_empty() && rel.len() > 1) || rel.starts_with('/') || rel.contains(':') {
            continue;
        }
        let out = to.join(&rel);
        if let Some(p) = out.parent() {
            std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
        }
        let bytes = crate::archive::read(&mut f, e)?;
        std::fs::write(&out, bytes).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// A free port of 127.0.0.1.
fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0").and_then(|l| l.local_addr()).map_or(7979, |a| a.port())
}

fn toml_path(p: &Path) -> String {
    p.display().to_string().replace('\\', "/").replace('\'', "")
}

/// The server started with runtime `rt` on the library, `session` the person's on the official server (their paid AI).
/// -> its base URL, once it answers.
pub fn start(rt: &Path, session: Option<&str>) -> Result<String, String> {
    let lib = library();
    std::fs::create_dir_all(&lib).map_err(|e| format!("No se pudo crear la carpeta de tus obras ({}): {e}", lib.display()))?;
    let exe_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)).unwrap_or_default();
    let cli = exe_dir.join(if cfg!(windows) { "capishot-cli.exe" } else { "capishot-cli" });
    let py = rt.join("python").join(if cfg!(windows) { "python.exe" } else { "bin/python3" });
    let toml = format!(
        "langs = [\"es\", \"en\", \"pt\"]\npaid_ai = {paid}\nfonts_dir = '{fonts}'\n\n[tools]\npython = '{py}'\ncwd = '{pipe}'\n\
         clean = \"skills/manga-clean/scripts/pg.py\"\nupscale = \"skills/manga-clean/scripts/upscale.py\"\ntypeset = \"skills/manga-type/scripts/typeset.py\"\n\
         edgecheck = \"skills/manga-type/scripts/edgecheck.py\"\nedgecut = \"skills/manga-type/scripts/edgecut.py\"\nautobox = \"skills/manga-type/scripts/autobox.py\"\n\
         device = \"gpu\"\nskills = []\nhelpers = []\ncompile = ['{cli}', \"compile\", \"{{psd}}\", \"--out\", \"{{png}}\", \"--fonts\", '{fonts}']\n",
        paid = session.is_some(),
        fonts = toml_path(&rt.join("fuentes")),
        py = toml_path(&py),
        pipe = toml_path(&rt.join("pipeline")),
        cli = toml_path(&cli),
    );
    let cfg = lib.join(".capikoma").join("capikoma.toml");
    std::fs::create_dir_all(cfg.parent().unwrap()).map_err(|e| e.to_string())?;
    std::fs::write(&cfg, toml).map_err(|e| e.to_string())?;
    // (started again, onto a new runtime or a new session: the one before stops first and its port is kept, so what
    // the app holds of its address still reaches it)
    let before = PORT.lock().ok().and_then(|g| *g);
    if let Ok(mut g) = CHILD.lock()
        && let Some(mut old) = g.take()
    {
        let _ = old.kill();
        let _ = old.wait();
    }
    let port = before
        .filter(|p| (0..50).any(|_| std::net::TcpListener::bind(("127.0.0.1", *p)).is_ok() || { std::thread::sleep(std::time::Duration::from_millis(100)); false }))
        .unwrap_or_else(free_port);
    if let Ok(mut g) = PORT.lock() {
        *g = Some(port);
    }
    let mut c = std::process::Command::new(rt.join(if cfg!(windows) { "capikoma-server.exe" } else { "capikoma-server" }));
    c.current_dir(rt)
        .env("CAPIKOMA_LOCAL", "1")
        .env("CAPIKOMA_WATCH_STDIN", "1")
        .env("CAPIKOMA_ROOT", &lib)
        .env("CAPIKOMA_CONFIG", &cfg)
        .env("CAPIKOMA_BIND", format!("127.0.0.1:{port}"))
        .env("CAPIKOMA_RELEASE_MANIFEST", "")
        .env("MANGAS_DIR", rt)
        .env("CAPISHOT_CLI", &cli)
        .env("RUST_LOG", "capikoma=warn")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::from(std::fs::File::create(lib.join(".capikoma").join("server.log")).map_err(|e| e.to_string())?));
    if let Some(s) = session {
        let ai = format!("{OFFICIAL}/ai/v1");
        c.env("CAPIKOMA_AI_VIA", OFFICIAL)
            .env("CAPIKOMA_PAID_AI", "1")
            .env("ANTHROPIC_BASE_URL", format!("{ai}/anthropic"))
            .env("ANTHROPIC_API_KEY", s)
            .env("CAPIKOMA_DEEPSEEK_BASE", format!("{ai}/deepseek"))
            .env("DEEPSEEK_API_KEY", s)
            .env("CAPIKOMA_OPENROUTER_BASE", format!("{ai}/openrouter"))
            .env("OPENROUTER_API_KEY", s)
            .env("CAPIKOMA_OPENROUTER_FILL_KEY", s);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let child = c.spawn().map_err(|e| format!("No se pudo abrir Capikoma en tu PC: {e}"))?;
    if let Ok(mut g) = RUNNING.lock() {
        *g = Some(rt.to_path_buf());
    }
    if let Ok(mut g) = CHILD.lock() {
        *g = Some(child);
    }
    let base = format!("http://127.0.0.1:{port}/capikoma");
    let health = format!("http://127.0.0.1:{port}/capikoma/healthz");
    for _ in 0..240 {
        if std::net::TcpStream::connect_timeout(&format!("127.0.0.1:{port}").parse().unwrap(), std::time::Duration::from_millis(200)).is_ok()
            && ureq_ok(&health)
        {
            return Ok(base);
        }
        if let Ok(mut g) = CHILD.lock()
            && let Some(ch) = g.as_mut()
            && let Ok(Some(st)) = ch.try_wait()
        {
            return Err(format!("Capikoma en tu PC se cerró al abrir ({st}): mira {}", lib.join(".capikoma").join("server.log").display()));
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    Err("Capikoma en tu PC no respondió a tiempo.".into())
}

/// A GET answered 2xx, with no runtime of its own (a plain socket: the app's tokio runtime may not be up yet).
fn ureq_ok(url: &str) -> bool {
    use std::io::{Read, Write};
    let Some(rest) = url.strip_prefix("http://") else { return false };
    let (host, path) = rest.split_once('/').map_or((rest, "/".to_string()), |(h, p)| (h, format!("/{p}")));
    let Ok(mut s) = std::net::TcpStream::connect(host) else { return false };
    let _ = s.set_read_timeout(Some(std::time::Duration::from_secs(2)));
    if s.write_all(format!("GET {path} HTTP/1.0\r\nHost: {host}\r\n\r\n").as_bytes()).is_err() {
        return false;
    }
    let mut b = [0u8; 16];
    s.read(&mut b).ok().is_some_and(|n| n >= 12 && &b[9..10] == b"2")
}

/// The server stopped with the app.
pub fn stop() {
    if let Ok(mut g) = CHILD.lock()
        && let Some(mut c) = g.take()
    {
        let _ = c.kill();
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_health_line_is_read_from_a_plain_socket() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || {
            use std::io::{Read, Write};
            let (mut s, _) = l.accept().unwrap();
            let mut b = [0u8; 256];
            let _ = s.read(&mut b);
            s.write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\nok").unwrap();
        });
        assert!(super::ureq_ok(&format!("http://127.0.0.1:{port}/capikoma/healthz")));
        assert!(!super::ureq_ok("http://127.0.0.1:1/x"));
    }
}
