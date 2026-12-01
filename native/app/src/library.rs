//! The library's maths, as the web counts it (web/progress.js, web/nav.js, the importer in web/projects.js): how far a
//! work is, the works sorted and filtered, the sidebar's tree, the quick finder's matches, "hace 3 h", and the names a
//! new chapter's pages get. No drawing and no network: every rule is tested here.

use std::cmp::Ordering;
use std::collections::BTreeMap;

use crate::api::{ChapterSummary, Project, Work};

// ---- progress (web/progress.js)

/// How far a set of pages is, in four stages that add up to all of them: approved in every language (the one furthest
/// behind), up to date, with a PSD, without one yet.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Stages {
    pub pages: usize,
    pub appr: usize,
    pub ok: usize,
    pub psd: usize,
    pub none: usize,
}

impl Stages {
    /// Pages done: approved or up to date (the sidebar's "79/121").
    pub fn done(&self) -> usize {
        self.appr + self.ok
    }

    /// "8 de 18 páginas con su texto, 3 aprobadas": the words a progress line says.
    pub fn line(&self) -> String {
        let of = plural(self.pages, "página", "páginas");
        if self.pages > 0 && self.appr == self.pages {
            format!("{} de {of} aprobadas", self.appr)
        } else if self.appr == 0 {
            format!("{} de {of} con su texto", self.done())
        } else {
            format!("{} de {of} con su texto, {} {}", self.done(), self.appr, if self.appr == 1 { "aprobada" } else { "aprobadas" })
        }
    }

    /// Done, in percent (rounded).
    pub fn pct(&self) -> u32 {
        if self.pages == 0 { 0 } else { (100.0 * self.done() as f64 / self.pages as f64).round() as u32 }
    }
}

pub fn stages(s: &ChapterSummary, langs: &[String]) -> Stages {
    let pages = s.pages;
    let appr = if langs.is_empty() { 0 } else { langs.iter().map(|l| s.approved.get(l).copied().unwrap_or(0)).min().unwrap_or(0).min(pages) };
    let ok = appr.max(s.ok.min(pages));
    let psd = ok.max(s.psd.min(pages));
    Stages { pages, appr, ok: ok - appr, psd: psd - ok, none: pages - psd }
}

/// The summaries of `chapters` added up.
pub fn sum_of(summary: &BTreeMap<String, ChapterSummary>, chapters: &[String]) -> ChapterSummary {
    let mut a = ChapterSummary::default();
    for c in chapters {
        let Some(s) = summary.get(c) else { continue };
        a.pages += s.pages;
        a.psd += s.psd;
        a.ok += s.ok;
        a.stale += s.stale;
        a.open_notes += s.open_notes;
        a.changed = a.changed.max(s.changed);
        for (l, n) in &s.approved {
            *a.approved.entry(l.clone()).or_default() += n;
        }
    }
    a
}

/// A whole work's stages.
pub fn work_stages(p: &Project) -> Stages {
    stages(&sum_of(&p.summary, &p.chapters), &p.langs)
}

/// The sidebar's count: "79/121", "sin páginas".
pub fn count_es(st: &Stages) -> String {
    if st.pages == 0 { "sin páginas".into() } else { format!("{}/{}", st.done(), st.pages) }
}

/// A work's or a chapter's latest change (ms): its newest page.
pub fn last_change(p: &Project) -> u64 {
    p.chapters.iter().filter_map(|c| p.summary.get(c)).map(|s| s.changed).max().unwrap_or(0)
}

/// How long ago `ms` was, short: "ahora", "hace 5 min", "hace 3 h", "hace 2 d", then the date ("12 oct"); "" for none.
pub fn ago_es(ms: u64, now: u64) -> String {
    if ms == 0 {
        return String::new();
    }
    let s = (now.saturating_sub(ms) as f64 / 1000.0).round() as u64;
    match s {
        0..60 => "ahora".into(),
        60..3600 => format!("hace {} min", (s as f64 / 60.0).round() as u64),
        3600..86_400 => format!("hace {} h", (s as f64 / 3600.0).round() as u64),
        _ if s < 86_400 * 30 => format!("hace {} d", (s as f64 / 86_400.0).round() as u64),
        _ => {
            const M: [&str; 12] = ["ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sept", "oct", "nov", "dic"];
            let (y, m, d) = civil(ms);
            let (ny, _, _) = civil(now);
            if y == ny { format!("{d} {}", M[m - 1]) } else { format!("{d} {} {y}", M[m - 1]) }
        }
    }
}

/// (year, month, day) of ms since the epoch, UTC.
fn civil(ms: u64) -> (i64, usize, i64) {
    let z = (ms / 86_400_000) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m as usize, d)
}

pub fn now_ms() -> u64 {
    web_time::SystemTime::now().duration_since(web_time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

pub fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

// ---- order and filter (web/nav.js sortWorks, the home's filter)

/// Names as Windows Explorer orders them: case and accents aside, numbers by value ("c2" before "c10").
pub fn natural(a: &str, b: &str) -> Ordering {
    let (a, b) = (fold(a), fold(b));
    let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (x.peek().copied(), y.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(c), Some(d)) if c.is_ascii_digit() && d.is_ascii_digit() => {
                let take = |it: &mut std::iter::Peekable<std::str::Chars>| {
                    let mut s = String::new();
                    while let Some(c) = it.peek().copied().filter(char::is_ascii_digit) {
                        s.push(c);
                        it.next();
                    }
                    s
                };
                let (n, m) = (take(&mut x), take(&mut y));
                let (n2, m2) = (n.trim_start_matches('0'), m.trim_start_matches('0'));
                let o = n2.len().cmp(&m2.len()).then_with(|| n2.cmp(m2));
                if o != Ordering::Equal {
                    return o;
                }
            }
            (Some(c), Some(d)) => {
                if c != d {
                    return c.cmp(&d);
                }
                x.next();
                y.next();
            }
        }
    }
}

/// Lower case without accents.
pub fn fold(s: &str) -> String {
    s.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'á' | 'à' | 'ä' | 'â' => 'a',
            'é' | 'è' | 'ë' | 'ê' => 'e',
            'í' | 'ì' | 'ï' | 'î' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' => 'o',
            'ú' | 'ù' | 'ü' | 'û' => 'u',
            'ñ' => 'n',
            c => c,
        })
        .collect()
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Sort {
    /// The ones changed last first, then by name.
    #[default]
    Recent,
    Name,
}

/// The works shown on the home: those whose name or id holds `q`, in the order asked. `changed(id)`: the work's
/// last change (0 while its chapters are not in).
pub fn shown_works<'a>(works: &'a [Work], q: &str, sort: Sort, changed: impl Fn(&str) -> u64) -> Vec<&'a Work> {
    let q = fold(q.trim());
    let mut out: Vec<&Work> = works.iter().filter(|w| q.is_empty() || fold(w.name()).contains(&q) || w.id.contains(&q)).collect();
    let by_name = |a: &&Work, b: &&Work| natural(a.name(), b.name());
    match sort {
        Sort::Name => out.sort_by(by_name),
        Sort::Recent => out.sort_by(|a, b| changed(&b.id).cmp(&changed(&a.id)).then_with(|| by_name(a, b))),
    }
    out
}

// ---- the sidebar's tree and a work's chapters (web/nav.js treeRows)

/// A row of the sidebar's tree: a work, one of its folders, one of its chapters, one of a chapter's pages. A folder or
/// a chapter sits as deep as its path (`depth`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Row {
    Work(String),
    Folder { work: String, path: String },
    Chapter { work: String, chapter: String },
    Page { work: String, chapter: String, page: String },
}

impl Row {
    /// How far in it is drawn: a work at 0, a chapter or folder one more than its folders, a page under its chapter.
    pub fn depth(&self) -> usize {
        match self {
            Row::Work(_) => 0,
            Row::Folder { path, .. } => 1 + path.matches('/').count(),
            Row::Chapter { chapter, .. } => 1 + chapter.matches('/').count(),
            Row::Page { chapter, .. } => 2 + chapter.matches('/').count(),
        }
    }
}

/// A work's chapters or folders in tree order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Node {
    Folder(String),
    Chapter(String),
}

/// Every folder of a work: the ones the server lists and the ones its chapters sit in.
pub fn all_folders(chapters: &[String], folders: &[String]) -> Vec<String> {
    let mut all: Vec<String> = folders.to_vec();
    for c in chapters {
        let segs: Vec<&str> = parent(c).split('/').filter(|s| !s.is_empty()).collect();
        for i in 1..=segs.len() {
            let f = segs[..i].join("/");
            if !all.contains(&f) {
                all.push(f);
            }
        }
    }
    all.sort_by(|a, b| natural(a, b));
    all
}

/// A work's chapters and folders as a tree: at each level its chapters first, then its folders, each with what it
/// holds unless it is shut (`shut(folder)`).
pub fn chapter_tree(chapters: &[String], folders: &[String], shut: impl Fn(&str) -> bool) -> Vec<Node> {
    let all = all_folders(chapters, folders);
    let mut out = vec![];
    fn walk(dir: &str, chapters: &[String], all: &[String], shut: &dyn Fn(&str) -> bool, out: &mut Vec<Node>) {
        let mut chs: Vec<&String> = chapters.iter().filter(|c| parent(c) == dir).collect();
        chs.sort_by(|a, b| natural(a, b));
        out.extend(chs.into_iter().map(|c| Node::Chapter(c.clone())));
        for f in all.iter().filter(|f| parent(f) == dir) {
            out.push(Node::Folder(f.clone()));
            if !shut(f) {
                walk(f, chapters, all, shut, out);
            }
        }
    }
    walk("", chapters, &all, &shut, &mut out);
    out
}

/// The chapters inside a folder (at any depth).
pub fn chapters_in<'a>(chapters: &'a [String], folder: &str) -> Vec<&'a String> {
    let pre = format!("{folder}/");
    chapters.iter().filter(|c| c.starts_with(&pre)).collect()
}

/// A folder's stages: its chapters' added up.
pub fn folder_stages(p: &Project, folder: &str) -> Stages {
    let inside: Vec<String> = chapters_in(&p.chapters, folder).into_iter().cloned().collect();
    stages(&sum_of(&p.summary, &inside), &p.langs)
}

/// The folders a chapter or a folder (`is_folder`) at `path` can move into: the top of the work ("") and every folder
/// but where it is now (and, for a folder, itself and what is inside it).
pub fn move_targets(path: &str, folders: &[String], is_folder: bool) -> Vec<String> {
    let from = parent(path);
    std::iter::once(String::new())
        .chain(folders.iter().cloned())
        .filter(|f| f != from && !(is_folder && (f == path || f.starts_with(&format!("{path}/")))))
        .collect()
}

/// Where a chapter or a folder lands moved into `into`: its own name under it.
pub fn moved_to(path: &str, into: &str) -> String {
    if into.is_empty() { leaf(path).to_string() } else { format!("{into}/{}", leaf(path)) }
}

/// The tree's rows in order: each work, its chapters and folders when the work is open (`open_work`; `chapters(work)`:
/// its chapters and folders, None while they load), a folder's inside unless it is shut (`shut(work, folder)`), a
/// chapter's pages when it is open too (`pages(work, chapter)`: its pages, None while they load or when it is shut).
pub fn tree_rows(
    works: &[&Work],
    open_work: impl Fn(&str) -> bool,
    chapters: impl Fn(&str) -> Option<(Vec<String>, Vec<String>)>,
    shut: impl Fn(&str, &str) -> bool,
    pages: impl Fn(&str, &str) -> Option<Vec<String>>,
) -> Vec<Row> {
    let mut out = vec![];
    for w in works {
        out.push(Row::Work(w.id.clone()));
        if !open_work(&w.id) {
            continue;
        }
        let (chs, folders) = chapters(&w.id).unwrap_or_default();
        for n in chapter_tree(&chs, &folders, |f| shut(&w.id, f)) {
            match n {
                Node::Folder(path) => out.push(Row::Folder { work: w.id.clone(), path }),
                Node::Chapter(ch) => {
                    out.push(Row::Chapter { work: w.id.clone(), chapter: ch.clone() });
                    for pg in pages(&w.id, &ch).unwrap_or_default() {
                        out.push(Row::Page { work: w.id.clone(), chapter: ch.clone(), page: pg });
                    }
                }
            }
        }
    }
    out
}

pub fn parent(ch: &str) -> &str {
    ch.rfind('/').map(|i| &ch[..i]).unwrap_or("")
}

pub fn leaf(ch: &str) -> &str {
    ch.rfind('/').map(|i| &ch[i + 1..]).unwrap_or(ch)
}

/// Where a key takes the focus in a list of `n` items laid in rows of `per_row` (1 for a list): None stays put.
pub fn step_focus(at: Option<usize>, n: usize, per_row: usize, key: Key) -> Option<usize> {
    if n == 0 {
        return None;
    }
    let Some(i) = at else { return Some(0) };
    let per_row = per_row.max(1);
    let j = match key {
        Key::Left => i.checked_sub(1)?,
        Key::Right => i + 1,
        Key::Up => i.checked_sub(per_row)?,
        Key::Down => (i + per_row).min(n - 1),
    };
    (j < n && j != i).then_some(j)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Left,
    Right,
    Up,
    Down,
}

// ---- the quick finder (web/nav.js quickMatches)

/// A place the finder offers: a work, a chapter or a page; `recent`: its place among the last opened.
#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    pub work: String,
    pub title: String,
    pub chapter: String,
    pub page: String,
    pub recent: Option<usize>,
}

impl Place {
    fn depth(&self) -> usize {
        if !self.page.is_empty() {
            2
        } else if !self.chapter.is_empty() {
            1
        } else {
            0
        }
    }
}

fn nums(s: &str) -> Vec<u64> {
    let mut out = vec![];
    let mut cur = String::new();
    for c in s.chars().chain(std::iter::once(' ')) {
        if c.is_ascii_digit() {
            cur.push(c);
        } else if !cur.is_empty() {
            out.push(cur.parse().unwrap_or(u64::MAX));
            cur.clear();
        }
    }
    out
}

/// One query word against one part of a place: a number is a number in it ("3" finds "c003", "p12" finds "p012"); else
/// the start of a word in it (better) or anywhere in it. 0 (no), 1 (inside), 2 (a word's start), 3 (all of it).
pub fn word_hit(word: &str, text: &str) -> u32 {
    let (w, t) = (fold(word), fold(text));
    if w.is_empty() || t.is_empty() {
        return 0;
    }
    if t == w {
        return 3;
    }
    let lead = w.chars().next().filter(|c| c.is_ascii_lowercase());
    let digits = if lead.is_some() { &w[1..] } else { &w[..] };
    let is_num = !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit());
    if is_num && nums(&t).contains(&digits.parse().unwrap_or(u64::MAX)) && lead.is_none_or(|c| t.contains(c)) {
        return 2;
    }
    let starts = t.match_indices(&w).any(|(i, _)| t[..i].chars().last().is_none_or(|c| !c.is_ascii_alphanumeric()));
    if starts {
        return 2;
    }
    if !is_num && t.contains(&w) { 1 } else { 0 }
}

/// The places that match `q`, best first: every word must hit, in order, the work, then the chapter, then the page;
/// a place deeper than one level past the last word that hit is left out ("dn" shows the work and its chapters, not
/// every page). With nothing typed: the works, their chapters and the recent places. `here`: the work open (first).
pub fn matches<'a>(items: &'a [Place], q: &str, here: &str, limit: usize) -> Vec<&'a Place> {
    let words: Vec<&str> = q.split_whitespace().collect();
    let mut out: Vec<(f64, usize, &Place)> = vec![];
    for it in items {
        let parts = [format!("{} {}", it.work, it.title), it.chapter.clone(), it.page.clone()];
        let depth = it.depth();
        let (mut at, mut score, mut last, mut ok) = (0usize, 0f64, -1i64, true);
        for w in &words {
            let mut hit = 0;
            while at <= depth {
                hit = word_hit(w, &parts[at]);
                if hit > 0 {
                    break;
                }
                at += 1;
            }
            if hit == 0 {
                ok = false;
                break;
            }
            score += hit as f64;
            last = at as i64;
        }
        if !ok || (!words.is_empty() && depth as i64 > last + 1) || (words.is_empty() && depth > 1 && it.recent.is_none()) {
            continue;
        }
        score -= depth as f64 - last.max(0) as f64;
        if let Some(r) = it.recent {
            score += 2.0 + 1.0 / (1.0 + r as f64);
        }
        if !here.is_empty() && it.work == here {
            score += 0.5;
        }
        out.push((score, depth, it));
    }
    out.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(Ordering::Equal).then(a.1.cmp(&b.1)));
    out.into_iter().take(limit).map(|x| x.2).collect()
}

// ---- a new chapter's pages (web/projects.js makePlan, renumber, cleanPath)

/// An image picked to upload: its path below what was picked ("vol1/cap 1/01.jpg"), its size and its width and height.
#[derive(Debug, Clone, PartialEq)]
pub struct Picked {
    pub path: String,
    pub size: u64,
}

impl Picked {
    pub fn name(&self) -> &str {
        leaf(&self.path)
    }
}

/// The most a page's file may weigh going up (the server's limit on a page's upload).
pub const PAGE_MAX_BYTES: u64 = 100 * 1024 * 1024;

/// Why a picked image can't go up, known before it's sent: an empty file, one past the server's limit.
pub fn wont_fit(p: &Picked) -> Option<String> {
    if p.size == 0 {
        return Some(format!("{} (el archivo está vacío)", p.path));
    }
    (p.size > PAGE_MAX_BYTES).then(|| format!("{} (pesa {} MB: una página puede pesar hasta 100 MB)", p.path, p.size / (1024 * 1024)))
}

/// What an upload that left pages behind says: how many, and the first ones by name with why (the same reason once).
pub fn upload_failures(failed: usize, why: &[String]) -> String {
    let head = format!("{} sin subir", plural(failed, "página quedó", "páginas quedaron"));
    let Some(first) = why.first() else { return format!("{head}. Vuelve a añadirlas al capítulo.") };
    // (every page with the same reason: said once, for all)
    let reason = |w: &str| w.split_once(": ").map_or(w.to_string(), |(_, r)| r.to_string());
    if why.len() > 1 && why.iter().all(|w| reason(w) == reason(first)) {
        return format!("{head}. {}", reason(first));
    }
    // (one line each, the file's name quoted: «cortada» reads as a name, never as a word of the sentence)
    let line = |w: &str| w.split_once(": ").map_or(w.to_string(), |(n, r)| format!("«{n}»: {r}"));
    let shown: Vec<String> = why.iter().take(3).map(|w| line(w)).collect();
    let more = if why.len() > 3 { format!("\nY {} más.", why.len() - 3) } else { String::new() };
    if why.len() == 1 {
        return format!("{head}. {}", shown[0]);
    }
    format!("{head}:\n{}{more}", shown.join("\n"))
}

/// The picked images that can go up, each with its source; the rest said in `ignored`, each with why.
pub fn fit_to_upload<S>(got: Vec<(Picked, S)>, ignored: &mut Vec<String>) -> Vec<(Picked, S)> {
    got.into_iter()
        .filter(|(p, _)| match wont_fit(p) {
            Some(why) => {
                ignored.push(why);
                false
            }
            None => true,
        })
        .collect()
}

/// A chapter to make: its name and its pages (`from`: the index in the picked list, `to`: the page's name);
/// `exists`: the work has it already, and then `mode` says what goes up.
#[derive(Debug, Clone, PartialEq)]
pub struct PlanChapter {
    pub name: String,
    pub pages: Vec<(usize, String)>,
    pub bytes: u64,
    pub exists: bool,
    pub mode: Existing,
}

/// What a chapter the work has already gets (the web's «ya existe» choices).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Existing {
    /// Only the pages it lacks go up.
    #[default]
    Add,
    /// Its pages go to the trash and these take their place.
    Replace,
    /// Nothing of it goes up.
    Skip,
}

impl Existing {
    pub const ALL: [Existing; 3] = [Existing::Add, Existing::Replace, Existing::Skip];

    pub fn es(self) -> &'static str {
        match self {
            Existing::Add => "Añadir las que faltan",
            Existing::Replace => "Reemplazar todo",
            Existing::Skip => "No subir",
        }
    }
}

impl PlanChapter {
    /// `api/chapter/import`'s mode for it.
    pub fn import_mode(&self) -> &'static str {
        match (self.exists, self.mode) {
            (false, _) => "new",
            (true, Existing::Replace) => "replace",
            (true, _) => "add",
        }
    }

    /// Whether anything of it goes up.
    pub fn goes(&self) -> bool {
        !(self.exists && self.mode == Existing::Skip)
    }

    /// Renamed in the plan as it is typed (`known`: the work's chapters): a name the work has makes it an existing
    /// one. The name is cleaned when the plan goes up (`clean_path`).
    pub fn rename(&mut self, to: &str, known: &[String]) {
        self.name = to.to_string();
        let clean = clean_path(to);
        self.exists = known.contains(&clean);
    }
}

pub fn is_image(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    [".jpg", ".jpeg", ".png", ".webp"].iter().any(|e| n.ends_with(e))
}

/// Folders and files the importer skips (the Mac's, hidden ones, Windows' thumbnails).
pub fn skipped(path: &str) -> bool {
    path.split('/').any(|s| s == "__MACOSX" || s.starts_with('.') || s.eq_ignore_ascii_case("thumbs.db") || s.eq_ignore_ascii_case("desktop.ini"))
}

/// A folder path as a chapter name: no characters a file name can't hold, at most four levels.
pub fn clean_path(p: &str) -> String {
    let bad = |c: char| "\\:*?\"<>|#%".contains(c) || (c as u32) < 0x20;
    let segs: Vec<String> = p
        .split('/')
        .map(|s| {
            let s: String = s.chars().map(|c| if bad(c) { ' ' } else { c }).collect();
            let s = s.trim_start_matches(|c: char| c.is_whitespace() || c == '.' || c == '_');
            s.split_whitespace().collect::<Vec<_>>().join(" ")
        })
        .filter(|s| !s.is_empty())
        .collect();
    segs[segs.len().saturating_sub(4)..].join("/")
}

/// The chapters a work has already.
pub fn known_of(p: Option<&Project>) -> Vec<String> {
    p.map_or(vec![], |p| p.chapters.clone())
}

/// A page's name at most this long, in bytes (the server's `library::PAGE_NAME_MAX`).
pub const PAGE_NAME_MAX: usize = 120;

/// The name a page gets from its file: the file's own name (never its folder's or its archive's path) without the extension.
pub fn page_name(file: &str) -> String {
    let leaf = file.rsplit(['/', '\\']).next().unwrap_or(file);
    let stem = if is_image(leaf) { leaf.rsplit_once('.').map_or(leaf, |(s, _)| s) } else { leaf };
    clean_page_name(stem)
}

/// A name changed the smallest way it can be used on every system and in our paths, the same rules as the server's
/// `library::clean_page_name`, which has the last word: a character no file name can hold becomes `_`; dots, underscores
/// and spaces go from its start, spaces and dots from its end; a name Windows keeps for itself (CON, COM1...) gets `_`;
/// `credits`, in any case, is the credits page; a name that would read as another page's file (`a.reject`) has its dot
/// as `_`; nothing left is `pagina`.
pub fn clean_page_name(stem: &str) -> String {
    let swapped: String = stem.chars().map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { '_' } else { c }).collect();
    let bare = |s: &str| {
        s.trim_start_matches(|c: char| c == '.' || c == '_' || c.is_whitespace()).trim_end_matches(|c: char| c == '.' || c.is_whitespace()).to_string()
    };
    let mut out = bare(&swapped);
    if out.len() > PAGE_NAME_MAX {
        let mut end = PAGE_NAME_MAX;
        while !out.is_char_boundary(end) {
            end -= 1;
        }
        out = bare(&out[..end]);
    }
    if out.is_empty() {
        return "pagina".into();
    }
    if out.eq_ignore_ascii_case("credits") {
        return "credits".into();
    }
    let first = out.split('.').next().unwrap_or_default().to_ascii_lowercase();
    let port = |p: &str| first.strip_prefix(p).is_some_and(|n| n.len() == 1 && n.as_bytes()[0].is_ascii_digit() && n != "0");
    if ["con", "prn", "aux", "nul"].contains(&first.as_str()) || port("com") || port("lpt") {
        out.insert(first.len(), '_');
    }
    for side in [".reject", ".nums", ".fonts", ".order", ".seen"] {
        if out.to_lowercase().ends_with(side) {
            let at = out.len() - side.len();
            out.replace_range(at..at + 1, "_");
        }
    }
    out
}

/// `name`, or the first of "name (2)", "name (3)" no page in `taken` has, in any case: as Explorer does.
pub fn free_page_name(name: &str, taken: &[String]) -> String {
    let has = |n: &str| taken.iter().any(|t| t.to_lowercase() == n.to_lowercase());
    if !has(name) {
        return name.to_string();
    }
    (2..).map(|k| format!("{name} ({k})")).find(|n| !has(n)).unwrap()
}

/// The chapters a set of images makes in a work with the chapters `known`: one per folder (the folders kept: "vol1/cap 1"),
/// loose images one chapter ("capítulo N"); each page named after its file (`page_name`), in Explorer's order.
pub fn plan(items: &[Picked], known: &[String]) -> Vec<PlanChapter> {
    let mut groups: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (i, it) in items.iter().enumerate() {
        groups.entry(parent(&it.path).to_string()).or_default().push(i);
    }
    let mut dirs: Vec<String> = groups.keys().cloned().collect();
    dirs.sort_by(|a, b| natural(a, b));
    let mut loose = known.len() + 1;
    let mut out: Vec<PlanChapter> = dirs
        .into_iter()
        .map(|dir| {
            let mut idx = groups.remove(&dir).unwrap_or_default();
            idx.sort_by(|a, b| natural(items[*a].name(), items[*b].name()));
            let name = match clean_path(&dir) {
                n if n.is_empty() => {
                    loose += 1;
                    format!("capítulo {}", loose - 1)
                }
                n => n,
            };
            let exists = known.contains(&name);
            PlanChapter {
                bytes: idx.iter().map(|&i| items[i].size).sum(),
                name,
                pages: {
                    let mut taken: Vec<String> = vec![];
                    idx.into_iter()
                        .map(|i| {
                            let name = free_page_name(&page_name(items[i].name()), &taken);
                            taken.push(name.clone());
                            (i, name)
                        })
                        .collect()
                },
                exists,
                mode: Existing::Add,
            }
        })
        .collect();
    out.retain(|c| !c.pages.is_empty());
    out
}

/// The name a work takes from what was dropped on the works: the one folder or archive it all came in.
pub fn name_from(items: &[Picked]) -> String {
    let top = |p: &Picked| p.path.split_once('/').map(|(t, _)| t.to_string());
    let Some(first) = items.first().and_then(top) else { return String::new() };
    if items.iter().all(|p| top(p).as_deref() == Some(first.as_str())) { first } else { String::new() }
}

// ---- a work's chapters and a chapter's pages (web/projects.js chMatch, renderChapter, insertPages)

/// A chapter still has pages to approve in some language, or no pages at all (Por hacer).
pub fn to_do(s: Option<&ChapterSummary>, langs: &[String]) -> bool {
    s.is_none_or(|s| s.pages == 0 || stages(s, langs).appr < s.pages)
}

/// What a work's list shows: with Por hacer or words typed, the chapters that match with their whole paths, in order; else
/// its chapters and folders as a tree. -> the rows, and whether they are flat.
pub fn chapter_rows(p: &Project, todo: bool, q: &str, shut: impl Fn(&str) -> bool) -> (Vec<Node>, bool) {
    let q = fold(q.trim());
    if !todo && q.is_empty() {
        return (chapter_tree(&p.chapters, &p.folders, shut), false);
    }
    let mut hits: Vec<&String> =
        p.chapters.iter().filter(|c| (!todo || to_do(p.summary.get(*c), &p.langs)) && (q.is_empty() || fold(c).contains(&q))).collect();
    hits.sort_by(|a, b| natural(a, b));
    (hits.into_iter().map(|c| Node::Chapter(c.clone())).collect(), true)
}

/// Where a chapter or a folder (`folder`) lands dropped on folder `into` ("" the top); None when that moves nothing or
/// can't be: where it is already, a folder into itself or into what it holds.
pub fn drop_to(path: &str, folder: bool, into: &str) -> Option<String> {
    if parent(path) == into || (folder && (into == path || into.starts_with(&format!("{path}/")))) {
        return None;
    }
    Some(moved_to(path, into))
}

/// The chapter after `ch` in the work's order.
pub fn next_chapter<'a>(chapters: &'a [String], ch: &str) -> Option<&'a String> {
    chapters.iter().position(|c| c == ch).and_then(|i| chapters.get(i + 1))
}

/// The page a chapter's main button opens and whether it is where the person left it: the page left in this chapter
/// (`left`: the work's chapter and page) while it still has it, else its first.
pub fn resume_page<'a>(left: Option<&(String, String)>, ch: &str, pages: &'a [String]) -> Option<(&'a String, bool)> {
    if let Some((c, p)) = left
        && c == ch
        && let Some(pg) = pages.iter().find(|x| *x == p)
    {
        return Some((pg, true));
    }
    pages.first().map(|p| (p, false))
}

/// The pages with `page` at position `slot` of the list.
pub fn move_to(order: &[String], page: &str, slot: usize) -> Vec<String> {
    let mut out: Vec<String> = order.iter().filter(|p| *p != page).cloned().collect();
    if out.len() < order.len() {
        out.insert(slot.min(out.len()), page.to_string());
    }
    out
}

/// A chapter's whole order after its `shown` pages were reordered: the ones hidden (on their way out, they can still be
/// taken back) keep their positions.
pub fn with_hidden(all: &[String], shown: &[String]) -> Vec<String> {
    let mut next = shown.iter();
    all.iter().map(|p| if shown.contains(p) { next.next().unwrap_or(p).clone() } else { p.clone() }).collect()
}

/// Images to add to a chapter with `pages`, in Explorer's order, each named after its file, with " (2)" when the chapter has
/// that name: (its index in `items`, its name). What isn't an image stays out.
pub fn added_names(pages: &[String], items: &[Picked]) -> Vec<(usize, String)> {
    let mut idx: Vec<usize> = (0..items.len()).filter(|i| is_image(items[*i].name())).collect();
    idx.sort_by(|a, b| natural(items[*a].name(), items[*b].name()));
    let mut taken = pages.to_vec();
    idx.into_iter()
        .map(|i| {
            let name = free_page_name(&page_name(items[i].name()), &taken);
            taken.push(name.clone());
            (i, name)
        })
        .collect()
}

/// A page's name where it has to be short: whole up to `most` letters, else its start and an ellipsis.
pub fn short_name(name: &str, most: usize) -> String {
    if name.chars().count() <= most {
        return name.to_string();
    }
    format!("{}…", name.chars().take(most - 1).collect::<String>().trim_end())
}

/// The chapter's order with `names` put after page `after` (it left meanwhile, or None: at the end).
pub fn with_inserted(pages: &[String], names: &[String], after: Option<&str>) -> Vec<String> {
    let i = after.and_then(|pg| pages.iter().position(|p| p == pg)).map_or(pages.len(), |i| i + 1);
    let mut out = pages[..i].to_vec();
    out.extend_from_slice(names);
    out.extend_from_slice(&pages[i..]);
    out
}

/// A chapter's path as the top bar shows it: each folder and the chapter, each with its whole path.
pub fn crumbs(chapter: &str) -> Vec<(&str, &str)> {
    chapter
        .char_indices()
        .filter(|(_, c)| *c == '/')
        .map(|(i, _)| i)
        .chain([chapter.len()])
        .scan(0, |from, end| {
            let seg = (&chapter[*from..end], &chapter[..end]);
            *from = end + 1;
            Some(seg)
        })
        .collect()
}

/// The pages a filter leaves (their indexes): by what the name contains, in any case.
pub fn pages_matching(names: &[String], q: &str) -> Vec<usize> {
    let q = q.trim().to_lowercase();
    names.iter().enumerate().filter(|(_, n)| q.is_empty() || n.to_lowercase().contains(&q)).map(|(i, _)| i).collect()
}

pub fn bytes_es(b: u64) -> String {
    match b {
        b if b >= 1_000_000_000 => format!("{:.2} GB", b as f64 / 1e9),
        b if b >= 1_000_000 => format!("{:.1} MB", b as f64 / 1e6),
        b => format!("{} KB", b.div_ceil(1000)),
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn a_progress_line_says_what_is_approved() {
        let st = |appr, ok| Stages { pages: 6, appr, ok, psd: 0, none: 6 - appr - ok };
        assert_eq!(st(0, 6).line(), "6 de 6 páginas con su texto");
        assert_eq!(st(1, 3).line(), "4 de 6 páginas con su texto, 1 aprobada");
        assert_eq!(st(6, 0).line(), "6 de 6 páginas aprobadas");
    }
    use super::*;

    fn sum(pages: usize, psd: usize, ok: usize, appr: &[(&str, usize)], changed: u64) -> ChapterSummary {
        ChapterSummary { pages, psd, ok, approved: appr.iter().map(|(l, n)| (l.to_string(), *n)).collect(), changed, ..Default::default() }
    }

    fn work(id: &str, title: &str) -> Work {
        Work { id: id.into(), title: Some(title.into()), langs: vec![], chapters: 1, cover: None, scan: None }
    }

    #[test]
    fn progress_counts_as_the_web() {
        let langs = vec!["es".to_string(), "en".to_string()];
        // (approved in the language furthest behind; up to date and with a PSD stack on it)
        let st = stages(&sum(10, 8, 5, &[("es", 3), ("en", 2)], 0), &langs);
        assert_eq!(st, Stages { pages: 10, appr: 2, ok: 3, psd: 3, none: 2 });
        assert_eq!((st.done(), st.pct()), (5, 50));
        // (approved but no longer up to date still counts as approved; counts never pass the pages)
        let st = stages(&sum(4, 9, 1, &[("es", 3), ("en", 3)], 0), &langs);
        assert_eq!(st, Stages { pages: 4, appr: 3, ok: 0, psd: 1, none: 0 });
        assert_eq!(stages(&sum(3, 3, 3, &[("es", 3)], 0), &[]).appr, 0, "no languages: nothing approved");
        assert_eq!(count_es(&Stages::default()), "sin páginas");
        let map: BTreeMap<String, ChapterSummary> =
            [("c1".to_string(), sum(100, 90, 70, &[("es", 9)], 5)), ("c2".to_string(), sum(21, 20, 9, &[("es", 0)], 9))].into();
        let all = sum_of(&map, &["c1".into(), "c2".into(), "gone".into()]);
        assert_eq!((all.pages, all.psd, all.ok, all.approved["es"], all.changed), (121, 110, 79, 9, 9));
        assert_eq!(count_es(&stages(&all, &["es".into()])), "79/121");
        assert_eq!(stages(&all, &["es".into()]).pct(), 65);
    }

    #[test]
    fn ago_reads_like_the_web() {
        let now = 1_762_214_400_000; // 4 nov 2025
        assert_eq!(ago_es(0, now), "");
        assert_eq!(ago_es(now - 30_000, now), "ahora");
        assert_eq!(ago_es(now - 5 * 60_000, now), "hace 5 min");
        assert_eq!(ago_es(now - 3 * 3_600_000, now), "hace 3 h");
        assert_eq!(ago_es(now - 2 * 86_400_000, now), "hace 2 d");
        assert_eq!(ago_es(now - 40 * 86_400_000, now), "25 sept");
        assert_eq!(ago_es(now - 400 * 86_400_000, now), "30 sept 2024");
    }

    #[test]
    fn natural_order() {
        let mut v = vec!["c10", "c2", "C1", "vol1/c003", "p001", "Árbol", "abeja"];
        v.sort_by(|a, b| natural(a, b));
        assert_eq!(v, ["abeja", "Árbol", "C1", "c2", "c10", "p001", "vol1/c003"]);
        assert_eq!(natural("p007", "p7"), Ordering::Equal);
    }

    #[test]
    fn works_filter_and_sort() {
        let ws = vec![work("sbr", "Steel Ball Run"), work("dn", "Death Note"), work("yeo", "Yeosin"), work("x", "árbol")];
        let changed = |id: &str| match id {
            "yeo" => 30,
            "dn" => 20,
            _ => 0,
        };
        let ids = |v: Vec<&Work>| v.iter().map(|w| w.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(shown_works(&ws, "", Sort::Name, changed)), ["x", "dn", "sbr", "yeo"]);
        assert_eq!(ids(shown_works(&ws, "", Sort::Recent, changed)), ["yeo", "dn", "x", "sbr"]);
        assert_eq!(ids(shown_works(&ws, " ball ", Sort::Recent, changed)), ["sbr"]);
        assert_eq!(ids(shown_works(&ws, "ARBOL", Sort::Name, changed)), ["x"], "case and accents aside");
        assert_eq!(ids(shown_works(&ws, "dn", Sort::Name, changed)), ["dn"], "by id too");
        assert!(shown_works(&ws, "zzz", Sort::Name, changed).is_empty());
    }

    #[test]
    fn tree_opens_works_folders_and_chapters() {
        let ws = [work("a", "A"), work("b", "B")];
        let refs: Vec<&Work> = ws.iter().collect();
        let chs = |w: &str| (w == "a").then(|| (vec!["vol2/c010".into(), "c2".into(), "vol2/c9".into(), "vol3/x/c1".into()], vec!["vacía".into()]));
        let rows = tree_rows(&refs, |w| w == "a", chs, |_, f| f == "vol3", |_, ch| (ch == "c2").then(|| vec!["p001".into(), "p002".into()]));
        let ch = |c: &str| Row::Chapter { work: "a".into(), chapter: c.into() };
        let fo = |f: &str| Row::Folder { work: "a".into(), path: f.into() };
        let pg = |p: &str| Row::Page { work: "a".into(), chapter: "c2".into(), page: p.into() };
        assert_eq!(
            rows,
            vec![
                Row::Work("a".into()),
                ch("c2"),
                pg("p001"),
                pg("p002"),
                fo("vacía"),
                fo("vol2"),
                ch("vol2/c9"),
                ch("vol2/c010"),
                fo("vol3"),
                Row::Work("b".into())
            ],
            "chapters first, then folders; vol3 shut"
        );
        assert_eq!(rows.iter().map(Row::depth).collect::<Vec<_>>(), [0, 1, 2, 2, 1, 1, 2, 2, 1, 0]);
        assert_eq!((leaf("vol2/c9"), parent("vol2/c9"), leaf("c2"), parent("c2")), ("c9", "vol2", "c2", ""));
        // (a folder's inner folder comes from its chapters' paths; open, it shows)
        let all = chapter_tree(&["vol3/x/c1".into()], &[], |_| false);
        assert_eq!(all, [Node::Folder("vol3".into()), Node::Folder("vol3/x".into()), Node::Chapter("vol3/x/c1".into())]);
    }

    #[test]
    fn folders_count_and_move() {
        let mut p = Project {
            id: "a".into(),
            langs: vec!["es".into()],
            base_lang: "es".into(),
            chapters: vec![],
            folders: vec![],
            rules_title: None,
            summary: BTreeMap::new(),
        };
        p.chapters = vec!["vol1/c1".into(), "vol1/c2".into(), "vol10/c1".into(), "c0".into()];
        p.summary.insert("vol1/c1".into(), sum(10, 10, 4, &[], 0));
        p.summary.insert("vol1/c2".into(), sum(5, 0, 0, &[], 0));
        p.summary.insert("vol10/c1".into(), sum(7, 7, 7, &[], 0));
        assert_eq!(count_es(&folder_stages(&p, "vol1")), "4/15", "vol10 is not inside vol1");
        let folders = vec!["vol1".to_string(), "vol1/extra".to_string(), "vol2".to_string()];
        assert_eq!(move_targets("vol1/c1", &folders, false), ["", "vol1/extra", "vol2"], "not where it is");
        assert_eq!(move_targets("c0", &folders, false), ["vol1", "vol1/extra", "vol2"]);
        assert_eq!(move_targets("vol1", &folders, true), ["vol2"], "not into itself");
        assert_eq!((moved_to("vol1/c1", "vol2"), moved_to("vol1/c1", "")), ("vol2/c1".to_string(), "c1".to_string()));
    }

    #[test]
    fn arrows_move_the_focus() {
        use Key::*;
        assert_eq!(step_focus(None, 5, 3, Down), Some(0), "the first key lands on the first");
        assert_eq!(step_focus(Some(0), 5, 3, Down), Some(3));
        assert_eq!(step_focus(Some(3), 5, 3, Down), Some(4), "the last row's end");
        assert_eq!(step_focus(Some(4), 5, 3, Down), None);
        assert_eq!(step_focus(Some(4), 5, 3, Up), Some(1));
        assert_eq!(step_focus(Some(1), 5, 3, Up), None);
        assert_eq!(step_focus(Some(0), 5, 3, Left), None);
        assert_eq!(step_focus(Some(2), 5, 3, Right), Some(3), "right goes on to the next row");
        assert_eq!(step_focus(Some(4), 5, 3, Right), None);
        assert_eq!(step_focus(Some(0), 0, 3, Right), None);
    }

    #[test]
    fn finder_matches_like_the_web() {
        let p = |w: &str, t: &str, c: &str, pg: &str| Place { work: w.into(), title: t.into(), chapter: c.into(), page: pg.into(), recent: None };
        let items = vec![
            p("dn", "Death Note", "", ""),
            p("dn", "Death Note", "c003", ""),
            p("dn", "Death Note", "c003", "p012"),
            p("sbr", "Steel Ball Run", "", ""),
            p("sbr", "Steel Ball Run", "vol1/c003", ""),
        ];
        assert_eq!(word_hit("3", "c003"), 2);
        assert_eq!(word_hit("p12", "p012"), 2);
        assert_eq!(word_hit("p12", "c012"), 0);
        assert_eq!(word_hit("ball", "sbr Steel Ball Run"), 2);
        assert_eq!(word_hit("all", "sbr Steel Ball Run"), 1);
        assert_eq!(word_hit("note", "dn death note"), 2);
        let m = |q: &str| matches(&items, q, "", 10).iter().map(|x| format!("{}/{}/{}", x.work, x.chapter, x.page)).collect::<Vec<_>>();
        assert_eq!(m("dn 3 p12"), ["dn/c003/p012"]);
        assert_eq!(m("dn"), ["dn//", "dn/c003/"], "the work and its chapters, not every page");
        assert_eq!(m("steel ball"), ["sbr//", "sbr/vol1/c003/"]);
        assert_eq!(m("3")[..2], ["dn/c003/".to_string(), "sbr/vol1/c003/".to_string()]);
        assert!(m("zzz").is_empty());
        // (nothing typed: works and chapters; the work open first)
        assert_eq!(matches(&items, "", "sbr", 10)[0].work, "sbr");
        assert_eq!(matches(&items, "", "", 10).len(), 4);
    }

    #[test]
    fn a_new_chapters_pages_are_named() {
        let it = |p: &str| Picked { path: p.into(), size: 1000 };
        let items = vec![
            it("10.jpg"),
            it("2.jpg"),
            it("1.jpg"),
            it("créditos.png"),
            it("Credits.PNG"),
            it("vol1/cap 2/Scan 01.JPG"),
            it("vol1/cap 1/p177.jpg"),
            it("vol1/cap 1/cap-01.jpg"),
            it("vol1/cap 2/sub/SCAN 01.png"),
        ];
        let p = plan(&items, &["a".to_string(), "b".to_string()]);
        let names: Vec<_> = p.iter().map(|c| (c.name.as_str(), c.pages.iter().map(|(_, n)| n.as_str()).collect::<Vec<_>>())).collect();
        assert_eq!(names[0], ("capítulo 3", vec!["1", "2", "10", "créditos", "credits"]), "Explorer's order, each its file's name");
        assert_eq!(names[1], ("vol1/cap 1", vec!["cap-01", "p177"]));
        assert_eq!(names[2], ("vol1/cap 2", vec!["Scan 01"]));
        assert_eq!(names[3], ("vol1/cap 2/sub", vec!["SCAN 01"]), "its own chapter, its own name");
        assert_eq!(p[0].pages[0].0, 2);
        assert_eq!(p[0].bytes, 5000);
        assert!(!p[0].exists);
        assert!(plan(&items[6..7], &["vol1/cap 1".to_string()])[0].exists);
        // (two of a name in one chapter, in any case)
        let two = plan(&[it("c/a.jpg"), it("c/A.png"), it("c/a (2).jpg")], &[]);
        assert_eq!(two[0].pages.iter().map(|(_, n)| n.as_str()).collect::<Vec<_>>(), ["a (2)", "a", "A (3)"], "Explorer's order first, each free name after");
        assert_eq!(clean_path("a/b/._x/c:d/e*f/g"), "x/c d/e f/g");
        assert!(skipped("__MACOSX/a.jpg") && skipped("x/.hidden.jpg") && !skipped("x/a.jpg"));
        assert!(is_image("A.JPEG") && is_image("b.webp") && !is_image("c.zip"));
        // (an upload that left pages behind names them with why; one reason for all is said once)
        assert_eq!(
            upload_failures(1, &["p003: La imagen está dañada y no se puede leer. Vuelve a exportarla o descárgala de nuevo.".into()]),
            "1 página quedó sin subir. «p003»: La imagen está dañada y no se puede leer. Vuelve a exportarla o descárgala de nuevo."
        );
        let full = "El servidor de Capikoma está casi sin espacio en disco.";
        assert_eq!(
            upload_failures(3, &[format!("p001: {full}"), format!("p002: {full}"), format!("p003: {full}")]),
            format!("3 páginas quedaron sin subir. {full}")
        );
        assert_eq!(upload_failures(2, &[]), "2 páginas quedaron sin subir. Vuelve a añadirlas al capítulo.");
        assert_eq!(
            upload_failures(2, &["cortada: La imagen está incompleta.".into(), "texto: Ese archivo no es una imagen.".into()]),
            "2 páginas quedaron sin subir:\n«cortada»: La imagen está incompleta.\n«texto»: Ese archivo no es una imagen."
        );
        // (what can't go up is said before anything is sent: an empty file, one past the server's limit)
        let mut ignored = vec![];
        let p = |path: &str, size: u64| (Picked { path: path.into(), size }, ());
        let fit =
            fit_to_upload(vec![p("c1/01.jpg", 900_000), p("c1/02.jpg", 0), p("c1/03.png", 300 * 1024 * 1024), p("c1/04.webp", PAGE_MAX_BYTES)], &mut ignored);
        assert_eq!(fit.iter().map(|(p, _)| p.path.as_str()).collect::<Vec<_>>(), ["c1/01.jpg", "c1/04.webp"]);
        assert_eq!(ignored, ["c1/02.jpg (el archivo está vacío)", "c1/03.png (pesa 300 MB: una página puede pesar hasta 100 MB)"]);
        assert_eq!((bytes_es(999), bytes_es(2_500_000), bytes_es(3_210_000_000)), ("1 KB".into(), "2.5 MB".into(), "3.21 GB".into()));
    }

    #[test]
    fn a_plans_chapter_is_renamed_and_an_existing_one_added_replaced_or_skipped() {
        let it = |p: &str| Picked { path: p.into(), size: 10 };
        let known = ["cap 1".to_string()];
        let mut p = plan(&[it("cap 1/01.jpg"), it("nuevo/01.jpg")], &known);
        assert_eq!((p[0].exists, p[0].import_mode(), p[1].import_mode()), (true, "add", "new"));
        p[0].mode = Existing::Replace;
        assert_eq!(p[0].import_mode(), "replace");
        p[0].mode = Existing::Skip;
        assert!(!p[0].goes() && p[1].goes());
        // (renamed to a name the work lacks: a new chapter, its choice no longer counts)
        p[0].rename("cap 1b ", &known);
        assert_eq!((p[0].name.as_str(), p[0].exists, p[0].goes(), p[0].import_mode()), ("cap 1b ", false, true, "new"));
        // (and to one the work has, as typed: an existing one)
        p[1].rename(" cap 1", &known);
        assert!(p[1].exists);
    }

    fn project() -> Project {
        let mut summary = BTreeMap::new();
        summary.insert("c2".to_string(), ChapterSummary { pages: 10, psd: 10, ok: 5, approved: [("es".to_string(), 10)].into(), ..Default::default() });
        summary.insert("c10".to_string(), ChapterSummary { pages: 20, psd: 20, ok: 20, approved: [("es".to_string(), 4)].into(), ..Default::default() });
        summary.insert("vol1/c1".to_string(), ChapterSummary { pages: 4, ..Default::default() });
        Project {
            id: "a".into(),
            langs: vec!["es".into()],
            base_lang: "es".into(),
            chapters: vec!["c2".into(), "c10".into(), "vol1/c1".into(), "vacío".into()],
            folders: vec!["vol2".into()],
            rules_title: None,
            summary,
        }
    }

    fn row_names(rows: &[Node]) -> Vec<String> {
        rows.iter()
            .map(|r| match r {
                Node::Folder(f) => format!("[{f}]"),
                Node::Chapter(c) => c.clone(),
            })
            .collect()
    }

    #[test]
    fn a_works_list_is_a_tree_until_filtered() {
        let p = project();
        let (rows, flat) = chapter_rows(&p, false, " ", |_| false);
        assert!(!flat);
        assert_eq!(row_names(&rows), ["c2", "c10", "vacío", "[vol1]", "vol1/c1", "[vol2]"]);
        assert_eq!(row_names(&chapter_rows(&p, false, "", |f| f == "vol1").0), ["c2", "c10", "vacío", "[vol1]", "[vol2]"], "a shut folder");
        let (rows, flat) = chapter_rows(&p, true, "", |_| false);
        assert!(flat, "filtered: flat, no folders");
        assert_eq!(row_names(&rows), ["c10", "vacío", "vol1/c1"], "pages to approve, or none at all; c2 is all approved");
        assert_eq!(
            row_names(&chapter_rows(&p, false, "VOL1", |f| f == "vol1").0),
            ["vol1/c1"],
            "the words look in the whole path, case aside, even in a shut folder"
        );
        assert_eq!(row_names(&chapter_rows(&p, true, "c1", |_| false).0), ["c10", "vol1/c1"], "both at once");
        assert!(chapter_rows(&p, false, "zzz", |_| false).0.is_empty());
    }

    #[test]
    fn a_chapters_percent_counts_up_to_date_and_approved() {
        let p = project();
        assert_eq!(stages(&p.summary["c2"], &p.langs).pct(), 100);
        assert_eq!(stages(&p.summary["c10"], &p.langs).pct(), 100, "4 approved and 16 up to date, though it is still to do");
        assert_eq!(stages(&p.summary["vol1/c1"], &p.langs).pct(), 0);
        assert_eq!(stages(&ChapterSummary::default(), &p.langs).pct(), 0, "no pages: 0");
    }

    #[test]
    fn dropped_on_a_folder() {
        assert_eq!(drop_to("c1", false, "vol1").as_deref(), Some("vol1/c1"));
        assert_eq!(drop_to("vol1/c1", false, "").as_deref(), Some("c1"), "to the top");
        assert_eq!(drop_to("vol1/c1", false, "vol1"), None, "where it is");
        assert_eq!(drop_to("vol1", true, "vol2").as_deref(), Some("vol2/vol1"));
        assert_eq!(drop_to("vol1", true, "vol1"), None, "not into itself");
        assert_eq!(drop_to("vol1", true, "vol1/arc"), None, "nor into what it holds");
        assert_eq!(drop_to("vol1", true, "vol10").as_deref(), Some("vol10/vol1"), "another folder that starts the same");
    }

    #[test]
    fn pages_are_reordered_and_inserted() {
        let o: Vec<String> = ["p1", "p2", "p3", "p4"].map(String::from).to_vec();
        assert_eq!(move_to(&o, "p1", 1), ["p2", "p1", "p3", "p4"]);
        assert_eq!(move_to(&o, "p1", 9), ["p2", "p3", "p4", "p1"], "past the end: last");
        assert_eq!(move_to(&o, "p4", 0), ["p4", "p1", "p2", "p3"]);
        assert_eq!(move_to(&o, "p2", 1), o, "where it is");
        assert_eq!(move_to(&o, "gone", 1), o);
        // (a page hidden on its way out keeps its place among the others)
        let shown: Vec<String> = ["p3", "p1", "p4"].map(String::from).to_vec();
        assert_eq!(with_hidden(&o, &shown), ["p3", "p2", "p1", "p4"]);
        let new: Vec<String> = ["p5"].map(String::from).to_vec();
        assert_eq!(with_inserted(&o, &new, Some("p2")), ["p1", "p2", "p5", "p3", "p4"]);
        assert_eq!(with_inserted(&o, &new, None), ["p1", "p2", "p3", "p4", "p5"]);
        assert_eq!(with_inserted(&o, &new, Some("gone")), ["p1", "p2", "p3", "p4", "p5"], "the page left meanwhile");
        // (each its file's name, in Explorer's order; what isn't an image stays out; a name the chapter has gets " (2)")
        let it = |n: &str| Picked { path: n.into(), size: 1 };
        let items = [it("p177.png"), it("10.jpg"), it("2.jpg"), it("a.txt"), it("sub/P007.webp"), it("x.cbz/dentro/cap-01.JPG")];
        let pages: Vec<String> = ["p007", "p008-p009", "credits"].map(String::from).to_vec();
        let named = added_names(&pages, &items);
        assert_eq!(named.iter().map(|(_, n)| n.as_str()).collect::<Vec<_>>(), ["2", "10", "cap-01", "P007 (2)", "p177"]);
        assert_eq!(named[0].0, 2);
        // (the credits page counts as taken, and two files of one name)
        assert_eq!(
            added_names(&pages, &[it("Credits.png"), it("b/uno.png"), it("c/UNO.jpg")]).iter().map(|(_, n)| n.as_str()).collect::<Vec<_>>(),
            ["credits (2)", "UNO", "uno (2)"]
        );
    }

    /// The same table as the server's `library::tests::NAMES`.
    const NAMES: &[(&str, &str)] = &[
        ("p177", "p177"),
        ("1", "1"),
        ("Scan 02 (final)", "Scan 02 (final)"),
        ("página ñandú", "página ñandú"),
        ("cap-01", "cap-01"),
        ("cap_01", "cap_01"),
        ("cap.1", "cap.1"),
        ("a:b*c?d", "a_b_c_d"),
        ("a/b\\c", "a_b_c"),
        ("<x>|\"y\"", "x___y_"),
        ("con\ttrol", "con_trol"),
        ("  hola  ", "hola"),
        ("..hola..", "hola"),
        ("_hola", "hola"),
        ("__.hola", "hola"),
        ("hola_", "hola_"),
        ("...", "pagina"),
        ("", "pagina"),
        ("credits", "credits"),
        ("CREDITS", "credits"),
        ("Créditos", "Créditos"),
        ("credits 2", "credits 2"),
        ("CON", "CON_"),
        ("nul.1", "nul_.1"),
        ("COM1", "COM1_"),
        ("com0", "com0"),
        ("console", "console"),
        ("a.reject", "a_reject"),
        ("a.Order", "a_Order"),
    ];

    #[test]
    fn a_pages_name_is_its_files() {
        for (from, to) in NAMES {
            assert_eq!(clean_page_name(from), *to, "{from:?}");
        }
        assert_eq!(page_name("p177.png"), "p177", "only its extension goes");
        assert_eq!(page_name("cap.1.JPEG"), "cap.1");
        assert_eq!(page_name("vol 1/c1/Scan 02 (final).webp"), "Scan 02 (final)", "its own name, not its path");
        assert_eq!(page_name("tomo.cbz\\dentro\\página ñandú.png"), "página ñandú");
        assert_eq!(page_name(".png"), "pagina");
        let long = "ñ".repeat(100);
        let cut = clean_page_name(&long);
        assert_eq!((cut.len(), cut.chars().count()), (120, 60), "whole letters, up to the cap");
        let taken = ["Scan".to_string(), "scan (2)".to_string(), "p177".to_string()];
        assert_eq!(free_page_name("scan", &taken), "scan (3)", "compared without case");
        assert_eq!(free_page_name("P177", &taken), "P177 (2)");
        assert_eq!(free_page_name("nuevo", &taken), "nuevo");
        // (the finder finds them, without accents or capitals; a number in a name is no page number)
        let at = |page: &str| Place { work: "w".into(), title: "Obra".into(), chapter: "c".into(), page: page.into(), recent: None };
        let items = [at("página ñandú"), at("Scan 02 (final)"), at("1"), at("cap-01")];
        assert_eq!(matches(&items, "nandu", "", 5)[0].page, "página ñandú");
        assert_eq!(matches(&items, "scan final", "", 5)[0].page, "Scan 02 (final)");
        assert_eq!(matches(&items, "cap-01", "", 5)[0].page, "cap-01");
    }

    #[test]
    fn a_chapter_says_where_to_go_on() {
        let pages: Vec<String> = ["p001", "p002"].map(String::from).to_vec();
        let left = ("c1".to_string(), "p002".to_string());
        assert_eq!(resume_page(Some(&left), "c1", &pages), Some((&pages[1], true)), "where it was left");
        assert_eq!(resume_page(Some(&left), "c2", &pages), Some((&pages[0], false)), "left in another chapter");
        let gone = ("c1".to_string(), "p009".to_string());
        assert_eq!(resume_page(Some(&gone), "c1", &pages), Some((&pages[0], false)), "that page is gone");
        assert_eq!(resume_page(None, "c1", &[]), None);
        let chs: Vec<String> = ["c1", "c2"].map(String::from).to_vec();
        assert_eq!((next_chapter(&chs, "c1"), next_chapter(&chs, "c2"), next_chapter(&chs, "x")), (Some(&chs[1]), None, None));
    }

    #[test]
    fn a_drop_names_the_work() {
        let it = |p: &str| Picked { path: p.into(), size: 10 };
        let items = vec![it("a/1.jpg"), it("a/2.jpg"), it("b/1.jpg")];
        assert_eq!(name_from(&items[..2]), "a", "the one folder it came in");
        assert_eq!(name_from(&items), "", "two folders");
        assert_eq!(name_from(&[it("1.jpg")]), "", "loose images");
    }

    #[test]
    fn a_chapters_path_is_one_crumb_each() {
        assert_eq!(crumbs("c001"), [("c001", "c001")]);
        assert_eq!(crumbs("Tomo 1/Arco/c001"), [("Tomo 1", "Tomo 1"), ("Arco", "Tomo 1/Arco"), ("c001", "Tomo 1/Arco/c001")]);
    }

    #[test]
    fn the_pages_a_filter_leaves() {
        let names: Vec<String> = ["p001", "p012", "Extra"].iter().map(|s| s.to_string()).collect();
        assert_eq!(pages_matching(&names, ""), [0, 1, 2]);
        assert_eq!(pages_matching(&names, " 12 "), [1]);
        assert_eq!(pages_matching(&names, "EXT"), [2]);
        assert!(pages_matching(&names, "zz").is_empty());
    }
}
