//! The panes that aren't the active one: the same documents as Capishot's live canvas (`Host::snapshot` rendered off
//! the frame, each view's own layers, so the open documents never change for it) drawn at the live canvas's camera.
//! Each pane keeps the whole page at about the screen's size, and, zoomed past that, what shows at full sharpness; a
//! change of the document asks for them again, one at a time per pane.

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender, channel};

use capishot_host::DocumentId;
use capishot_host::render::{RenderOptions, Snapshot};
use capishot_host::view::CameraChange;
use eframe::egui::{self, Color32, Pos2, Rect, Vec2, pos2};
use web_time::{Duration, Instant};

use crate::editor::{BASE, Doc, Editor, Kit, Top, doc_of};

/// How often one pane is drawn again while its document changes.
const EVERY: Duration = Duration::from_millis(220);
/// How long the camera rests before the sharp part is asked for.
const REST: Duration = Duration::from_millis(120);
/// How much around what shows the sharp part takes, so a small pan finds it there.
const MARGIN: f32 = 0.25;

/// A picture of a pane: its texture and the document's rect it shows (`[x, y, w, h]`, document pixels).
struct Shot {
    tex: egui::TextureHandle,
    rect: [i32; 4],
    scale: f32,
    rev: u64,
}

#[derive(Default)]
struct Pane {
    whole: Option<Shot>,
    sharp: Option<Shot>,
    busy: [bool; 2],
    asked: [Option<Instant>; 2],
}

/// A picture done, off the frame.
struct Done {
    doc: DocumentId,
    view: String,
    sharp: bool,
    rev: u64,
    scale: f32,
    out: Result<(egui::ColorImage, [i32; 4]), String>,
}

/// What the panes hold.
pub struct PaneShots {
    panes: HashMap<String, Pane>,
    doc: Option<DocumentId>,
    /// The base picture's changes: the Upscale's pane is drawn again only for these.
    base_rev: u64,
    base_id: Option<u64>,
    camera: Option<(f32, f32, Instant)>,
    tx: Sender<Done>,
    rx: Receiver<Done>,
    /// The last renders' times (ms), newest last: measured by the tests.
    pub times: Vec<f64>,
    times_tx: Sender<f64>,
    times_rx: Receiver<f64>,
}

impl Default for PaneShots {
    fn default() -> Self {
        let (tx, rx) = channel();
        let (times_tx, times_rx) = channel();
        PaneShots { panes: HashMap::new(), doc: None, base_rev: 0, base_id: None, camera: None, tx, rx, times: vec![], times_tx, times_rx }
    }
}

impl PaneShots {
    /// No page: nothing to hold.
    pub fn clear(&mut self) {
        self.panes.clear();
        self.doc = None;
    }
}

/// A render off the frame: on its own thread on the desktop, in place in the browser.
#[cfg(not(target_arch = "wasm32"))]
pub fn run(f: impl FnOnce() + Send + 'static) {
    std::thread::spawn(f);
}

#[cfg(target_arch = "wasm32")]
pub fn run(f: impl FnOnce() + Send + 'static) {
    f();
}

/// A texture's quad, its corners clockwise from the top-left on screen.
fn quad(p: &egui::Painter, tex: egui::TextureId, c: [Pos2; 4]) {
    let mut m = egui::Mesh::with_texture(tex);
    let uv = [pos2(0.0, 0.0), pos2(1.0, 0.0), pos2(1.0, 1.0), pos2(0.0, 1.0)];
    for (pos, uv) in c.into_iter().zip(uv) {
        m.vertices.push(egui::epaint::Vertex { pos, uv, color: Color32::WHITE });
    }
    m.indices = vec![0, 1, 2, 0, 2, 3];
    p.add(egui::Shape::mesh(m));
}

/// The live canvas's camera as it was this frame, for drawing over the panes while the editor is borrowed otherwise.
#[derive(Clone, Copy)]
pub struct PaneMap(Option<capishot_host::view::CanvasTransform>);

impl PaneMap {
    /// As [`Editor::pane_point`].
    pub fn pane_point(&self, rect: Rect, size: [u32; 2], p: [f64; 2]) -> Option<Pos2> {
        let t = self.0.as_ref()?;
        let live = t.document_size();
        let at = t.to_screen([p[0] * live[0] as f64 / size[0] as f64, p[1] * live[1] as f64 / size[1] as f64]);
        Some(at + (rect.center() - t.canvas_rect().center()))
    }

    /// As [`Editor::frac_in_pane`].
    pub fn frac_in_pane(&self, rect: Rect, at: Pos2) -> Option<[f64; 2]> {
        let t = self.0.as_ref()?;
        let live = t.document_size();
        let p = t.to_doc(t.canvas_rect().center() + (at - rect.center()));
        Some([p[0] / f64::from(live[0]).max(1.0), p[1] / f64::from(live[1]).max(1.0)])
    }
}

impl Editor {
    pub fn clone_view(&self) -> PaneMap {
        PaneMap(self.xform)
    }

    /// The document that shows view `view`, and its size.
    pub(crate) fn pane_doc(&self, view: &str) -> Option<(DocumentId, [u32; 2])> {
        let o = self.open.as_ref()?;
        let d = if doc_of(view) == Doc::Raw { o.raw } else { o.page };
        let st = self.cap.host.session().documents().iter().find(|st| DocumentId::from(st.doc.id) == d)?;
        Some((d, [st.doc.size.width, st.doc.size.height]))
    }

    /// The screen position in pane `rect`, showing document `size`, of its point `p`: where the live canvas has that
    /// point, moved to this pane. (The raw is smaller than the page: the same place on screen all the same.)
    pub fn pane_point(&self, rect: Rect, size: [u32; 2], p: [f64; 2]) -> Option<Pos2> {
        self.clone_view().pane_point(rect, size, p)
    }

    /// The live document's point under screen position `at` of pane `rect`, and the same position in the live canvas's
    /// terms: points from its centre.
    fn point_in_pane(&self, rect: Rect, at: Pos2) -> Option<([f64; 2], Vec2)> {
        let t = self.xform.as_ref()?;
        let c = t.canvas_rect().center();
        let off = at - rect.center();
        Some((t.to_doc(c + off), off))
    }

    /// Zoom by `factor` about the point under `at` in pane `rect` (a wheel over a pane that isn't the live one).
    pub fn zoom_in_pane(&mut self, rect: Rect, at: Pos2, factor: f32, ppp: f32) {
        let (Some(d), Some((p, off))) = (self.shown(), self.point_in_pane(rect, at)) else { return };
        let Some(c) = self.cap.view.camera(d) else { return };
        let zoom = (c.zoom * factor).clamp(0.01, 32.0);
        let center = crate::panes::center_keeping(p, off, zoom, c.rotation, ppp);
        self.cap.view.set_camera(d, CameraChange::Set { zoom: Some(zoom), center: Some(center), rotation: None });
    }

    /// Pan by `delta` (points; a drag on a pane that isn't the live one).
    pub fn pan_panes(&mut self, delta: Vec2, ppp: f32) {
        let Some(d) = self.shown() else { return };
        let Some(c) = self.cap.view.camera(d) else { return };
        let v = crate::panes::unrotated(delta, c.rotation) * (ppp / c.zoom);
        self.cap.view.set_camera(d, CameraChange::Set { zoom: None, center: Some([c.center[0] - v.x, c.center[1] - v.y]), rotation: None });
    }

    /// The page document's point under `at` in pane `rect`, when the page document is the live one.
    pub fn page_point_in_pane(&self, rect: Rect, at: Pos2) -> Option<[f64; 2]> {
        self.point_in_pane(rect, at).map(|(p, _)| p)
    }

    /// The screen position in pane `rect` of the page's share `f`.
    pub fn frac_point(&self, rect: Rect, f: [f64; 2]) -> Option<Pos2> {
        let t = self.xform.as_ref()?;
        let live = t.document_size();
        let at = t.to_screen([f[0] * f64::from(live[0]), f[1] * f64::from(live[1])]);
        Some(at + (rect.center() - t.canvas_rect().center()))
    }

    /// The fractions of the page under screen position `at` of pane `rect`.
    pub fn frac_in_pane(&self, rect: Rect, at: Pos2) -> Option<[f64; 2]> {
        self.clone_view().frac_in_pane(rect, at)
    }

    /// The panes' pictures brought up to date (the documents changed, the camera moved), what's done taken in.
    /// `panes`: every pane on screen; `live`: the active one's view. The live pane has a picture too, so that
    /// another pane taking the canvas leaves it nothing blank; it isn't drawn again while it's live.
    pub fn panes_tick(&mut self, ctx: &egui::Context, panes: &[(String, Rect)], live: &str) {
        let Some(page) = self.open.as_ref().map(|o| o.page) else { return };
        if self.shots.doc != Some(page) {
            self.shots.panes.clear();
            self.shots.doc = Some(page);
            self.shots.base_id = None;
            self.shots.camera = None;
        }
        while let Ok(d) = self.shots.rx.try_recv() {
            if Some(d.doc) != Some(page) && self.open.as_ref().is_none_or(|o| o.raw != d.doc) {
                continue;
            }
            let p = self.shots.panes.entry(d.view.clone()).or_default();
            p.busy[d.sharp as usize] = false;
            match d.out {
                Ok((img, rect)) => {
                    // (past full size the pixels show, as in Capishot's canvas)
                    let opts = if d.scale >= 1.0 { egui::TextureOptions::NEAREST } else { egui::TextureOptions::LINEAR };
                    let tex = ctx.load_texture(format!("pane-{}-{}", d.view, d.sharp), img, opts);
                    let shot = Shot { tex, rect, scale: d.scale, rev: d.rev };
                    if d.sharp {
                        p.sharp = Some(shot);
                    } else {
                        p.whole = Some(shot);
                    }
                }
                Err(e) => log::warn!("pane {}: {e}", d.view),
            }
        }
        while let Ok(t) = self.shots.times_rx.try_recv() {
            self.shots.times.push(t);
        }
        let now = Instant::now();
        let ppp = ctx.pixels_per_point();
        if let Some(t) = &self.xform {
            let (z, c) = (t.zoom(), t.to_screen([0.0, 0.0]).x);
            if self.shots.camera.is_none_or(|(a, b, _)| a != z || b != c) {
                self.shots.camera = Some((z, c, now));
            }
        }
        let rested = self.shots.camera.is_some_and(|(_, _, t)| now.duration_since(t) >= REST);
        // (the languages in the other panes drawn ahead by Capishot, once the page is on screen: a click on one of them shows
        // it in one frame, where it redrew the whole page; Capishot keeps up to four and lets them go when memory is short)
        if let Some(o) = self.open.as_mut().filter(|o| o.ready.is_some()) {
            for (view, _) in panes.iter().filter(|(v, _)| v != live && doc_of(v) == Doc::Page && o.views.contains(v)) {
                if o.views_ready.insert(view.clone()) {
                    let token = self.cap.view.prewarm_view(o.page, view);
                    o.views_asked.insert(token, view.clone());
                }
            }
        }
        for (view, rect) in panes {
            let Some((doc, size)) = self.pane_doc(view) else { continue };
            let picture = view == "raw" || view == "up";
            let rev = if picture { self.shots_base_rev(view) } else { self.pane_rev(doc) };
            let is_live = view == live;
            let p = self.shots.panes.entry(view.clone()).or_default();
            // ---- the whole page, about as big as the pane is on screen
            let long = size[0].max(size[1]) as f32;
            let side = ((rect.width().max(rect.height()) * ppp * 1.5 / 256.0).ceil() * 256.0).clamp(512.0, 2048.0).min(long);
            let scale = side / long;
            let old_whole = p.whole.as_ref().map(|s| (s.rev, s.scale));
            let wants = match old_whole {
                None => true,
                Some((r, s)) => !is_live && (r != rev || s + 1e-3 < scale),
            };
            let due = p.asked[0].is_none_or(|t| now.duration_since(t) >= EVERY);
            let ask_whole = wants && !p.busy[0] && due;
            // ---- the part on screen, zoomed past that
            let mut ask_sharp = None;
            if is_live {
                p.sharp = None;
            } else if let Some(t) = &self.xform {
                let live_size = t.document_size();
                let zoom = t.zoom() * ppp * live_size[0] as f32 / size[0] as f32;
                let whole_scale = old_whole.map_or(scale, |(_, s)| s);
                if zoom <= whole_scale * 1.15 {
                    p.sharp = None;
                } else if !p.busy[1] && rested && p.asked[1].is_none_or(|t| now.duration_since(t) >= EVERY) {
                    let c = t.canvas_rect().center();
                    let r = [rect.left_top(), rect.right_top(), rect.right_bottom(), rect.left_bottom()].map(|q| t.to_doc(c + (q - rect.center())));
                    let k = size[0] as f64 / live_size[0] as f64;
                    let (x0, x1) = (r.iter().map(|q| q[0] * k).fold(f64::MAX, f64::min), r.iter().map(|q| q[0] * k).fold(f64::MIN, f64::max));
                    let (y0, y1) = (r.iter().map(|q| q[1] * k).fold(f64::MAX, f64::min), r.iter().map(|q| q[1] * k).fold(f64::MIN, f64::max));
                    let (mx, my) = ((x1 - x0) * MARGIN as f64, (y1 - y0) * MARGIN as f64);
                    let clip = |v: f64, max: u32| v.clamp(0.0, max as f64);
                    let (a0, a1) = (clip(x0 - mx, size[0]).floor() as i32, clip(x1 + mx, size[0]).ceil() as i32);
                    let (b0, b1) = (clip(y0 - my, size[1]).floor() as i32, clip(y1 + my, size[1]).ceil() as i32);
                    let want_scale = zoom.min(1.0);
                    let inside = p.sharp.as_ref().is_some_and(|s| {
                        s.rev == rev
                            && (s.scale - want_scale).abs() < want_scale * 0.1
                            && s.rect[0] as f64 <= x0.max(0.0)
                            && s.rect[1] as f64 <= y0.max(0.0)
                            && (s.rect[0] + s.rect[2]) as f64 >= x1.min(size[0] as f64)
                            && (s.rect[1] + s.rect[3]) as f64 >= y1.min(size[1] as f64)
                    });
                    if !inside && a1 > a0 && b1 > b0 {
                        ask_sharp = Some(([a0, b0, a1 - a0, b1 - b0], want_scale));
                    }
                }
            }
            if !ask_whole && ask_sharp.is_none() {
                continue;
            }
            let Ok(snap) = self.cap.host.snapshot(doc) else { continue };
            let layers = if doc == page { self.pane_layers(view) } else { None };
            let p = self.shots.panes.entry(view.clone()).or_default();
            if ask_whole {
                p.busy[0] = true;
                p.asked[0] = Some(now);
                let opts = RenderOptions { max_side: Some(side as u32), layers: layers.clone(), ..RenderOptions::default() };
                render(snap.clone(), opts, doc, view.clone(), false, rev, self.shots.tx.clone(), self.shots.times_tx.clone(), ctx.clone());
            }
            if let Some((r, s)) = ask_sharp {
                p.busy[1] = true;
                p.asked[1] = Some(now);
                let opts = RenderOptions { rect: Some(r), scale: Some(s as f64), layers, ..RenderOptions::default() };
                render(snap, opts, doc, view.clone(), true, rev, self.shots.tx.clone(), self.shots.times_tx.clone(), ctx.clone());
            }
        }
    }

    fn shots_base_rev(&self, view: &str) -> u64 {
        // (the raw never changes in the app; the Upscale's picture only when a new base goes in)
        if view == "raw" { 0 } else { self.shots.base_rev }
    }

    /// What a document's pixels have been through.
    fn pane_rev(&self, doc: DocumentId) -> u64 {
        self.cap.host.session().documents().iter().find(|st| DocumentId::from(st.doc.id) == doc).map_or(0, |st| st.revision.wrapping_sub(st.view_revision))
    }

    /// The page document's layers that view `view` draws.
    pub(crate) fn pane_layers(&self, view: &str) -> Option<Vec<capishot_host::LayerId>> {
        let o = self.open.as_ref()?;
        // (its top layers alone: Capishot's inspect writes every layer and text of the page, tens of ms with three
        // languages, and this runs each time a pane is drawn again)
        let tops = self
            .cap
            .host
            .top_layers(o.page)
            .ok()?
            .into_iter()
            .rev()
            .map(|l| Top { id: l.id.0, name: l.name, group: l.kind == "group", visible: l.visible, children: l.children })
            .collect();
        let p = Kit { width: 0, height: 0, tops }.view_params(view);
        Some(p["visible"].as_array()?.iter().filter_map(|v| v.as_u64()).map(capishot_host::LayerId).collect())
    }

    /// Notes a change of `layer`'s pixels in the page document: the base's concern the Upscale's pane.
    pub(crate) fn pane_pixels(&mut self, layer: u64) {
        if self.shots.base_id.is_none() {
            self.shots.base_id = self.top_id(BASE);
        }
        if self.shots.base_id == Some(layer) {
            self.shots.base_rev += 1;
        }
    }

    /// Draws the pane of view `view` in `rect` at the live canvas's camera. -> it had a picture to draw.
    pub fn draw_pane(&self, ui: &egui::Ui, view: &str, rect: Rect) -> bool {
        let Some((_, size)) = self.pane_doc(view) else { return false };
        let Some(pane) = self.shots.panes.get(view) else { return false };
        let painter = ui.painter_at(rect);
        let mut drew = false;
        for s in [&pane.whole, &pane.sharp].into_iter().flatten() {
            let [x, y, w, h] = s.rect.map(f64::from);
            let c = [[x, y], [x + w, y], [x + w, y + h], [x, y + h]].map(|p| self.pane_point(rect, size, p));
            if let [Some(a), Some(b), Some(c), Some(d)] = c {
                quad(&painter, s.tex.id(), [a, b, c, d]);
                drew = true;
            }
        }
        drew
    }

    /// The quad a stand-in picture of the whole page takes in `rect` (the server's, until the pane has its own).
    pub fn pane_page_quad(&self, view: &str, rect: Rect) -> Option<[Pos2; 4]> {
        let (_, size) = self.pane_doc(view)?;
        let (w, h) = (size[0] as f64, size[1] as f64);
        let c = [[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]].map(|p| self.pane_point(rect, size, p));
        Some([c[0]?, c[1]?, c[2]?, c[3]?])
    }
}

/// Draws a texture over a quad in `rect`.
pub fn draw_quad(ui: &egui::Ui, rect: Rect, tex: egui::TextureId, c: [Pos2; 4]) {
    quad(&ui.painter_at(rect), tex, c);
}

#[allow(clippy::too_many_arguments)]
fn render(snap: Snapshot, opts: RenderOptions, doc: DocumentId, view: String, sharp: bool, rev: u64, tx: Sender<Done>, times: Sender<f64>, ctx: egui::Context) {
    run(move || {
        let t = Instant::now();
        let out = snap
            .render(&opts)
            .map_err(|e| e.to_string())
            .map(|r| (egui::ColorImage::from_rgba_unmultiplied([r.width as usize, r.height as usize], &r.pixels), r.rect));
        let _ = times.send(t.elapsed().as_secs_f64() * 1000.0);
        let scale = opts.scale.map_or(0.0, |s| s as f32);
        let scale = out.as_ref().map_or(scale, |(img, r)| img.size[0] as f32 / r[2].max(1) as f32);
        let _ = tx.send(Done { doc, view, sharp, rev, scale, out });
        ctx.request_repaint();
    });
}
