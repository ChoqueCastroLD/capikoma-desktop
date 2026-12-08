//! The page's real documents in Capishot's editor, in the app's own process through its host crate (`capishot-host`
//! at c9d7c6c3d: `CapishotEditor { host, view }`, one `ui_in_rect` a frame): the page as the web's one-document mode
//! makes it (capi-stage.js), drawn by Capishot's canvas with its own zoom, pan and rulers, or in Capishot's whole
//! interface (Capishot completo) on the same documents.
//!
//! - `raw`: the raw picture, a document of its own.
//! - `page`: the page's kit (api/kit: the page PSD without its pixels, every `lang_*` group with its real type layers
//!   and an empty `clean` group) over the clean view (`_fondo`, locked) and the base picture (`_base`, locked: the
//!   upscale, or the raw stretched to the page's size).
//!
//! Each view of the page (Upscale, Limpia, each language) is a named view of the page document (Capishot's
//! `document.views`, layer comps: no history step, no text laid out again), so a step change is one `views.apply`
//! and, between the raw and the page, one `Host::show`, in the same frame.
//!
//! The pictures are downloaded and decoded off the frame (a worker thread on the desktop; in the browser, in the task
//! that downloaded them) and go in as raw pixels (`open_rgba`, `add_rgba`); the kit opens hidden from its bytes.
//! What the person does to the page's texts in the canvas (moved, retyped, restyled, pasted from the guion) goes to
//! the server as live ops, read from the editor's events.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};

use capishot_host::render::{RenderOptions, Snapshot};
use capishot_host::view::{
    CameraChange, CanvasTransform, CapishotEditor, DocumentCamera, FileDialog, FileRequest, FullTheme, KeyRouting, Keys, Mode, MoveTarget, RenderState,
    Shortcut, ViewEvent, WindowRequest,
};
use capishot_host::{AddRgba, DocumentId, Event, ExecOptions, History, Host, InspectOptions, JobEnd, LayerId, OpenOptions, PutRgba, RgbaImage};
use eframe::egui;
use serde_json::{Value, json};
use web_time::{Duration, Instant};

use crate::api::Client;
use crate::platform;

/// The clean view's layer, under the groups.
pub const FONDO: &str = "_fondo";
/// The base picture, at the bottom.
pub const BASE: &str = "_base";
/// A new picture of the clean view that is the page plus the person's retouches kept on this PC (`Editor::lay_kept`).
const FONDO_KEPT: &str = "_fondo_kept";

/// How long a retouch taken by the server is waited for in a stamp.
/// How often a text being dragged on the canvas is looked at for its live op.
const LOOK_WHILE_DRAGGING: Duration = Duration::from_millis(100);
const SENT_FOR: std::time::Duration = std::time::Duration::from_secs(90);

/// Which of the page's two documents shows view `view`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Doc {
    Raw,
    Page,
}

pub fn doc_of(view: &str) -> Doc {
    if view == "raw" { Doc::Raw } else { Doc::Page }
}

/// Capishot's Result for a clean: on the layer that's being worked on.
const CLEAN_ON_THE_LAYER: &str = "current";

/// Whether the page document's top-level layer `name` shows in view `view` (capi-diff.js pageLayerShown): the base
/// always (under everything), alone in the upscale's view; the clean view under the texts; only the view's own
/// language group; the `clean` group's retouches are already in the clean view. Any other layer keeps `visible`.
pub fn layer_shown(name: &str, view: &str, visible: bool) -> bool {
    if name == BASE {
        return true;
    }
    if view == "up" {
        return false;
    }
    if name == FONDO {
        return true;
    }
    if name == "clean" {
        return false;
    }
    if let Some(l) = name.strip_prefix("lang_") {
        return l == view;
    }
    visible
}

/// How many of the page's items wait for Manga LaMa (a fragment with no item, one each).
pub fn waiting_count(redraw: &[Value]) -> usize {
    let items: HashSet<u64> = redraw.iter().filter_map(|e| e["n"].as_u64()).collect();
    items.len() + redraw.iter().filter(|e| e["n"].as_u64().is_none()).count()
}

/// Where the page's cleans wait for Manga LaMa (its `redraw` entries' boxes, PSD px x, y, w, h), one box per item: the
/// language views show their texts there with a quiet "Esperando limpieza" over them, the raw's letters still under them.
pub fn waiting_spots(redraw: &[Value]) -> Vec<[f64; 4]> {
    let mut by_item: Vec<(Option<u64>, [f64; 4])> = vec![];
    for e in redraw {
        let Some(b) = e["box"].as_array().filter(|b| b.len() == 4).map(|b| [0, 1, 2, 3].map(|i| b[i].as_f64().unwrap_or(0.0))) else { continue };
        if b[2] <= 0.0 || b[3] <= 0.0 {
            continue;
        }
        let n = e["n"].as_u64();
        match by_item.iter_mut().find(|(m, _)| n.is_some() && *m == n) {
            Some((_, a)) => {
                let (x1, y1) = ((a[0] + a[2]).max(b[0] + b[2]), (a[1] + a[3]).max(b[1] + b[3]));
                a[0] = a[0].min(b[0]);
                a[1] = a[1].min(b[1]);
                a[2] = x1 - a[0];
                a[3] = y1 - a[1];
            }
            None => by_item.push((n, b)),
        }
    }
    by_item.into_iter().map(|(_, b)| b).collect()
}

/// A document's size, in its pixels.
fn doc_size(h: &Host, d: DocumentId) -> Option<[u32; 2]> {
    h.session().documents().iter().find(|st| DocumentId::from(st.doc.id) == d).map(|st| [st.doc.size.width, st.doc.size.height])
}

/// A top-level layer of a document, as `document.inspect` gives it.
#[derive(Clone, Debug, PartialEq)]
pub struct Top {
    pub id: u64,
    pub name: String,
    pub group: bool,
    pub visible: bool,
    /// Layers inside (a group's).
    pub children: usize,
}

/// The kit as the engine reads it: its size and its top-level layers (top first).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Kit {
    pub width: u32,
    pub height: u32,
    pub tops: Vec<Top>,
}

impl Kit {
    pub fn parse(inspect: &Value) -> Kit {
        let tops = inspect["layers"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|l| {
                        Some(Top {
                            id: l["id"].as_u64()?,
                            name: l["name"].as_str().unwrap_or_default().to_string(),
                            group: l["kind"] == "Group",
                            visible: l["visible"].as_bool().unwrap_or(true),
                            children: l["children"].as_array().map_or(0, Vec::len),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        Kit { width: inspect["width"].as_u64().unwrap_or(0) as u32, height: inspect["height"].as_u64().unwrap_or(0) as u32, tops }
    }

    /// The languages the kit has a group for.
    pub fn langs(&self) -> Vec<String> {
        self.tops.iter().filter(|t| t.group).filter_map(|t| t.name.strip_prefix("lang_").map(str::to_string)).collect()
    }

    /// `document.views.define`'s layers for view `view`: the top-level layers shown and hidden in it.
    pub fn view_params(&self, view: &str) -> Value {
        let (shown, hidden): (Vec<&Top>, Vec<&Top>) = self.tops.iter().partition(|t| layer_shown(&t.name, view, t.visible));
        json!({"visible": shown.iter().map(|t| t.id).collect::<Vec<_>>(), "hidden": hidden.iter().map(|t| t.id).collect::<Vec<_>>()})
    }
}

/// A picture as raw straight RGBA rows.
pub struct Pic {
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
}

impl Pic {
    /// `bytes` decoded, stretched to `size` when given and different (the raw under an x2 page).
    pub fn decode(bytes: &[u8], size: Option<(u32, u32)>) -> Result<Pic, String> {
        let mut img = image::load_from_memory(bytes).map_err(err)?;
        if let Some((w, h)) = size.filter(|&(w, h)| (w, h) != (img.width(), img.height()) && w > 0 && h > 0) {
            img = img.resize_exact(w, h, image::imageops::FilterType::Triangle);
        }
        let img = img.to_rgba8();
        Ok(Pic { w: img.width(), h: img.height(), rgba: img.into_raw() })
    }

    pub fn img(&self) -> RgbaImage<'_> {
        RgbaImage { width: self.w, height: self.h, stride: self.w as usize * 4, data: &self.rgba }
    }
}

/// A PSD's canvas size from its header (`8BPS`, then the height and the width).
pub fn psd_size(b: &[u8]) -> Option<(u32, u32)> {
    if b.len() < 26 || &b[..4] != b"8BPS" {
        return None;
    }
    let be = |i: usize| u32::from_be_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
    Some((be(18), be(14)))
}

/// The page's pictures and kit as downloaded.
pub struct Parts {
    pub kit: Vec<u8>,
    pub raw: Vec<u8>,
    pub clean: Option<Vec<u8>>,
    pub up: Option<Vec<u8>>,
    /// How many of them there are, and how many needed no download.
    pub count: Count,
}

/// A page's parts and those that came from this PC, what its kit took.
#[derive(Clone, Copy, Debug, Default)]
pub struct Count {
    pub parts: u32,
    pub hits: u32,
    pub kit_ms: f64,
}

/// The page's parts ready for the editor: the kit's bytes, the pictures decoded at the page's size.
pub struct Decoded {
    /// The page's PSD, the kit as it came.
    pub kit: Vec<u8>,
    /// The page document made off the frame (the kit with its clean view and base in it) and the raw's, by a Capishot of
    /// the reading thread's own: the view's takes them in at once (`Host::open_snapshot`). None: made on the frame.
    pub page_doc: Option<Snapshot>,
    pub raw_doc: Option<Snapshot>,
    /// The clean view and the base are in the page document already.
    pub built: bool,
    pub raw: Pic,
    pub clean: Option<Pic>,
    pub base: Pic,
    pub ms: f64,
    pub count: Count,
}

/// The parts decoded (off the frame): the raw as it is, the clean view and the base (the upscale, else the raw) at the
/// kit's size.
pub fn decode(parts: &Parts) -> Result<Decoded, String> {
    let t = Instant::now();
    let size = psd_size(&parts.kit).ok_or("el PSD de la página no se puede leer")?;
    // (a page bigger than the memory free: said, never tried; a failed allocation ends the app with no word)
    let need = platform::page_needs_mb(size.0, size.1);
    if let Some(free) = platform::free_mb().filter(|&f| f < need) {
        return Err(format!(
            "No hay memoria libre para abrir esta página: necesita unos {} MB y quedan {} MB. Cierra otras apps o pestañas y vuelve a intentarlo.",
            need, free
        ));
    }
    let ((raw, clean), base) = together(
        || together(|| Pic::decode(&parts.raw, None), || parts.clean.as_deref().map(|b| Pic::decode(b, Some(size))).transpose()),
        || Pic::decode(parts.up.as_deref().unwrap_or(&parts.raw), Some(size)),
    );
    let (raw, clean, base) = (raw?, clean?, base?);
    // (the page's documents made here, off the frame, by a Capishot of this thread's own: on the frame the pictures
    // took about a second on a page of 2900 x 4000, the app frozen; the view's Capishot takes them in at once)
    let (page_doc, raw_doc) = match build_off_frame(&parts.kit, clean.as_ref().or(Some(&base)), &base, &raw) {
        Ok((p, r)) => (Some(p), Some(r)),
        Err(e) => {
            log::warn!("the page built off the frame: {e}");
            (None, None)
        }
    };
    let built = page_doc.is_some();
    Ok(Decoded { kit: parts.kit.clone(), page_doc, raw_doc, built, raw, clean, base, ms: ms(t), count: parts.count })
}

#[cfg(not(target_arch = "wasm32"))]
fn build_off_frame(kit: &[u8], clean: Option<&Pic>, base: &Pic, raw: &Pic) -> Result<(Snapshot, Snapshot), String> {
    let mut h = Host::new();
    let page = h.open(kit.to_vec(), OpenOptions { name: Some("page.psd".into()), hidden: true }).map_err(err)?.document;
    put_pictures(&mut h, page, clean, Some(base))?;
    let raw_id = h.open_rgba(&raw.img(), OpenOptions { name: Some("raw.png".into()), hidden: true }).map_err(err)?.document;
    Ok((h.snapshot(page).map_err(err)?, h.snapshot(raw_id).map_err(err)?))
}

#[cfg(target_arch = "wasm32")]
fn build_off_frame(_: &[u8], _: Option<&Pic>, _: &Pic, _: &Pic) -> Result<(Snapshot, Snapshot), String> {
    Err("no threads in the browser".into())
}

/// Two pieces of work at once on the desktop, one after the other in the browser.
#[cfg(not(target_arch = "wasm32"))]
fn together<A: Send, B: Send>(a: impl FnOnce() -> A + Send, b: impl FnOnce() -> B + Send) -> (A, B) {
    std::thread::scope(|s| {
        let other = s.spawn(b);
        let first = a();
        (first, other.join().expect("a picture's decode"))
    })
}

#[cfg(target_arch = "wasm32")]
fn together<A, B>(a: impl FnOnce() -> A, b: impl FnOnce() -> B) -> (A, B) {
    (a(), b())
}

/// A neighbour of the page open, read ahead: its turn takes no download, only the documents to make.
struct Ahead {
    urls: Urls,
    /// Decoded (or why not), and what its download took. None: on its way.
    read: Option<(Result<Decoded, String>, f64)>,
}

/// Where an open's time went (ms).
#[derive(Clone, Copy, Debug, Default)]
pub struct Timing {
    /// From the page asked for to its first picture on screen, and to the documents ready to take over.
    pub picture: Option<f64>,
    pub live: f64,
    /// The kit alone, and how many parts there were and came from this PC.
    pub kit: f64,
    pub parts: u32,
    pub hits: u32,
    /// The font files the page waited for.
    pub font_files: u32,
    pub download: f64,
    /// The fonts the page's texts use read (known, from the disk cache or downloaded), alongside the download.
    pub fonts: f64,
    /// The pictures decoded, off the frame.
    pub decode: f64,
    /// The documents made in the editor (the kit opened, the pictures put in, the views), on the frame.
    pub build: f64,
    /// From the page's documents asked to be shown to their first frame on screen and their first complete one
    /// (Capishot's DocumentReady).
    pub first_frame: Option<f64>,
    pub final_frame: Option<f64>,
}

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.0
}

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// The clean view, then the base, each at the bottom of page document `page`, locked (None: not put in, already there).
fn put_pictures(h: &mut Host, page: DocumentId, clean: Option<&Pic>, base: Option<&Pic>) -> Result<(), String> {
    let silent = ExecOptions::silent(page);
    let x = |h: &mut Host, id: &str, p: Value| h.execute_with(id, p, silent).map_err(|e| format!("{id}: {e}"));
    let kit = Kit::parse(&h.inspect(page, InspectOptions::default()).map_err(err)?);
    let mut bottom = kit.tops.last().map(|t| t.id);
    for (name, pic) in [(FONDO, clean), (BASE, base)] {
        let Some(pic) = pic else { continue };
        let id = h.add_rgba(page, &pic.img(), AddRgba { name: Some(name.into()), history: History::None, ..AddRgba::default() }).map_err(err)?.0;
        if let Some(b) = bottom {
            x(h, "layer.moveTo", json!({"layer": id, "target": b, "position": "below"}))?;
        }
        x(h, "layer.setProps", json!({"layer": id, "locked": true}))?;
        bottom = Some(id);
    }
    Ok(())
}

/// The page document `page` made from its kit: the clean view and the base picture under its groups, locked, its
/// named views (`up` with an upscale, `clean`, each language). None of it is a step of the person's.
pub fn make_page(h: &mut Host, page: DocumentId, clean: Option<&Pic>, base: Option<&Pic>, up: bool) -> Result<(Kit, Vec<String>), String> {
    put_pictures(h, page, clean, base)?;
    let kit = Kit::parse(&h.inspect(page, InspectOptions::default()).map_err(err)?);
    let mut views = vec![];
    if up {
        views.push("up".to_string());
    }
    views.push("clean".to_string());
    views.extend(kit.langs());
    for v in &views {
        h.define_view(page, v, kit.view_params(v)).map_err(|e| format!("views.define {v}: {e}"))?;
    }
    Ok((kit, views))
}

/// A type layer of a language group as the editor has it (the texts' ops are what changed between two of these).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snap {
    /// `lang_es/fragment_4_1`.
    pub path: String,
    pub text: String,
    pub font: String,
    pub size: f64,
    /// `[x, y, w, h]`.
    pub bounds: [f64; 4],
    /// Text space to document px `[a, b, c, d, e, f]`: its turn and scale, and where its origin is.
    pub transform: [f64; 6],
    /// A paragraph text's box in text space `[x, y, w, h]` (None: point text, or text in a path).
    pub shape: Option<[f64; 4]>,
    /// Its characters' and paragraphs' styles (textstyle.rs).
    pub runs: Vec<crate::textstyle::Run>,
    pub paras: Vec<crate::textstyle::Run>,
    /// Its outline.
    pub stroke: Option<crate::textstyle::Stroke>,
    /// Its fill when it isn't its runs' colour, and its shadow.
    pub gradient: Option<crate::textstyle::Gradient>,
    pub shadow: Option<crate::textstyle::Shadow>,
    /// Its second outline, glow, opacity and orientation.
    pub extra: crate::textstyle::Extra,
    /// Where its perspective takes it: the corners of its frame in the document (None: flat).
    pub quad: Option<[[f64; 2]; 4]>,
    /// Text in a shape: the shape's points in the document.
    pub area: Option<Vec<crate::textshape::Knot>>,
    /// Its perspective as the document keeps it (`quad` says where it's drawn; this, how: a replica reads the map).
    pub persp: Option<crate::replica::Persp>,
    /// Its raster mask (the opacity brush's), by the layer's pixel revision: None, it has none.
    pub mask: Option<u64>,
}

impl Snap {
    /// As the tags' rules read it.
    pub fn as_text(&self) -> crate::textstyle::Text<'_> {
        crate::textstyle::Text {
            text: &self.text,
            runs: &self.runs,
            paras: &self.paras,
            stroke: self.stroke.as_ref(),
            gradient: self.gradient.as_ref(),
            shadow: self.shadow.as_ref(),
            extra: &self.extra,
        }
    }

    /// Where its lines wrap.
    pub fn form(&self) -> crate::text_edit::TextForm {
        use crate::text_edit::TextForm;
        match &self.area {
            Some(k) => {
                let in_text: Option<Vec<crate::textshape::Knot>> = crate::textshape::to_text(self.transform).map(|f| k.iter().map(|x| x.map(&f)).collect());
                if in_text.is_some_and(|k| crate::textshape::is_ellipse(&k)) { TextForm::Ellipse } else { TextForm::Free }
            }
            None if self.shape.is_some() => TextForm::Box,
            None => TextForm::Point,
        }
    }

    /// Turned or scaled differently from `o` (the transform's linear part).
    fn turned_from(&self, o: &Snap) -> bool {
        (0..4).any(|i| (self.transform[i] - o.transform[i]).abs() > 1e-4)
    }

    /// Where text-space point (x, y) is in the document.
    pub fn at(&self, x: f64, y: f64) -> [f64; 2] {
        let [a, b, c, d, e, f] = self.transform;
        [a * x + c * y + e, b * x + d * y + f]
    }

    /// Its runs; a text known only by its font and size, those.
    fn char_runs(&self) -> Vec<crate::textstyle::Run> {
        if !self.runs.is_empty() {
            return self.runs.clone();
        }
        let mut keys = crate::textstyle::Keys::new();
        if !self.font.is_empty() {
            keys.insert("font".into(), json!(self.font));
        }
        if self.size > 0.0 {
            keys.insert("size".into(), json!(self.size));
        }
        vec![crate::textstyle::Run { start: 0, end: self.text.chars().count(), keys }]
    }

    /// Where its corners are for a perspective's op: its perspective's, or its bounds'.
    fn corners(&self) -> [[f64; 2]; 4] {
        self.quad.unwrap_or_else(|| crate::textstyle::box_quad(self.bounds))
    }

    /// What goes after its `create` op: what `create` doesn't say of its style.
    fn after_create(&self, ops: &mut Vec<Value>) {
        use crate::textstyle::{Run, char_changes, create_keys, para_changes};
        let n = self.text.chars().count();
        let (chars, paras) = create_keys(self.runs.first(), self.paras.first());
        let style = |data: Value, ops: &mut Vec<Value>| ops.push(json!({"layer": self.path, "kind": "style", "data": data}));
        for d in char_changes(&self.text, &[Run { start: 0, end: n, keys: chars }], &self.text, &self.runs) {
            style(d, ops);
        }
        for d in para_changes(&self.text, &[Run { start: 0, end: n, keys: paras }], &self.text, &self.paras) {
            style(d, ops);
        }
        let fx = crate::textstyle::FxChange::between((None, None, None), (self.stroke.as_ref(), self.gradient.as_ref(), self.shadow.as_ref()))
            .with_extra(&crate::textstyle::Extra::default(), &self.extra);
        if !fx.is_empty() {
            style(Value::Object(fx.op()), ops);
        }
    }
}

/// Box `[x, y, w, h]` cut to a page of `size` (None: nothing of it on the page).
pub fn clip_box([x, y, w, h]: [f64; 4], size: [f64; 2]) -> Option<[f64; 4]> {
    let (x0, y0) = (x.max(0.0), y.max(0.0));
    let (x1, y1) = ((x + w).min(size[0]), (y + h).min(size[1]));
    (x1 - x0 >= 1.0 && y1 - y0 >= 1.0).then_some([x0, y0, x1 - x0, y1 - y0])
}

pub const IDENTITY: [f64; 6] = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

/// The type layers of every `lang_*` group of a document.inspect tree (with `text_style`: their transform and shape),
/// by layer id.
pub fn text_layers(tree: &Value) -> HashMap<u64, Snap> {
    let mut out = HashMap::new();
    for g in tree.as_array().into_iter().flatten().filter(|g| g["kind"] == "Group" && g["name"].as_str().is_some_and(|n| n.starts_with("lang_"))) {
        let gname = g["name"].as_str().unwrap_or_default();
        for c in g["children"].as_array().into_iter().flatten().filter(|c| c["kind"] == "Type") {
            let Some(id) = c["id"].as_u64() else { continue };
            let b = |i: usize| c["bounds"][i].as_f64().unwrap_or(0.0);
            let st = &c["text"]["style"];
            let mut transform = IDENTITY;
            if let Some(m) = st["transform"].as_array().filter(|m| m.len() == 6) {
                for (i, v) in m.iter().enumerate() {
                    transform[i] = v.as_f64().unwrap_or(IDENTITY[i]);
                }
            }
            let bx = &st["shape"]["Box"];
            let shape = bx.is_object().then(|| ["x", "y", "width", "height"].map(|k| bx[k].as_f64().unwrap_or(0.0)));
            use crate::textstyle::{char_keys, gradient_of, para_keys, read_runs, shadow_of, stroke_of};
            out.insert(
                id,
                Snap {
                    path: format!("{gname}/{}", c["name"].as_str().unwrap_or_default()),
                    text: c["text"]["text"].as_str().unwrap_or_default().to_string(),
                    font: c["text"]["font"].as_str().unwrap_or_default().to_string(),
                    size: c["text"]["sizePt"].as_f64().unwrap_or(0.0),
                    bounds: [b(0), b(1), b(2), b(3)],
                    transform,
                    shape,
                    runs: read_runs(&st["runs"], char_keys),
                    paras: read_runs(&st["paragraphs"], para_keys),
                    stroke: stroke_of(c),
                    gradient: gradient_of(c),
                    shadow: shadow_of(c),
                    extra: crate::textstyle::Extra::of_layer(c),
                    quad: serde_json::from_value(st["perspective"]["quad"].clone()).ok(),
                    area: None,
                    persp: persp_of(&st["perspective"]),
                    mask: (c["hasMask"] == true).then(|| c["pixelRev"].as_u64().unwrap_or(0)),
                },
            );
        }
    }
    out
}

/// `text.style.perspective`'s map.
fn persp_of(p: &Value) -> Option<crate::replica::Persp> {
    crate::replica::Persp::of(serde_json::from_value(p["frame"].clone()).ok()?, serde_json::from_value(p["quad"].clone()).ok()?)
}

/// A document's texts now, whole (their transform and shape need the styles, their shape's points the document).
pub fn texts_on(h: &Host, page: DocumentId) -> HashMap<u64, Snap> {
    let tree = h.inspect(page, InspectOptions { text_style: true }).map(|i| i["layers"].clone()).unwrap_or_default();
    let mut out = text_layers(&tree);
    crate::text_edit::read_paths(h, page, &mut out);
    out
}

/// A transform as an op carries it: its turn and scale to 6 decimals, its place to 2.
fn transform_data(m: [f64; 6]) -> Value {
    let r = |v: f64, k: f64| (v * k).round() / k;
    json!([r(m[0], 1e6), r(m[1], 1e6), r(m[2], 1e6), r(m[3], 1e6), r(m[4], 100.0), r(m[5], 100.0)])
}

/// The live ops (docs/realtime.md §1) that take the server's page from the texts `before` to `now`: a new one
/// created where it is, one gone deleted, a rename, its words, its font and size, its paragraph box resized, turned
/// or scaled (its whole transform: absolute, so applying it twice is applying it once), moved (its origin, the words
/// laid out again don't move it; its transform beside `dx`, `dy`, the only thing a server before `transform` reads).
/// How many frames in a row a new text without a size is looked at again (then, at the next change).
const SEND_AGAIN: u16 = 120;

/// New texts without a size yet taken out of `now`. -> some were.
fn hold_unlaid(before: &HashMap<u64, Snap>, now: &mut HashMap<u64, Snap>) -> bool {
    let n = now.len();
    now.retain(|id, s| before.contains_key(id) || (s.bounds[2] > 0.0 && s.bounds[3] > 0.0));
    now.len() != n
}

/// Two contours the same in their text's own space: the text moved or turned, its shape didn't change.
fn same_in_text(a: &[crate::textshape::Knot], ma: [f64; 6], b: &[crate::textshape::Knot], mb: [f64; 6]) -> bool {
    let (Some(fa), Some(fb)) = (crate::textshape::to_text(ma), crate::textshape::to_text(mb)) else { return false };
    let near = |p: [f64; 2], q: [f64; 2]| (p[0] - q[0]).abs() < 0.5 && (p[1] - q[1]).abs() < 0.5;
    a.len() == b.len()
        && a.iter().zip(b).all(|(x, y)| near(fa(x.anchor), fb(y.anchor)) && near(fa(x.in_ctrl), fb(y.in_ctrl)) && near(fa(x.out_ctrl), fb(y.out_ctrl)))
}

pub fn text_ops(before: &HashMap<u64, Snap>, now: &HashMap<u64, Snap>) -> Vec<Value> {
    let r = |v: f64| v.round() as i64;
    let mut ops = vec![];
    let mut ids: Vec<&u64> = now.keys().collect();
    ids.sort();
    for id in ids {
        let n = &now[id];
        let Some(b) = before.get(id) else {
            let [x, y, w, h] = n.bounds;
            let mut data = json!({"type": "text", "text": n.text, "box": [r(x), r(y), r(w), r(h)], "align": "center"});
            if !n.font.is_empty() {
                data["font"] = json!(n.font);
            }
            if n.size > 0.0 {
                data["size"] = json!(n.size);
            }
            // (its colour, its alignment and the like: the server's copy is what comes back on reopening)
            let (chars, paras) = crate::textstyle::create_keys(n.runs.first(), n.paras.first());
            for (k, v) in chars.into_iter().chain(paras) {
                data[k] = v;
            }
            ops.push(json!({"layer": n.path, "kind": "create", "data": data}));
            n.after_create(&mut ops);
            // (what `create` said is a box round its letters, upright: its real form and frame go after, as any text's change)
            // (no shape: `point` says where, nothing to move after it)
            let at = if n.shape.is_none() && n.area.is_none() { [n.transform[4], n.transform[5]] } else { [r(x) as f64, r(y) as f64] };
            let made = Snap {
                shape: Some([0.0, 0.0, r(w) as f64, r(h) as f64]),
                transform: [1.0, 0.0, 0.0, 1.0, at[0], at[1]],
                area: None,
                quad: None,
                persp: None,
                ..n.clone()
            };
            let flat = Snap { quad: None, persp: None, ..n.clone() };
            let (was, is) = (HashMap::from([(*id, made)]), HashMap::from([(*id, flat)]));
            ops.extend(text_ops(&was, &is));
            // (its perspective on what it is flat: the `from` a copy maps from)
            if let (Some(q), Some(p)) = (n.quad, n.persp) {
                let [x0, y0, x1, y1] = p.frame;
                ops.push(json!({"layer": n.path, "kind": "props", "data": {"perspective": {"from": crate::textstyle::box_quad([x0, y0, x1 - x0, y1 - y0]), "quad": q}}}));
            }
            continue;
        };
        // (a layer taken to another group is a new one there)
        let (bg, bn) = b.path.split_once('/').unwrap_or(("", &b.path));
        let (ng, nn) = n.path.split_once('/').unwrap_or(("", &n.path));
        if bg != ng {
            ops.push(json!({"layer": b.path, "kind": "delete", "data": {}}));
            let mut fresh = HashMap::new();
            fresh.insert(*id, n.clone());
            ops.extend(text_ops(&HashMap::new(), &fresh));
            continue;
        }
        if bn != nn {
            ops.push(json!({"layer": b.path, "kind": "props", "data": {"name": nn}}));
        }
        if n.text != b.text {
            ops.push(json!({"layer": n.path, "kind": "text", "data": {"text": n.text}}));
        }
        // its style, each part that changed (a part selected with the type tool, the whole text from the panel)
        for data in crate::textstyle::char_changes(&b.text, &b.char_runs(), &n.text, &n.char_runs()) {
            ops.push(json!({"layer": n.path, "kind": "style", "data": data}));
        }
        for data in crate::textstyle::para_changes(&b.text, &b.paras, &n.text, &n.paras) {
            ops.push(json!({"layer": n.path, "kind": "style", "data": data}));
        }
        let fx = crate::textstyle::FxChange::between(
            (b.stroke.as_ref(), b.gradient.as_ref(), b.shadow.as_ref()),
            (n.stroke.as_ref(), n.gradient.as_ref(), n.shadow.as_ref()),
        )
        .with_extra(&b.extra, &n.extra);
        if !fx.is_empty() {
            ops.push(json!({"layer": n.path, "kind": "style", "data": fx.op()}));
        }
        // its perspective: from where its corners were to where they are, taken by the same map on any copy at that state
        if n.quad != b.quad {
            let mut said = json!({"from": b.corners(), "quad": n.corners()});
            if n.quad.is_none() {
                said["flat"] = json!(true);
            }
            ops.push(json!({"layer": n.path, "kind": "props", "data": {"perspective": said}}));
        }
        // its shape, a box again, or no shape: what's said after its frame says where its frame is
        let back_in_a_box = b.area.is_some() && n.area.is_none();
        if back_in_a_box && let Some([x, y, w, h]) = n.shape {
            let [ox, oy] = n.at(x, y);
            ops.push(json!({"layer": n.path, "kind": "props", "data": {"box": [r(ox), r(oy), r(w.max(1.0)), r(h.max(1.0))]}}));
        }
        if (b.area.is_some() || b.shape.is_some()) && n.area.is_none() && n.shape.is_none() {
            ops.push(json!({"layer": n.path, "kind": "props", "data": {"point": [n.transform[4], n.transform[5]]}}));
        }
        // its paragraph box resized (type.edit box: the box at the text's origin, where the box's corner is now), or a box new
        let resized = match (b.shape, n.shape) {
            (Some([_, _, bw, bh]), Some([x, y, w, h])) if (w - bw).abs() > 0.5 || (h - bh).abs() > 0.5 => Some([x, y, w, h]),
            (None, Some(s)) if b.area.is_none() => Some(s),
            _ => None,
        }
        .map(|[x, y, w, h]| {
            let [ox, oy] = n.at(x, y);
            ops.push(json!({"layer": n.path, "kind": "props", "data": {"box": [r(ox), r(oy), r(w.max(1.0)), r(h.max(1.0))]}}));
            [ox, oy]
        });
        if n.turned_from(b) {
            let mut m = n.transform;
            if let Some([ox, oy]) = resized {
                [m[4], m[5]] = [ox, oy];
            }
            ops.push(json!({"layer": n.path, "kind": "props", "data": {"transform": transform_data(m)}}));
        } else if resized.is_none() {
            let (dx, dy) = (r(n.transform[4] - b.transform[4]), r(n.transform[5] - b.transform[5]));
            // (its frame too: a move applied twice lands once, where a copy's kit already has it or a post is sent again)
            if dx != 0 || dy != 0 {
                ops.push(json!({"layer": n.path, "kind": "props", "data": {"dx": dx, "dy": dy, "transform": transform_data(n.transform)}}));
            }
        }
        // the points it wraps in, unless they only went where its frame went: last, a copy reads them through its frame
        if let Some(points) = &n.area
            && !b.area.as_ref().is_some_and(|was| same_in_text(was, b.transform, points, n.transform))
        {
            ops.push(json!({"layer": n.path, "kind": "props", "data": {"area": crate::textshape::knots_json(points)}}));
        }
    }
    let mut gone: Vec<(&u64, &Snap)> = before.iter().filter(|(id, _)| !now.contains_key(id)).collect();
    gone.sort_by_key(|(id, _)| **id);
    for (_, b) in gone {
        ops.push(json!({"layer": b.path, "kind": "delete", "data": {}}));
    }
    ops
}

/// An op whose layer's look on the server settles later than the next stamp: made, gone, renamed, turned, restyled (a stamp
/// taken before the save that has it, then the next with it, read as someone else's change: the documents built again, the
/// person's Ctrl+Z gone).
fn goes_ahead(op: &Value) -> bool {
    op["kind"] == "create" || op["kind"] == "delete" || op["kind"] == "style" || op["data"]["name"].is_string() || op["data"]["transform"].is_array()
}

/// The layers these ops changed, at their address now (a rename's new one too).
fn told_layers(ops: &[Value]) -> HashSet<String> {
    let mut out = HashSet::new();
    for op in ops {
        let Some(layer) = op["layer"].as_str() else { continue };
        out.insert(layer.to_string());
        if let Some(name) = op["data"]["name"].as_str().filter(|_| op["kind"] == "props") {
            let group = layer.rsplit_once('/').map_or("", |(g, _)| g);
            out.insert(if group.is_empty() { name.to_string() } else { format!("{group}/{name}") });
        }
    }
    out
}

/// The page whose documents are open, and what they are in the editor.
pub struct Open {
    pub key: String,
    pub stamp: u64,
    pub raw: DocumentId,
    pub page: DocumentId,
    pub views: Vec<String>,
    /// The view shown.
    pub view: String,
    pub ms: Timing,
    /// The last switch of view, in ms (a `views.apply`, a document shown).
    pub switch_ms: f64,
    pub missing: Vec<crate::fonts::Missing>,
    /// The work's fonts that couldn't be had: (family, why).
    pub fonts_failed: Vec<(String, String)>,
    /// The work's font files by their manifest file, their family (a tag's font file pasted with its family).
    pub families: HashMap<String, String>,
    /// The server's layers and picture signatures the documents show (liveops.rs plan), and whether the base is
    /// the upscale.
    pub shape: crate::liveops::Shape,
    pub sigs: Value,
    pub up: bool,
    /// Layers ops changed in place since the documents were last brought up to date.
    pub touched: HashSet<String>,
    /// The ops applied (their ids), ours sent among them (their echo is not applied again).
    pub seen: HashSet<String>,
    /// Ops applied in place, and new stamps taken without building the documents again.
    pub in_place: (usize, usize),
    /// What the last new stamp needed (liveops.rs plan).
    pub last_plan: Option<crate::liveops::Plan>,
    /// An op couldn't go in: the next stamp builds the documents again.
    pub stale: bool,
    /// The texts as the server has them (or will, once the ops sent arrive): the person's changes are measured
    /// from here.
    pub texts: HashMap<u64, Snap>,
    /// The texts' ops sent (how many).
    pub sent_ops: usize,
    /// The last document shown on screen, complete: (it, ms to its first frame, ms to its complete one).
    pub ready: Option<(DocumentId, f64, f64)>,
    /// When its documents were opened (the stand-in picture over a canvas still drawing holds 30 s at most).
    pub opened_at: Instant,
    /// The document not shown first was drawn ahead.
    pub prewarmed: bool,
    /// The page's named views drawn ahead by Capishot (a language in another pane): a click there shows it in one frame.
    pub views_ready: HashSet<String>,
    /// Those asked for and not answered yet, by Capishot's token.
    pub views_asked: HashMap<u64, String>,
    /// Layers made, deleted, renamed or turned here (a paste, its undo): the server's stamps may be a step behind or
    /// ahead of them for a while, which is no reason to build the documents again.
    pub ahead: HashSet<String>,
}

/// A page's parts decoded (or why not), with the download's time and the work's fonts read for it.
type Arrived = (String, u64, Result<Decoded, String>, f64, Option<crate::fonts::Loaded>);

/// A page whose PSD Capishot reads off the frame (`Host::start_open`): the page before stays on screen meanwhile (as while
/// it downloaded), and this lands it when the read is done. Read on the frame, a big page held the window for a second or
/// more at each change of page (the owner, 3.76.1, 2026-11-14).
struct Pending {
    key: String,
    stamp: u64,
    /// The read, or the document it made at once.
    job: Option<capishot_host::JobHandle>,
    done: Option<DocumentId>,
    /// The documents before the read: the one it adds is the page.
    before: Vec<DocumentId>,
    decoded: Decoded,
    download: f64,
    fonts: Option<crate::fonts::Loaded>,
    asked: (crate::liveops::Shape, Value, bool),
}

/// A retouch rendered off the frame and kept on this PC, or why not (None: nothing had changed).
struct Rendered {
    page: String,
    id: String,
    out: Result<Option<()>, String>,
    /// Relleno generativo's: a layer of its own on the server.
    own: bool,
}

/// A guion entry about to be pasted: it goes into the balloon the next click on the canvas finds.
#[derive(Clone, Debug, PartialEq)]
pub struct Paste {
    /// The entry's words (without its tag).
    pub text: String,
    pub lang: String,
    /// The tag's look (font file, colour, outline, case).
    pub tag: Option<crate::api::Tag>,
    /// The page's item the entry belongs to (its layer is named after it).
    pub item: Option<u64>,
    /// The guion entry's id (the server's): the entry is linked to the layer pasted.
    pub entry: Option<String>,
    /// Which entry of the guion it is, by its place (the next unplaced one comes after it).
    pub index: Option<usize>,
    /// Its size in points, when the raw's letters say it (Letrear en tu PC); a tag's own size wins.
    pub size: Option<f64>,
    /// The room the raw's letters took (width, height, in page pixels): a text with no balloon stays about within it.
    pub room: Option<[f64; 2]>,
    /// Its font, the one Buscar fuente found nearest the raw's letters (a sound's): over its tag's.
    pub font: Option<String>,
    /// Its colour, the raw's (a sound's): over its tag's.
    pub color: Option<[u8; 3]>,
    /// Its slant in radians, the raw's (a sound drawn at an angle).
    pub tilt: f32,
    /// A white outline, as the raw's letters ringed in white on the art (in its letters' px).
    pub outline: Option<f32>,
    /// The height its lines should take, in page pixels: the approved letterers' rule, 1.3 times the raw's letters in a
    /// balloon (Letrear en tu PC); its letters scaled to it once laid, before they shrink to fit.
    pub pitch: Option<f64>,
    /// A sound's: its letters as big as the raw's took (`room` filled, up or down), not only shrunk to fit it.
    pub fill: bool,
    /// A text alone in its balloon (`[x0, y0, x1, y1]` of its white, page pixels): its letters kept at their size, its
    /// lines broken to fill the balloon's oval (replica::lay_in_balloon).
    pub balloon: Option<[f64; 4]>,
    /// `balloon` is a balloon's oval (else a box of room around the raw's letters, a part of a double balloon or the art).
    pub oval: bool,
}

/// Words set in a column, one letter a line as a letterer stacks a cry down a tall narrow place («¡/A/A/H/!»): a run
/// of periods stays on one line, spaces go.
pub fn column_text(words: &str) -> String {
    let mut lines: Vec<String> = vec![];
    for c in words.chars().filter(|c| !c.is_whitespace()) {
        match lines.last_mut() {
            Some(l) if (c == '.' || c == '…') && l.chars().all(|x| x == '.' || x == '…') => l.push(c),
            _ => lines.push(c.to_string()),
        }
    }
    lines.join("\n")
}

/// Buscar fuente's answers for Letrear en tu PC's sounds: (the queue's index, the nearest family).
/// Each comes with its file's bytes when the page doesn't have it yet (it goes into the page's fonts before the paste).
pub type SoundFonts = std::sync::mpsc::Receiver<(usize, Option<(String, Option<(String, Vec<u8>)>)>)>;

/// Letrear en tu PC under way: the guion's entries still to set, each with its place on the page.
#[derive(Debug)]
pub struct LocalLetter {
    /// (the entry, its place and its letters' look, a sound: set in its box and not in a balloon)
    pub queue: std::collections::VecDeque<(Paste, crate::rawscript::Spot, bool)>,
    pub of: usize,
    pub since: Instant,
    /// How many found no balloon and went in as loose text; how many failed.
    pub loose: usize,
    pub failed: usize,
    /// The guion's entries and the raw's places didn't count the same: (entries, places).
    pub uneven: Option<(usize, usize)>,
    /// The sounds' fonts on their way from Buscar fuente: (the queue's index, the family), and how many are asked.
    pub fonts: Option<(SoundFonts, usize)>,
    /// Every text's box on the page (`[x0, y0, x1, y1]`): how far one's room goes before its neighbour's.
    pub others: Vec<[u32; 4]>,
    /// How this language does the sound effects (the work's rules): in full, a note beside, or left as drawn.
    pub sfx: crate::rules::SfxMode,
    /// A note's look: the work's NOTA tag, else its TEXTO.
    pub note_tag: Option<crate::api::Tag>,
    /// The raw's pixels (`_base`), read once for the sounds left as drawn: (rgba, width, height).
    pub raw: Option<(Vec<u8>, u32, u32)>,
}

/// Asked on the page's picture while its documents get ready.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AfterOpen {
    pub clean_tool: Option<CleanTool>,
    pub text_tool: Option<TextTool>,
    pub full: bool,
    /// A click with a guion entry or Enlazar waiting: its place, in fractions of the page.
    pub click: Option<[f64; 2]>,
}

/// A file picker of Capishot's waiting for the system's answer.
enum Answer {
    Files(Vec<(String, Vec<u8>)>),
    SaveTo(String),
    Cancel,
}

/// Capishot's editor, kept for every page: its documents, the open, the switches.
pub struct Editor {
    /// Capishot's engine and its view (canvas alone, or its whole interface).
    pub cap: CapishotEditor,
    pub open: Option<Open>,
    /// The documents of the page just left, while the next one gets ready (back on it: at once). Nothing reads them: `open`
    /// is only ever the page on screen.
    aside: Option<Open>,
    /// The page on screen and when it was asked for; its first picture's time.
    opening: Option<(String, Instant)>,
    first_picture: Option<f64>,
    /// What was asked while its documents get ready, done as soon as they are.
    pub after_open: AfterOpen,
    /// What's known of the fonts, the fonts a page didn't wait for arriving, those going in one a frame.
    fonts_known: crate::fonts::Shared,
    late_tx: Sender<(String, crate::fonts::Loaded)>,
    late_rx: Receiver<(String, crate::fonts::Loaded)>,
    late_fonts: Vec<crate::fonts::File>,
    /// When the page's texts drawn in a fallback face were last looked at again.
    missing_seen: Option<Instant>,
    /// The page being downloaded and built: (key, stamp).
    pub loading: Option<(String, u64)>,
    pub failed: Option<(String, u64, String)>,
    /// Why the open page's documents were last built again (its plan; None: no plan, the page's data behind).
    pub replaced: Option<Option<crate::liveops::Plan>>,
    /// The server's layers and signatures when the page being built was asked for.
    asked: Option<(crate::liveops::Shape, Value, bool)>,
    tx: Sender<Arrived>,
    rx: Receiver<Arrived>,
    /// A page whose PSD is being read (`Pending`).
    pending: Option<Box<Pending>>,
    /// The pages read ahead, by key; the page asked while its read was on its way.
    ahead: HashMap<String, Ahead>,
    ahead_asked: Option<(String, u64)>,
    /// Where a document built again goes once its view exists.
    place_after: Vec<(DocumentId, capishot_host::view::Camera)>,
    ahead_tx: Sender<(String, String, Result<Decoded, String>, f64)>,
    ahead_rx: Receiver<(String, String, Result<Decoded, String>, f64)>,
    /// New pictures of the open page (a clean view, a base) to put in its documents: (key, layer, decoded).
    pics_tx: Sender<(String, &'static str, Result<Pic, String>)>,
    /// A job's picture on its way: one at a time, so an older one never lands after a newer.
    live_busy: std::sync::Arc<std::sync::atomic::AtomicBool>,
    pics_rx: Receiver<(String, &'static str, Result<Pic, String>)>,
    /// The Limpieza tool in hand (None: Capikoma's hand).
    pub clean_tool: Option<CleanTool>,
    /// The page as it was before the retouches not sent yet (the next one goes as what changed from it).
    pub before: Option<Snapshot>,
    /// `_fondo`'s pixel revision when `before` was taken, and now (its layerPixelsChanged events).
    before_rev: u64,
    fondo_rev: u64,
    /// Pixel changes on any other layer that isn't a language's (Capishot completo: a layer of the person's, the base),
    /// counted, and how many the last retouch sent: they go with the retouch too.
    other_rev: u64,
    other_sent: u64,
    /// Retouches the server took whose new stamp hasn't come: its next new layers are theirs (liveops own_echo).
    sent: usize,
    sent_at: Option<Instant>,
    /// A clean view of someone else's was held back (a stroke, or retouches on their way): the next stamp takes it.
    held: bool,
    /// When the retouches not sent yet go (retouch.rs), a stroke under way, how many are being rendered.
    timer: crate::retouch::Timer,
    stroking: bool,
    rendering: usize,
    /// The retouches kept on this PC until the server takes them (retouch.rs; entries in `unsent.rs`'s queue), loaded with
    /// the first look at them, and the answer of the post on its way.
    pub unsent_clean: crate::unsent::Unsent,
    clean_loaded: bool,
    clean_tx: Sender<Result<(), crate::api::ApiError>>,
    clean_rx: Receiver<Result<(), crate::api::ApiError>>,
    /// The post on its way: its entry.
    clean_post: Option<String>,
    /// From a retouch's last change to the server taking it, ms (a run's numbers), and each on its way.
    pub saved_ms: Vec<f64>,
    changed_at: HashMap<String, Instant>,
    /// Something of this page reached the server (the status line's Guardado).
    told_saved: bool,
    /// The server's address (the queue's files are under it).
    server_base: String,
    /// What each save cost the frame, ms (a run's numbers).
    pub save_frame_ms: Vec<f64>,
    /// An AI removal running (since when) and the last ones' times (ms).
    ai_since: Option<Instant>,
    /// This PC's GPU worker held while the AI runs here: no studio task shares the GPU with it.
    ai_hold: Option<crate::worker::Hold>,
    /// Quitar con IA asked while Manga LaMa was still downloading: it runs when the model is here.
    pub pending_remove: bool,
    pub ai_ms: Vec<f64>,
    /// Pincel IA's strokes on their way (airemove.rs).
    pub strokes: crate::airemove::Strokes,
    /// Pincel IA's strokes waiting, drawn once into a picture (one even tint, no spikes where a wide line turns, no
    /// darker overlaps): the picture, what it was drawn from, and the page box it covers.
    stroke_picture: std::sync::Mutex<Option<(u64, egui::TextureHandle, [f64; 4])>>,
    /// Relleno generativo (genfill.rs).
    pub genfill: crate::genfill::GenFill,
    pub regen: crate::regen::Regen,
    /// The next retouch goes as a layer of its own (`save_clean`, Relleno generativo's).
    pub(crate) gen_own: bool,
    /// Manga LaMa's load asked for.
    warmed: bool,
    /// What the last AI removal answered (where it ran, the model's time).
    pub ai_result: Option<Value>,
    /// The tools' times measured and not kept yet (tools.rs): the tool's key, ms, where it ran.
    pub ran: Vec<(&'static str, f64, String)>,
    /// The Limpieza's last word for the person (ok, words).
    pub saved: Option<(bool, String)>,
    save_tx: Sender<Rendered>,
    save_rx: Receiver<Rendered>,
    /// The page document's selection, its bounds in the document (its selectionChanged events).
    selection: Option<[i32; 4]>,
    /// The selection whose floating bar the person closed.
    pub bar_closed: Option<[i32; 4]>,
    /// The model read the base: what's already clean is still to take out of its pieces.
    pieces_to_trim: bool,
    /// The layers over the base, hidden for the model's reading: it holds the document, so they come back when it ends.
    pieces_hidden: Vec<u64>,
    /// The panel's Quitar con IA or Rellenar is running over the pieces, and it ended: nothing stays selected of what the person left out.
    pieces_by_panel: bool,
    pieces_deselect: bool,
    /// What the last Buscar texto came to when it found nothing or failed: said in the panel until the next one.
    pieces_said: Option<String>,
    /// A press on its options may have opened Capishot's Rellenar según el contenido, a workspace only its whole interface
    /// draws, whose state only `ui.inspect` tells: to look, and the look asked for.
    pieces_fill_look: bool,
    pieces_fill_asked: Option<u64>,
    /// That workspace has been closed: its fill goes next frame, when Capishot has let go.
    pieces_fill_now: bool,
    /// The page's layers changed: a block's clean may have left a layer of its own. And those already brought onto `_fondo`.
    pieces_layers: bool,
    pieces_merged: Vec<u64>,
    /// The tool picked while the mask model read the page.
    tool_after_reading: Option<Option<CleanTool>>,
    /// Buscar texto con IA reads on the processor here (a small card, or one lost before: textsearch.rs).
    pieces_cpu: bool,
    /// Rellenar según el contenido running: its job and since when.
    fill_job: Option<(capishot_host::JobHandle, Instant)>,
    /// The Varita's options and Contornear's width.
    pub wand_tolerance: f32,
    pub wand_contiguous: bool,
    pub stroke_width: f32,
    /// The guion entry just placed in its balloon: the panel arms the next one.
    pub placed_entry: Option<usize>,
    /// A guion entry waiting for its balloon.
    pub paste: Option<Paste>,
    /// Enlazar: the guion entry (its place) waiting for its text.
    pub link_arm: Option<usize>,
    /// The open page's text masks (masks.rs) and the page they're of; the one being drawn or edited (ui/masks.rs).
    pub masks: Vec<crate::masks::TextMask>,
    pub masks_key: String,
    pub mask_tool: crate::ui::masks::Tool,
    /// Enlazar's click: (the entry, the text's layer), for the panel.
    pub link_picked: Option<(usize, String)>,
    /// The text to mark in every pane, while its entry's chain is under the pointer.
    pub mark_text: Option<String>,
    /// The tag a new text with the type tool takes its font from (the work's Texto).
    pub new_text_tag: Option<crate::api::Tag>,
    /// Texts just typed: the guion says the lit chip's tag for them.
    pub typed_new: Vec<String>,
    /// A new text's name, given when its typing ended, kept a few frames: Capishot names a type layer by its words when
    /// the edit commits, after ours. (its layer, the name, frames left)
    pub name_kept: Option<(u64, String, u32)>,
    /// A new text being typed with the type tool: (its layer, its undo step). The server hears of it when it ends.
    pub(crate) new_text: Option<(u64, String)>,
    /// A press with the type tool about to make a text: its outline, which Capishot's options don't carry.
    pub(crate) placing: Option<crate::textstyle::FxChange>,
    /// The pixels under a colour picker's dropper, and the page's pixel they're around.
    dropper_seen: Option<((i32, i32, String), capishot_host::render::Rgba)>,
    /// The foreground as it was before that press lent it to the new text.
    pub(crate) fg_back: Option<[u8; 3]>,
    /// The entries pasted on the open page: (language, entry id, layer "group/name").
    pasted: Vec<(String, String, String)>,
    /// Entries placed on the page or unlinked from it (their layer made again by a redo, or gone with an undo), for
    /// the guion to write: (language, entry id, layer or None).
    pub links: Vec<(String, String, Option<String>)>,
    /// A replica's entries left without a text, unlinked with the first of its new texts.
    pub loose_links: Vec<(String, String, Option<String>)>,
    /// What to tell the person (a toast: error?, words).
    pub told: Vec<(bool, String)>,
    /// The texts' ops not taken by the server yet, kept on this PC (unsent.rs), loaded with the first look at them,
    /// and the answer of the post on its way.
    pub unsent: crate::unsent::Unsent,
    unsent_loaded: bool,
    ops_tx: Sender<Result<(), crate::api::ApiError>>,
    ops_rx: Receiver<Result<(), crate::api::ApiError>>,
    /// This run's ops are named `<run>#<n>`.
    run: String,
    op_n: u64,
    /// Capishot's file pickers, answered by the system's (Capishot completo's Open, Save As, Place…).
    dialogs: Vec<(u64, FileDialog)>,
    dialog_n: u64,
    dialog_tx: Sender<(u64, Answer)>,
    dialog_rx: Receiver<(u64, Answer)>,
    /// The type tool is in hand: the arrows are its (they move the caret), not the page's.
    typing: Arc<AtomicBool>,
    /// A text being written in the canvas, not only the type tool in hand: the keys are its.
    writing: Arc<AtomicBool>,
    /// A modal of the app is open: the keys are its, not the canvas's.
    keys_off: Arc<AtomicBool>,
    /// The Textos' tool in hand when last looked at (`sync_text_tool`).
    text_seen: Option<TextTool>,
    /// A new text wasn't laid out yet when the texts were sent: looked at again next frame, this many times so far.
    send_again: u16,
    /// Capishot completo is open: every key of its own is its (Tab, D).
    full: Arc<AtomicBool>,
    /// The live canvas's mapping in its last frame: the other panes are drawn at it.
    pub xform: Option<CanvasTransform>,
    /// The panes that aren't the live canvas (panes_view.rs).
    pub shots: crate::panes_view::PaneShots,
    /// The view live in the last frame.
    pub was_live: String,
    fit: Fitted,
    /// The Textos panel's inspector, tags and list (text_edit.rs).
    pub panel: crate::text_edit::TextPanel,
    /// Limpiar en tu PC: what runs of it, since when; and what the last one ended in.
    pub local_clean: Option<(LocalClean, Instant)>,
    pub local_clean_said: Option<(bool, String)>,
    /// Letrear en tu PC: what runs, the language that waits for the raw's places, and what the last one ended in
    /// (the page's key, an error, its words).
    pub local_letter: Option<LocalLetter>,
    pub letter_wait: Option<String>,
    pub local_letter_said: Option<(String, bool, String)>,
    /// The works' rules as Letrear en tu PC read them (how each language does its sound effects), and the one on its way:
    /// (the work, when it was asked, what comes).
    pub work_rules: HashMap<String, Value>,
    pub rules_asked: Option<(String, Instant, Receiver<Option<Value>>)>,
    /// Letrear en tu PC waiting for the font library's manifest (its tags' fonts by name), since then.
    pub fonts_since: Option<Instant>,
    /// Guion RAW: the raw's script read on this PC (rawscript.rs).
    pub raw: crate::rawscript::RawScript,
    /// A text is selected in the Textos panel: the arrows and Delete are the panel's.
    pub(crate) moving: Arc<AtomicBool>,
    /// When the page's texts were last looked at for the person's changes (`send_texts`).
    texts_looked: Option<Instant>,
    /// The last frame's time inside Capishot's own view (its UI and canvas), the rest of the frame being the app's.
    pub view_time: Duration,
}

/// Whether the camera is the fit's: a canvas of another size (panes on or off, the window) fits again, as long as the
/// person hasn't moved it.
#[derive(Default)]
struct Fitted {
    doc: Option<DocumentId>,
    size: egui::Vec2,
    camera: Option<capishot_host::view::Camera>,
    /// The next frame's camera is the fit's.
    asked: bool,
}

/// Limpiar en tu PC: the page's texts found by the text model and cleaned on this PC, with no paid AI: a plain
/// balloon's by Capishot's Bubble Text Remover (exact), the rest by Manga LaMa. Its stages, as the panel says them.
#[derive(Debug, Clone, PartialEq)]
pub enum LocalClean {
    /// A model on its way: what the panel says.
    Models(String),
    /// The text model reads the page.
    Finding,
    /// Manga LaMa cleans what isn't in a plain balloon: how many texts were found in all.
    Removing { found: usize },
}

impl LocalClean {
    pub fn words(&self) -> String {
        match self {
            LocalClean::Models(w) => w.clone(),
            LocalClean::Finding => "Buscando los textos de la página".into(),
            LocalClean::Removing { found } => format!("Limpiando {found} {} con Manga LaMa", if *found == 1 { "texto" } else { "textos" }),
        }
    }
}

/// What Limpiar en tu PC cleans of a detection: the pieces the model suggests, but for the page's number (a small text
/// alone at the page's top or bottom edge: a letterer leaves it). -> (those in a plain balloon, the rest, how many texts).
pub fn local_targets(d: &photocraft_ai_textmask::regions::Detection) -> (Vec<u32>, Vec<u32>, usize) {
    let (w, h) = (d.width as u32, d.height as u32);
    let mut boxes: std::collections::BTreeMap<u32, [u32; 4]> = std::collections::BTreeMap::new();
    for r in &d.regions {
        let b = boxes.entry(r.group).or_insert(r.bbox);
        *b = [b[0].min(r.bbox[0]), b[1].min(r.bbox[1]), b[2].max(r.bbox[2]), b[3].max(r.bbox[3])];
    }
    let number = |g: u32| {
        let b = boxes[&g];
        let at_an_edge = b[1] * 100 >= h * 93 || b[3] * 100 <= h * 6;
        at_an_edge && (b[3] - b[1]) * 1000 <= h * 25 && (b[2] - b[0]) * 100 <= w * 8
    };
    let chosen: Vec<&photocraft_ai_textmask::regions::Region> = d.regions.iter().filter(|r| r.suggested() && !number(r.group)).collect();
    let mut groups: Vec<u32> = chosen.iter().map(|r| r.group).collect();
    groups.sort_unstable();
    groups.dedup();
    let plain = chosen.iter().filter(|r| r.bubble > 0 && r.plain).map(|r| r.id).collect();
    let rest = chosen.iter().filter(|r| !(r.bubble > 0 && r.plain)).map(|r| r.id).collect();
    (plain, rest, groups.len())
}

/// Manga LaMa's weights on this PC.
#[derive(Clone, Debug, PartialEq)]
pub enum Lama {
    Ready,
    /// On its way (the share downloaded, when known).
    Downloading(Option<f32>),
    Failed(String),
    Unavailable(String),
}

/// The Limpieza's tools (capi-stage.js `_cleanTool`): Capishot's own, on the clean view's layer. The wand's options
/// aren't in the host's API, so the app runs `select.magicWand` itself on a click, the hand in hand meanwhile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CleanTool {
    Select,
    Ellipse,
    Lasso,
    Wand,
    /// Selección de texto: Capishot's Text Selection, the mask model's pieces.
    TextPieces,
    RemoveAi,
    Brush,
    Eraser,
    Clone,
    Eyedropper,
    /// Relleno generativo: the app's own square over the canvas, Capishot has the hand.
    GenFill,
    /// Quitar texto en globo.
    Bubble,
    /// Restaurar de la base's brush: Capishot's eraser on `_fondo`, the base shows.
    Restore,
    /// Lazo poligonal: straight sides, a click each corner.
    PolyLasso,
    /// Selección rápida: a brush whose selection grows to the drawing's edges.
    Quick,
    /// Lápiz: hard-edged strokes, pixel by pixel.
    Pencil,
    /// Línea and Rectángulo: Capishot's shapes, joined into `_fondo` when drawn (`bring_shapes`).
    Line,
    Rect,
    /// Bote de pintura: fills the area of one colour with the foreground.
    Bucket,
    Gradient,
    /// Corrector puntual: Capishot's spot healing brush.
    Heal,
    Patch,
    Blur,
    Smudge,
}

impl CleanTool {
    pub const SELECTING: [CleanTool; 7] =
        [CleanTool::Select, CleanTool::Ellipse, CleanTool::Lasso, CleanTool::PolyLasso, CleanTool::Wand, CleanTool::Quick, CleanTool::TextPieces];
    pub const PAINTING: [CleanTool; 7] =
        [CleanTool::RemoveAi, CleanTool::GenFill, CleanTool::Bubble, CleanTool::Brush, CleanTool::Eraser, CleanTool::Restore, CleanTool::Clone];
    /// Dibujar: lines, shapes and fills, in the foreground colour.
    pub const DRAWING: [CleanTool; 6] = [CleanTool::Pencil, CleanTool::Line, CleanTool::Rect, CleanTool::Bucket, CleanTool::Gradient, CleanTool::Eyedropper];
    /// Retocar: textures and edges mended by hand.
    pub const RETOUCHING: [CleanTool; 4] = [CleanTool::Heal, CleanTool::Patch, CleanTool::Blur, CleanTool::Smudge];
    pub const ALL: [CleanTool; 24] = [
        CleanTool::Select,
        CleanTool::Ellipse,
        CleanTool::Lasso,
        CleanTool::Wand,
        CleanTool::TextPieces,
        CleanTool::RemoveAi,
        CleanTool::GenFill,
        CleanTool::Bubble,
        CleanTool::Brush,
        CleanTool::Eraser,
        CleanTool::Restore,
        CleanTool::Clone,
        CleanTool::Eyedropper,
        CleanTool::PolyLasso,
        CleanTool::Quick,
        CleanTool::Pencil,
        CleanTool::Line,
        CleanTool::Rect,
        CleanTool::Bucket,
        CleanTool::Gradient,
        CleanTool::Heal,
        CleanTool::Patch,
        CleanTool::Blur,
        CleanTool::Smudge,
    ];

    /// Its id in Capishot (`Host::set_tool`).
    pub fn tool(self) -> &'static str {
        match self {
            CleanTool::Select => "rectMarquee",
            CleanTool::Ellipse => "ellipseMarquee",
            CleanTool::Lasso => "lasso",
            CleanTool::Wand => "magicWand",
            CleanTool::TextPieces => "textSelection",
            CleanTool::RemoveAi => "removeAi",
            CleanTool::GenFill => "hand",
            CleanTool::Clone => "cloneStamp",
            CleanTool::Brush => "brush",
            CleanTool::Eraser | CleanTool::Restore => "eraser",
            CleanTool::Eyedropper => "eyedropper",
            CleanTool::Bubble => "bubbleTextRemover",
            CleanTool::PolyLasso => "polygonLasso",
            CleanTool::Quick => "quickSelection",
            CleanTool::Pencil => "pencil",
            CleanTool::Line => "line",
            CleanTool::Rect => "rectangle",
            CleanTool::Bucket => "paintBucket",
            CleanTool::Gradient => "gradient",
            CleanTool::Heal => "spotHealing",
            CleanTool::Patch => "patch",
            CleanTool::Blur => "blur",
            CleanTool::Smudge => "smudge",
        }
    }

    /// The tools that paint with a size.
    pub fn sized(self) -> bool {
        matches!(
            self,
            CleanTool::RemoveAi
                | CleanTool::Clone
                | CleanTool::Brush
                | CleanTool::Eraser
                | CleanTool::Restore
                | CleanTool::Pencil
                | CleanTool::Heal
                | CleanTool::Blur
                | CleanTool::Smudge
        )
    }

    /// Línea and Rectángulo: what they draw is a shape layer of its own, joined into `_fondo` (`Editor::bring_shapes`).
    pub fn shapes(self) -> bool {
        matches!(self, CleanTool::Line | CleanTool::Rect)
    }

    /// The tools that make a selection.
    pub fn selects(self) -> bool {
        Self::SELECTING.contains(&self)
    }
}

/// What the Textos' inspector is on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// Nothing selected: the next text placed.
    Next,
    /// Texts selected, the active one first.
    Texts(Vec<u64>),
    /// Words selected inside a text with the type tool.
    Words(u64, [usize; 2]),
}

/// The Textos' tools in the canvas: Capishot's move tool under Seleccionar's handles (select_tool.rs) and its type tool
/// (a text's words edited in place, a new text where you click).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextTool {
    /// Seleccionar: Capishot's Move with the panel's handles over it.
    Select,
    Type,
    /// Buscar fuente: the hand under the tool's own area over the panes (ui/font_find.rs).
    Find,
}

impl TextTool {
    pub const ALL: [TextTool; 2] = [TextTool::Select, TextTool::Type];

    pub fn tool(self) -> &'static str {
        match self {
            TextTool::Select => "move",
            TextTool::Type => "type",
            TextTool::Find => "hand",
        }
    }
}

/// The keys the editor never takes: Photoshop's 0 to 9 (the layer's opacity; the app's steps and its fit), and on the page
/// (not in Capishot completo, nor while typing) the letters, which are the tools the step's panel offers or nothing (else
/// O would put Capishot's dodge in hand, unseen), Supr and Retroceso (with nothing selected they delete the active layer:
/// the whole cleaning), Tab, which walks the app's controls, and the arrows (the app's pages, a selected text's moves).
/// `writing`: a text being written, everything is its. `typing`: the type tool in hand, the arrows are its.
/// Capishot's own filter keeps its app shell's.
/// By piece's id: whether the clean view took its letters: over half of its pixels lie where the picture moved, compared in
/// cells of 4 px. Pixel by pixel, a clean view at another resolution or saved again differs along every thin stroke: that read
/// half of a Fire Punch page's letters as clean. Checked on that page and on SBR's colour letters: pictures rescaled and
/// saved again, none; a clean, also rescaled, all; a piece a third taken stays a piece. `width` is the picture's.
fn pieces_clean(labels: &[u32], pieces: usize, width: usize, clean: &[u8], base: &[u8]) -> Vec<bool> {
    const CELL: usize = 4;
    /// How far a cell's average must move in a channel (of 255).
    const MOVED: i32 = 32 * (CELL * CELL) as i32;
    let width = width.max(1);
    let cols = width.div_ceil(CELL);
    let mut cells = vec![[0i32; 3]; cols * labels.len().div_ceil(width).div_ceil(CELL)];
    for i in 0..labels.len() {
        let at = &mut cells[(i / width) / CELL * cols + (i % width) / CELL];
        for c in 0..3 {
            at[c] += i32::from(clean[i * 4 + c]) - i32::from(base[i * 4 + c]);
        }
    }
    let mut of = vec![(0usize, 0usize); pieces + 1];
    for (i, l) in labels.iter().enumerate().filter(|(_, l)| **l != 0) {
        let moved = cells[(i / width) / CELL * cols + (i % width) / CELL].iter().any(|d| d.abs() > MOVED);
        let at = &mut of[*l as usize];
        at.0 += 1;
        at.1 += usize::from(moved);
    }
    let mut gone: Vec<bool> = of.into_iter().map(|(all, moved)| moved * 2 > all).collect();
    gone[0] = false;
    gone
}

fn keys(typing: Arc<AtomicBool>, writing: Arc<AtomicBool>, full: Arc<AtomicBool>, off: Arc<AtomicBool>, moving: Arc<AtomicBool>) -> Keys {
    let digits = Shortcut::opacity_digits();
    Keys::filter(move |e| {
        if off.load(Ordering::Relaxed) {
            return false;
        }
        let arrow = matches!(e, egui::Event::Key { key: egui::Key::ArrowLeft | egui::Key::ArrowRight, .. });
        // (a text selected: the other two move it too)
        let moves = moving.load(Ordering::Relaxed) && matches!(e, egui::Event::Key { key: egui::Key::ArrowUp | egui::Key::ArrowDown, .. });
        let own = match e {
            egui::Event::Key { key: egui::Key::Tab | egui::Key::Delete | egui::Key::Backspace, .. } => true,
            egui::Event::Key { key, modifiers, .. } => {
                !modifiers.command && !modifiers.alt && key.name().len() == 1 && key.name().as_bytes()[0].is_ascii_uppercase()
            }
            _ => false,
        };
        let typing = typing.load(Ordering::Relaxed);
        let writing = writing.load(Ordering::Relaxed);
        let whole = full.load(Ordering::Relaxed);
        capishot_host::view::default_filter(e) && !digits.iter().any(|s| s.matches(e)) && (!arrow || typing) && ((!own && !moves) || writing || whole)
    })
}

impl Editor {
    /// The editor on the app's wgpu device (`None`: Capishot's CPU canvas).
    pub fn new(render_state: Option<RenderState>) -> Editor {
        let mut cap = CapishotEditor::new(render_state);
        let typing = Arc::new(AtomicBool::new(false));
        let writing = Arc::new(AtomicBool::new(false));
        let keys_off = Arc::new(AtomicBool::new(false));
        let full = Arc::new(AtomicBool::new(false));
        let o = cap.view.options_mut();
        let moving = Arc::new(AtomicBool::new(false));
        o.keys = keys(typing.clone(), writing.clone(), full.clone(), keys_off.clone(), moving.clone());
        o.rulers = Some(true);
        // (Capishot's Move picks the outermost group by default: here that's the language's, every text at once)
        o.move_target = Some(MoveTarget::Layer);
        // (what runs says so in the app's panel and on the canvas: no card or modal of Capishot's over the page)
        o.dialogs = false;
        // (the canvas only: the hand by default, Capikoma's steps choose the tools)
        let _ = cap.host.set_tool("hand");
        ai_services(&mut cap.host, false);
        let (tx, rx) = channel();
        let (late_tx, late_rx) = channel();
        let (ahead_tx, ahead_rx) = channel();
        let (pics_tx, pics_rx) = channel();
        let (save_tx, save_rx) = channel();
        let (clean_tx, clean_rx) = channel();
        let (ops_tx, ops_rx) = channel();
        let (dialog_tx, dialog_rx) = channel();
        Editor {
            cap,
            aside: None,
            opening: None,
            first_picture: None,
            after_open: AfterOpen::default(),
            fonts_known: Default::default(),
            late_tx,
            late_rx,
            late_fonts: vec![],
            missing_seen: None,
            open: None,
            loading: None,
            pending: None,
            failed: None,
            asked: None,
            replaced: None,
            tx,
            rx,
            ahead: HashMap::new(),
            ahead_asked: None,
            place_after: vec![],
            ahead_tx,
            ahead_rx,
            pics_tx,
            live_busy: Default::default(),
            pics_rx,
            clean_tool: None,
            before: None,
            before_rev: 0,
            fondo_rev: 0,
            other_rev: 0,
            other_sent: 0,
            sent: 0,
            sent_at: None,
            held: false,
            timer: Default::default(),
            stroking: false,
            rendering: 0,
            unsent_clean: Default::default(),
            clean_loaded: false,
            clean_tx,
            clean_rx,
            clean_post: None,
            saved_ms: vec![],
            changed_at: HashMap::new(),
            told_saved: false,
            server_base: String::new(),
            raw: Default::default(),
            local_clean: None,
            local_clean_said: None,
            local_letter: None,
            work_rules: HashMap::new(),
            rules_asked: None,
            fonts_since: None,
            letter_wait: None,
            local_letter_said: None,
            save_frame_ms: vec![],
            ai_since: None,
            ai_hold: None,
            pending_remove: false,
            ai_ms: vec![],
            genfill: Default::default(),
            regen: Default::default(),
            gen_own: false,
            strokes: Default::default(),
            stroke_picture: Default::default(),
            warmed: false,
            ai_result: None,
            ran: vec![],
            saved: None,
            save_tx,
            save_rx,
            selection: None,
            bar_closed: None,
            pieces_to_trim: false,
            pieces_hidden: vec![],
            pieces_fill_look: false,
            pieces_fill_asked: None,
            pieces_fill_now: false,
            pieces_by_panel: false,
            pieces_deselect: false,
            pieces_said: None,
            pieces_layers: false,
            pieces_merged: vec![],
            tool_after_reading: None,
            pieces_cpu: false,
            fill_job: None,
            wand_tolerance: 32.0,
            wand_contiguous: true,
            stroke_width: 3.0,
            placed_entry: None,
            paste: None,
            link_arm: None,
            masks: vec![],
            masks_key: String::new(),
            mask_tool: Default::default(),
            link_picked: None,
            mark_text: None,
            new_text_tag: None,
            typed_new: vec![],
            name_kept: None,
            loose_links: vec![],
            new_text: None,
            placing: None,
            dropper_seen: None,
            fg_back: None,
            pasted: vec![],
            links: vec![],
            told: vec![],
            ops_tx,
            ops_rx,
            run: format!("nat{:x}", web_time::SystemTime::now().duration_since(web_time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)),
            unsent: Default::default(),
            unsent_loaded: false,
            op_n: 0,
            dialogs: vec![],
            dialog_n: 0,
            dialog_tx,
            dialog_rx,
            typing,
            writing,
            keys_off,
            text_seen: None,
            send_again: 0,
            full,
            xform: None,
            shots: Default::default(),
            was_live: String::new(),
            fit: Fitted::default(),
            panel: Default::default(),
            moving,
            view_time: Duration::ZERO,
            texts_looked: None,
        }
    }

    /// The work of each frame that isn't Capishot's: an AI removal's time and the worker's hold, the removal that
    /// waited for its model, the saves' answers.
    pub fn tick(&mut self, ctx: &egui::Context) {
        self.keep_new_name();
        // (the model's reading ended, or was stopped)
        #[cfg(not(target_arch = "wasm32"))]
        if !self.pieces_hidden.is_empty() && !self.cap.host.jobs().iter().any(|j| j.command == crate::textsearch::DETECT) {
            let over = std::mem::take(&mut self.pieces_hidden);
            self.set_shown(&over, true);
        }
        // (a line or a rectangle just drawn: into the clean, the one layer that reaches the server)
        #[cfg(not(target_arch = "wasm32"))]
        if self.clean_tool.is_some_and(CleanTool::shapes) && !self.full() {
            self.bring_shapes();
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.local_clean.is_some() {
            self.local_clean_step();
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
        if self.local_letter.is_some() {
            self.local_letter_step();
            ctx.request_repaint();
        }
        // an AI removal's start, for its time (`ui`: its result)
        let busy = self.ai_busy();
        match (busy, self.ai_since) {
            (true, None) => self.ai_since = Some(Instant::now()),
            (false, Some(_)) => self.ai_since = None,
            _ => {}
        }
        // (this PC's worker waits meanwhile)
        if !busy {
            self.ai_hold = None;
        } else {
            self.ai_hold.get_or_insert_with(crate::worker::hold_for_ai);
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        // the model downloaded: the removal that waited for it
        if self.pending_remove {
            // (ensure: a download the worker gave up on is started here)
            match self.ensure_lama() {
                Lama::Ready => {
                    self.pending_remove = false;
                    if let Err(e) = self.remove_selection() {
                        self.saved = Some((false, e));
                    }
                }
                Lama::Failed(_) | Lama::Unavailable(_) => self.pending_remove = false,
                Lama::Downloading(_) => ctx.request_repaint_after(std::time::Duration::from_millis(200)),
            }
        }
        // (a view held back with nothing of ours left to bring it: looked at again now)
        if self.held && !self.stroking && !self.retouched() && !self.own_on_its_way() && self.sent == 0 {
            self.held = false;
            if let Some(o) = self.open.as_mut() {
                o.stamp = 0;
            }
        }
    }

    /// Capishot for this frame in `rect` (its canvas, or its whole interface), then what it reported: the person's
    /// texts sent as ops, the retouches and the selection noted, its file pickers and links answered.
    /// -> what it asked of the window (the app's: closing, the title, full screen).
    pub fn ui(&mut self, ui: &mut egui::Ui, rect: egui::Rect, client: &Client) -> Vec<WindowRequest> {
        self.capishot_in_spanish();
        // (Esc with a text being typed ends it, once: Capishot's first Esc only let go of the text box's frame it had in
        // hand, and a person pressed it twice to end a new text; the second one, nothing left to end, is the page's)
        if self.cap.view.app().ui.text_edit.is_some()
            && !ui.ctx().egui_wants_keyboard_input()
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            self.end_typing();
        }
        self.cap.view.options_mut().theme = Some(crate::theme::host_theme());
        self.typing.store(matches!(self.cap.host.tool(), "type" | "verticalType" | "bubbleType"), Ordering::Relaxed);
        self.writing.store(self.cap.view.app().ui.text_edit.is_some(), Ordering::Relaxed);
        // (a tool in hand answers the click: no entry waits for it too)
        if self.text_tool().is_some() {
            self.paste = None;
            self.link_arm = None;
        }
        // (a press on the canvas takes the keyboard from the panel's fields: the letters are the page's)
        let on_canvas = ui.input(|i| i.pointer.primary_pressed()) && ui.rect_contains_pointer(rect);
        if on_canvas {
            ui.ctx().memory_mut(|m| {
                if let Some(id) = m.focused() {
                    m.surrender_focus(id);
                }
            });
        }
        if !self.full() && self.typing() && on_canvas {
            let at = ui.ctx().pointer_hover_pos().and_then(|c| self.xform.as_ref().map(|t| t.to_doc(c)));
            self.new_text_look(at);
        }
        // (a stroke under way is never cut in two by a save or by a picture arriving)
        self.stroking = self.clean_tool.is_some() && ui.input(|i| i.pointer.primary_down());
        self.select_press(ui, rect);
        self.keep_perspective_mode();
        let started = Instant::now();
        let released = self.follow_stroke(ui, on_canvas);
        // (before Capishot: this frame's press is the dropper's, not the tool's)
        self.dropper(ui.ctx(), rect);
        if std::mem::take(&mut self.pieces_fill_look) {
            self.pieces_fill_asked = Some(self.cap.view.control("ui.inspect", json!({})));
        }
        let t = Instant::now();
        let out = self.cap.ui_in_rect(ui, rect);
        self.view_time = t.elapsed();
        crate::telemetry::VIEW_US.fetch_add(self.view_time.as_micros() as u64, std::sync::atomic::Ordering::Relaxed);
        crate::telemetry::VIEW_EVENTS.fetch_add(out.events.len() as u64, std::sync::atomic::Ordering::Relaxed);
        self.xform = out.transform;
        self.select_handles(ui, rect);
        self.stroke_taken(released, started);
        self.draw_strokes(ui, rect);
        self.keep_fit(rect.size());
        let wall = self.ai_since.map(|t| t.elapsed().as_secs_f64() * 1000.0);
        crate::telemetry::capishot(&out.events, &out.view_events, wall, || self.page_size());
        let ended = self.follow_new_text();
        self.give_back_foreground(ui.ctx());
        // (a press on something over the canvas, as the floating bar, is that thing's)
        let top =
            ui.ctx().pointer_hover_pos().is_some_and(|at| ui.ctx().layer_id_at(at).is_none_or(|l| l.order == egui::Order::Background || l == ui.layer_id()));
        let pressed = top && ui.input(|i| i.pointer.primary_clicked());
        // (the point of the page under the pointer: the canvas's widgets take the hover from `out.hover`)
        let under = ui.ctx().pointer_hover_pos().filter(|c| rect.contains(*c)).and_then(|c| out.transform.and_then(|t| t.doc_at(c)));
        // a guion entry waiting: the cursor says which; a click puts it in the balloon there, a drag draws its box; the view
        // pans with Space or the middle button, as everywhere
        if let Some(p) = self.paste.clone() {
            self.paste_zone(ui, rect, &p);
        }
        // Enlazar waiting: the same, its click on a text of the page
        if self.link_arm.is_some()
            && let Some(at) = under
        {
            if top {
                hint_label(ui.ctx(), LINK_HINT);
            }
            if pressed {
                self.link_click(at);
            }
        } else if pressed && let Some(at) = under {
            // the hand on a text selects it, on nothing lets go of it
            self.hand_click(at);
        }
        // the Varita: Shift adds, Alt subtracts, as Capishot's selection tools; on the press, so a hand that shakes or
        // lingers still counts (a click is neither)
        if self.clean_tool == Some(CleanTool::Wand)
            && let Some(at) = under
            && top
        {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
            if ui.input(|i| i.pointer.primary_pressed()) {
                let m = ui.input(|i| i.modifiers);
                let mode = if m.shift {
                    "add"
                } else if m.alt {
                    "subtract"
                } else {
                    "replace"
                };
                if let Err(e) = self.wand_at(at, mode) {
                    self.saved = Some((false, e));
                }
            }
        }
        let mut window = vec![];
        let page = self.open.as_ref().map(|o| o.page);
        for e in out.view_events {
            match e {
                ViewEvent::Window(w) => window.push(w),
                ViewEvent::FileDialog(d) => self.file_dialog(d, ui.ctx()),
                ViewEvent::WriteFile { name, bytes } => write_file(&name, &bytes, &mut self.told),
                ViewEvent::OpenUrl(url) => ui.ctx().open_url(egui::OpenUrl::new_tab(url)),
                ViewEvent::DocumentReady { document, first_frame_ms, final_frame_ms } => {
                    if let Some(o) = self.open.as_mut().filter(|o| o.page == document || o.raw == document) {
                        o.ms.first_frame.get_or_insert(first_frame_ms);
                        o.ms.final_frame.get_or_insert(final_frame_ms);
                        o.ready = Some((document, first_frame_ms, final_frame_ms));
                        // the page's other document drawn ahead once this one is on screen: its first switch is
                        // one frame (the raw beside the page, or the page beside the raw)
                        if !o.prewarmed {
                            o.prewarmed = true;
                            let other = if document == o.page { o.raw } else { o.page };
                            self.cap.view.prewarm(other, false, DocumentCamera::Own);
                        }
                    }
                }
                // (a language drawn ahead, or not: no room on the GPU now, or off the GPU canvas)
                ViewEvent::Reply { token, result } if self.open.as_ref().is_some_and(|o| o.views_asked.contains_key(&token)) => {
                    let Some(o) = self.open.as_mut() else { continue };
                    let view = o.views_asked.remove(&token).unwrap_or_default();
                    let ready = result.as_ref().is_ok_and(|r| r["ready"] == true);
                    if !ready {
                        // (once a page: Capishot keeps each view it showed, and the next page asks again)
                        log::info!("view {view} not drawn ahead: {}", result.map_or_else(|e| e.to_string(), |r| r["reason"].as_str().unwrap_or("?").to_string()));
                    }
                }
                ViewEvent::Reply { token, result } if self.pieces_fill_asked == Some(token) => {
                    self.pieces_fill_asked = None;
                    // (it would hold the canvas with nothing on screen: the panel's Rellenar instead, on what's chosen)
                    if result.is_ok_and(|r| !r["distort"]["contentAwareFill"].is_null()) {
                        self.cap.view.control("ui.menu.invoke", json!({"command": "edit.contentAwareFill", "params": {"ui": {"cancel": true}}}));
                        self.pieces_fill_now = true;
                    }
                }
                ViewEvent::Failed { message } => log::warn!("Capishot: {message}"),
                _ => {}
            }
        }
        let mut texts = false;
        for e in &out.events {
            match e {
                Event::LayerPixelsChanged { document, layer, pixel_rev, .. } if Some(*document) == page => {
                    if Some(layer.0) == self.top_id(FONDO) {
                        self.fondo_rev = *pixel_rev;
                        if self.retouched() {
                            self.timer.changed(Instant::now());
                        }
                    } else if self.full() && self.pixel_layers().contains(&layer.0) {
                        // (Capishot completo: painted on another layer, the person's own or the base: kept as a retouch;
                        // it was lost, only `_fondo` reached the server)
                        self.ensure_before();
                        self.other_rev += 1;
                        self.timer.changed(Instant::now());
                    }
                    self.pane_pixels(layer.0);
                }
                Event::SelectionChanged { document, bounds } if Some(*document) == page => self.selection = *bounds,
                // (a step recorded, undone or redone: a text's frame changes with no text event of its own)
                Event::TextChanged { document, .. }
                | Event::LayersChanged { document, .. }
                | Event::LayersReordered { document, .. }
                | Event::HistoryChanged { document, .. }
                    if Some(*document) == page =>
                {
                    texts = true;
                    self.pieces_layers = true;
                }
                Event::FontsReady { document, .. } if Some(*document) == page => {
                    let m = self.missing_now();
                    if let Some(o) = self.open.as_mut() {
                        o.missing = m;
                    }
                    self.refresh_cut(true);
                }
                // a removal's time, from its start to its result (the stroke's job, its model's load included), and
                // where it ran
                Event::JobFinished { command, end: JobEnd::Done { result }, .. } if command.contains("removeAi") || command.contains("inpaintAi") => {
                    let took = self.ai_since.take().map(ms).or(result["ms"].as_f64()).unwrap_or(0.0);
                    self.ai_ms.push(took);
                    self.ai_result = Some(result.clone());
                    self.ran.push((crate::tools::REMOVE_AI, took, crate::tools::place_of(result)));
                    if result.get("damage").is_some() {
                        self.strokes.one_done();
                    }
                }
                // (Buscar texto: a failure Capishot says only in its own status line, which isn't on the page; and nothing found)
                Event::JobFinished { command, end, .. } if command == "select.detectText" => {
                    self.pieces_said = match end {
                        JobEnd::Failed { error } => {
                            log::warn!("Buscar texto: {error}");
                            let e = error.to_lowercase();
                            // (the card failed under the model: from now on the processor reads, this time too if asked again)
                            #[cfg(not(target_arch = "wasm32"))]
                            if !self.pieces_cpu && (crate::textsearch::gpu_lost_said(&e) || e.contains("directml") || e.contains("dml")) {
                                crate::textsearch::mark_lost(&e);
                            }
                            let kind = if e.contains("download") {
                                "not here"
                            } else if e.contains("cancel") {
                                "cancelled"
                            } else if e.contains("onnx") || e.contains("model") || e.contains("load") {
                                "model"
                            } else {
                                "other"
                            };
                            crate::telemetry::record(crate::telemetry::Ev::new("flow").s("what", "text_pieces_failed").s("why", kind));
                            Some(format!("Buscar texto no pudo: {}", error.chars().take(160).collect::<String>()))
                        }
                        JobEnd::Done { result } if result["pieces"].as_array().is_some_and(Vec::is_empty) => Some("No encontró texto aquí".into()),
                        _ => None,
                    };
                }
                Event::JobFinished { command, end, .. } if command.contains("contentAwareFill") => {
                    let since = self.fill_job.take().map(|(_, t)| t);
                    match end {
                        JobEnd::Done { .. } => self.ran.push((crate::tools::CONTENT_FILL, since.map_or(0.0, ms), String::new())),
                        JobEnd::Failed { error } => self.saved = Some((false, format!("Rellenar según el contenido no pudo: {error}"))),
                        _ => {}
                    }
                }
                Event::JobFinished { command, end: JobEnd::Done { result }, .. } if command == crate::telemetry::WARM => {
                    log::info!("Manga LaMa loaded in {} ms on {}", result["ms"], result["device"]);
                }
                Event::JobFinished { command, end: JobEnd::Failed { error }, .. } if command == crate::telemetry::WARM => {
                    log::warn!("Manga LaMa's load: {error}");
                }
                Event::JobFinished { command, end: JobEnd::Failed { error }, .. } if command.contains("removeAi") => {
                    self.saved = Some((false, format!("Quitar con IA no pudo: {error}")));
                }
                _ => {}
            }
        }
        if ended || self.send_again > 0 && self.send_again < SEND_AGAIN {
            self.send_texts(client, ui.ctx());
        } else if texts || self.panel.texts_due {
            // (a control being dragged says its last value when it's let go; a text dragged on the canvas, or turned, says
            // where it is ten times a second, not each frame: each look reads every layer of the page)
            let dragging = ui.input(|i| i.pointer.primary_down()) && self.texts_looked.is_some_and(|t| t.elapsed() < LOOK_WHILE_DRAGGING);
            if self.panel.holding(ui.ctx()) || dragging {
                self.panel.texts_due = true;
                ui.ctx().request_repaint_after(LOOK_WHILE_DRAGGING);
            } else {
                self.panel.texts_due = false;
                self.texts_looked = Some(Instant::now());
                self.send_texts(client, ui.ctx());
            }
        }
        self.refresh_cut(false);
        while let Ok((id, a)) = self.dialog_rx.try_recv() {
            if let Some(i) = self.dialogs.iter().position(|(n, _)| *n == id) {
                let (_, d) = self.dialogs.remove(i);
                match a {
                    Answer::Files(f) => d.contents(f),
                    Answer::SaveTo(p) => d.save_to(p),
                    Answer::Cancel => d.cancel(),
                }
            }
        }
        window
    }

    /// Capishot completo (its whole interface, on the same documents) or the canvas alone.
    pub fn set_full(&mut self, full: bool, theme: FullTheme) {
        let o = self.cap.view.options_mut();
        o.full_theme = theme;
        // (the rulers as the person sets them in Capishot completo; back in the page, the canvas's own again)
        o.rulers = if full { None } else { Some(true) };
        // (the same with Mover: what the person picks in Capishot completo's bar stays there, the canvas moves one text)
        o.move_target = if full { None } else { Some(MoveTarget::Layer) };
        o.keys.routing = KeyRouting::WhenActive;
        self.full.store(full, Ordering::Relaxed);
        if full {
            // (what the page was when Capishot completo opened: anything painted there is sent against it)
            self.ensure_before();
        } else if self.retouched() {
            // (back to the page: what was done there goes at once)
            self.timer.force();
        }
        self.cap.set_mode(if full { Mode::Full } else { Mode::Embedded });
        ai_services(&mut self.cap.host, full);
        self.pieces_cpu = false;
        // (Paint mask, then run is Capishot completo's: its Run button isn't on the page, Pincel IA would only paint)
        if !full {
            // (nor does its Result stay: on the page the clean goes on `_fondo`, the one layer that reaches the server)
            CLEAN_ON_THE_LAYER.clone_into(&mut self.cap.view.app_mut().ui.tool_options.clean_output);
            photocraft_ui_egui::remove_mask_ui::set_mask_mode(self.cap.view.app_mut(), photocraft_ui_egui::state::Tool::RemoveAi, false);
        }
    }

    /// The canvas among `n` panes: the rulers only alone (the panes must line up); the keys its own with the pointer
    /// over any pane, never over the side panel or the bars (nor, as always, with a field holding the keyboard).
    pub fn among_panes(&mut self, n: usize, over_panes: bool) {
        let o = self.cap.view.options_mut();
        o.rulers = Some(n == 1);
        o.keys.routing = if n > 1 && over_panes { KeyRouting::Always } else { KeyRouting::WhenActive };
    }

    /// How many texts the open page has in language `lang`, as the documents have them now.
    pub fn texts_in(&self, lang: &str) -> usize {
        let pre = format!("lang_{lang}/");
        self.open.as_ref().map_or(0, |o| o.texts.values().filter(|t| t.path.starts_with(&pre)).count())
    }

    /// After the canvas's frame: its camera noted when it's the fit's (a document new here fits itself); a canvas of
    /// another size fits again.
    fn keep_fit(&mut self, size: egui::Vec2) {
        let Some(d) = self.shown() else { return };
        // (the page built again: its place, now that its view exists)
        if let Some(i) = self.place_after.iter().position(|(doc, _)| *doc == d)
            && self.cap.view.camera(d).is_some()
        {
            let (_, c) = self.place_after.remove(i);
            self.cap.view.set_camera(d, CameraChange::Set { zoom: Some(c.zoom), center: Some(c.center), rotation: Some(c.rotation) });
            self.fit = Fitted { doc: Some(d), size, camera: None, asked: false };
            return;
        }
        let cam = self.cap.view.camera(d);
        if self.fit.doc != Some(d) {
            self.fit = Fitted { doc: Some(d), size, camera: cam, asked: false };
            return;
        }
        if std::mem::take(&mut self.fit.asked) {
            self.fit.camera = cam;
        }
        if self.fit.size != size {
            self.fit.size = size;
            if self.fit.camera.is_some() && self.fit.camera == cam {
                self.cap.view.set_camera(d, CameraChange::Fit);
                self.fit.asked = true;
            }
        }
    }

    pub fn full(&self) -> bool {
        self.cap.mode() != Mode::Embedded
    }

    /// The type tool is in hand: the arrows and the letters are the editor's.
    pub fn typing(&self) -> bool {
        self.typing.load(Ordering::Relaxed)
    }

    /// A text is being written in the canvas: the letters are its.
    pub fn writing(&self) -> bool {
        self.writing.load(Ordering::Relaxed)
    }

    /// A picker of Capishot's answered by the system's, off the frame.
    fn file_dialog(&mut self, d: FileDialog, ctx: &egui::Context) {
        self.dialog_n += 1;
        let (id, tx, ctx) = (self.dialog_n, self.dialog_tx.clone(), ctx.clone());
        let req = d.request().clone();
        self.dialogs.push((id, d));
        platform::spawn(async move {
            let a = match req {
                FileRequest::Open { extensions, .. } => {
                    let exts: Vec<String> =
                        extensions.unwrap_or_else(|| ["psd", "psb", "png", "jpg", "jpeg", "webp", "tif", "tiff"].map(String::from).to_vec());
                    let refs: Vec<&str> = exts.iter().map(String::as_str).collect();
                    match platform::pick_one("Abrir en Capishot", "Imágenes", &refs).await {
                        Some(Ok(f)) => Answer::Files(vec![f]),
                        _ => Answer::Cancel,
                    }
                }
                FileRequest::Save { suggested } => match platform::save_path("Guardar desde Capishot", &suggested).await {
                    Some(p) => Answer::SaveTo(p),
                    None => Answer::Cancel,
                },
                _ => Answer::Cancel,
            };
            let _ = tx.send((id, a));
            ctx.request_repaint();
        });
    }

    /// Opens page `key` at `stamp` unless it is open or on its way: the kit and the pictures downloaded together and
    /// decoded off the frame, the work's fonts read alongside.
    /// A new stamp of the open page (another person's, an agent's or a job's save) taken in place when the kit's
    /// structure is the same (liveops.rs plan): its texts edited, its new pictures downloaded and swapped in.
    /// `data`: the page as the server has it now.
    pub fn want(&mut self, client: &Client, ctx: &egui::Context, key: &str, stamp: u64, urls: Urls, data: Option<&crate::api::PageData>) {
        self.on_page(client, ctx, key);
        let here = |k: &str, s: u64| k == key && s == stamp;
        // (the page's layers unknown when it was built, its data behind: the first data of that stamp is its base)
        if let Some(o) = self.open.as_mut().filter(|o| here(&o.key, o.stamp) && o.shape.groups.is_empty())
            && let Some(d) = data.filter(|d| d.status.as_ref().is_some_and(|s| s.stamp == stamp))
            && let Some(l) = &d.layers
        {
            o.shape = crate::liveops::Shape::of(l);
            o.sigs = d.views.clone();
        }
        // (back on the page that is open with another still on its way: that one must not replace it when it arrives)
        if self.open.as_ref().is_some_and(|o| here(&o.key, o.stamp)) {
            self.loading = self.loading.take().filter(|(k, s)| here(k, *s));
            return;
        }
        // (a new stamp of this page, while a job holds its document: looked at when it ends. The model's reading wouldn't survive it)
        if self.open.as_ref().is_some_and(|o| o.key == key) && self.job_on_the_page() {
            return;
        }
        if self.loading.as_ref().is_some_and(|(k, s)| here(k, *s)) || self.failed.as_ref().is_some_and(|(k, s, _)| here(k, *s)) {
            return;
        }
        let shape = data.and_then(|d| d.layers.as_ref()).map(crate::liveops::Shape::of);
        if self.open.as_ref().is_some_and(|o| o.key == key) {
            // (the page's data a step behind its stamp: it comes in a moment)
            let Some(d) = data.filter(|d| d.status.as_ref().is_some_and(|s| s.stamp >= stamp)) else { return };
            // (the page at another size: built again, the only change a stamp can't take in place)
            let resized = d.up_size.is_some_and(|s| self.page_size().is_some_and(|now| now != (s[0], s[1])));
            if !resized && self.update(client, ctx, stamp, shape.clone().unwrap_or_default(), &d.views, &urls) {
                return;
            }
        }
        if let Some(o) = self.open.as_ref().filter(|o| o.key == key) {
            self.replaced = Some(o.last_plan.clone());
        }
        // (the documents will be replaced: a change of the person's not looked at yet goes now, and the retouches not
        // sent, from the ones still open; a text being typed too)
        self.send_texts(client, ctx);
        if self.retouched() {
            self.save_clean(client, ctx);
        }
        if self.new_text.is_some() {
            self.end_typing();
            self.follow_new_text();
            self.send_texts(client, ctx);
        }
        self.asked = Some((shape.unwrap_or_default(), data.map_or(Value::Null, |d| d.views.clone()), urls.up.is_some()));
        self.loading = Some((key.to_string(), stamp));
        // (read ahead, or on its way: no download)
        if self.ahead.get(key).is_some_and(|a| a.urls == urls) {
            self.ahead_asked = Some((key.to_string(), stamp));
            self.take_ahead(client, ctx);
            return;
        }
        let (c, tx, ctx, key, known) = (client.clone(), self.tx.clone(), ctx.clone(), key.to_string(), self.fonts_known.clone());
        platform::spawn(async move {
            let t = Instant::now();
            let (fonts, got) = futures_util::join!(page_fonts(&c, &urls.fonts, &known), download(&c, &urls));
            let download = ms(t);
            let decoded = got.and_then(|p| off_frame(move || decode(&p)));
            let _ = tx.send((key, stamp, decoded, download, Some(fonts)));
            ctx.request_repaint();
        });
    }

    /// A job of the person's runs on the open page (Manga LaMa's load is on no page).
    fn job_on_the_page(&self) -> bool {
        let reading = self.pending.as_ref().and_then(|p| p.job);
        self.cap.host.jobs().iter().any(|j| j.command != crate::telemetry::WARM && Some(j.job) != reading)
    }

    /// `key` is the page on screen. Leaving another: what the person did on it goes now and its documents stay aside (read by
    /// nothing, kept for a way back until the next page's are built). Back on it: they're the open ones again. A page asked
    /// for now starts its clock, and what waited for the last one's documents is forgotten.
    pub fn on_page(&mut self, client: &Client, ctx: &egui::Context, key: &str) {
        if self.opening.as_ref().is_none_or(|(k, _)| k != key) {
            self.opening = Some((key.to_string(), Instant::now()));
            self.first_picture = None;
            self.after_open = AfterOpen::default();
            self.paste = None;
            self.link_arm = None;
            self.late_fonts.clear();
        }
        if self.open.as_ref().is_some_and(|o| o.key != key) {
            self.pieces_merged.clear();
            self.send_texts(client, ctx);
            if self.retouched() {
                self.save_clean(client, ctx);
            }
            if self.new_text.is_some() {
                self.end_typing();
                self.follow_new_text();
                self.send_texts(client, ctx);
            }
            // (a tool in hand was for that page; the view it belongs to comes back with its documents)
            self.clean_tool = None;
            let _ = self.cap.host.set_tool("hand");
            if let Some(old) = self.aside.take() {
                self.close_docs(&old);
            }
            self.aside = self.open.take();
        }
        if self.open.is_none() && self.aside.as_ref().is_some_and(|o| o.key == key) {
            self.open = self.aside.take();
            if let Some(o) = self.open.as_mut() {
                // (it shows again on the next `show`, as it was)
                o.view = String::new();
            }
        }
    }

    /// When the page's first picture got on screen (ms since it was asked for).
    pub fn first_picture(&self) -> Option<f64> {
        self.first_picture
    }

    /// The open page's document not complete on screen yet (Capishot draws a big one in pieces over its first frames,
    /// the rest see-through: a 4x page showed a checkerboard for ten seconds): the server's picture stands over it.
    pub fn live_incomplete(&self) -> bool {
        self.open.as_ref().is_some_and(|o| o.ready.is_none() && o.opened_at.elapsed() < std::time::Duration::from_secs(30))
    }

    /// The page's first picture is on screen.
    pub fn picture_shown(&mut self) {
        if self.first_picture.is_none() {
            self.first_picture = self.opening.as_ref().map(|(_, t)| ms(*t));
        }
    }

    /// The person's zoom and pan on the page's picture, now on its documents (`zoom`: device pixels per page pixel; `center`:
    /// the page's point in the middle of the canvas).
    pub fn carry_view(&mut self, zoom: f32, center: [f32; 2]) {
        let Some((raw, page)) = self.open.as_ref().map(|o| (o.raw, o.page)) else { return };
        let (Some(a), Some(b)) = (doc_size(&self.cap.host, page), doc_size(&self.cap.host, raw)) else { return };
        let k = a[0] as f32 / b[0].max(1) as f32;
        let at = |doc: DocumentId, zoom: f32, center: [f32; 2]| (doc, capishot_host::view::Camera { zoom, center, rotation: 0.0 });
        self.place_after = vec![at(page, zoom, center), at(raw, zoom * k, [center[0] / k, center[1] / k])];
    }

    /// The pages around the open one read ahead, nearest first, one at a time, and only those kept: `want`, in that order,
    /// each with its URLs (a new stamp: new URLs, read again).
    pub fn read_ahead(&mut self, client: &Client, ctx: &egui::Context, want: &[(String, Urls)]) {
        self.ahead.retain(|k, a| want.iter().any(|(w, u)| w == k && *u == a.urls));
        if self.ahead.values().any(|a| a.read.is_none()) {
            return;
        }
        // (a big page's neighbour isn't read ahead without room for it beside the open one: at 4x a page is about 2 GB
        // at its peak, and the two together ran a 16 GB PC out of memory)
        let room = self.page_size().is_none_or(|(w, h)| platform::free_mb().is_none_or(|f| f > 2 * platform::page_needs_mb(w, h) + 1024));
        if !room {
            self.ahead.clear();
            return;
        }
        let Some((key, urls)) = want.iter().find(|(k, _)| !self.ahead.contains_key(k)).cloned() else { return };
        self.ahead.insert(key.clone(), Ahead { urls: urls.clone(), read: None });
        let (c, tx, ctx) = (client.clone(), self.ahead_tx.clone(), ctx.clone());
        platform::spawn(async move {
            let t = Instant::now();
            let got = download(&c, &urls).await;
            let took = ms(t);
            let read = got.and_then(|p| off_frame(move || decode(&p)));
            let _ = tx.send((key, urls.kit, read, took));
            ctx.request_repaint();
        });
    }

    /// Someone's text ops on `key` since it was read (they aren't in what was read, and its stamp comes later): read again.
    pub fn forget_ahead(&mut self, key: &str) {
        self.ahead.remove(key);
    }

    /// Off the page: nothing kept for it.
    pub fn no_ahead(&mut self) {
        self.ahead.clear();
    }

    /// How many pages are read and waiting.
    pub fn ahead_ready(&self) -> usize {
        self.ahead.values().filter(|a| a.read.is_some()).count()
    }

    /// The page asked, if its read is here: on as if it just arrived (the work's fonts are read from their cache then).
    fn take_ahead(&mut self, client: &Client, ctx: &egui::Context) {
        let Some((key, stamp)) = self.ahead_asked.clone().filter(|a| self.loading.as_ref() == Some(a)) else { return };
        if !self.ahead.get(&key).is_some_and(|a| a.read.is_some()) {
            return;
        }
        self.ahead_asked = None;
        let Some((families, decoded, took)) = self.ahead.remove(&key).and_then(|a| a.read.map(|(d, t)| (a.urls.fonts, d, t))) else { return };
        let (c, tx, ctx, known) = (client.clone(), self.tx.clone(), ctx.clone(), self.fonts_known.clone());
        platform::spawn(async move {
            let fonts = page_fonts(&c, &families, &known).await;
            let _ = tx.send((key, stamp, decoded, took, Some(fonts)));
            ctx.request_repaint();
        });
    }

    /// A page decoded: its documents made in the editor in place of the open page's, hidden, the work's fonts held
    /// by its page document. -> the page opened.
    pub fn receive(&mut self, client: &Client, ctx: &egui::Context) -> bool {
        self.receive_pictures();
        self.take_late_fonts(ctx);
        self.fetch_missing(client, ctx);
        self.missing_again();
        while let Ok((key, kit, read, took)) = self.ahead_rx.try_recv() {
            if let Some(a) = self.ahead.get_mut(&key).filter(|a| a.urls.kit == kit) {
                a.read = Some((read, took));
            }
        }
        self.take_ahead(client, ctx);
        // (a page whose PSD was being read: built now if the read is done)
        let mut opened = self.land_pending(client, ctx);
        // (this page built again, on its way since before a job took its document: when the job ends)
        let same_page = self.open.as_ref().is_some_and(|o| self.loading.as_ref().is_some_and(|(k, _)| *k == o.key));
        if same_page && self.job_on_the_page() {
            return opened;
        }
        while let Ok((key, stamp, decoded, download, fonts)) = self.rx.try_recv() {
            if self.loading.as_ref().is_none_or(|(k, s)| *k != key || *s != stamp) {
                continue;
            }
            let asked = self.asked.take().unwrap_or_default();
            // (another page's read under way: dropped, its document closed when it comes)
            if let Some(p) = self.pending.take() {
                self.drop_pending(*p);
            }
            match decoded {
                Err(e) => {
                    self.loading = None;
                    self.failed = Some((key, stamp, e));
                }
                Ok(mut d) => {
                    let before: Vec<DocumentId> = self.cap.host.documents().into_iter().map(|x| x.id).collect();
                    let kit = std::mem::take(&mut d.kit);
                    let opts = OpenOptions { name: Some("page.psd".into()), hidden: true };
                    // (made off the frame: taken in at once; else read from the kit as a job)
                    let started = match d.page_doc.take() {
                        Some(snap) => self.cap.host.open_snapshot(&snap, opts).map(|o| capishot_host::Started::Done(json!({"document": o.document.0}))),
                        None => self.cap.host.start_open(kit, opts),
                    };
                    match started {
                        Ok(started) => {
                            let (job, done) = match started {
                                capishot_host::Started::Job(j) => (Some(j), None),
                                capishot_host::Started::Done(v) => (None, v["document"].as_u64().map(DocumentId)),
                            };
                            self.pending = Some(Box::new(Pending { key, stamp, job, done, before, decoded: d, download, fonts, asked }));
                        }
                        Err(e) => {
                            self.loading = None;
                            self.failed = Some((key, stamp, e.to_string()));
                        }
                    }
                }
            }
        }
        opened |= self.land_pending(client, ctx);
        opened
    }

    /// The rest of the work's fonts (what a new text or a tag may take), after the page: nothing waits for them.
    fn fonts_to_come(&mut self, client: &Client, ctx: &egui::Context, key: &str, had: &crate::fonts::Loaded) {
        let (c, tx, ctx, known, key) = (client.clone(), self.late_tx.clone(), ctx.clone(), self.fonts_known.clone(), key.to_string());
        let had: Vec<String> = had.files.iter().map(|f| f.name.clone()).collect();
        platform::spawn(async move {
            let work = key.split('/').next().unwrap_or_default().to_string();
            match crate::fonts::load_rest(&c, &work, &had, &known).await {
                Ok(l) => {
                    let _ = tx.send((key, l));
                    ctx.request_repaint();
                }
                Err(e) => log::warn!("the rest of the fonts of {work}: {e}"),
            }
        });
    }

    /// A family the page's texts use that it didn't get with it, though the library has it (the page's list of fonts read
    /// before the server's copy took a font just given to a text, a stamp's change in place, someone's op): asked for, once
    /// a page; it draws its texts when it comes.
    fn fetch_missing(&mut self, client: &Client, ctx: &egui::Context) {
        let Some(o) = self.open.as_ref().filter(|o| !o.missing.is_empty()) else { return };
        let lib = self.panel.lib.ready().map(|l| &l.families);
        let mut files: Vec<String> = o
            .missing
            .iter()
            .flat_map(|m| m.fonts.iter())
            .filter_map(|f| lib.and_then(|l| crate::textstyle::file_of(f, l)).or_else(|| crate::textstyle::file_of(f, &o.families)))
            .collect();
        files.sort();
        files.dedup();
        for f in files {
            self.panel.fetch_font(client, ctx, &f);
        }
    }

    /// While texts are drawn in a fallback face, they're looked at again once a second: a font that came without its
    /// FontsReady reaching the page (one that ended while the documents were being swapped) still clears them.
    fn missing_again(&mut self) {
        if self.open.as_ref().is_none_or(|o| o.missing.is_empty()) || self.missing_seen.is_some_and(|t| t.elapsed() < Duration::from_secs(1)) {
            return;
        }
        self.missing_seen = Some(Instant::now());
        let m = self.missing_now();
        let Some(o) = self.open.as_mut().filter(|o| o.missing != m) else { return };
        o.missing = m;
        self.refresh_cut(true);
    }

    /// The fonts that came after the page, one a frame: a page with many isn't held up by them.
    fn take_late_fonts(&mut self, ctx: &egui::Context) {
        let here = self.open.as_ref().map(|o| o.key.clone());
        while let Ok((key, l)) = self.late_rx.try_recv() {
            if here.as_deref() == Some(key.as_str()) {
                self.late_fonts.extend(l.files);
                if let Some(o) = self.open.as_mut() {
                    o.fonts_failed.extend(l.failed);
                }
            }
        }
        let Some(page) = self.open.as_ref().filter(|o| o.ready.is_some()).map(|o| o.page) else { return };
        if let Some(f) = self.late_fonts.pop() {
            let file = capishot_host::fonts::FontFile::new(f.name, f.bytes).with_aliases(f.names);
            match self.cap.host.add_document_fonts(page, vec![file]) {
                Ok((got, _)) => crate::fonts::say_refused(&got),
                Err(e) => log::warn!("a font of the work: {e}"),
            }
            ctx.request_repaint();
        }
    }

    /// The decoded page put in the editor: the raw and the kit opened hidden, the page document made, the work's
    /// fonts given to it. -> (raw, page, its views, the decode's ms).
    /// The waiting page, once Capishot has read its PSD: the page before closed, the raw and the page put in, the place,
    /// the tool and what waited put back. -> a page was opened.
    fn land_pending(&mut self, client: &Client, ctx: &egui::Context) -> bool {
        let Some(p) = self.pending.as_ref() else { return false };
        // (nothing on screen draws Capishot's view, which finishes its jobs: finished here)
        if self.shown().is_none() {
            let _ = self.cap.host.poll();
        }
        let page = match (p.done, p.job) {
            (Some(d), _) => Some(d),
            (None, Some(j)) if self.cap.host.jobs().iter().any(|s| s.job == j) => return false,
            _ => self.cap.host.documents().into_iter().map(|x| x.id).find(|id| !p.before.contains(id)),
        };
        let p = *self.pending.take().expect("there");
        self.loading = None;
        let Some(page) = page else {
            self.failed = Some((p.key, p.stamp, "No se pudo leer el PSD de la página.".into()));
            return false;
        };
        let Pending { key, stamp, decoded, download, fonts, asked, .. } = p;
        let t = Instant::now();
        // (the same page built again: the person's place on it stays)
        let place = self.open.as_ref().filter(|o| o.key == key).map(|o| (self.cap.view.camera(o.raw), self.cap.view.camera(o.page)));
        let was_size = self.open.as_ref().filter(|o| o.key == key).and_then(|_| self.page_size());
        // (and the tool in hand; a retouch made while this was on its way goes first)
        let hand = self.open.as_ref().filter(|o| o.key == key).map(|o| (self.clean_tool, self.text_tool(), o.view.clone()));
        // (Selección de texto's pieces too: they belong to the document, not to the page)
        let pieces = self.open.as_ref().filter(|o| o.key == key).and_then(|_| self.cap.host.session().text_detection());
        if self.retouched() {
            self.save_clean(client, ctx);
        }
        // (a click with an entry waiting: for these documents, it stays through `close`)
        let armed = (self.paste.take(), self.link_arm.take());
        let count = decoded.count;
        self.close();
        match self.install_read(decoded, page, fonts.as_ref(), asked.2) {
            Ok((raw, page, views, decode_ms)) => {
                (self.paste, self.link_arm) = armed;
                if let Some((r, p)) = place {
                    // (the page at another size: the same place on it, as big on the screen)
                    let width_of = |e: &Self, d: DocumentId| e.cap.host.documents().into_iter().find(|x| x.id == d).map(|x| x.width as f64);
                    let k = match (was_size, width_of(self, page)) {
                        (Some((w0, _)), Some(w1)) if w0 > 0 => (w1 / f64::from(w0)) as f32,
                        _ => 1.0,
                    };
                    self.place_after.clear();
                    for (d, c, k) in [(raw, r, 1.0), (page, p, k)] {
                        if let Some(mut c) = c {
                            c.zoom /= k;
                            c.center = [c.center[0] * k, c.center[1] * k];
                            self.place_after.push((d, c));
                        }
                    }
                }
                let fonts = fonts.unwrap_or_default();
                let key_now = key.clone();
                self.fonts_to_come(client, ctx, &key, &fonts);
                self.open = Some(Open {
                    key,
                    stamp,
                    raw,
                    page,
                    views,
                    view: String::new(),
                    ms: Timing {
                        picture: self.first_picture,
                        live: self.opening.as_ref().filter(|(k, _)| *k == key_now).map_or(0.0, |(_, at)| ms(*at)),
                        kit: count.kit_ms,
                        parts: count.parts,
                        hits: count.hits,
                        font_files: fonts.files.len() as u32,
                        download,
                        fonts: fonts.ms,
                        decode: decode_ms,
                        build: ms(t),
                        first_frame: None,
                        final_frame: None,
                    },
                    switch_ms: 0.0,
                    missing: vec![],
                    fonts_failed: fonts.failed,
                    families: fonts.families,
                    shape: asked.0,
                    sigs: asked.1,
                    up: asked.2,
                    touched: HashSet::new(),
                    seen: HashSet::new(),
                    in_place: (0, 0),
                    last_plan: None,
                    stale: false,
                    texts: HashMap::new(),
                    sent_ops: 0,
                    ready: None,
                    opened_at: Instant::now(),
                    prewarmed: false,
                    views_ready: HashSet::new(),
                    views_asked: HashMap::new(),
                    ahead: HashSet::new(),
                });
                let m = self.missing_now();
                self.fondo_rev = self.fondo_pixel_rev();
                if let Some(o) = self.open.as_mut() {
                    o.missing = m;
                }
                self.snap_texts();
                // (what the server hasn't taken yet of this page is still the person's: the page as they left it)
                let waiting = self.open.as_ref().map_or(vec![], |o| self.unsent.of(&o.key));
                self.apply_ops(&waiting);
                self.lay_kept(ctx);
                if let Some((clean, text, view)) = hand {
                    let r = match (clean, text) {
                        (Some(t), _) => self.set_clean_tool(Some(t)),
                        (_, Some(t)) => self.set_text_tool(Some(t), &view),
                        _ => Ok(()),
                    };
                    if let Err(e) = r {
                        log::warn!("the tool in hand: {e}");
                    }
                }
                if let Some(d) = pieces.filter(|d| self.page_size().is_some_and(|(w, h)| (w as usize, h as usize) == (d.width, d.height))) {
                    self.cap.host.session_mut().set_text_detection(d);
                }
                self.after_open();
                // (`after_open` leaves a language's group active: a tool of the clean view works on `_fondo`)
                if self.clean_tool.is_some()
                    && let Err(e) = self.clean_ready()
                {
                    log::warn!("the clean view again: {e}");
                }
                true
            }
            Err(e) => {
                self.failed = Some((key, stamp, e));
                false
            }
        }
    }

    /// A read dropped (another page asked for meanwhile): stopped, or its document closed.
    fn drop_pending(&mut self, p: Pending) {
        if let Some(j) = p.job {
            self.cap.host.cancel(j);
        }
        if let Some(d) = p.done {
            let _ = self.cap.host.close(d, true);
        }
    }

    fn install_read(&mut self, d: Decoded, page: DocumentId, fonts: Option<&crate::fonts::Loaded>, up: bool) -> Result<(DocumentId, DocumentId, Vec<String>, f64), String> {
        let h = &mut self.cap.host;
        // (the raw's document made off the frame: taken in at once)
        let raw_opts = OpenOptions { name: Some("raw.png".into()), hidden: true };
        let opened = match &d.raw_doc {
            Some(snap) => h.open_snapshot(snap, raw_opts),
            None => h.open_rgba(&d.raw.img(), raw_opts),
        };
        let raw = match opened {
            Ok(o) => o.document,
            Err(e) => {
                let _ = h.close(page, true);
                return Err(e.to_string());
            }
        };
        if let Some(f) = fonts.filter(|f| !f.files.is_empty()) {
            // (a name the manifest gives a file that its own families don't: the file answers to it too)
            let files = f.files.iter().map(|x| capishot_host::fonts::FontFile::new(x.name.clone(), x.bytes.clone()).with_aliases(x.names.clone())).collect();
            match h.add_document_fonts(page, files) {
                Ok((got, _)) => crate::fonts::say_refused(&got),
                Err(e) => log::warn!("the work's fonts: {e}"),
            }
        }
        // (no clean view yet: the base is what gets cleaned, the first retouch starts it)
        let pics = if d.built { (None, None) } else { (d.clean.as_ref().or(Some(&d.base)), Some(&d.base)) };
        match make_page(&mut self.cap.host, page, pics.0, pics.1, up) {
            Ok((_, views)) => Ok((raw, page, views, d.ms)),
            Err(e) => {
                let _ = self.cap.host.close(raw, true);
                let _ = self.cap.host.close(page, true);
                Err(e)
            }
        }
    }

    /// The page's type layers drawn in a fallback face (Capishot's fonts check: the families missing, each type
    /// layer that uses one).
    fn missing_now(&self) -> Vec<crate::fonts::Missing> {
        let Some(o) = self.open.as_ref() else { return vec![] };
        let Ok(r) = self.cap.host.fonts_ready(o.page) else { return vec![] };
        if r.missing.is_empty() {
            return vec![];
        }
        let families: Vec<String> = r.missing.iter().map(|m| m.family.clone()).collect();
        let tree = self.cap.host.inspect(o.page, InspectOptions::default()).map(|i| i["layers"].clone()).unwrap_or_default();
        crate::fonts::missing(&tree, &families)
    }

    /// The page's texts as they are now taken as the server's (after the page was built, ops applied, texts edited
    /// from the server): the next change measured from them is the person's.
    fn snap_texts(&mut self) {
        let Some(page) = self.open.as_ref().map(|o| o.page) else { return };
        let now = self.texts_of(page);
        if let Some(o) = self.open.as_mut() {
            o.texts = now;
        }
        self.panel.texts_gen += 1;
    }

    /// Only `layers` of the page's texts taken as the server's (what an op or a stamp just changed in them): a change of
    /// the person's on any other, not looked at yet, still goes out.
    fn snap_layers(&mut self, layers: &HashSet<String>) {
        let Some(page) = self.open.as_ref().map(|o| o.page) else { return };
        let now = self.texts_of(page);
        self.panel.texts_gen += 1;
        let Some(o) = self.open.as_mut() else { return };
        o.texts.retain(|id, s| now.contains_key(id) || !layers.contains(&s.path));
        for (id, s) in now {
            if layers.contains(&s.path) {
                o.texts.insert(id, s);
            }
        }
    }

    /// The page document's texts now (their transform and shape need the styles).
    pub(crate) fn texts_of(&self, page: DocumentId) -> HashMap<u64, Snap> {
        texts_on(&self.cap.host, page)
    }

    /// The person's changes to the page's texts since the last look, as live ops kept until the server takes them
    /// (the server tells the others and the agents; their echo is not applied again here).
    pub fn send_texts(&mut self, client: &Client, ctx: &egui::Context) {
        // (Buscar fuente's preview is this PC's until it's chosen)
        if self.panel.find.previewed.is_some() {
            return;
        }
        let Some(page) = self.open.as_ref().map(|o| o.page) else { return };
        self.opacity_mirror();
        let mut now = self.texts_of(page);
        if let Some((layer, _)) = &self.new_text {
            now.remove(layer);
        }
        // (the size these ops' numbers are in: one that waits past a change of size lands right, liveops::at_size)
        let sized = self.page_size().map(|s| [s.0, s.1]);
        let Some(o) = self.open.as_mut() else { return };
        // (a text just made isn't laid out until its frame, and the server refuses it without a size: it goes next frame)
        self.send_again = if hold_unlaid(&o.texts, &mut now) { self.send_again.saturating_add(1) } else { 0 };
        let fresh: Vec<u64> = now.keys().filter(|id| !o.texts.contains_key(id)).copied().collect();
        let mut ops = text_ops(&o.texts, &now);
        let masked = crate::opacity::mask_changes(&o.texts, &now);
        o.texts = now;
        if !masked.is_empty() {
            ops.extend(self.mask_ops(page, &masked));
        }
        if ops.is_empty() {
            return;
        }
        // (a new text takes the page's masks that take every text, or it)
        if !fresh.is_empty() && !self.masks_on_page().is_empty() {
            self.apply_masks(Some(&fresh));
        }
        self.panel.texts_gen += 1;
        let Some(o) = self.open.as_mut() else { return };
        for op in ops.iter_mut() {
            self.op_n += 1;
            let id = format!("{}#{}", self.run, self.op_n);
            o.seen.insert(id.clone());
            op["op"] = json!(id);
            op["page"] = json!(o.key);
            if let Some(s) = sized {
                op["size"] = json!(s);
            }
        }
        o.sent_ops += ops.len();
        // (their changes are what the documents show: the next stamp finds them here)
        o.touched.extend(ops.iter().filter_map(|op| op["layer"].as_str().map(str::to_string)));
        let far: Vec<Value> = ops.iter().filter(|op| goes_ahead(op)).cloned().collect();
        o.ahead.extend(told_layers(&far));
        let key = o.key.clone();
        self.link_pasted(&ops);
        self.load_unsent(client);
        self.unsent.push(&key, ops);
        platform::save_kept("unsent", client.base(), &self.unsent.to_json());
        self.send_unsent(client, ctx);
    }

    /// The ops kept by an earlier run of the app, once.
    fn load_unsent(&mut self, client: &Client) {
        if !std::mem::replace(&mut self.unsent_loaded, true)
            && let Some(j) = platform::load_kept("unsent", client.base())
        {
            let mut kept = crate::unsent::Unsent::from_json(&j);
            for (page, ops) in std::mem::take(&mut self.unsent).drain() {
                kept.push(&page, ops);
            }
            self.unsent = kept;
        }
    }

    /// Each frame, on every screen: the server's answer to the texts' post on its way, and the next post when it's due.
    pub fn send_unsent(&mut self, client: &Client, ctx: &egui::Context) {
        self.server_base = client.base().to_string();
        self.gen_tick(client, ctx);
        self.regen_tick(client, ctx);
        self.send_clean(client, ctx);
        self.load_unsent(client);
        let now = Instant::now();
        while let Ok(r) = self.ops_rx.try_recv() {
            let status = r.as_ref().err().map(|e| e.status);
            let answer = crate::unsent::Answer::of(status);
            if self.unsent.answered(answer, now) {
                self.told.push((false, "Textos guardados".into()));
            }
            self.told_saved |= answer == crate::unsent::Answer::Taken;
            if answer != crate::unsent::Answer::Later {
                platform::save_kept("unsent", client.base(), &self.unsent.to_json());
            }
            if let (crate::unsent::Answer::Refused, Err(e)) = (answer, &r) {
                self.told.push((true, format!("El servidor rechazó un cambio de texto: {e}")));
            }
        }
        if self.unsent.waiting() {
            ctx.request_repaint_after(crate::unsent::RETRY);
        }
        let Some((key, ops)) = self.unsent.next(now) else { return };
        let Some((p, ch, pg)) = crate::pagestate::split_key(&key) else {
            self.unsent.answered(crate::unsent::Answer::Refused, now);
            return;
        };
        let (c, tx, ctx) = (client.clone(), self.ops_tx.clone(), ctx.clone());
        platform::spawn(async move {
            let _ = tx.send(c.post_ops(&p, &ch, &pg, &Value::Array(ops)).await);
            ctx.request_repaint();
        });
    }

    /// A pasted entry's layer made (the paste, a redo) or gone (an undo): its entry linked to it or unlinked.
    /// A text just laid on the page: its entry linked when it goes out as made, and back with its undo, like a paste.
    pub fn link_when_made(&mut self, lang: &str, entry: String, layer: &str) {
        self.pasted.retain(|(l, e, at)| *e != entry && !(l == lang && at == layer));
        self.pasted.push((lang.to_string(), entry, layer.to_string()));
    }

    fn link_pasted(&mut self, ops: &[Value]) {
        // (in the write that links the new texts: alone, the server could take a new text for one of these)
        if ops.iter().any(|op| op["kind"] == "create") {
            self.links.append(&mut self.loose_links);
        }
        for op in ops {
            let made = match op["kind"].as_str() {
                Some("create") => true,
                Some("delete") => false,
                _ => continue,
            };
            let layer = op["layer"].as_str().unwrap_or_default();
            for (lang, entry, _) in self.pasted.iter().filter(|(_, _, l)| l == layer) {
                self.links.push((lang.clone(), entry.clone(), made.then(|| layer.to_string())));
            }
        }
    }

    /// The page's masks (masks.rs) as the page data said them, once per page (after that, its ops and the person's changes).
    pub fn masks_of_page(&mut self, key: &str, from_data: &[crate::masks::TextMask]) {
        if self.masks_key != key {
            self.masks_key = key.to_string();
            self.masks = from_data.to_vec();
            self.mask_tool = Default::default();
        }
    }

    pub fn masks_on_page(&self) -> &[crate::masks::TextMask] {
        if self.open.as_ref().is_some_and(|o| o.key == self.masks_key) { &self.masks } else { &[] }
    }

    /// The masks laid on the page's texts (`only`: these layers; None: all), each its vector mask or none, outside the undo
    /// history: the masks' op says them to the server and the others.
    pub fn apply_masks(&mut self, only: Option<&[u64]>) {
        let Some(size) = self.page_size().map(|(w, h)| [f64::from(w), f64::from(h)]) else { return };
        let tree = match self.page_cmd("document.inspect", json!({})) {
            Ok(i) => i["layers"].clone(),
            Err(e) => return log::warn!("{e}"),
        };
        let list = self.masks.clone();
        let mut steps = vec![];
        for g in tree.as_array().into_iter().flatten().filter(|g| g["name"].as_str().is_some_and(|n| n.starts_with("lang_"))) {
            let gname = g["name"].as_str().unwrap_or_default();
            for t in g["children"].as_array().into_iter().flatten().filter(|t| t["kind"] == "Type") {
                if only.is_some_and(|o| !t["id"].as_u64().is_some_and(|id| o.contains(&id))) {
                    continue;
                }
                let path = format!("{gname}/{}", t["name"].as_str().unwrap_or_default());
                steps.extend(crate::masks::commands(&list, &t["id"], &path, size, t["hasVectorMask"] == true));
            }
        }
        for (cmd, q) in steps {
            if let Err(e) = self.page_cmd(cmd, q) {
                log::warn!("a text's mask: {e}");
            }
        }
    }

    /// The person changed the page's masks: laid on the texts here and said to the server.
    pub fn masks_changed(&mut self, list: Vec<crate::masks::TextMask>, client: &Client, ctx: &egui::Context) {
        self.masks = list;
        self.apply_masks(None);
        let op = crate::masks::op(&self.masks);
        self.send_page_ops(client, ctx, vec![op]);
    }

    /// Ops of the open page that aren't the texts' diff (the masks), on their way like those: kept until the server takes them.
    pub fn send_page_ops(&mut self, client: &Client, ctx: &egui::Context, mut ops: Vec<Value>) {
        let sized = self.page_size().map(|s| [s.0, s.1]);
        let Some(o) = self.open.as_mut() else { return };
        for op in ops.iter_mut() {
            self.op_n += 1;
            let id = format!("{}#{}", self.run, self.op_n);
            o.seen.insert(id.clone());
            op["op"] = json!(id);
            op["page"] = json!(o.key);
            if let Some(s) = sized {
                op["size"] = json!(s);
            }
        }
        o.sent_ops += ops.len();
        let key = o.key.clone();
        self.load_unsent(client);
        self.unsent.push(&key, ops);
        platform::save_kept("unsent", client.base(), &self.unsent.to_json());
        self.send_unsent(client, ctx);
    }

    /// One command on the open page's page document, outside the person's undo history, the document not made
    /// active.
    fn page_cmd(&mut self, cmd: &str, params: Value) -> Result<Value, String> {
        let o = self.open.as_ref().ok_or("no page open")?;
        self.cap.host.execute_with(cmd, params, ExecOptions::silent(o.page)).map_err(|e| format!("{cmd}: {e}"))
    }

    /// The live ops of the open page put in its page document in place (liveops.rs). -> false when one couldn't go
    /// in (its layer isn't there): the documents are built again at the next stamp.
    pub fn apply_ops(&mut self, ops: &[Value]) -> bool {
        let Some(o) = self.open.as_mut() else { return true };
        let ops = crate::liveops::frame_ops(ops, &o.key, &mut o.seen);
        if ops.is_empty() {
            return true;
        }
        let width = self.page_size().map_or(0, |s| s.0);
        let ops: Vec<Value> = ops.iter().map(|op| crate::liveops::at_size(op, width)).collect();
        let mut all = true;
        // (the page's masks: its list, laid on its texts here; no layer of the PSD)
        let (masks, ops): (Vec<Value>, Vec<Value>) = ops.into_iter().partition(|op| op["kind"] == crate::masks::KIND);
        if let Some(list) = masks.iter().rev().find_map(crate::masks::of_op) {
            self.masks = list;
            self.apply_masks(None);
        }
        for op in &ops {
            // (a tag's change reads each text's runs)
            // (a tag's change reads the styles, and any change of an effect the others' settings, that come with them)
            let styles = std::iter::once("from").chain(crate::textstyle::FxChange::KEYS).any(|k| op["data"].get(k).is_some());
            let tree = match self.page_cmd("document.inspect", json!({"textStyle": styles})) {
                Ok(i) => i["layers"].clone(),
                Err(e) => {
                    log::warn!("{e}");
                    return false;
                }
            };
            let Some(steps) = crate::liveops::op_commands(op, &tree) else {
                all = false;
                continue;
            };
            let mut made = Value::Null;
            let mut ok = true;
            for st in steps {
                let mut params = st.params.clone();
                if let Some(m) = params.as_object_mut() {
                    for v in m.values_mut() {
                        if *v == "$new" {
                            *v = made.clone();
                        }
                    }
                }
                match self.page_cmd(st.cmd, params) {
                    Ok(r) => {
                        if let Some(k) = st.out {
                            made = r[k].clone();
                        }
                    }
                    Err(e) => {
                        log::warn!("live op {}: {e}", op["layer"]);
                        ok = false;
                        break;
                    }
                }
            }
            all &= ok;
            // (a tool's texts as ops say only their words, size and place, enough to watch them land: their whole style
            // (leading, outline, width) comes with the job's stamp, the documents built again, the view where it is)
            if let Some(o) = self.open.as_mut().filter(|_| {
                op["by"].as_str().is_some_and(|b| b.starts_with("agente:") || b.starts_with("ai:"))
                    && op["layer"].as_str().is_some_and(|l| l.starts_with("lang_"))
            }) {
                o.stale = true;
            }
            if ok && let Some(o) = self.open.as_mut() {
                o.in_place.0 += 1;
                if let Some(l) = op["layer"].as_str() {
                    o.touched.insert(l.to_string());
                    if goes_ahead(op) {
                        o.ahead.insert(l.to_string());
                    }
                }
            }
        }
        if !all && let Some(o) = self.open.as_mut() {
            // (what didn't go in comes with the next stamp: then the documents are built again)
            o.stale = true;
        }
        // (a layer taken to another group, or between them, changes its address: the whole look)
        if ops.iter().any(|op| op["kind"] == "order") {
            self.snap_texts();
        } else {
            self.snap_layers(&told_layers(&ops));
        }
        all
    }

    /// A new stamp of the open page in place, when its plan allows it. -> taken (else build the documents again).
    fn update(&mut self, client: &Client, ctx: &egui::Context, stamp: u64, now: crate::liveops::Shape, views: &Value, urls: &Urls) -> bool {
        let Some(o) = self.open.as_ref() else { return false };
        let told: HashSet<String> = o.touched.iter().chain(&o.ahead).cloned().collect();
        let plan = crate::liveops::plan(&o.shape, &now, &o.sigs, views, &told, o.up);
        let rebuild = plan.rebuild || o.stale || o.shape.groups.is_empty() || (urls.up.is_some() != o.up);
        let key = o.key.clone();
        if let Some(o) = self.open.as_mut() {
            o.last_plan = Some(plan.clone());
        }
        if rebuild {
            return false;
        }
        // (the page's tree read once for all of them: each read walks every layer)
        let tree = if plan.texts.is_empty() { Value::Null } else { self.page_cmd("document.inspect", json!({})).map(|i| i["layers"].clone()).unwrap_or_default() };
        for (path, text) in &plan.texts {
            let Some(id) = crate::liveops::find(&tree, path).map(|l| l["id"].clone()) else { return false };
            if let Err(e) = self.page_cmd("type.edit", json!({"layer": id, "text": text})) {
                log::warn!("{e}");
                return false;
            }
        }
        for (path, dx, dy) in &plan.moves {
            let tree = self.page_cmd("document.inspect", json!({})).map(|i| i["layers"].clone()).unwrap_or_default();
            let Some(id) = crate::liveops::find(&tree, path).map(|l| l["id"].clone()) else { return false };
            if let Err(e) = self.page_cmd("type.edit", json!({"layer": id, "move": [dx, dy]})) {
                log::warn!("{e}");
                return false;
            }
        }
        self.snap_layers(&plan.texts.iter().map(|(path, _)| path.clone()).chain(plan.moves.iter().map(|(path, _, _)| path.clone())).collect());
        // the clean view: kept while retouches are under way (a new one would wipe them: it is looked at again with the
        // next stamp), kept when it is the echo of the ones just sent (it shows those pixels already)
        let empty = vec![];
        let (was_layers, now_layers) = (o_clean(self.open.as_ref()).unwrap_or(&empty).clone(), now.groups.get("clean").cloned().unwrap_or_default());
        let ours = crate::liveops::own_echo(&was_layers, &now_layers, self.sent);
        // (the layers that came are ours as far as they go; a picture of now lacks the saves of ours still to come)
        self.sent = self.sent.saturating_sub(crate::liveops::saves(&now_layers).saturating_sub(crate::liveops::saves(&was_layers)));
        let hold = plan.clean && (self.stroking || self.retouched() || self.own_on_its_way() || self.sent > 0);
        self.held |= plan.clean && !ours;
        let echo = plan.clean && !hold && !self.held;
        if plan.clean && !hold {
            self.held = false;
        }
        let size = self.page_size();
        for (want, layer, url) in [(plan.clean && !hold && !echo, FONDO, urls.clean.clone()), (plan.base, BASE, urls.up.clone().or(Some(urls.raw.clone())))] {
            let Some(url) = url.filter(|_| want) else { continue };
            let (c, tx, ctx, key) = (client.clone(), self.pics_tx.clone(), ctx.clone(), key.clone());
            platform::spawn(async move {
                match c.bytes(&url).await {
                    Ok(b) => {
                        let pic = off_frame(move || Pic::decode(&b, size));
                        let _ = tx.send((key, layer, pic));
                        ctx.request_repaint();
                    }
                    Err(e) => log::warn!("{layer} of {key}: {e}"),
                }
            });
        }
        let Some(o) = self.open.as_mut() else { return false };
        o.stamp = stamp;
        o.shape = now;
        let was_clean = o.sigs["clean"].clone();
        o.sigs = views.clone();
        if hold {
            o.sigs["clean"] = was_clean;
        }
        o.touched.clear();
        o.in_place.1 += 1;
        true
    }

    pub fn page_size(&self) -> Option<(u32, u32)> {
        let o = self.open.as_ref()?;
        self.cap.host.documents().into_iter().find(|d| d.id == o.page).map(|d| (d.width, d.height))
    }

    /// New pictures of the open page put in place: the layer unlocked, its pixels replaced, locked again; the clean
    /// view's new pixels are what the next retouch is measured from.
    fn receive_pictures(&mut self) {
        while let Ok((key, layer, pic)) = self.pics_rx.try_recv() {
            let Some(page) = self.open.as_ref().filter(|o| o.key == key).map(|o| o.page) else { continue };
            let kept = layer == FONDO_KEPT;
            let layer = if kept { FONDO } else { layer };
            // (a page built before anything was cleaned has no clean view yet: the first picture makes it)
            if layer == FONDO
                && self.top_id(FONDO).is_none()
                && let Ok(p) = &pic
                && let Err(e) = self.add_fondo(page, p)
            {
                log::warn!("{layer}: {e}");
            }
            let Some(id) = self.top_id(layer) else { continue };
            // (a retouch made while this was on its way: it would wipe it. The next stamp looks at the clean view again)
            if layer == FONDO && (self.stroking || self.retouched() || (!kept && (self.own_on_its_way() || self.sent > 0))) {
                if let Some(o) = self.open.as_mut() {
                    o.sigs["clean"] = Value::Null;
                }
                self.held = true;
                continue;
            }
            let r = pic.and_then(|pic| {
                self.page_cmd("layer.setProps", json!({"layer": id, "locked": false}))?;
                let put = self
                    .cap
                    .host
                    .put_rgba(page, LayerId(id), &pic.img(), PutRgba { whole_layer: true, history: History::None, ..PutRgba::default() })
                    .map_err(err);
                // (locked again, unless it's in the person's hands: a tool of the Limpieza's paints on it)
                if !(layer == FONDO && self.clean_tool.is_some()) {
                    self.page_cmd("layer.setProps", json!({"layer": id, "locked": true}))?;
                }
                put
            });
            if let Err(e) = r {
                log::warn!("{layer}: {e}");
            } else if layer == FONDO {
                self.fondo_rev = self.fondo_pixel_rev();
                if self.before.is_some() {
                    self.before = self.cap.host.snapshot(page).ok();
                    self.before_rev = self.fondo_rev;
                }
            }
        }
    }

    /// The clean view's layer over the base, each view told of it.
    fn add_fondo(&mut self, page: DocumentId, pic: &Pic) -> Result<(), String> {
        let silent = ExecOptions::silent(page);
        let h = &mut self.cap.host;
        let id = h.add_rgba(page, &pic.img(), AddRgba { name: Some(FONDO.into()), history: History::None, ..AddRgba::default() }).map_err(err)?.0;
        let tops = Kit::parse(&h.inspect(page, InspectOptions::default()).map_err(err)?);
        if let Some(b) = tops.tops.iter().find(|t| t.name == BASE) {
            h.execute_with("layer.moveTo", json!({"layer": id, "target": b.id, "position": "above"}), silent).map_err(err)?;
        }
        h.execute_with("layer.setProps", json!({"layer": id, "locked": true}), silent).map_err(err)?;
        let kit = Kit::parse(&h.inspect(page, InspectOptions::default()).map_err(err)?);
        let Some(o) = self.open.as_mut() else { return Ok(()) };
        for v in &o.views {
            h.define_view(page, v, kit.view_params(v)).map_err(|e| format!("views.define {v}: {e}"))?;
        }
        // (the view on screen applied again on the next frame, with the new layer)
        o.view.clear();
        Ok(())
    }

    /// Where Manga LaMa's weights stand on this PC (the app's one download: the welcome's, the worker's or this one).
    #[cfg(not(target_arch = "wasm32"))]
    pub fn lama(&self) -> Lama {
        use capikoma_core::models::{self, Have};
        let m = &models::MODELS[models::LAMA];
        match models::store().have(models::LAMA) {
            Have::Present | Have::Ready => Lama::Ready,
            Have::Downloading { done } => Lama::Downloading(Some((done as f32 / m.bytes as f32).min(1.0))),
            Have::Queued { .. } | Have::Missing { .. } => Lama::Downloading(None),
            Have::Failed { why, .. } => Lama::Failed(format!("No se pudo descargar Manga LaMa: {why}")),
        }
    }

    #[cfg(target_arch = "wasm32")]
    pub fn lama(&self) -> Lama {
        Lama::Unavailable("Manga LaMa todavía no corre en el navegador".into())
    }

    /// Manga LaMa's weights, fetched by the app's one download when they aren't here (started again after a
    /// failure; waited for when the welcome or the worker is already fetching them).
    pub fn ensure_lama(&mut self) -> Lama {
        #[cfg(not(target_arch = "wasm32"))]
        {
            use capikoma_core::models::{self, Have};
            if matches!(models::store().have(models::LAMA), Have::Missing { .. } | Have::Failed { .. }) {
                models::store().get(&[models::LAMA]);
            }
        }
        self.lama()
    }

    /// An AI run in progress (Quitar con IA's action or its brush's stroke: Capishot's jobs).
    pub fn ai_busy(&self) -> bool {
        // (Manga LaMa's load is on no page and nothing waits for it)
        self.cap
            .host
            .jobs()
            .iter()
            .any(|j| j.command != crate::telemetry::WARM && (j.command.contains("removeAi") || j.command.contains("inpaintAi") || j.label.contains("AI")))
    }

    /// A colour picker's dropper over the page: what's drawn under the pointer, in a loupe beside it, taken by a click. An
    /// interactable area over the canvas: Capishot takes a press with one up as only that (overlay_guard), no tool acts.
    fn dropper(&mut self, ctx: &egui::Context, rect: egui::Rect) {
        use crate::ui::color;
        if !color::dropper_on(ctx) {
            self.dropper_seen = None;
            return;
        }
        let (Some(t), Some(page)) = (self.xform.as_ref().copied(), self.page_doc()) else { return };
        self.dropper_over(ctx, rect, "live", page, None, move |at| t.to_doc(at));
    }

    /// The dropper over a pane that isn't the live one (Raw, Escalada, Limpia, a language in Lado a lado): the same
    /// loupe and click, on what that pane draws.
    pub fn dropper_pane(&mut self, ctx: &egui::Context, view: &str, rect: egui::Rect) {
        use crate::ui::color;
        if !color::dropper_on(ctx) {
            return;
        }
        let (Some(t), Some((doc, size))) = (self.xform.as_ref().copied(), self.pane_doc(view)) else { return };
        let layers = if Some(doc) == self.page_doc() { self.pane_layers(view) } else { None };
        let live = t.document_size();
        let (kx, ky) = (f64::from(size[0]) / f64::from(live[0]).max(1.0), f64::from(size[1]) / f64::from(live[1]).max(1.0));
        let center = t.canvas_rect().center();
        let to_doc = move |at: egui::Pos2| {
            let p = t.to_doc(center + (at - rect.center()));
            [p[0] * kx, p[1] * ky]
        };
        self.dropper_over(ctx, rect, view, doc, layers, to_doc);
    }

    fn dropper_over(
        &mut self,
        ctx: &egui::Context,
        rect: egui::Rect,
        view: &str,
        doc: DocumentId,
        layers: Option<Vec<capishot_host::LayerId>>,
        to_doc: impl Fn(egui::Pos2) -> [f64; 2],
    ) {
        use crate::ui::color;
        color::dropper_canvas(ctx, rect);
        let r = egui::Area::new(egui::Id::unique(("color-dropper-page", view)))
            .order(egui::Order::Foreground)
            .fixed_pos(rect.min)
            .constrain(false)
            .show(ctx, |ui| ui.allocate_response(rect.size(), egui::Sense::click()))
            .inner;
        let name = if view == "live" { "Cuentagotas sobre la página".to_string() } else { format!("Cuentagotas sobre {view}") };
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
        let Some(at) = r.hover_pos() else { return };
        ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
        let [x, y] = to_doc(at).map(|v| v.floor() as i32);
        const SIDE: i32 = 11;
        let key = (x, y, view.to_string());
        if self.dropper_seen.as_ref().is_none_or(|(p, _)| *p != key) {
            let opts = RenderOptions { rect: Some([x - SIDE / 2, y - SIDE / 2, SIDE, SIDE]), layers, ..RenderOptions::default() };
            self.dropper_seen = self.cap.host.render(doc, &opts).ok().map(|p| (key, p));
        }
        let Some((_, pic)) = &self.dropper_seen else { return };
        let px = |dx: i32, dy: i32| -> Option<[u8; 3]> {
            let (ox, oy) = (x + dx - pic.rect[0], y + dy - pic.rect[1]);
            if ox < 0 || oy < 0 || ox >= pic.width as i32 || oy >= pic.height as i32 {
                return None;
            }
            let i = (oy as usize * pic.width as usize + ox as usize) * 4;
            let p = pic.pixels.get(i..i + 4)?;
            Some([p[0], p[1], p[2]])
        };
        let Some(here) = px(0, 0) else { return };
        // ---- the loupe, out of the pointer's way
        const CELL: f32 = 9.0;
        let side = CELL * SIDE as f32;
        let screen = ctx.content_rect();
        let mut pos = at + egui::vec2(18.0, 18.0);
        if pos.x + side + 8.0 > screen.right() {
            pos.x = at.x - side - 18.0;
        }
        if pos.y + side + 28.0 > screen.bottom() {
            pos.y = at.y - side - 36.0;
        }
        egui::Area::new(egui::Id::unique("color-dropper-loupe")).order(egui::Order::Tooltip).fixed_pos(pos).interactable(false).show(ctx, |ui| {
            egui::Frame::popup(ui.style()).inner_margin(egui::Margin::same(3)).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                let (grid, _) = ui.allocate_exact_size(egui::vec2(side, side), egui::Sense::hover());
                for dy in -SIDE / 2..=SIDE / 2 {
                    for dx in -SIDE / 2..=SIDE / 2 {
                        let cell = egui::Rect::from_min_size(
                            grid.min + egui::vec2((dx + SIDE / 2) as f32 * CELL, (dy + SIDE / 2) as f32 * CELL),
                            egui::Vec2::splat(CELL),
                        );
                        let c = px(dx, dy).map_or(crate::theme::panel(), |c| egui::Color32::from_rgb(c[0], c[1], c[2]));
                        ui.painter().rect_filled(cell, egui::CornerRadius::ZERO, c);
                    }
                }
                let mid = egui::Rect::from_min_size(grid.min + egui::Vec2::splat((SIDE / 2) as f32 * CELL), egui::Vec2::splat(CELL));
                ui.painter().rect_stroke(mid, egui::CornerRadius::ZERO, egui::Stroke::new(1.0, egui::Color32::BLACK), egui::StrokeKind::Outside);
                ui.painter().rect_stroke(mid.expand(1.0), egui::CornerRadius::ZERO, egui::Stroke::new(1.0, egui::Color32::WHITE), egui::StrokeKind::Outside);
                ui.vertical_centered(|ui| ui.label(egui::RichText::new(color::hex(here).to_uppercase()).size(crate::theme::fs_xs())));
            });
        });
        if r.clicked() {
            color::dropper_took(ctx, here);
        }
        ctx.request_repaint();
    }

    /// Pincel IA's stroke as the pointer draws it, before Capishot reads this frame. -> the button let go.
    fn follow_stroke(&mut self, ui: &egui::Ui, on_canvas: bool) -> bool {
        if self.full() || self.clean_tool != Some(CleanTool::RemoveAi) {
            return false;
        }
        let Some(t) = self.xform else { return false };
        let (pos, m, released) = ui.input(|i| (i.pointer.latest_pos(), i.modifiers, i.pointer.primary_released()));
        if on_canvas
            && !m.alt
            && let Some(at) = pos
        {
            let size = self.brush_size();
            self.strokes.press(t.to_doc(at), size);
        } else if self.strokes.painting() {
            let moves: Vec<egui::Pos2> =
                ui.input(|i| i.events.iter().filter_map(|e| if let egui::Event::PointerMoved(p) = e { Some(*p) } else { None }).collect());
            for p in moves {
                self.strokes.moved(t.to_doc(p));
            }
        }
        released && self.strokes.painting()
    }

    /// How Capishot took the stroke just let go (one ended during a run waits in its queue); with no job on the page, nothing
    /// is on its way.
    fn stroke_taken(&mut self, released: bool, started: Instant) {
        let busy = self.ai_busy();
        if released {
            self.strokes.release(busy);
            if busy {
                self.ai_since.get_or_insert(started);
            } else if let Some(j) = self.other_job() {
                // (another job takes the page: Capishot refuses the stroke, in a status the canvas doesn't draw)
                self.saved = Some((false, format!("Ese trazo no se aplicó: la página está ocupada con {j}. Repítelo cuando termine.")));
            }
        }
        if !busy && !self.strokes.painting() {
            self.strokes.clear();
        }
    }

    /// What holds the page that isn't an AI removal, in words.
    fn other_job(&self) -> Option<String> {
        let page = self.open.as_ref().map(|o| o.page)?;
        self.cap.host.jobs().into_iter().find(|j| j.document == Some(page)).map(|j| j.label)
    }

    /// What was painted and hasn't changed the page yet stays tinted, a spinner at its end: it's being worked on.
    fn draw_strokes(&self, ui: &egui::Ui, rect: egui::Rect) {
        let Some(t) = self.xform else { return };
        if !self.strokes.pending() || self.full() {
            return;
        }
        let painter = ui.painter_at(rect);
        let marks: Vec<&crate::airemove::Mark> = self.strokes.shown().collect();
        if let Some((tex, bbox)) = self.stroke_texture(ui.ctx(), &marks) {
            let a = t.to_screen([bbox[0], bbox[1]]);
            let b = t.to_screen([bbox[2], bbox[3]]);
            painter.image(tex.id(), egui::Rect::from_two_pos(a, b), egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
        }
        for m in marks {
            if let Some(end) = m.points.last().map(|p| t.to_screen(*p)) {
                let at = egui::Rect::from_center_size(end, egui::Vec2::splat(18.0));
                painter.circle_filled(end, 13.0, crate::theme::bg().gamma_multiply(0.85));
                egui::Spinner::new().size(18.0).color(crate::theme::text()).paint_at(ui, at);
            }
        }
    }

    /// The strokes waiting as one picture in page pixels (drawn again only when they change): each stroke's round brush
    /// stamped along its path, their union tinted evenly. -> the picture and the page box it covers.
    fn stroke_texture(&self, ctx: &egui::Context, marks: &[&crate::airemove::Mark]) -> Option<(egui::TextureHandle, [f64; 4])> {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for m in marks {
            m.size.to_bits().hash(&mut h);
            for p in &m.points {
                (p[0].to_bits(), p[1].to_bits()).hash(&mut h);
            }
        }
        let key = h.finish();
        let mut kept = self.stroke_picture.lock().ok()?;
        if let Some((k, tex, bbox)) = kept.as_ref()
            && *k == key
        {
            return Some((tex.clone(), *bbox));
        }
        let (rgba, w, hgt, bbox) = stroke_union(marks, crate::theme::err().gamma_multiply(0.45))?;
        let img = egui::ColorImage::from_rgba_premultiplied([w, hgt], &rgba);
        let tex = ctx.load_texture("pincel-ia-strokes", img, egui::TextureOptions::LINEAR);
        *kept = Some((key, tex.clone(), bbox));
        Some((tex, bbox))
    }

    /// Stops the AI removal under way and what waited after it (Capishot drops its queue with the run).
    pub fn ai_cancel(&mut self) {
        self.strokes.clear();
        self.pending_remove = false;
        let running: Vec<_> = self.cap.host.jobs().into_iter().filter(|j| j.command.contains("removeAi")).map(|j| j.job).collect();
        for j in running {
            self.cap.host.cancel(j);
        }
    }

    /// How far the AI removal is, when it says (Capishot's tiles).
    pub fn ai_progress(&self) -> Option<f32> {
        self.cap.host.jobs().iter().find(|j| j.command.contains("removeAi")).map(|j| j.progress)
    }

    /// Manga LaMa loaded before the first stroke needs it (seconds on a GPU the first time in a run, and the first stroke
    /// would wait them): Capishot's job, off the frame, on no page, once per run. Its end is in the frame's events.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn warm_lama(&mut self) {
        // (its call asks for a document shown: the next frame has one)
        if self.warmed || !matches!(self.lama(), Lama::Ready) || self.cap.host.active_document().is_none() {
            return;
        }
        self.warmed = true;
        if let Err(e) = self.cap.host.warm_ai("manga-lama") {
            log::warn!("Manga LaMa's load: {e}");
        }
    }

    #[cfg(target_arch = "wasm32")]
    pub fn warm_lama(&mut self) {
        self.warmed = true;
    }

    /// The page document's top layer `name`'s id.
    pub fn top_id(&self, name: &str) -> Option<u64> {
        let o = self.open.as_ref()?;
        let i = self.cap.host.inspect(o.page, InspectOptions::default()).ok()?;
        i["layers"].as_array()?.iter().find(|l| l["name"] == name).and_then(|l| l["id"].as_u64())
    }

    /// The clean view's pixels changed by a tool of the app's (Relleno generativo): the next retouch has them.
    pub(crate) fn pixels_changed(&mut self) {
        self.fondo_rev = self.fondo_pixel_rev();
    }

    /// `_fondo`'s pixel revision now.
    fn fondo_pixel_rev(&self) -> u64 {
        let Some(o) = self.open.as_ref() else { return 0 };
        let Ok(i) = self.cap.host.inspect(o.page, InspectOptions::default()) else { return 0 };
        i["layers"].as_array().and_then(|a| a.iter().find(|l| l["name"] == FONDO)).and_then(|l| l["pixelRev"].as_u64()).unwrap_or(0)
    }

    /// Ready to retouch the clean view (capi-stage.js cleanReady): the page shown in its clean view, `_fondo`
    /// unlocked and active (none of it a step of the person's), the view as it was before the first retouch kept.
    pub fn clean_ready(&mut self) -> Result<(), String> {
        self.show("clean");
        let fondo = self.top_id(FONDO).ok_or("la página no tiene limpieza todavía")?;
        self.page_cmd("layer.setProps", json!({"layer": fondo, "locked": false}))?;
        self.page_cmd("layer.select", json!({"layer": fondo}))?;
        if self.before.is_none() {
            let page = self.open.as_ref().ok_or("no page open")?.page;
            self.before = Some(self.cap.host.snapshot(page).map_err(err)?);
            self.fondo_rev = self.fondo_pixel_rev();
            self.before_rev = self.fondo_rev;
        }
        Ok(())
    }

    /// The tool `t` of Capishot's on the clean view, or none (Capikoma's hand).
    pub fn set_clean_tool(&mut self, t: Option<CleanTool>) -> Result<(), String> {
        // (the model reading the page holds the document for its seconds: stopped, and the tool taken when it has)
        if t != Some(CleanTool::TextPieces) {
            let reading: Vec<_> = self.cap.host.jobs().iter().filter(|j| j.command == crate::textsearch::DETECT).map(|j| j.job).collect();
            if !reading.is_empty() {
                for id in reading {
                    self.cap.host.cancel(id);
                }
                self.tool_after_reading = Some(t);
                return Ok(());
            }
        }
        if let Some(t) = t {
            self.clean_ready()?;
            // (the brush's first stroke finds the model here)
            if t == CleanTool::RemoveAi
                && let Lama::Failed(e) | Lama::Unavailable(e) = self.ensure_lama()
            {
                return Err(e);
            }
            // (Pincel IA from what shows, the base too: after Borrador or Restaurar `_fondo` is empty there, and its own pixels
            // gave the model nothing to fill from)
            self.cap.view.app_mut().ui.tool_options.sample_all.remove_ai = true;
            // (Degradado paints `_fondo` itself: Capishot's live one makes a Gradient Fill layer of its own, which would stay
            // on this PC)
            self.cap.view.app_mut().ui.tool_options.gradient_classic = true;
            // (the Varita's clicks are the app's: `ui`)
            self.cap.host.set_tool(if t == CleanTool::Wand { "hand" } else { t.tool() }).map_err(err)?;
        } else {
            self.cap.host.set_tool("hand").map_err(err)?;
        }
        // (with Buscar texto con IA or Pincel IA in hand, what they start runs as a job off the window's thread: inline, the
        // model held the frame for the seconds it read or filled, the window not answering)
        self.cap.view.app_mut().background_jobs = matches!(t, Some(CleanTool::TextPieces | CleanTool::RemoveAi));
        self.clean_tool = t;
        Ok(())
    }

    /// Selección de texto in hand, each frame: the model there (fetched by the app's one download), what its reading and a clean
    /// leave of the pieces. The page is read when the person asks, with Buscar texto in the options on top, as in Capishot.
    /// -> What the panel says meanwhile.
    pub fn find_text_pieces(&mut self) -> Option<String> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            use capikoma_core::models::{self, Have};
            let store = models::store();
            match store.have(models::TEXTMASK) {
                Have::Present | Have::Ready => {}
                Have::Failed { why, .. } => return Some(format!("No se pudo descargar el modelo: {why}")),
                Have::Missing { .. } => {
                    store.get(&[models::TEXTMASK]);
                    return Some("Descargando el modelo de texto, 31 MB".into());
                }
                Have::Queued { .. } | Have::Downloading { .. } => return Some("Descargando el modelo de texto, 31 MB".into()),
            }
            self.text_search_device();
            if self.reading_text().is_some() {
                return Some("Buscando texto con IA".into());
            }
            if std::mem::take(&mut self.pieces_fill_now)
                && let Err(e) = self.fill_selection()
            {
                self.saved = Some((false, e));
            }
            if self.ai_busy() {
                return Some("Quitando con IA".into());
            }
            if self.fill_job.is_some() {
                return Some("Rellenando".into());
            }
            // (the panel's Quitar con IA or Rellenar ended)
            if std::mem::take(&mut self.pieces_by_panel) {
                self.pieces_to_trim = true;
                self.pieces_deselect = !self.cap.view.app().ui.tool_options.text_select_clean_click;
            } else if std::mem::take(&mut self.pieces_deselect) {
                self.deselect();
            }
            if std::mem::take(&mut self.pieces_to_trim) {
                self.trim_pieces();
            }
            if self.cap.host.session().text_detection().is_none() {
                return Some(
                    self.pieces_said.clone().unwrap_or_else(|| "Arriba, Buscar texto lee la página; con una selección, solo lo que hay dentro".into()),
                );
            }
        }
        None
    }

    /// Buscar texto con IA reading the page: its job and how far it is (0 to 1).
    pub fn reading_text(&self) -> Option<(capishot_host::JobHandle, f32)> {
        self.cap.host.jobs().into_iter().find(|j| j.command == crate::textsearch::DETECT).map(|j| (j.job, j.progress))
    }

    /// Buscar texto con IA reads on the processor here.
    pub fn text_search_on_cpu(&self) -> bool {
        self.pieces_cpu || cfg!(not(windows))
    }

    /// Cancelar while it reads: the page stays as it was.
    pub fn cancel_reading(&mut self) {
        while let Some((job, _)) = self.reading_text() {
            if !self.cap.host.cancel(job) {
                break;
            }
        }
    }

    /// Where Buscar texto con IA reads: on the processor after a lost card or on a small one (textsearch.rs), set
    /// before a reading starts.
    #[cfg(not(target_arch = "wasm32"))]
    fn text_search_device(&mut self) {
        if self.pieces_cpu || self.reading_text().is_some() {
            return;
        }
        if crate::textsearch::on_cpu(crate::textsearch::lost_before(), crate::textsearch::vram()) {
            use photocraft_ai_textmask::native::{FILE, NativeTextMasker};
            let path = capikoma_core::models::store().dir.join(FILE);
            self.cap.host.session_mut().set_text_masker(Some(Arc::new(NativeTextMasker::new(path).cpu_only(true))));
            self.pieces_cpu = true;
            log::info!("Buscar texto con IA on the processor");
        }
    }

    /// What's already clean leaves the pieces: the model reads the base, so a piece over the clean is looked for in the
    /// pixels: most of it no longer as the base has it, whoever cleaned it and however. A page with no clean keeps them all.
    /// Capishot then selects what it suggests of the rest.
    #[cfg(not(target_arch = "wasm32"))]
    fn trim_pieces(&mut self) {
        let Some(d) = self.cap.host.session().text_detection() else { return };
        let (Some(o), Some(base)) = (self.open.as_ref(), self.top_id(BASE)) else { return };
        let only_base = RenderOptions { layers: Some(vec![LayerId(base)]), ..RenderOptions::default() };
        let (Ok(clean), Ok(raw)) = (self.clean_pixels(), self.cap.host.render(o.page, &only_base)) else { return };
        if clean.len() != d.width * d.height * 4 || raw.pixels.len() != clean.len() {
            return;
        }
        // (where a clean was taken back `_fondo` is empty, the base shows through: its Relleno and Color look only at that layer)
        let fondo = self.top_id(FONDO).map(|f| RenderOptions { layers: Some(vec![LayerId(f)]), ..RenderOptions::default() });
        if let (Some(f), Some(opts)) = (self.top_id(FONDO), fondo)
            && self.cap.host.render(o.page, &opts).is_ok_and(|r| r.pixels.as_chunks::<4>().0.iter().any(|p| p[3] < 255))
        {
            let img = RgbaImage { width: d.width as u32, height: d.height as u32, stride: d.width * 4, data: &clean };
            if let Err(e) = self.cap.host.put_rgba(o.page, LayerId(f), &img, PutRgba { whole_layer: true, history: History::None, ..PutRgba::default() }) {
                log::warn!("the holes of the clean: {e}");
            }
        }
        let gone = pieces_clean(&d.labels, d.regions.len(), d.width, &clean, &raw.pixels);
        if gone.iter().any(|g| *g) {
            let left = d.clipped(|x, y| !gone[d.labels[y * d.width + x] as usize]);
            self.cap.host.session_mut().set_text_detection(Arc::new(left));
        }
    }

    /// What shows over the page's base (the clean view `_fondo`, its `clean` group): their ids.
    #[cfg(not(target_arch = "wasm32"))]
    fn over_the_base(&self) -> Vec<u64> {
        let Some(page) = self.open.as_ref().map(|o| o.page) else { return vec![] };
        let Ok(tree) = self.cap.host.inspect(page, InspectOptions::default()).map(|i| i["layers"].clone()) else { return vec![] };
        tree.as_array().into_iter().flatten().filter(|l| l["visible"] == true && l["name"] != "_base").filter_map(|l| l["id"].as_u64()).collect()
    }

    /// What Capishot says of its own on the page (Selección de texto's bars) in the app's language; one the person picks in
    /// Capishot completo's Preferences stays.
    fn capishot_in_spanish(&mut self) {
        if self.cap.host.session().prefs().interface.language == "auto" {
            self.cap.host.session_mut().edit_prefs(|p| p.interface.language = "es".into());
        }
    }

    /// Selección de texto's options, Capishot's own (what its bar on top has): find again, which pieces, the contour, a
    /// click that cleans, how the pieces show. Its canvas has the session for its frame, this bar for this call.
    /// -> Something the bar can't do here, to say.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn text_pieces_options(&mut self, ui: &mut egui::Ui) -> Option<&'static str> {
        use photocraft_ui_egui::{hosted::Hosted, i18n, text_select_ui};
        // (Buscar de nuevo reads the base too, as `find_text_pieces` does: the clean hidden only while its job starts, and
        // that's on a press released on the bar)
        let pressed = ui.input(|i| i.pointer.any_released()) && ui.rect_contains_pointer(ui.max_rect());
        let over = if pressed && self.pieces_hidden.is_empty() { self.over_the_base() } else { vec![] };
        self.set_shown(&over, false);
        let reading = |e: &Self| e.cap.host.jobs().iter().any(|j| j.command == crate::textsearch::DETECT);
        let was_reading = reading(self);
        self.capishot_in_spanish();
        self.pieces_fill_look |= ui.input(|i| i.pointer.any_released()) && egui::Popup::is_any_open(ui.ctx());
        let merged = self.bring_clean_layers();
        let cap = &mut self.cap;
        i18n::set_current(i18n::Lang::from_pref(&cap.host.session().prefs().interface.language));
        let hosted = Hosted::enter();
        std::mem::swap(cap.host.session_mut(), &mut cap.view.app_mut().session);
        let drawn = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| text_select_ui::options_bar(cap.view.app_mut(), ui)));
        std::mem::swap(cap.host.session_mut(), &mut cap.view.app_mut().session);
        drop(hosted);
        if let Err(e) = drawn {
            log::error!("Selección de texto's bar: {:?}", e.downcast_ref::<String>());
        }
        if reading(self) {
            self.pieces_hidden.extend(over);
        } else {
            self.set_shown(&over, true);
        }
        self.pieces_to_trim |= !was_reading && reading(self);
        // (the clean goes on `_fondo`, the one layer that reaches the server: a layer of its own would stay on this PC)
        let output = &mut self.cap.view.app_mut().ui.tool_options.clean_output;
        let picked = output != CLEAN_ON_THE_LAYER;
        if picked {
            CLEAN_ON_THE_LAYER.clone_into(output);
        }
        (picked || merged).then_some("En la página el resultado va a la limpia. Para dejarlo en capas aparte, usa Capishot completo")
    }

    /// Línea and Rectángulo draw a shape layer of their own: each one, once drawn, joins `_fondo` (pixels, as the brush's),
    /// so what is drawn reaches the server and the next stroke paints on the clean again. -> How many joined.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn bring_shapes(&mut self) -> usize {
        // (still being drawn: Capishot makes the layer when the drag ends)
        if !self.cap.host.jobs().is_empty() {
            return 0;
        }
        let Some(page) = self.open.as_ref().map(|o| o.page) else { return 0 };
        let Ok(tree) = self.cap.host.inspect(page, InspectOptions::default()) else { return 0 };
        let shapes: Vec<u64> = tree["layers"].as_array().into_iter().flatten().filter(|l| l["kind"] == "Shape").filter_map(|l| l["id"].as_u64()).collect();
        let mut n = 0;
        for id in shapes {
            // (right over `_fondo`, where it was drawn with `_fondo` active)
            match self.cap.host.execute_with("layer.mergeDown", json!({"layer": id}), ExecOptions::on(page)) {
                Ok(_) => n += 1,
                Err(e) => log::warn!("a shape into the clean: {e}"),
            }
        }
        if n > 0 {
            let _ = self.clean_ready();
            self.fondo_rev = self.fondo_pixel_rev();
        }
        n
    }

    /// A block's menu has its own "Resultado en", which can't be reached from here: a layer it made joins `_fondo`, the one
    /// that reaches the server. Undone, that step and the clean's go together. -> One joined.
    #[cfg(not(target_arch = "wasm32"))]
    fn bring_clean_layers(&mut self) -> bool {
        if !self.pieces_layers || !self.cap.host.jobs().is_empty() {
            return false;
        }
        self.pieces_layers = false;
        let Some(page) = self.open.as_ref().map(|o| o.page) else { return false };
        // (each one's name, with a number)
        let name = photocraft_ui_egui::i18n::t("AI Clean");
        let Ok(tree) = self.cap.host.inspect(page, InspectOptions::default()) else { return false };
        let Some(layer) =
            tree["layers"].as_array().into_iter().flatten().find(|l| l["name"].as_str().is_some_and(|n| n.starts_with(name))).and_then(|l| l["id"].as_u64())
        else {
            return false;
        };
        // (it's back: a Ctrl+Z took that step, and the deselect and the clean under it go too, or the next look would join it again)
        if let Some(at) = self.pieces_merged.iter().position(|id| *id == layer) {
            self.pieces_merged.remove(at);
            let there = |e: &Self| {
                e.cap
                    .host
                    .inspect(page, InspectOptions::default())
                    .is_ok_and(|t| t["layers"].as_array().is_some_and(|a| a.iter().any(|l| l["id"].as_u64() == Some(layer))))
            };
            while there(self) && self.undo(false) {}
            return false;
        }
        if let Err(e) = self.cap.host.execute_with("layer.mergeDown", json!({"layer": layer}), ExecOptions::on(page)) {
            log::warn!("a block's clean on its own layer: {e}");
            return false;
        }
        self.pieces_merged.push(layer);
        let _ = self.clean_ready();
        self.fondo_rev = self.fondo_pixel_rev();
        true
    }

    /// Those layers shown or not, leaving no step in the history.
    #[cfg(not(target_arch = "wasm32"))]
    fn set_shown(&mut self, layers: &[u64], shown: bool) {
        let Some(page) = self.open.as_ref().map(|o| o.page) else { return };
        for id in layers {
            if let Err(e) = self.cap.host.execute_with("layer.setProps", json!({"layer": id, "visible": shown}), ExecOptions::silent(page)) {
                log::warn!("over the base, for the model's reading: {e}");
            }
        }
    }

    /// A tool taken with its key in the canvas (M, L, J, S, B, E) is as if picked in the list: the clean view ready for
    /// it. Any other tool in hand: none of the list's.
    pub fn sync_clean_tool(&mut self) -> Result<(), String> {
        if self.tool_after_reading.is_some() && !self.cap.host.jobs().iter().any(|j| j.command == crate::textsearch::DETECT) {
            let t = self.tool_after_reading.take().flatten();
            return self.set_clean_tool(t);
        }
        // (Restaurar's brush and the Borrador are one tool of Capishot's: the one picked stays)
        if self.clean_tool.is_some_and(|t| t.tool() == self.cap.host.tool()) {
            return Ok(());
        }
        // (Relleno generativo's square is the app's, with the hand in Capishot: the hand alone is none of the list's, or H, and
        // the Varita, which keeps the hand too, turned into it)
        let now = CleanTool::ALL.into_iter().find(|t| *t != CleanTool::GenFill && t.tool() == self.cap.host.tool());
        // (the Varita keeps the hand in Capishot)
        if now == self.clean_tool || (now.is_none() && self.clean_tool == Some(CleanTool::Wand) && self.cap.host.tool() == "hand") {
            return Ok(());
        }
        match now {
            Some(_) => {
                let r = self.set_clean_tool(now);
                // (no clean to retouch yet: the hand again, or this would be asked every frame)
                if r.is_err() {
                    self.cap.host.set_tool("hand").map_err(err)?;
                }
                r
            }
            None => {
                self.clean_tool = None;
                Ok(())
            }
        }
    }

    /// V or T pressed in the canvas: the page shown in the step's language, as when picked in the list.
    pub fn sync_text_tool(&mut self, lang: &str) {
        let now = self.text_tool();
        if now != self.text_seen {
            self.text_seen = now;
            if now.is_some() {
                self.show(lang);
            }
        }
    }

    /// The keys go to the app's modal, not to the canvas.
    pub fn keys_off(&self, off: bool) {
        self.keys_off.store(off, Ordering::Relaxed);
    }

    /// The Textos' tool in hand (None: the hand).
    pub fn text_tool(&self) -> Option<TextTool> {
        if self.panel.find.on {
            return Some(TextTool::Find);
        }
        if self.panel.parked {
            return Some(TextTool::Select);
        }
        TextTool::ALL.into_iter().find(|t| t.tool() == self.cap.host.tool())
    }

    /// The Textos' tool `t` on the page's texts of language `lang` (the page shown in that view), or the hand.
    pub fn set_text_tool(&mut self, t: Option<TextTool>, lang: &str) -> Result<(), String> {
        // (the view keeps the type tool while a text is being typed: it would come back)
        self.panel.parked = false;
        self.end_typing();
        self.panel.find.on = t == Some(TextTool::Find);
        if !self.panel.find.on {
            self.panel.find.forget();
        }
        if let Some(t) = t {
            self.show(lang);
            self.cap.host.set_tool(t.tool()).map_err(err)?;
        } else {
            self.cap.host.set_tool("hand").map_err(err)?;
        }
        Ok(())
    }

    /// The painting tools' size (px).
    pub fn brush_size(&mut self) -> f32 {
        self.cap.host.execute("brush.get", json!({})).ok().and_then(|b| b["size"].as_f64()).unwrap_or(30.0) as f32
    }

    pub fn set_brush_size(&mut self, px: f32) {
        if let Err(e) = self.cap.host.execute("tools.setBrush", json!({"size": px.clamp(1.0, 500.0)})) {
            log::warn!("brush size: {e}");
        }
    }

    /// Quitar con IA on the selection (capi-stage.js `_cleanAction('removeAi')`): Manga LaMa fills what it covers in
    /// `_fondo` as one of Capishot's jobs, one undo step; the model downloaded first if it isn't yet.
    pub fn remove_selection(&mut self) -> Result<(), String> {
        self.clean_ready()?;
        match self.ensure_lama() {
            Lama::Ready => {}
            Lama::Downloading(_) => {
                self.pending_remove = true;
                return Ok(());
            }
            Lama::Failed(e) | Lama::Unavailable(e) => return Err(e),
        }
        let fondo = self.top_id(FONDO).ok_or("sin limpieza")?;
        let page = self.open.as_ref().map(|o| o.page);
        self.ai_since.get_or_insert_with(Instant::now);
        self.ai_hold.get_or_insert_with(crate::worker::hold_for_ai);
        self.pieces_by_panel = self.clean_tool == Some(CleanTool::TextPieces);
        // (from what shows, the base too: where Borrador or Restaurar left `_fondo` empty, its own pixels are nothing to fill from)
        self.cap.host.start("edit.removeAi", json!({"layer": fondo, "allowDownload": false, "sampleAllLayers": true}), page).map_err(err)?;
        Ok(())
    }

    /// Restaurar de la base on the selection: `_fondo` cleared there, the base shows (a retouch like any other).
    pub fn restore_selection(&mut self) -> Result<(), String> {
        self.clean_ready()?;
        let page = self.open.as_ref().ok_or("no page open")?.page;
        self.cap.host.execute_with("edit.clear", json!({}), ExecOptions::on(page)).map_err(err)?;
        Ok(())
    }

    /// The page document has a selection.
    pub fn has_selection(&self) -> bool {
        self.selection.is_some()
    }

    /// The selection's bounds in the document.
    pub fn selection_bounds(&self) -> Option<[i32; 4]> {
        self.selection
    }

    /// The Varita at a point of the page (`mode`: replace, add, subtract).
    pub fn wand_at(&mut self, at: [f64; 2], mode: &str) -> Result<(), String> {
        let page = self.open.as_ref().map(|o| o.page).ok_or("sin página")?;
        let q = json!({"x": at[0].floor(), "y": at[1].floor(), "tolerance": self.wand_tolerance, "contiguous": self.wand_contiguous, "mode": mode});
        self.cap.host.execute_with("select.magicWand", q, ExecOptions::on(page)).map_err(err)?;
        Ok(())
    }

    /// Rellenar según el contenido on the selection, in `_fondo`: one of Capishot's jobs, one undo step.
    pub fn fill_selection(&mut self) -> Result<(), String> {
        self.clean_ready()?;
        let fondo = self.top_id(FONDO).ok_or("sin limpieza")?;
        let page = self.open.as_ref().map(|o| o.page);
        self.pieces_by_panel = self.clean_tool == Some(CleanTool::TextPieces);
        let started = self.cap.host.start("edit.contentAwareFill", json!({"layer": fondo, "sampling": "auto", "output": "current", "sampleAllLayers": true}), page).map_err(err)?;
        if let capishot_host::Started::Job(job) = started {
            self.fill_job = Some((job, Instant::now()));
        }
        Ok(())
    }

    /// How far Rellenar según el contenido is (0..1), while it runs.
    pub fn fill_progress(&self) -> Option<f32> {
        let (job, _) = self.fill_job.as_ref()?;
        self.cap.host.job(*job).map(|j| j.progress)
    }

    pub fn fill_cancel(&mut self) {
        if let Some((job, _)) = self.fill_job.take() {
            self.cap.host.cancel(job);
        }
    }

    /// Contornear: a line along the selection in `_fondo`, of the width set, in the current colour; one undo step.
    pub fn stroke_selection(&mut self) -> Result<(), String> {
        self.clean_ready()?;
        let page = self.open.as_ref().map(|o| o.page).ok_or("sin página")?;
        self.cap.host.execute_with("edit.stroke", json!({"width": self.stroke_width, "location": "center"}), ExecOptions::on(page)).map_err(err)?;
        Ok(())
    }

    /// The current colours: frente and fondo.
    pub fn colors(&mut self) -> ([u8; 3], [u8; 3]) {
        let v = self.cap.host.execute("session.inspect", json!({})).unwrap_or_default();
        let read = |k: &str| {
            let c = |i: usize| (v[k][i].as_f64().unwrap_or(0.0).clamp(0.0, 1.0) * 255.0).round() as u8;
            [c(0), c(1), c(2)]
        };
        (read("foreground"), read("background"))
    }

    /// Sets a current colour (`foreground` or `background`).
    pub fn set_color(&mut self, which: &str, rgb: [u8; 3]) {
        let hex = format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2]);
        if let Err(e) = self.cap.host.execute("tools.setColors", json!({ which: hex })) {
            log::warn!("colour: {e}");
        }
    }

    pub fn swap_colors(&mut self) {
        let _ = self.cap.host.execute("tools.swapColors", json!({}));
    }

    pub fn default_colors(&mut self) {
        let _ = self.cap.host.execute("tools.defaultColors", json!({}));
    }

    /// The painting tool's hardness (0..1).
    pub fn brush_hardness(&mut self) -> f32 {
        self.cap.host.execute("brush.get", json!({})).ok().and_then(|b| b["hardness"].as_f64()).unwrap_or(1.0) as f32
    }

    pub fn set_brush_hardness(&mut self, h: f32) {
        if let Err(e) = self.cap.host.execute("tools.setBrush", json!({"hardness": h.clamp(0.0, 1.0)})) {
            log::warn!("brush hardness: {e}");
        }
    }

    /// Línea's width in pixels (Capishot's line weight).
    pub fn line_weight(&mut self) -> f32 {
        self.cap.view.app_mut().ui.tool_options.line_weight
    }

    pub fn set_line_weight(&mut self, px: f32) {
        self.cap.view.app_mut().ui.tool_options.line_weight = px.clamp(1.0, 100.0);
    }

    /// Desenfocar's and Difuminar's strength, 0 to 100.
    pub fn strength(&mut self) -> f32 {
        self.cap.view.app_mut().ui.tool_options.strength
    }

    pub fn set_strength(&mut self, pct: f32) {
        self.cap.view.app_mut().ui.tool_options.strength = pct.clamp(1.0, 100.0);
    }

    /// The Tampón has a source to clone from.
    pub fn clone_source_set(&mut self) -> bool {
        let v = self.cap.host.execute("cloneSource.list", json!({})).unwrap_or_default();
        let active = v["active"].as_u64().unwrap_or(0) as usize;
        v["sources"].get(active).is_some_and(|s| !s["source"].is_null())
    }

    pub fn deselect(&mut self) {
        if let Some(page) = self.open.as_ref().map(|o| o.page) {
            let _ = self.cap.host.execute_with("select.deselect", json!({}), ExecOptions::on(page));
            self.selection = None;
        }
    }

    /// The page document's undo and redo (the person's own steps: live ops are none).
    pub fn undo(&mut self, redo: bool) -> bool {
        let Some(page) = self.open.as_ref().map(|o| o.page) else { return false };
        // (a job of the page under way, Quitar con IA or a fill: its document isn't stepped back under it)
        if self.long_busy() {
            return false;
        }
        let r = if redo { self.cap.host.redo(page) } else { self.cap.host.undo(page) };
        let done = r.unwrap_or(false);
        if done {
            self.fondo_rev = self.fondo_pixel_rev();
            if self.retouched() {
                self.timer.changed(Instant::now());
            }
        }
        done
    }

    /// Something long runs on the page (Quitar con IA, Rellenar según el contenido).
    pub fn long_busy(&self) -> bool {
        self.fill_job.is_some() || self.ai_busy() || self.pending_remove || self.strokes.pending()
    }

    /// `_fondo` over `_base`, the texts hidden: the clean view as the server makes it from the page.
    pub(crate) fn clean_layers(&self) -> RenderOptions {
        let layers: Vec<LayerId> = [FONDO, BASE].iter().filter_map(|n| self.top_id(n)).map(LayerId).collect();
        RenderOptions { layers: Some(layers), ..RenderOptions::default() }
    }

    /// The clean view was painted since it was last kept: retouches to send.
    pub fn retouched(&self) -> bool {
        self.before.is_some() && (self.fondo_rev != self.before_rev || self.other_rev != self.other_sent)
    }

    /// The page's pixel layers, wherever they are (a language's group too: a layer made there in Capishot completo),
    /// visible ones only: (id, its group's name). Texts go their own way (send_texts).
    fn pixel_layers(&self) -> Vec<u64> {
        let Some(o) = self.open.as_ref() else { return vec![] };
        let Ok(i) = self.cap.host.inspect(o.page, InspectOptions::default()) else { return vec![] };
        fn walk(list: &Value, out: &mut Vec<u64>) {
            for l in list.as_array().into_iter().flatten() {
                if l["visible"] == false {
                    continue;
                }
                let kind = l["kind"].as_str().unwrap_or("");
                if l["children"].is_array() {
                    walk(&l["children"], out);
                } else if !matches!(kind, "Type" | "Text" | "text" | "type")
                    && let Some(id) = l["id"].as_u64()
                {
                    out.push(id);
                }
            }
        }
        let mut out = vec![];
        walk(&i["layers"], &mut out);
        out
    }

    /// The page as it was, kept once, before anything of the person's is sent as a retouch.
    fn ensure_before(&mut self) {
        if self.before.is_none()
            && let Some(o) = self.open.as_ref()
            && let Ok(snap) = self.cap.host.snapshot(o.page)
        {
            self.before = Some(snap);
            self.before_rev = self.fondo_rev;
        }
    }

    /// What a retouch compares: every pixel layer of the page as it shows (the base, `_fondo` and any layer the person
    /// made in Capishot completo, a language's group too), the texts left out.
    fn retouch_layers(&self) -> RenderOptions {
        let layers: Vec<LayerId> = self.pixel_layers().into_iter().map(LayerId).collect();
        if layers.is_empty() { self.clean_layers() } else { RenderOptions { layers: Some(layers), ..RenderOptions::default() } }
    }

    /// Retouches of the open page rendered or posted right now (their stamp will bring the clean view).
    fn own_on_its_way(&self) -> bool {
        self.rendering > 0 || self.open.as_ref().is_some_and(|o| !self.unsent_clean.of(&o.key).is_empty())
    }

    /// Retouches only in memory: closing has to keep them.
    pub fn retouched_unkept(&self) -> bool {
        self.retouched() || self.rendering > 0
    }

    /// The clean view's pixels now (for a test or a run's numbers: on the frame).
    pub fn clean_pixels(&self) -> Result<Vec<u8>, String> {
        let o = self.open.as_ref().ok_or("no page open")?;
        self.cap.host.render(o.page, &self.clean_layers()).map(|r| r.pixels).map_err(err)
    }

    /// A view's pixels now, whole, as its pane draws them (for a test or a run's numbers: on the frame). -> (w, h, RGBA).
    pub fn view_pixels(&self, view: &str) -> Result<(u32, u32, Vec<u8>), String> {
        let o = self.open.as_ref().ok_or("no page open")?;
        let r = self.cap.host.render(o.page, &RenderOptions { layers: self.pane_layers(view), ..RenderOptions::default() }).map_err(err)?;
        Ok((r.width, r.height, r.pixels))
    }

    /// The base's pixels alone (what Restaurar de la base shows).
    pub fn base_pixels(&self) -> Result<Vec<u8>, String> {
        let o = self.open.as_ref().ok_or("no page open")?;
        let layers = self.top_id(BASE).map(|id| vec![LayerId(id)]);
        self.cap.host.render(o.page, &RenderOptions { layers, ..RenderOptions::default() }).map(|r| r.pixels).map_err(err)
    }

    /// Something of the person's isn't on the server yet.
    pub fn saving(&self) -> bool {
        self.retouched() || self.rendering > 0 || !self.unsent_clean.is_empty()
    }

    /// What the status line says of the person's changes.
    pub fn save_word(&self) -> crate::unsent::Word {
        use crate::unsent::Word;
        if self.unsent.waiting() || self.unsent_clean.waiting() {
            Word::Waiting
        } else if self.saving() || !self.unsent.is_empty() {
            Word::Saving
        } else if self.told_saved && self.open.is_some() {
            Word::Saved
        } else {
            Word::Nothing
        }
    }

    /// Ctrl+S: whatever is waiting goes now.
    pub fn save_now(&mut self, client: &Client, ctx: &egui::Context) {
        self.send_texts(client, ctx);
        if self.retouched() {
            self.timer.force();
        }
    }

    /// The retouches so far on their way: what changed since they were last sent rendered off the frame (the page as it
    /// is now, and as it was, are snapshots: the documents can go on or close), kept on this PC, then posted to
    /// `api/page/clean` (`id=retouch`) by `send_clean`; the server makes it a layer of the clean group and tells everyone
    /// with the page's new stamp.
    pub fn save_clean(&mut self, client: &Client, ctx: &egui::Context) {
        let t = Instant::now();
        self.timer.clear();
        let (Some(o), Some(before)) = (self.open.as_ref(), self.before.clone()) else { return };
        if self.fondo_rev == self.before_rev && self.other_rev == self.other_sent {
            return;
        }
        let Ok(now) = self.cap.host.snapshot(o.page) else { return };
        let page = o.key.clone();
        let opts = self.retouch_layers();
        self.other_sent = self.other_rev;
        let own = std::mem::take(&mut self.gen_own);
        self.op_n += 1;
        let id = format!("{}-{}", self.run, self.op_n);
        self.before = Some(now.clone());
        self.before_rev = self.fondo_rev;
        self.rendering += 1;
        self.changed_at.insert(id.clone(), t);
        crate::telemetry::clean_save_started();
        let (tx, ctx, server) = (self.save_tx.clone(), ctx.clone(), client.base().to_string());
        crate::panes_view::run(move || {
            let out =
                before.render(&opts).and_then(|a| Ok((a, now.render(&opts)?))).map_err(err).and_then(|(a, b)| crate::retouch::pair(&a, &b)).and_then(|p| {
                    let Some((a, b)) = p else { return Ok(None) };
                    platform::blob_put(&server, &format!("{id}-before.png"), &a)?;
                    platform::blob_put(&server, &format!("{id}-after.png"), &b)?;
                    Ok(Some(()))
                });
            let _ = tx.send(Rendered { page, id, out, own });
            ctx.request_repaint();
        });
        self.save_frame_ms.push(ms(t));
    }

    /// A retouch rendered: into the queue, on disk.
    fn rendered(&mut self, r: Rendered, client: &Client) {
        self.rendering = self.rendering.saturating_sub(1);
        match r.out {
            Ok(Some(())) => {
                self.unsent_clean.push(&r.page, vec![crate::retouch::entry(&r.id, r.own)]);
                platform::save_kept("unsent-clean", client.base(), &self.unsent_clean.to_json());
            }
            Ok(None) => {
                self.changed_at.remove(&r.id);
            }
            Err(e) => {
                self.changed_at.remove(&r.id);
                self.told.push((true, format!("No se pudo preparar el retoque: {e}")));
                crate::telemetry::clean_saved(Some(&e));
            }
        }
    }

    /// Each frame, on every screen: a retouch that is due, the ones rendered, the server's answer, the next post.
    fn send_clean(&mut self, client: &Client, ctx: &egui::Context) {
        let now = Instant::now();
        if !std::mem::replace(&mut self.clean_loaded, true)
            && let Some(j) = platform::load_kept("unsent-clean", client.base())
        {
            let mut kept = crate::unsent::Unsent::from_json(&j);
            for (page, ops) in std::mem::take(&mut self.unsent_clean).drain() {
                kept.push(&page, ops);
            }
            self.unsent_clean = kept;
        }
        // (a save whose stamp never comes, its job failed: the page's pictures aren't held for it for ever)
        if self.sent > 0 && self.sent_at.is_some_and(|t| now.saturating_duration_since(t) > SENT_FOR) {
            self.sent = 0;
        }
        if self.timer.due(now, self.stroking, self.long_busy()) {
            self.save_clean(client, ctx);
        } else if self.retouched() {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
        while let Ok(r) = self.save_rx.try_recv() {
            self.rendered(r, client);
        }
        while let Ok(r) = self.clean_rx.try_recv() {
            let answer = crate::unsent::Answer::of(r.as_ref().err().map(|e| e.status));
            if self.unsent_clean.answered(answer, now) {
                self.told.push((false, "Retoques guardados".into()));
            }
            let id = self.clean_post.take().unwrap_or_default();
            match answer {
                crate::unsent::Answer::Later => {}
                crate::unsent::Answer::Taken => {
                    self.sent += 1;
                    self.sent_at = Some(now);
                    self.told_saved = true;
                    self.saved = None;
                    if let Some(t) = self.changed_at.remove(&id) {
                        self.saved_ms.push(ms(t));
                    }
                    crate::telemetry::clean_saved(None);
                }
                crate::unsent::Answer::Refused => {
                    let e = r.err().map(|e| e.to_string()).unwrap_or_default();
                    self.told.push((true, format!("El servidor rechazó un retoque: {e}")));
                    crate::telemetry::clean_saved(Some(&e));
                }
            }
            if answer != crate::unsent::Answer::Later {
                platform::blob_del(client.base(), &format!("{id}-before.png"));
                platform::blob_del(client.base(), &format!("{id}-after.png"));
                platform::save_kept("unsent-clean", client.base(), &self.unsent_clean.to_json());
            }
        }
        if self.unsent_clean.waiting() {
            ctx.request_repaint_after(crate::unsent::RETRY);
        }
        let Some((key, entry)) = self.unsent_clean.next_one(now) else { return };
        let id = crate::retouch::entry_id(&entry).to_string();
        let own = crate::retouch::entry_own(&entry);
        let Some((p, ch, pg)) = crate::pagestate::split_key(&key) else {
            self.unsent_clean.answered(crate::unsent::Answer::Refused, now);
            return;
        };
        self.clean_post = Some(id.clone());
        let (c, tx, ctx, server) = (client.clone(), self.clean_tx.clone(), ctx.clone(), client.base().to_string());
        platform::spawn(async move {
            let parts =
                off_frame(|| Some((platform::blob_get(&server, &format!("{id}-before.png"))?, platform::blob_get(&server, &format!("{id}-after.png"))?)));
            // (its files gone: nothing to send, ever)
            let r = match parts {
                Some((a, b)) => {
                    let (a, b) = off_frame(|| crate::retouch::slimmed(&a, &b)).unwrap_or((a, b));
                    c.clean_retouch(&p, &ch, &pg, &a, &b, own).await.map(|_| ())
                }
                None => Err(crate::api::ApiError { status: 400, error: "ya no está en este equipo".into(), left: 0 }),
            };
            let _ = tx.send(r);
            ctx.request_repaint();
        });
    }

    /// Limpiar en tu PC, started: its models first, then the reading. What it does shows in `local_clean` each frame.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn clean_local(&mut self) -> Result<(), String> {
        if self.local_clean.is_some() || self.long_busy() || self.reading_text().is_some() {
            return Err("Espera a que termine lo que está corriendo en la página".into());
        }
        self.clean_ready()?;
        self.local_clean_said = None;
        self.local_clean = Some((LocalClean::Models("Preparando los modelos".into()), Instant::now()));
        self.local_clean_step();
        Ok(())
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn local_clean_end(&mut self, bad: bool, words: String) {
        let secs = self.local_clean.take().map_or(0.0, |(_, t)| t.elapsed().as_secs_f32());
        let over = std::mem::take(&mut self.pieces_hidden);
        self.set_shown(&over, true);
        self.deselect();
        let _ = self.set_clean_tool(None);
        crate::telemetry::record(crate::telemetry::Ev::new("task").s("kind", "cleanlocal").s("result", if bad { "failed" } else { "ok" }).n("secs", secs as f64));
        self.local_clean_said = Some((bad, if bad { words } else { format!("{words} en {secs:.0} s, en tu PC") }));
    }

    /// Each frame while it runs: the models here, the reading started, the cleaning's end.
    #[cfg(not(target_arch = "wasm32"))]
    fn local_clean_step(&mut self) {
        let Some((stage, since)) = self.local_clean.clone() else { return };
        match stage {
            LocalClean::Models(_) => {
                use capikoma_core::models::{self, Have};
                let store = models::store();
                let waiting = |e: &mut Self, w: &str| e.local_clean = Some((LocalClean::Models(w.into()), since));
                match store.have(models::TEXTMASK) {
                    Have::Present | Have::Ready => {}
                    Have::Failed { why, .. } => return self.local_clean_end(true, format!("No se pudo descargar el modelo de texto: {why}")),
                    Have::Missing { .. } => {
                        store.get(&[models::TEXTMASK]);
                        return waiting(self, "Descargando el modelo de texto, 31 MB");
                    }
                    Have::Queued { .. } | Have::Downloading { .. } => return waiting(self, "Descargando el modelo de texto, 31 MB"),
                }
                match self.ensure_lama() {
                    Lama::Ready => {}
                    Lama::Downloading(part) => {
                        let w = part.map_or("Descargando Manga LaMa, 97 MB".to_string(), |p| format!("Descargando Manga LaMa, {:.0} %", p * 100.0));
                        return waiting(self, &w);
                    }
                    Lama::Failed(e) | Lama::Unavailable(e) => return self.local_clean_end(true, e),
                }
                if let Err(e) = self.set_clean_tool(Some(CleanTool::TextPieces)) {
                    return self.local_clean_end(true, e);
                }
                self.text_search_device();
                let page = self.open.as_ref().map(|o| o.page);
                // (the model reads the base: what is over it hidden while its job starts, as Buscar texto does)
                let over = self.over_the_base();
                self.set_shown(&over, false);
                self.pieces_said = None;
                match self.cap.host.start(crate::textsearch::DETECT, json!({}), page) {
                    Ok(_) => {
                        self.pieces_hidden.extend(over);
                        self.local_clean = Some((LocalClean::Finding, since));
                    }
                    Err(e) => {
                        self.set_shown(&over, true);
                        self.local_clean_end(true, format!("No se pudo buscar el texto: {e}"));
                    }
                }
            }
            LocalClean::Finding => {
                if self.reading_text().is_some() {
                    return;
                }
                // (its end said why it found nothing, or failed)
                if let Some(why) = self.pieces_said.clone() {
                    let none = why.starts_with("No encontró");
                    return self.local_clean_end(!none, if none { "No se encontró texto que limpiar".into() } else { why });
                }
                let over = std::mem::take(&mut self.pieces_hidden);
                self.set_shown(&over, true);
                self.trim_pieces();
                let Some(d) = self.cap.host.session().text_detection() else {
                    return self.local_clean_end(false, "No quedó texto por limpiar".into());
                };
                let (plain, rest, found) = local_targets(&d);
                if found == 0 {
                    return self.local_clean_end(false, "No se encontró texto que limpiar".into());
                }
                let Some(page) = self.open.as_ref().map(|o| o.page) else { return self.local_clean_end(true, "La página se cerró".into()) };
                // a plain balloon's letters: Capishot's Bubble Text Remover, exact and at once (one it refuses goes to Manga LaMa)
                if !plain.is_empty() {
                    let steps = json!({"steps": [{"pieces": plain, "method": "bubble", "sampleAllLayers": true, "allowDownload": false}]});
                    if let Err(e) = self.cap.host.execute_with("select.cleanPieces", steps, ExecOptions::on(page)) {
                        log::warn!("Limpiar en tu PC, the plain balloons: {e}");
                    }
                }
                // the rest: selected, and Manga LaMa's job on the selection
                // (the plain balloons' clean gave the pieces left new ids)
                let rest = if plain.is_empty() { rest } else { self.cap.host.session().text_detection().map_or(vec![], |d| { let (p, r, _) = local_targets(&d); [p, r].concat() }) };
                if rest.is_empty() {
                    return self.local_clean_end(false, format!("{found} {}", if found == 1 { "texto limpiado" } else { "textos limpiados" }));
                }
                if let Err(e) = self.cap.host.execute_with("select.textPieces", json!({"pieces": rest}), ExecOptions::on(page)) {
                    return self.local_clean_end(true, format!("No se pudo seleccionar el texto: {e}"));
                }
                match self.remove_selection() {
                    Ok(()) => self.local_clean = Some((LocalClean::Removing { found }, since)),
                    Err(e) => self.local_clean_end(true, e),
                }
            }
            LocalClean::Removing { found } => {
                if self.ai_busy() || self.pending_remove {
                    return;
                }
                self.trim_pieces();
                self.local_clean_end(false, format!("{found} {}", if found == 1 { "texto limpiado" } else { "textos limpiados" }));
            }
        }
    }

    /// Leer raw for the chapter: each page's raw fetched and read on this PC, off the frame, its script kept as it is
    /// read; the pages that have theirs are left as they are. `pages`: (page, its version for the picture's URL).
    #[cfg(not(target_arch = "wasm32"))]
    pub fn read_raw_chapter(&mut self, client: &Client, ctx: &egui::Context, work: &str, chapter: &str, pages: &[(String, u64)]) {
        use crate::rawscript::{ChapterMsg, ChapterRead, kept_name};
        if self.raw.chapter.is_some() {
            return;
        }
        let server = client.base().to_string();
        let todo: Vec<(String, u64)> =
            pages.iter().filter(|(pg, _)| crate::platform::blob_get(&server, &kept_name(&format!("{work}/{chapter}/{pg}"))).is_none_or(|b| b.iter().all(u8::is_ascii_whitespace))).cloned().collect();
        self.raw.chapter_said = None;
        if todo.is_empty() {
            self.raw.chapter_said = Some((false, "Todas las páginas ya tienen su guion del raw".into()));
            return;
        }
        let masker = self.cap.host.session().text_masker().cloned();
        let (tx, rx) = std::sync::mpsc::channel();
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.raw.chapter = Some(ChapterRead { of: todo.len(), done: 0, page: todo[0].0.clone(), stage: None, since: Instant::now(), rx, stop: stop.clone() });
        let (c, ctx, how, work, chapter) = (client.clone(), ctx.clone(), self.raw.how, work.to_string(), chapter.to_string());
        platform::spawn(async move {
            let t = Instant::now();
            let (mut read, mut texts, mut failed) = (0usize, 0usize, Vec::new());
            for (i, (pg, v)) in todo.iter().enumerate() {
                if stop.load(std::sync::atomic::Ordering::Relaxed) {
                    return;
                }
                let _ = tx.send(ChapterMsg::Page { done: i, page: pg.clone() });
                ctx.request_repaint();
                let (path, q) = crate::api::img_path(&work, &chapter, pg, "raw", 0, *v);
                let q: Vec<(&str, String)> = q.iter().map(|(k, v)| (*k, v.clone())).collect();
                let bytes = match c.bytes(&c.url(&path, &q)).await {
                    Ok(b) => b,
                    Err(e) => {
                        log::warn!("the raw of {pg}: {e}");
                        failed.push(pg.clone());
                        continue;
                    }
                };
                let (tx2, ctx2, stop2, masker2) = (tx.clone(), ctx.clone(), stop.clone(), masker.clone());
                let got = tokio::task::spawn_blocking(move || {
                    let img = image::load_from_memory(&bytes).map_err(|e| e.to_string())?.to_rgba8();
                    let (w, h) = (img.width() as usize, img.height() as usize);
                    let say = |s: crate::rawscript::Stage| {
                        let _ = tx2.send(ChapterMsg::Stage(s));
                        ctx2.request_repaint();
                    };
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| crate::rawscript::read(img.into_raw(), w, h, masker2, how, &say, &stop2)))
                        .unwrap_or_else(|_| Err("la lectura falló de forma inesperada".into()))
                })
                .await
                .unwrap_or_else(|e| Err(e.to_string()));
                match got {
                    Ok(d) => {
                        let key = format!("{work}/{chapter}/{pg}");
                        // (a page with no text keeps a note of it: it isn't read again each time)
                        let text = if d.text.trim().is_empty() { "# sin texto".to_string() } else { d.text };
                        let _ = crate::platform::blob_put(c.base(), &kept_name(&key), text.as_bytes());
                        crate::rawscript::keep_places(c.base(), &key, &d.reads.iter().map(|r| r.0.clone()).collect::<Vec<_>>());
                        read += 1;
                        texts += d.balloons;
                        let _ = tx.send(ChapterMsg::Kept(key));
                    }
                    Err(e) if stop.load(std::sync::atomic::Ordering::Relaxed) => {
                        log::info!("the chapter's reading stopped at {pg}: {e}");
                        return;
                    }
                    Err(e) => {
                        log::warn!("reading {pg}: {e}");
                        failed.push(pg.clone());
                    }
                }
            }
            let _ = tx.send(ChapterMsg::Done { read, texts, failed, secs: t.elapsed().as_secs_f32() });
            ctx.request_repaint();
        });
    }

    /// The new text's name again where Capishot renamed it by its words after the edit committed.
    fn keep_new_name(&mut self) {
        let Some((layer, name, left)) = self.name_kept.take() else { return };
        let Some(page) = self.open.as_ref().map(|o| o.page) else { return };
        fn name_of(list: &Value, id: u64) -> Option<String> {
            list.as_array()?.iter().find_map(|l| if l["id"] == id { l["name"].as_str().map(str::to_string) } else { name_of(&l["children"], id) })
        }
        let now = self.cap.host.inspect(page, InspectOptions::default()).ok().and_then(|i| name_of(&i["layers"], layer));
        if now.as_deref().is_some_and(|n| n != name)
            && let Err(e) = self.cap.host.execute_with("layer.setProps", json!({"layer": layer, "name": name}), ExecOptions::on(page))
        {
            log::warn!("naming the new text again: {e}");
        }
        if left > 1 {
            self.name_kept = Some((layer, name, left - 1));
        }
    }

    /// Letrear en tu PC: one entry a frame set where the raw has it, so the page fills in sight; then what it did.
    /// The raw's pixels around `rect` (a sound's letters, a little past them) put back over the cleaning, as a layer of
    /// language `lang`'s group under its texts: the sound as drawn in this language, whatever the cleaning took.
    fn raw_patch(&mut self, l: &mut LocalLetter, rect: [u32; 4], lang: &str) -> Result<(), String> {
        use base64::Engine as _;
        let page = self.open.as_ref().ok_or("no page open")?.page;
        if l.raw.is_none() {
            let base = self.top_id(BASE).ok_or("la página no tiene raw")?;
            let opts = RenderOptions { layers: Some(vec![LayerId(base)]), ..RenderOptions::default() };
            let r = self.cap.host.snapshot(page).map_err(err)?.render(&opts).map_err(err)?;
            l.raw = Some((r.pixels, r.width, r.height));
        }
        let (rgba, w, h) = l.raw.as_ref().ok_or("sin raw")?;
        let pad = ((rect[3].saturating_sub(rect[1])).min(rect[2].saturating_sub(rect[0])) / 6).clamp(4, 24);
        let (x0, y0) = (rect[0].saturating_sub(pad), rect[1].saturating_sub(pad));
        let (x1, y1) = ((rect[2] + pad).min(*w), (rect[3] + pad).min(*h));
        if x1 <= x0 || y1 <= y0 {
            return Ok(());
        }
        let (cw, ch) = (x1 - x0, y1 - y0);
        let mut crop = Vec::with_capacity((cw * ch * 4) as usize);
        for y in y0..y1 {
            let at = ((y * w + x0) * 4) as usize;
            crop.extend_from_slice(&rgba[at..at + (cw * 4) as usize]);
        }
        let png = crate::regen::png_rgba(&crop, cw, ch)?;
        let group = format!("lang_{lang}");
        let tree = self.cap.host.inspect(page, InspectOptions::default()).map_err(err)?["layers"].clone();
        let gid = tree.as_array().and_then(|a| a.iter().find(|x| x["name"] == group.as_str())).map(|g| g["id"].clone()).ok_or_else(|| format!("la página no tiene {group}"))?;
        let name = format!("sfx_raw_{x0}_{y0}");
        self.cap
            .host
            .group(Some(page), |h| {
                h.execute("layer.select", json!({"layer": gid}))?;
                let r = h.execute("layer.new.layer", json!({}))?;
                h.execute("layer.setProps", json!({"layer": r["layer"], "name": name}))?;
                h.execute("layer.moveTo", json!({"layer": r["layer"], "target": gid, "position": "into"}))?;
                h.execute("layer.putPixels", json!({"layer": r["layer"], "png": base64::engine::general_purpose::STANDARD.encode(&png), "x": x0, "y": y0, "mode": "over"}))?;
                Ok(r)
            })
            .map_err(err)?;
        Ok(())
    }

    fn local_letter_step(&mut self) {
        let Some(mut l) = self.local_letter.take() else { return };
        let key = self.open.as_ref().map(|o| o.key.clone()).unwrap_or_default();
        // (the sounds' fonts first, a few seconds at most: one that doesn't come keeps its tag's)
        if let Some((rx, left)) = l.fonts.as_mut() {
            let mut got = vec![];
            while let Ok(x) = rx.try_recv() {
                *left -= 1;
                got.push(x);
            }
            for (k, found) in got {
                let font = found.map(|(family, file)| {
                    // (a library font the page hasn't loaded: into its fonts first, or it's drawn in the default one)
                    if let Some((file, bytes)) = file {
                        self.add_font(&file, &family, bytes);
                        if let Some(o) = self.open.as_mut() {
                            o.families.insert(file, family.clone());
                        }
                    }
                    family
                });
                if let Some(e) = l.queue.get_mut(k) {
                    e.0.font = font;
                }
            }
            // (Buscar fuente's index of the whole library is built at its first search, some 16 s: the sounds wait for it)
            if *left > 0 && l.since.elapsed().as_secs_f32() < 25.0 {
                self.local_letter = Some(l);
                return;
            }
            l.fonts = None;
        }
        // (a sound the reading couldn't make sense of, «S.I» for a drawn SHU: left as drawn rather than lettered wrong)
        let garbled = crate::rawscript::garbled;
        let kept_sound = l.queue.front().is_some_and(|e| e.2 && (l.sfx != crate::rules::SfxMode::Full || garbled(&e.0.text)));
        if kept_sound && let Some((mut p, r, _)) = l.queue.pop_front() {
            // (a sound left as drawn: the raw's own over the cleaning, in this language only; a note beside it, small)
            if let Err(e) = self.raw_patch(&mut l, r.rect, &p.lang) {
                log::warn!("letrear en tu PC, un SFX como está: {e}");
                l.failed += 1;
            }
            if l.sfx == crate::rules::SfxMode::Note && !garbled(&p.text) {
                let dpi = f64::from(self.page_dpi().max(1.0));
                let letter = (f64::from(r.letter.max(12)) * 0.45).clamp(14.0, 30.0);
                p.size = Some(((letter / 0.72 * 72.0 / dpi) * 10.0).round() / 10.0);
                p.tag = l.note_tag.clone();
                p.outline = Some((letter * 0.22).round().max(2.0) as f32);
                let b = r.rect.map(f64::from);
                let (cx, gap) = ((b[0] + b[2]) / 2.0, letter * 0.6);
                let below = b[3] + gap + letter;
                let page_h = self.page_size().map_or(f64::MAX, |(_, h)| f64::from(h));
                let y = if below + letter < page_h { below } else { (b[1] - gap - letter).max(letter) };
                if let Err(e) = self.paste_at([cx, y], None, &p) {
                    log::warn!("letrear en tu PC, la nota de un SFX: {e}");
                    l.failed += 1;
                }
            }
        } else if let Some((mut p, r, sound)) = l.queue.pop_front() {
            // (letters as tall as the raw's: a line's thickness is its capitals' height, about 0.72 of a comic font's
            // size. Tilted hand lettering makes a line thicker than its letters: in a balloon what doesn't fit shrinks,
            // out of one the text stays within the room the raw's took)
            let (b, letter) = (r.rect, r.letter);
            p.room = Some([f64::from(b[2].saturating_sub(b[0])), f64::from(b[3].saturating_sub(b[1]))]);
            if letter > 0 {
                let pt = f64::from(letter) / 0.72 * 72.0 / f64::from(self.page_dpi().max(1.0));
                p.size = Some((pt * 10.0).round() / 10.0);
            }
            // (dark letters ringed in white: white letters on black need no ring)
            let dark = u32::from(r.color[0]) * 299 + u32::from(r.color[1]) * 587 + u32::from(r.color[2]) * 114 < 100_000;
            if r.halo && dark {
                p.outline = Some((f64::from(letter.max(8)) * 0.18).round().max(2.0) as f32);
            }
            // (a sound copies the raw's: its colour and its slant)
            if sound {
                p.color = Some(r.color);
                p.tilt = r.tilt;
                // (light letters drawn on the art have a dark edge in the raw, «FWP» white ringed in black: the same)
                let light = u32::from(r.color[0]) * 299 + u32::from(r.color[1]) * 587 + u32::from(r.color[2]) * 114 > 170_000;
                // (and dark ones ringed white, as the approved Fire Punch's sounds on the art: legible on any drawing)
                p.outline = Some((f64::from(letter.max(8)) * if light { 0.1 } else { 0.07 }).round().max(3.0) as f32);
            }
            let (x, y, w, h) = (f64::from(b[0]), f64::from(b[1]), f64::from(b[2].saturating_sub(b[0])), f64::from(b[3].saturating_sub(b[1])));
            let at = [x + w / 2.0, y + h / 2.0];
            // (where the raw's letters were, with room for a translation a little longer: two texts of one double
            // balloon each in its own place, never both in the whole balloon)
            // (a sound's Spanish is often longer than the raw's, «DAMN!» ¡MALDICIÓN!: more room across)
            // (as wide as there's room: up to 40 % more each side, stopping short of the next text beside it, the other
            // lobe of a double balloon; the translation is longer than the raw and a narrow box cuts its words)
            // (and room for a line more above and below: a translation of one line often needs two, «LORD» SEÑOR / ...,
            // and a box as tall as the raw's line only shrinks its letters; stopping short of the texts above and below)
            let (pw, ph) = if sound { (w * 0.4, h * 0.15) } else { (w * 0.4, (h * 0.1).max(f64::from(letter) * 0.75)) };
            let (mut left, mut right) = (x - pw, x + w + pw);
            let (mut top, mut bottom) = (y - ph, y + h + ph);
            for o in &l.others {
                let o = o.map(f64::from);
                if o[0] < x + w && o[2] > x && o[1] < y + h && o[3] > y {
                    continue;
                }
                let level = o[1].max(y) < o[3].min(y + h);
                let column = o[0].max(x) < o[2].min(x + w);
                if level {
                    if o[2] <= x {
                        left = left.max(o[2] + 6.0);
                    } else {
                        right = right.min(o[0] - 6.0);
                    }
                } else if column {
                    if o[3] <= y {
                        top = top.max(o[3] + 6.0);
                    } else {
                        bottom = bottom.min(o[1] - 6.0);
                    }
                }
            }
            let (top, bottom) = (top.min(y), bottom.max(y + h));
            let mut wide = [left.min(x), top, (right.max(x + w)) - left.min(x), bottom - top];
            // (and within its balloon: its white's box less its round edge, a tenth each side)
            if let Some(b) = r.balloon {
                let b = b.map(f64::from);
                let (bw, bh) = (b[2] - b[0], b[3] - b[1]);
                let (b0, b1, b2, b3) = (b[0] + bw * 0.12, b[1] + bh * 0.1, b[2] - bw * 0.12, b[3] - bh * 0.1);
                let (x0, y0) = (wide[0].max(b0).min(x), wide[1].max(b1).min(y));
                let (x1, y1) = ((wide[0] + wide[2]).min(b2).max(x + w), (wide[1] + wide[3]).min(b3).max(y + h));
                wide = [x0, y0, x1 - x0, y1 - y0];
            }
            // (a text alone in its balloon: Capishot's balloon fit, at the balloon's middle, the words laid in its shape and
            // centred both ways, as a letterer does; so too the columns of a Japanese balloon. Two texts or more in one
            // balloon, a double one: each in its part, as wide as its part lets it)
            let alone = r.balloon.is_some_and(|b| {
                let inside = |o: &[u32; 4]| {
                    let (cx, cy) = ((o[0] + o[2]) / 2, (o[1] + o[3]) / 2);
                    cx >= b[0] && cx <= b[2] && cy >= b[1] && cy <= b[3]
                };
                l.others.iter().filter(|o| inside(o)).count() <= 1
            });
            // (a tall narrow place, a cry down a column, stays where the raw draws it: the white around it may be the whole panel)
            let tall = h > w * 2.5;
            // (alone in its balloon: laid by its oval, at the size the raw's letters ask)
            p.balloon = r.balloon.filter(|_| alone && !sound && !tall && !r.columns).map(|b| b.map(f64::from));
            p.oval = p.balloon.is_some();
            let at = match r.balloon.filter(|_| alone && !sound && !tall && p.balloon.is_none()) {
                Some(b) => [f64::from(b[0] + b[2]) / 2.0, f64::from(b[1] + b[3]) / 2.0],
                None => at,
            };
            // (a sound is loose on the art, whatever white the balloon finder saw around it: it fills the raw's box)
            // (a part of a double balloon, or text on the art: laid the same way, in the box of room around the raw's letters)
            if !r.columns && !sound && !tall && p.balloon.is_none() && letter > 0 {
                // (a part of a double balloon: the room its part gives; no balloon found, a small one the finder missed or
                // the art: hardly wider than the raw's letters, as the approved Fire Punch's, so it stays in what it was in)
                p.balloon = Some(if r.balloon.is_some() {
                    [wide[0], wide[1], wide[0] + wide[2], wide[1] + wide[3]]
                } else {
                    // (a quarter of a line more above and below: a small balloon the finder missed is hardly bigger)
                    let line = f64::from(letter) * 1.3 * 0.25;
                    [x - w * 0.08, y - line, x + w * 1.08, y + h + line]
                });
                p.oval = false;
            }
            let zone = if r.columns || sound || alone { None } else { self.page_size().map_or(Some(wide), |(sw, sh)| clip_box(wide, [f64::from(sw), f64::from(sh)])) };
            // (a Japanese column is about as wide as its letters are tall: Latin capitals read well at a little over half
            // of that; the balloon's fit shrinks what doesn't fit)
            if r.columns {
                p.size = p.size.map(|pt| (pt * 0.6 * 10.0).round() / 10.0);
            }
            // (a short cry or sound in a tall narrow place, as the raw draws it: down in a column, one letter a line)
            let letters = p.text.chars().filter(|c| c.is_alphabetic()).count();
            let mut column_in: Option<(f64, f64, f64)> = None;
            if !r.columns && h > w * 2.5 && (1..=14).contains(&letters) && p.text.split_whitespace().count() <= 3 {
                p.text = column_text(&p.text);
                p.pitch = None;
                // (a column as tall as the raw's: its box filled; never past its panel's white, «¡UAAAH!» down a whole panel)
                p.fill = true;
                if let (Some(bal), Some([rw, rh])) = (r.balloon, p.room) {
                    let room_h = f64::from(bal[3].saturating_sub(bal[1])) * 0.92 / 1.25;
                    p.room = Some([rw, rh.min(room_h)]);
                    column_in = Some((f64::from(bal[1]), f64::from(bal[3]), rh.min(room_h) * 1.25));
                }
            } else {
                // (a sound as big as the raw's: its box filled; so too a short cry, «¡AH!», «GAH.», drawn as big as it is)
                let cry = letters <= 4 && p.text.split_whitespace().count() <= 2 && p.text.chars().any(|c| matches!(c, '!' | '.' | '?' | '…'));
                p.fill = sound || cry;
            }
            // (lines as tall as the approved Fire Punch's: 1.3 times the raw's letters in a balloon, 1.2 out of one)
            if letter > 0 && !sound && !r.columns && !p.text.contains('\n') {
                // (a narration or a thought is lettered a little smaller than a balloon's dialogue: 0.9 of it)
                let quiet = p.tag.as_ref().is_some_and(|t| matches!(t.role.as_str(), "narration" | "thought"));
                // (big raw letters, a narration's or a title's 40 to 55 px, are lettered smaller than in proportion: the
                // approved Fire Punch's are 0.81 of the rule there)
                let big = if (38..56).contains(&letter) { 0.81 } else { 1.0 };
                // (a shout of whole words is lettered no bigger than its raw's in proportion: the approved Fire Punch's GRITO
                // lines are 0.81 of the rule)
                let shout = !p.fill && p.tag.as_ref().is_some_and(|t| t.role == "shout");
                // (a short cry, «¡AH!», «GAH.», «OH», in its balloon: drawn bigger than the raw's, 1.3 times a line of
                // dialogue; a short word, «¡NO!», «LUNA.», isn't one)
                let cry = p.fill && (1..=3).contains(&letters) && p.text.chars().filter(|c| c.is_alphabetic()).all(|c| "AEOUHGJY".contains(c.to_ascii_uppercase()));
                p.pitch = Some(f64::from(letter) * if r.balloon.is_some() { 1.3 } else { 1.2 } * if quiet { 0.78 } else { 1.0 } * big * if shout { 0.81 } else { 1.0 } * if cry { 1.3 } else { 1.0 });
            }
            // (a column's middle where its whole height stays inside its panel)
            let at = match column_in {
                Some((top, bottom, tall_h)) => {
                    let (lo, hi) = (top + tall_h / 2.0 + 4.0, bottom - tall_h / 2.0 - 4.0);
                    [at[0], if hi > lo { at[1].clamp(lo, hi) } else { (top + bottom) / 2.0 }]
                }
                None => at,
            };
            match self.paste_at(at, zone, &p) {
                Ok(true) if !sound => l.loose += 1,
                Ok(_) => {}
                Err(e) => {
                    log::warn!("letrear en tu PC: {e}");
                    l.failed += 1;
                }
            }
        }
        if !l.queue.is_empty() {
            self.local_letter = Some(l);
            return;
        }
        let secs = l.since.elapsed().as_secs_f32();
        let set = l.of - l.failed;
        crate::telemetry::record(crate::telemetry::Ev::new("task").s("kind", "letterlocal").n("secs", f64::from(secs)).n("balloons", set as f64).n("failed", l.failed as f64));
        let mut words = format!("{set} {} en {secs:.0} s, en tu PC", if set == 1 { "texto puesto" } else { "textos puestos" });
        if l.failed > 0 {
            words += &format!(". {} no se {}", l.failed, if l.failed == 1 { "pudo poner" } else { "pudieron poner" });
        }
        if let Some((entries, places)) = l.uneven {
            words += &format!(". El guion tiene {entries} entradas y el raw {places} textos: revisa las últimas");
        }
        self.local_letter_said = Some((key, l.failed > 0 && set == 0, words));
    }

    /// Guion RAW's Leer raw: the page's base read on this PC, off the frame; what it says comes to `raw` each frame.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn read_raw(&mut self, ctx: &egui::Context) {
        if self.raw.running() {
            return;
        }
        let Some(o) = self.open.as_ref() else {
            self.raw.said = Some((true, "La página todavía se está abriendo".into()));
            return;
        };
        let Ok(snap) = self.cap.host.snapshot(o.page) else {
            self.raw.said = Some((true, "No se pudo leer la página".into()));
            return;
        };
        // (asked from outside its tab: the reading is this page's from its first frame)
        let (server, key) = (self.server_base.clone(), o.key.clone());
        self.raw.show(&server, &key);
        // (the raw as it came: `_base` alone, nothing cleaned or lettered over it)
        let layers: Vec<LayerId> = self.top_id(BASE).map(LayerId).into_iter().collect();
        let opts = RenderOptions { layers: Some(layers), ..RenderOptions::default() };
        let masker = self.cap.host.session().text_masker().cloned();
        let (tx, rx) = std::sync::mpsc::channel();
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (how, ctx, stop2) = (self.raw.how, ctx.clone(), stop.clone());
        self.raw.rx = Some(rx);
        self.raw.stop = stop;
        self.raw.said = None;
        self.raw.stage = Some(crate::rawscript::Stage::Page);
        self.raw.since = Some(Instant::now());
        crate::panes_view::run(move || {
            let say = |s: crate::rawscript::Stage| {
                let _ = tx.send(crate::rawscript::Msg::Stage(s));
                ctx.request_repaint();
            };
            let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let r = snap.render(&opts).map_err(err)?;
                crate::rawscript::read(r.pixels, r.width as usize, r.height as usize, masker, how, &say, &stop2)
            }))
            .unwrap_or_else(|_| Err("La lectura falló de forma inesperada".into()));
            let _ = tx.send(crate::rawscript::Msg::Done(out));
            ctx.request_repaint();
        });
    }

    /// The window closes: the retouches so far kept on this PC first (they go at the next start). A moment at most.
    pub fn keep_for_later(&mut self, client: &Client, ctx: &egui::Context) {
        self.send_texts(client, ctx);
        if self.retouched() {
            self.save_clean(client, ctx);
        }
        let until = Instant::now() + std::time::Duration::from_secs(15);
        while self.rendering > 0 && Instant::now() < until {
            match self.save_rx.recv_timeout(std::time::Duration::from_millis(100)) {
                Ok(r) => self.rendered(r, client),
                Err(_) => continue,
            }
        }
    }

    /// What the server hasn't taken yet of the open page's retouches, put over its clean view: the page as the person
    /// left it (they were kept across leaving it or closing the app).
    fn lay_kept(&mut self, ctx: &egui::Context) {
        let Some(o) = self.open.as_ref() else { return };
        let ids: Vec<String> = self.unsent_clean.of(&o.key).iter().map(|e| crate::retouch::entry_id(e).to_string()).collect();
        if ids.is_empty() {
            return;
        }
        let Ok(snap) = self.cap.host.snapshot(o.page) else { return };
        let (opts, key, tx, ctx) = (self.clean_layers(), o.key.clone(), self.pics_tx.clone(), ctx.clone());
        let server = self.server_base.clone();
        crate::panes_view::run(move || {
            let pic = snap.render(&opts).map_err(err).and_then(|mut r| {
                for id in &ids {
                    if let (Some(a), Some(b)) =
                        (platform::blob_get(&server, &format!("{id}-before.png")), platform::blob_get(&server, &format!("{id}-after.png")))
                    {
                        crate::retouch::lay_over(&mut r.pixels, r.width, &a, &b)?;
                    }
                }
                Ok(Pic { w: r.width, h: r.height, rgba: r.pixels })
            });
            let _ = tx.send((key, FONDO_KEPT, pic));
            ctx.request_repaint();
        });
    }

    /// The open page's documents closed (their fonts let go with them).
    pub fn close(&mut self) {
        self.shots.clear();
        self.clean_tool = None;
        self.before = None;
        self.timer.clear();
        self.stroking = false;
        self.sent = 0;
        self.held = false;
        self.told_saved = false;
        self.paste = None;
        self.link_arm = None;
        self.link_picked = None;
        self.mark_text = None;
        self.new_text = None;
        self.pasted.clear();
        self.selection = None;
        let _ = self.cap.host.set_tool("hand");
        for o in [self.open.take(), self.aside.take()].into_iter().flatten() {
            self.close_docs(&o);
        }
    }

    fn close_docs(&mut self, o: &Open) {
        for id in [o.raw, o.page] {
            if let Err(e) = self.cap.host.close(id, true) {
                log::warn!("closing {}: {e}", id.0);
            }
        }
    }

    /// Shows view `view` of the open page: its document shown (the other hidden, kept warm), the page document's
    /// named view applied. A view the page doesn't have shows the clean one (else the raw).
    pub fn show(&mut self, view: &str) {
        let Some(o) = self.open.as_mut() else { return };
        let view = if view == "raw" || o.views.iter().any(|v| v == view) {
            view.to_string()
        } else if o.views.iter().any(|v| v == "clean") {
            "clean".into()
        } else {
            "raw".into()
        };
        if o.view == view {
            return;
        }
        let t = Instant::now();
        // (the other document, at the same place on screen: the raw is smaller than the page)
        let (from, to) = (if doc_of(&o.view) == Doc::Raw { o.raw } else { o.page }, if doc_of(&view) == Doc::Raw { o.raw } else { o.page });
        let fitted = self.fit.camera.is_some() && self.fit.camera == self.cap.view.camera(from);
        if from != to
            && !o.view.is_empty()
            && let Some(c) = self.cap.view.camera(from)
            && let (Some(a), Some(b)) = (doc_size(&self.cap.host, from), doc_size(&self.cap.host, to))
        {
            let (kx, ky) = (b[0] as f32 / a[0].max(1) as f32, b[1] as f32 / a[1].max(1) as f32);
            self.cap
                .view
                .set_camera(to, CameraChange::Set { zoom: Some(c.zoom / kx), center: Some([c.center[0] * kx, c.center[1] * ky]), rotation: Some(c.rotation) });
            self.fit = Fitted { doc: Some(to), size: self.fit.size, camera: None, asked: fitted };
        }
        let h = &mut self.cap.host;
        let shown = match doc_of(&view) {
            Doc::Raw => h.show(o.raw, true),
            Doc::Page => {
                if let Err(e) = h.execute_with("document.views.apply", json!({"name": view}), ExecOptions::silent(o.page)) {
                    log::warn!("views.apply {view}: {e}");
                }
                h.show(o.page, true)
            }
        };
        if let Err(e) = shown {
            log::warn!("show {view}: {e}");
        }
        o.view = view;
        o.switch_ms = ms(t);
    }

    /// How Capishot draws the shown document: `gpu`, or why not (its reason's kind).
    pub fn render_path(&self) -> &'static str {
        let Some(d) = self.shown() else { return "" };
        self.cap.view.app().render_path.current(d.0).map_or("gpu", |r| r.kind())
    }

    /// The shown document.
    pub fn shown(&self) -> Option<DocumentId> {
        let o = self.open.as_ref()?;
        (!o.view.is_empty()).then_some(if doc_of(&o.view) == Doc::Raw { o.raw } else { o.page })
    }

    /// The zoom in the page document's pixels (device pixels per document pixel), whichever pane is live.
    pub fn zoom(&self) -> Option<f32> {
        let o = self.open.as_ref()?;
        let d = self.shown()?;
        let k = match (doc_size(&self.cap.host, d), doc_size(&self.cap.host, o.page)) {
            (Some(a), Some(b)) => a[0] as f32 / b[0].max(1) as f32,
            _ => 1.0,
        };
        self.cap.view.camera(d).map(|c| c.zoom * k)
    }

    /// The shown document and its camera (follow.rs moves it).
    pub fn cam(&self) -> Option<(u64, crate::follow::Cam)> {
        let d = self.shown()?;
        self.cap.view.camera(d).map(|c| (d.0, crate::follow::Cam { zoom: c.zoom, center: c.center }))
    }

    pub fn set_cam(&mut self, c: crate::follow::Cam) {
        if let Some(d) = self.shown() {
            self.cap.view.set_camera(d, CameraChange::Set { zoom: Some(c.zoom), center: Some(c.center), rotation: None });
        }
    }

    /// How many type layers the page has, and how many ops went in place (a run's numbers).
    pub fn texts_count(&self) -> usize {
        self.open.as_ref().map_or(0, |o| o.texts.len())
    }

    pub fn ops_in_place(&self) -> u32 {
        self.open.as_ref().map_or(0, |o| o.in_place.0 as u32)
    }

    /// The shown document's size, px.
    pub fn shown_size(&self) -> Option<[f32; 2]> {
        let d = self.shown()?;
        self.cap.host.documents().into_iter().find(|x| x.id == d).map(|x| [x.width as f32, x.height as f32])
    }

    /// A job's picture still on its way: the newest waits for it.
    pub fn live_busy(&self) -> bool {
        self.live_busy.load(Ordering::Relaxed)
    }

    /// A job's picture of the page so far (`url`) as the clean view, while its layers aren't saved yet; never over
    /// retouches not sent.
    pub fn live_clean(&mut self, client: &Client, ctx: &egui::Context, url: String) {
        let Some(key) = self.open.as_ref().map(|o| o.key.clone()) else { return };
        if self.retouched() || self.stroking || self.own_on_its_way() || self.sent > 0 {
            return;
        }
        let size = self.page_size();
        let (c, tx, ctx, busy) = (client.clone(), self.pics_tx.clone(), ctx.clone(), self.live_busy.clone());
        busy.store(true, Ordering::Relaxed);
        platform::spawn(async move {
            match c.bytes(&url).await {
                Ok(b) => {
                    let pic = off_frame(move || Pic::decode(&b, size));
                    let _ = tx.send((key, FONDO, pic));
                }
                Err(e) => log::warn!("the job's picture of {key}: {e}"),
            }
            busy.store(false, Ordering::Relaxed);
            ctx.request_repaint();
        });
    }

    pub fn zoom_by(&mut self, f: f32) {
        if let Some(d) = self.shown() {
            self.cap.view.set_camera(d, CameraChange::ZoomBy(f));
        }
    }

    pub fn fit(&mut self) {
        if let Some(d) = self.shown() {
            self.cap.view.set_camera(d, CameraChange::Fit);
            self.fit.asked = true;
        }
    }

    /// The text being typed ended, as a click away would (Capishot's session is the view's only while it draws: lent).
    fn end_typing(&mut self) {
        let (h, v) = (&mut self.cap.host, &mut self.cap.view);
        std::mem::swap(h.session_mut(), &mut v.app_mut().session);
        photocraft_ui_egui::type_tool::commit(v.app_mut());
        std::mem::swap(h.session_mut(), &mut v.app_mut().session);
    }

    /// What the next new text is set in, as it's pressed at `at`: what the panel set for it, else the nearest text's style,
    /// else the work's Texto. It takes its colour from the foreground only for that moment: what Limpieza's cuentagotas
    /// sampled stays Limpieza's.
    fn new_text_look(&mut self, at: Option<[f64; 2]>) {
        // (it starts empty: a text left without words goes, no placeholder stays on the page)
        if let Err(e) = self.cap.host.execute("prefs.set", json!({"path": "type.fillNewTypeLayersWithPlaceholder", "value": false})) {
            log::warn!("the type tool's placeholder: {e}");
        }
        let Some(page) = self.open.as_ref().filter(|_| self.cap.view.app().ui.text_edit.is_none()).map(|o| o.page) else { return };
        let group_name = self.new_text_group();
        let tree = self.cap.host.inspect(page, InspectOptions::default()).map(|i| i["layers"].clone()).unwrap_or_default();
        let group = crate::liveops::find(&tree, &group_name);
        let kids = group.and_then(|g| g["children"].as_array().cloned()).unwrap_or_default();
        // (Capishot makes it above the active layer: one of the language shown, so it starts among its texts)
        if let Some(g) = group.filter(|_| !kids.iter().any(|k| k["selected"] == true)) {
            let target = kids.first().unwrap_or(g)["id"].clone();
            if let Err(e) = self.cap.host.execute_with("layer.select", json!({"layer": target}), ExecOptions::silent(page)) {
                log::warn!("the new text's place: {e}");
            }
        }
        let look = self.next_look(at);
        self.placing = Some(
            crate::textstyle::FxChange::between((None, None, None), (look.stroke.as_ref(), look.gradient.as_ref(), look.shadow.as_ref()))
                .with_extra(&crate::textstyle::Extra::default(), &look.extra),
        );
        let was = self.colors().0;
        if let Some(c) = crate::guion::rgb(&look.color) {
            self.fg_back.get_or_insert(was);
            self.set_color("foreground", c);
        }
        let opts = &mut self.cap.view.app_mut().ui.tool_options;
        opts.type_font = if look.font.is_empty() { "Inter".into() } else { look.font.clone() };
        opts.type_style = if look.face.is_empty() { "Regular".into() } else { look.face.clone() };
        opts.type_size = look.size;
        opts.type_align = look.align.clone();
        let d = &mut opts.type_style_defaults;
        d.insert("fauxBold".into(), json!(look.bold));
        d.insert("fauxItalic".into(), json!(look.italic));
        d.insert("caps".into(), json!(if look.caps { "all" } else { "normal" }));
        d.insert("leading".into(), look.leading.map_or(json!("auto"), |v| json!(v)));
    }

    /// A new text of the type tool goes in the language shown as soon as it is made (Capishot puts it beside the active
    /// layer, not in an empty group), in its undo step; when its typing ends, it is named like the page's other texts.
    /// -> it ended.
    fn follow_new_text(&mut self) -> bool {
        let Some(page) = self.open.as_ref().map(|o| o.page) else { return false };
        let edit = self.cap.view.app().ui.text_edit.as_ref().filter(|e| e.created && e.document == Some(page.0)).map(|e| (e.layer, e.session.clone()));
        // (nothing being typed nor just typed, the usual frame: no look at the page's layers, which reads every layer's
        // bounds and was a third of the page's frame)
        if edit.is_none() && self.new_text.is_none() {
            return false;
        }
        let group = self.new_text_group();
        if edit.is_some() && self.new_text.is_none() {
            let (layer, session) = edit.clone().unwrap_or_default();
            let tree = self.cap.host.inspect(page, InspectOptions::default()).map(|i| i["layers"].clone()).unwrap_or_default();
            if let Some(g) = crate::liveops::find(&tree, &group).filter(|g| !g["children"].as_array().is_some_and(|k| k.iter().any(|k| k["id"] == layer))) {
                let moved = self.cap.host.execute_with(
                    "layer.moveTo",
                    json!({"layer": layer, "target": g["id"], "position": "into", "coalesce": session}),
                    ExecOptions::on(page),
                );
                if let Err(e) = moved {
                    self.told.push((true, format!("No se pudo poner el texto en la página: {e}")));
                }
            }
            self.dress_new_text(layer, &session);
            self.new_text = edit;
            return false;
        }
        if edit.is_some() {
            return false;
        }
        let Some((layer, session)) = self.new_text.take() else { return false };
        let tree = self.cap.host.inspect(page, InspectOptions::default()).map(|i| i["layers"].clone()).unwrap_or_default();
        let kids = crate::liveops::find(&tree, &group).and_then(|g| g["children"].as_array().cloned()).unwrap_or_default();
        if kids.iter().any(|k| k["id"] == layer) {
            let others: Vec<Value> = kids.into_iter().filter(|k| k["id"] != layer).collect();
            let name = paste_name(&tree, &others, None);
            if let Err(e) = self.cap.host.execute_with("layer.setProps", json!({"layer": layer, "name": name, "coalesce": session}), ExecOptions::on(page)) {
                log::warn!("naming the new text: {e}");
            }
            self.name_kept = Some((layer, name.clone(), 30));
            self.typed_new.push(format!("{group}/{name}"));
            // (dragged as a box: words break with the hyphen of its language)
            let lang = group.trim_start_matches("lang_");
            if let Err(e) = crate::text_edit::hyphenate_words(&mut self.cap.host, page, layer, lang, Some(&session)) {
                log::warn!("the new text's hyphens: {e}");
            }
        }
        true
    }

    /// Texto en globo armed: over the live canvas, a click puts the entry in the balloon under it, a drag draws the box it
    /// goes in (fitted to it); Space or the middle button pans, the wheel zooms, as with any tool.
    fn paste_zone(&mut self, ui: &mut egui::Ui, rect: egui::Rect, p: &Paste) {
        let ctx = ui.ctx().clone();
        let ppp = ctx.pixels_per_point();
        let start_id = egui::Id::unique("paste-zone-start");
        let space = ctx.input(|i| i.key_down(egui::Key::Space));
        let mut placed: Option<([f64; 2], Option<[f64; 4]>)> = None;
        let area = egui::Area::new(egui::Id::unique("paste-zone")).order(egui::Order::Middle).fixed_pos(rect.min).show(&ctx, |ui| {
            let (r, resp) = ui.allocate_exact_size(rect.size(), egui::Sense::click_and_drag());
            let panning = space || ctx.input(|i| i.pointer.middle_down());
            let resp = resp.on_hover_cursor(if panning { egui::CursorIcon::Grabbing } else { egui::CursorIcon::Crosshair });
            if resp.hovered() {
                let (zoom, scroll, at) = ctx.input(|i| (i.zoom_delta(), i.smooth_scroll_delta, i.pointer.hover_pos()));
                let factor = zoom * (scroll.y / 400.0).exp();
                if let Some(at) = at.filter(|_| (factor - 1.0).abs() > 1e-4) {
                    self.zoom_in_pane(rect, at, factor, ppp);
                }
                arming_label(&ctx, &p.text);
            }
            if panning && (resp.dragged() || ctx.input(|i| i.pointer.middle_down())) {
                self.pan_panes(ctx.input(|i| i.pointer.delta()), ppp);
                ctx.memory_mut(|m| m.data.remove_temp::<egui::Pos2>(start_id));
                return;
            }
            let doc = |e: &Editor, q: egui::Pos2| e.page_point_in_pane(rect, q);
            if resp.drag_started_by(egui::PointerButton::Primary)
                && let Some(at) = resp.interact_pointer_pos()
            {
                ctx.memory_mut(|m| m.data.insert_temp(start_id, at));
            }
            let start: Option<egui::Pos2> = ctx.memory(|m| m.data.get_temp(start_id));
            if let (Some(a), Some(b)) = (start, resp.interact_pointer_pos().or(ctx.pointer_latest_pos())) {
                let zone = egui::Rect::from_two_pos(a, b);
                if resp.dragged_by(egui::PointerButton::Primary) {
                    ui.painter().rect_stroke(zone, 2.0, egui::Stroke::new(1.5, crate::theme::accent()), egui::StrokeKind::Outside);
                }
                if resp.drag_stopped() {
                    ctx.memory_mut(|m| m.data.remove_temp::<egui::Pos2>(start_id));
                    // (a drag too short to be a box is a click)
                    if let (Some(da), Some(db)) = (doc(self, a), doc(self, b)) {
                        let (x0, y0, x1, y1) = (da[0].min(db[0]), da[1].min(db[1]), da[0].max(db[0]), da[1].max(db[1]));
                        placed = Some(if zone.width() >= 12.0 && zone.height() >= 12.0 {
                            ([(x0 + x1) / 2.0, (y0 + y1) / 2.0], Some([x0, y0, x1 - x0, y1 - y0]))
                        } else {
                            (db, None)
                        });
                    }
                }
            }
            if resp.clicked_by(egui::PointerButton::Primary)
                && let Some(at) = resp.interact_pointer_pos().and_then(|q| doc(self, q))
            {
                placed = Some((at, None));
            }
            let _ = r;
        });
        let _ = area;
        if let Some((at, zone)) = placed {
            // (a box drawn past the page's edge: the part on the page)
            let size = self.page_size().map(|s| [f64::from(s.0), f64::from(s.1)]);
            let zone = match (zone, size) {
                (Some(z), Some(s)) => clip_box(z, s),
                (z, _) => z,
            };
            let at = match (zone, size) {
                (Some([x, y, w, h]), _) => [x + w / 2.0, y + h / 2.0],
                (None, Some(s)) => [at[0].clamp(0.0, s[0]), at[1].clamp(0.0, s[1])],
                (None, None) => at,
            };
            self.paste = None;
            self.placed_entry = p.index;
            match self.paste_at(at, zone, p) {
                Ok(floating) if floating => self.told.push((false, "No había globo ahí: quedó como texto donde hiciste clic".into())),
                Ok(_) => {}
                Err(e) => self.told.push((true, format!("No se pudo pegar la entrada: {e}"))),
            }
        }
    }

    /// Guion entry `p` set in the balloon at `at` (document px) with Capishot's Bubble Type (capi-stage.js
    /// placeInBubble): the light area around the point found, the text laid out in the balloon's body (a box gets
    /// narration type, nothing there point text centred on it), styled by its tag, sized like the page's other
    /// texts, named after its item, in the language's group; one Ctrl+Z step. -> it went in as floating text.
    /// `zone`: a box drawn for it (`[x, y, w, h]`): it goes there, fitted, no balloon looked for.
    pub fn paste_at(&mut self, at: [f64; 2], zone: Option<[f64; 4]>, p: &Paste) -> Result<bool, String> {
        let o = self.open.as_ref().ok_or("no page open")?;
        let page = o.page;
        let group = format!("lang_{}", p.lang);
        let tree = self.cap.host.inspect(page, InspectOptions::default()).map_err(err)?["layers"].clone();
        let g = tree.as_array().and_then(|a| a.iter().find(|l| l["name"] == group.as_str())).ok_or_else(|| format!("la página no tiene {group}"))?;
        let gid = g["id"].clone();
        let kids = g["children"].as_array().cloned().unwrap_or_default();
        let name = paste_name(&tree, &kids, p.item);
        // (the guion's **bold** and *italic*: off the letters, set on their words once it's laid out)
        let (plain_text, marks) = crate::guion::split_marks(&p.text);
        let mut q = json!({"x": at[0].round(), "y": at[1].round(), "text": plain_text, "style": "auto", "color": "#000000"});
        // (a sound or a column filling the raw's box is loose text: no area to fall short of)
        if let Some([x, y, w, h]) = zone.filter(|_| !p.fill && p.balloon.is_none()) {
            q["area"] = json!([x.round(), y.round(), w.max(1.0).round(), h.max(1.0).round()]);
        }
        if let Some(size) = kids.iter().find_map(|k| k["text"]["sizePt"].as_f64()) {
            q["size"] = json!(size);
        }
        if let Some(size) = p.size {
            q["size"] = json!(size);
        }
        if let Some(f) = kids.iter().find_map(|k| k["text"]["font"].as_str()) {
            q["font"] = json!(f);
        }
        if let Some(t) = &p.tag {
            // (the tag's font by the library's manifest too: a page just read knows only the fonts its texts use, and a
            // tag's font it doesn't know is lettered in the default one)
            let mut families = o.families.clone();
            if let Some(l) = self.panel.lib.ready() {
                for (k, v) in &l.families {
                    families.entry(k.clone()).or_insert_with(|| v.clone());
                }
            }
            let (style, shape) = tag_style(t, &families);
            if let Some(m) = style.as_object() {
                for (k, v) in m {
                    q[k] = v.clone();
                }
            }
            q["styles"] = json!({"bubble": shape, "narration": shape, "floating": shape});
            if let Some(pt) = t.size.as_f64() {
                q["size"] = json!(pt);
            }
        }
        if let Some([r, g, b]) = p.color {
            q["color"] = json!(format!("#{r:02x}{g:02x}{b:02x}"));
        }
        if p.fill || p.balloon.is_some() {
            // (loose on the art: the floating style, the tag's own look for it kept)
            q["style"] = json!("floating");
        }
        if let Some(f) = &p.font {
            q["font"] = json!(f);
        }
        let first = kids.first().map(|k| k["id"].clone());
        let paste_lang = p.lang.clone();
        let paste_fx = p
            .tag
            .as_ref()
            .filter(|t| t.gradient.is_some() || t.shadow.is_some() || crate::textstyle::Extra::of_tag(t) != crate::textstyle::Extra::default())
            .map(crate::textstyle::tag_fx)
            // (the raw's letters ringed in white on the art: the same white ring, over what the tag has)
            .or_else(|| {
                p.outline.map(|w| crate::textstyle::FxChange {
                    // (a ring opposite its letters: white round dark ones, dark round light ones)
                    stroke: Some(Some(crate::textstyle::Stroke {
                        width: w,
                        color: if p.color.is_some_and(|[r, g, b]| u32::from(r) * 299 + u32::from(g) * 587 + u32::from(b) * 114 > 170_000) { "#000000" } else { "#ffffff" }.into(),
                    })),
                    ..Default::default()
                })
            });
        let q_size = q["size"].as_f64();
        let room = p.room;
        let pitch = p.pitch;
        let fill = p.fill;
        let text_of_paste = plain_text.clone();
        // (a sound's colour is the raw's: what set it here)
        let sound_paste = p.color.is_some();
        let in_balloon = p.balloon;
        let in_oval = p.oval;
        // (where the raw's letters were: the room centred on the point asked)
        let room_at = p.room.map(|[w, h]| [at[0] - w / 2.0, at[1] - h / 2.0, at[0] + w / 2.0, at[1] + h / 2.0]);
        let middle = at;
        let turn = f64::from(p.tilt).to_degrees();
        let long_word = plain_text.split(|c: char| !c.is_alphabetic()).any(|w| w.chars().count() >= 7);
        let place = |host: &mut capishot_host::Host, q: Value| {
            host.group(Some(page), |h| {
                h.execute("layer.select", json!({"layer": first.clone().unwrap_or(gid.clone())}))?;
                let r = h.execute("type.createInBubble", q)?;
                h.execute("layer.setProps", json!({"layer": r["layer"], "name": name}))?;
                // (its tag's gradient and shadow, its outline with them)
                if let Some(fx) = &paste_fx {
                    for (cmd, q) in fx.steps(&r["layer"], &Value::Null) {
                        h.execute(cmd, q)?;
                    }
                }
                // (in a balloon: long words break with the hyphen of its language)
                // (a sound drawn at a slant: turned as the raw's)
                if turn.abs() > 1.0
                    && let Err(e) = h.execute("edit.transform", json!({"layer": r["layer"], "rotate": turn}))
                {
                    log::warn!("a sound's slant: {e}");
                }
                // (a short word is never cut, «OY-E...»: its text shrinks to fit instead)
                if let Some(id) = r["layer"].as_u64()
                    && long_word
                    && let Err(e) = crate::text_edit::hyphenate_words(h, page, id, &paste_lang, None)
                {
                    log::warn!("a word's hyphen: {e}");
                }
                // (its lines as tall as asked, whatever the font's own proportions: then it shrinks to fit if it must)
                if let (Some(id), Some(want)) = (r["layer"].as_u64(), pitch)
                    && let Ok(info) = h.execute_with("type.info", json!({"layer": id}), ExecOptions::on(page))
                    && let Some(line) = info["lines"].as_array().and_then(|l| l.first())
                    && let (Some(asc), Some(desc)) = (line["ascent"].as_f64(), line["descent"].as_f64())
                {
                    // (a line's height by its font, ascent and descent: the letters' own box is a capital's height on one
                    // line and grows towards this with more; the approved Fire Punch measures the same at any count)
                    let k = want / (asc + desc).max(1.0);
                    if (0.5..2.0).contains(&k)
                        && (k - 1.0).abs() > 0.04
                        && let Err(e) = crate::replica::scale_letters(h, page, id, k)
                    {
                        log::warn!("a text's line height: {e}");
                    }
                }
                // (alone in its balloon: its lines broken to fill the oval, the letters' size kept if any way fits)
                if let (Some(id), Some(bal)) = (r["layer"].as_u64(), in_balloon) {
                    let size = r["size"].as_f64().or(q_size).unwrap_or(0.0);
                    let least = if size > 0.0 { (crate::text_edit::LEAST_PT / size).min(1.0) } else { 0.1 };
                    let raw = room_at.unwrap_or(bal);
                    if let Err(e) = crate::replica::lay_in_balloon(h, page, id, bal, raw, in_oval, least) {
                        log::warn!("a text in its balloon: {e}");
                    }
                } else if let Some(id) = r["layer"].as_u64() {
                // (a text placed takes a size at which all its words fit its room: what doesn't fit is hidden with no word said)
                    let size = r["size"].as_f64().or(q_size).unwrap_or(0.0);
                    let least = if size > 0.0 { (crate::text_edit::LEAST_PT / size).min(1.0) } else { 0.1 };
                    if let Err(e) = crate::replica::shrink_letters(h, page, id, least) {
                        log::warn!("a text's size: {e}");
                    }
                    // (and no word cut short, no line starting with a period: «SIENT / O», «HOMBRE / .»)
                    if let Err(e) = crate::replica::unbreak_words(h, page, id, least) {
                        log::warn!("a text's words: {e}");
                    }
                    // (one line in no balloon: within the page, or its ends are lost past the edges)
                    if r["style"] == "floating"
                        && let Ok(info) = h.execute_with("type.info", json!({"layer": id}), ExecOptions::on(page))
                        && let (Some(x0), Some(y0), Some(x1), Some(y1), Some(w)) =
                            (info["bounds"][0].as_f64(), info["bounds"][1].as_f64(), info["bounds"][2].as_f64(), info["bounds"][3].as_f64(), doc_size(h, page))
                    {
                        // (and within the room the raw's letters took, when it is known: a little over it at most; broken in
                        // lines before its letters shrink, «SEÑOR / ...» where the raw had «LORD»)
                        let mut k = (f64::from(w[0]) * 0.9 / (x1 - x0).max(1.0)).min(1.0);
                        if let (Some([rw, rh]), true) = (room, fill) {
                            // (a sound fills the raw's box: grown or shrunk to it, three times at most)
                            // (a cry down a column runs a little past the raw's, ¡ and ! added: 1.25 times its height)
                            // (a short cry, «¡AH!», «OH», is drawn bigger than the raw's: 1.75 times its height and 1.35 its width
                            // at most, as the approved Fire Punch's)
                            let cry = !sound_paste && text_of_paste.chars().filter(|c| c.is_alphabetic()).count() <= 4;
                            let tall_k = if text_of_paste.contains('\n') { 1.25 } else if cry { 1.75 } else { 0.95 };
                            // (a column's width is its widest line, a «…» wider than its letters: room across for it)
                            let wide_k = if text_of_paste.contains('\n') { 1.6 } else if cry { 1.35 } else { 1.1 };
                            k = (rw * wide_k / (x1 - x0).max(1.0)).min(rh * tall_k / (y1 - y0).max(1.0)).min(3.0).min(f64::from(w[0]) * 0.9 / (x1 - x0).max(1.0));
                        } else if let Some([rw, rh]) = room {
                            let fit = if rw * 1.15 < x1 - x0 {
                                crate::replica::wrap_to_room(h, page, id, (rw * 1.15, rh * 1.15)).unwrap_or_else(|e| {
                                    log::warn!("a text's lines: {e}");
                                    1.0
                                })
                            } else {
                                k.min(rw * 1.15 / (x1 - x0).max(1.0)).min(rh * 1.15 / (y1 - y0).max(1.0))
                            };
                            k = k.min(fit);
                        }
                        // (a measure that says nothing, a text not laid yet: its size kept)
                        let scale = k.is_finite() && k > 0.05 && (k < 0.99 || (fill && k > 1.01));
                        if scale && let Err(e) = crate::replica::scale_letters(h, page, id, k) {
                            log::warn!("a text's size: {e}");
                        }
                        // (a sound of one line as tall as the raw's: its letters stretched up, as a sound font's tall
                        // letters fill the box the raw drew, «¡FRUF!» twice its width's height at most)
                        if fill
                            && !text_of_paste.contains('\n')
                            && let Some([_, rh]) = room
                            && let Ok(info) = h.execute_with("type.info", json!({"layer": id}), ExecOptions::on(page))
                            && let (Some(b0), Some(b1)) = (info["bounds"][1].as_f64(), info["bounds"][3].as_f64())
                        {
                            let v = (rh * 0.95 / (b1 - b0).max(1.0)).min(2.0);
                            if v > 1.1
                                && let Err(e) = h.execute("type.setStyle", json!({"layer": id, "verticalScale": (v * 100.0).round()}))
                            {
                                log::warn!("a sound's height: {e}");
                            }
                        }
                        if scale || fill {
                            // (grown or shrunk about its middle: scaled letters grow from the text's anchor)
                            if let Ok(info) = h.execute_with("type.info", json!({"layer": id}), ExecOptions::on(page))
                                && let (Some(a0), Some(b0), Some(a1), Some(b1)) = (info["bounds"][0].as_f64(), info["bounds"][1].as_f64(), info["bounds"][2].as_f64(), info["bounds"][3].as_f64())
                                && a1 > a0
                            {
                                // (a text filling its room: its whole block on the point asked, not its first line)
                                let (cx, cy) = if fill { (middle[0], middle[1]) } else { ((x0 + x1) / 2.0, (y0 + y1) / 2.0) };
                                let (dx, dy) = (cx - (a0 + a1) / 2.0, cy - (b0 + b1) / 2.0);
                                if (dx.abs() > 0.5 || dy.abs() > 0.5)
                                    && let Err(e) = h.execute("type.edit", json!({"layer": id, "move": [dx.round() as i64, dy.round() as i64]}))
                                {
                                    log::warn!("a text back to its middle: {e}");
                                }
                            }
                        } else if !k.is_finite() || k <= 0.05 {
                            log::warn!("a text's size: no measure ({x0} {y0} {x1} {y1})");
                        }
                    }
                    // (any text past the page's edge, a box drawn by the raw's letters at the edge: moved in whole)
                    if let Ok(info) = h.execute_with("type.info", json!({"layer": id}), ExecOptions::on(page))
                        && let (Some(x0), Some(y0), Some(x1), Some(y1), Some(w)) =
                            (info["bounds"][0].as_f64(), info["bounds"][1].as_f64(), info["bounds"][2].as_f64(), info["bounds"][3].as_f64(), doc_size(h, page))
                    {
                        let (pw, ph) = (f64::from(w[0]), f64::from(w[1]));
                        let inside = |a: f64, b: f64, edge: f64| if a < 2.0 { 2.0 - a } else if b > edge - 2.0 { (edge - 2.0 - b).max(2.0 - a) } else { 0.0 };
                        let (dx, dy) = (inside(x0, x1, pw), inside(y0, y1, ph));
                        if (dx.abs() > 0.5 || dy.abs() > 0.5)
                            && let Err(e) = h.execute("edit.transform", json!({"layer": id, "dx": dx.round(), "dy": dy.round()}))
                        {
                            log::warn!("a text into the page: {e}");
                        }
                    }
                }
                if first.is_none() {
                    h.execute("layer.moveTo", json!({"layer": r["layer"], "target": gid, "position": "into"}))?;
                }
                Ok(r)
            })
            .map_err(err)
        };
        let mut r = place(&mut self.cap.host, q.clone())?;
        // (a shape the words can't fit even at the least size, as the white of an eye, lays out nothing: no size, nothing seen,
        // the server refuses it. It goes where the click was, as with no balloon there)
        let left_out = r["layer"]
            .as_u64()
            .and_then(|id| self.cap.host.execute_with("type.info", json!({"layer": id}), ExecOptions::on(page)).ok())
            .is_some_and(|i| crate::replica::letters_left_out(&i) > 0);
        if r["style"] != "floating" && (left_out || bubble_too_small(&r["path"], crate::text_edit::LEAST_PT)) {
            self.cap.host.undo(page).map_err(err)?;
            q["style"] = json!("floating");
            r = place(&mut self.cap.host, q)?;
        }
        if !marks.is_empty()
            && let Some(id) = r["layer"].as_u64()
            && let Ok(info) = self.cap.host.execute_with("type.info", json!({"layer": id}), ExecOptions::on(page))
        {
            let now = info["text"].as_str().unwrap_or_default().to_string();
            // (a real face, the family's own or the nearest one's: never a faux one, Capishot draws none; a face the page
            // hasn't loaded is fetched by itself, fetch_missing)
            let family = info["runs"].as_array().and_then(|r| r.first()).and_then(|r| r["style"]["font_family"].as_str()).unwrap_or_default().to_string();
            let lib = self.panel.lib.ready().map(|l| (l.families.clone(), l.faces.clone()));
            for (words, bold, italic) in &marks {
                let face = lib.as_ref().and_then(|(f, fc)| crate::guion::marked_face(&family, *bold, *italic, f, fc));
                if let (Some((a, b)), Some((_, fam, st))) = (crate::guion::find_words(&now, words), face)
                    && let Err(e) = self.cap.host.execute_with("type.setStyle", json!({"layer": id, "range": [a, b], "font": fam, "fontStyle": st}), ExecOptions::on(page))
                {
                    log::warn!("a guion mark: {e}");
                }
            }
        }
        if let Some(entry) = &p.entry {
            // (linked when its layer goes out as made: the next look at the texts)
            self.pasted.retain(|(_, e, _)| e != entry);
            self.pasted.push((p.lang.clone(), entry.clone(), format!("{group}/{name}")));
        }
        Ok(r["style"] == "floating")
    }
}

/// The clean group's layers as the documents show them.
fn o_clean(o: Option<&Open>) -> Option<&Vec<(String, String)>> {
    o?.shape.groups.get("clean")
}

/// The balloon Capishot found has no room for even a couple of letters: narrower or lower than twice the text's size.
fn bubble_too_small(path: &Value, size: f64) -> bool {
    let knots = path["subpaths"].as_array().into_iter().flatten().flat_map(|s| s["knots"].as_array().into_iter().flatten());
    let (mut x, mut y) = ((f64::MAX, f64::MIN), (f64::MAX, f64::MIN));
    let mut any = false;
    for k in knots {
        let (Some(a), Some(b)) = (k["anchor"][0].as_f64(), k["anchor"][1].as_f64()) else { continue };
        any = true;
        (x, y) = ((x.0.min(a), x.1.max(a)), (y.0.min(b), y.1.max(b)));
    }
    any && (x.1 - x.0 < size * 2.0 || y.1 - y.0 < size * 2.0)
}

/// By the cursor over the page: the words the next click places.
fn arming_label(ctx: &egui::Context, text: &str) {
    let words: String = text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(28).collect();
    hint_label(ctx, &format!("Texto en globo: {words}"));
}

/// What Enlazar's cursor says.
pub const LINK_HINT: &str = "Haz clic en el texto de la página";

/// A word beside the cursor, its cross on, while something waits for a click on the page.
pub(crate) fn hint_label(ctx: &egui::Context, said: &str) {
    let Some(at) = ctx.pointer_hover_pos() else { return };
    ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
    let frame = egui::Frame::new()
        .fill(crate::theme::panel())
        .stroke(egui::Stroke::new(1.0, crate::theme::line2()))
        .corner_radius(egui::CornerRadius::same(crate::theme::radius()))
        .inner_margin(egui::Margin::symmetric(8, 4));
    egui::Area::new(egui::Id::unique("arming-label")).order(egui::Order::Tooltip).interactable(false).fixed_pos(at + egui::vec2(16.0, 16.0)).show(ctx, |ui| {
        frame.show(ui, |ui| {
            ui.set_max_width(260.0);
            ui.label(egui::RichText::new(said).size(crate::theme::fs_sm()).color(crate::theme::text()));
        });
    });
}

/// A pasted entry's layer name (guion.js pasteName): `fragment_<item>_<k>`, its item the guion's (else one after the
/// page's last), `k` the first free in the language's group.
pub fn paste_name(tree: &Value, kids: &[Value], item: Option<u64>) -> String {
    fn frag(n: &str) -> Option<(u64, u64)> {
        let mut it = n.strip_prefix("fragment_")?.split('_');
        Some((it.next()?.parse().ok()?, it.next()?.parse().ok()?))
    }
    fn all(l: &[Value], out: &mut Vec<String>) {
        for x in l {
            out.push(x["name"].as_str().unwrap_or_default().to_string());
            all(x["children"].as_array().map_or(&[], Vec::as_slice), out);
        }
    }
    let mut names = vec![];
    all(tree.as_array().map_or(&[], Vec::as_slice), &mut names);
    let n = item.unwrap_or_else(|| names.iter().filter_map(|n| frag(n)).map(|(n, _)| n).max().unwrap_or(0) + 1);
    let taken: HashSet<&str> = kids.iter().filter_map(|k| k["name"].as_str()).collect();
    let k = (1..).find(|k| !taken.contains(format!("fragment_{n}_{k}").as_str())).unwrap_or(1);
    format!("fragment_{n}_{k}")
}

/// A tag's look as Capishot's character keys and its bubble shape's (guion.js capiStyle): colour, faux italic and
/// bold, capitals, its font's family (the work's font file named by the manifest), centred, its outline.
pub fn tag_style(t: &crate::api::Tag, families: &HashMap<String, String>) -> (Value, Value) {
    let mut s = json!({"color": if t.color.is_empty() { "#000000" } else { t.color.as_str() }, "fauxItalic": t.italic, "fauxBold": t.bold,
        "caps": if t.case == "MAYÚSCULAS" { "all" } else { "normal" }});
    let file = t.font.trim_start_matches("fonts/");
    if let Some(f) = families.get(file).or_else(|| families.get(&t.font)) {
        s["font"] = json!(f);
    } else if !t.font.is_empty() && !(t.font.ends_with(".ttf") || t.font.ends_with(".otf") || t.font.ends_with(".woff") || t.font.ends_with(".woff2")) {
        s["font"] = json!(t.font);
    }
    let stroke =
        (t.stroke.width > 0.0).then(|| json!({"width": t.stroke.width, "color": if t.stroke.color.is_empty() { "#ffffff" } else { t.stroke.color.as_str() }}));
    (s, json!({"align": if t.align.is_empty() { "center" } else { t.align.as_str() }, "stroke": stroke}))
}

/// A file Capishot completo saved (File › Save, Export) written where the person picked.
fn write_file(name: &str, bytes: &[u8], told: &mut Vec<(bool, String)>) {
    #[cfg(not(target_arch = "wasm32"))]
    match std::fs::write(name, bytes) {
        Ok(()) => told.push((false, format!("Guardado en {name}"))),
        Err(e) => told.push((true, format!("No se pudo guardar {name}: {e}"))),
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = bytes;
        told.push((true, format!("El navegador no puede guardar {name} en el equipo")));
    }
}

impl Default for Editor {
    fn default() -> Self {
        Editor::new(None)
    }
}

/// The URLs of a page's parts.
#[derive(Clone, PartialEq)]
pub struct Urls {
    pub kit: String,
    pub raw: String,
    pub clean: Option<String>,
    pub up: Option<String>,
    /// The families its texts use.
    pub fonts: Vec<String>,
}

/// The fonts the page's texts use.
async fn page_fonts(c: &Client, families: &[String], known: &crate::fonts::Shared) -> crate::fonts::Loaded {
    match crate::fonts::load_page(c, families, known).await {
        Ok(l) => l,
        Err(e) => {
            log::warn!("the page's fonts: {e}");
            crate::fonts::Loaded { failed: vec![(String::new(), e)], ..Default::default() }
        }
    }
}

/// A picture of the page: kept on this PC, or downloaded and kept. -> its bytes, it was here.
async fn picture(c: &Client, url: &str) -> Result<(Vec<u8>, bool), String> {
    if let Some(b) = off_frame(|| crate::piccache::get(url)) {
        return Ok((b, true));
    }
    let b = c.bytes(url).await.map_err(|e| e.to_string())?;
    off_frame(|| crate::piccache::put(url, &b));
    Ok((b, false))
}

/// The page's kit: the copy kept on this PC while the server says it's still the page's (its PSD the same: nothing comes
/// down), else what it sends, kept. -> its bytes, no bytes came.
async fn kit(c: &Client, url: &str) -> Result<(Vec<u8>, bool), String> {
    use crate::piccache::{get, kit_key, kit_tag_key, put};
    let (key, tag_key) = (kit_key(url), kit_tag_key(url));
    let kept = off_frame(|| get(&key));
    let tag = kept.as_ref().and_then(|_| get(&tag_key)).map(|t| String::from_utf8_lossy(&t).into_owned());
    match (c.bytes_unless(url, tag.as_deref()).await.map_err(|e| e.to_string())?, kept) {
        (None, Some(b)) => Ok((b, true)),
        // (a 304 with no copy: asked with no version, it can't be)
        (None, None) => Err("el servidor no mandó la página".into()),
        (Some((b, tag)), _) => {
            if let Some(tag) = tag {
                off_frame(|| {
                    put(&key, &b);
                    put(&tag_key, tag.as_bytes());
                });
            }
            Ok((b, false))
        }
    }
}

/// A page's kit and pictures together, each from this PC when it's here.
async fn download(c: &Client, urls: &Urls) -> Result<Parts, String> {
    let t = Instant::now();
    let timed_kit = async {
        let r = kit(c, &urls.kit).await;
        (r, ms(t))
    };
    let ((kit, kit_ms), raw, clean, up) =
        futures_util::join!(timed_kit, picture(c, &urls.raw), async { if let Some(u) = &urls.clean { picture(c, u).await.ok() } else { None } }, async {
            if let Some(u) = &urls.up { picture(c, u).await.ok() } else { None }
        },);
    let (kit, kit_kept) = kit?;
    let (raw, raw_kept) = raw?;
    let mut count = Count { parts: 2, hits: kit_kept as u32 + raw_kept as u32, kit_ms };
    let mut one = |p: Option<(Vec<u8>, bool)>| {
        p.map(|(b, kept)| {
            count.parts += 1;
            count.hits += kept as u32;
            b
        })
    };
    let (clean, up) = (one(clean), one(up));
    Ok(Parts { kit, raw, clean, up, count })
}

/// Capishot's AI in the editor: on the desktop, in-process (DirectML on Windows when its runtime loads, else the GPU
/// or the CPU), in the app's one models folder. Manga LaMa and the studio's upscales come through
/// `capikoma_core::models` (the welcome, the worker and Quitar con IA); what else Capishot completo's dialogs are asked
/// for (another upscale, Generative Fill) they download there themselves, only when asked. Generative Fill only in
/// Capishot completo (`full`): installed, it puts its bar under every selection, on the page's canvas too. None in the
/// browser yet.
#[cfg(not(target_arch = "wasm32"))]
fn ai_services(h: &mut Host, full: bool) {
    let dir = capikoma_core::models::store().dir.clone();
    if let Err(e) = std::fs::create_dir_all(&dir) {
        log::warn!("models folder {}: {e}", dir.display());
    }
    let a = h.install_ai(&capishot_host::ai::AiConfig { models_dir: Some(dir), generative_fill: full, ..Default::default() });
    if let Some(why) = a.reason {
        log::warn!("Capishot's AI: {why}");
    }
}

#[cfg(target_arch = "wasm32")]
fn ai_services(_h: &mut Host, _full: bool) {}

/// Work too long for the frame: in a blocking section of the task's worker thread on the desktop, in place in the
/// browser (the task's).
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn off_frame<T>(f: impl FnOnce() -> T) -> T {
    tokio::task::block_in_place(f)
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn off_frame<T>(f: impl FnOnce() -> T) -> T {
    f()
}

/// The union of Pincel IA's strokes as a picture (premultiplied RGBA): every stroke's round brush, `size` page px across,
/// stamped along its points; at most 1024 px on its longest side. -> pixels, width, height and the page box it covers.
pub(crate) fn stroke_union(marks: &[&crate::airemove::Mark], tint: egui::Color32) -> Option<(Vec<u8>, usize, usize, [f64; 4])> {
    let pad = marks.iter().map(|m| f64::from(m.size) / 2.0 + 1.0).fold(1.0, f64::max);
    let pts = marks.iter().flat_map(|m| m.points.iter());
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for p in pts {
        (x0, y0, x1, y1) = (x0.min(p[0]), y0.min(p[1]), x1.max(p[0]), y1.max(p[1]));
    }
    if x0 > x1 {
        return None;
    }
    let bbox = [x0 - pad, y0 - pad, x1 + pad, y1 + pad];
    let scale = (1024.0 / (bbox[2] - bbox[0]).max(bbox[3] - bbox[1])).min(1.0);
    let (w, h) = (((bbox[2] - bbox[0]) * scale).ceil().max(1.0) as usize, ((bbox[3] - bbox[1]) * scale).ceil().max(1.0) as usize);
    let mut cover = vec![false; w * h];
    let mut stamp = |cx: f64, cy: f64, r: f64| {
        let (cx, cy, r) = ((cx - bbox[0]) * scale, (cy - bbox[1]) * scale, (r * scale).max(0.5));
        let (ya, yb) = (((cy - r).floor().max(0.0)) as usize, ((cy + r).ceil() as usize).min(h.saturating_sub(1)));
        let (xa, xb) = (((cx - r).floor().max(0.0)) as usize, ((cx + r).ceil() as usize).min(w.saturating_sub(1)));
        for y in ya..=yb {
            for x in xa..=xb {
                let (dx, dy) = (x as f64 + 0.5 - cx, y as f64 + 0.5 - cy);
                if dx * dx + dy * dy <= r * r {
                    cover[y * w + x] = true;
                }
            }
        }
    };
    for m in marks {
        let r = f64::from(m.size) / 2.0;
        let step = (r * 0.25).max(0.5);
        for (i, p) in m.points.iter().enumerate() {
            stamp(p[0], p[1], r);
            if let Some(n) = m.points.get(i + 1) {
                let d = (n[0] - p[0]).hypot(n[1] - p[1]);
                let k = (d / step).ceil() as usize;
                for j in 1..k {
                    let f = j as f64 / k as f64;
                    stamp(p[0] + (n[0] - p[0]) * f, p[1] + (n[1] - p[1]) * f, r);
                }
            }
        }
    }
    let c = tint.to_array();
    let mut rgba = vec![0u8; w * h * 4];
    for (i, on) in cover.iter().enumerate() {
        if *on {
            rgba[i * 4..i * 4 + 4].copy_from_slice(&c);
        }
    }
    Some((rgba, w, h, bbox))
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_cry_in_a_column_is_a_letter_a_line_and_its_periods_together() {
        assert_eq!(super::column_text("¡AAH!"), "¡\nA\nA\nH\n!");
        assert_eq!(super::column_text("... MA ..."), "...\nM\nA\n...");
    }


    #[test]
    fn limpiar_en_tu_pc_leaves_the_pages_number() {
        use photocraft_ai_textmask::regions::{Detection, Region};
        let r = |id: u32, group: u32, bbox: [u32; 4], bubble: u32, plain: bool| Region { id, group, bbox, area: 400, score: 0.95, bubble, plain, line: false };
        let d = Detection {
            width: 1000,
            height: 2000,
            labels: vec![],
            regions: vec![
                r(1, 1, [100, 100, 300, 200], 1, true),
                r(2, 1, [100, 210, 300, 300], 1, true),
                r(3, 2, [500, 900, 700, 1000], 0, false),
                // the page's number, at the bottom edge
                r(4, 3, [60, 1930, 100, 1960], 0, false),
            ],
        };
        let (plain, rest, texts) = local_targets(&d);
        assert_eq!((plain, rest, texts), (vec![1, 2], vec![3], 2));
    }
    use super::*;

    fn kit_inspect() -> Value {
        json!({"width": 1600, "height": 2400, "layers": [
            {"id": 9, "name": "lang_en", "kind": "Group", "visible": true, "children": [{"id": 10, "name": "fragment_1_0", "kind": "Type"}]},
            {"id": 5, "name": "lang_es", "kind": "Group", "visible": true, "children": [{"id": 6, "name": "fragment_1_0", "kind": "Type"}, {"id": 7, "name": "fragment_2_0", "kind": "Type"}]},
            {"id": 3, "name": "clean", "kind": "Group", "visible": true, "children": []},
            {"id": 2, "name": "_fondo", "kind": "Pixel", "visible": true},
            {"id": 1, "name": "_base", "kind": "Pixel", "visible": true}
        ]})
    }

    #[test]
    fn a_box_past_the_edge_is_cut_to_the_page() {
        assert_eq!(clip_box([-20.0, 10.0, 100.0, 50.0], [800.0, 1000.0]), Some([0.0, 10.0, 80.0, 50.0]));
        assert_eq!(clip_box([750.0, 980.0, 100.0, 50.0], [800.0, 1000.0]), Some([750.0, 980.0, 50.0, 20.0]));
        assert_eq!(clip_box([10.0, 10.0, 20.0, 20.0], [800.0, 1000.0]), Some([10.0, 10.0, 20.0, 20.0]));
        assert_eq!(clip_box([900.0, 10.0, 20.0, 20.0], [800.0, 1000.0]), None);
    }

    #[test]
    fn a_piece_is_clean_where_the_picture_moved_not_along_its_strokes() {
        // (an 8 by 4 picture, two cells of 4 px: piece 1 in the left one, piece 2 in the right one)
        let labels: Vec<u32> = (0..32).map(|i| if i % 8 < 4 { 1 } else { 2 }).collect();
        let base = vec![100u8; 32 * 4];
        let mut clean = base.clone();
        // (the left cell's letters gone; the right one's pixels far off both ways, as a picture rescaled: its average stays)
        for i in 0..32 {
            let v = if i % 8 < 4 {
                250
            } else if i % 2 == 0 {
                200
            } else {
                0
            };
            clean[i * 4..i * 4 + 3].fill(v);
        }
        assert_eq!(pieces_clean(&labels, 2, 8, &clean, &base), [false, true, false]);
        assert_eq!(pieces_clean(&labels, 2, 8, &base, &base), [false; 3], "no clean: none");
    }

    #[test]
    fn what_waits_is_a_spot_per_item() {
        let r = [
            json!({"n": 7, "box": [10, 20, 30, 40]}),
            json!({"n": 7, "box": [30, 10, 20, 20]}),
            json!({"n": 8, "box": [0, 0, 5, 5], "typed": true}),
            json!({"name": "x"}),
        ];
        assert_eq!(waiting_spots(&r), vec![[10.0, 10.0, 40.0, 50.0], [0.0, 0.0, 5.0, 5.0]], "typed first or not, each item's spot");
        assert_eq!(waiting_count(&r), 3);
    }

    #[test]
    fn the_kit_read_from_the_engine() {
        let k = Kit::parse(&kit_inspect());
        assert_eq!((k.width, k.height), (1600, 2400));
        assert_eq!(k.tops.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["lang_en", "lang_es", "clean", "_fondo", "_base"]);
        assert_eq!(k.tops[1], Top { id: 5, name: "lang_es".into(), group: true, visible: true, children: 2 });
        assert_eq!(k.langs(), ["en", "es"]);
        assert_eq!(Kit::parse(&json!({})), Kit::default());
    }

    #[test]
    fn each_view_shows_its_layers() {
        let k = Kit::parse(&kit_inspect());
        let shown = |v: &str| -> Vec<u64> { k.view_params(v)["visible"].as_array().unwrap().iter().map(|x| x.as_u64().unwrap()).collect() };
        // the upscale: the base alone
        assert_eq!(shown("up"), [1]);
        // the clean page: the clean view over the base, no texts, the retouches already in the clean view
        assert_eq!(shown("clean"), [2, 1]);
        // a language: its own group over the clean view
        assert_eq!(shown("es"), [5, 2, 1]);
        assert_eq!(shown("en"), [9, 2, 1]);
        assert_eq!(k.view_params("es")["hidden"], json!([9, 3]));
        // another layer of the page keeps its own visibility
        assert!(layer_shown("nota", "es", true) && !layer_shown("nota", "es", false) && !layer_shown("nota", "up", true));
        assert_eq!([doc_of("raw"), doc_of("up"), doc_of("clean"), doc_of("es")], [Doc::Raw, Doc::Page, Doc::Page, Doc::Page]);
    }

    fn png(w: u32, h: u32, rgb: [u8; 3]) -> Vec<u8> {
        let img = image::RgbImage::from_pixel(w, h, image::Rgb(rgb));
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    /// A kit as page.py makes it (a text in `lang_es`, an empty `lang_en` and clean group), opened from its PSD bytes.
    fn kit_psd() -> Vec<u8> {
        let mut h = Host::new();
        h.execute("file.new", json!({"width": 40, "height": 60})).unwrap();
        let doc = h.active_document().unwrap();
        let base = h.inspect(doc, InspectOptions::default()).unwrap()["layers"][0]["id"].clone();
        for g in ["lang_en", "lang_es", "clean"] {
            // (each at the top level, right above the base: a new group goes into the selected one)
            h.execute("layer.select", json!({"layer": base})).unwrap();
            h.execute("layer.new.group", json!({"name": g})).unwrap();
        }
        let tree = h.inspect(doc, InspectOptions::default()).unwrap()["layers"].clone();
        let es = tree.as_array().unwrap().iter().find(|l| l["name"] == "lang_es").unwrap()["id"].clone();
        let t = h.execute("type.create", json!({"text": "HOLA", "x": 2, "y": 20, "size": 8})).unwrap()["layer"].clone();
        h.execute("layer.setProps", json!({"layer": t, "name": "fragment_1_0"})).unwrap();
        h.execute("layer.moveTo", json!({"layer": t, "target": es, "position": "into"})).unwrap();
        h.execute("layer.select", json!({"layer": base})).unwrap();
        h.execute("layer.delete", json!({})).unwrap();
        h.save_psd(doc).unwrap()
    }

    #[test]
    fn the_page_document_made_from_the_kits_bytes() {
        let kit = kit_psd();
        assert_eq!(psd_size(&kit), Some((40, 60)));
        assert_eq!(psd_size(b"not a psd at all, not at all"), None);
        // the clean view at the page's size, the raw at half (stretched to it)
        let d = decode(&Parts { kit, raw: png(20, 30, [10, 10, 10]), clean: Some(png(40, 60, [250, 250, 250])), up: None, count: Count::default() }).unwrap();
        assert_eq!((d.raw.w, d.raw.h, d.base.w, d.base.h), (20, 30, 40, 60));
        let mut h = Host::new();
        assert!(d.built, "the clean view and the base put in off the frame");
        let page = h.open_snapshot(d.page_doc.as_ref().unwrap(), OpenOptions { name: Some("page.psd".into()), hidden: true }).unwrap().document;
        let (kit, views) = make_page(&mut h, page, None, None, false).unwrap();
        assert_eq!(views, ["clean", "en", "es"]);
        let names: Vec<&str> = kit.tops.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, ["lang_en", "lang_es", "clean", FONDO, BASE]);
        let info = h.inspect(page, InspectOptions::default()).unwrap();
        assert_eq!(info["layerComps"].as_array().unwrap().len(), 3);
        let bounds = |n: &str| info["layers"].as_array().unwrap().iter().find(|l| l["name"] == n).unwrap()["bounds"].clone();
        assert_eq!(bounds(BASE), json!([0, 0, 40, 60]));
        // a view applied: only its group shows; none of it is a step of the person's
        h.execute_with("document.views.apply", json!({"name": "es"}), ExecOptions::silent(page)).unwrap();
        let info = h.inspect(page, InspectOptions::default()).unwrap();
        let shown: Vec<&str> = info["layers"].as_array().unwrap().iter().filter(|l| l["visible"] == true).map(|l| l["name"].as_str().unwrap()).collect();
        assert_eq!(shown, ["lang_es", FONDO, BASE]);
        assert!(!h.undo(page).unwrap());
        assert!(h.documents().iter().any(|x| x.id == page && x.hidden));
    }

    #[test]
    fn a_panes_layers_read_from_the_document_are_inspects() {
        let e = editor_with_page();
        let page = e.open.as_ref().unwrap().page;
        let kit = Kit::parse(&e.cap.host.inspect(page, InspectOptions::default()).unwrap());
        for view in ["clean", "en", "es"] {
            let want: Vec<u64> = kit.view_params(view)["visible"].as_array().unwrap().iter().filter_map(|v| v.as_u64()).collect();
            let got: Vec<u64> = e.pane_layers(view).unwrap().iter().map(|l| l.0).collect();
            assert_eq!(got, want, "{view}");
        }
    }

    #[test]
    fn the_page_built_off_the_frame_is_the_one_built_on_it() {
        let parts = || Parts { kit: kit_psd(), raw: png(40, 60, [10, 10, 10]), clean: Some(png(40, 60, [250, 250, 250])), up: None, count: Count::default() };
        let tree = |d: Decoded| {
            let mut h = Host::new();
            let built = d.built;
            let opts = OpenOptions { name: Some("page.psd".into()), hidden: true };
            let page = match &d.page_doc {
                Some(snap) => h.open_snapshot(snap, opts),
                None => h.open(d.kit.clone(), opts),
            }
            .unwrap()
            .document;
            let pics = if built { (None, None) } else { (d.clean.as_ref().or(Some(&d.base)), Some(&d.base)) };
            let (kit, views) = make_page(&mut h, page, pics.0, pics.1, false).unwrap();
            let names: Vec<(String, bool)> = kit.tops.iter().map(|t| (t.name.clone(), t.visible)).collect();
            let info = h.inspect(page, InspectOptions::default()).unwrap();
            let locked: Vec<bool> = info["layers"].as_array().unwrap().iter().map(|l| l["locked"].clone() != json!(false) && !l["locked"].is_null()).collect();
            let pix = h.render(page, &RenderOptions::default()).unwrap().pixels;
            (built, views, names, locked, pix)
        };
        let off = tree(decode(&parts()).unwrap());
        let mut on = decode(&parts()).unwrap();
        (on.page_doc, on.raw_doc, on.built) = (None, None, false);
        let on = tree(on);
        assert!(off.0, "built off the frame");
        assert_eq!((off.1, off.2, off.3, off.4), (on.1, on.2, on.3, on.4));
    }

    /// An editor with a page document open: a text in `lang_es`, the clean view and the base.
    pub(super) fn editor_with_page() -> Editor {
        let d = decode(&Parts { kit: kit_psd(), raw: png(40, 60, [10, 10, 10]), clean: Some(png(40, 60, [250, 250, 250])), up: None, count: Count::default() })
            .unwrap();
        let mut e = Editor::new(None);
        let mut d = d;
        let read = e.cap.host.open_snapshot(&d.page_doc.take().unwrap(), OpenOptions { name: Some("page.psd".into()), hidden: true }).unwrap().document;
        let (raw, page, views, _) = e.install_read(d, read, None, false).unwrap();
        e.open = Some(Open {
            key: "w/c/p".into(),
            stamp: 1,
            raw,
            page,
            views,
            view: String::new(),
            ms: Timing::default(),
            switch_ms: 0.0,
            missing: vec![],
            fonts_failed: vec![],
            families: HashMap::new(),
            shape: Default::default(),
            sigs: Value::Null,
            up: false,
            touched: HashSet::new(),
            seen: HashSet::new(),
            in_place: (0, 0),
            last_plan: None,
            stale: false,
            texts: HashMap::new(),
            sent_ops: 0,
            ready: None,
            opened_at: Instant::now(),
            prewarmed: false,
            views_ready: HashSet::new(),
            views_asked: HashMap::new(),
            ahead: HashSet::new(),
        });
        e.snap_texts();
        e
    }

    fn tree(e: &mut Editor) -> Value {
        e.page_cmd("document.inspect", json!({})).unwrap()["layers"].clone()
    }

    fn page_text(e: &mut Editor) -> String {
        crate::liveops::find(&tree(e), "lang_es/fragment_1_0").unwrap()["text"]["text"].as_str().unwrap().to_string()
    }

    fn pixel(e: &Editor, x: u32, y: u32) -> [u8; 3] {
        let (w, _) = e.page_size().unwrap();
        let px = e.clean_pixels().unwrap();
        let i = ((y * w + x) * 4) as usize;
        [px[i], px[i + 1], px[i + 2]]
    }

    /// The page's texts' ops since the last look (what `send_texts` posts).
    fn pending_ops(e: &mut Editor) -> Vec<Value> {
        let now = e.texts_of(e.open.as_ref().unwrap().page);
        let o = e.open.as_mut().unwrap();
        let ops = text_ops(&o.texts, &now);
        o.texts = now;
        e.link_pasted(&ops);
        ops
    }

    #[test]
    fn live_ops_go_in_the_open_document_outside_the_undo_history() {
        let mut e = editor_with_page();
        e.show("es");
        let op = json!({"page": "w/c/p", "layer": "lang_es/fragment_1_0", "kind": "text", "data": {"text": "ADIÓS"}, "op": "a#1", "ver": 2});
        assert!(e.apply_ops(std::slice::from_ref(&op)));
        assert_eq!(page_text(&mut e), "ADIÓS");
        assert_eq!(e.open.as_ref().unwrap().in_place.0, 1);
        assert!(e.open.as_ref().unwrap().touched.contains("lang_es/fragment_1_0"));
        // nothing for the person to undo, the same op again not applied twice, and nothing to send back
        assert!(!e.undo(false));
        assert_eq!(page_text(&mut e), "ADIÓS");
        assert!(e.apply_ops(&[op]));
        assert_eq!(e.open.as_ref().unwrap().in_place.0, 1);
        assert_eq!(pending_ops(&mut e), Vec::<Value>::new());
        // a new text, a style: in place too; an op for a layer the page hasn't: told
        let create = json!({"page": "w/c/p", "layer": "lang_es/fragment_2_0", "kind": "create", "data": {"type": "text", "text": "NUEVO", "x": 2, "y": 40, "size": 8}, "op": "a#2"});
        assert!(e.apply_ops(&[create]));
        assert_eq!(crate::liveops::find(&tree(&mut e), "lang_es/fragment_2_0").unwrap()["text"]["text"], "NUEVO");
        assert!(!e.apply_ops(&[json!({"page": "w/c/p", "layer": "lang_es/fragment_9_9", "kind": "text", "data": {"text": "x"}, "op": "a#3"})]));
        assert!(e.open.as_ref().unwrap().stale);
    }

    #[test]
    fn what_is_painted_in_capishot_completo_on_any_layer_is_sent() {
        // (a person painted on a layer of their own in Capishot completo, went to another page and back: all gone)
        let mut e = editor_with_page();
        assert!(e.before.is_none());
        e.set_full(true, FullTheme::Host);
        assert!(e.before.is_some(), "the page as it was, kept on entering");
        let page = e.open.as_ref().unwrap().page;
        let id = e.cap.host.execute_with("layer.new.layer", json!({}), ExecOptions::silent(page)).unwrap()["layer"].as_u64().unwrap();
        assert!(e.pixel_layers().contains(&id), "a layer of the person's, wherever it was made");
        let opts = e.retouch_layers();
        assert!(opts.layers.as_ref().unwrap().iter().any(|l| l.0 == id), "the person's layer is in the retouch");
        assert!(!e.retouched());
        e.other_rev += 1;
        assert!(e.retouched(), "a change on it is something to send");
        e.set_full(false, FullTheme::Host);
    }

    #[test]
    fn every_clean_tool_is_one_of_capishots() {
        let ids: Vec<String> = photocraft_ui_egui::state::Tool::ALL.iter().map(|t| t.id()).collect();
        for t in CleanTool::ALL {
            assert!(ids.iter().any(|i| i == t.tool()), "{t:?}: Capishot has no tool {:?}", t.tool());
        }
    }

    #[test]
    fn a_line_and_a_rectangle_end_in_the_clean() {
        // (Línea and Rectángulo make a shape layer of their own: it would stay on this PC, not reach the server)
        let mut e = editor_with_page();
        for (tool, shape) in [
            (CleanTool::Line, json!({"kind": "line", "from": [1, 1], "to": [9, 9], "weight": 2})),
            (CleanTool::Rect, json!({"kind": "rect", "rect": [2, 2, 5, 5]})),
        ] {
            e.set_clean_tool(Some(tool)).unwrap();
            let page = e.open.as_ref().unwrap().page;
            let before = e.fondo_pixel_rev();
            let mut params = shape;
            params["fill"] = json!("#000000");
            e.cap.host.execute_with("shape.create", params, ExecOptions::on(page)).unwrap();
            let shapes = |e: &mut Editor| tree(e).as_array().into_iter().flatten().filter(|l| l["kind"] == "Shape").count();
            assert_eq!(shapes(&mut e), 1, "{tool:?} drew its shape layer");
            assert_eq!(e.bring_shapes(), 1);
            assert_eq!(shapes(&mut e), 0, "{tool:?}: joined");
            assert!(e.top_id(FONDO).is_some(), "the clean is still there, by its name");
            assert_ne!(e.fondo_pixel_rev(), before, "{tool:?}: its pixels are on the clean");
        }
    }

    #[test]
    fn a_clean_view_arriving_after_a_retouch_doesnt_wipe_it() {
        let mut e = editor_with_page();
        e.set_clean_tool(Some(CleanTool::Brush)).unwrap();
        let page = e.open.as_ref().unwrap().page;
        let fondo = e.top_id(FONDO).unwrap();
        let h = &mut e.cap.host;
        h.execute_with("select.rect", json!({"x": 2, "y": 2, "width": 4, "height": 4}), ExecOptions::silent(page)).unwrap();
        h.execute_with("edit.fill", json!({"layer": fondo, "contents": "color", "color": "#ff0000"}), ExecOptions::on(page)).unwrap();
        e.fondo_rev = e.fondo_pixel_rev();
        assert!(e.retouched());
        // (asked before the retouch, here after it)
        let late = Pic { w: 40, h: 60, rgba: vec![255; 40 * 60 * 4] };
        e.pics_tx.send(("w/c/p".into(), FONDO, Ok(late))).unwrap();
        e.receive_pictures();
        assert_eq!(pixel(&e, 3, 3), [255, 0, 0], "the late picture wiped the retouch");
        assert!(e.retouched());
        assert!(e.open.as_ref().unwrap().sigs["clean"].is_null(), "the next stamp must ask for it again");
    }

    #[test]
    fn the_hand_is_no_tool_of_the_list() {
        // (Relleno generativo has the hand in Capishot: H gave it, and the Varita became it at the next frame)
        let mut e = editor_with_page();
        e.set_clean_tool(Some(CleanTool::Brush)).unwrap();
        e.set_clean_tool(None).unwrap();
        e.sync_clean_tool().unwrap();
        assert_eq!(e.clean_tool, None, "H: nothing in hand");
        e.set_clean_tool(Some(CleanTool::Wand)).unwrap();
        e.sync_clean_tool().unwrap();
        assert_eq!(e.clean_tool, Some(CleanTool::Wand));
        e.set_clean_tool(Some(CleanTool::GenFill)).unwrap();
        e.sync_clean_tool().unwrap();
        assert_eq!(e.clean_tool, Some(CleanTool::GenFill), "picked in the list, it stays");
    }

    #[test]
    fn a_generated_square_is_feathered_over_the_clean_as_one_step_and_goes_alone() {
        let mut e = editor_with_page();
        e.set_clean_tool(Some(CleanTool::GenFill)).unwrap();
        assert_eq!(e.cap.host.tool(), "hand", "the square is the app's: Capishot has the hand");
        let was = (pixel(&e, 18, 18), pixel(&e, 8, 18), pixel(&e, 7, 18), pixel(&e, 30, 18));
        let client = Client::new("http://127.0.0.1:9", None);
        let ctx = egui::Context::default();
        // a retouch not sent yet: it goes first, so the fill is a layer of its own
        let page = e.open.as_ref().unwrap().page;
        let fondo = e.top_id(FONDO).unwrap();
        e.cap.host.execute_with("select.rect", json!({"x": 30, "y": 40, "width": 4, "height": 4}), ExecOptions::silent(page)).unwrap();
        e.cap.host.execute_with("edit.fill", json!({"layer": fondo, "contents": "color", "color": "#00ff00"}), ExecOptions::on(page)).unwrap();
        e.cap.host.execute_with("select.deselect", json!({}), ExecOptions::silent(page)).unwrap();
        e.fondo_rev = e.fondo_pixel_rev();
        assert!(e.retouched());
        let zone = crate::genfill::Zone { x: 8, y: 8, w: 20, h: 20 };
        e.gen_place(crate::genfill::placed_for_test("w/c/p", zone, [255, 0, 0]), &client, &ctx);
        assert!(!e.gen_own, "the next retouch is an ordinary one");
        assert!(!e.retouched(), "it went at once, alone");
        assert_eq!(e.rendering, 2, "the one before and this one");
        let t = |e: &Editor| {
            e.told.iter().any(|(error, text)| !*error && text.contains("Relleno generativo listo. Se cobró US$0.02 del saldo de Capikoma de Mi Scan"))
        };
        assert!(t(&e));
        assert!(e.genfill.zone.is_none(), "the zone goes with it");
        // the middle: what the model painted; the outermost ring: a fade over what was there; beside it: untouched
        assert_eq!(pixel(&e, 18, 18), [255, 0, 0]);
        let edge = pixel(&e, 8, 18);
        assert!(edge[0] > was.1[0].saturating_sub(10) && edge[1] < was.1[1] && edge[1] > 0, "the seam fades: {edge:?}");
        assert_eq!(pixel(&e, 7, 18), was.2, "the page beside the square didn't move");
        assert_eq!(pixel(&e, 30, 18), was.3, "nor further away");
        // Ctrl+Z takes the whole square, and the retouch of it goes after that like any other
        assert!(e.undo(false));
        assert_eq!(pixel(&e, 18, 18), was.0);
        assert!(e.retouched());
        assert_eq!(pixel(&e, 32, 42), [0, 255, 0], "the retouch before it stays");
    }

    #[test]
    fn each_action_on_the_clean_view_is_one_undo_step() {
        let mut e = editor_with_page();
        e.set_clean_tool(Some(CleanTool::Brush)).unwrap();
        assert_eq!(e.open.as_ref().unwrap().view, "clean");
        assert_eq!(e.cap.host.tool(), "brush");
        // getting ready (`_fondo` unlocked and chosen) is no step and nothing to send
        assert!(!e.retouched());
        assert!(!e.undo(false));
        let page = e.open.as_ref().unwrap().page;
        let fondo = e.top_id(FONDO).unwrap();
        let act = |e: &mut Editor, x: u32, y: u32, color: &str| {
            let h = &mut e.cap.host;
            h.execute_with("select.rect", json!({"x": x, "y": y, "width": 4, "height": 4}), ExecOptions::silent(page)).unwrap();
            h.execute_with("edit.fill", json!({"layer": fondo, "contents": "color", "color": color}), ExecOptions::on(page)).unwrap();
            h.execute_with("select.deselect", json!({}), ExecOptions::silent(page)).unwrap();
            e.fondo_rev = e.fondo_pixel_rev();
        };
        act(&mut e, 2, 2, "#ff0000");
        assert!(e.retouched());
        act(&mut e, 20, 20, "#00ff00");
        assert_eq!((pixel(&e, 3, 3), pixel(&e, 21, 21)), ([255, 0, 0], [0, 255, 0]));
        // one Ctrl+Z takes the last action back, whole; another the one before; redo puts it back
        assert!(e.undo(false));
        assert_eq!((pixel(&e, 3, 3), pixel(&e, 21, 21)), ([255, 0, 0], [250, 250, 250]));
        assert!(e.undo(false));
        assert_eq!(pixel(&e, 3, 3), [250, 250, 250]);
        assert!(e.undo(true));
        assert_eq!(pixel(&e, 3, 3), [255, 0, 0]);
        // the hand again
        e.set_clean_tool(None).unwrap();
        assert_eq!((e.clean_tool, e.cap.host.tool()), (None, "hand"));
    }

    #[test]
    fn a_text_moved_retyped_and_pasted_from_the_guion_goes_as_ops_one_undo_step_each() {
        let mut e = editor_with_page();
        e.show("es");
        let page = e.open.as_ref().unwrap().page;
        let id = crate::liveops::find(&tree(&mut e), "lang_es/fragment_1_0").unwrap()["id"].clone();
        // moved (Capishot's move tool), then its words edited (its type tool): one step each
        e.cap.host.execute_with("type.edit", json!({"layer": id, "move": [5, 3]}), ExecOptions::on(page)).unwrap();
        let m = pending_ops(&mut e);
        assert_eq!((m.len(), &m[0]["kind"], &m[0]["data"]["dx"], &m[0]["data"]["dy"]), (1, &json!("props"), &json!(5), &json!(3)), "{m:?}");
        e.cap.host.execute_with("type.edit", json!({"layer": id, "text": "¡HOLA!"}), ExecOptions::on(page)).unwrap();
        assert_eq!(pending_ops(&mut e), [json!({"layer": "lang_es/fragment_1_0", "kind": "text", "data": {"text": "¡HOLA!"}})]);
        // a guion entry pasted where there is no balloon: floating text there, named after its item, styled by its tag
        let tag = crate::api::Tag { name: "GRITO".into(), color: "#cc0000".into(), case: "MAYÚSCULAS".into(), ..Default::default() };
        let p = Paste { text: "¡Oye!".into(), lang: "es".into(), tag: Some(tag), item: Some(4), entry: Some("e7".into()), index: None, size: None, room: None, font: None, color: None, tilt: 0.0, outline: None, pitch: None, fill: false, balloon: None, oval: false };
        assert!(e.paste_at([20.0, 45.0], None, &p).unwrap(), "no balloon on a flat page: floating");
        let ops = pending_ops(&mut e);
        // its entry placed on that layer; the undo below unlinks it
        assert_eq!(std::mem::take(&mut e.links), [("es".to_string(), "e7".to_string(), Some("lang_es/fragment_4_1".to_string()))]);
        assert_eq!(
            (ops[0]["layer"].as_str(), ops[0]["kind"].as_str(), ops[0]["data"]["text"].as_str()),
            (Some("lang_es/fragment_4_1"), Some("create"), Some("¡Oye!"))
        );
        // (its colour in the create: it would come back black on reopening; what create can't say right after it)
        assert_eq!(ops[0]["data"]["color"], "#cc0000", "{ops:?}");
        assert_eq!((ops.len(), &ops[1]["kind"], &ops[1]["data"]["caps"]), (3, &json!("style"), &json!("all")), "{ops:?}");
        // each one Ctrl+Z: the paste, the words, the move; and their undo goes as ops too
        assert!(e.undo(false));
        assert!(crate::liveops::find(&tree(&mut e), "lang_es/fragment_4_1").is_none());
        assert_eq!(pending_ops(&mut e), [json!({"layer": "lang_es/fragment_4_1", "kind": "delete", "data": {}})]);
        assert_eq!(std::mem::take(&mut e.links), [("es".to_string(), "e7".to_string(), None)]);
        assert!(e.undo(false));
        assert_eq!(page_text(&mut e), "HOLA");
        assert_eq!(pending_ops(&mut e), [json!({"layer": "lang_es/fragment_1_0", "kind": "text", "data": {"text": "HOLA"}})]);
        assert!(e.undo(false));
        let m = pending_ops(&mut e);
        assert_eq!((m.len(), &m[0]["data"]["dx"], &m[0]["data"]["dy"]), (1, &json!(-5), &json!(-3)), "{m:?}");
        assert!(!e.undo(false));
    }

    /// A text alone in a balloon keeps its size and breaks its lines to fill the balloon's oval, in its middle.
    #[test]
    fn a_text_alone_in_its_balloon_fills_its_oval_at_its_size() {
        let mut e = editor_with_page();
        e.show("es");
        let p = Paste { text: "LO INTENTO. MIS MANOS ESTÁN FRÍAS".into(), lang: "es".into(), tag: None, item: Some(6), entry: None, index: None, size: Some(7.0), room: None, font: None, color: None, tilt: 0.0, outline: None, pitch: None, fill: false, balloon: Some([4.0, 4.0, 60.0, 60.0]), oval: true };
        e.paste_at([32.0, 32.0], None, &p).unwrap();
        let page = e.open.as_ref().unwrap().page;
        let id = crate::liveops::find(&tree(&mut e), "lang_es/fragment_6_1").unwrap()["id"].clone();
        let info = e.cap.host.execute_with("type.info", json!({"layer": id}), ExecOptions::on(page)).unwrap();
        let b: Vec<f64> = info["bounds"].as_array().unwrap().iter().filter_map(serde_json::Value::as_f64).collect();
        let lines = info["lines"].as_array().map_or(0, Vec::len);
        eprintln!("{lines} lines {b:?} {}", info["text"]);
        assert!(lines >= 3, "broken in lines to fill the oval");
        assert!(b[0] >= 4.0 && b[2] <= 60.0 && b[1] >= 4.0 && b[3] <= 60.0, "within the balloon: {b:?}");
        assert!(((b[0] + b[2]) / 2.0 - 32.0).abs() < 3.0 && ((b[1] + b[3]) / 2.0 - 32.0).abs() < 3.0, "at its middle: {b:?}");
    }

    /// A short cry in a column filling the raw's tall narrow box: its letters there, a letter a line, none left out.
    #[test]
    fn a_short_cry_in_a_column_fills_its_box() {
        let mut e = editor_with_page();
        e.show("es");
        let text = super::column_text("¡AY!");
        let p = Paste { text, lang: "es".into(), tag: None, item: Some(5), entry: None, index: None, size: Some(30.0), room: Some([20.0, 40.0]), font: None, color: None, tilt: 0.0, outline: None, pitch: None, fill: true, balloon: None, oval: false };
        e.paste_at([30.0, 32.0], None, &p).unwrap();
        let page = e.open.as_ref().unwrap().page;
        let id = crate::liveops::find(&tree(&mut e), "lang_es/fragment_5_1").unwrap()["id"].clone();
        let info = e.cap.host.execute_with("type.info", json!({"layer": id}), ExecOptions::on(page)).unwrap();
        let b: Vec<f64> = info["bounds"].as_array().unwrap().iter().filter_map(serde_json::Value::as_f64).collect();
        eprintln!("{info}");
        assert_eq!(info["lines"].as_array().map(Vec::len), Some(4), "a letter a line");
        assert!(b[3] - b[1] > 30.0 && b[3] - b[1] < 52.0, "as tall as the box asks (a column runs to 1.25 times it): {b:?}");
        assert!(((b[1] + b[3]) / 2.0 - 32.0).abs() < 4.0, "its middle where asked: {b:?}");
    }

    /// A chip's change on a text, in one step: one undo brings all of it back, a font included, and the history's place says so.
    #[test]
    fn one_step_of_a_tag_undoes_as_one() {
        let mut e = editor_with_page();
        e.show("es");
        let id = crate::liveops::find(&tree(&mut e), "lang_es/fragment_1_0").unwrap()["id"].as_u64().unwrap();
        let _ = pending_ops(&mut e);
        let snap = |e: &mut Editor| {
            e.snap_texts();
            e.open.as_ref().unwrap().texts[&id].clone()
        };
        let was = snap(&mut e);
        let pos = e.history_pos();
        let keys = |v: Value| v.as_object().unwrap().iter().map(|(k, v)| (k.clone(), v.clone())).collect::<crate::textstyle::Keys>();
        let plan = crate::textstyle::Restyle {
            parts: vec![(None, keys(json!({"font": "Otra", "fontStyle": "Bold Italic", "color": "#ff0000"}))), (None, keys(json!({"align": "left"})))],
            fx: crate::textstyle::FxChange { stroke: Some(Some(crate::textstyle::Stroke { width: 2.0, color: "#00ff00".into() })), ..Default::default() },
        };
        e.begin_step();
        e.run_restyle(id, &plan).unwrap();
        e.end_step_kept(pos);
        assert_eq!(e.history_pos(), pos + 1);
        assert_eq!(snap(&mut e).runs[0].keys["font"], "Otra");
        assert!(e.undo(false));
        assert_eq!(e.history_pos(), pos);
        let back = snap(&mut e);
        assert_eq!((back.runs, back.paras, back.stroke), (was.runs.clone(), was.paras.clone(), was.stroke.clone()));
        // ---- nothing in the document changed: still a step, for the tags' half
        e.begin_step();
        e.end_step_kept(pos);
        assert_eq!(e.history_pos(), pos + 1);
        assert!(e.undo(false));
        assert_eq!(e.history_pos(), pos);
    }

    /// What goes out and what another copy of the page makes of it: the style op reaches its characters and paragraphs.
    #[test]
    fn a_texts_style_goes_as_ops_one_undo_step_each_and_comes_in_on_another_copy() {
        let mut e = editor_with_page();
        e.show("es");
        let mut other = editor_with_page();
        other.show("es");
        let page = e.open.as_ref().unwrap().page;
        let id = crate::liveops::find(&tree(&mut e), "lang_es/fragment_1_0").unwrap()["id"].as_u64().unwrap();
        let on_other = |o: &mut Editor| {
            let oid = crate::liveops::find(&tree(o), "lang_es/fragment_1_0").unwrap()["id"].as_u64().unwrap();
            o.snap_texts();
            o.open.as_ref().unwrap().texts[&oid].clone()
        };
        let send = |e: &mut Editor, o: &mut Editor| -> Vec<Value> {
            let ops = pending_ops(e);
            let tagged: Vec<Value> = ops
                .iter()
                .enumerate()
                .map(|(i, op)| {
                    let mut op = op.clone();
                    op["op"] = json!(format!("x#{i}-{}", op_counter()));
                    op
                })
                .collect();
            assert!(o.apply_ops(&tagged), "{tagged:?}");
            ops
        };
        // ---- the whole text: colour, bold, alignment, line spacing, size
        e.style_text(id, None, &json!({"color": "#ff0000"}), "color").unwrap();
        assert_eq!(send(&mut e, &mut other), [json!({"layer": "lang_es/fragment_1_0", "kind": "style", "data": {"color": "#ff0000"}})]);
        e.style_text(id, None, &json!({"fauxBold": true}), "bold").unwrap();
        assert_eq!(send(&mut e, &mut other)[0]["data"], json!({"fauxBold": true}));
        e.style_text(id, None, &json!({"align": "right"}), "align").unwrap();
        assert_eq!(send(&mut e, &mut other)[0]["data"], json!({"align": "right"}));
        e.style_text(id, None, &json!({"leading": 15.0}), "leading").unwrap();
        assert_eq!(send(&mut e, &mut other)[0]["data"], json!({"leading": 15.0}));
        e.style_text(id, None, &json!({"size": 12.0}), "size").unwrap();
        assert_eq!(send(&mut e, &mut other)[0]["data"], json!({"size": 12.0}));
        let copy = on_other(&mut other);
        assert_eq!(e.open.as_ref().unwrap().texts[&id].runs, copy.runs, "the same on the other copy");
        assert_eq!(e.open.as_ref().unwrap().texts[&id].paras, copy.paras);
        e.deselect_text("es");
        assert_eq!(e.active_text("es"), None);
        assert!(!e.text_look("es").bold, "nothing selected: the next text's, the lit chip's look, not the nearest text's");
        e.select_text(id);
        assert_eq!(e.active_text("es"), Some(id));
        let look = e.text_look("es");
        assert_eq!((look.color.as_str(), look.bold, look.align.as_str(), look.leading, look.size), ("#ff0000", true, "right", Some(15.0), 12.0));
        // ---- its selected part, by the same way
        e.style_text(id, Some([1, 3]), &json!({"color": "#00ff00"}), "color").unwrap();
        let ops = send(&mut e, &mut other);
        assert_eq!(ops[0]["data"], json!({"color": "#00ff00", "range": [1, 3]}));
        assert_eq!(e.open.as_ref().unwrap().texts[&id].runs, on_other(&mut other).runs);
        // ---- its outline: set, changed, gone; its other effects aren't this one's
        e.text_effects(
            id,
            &crate::textstyle::FxChange { stroke: Some(Some(crate::textstyle::Stroke { width: 3.0, color: "#00ffff".into() })), ..Default::default() },
        )
        .unwrap();
        assert_eq!(send(&mut e, &mut other)[0]["data"], json!({"stroke": {"width": 3.0, "color": "#00ffff"}}));
        let copy = on_other(&mut other);
        assert_eq!(copy.stroke, Some(crate::textstyle::Stroke { width: 3.0, color: "#00ffff".into() }));
        // ---- its perspective: still type, one step, the same corners on the other copy
        let at = e.open.as_ref().unwrap().texts[&id].bounds;
        let q = crate::textstyle::box_quad(at);
        let to = [[q[0][0] + 3.0, q[0][1]], [q[1][0] - 3.0, q[1][1]], q[2], q[3]];
        e.cap.host.execute_with("edit.transform", json!({"layer": id, "quad": to, "from": q}), ExecOptions::on(page)).unwrap();
        let ops = send(&mut e, &mut other);
        let props = ops.iter().find(|o| o["data"]["perspective"].is_object()).unwrap_or_else(|| panic!("{ops:?}"));
        assert_eq!(props["kind"], "props");
        let (mine, copy) = (e.open.as_ref().unwrap().texts[&id].quad.unwrap(), on_other(&mut other).quad.unwrap());
        for (a, b) in mine.iter().zip(copy) {
            assert!((a[0] - b[0]).abs() < 1.0 && (a[1] - b[1]).abs() < 1.0, "{mine:?} {copy:?}");
        }
        assert!(crate::liveops::find(&tree(&mut e), "lang_es/fragment_1_0").unwrap()["text"].is_object(), "still type");
        // ---- each change one Ctrl+Z, and its undo goes too: the perspective, then the outline
        assert!(e.undo(false));
        assert!(e.open.as_ref().unwrap().texts[&id].quad.is_some(), "not looked at yet");
        let ops = send(&mut e, &mut other);
        assert!(ops[0]["data"]["perspective"].is_object(), "{ops:?}");
        assert_eq!(e.open.as_ref().unwrap().texts[&id].quad, None);
        assert!(e.undo(false));
        assert_eq!(send(&mut e, &mut other)[0]["data"]["stroke"]["width"], json!(0.0));
        assert_eq!(on_other(&mut other).stroke, None);
    }

    /// Op ids that never repeat in a test.
    fn op_counter() -> usize {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        N.fetch_add(1, Ordering::Relaxed)
    }

    /// A style set on a text read from a PSD is in the PSD saved after it.
    #[test]
    fn a_texts_style_survives_a_save_of_the_page() {
        let mut h = Host::new();
        let d = h.open(kit_psd(), OpenOptions::default()).unwrap().document;
        let id = crate::liveops::find(&h.inspect(d, InspectOptions::default()).unwrap()["layers"], "lang_es/fragment_1_0").unwrap()["id"].clone();
        h.execute_with("type.setStyle", json!({"layer": id, "color": "#ff0000", "fauxBold": true}), ExecOptions::on(d)).unwrap();
        let saved = h.save_psd(d).unwrap();
        let d2 = h.open(saved, OpenOptions::default()).unwrap().document;
        let tree = h.inspect(d2, InspectOptions { text_style: true }).unwrap()["layers"].clone();
        let s = text_layers(&tree).into_values().next().unwrap();
        assert_eq!((&s.runs[0].keys["color"], &s.runs[0].keys["fauxBold"]), (&json!("#ff0000"), &json!(true)), "{:?}", s.runs);
    }

    #[test]
    fn a_new_text_says_its_whole_style_when_it_is_made() {
        use crate::textstyle::Run;
        let keys = |v: Value| v.as_object().unwrap().iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        let n = Snap {
            path: "lang_es/fragment_9_1".into(),
            text: "HOLA".into(),
            font: "Komika".into(),
            size: 20.0,
            bounds: [1.0, 2.0, 30.0, 10.0],
            transform: IDENTITY,
            runs: vec![
                Run {
                    start: 0,
                    end: 2,
                    keys: keys(json!({"font": "Komika", "size": 20.0, "color": "#ff0000", "leading": "auto", "fauxBold": false, "fauxItalic": true})),
                },
                Run {
                    start: 2,
                    end: 4,
                    keys: keys(json!({"font": "Komika", "size": 20.0, "color": "#0000ff", "leading": "auto", "fauxBold": false, "fauxItalic": true})),
                },
            ],
            paras: vec![Run { start: 0, end: 4, keys: keys(json!({"align": "left", "startIndent": 0.0})) }],
            stroke: Some(crate::textstyle::Stroke { width: 2.0, color: "#ffffff".into() }),
            ..Snap::default()
        };
        let ops = text_ops(&HashMap::new(), &HashMap::from([(5, n)]));
        assert_eq!(ops[0]["kind"], "create");
        assert_eq!((&ops[0]["data"]["color"], &ops[0]["data"]["align"], &ops[0]["data"]["font"]), (&json!("#ff0000"), &json!("left"), &json!("Komika")));
        assert_eq!(ops[1]["data"], json!({"fauxItalic": true, "range": [0, 2]}), "{ops:?}");
        assert_eq!(ops[2]["data"], json!({"color": "#0000ff", "fauxItalic": true, "range": [2, 4]}), "{ops:?}");
        assert_eq!(ops[3]["data"], json!({"stroke": {"width": 2.0, "color": "#ffffff"}}));
        // (its form after: no shape, no box round its letters)
        assert_eq!(ops[4]["data"]["point"], json!([0.0, 0.0]), "{ops:?}");
        assert_eq!(ops.len(), 5, "{ops:?}");
    }

    #[test]
    fn a_text_turned_goes_as_its_frame_and_comes_in_on_another_copy() {
        let mut e = editor_with_page();
        e.show("es");
        let page = e.open.as_ref().unwrap().page;
        let id = crate::liveops::find(&tree(&mut e), "lang_es/fragment_1_0").unwrap()["id"].clone();
        // turned with Capishot's transform (one step), and moved and retyped in the same look
        e.cap.host.execute_with("edit.transform", json!({"layer": id, "rotate": 20}), ExecOptions::on(page)).unwrap();
        let ops = pending_ops(&mut e);
        assert_eq!(ops.len(), 1, "{ops:?}");
        let m = ops[0]["data"]["transform"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect::<Vec<_>>();
        assert!((m[1].atan2(m[0]).to_degrees() - 20.0).abs() < 0.01, "{m:?}");
        e.cap.host.execute_with("type.edit", json!({"layer": id, "move": [3, 2]}), ExecOptions::on(page)).unwrap();
        e.cap.host.execute_with("type.edit", json!({"layer": id, "text": "¡HOLA!"}), ExecOptions::on(page)).unwrap();
        let both = pending_ops(&mut e);
        assert_eq!(both.len(), 2, "{both:?}");
        assert_eq!(both[0], json!({"layer": "lang_es/fragment_1_0", "kind": "text", "data": {"text": "¡HOLA!"}}));
        assert_eq!((&both[1]["data"]["dx"], &both[1]["data"]["dy"]), (&json!(3), &json!(2)));
        let mine = e.texts_of(page)[&id.as_u64().unwrap()].clone();
        // another copy of the page takes the three ops in place: the same frame and words; twice is once
        let mut other = editor_with_page();
        other.show("es");
        let all: Vec<Value> = ops
            .iter()
            .chain(&both)
            .enumerate()
            .map(|(n, o)| json!({"page": "w/c/p", "layer": o["layer"], "kind": o["kind"], "data": o["data"], "op": format!("b#{n}")}))
            .collect();
        assert!(other.apply_ops(&all));
        let opage = other.open.as_ref().unwrap().page;
        let theirs = other.texts_of(opage).into_values().next().unwrap();
        assert_eq!(theirs.text, "¡HOLA!");
        for i in 0..6 {
            assert!((theirs.transform[i] - mine.transform[i]).abs() < 0.01, "{:?} vs {:?}", theirs.transform, mine.transform);
        }
        // a move applied again (its copy's kit had it, a post went twice): the same place
        let again = json!({"page": "w/c/p", "layer": "lang_es/fragment_1_0", "kind": "props", "data": both[1]["data"], "op": "b#8"});
        assert!(other.apply_ops(&[again]));
        for i in 0..6 {
            assert!((other.texts_of(opage).into_values().next().unwrap().transform[i] - mine.transform[i]).abs() < 0.01);
        }
        let turn = |n: &str| json!({"page": "w/c/p", "layer": "lang_es/fragment_1_0", "kind": "props", "data": ops[0]["data"], "op": n});
        assert!(other.apply_ops(&[turn("b#9")]));
        let once = other.texts_of(opage).into_values().next().unwrap().transform;
        assert!(other.apply_ops(&[turn("b#10")]));
        assert_eq!(other.texts_of(opage).into_values().next().unwrap().transform, once);
        assert!(!other.undo(false), "nothing of the person's to undo there");
        // one Ctrl+Z each here: the words, the move, the turn
        assert!(e.undo(false) && e.undo(false) && e.undo(false));
        assert_eq!(e.texts_of(page)[&id.as_u64().unwrap()].transform[..4], IDENTITY[..4]);
    }

    #[test]
    fn back_on_the_open_page_the_one_on_its_way_doesnt_replace_it() {
        let mut e = editor_with_page();
        let (key, stamp, page) = {
            let o = e.open.as_ref().unwrap();
            (o.key.clone(), o.stamp, o.page)
        };
        // the next page asked, then back here before it arrives
        e.loading = Some(("w/c/p2".into(), 9));
        let urls = Urls { kit: String::new(), raw: String::new(), clean: None, up: None, fonts: vec![] };
        e.want(&Client::new("http://127.0.0.1:9/", None), &egui::Context::default(), &key, stamp, urls, None);
        assert_eq!(e.loading, None);
        let d = decode(&Parts { kit: kit_psd(), raw: png(40, 60, [10, 10, 10]), clean: None, up: None, count: Count::default() });
        e.tx.send(("w/c/p2".into(), 9, d, 0.0, None)).unwrap();
        assert!(!e.receive(&Client::new("http://127.0.0.1:9/", None), &egui::Context::default()));
        assert_eq!(e.open.as_ref().unwrap().page, page, "the page on its way replaced the open one");
    }

    #[test]
    fn a_new_clean_view_arriving_doesnt_wipe_a_retouch() {
        let mut e = editor_with_page();
        e.set_clean_tool(Some(CleanTool::Brush)).unwrap();
        let (page, fondo, key) = (e.open.as_ref().unwrap().page, e.top_id(FONDO).unwrap(), e.open.as_ref().unwrap().key.clone());
        let new_view = || Pic::decode(&png(40, 60, [1, 2, 3]), None);
        // nothing retouched: it goes in
        e.pics_tx.send((key.clone(), FONDO, new_view())).unwrap();
        e.receive_pictures();
        assert_eq!(pixel(&e, 3, 3), [1, 2, 3]);
        // a retouch made while the next one is on its way: kept, and the next stamp looks again
        let h = &mut e.cap.host;
        h.execute_with("select.rect", json!({"x": 2, "y": 2, "width": 4, "height": 4}), ExecOptions::silent(page)).unwrap();
        h.execute_with("edit.fill", json!({"layer": fondo, "contents": "color", "color": "#ff0000"}), ExecOptions::on(page)).unwrap();
        e.fondo_rev = e.fondo_pixel_rev();
        e.open.as_mut().unwrap().sigs = json!({"clean": "c1"});
        e.pics_tx.send((key, FONDO, new_view())).unwrap();
        e.receive_pictures();
        assert!(e.retouched(), "the retouch was wiped");
        assert_eq!(pixel(&e, 3, 3), [255, 0, 0]);
        assert_eq!(e.open.as_ref().unwrap().sigs["clean"], Value::Null);
    }

    #[test]
    fn someone_elses_op_doesnt_swallow_a_change_not_sent_yet() {
        let mut e = editor_with_page();
        e.show("es");
        let page = e.open.as_ref().unwrap().page;
        let id = crate::liveops::find(&tree(&mut e), "lang_es/fragment_1_0").unwrap()["id"].clone();
        // the person's turn, not looked at yet; another text made by someone else arrives first
        e.cap.host.execute_with("edit.transform", json!({"layer": id, "rotate": 20}), ExecOptions::on(page)).unwrap();
        let create = json!({"page": "w/c/p", "layer": "lang_es/fragment_2_0", "kind": "create", "data": {"type": "text", "text": "NUEVO", "x": 2, "y": 40, "size": 8}, "op": "a#1"});
        assert!(e.apply_ops(&[create]));
        // the turn still goes out, and theirs doesn't come back as ours
        let ops = pending_ops(&mut e);
        assert_eq!(ops.len(), 1, "{ops:?}");
        assert_eq!(ops[0]["layer"], "lang_es/fragment_1_0");
        assert!(ops[0]["data"]["transform"].is_array(), "{ops:?}");
        // a rename by someone else follows the layer: no delete and create of ours
        let rename = json!({"page": "w/c/p", "layer": "lang_es/fragment_2_0", "kind": "props", "data": {"name": "fragment_2_1"}, "op": "a#2"});
        assert!(e.apply_ops(&[rename]));
        assert_eq!(pending_ops(&mut e), Vec::<Value>::new());
    }

    #[test]
    fn texts_ops_between_two_looks() {
        let s = |path: &str, text: &str, size: f64, b: [f64; 4]| Snap {
            path: path.into(),
            text: text.into(),
            font: "Komika".into(),
            size,
            bounds: b,
            transform: [1.0, 0.0, 0.0, 1.0, b[0], b[1]],
            shape: Some([0.0, 0.0, b[2], b[3]]),
            ..Snap::default()
        };
        let mut a = HashMap::new();
        a.insert(1, s("lang_es/fragment_1_1", "HOLA", 20.0, [10.0, 10.0, 40.0, 20.0]));
        a.insert(2, s("lang_es/fragment_2_1", "ADIÓS", 20.0, [10.0, 50.0, 40.0, 20.0]));
        a.insert(4, s("lang_es/fragment_4_1", "EH", 20.0, [10.0, 90.0, 40.0, 20.0]));
        let mut b = a.clone();
        // renamed and its size; its box resized; one gone; one new
        b.insert(1, s("lang_es/fragment_1_2", "HOLA", 30.0, [10.0, 10.0, 40.0, 20.0]));
        b.insert(4, s("lang_es/fragment_4_1", "EH", 20.0, [12.0, 90.0, 60.0, 30.0]));
        b.remove(&2);
        b.insert(3, Snap { font: String::new(), ..s("lang_en/fragment_3_1", "HI", 0.0, [1.4, 2.6, 10.0, 5.0]) });
        assert_eq!(
            text_ops(&a, &b),
            [
                json!({"layer": "lang_es/fragment_1_1", "kind": "props", "data": {"name": "fragment_1_2"}}),
                json!({"layer": "lang_es/fragment_1_2", "kind": "style", "data": {"size": 30.0}}),
                json!({"layer": "lang_en/fragment_3_1", "kind": "create", "data": {"type": "text", "text": "HI", "box": [1, 3, 10, 5], "align": "center"}}),
                json!({"layer": "lang_es/fragment_4_1", "kind": "props", "data": {"box": [12, 90, 60, 30]}}),
                json!({"layer": "lang_es/fragment_2_1", "kind": "delete", "data": {}}),
            ]
        );
        assert_eq!(text_ops(&a, &a), Vec::<Value>::new());
        // moved and retyped at once: both (the words laid out again change its bounds, not its origin)
        let mut c = a.clone();
        c.insert(1, Snap { text: "¡HOLA, AMIGO!".into(), bounds: [14.0, 7.0, 90.0, 40.0], transform: [1.0, 0.0, 0.0, 1.0, 14.0, 7.0], ..a[&1].clone() });
        assert_eq!(
            text_ops(&a, &c),
            [
                json!({"layer": "lang_es/fragment_1_1", "kind": "text", "data": {"text": "¡HOLA, AMIGO!"}}),
                json!({"layer": "lang_es/fragment_1_1", "kind": "props", "data": {"dx": 4, "dy": -3, "transform": [1.0, 0.0, 0.0, 1.0, 14.0, 7.0]}}),
            ]
        );
        // turned: its whole frame (absolute), no move beside it
        let (sin, cos) = 15f64.to_radians().sin_cos();
        let mut t = a.clone();
        t.insert(1, Snap { transform: [cos, sin, -sin, cos, 13.3333, 4.0], bounds: [5.0, 4.0, 50.0, 30.0], ..a[&1].clone() });
        assert_eq!(
            text_ops(&a, &t),
            [json!({"layer": "lang_es/fragment_1_1", "kind": "props", "data": {"transform": [0.965926, 0.258819, -0.258819, 0.965926, 13.33, 4.0]}})]
        );
        // a pasted entry's name: its item's, the first free one
        let tree = json!([{"name": "lang_es", "children": [{"name": "fragment_4_1"}, {"name": "fragment_7_2"}]}, {"name": "clean", "children": [{"name": "fragment_9_0"}]}]);
        let kids = tree[0]["children"].as_array().unwrap().clone();
        assert_eq!(paste_name(&tree, &kids, Some(4)), "fragment_4_2");
        assert_eq!(paste_name(&tree, &kids, None), "fragment_10_1");
    }

    #[test]
    fn the_clean_tools_take_what_shows_after_borrador() {
        // (the owner: after Borrador or Restaurar, Pincel IA and Rellenar did nothing there: `_fondo` was empty there and
        // they only read `_fondo`)
        let mut e = editor_with_page();
        e.cap.view.app_mut().ui.tool_options.sample_all.remove_ai = false;
        e.set_clean_tool(Some(CleanTool::Brush)).unwrap();
        assert!(e.cap.view.app().ui.tool_options.sample_all.remove_ai, "Pincel IA samples every visible layer");
        let src = include_str!("editor.rs");
        assert!(src.contains(r#""edit.removeAi", json!({"layer": fondo, "allowDownload": false, "sampleAllLayers": true})"#));
        assert!(src.contains(r#""output": "current", "sampleAllLayers": true"#), "Rellenar too");
    }

    #[test]
    fn capishot_completo_on_the_same_documents() {
        let mut e = editor_with_page();
        let docs = e.cap.host.documents();
        e.set_full(true, FullTheme::Host);
        assert!(e.full());
        assert_eq!(e.cap.view.options().full_theme, FullTheme::Host);
        assert_eq!(e.cap.view.options().move_target, None, "Capishot completo's bar is the person's");
        // (Pincel IA runs each stroke again on the page, whatever was picked in Capishot completo's bar)
        e.cap.view.app_mut().ui.tool_options.remove_ai_paint_mask = true;
        e.set_full(false, FullTheme::Capishot);
        assert!(!e.full());
        assert!(!e.cap.view.app().ui.tool_options.remove_ai_paint_mask);
        assert_eq!(e.cap.view.options().move_target, Some(MoveTarget::Layer), "on the page, Mover moves one text");
        // nothing reopened
        assert_eq!(e.cap.host.documents(), docs);
    }

    #[test]
    fn a_bubble_without_room_for_words_is_no_bubble() {
        let square = |w: f64, h: f64| json!({"subpaths": [{"knots": [{"anchor": [10.0, 10.0]}, {"anchor": [10.0 + w, 10.0 + h]}]}]});
        assert!(bubble_too_small(&square(20.0, 200.0), 16.0), "too narrow");
        assert!(bubble_too_small(&square(200.0, 20.0), 16.0), "too low");
        assert!(!bubble_too_small(&square(120.0, 80.0), 16.0));
        assert!(!bubble_too_small(&Value::Null, 16.0), "no shape: floating already");
    }

    #[test]
    fn a_new_text_without_a_size_waits() {
        let snap = |w: f64| Snap { bounds: [1.0, 1.0, w, 5.0], ..Snap::default() };
        let before = HashMap::from([(1, snap(0.0))]);
        let mut now = HashMap::from([(1, snap(0.0)), (2, snap(0.0)), (3, snap(9.0))]);
        assert!(hold_unlaid(&before, &mut now));
        assert!(now.contains_key(&1) && !now.contains_key(&2) && now.contains_key(&3), "only the new one without a size");
        assert!(!hold_unlaid(&before, &mut now));
    }

    #[test]
    fn the_app_keeps_its_keys() {
        let typing = Arc::new(AtomicBool::new(false));
        let shell = Arc::new(AtomicBool::new(false));
        let writing = Arc::new(AtomicBool::new(false));
        let k = keys(typing.clone(), writing.clone(), shell.clone(), Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        let f = k.filter.unwrap();
        let key = |k| egui::Event::Key { key: k, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE };
        assert!(f(&key(egui::Key::Space)) && f(&key(egui::Key::OpenBracket)));
        // the steps' digits, the pages' arrows and the page's letters are the app's; with the type tool the arrows move its caret
        for k in [egui::Key::ArrowLeft, egui::Key::Num1, egui::Key::Num0, egui::Key::D, egui::Key::O, egui::Key::B, egui::Key::Delete, egui::Key::Backspace] {
            assert!(!f(&key(k)), "{k:?}");
        }
        let shifted = egui::Event::Key { key: egui::Key::L, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::SHIFT };
        assert!(!f(&shifted), "Capishot's tools by Shift neither");
        // (in Capishot completo they're Capishot's)
        shell.store(true, Ordering::Relaxed);
        for k in [egui::Key::D, egui::Key::O, egui::Key::Backspace] {
            assert!(f(&key(k)), "{k:?}");
        }
        shell.store(false, Ordering::Relaxed);
        // Tab walks the app's controls on the page; it is Capishot completo's and the type tool's otherwise
        assert!(!f(&key(egui::Key::Tab)));
        shell.store(true, Ordering::Relaxed);
        assert!(f(&key(egui::Key::Tab)));
        shell.store(false, Ordering::Relaxed);
        typing.store(true, Ordering::Relaxed);
        assert!(f(&key(egui::Key::ArrowLeft)) && !f(&key(egui::Key::Num1)));
        // (the type tool in hand with nothing being written: Retroceso would delete the layer)
        assert!(!f(&key(egui::Key::Tab)) && !f(&key(egui::Key::Backspace)) && !f(&key(egui::Key::B)));
        writing.store(true, Ordering::Relaxed);
        assert!(f(&key(egui::Key::Tab)) && f(&key(egui::Key::Backspace)) && f(&key(egui::Key::B)));
        // Capishot's app shell stays out (its Save, its Quit)
        let ctrl = |k| egui::Event::Key { key: k, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::COMMAND };
        assert!(!f(&ctrl(egui::Key::S)) && !f(&ctrl(egui::Key::Q)) && f(&ctrl(egui::Key::Z)));
    }
}
