//! Regenerar con IA, in the cleaning stage at any time: the whole page redrawn by an image model on the server
//! (src/regen.rs), with a preset (Limpiar textos y SFX first, the one that matters most) or the person's own words, and
//! the model chosen with what it charges and takes. The page is rendered at the model's size keeping its proportions and
//! sent; the server answers a run at once and its picture when it's there (asked every few seconds: a slow model takes
//! more than a request may last). The picture is brought back to the page's own size and only what it changed goes on the
//! page, over `_fondo`, as one undo step and sent as a retouch: what the model didn't touch keeps the page's own pixels,
//! so nothing loses quality. Pure, but for the `impl Editor` at the end.

use base64::Engine as _;
use std::sync::mpsc::{Receiver, Sender, channel};
use web_time::Instant;

use capishot_host::ExecOptions;
use eframe::egui;
use serde_json::json;

use crate::api::Client;
use crate::editor::{BASE, Editor, FONDO};
use crate::platform;

/// The longest prompt the window takes (the server's).
pub const PROMPT_MAX: usize = 1200;
/// How often the run is asked for.
const ASK_EVERY: std::time::Duration = std::time::Duration::from_secs(3);
/// How far apart the model's picture and the page must be (luma, a little blurred) to count as changed there.
const CHANGED: i16 = 24;
/// How much a change grows (px of the model's picture), so the letters' edges and their halo go with it.
const GROW: usize = 3;
/// The side of the tiles the result goes on the page in (page px).
const TILE: u32 = 1024;

/// What the server says of the tool (`api/page/regen`).
#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize)]
#[serde(default)]
pub struct Info {
    pub configured: bool,
    pub models: Vec<ModelInfo>,
    pub presets: Vec<PresetInfo>,
    /// The share of a failed try that comes back.
    pub back: f64,
    /// From this longest side on, the page goes at a model's bigger resolution when it has one.
    pub big_from: u32,
}

#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize)]
#[serde(default)]
pub struct ModelInfo {
    pub id: String,
    pub label: String,
    pub said: String,
    pub side: u32,
    pub charge: f64,
    pub secs: u32,
    pub big_side: Option<u32>,
    pub big_charge: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize)]
#[serde(default)]
pub struct PresetInfo {
    pub id: String,
    pub label: String,
    pub prompt: String,
    /// "clean": the clean view as it is; "base": the page with its lettering (to translate it).
    pub from: String,
}

impl ModelInfo {
    /// The side the page goes at and what it charges, for a page whose longest side is `long`.
    pub fn for_page(&self, long: u32, big_from: u32) -> (u32, f64) {
        match (self.big_side, self.big_charge) {
            (Some(s), Some(c)) if big_from > 0 && long >= big_from => (s.min(long), c),
            _ => (self.side.min(long), self.charge),
        }
    }
}

/// The note under the models, the owner's words made plain.
pub fn failed_note(back: f64) -> String {
    let pct = (back * 100.0).round();
    format!(
        "Algunos modelos pueden rechazar la página (por su contenido o por lo que pides) o fallar al generarla. El proveedor del modelo igual nos cobra esos intentos, así que se cobran, pero te devolvemos automáticamente el {pct} % de lo cobrado."
    )
}

/// The size the page goes at: its longest side `side`, the other in proportion (at least 64 px).
pub fn send_size(page: (u32, u32), side: u32) -> (u32, u32) {
    let (w, h) = (page.0.max(1), page.1.max(1));
    let long = w.max(h);
    if long <= side {
        return (w, h);
    }
    let k = f64::from(side) / f64::from(long);
    (((f64::from(w) * k).round() as u32).max(64), ((f64::from(h) * k).round() as u32).max(64))
}

/// A picture as RGB brought to exactly `w` x `h` (the model paints at the closest ratio it takes: a little off).
pub fn to_size(img: image::RgbImage, w: u32, h: u32) -> image::RgbImage {
    if img.dimensions() == (w, h) { img } else { image::imageops::resize(&img, w, h, image::imageops::FilterType::Lanczos3) }
}

fn luma(p: &[u8]) -> i16 {
    ((u32::from(p[0]) * 299 + u32::from(p[1]) * 587 + u32::from(p[2]) * 114) / 1000) as i16
}

/// Whether a picture is black and white (its channels alike everywhere): the model's answer is made so too.
pub fn is_gray(rgb: &[u8]) -> bool {
    rgb.as_chunks::<3>().0.iter().step_by(7).all(|p| (i16::from(p[0]) - i16::from(p[1])).abs() < 12 && (i16::from(p[1]) - i16::from(p[2])).abs() < 12)
}

fn box_blur(g: &[i16], w: usize, h: usize) -> Vec<i16> {
    let mut out = vec![0i16; w * h];
    for y in 0..h {
        for x in 0..w {
            let (mut s, mut n) = (0i32, 0i32);
            for yy in y.saturating_sub(1)..(y + 2).min(h) {
                for xx in x.saturating_sub(1)..(x + 2).min(w) {
                    s += i32::from(g[yy * w + xx]);
                    n += 1;
                }
            }
            out[y * w + x] = (s / n.max(1)) as i16;
        }
    }
    out
}

/// Where the model changed the page (both at the size sent, RGB): their lumas a little blurred apart by CHANGED, grown
/// by GROW and then softened, as opacity 0..=255 (what goes on the page and how much).
pub fn change_mask(orig: &[u8], painted: &[u8], w: usize, h: usize) -> Vec<u8> {
    let a: Vec<i16> = orig.as_chunks::<3>().0.iter().map(|p| luma(p)).collect();
    let b: Vec<i16> = painted.as_chunks::<3>().0.iter().map(|p| luma(p)).collect();
    let (a, b) = (box_blur(&a, w, h), box_blur(&b, w, h));
    let hit: Vec<bool> = a.iter().zip(&b).map(|(x, y)| (x - y).abs() > CHANGED).collect();
    // (grown: a square of GROW around each pixel that changed)
    let mut grown = vec![false; w * h];
    for y in 0..h {
        for x in 0..w {
            if hit[y * w + x] {
                for yy in y.saturating_sub(GROW)..(y + GROW + 1).min(h) {
                    for xx in x.saturating_sub(GROW)..(x + GROW + 1).min(w) {
                        grown[yy * w + xx] = true;
                    }
                }
            }
        }
    }
    let soft = box_blur(&grown.iter().map(|g| if *g { 255 } else { 0 }).collect::<Vec<i16>>(), w, h);
    soft.iter().map(|v| (*v).clamp(0, 255) as u8).collect()
}

/// The model's picture and its mask, at the size sent, sampled at the page's pixel (`px`, `py`) for a page `pw` x `ph`:
/// (RGB, opacity), bilinear.
#[allow(clippy::too_many_arguments)]
fn sample(painted: &[u8], mask: &[u8], w: u32, h: u32, pw: u32, ph: u32, px: u32, py: u32) -> ([u8; 3], u8) {
    let fx = ((f64::from(px) + 0.5) * f64::from(w) / f64::from(pw) - 0.5).clamp(0.0, f64::from(w - 1));
    let fy = ((f64::from(py) + 0.5) * f64::from(h) / f64::from(ph) - 0.5).clamp(0.0, f64::from(h - 1));
    let (x0, y0) = (fx.floor() as u32, fy.floor() as u32);
    let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
    let (tx, ty) = (fx - f64::from(x0), fy - f64::from(y0));
    let at = |x: u32, y: u32| (y * w + x) as usize;
    let mix = |v00: f64, v10: f64, v01: f64, v11: f64| (v00 * (1.0 - tx) + v10 * tx) * (1.0 - ty) + (v01 * (1.0 - tx) + v11 * tx) * ty;
    let mut c = [0u8; 3];
    for (k, out) in c.iter_mut().enumerate() {
        let v = |x, y| f64::from(painted[at(x, y) * 3 + k]);
        *out = mix(v(x0, y0), v(x1, y0), v(x0, y1), v(x1, y1)).round().clamp(0.0, 255.0) as u8;
    }
    let m = |x, y| f64::from(mask[at(x, y)]);
    (c, mix(m(x0, y0), m(x1, y0), m(x0, y1), m(x1, y1)).round().clamp(0.0, 255.0) as u8)
}

/// The tiles of a page `pw` x `ph` with something to lay: (x, y, w, h, RGBA). The model's picture brought to the page's
/// size only where it changed something, transparent elsewhere.
pub fn tiles(painted: &[u8], mask: &[u8], w: u32, h: u32, pw: u32, ph: u32) -> Vec<(u32, u32, u32, u32, Vec<u8>)> {
    let mut out = vec![];
    let mut ty = 0;
    while ty < ph {
        let th = TILE.min(ph - ty);
        let mut tx = 0;
        while tx < pw {
            let tw = TILE.min(pw - tx);
            // (a tile the mask leaves alone is skipped, looked at on the small mask first)
            let (sx0, sy0) = (tx * w / pw, ty * h / ph);
            let (sx1, sy1) = (((tx + tw) * w).div_ceil(pw).min(w), ((ty + th) * h).div_ceil(ph).min(h));
            let any = (sy0..sy1.max(sy0 + 1).min(h)).any(|y| (sx0..sx1.max(sx0 + 1).min(w)).any(|x| mask[(y * w + x) as usize] > 0));
            if any {
                let mut rgba = Vec::with_capacity((tw * th * 4) as usize);
                for y in ty..ty + th {
                    for x in tx..tx + tw {
                        let (c, a) = sample(painted, mask, w, h, pw, ph, x, y);
                        rgba.extend_from_slice(&[c[0], c[1], c[2], a]);
                    }
                }
                out.push((tx, ty, tw, th, rgba));
            }
            tx += TILE;
        }
        ty += TILE;
    }
    out
}

pub(crate) fn png_rgba(rgba: &[u8], w: u32, h: u32) -> Result<Vec<u8>, String> {
    use image::ImageEncoder as _;
    let mut out = Vec::new();
    image::codecs::png::PngEncoder::new(&mut out).write_image(rgba, w, h, image::ExtendedColorType::Rgba8).map_err(|e| e.to_string())?;
    Ok(out)
}

fn png_rgb(rgb: &[u8], w: u32, h: u32) -> Result<Vec<u8>, String> {
    use image::ImageEncoder as _;
    let mut out = Vec::new();
    image::codecs::png::PngEncoder::new(&mut out).write_image(rgb, w, h, image::ExtendedColorType::Rgb8).map_err(|e| e.to_string())?;
    Ok(out)
}

/// The server's answer, when the run is done.
#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize)]
#[serde(default)]
pub struct Answer {
    pub state: String,
    pub run: String,
    pub secs: u64,
    pub png: String,
    pub charge: f64,
    pub scan: String,
    pub model: String,
    /// A cleaning preset's: where the page's texts are, each box as shares of the page `[x0, y0, x1, y1]` (none: the
    /// page wasn't read, everything the model changed goes).
    pub zones: Vec<[f64; 4]>,
}

/// From this share of the letters' ink taken away in the texts' boxes on, a cleaning preset did its job (Demo 006, a
/// model that redrew the letters in place and left them: 14 %).
pub const INK_TAKEN: f64 = 0.3;

/// The page's text boxes (shares of it) on a picture `w` x `h`, grown a little (what the model redraws round a letter).
fn zone_map(zones: &[[f64; 4]], w: usize, h: usize) -> Vec<bool> {
    let pad = (w.max(h) / 60).max(2) as f64;
    let mut m = vec![false; w * h];
    for z in zones {
        let x0 = (z[0] * w as f64 - pad).max(0.0) as usize;
        let y0 = (z[1] * h as f64 - pad).max(0.0) as usize;
        let x1 = ((z[2] * w as f64 + pad).ceil() as usize).min(w);
        let y1 = ((z[3] * h as f64 + pad).ceil() as usize).min(h);
        for y in y0..y1 {
            m[y * w + x0.min(x1)..y * w + x1].fill(true);
        }
    }
    m
}

/// The change mask kept only over the page's texts: the rest of the page stays as it was, whatever the model did to it.
pub fn only_in_zones(mask: &[u8], zones: &[[f64; 4]], w: usize, h: usize) -> Vec<u8> {
    let z = zone_map(zones, w, h);
    mask.iter().zip(&z).map(|(m, inside)| if *inside { *m } else { 0 }).collect()
}

/// The share of the dark ink inside the texts' boxes that the model turned to paper: how much of the letters it took.
pub fn ink_taken(orig: &[u8], painted: &[u8], zones: &[[f64; 4]], w: usize, h: usize) -> f64 {
    let a: Vec<i16> = orig.as_chunks::<3>().0.iter().map(|p| luma(p)).collect();
    let b: Vec<i16> = painted.as_chunks::<3>().0.iter().map(|p| luma(p)).collect();
    let (a, b) = (box_blur(&a, w, h), box_blur(&b, w, h));
    let z = zone_map(zones, w, h);
    let (mut dark, mut gone) = (0usize, 0usize);
    for i in 0..w * h {
        if z[i] && a[i] < 90 {
            dark += 1;
            gone += usize::from(b[i] > a[i] + 60);
        }
    }
    if dark == 0 { 1.0 } else { gone as f64 / dark as f64 }
}

/// What a cleaning preset says when the model left the letters.
pub const LEFT_LETTERS: &str = "El modelo no quitó las letras de esta página, así que no se puso nada. Prueba con otro modelo.";

/// The toast that says what it charged and to which scan.
pub fn charged_line(charge: f64, scan: &str, model: &str) -> String {
    if scan.is_empty() || charge <= 0.0 {
        return format!("Página regenerada con {model}");
    }
    format!("Página regenerada con {model}. Se cobró {} {}.", crate::translate::money(charge), crate::billing::from_balance(scan))
}

/// The result ready to go on the page: the model's picture and the mask at the size sent.
#[derive(Clone, Debug)]
pub struct Placed {
    key: String,
    w: u32,
    h: u32,
    painted: Vec<u8>,
    mask: Vec<u8>,
    charge: f64,
    scan: String,
    model: String,
    ms: f64,
}

enum Got {
    /// The page at the size sent: its PNG and its RGB.
    Sent(Result<(Vec<u8>, Vec<u8>, u32, u32), String>),
    /// The run started on the server.
    Started(Result<String, String>),
    /// The run asked for: still working (its seconds), or its answer.
    Asked(Result<Answer, String>),
    Info(Result<Info, String>),
}

struct Busy {
    since: Instant,
    key: String,
    /// The page as sent (RGB) and its size, to find what the model changed.
    sent: Option<(Vec<u8>, u32, u32)>,
    run: Option<String>,
    asked: Option<Instant>,
    asking: bool,
}

/// The window's state.
pub struct Regen {
    pub open: bool,
    pub preset: usize,
    pub prompt: String,
    pub model: String,
    pub error: Option<String>,
    pub info: Option<Result<Info, String>>,
    info_asked: bool,
    busy: Option<Busy>,
    kept: Option<Placed>,
    tx: Sender<Got>,
    rx: Receiver<Got>,
    /// An answer came back (charged or not): the scan's balance is asked again.
    pub charged: bool,
}

impl Default for Regen {
    fn default() -> Self {
        let (tx, rx) = channel();
        Regen {
            open: false,
            preset: 0,
            prompt: String::new(),
            model: String::new(),
            error: None,
            info: None,
            info_asked: false,
            busy: None,
            kept: None,
            tx,
            rx,
            charged: false,
        }
    }
}

impl Regen {
    pub fn busy(&self) -> bool {
        self.busy.is_some()
    }

    pub fn seconds(&self) -> Option<u64> {
        self.busy.as_ref().map(|b| b.since.elapsed().as_secs())
    }

    pub fn info_ok(&self) -> Option<&Info> {
        self.info.as_ref().and_then(|i| i.as_ref().ok())
    }

    /// The model picked (the first when none is).
    pub fn picked(&self) -> Option<&ModelInfo> {
        let i = self.info_ok()?;
        i.models.iter().find(|m| m.id == self.model).or(i.models.first())
    }

    /// The preset picked (None: the person's own words).
    pub fn preset_info(&self) -> Option<&PresetInfo> {
        self.info_ok()?.presets.get(self.preset)
    }

    /// A preset picked: its words in the prompt.
    pub fn pick_preset(&mut self, i: usize) {
        self.preset = i;
        if let Some(p) = self.info_ok().and_then(|inf| inf.presets.get(i)).map(|p| p.prompt.clone()) {
            self.prompt = p;
        }
    }

    /// The window opened: the server asked about the tool once.
    pub fn show(&mut self) {
        self.open = true;
        self.error = None;
    }
}

const NOT_ON_PAGE: &str = "La página de esta regeneración ya no está abierta. Volverá a salir al abrirla.";

impl Editor {
    /// Generar: the page rendered at the model's size, off the frame, then the request.
    pub fn regen_start(&mut self, ctx: &egui::Context) {
        if self.regen.busy.is_some() || self.regen.prompt.trim().is_empty() {
            return;
        }
        let Some(o) = self.open.as_ref() else { return };
        let Some((pw, ph)) = self.page_size() else { return };
        let (Some(m), Some(info)) = (self.regen.picked().cloned(), self.regen.info_ok().cloned()) else { return };
        let (side, _) = m.for_page(pw.max(ph), info.big_from);
        let from_base = self.regen.preset_info().is_some_and(|p| p.from == "base");
        let key = o.key.clone();
        let Ok(snap) = self.cap.host.snapshot(o.page) else { return };
        let mut opts = if from_base {
            let base: Vec<capishot_host::LayerId> = self.top_id(BASE).map(capishot_host::LayerId).into_iter().collect();
            capishot_host::render::RenderOptions { layers: Some(base), ..Default::default() }
        } else {
            self.clean_layers()
        };
        opts.max_side = Some(side);
        self.regen.error = None;
        let (tx, ctx) = (self.regen.tx.clone(), ctx.clone());
        self.regen.busy = Some(Busy { since: Instant::now(), key, sent: None, run: None, asked: None, asking: false });
        crate::panes_view::run(move || {
            let out = snap.render(&opts).map_err(|e| e.to_string()).and_then(|r| {
                let rgb = crate::genfill::flat_rgb(&r.pixels);
                png_rgb(&rgb, r.width, r.height).map(|png| (png, rgb, r.width, r.height))
            });
            let _ = tx.send(Got::Sent(out));
            ctx.request_repaint();
        });
    }

    /// Cerrar while it runs: nothing goes on the page (the server's run goes on and is charged: said).
    pub fn regen_cancel(&mut self) {
        if let Some(b) = self.regen.busy.take() {
            crate::telemetry::record(
                crate::telemetry::Ev::new("ai").id("tool", "edit.regen").s("result", "cancelled").n("ms", b.since.elapsed().as_secs_f64() * 1000.0),
            );
            let said = if b.run.is_some() {
                "Regeneración cancelada: nada se pone en la página, pero el modelo ya estaba trabajando y ese intento se cobra."
            } else {
                "Regeneración cancelada"
            };
            self.told.push((false, said.into()));
        }
    }

    /// Each frame: the server's word on the tool, the page sent, the run asked for, a result that waited for its page.
    pub fn regen_tick(&mut self, client: &Client, ctx: &egui::Context) {
        if self.regen.open
            && !self.regen.info_asked
            && let Some((p, ch, pg)) = self.open.as_ref().and_then(|o| crate::pagestate::split_key(&o.key))
        {
            self.regen.info_asked = true;
            let (c, tx, ctx) = (client.clone(), self.regen.tx.clone(), ctx.clone());
            platform::spawn(async move {
                let got = c.regen_info(&p, &ch, &pg).await.map_err(|e| e.pay_said().unwrap_or_else(|| e.to_string()));
                let _ = tx.send(Got::Info(got));
                ctx.request_repaint();
            });
        }
        while let Ok(got) = self.regen.rx.try_recv() {
            match got {
                Got::Info(r) => {
                    let first = self.regen.info.is_none();
                    self.regen.info = Some(r);
                    if first && self.regen.prompt.is_empty() {
                        self.regen.pick_preset(0);
                    }
                }
                Got::Sent(Err(e)) => self.regen_failed(e),
                Got::Sent(Ok((png, rgb, w, h))) => self.regen_send(png, rgb, w, h, client, ctx),
                Got::Started(Err(e)) => self.regen_failed(e),
                Got::Started(Ok(run)) => {
                    if let Some(b) = self.regen.busy.as_mut() {
                        b.run = Some(run);
                        b.asked = Some(Instant::now());
                    }
                }
                Got::Asked(r) => self.regen_asked(r, client, ctx),
            }
        }
        // (the run asked for every few seconds, one question at a time)
        if let Some(b) = self.regen.busy.as_mut()
            && let Some(run) = b.run.clone()
            && !b.asking
            && b.asked.is_none_or(|t| t.elapsed() >= ASK_EVERY)
            && let Some((p, _, _)) = crate::pagestate::split_key(&b.key)
        {
            b.asking = true;
            let (c, tx, ctx2) = (client.clone(), self.regen.tx.clone(), ctx.clone());
            platform::spawn(async move {
                let got = c.regen_run(&p, &run).await.map_err(|e| crate::genfill::lost_or(&e));
                let _ = tx.send(Got::Asked(got));
                ctx2.request_repaint();
            });
        }
        if self.regen.busy.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
        }
        if self.regen.kept.as_ref().is_some_and(|p| self.open.as_ref().is_some_and(|o| o.key == p.key))
            && let Some(p) = self.regen.kept.take()
        {
            self.regen_place(p, client, ctx);
        }
    }

    fn regen_failed(&mut self, e: String) {
        if let Some(b) = self.regen.busy.take() {
            crate::telemetry::record(
                crate::telemetry::Ev::new("ai")
                    .id("tool", "edit.regen")
                    .s("result", "failed")
                    .s("cat", crate::telemetry::category(&e))
                    .n("ms", b.since.elapsed().as_secs_f64() * 1000.0),
            );
        }
        crate::telemetry::shown(&e);
        self.regen.error = Some(e);
    }

    fn regen_send(&mut self, png: Vec<u8>, rgb: Vec<u8>, w: u32, h: u32, client: &Client, ctx: &egui::Context) {
        let Some(b) = self.regen.busy.as_mut() else { return };
        let Some((p, ch, pg)) = crate::pagestate::split_key(&b.key) else {
            self.regen_failed("No se pudo enviar el pedido: la página ya no está abierta. No se cobró nada.".into());
            return;
        };
        b.sent = Some((rgb, w, h));
        let preset = self.regen.preset_info().map(|p| p.id.clone()).unwrap_or_default();
        let body = json!({"png": base64::engine::general_purpose::STANDARD.encode(&png), "model": self.regen.picked().map(|m| m.id.clone()).unwrap_or_default(), "prompt": self.regen.prompt, "preset": preset});
        let (c, tx, ctx) = (client.clone(), self.regen.tx.clone(), ctx.clone());
        platform::spawn(async move {
            let got = c.regen(&p, &ch, &pg, &body).await.map(|a| a.run).map_err(|e| crate::genfill::lost_or(&e));
            let _ = tx.send(Got::Started(got));
            ctx.request_repaint();
        });
    }

    fn regen_asked(&mut self, r: Result<Answer, String>, client: &Client, ctx: &egui::Context) {
        let Some(b) = self.regen.busy.as_mut() else { return };
        b.asking = false;
        b.asked = Some(Instant::now());
        let a = match r {
            Err(e) => {
                self.regen.charged = true;
                return self.regen_failed(e);
            }
            Ok(a) if a.state == "working" => return,
            Ok(a) => a,
        };
        self.regen.charged = true;
        let Some(b) = self.regen.busy.take() else { return };
        let ms = b.since.elapsed().as_secs_f64() * 1000.0;
        let Some((sent, w, h)) = b.sent else { return };
        let got = base64::engine::general_purpose::STANDARD
            .decode(a.png.trim())
            .ok()
            .and_then(|bytes| image::load_from_memory(&bytes).ok())
            .map(|i| to_size(i.to_rgb8(), w, h));
        let Some(painted) = got else {
            self.regen.busy = None;
            return self.regen_failed("El servidor devolvió una imagen que no se pudo leer.".into());
        };
        let mut painted = painted.into_raw();
        // (a black and white page stays so: the model's greys made grey)
        if is_gray(&sent) {
            for p in painted.as_chunks_mut::<3>().0 {
                let l = luma(&p[..]) as u8;
                *p = [l, l, l];
            }
        }
        let mut mask = change_mask(&sent, &painted, w as usize, h as usize);
        // (a cleaning preset: only over the page's texts, and nothing when the model left the letters where they were)
        if !a.zones.is_empty() {
            let taken = ink_taken(&sent, &painted, &a.zones, w as usize, h as usize);
            if taken < INK_TAKEN {
                crate::telemetry::record(crate::telemetry::Ev::new("ai").id("tool", "edit.regen").s("result", "letters_left").n("ms", ms).n("taken", taken));
                return self.regen_failed(LEFT_LETTERS.into());
            }
            mask = only_in_zones(&mask, &a.zones, w as usize, h as usize);
        }
        crate::telemetry::record(crate::telemetry::Ev::new("ai").id("tool", "edit.regen").s("result", "ok").n("ms", ms));
        let placed = Placed { key: b.key.clone(), w, h, painted, mask, charge: a.charge, scan: a.scan, model: a.model, ms };
        if self.open.as_ref().is_some_and(|o| o.key == b.key) {
            self.regen_place(placed, client, ctx);
        } else {
            self.regen.kept = Some(placed);
            self.told.push((false, NOT_ON_PAGE.to_string()));
        }
    }

    /// What changed on the page: over `_fondo` in tiles, one Ctrl+Z, sent as a retouch.
    pub fn regen_place(&mut self, p: Placed, client: &Client, ctx: &egui::Context) {
        match self.regen_lay(&p, client, ctx) {
            Ok(0) => self.regen.error = Some("El modelo devolvió la página sin cambios: no se puso nada.".into()),
            Ok(_) => {
                self.ran.push((crate::tools::REGEN, p.ms, String::new()));
                self.regen.error = None;
                self.regen.open = false;
                self.told.push((false, charged_line(p.charge, &p.scan, &p.model)));
            }
            Err(e) => self.regen.error = Some(format!("No se pudo poner en la página: {e}")),
        }
    }

    fn regen_lay(&mut self, p: &Placed, client: &Client, ctx: &egui::Context) -> Result<usize, String> {
        if self.retouched() {
            self.save_clean(client, ctx);
        }
        self.clean_ready()?;
        let fondo = self.top_id(FONDO).ok_or("la página no tiene limpieza")?;
        let (pw, ph) = self.page_size().ok_or("sin página")?;
        let page = self.open.as_ref().ok_or("sin página")?.page;
        let parts = tiles(&p.painted, &p.mask, p.w, p.h, pw, ph);
        if parts.is_empty() {
            return Ok(0);
        }
        self.cap.host.begin_group(Some(page)).map_err(|e| e.to_string())?;
        let mut done = Ok(());
        for (x, y, w, h, rgba) in &parts {
            let laid = png_rgba(rgba, *w, *h).and_then(|png| {
                let q = json!({"layer": fondo, "png": base64::engine::general_purpose::STANDARD.encode(&png), "x": x, "y": y, "mode": "over"});
                self.cap.host.execute_with("layer.putPixels", q, ExecOptions::on(page)).map(|_| ()).map_err(|e| e.to_string())
            });
            if let Err(e) = laid {
                done = Err(e);
                break;
            }
        }
        let _ = self.cap.host.end_group(done.is_ok());
        done?;
        self.pixels_changed();
        self.gen_own = true;
        self.save_clean(client, ctx);
        Ok(parts.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_goes_at_the_models_size_in_proportion() {
        assert_eq!(send_size((1725, 2475), 2048), (1427, 2048));
        assert_eq!(send_size((13800, 9900), 4096), (4096, 2938));
        assert_eq!(send_size((800, 1200), 2048), (800, 1200), "never enlarged");
        assert_eq!(send_size((800, 40000), 2048).0, 64, "a long strip keeps a usable width");
    }

    #[test]
    fn a_big_page_goes_at_the_bigger_size_where_the_model_has_one() {
        let m = ModelInfo { side: 2048, charge: 0.04, big_side: Some(4096), big_charge: Some(0.08), ..Default::default() };
        assert_eq!(m.for_page(2475, 3000), (2048, 0.04));
        assert_eq!(m.for_page(13800, 3000), (4096, 0.08));
        let gpt = ModelInfo { side: 1536, charge: 0.4, ..Default::default() };
        assert_eq!(gpt.for_page(13800, 3000), (1536, 0.4));
        assert_eq!(gpt.for_page(1000, 3000), (1000, 0.4), "a small page at its own size");
    }

    #[test]
    fn only_what_the_model_changed_goes_on_the_page() {
        let (w, h) = (40usize, 30usize);
        let orig = vec![255u8; w * h * 3];
        let mut painted = orig.clone();
        // (the model drew a dark square in the middle)
        for y in 12..18 {
            for x in 16..24 {
                let i = (y * w + x) * 3;
                painted[i..i + 3].copy_from_slice(&[0, 0, 0]);
            }
        }
        let m = change_mask(&orig, &painted, w, h);
        assert!(m[15 * w + 20] > 200, "the change itself");
        assert!(m[15 * w + 13] > 0, "its edge, grown");
        assert_eq!(m[2 * w + 2], 0, "the rest untouched");
        // (at the page's size: only the tiles it reaches, transparent where nothing changed)
        let t = tiles(&painted, &m, w as u32, h as u32, 4000, 3000);
        assert_eq!(t.len(), 6, "the 6 tiles the change reaches on a 4000 x 3000 page (its middle, grown: 1200-2800 x 800-2200)");
        let (x, y, tw, _, rgba) = &t[0];
        let a = |px: u32, py: u32| rgba[(((py - y) * tw + (px - x)) * 4 + 3) as usize];
        assert_eq!(a(*x, *y), 0, "a tile's corner far from the change");
        assert!(a(2000.min(x + tw - 1), 1500.min(y + 1023)) > 200);
    }

    #[test]
    fn a_cleaning_preset_lays_only_over_the_texts_and_nothing_when_the_letters_stay() {
        let (w, h) = (60usize, 60usize);
        // a page of paper with a black letter block at 10..20 and a drawing at 40..50
        let mut orig = vec![255u8; w * h * 3];
        let paint = |px: &mut [u8], x0: usize, x1: usize, v: u8| {
            for y in x0..x1 {
                for x in x0..x1 {
                    px[(y * w + x) * 3..(y * w + x) * 3 + 3].copy_from_slice(&[v, v, v]);
                }
            }
        };
        paint(&mut orig, 10, 20, 0);
        paint(&mut orig, 40, 50, 0);
        let zones = [[10.0 / 60.0, 10.0 / 60.0, 20.0 / 60.0, 20.0 / 60.0]];
        // the model took the letters away and greyed the drawing
        let mut good = orig.clone();
        paint(&mut good, 10, 20, 255);
        paint(&mut good, 40, 50, 128);
        assert!(ink_taken(&orig, &good, &zones, w, h) > 0.9);
        let m = only_in_zones(&change_mask(&orig, &good, w, h), &zones, w, h);
        assert!(m[15 * w + 15] > 200, "the letters' place");
        assert_eq!(m[45 * w + 45], 0, "the drawing it greyed stays as it was");
        // the model left the letters (and greyed the drawing): nothing to take
        let mut bad = orig.clone();
        paint(&mut bad, 40, 50, 128);
        assert!(ink_taken(&orig, &bad, &zones, w, h) < INK_TAKEN);
        assert!(LEFT_LETTERS.contains("no quitó las letras"));
    }

    #[test]
    fn an_unchanged_page_puts_nothing() {
        let rgb = vec![120u8; 20 * 10 * 3];
        let m = change_mask(&rgb, &rgb, 20, 10);
        assert!(tiles(&rgb, &m, 20, 10, 2000, 1000).is_empty());
    }

    #[test]
    fn the_note_explains_failed_tries_and_the_refund() {
        let n = failed_note(0.5);
        assert!(n.contains("rechazar") && n.contains("50 %") && n.contains("se cobran"), "{n}");
    }

    #[test]
    fn the_toast_says_what_was_charged() {
        assert_eq!(charged_line(0.04, "Mi Scan", "FLUX 3 Klein"), "Página regenerada con FLUX 3 Klein. Se cobró US$0.04 del saldo de Capikoma de Mi Scan.");
        assert_eq!(charged_line(0.0, "", "X"), "Página regenerada con X");
    }

    #[test]
    fn a_black_and_white_picture_is_told_apart() {
        assert!(is_gray(&[10, 10, 10, 200, 201, 199]));
        assert!(!is_gray(&[200, 10, 10, 200, 10, 10]));
    }
}
