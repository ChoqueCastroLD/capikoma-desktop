//! The AI models as the welcome shows them (`capikoma_core::models`: the one list and the one download the editor and
//! the worker share): each with its size and where it stands, the whole download's bar with its speed and time left,
//! Nothing waits for them: the cleaning ones (Manga LaMa, the text mask, 133 MB) come down by themselves in the
//! background from the first start, and every other one when something needs it (the editor's tools, the worker's
//! jobs: `ensure`). In the browser there are none to fetch.

#[cfg(not(target_arch = "wasm32"))]
pub use capikoma_core::models::{Have, MODELS, Snapshot};

/// One model's line.
#[derive(Clone, Debug, PartialEq)]
pub enum Line {
    /// Here (its hash checked or being checked once in the background).
    Ready,
    Missing,
    Waiting,
    /// Arriving: its share.
    Downloading(f32),
    /// Its failure, said for a person.
    Failed(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub name: String,
    pub size: String,
    pub line: Line,
}

/// What the block shows.
#[derive(Clone, Debug, PartialEq)]
pub struct View {
    pub rows: Vec<Row>,
    /// The whole download's share and its words ("212 de 603 MB, 8,4 MB/s, quedan 51 s").
    pub total: (f32, String),
    /// Every model here: the gate is open.
    pub open: bool,
    /// Something arriving or waiting.
    pub busy: bool,
    /// The first failure, with the model's name.
    pub failed: Option<String>,
}

/// "97 MB", "1,2 GB" (decimal megabytes, as a download's size is said).
pub fn size_es(bytes: u64) -> String {
    let mb = bytes as f64 / 1e6;
    if mb >= 1000.0 { format!("{} GB", decimal(mb / 1000.0, 1)) } else { format!("{} MB", mb.round() as u64) }
}

/// A speed: "8,4 MB/s", "650 KB/s".
pub fn speed_es(bps: f64) -> String {
    if bps >= 1e6 { format!("{} MB/s", decimal(bps / 1e6, 1)) } else { format!("{} KB/s", (bps / 1e3).round() as u64) }
}

/// Time left: "quedan 36 s", "quedan 4 min", "queda 1 min".
pub fn left_es(secs: f64) -> String {
    let s = secs.ceil().max(1.0) as u64;
    if s < 60 {
        format!("quedan {s} s")
    } else {
        let m = s.div_ceil(60);
        if m == 1 { "queda 1 min".into() } else { format!("quedan {m} min") }
    }
}

fn decimal(v: f64, places: usize) -> String {
    format!("{v:.places$}").replace('.', ",")
}

/// A family's name, its bytes, each model's line and bytes.
type Family = (String, u64, Vec<(Line, u64)>);

#[cfg(not(target_arch = "wasm32"))]
pub fn view(s: &Snapshot) -> View {
    view_with(s, None)
}

/// [`view`] with the reading models (Leer raw: `models::OCR`, their own store) as one more row, counted in the whole
/// download and in the gate: they come down at the start with the rest, never when someone first asks for a raw.
#[cfg(not(target_arch = "wasm32"))]
pub fn view_with(s: &Snapshot, reading: Option<&Snapshot>) -> View {
    // (one row per family: the upscales for each page height go together, "MangaJaNai 2x, 7 tamaños")
    let mut rows: Vec<Family> = vec![];
    for (m, h) in MODELS.iter().zip(&s.have) {
        let line = match h {
            Have::Present | Have::Ready => Line::Ready,
            Have::Missing { .. } => Line::Missing,
            Have::Queued { .. } => Line::Waiting,
            Have::Downloading { done } => Line::Downloading(*done as f32 / m.bytes.max(1) as f32),
            Have::Failed { why, .. } => Line::Failed(why.clone()),
        };
        let family = m.name.split_once(", ").map_or(m.name, |(f, _)| f);
        match rows.last_mut() {
            Some((f, bytes, lines)) if f == family => {
                *bytes += m.bytes;
                lines.push((line, m.bytes));
            }
            _ => rows.push((family.to_string(), m.bytes, vec![(line, m.bytes)])),
        }
    }
    let rows = rows
        .into_iter()
        .map(|(family, bytes, lines)| {
            let n = lines.len();
            let name = if n > 1 { format!("{family}, {n} tamaños") } else { family };
            Row { name, size: size_es(bytes), line: family_line(&lines, bytes) }
        })
        .collect();
    let mut rows: Vec<Row> = rows;
    let (mut done, mut total) = (s.done_bytes(), s.total_bytes());
    let mut busy = s.busy();
    let mut reading_failed = None;
    if let Some(o) = reading {
        let lines: Vec<(Line, u64)> = o
            .have
            .iter()
            .zip(&o.sizes)
            .map(|(h, b)| {
                let line = match h {
                    Have::Present | Have::Ready => Line::Ready,
                    Have::Missing { .. } => Line::Missing,
                    Have::Queued { .. } => Line::Waiting,
                    Have::Downloading { done } => Line::Downloading(*done as f32 / (*b).max(1) as f32),
                    Have::Failed { why, .. } => Line::Failed(why.clone()),
                };
                (line, *b)
            })
            .collect();
        let bytes: u64 = o.sizes.iter().sum();
        reading_failed = lines.iter().find_map(|(l, _)| if let Line::Failed(w) = l { Some(format!("Lectura del raw: {w}")) } else { None });
        rows.push(Row { name: "Lectura y traducción del raw en tu PC".into(), size: size_es(bytes), line: family_line(&lines, bytes) });
        done += o.done_bytes();
        total += o.total_bytes();
        busy |= o.busy();
    }
    let mut words = amount_es(done, total);
    if busy {
        if s.speed > 0.0 {
            words.push_str(&format!(", {}", speed_es(s.speed)));
        }
        if let Some(e) = s.eta_secs() {
            words.push_str(&format!(", {}", left_es(e)));
        }
    }
    let failed = MODELS.iter().zip(&s.have).find_map(|(m, h)| match h {
        Have::Failed { why, .. } => Some(format!("{}: {why}", m.name)),
        _ => None,
    });
    let failed = failed.or(reading_failed);
    View { rows, total: (done as f32 / total.max(1) as f32, words), open: s.all_here() && reading.is_none_or(Snapshot::all_here), busy, failed }
}

/// A family's line: a failure first, then arriving (the bytes here over the family's), then waiting; here when every
/// one is.
fn family_line(lines: &[(Line, u64)], bytes: u64) -> Line {
    if let Some(why) = lines.iter().find_map(|(l, _)| if let Line::Failed(w) = l { Some(w.clone()) } else { None }) {
        return Line::Failed(why);
    }
    if lines.iter().any(|(l, _)| matches!(l, Line::Downloading(_))) {
        let here: f64 = lines
            .iter()
            .map(|(l, b)| match l {
                Line::Ready => *b as f64,
                Line::Downloading(f) => f64::from(*f) * *b as f64,
                _ => 0.0,
            })
            .sum();
        return Line::Downloading((here / bytes.max(1) as f64) as f32);
    }
    if lines.iter().all(|(l, _)| *l == Line::Ready) {
        return Line::Ready;
    }
    if lines.iter().any(|(l, _)| *l == Line::Waiting) { Line::Waiting } else { Line::Missing }
}

/// "212 de 637 MB", "980 MB de 1,2 GB": the part's unit said only when it differs from the whole's.
pub fn amount_es(part: u64, whole: u64) -> String {
    let (p, w) = (size_es(part), size_es(whole));
    match (p.rsplit_once(' '), w.rsplit_once(' ')) {
        (Some((n, u)), Some((_, v))) if u == v => format!("{n} de {w}"),
        _ => format!("{p} de {w}"),
    }
}

/// This PC's models now (None in the browser: nothing to fetch).
pub fn now() -> Option<View> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        Some(view_with(&capikoma_core::models::store().snapshot(), Some(&capikoma_core::models::ocr_store().snapshot())))
    }
    #[cfg(target_arch = "wasm32")]
    None
}

/// The cleaning models (Manga LaMa, the text mask), the ones Limpieza needs on any page.
#[cfg(not(target_arch = "wasm32"))]
pub const CLEANING: [usize; 2] = [capikoma_core::models::LAMA, capikoma_core::models::TEXTMASK];

/// The cleaning models that aren't here, fetched in the background (nothing waits for them: a tool that needs one
/// before it lands says so and waits). A failed one isn't fetched again by itself: the tool that needs it asks.
pub fn fetch_cleaning() {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let s = capikoma_core::models::store();
        let missing: Vec<usize> = CLEANING.into_iter().filter(|&i| matches!(s.have(i), Have::Missing { .. })).collect();
        if !missing.is_empty() {
            s.get(&missing);
        }
        // (the reading models with them: a requirement of the start, not something to wait for at the first Leer raw)
        let o = capikoma_core::models::ocr_store();
        let missing: Vec<usize> = (0..capikoma_core::models::OCR.len()).filter(|&i| matches!(o.have(i), Have::Missing { .. })).collect();
        if !missing.is_empty() {
            o.get(&missing);
        }
    }
}

/// Reintentar on the cleaning models after a failure: both fetched again.
pub fn download_cleaning() {
    #[cfg(not(target_arch = "wasm32"))]
    {
        capikoma_core::models::store().get(&CLEANING);
        capikoma_core::models::ocr_store().get_all();
    }
}

/// Descargar modelos, and Reintentar after a failure: everything missing fetched.
pub fn download() {
    #[cfg(not(target_arch = "wasm32"))]
    {
        capikoma_core::models::store().get_all();
        capikoma_core::models::ocr_store().get_all();
    }
}

/// At start: the folder looked at (sizes and sidecars, before the first frame), the hashes never checked checked on
/// a thread, the screen drawn again on each change.
pub fn start(ctx: &eframe::egui::Context) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let s = capikoma_core::models::store();
        let ctx = ctx.clone();
        let ctx2 = ctx.clone();
        s.on_change(move || ctx.request_repaint_after(std::time::Duration::from_millis(100)));
        s.verify_in_background();
        let o = capikoma_core::models::ocr_store();
        o.on_change(move || ctx2.request_repaint_after(std::time::Duration::from_millis(100)));
        o.verify_in_background();
        fetch_cleaning();
    }
    #[cfg(target_arch = "wasm32")]
    let _ = ctx;
}

/// The folder looked at again (a model put there by Capishot's own store), at most every 2 s while the gate is shut.
pub fn rescan() {
    #[cfg(not(target_arch = "wasm32"))]
    {
        capikoma_core::models::store().rescan();
        capikoma_core::models::ocr_store().rescan();
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    fn snap(f: impl Fn(usize) -> Have, speed: f64) -> Snapshot {
        Snapshot { have: (0..MODELS.len()).map(f).collect(), sizes: MODELS.iter().map(|m| m.bytes).collect(), speed }
    }

    #[test]
    fn the_reading_models_are_part_of_the_start() {
        let all = snap(|_| Have::Ready, 0.0);
        let reading = |h: Have| Snapshot { have: vec![h; 5], sizes: vec![10_000_000; 5], speed: 0.0 };
        let v = view_with(&all, Some(&reading(Have::Missing { part: 0 })));
        assert!(!v.open, "the gate waits for them too");
        assert_eq!(v.rows.last().unwrap().name, "Lectura y traducción del raw en tu PC");
        assert_eq!(v.rows.last().unwrap().line, Line::Missing);
        let v = view_with(&all, Some(&reading(Have::Ready)));
        assert!(v.open);
        assert_eq!(v.rows.last().unwrap().size, "50 MB");
        assert!((v.total.0 - 1.0).abs() < 1e-6);
    }

    #[test]
    fn sizes_speeds_and_time_left_in_spanish() {
        assert_eq!(size_es(101_904_726), "102 MB");
        assert_eq!(size_es(602_871_184), "603 MB");
        assert_eq!(size_es(1_260_000_000), "1,3 GB");
        assert_eq!(speed_es(8_400_000.0), "8,4 MB/s");
        assert_eq!(speed_es(650_000.0), "650 KB/s");
        assert_eq!(left_es(35.2), "quedan 36 s");
        assert_eq!(left_es(61.0), "quedan 2 min");
        assert_eq!(left_es(58.5), "quedan 59 s");
        assert_eq!(left_es(59.5), "queda 1 min");
        assert_eq!(left_es(60.0), "queda 1 min");
    }

    #[test]
    fn the_gate_shuts_until_every_model_is_here() {
        // a first start: nothing, shut
        let v = view(&snap(|_| Have::Missing { part: 0 }, 0.0));
        assert!(!v.open && !v.busy && v.failed.is_none());
        let names: Vec<_> = v.rows.iter().map(|r| (r.name.as_str(), r.size.as_str())).collect();
        assert_eq!(
            names,
            [
                ("Manga LaMa", "102 MB"),
                ("Máscara de texto", "31 MB"),
                ("MangaJaNai 2x, 7 tamaños", "234 MB"),
                ("MangaJaNai 4x, 7 tamaños", "234 MB"),
                ("IllustrationJaNai V3 detail 2x (color)", "16 MB"),
                ("IllustrationJaNai V3 detail 4x (color)", "16 MB")
            ]
        );
        assert_eq!(v.total.1, "0 de 634 MB");
        // from 3.6.0: Manga LaMa here (hash still to check) and the upscales missing: still shut
        let v = view(&snap(|i| if i == 0 { Have::Present } else { Have::Missing { part: 0 } }, 0.0));
        assert!(!v.open);
        assert_eq!(v.rows[0].line, Line::Ready);
        // downloading: its share, the rest waiting, the total with speed and time left
        let v = view(&snap(
            |i| match i {
                0 | 1 => Have::Ready,
                2 => Have::Downloading { done: 16_736_107 },
                _ => Have::Queued { part: 0 },
            },
            10_000_000.0,
        ));
        assert!(v.busy && !v.open);
        // (MangaJaNai 2x: half of one of its seven here)
        assert!(matches!(v.rows[2].line, Line::Downloading(f) if (f - 0.5 / 7.0).abs() < 0.01), "{:?}", v.rows[2].line);
        assert_eq!(v.rows[3].line, Line::Waiting);
        assert_eq!(v.total.1, "149 de 634 MB, 10,0 MB/s, quedan 49 s");
        // one failed: said with its name, the gate shut
        let v = view(&snap(|i| if i == 4 { Have::Failed { why: "sin conexión con el servidor de modelos".into(), part: 9 } } else { Have::Ready }, 0.0));
        assert_eq!(v.failed.as_deref(), Some("MangaJaNai 2x, 1400p: sin conexión con el servidor de modelos"));
        assert!(!v.open && !v.busy);
        assert_eq!(v.rows[2].line, Line::Failed("sin conexión con el servidor de modelos".into()));
        assert_eq!(v.rows[3].line, Line::Ready);
        // all here (some checked by size only until their hash is): open
        let v = view(&snap(|i| if i % 2 == 0 { Have::Present } else { Have::Ready }, 0.0));
        assert!(v.open && v.rows.iter().all(|r| r.line == Line::Ready));
        assert_eq!(v.total.1, "634 de 634 MB");
    }
}
