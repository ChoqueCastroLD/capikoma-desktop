//! Exportar el capítulo: the end of the job. A small sheet (language, format, where), then a job of this PC's in Trabajos:
//! each page in reading order as 001.png, 002.png, into a folder or a ZIP, one page at a time on its way to the disk.
//!
//! The pictures are the server's (`api/page/export`): the same layers and the same fonts as the app's ES view, the texts
//! over items waiting for Manga LaMa in both, over the raw's letters (the sheet says which pages wait), what the page's
//! session holds saved first. Rendering here would
//! mean making each page's documents on the frame, in the one Capishot the window has; and the app's view stands on a JPEG
//! of the clean page where the server's picture has the PNG. PNG (and PSD) reach the disk as the server sends them,
//! a chunk at a time; a JPG holds one page at a time while it is encoded. Nothing to save, one way to do it.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use serde::{Deserialize, Serialize};
use web_time::Instant;

use crate::api::{Chapter, PageStatus, Project};
use crate::library;
use crate::state::Load;

/// A JPG's quality: high, as a reader's page wants it (the encoder keeps colour at full resolution).
pub const JPG_QUALITY: u8 = 95;
/// The tallest or widest picture a JPG can hold.
pub const JPG_MAX_SIDE: u32 = 65_535;
/// The language that means the raws.
pub const RAW: &str = "raw";
/// The clean page and the base (upscaled, or the raw at its size), as the server's export names them.
pub const CLEAN: &str = "clean";
pub const UP: &str = "up";
/// How long an export waits for what the person just did to reach the server.
pub const SAVE_WAIT_MS: u128 = 15_000;

/// Why there is no export here, when there isn't.
pub const UNAVAILABLE: Option<&str> =
    if cfg!(target_arch = "wasm32") { Some("En el navegador no se puede elegir dónde guardar: exporta desde la app de escritorio") } else { None };

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Format {
    #[default]
    Png,
    Jpg,
    Psd,
    /// Always optimized (Optimizar): the format the pages go up to Capibara in.
    Webp,
    /// The chapter (or the page) as a Capikoma project, `.koma`: its PSDs, raws, guion and the rest, one file to keep or
    /// pass to someone, opened with Importar .koma (server's api/koma).
    Koma,
}

impl Format {
    pub fn ext(self) -> &'static str {
        match self {
            Format::Png => "png",
            Format::Jpg => "jpg",
            Format::Psd => "psd",
            Format::Webp => "webp",
            Format::Koma => "koma",
        }
    }

    /// The word Trabajos and the notice say.
    pub fn word(self) -> &'static str {
        match self {
            Format::Png => "PNG",
            Format::Jpg => "JPG",
            Format::Psd => "PSD",
            Format::Webp => "WebP",
            Format::Koma => ".koma",
        }
    }

    /// What the server's Optimizar is asked for (`opt`), when it is: WebP always, PNG and JPG when chosen, a PSD never.
    pub fn opt(self, optimize: bool) -> Option<&'static str> {
        match self {
            Format::Webp => Some("webp"),
            Format::Png | Format::Jpg if optimize => Some(self.ext()),
            _ => None,
        }
    }
}

/// «82 MB → 19 MB, la misma calidad»: what Optimizar saved, said at the end of an export (None: nothing measured).
pub fn saved_line(before: u64, after: u64) -> Option<String> {
    (before > 0 && after > 0).then(|| format!("{} → {}, la misma calidad", library::bytes_es(before), library::bytes_es(after)))
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Dest {
    #[default]
    Folder,
    Zip,
}

/// The sheet's last choices, kept on this device.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Last {
    pub lang: String,
    pub format: Format,
    pub dest: Dest,
    pub parent: String,
    /// From a page, the whole chapter was chosen.
    pub whole: bool,
    /// Optimizar: PNG and JPG as small as they can be without visible loss (WebP always is).
    pub optimize: bool,
}

// ---- what goes out and under what name

/// A page on its way out: what to ask the server for and the name it takes.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub page: String,
    pub layer: String,
    pub name: String,
}

/// The name of the page at `at` (from 0) of `total`: zero-padded so any sorted list keeps the reading order.
pub fn page_name(at: usize, total: usize, format: Format) -> String {
    let width = total.to_string().len().max(3);
    format!("{:0width$}.{}", at + 1, format.ext())
}

/// What goes out, in the chapter's reading order: a page keeps its number whichever else goes with it. A language's
/// page with no PSD yet is its raw (what the page shows); a PSD format leaves out a page that has none.
pub fn plan(pages: &[PageStatus], only: Option<&str>, lang: &str, format: Format) -> Vec<Item> {
    if format == Format::Koma {
        // (one file, made by the server from the chapter's own files: or that page's)
        return if pages.is_empty() { vec![] } else { vec![Item { page: only.unwrap_or_default().to_string(), layer: "koma".into(), name: "proyecto.koma".into() }] };
    }
    pages
        .iter()
        .enumerate()
        .filter(|(_, p)| only.is_none_or(|o| o == p.page))
        .filter(|(_, p)| format != Format::Psd || p.mask)
        .map(|(i, p)| {
            let layer = match format {
                Format::Psd => "psd",
                _ if lang == RAW || !p.mask => RAW,
                _ => lang,
            };
            Item { page: p.page.clone(), layer: layer.to_string(), name: page_name(i, pages.len(), format) }
        })
        .collect()
}

/// What the sheet says isn't ready of what would go out.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct NotReady {
    pub pages: usize,
    pub unapproved: usize,
    /// Waiting for Manga LaMa: its text lies over the raw's letters until the clean lands.
    pub waiting: usize,
    /// With no PSD yet.
    pub unprepared: usize,
}

/// `langs`: the work's target languages. The raws are always ready. A PSD holds every language: a page is approved when
/// all of them are.
pub fn not_ready(c: &Chapter, langs: &[String], only: Option<&str>, lang: &str, format: Format) -> NotReady {
    let mut n = NotReady::default();
    if format == Format::Koma {
        // (a project carries the work as it is, finished or not)
        return n;
    }
    if format != Format::Psd && lang == RAW {
        n.pages = c.pages.iter().filter(|p| only.is_none_or(|o| o == p.page)).count();
        return n;
    }
    // (the base has no approval of its own and nothing waits in it; the clean page, Limpieza's)
    let want: Vec<&str> = match lang {
        _ if format == Format::Psd => langs.iter().map(String::as_str).collect(),
        UP => vec![],
        l => vec![l],
    };
    for p in c.pages.iter().filter(|p| only.is_none_or(|o| o == p.page)) {
        n.pages += 1;
        let ok = |l: &&str| c.reviews.get(&p.page).and_then(|r| r.get(*l)).is_some_and(|s| s == "approved");
        if !p.mask {
            n.unprepared += 1;
        } else if lang != UP && c.waiting.get(&p.page).copied().unwrap_or(0) > 0 {
            n.waiting += 1;
        }
        if !want.iter().all(ok) {
            n.unapproved += 1;
        }
    }
    n
}

/// The sheet's one line on it, when something isn't ready.
pub fn not_ready_line(n: &NotReady, format: Format) -> Option<String> {
    let one = n.pages == 1;
    let count = |c: usize| if one { String::new() } else { format!("{c} ") };
    let mut parts = vec![];
    if n.unapproved > 0 {
        parts.push(format!("{}sin aprobar", count(n.unapproved)));
    }
    if n.waiting > 0 {
        let lost = if format == Format::Psd { "" } else { ", sin esos textos" };
        parts.push(format!("{}esperando a Manga LaMa{lost}", count(n.waiting)));
    }
    if n.unprepared > 0 {
        let then = match (format == Format::Psd, one) {
            (true, true) => "sin PSD, no sale",
            (true, false) => "sin PSD, no salen",
            (false, true) => "sin preparar, sale como raw",
            (false, false) => "sin preparar, salen como raw",
        };
        parts.push(format!("{}{then}", count(n.unprepared)));
    }
    if parts.is_empty() {
        return None;
    }
    let joined = match parts.len() {
        1 => parts.remove(0),
        _ => {
            let last = parts.pop().unwrap_or_default();
            format!("{} y {last}", parts.join(", "))
        }
    };
    Some(if one { format!("Esta página está {joined}.") } else { format!("De {}: {joined}.", library::plural(n.pages, "página", "páginas")) })
}

/// A name any disk takes: no separators or marks Windows refuses, no dots or spaces at its end, not a device's name.
pub fn safe_name(s: &str) -> String {
    let clean: String = s.chars().map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { ' ' } else { c }).collect();
    let name = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    let name = name.trim_end_matches(['.', ' ']).to_string();
    let upper = name.to_uppercase();
    let device = ["CON", "PRN", "AUX", "NUL"].contains(&upper.as_str())
        || (upper.len() == 4 && (upper.starts_with("COM") || upper.starts_with("LPT")) && upper.ends_with(|c: char| c.is_ascii_digit()));
    if name.is_empty() || device { format!("Capikoma {name}").trim().to_string() } else { name }
}

/// What the export is called on disk, without an extension: the work, the chapter, the language; with a page, its number.
pub fn stem(title: &str, chapter: &str, lang: &str, format: Format, item: Option<&Item>) -> String {
    let mut s = format!("{title} {}", chapter.replace('/', " "));
    if format != Format::Psd && format != Format::Koma {
        s.push(' ');
        s.push_str(lang);
    }
    if let Some(i) = item {
        s.push(' ');
        s.push_str(i.name.split('.').next().unwrap_or_default());
    }
    safe_name(&s)
}

/// `stem.ext`, or `stem (2).ext` and on if that is taken: an export never lands on another's files.
pub fn free_name(stem: &str, ext: &str, taken: impl Fn(&str) -> bool) -> String {
    let dot = if ext.is_empty() { String::new() } else { format!(".{ext}") };
    let mut name = format!("{stem}{dot}");
    let mut n = 1;
    while taken(&name) {
        n += 1;
        name = format!("{stem} ({n}){dot}");
    }
    name
}

// ---- the sheet

/// What the sheet reads when it opens.
#[derive(Debug, Clone, PartialEq)]
pub struct Info {
    pub project: Project,
    pub chapter: Chapter,
}

/// The sheet.
#[derive(Debug, Clone, PartialEq)]
pub struct Sheet {
    pub work: String,
    pub chapter: String,
    /// Only this page.
    pub page: Option<String>,
    pub info: Load<Arc<Info>>,
    pub lang: String,
    pub format: Format,
    pub dest: Dest,
    pub parent: String,
    pub optimize: bool,
    /// What Exportar couldn't do, in its place.
    pub err: String,
    /// The page it was opened from (Esta página or El capítulo, `page` the one chosen).
    pub here: Option<String>,
}

impl Sheet {
    pub fn new(work: &str, chapter: &str, page: Option<&str>, last: &Last) -> Sheet {
        Sheet {
            work: work.to_string(),
            chapter: chapter.to_string(),
            page: page.filter(|_| !last.whole).map(str::to_string),
            info: Load::Loading,
            lang: last.lang.clone(),
            format: last.format,
            dest: last.dest,
            parent: last.parent.clone(),
            optimize: last.optimize,
            err: String::new(),
            here: page.map(str::to_string),
        }
    }

    /// The sheet's read answered: the last language used if the work has it, else its first.
    pub fn read(&mut self, info: Info) {
        let opts = langs_of(&info.project);
        if !opts.iter().any(|(l, _)| *l == self.lang) {
            self.lang = opts.first().map(|(l, _)| l.clone()).unwrap_or_else(|| RAW.to_string());
        }
        self.info = Load::Ready(Arc::new(info));
    }

    pub fn items(&self) -> Vec<Item> {
        self.info.ready().map_or(vec![], |i| plan(&i.chapter.pages, self.page.as_deref(), &self.lang, self.format))
    }

    pub fn not_ready(&self) -> NotReady {
        self.info.ready().map_or(NotReady::default(), |i| not_ready(&i.chapter, &i.project.langs, self.page.as_deref(), &self.lang, self.format))
    }

    /// Why Exportar can't go, in words (the line below the choices says it too).
    pub fn empty_why(&self) -> Option<&'static str> {
        let info = self.info.ready()?;
        if info.chapter.pages.is_empty() {
            return Some("Este capítulo no tiene páginas.");
        }
        if self.page.is_some() && !info.chapter.pages.iter().any(|p| Some(&p.page) == self.page.as_ref()) {
            return Some("Esta página ya no está en el capítulo.");
        }
        self.items().is_empty().then_some("Ninguna página tiene PSD todavía.")
    }

    /// What the export is called on disk, without an extension.
    pub fn stem(&self, title: &str) -> String {
        let label = match self.lang.as_str() {
            CLEAN => "limpia",
            UP => "escalada",
            l => l,
        };
        let items = self.items();
        stem(title, &self.chapter, label, self.format, if self.page.is_some() { items.first() } else { None })
    }

    /// The choices as they stay for the next one.
    pub fn last(&self) -> Last {
        // (the scope is a page's choice: an export from the chapter leaves what a page chose as it was)
        let whole = match &self.here {
            Some(_) => self.page.is_none(),
            None => false,
        };
        Last { lang: self.lang.clone(), format: self.format, dest: self.dest, parent: self.parent.clone(), whole, optimize: self.optimize }
    }
}

/// A language's name for the sheet, by its code.
pub fn lang_es(code: &str) -> String {
    match code {
        "es" => "Español".into(),
        "en" => "Inglés".into(),
        "pt" => "Portugués".into(),
        "ja" => "Japonés".into(),
        "ko" => "Coreano".into(),
        "zh" => "Chino".into(),
        c => c.to_uppercase(),
    }
}

/// The languages to choose from: the work's target languages, then the raws. (code, what it says)
pub fn langs_of(p: &Project) -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = p.langs.iter().map(|l| (l.clone(), lang_es(l))).collect();
    v.push((CLEAN.to_string(), "Limpia".to_string()));
    v.push((UP.to_string(), "Escalada".to_string()));
    v.push((RAW.to_string(), "Raw".to_string()));
    v
}

// ---- the job

#[derive(Debug, Clone, PartialEq)]
pub enum Stage {
    /// Waiting for what the person just did to reach the server.
    Saving,
    Running,
    Failed(String),
}

/// A finished page of a ZIP on its way: what its central directory needs.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub name: String,
    pub crc: u32,
    pub size: u64,
    pub offset: u64,
}

/// An export in Trabajos.
#[derive(Debug, Clone)]
pub struct Export {
    pub id: u64,
    pub work: String,
    pub chapter: String,
    /// Its name in the panel (the work's title and the chapter).
    pub place: String,
    pub format: Format,
    pub dest: Dest,
    pub single: bool,
    pub optimize: bool,
    /// Optimizar's sizes of the pages done: the server's picture and the file written.
    pub before: u64,
    pub after: u64,
    pub items: Vec<Item>,
    pub done: usize,
    /// Where it ends up, and where it is until it's whole.
    pub path: PathBuf,
    pub stage: Stage,
    pub cancel: Arc<AtomicBool>,
    pub entries: Vec<Entry>,
    pub asked: Instant,
    /// Time spent on it (ms), over the retries.
    pub ms: f64,
    pub run_at: Option<Instant>,
}

impl Export {
    pub fn tmp(&self) -> PathBuf {
        tmp_of(&self.path)
    }

    pub fn doing(&self) -> String {
        match &self.stage {
            Stage::Saving => "Esperando a que se guarde lo último".to_string(),
            Stage::Running if self.items.len() == 1 => format!("Exportando la página en {}", self.format.word()),
            Stage::Running => format!("Exportando {} de {}", (self.done + 1).min(self.items.len()), library::plural(self.items.len(), "página", "páginas")),
            Stage::Failed(_) => format!("Exportación detenida en {} de {}", (self.done + 1).min(self.items.len()), self.items.len()),
        }
    }

    pub fn failed(&self) -> bool {
        matches!(self.stage, Stage::Failed(_))
    }

    /// One line of usage data: how many pages, the format, how long, how it ended. No paths and no names.
    pub fn telemetry(&self, result: &'static str, why: Option<&str>) {
        let mut e = crate::telemetry::Ev::new("export")
            .s("kind", self.format.ext())
            .s(
                "where",
                if self.single {
                    "page"
                } else if self.dest == Dest::Zip {
                    "zip"
                } else {
                    "folder"
                },
            )
            .s("result", result);
        e = e.n("n", self.items.len() as f64).n("ms", self.ms);
        if let Some(w) = why {
            e = e.s("cat", crate::telemetry::category(w));
        }
        crate::telemetry::record(e);
    }
}

/// `x.zip` is `x.zip.parte` until it's whole: a name nobody uploads by mistake.
pub fn tmp_of(path: &std::path::Path) -> PathBuf {
    let mut s = path.as_os_str().to_os_string();
    s.push(".parte");
    PathBuf::from(s)
}

/// What the app keeps of this PC's exports.
#[derive(Debug, Default)]
pub struct Exports {
    pub list: BTreeMap<u64, Export>,
    pub next: u64,
}

impl Exports {
    pub fn active(&self) -> impl Iterator<Item = &Export> {
        self.list.values().filter(|e| !e.failed())
    }

    pub fn errors(&self) -> impl Iterator<Item = &Export> {
        self.list.values().filter(|e| e.failed())
    }
}

/// What a run says on its way.
#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    /// `sizes`: Optimizar's before and after of that page.
    Page { done: usize, entry: Option<Entry>, sizes: Option<(u64, u64)> },
    Failed { why: String },
    Finished,
    Canceled,
}

/// A page that couldn't be fetched, in the words a person reads: `page` is its name in the chapter.
pub fn fetch_why(e: &crate::api::ApiError, page: &str) -> String {
    match e.status {
        0 => "Sin conexión con el servidor.".to_string(),
        401 => "Tu sesión terminó: vuelve a entrar y pulsa Reintentar.".to_string(),
        404 => format!("La página {page} ya no está en el capítulo."),
        409 => format!("La página {page} ya no tiene PSD."),
        503 => format!("El servidor no tuvo lista la página {page}."),
        500.. => "El servidor falló al enviar la página. Pulsa Reintentar en unos minutos.".to_string(),
        _ => e.to_string(),
    }
}

/// A file that couldn't be written, in the words a person reads.
pub fn disk_why(e: &std::io::Error) -> String {
    match e.kind() {
        std::io::ErrorKind::StorageFull | std::io::ErrorKind::QuotaExceeded => "El disco está lleno.".to_string(),
        std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::ReadOnlyFilesystem => "No hay permiso para escribir en esa carpeta.".to_string(),
        std::io::ErrorKind::NotFound => "La carpeta ya no existe.".to_string(),
        _ => "No se pudo escribir el archivo. Prueba en otra carpeta.".to_string(),
    }
}

// ---- a ZIP, as it goes: every page stored as it is (pictures don't compress further), written as it arrives

const NEEDS_64: u64 = 0xFFFF_FFFF;

static CRC: [u32; 256] = {
    let mut t = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            k += 1;
        }
        t[i] = c;
        i += 1;
    }
    t
};

/// The running CRC-32 of a page (from `!0`; the end is `!crc`).
pub fn crc_more(mut crc: u32, bytes: &[u8]) -> u32 {
    for b in bytes {
        crc = CRC[((crc ^ *b as u32) & 0xFF) as usize] ^ (crc >> 8);
    }
    crc
}

/// A date for a ZIP entry (MS-DOS: time, date), from ms since the epoch in UTC.
pub fn dos_time(ms: u64) -> (u16, u16) {
    let secs = ms / 1000;
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    // (days to a civil date: Howard Hinnant's algorithm)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    let time = (((rem / 3600) << 11) | (((rem % 3600) / 60) << 5) | ((rem % 60) / 2)) as u16;
    let date = (((y - 1980).max(0) << 9) | (m << 5) | d) as u16;
    (time, date)
}

/// A page's local header, sizes known or zero until they are (`local_sizes` patches them).
pub fn local_header(name: &str, stamp: (u16, u16), crc: u32, size: u32) -> Vec<u8> {
    let mut v = Vec::with_capacity(30 + name.len());
    v.extend(0x0403_4B50u32.to_le_bytes());
    v.extend(20u16.to_le_bytes());
    v.extend(0u16.to_le_bytes());
    v.extend(0u16.to_le_bytes());
    v.extend(stamp.0.to_le_bytes());
    v.extend(stamp.1.to_le_bytes());
    v.extend(crc.to_le_bytes());
    v.extend(size.to_le_bytes());
    v.extend(size.to_le_bytes());
    v.extend((name.len() as u16).to_le_bytes());
    v.extend(0u16.to_le_bytes());
    v.extend(name.as_bytes());
    v
}

/// Where a local header's CRC and sizes go, from its start.
pub const LOCAL_SIZES_AT: u64 = 14;

/// The end of a ZIP: its central directory, and the ZIP64 records when it passes 4 GB or 65,535 pages. `at`: where it starts.
pub fn central(entries: &[Entry], at: u64, stamp: (u16, u16)) -> Vec<u8> {
    let mut v = vec![];
    for e in entries {
        let far = e.offset >= NEEDS_64;
        v.extend(0x0201_4B50u32.to_le_bytes());
        v.extend((if far { 45u16 } else { 20u16 }).to_le_bytes());
        v.extend((if far { 45u16 } else { 20u16 }).to_le_bytes());
        v.extend(0u16.to_le_bytes());
        v.extend(0u16.to_le_bytes());
        v.extend(stamp.0.to_le_bytes());
        v.extend(stamp.1.to_le_bytes());
        v.extend(e.crc.to_le_bytes());
        v.extend((e.size as u32).to_le_bytes());
        v.extend((e.size as u32).to_le_bytes());
        v.extend((e.name.len() as u16).to_le_bytes());
        v.extend((if far { 12u16 } else { 0u16 }).to_le_bytes());
        v.extend(0u16.to_le_bytes());
        v.extend(0u16.to_le_bytes());
        v.extend(0u16.to_le_bytes());
        v.extend(0u32.to_le_bytes());
        v.extend((e.offset.min(NEEDS_64) as u32).to_le_bytes());
        v.extend(e.name.as_bytes());
        if far {
            v.extend(1u16.to_le_bytes());
            v.extend(8u16.to_le_bytes());
            v.extend(e.offset.to_le_bytes());
        }
    }
    let size = v.len() as u64;
    let n = entries.len() as u64;
    if at >= NEEDS_64 || n >= 0xFFFF {
        let end64 = at + size;
        v.extend(0x0606_4B50u32.to_le_bytes());
        v.extend(44u64.to_le_bytes());
        v.extend(45u16.to_le_bytes());
        v.extend(45u16.to_le_bytes());
        v.extend(0u32.to_le_bytes());
        v.extend(0u32.to_le_bytes());
        v.extend(n.to_le_bytes());
        v.extend(n.to_le_bytes());
        v.extend(size.to_le_bytes());
        v.extend(at.to_le_bytes());
        v.extend(0x0706_4B50u32.to_le_bytes());
        v.extend(0u32.to_le_bytes());
        v.extend(end64.to_le_bytes());
        v.extend(1u32.to_le_bytes());
    }
    v.extend(0x0605_4B50u32.to_le_bytes());
    v.extend(0u16.to_le_bytes());
    v.extend(0u16.to_le_bytes());
    v.extend((n.min(0xFFFF) as u16).to_le_bytes());
    v.extend((n.min(0xFFFF) as u16).to_le_bytes());
    v.extend((size.min(NEEDS_64) as u32).to_le_bytes());
    v.extend((at.min(NEEDS_64) as u32).to_le_bytes());
    v.extend(0u16.to_le_bytes());
    v
}

/// A picture as another format, off the frame: `bytes` in, the file's bytes out, one page held at a time.
pub fn transcode(bytes: &[u8], format: Format) -> Result<Vec<u8>, String> {
    use image::ImageDecoder;
    let bad = |_| "El servidor envió una imagen que no se puede leer.".to_string();
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|_| "El servidor envió una imagen que no se puede leer.".to_string())?;
    // (a webtoon's long strip: the decoder's default limit is about a shorter page than these)
    reader.no_limits();
    let dec = reader.into_decoder().map_err(bad)?;
    let (w, h) = dec.dimensions();
    if format == Format::Jpg && (w > JPG_MAX_SIDE || h > JPG_MAX_SIDE) {
        return Err(format!("Una página de {w} por {h} píxeles no cabe en un JPG: expórtala en PNG."));
    }
    let img = image::DynamicImage::from_decoder(dec).map_err(bad)?;
    let mut out = Vec::with_capacity(bytes.len() / 2);
    let enc = "No se pudo convertir la página a ese formato. Expórtala en PNG.".to_string();
    match format {
        Format::Jpg => {
            // (a picture with transparency on the white of a page)
            let rgb = if img.color().has_alpha() {
                let rgba = img.to_rgba8();
                let mut rgb = image::RgbImage::new(w, h);
                for (from, to) in rgba.pixels().zip(rgb.pixels_mut()) {
                    let a = from[3] as u32;
                    *to = image::Rgb([0, 1, 2].map(|i| ((from[i] as u32 * a + 255 * (255 - a) + 127) / 255) as u8));
                }
                rgb
            } else {
                img.to_rgb8()
            };
            drop(img);
            let e = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, JPG_QUALITY);
            rgb.write_with_encoder(e).map_err(|_| enc)?;
        }
        // (the server sends WebP itself, optimized: this is only if it ever didn't)
        Format::Webp => {
            img.write_with_encoder(image::codecs::webp::WebPEncoder::new_lossless(&mut out)).map_err(|_| enc)?;
        }
        _ => {
            img.write_with_encoder(image::codecs::png::PngEncoder::new(&mut out)).map_err(|_| enc)?;
        }
    }
    Ok(out)
}

/// Whether what the server sends (`mime`) already is the format asked: it goes to the disk as it is.
pub fn same_format(mime: &str, format: Format) -> bool {
    match format {
        Format::Png => mime == "image/png",
        Format::Jpg => mime == "image/jpeg",
        Format::Webp => mime == "image/webp",
        Format::Psd | Format::Koma => true,
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub use run::{Run, go};

#[cfg(not(target_arch = "wasm32"))]
mod run {
    use std::io::SeekFrom;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use futures_util::StreamExt;
    use tokio::io::{AsyncSeekExt, AsyncWriteExt};

    use super::{Dest, Entry, Format, Item, Step};
    use crate::api::Client;

    /// What a run needs: from page `from` of `items`, to `tmp`, then `path`. A retry is another of these.
    pub struct Run {
        pub work: String,
        pub chapter: String,
        pub items: Vec<Item>,
        pub from: usize,
        pub format: Format,
        pub dest: Dest,
        pub single: bool,
        pub optimize: bool,
        pub tmp: PathBuf,
        pub path: PathBuf,
        pub cancel: Arc<AtomicBool>,
        pub entries: Vec<Entry>,
    }

    /// What stopped a page.
    #[derive(Debug, PartialEq)]
    enum Stop {
        Canceled,
        Why(String),
    }

    /// How long the server may stay silent: longer than it waits for a page's work, then it's gone (a connection that
    /// hangs says nothing by itself).
    const SILENCE: u32 = 150;
    /// The page's wait and then Optimizar's (the server gives it 600 s).
    const OPTIMIZE_SILENCE: u32 = 150 + 600;

    /// `fut` waited for with Cancelar heard every second, and no longer than `SILENCE` seconds.
    async fn patient<T>(fut: impl std::future::Future<Output = T>, cancel: &AtomicBool, silence: u32) -> Result<T, Stop> {
        tokio::pin!(fut);
        for _ in 0..silence {
            if let Ok(v) = tokio::time::timeout(std::time::Duration::from_secs(1), &mut fut).await {
                return Ok(v);
            }
            if cancel.load(Ordering::Relaxed) {
                return Err(Stop::Canceled);
            }
        }
        Err(Stop::Why("Sin conexión con el servidor.".to_string()))
    }

    fn disk(e: std::io::Error) -> Stop {
        log::warn!("export: {e}");
        Stop::Why(super::disk_why(&e))
    }

    /// The export from where it stands, each step to `say`.
    pub async fn go(c: Client, mut r: Run, say: impl Fn(Step)) {
        match pages(&c, &mut r, &say).await {
            Ok(()) => say(Step::Finished),
            Err(Stop::Canceled) => {
                clean(&r).await;
                say(Step::Canceled);
            }
            Err(Stop::Why(why)) => say(Step::Failed { why }),
        }
    }

    /// A canceled export leaves nothing: its files and its own folder, which nobody else's files went into.
    async fn clean(r: &Run) {
        if r.dest == Dest::Folder && !r.single {
            for i in &r.items {
                let _ = tokio::fs::remove_file(r.tmp.join(&i.name)).await;
                let _ = tokio::fs::remove_file(part_of(&r.tmp.join(&i.name))).await;
            }
            let _ = tokio::fs::remove_dir(&r.tmp).await;
        } else {
            let _ = tokio::fs::remove_file(&r.tmp).await;
        }
    }

    fn part_of(p: &Path) -> PathBuf {
        super::tmp_of(p)
    }

    async fn pages(c: &Client, r: &mut Run, say: &impl Fn(Step)) -> Result<(), Stop> {
        let stamp = super::dos_time(crate::library::now_ms());
        let zip = r.dest == Dest::Zip && !r.single;
        let mut out = None;
        if zip {
            // (a retry: back to the end of the last whole page)
            let end = r.entries.last().map_or(0, |e| e.offset + 30 + e.name.len() as u64 + e.size);
            if let Some(dir) = r.tmp.parent() {
                tokio::fs::create_dir_all(dir).await.map_err(disk)?;
            }
            let mut f = tokio::fs::OpenOptions::new().create(true).write(true).truncate(false).open(&r.tmp).await.map_err(disk)?;
            f.set_len(end).await.map_err(disk)?;
            f.seek(SeekFrom::Start(end)).await.map_err(disk)?;
            out = Some(f);
        } else if !r.single {
            tokio::fs::create_dir_all(&r.tmp).await.map_err(disk)?;
        }
        for at in r.from..r.items.len() {
            if r.cancel.load(Ordering::Relaxed) {
                return Err(Stop::Canceled);
            }
            let item = r.items[at].clone();
            let (entry, sizes) = match &mut out {
                Some(f) => {
                    let (e, sizes) = into_zip(c, r, &item, f, stamp).await?;
                    r.entries.push(e.clone());
                    (Some(e), sizes)
                }
                None => {
                    let to = if r.single { r.tmp.clone() } else { r.tmp.join(&item.name) };
                    (None, into_file(c, r, &item, &to).await?)
                }
            };
            say(Step::Page { done: at + 1, entry, sizes });
        }
        if let Some(mut f) = out {
            let at = f.stream_position().await.map_err(disk)?;
            f.write_all(&super::central(&r.entries, at, stamp)).await.map_err(disk)?;
            f.flush().await.map_err(disk)?;
        }
        if r.cancel.load(Ordering::Relaxed) {
            return Err(Stop::Canceled);
        }
        tokio::fs::rename(&r.tmp, &r.path).await.map_err(disk)?;
        Ok(())
    }

    /// One page's answer, and what it is.
    async fn fetch(c: &Client, r: &Run, item: &Item) -> Result<reqwest::Response, Stop> {
        // (Optimizar on the server can take a minute on a long page: as long as its own limit)
        if r.format == Format::Koma {
            let pages: Vec<String> = if item.page.is_empty() { vec![] } else { vec![item.page.clone()] };
            return patient(c.export_koma(&r.work, &r.chapter, &pages), &r.cancel, SILENCE).await?.map_err(|e| Stop::Why(super::fetch_why(&e, &item.page)));
        }
        let opt = r.format.opt(r.optimize);
        let silence = if opt.is_some() { OPTIMIZE_SILENCE } else { SILENCE };
        patient(c.export_page(&r.work, &r.chapter, &item.page, &item.layer, opt), &r.cancel, silence).await?.map_err(|e| Stop::Why(super::fetch_why(&e, &item.page)))
    }

    /// Where a page's bytes go, counted on their way.
    struct Sink<'a> {
        file: &'a mut tokio::fs::File,
        crc: u32,
        size: u64,
    }

    impl Sink<'_> {
        async fn put(&mut self, b: &[u8]) -> Result<(), Stop> {
            self.crc = super::crc_more(self.crc, b);
            self.size += b.len() as u64;
            self.file.write_all(b).await.map_err(disk)
        }
    }

    /// The answer as a file of the format asked, into `sink`: what already is goes a chunk at a time; what isn't is held,
    /// that one page, while it's converted off the frame. Optimizar's before and after, when the server optimized it.
    async fn deliver(res: reqwest::Response, r: &Run, sink: &mut Sink<'_>) -> Result<Option<(u64, u64)>, Stop> {
        let mime = res.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or_default().to_string();
        let before = res.headers().get("x-capikoma-before").and_then(|v| v.to_str().ok()).and_then(|v| v.parse::<u64>().ok());
        let start = sink.size;
        let net = |e: reqwest::Error| {
            log::warn!("export: {e}");
            Stop::Why("Sin conexión con el servidor.".to_string())
        };
        let same = super::same_format(&mime, r.format);
        let mut whole = Vec::new();
        let mut body = res.bytes_stream();
        while let Some(chunk) = patient(body.next(), &r.cancel, SILENCE).await? {
            if r.cancel.load(Ordering::Relaxed) {
                return Err(Stop::Canceled);
            }
            let chunk = chunk.map_err(net)?;
            if same {
                sink.put(&chunk).await?;
            } else {
                whole.extend_from_slice(&chunk);
            }
        }
        if !same {
            let format = r.format;
            let bytes =
                tokio::task::spawn_blocking(move || super::transcode(&whole, format)).await.map_err(|e| Stop::Why(e.to_string()))?.map_err(Stop::Why)?;
            sink.put(&bytes).await?;
        }
        Ok(before.map(|b| (b, sink.size - start)))
    }

    async fn into_file(c: &Client, r: &Run, item: &Item, to: &Path) -> Result<Option<(u64, u64)>, Stop> {
        let res = fetch(c, r, item).await?;
        // (a single page: `to` is already the `.parte`)
        let part = if r.single { to.to_path_buf() } else { part_of(to) };
        if let Some(dir) = part.parent() {
            tokio::fs::create_dir_all(dir).await.map_err(disk)?;
        }
        let mut f = tokio::fs::File::create(&part).await.map_err(disk)?;
        let sizes = match deliver(res, r, &mut Sink { file: &mut f, crc: !0, size: 0 }).await {
            Ok(s) => s,
            Err(e) => {
                drop(f);
                let _ = tokio::fs::remove_file(&part).await;
                return Err(e);
            }
        };
        f.flush().await.map_err(disk)?;
        drop(f);
        if !r.single {
            tokio::fs::rename(&part, to).await.map_err(disk)?;
        }
        Ok(sizes)
    }

    async fn into_zip(c: &Client, r: &Run, item: &Item, f: &mut tokio::fs::File, stamp: (u16, u16)) -> Result<(Entry, Option<(u64, u64)>), Stop> {
        let res = fetch(c, r, item).await?;
        let offset = f.stream_position().await.map_err(disk)?;
        f.write_all(&super::local_header(&item.name, stamp, 0, 0)).await.map_err(disk)?;
        let mut sink = Sink { file: f, crc: !0, size: 0 };
        let sizes = deliver(res, r, &mut sink).await?;
        let (crc, size) = (!sink.crc, sink.size);
        if size >= 0xFFFF_FFFF {
            return Err(Stop::Why(format!("La página {} pasa de 4 GB y no cabe en un ZIP: expórtala a una carpeta.", item.page)));
        }
        let end = f.stream_position().await.map_err(disk)?;
        f.seek(SeekFrom::Start(offset + super::LOCAL_SIZES_AT)).await.map_err(disk)?;
        let mut fields = Vec::with_capacity(12);
        fields.extend(crc.to_le_bytes());
        fields.extend((size as u32).to_le_bytes());
        fields.extend((size as u32).to_le_bytes());
        f.write_all(&fields).await.map_err(disk)?;
        f.seek(SeekFrom::Start(end)).await.map_err(disk)?;
        Ok((Entry { name: item.name.clone(), crc, size, offset }, sizes))
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[tokio::test]
        async fn a_silent_server_is_given_up_on_and_cancelar_is_heard() {
            let cancel = AtomicBool::new(false);
            assert_eq!(patient(async { 5 }, &cancel, 1).await, Ok(5));
            let silent = std::future::pending::<u8>();
            assert_eq!(patient(silent, &cancel, 1).await, Err(Stop::Why("Sin conexión con el servidor.".to_string())));
            cancel.store(true, Ordering::Relaxed);
            let silent = std::future::pending::<u8>();
            assert_eq!(patient(silent, &cancel, 100).await, Err(Stop::Canceled));
        }

        /// A stand-in server: each page's bytes, then a broken connection from `fail_at` on (a retry goes on past it).
        async fn stand_in(pages: Vec<Vec<u8>>, fail_at: Option<usize>) -> (String, Arc<std::sync::atomic::AtomicUsize>) {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let base = format!("http://{}/x", l.local_addr().unwrap());
            let asked = Arc::new(std::sync::atomic::AtomicUsize::new(0));
            let count = asked.clone();
            tokio::spawn(async move {
                let mut broke = false;
                loop {
                    let (mut s, _) = l.accept().await.unwrap();
                    let mut buf = vec![0u8; 4096];
                    let n = s.read(&mut buf).await.unwrap_or(0);
                    let head = String::from_utf8_lossy(&buf[..n]).to_string();
                    let at: usize = head.split("pg=p").nth(1).and_then(|r| r.split('&').next()).and_then(|v| v.parse().ok()).unwrap_or(0);
                    if Some(at) == fail_at && !broke {
                        broke = true;
                        // (half a page, then the connection gone)
                        let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: 1000\r\n\r\nxxxx").await;
                        continue;
                    }
                    count.fetch_add(1, Ordering::Relaxed);
                    let body = &pages[at];
                    // (Optimizar asked: the server says the picture's size before)
                    let before = if head.contains("&opt=png") { "x-capikoma-before: 1000\r\n" } else { "" };
                    let _ = s
                        .write_all(
                            format!("HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\n{before}Connection: close\r\n\r\n", body.len()).as_bytes(),
                        )
                        .await;
                    let _ = s.write_all(body).await;
                }
            });
            (base, asked)
        }

        fn run_of(dir: &Path, zip: bool, n: usize) -> Run {
            let items = (0..n).map(|i| Item { page: format!("p{i}"), layer: "es".into(), name: super::super::page_name(i, n, Format::Png) }).collect();
            let path = dir.join(if zip { "x.zip" } else { "x" });
            Run {
                work: "w".into(),
                chapter: "c".into(),
                items,
                from: 0,
                format: Format::Png,
                dest: if zip { Dest::Zip } else { Dest::Folder },
                single: false,
                optimize: false,
                tmp: super::super::tmp_of(&path),
                path,
                cancel: Default::default(),
                entries: vec![],
            }
        }

        async fn go_collect(c: &Client, r: Run) -> Vec<Step> {
            let steps = Arc::new(std::sync::Mutex::new(vec![]));
            let s = steps.clone();
            go(c.clone(), r, move |st| s.lock().unwrap().push(st)).await;
            Arc::try_unwrap(steps).unwrap().into_inner().unwrap()
        }

        /// Broken halfway: the page isn't left half written, the pages before aren't asked for again, a ZIP stays whole.
        #[tokio::test]
        async fn a_failure_then_a_retry_goes_on_from_there() {
            for zip in [false, true] {
                let dir = std::env::temp_dir().join(format!("capikoma-export-unit-{zip}-{}", std::process::id()));
                let _ = std::fs::remove_dir_all(&dir);
                std::fs::create_dir_all(&dir).unwrap();
                let pages: Vec<Vec<u8>> = (0..5).map(|i| vec![i as u8 + 1; 70_000 + i * 1000]).collect();
                let (base, asked) = stand_in(pages.clone(), Some(3)).await;
                let c = Client::new(&base, None);
                let mut r = run_of(&dir, zip, 5);
                let steps = go_collect(&c, run_of(&dir, zip, 5)).await;
                assert_eq!(steps.iter().filter(|s| matches!(s, Step::Page { .. })).count(), 3);
                assert_eq!(steps.last(), Some(&Step::Failed { why: "Sin conexión con el servidor.".to_string() }));
                assert!(!r.path.exists() && r.tmp.exists(), "not whole yet: not under its name");
                assert_eq!(asked.load(Ordering::Relaxed), 3);
                r.from = 3;
                r.entries = steps.iter().filter_map(|s| if let Step::Page { entry, .. } = s { entry.clone() } else { None }).collect();
                let again = go_collect(&c, r).await;
                assert_eq!(again.last(), Some(&Step::Finished));
                assert_eq!(asked.load(Ordering::Relaxed), 5, "only the pages left");
                let path = dir.join(if zip { "x.zip" } else { "x" });
                assert!(!super::super::tmp_of(&path).exists());
                if zip {
                    let z = std::fs::read(&path).unwrap();
                    let list = crate::archive::list(&mut z.as_slice(), "x.zip").unwrap();
                    assert_eq!(list.len(), 5);
                    for (e, p) in list.iter().zip(&pages) {
                        assert_eq!(&crate::archive::read(&mut z.as_slice(), e).unwrap(), p, "{}", e.path);
                    }
                } else {
                    for (i, p) in pages.iter().enumerate() {
                        assert_eq!(&std::fs::read(path.join(format!("00{}.png", i + 1))).unwrap(), p);
                    }
                }
                std::fs::remove_dir_all(&dir).unwrap();
            }
        }

        #[tokio::test]
        async fn optimizar_asks_the_server_and_counts_before_and_after() {
            let pages: Vec<Vec<u8>> = (0..2).map(|i| vec![i as u8; 300 + i * 100]).collect();
            let (base, _) = stand_in(pages, None).await;
            let c = Client::new(&base, None);
            let dir = std::env::temp_dir().join(format!("capikoma-exp-opt-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            for (zip, optimize) in [(false, true), (true, true), (false, false)] {
                let _ = std::fs::remove_dir_all(&dir);
                let mut r = run_of(&dir, zip, 2);
                r.optimize = optimize;
                let steps = go_collect(&c, r).await;
                let sizes: Vec<_> = steps.iter().filter_map(|s| if let Step::Page { sizes, .. } = s { Some(*sizes) } else { None }).collect();
                let want = if optimize { vec![Some((1000, 300)), Some((1000, 400))] } else { vec![None, None] };
                assert_eq!(sizes, want, "zip {zip}, optimize {optimize}");
            }
            assert_eq!(Format::Png.opt(false), None);
            assert_eq!(Format::Jpg.opt(true), Some("jpg"));
            assert_eq!(Format::Webp.opt(false), Some("webp"), "WebP is always optimized");
            assert_eq!(Format::Psd.opt(true), None);
            assert_eq!(super::super::saved_line(82_000_000, 19_000_000).as_deref(), Some("82.0 MB → 19.0 MB, la misma calidad"));
            assert_eq!(super::super::saved_line(0, 0), None);
            let _ = std::fs::remove_dir_all(&dir);
        }

        #[tokio::test]
        async fn canceled_leaves_nothing() {
            let dir = std::env::temp_dir().join(format!("capikoma-export-cancel-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let (base, _) = stand_in(vec![vec![1; 100]; 3], None).await;
            let c = Client::new(&base, None);
            for zip in [false, true] {
                let r = run_of(&dir, zip, 3);
                r.cancel.store(true, Ordering::Relaxed);
                assert_eq!(go_collect(&c, r).await, [Step::Canceled]);
                assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
            }
            std::fs::remove_dir_all(&dir).unwrap();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(name: &str, psd: bool) -> PageStatus {
        serde_json::from_value(serde_json::json!({"page": name, "mask": psd})).unwrap()
    }

    fn project(langs: &[&str], base: &str) -> Project {
        serde_json::from_value(serde_json::json!({"id": "w", "langs": langs, "base_lang": base})).unwrap()
    }

    fn chapter(names: &[&str]) -> Chapter {
        Chapter { pages: names.iter().map(|n| page(n, true)).collect(), ..Chapter::default() }
    }

    #[test]
    fn names_are_zero_padded_for_any_length() {
        assert_eq!(page_name(0, 30, Format::Png), "001.png");
        assert_eq!(page_name(29, 30, Format::Jpg), "030.jpg");
        assert_eq!(page_name(999, 1000, Format::Psd), "1000.psd");
        assert_eq!(page_name(0, 1000, Format::Png), "0001.png", "a thousand pages: all with four digits");
        let mut names: Vec<String> = (0..1200).map(|i| page_name(i, 1200, Format::Png)).collect();
        let want = names.clone();
        names.sort();
        assert_eq!(names, want, "sorted by name is reading order");
    }

    #[test]
    fn the_plan_follows_the_chapter_order_not_the_page_names() {
        let c = chapter(&["p010", "p002", "inserted", "p001"]);
        let v = plan(&c.pages, None, "es", Format::Png);
        let got: Vec<(&str, &str)> = v.iter().map(|i| (i.page.as_str(), i.name.as_str())).collect();
        assert_eq!(got, [("p010", "001.png"), ("p002", "002.png"), ("inserted", "003.png"), ("p001", "004.png")]);
        assert!(v.iter().all(|i| i.layer == "es"));
    }

    #[test]
    fn one_page_keeps_its_number() {
        let c = chapter(&["a", "b", "c"]);
        let v = plan(&c.pages, Some("c"), "es", Format::Jpg);
        assert_eq!(v, [Item { page: "c".into(), layer: "es".into(), name: "003.jpg".into() }]);
    }

    #[test]
    fn a_page_with_no_psd_goes_as_its_raw_or_not_at_all() {
        let mut c = chapter(&["a", "b", "c"]);
        c.pages[1].mask = false;
        let es = plan(&c.pages, None, "es", Format::Png);
        assert_eq!(es[1].layer, RAW);
        assert_eq!(es.len(), 3);
        let psd = plan(&c.pages, None, "es", Format::Psd);
        assert_eq!(psd.iter().map(|i| i.name.as_str()).collect::<Vec<_>>(), ["001.psd", "003.psd"], "the others keep their numbers");
        assert!(psd.iter().all(|i| i.layer == "psd"));
        assert!(plan(&c.pages, None, RAW, Format::Png).iter().all(|i| i.layer == RAW));
    }

    #[test]
    fn what_isnt_ready_is_counted_per_language() {
        let mut c = chapter(&["a", "b", "c", "d"]);
        c.pages[3].mask = false;
        c.reviews.insert("a".into(), BTreeMap::from([("es".to_string(), "approved".to_string())]));
        c.reviews.insert("b".into(), BTreeMap::from([("en".to_string(), "approved".to_string())]));
        c.waiting.insert("b".into(), 2);
        let langs = ["es".to_string(), "en".to_string()];
        assert_eq!(not_ready(&c, &langs, None, "es", Format::Png), NotReady { pages: 4, unapproved: 3, waiting: 1, unprepared: 1 });
        assert_eq!(not_ready(&c, &langs, None, RAW, Format::Png), NotReady { pages: 4, ..NotReady::default() }, "the raws are ready");
        assert_eq!(not_ready(&c, &langs, Some("a"), "es", Format::Png), NotReady { pages: 1, ..NotReady::default() });
        assert_eq!(not_ready(&c, &langs, None, RAW, Format::Psd).unapproved, 4, "a PSD holds every language: none has all of them approved");
    }

    #[test]
    fn the_line_says_it_in_one_sentence() {
        assert_eq!(not_ready_line(&NotReady { pages: 4, ..NotReady::default() }, Format::Png), None);
        assert_eq!(not_ready_line(&NotReady { pages: 30, unapproved: 5, ..NotReady::default() }, Format::Png).unwrap(), "De 30 páginas: 5 sin aprobar.");
        assert_eq!(
            not_ready_line(&NotReady { pages: 30, unapproved: 5, waiting: 2, unprepared: 1 }, Format::Jpg).unwrap(),
            "De 30 páginas: 5 sin aprobar, 2 esperando a Manga LaMa, sin esos textos y 1 sin preparar, salen como raw."
        );
        assert_eq!(not_ready_line(&NotReady { pages: 1, unapproved: 1, ..NotReady::default() }, Format::Png).unwrap(), "Esta página está sin aprobar.");
        let psd = not_ready_line(&NotReady { pages: 3, waiting: 1, unprepared: 1, ..NotReady::default() }, Format::Psd).unwrap();
        assert_eq!(psd, "De 3 páginas: 1 esperando a Manga LaMa y 1 sin PSD, no salen.");
        assert!(!psd.contains(['—', '–', '·', '→']));
    }

    #[test]
    fn names_any_disk_takes() {
        assert_eq!(safe_name("Obra: un/dos? <3> "), "Obra un dos 3");
        assert_eq!(safe_name("Fin..."), "Fin");
        assert_eq!(safe_name("CON"), "Capikoma CON");
        assert_eq!(safe_name("com1"), "Capikoma com1");
        assert_eq!(safe_name("???"), "Capikoma");
        assert_eq!(safe_name("Ñandú 第1話"), "Ñandú 第1話");
        assert_eq!(stem("Mi obra", "Tomo 1/Cap 2", "es", Format::Png, None), "Mi obra Tomo 1 Cap 2 es");
        assert_eq!(stem("Mi obra", "t01", "es", Format::Psd, None), "Mi obra t01", "a PSD holds every language");
        let i = Item { page: "p".into(), layer: "es".into(), name: "003.png".into() };
        assert_eq!(stem("Mi obra", "t01", "es", Format::Png, Some(&i)), "Mi obra t01 es 003");
    }

    #[test]
    fn an_export_never_lands_on_another() {
        let taken = ["x.zip", "x (2).zip", "y"];
        let t = |n: &str| taken.contains(&n);
        assert_eq!(free_name("x", "zip", t), "x (3).zip");
        assert_eq!(free_name("z", "zip", t), "z.zip");
        assert_eq!(free_name("y", "", t), "y (2)");
    }

    #[test]
    fn the_last_language_stays_if_the_work_has_it() {
        let project = project(&["es", "en"], "ja");
        let mut s = Sheet::new("w", "c", None, &Last { lang: "en".into(), ..Last::default() });
        s.read(Info { project: project.clone(), chapter: chapter(&["a"]) });
        assert_eq!(s.lang, "en");
        let mut s = Sheet::new("w", "c", None, &Last { lang: "pt".into(), ..Last::default() });
        s.read(Info { project: project.clone(), chapter: chapter(&["a"]) });
        assert_eq!(s.lang, "es", "not this work's: its first");
        assert_eq!(langs_of(&project).last().unwrap(), &(RAW.to_string(), "Raw".to_string()));
    }

    #[test]
    fn the_sheet_says_why_it_cant_go() {
        let mut s = Sheet::new("w", "c", None, &Last::default());
        assert_eq!(s.empty_why(), None, "still reading");
        s.read(Info { project: project(&[], ""), chapter: chapter(&[]) });
        assert_eq!(s.empty_why(), Some("Este capítulo no tiene páginas."));
        let mut c = chapter(&["a"]);
        c.pages[0].mask = false;
        let mut s = Sheet::new("w", "c", None, &Last { format: Format::Psd, ..Last::default() });
        s.read(Info { project: project(&[], ""), chapter: c });
        assert_eq!(s.empty_why(), Some("Ninguna página tiene PSD todavía."));
        let mut s = Sheet::new("w", "c", Some("gone"), &Last::default());
        s.read(Info { project: project(&[], ""), chapter: chapter(&["a"]) });
        assert_eq!(s.empty_why(), Some("Esta página ya no está en el capítulo."));
    }

    #[test]
    fn errors_in_spanish() {
        let e = |status| crate::api::ApiError { status, error: "x".into(), left: 0 };
        assert_eq!(fetch_why(&e(0), "p1"), "Sin conexión con el servidor.");
        assert_eq!(fetch_why(&e(404), "p1"), "La página p1 ya no está en el capítulo.");
        assert_eq!(fetch_why(&e(503), "p1"), "El servidor no tuvo lista la página p1.");
        assert!(fetch_why(&e(401), "p1").contains("Reintentar"));
        assert_eq!(disk_why(&std::io::Error::from(std::io::ErrorKind::StorageFull)), "El disco está lleno.");
        assert_eq!(disk_why(&std::io::Error::from(std::io::ErrorKind::PermissionDenied)), "No hay permiso para escribir en esa carpeta.");
    }

    #[test]
    fn crc_and_dos_dates() {
        assert_eq!(!crc_more(!0, b"123456789"), 0xCBF4_3926, "the CRC-32 check value");
        // 2026-11-05 12:30:10 UTC
        let (t, d) = dos_time(1793881810000);
        assert_eq!((t >> 11, (t >> 5) & 63, (t & 31) * 2), (12, 30, 10));
        assert_eq!((d >> 9) + 1980, 2026);
        assert_eq!(((d >> 5) & 15, d & 31), (11, 5));
    }

    #[test]
    fn a_zip_of_stored_pages_reads_back() {
        let stamp = dos_time(1793881810000);
        let mut f = vec![];
        let mut entries = vec![];
        for (name, data) in [("001.png", &b"one"[..]), ("002.png", &b"second page"[..])] {
            let offset = f.len() as u64;
            let crc = !crc_more(!0, data);
            f.extend(local_header(name, stamp, crc, data.len() as u32));
            f.extend(data);
            entries.push(Entry { name: name.into(), crc, size: data.len() as u64, offset });
        }
        let at = f.len() as u64;
        f.extend(central(&entries, at, stamp));
        let list = crate::archive::list(&mut f.as_slice(), "x.zip").unwrap();
        let read: Vec<(String, Vec<u8>)> = list.iter().map(|e| (e.path.clone(), crate::archive::read(&mut f.as_slice(), e).unwrap())).collect();
        assert_eq!(read, [("001.png".to_string(), b"one".to_vec()), ("002.png".to_string(), b"second page".to_vec())]);
    }

    #[test]
    fn past_4_gb_the_zip64_records_are_written() {
        let e = Entry { name: "900.psd".into(), crc: 1, size: 9, offset: 5_000_000_000 };
        let v = central(std::slice::from_ref(&e), 5_000_000_100, (0, 33));
        assert!(v.windows(4).any(|w| w == 0x0606_4B50u32.to_le_bytes()), "its end record");
        assert!(v.windows(4).any(|w| w == 0x0706_4B50u32.to_le_bytes()), "its locator");
        assert!(v.windows(8).any(|w| w == 5_000_000_000u64.to_le_bytes()), "the page's real place");
        let small = central(&[Entry { offset: 1000, ..e }], 2000, (0, 33));
        assert!(!small.windows(4).any(|w| w == 0x0606_4B50u32.to_le_bytes()));
    }

    #[test]
    fn a_picture_is_converted_keeping_its_size_and_its_colours() {
        let mut png = vec![];
        let img = image::RgbImage::from_fn(64, 96, |x, y| image::Rgb([(x * 3) as u8, (y * 2) as u8, 200]));
        img.write_with_encoder(image::codecs::png::PngEncoder::new(&mut png)).unwrap();
        let jpg = transcode(&png, Format::Jpg).unwrap();
        let back = image::load_from_memory(&jpg).unwrap();
        assert_eq!((back.width(), back.height()), (64, 96));
        let back = back.to_rgb8();
        for (a, b) in img.pixels().zip(back.pixels()) {
            assert!((0..3).all(|i| (a[i] as i32 - b[i] as i32).abs() <= 6), "{a:?} {b:?}");
        }
        assert!(transcode(b"nothing", Format::Jpg).is_err());
    }

    #[test]
    fn a_strip_too_long_for_a_jpg_says_so() {
        let mut png = vec![];
        let enc = image::codecs::png::PngEncoder::new(&mut png);
        image::ImageEncoder::write_image(enc, &vec![255u8; 70_000], 1, 70_000, image::ExtendedColorType::L8).unwrap();
        let e = transcode(&png, Format::Jpg).unwrap_err();
        assert!(e.contains("70000") && e.contains("PNG"), "{e}");
    }

    #[test]
    fn only_what_is_another_format_is_converted() {
        assert!(same_format("image/png", Format::Png));
        assert!(!same_format("image/png", Format::Jpg));
        assert!(same_format("image/jpeg", Format::Jpg));
        assert!(!same_format("image/webp", Format::Png));
        assert!(same_format("image/vnd.adobe.photoshop", Format::Psd));
    }
}
