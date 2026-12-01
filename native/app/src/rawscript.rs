//! Guion RAW: the raw's text read on this PC, in the raw's own language, a balloon an entry, in reading order. No
//! paid AI: Capishot's text mask (the model Limpieza already has) finds the letters, `capikoma-ocr` makes them
//! balloons and reads each line with a small model. What it says while it works is the panel's, step by step: nobody
//! waits without seeing what runs.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};

use web_time::Instant;

/// The raw's script as its model: found by reading a few lines with both, or said.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum Lang {
    #[default]
    Auto,
    Japanese,
    Latin,
}

/// How a work's raws are read: kept on this PC by work.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct How {
    pub lang: Lang,
    /// Balloons left to right (a comic, a webtoon); else right to left, as manga is read in any language.
    pub ltr: bool,
}

/// What runs now.
#[derive(Debug, Clone, PartialEq)]
pub enum Stage {
    /// The models on their way: bytes here of all.
    Models { got: u64, of: u64 },
    /// The page's picture.
    Page,
    /// The text mask looks for letters.
    Finding,
    /// Balloons read of all.
    Reading { done: usize, of: usize },
}

impl Stage {
    pub fn words(&self) -> String {
        match self {
            Stage::Models { got, of } => format!("Descargando los modelos de lectura, {} de {} MB", got >> 20, (of >> 20).max(1)),
            Stage::Page => "Preparando la página".into(),
            Stage::Finding => "Buscando los textos de la página".into(),
            Stage::Reading { done, of } if *of == 0 || *done == 0 => "Leyendo los globos".into(),
            Stage::Reading { done, of } => format!("Leyendo el globo {done} de {of}"),
        }
    }

    /// How far the whole reading is, 0 to 1: the search is most of it on a processor.
    pub fn part(&self) -> f32 {
        match self {
            Stage::Models { got, of } => 0.05 * *got as f32 / (*of).max(1) as f32,
            Stage::Page => 0.06,
            Stage::Finding => 0.12,
            Stage::Reading { done, of } => 0.7 + 0.3 * *done as f32 / (*of).max(1) as f32,
        }
    }
}

/// A text that is there and couldn't be read (a drawn sound, mostly), as the reader writes it: the person writes it.
pub const UNREAD: &str = "[?]";

/// Where a text of the raw is and how it looks: its box (page pixels), its letters' height, colour and slant.
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct Spot {
    pub rect: [u32; 4],
    pub letter: u32,
    pub color: [u8; 3],
    pub tilt: f32,
    /// Read in columns (Japanese down the page): a Latin script's lines need the balloon's room, not the columns' box.
    #[serde(default)]
    pub columns: bool,
    /// Its letters ringed in white on the art: lettered with a white outline, or they're lost on the screentone.
    #[serde(default)]
    pub halo: bool,
    /// The balloon it is in (its white's box, page pixels): the room its translation may take.
    #[serde(default)]
    pub balloon: Option<[u32; 4]>,
    /// A sound drawn in pieces («SHU … NK»): each piece's box and its letters, in reading order; its translation is
    /// lettered across them.
    #[serde(default)]
    pub pieces: Vec<([u32; 4], usize)>,
}

/// A page read.
#[derive(Debug, Clone, PartialEq)]
pub struct Done {
    pub text: String,
    /// Each text read: its rect in the page's pixels, its tag (`TEXTO`, `GRITO`, `SFX`), its words; in the order read.
    pub reads: Vec<(Spot, &'static str, String)>,
    pub balloons: usize,
    pub japanese: bool,
    pub secs: f32,
}

pub enum Msg {
    Stage(Stage),
    Done(Result<Done, String>),
}

/// A balloon's words, said plainly.
pub const TEXTO: &str = "TEXTO";
/// Words in letters far bigger than the page's.
pub const GRITO: &str = "GRITO";
/// A sound: short, on the art or in big letters.
pub const SFX: &str = "SFX";

/// The entries as the guion writes them: a blank line between two, each under its tag (the owner: every entry of
/// the raw shows what it is, the dialogue too).
pub fn script_of(reads: &[(&str, String)]) -> String {
    reads.iter().map(|(tag, t)| format!("{tag}: {t}")).collect::<Vec<_>>().join("\n\n")
}

/// The reads in the order of the page's items (the texts the server found on it, by their number), so the script's
/// k-th entry is the k-th item's, as Letrear el guion takes them: each item's entry is the read that lies most on its
/// box; an item nothing was read on keeps its place with a «[?]» (the person writes it, or takes it out); what was read
/// off every item goes last. No items: the reads as they are.
pub fn by_items(reads: &[(Spot, &'static str, String)], items: &[(u64, [f64; 4], bool)]) -> Vec<(&'static str, String)> {
    placed(reads, items).into_iter().map(|(_, s, t)| (s, t)).collect()
}

/// [`by_items`] with each entry's place on the page (`[x0, y0, x1, y1]`): where Letrear en tu PC sets its words.
pub fn placed(reads: &[(Spot, &'static str, String)], items: &[(u64, [f64; 4], bool)]) -> Vec<(Spot, &'static str, String)> {
    if items.is_empty() {
        return reads.to_vec();
    }
    let over = |r: &Spot, b: &[f64; 4]| {
        let r = r.rect;
        let (x0, y0, x1, y1) = (b[0], b[1], b[0] + b[2], b[1] + b[3]);
        let w = (r[2] as f64).min(x1) - (r[0] as f64).max(x0);
        let h = (r[3] as f64).min(y1) - (r[1] as f64).max(y0);
        if w <= 0.0 || h <= 0.0 { 0.0 } else { w * h / (((r[2] - r[0]) as f64 * (r[3] - r[1]) as f64).min(b[2] * b[3])).max(1.0) }
    };
    let mut sorted: Vec<&(u64, [f64; 4], bool)> = items.iter().collect();
    sorted.sort_by_key(|i| i.0);
    // (each read to the item it lies on most: an item's box drawn wide over two balloons doesn't take its
    // neighbour's text)
    let best: Vec<Option<usize>> = reads
        .iter()
        .map(|r| (0..sorted.len()).map(|i| (i, over(&r.0, &sorted[i].1))).filter(|(_, o)| *o >= 0.3).max_by(|a, b| a.1.total_cmp(&b.1)).map(|(i, _)| i))
        .collect();
    let mut used = vec![false; reads.len()];
    let mut out = Vec::new();
    for (i, (_, bx, sound)) in sorted.iter().enumerate() {
        // (the reads that lie on the item most, in the order read)
        let mine: Vec<usize> = (0..reads.len()).filter(|&k| !used[k] && best[k] == Some(i)).collect();
        if mine.is_empty() {
            let b = Spot { rect: [bx[0], bx[1], bx[0] + bx[2], bx[1] + bx[3]].map(|v| v.max(0.0).round() as u32), ..Spot::default() };
            out.push((b, if *sound { SFX } else { TEXTO }, UNREAD.to_string()));
            continue;
        }
        // (each read is a text of its own, the reader parts double balloons: the item's is the one on it most, the
        // others come right after it, each in its place)
        let main = *mine.iter().max_by(|&&a, &&b| over(&reads[a].0, bx).total_cmp(&over(&reads[b].0, bx))).unwrap_or(&mine[0]);
        for &k in &mine {
            used[k] = true;
        }
        out.push((reads[main].0.clone(), if *sound { SFX } else { reads[main].1 }, reads[main].2.clone()));
        out.extend(mine.iter().filter(|&&k| k != main).map(|&k| reads[k].clone()));
    }
    out.extend(reads.iter().zip(&used).filter(|(_, u)| !**u).map(|(r, _)| r.clone()));
    out
}

/// A picture as the models take it: RGB over white, and no taller than a raw (a page upscaled 4x is read at a
/// fraction of its size: its letters are as legible, and the search takes a sixteenth of the time).
pub fn page_rgb(rgba: &[u8], w: usize, h: usize) -> (Vec<u8>, usize, usize) {
    const TALLEST: usize = 2800;
    let k = h.div_ceil(TALLEST).max(1);
    let (nw, nh) = ((w / k).max(1), (h / k).max(1));
    let mut out = vec![255u8; nw * nh * 3];
    for y in 0..nh {
        for x in 0..nw {
            let mut sum = [0u32; 3];
            for dy in 0..k {
                let row = (y * k + dy).min(h - 1) * w;
                for dx in 0..k {
                    let p = (row + (x * k + dx).min(w - 1)) * 4;
                    let a = rgba[p + 3] as u32;
                    for c in 0..3 {
                        sum[c] += (rgba[p + c] as u32 * a + 255 * (255 - a) + 127) / 255;
                    }
                }
            }
            let n = (k * k) as u32;
            let o = (y * nw + x) * 3;
            for c in 0..3 {
                out[o + c] = ((sum[c] + n / 2) / n) as u8;
            }
        }
    }
    (out, nw, nh)
}

/// The file a page's raw script is kept in on this PC (its key has what a file's name can't).
pub fn kept_name(page_key: &str) -> String {
    let mut h = 0xcbf29ce484222325u64;
    for b in page_key.bytes() {
        h = (h ^ b as u64).wrapping_mul(0x100000001b3);
    }
    format!("rawscript-{h:016x}.txt")
}

/// Where each entry of a page's raw script is on the page, kept on this PC beside the script.
pub fn places_name(page_key: &str) -> String {
    kept_name(page_key).replace(".txt", ".places.json")
}

pub fn keep_places(server: &str, page_key: &str, places: &[Spot]) {
    if places.is_empty() {
        crate::platform::blob_del(server, &places_name(page_key));
    } else if let Ok(j) = serde_json::to_vec(places) {
        let _ = crate::platform::blob_put(server, &places_name(page_key), &j);
    }
}

pub fn places_kept(server: &str, page_key: &str) -> Vec<Spot> {
    crate::platform::blob_get(server, &places_name(page_key)).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// Leer raw for a whole chapter: page after page off the frame, each one's script kept as it is read.
pub struct ChapterRead {
    pub of: usize,
    pub done: usize,
    /// The page being read, and what runs of it.
    pub page: String,
    pub stage: Option<Stage>,
    pub since: Instant,
    pub rx: mpsc::Receiver<ChapterMsg>,
    pub stop: Arc<AtomicBool>,
}

pub enum ChapterMsg {
    /// A page starts (how many are done before it).
    Page { done: usize, page: String },
    Stage(Stage),
    /// A page's script was kept (its key).
    Kept(String),
    Done { read: usize, texts: usize, failed: Vec<String>, secs: f32 },
}

impl ChapterRead {
    pub fn words(&self) -> String {
        let at = format!("Capítulo: página {} de {}", (self.done + 1).min(self.of), self.of);
        match &self.stage {
            Some(s) => format!("{at}. {}", s.words()),
            None => at,
        }
    }

    pub fn part(&self) -> f32 {
        (self.done as f32 + self.stage.as_ref().map_or(0.0, Stage::part)) / self.of.max(1) as f32
    }
}

/// A chapter's raw scripts kept on this PC, as one text: each page under a `# page` line the guion reads as a note.
pub fn chapter_text(server: &str, work: &str, chapter: &str, pages: &[String]) -> (String, usize) {
    let mut out = Vec::new();
    for pg in pages {
        let key = format!("{work}/{chapter}/{pg}");
        if let Some(t) = crate::platform::blob_get(server, &kept_name(&key)).and_then(|b| String::from_utf8(b).ok()).filter(|t| !t.trim().is_empty()) {
            out.push(format!("# {pg}\n\n{}", t.trim()));
        }
    }
    (out.join("\n\n"), out.len())
}

/// Traducir en tu PC: the raw script's entries translated one by one on this PC, off the frame.
pub struct Translating {
    pub of: usize,
    pub done: usize,
    pub since: Instant,
    pub rx: mpsc::Receiver<TrMsg>,
    pub stop: Arc<AtomicBool>,
}

pub enum TrMsg {
    Entry(usize),
    /// The guion it made and whether it is a draft (Japanese, through English); the seconds it took.
    Done(Result<(String, bool), String>, f32),
}

impl Translating {
    pub fn words(&self) -> String {
        if self.done == 0 { "Cargando el traductor".into() } else { format!("Traduciendo la entrada {} de {}", self.done.min(self.of), self.of) }
    }

    pub fn part(&self) -> f32 {
        self.done as f32 / self.of.max(1) as f32
    }
}

/// The raw script's entries as (tag, words), a note (`# …`) left out.
pub fn entries_of(raw: &str) -> Vec<(String, String)> {
    let tags: Vec<String> = [TEXTO, GRITO, SFX].iter().map(|t| t.to_string()).collect();
    crate::guion::spans(raw, &tags).entries.iter().filter(|e| !e.text.trim().is_empty()).map(|e| (e.tag_name.clone(), e.text.trim().to_string())).collect()
}

/// The raw script translated on this PC, as a guion: each entry under its tag; a sound and a «?» stay as they are
/// (a sound is the letterer's to write in the work's language, the raw's letters are its guide).
#[cfg(not(target_arch = "wasm32"))]
/// A work's glossary from its rules, for `lang`: (the original, its translation), the longest first.
pub fn glossary_of(rules: &serde_json::Value, lang: &str) -> Vec<(String, String)> {
    let r = crate::rules::Rules::of(rules);
    let Some(form) = r.form.as_ref() else { return vec![] };
    let mut out: Vec<(String, String)> = form
        .glosario
        .iter()
        .filter_map(|t| {
            let to = t.tr.get(lang).or_else(|| t.tr.values().next()).filter(|v| !v.trim().is_empty())?;
            (!t.original.trim().is_empty()).then(|| (t.original.trim().to_string(), to.trim().to_string()))
        })
        .collect();
    out.sort_by_key(|(o, _)| std::cmp::Reverse(o.chars().count()));
    out
}

/// `text` with the glossary's terms in it held by marks the translator leaves as they are (names it doesn't know:
/// «Zqx1»); -> the text and what each mark stands for.
pub fn hold_terms(text: &str, glossary: &[(String, String)]) -> (String, Vec<(String, String)>) {
    let mut out = text.to_string();
    let mut held = Vec::new();
    for (k, (from, to)) in glossary.iter().enumerate() {
        let lower = out.to_lowercase();
        let Some(at) = lower.find(&from.to_lowercase()) else { continue };
        // (whole words only: «AL» isn't a term in «ALL»)
        let before = out[..at].chars().last();
        let after = out[at + from.len()..].chars().next();
        if before.is_some_and(char::is_alphanumeric) || after.is_some_and(char::is_alphanumeric) {
            continue;
        }
        let mark = format!("Zqx{k}");
        out.replace_range(at..at + from.len(), &mark);
        held.push((mark, to.clone()));
    }
    (out, held)
}

/// The translation with its marks back as the glossary's words, in the case the line is in.
pub fn put_terms(text: &str, held: &[(String, String)], upper: bool) -> String {
    let mut out = text.to_string();
    for (mark, to) in held {
        let to = if upper { to.to_uppercase() } else { to.clone() };
        // (the translator may have cased the mark: ZQX1, zqx1)
        while let Some(at) = out.to_lowercase().find(&mark.to_lowercase()) {
            out.replace_range(at..at + mark.len(), &to);
        }
    }
    out
}

pub fn translate(raw: &str, from: &str, to: &str, glossary: &[(String, String)], each: &dyn Fn(usize), stop: &AtomicBool) -> Result<(String, bool), String> {
    use capikoma_core::models;
    use capikoma_ocr::translate::{Pair, Translator};
    let chain = Pair::chain(from, to).ok_or_else(|| format!("En tu PC se traduce de inglés o japonés a español por ahora (este raw: {from}, la obra: {to})"))?;
    let store = models::ocr_store();
    let files: Vec<usize> = chain.iter().flat_map(|p| if *p == Pair::JaEn { models::MT_JA_EN } else { models::MT_EN_ES }).collect();
    store.wait(&files, |_| {}).map_err(|e| format!("No se pudo descargar el traductor: {e}"))?;
    use std::sync::{Mutex, OnceLock};
    static OPEN: OnceLock<Mutex<Vec<Arc<Translator>>>> = OnceLock::new();
    let mut steps = Vec::new();
    for pair in &chain {
        let mut open = OPEN.get_or_init(Default::default).lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let t = match open.iter().find(|t| t.pair() == *pair) {
            Some(t) => t.clone(),
            None => {
                let t = Arc::new(Translator::open(&store.dir, *pair).map_err(|e| format!("No se pudo abrir el traductor: {e}"))?);
                open.push(t.clone());
                t
            }
        };
        steps.push(t);
    }
    let entries = entries_of(raw);
    let mut out = Vec::with_capacity(entries.len());
    for (k, (tag, text)) in entries.iter().enumerate() {
        if stop.load(Ordering::Relaxed) {
            return Err("Traducción cancelada".into());
        }
        each(k + 1);
        let said = if text == UNREAD {
            text.clone()
        } else if let Some(es) = capikoma_ocr::translate::sound(text, to) {
            // (a sound, or a shout made of them, «HYA HAHA HAA!», has its own words in Spanish: the table of them;
            // the translator makes sentences of it)
            if to == "es" { capikoma_ocr::translate::opening_marks(&es) } else { es }
        } else if let Some(es) = capikoma_ocr::translate::hispanize(&if tag == SFX { text.replace('?', "").trim_end_matches(['-', '–']).to_string() } else { text.clone() }, to, tag == SFX) {
            // (a sound's «?» or a dash at its end is a letter the reading couldn't make out, «FW?», «FW-»: not a question)
            // (one no table has and that can't be a word: made Spanish by its letters, «SWF» ¡ZUF!, «WAAAH!» ¡UAAAH!; a whole
            // sound of three letters or more is a cry, as the approved lettering has it: «FWP» ¡FUP!)
            let es = if tag == SFX && es.chars().filter(|c| c.is_alphabetic()).count() >= 2 && !es.contains(['!', '?']) { format!("{es}!") } else { es };
            capikoma_ocr::translate::opening_marks(&es)
        } else if let Some((cry, rest)) = text.split_once('!').filter(|(a, b)| !b.trim().is_empty() && a.split_whitespace().count() == 1)
            && let Some(es) = capikoma_ocr::translate::sound(&format!("{cry}!"), to)
        {
            // (a sentence after a cry, «OW! IT HURTS»: the cry by the table, ¡AY!, the rest by the translator; it dropped the cry)
            let (mut said, held) = hold_terms(rest.trim(), glossary);
            for t in &steps {
                said = t.line(&said)?;
            }
            let said = put_terms(&said, &held, true).to_uppercase();
            let said = if to == "es" { capikoma_ocr::translate::opening_marks(&said) } else { said };
            format!("{} {said}", if to == "es" { capikoma_ocr::translate::opening_marks(&es) } else { es })
        } else {
            let (mut said, held) = hold_terms(text, glossary);
            for t in &steps {
                said = t.line(&said)?;
            }
            let upper = text.chars().filter(|c| c.is_alphabetic()).all(char::is_uppercase);
            let said = put_terms(&said, &held, upper);
            // (through English the capitals of the raw are gone: a page is lettered in capitals)
            let said = if Pair::rough(&chain) || tag == SFX { said.to_uppercase() } else { said };
            // (a sound the table doesn't have and the translator can't make a word of stays as the raw has it,
            // «KRZZT»; one that is a word is translated, «DAMN!» ¡MALDITA SEA!)
            let letters = |t: &str| t.chars().filter(|c| c.is_alphabetic()).count();
            if tag == SFX && (said.trim().is_empty() || letters(&said) > letters(text) * 4 + 8) { text.clone() } else { said }
        };
        out.push(format!("{tag}: {said}"));
    }
    Ok((out.join("\n\n"), Pair::rough(&chain)))
}

/// The panel's state: the page it is of, its script, what runs.
#[derive(Default)]
pub struct RawScript {
    pub page: String,
    pub text: String,
    pub stage: Option<Stage>,
    pub since: Option<Instant>,
    /// What the last reading ended in: (an error, its words).
    pub said: Option<(bool, String)>,
    /// How this work's raws are read, as last loaded for `page`'s work.
    pub how: How,
    pub rx: Option<mpsc::Receiver<Msg>>,
    pub stop: Arc<AtomicBool>,
    /// The chapter's reading, when one runs (it goes on whatever page is shown), and what the last one ended in.
    pub chapter: Option<ChapterRead>,
    pub chapter_said: Option<(bool, String)>,
    /// The script's translation on this PC, when it runs; and the guion it made, for the panel to take.
    pub translating: Option<Translating>,
    pub translated: Option<String>,
    /// The raw's language as the last reading found it (`ja` or `en`: Latin letters are taken for English).
    pub lang_read: Option<&'static str>,
    /// Where each entry read is on the page and how its letters look, in the script's order, as last read.
    pub places: Vec<Spot>,
    /// The reading under way is for the places alone (Letrear en tu PC asked): the script stays as the person has it.
    pub places_only: bool,
}

impl RawScript {
    pub fn running(&self) -> bool {
        self.rx.is_some()
    }

    pub fn cancel(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.rx = None;
        self.stage = None;
        self.since = None;
        self.said = Some((false, "Lectura cancelada".into()));
    }

    /// The page shown changed: its kept script, and what ran for the other page stops.
    pub fn show(&mut self, server: &str, page_key: &str) {
        if self.page == page_key {
            return;
        }
        if self.running() {
            self.stop.store(true, Ordering::Relaxed);
        }
        let how = how_of(server, page_key);
        let (chapter, chapter_said) = (self.chapter.take(), self.chapter_said.take());
        if let Some(t) = self.translating.take() {
            t.stop.store(true, Ordering::Relaxed);
        }
        *self = RawScript { page: page_key.into(), how, chapter, chapter_said, ..Default::default() };
        self.text = crate::platform::blob_get(server, &kept_name(page_key)).and_then(|b| String::from_utf8(b).ok()).unwrap_or_default();        self.places = places_kept(server, page_key);
    }

    pub fn keep(&self, server: &str) {
        if self.text.trim().is_empty() {
            crate::platform::blob_del(server, &kept_name(&self.page));
        } else {
            let _ = crate::platform::blob_put(server, &kept_name(&self.page), self.text.as_bytes());
        }
    }

    /// Each frame: what the chapter's reading said since the last. -> something changed.
    pub fn poll_chapter(&mut self, server: &str) -> bool {
        let Some(c) = self.chapter.as_mut() else { return false };
        let mut changed = false;
        let mut ended = None;
        let mut kept_here = false;
        while let Ok(m) = c.rx.try_recv() {
            changed = true;
            match m {
                ChapterMsg::Page { done, page } => {
                    c.done = done;
                    c.page = page;
                    c.stage = None;
                }
                ChapterMsg::Stage(s) => c.stage = Some(s),
                ChapterMsg::Kept(key) => kept_here |= key == self.page,
                ChapterMsg::Done { read, texts, failed, secs } => ended = Some((read, texts, failed, secs)),
            }
        }
        // (the page shown was one of them: its script is here now)
        if kept_here && !self.running() {
            self.text = crate::platform::blob_get(server, &kept_name(&self.page)).and_then(|b| String::from_utf8(b).ok()).unwrap_or_default();
        }
        if let Some((read, texts, failed, secs)) = ended {
            self.chapter = None;
            let pages = |n: usize| if n == 1 { "1 página leída".to_string() } else { format!("{n} páginas leídas") };
            let mut words = if read == 0 && failed.is_empty() {
                "Todas las páginas ya tenían su guion del raw".to_string()
            } else {
                format!("{}, {texts} textos, en {secs:.0} s, en tu PC", pages(read))
            };
            if !failed.is_empty() {
                words.push_str(&format!(". No se pudo leer: {}", failed.join(", ")));
            }
            crate::telemetry::record(crate::telemetry::Ev::new("task").s("kind", "rawchapter").n("secs", secs as f64).n("pages", read as f64).n("balloons", texts as f64));
            self.chapter_said = Some((read == 0 && !failed.is_empty(), words));
        }
        changed
    }

    /// Traducir en tu PC, started: the script's entries one by one, off the frame.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn translate_here(&mut self, to: &str, ctx: &eframe::egui::Context, client: crate::api::Client) {
        if self.translating.is_some() {
            return;
        }
        let (raw, to, ctx) = (self.text.clone(), to.to_string(), ctx.clone());
        // (a script kept from before says no language: its letters do)
        let japanese = raw.chars().any(|c| ('\u{3040}'..='\u{30ff}').contains(&c) || ('\u{4e00}'..='\u{9fff}').contains(&c));
        let from = if japanese { "ja" } else { self.lang_read.filter(|l| *l != "ja").unwrap_or("en") };
        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        self.translating = Some(Translating { of: entries_of(&raw).len(), done: 0, since: Instant::now(), rx, stop: stop.clone() });
        self.said = None;
        let work = work_of(&self.page);
        std::thread::spawn(move || {
            let t = Instant::now();
            // (the work's glossary, as its rules have it: its terms kept, in the work's words)
            let glossary = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .ok()
                .and_then(|rt| rt.block_on(client.rules(&work)).ok())
                .map(|v| glossary_of(&v, &to))
                .unwrap_or_default();
            let (tx2, ctx2) = (tx.clone(), ctx.clone());
            let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                translate(
                    &raw,
                    from,
                    &to,
                    &glossary,
                    &|k| {
                        let _ = tx2.send(TrMsg::Entry(k));
                        ctx2.request_repaint();
                    },
                    &stop,
                )
            }))
            .unwrap_or_else(|_| Err("La traducción falló de forma inesperada".into()));
            let _ = tx.send(TrMsg::Done(out, t.elapsed().as_secs_f32()));
            ctx.request_repaint();
        });
    }

    /// Each frame: what the translation said since the last. -> something changed.
    pub fn poll_translation(&mut self) -> bool {
        let Some(t) = self.translating.as_mut() else { return false };
        let mut changed = false;
        let mut ended = None;
        while let Ok(m) = t.rx.try_recv() {
            changed = true;
            match m {
                TrMsg::Entry(k) => t.done = k,
                TrMsg::Done(r, secs) => ended = Some((r, secs)),
            }
        }
        if let Some((r, secs)) = ended {
            let n = t.of;
            self.translating = None;
            match r {
                Ok((guion, rough)) => {
                    crate::telemetry::record(crate::telemetry::Ev::new("task").s("kind", "translatelocal").n("secs", secs as f64).n("balloons", n as f64));
                    let what = if n == 1 { "entrada traducida" } else { "entradas traducidas" };
                    let then = if rough { "Es un borrador (del japonés, pasando por inglés): corrige nombres y sentido en el guion" } else { "Revísalas en el guion" };
                    self.said = Some((false, format!("{n} {what} en {secs:.0} s, en tu PC. {then}")));
                    self.translated = Some(guion);
                }
                Err(e) => self.said = Some((true, e)),
            }
        }
        changed
    }

    pub fn cancel_translation(&mut self) {
        if let Some(t) = self.translating.take() {
            t.stop.store(true, Ordering::Relaxed);
            self.said = Some((false, "Traducción cancelada".into()));
        }
    }

    pub fn cancel_chapter(&mut self) {
        if let Some(c) = self.chapter.take() {
            c.stop.store(true, Ordering::Relaxed);
            self.chapter_said = Some((false, format!("Lectura del capítulo detenida: {} de {} páginas leídas", c.done, c.of)));
        }
    }

    /// Each frame: what the reading said since the last. `items`: the page's items as the server has them (number,
    /// box in page pixels, a sound), for the script's order. -> something changed.
    pub fn poll(&mut self, server: &str, items: &[(u64, [f64; 4], bool)]) -> bool {
        let Some(rx) = &self.rx else { return false };
        let mut changed = false;
        let mut done = None;
        while let Ok(m) = rx.try_recv() {
            changed = true;
            match m {
                Msg::Stage(s) => self.stage = Some(s),
                Msg::Done(d) => done = Some(d),
            }
        }
        if let Some(d) = done {
            self.rx = None;
            self.stage = None;
            self.since = None;
            match d {
                Ok(d) if d.balloons == 0 => self.said = Some((false, "No se encontró texto en esta página".into())),
                Ok(d) => {
                    let n = d.balloons;
                    self.said = Some((false, format!("{n} {} en {:.1} s, en tu PC", if n == 1 { "texto leído" } else { "textos leídos" }, d.secs)));
                    self.lang_read = Some(if d.japanese { "ja" } else { "en" });
                    let placed = placed(&d.reads, items);
                    self.places = placed.iter().map(|p| p.0.clone()).collect();
                    keep_places(server, &self.page, &self.places);
                    if !std::mem::take(&mut self.places_only) || self.text.trim().is_empty() {
                        self.text = script_of(&placed.iter().map(|(_, s, t)| (*s, t.clone())).collect::<Vec<_>>());
                        self.keep(server);
                    }
                    crate::telemetry::record(crate::telemetry::Ev::new("task").s("kind", "rawread").n("secs", d.secs as f64).n("balloons", n as f64));
                }
                Err(e) => {
                    crate::telemetry::record(crate::telemetry::Ev::new("error").s("where", "rawread"));
                    self.said = Some((true, e));
                }
            }
        }
        changed
    }
}

fn work_of(page_key: &str) -> String {
    page_key.split('/').next().unwrap_or_default().to_string()
}

/// How the page's work is read, as kept on this PC.
pub fn how_of(server: &str, page_key: &str) -> How {
    let all: std::collections::BTreeMap<String, How> = crate::platform::load_kept("raw-read", server).and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default();
    all.get(&work_of(page_key)).copied().unwrap_or_default()
}

pub fn keep_how(server: &str, page_key: &str, how: How) {
    let mut all: std::collections::BTreeMap<String, How> = crate::platform::load_kept("raw-read", server).and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default();
    all.insert(work_of(page_key), how);
    if let Ok(j) = serde_json::to_string(&all) {
        crate::platform::save_kept("raw-read", server, &j);
    }
}

/// The reading itself, on its own thread: the models here, the letters found, the balloons read. `rgba`: the page's
/// base, at its size. `masker`: the session's (the card or the processor, as Buscar texto con IA runs).
#[cfg(not(target_arch = "wasm32"))]
pub fn read(
    rgba: Vec<u8>,
    w: usize,
    h: usize,
    masker: Option<Arc<dyn photocraft_ai_textmask::TextMasker>>,
    how: How,
    say: &dyn Fn(Stage),
    stop: &AtomicBool,
) -> Result<Done, String> {
    use capikoma_core::models;
    use capikoma_ocr::Script;
    use capikoma_ocr::layout::{Reading, blocks};
    use photocraft_ai_textmask::Page;
    let t = Instant::now();
    let stopped = || stop.load(Ordering::Relaxed);
    // ---- the models: the text mask (Limpieza's) and the reading ones, fetched once
    let (mask_store, ocr_store) = (models::store(), models::ocr_store());
    let need: Vec<usize> = match how.lang {
        Lang::Japanese => vec![0, 1, 4],
        Lang::Latin => vec![2, 3, 4, models::SFX_READER],
        Lang::Auto => vec![0, 1, 2, 3, 4, models::SFX_READER],
    };
    let of: u64 = need.iter().map(|&i| models::OCR[i].bytes).sum::<u64>() + models::MODELS[models::TEXTMASK].bytes;
    let got_of = |s: &models::Snapshot, which: &[usize]| which.iter().map(|&i| s.have[i].bytes(s.sizes[i])).sum::<u64>();
    let mask_got = got_of(&mask_store.snapshot(), &[models::TEXTMASK]);
    if !mask_store.have(models::TEXTMASK).here() || !need.iter().all(|&i| ocr_store.have(i).here()) {
        say(Stage::Models { got: mask_got + got_of(&ocr_store.snapshot(), &need), of });
        mask_store.wait(&[models::TEXTMASK], |s| say(Stage::Models { got: got_of(s, &[models::TEXTMASK]), of })).map_err(|e| format!("No se pudo descargar el modelo de texto: {e}"))?;
        let mask_got = models::MODELS[models::TEXTMASK].bytes;
        ocr_store.wait(&need, |s| say(Stage::Models { got: mask_got + got_of(s, &need), of })).map_err(|e| format!("No se pudieron descargar los modelos de lectura: {e}"))?;
    }
    if stopped() {
        return Err("Lectura cancelada".into());
    }
    // ---- the page
    say(Stage::Page);
    let whole = h;
    let (rgb, w, h) = page_rgb(&rgba, w, h);
    // (how many of the page's pixels each of the picture's is)
    let k = (whole / h.max(1)).max(1) as u32;
    drop(rgba);
    say(Stage::Finding);
    let masker: Arc<dyn photocraft_ai_textmask::TextMasker> = match masker {
        Some(m) => m,
        None => {
            use photocraft_ai_textmask::native::{FILE, NativeTextMasker};
            Arc::new(NativeTextMasker::new(mask_store.dir.join(FILE)).cpu_only(crate::textsearch::on_cpu(crate::textsearch::lost_before(), crate::textsearch::vram())))
        }
    };
    let det = masker.detect(Page { rgb: &rgb, width: w, height: h }, &stopped).map_err(|e| format!("No se pudo buscar el texto de la página: {e:?}"))?;
    if stopped() {
        return Err("Lectura cancelada".into());
    }
    say(Stage::Reading { done: 0, of: 0 });
    // ---- the raw's script: said, or the one whose model is surer of the page's longest lines
    let reader = |s: Script| readers(&ocr_store.dir, s);
    let script = match how.lang {
        Lang::Japanese => Script::Japanese,
        Lang::Latin => Script::Latin,
        Lang::Auto => {
            // (the page's ordinary lines, not its biggest: the biggest are drawn sounds and cries, that no model is sure of)
            let ordinary = |s: Script| -> Vec<capikoma_ocr::layout::Line> {
                let bl = blocks(&det, &rgb, Reading { rtl: !how.ltr, columns: s == Script::Japanese });
                let mut lines: Vec<capikoma_ocr::layout::Line> = bl.iter().filter(|b| b.in_balloon).flat_map(|b| b.lines.clone()).filter(|l| l.dots == 0).collect();
                if lines.len() < 3 {
                    lines = bl.iter().flat_map(|b| b.lines.clone()).filter(|l| l.dots == 0).collect();
                }
                let side = |l: &capikoma_ocr::layout::Line| (l.rect[2] - l.rect[0]).min(l.rect[3] - l.rect[1]);
                lines.sort_by_key(side);
                let mid = lines.len() / 2;
                lines.into_iter().skip(mid.saturating_sub(4)).take(8).collect()
            };
            let latin_lines = ordinary(Script::Latin);
            let r = reader(Script::Latin)?;
            let got: Vec<f32> = latin_lines.iter().filter_map(|l| r.line(&rgb, w, h, l).ok()).filter(|(t, _)| !t.trim().is_empty()).map(|(_, s)| s).collect();
            let latin = if got.is_empty() { 0.0 } else { got.iter().sum::<f32>() / got.len() as f32 };
            // (Japanese only when its model reads kana or kanji in most of them: it knows the Latin letters too)
            let japanese = latin < 0.85 && {
                let rj = reader(Script::Japanese)?;
                let said: Vec<String> = ordinary(Script::Japanese).iter().filter_map(|l| rj.line(&rgb, w, h, l).ok()).map(|(t, _)| t).filter(|t| !t.trim().is_empty()).collect();
                let cjk = said.iter().filter(|t| t.chars().any(|c| ('\u{3040}'..='\u{30ff}').contains(&c) || ('\u{4e00}'..='\u{9fff}').contains(&c))).count();
                cjk * 2 > said.len()
            };
            if japanese { Script::Japanese } else { Script::Latin }
        }
    };
    let bl = blocks(&det, &rgb, Reading { rtl: !how.ltr, columns: script == Script::Japanese });
    let reads = reader(script)?.page(&rgb, w, h, &bl, &mut |done, of| {
        say(Stage::Reading { done, of });
        !stopped()
    })?;
    if stopped() {
        return Err("Lectura cancelada".into());
    }
    let tag = |r: &capikoma_ocr::Read| if r.sound { SFX } else if r.shout { GRITO } else { TEXTO };
    let entries: Vec<(&str, String)> = reads.iter().map(|r| (tag(r), r.text.clone())).collect();
    let reads = reads.iter().map(|r| (Spot { rect: r.rect.map(|v| v * k), letter: r.letter * k, color: r.color, tilt: r.tilt, columns: script == Script::Japanese && r.in_balloon, halo: r.halo, balloon: r.balloon.map(|b| b.map(|v| v * k)), pieces: r.pieces.iter().map(|(q, n)| (q.map(|v| v * k), *n)).collect() }, tag(r), r.text.clone())).collect();
    Ok(Done { text: script_of(&entries), reads, balloons: entries.len(), japanese: script == Script::Japanese, secs: t.elapsed().as_secs_f32() })
}

/// A script's model, opened once in this process.
#[cfg(not(target_arch = "wasm32"))]
fn readers(dir: &std::path::Path, script: capikoma_ocr::Script) -> Result<Arc<capikoma_ocr::reader::Reader>, String> {
    use std::sync::{Mutex, OnceLock};
    static OPEN: OnceLock<Mutex<Vec<Arc<capikoma_ocr::reader::Reader>>>> = OnceLock::new();
    let mut open = OPEN.get_or_init(Default::default).lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(r) = open.iter().find(|r| r.script() == script) {
        return Ok(r.clone());
    }
    let r = Arc::new(capikoma_ocr::reader::Reader::open(dir, script).map_err(|e| format!("No se pudo abrir el modelo de lectura: {e}"))?);
    open.push(r.clone());
    Ok(r)
}

#[cfg(test)]
mod tests {

    #[test]
    fn the_glossarys_terms_are_held_and_put_back() {
        let g = vec![("Agni".to_string(), "Agni".to_string()), ("Blessed".to_string(), "Bendecido".to_string())];
        let (t, held) = hold_terms("AGNI IS A BLESSED. ALL OF THEM.", &g);
        assert_eq!(t, "Zqx0 IS A Zqx1. ALL OF THEM.");
        assert_eq!(put_terms("ZQX0 ES UN ZQX1. TODOS.", &held, true), "AGNI ES UN BENDECIDO. TODOS.");
        let (t, _) = hold_terms("SMALL TALK", &[("ALL".to_string(), "TODO".to_string())]);
        assert_eq!(t, "SMALL TALK", "whole words only");
    }


    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn the_unread_mark_is_the_readers() {
        assert_eq!(UNREAD, capikoma_ocr::UNREAD);
    }

    use super::*;

    #[test]
    fn the_script_is_written_as_the_guion_reads_it() {
        let s = script_of(&[(TEXTO, "SO JUST LISTEN.".into()), (SFX, "BOMP".into()), (TEXTO, "...".into()), (GRITO, "RUN!".into())]);
        assert_eq!(s, "TEXTO: SO JUST LISTEN.\n\nSFX: BOMP\n\nTEXTO: ...\n\nGRITO: RUN!");
        let tags = vec!["SFX".to_string(), "TEXTO".to_string(), "GRITO".to_string()];
        let sp = crate::guion::spans(&s, &tags);
        assert_eq!(sp.entries.len(), 4);
        assert_eq!(sp.entries[0].tag_name, "TEXTO");
        assert_eq!(sp.entries[0].text, "SO JUST LISTEN.");
        assert_eq!(sp.entries[1].tag_name, "SFX");
        assert_eq!(sp.entries[2].text, "...", "a balloon of dots is an entry too");
    }

    #[test]
    fn the_script_follows_the_pages_items() {
        let reads = vec![(Spot { rect: [100, 10, 140, 50], ..Spot::default() }, TEXTO, "SECOND".to_string()), (Spot { rect: [300, 10, 340, 50], ..Spot::default() }, GRITO, "FIRST".to_string()), (Spot { rect: [10, 300, 60, 330], ..Spot::default() }, SFX, "BAM".to_string())];
        // items: 1 at the right balloon, 2 at the left, 3 where nothing was read (a sound)
        let items = vec![(2, [95.0, 5.0, 50.0, 50.0], false), (1, [295.0, 5.0, 50.0, 50.0], false), (3, [500.0, 500.0, 40.0, 40.0], true)];
        let got = by_items(&reads, &items);
        assert_eq!(got, vec![(GRITO, "FIRST".into()), (TEXTO, "SECOND".into()), (SFX, UNREAD.into()), (SFX, "BAM".into())]);
        // (no items yet: as read)
        assert_eq!(by_items(&reads, &[])[0].1, "SECOND");
    }

    #[test]
    fn a_page_goes_over_white_and_an_upscaled_one_at_a_raws_size() {
        // 2 x 2: black, half-clear black, clear, white
        let px = [0, 0, 0, 255, 0, 0, 0, 128, 9, 9, 9, 0, 255, 255, 255, 255];
        let (rgb, w, h) = page_rgb(&px, 2, 2);
        assert_eq!((w, h), (2, 2));
        assert_eq!(&rgb[0..3], &[0, 0, 0]);
        assert_eq!(rgb[3], 127);
        assert_eq!(&rgb[6..9], &[255, 255, 255], "nothing there is paper");
        let tall = vec![255u8; 4 * 2 * 6000];
        let (_, w, h) = page_rgb(&tall, 2, 6000);
        assert_eq!((w, h), (1, 2000));
    }

    #[test]
    fn the_scripts_entries_are_what_gets_translated() {
        let e = entries_of("# p001\n\nTEXTO: HELLO THERE.\n\nSFX: BAM\n\nGRITO: RUN!\n\nTEXTO: ?");
        assert_eq!(e, vec![("TEXTO".into(), "HELLO THERE.".into()), ("SFX".into(), "BAM".into()), ("GRITO".into(), "RUN!".into()), ("TEXTO".into(), "?".into())]);
        let (_tx, rx) = mpsc::channel();
        let mut t = Translating { of: 12, done: 0, since: Instant::now(), rx, stop: Default::default() };
        assert_eq!(t.words(), "Cargando el traductor");
        t.done = 3;
        assert_eq!(t.words(), "Traduciendo la entrada 3 de 12");
    }

    #[test]
    fn a_chapters_reading_says_its_page_and_stage() {
        let (_tx, rx) = mpsc::channel();
        let mut c = ChapterRead { of: 20, done: 2, page: "p003".into(), stage: None, since: Instant::now(), rx, stop: Default::default() };
        assert_eq!(c.words(), "Capítulo: página 3 de 20");
        c.stage = Some(Stage::Reading { done: 4, of: 12 });
        assert_eq!(c.words(), "Capítulo: página 3 de 20. Leyendo el globo 4 de 12");
        assert!(c.part() > 0.1 && c.part() < 0.15);
    }

    #[test]
    fn a_stage_says_what_runs_and_how_far() {
        assert_eq!(Stage::Reading { done: 3, of: 12 }.words(), "Leyendo el globo 3 de 12");
        assert_eq!(Stage::Models { got: 10 << 20, of: 60 << 20 }.words(), "Descargando los modelos de lectura, 10 de 60 MB");
        assert!(Stage::Finding.part() < Stage::Reading { done: 0, of: 5 }.part());
        assert!((Stage::Reading { done: 5, of: 5 }.part() - 1.0).abs() < 1e-6);
        assert_ne!(kept_name("obra/c1/p01"), kept_name("obra/c1/p02"));
    }
}

/// A sound the reading couldn't make sense of, «S.I» for a drawn SHU: a mark between two letters.
pub fn garbled(t: &str) -> bool {
    let c: Vec<char> = t.trim().chars().collect();
    c.windows(3).any(|w| w[0].is_alphabetic() && !w[1].is_alphabetic() && !w[1].is_whitespace() && w[2].is_alphabetic())
}

/// A sound's translation shared out across the pieces it is drawn in, by their letters («¡CHUNC!» in pieces of 3 and 2:
/// «¡CHU», «NC!»): its opening marks with the first, its closing ones with the last.
pub fn split_sound(text: &str, counts: &[usize]) -> Vec<String> {
    let n = counts.len();
    if n < 2 {
        return vec![text.to_string()];
    }
    let t = text.trim();
    let lead: String = t.chars().take_while(|c| !c.is_alphanumeric()).collect();
    let tail: String = t.chars().rev().take_while(|c| !c.is_alphanumeric()).collect::<Vec<_>>().into_iter().rev().collect();
    let body: Vec<char> = t[lead.len()..t.len() - tail.len()].chars().filter(|c| !c.is_whitespace()).collect();
    let total: usize = counts.iter().sum::<usize>().max(1);
    let mut out = Vec::with_capacity(n);
    let mut at = 0;
    let mut seen = 0;
    for (i, c) in counts.iter().enumerate() {
        seen += c;
        // (each piece at least a letter while there are letters left; never a bound past another)
        let end = if i + 1 == n {
            body.len()
        } else {
            let hi = body.len().saturating_sub(n - i - 1).max(at);
            let lo = (at + 1).min(hi);
            ((body.len() * seen + total / 2) / total).clamp(lo, hi)
        };
        let mut part: String = body[at.min(body.len())..end.min(body.len())].iter().collect();
        if i == 0 {
            part = format!("{lead}{part}");
        }
        if i + 1 == n {
            part.push_str(&tail);
        }
        out.push(part);
        at = end;
    }
    out
}

#[cfg(test)]
mod pieces_tests {
    #[test]
    fn a_sound_in_pieces_is_shared_out_by_their_letters() {
        assert_eq!(super::split_sound("¡CHUNC!", &[3, 2]), ["¡CHU", "NC!"]);
        assert_eq!(super::split_sound("¡TOC!", &[3, 1]), ["¡TO", "C!"]);
        assert_eq!(super::split_sound("ZAS", &[1]), ["ZAS"]);
        // (fewer letters than pieces: no panic, the last ones empty)
        assert_eq!(super::split_sound("¡A!", &[2, 2, 1]).concat(), "¡A!");
        assert_eq!(super::split_sound("", &[1, 1]).concat(), "");
    }
}
