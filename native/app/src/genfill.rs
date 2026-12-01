//! Relleno generativo, in the cleaning stage only: a zone of the page of any shape of rectangle, in its own pixels,
//! chosen and adjusted over the canvas (ui/genfill.rs draws it). The model paints squares: it is sent the square around
//! the zone (the page around it as context, `square_for`), repainted on the server (src/genfill.rs), which answers the
//! square's picture and what it charged; only the zone is cut from it and laid. Here what the zone may be, the feather
//! that blends it into the page, and the run: the crop rendered off the frame, the request (cancelled by closing), the
//! zone laid over `_fondo` as one undo step and sent on its own as a retouch, a layer of its own in the page's clean
//! group. Pure, but for the `impl Editor` at the end.

use base64::Engine as _;
use std::sync::mpsc::{Receiver, Sender, channel};
use web_time::Instant;

use capishot_host::ExecOptions;
use eframe::egui;
use serde_json::json;

use crate::api::Client;
use crate::editor::{Editor, FONDO};
use crate::platform;

/// The smallest side the model takes (it refuses a picture under 256 px). The UI says so.
pub const MIN_SIDE: u32 = 256;
/// The largest a generation can be without being enlarged afterwards (the model's 2K).
pub const MAX_SIDE: u32 = 2048;
/// The longest prompt the panel takes.
pub const PROMPT_MAX: usize = 400;

/// A square of the page, in its pixels: what the model is sent (it paints squares), the zone and the page around it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Square {
    pub x: u32,
    pub y: u32,
    pub side: u32,
}

/// The zone the person drew, any shape of rectangle, in the page's pixels: only it goes on the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Zone {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

/// The smallest side a zone may have (the model's square around it gives the context).
pub const MIN_ZONE: u32 = 8;

/// The zone dragged from `from` to `to` (page pixels): free, growing the way the pointer goes, kept inside the page. At
/// least one pixel, so a press that hasn't moved still has a shape.
pub fn from_drag(from: [f64; 2], to: [f64; 2], page: (u32, u32)) -> Zone {
    let (w, h) = (page.0.max(1), page.1.max(1));
    let cx = |v: f64| (v.round().max(0.0) as u32).min(w);
    let cy = |v: f64| (v.round().max(0.0) as u32).min(h);
    let (x0, x1) = (cx(from[0].min(to[0])), cx(from[0].max(to[0])));
    let (y0, y1) = (cy(from[1].min(to[1])), cy(from[1].max(to[1])));
    let (x0, y0) = (x0.min(w - 1), y0.min(h - 1));
    Zone { x: x0, y: y0, w: x1.saturating_sub(x0).max(1), h: y1.saturating_sub(y0).max(1) }
}

/// Moved by whole pixels, kept inside the page, its size unchanged.
pub fn moved(z: Zone, by: [f64; 2], page: (u32, u32)) -> Zone {
    let room_x = page.0.saturating_sub(z.w);
    let room_y = page.1.saturating_sub(z.h);
    let x = (f64::from(z.x) + by[0].round()).clamp(0.0, f64::from(room_x)) as u32;
    let y = (f64::from(z.y) + by[1].round()).clamp(0.0, f64::from(room_y)) as u32;
    Zone { x, y, ..z }
}

/// The corners, clockwise from the top left: `[x, y]` in page pixels.
pub fn corners(z: Zone) -> [[u32; 2]; 4] {
    let (x1, y1) = (z.x + z.w, z.y + z.h);
    [[z.x, z.y], [x1, z.y], [x1, y1], [z.x, y1]]
}

/// The corner that stays when corner `i` is taken: fixed when the drag starts, so crossing over it just flips the zone.
pub fn anchor_of(z: Zone, i: usize) -> [f64; 2] {
    let opp = corners(z)[(i + 2) % 4];
    [f64::from(opp[0]), f64::from(opp[1])]
}

/// The zone with its corner dragged to `at`, its `anchor` staying, inside the page.
pub fn resized(anchor: [f64; 2], at: [f64; 2], page: (u32, u32)) -> Zone {
    from_drag(anchor, at, page)
}

/// The largest side a zone may have on this page: the model's square must hold it and fit in the page.
pub fn max_zone(page: (u32, u32)) -> u32 {
    page.0.min(page.1).min(MAX_SIDE)
}

/// The square the model is sent for a zone: as big as its longer side (at least what the model takes), centred on it,
/// inside the page. The rest of the square is context the model continues the drawing from; only the zone is laid.
/// None: the zone can't be held (too long for the page's narrow side, or for the model).
pub fn square_for(z: Zone, page: (u32, u32)) -> Option<Square> {
    let long = z.w.max(z.h);
    if long > max_zone(page) {
        return None;
    }
    let side = long.max(MIN_SIDE).min(page.0.min(page.1));
    if side < long {
        return None;
    }
    let place = |at: u32, len: u32, room: u32| (i64::from(at) + i64::from(len) / 2 - i64::from(side) / 2).clamp(0, i64::from(room - side)) as u32;
    Some(Square { x: place(z.x, z.w, page.0), y: place(z.y, z.h, page.1), side })
}

/// Why this zone can't be generated, in words for the person.
pub fn zone_problem(z: Zone, page: (u32, u32)) -> Option<String> {
    if z.w < MIN_ZONE || z.h < MIN_ZONE {
        return Some(format!("La selección es muy pequeña: mínimo {MIN_ZONE} px por lado"));
    }
    if page.0.min(page.1) < MIN_SIDE {
        return Some(format!("La página es muy pequeña para el modelo: mínimo {MIN_SIDE} px por lado"));
    }
    square_for(z, page).is_none().then(|| format!("La selección es muy grande: máximo {} px por lado", max_zone(page)))
}

/// The zone's pixels cut from the model's square (RGB, `sq.side` px).
pub fn cut(rgb: &[u8], sq: Square, z: Zone) -> Vec<u8> {
    let s = sq.side as usize;
    let (ox, oy) = ((z.x - sq.x) as usize, (z.y - sq.y) as usize);
    let mut out = Vec::with_capacity((z.w * z.h * 3) as usize);
    for y in 0..z.h as usize {
        let i = ((oy + y) * s + ox) * 3;
        out.extend_from_slice(&rgb[i..i + z.w as usize * 3]);
    }
    out
}

/// From this share of screentone on, a square covers a pattern: Generar warns first (the server's `PATTERN_WARN`).
pub const PATTERN_WARN: f64 = 0.12;

/// The share of a zone (RGB, `w` by `h` px) that is screentone or a fine pattern: 7 px neighbourhoods mid grey on
/// average with strong ups and downs that come again and again (the server's `pattern_share`, the same measure).
pub fn pattern_share(rgb: &[u8], w: u32, h: u32) -> f64 {
    let (w, h) = (w as usize, h as usize);
    if w < 8 || h < 8 || rgb.len() < w * h * 3 {
        return 0.0;
    }
    let g: Vec<f64> =
        rgb.as_chunks::<3>().0.iter().take(w * h).map(|p| f64::from((u32::from(p[0]) * 299 + u32::from(p[1]) * 587 + u32::from(p[2]) * 114) / 1000)).collect();
    let mut s1 = vec![0f64; (w + 1) * (h + 1)];
    let mut s2 = vec![0f64; (w + 1) * (h + 1)];
    for y in 0..h {
        for x in 0..w {
            let v = g[y * w + x];
            let i = (y + 1) * (w + 1) + x + 1;
            s1[i] = v + s1[i - 1] + s1[i - w - 1] - s1[i - w - 2];
            s2[i] = v * v + s2[i - 1] + s2[i - w - 1] - s2[i - w - 2];
        }
    }
    let (r, n) = (3usize, 49.0);
    let (mut tone, mut all) = (0usize, 0usize);
    for y in r..h - r {
        for x in r..w - r {
            let (x0, y0, x1, y1) = (x - r, y - r, x + r + 1, y + r + 1);
            let at = |s: &[f64]| s[y1 * (w + 1) + x1] - s[y0 * (w + 1) + x1] - s[y1 * (w + 1) + x0] + s[y0 * (w + 1) + x0];
            let mean = at(&s1) / n;
            let sd = (at(&s2) / n - mean * mean).max(0.0).sqrt();
            all += 1;
            tone += usize::from(
                (60.0..=215.0).contains(&mean) && sd > 25.0 && crossings(|i| g[y * w + i], x, w, mean) + crossings(|i| g[i * w + x], y, h, mean) >= 4,
            );
        }
    }
    tone as f64 / all.max(1) as f64
}

/// How often a row or a column (`at(i)`) crosses `mean` within 4 px of `c` (of `n`): a tone crosses it again and again,
/// a single line twice (the server's `crossings`).
fn crossings(at: impl Fn(usize) -> f64, c: usize, n: usize, mean: f64) -> u32 {
    let (a, b) = (c.saturating_sub(4), (c + 4).min(n - 1));
    let mut k = 0;
    let mut was = at(a) > mean;
    for i in a + 1..=b {
        let now = at(i) > mean;
        k += u32::from(now != was);
        was = now;
    }
    k
}

/// What Generar says before painting over a pattern, and the share it found.
pub fn pattern_said(share: f64) -> String {
    format!(
        "La selección cubre trama ({} %): el relleno puede aplanarla. Manga LaMa la conserva mejor. Generar igual la pinta.",
        (share * 100.0).round()
    )
}

/// Why a generation didn't come back, for the person. The server gone in the middle of it (a restart, the connection)
/// is its own case: the model may have answered before it went, and then that try was charged with nothing to show.
pub fn lost_or(e: &crate::api::ApiError) -> String {
    if e.status == 0 || e.status == 502 || e.status == 504 {
        return LOST.into();
    }
    e.pay_said().unwrap_or_else(|| e.to_string())
}

/// What a generation cut by the server going away says.
pub const LOST: &str = "Se perdió la conexión con el servidor mientras se generaba. Si el modelo alcanzó a responder, ese intento se cobró y lo verás en la facturación del scan. Prueba otra vez.";

/// How many pixels the edge fades over: a few, in proportion to the square (the server matches the fill's levels to
/// the page around it, so a narrow fade is enough).
pub fn feather_px(side: u32) -> u32 {
    (side / 64).clamp(3, 8)
}

/// A pixel's opacity `d` pixels in from the nearest edge, of a feather `f` wide (the outermost ring faintly there, so the
/// fade starts inside the square and the page outside it is never touched).
pub fn feather_alpha(d: u32, f: u32) -> u8 {
    if d >= f { 255 } else { ((u64::from(d) + 1) * 255 / (u64::from(f) + 1)) as u8 }
}

/// An RGB zone (`w` by `h`) as RGBA with its edge feathered.
pub fn feathered(rgb: &[u8], w: u32, h: u32) -> Vec<u8> {
    let f = feather_px(w.min(h));
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let d = x.min(y).min(w - 1 - x).min(h - 1 - y);
            let i = (y as usize * w as usize + x as usize) * 3;
            out.extend_from_slice(&[rgb[i], rgb[i + 1], rgb[i + 2], feather_alpha(d, f)]);
        }
    }
    out
}

/// A crop's RGBA on white, as RGB (what the model is sent, and how the clean view is flattened).
pub fn flat_rgb(rgba: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(rgba.len() / 4 * 3);
    for p in rgba.as_chunks::<4>().0 {
        let a = u32::from(p[3]);
        for c in &p[..3] {
            out.push(((u32::from(*c) * a + 255 * (255 - a) + 127) / 255) as u8);
        }
    }
    out
}

fn png_rgb(rgb: &[u8], side: u32) -> Result<Vec<u8>, String> {
    use image::ImageEncoder as _;
    let mut out = Vec::new();
    image::codecs::png::PngEncoder::new(&mut out).write_image(rgb, side, side, image::ExtendedColorType::Rgb8).map_err(|e| e.to_string())?;
    Ok(out)
}

fn png_rgba(rgba: &[u8], w: u32, h: u32) -> Result<Vec<u8>, String> {
    use image::ImageEncoder as _;
    let mut out = Vec::new();
    image::codecs::png::PngEncoder::new(&mut out).write_image(rgba, w, h, image::ExtendedColorType::Rgba8).map_err(|e| e.to_string())?;
    Ok(out)
}

/// What the server says of the tool (`api/page/genfill`).
#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize)]
#[serde(default)]
pub struct Info {
    pub configured: bool,
    pub sides: Vec<Side>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Deserialize)]
#[serde(default)]
pub struct Side {
    pub side: u32,
    /// What it charges for this size, the estimate shown.
    pub charge: f64,
}

/// The estimate for a square: the smallest size at or above its side.
pub fn estimate(info: &Info, side: u32) -> Option<f64> {
    info.sides.iter().find(|s| s.side >= side).map(|s| s.charge)
}

/// The server's answer to a generation.
#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize)]
#[serde(default)]
pub struct Answer {
    /// A PNG of exactly the square's size, base64.
    pub png: String,
    pub charge: f64,
    pub scan: String,
}

/// The result ready to go on the page.
#[derive(Clone, Debug)]
pub struct Placed {
    key: String,
    zone: Zone,
    /// The zone's RGB, its exact size (cut from the model's square).
    rgb: Vec<u8>,
    charge: f64,
    scan: String,
    ms: f64,
}

/// The toast that says what a generation charged and to which scan.
pub fn charged_line(charge: f64, scan: &str) -> String {
    if scan.is_empty() {
        return "Relleno generativo listo".to_string();
    }
    format!("Relleno generativo listo. Se cobró {} {}.", crate::translate::money(charge), crate::billing::from_balance(scan))
}

enum Got {
    /// The square's PNG, ready to send, and the zone's share of screentone.
    Crop(Result<(Vec<u8>, f64), String>),
    Done(Result<Answer, String>),
    Info(Result<Info, String>),
}

/// What a press on the canvas holds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Held {
    /// A new zone, from the point pressed (page pixels).
    New([f64; 2]),
    /// A corner, the one opposite staying (page pixels).
    Corner([f64; 2]),
    /// The whole zone, grabbed at this offset from its corner (page pixels).
    Move([f64; 2]),
}

/// A generation under way.
struct Busy {
    since: Instant,
    /// The page it's for, and where on it.
    key: String,
    zone: Zone,
    /// What the model is sent: the zone and the page around it.
    square: Square,
    /// The request, once it's sent: dropped when closed.
    abort: Option<futures_util::future::AbortHandle>,
}

/// The tool's state.
pub struct GenFill {
    pub zone: Option<Zone>,
    pub held: Option<Held>,
    pub prompt: String,
    /// Said in the line kept for it.
    pub error: Option<String>,
    pub info: Option<Result<Info, String>>,
    info_key: String,
    busy: Option<Busy>,
    /// The page the square was drawn on.
    on_page: String,
    /// A result whose page isn't open now: it waits for it.
    kept: Option<Placed>,
    tx: Sender<Got>,
    rx: Receiver<Got>,
    /// An answer came back (charged or not): the scan's balance is asked again.
    pub charged: bool,
    /// The zone found over a pattern, warned before any call; the one the person said Generar igual to.
    pub pattern: Option<(Zone, f64)>,
    pattern_ok: Option<Zone>,
}

impl Placed {
    /// A result as `gen_answered` makes it: one zone's RGB, what it charged and to which scan.
    pub fn new(key: &str, zone: Zone, rgb: Vec<u8>, charge: f64, scan: &str, ms: f64) -> Placed {
        Placed { key: key.into(), zone, rgb, charge, scan: scan.into(), ms }
    }
}

impl Default for GenFill {
    fn default() -> Self {
        let (tx, rx) = channel();
        GenFill {
            zone: None,
            held: None,
            prompt: String::new(),
            error: None,
            info: None,
            info_key: String::new(),
            busy: None,
            on_page: String::new(),
            kept: None,
            tx,
            rx,
            charged: false,
            pattern: None,
            pattern_ok: None,
        }
    }
}

impl GenFill {
    pub fn busy(&self) -> bool {
        self.busy.is_some()
    }

    /// The seconds so far of the generation under way.
    pub fn seconds(&self) -> Option<u64> {
        self.busy.as_ref().map(|b| b.since.elapsed().as_secs())
    }
}

const NOT_ON_PAGE: &str = "La página de este relleno ya no está abierta. Volverá a salir al abrirla.";

impl Editor {
    /// What the person drew, forgotten when the page changes.
    fn gen_keep_square(&mut self, key: &str) {
        if self.genfill.on_page != key {
            self.genfill.on_page = key.to_string();
            self.genfill.zone = None;
            self.genfill.held = None;
        }
    }

    /// Generar: the square's pixels rendered off the frame, then the request.
    pub fn gen_start(&mut self, prompt_ok: bool, ctx: &egui::Context) {
        let Some(zone) = self.genfill.zone else { return };
        let Some(page) = self.page_size() else { return };
        let Some(square) = square_for(zone, page) else { return };
        if self.genfill.busy.is_some() || !prompt_ok || zone_problem(zone, page).is_some() {
            return;
        }
        let Some(o) = self.open.as_ref() else { return };
        let key = o.key.clone();
        self.genfill.error = None;
        // (Generar again on the square it warned about: Generar igual)
        if self.genfill.pattern.is_some_and(|(z, _)| z == zone) {
            self.genfill.pattern_ok = Some(zone);
        }
        self.genfill.pattern = None;
        let Ok(snap) = self.cap.host.snapshot(o.page) else { return };
        let mut opts = self.clean_layers();
        opts.rect = Some([square.x as i32, square.y as i32, square.side as i32, square.side as i32]);
        let (tx, ctx) = (self.genfill.tx.clone(), ctx.clone());
        self.genfill.busy = Some(Busy { since: Instant::now(), key, zone, square, abort: None });
        crate::panes_view::run(move || {
            let out = snap.render(&opts).map_err(|e| e.to_string()).and_then(|r| {
                if r.width != square.side || r.height != square.side {
                    return Err("No se pudo leer el recorte de la página.".to_string());
                }
                let rgb = flat_rgb(&r.pixels);
                png_rgb(&rgb, square.side).map(|png| (png, pattern_share(&cut(&rgb, square, zone), zone.w, zone.h)))
            });
            let _ = tx.send(Got::Crop(out));
            ctx.request_repaint();
        });
    }

    /// Cerrar while it runs: the request dropped, nothing goes on the page.
    pub fn gen_cancel(&mut self) {
        if let Some(b) = self.genfill.busy.take() {
            if let Some(h) = b.abort {
                h.abort();
            }
            crate::telemetry::record(
                crate::telemetry::Ev::new("ai").id("tool", "edit.genFill").s("result", "cancelled").n("ms", b.since.elapsed().as_secs_f64() * 1000.0),
            );
            self.told.push((false, "Relleno generativo cancelado".into()));
        }
    }

    /// Each frame, on every screen: the crop ready, the server's answer, a result that waited for its page.
    pub fn gen_tick(&mut self, client: &Client, ctx: &egui::Context) {
        if let Some(o) = self.open.as_ref() {
            let k = o.key.clone();
            self.gen_keep_square(&k);
        }
        // (the server's word on the tool, once per page: price and whether it's set up)
        if self.clean_tool == Some(crate::editor::CleanTool::GenFill)
            && let Some(key) = self.open.as_ref().map(|o| o.key.clone())
            && self.genfill.info_key != key
            && let Some((p, ch, pg)) = crate::pagestate::split_key(&key)
        {
            self.genfill.info_key = key;
            let (c, tx, ctx) = (client.clone(), self.genfill.tx.clone(), ctx.clone());
            platform::spawn(async move {
                let got = c.genfill_info(&p, &ch, &pg).await.map_err(|e| e.pay_said().unwrap_or_else(|| e.to_string()));
                let _ = tx.send(Got::Info(got));
                ctx.request_repaint();
            });
        }
        while let Ok(got) = self.genfill.rx.try_recv() {
            match got {
                Got::Info(r) => self.genfill.info = Some(r),
                Got::Crop(Err(e)) => self.gen_failed(e),
                Got::Crop(Ok((png, tone))) => {
                    let zone = self.genfill.busy.as_ref().map(|b| b.zone);
                    // (over a pattern: said before any call, nothing charged; Generar igual paints it)
                    if tone >= PATTERN_WARN && zone.is_some() && self.genfill.pattern_ok != zone {
                        self.genfill.busy = None;
                        self.genfill.pattern = zone.map(|z| (z, tone));
                    } else {
                        self.gen_send(png, client, ctx);
                    }
                }
                Got::Done(r) => self.gen_answered(r, client, ctx),
            }
        }
        if self.genfill.kept.as_ref().is_some_and(|p| self.open.as_ref().is_some_and(|o| o.key == p.key))
            && let Some(p) = self.genfill.kept.take()
        {
            self.gen_place(p, client, ctx);
        }
    }

    fn gen_failed(&mut self, e: String) {
        if let Some(b) = self.genfill.busy.take() {
            let ms = b.since.elapsed().as_secs_f64() * 1000.0;
            crate::telemetry::record(
                crate::telemetry::Ev::new("ai").id("tool", "edit.genFill").s("result", "failed").s("cat", crate::telemetry::category(&e)).n("ms", ms),
            );
        }
        crate::telemetry::shown(&e);
        self.genfill.error = Some(e);
    }

    /// The crop's PNG on its way to the server. Closing drops this future, and the server's model call with it.
    fn gen_send(&mut self, png: Vec<u8>, client: &Client, ctx: &egui::Context) {
        let Some(b) = self.genfill.busy.as_mut() else { return };
        let Some((p, ch, pg)) = crate::pagestate::split_key(&b.key) else {
            self.gen_failed("No se pudo enviar el pedido: la página ya no está abierta. No se cobró nada.".into());
            return;
        };
        let body = json!({"png": base64::engine::general_purpose::STANDARD.encode(&png), "prompt": self.genfill.prompt});
        let (c, tx, ctx) = (client.clone(), self.genfill.tx.clone(), ctx.clone());
        let (run, handle) = futures_util::future::abortable(async move { c.genfill(&p, &ch, &pg, &body).await.map_err(|e| lost_or(&e)) });
        b.abort = Some(handle);
        platform::spawn(async move {
            if let Ok(answer) = run.await {
                let _ = tx.send(Got::Done(answer));
                ctx.request_repaint();
            }
        });
    }

    fn gen_answered(&mut self, r: Result<Answer, String>, client: &Client, ctx: &egui::Context) {
        let Some(b) = self.genfill.busy.as_ref() else { return };
        self.genfill.charged = true;
        let ms = b.since.elapsed().as_secs_f64() * 1000.0;
        let (key, square, zone) = (b.key.clone(), b.square, b.zone);
        match r.and_then(|a| decode_answer(&a, square.side).map(|rgb| (a, cut(&rgb, square, zone)))) {
            Err(e) => self.gen_failed(e),
            Ok((a, rgb)) => {
                self.genfill.busy = None;
                crate::telemetry::record(
                    crate::telemetry::Ev::new("ai").id("tool", "edit.genFill").s("result", "ok").n("ms", ms).n("side", f64::from(square.side)).n("w", f64::from(zone.w)).n("h", f64::from(zone.h)),
                );
                let placed = Placed { key: key.clone(), zone, rgb, charge: a.charge, scan: a.scan.clone(), ms };
                if self.open.as_ref().is_some_and(|o| o.key == key) {
                    self.gen_place(placed, client, ctx);
                } else {
                    self.genfill.kept = Some(placed);
                    self.told.push((false, NOT_ON_PAGE.to_string()));
                }
            }
        }
    }

    /// The square on the page: over `_fondo`, one Ctrl+Z, and sent alone as a retouch (a layer of its own on the server).
    pub fn gen_place(&mut self, p: Placed, client: &Client, ctx: &egui::Context) {
        let told = self.gen_lay(&p, client, ctx);
        match told {
            Ok(()) => {
                self.ran.push((crate::tools::GEN_FILL, p.ms, String::new()));
                self.genfill.zone = None;
                self.genfill.error = None;
                self.told.push((false, charged_line(p.charge, &p.scan)));
            }
            Err(e) => self.genfill.error = Some(format!("No se pudo poner en la página: {e}")),
        }
    }

    fn gen_lay(&mut self, p: &Placed, client: &Client, ctx: &egui::Context) -> Result<(), String> {
        // (what's still unsent goes before, so the fill is its own layer: the wait is the timer's anyway)
        if self.retouched() {
            self.save_clean(client, ctx);
        }
        self.clean_ready()?;
        let fondo = self.top_id(FONDO).ok_or("la página no tiene limpieza")?;
        let page = self.open.as_ref().ok_or("sin página")?.page;
        let z = p.zone;
        let png = png_rgba(&feathered(&p.rgb, z.w, z.h), z.w, z.h)?;
        let q = json!({"layer": fondo, "png": base64::engine::general_purpose::STANDARD.encode(&png), "x": z.x, "y": z.y, "mode": "over"});
        self.cap.host.execute_with("layer.putPixels", q, ExecOptions::on(page)).map_err(|e| e.to_string())?;
        self.pixels_changed();
        self.gen_own = true;
        self.save_clean(client, ctx);
        Ok(())
    }
}

/// The answer's picture: exactly the square's size, or an error (never stretched here).
fn decode_answer(a: &Answer, side: u32) -> Result<Vec<u8>, String> {
    let bytes =
        base64::engine::general_purpose::STANDARD.decode(a.png.trim()).map_err(|_| "El servidor devolvió una imagen que no se pudo leer.".to_string())?;
    let img = image::load_from_memory(&bytes).map_err(|_| "El servidor devolvió una imagen que no se pudo leer.".to_string())?.to_rgb8();
    if img.width() != side || img.height() != side {
        return Err("El servidor devolvió una imagen de otro tamaño.".to_string());
    }
    Ok(img.into_raw())
}

/// A body the server's `{png, prompt}` is made of. Only for the tests.
/// A result ready to go on the page, for the tests: one colour.
#[cfg(test)]
pub(crate) fn placed_for_test(key: &str, zone: Zone, colour: [u8; 3]) -> Placed {
    Placed { key: key.into(), zone, rgb: colour.repeat((zone.w * zone.h) as usize), charge: 0.018, scan: "Mi Scan".into(), ms: 12000.0 }
}

#[cfg(test)]
fn body_of(png: &[u8], prompt: &str) -> serde_json::Value {
    json!({"png": base64::engine::general_purpose::STANDARD.encode(png), "prompt": prompt})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_generation_cut_by_the_server_says_what_it_may_have_cost() {
        let e = |status: u16, error: &str| crate::api::ApiError { status, error: error.into(), left: 0 };
        assert_eq!(lost_or(&e(0, "connection closed")), LOST);
        assert_eq!(lost_or(&e(502, "HTTP 502")), LOST);
        // (the server's own refusals are said as they come)
        let no = "Mi Scan no tiene saldo de Capikoma. Recarga desde las ganancias del scan en Capibara Traductor.";
        assert_eq!(lost_or(&e(402, no)), no);
        assert!(LOST.contains("se cobró") && LOST.ends_with("Prueba otra vez."));
    }

    const PAGE: (u32, u32) = (1000, 1400);

    #[test]
    fn a_drag_is_any_shape_and_stays_in_the_page() {
        assert_eq!(from_drag([100.0, 200.0], [300.0, 250.0], PAGE), Zone { x: 100, y: 200, w: 200, h: 50 }, "wide");
        assert_eq!(from_drag([100.0, 200.0], [90.0, 150.0], PAGE), Zone { x: 90, y: 150, w: 10, h: 50 }, "up and left, tall");
        assert_eq!(from_drag([900.0, 10.0], [1500.0, 900.0], PAGE), Zone { x: 900, y: 10, w: 100, h: 890 }, "stops at the page's edge");
        assert_eq!(from_drag([50.0, 50.0], [-500.0, -700.0], PAGE), Zone { x: 0, y: 0, w: 50, h: 50 }, "and toward the corner too");
        assert_eq!(from_drag([10.0, 10.0], [10.0, 10.0], PAGE), Zone { x: 10, y: 10, w: 1, h: 1 }, "a press has a shape");
    }

    #[test]
    fn a_move_keeps_its_size_and_the_page() {
        let z = Zone { x: 100, y: 100, w: 300, h: 80 };
        assert_eq!(moved(z, [50.4, -20.6], PAGE), Zone { x: 150, y: 79, ..z });
        assert_eq!(moved(z, [-999.0, -999.0], PAGE), Zone { x: 0, y: 0, ..z });
        assert_eq!(moved(z, [9999.0, 9999.0], PAGE), Zone { x: 700, y: 1320, ..z });
    }

    #[test]
    fn a_corner_resizes_it_about_the_opposite_one() {
        let z = Zone { x: 100, y: 100, w: 200, h: 100 };
        let r = |i: usize, at: [f64; 2]| resized(anchor_of(z, i), at, PAGE);
        assert_eq!(r(2, [500.0, 350.0]), Zone { x: 100, y: 100, w: 400, h: 250 }, "the bottom right pulled out");
        assert_eq!(r(0, [150.0, 170.0]), Zone { x: 150, y: 170, w: 150, h: 30 }, "the top left pulled in, the bottom right stays");
        assert_eq!(r(1, [250.0, 60.0]), Zone { x: 100, y: 60, w: 150, h: 140 }, "the top right, the bottom left stays");
        let inside = r(2, [3000.0, 3000.0]);
        assert_eq!((inside.x + inside.w, inside.y + inside.h), (1000, 1400), "kept inside the page");
        // (the opposite corner is fixed for the whole drag: crossing it flips the zone, it doesn't run away)
        let anchor = anchor_of(z, 0);
        assert_eq!(resized(anchor, [500.0, 600.0], PAGE), Zone { x: 300, y: 200, w: 200, h: 400 });
    }

    #[test]
    fn the_model_gets_the_square_around_the_zone() {
        // a small zone: the model's smallest square, centred on it
        let z = Zone { x: 400, y: 600, w: 100, h: 40 };
        let s = square_for(z, PAGE).unwrap();
        assert_eq!(s, Square { x: 322, y: 492, side: MIN_SIDE });
        // a long thin one: as big as its long side
        assert_eq!(square_for(Zone { x: 100, y: 700, w: 800, h: 60 }, PAGE), Some(Square { x: 100, y: 330, side: 800 }));
        // at the page's edge: pushed inside, still holding the zone
        let s = square_for(Zone { x: 0, y: 1380, w: 30, h: 20 }, PAGE).unwrap();
        assert_eq!(s, Square { x: 0, y: 1400 - MIN_SIDE, side: MIN_SIDE });
        // the whole width of the page: the square is the page's width
        assert_eq!(square_for(Zone { x: 0, y: 0, w: 1000, h: 300 }, PAGE).map(|s| s.side), Some(1000));
        // longer than the page's narrow side: no square holds it
        assert_eq!(square_for(Zone { x: 0, y: 0, w: 300, h: 1200 }, PAGE), None);
        for z in [Zone { x: 3, y: 5, w: 997, h: 20 }, Zone { x: 990, y: 0, w: 10, h: 1400 - 401 }, Zone { x: 500, y: 500, w: 9, h: 900 }] {
            if let Some(s) = square_for(z, PAGE) {
                assert!(s.x <= z.x && s.y <= z.y && s.x + s.side >= z.x + z.w && s.y + s.side >= z.y + z.h && s.x + s.side <= 1000 && s.y + s.side <= 1400, "{z:?} {s:?}");
            }
        }
    }

    #[test]
    fn a_zone_that_cant_go_says_why() {
        assert!(zone_problem(Zone { x: 0, y: 0, w: 40, h: 300 }, PAGE).is_none(), "any shape");
        assert_eq!(zone_problem(Zone { x: 0, y: 0, w: 4, h: 300 }, PAGE).unwrap(), "La selección es muy pequeña: mínimo 8 px por lado");
        assert_eq!(zone_problem(Zone { x: 0, y: 0, w: 40, h: 1200 }, PAGE).unwrap(), "La selección es muy grande: máximo 1000 px por lado");
        assert!(zone_problem(Zone { x: 0, y: 0, w: 40, h: 40 }, (200, 300)).unwrap().contains("página es muy pequeña"));
    }

    #[test]
    fn only_the_zone_is_cut_from_the_square() {
        let sq = Square { x: 10, y: 20, side: 4 };
        let rgb: Vec<u8> = (0..16u8).flat_map(|i| [i, i, i]).collect();
        // the zone at (11, 21), 2 by 3: rows 1 to 3, columns 1 and 2
        assert_eq!(cut(&rgb, sq, Zone { x: 11, y: 21, w: 2, h: 3 }), vec![5, 5, 5, 6, 6, 6, 9, 9, 9, 10, 10, 10, 13, 13, 13, 14, 14, 14]);
    }

    #[test]
    fn a_zone_over_screentone_is_warned_about() {
        let (w, h) = (96u32, 40u32);
        let tone: Vec<u8> = (0..w * h)
            .flat_map(|i| {
                let (x, y) = (i % w, i / w);
                let v = if (x % 4 < 2) == (y % 4 < 2) { 20 } else { 235 };
                [v, v, v]
            })
            .collect();
        assert!(pattern_share(&tone, w, h) > PATTERN_WARN);
        let paper = vec![250u8; (w * h * 3) as usize];
        assert_eq!(pattern_share(&paper, w, h), 0.0);
        assert!(pattern_said(0.43).contains("43 %") && pattern_said(0.43).contains("Generar igual"));
    }

    #[test]
    fn the_feather_is_inside_the_zone() {
        let (w, h) = (64, 40);
        let f = feather_px(w.min(h));
        assert_eq!(f, 3);
        assert_eq!(feather_px(4096), 8, "a few px, however big");
        assert_eq!(feather_px(512), 8);
        assert_eq!(feather_px(32), 3);
        let rgba = feathered(&[50u8].repeat((w * h * 3) as usize), w, h);
        let a = |x: u32, y: u32| rgba[(y as usize * w as usize + x as usize) * 4 + 3];
        assert_eq!(rgba.len(), (w * h * 4) as usize);
        // (the middle is the model's, the edge fades, the corner most)
        assert_eq!(a(32, 20), 255);
        assert!(a(0, 20) < 80 && a(0, 20) > 0, "the outer ring is faint, not gone");
        assert!(a(1, 20) > a(0, 20) && a(2, 20) > a(1, 20));
        assert_eq!(a(f, 20), 255);
        assert_eq!(a(63, 20), a(0, 20), "all sides alike");
        assert_eq!(a(32, 39), a(0, 20));
        assert_eq!(a(0, 0), a(0, 20), "the nearest edge decides");
    }

    #[test]
    fn a_crop_is_flattened_on_white() {
        assert_eq!(flat_rgb(&[10, 20, 30, 255, 0, 0, 0, 0, 200, 200, 200, 128]), vec![10, 20, 30, 255, 255, 255, 227, 227, 227]);
    }

    #[test]
    fn the_estimate_is_the_smallest_size_at_or_above_it() {
        let info =
            Info { configured: true, sides: vec![Side { side: 768, charge: 0.018 }, Side { side: 1024, charge: 0.018 }, Side { side: 2048, charge: 0.036 }] };
        assert_eq!(estimate(&info, 200), Some(0.018));
        assert_eq!(estimate(&info, 1025), Some(0.036));
        assert_eq!(estimate(&info, 2049), None);
    }

    #[test]
    fn the_answer_must_be_the_square_exact_size() {
        let img = image::RgbImage::from_raw(4, 4, vec![9u8; 48]).unwrap();
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        let a = Answer { png: base64::engine::general_purpose::STANDARD.encode(out.get_ref()), charge: 0.018, scan: "Mi Scan".into() };
        assert_eq!(decode_answer(&a, 4).unwrap().len(), 48);
        assert!(decode_answer(&a, 5).unwrap_err().contains("otro tamaño"));
        assert!(decode_answer(&Answer { png: "!!".into(), ..a.clone() }, 4).is_err());
    }

    #[test]
    fn the_toast_says_what_was_charged_and_to_whom() {
        assert_eq!(charged_line(0.018, "Mi Scan"), "Relleno generativo listo. Se cobró US$0.02 del saldo de Capikoma de Mi Scan.");
        assert_eq!(charged_line(0.0, ""), "Relleno generativo listo");
    }

    #[test]
    fn the_request_carries_the_prompt_and_the_png() {
        let v = body_of(b"PNG", "un gato");
        assert_eq!(v["prompt"], "un gato");
        assert_eq!(base64::engine::general_purpose::STANDARD.decode(v["png"].as_str().unwrap()).unwrap(), b"PNG");
    }
}
