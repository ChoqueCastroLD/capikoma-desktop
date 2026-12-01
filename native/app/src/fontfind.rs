//! Buscar fuente's state and what's decided in it: a zone of the base (as its share of the page, so the raw and the upscale
//! name the same drawing), the five options of the server's search (src/fontfind.rs, Capishot's `font.find` on the whole
//! library, no model), their look on this page, what's said of them. The tool on screen is ui/font_find.rs.

use std::sync::mpsc::{Receiver, Sender, channel};

use eframe::egui;
use serde::Deserialize;
use serde_json::json;
use web_time::Instant;

use crate::api::Client;
use crate::textstyle::{Gradient, Look, Shadow, Stroke};

/// What a click takes, in the raw's pixels (on an upscaled page, the same part of the drawing).
pub const CLICK_SIDE: f64 = 256.0;
/// Points the pointer moves before a press is a drag.
pub const DRAG_FROM: f32 = 4.0;
/// How many a list shows, and "5 más" adds.
pub const PAGE: usize = 5;
/// The smallest a handle leaves the zone, as a share of the page.
const MIN_SIDE: f64 = 0.01;

/// A zone on the base, as its share of the page: `[x, y, w, h]`.
pub type Frac = [f64; 4];

/// The square a click takes around `at`, kept on the page. `raw`: the raw's size.
pub fn click_zone(at: [f64; 2], raw: [u32; 2]) -> Frac {
    let (w, h) = ((CLICK_SIDE / f64::from(raw[0].max(1))).min(1.0), (CLICK_SIDE / f64::from(raw[1].max(1))).min(1.0));
    [(at[0] - w / 2.0).clamp(0.0, 1.0 - w), (at[1] - h / 2.0).clamp(0.0, 1.0 - h), w, h]
}

/// The rectangle a drag takes, kept on the page.
pub fn drag_zone(a: [f64; 2], b: [f64; 2]) -> Frac {
    let (x0, x1) = (a[0].min(b[0]).clamp(0.0, 1.0), a[0].max(b[0]).clamp(0.0, 1.0));
    let (y0, y1) = (a[1].min(b[1]).clamp(0.0, 1.0), a[1].max(b[1]).clamp(0.0, 1.0));
    [x0, y0, (x1 - x0).max(MIN_SIDE), (y1 - y0).max(MIN_SIDE)]
}

/// The handles' places, clockwise from the top left corner, as shares of the page.
pub fn handles(z: Frac) -> [[f64; 2]; 8] {
    let [x, y, w, h] = z;
    [[x, y], [x + w / 2.0, y], [x + w, y], [x + w, y + h / 2.0], [x + w, y + h], [x + w / 2.0, y + h], [x, y + h], [x, y + h / 2.0]]
}

/// The zone with handle `i` at `to`: its opposite side stays; past it, the zone turns over.
pub fn adjust(z: Frac, i: usize, to: [f64; 2]) -> Frac {
    let [x, y, w, h] = z;
    let (mut x0, mut y0, mut x1, mut y1) = (x, y, x + w, y + h);
    if matches!(i, 0 | 6 | 7) {
        x0 = to[0];
    }
    if matches!(i, 2..=4) {
        x1 = to[0];
    }
    if matches!(i, 0..=2) {
        y0 = to[1];
    }
    if matches!(i, 4..=6) {
        y1 = to[1];
    }
    drag_zone([x0, y0], [x1, y1])
}

/// How close an option is, in plain words: `distance` is Capishot's mean distance between the letters' edges, in pixels
/// at a letter 56 px tall. The lines come from real crops (`scripts/font-match-bench.py`).
pub fn sure_words(distance: f32) -> &'static str {
    match distance {
        d if d < SURE[0] => "Muy parecida",
        d if d < SURE[1] => "Parecida",
        d if d < SURE[2] => "Se acerca",
        _ => "Poco parecida",
    }
}

// (on 383 real crops the first option's: a tenth under 0.77, half under 1.12, nine tenths under 2.41)
const SURE: [f32; 3] = [1.0, 1.4, 2.2];

/// What a font lacks, said: `ñá¿¡` to words.
pub fn lacks_words(lacks: &str) -> Option<String> {
    let all: Vec<String> = lacks.chars().map(|c| c.to_string()).collect();
    match all.as_slice() {
        [] => None,
        [one] => Some(format!("Le falta la {one}")),
        [rest @ .., last] => Some(format!("Le faltan {} y {last}", rest.join(", "))),
    }
}

/// Which fonts a search looks at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filter {
    All,
    Work,
}

/// One option as the server says it.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct Said {
    pub family: String,
    #[serde(default)]
    pub style: String,
    #[serde(default)]
    pub file: Option<String>,
    #[serde(default)]
    pub distance: f32,
    /// The font's size for these letters, in the base's pixels.
    #[serde(default)]
    pub px: f32,
    #[serde(default)]
    pub mixed: bool,
    #[serde(default)]
    pub lacks: String,
    #[serde(default)]
    pub caps_only: bool,
    #[serde(default)]
    pub gradient: Option<SaidGradient>,
    #[serde(default)]
    pub shadow: Option<SaidShadow>,
    #[serde(default)]
    pub params: SaidParams,
    #[serde(default)]
    pub png: Option<String>,
    #[serde(default)]
    pub gap_png: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct SaidParams {
    #[serde(default)]
    pub color: String,
    #[serde(default)]
    pub stroke: Option<SaidStroke>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct SaidStroke {
    pub color: String,
    pub width: f32,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct SaidGradient {
    pub top: String,
    pub bottom: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct SaidShadow {
    pub color: String,
    pub offset: [f32; 2],
}

/// The server's answer.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct Answer {
    #[serde(default)]
    pub options: Vec<Said>,
    #[serde(default)]
    pub more: usize,
    #[serde(default)]
    pub base: [u32; 2],
    #[serde(default)]
    pub crop: Option<String>,
}

impl Said {
    /// `from` with this option's look, on a page `page_w` wide of `dpi`, the base being `base_w` wide.
    pub fn look(&self, from: &Look, base_w: u32, page_w: u32, dpi: f32) -> Look {
        let k = page_w as f32 / base_w.max(1) as f32;
        let round = |v: f32| (v * 10.0).round() / 10.0;
        let mut l = from.clone();
        l.font.clone_from(&self.family);
        l.face.clone_from(&self.style);
        l.size = round(self.px * k * 72.0 / dpi.max(1.0));
        l.color.clone_from(&self.params.color);
        l.stroke = self.params.stroke.as_ref().map(|s| Stroke { width: (s.width * k).round().max(1.0), color: s.color.clone() });
        // (Photoshop's angle 90 runs up the layer: its first colour is at the bottom)
        l.gradient =
            self.gradient.as_ref().map(|g| Gradient { kind: "linear".into(), angle: 90.0, stops: vec![(0.0, g.bottom.clone()), (1.0, g.top.clone())] });
        l.shadow = self.shadow.as_ref().map(|s| Shadow {
            color: s.color.clone(),
            opacity: 100.0,
            // (where the light comes from: the shadow falls the other way)
            angle: s.offset[1].atan2(-s.offset[0]).to_degrees().round(),
            distance: (s.offset[0].hypot(s.offset[1]) * k).round(),
            blur: 0.0,
            spread: 0.0,
        });
        l.bold = false;
        l.italic = false;
        l
    }
}

/// An option on screen.
pub struct Opt {
    pub said: Said,
    pub tex: Option<egui::TextureHandle>,
    pub gap: Option<egui::TextureHandle>,
}

/// A drag under way on the page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Held {
    New { from: [f64; 2], at: egui::Pos2 },
    Handle(usize),
}

/// An answer with its pictures decoded: the options', their gaps', the zone's.
type Landed = (Answer, Vec<Option<egui::ColorImage>>, Vec<Option<egui::ColorImage>>, Option<egui::ColorImage>);

/// What came back off the frame.
pub struct Back {
    pub asked: u64,
    pub ms: f64,
    pub got: Result<Landed, String>,
}

/// The tool's state.
pub struct Find {
    pub on: bool,
    pub zone: Option<Frac>,
    /// The base the zone is read from: `raw` or `up`.
    pub view: String,
    pub held: Option<Held>,
    pub filter: Filter,
    pub plain: bool,
    pub options: Vec<Opt>,
    pub base_w: u32,
    pub more: usize,
    pub crop: Option<egui::TextureHandle>,
    /// A search on its way, since when; the option list stays until it lands.
    pub busy: Option<Instant>,
    /// What the last search couldn't do; `empty`: it read no letters.
    pub error: Option<String>,
    pub empty: bool,
    /// The option under the pointer, and the one a preview step shows on the text.
    pub hover: Option<usize>,
    pub previewed: Option<usize>,
    /// The page on screen: work, chapter, page.
    pub here: Option<(String, String, String)>,
    /// How many of the list the search on its way leaves in place.
    skip: usize,
    asked: u64,
    tx: Sender<Back>,
    rx: Receiver<Back>,
}

impl Default for Find {
    fn default() -> Self {
        let (tx, rx) = channel();
        Find {
            on: false,
            zone: None,
            view: "raw".into(),
            held: None,
            filter: Filter::All,
            plain: false,
            options: vec![],
            base_w: 0,
            more: 0,
            crop: None,
            busy: None,
            error: None,
            empty: false,
            hover: None,
            previewed: None,
            here: None,
            skip: 0,
            asked: 0,
            tx,
            rx,
        }
    }
}

fn decode(b64: Option<&str>) -> Option<egui::ColorImage> {
    use base64::Engine as _;
    let bytes = base64::engine::general_purpose::STANDARD.decode(b64?).ok()?;
    let img = image::load_from_memory(&bytes).ok()?.to_rgba8();
    Some(egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw()))
}

/// What a search asks of the server: `skip` is how many of the list it already has.
pub struct Ask<'a> {
    pub work: &'a str,
    pub chapter: &'a str,
    pub page: &'a str,
    pub words: &'a str,
    pub prefer: &'a [String],
    pub skip: usize,
}

impl Find {
    /// The tool's results dropped: another page, or Esc.
    pub fn forget(&mut self) {
        self.zone = None;
        self.held = None;
        self.options.clear();
        self.crop = None;
        self.more = 0;
        self.busy = None;
        self.error = None;
        self.empty = false;
        self.hover = None;
        // (what's on its way is no longer wanted)
        self.asked += 1;
    }

    /// Off the frame: a search on the zone. A newer one makes this one's answer nobody's.
    pub fn search(&mut self, client: &Client, ctx: &egui::Context, a: &Ask<'_>) {
        let Some(zone) = self.zone else { return };
        self.asked += 1;
        self.skip = a.skip;
        self.busy = Some(Instant::now());
        self.error = None;
        self.empty = false;
        if a.skip == 0 {
            self.hover = None;
        }
        let mut body = json!({"view": self.view, "frac": zone, "k": PAGE, "skip": a.skip, "words": a.words, "prefer": a.prefer, "plain": self.plain});
        if self.filter == Filter::Work {
            body["families"] = json!(a.prefer);
        }
        let (asked, tx, ctx, c) = (self.asked, self.tx.clone(), ctx.clone(), client.clone());
        let (p, ch, pg) = (a.work.to_string(), a.chapter.to_string(), a.page.to_string());
        let started = Instant::now();
        crate::platform::spawn(async move {
            let got = c.font_find(&p, &ch, &pg, &body).await.map_err(|e| e.to_string()).map(|ans: Answer| {
                let tex: Vec<_> = ans.options.iter().map(|o| decode(o.png.as_deref())).collect();
                let gap: Vec<_> = ans.options.iter().map(|o| decode(o.gap_png.as_deref())).collect();
                let crop = decode(ans.crop.as_deref());
                (ans, tex, gap, crop)
            });
            let _ = tx.send(Back { asked, ms: started.elapsed().as_secs_f64() * 1000.0, got });
            ctx.request_repaint();
        });
    }

    /// What landed, as textures. -> the time of a search just ended, and how many options.
    pub fn take_in(&mut self, ctx: &egui::Context) -> Option<(f64, usize)> {
        let mut out = None;
        let skip = self.skip;
        while let Ok(b) = self.rx.try_recv() {
            if b.asked != self.asked {
                continue;
            }
            self.busy = None;
            match b.got {
                Err(e) => self.error = Some(e),
                Ok((ans, tex, gap, crop)) => {
                    let load = |name: String, i: Option<egui::ColorImage>| i.map(|i| ctx.load_texture(name, i, egui::TextureOptions::LINEAR));
                    if skip == 0 {
                        self.options.clear();
                        self.crop = load("font-find-crop".into(), crop);
                    }
                    self.base_w = ans.base[0];
                    self.more = ans.more;
                    self.empty = skip == 0 && ans.options.is_empty();
                    let n = ans.options.len();
                    for ((said, t), g) in ans.options.into_iter().zip(tex).zip(gap) {
                        let at = self.options.len();
                        self.options.push(Opt { said, tex: load(format!("font-find-{at}"), t), gap: load(format!("font-find-gap-{at}"), g) });
                    }
                    out = Some((b.ms, n));
                }
            }
        }
        out
    }
}

/// What the words of a search are: all its lines in one, short enough for its picture.
pub fn words_of(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(32).collect()
}

/// What's chosen in the sheet "Qué hago con esta fuente".
#[derive(Clone, Debug, PartialEq)]
pub struct Sheet {
    /// Which option of the list.
    pub at: usize,
    pub apply: bool,
    pub save: bool,
    /// A new tag, by this name; else `update`.
    pub new: bool,
    pub name: String,
    pub update: Option<String>,
    /// The whole look; else only the font.
    pub whole: bool,
    pub error: Option<String>,
}

impl Sheet {
    pub fn new(at: usize) -> Sheet {
        Sheet { at, apply: true, save: false, new: true, name: String::new(), update: None, whole: true, error: None }
    }

    /// Why it can't go ahead yet.
    pub fn missing(&self, taken: impl Fn(&str) -> bool) -> Option<&'static str> {
        if !self.apply && !self.save {
            return Some("Elige qué hacer con la fuente");
        }
        if !self.save {
            return None;
        }
        if self.new {
            if self.name.trim().is_empty() {
                return Some("Escribe el nombre de la etiqueta");
            }
            if taken(self.name.trim()) {
                return Some("Ya hay una etiqueta con ese nombre");
            }
        } else if self.update.is_none() {
            return Some("Elige la etiqueta que se actualiza");
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_click_takes_256_of_the_raws_pixels_kept_on_the_page() {
        let z = click_zone([0.5, 0.5], [1000, 2000]);
        assert!((z[2] - 0.256).abs() < 1e-9 && (z[3] - 0.128).abs() < 1e-9);
        assert!((z[0] - 0.372).abs() < 1e-9 && (z[1] - 0.436).abs() < 1e-9);
        let corner = click_zone([0.0, 1.0], [1000, 2000]);
        assert_eq!(corner[0], 0.0);
        assert!((corner[1] + corner[3] - 1.0).abs() < 1e-9, "inside, not cut: {corner:?}");
        assert_eq!(click_zone([0.5, 0.5], [100, 100]), [0.0, 0.0, 1.0, 1.0], "a page smaller than the square");
    }

    #[test]
    fn a_drag_reads_the_same_either_way() {
        assert_eq!(drag_zone([0.5, 0.25], [0.25, 0.75]), drag_zone([0.25, 0.75], [0.5, 0.25]));
        assert_eq!(drag_zone([-1.0, 0.5], [0.5, 2.0]), [0.0, 0.5, 0.5, 0.5], "kept on the page");
    }

    #[test]
    fn a_handle_moves_its_sides_and_only_those() {
        let z = [0.25, 0.25, 0.5, 0.5];
        assert_eq!(adjust(z, 2, [0.875, 0.125]), [0.25, 0.125, 0.625, 0.625], "the top right corner");
        assert_eq!(adjust(z, 3, [0.5, 0.0]), [0.25, 0.25, 0.25, 0.5], "the right side: not the height");
        assert_eq!(adjust(z, 7, [0.875, 0.5]), [0.75, 0.25, 0.125, 0.5], "past its opposite side, it turns over");
        for (i, h) in handles(z).into_iter().enumerate() {
            assert_eq!(adjust(z, i, h), z, "handle {i} where it is");
        }
    }

    #[test]
    fn how_sure_is_never_a_number() {
        for d in [0.0, 1.5, 2.0, 9.0] {
            assert!(!sure_words(d).chars().any(|c| c.is_ascii_digit()));
        }
        assert_ne!(sure_words(0.5), sure_words(5.0));
    }

    #[test]
    fn what_lacks_is_said() {
        assert_eq!(lacks_words(""), None);
        assert_eq!(lacks_words("ñ").unwrap(), "Le falta la ñ");
        assert_eq!(lacks_words("ñ¿¡").unwrap(), "Le faltan ñ, ¿ y ¡");
    }

    #[test]
    fn an_option_on_a_page_twice_its_base() {
        let s = Said {
            family: "F".into(),
            style: "Bold".into(),
            px: 20.0,
            params: SaidParams { color: "#112233".into(), stroke: Some(SaidStroke { color: "#ffffff".into(), width: 3.0 }) },
            gradient: Some(SaidGradient { top: "#ff0000".into(), bottom: "#0000ff".into() }),
            shadow: Some(SaidShadow { color: "#000000".into(), offset: [3.0, 4.0] }),
            ..Said::default()
        };
        let from = Look { align: "left".into(), caps: true, bold: true, ..Look::default() };
        let l = s.look(&from, 1000, 2000, 72.0);
        assert_eq!((l.font.as_str(), l.face.as_str(), l.size, l.color.as_str()), ("F", "Bold", 40.0, "#112233"));
        assert_eq!(l.stroke.unwrap().width, 6.0, "with the page");
        assert_eq!(l.shadow.as_ref().unwrap().distance, 10.0);
        assert_eq!(l.gradient.unwrap().stops[0].1, "#0000ff", "its first colour at the bottom");
        assert_eq!((l.align.as_str(), l.caps, l.bold), ("left", true, false), "what the raw doesn't say stays; faux bold doesn't");
        assert_eq!(s.look(&from, 1000, 1000, 144.0).size, 10.0, "a page of 144 dpi");
    }

    #[test]
    fn the_sheet_says_what_it_waits_for() {
        let mut s = Sheet::new(0);
        assert_eq!(s.missing(|_| false), None, "apply is ready");
        s.apply = false;
        assert!(s.missing(|_| false).is_some());
        s.save = true;
        assert!(s.missing(|_| false).unwrap().contains("nombre"));
        s.name = "  GRITO ".into();
        assert!(s.missing(|n| n == "GRITO").unwrap().contains("Ya hay"));
        assert_eq!(s.missing(|_| false), None);
        s.new = false;
        assert!(s.missing(|_| false).is_some());
        s.update = Some("GRITO".into());
        assert_eq!(s.missing(|_| false), None);
    }

    #[test]
    fn the_words_are_one_line() {
        assert_eq!(words_of("\n  ¡Oye!  \nTú"), "¡Oye! Tú");
        assert_eq!(words_of(&"a".repeat(50)).chars().count(), 32);
    }
}
