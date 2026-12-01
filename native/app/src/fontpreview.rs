//! A font's name drawn in that font, for the font picker and the tags' chips: downloaded, cut to the words shown and
//! drawn off the frame into a small texture kept in memory, so the heaviest font of the library costs the frame one quad,
//! never a rebuild of egui's fonts. A font that can't be read is simply never ready: the row shows the app's font.

use std::collections::{HashMap, VecDeque};
use std::sync::mpsc::{Receiver, Sender, channel};

use eframe::egui;
use tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, Transform};

use crate::api::Client;
use crate::platform;

/// Pixels of a preview's height.
pub const PREVIEW_PX: f32 = 40.0;
/// The widest a preview is drawn (a long name is cut).
const MAX_W: f32 = 640.0;
/// How many previews stay in memory.
const KEPT: usize = 400;

struct Builder {
    b: PathBuilder,
    scale: f32,
    x: f32,
    base: f32,
}

impl Builder {
    fn p(&self, x: f32, y: f32) -> (f32, f32) {
        (self.x + x * self.scale, self.base - y * self.scale)
    }
}

impl ttf_parser::OutlineBuilder for Builder {
    fn move_to(&mut self, x: f32, y: f32) {
        let (a, b) = self.p(x, y);
        self.b.move_to(a, b);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let (a, b) = self.p(x, y);
        self.b.line_to(a, b);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let ((a, b), (c, d)) = (self.p(x1, y1), self.p(x, y));
        self.b.quad_to(a, b, c, d);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let ((a, b), (c, d), (e, f)) = (self.p(x1, y1), self.p(x2, y2), self.p(x, y));
        self.b.cubic_to(a, b, c, d, e, f);
    }
    fn close(&mut self) {
        self.b.close();
    }
}

/// `text` drawn in the font `bytes` at `px` high: white with its coverage as alpha, so a tint colours it. None: no such
/// font, or none of the letters in it.
pub fn draw(bytes: &[u8], text: &str, px: f32) -> Option<egui::ColorImage> {
    draw_face(bytes, 0, text, px)
}

/// [`draw`] with a face of a collection.
pub fn draw_face(bytes: &[u8], index: u32, text: &str, px: f32) -> Option<egui::ColorImage> {
    let face = ttf_parser::Face::parse(bytes, index).ok()?;
    let units = face.units_per_em() as f32;
    let (asc, desc) = (face.ascender() as f32, face.descender() as f32);
    let scale = px / (asc - desc).max(1.0);
    if !(scale.is_finite() && scale > 0.0 && units > 0.0) {
        return None;
    }
    let base = asc * scale;
    let mut builder = Builder { b: PathBuilder::new(), scale, x: 0.0, base };
    let mut any = false;
    for c in text.chars() {
        let Some(g) = face.glyph_index(c) else { continue };
        if face.outline_glyph(g, &mut builder).is_some() {
            any = true;
        }
        builder.x += face.glyph_hor_advance(g).unwrap_or(face.units_per_em() / 2) as f32 * scale;
        if builder.x > MAX_W {
            break;
        }
    }
    let w = builder.x.ceil().clamp(1.0, MAX_W) as u32;
    if !any {
        return None;
    }
    let path = builder.b.finish()?;
    let mut pix = Pixmap::new(w, px.ceil() as u32)?;
    let mut paint = Paint::default();
    paint.set_color_rgba8(255, 255, 255, 255);
    paint.anti_alias = true;
    pix.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    let size = [pix.width() as usize, pix.height() as usize];
    Some(egui::ColorImage::from_rgba_premultiplied(size, pix.data()))
}

/// What the cache holds of one preview.
enum Slot {
    Asked,
    Failed,
    Ready(egui::TextureHandle, u64),
}

/// A preview drawn: its key, its picture, whether it held a place among the ones on the wire.
type Done = (String, Option<egui::ColorImage>, bool);

/// The previews: wanted while on screen, the last wanted drawn first, a few at a time.
pub struct FontPreviews {
    slots: HashMap<String, Slot>,
    waiting: VecDeque<(String, String)>,
    /// The font files already in memory here (on their way to the page): what's drawn from them waits for nothing.
    here: HashMap<String, std::sync::Arc<Vec<u8>>>,
    running: usize,
    tick: u64,
    tx: Sender<Done>,
    rx: Receiver<Done>,
    /// The longest a frame spent here (ms): measured by the tests.
    pub worst_ms: f64,
}

impl Default for FontPreviews {
    fn default() -> Self {
        let (tx, rx) = channel();
        FontPreviews { slots: HashMap::new(), waiting: VecDeque::new(), here: HashMap::new(), running: 0, tick: 0, tx, rx, worst_ms: 0.0 }
    }
}

/// At once on the wire, then each drawn on a thread of its own (in place in the browser).
const AT_ONCE: usize = 4;

fn key_of(file: &str, text: &str) -> String {
    format!("{file}\n{text}")
}

impl FontPreviews {
    /// `text` in font file `file`, when it's ready (asked for the first time it is wanted).
    pub fn get(&mut self, file: &str, text: &str) -> Option<egui::TextureHandle> {
        self.tick += 1;
        let tick = self.tick;
        let k = key_of(file, text);
        match self.slots.get_mut(&k) {
            Some(Slot::Ready(t, at)) => {
                *at = tick;
                Some(t.clone())
            }
            Some(_) => None,
            None => {
                self.slots.insert(k, Slot::Asked);
                self.waiting.push_back((file.to_string(), text.to_string()));
                None
            }
        }
    }

    /// A font file now in memory: its previews are drawn from this, ahead of what's on the wire.
    pub fn font_here(&mut self, file: &str, bytes: &[u8]) {
        self.here.entry(file.to_string()).or_insert_with(|| std::sync::Arc::new(bytes.to_vec()));
    }

    /// Whether that font is in memory.
    pub fn is_here(&self, file: &str) -> bool {
        self.here.contains_key(file)
    }

    /// The fonts of a page left behind aren't kept for the next one.
    pub fn page_changed(&mut self) {
        self.here.clear();
    }

    /// Each frame the picker or the chips show: the previews done become textures, the next ones start.
    pub fn tick(&mut self, client: &Client, ctx: &egui::Context) {
        let t = web_time::Instant::now();
        // (at most a few new textures a frame: a page of them doesn't all land in one)
        for _ in 0..6 {
            let Ok((k, img, counted)) = self.rx.try_recv() else { break };
            if counted {
                self.running = self.running.saturating_sub(1);
            }
            let slot = match img {
                Some(img) => Slot::Ready(ctx.load_texture(format!("font-{k}"), img, egui::TextureOptions::LINEAR), self.tick),
                None => Slot::Failed,
            };
            self.slots.insert(k, slot);
            ctx.request_repaint();
        }
        // (a font in memory: at once, whatever is on the wire; a chip's sample of the font just picked is one frame or two away)
        if !self.here.is_empty() {
            let (fed, rest): (VecDeque<_>, VecDeque<_>) = std::mem::take(&mut self.waiting).into_iter().partition(|(f, _)| self.here.contains_key(f));
            self.waiting = rest;
            for (file, text) in fed {
                let (bytes, tx, ctx2, k) = (self.here[&file].clone(), self.tx.clone(), ctx.clone(), key_of(&file, &text));
                off_frame(move || {
                    let _ = tx.send((k, draw(&bytes, &text, PREVIEW_PX), false));
                    ctx2.request_repaint();
                });
            }
        }
        while self.running < AT_ONCE {
            // (the row last wanted first: what is on screen now)
            let Some((file, text)) = self.waiting.pop_back() else { break };
            self.running += 1;
            let (c, tx, ctx2) = (client.clone(), self.tx.clone(), ctx.clone());
            // (a font of this PC: its own file, nothing on the wire)
            if let Some((path, index)) = crate::pcfonts::preview_source(&file).map(|(p, i)| (p.to_string(), i)) {
                off_frame(move || {
                    let img = std::fs::read(&path).ok().and_then(|b| draw_face(&b, index, &text, PREVIEW_PX));
                    let _ = tx.send((key_of(&file, &text), img, true));
                    ctx2.request_repaint();
                });
                continue;
            }
            platform::spawn(async move {
                let k = key_of(&file, &text);
                let name = crate::fonts::cache_name(&format!("fonts/{file}"));
                let bytes = match platform::font_get(&name) {
                    Some(b) => Some(b),
                    None => match c.bytes(&c.font_url(&file)).await {
                        Ok(b) => {
                            platform::font_put(&name, &b);
                            Some(b)
                        }
                        Err(_) => None,
                    },
                };
                off_frame(move || {
                    let img = bytes.and_then(|b| draw(&b, &text, PREVIEW_PX));
                    let _ = tx.send((k, img, true));
                    ctx2.request_repaint();
                });
            });
        }
        if self.slots.len() > KEPT {
            let mut ready: Vec<(u64, String)> =
                self.slots.iter().filter_map(|(k, s)| if let Slot::Ready(_, at) = s { Some((*at, k.clone())) } else { None }).collect();
            ready.sort();
            for (_, k) in ready.into_iter().take(self.slots.len() - KEPT) {
                self.slots.remove(&k);
            }
        }
        self.worst_ms = self.worst_ms.max(t.elapsed().as_secs_f64() * 1000.0);
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn off_frame(f: impl FnOnce() + Send + 'static) {
    std::thread::spawn(f);
}

#[cfg(target_arch = "wasm32")]
fn off_frame(f: impl FnOnce() + 'static) {
    f();
}

/// A preview's size at `h` points high, no wider than `max`.
pub fn fitted(tex: &egui::TextureHandle, h: f32, max: f32) -> (egui::Vec2, egui::Rect) {
    let [w, th] = tex.size();
    let (w, th) = (w as f32, th.max(1) as f32);
    let shown_w = w * h / th;
    if shown_w <= max {
        (egui::vec2(shown_w, h), egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)))
    } else {
        // (past the room it is cut, not squeezed)
        (egui::vec2(max, h), egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(max / shown_w, 1.0)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_drawn_in_its_font() {
        let font = include_bytes!("../assets/fonts/BricolageGrotesque-Regular.ttf");
        let img = draw(font, "Hola", 40.0).unwrap();
        assert_eq!(img.size[1], 40);
        assert!(img.size[0] > 40, "{:?}", img.size);
        assert!(img.pixels.iter().any(|p| p.a() > 200), "ink");
        assert!(img.pixels.iter().any(|p| p.a() == 0), "ground");
        // (what isn't a font, or letters it doesn't have, is no picture)
        assert!(draw(b"not a font", "Hola", 40.0).is_none());
        assert!(draw(font, "   ", 40.0).is_none());
    }

    #[test]
    fn a_long_name_is_cut_not_squeezed() {
        let (a, b) = (egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
        let ctx = egui::Context::default();
        let tex = ctx.load_texture("t", egui::ColorImage::filled([400, 40], egui::Color32::WHITE), egui::TextureOptions::LINEAR);
        assert_eq!(fitted(&tex, 20.0, 400.0), (egui::vec2(200.0, 20.0), egui::Rect::from_min_max(a, b)));
        let (size, uv) = fitted(&tex, 20.0, 100.0);
        assert_eq!(size, egui::vec2(100.0, 20.0));
        assert!((uv.max.x - 0.5).abs() < 0.001);
    }
}
