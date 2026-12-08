//! What differs between the desktop and the browser: where tasks run, the server's address and where the session is
//! kept. Everything else in the app is the same code.

use std::future::Future;

#[cfg(not(target_arch = "wasm32"))]
mod imp {
    use super::Future;
    use std::path::PathBuf;
    use std::sync::OnceLock;

    /// One runtime for every call (reqwest needs tokio on the desktop).
    fn rt() -> &'static tokio::runtime::Runtime {
        static RT: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
        RT.get_or_init(|| tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().expect("tokio runtime"))
    }

    pub fn spawn(f: impl Future<Output = ()> + Send + 'static) {
        rt().spawn(f);
    }

    /// One file picked with the system's dialog (a theme, a profile): its name and bytes.
    pub async fn pick_one(title: &str, kind: &str, exts: &[&str]) -> Option<Result<(String, Vec<u8>), String>> {
        let f = rfd::AsyncFileDialog::new().set_title(title).add_filter(kind, exts).pick_file().await?;
        Some(tokio::fs::read(f.path()).await.map(|b| (f.file_name(), b)).map_err(|e| e.to_string()))
    }

    /// `bytes` saved where the person says (the system's dialog, `name` offered). -> where; None: cancelled.
    pub async fn save_as(title: &str, name: &str, bytes: Vec<u8>) -> Option<Result<String, String>> {
        let f = rfd::AsyncFileDialog::new().set_title(title).set_file_name(name).save_file().await?;
        Some(tokio::fs::write(f.path(), bytes).await.map(|()| f.path().display().to_string()).map_err(|e| e.to_string()))
    }

    /// Where to save a file (the system's dialog, `name` offered). -> its path; None: cancelled.
    pub async fn save_path(title: &str, name: &str) -> Option<String> {
        let f = rfd::AsyncFileDialog::new().set_title(title).set_file_name(name).save_file().await?;
        Some(f.path().display().to_string())
    }

    /// A folder chosen in the system's dialog, starting at `from`. None: cancelled.
    pub async fn pick_dir(title: &str, from: &str) -> Option<String> {
        let mut d = rfd::AsyncFileDialog::new().set_title(title);
        if !from.is_empty() {
            d = d.set_directory(from);
        }
        Some(d.pick_folder().await?.path().display().to_string())
    }

    /// Where exports go until the person says otherwise: Descargas.
    pub fn exports_dir() -> String {
        dirs::download_dir().or_else(dirs::home_dir).map_or_else(String::new, |p| p.display().to_string())
    }

    /// The system's browser on a page. -> whether it started.
    pub fn open_site(url: &str) -> bool {
        use std::process::{Command, Stdio};
        #[cfg(windows)]
        let mut c = {
            let mut c = Command::new("rundll32.exe");
            c.args(["url.dll,FileProtocolHandler", url]);
            c
        };
        #[cfg(not(windows))]
        let mut c = {
            let mut c = Command::new(if cfg!(target_os = "macos") { "open" } else { "xdg-open" });
            c.arg(url);
            c
        };
        c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().is_ok()
    }

    /// The system's file manager on a folder, or on the file's folder with the file selected. -> whether it started.
    pub fn reveal(path: &str) -> bool {
        use std::process::{Command, Stdio};
        let p = std::path::Path::new(path);
        #[cfg(windows)]
        let mut c = {
            use std::os::windows::process::CommandExt;
            let mut c = Command::new("explorer.exe");
            // (explorer reads its own quoting: the file's path after /select, in quotes of its own)
            if p.is_dir() {
                c.arg(path);
            } else {
                c.raw_arg(format!("/select,\"{path}\""));
            }
            c
        };
        #[cfg(not(windows))]
        let mut c = if cfg!(target_os = "macos") {
            let mut c = Command::new("open");
            if !p.is_dir() {
                c.arg("-R");
            }
            c.arg(path);
            c
        } else {
            let mut c = Command::new("xdg-open");
            c.arg(if p.is_dir() { p } else { p.parent().unwrap_or(p) });
            c
        };
        c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().is_ok()
    }

    /// Whether a server was asked for (`--url` or CAPIKOMA_URL): then nothing moves to the PC.
    pub fn server_given() -> bool {
        std::env::args().any(|a| a == "--url") || std::env::var("CAPIKOMA_URL").ok().is_some_and(|u| !u.trim().is_empty())
    }

    /// `--url <base>` or CAPIKOMA_URL, else Capikoma itself.
    pub fn server() -> String {
        let mut args = std::env::args().skip(1);
        while let Some(a) = args.next() {
            if a == "--url"
                && let Some(u) = args.next()
            {
                return u;
            }
        }
        std::env::var("CAPIKOMA_URL").ok().filter(|u| !u.trim().is_empty()).unwrap_or_else(|| super::DEFAULT_SERVER.to_string())
    }

    fn config_dir() -> Option<PathBuf> {
        std::env::var_os("CAPIKOMA_CONFIG_DIR").map(PathBuf::from).or_else(|| dirs::config_dir().map(|d| d.join("Capikoma")))
    }

    /// The session of each server, one file per server in the user's config folder (CAPIKOMA_CONFIG_DIR overrides it).
    fn file(server: &str) -> Option<PathBuf> {
        Some(config_dir()?.join("sessions").join(super::server_key(server)))
    }

    /// What the app keeps of each server beside its session (`kind`: `last`, the place last opened; `prefs`, the
    /// library's choices), one JSON file per server.
    fn kept_file(kind: &str, server: &str) -> Option<PathBuf> {
        Some(config_dir()?.join(kind).join(format!("{}.json", super::server_key(server))))
    }

    pub fn load_kept(kind: &str, server: &str) -> Option<String> {
        std::fs::read_to_string(kept_file(kind, server)?).ok()
    }

    /// What was kept, read once and forgotten (a link handed over by another copy of the app).
    pub fn take_kept(kind: &str, server: &str) -> Option<String> {
        let f = kept_file(kind, server)?;
        let s = std::fs::read_to_string(&f).ok()?;
        let _ = std::fs::remove_file(&f);
        Some(s)
    }

    /// Whether something is kept (without reading it).
    pub fn has_kept(kind: &str, server: &str) -> bool {
        kept_file(kind, server).is_some_and(|f| f.exists())
    }

    pub fn save_kept(kind: &str, server: &str, json: &str) {
        let Some(f) = kept_file(kind, server) else { return };
        // (whole or not at all: a crash halfway leaves what was kept)
        let tmp = f.with_extension("tmp");
        if let Err(e) = std::fs::create_dir_all(f.parent().unwrap()).and_then(|_| std::fs::write(&tmp, json)).and_then(|_| std::fs::rename(&tmp, &f)) {
            log::warn!("{kind} not kept in {}: {e}", f.display());
        }
    }

    fn blob_file(server: &str, name: &str) -> Option<PathBuf> {
        Some(config_dir()?.join("unsent-clean").join(super::server_key(server)).join(name))
    }

    /// A file of the retouches' queue (`name`: its own, unique), kept until the server takes it.
    pub fn blob_put(server: &str, name: &str, bytes: &[u8]) -> Result<(), String> {
        let f = blob_file(server, name).ok_or("sin carpeta de configuración")?;
        let tmp = f.with_extension("tmp");
        std::fs::create_dir_all(f.parent().unwrap())
            .and_then(|_| std::fs::write(&tmp, bytes))
            .and_then(|_| std::fs::rename(&tmp, &f))
            .map_err(|e| e.to_string())
    }

    pub fn blob_get(server: &str, name: &str) -> Option<Vec<u8>> {
        std::fs::read(blob_file(server, name)?).ok()
    }

    pub fn blob_del(server: &str, name: &str) {
        if let Some(f) = blob_file(server, name) {
            let _ = std::fs::remove_file(f);
        }
    }

    /// The app's cache folder (CAPIKOMA_CACHE_DIR overrides it).
    pub fn cache_dir() -> Option<PathBuf> {
        std::env::var_os("CAPIKOMA_CACHE_DIR").map(PathBuf::from).or_else(|| dirs::cache_dir().map(|d| d.join("Capikoma")))
    }

    /// The thumbnails kept on disk (their URLs carry their version: a file never goes stale).
    fn cached(url: &str) -> Option<PathBuf> {
        Some(thumbs()?.join(format!("{:016x}", super::fnv(url))))
    }

    fn thumbs() -> Option<PathBuf> {
        Some(cache_dir()?.join("thumbs"))
    }

    /// What the thumbnails and the pages' pictures kept take on disk: (files, bytes).
    pub fn cache_size() -> Option<(usize, u64)> {
        let (pages, pb) = crate::piccache::size();
        let rd = thumbs().and_then(|d| std::fs::read_dir(d).ok());
        let (n, b) =
            rd.into_iter().flatten().flatten().filter_map(|e| e.metadata().ok().filter(|m| m.is_file())).fold((0, 0), |(n, b), m| (n + 1, b + m.len()));
        Some((n + pages, b + pb))
    }

    /// Vaciar caché: every thumbnail and page picture kept goes (they come back from the server as they are seen).
    pub fn cache_clear() -> Result<(), String> {
        crate::piccache::clear()?;
        let Some(d) = thumbs() else { return Ok(()) };
        match std::fs::remove_dir_all(&d) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        }
    }

    /// The work's fonts kept on disk (fonts.rs: checked against the manifest's SHA-256 when read).
    pub fn font_get(name: &str) -> Option<Vec<u8>> {
        std::fs::read(cache_dir()?.join("fonts").join(name)).ok()
    }

    pub fn font_put(name: &str, bytes: &[u8]) {
        let Some(f) = cache_dir().map(|d| d.join("fonts").join(name)) else { return };
        let tmp = f.with_extension("part");
        let r = std::fs::create_dir_all(f.parent().unwrap()).and_then(|_| std::fs::write(&tmp, bytes)).and_then(|_| std::fs::rename(&tmp, &f));
        if let Err(e) = r {
            log::warn!("font not kept in {}: {e}", f.display());
        }
    }

    pub fn cache_get(url: &str) -> Option<Vec<u8>> {
        std::fs::read(cached(url)?).ok()
    }

    pub fn cache_put(url: &str, bytes: &[u8]) {
        let Some(f) = cached(url) else { return };
        // (written aside and renamed: a half-written file is never read)
        let tmp = f.with_extension("part");
        let r = std::fs::create_dir_all(f.parent().unwrap()).and_then(|_| std::fs::write(&tmp, bytes)).and_then(|_| std::fs::rename(&tmp, &f));
        if let Err(e) = r {
            log::warn!("thumbnail not kept in {}: {e}", f.display());
        }
    }

    /// A raw picked to upload: its file, or a file in a ZIP or CBZ.
    #[derive(Clone)]
    pub enum Source {
        File(PathBuf),
        Zip(PathBuf, std::sync::Arc<crate::archive::Entry>),
    }

    /// The images a file picked holds (`rel`: its path below what was picked): itself, or an archive's; and the files
    /// that don't go up, each with why.
    pub fn picked_file(path: PathBuf, rel: String) -> (Vec<(super::Picked, Source)>, Vec<String>) {
        let (mut out, mut ignored) = (vec![], vec![]);
        one(path, rel, &mut out, &mut ignored);
        (out, ignored)
    }

    /// Images or ZIP/CBZ (or a folder of them, with its folders: one chapter each) picked with the system's dialog.
    pub async fn pick(folder: bool) -> (Vec<(super::Picked, Source)>, Vec<String>) {
        let (mut out, mut ignored) = (vec![], vec![]);
        let d = rfd::AsyncFileDialog::new().set_title(if folder { "La carpeta de los raws" } else { "Los raws" });
        if !folder {
            let Some(files) = d.add_filter("Imágenes o ZIP/CBZ", &["jpg", "jpeg", "png", "webp", "zip", "cbz"]).pick_files().await else {
                return (out, ignored);
            };
            for f in files {
                one(f.path().to_path_buf(), f.file_name(), &mut out, &mut ignored);
            }
            return (out, ignored);
        }
        let Some(root) = d.pick_folder().await else { return (out, ignored) };
        walk(root.path().to_path_buf(), &mut out, &mut ignored);
        (out, ignored)
    }

    /// What a folder holds, with its folders (its own name first in each path).
    fn walk(root: PathBuf, out: &mut Vec<(super::Picked, Source)>, ignored: &mut Vec<String>) {
        let top = root.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let mut todo = vec![(root, top)];
        while let Some((dir, rel)) = todo.pop() {
            let Ok(rd) = std::fs::read_dir(&dir) else { continue };
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                let rel = if rel.is_empty() { name.clone() } else { format!("{rel}/{name}") };
                if e.file_type().is_ok_and(|t| t.is_dir()) {
                    todo.push((e.path(), rel));
                } else {
                    one(e.path(), rel, out, ignored);
                }
            }
        }
    }

    /// What was dropped on the window: files and folders, as if picked.
    pub async fn dropped(files: Vec<super::Dropped>) -> (Vec<(super::Picked, Source)>, Vec<String>) {
        let (mut out, mut ignored) = (vec![], vec![]);
        for f in files {
            if f.path.is_dir() {
                walk(f.path, &mut out, &mut ignored);
            } else {
                one(f.path, f.name, &mut out, &mut ignored);
            }
        }
        (out, ignored)
    }

    /// Images picked with the system's dialog, to add to a chapter.
    pub async fn pick_images() -> Vec<(super::Picked, Source)> {
        let (mut out, mut ignored) = (vec![], vec![]);
        let files = rfd::AsyncFileDialog::new().set_title("Las páginas").add_filter("Imágenes", &["jpg", "jpeg", "png", "webp"]).pick_files().await;
        for f in files.unwrap_or_default() {
            one(f.path().to_path_buf(), f.file_name(), &mut out, &mut ignored);
        }
        out
    }

    fn one(path: PathBuf, rel: String, out: &mut Vec<(super::Picked, Source)>, ignored: &mut Vec<String>) {
        use crate::archive;
        if crate::library::skipped(&rel) {
            return;
        }
        if archive::is_archive(&rel) {
            let listed = std::fs::File::open(&path).map_err(|e| format!("{rel}: {e}")).and_then(|mut f| archive::list(&mut f, &rel).map(|es| (f, es)));
            let (_, entries) = match listed {
                Ok(x) => x,
                Err(e) => return ignored.push(e),
            };
            for en in entries {
                let p = archive::entry_path(&rel, &en.path);
                if crate::library::skipped(&en.path) {
                    continue;
                }
                if !crate::library::is_image(&en.path) {
                    ignored.push(archive::ignored_why(&p));
                    continue;
                }
                out.push((super::Picked { path: p, size: en.size }, Source::Zip(path.clone(), std::sync::Arc::new(en))));
            }
            return;
        }
        if !crate::library::is_image(&rel) {
            return ignored.push(crate::archive::ignored_why(&rel));
        }
        let Ok(meta) = std::fs::metadata(&path) else { return ignored.push(format!("{rel} (no se pudo leer)")) };
        out.push((super::Picked { path: rel, size: meta.len() }, Source::File(path)));
    }

    pub async fn read(s: &Source) -> Result<Vec<u8>, String> {
        match s {
            Source::File(p) => tokio::fs::read(p).await.map_err(|e| e.to_string()),
            Source::Zip(p, en) => {
                let (p, en) = (p.clone(), en.clone());
                tokio::task::spawn_blocking(move || {
                    let mut f = std::fs::File::open(&p).map_err(|e| e.to_string())?;
                    crate::archive::read(&mut f, &en)
                })
                .await
                .map_err(|e| e.to_string())?
            }
        }
    }

    /// DirectML (the AI on any DirectX 12 GPU) comes with Windows 10 1903 and later, in System32.
    pub fn directml() -> bool {
        cfg!(windows) && std::env::var_os("SystemRoot").is_some_and(|r| PathBuf::from(r).join("System32").join("DirectML.dll").exists())
    }

    pub fn load_session(server: &str) -> Option<String> {
        std::fs::read_to_string(file(server)?).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
    }

    pub fn save_session(server: &str, cookie: Option<&str>) {
        let Some(f) = file(server) else { return };
        let r = match cookie {
            Some(c) => std::fs::create_dir_all(f.parent().unwrap()).and_then(|_| std::fs::write(&f, c)),
            None => std::fs::remove_file(&f).or_else(|e| if e.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(e) }),
        };
        if let Err(e) = r {
            log::warn!("session not kept in {}: {e}", f.display());
        }
    }
}

#[cfg(target_arch = "wasm32")]
mod imp {
    use super::Future;

    pub fn spawn(f: impl Future<Output = ()> + 'static) {
        wasm_bindgen_futures::spawn_local(f);
    }

    /// One file picked with the browser's file input: its name and bytes.
    pub async fn pick_one(_title: &str, kind: &str, exts: &[&str]) -> Option<Result<(String, Vec<u8>), String>> {
        let f = rfd::AsyncFileDialog::new().add_filter(kind, exts).pick_file().await?;
        Some(Ok((f.file_name(), f.read().await)))
    }

    /// A browser can't be handed a place to save: the desktop app exports.
    pub async fn save_as(_title: &str, _name: &str, _bytes: Vec<u8>) -> Option<Result<String, String>> {
        Some(Err("En el navegador no se puede elegir dónde guardar: exporta desde la app de escritorio".into()))
    }

    /// A browser can't be handed a place to save.
    pub async fn save_path(_title: &str, _name: &str) -> Option<String> {
        None
    }

    /// A browser can't be handed a place to save.
    pub async fn pick_dir(_title: &str, _from: &str) -> Option<String> {
        None
    }

    pub fn exports_dir() -> String {
        String::new()
    }

    pub fn open_site(_url: &str) -> bool {
        false
    }

    pub fn reveal(_path: &str) -> bool {
        false
    }

    /// The server that serves the app: the page's address up to its `/app/` (`/capikoma/app/` during the transition).
    pub fn server() -> String {
        let href = web_sys::window().and_then(|w| w.location().href().ok()).unwrap_or_default();
        super::server_of_page(&href).unwrap_or_else(|| super::DEFAULT_SERVER.to_string())
    }

    /// The browser keeps the session cookie itself (HttpOnly, same origin).
    pub fn load_session(_server: &str) -> Option<String> {
        None
    }

    pub fn save_session(_server: &str, _cookie: Option<&str>) {}

    fn storage() -> Option<web_sys::Storage> {
        web_sys::window()?.local_storage().ok()?
    }

    pub fn load_kept(kind: &str, server: &str) -> Option<String> {
        storage()?.get_item(&format!("capikoma.{kind}.{}", super::server_key(server))).ok()?
    }

    pub fn save_kept(kind: &str, server: &str, json: &str) {
        if let Some(s) = storage() {
            let _ = s.set_item(&format!("capikoma.{kind}.{}", super::server_key(server)), json);
        }
    }

    /// The retouches' queue's files: in this tab's memory (the browser has no folder of the app's).
    fn blobs() -> &'static std::sync::Mutex<std::collections::HashMap<String, Vec<u8>>> {
        static B: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, Vec<u8>>>> = std::sync::OnceLock::new();
        B.get_or_init(Default::default)
    }

    pub fn blob_put(_server: &str, name: &str, bytes: &[u8]) -> Result<(), String> {
        blobs().lock().map_err(|e| e.to_string())?.insert(name.to_string(), bytes.to_vec());
        Ok(())
    }

    pub fn blob_get(_server: &str, name: &str) -> Option<Vec<u8>> {
        blobs().lock().ok()?.get(name).cloned()
    }

    pub fn blob_del(_server: &str, name: &str) {
        if let Ok(mut b) = blobs().lock() {
            b.remove(name);
        }
    }

    /// The browser keeps the thumbnails itself (its HTTP cache: their URLs carry their version).
    pub fn cache_get(_url: &str) -> Option<Vec<u8>> {
        None
    }

    pub fn cache_put(_url: &str, _bytes: &[u8]) {}

    /// The browser keeps the fonts in its HTTP cache (the server sends them for a week).
    pub fn font_get(_name: &str) -> Option<Vec<u8>> {
        None
    }

    pub fn font_put(_name: &str, _bytes: &[u8]) {}

    /// (the browser's own cache: not the app's to measure or empty)
    pub fn cache_size() -> Option<(usize, u64)> {
        None
    }

    pub fn cache_clear() -> Result<(), String> {
        Ok(())
    }

    /// A raw picked to upload: the browser's file, or a file in a ZIP or CBZ it handed over.
    #[derive(Clone)]
    pub enum Source {
        File(std::rc::Rc<rfd::FileHandle>),
        Zip(std::rc::Rc<Vec<u8>>, std::rc::Rc<crate::archive::Entry>),
        /// A file dropped on the page: the browser hands its bytes over.
        Bytes(std::rc::Rc<Vec<u8>>),
    }

    /// What was dropped on the page (a browser hands over files, not folders), as if picked.
    pub async fn dropped(files: Vec<super::Dropped>) -> (Vec<(super::Picked, Source)>, Vec<String>) {
        use crate::archive;
        let (mut out, mut ignored) = (vec![], vec![]);
        for f in files {
            let Some(file) = &f.file else { continue };
            let bytes = match file.bytes_async().await {
                Ok(b) => std::rc::Rc::new(b),
                Err(e) => {
                    ignored.push(format!("{} ({e})", f.name));
                    continue;
                }
            };
            if archive::is_archive(&f.name) {
                archive_pages(&f.name, bytes, &mut out, &mut ignored);
            } else if crate::library::is_image(&f.name) {
                out.push((super::Picked { path: f.name, size: bytes.len() as u64 }, Source::Bytes(bytes)));
            } else {
                ignored.push(archive::ignored_why(&f.name));
            }
        }
        (out, ignored)
    }

    /// Images picked with the browser's file input, to add to a chapter.
    pub async fn pick_images() -> Vec<(super::Picked, Source)> {
        let files = rfd::AsyncFileDialog::new().add_filter("Imágenes", &["jpg", "jpeg", "png", "webp"]).pick_files().await.unwrap_or_default();
        let mut out = vec![];
        for f in files {
            let bytes = f.read().await;
            out.push((super::Picked { path: f.file_name(), size: bytes.len() as u64 }, Source::File(std::rc::Rc::new(f))));
        }
        out
    }

    /// An archive's images (its files read whole: the browser has them in memory).
    fn archive_pages(name: &str, bytes: std::rc::Rc<Vec<u8>>, out: &mut Vec<(super::Picked, Source)>, ignored: &mut Vec<String>) {
        use crate::archive;
        let entries = match archive::list(&mut bytes.as_slice(), name) {
            Ok(es) => es,
            Err(e) => return ignored.push(e),
        };
        for en in entries {
            let p = archive::entry_path(name, &en.path);
            if crate::library::skipped(&en.path) {
                continue;
            }
            if !crate::library::is_image(&en.path) {
                ignored.push(archive::ignored_why(&p));
                continue;
            }
            out.push((super::Picked { path: p, size: en.size }, Source::Zip(bytes.clone(), std::rc::Rc::new(en))));
        }
    }

    /// Images or ZIP/CBZ picked with the browser's file input (a browser can't hand a folder over here: the images
    /// of one); and the files that don't go up, each with why.
    pub async fn pick(_folder: bool) -> (Vec<(super::Picked, Source)>, Vec<String>) {
        use crate::archive;
        let (mut out, mut ignored) = (vec![], vec![]);
        let Some(files) = rfd::AsyncFileDialog::new().add_filter("Imágenes o ZIP/CBZ", &["jpg", "jpeg", "png", "webp", "zip", "cbz"]).pick_files().await
        else {
            return (out, ignored);
        };
        for f in files {
            let name = f.file_name();
            if archive::is_archive(&name) {
                archive_pages(&name, std::rc::Rc::new(f.read().await), &mut out, &mut ignored);
                continue;
            }
            if !crate::library::is_image(&name) {
                ignored.push(archive::ignored_why(&name));
                continue;
            }
            let bytes = f.read().await;
            out.push((super::Picked { path: name, size: bytes.len() as u64 }, Source::File(std::rc::Rc::new(f))));
        }
        (out, ignored)
    }

    pub async fn read(s: &Source) -> Result<Vec<u8>, String> {
        match s {
            Source::File(f) => Ok(f.read().await),
            Source::Zip(bytes, en) => crate::archive::read(&mut bytes.as_slice(), en),
            Source::Bytes(b) => Ok(b.to_vec()),
        }
    }

    pub fn directml() -> bool {
        false
    }
}

pub use imp::{
    Source, blob_del, blob_get, blob_put, cache_clear, cache_get, cache_put, cache_size, directml, dropped, exports_dir, font_get, font_put, load_kept,
    load_session, open_site, pick, pick_dir, pick_images, pick_one, read, reveal, save_as, save_kept, save_path, save_session, server, spawn,
};

/// The window's (or the browser tab's) title.
pub fn set_title(ctx: &eframe::egui::Context, title: &str) {
    #[cfg(not(target_arch = "wasm32"))]
    ctx.send_viewport_cmd(eframe::egui::ViewportCommand::Title(title.to_string()));
    #[cfg(target_arch = "wasm32")]
    {
        let _ = ctx;
        if let Some(d) = web_sys::window().and_then(|w| w.document()) {
            d.set_title(title);
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub use imp::{cache_dir, has_kept, picked_file, server_given, take_kept};

use crate::library::Picked;

/// A file or folder dropped on the window: its name, its path (on the desktop), its handle (the browser reads it).
#[derive(Debug, Clone)]
pub struct Dropped {
    pub name: String,
    pub path: std::path::PathBuf,
    pub file: Option<eframe::egui::DroppedFileHandle>,
}

impl PartialEq for Dropped {
    fn eq(&self, o: &Dropped) -> bool {
        self.path == o.path
    }
}

impl From<&eframe::egui::DroppedFileHandle> for Dropped {
    fn from(f: &eframe::egui::DroppedFileHandle) -> Dropped {
        let path = f.path().to_path_buf();
        Dropped { name: path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(), path, file: Some(f.clone()) }
    }
}

/// Folders can be picked (the desktop's dialog; a browser hands over files only).
pub const PICKS_FOLDERS: bool = cfg!(not(target_arch = "wasm32"));

/// A short stable hash (FNV-1a), for file names.
pub fn fnv(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))
}

/// A quick hash of a file's bytes, eight at a time: fast enough to check a picture of 4 MB as it is read.
pub fn fnv_bytes(b: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let (whole, rest) = b.as_chunks::<8>();
    for c in whole {
        h = (h ^ u64::from_le_bytes(*c)).wrapping_mul(0x100_0000_01b3);
    }
    for x in rest {
        h = (h ^ u64::from(*x)).wrapping_mul(0x100_0000_01b3);
    }
    h
}

pub const DEFAULT_SERVER: &str = "https://capichan.com/capikoma";

/// The server an app page is served by: its address up to the last `/app/`.
pub fn server_of_page(href: &str) -> Option<String> {
    let href = href.split(['?', '#']).next()?;
    let i = href.rfind("/app/").or_else(|| href.strip_suffix("/app").map(str::len))?;
    Some(href[..i].to_string())
}

/// A file name for a server's address.
pub fn server_key(server: &str) -> String {
    server.trim_end_matches('/').chars().map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' { c } else { '_' }).collect()
}

/// The memory this PC has free now, in MB (None: not known here). A page at 4x is 273 MB a picture: its open and the
/// next page's read ahead ran a 16 GB PC out of memory, and an allocation that fails ends the app (the owner's
/// Fire Punch c002, 2026-11-26).
pub fn free_mb() -> Option<u64> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
        // SAFETY: the struct is zeroed with its size set, as the call asks.
        unsafe {
            let mut m: MEMORYSTATUSEX = std::mem::zeroed();
            m.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
            return (GlobalMemoryStatusEx(&mut m) != 0).then_some(m.ullAvailPhys >> 20);
        }
    }
    #[cfg(all(unix, not(target_arch = "wasm32")))]
    {
        let s = std::fs::read_to_string("/proc/meminfo").ok()?;
        return s.lines().find_map(|l| l.strip_prefix("MemAvailable:")).and_then(|v| v.split_whitespace().next()?.parse::<u64>().ok()).map(|kb| kb >> 10);
    }
    #[allow(unreachable_code)]
    None
}

/// What opening a page of `w` x `h` takes in memory at its peak, in MB: its three pictures (raw, clean, base) as RGBA,
/// their decode's copies, and the documents made from them.
pub fn page_needs_mb(w: u32, h: u32) -> u64 {
    (u64::from(w) * u64::from(h) * 4 * 8) >> 20
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_tells_its_server() {
        assert_eq!(server_of_page("https://capichan.com/capikoma/app/").as_deref(), Some("https://capichan.com/capikoma"));
        assert_eq!(server_of_page("http://127.0.0.1:7894/capikoma/app/index.html?x=1#w").as_deref(), Some("http://127.0.0.1:7894/capikoma"));
        assert_eq!(server_of_page("http://localhost:8080/app").as_deref(), Some("http://localhost:8080"));
        assert_eq!(server_of_page("http://localhost:8080/"), None);
    }

    #[test]
    fn server_keys_are_file_names() {
        assert_eq!(server_key("https://capichan.com/capikoma/"), "https___capichan.com_capikoma");
    }
}
