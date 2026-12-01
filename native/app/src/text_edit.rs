//! What the Textos panel does to the open page: what's selected (Capishot's own selection is the only one there is), its
//! style live and one Ctrl+Z each, its outline, its shape, its perspective, the arrows, the next text's look; the font
//! library and the fonts asked for from it; the work's tags saved, and their half of Ctrl+Z. The ops to the server come by themselves:
//! `Editor::send_texts` sees what changed in the texts (text_ops, textstyle.rs).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

use capishot_host::{DocumentId, ExecOptions};
use eframe::egui;
use serde_json::{Value, json};
use web_time::Instant;

use crate::api::{Client, Tag};
use crate::config::LibFont;
use crate::editor::{Editor, Snap, Target};
use crate::fontpreview::FontPreviews;
use crate::platform;
use crate::state::Load;
use crate::textstyle::{self, Look, Row};

/// The arrows pressed within this long are one Ctrl+Z.
const NUDGE_BURST_MS: u128 = 700;
/// The pause after a tag's last change before the server is told.
const TAGS_AFTER_MS: u128 = 300;

/// The tags' list to send: since when, for which work, a rename to say with it.
type TagsDue = (Instant, String, Option<(String, String)>);

/// The fonts the picker offers.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FontLib {
    pub fonts: Vec<LibFont>,
    /// Each font file's family and its face.
    pub families: HashMap<String, String>,
    pub faces: HashMap<String, String>,
    /// The work's own: the files its rules give each kind of text.
    pub work: Vec<String>,
    /// Every family and face the manifest has (`pcfonts::have_key`).
    pub have: HashSet<String>,
}

/// A font that reached the library.
pub struct Uploaded {
    pub file: String,
    /// Its family and face as its file says them, and what to call it. The library's list comes after this.
    pub names: Option<(String, String)>,
    pub shown: String,
    pub bytes: Vec<u8>,
    pub from_pc: bool,
}

/// This PC's fonts for the picker's En esta PC.
#[derive(Default)]
pub struct PcList {
    /// Asked for, on its way.
    pub reading: bool,
    asked: bool,
    pub all: Arc<Vec<crate::pcfonts::PcFont>>,
    /// Those the library doesn't have: each one's place in `all` and its name.
    pub offered: Arc<Vec<(usize, String)>>,
    /// The one going up.
    pub up: Option<usize>,
}

/// The picker's rows kept while nothing they depend on changes: (what they depend on, the rows).
pub type RowsKept = Option<(u64, Arc<Vec<crate::ui::type_panel::PickRow>>)>;

/// Where a text's lines wrap.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TextForm {
    /// Sin ajuste: point text.
    Point,
    Box,
    Ellipse,
    /// Libre: a contour of points.
    Free,
}

/// One side of a step of the tags: what it takes to be there, beside what Capishot's history takes back.
#[derive(Clone, Debug, Default)]
pub struct TagSide {
    pub tags: Option<Vec<Tag>>,
    /// The work's other pages: (tag, its change as a `style` op's data).
    pub follow: Option<(String, Value)>,
    /// Texts and the tag their entry says.
    pub retag: Vec<(String, String)>,
    /// The chip lit with nothing selected.
    pub lit: Option<Option<String>>,
}

/// A step of the tags, tied to the state of Capishot's history it ends at: going back past it undoes it, as if it were one
/// of Capishot's (the tags and the guion aren't in the document).
#[derive(Clone, Debug)]
pub struct TagStep {
    /// That state's id (`Editor::history_state`).
    pub at: u64,
    pub undo: TagSide,
    pub redo: TagSide,
    pub done: bool,
}

enum Got {
    Lib(Result<FontLib, String>),
    Bytes(String, Vec<u8>),
    Uploaded(Result<Uploaded, (String, String)>),
    Pc(Vec<crate::pcfonts::PcFont>),
    TagsSaved(Result<(), String>, bool),
}

/// The Textos panel's own state.
pub struct TextPanel {
    /// The opacity brush in hand (opacity.rs).
    pub opacity: Option<crate::opacity::Brush>,
    /// The page's texts that hide letters: by text, what they were looked at for and how many; the document it's of.
    pub cut: HashMap<u64, (u64, usize)>,
    pub cut_doc: Option<DocumentId>,
    /// The language of the Textos step on screen (None: another step).
    pub lang: Option<String>,
    /// What the person set with nothing selected: the next text's style.
    pub next: Option<Look>,
    /// The list of texts is where the guion is.
    pub list: bool,
    /// The raw's script is where the guion is (Guion RAW, read on this PC).
    pub raw: bool,
    /// The chip lit with nothing selected: the next text's tag (None: TEXTO).
    pub lit: Option<String>,
    /// Nueva etiqueta's name being typed on the offer's line.
    pub naming: Option<String>,
    /// Copiar estilo: the look of the text it was copied from and its first words, for Pegar estilo on others.
    pub style_copied: Option<(crate::textstyle::Look, String)>,
    /// The name being typed at the chips' +.
    pub adding: Option<String>,
    /// Words selected with the type tool, kept through a press on the panel: (the text, its caret and anchor).
    pub words: Option<(u64, [usize; 2])>,
    /// A style just changed from the panel: frames left to see it differ from its tag, and then open Etiqueta (folded, its
    /// offer to save or go back would be out of sight).
    pub offer_wait: u8,
    /// The chip the row last brought into sight.
    pub lit_seen: Option<String>,
    /// The chip being renamed: its name, and what's typed.
    pub renaming: Option<(String, String)>,
    /// The field of one of those three has had its first focus.
    pub naming_focus: bool,
    /// The chip just clicked: (its name, when, Capishot's history then): a second click may make it a rename.
    pub chip_at: Option<(String, f64, usize)>,
    /// Seleccionar's press on nothing: the hand has the canvas until it's let go.
    pub parked: bool,
    /// A point text's letters in its own space: (its layer, what they depend on, the box).
    pub letters: Option<(u64, String, [f64; 4])>,
    /// Seleccionar's drag under way and where its handles are (a press there isn't the canvas's).
    pub grip: Option<crate::select_tool::Grip>,
    /// Seleccionar's box drawn from nothing, while it's held.
    pub marquee: Option<crate::select_tool::Marquee>,
    pub handle_rects: Vec<egui::Rect>,
    /// A short window: the block has no labels, the foot only its icons.
    pub compact: bool,
    /// Where the block is on screen, and where its rows end down its content, last frame.
    pub block_view: egui::Rect,
    pub block_rows: Vec<f32>,
    /// Where the guion's box, or the list of texts in its place, shows its rows on screen (inside the block), last frame.
    pub rows_view: egui::Rect,
    /// The block doesn't fit whole under the guion.
    pub block_scrolls: bool,
    /// The font picker under the wheel: the font it's on, when the last notch came, and whether it has landed on the text.
    pub font_wheel: Option<FontWheel>,
    /// The page's texts changed: each look at them that found something.
    pub texts_gen: u64,
    /// Each entry's mark in the guion and what it says, with what it was worked out from.
    pub marks: Option<(u64, std::sync::Arc<Vec<Option<String>>>)>,
    /// The tags written on entries in what's being typed, whose texts have followed.
    pub typed_tags: HashSet<String>,
    /// What the panel's middle took under the guion last frame.
    pub block_h: f32,
    /// How tall the guion's entries are (None: not drawn yet).
    pub guion_h: Option<f32>,
    /// The steps of the tags in Capishot's history.
    pub tag_steps: Vec<TagStep>,
    /// A replica waiting for its guion to be written.
    pub replica_wait: Option<crate::ui::replica::Wait>,
    /// The replicas that wrote the guion, by their place in the history.
    pub replica_steps: Vec<crate::ui::replica::GuionStep>,
    /// Perspectiva's corners go each on their own (Capishot's Distort), for this session.
    pub persp_free: bool,
    /// The last frame's context, for what's fetched away from a frame.
    pub ctx: Option<egui::Context>,
    pub picker_q: String,
    pub picker_row: usize,
    pub previews: FontPreviews,
    /// Buscar fuente (ui/font_find.rs).
    pub find: crate::fontfind::Find,
    pub lib: Load<FontLib>,
    lib_for: Option<String>,
    /// The inspector's drag going on: its ops go when it's let go.
    pub held: bool,
    pub texts_due: bool,
    /// Changes of this press are one Ctrl+Z.
    serial: u64,
    nudged: Option<Instant>,
    /// The shapes given: each its own undo step.
    pub(crate) shape_n: u64,
    nudge_serial: u64,
    /// The tags' list to send, since when, a rename to say with it, what changed in each for the work's other pages.
    tags_due: Option<TagsDue>,
    tags_follow: Vec<(String, Value)>,
    fonts_asked: HashSet<String>,
    /// The selected text's address: it stays selected when the page's documents are built again.
    pub kept: Option<(String, String)>,
    /// Messages for the state to show, from what came off the frame.
    pub said: Vec<(bool, String)>,
    /// The texts whose style the person changed here, on this page (by layer path; `<path>#size`: the size by hand).
    pub restyled: (String, std::collections::HashSet<String>),
    /// A font just uploaded, for the panel to give to what's selected.
    pub uploaded: Option<String>,
    /// What was selected when the upload was asked for: a font that arrives later doesn't land on another text.
    pub up_for: Option<(String, Option<u64>)>,
    /// A font of this PC arrived: the picker it was chosen in closes, this frame.
    pub close_picker: bool,
    pub pc: PcList,
    /// Grows with each new library or list of this PC, for what's kept of them.
    pub fonts_seen: u64,
    pub rows_kept: RowsKept,
    /// The tags as the server has them changed underneath: read again.
    pub reread_tags: bool,
    /// The server wrote a tag's new name in every guion: this one is read again.
    pub reread_guion: bool,
    /// The upload's dialog is open.
    pub uploading: bool,
    /// A font only on this PC chosen by someone who can't upload it: the picker it was chosen in and its name, said under
    /// that picker's list until it closes.
    pub pc_said: Option<(egui::Id, String)>,
    /// The font picker being drawn now.
    pub picker_in: Option<egui::Id>,
    /// Perspectiva asked for this text, waiting for the canvas to have its language live and the move tool in hand.
    pub persp_wait: Option<u64>,
    tx: Sender<Got>,
    rx: Receiver<Got>,
}

impl Default for TextPanel {
    fn default() -> Self {
        let (tx, rx) = channel();
        TextPanel {
            opacity: None,
            cut: HashMap::new(),
            cut_doc: None,
            lang: None,
            next: None,
            list: false,
            raw: false,
            lit: None,
            naming: None,
            style_copied: None,
            adding: None,
            renaming: None,
            naming_focus: false,
            chip_at: None,
            parked: false,
            letters: None,
            words: None,
            offer_wait: 0,
            lit_seen: None,
            compact: false,
            block_view: egui::Rect::NOTHING,
            rows_view: egui::Rect::NOTHING,
            block_rows: vec![],
            block_scrolls: false,
            font_wheel: None,
            texts_gen: 0,
            marks: None,
            typed_tags: HashSet::new(),
            block_h: 330.0,
            guion_h: None,
            grip: None,
            marquee: None,
            handle_rects: vec![],
            tag_steps: vec![],
            replica_wait: None,
            replica_steps: vec![],
            persp_free: false,
            ctx: None,
            picker_q: String::new(),
            picker_row: 0,
            previews: FontPreviews::default(),
            find: crate::fontfind::Find::default(),
            lib: Load::Idle,
            lib_for: None,
            held: false,
            texts_due: false,
            serial: 0,
            nudged: None,
            shape_n: 0,
            nudge_serial: 0,
            tags_due: None,
            tags_follow: vec![],
            fonts_asked: HashSet::new(),
            kept: None,
            said: vec![],
            restyled: Default::default(),
            uploaded: None,
            up_for: None,
            close_picker: false,
            pc: PcList::default(),
            fonts_seen: 0,
            rows_kept: None,
            reread_tags: false,
            reread_guion: false,
            uploading: false,
            pc_said: None,
            picker_in: None,
            persp_wait: None,
            tx,
            rx,
        }
    }
}

/// The font picker under the wheel.
pub struct FontWheel {
    pub file: String,
    pub at: f64,
    pub landed: bool,
}

impl TextPanel {
    /// What comes next is a step of Ctrl+Z of its own.
    pub fn new_step(&mut self) {
        self.serial += 1;
    }

    /// A control being dragged: what it changes goes to the server when it's let go.
    pub fn holding(&mut self, ctx: &egui::Context) -> bool {
        if self.held && !ctx.input(|i| i.pointer.any_down()) {
            self.held = false;
        }
        self.held
    }

    /// Each frame the panel shows: a press starts a new step of the undo history, what came off the frame is taken in.
    pub fn frame(&mut self, client: &Client, ctx: &egui::Context, work: &str) -> Vec<Got2> {
        self.ctx = Some(ctx.clone());
        self.close_picker = false;
        if ctx.input(|i| i.pointer.any_pressed() || i.key_pressed(egui::Key::Enter)) {
            self.serial += 1;
        }
        self.previews.tick(client, ctx);
        let mut out = vec![];
        // (one font per frame: taking one in lays out what waited for it)
        let mut fonts = 0;
        while fonts == 0 {
            let Ok(g) = self.rx.try_recv() else { break };
            if matches!(g, Got::Bytes(..)) {
                fonts += 1;
                ctx.request_repaint();
            }
            match g {
                Got::Lib(Ok(l)) => {
                    out.push(Got2::Families(l.families.clone()));
                    self.lib = Load::Ready(l);
                    self.offer_pc();
                }
                Got::Pc(all) => {
                    self.pc.reading = false;
                    self.pc.all = Arc::new(all);
                    self.offer_pc();
                }
                Got::Lib(Err(e)) => self.lib = Load::Failed(e),
                Got::Bytes(file, bytes) => {
                    self.previews.font_here(&file, &bytes);
                    out.push(Got2::FontBytes(file, bytes));
                }
                Got::Uploaded(r) => {
                    self.uploading = false;
                    self.pc.up = None;
                    match r {
                        Ok(up) => {
                            self.said.push((false, format!("{} subida a la biblioteca", up.shown)));
                            // (a kind the server keeps; no font's name goes)
                            if up.from_pc {
                                crate::telemetry::record(crate::telemetry::Ev::new("tool").s("tool", "font_from_pc"));
                            } else {
                                crate::telemetry::record(crate::telemetry::Ev::new("text_tool").s("tool", "upload_font"));
                            }
                            // (known at once: the text takes its real name, not its file's, what the server's picture looks for)
                            if let (Some((family, face)), Load::Ready(l)) = (&up.names, &mut self.lib) {
                                l.families.insert(up.file.clone(), family.clone());
                                l.faces.insert(up.file.clone(), face.clone());
                                l.have.insert(crate::pcfonts::have_key(family, face));
                                out.push(Got2::Families(l.families.clone()));
                            }
                            // (it needn't come back down)
                            platform::font_put(&crate::fonts::cache_name(&format!("fonts/{}", up.file)), &up.bytes);
                            self.close_picker = up.from_pc;
                            self.uploaded = Some(up.file);
                            self.lib_for = None;
                            self.offer_pc();
                        }
                        Err((_, e)) if e.is_empty() => {}
                        Err((what, e)) => self.said.push((true, format!("No se pudo subir {what}: {e}"))),
                    }
                }
                Got::TagsSaved(Ok(()), renamed) => self.reread_guion |= renamed,
                Got::TagsSaved(Err(e), _) => {
                    self.said.push((true, format!("No se pudieron guardar las etiquetas: {e}")));
                    self.reread_tags = true;
                }
            }
        }
        // (the library only for the panel that offers it)
        if self.lang.is_some() {
            self.want_library(client, ctx, work);
            self.want_pc(ctx);
        }
        out
    }

    /// The library and this PC's fonts, for a picker outside the page.
    pub fn want_fonts(&mut self, client: &Client, ctx: &egui::Context, work: &str) {
        self.want_library(client, ctx, work);
        self.want_pc(ctx);
    }

    /// This PC's fonts read, once.
    fn want_pc(&mut self, ctx: &egui::Context) {
        if std::mem::replace(&mut self.pc.asked, true) {
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.pc.reading = true;
            let (tx, ctx) = (self.tx.clone(), ctx.clone());
            std::thread::spawn(move || {
                let _ = tx.send(Got::Pc(crate::pcfonts::scan()));
                ctx.request_repaint();
            });
        }
        #[cfg(target_arch = "wasm32")]
        let _ = ctx;
    }

    /// What of this PC's fonts the library doesn't have, each time one or the other is new.
    fn offer_pc(&mut self) {
        self.fonts_seen += 1;
        let Load::Ready(l) = &self.lib else { return };
        self.pc.offered = Arc::new(crate::pcfonts::offered(&self.pc.all, &l.have));
    }

    /// A font of this PC, up to the library: what Subir fuente does with a file, the face of a collection on its own.
    /// `to_scan`: to the library of the person's scan (a member), else the common one (an operator).
    pub fn from_pc(&mut self, client: &Client, ctx: &egui::Context, at: usize, to_scan: bool) {
        let Some(font) = self.pc.all.get(at).cloned() else { return };
        self.uploading = true;
        self.pc.up = Some(at);
        let (c, tx, ctx) = (client.clone(), self.tx.clone(), ctx.clone());
        platform::spawn(async move {
            let r = upload_pc(&c, &font, to_scan).await.map_err(|e| (font.name(), e));
            let _ = tx.send(Got::Uploaded(r));
            ctx.request_repaint();
        });
    }

    /// The library and the manifest's families read for this work, once (and again after an upload).
    fn want_library(&mut self, client: &Client, ctx: &egui::Context, work: &str) {
        if self.lib_for.as_deref() == Some(work) {
            return;
        }
        self.lib_for = Some(work.to_string());
        if !matches!(self.lib, Load::Ready(_)) {
            self.lib = Load::Loading;
        }
        let (c, tx, ctx, work) = (client.clone(), self.tx.clone(), ctx.clone(), work.to_string());
        platform::spawn(async move {
            let list = crate::config::font_library_call();
            let (lib, manifest, roles) = futures_util::join!(c.call(&list), crate::fonts::manifest_text(&c), c.work_fonts(&work));
            let got = lib.map_err(|e| e.to_string()).and_then(|v| serde_json::from_value::<Vec<LibFont>>(v["fonts"].clone()).map_err(|e| e.to_string())).map(
                |fonts| {
                    let text = manifest.unwrap_or_default();
                    let (served, _) = photocraft_text::served::parse_manifest(&text);
                    let families = served.iter().map(|e| (e.file.trim_start_matches("fonts/").to_string(), e.family.clone())).collect();
                    let faces = textstyle::manifest_faces(&text);
                    let work = roles
                        .ok()
                        .and_then(|r| r["roles"].as_array().cloned())
                        .unwrap_or_default()
                        .iter()
                        .filter_map(|r| r["fuente"].as_str().filter(|f| !f.is_empty()).map(|f| f.trim_start_matches("fonts/").to_string()))
                        .collect();
                    let have = crate::pcfonts::manifest_keys(&text);
                    FontLib { fonts, families, faces, work, have }
                },
            );
            let _ = tx.send(Got::Lib(got));
            ctx.request_repaint();
        });
    }

    /// A font file of the library on its way to the open page's fonts, once.
    pub fn fetch_font(&mut self, client: &Client, ctx: &egui::Context, file: &str) {
        if !self.fonts_asked.insert(file.to_string()) {
            return;
        }
        let (c, tx, ctx, f) = (client.clone(), self.tx.clone(), ctx.clone(), file.to_string());
        platform::spawn(async move {
            let name = crate::fonts::cache_name(&format!("fonts/{f}"));
            let bytes = match platform::font_get(&name) {
                Some(b) => Some(b),
                None => c.bytes(&c.font_url(&f)).await.ok().inspect(|b| platform::font_put(&name, b)),
            };
            if let Some(b) = bytes {
                let _ = tx.send(Got::Bytes(f, b));
                ctx.request_repaint();
            }
        });
    }

    /// The fonts of a page left behind aren't the next page's.
    pub fn page_changed(&mut self) {
        self.fonts_asked.clear();
        self.previews.page_changed();
        self.find.forget();
        self.find.previewed = None;
    }

    /// Subir fuente: the system's dialog, then the same upload as Configuración's.
    pub fn pick_and_upload(&mut self, client: &Client, ctx: &egui::Context) {
        self.uploading = true;
        let (c, tx, ctx) = (client.clone(), self.tx.clone(), ctx.clone());
        platform::spawn(async move {
            let picked = rfd::AsyncFileDialog::new().set_title("Subir fuente").add_filter("Fuentes", &["ttf", "otf", "TTF", "OTF"]).pick_file().await;
            let r = match picked {
                Some(f) => {
                    let (name, bytes) = (f.file_name(), f.read().await);
                    upload(&c, &name, bytes).await.map_err(|e| ("la fuente".to_string(), e))
                }
                None => Err((String::new(), String::new())),
            };
            let _ = tx.send(Got::Uploaded(r));
            ctx.request_repaint();
        });
    }

    /// A font's bytes up to the library, what Subir fuente does once the dialog has answered.
    pub fn upload_bytes(&mut self, client: &Client, ctx: &egui::Context, name: &str, bytes: Vec<u8>) {
        self.uploading = true;
        let (c, tx, ctx, name) = (client.clone(), self.tx.clone(), ctx.clone(), name.to_string());
        platform::spawn(async move {
            let r = upload(&c, &name, bytes).await.map_err(|e| ("la fuente".to_string(), e));
            let _ = tx.send(Got::Uploaded(r));
            ctx.request_repaint();
        });
    }

    /// The tags changed: the server is told after a short pause, one PUT for a whole drag.
    pub fn tags_waiting(&self) -> bool {
        self.tags_due.is_some()
    }

    pub fn save_tags_soon(&mut self, work: &str, rename: Option<(String, String)>) {
        let keep = self.tags_due.take().and_then(|(_, _, r)| r);
        self.tags_due = Some((Instant::now(), work.to_string(), rename.or(keep)));
    }

    /// What changed in `tag`, for its texts on the work's other pages: later changes over earlier ones.
    pub fn follow_later(&mut self, tag: &str, style: Value) {
        if style.as_object().is_none_or(serde_json::Map::is_empty) {
            return;
        }
        match self.tags_follow.iter_mut().find(|(t, _)| t == tag) {
            Some((_, have)) => {
                if let (Some(h), Some(s)) = (have.as_object_mut(), style.as_object()) {
                    h.extend(s.clone());
                }
            }
            None => self.tags_follow.push((tag.to_string(), style)),
        }
    }

    /// A tag's new name: what waits for its other pages goes by that name.
    pub fn follow_renamed(&mut self, from: &str, to: &str) {
        for (t, _) in self.tags_follow.iter_mut().filter(|(t, _)| t == from) {
            *t = to.to_string();
        }
    }

    /// A step of the tags: what was undone and not done again is gone, as Capishot's redo is.
    pub fn tag_step(&mut self, step: TagStep) {
        self.tag_steps.retain(|s| s.done);
        self.tag_steps.push(step);
    }

    /// The tags' PUT, when its pause is over (`except`: the open page's `chapter/page`, `except_lang` its language: those texts
    /// already followed).
    pub fn flush_tags(&mut self, client: &Client, ctx: &egui::Context, tags: &[Tag], except: &str, except_lang: &str) {
        let Some((at, work, rename)) = &self.tags_due else { return };
        if at.elapsed().as_millis() < TAGS_AFTER_MS {
            ctx.request_repaint_after(std::time::Duration::from_millis(60));
            return;
        }
        let (c, tx, ctx2, work, rename, list, except, except_lang) =
            (client.clone(), self.tx.clone(), ctx.clone(), work.clone(), rename.clone(), tags.to_vec(), except.to_string(), except_lang.to_string());
        let renamed = rename.is_some();
        let follow = std::mem::take(&mut self.tags_follow);
        self.tags_due = None;
        platform::spawn(async move {
            let r = c.put_tags(&work, &list, rename, follow, &except, &except_lang).await.map_err(|e| e.to_string());
            let _ = tx.send(Got::TagsSaved(r, renamed));
            ctx2.request_repaint();
        });
    }

    /// The key that makes the changes of this press one step of Ctrl+Z.
    pub(crate) fn step_key(&self, what: &str, layer: u64) -> String {
        format!("panel-{what}-{layer}-{}", self.serial)
    }
}

/// What the panel takes from what arrived off the frame, for the editor.
pub enum Got2 {
    Families(HashMap<String, String>),
    FontBytes(String, Vec<u8>),
}

async fn upload_call(c: &Client, name: &str, bytes: &[u8], to_scan: bool) -> crate::api::Res<String> {
    let call = if to_scan { crate::config::upload_scan_font(name, bytes.to_vec()) } else { crate::config::upload_font("", name, bytes.to_vec()) };
    let v = c.call(&call).await?;
    Ok(v["file"].as_str().unwrap_or_default().to_string())
}

async fn upload(c: &Client, name: &str, bytes: Vec<u8>) -> Result<Uploaded, String> {
    let file = upload_call(c, name, &bytes, false).await.map_err(|e| e.to_string())?;
    let names = crate::pcfonts::faces_of(name, &bytes).into_iter().next();
    let shown = names.as_ref().map_or_else(|| crate::config::font_name(&file).to_string(), crate::pcfonts::PcFont::name);
    Ok(Uploaded { file, names: names.map(|f| (f.family, f.face)), shown, bytes, from_pc: false })
}

/// A font of this PC, up to the library, unless someone has just put it there. The file is read here, off the frame.
async fn upload_pc(c: &Client, font: &crate::pcfonts::PcFont, to_scan: bool) -> Result<Uploaded, String> {
    use crate::pcfonts;
    let bytes = std::fs::read(&font.path).map_err(|_| "no se pudo leer el archivo en esta PC".to_string())?;
    let (name, bytes) = pcfonts::upload_form(font, bytes).ok_or("el archivo no se pudo leer como fuente")?;
    if bytes.len() > pcfonts::MOST_BYTES {
        return Err("pesa más de 25 MB".into());
    }
    let done =
        |file: String, bytes: Vec<u8>| Uploaded { file, names: Some((font.family.clone(), font.face.clone())), shown: font.name(), bytes, from_pc: true };
    let there = crate::fonts::manifest_text(c).await.map_err(|e| e.to_string())?;
    if let Some(file) = pcfonts::manifest_file(&there, &font.family, &font.face) {
        return Ok(done(file, bytes));
    }
    let file = match upload_call(c, &name, &bytes, to_scan).await {
        Ok(f) => f,
        // (the name is another font's: this one is another file)
        Err(e) if e.status == 409 => upload_call(c, &pcfonts::other_name(&name, &bytes), &bytes, to_scan).await.map_err(|e| e.to_string())?,
        Err(e) => return Err(e.to_string()),
    };
    // (two people at once: the manifest keeps the first, and that file is the font)
    let now = crate::fonts::manifest_text(c).await.ok();
    Ok(done(now.and_then(|m| pcfonts::manifest_file(&m, &font.family, &font.face)).unwrap_or(file), bytes))
}

impl Editor {
    pub(crate) fn page_doc(&self) -> Option<DocumentId> {
        self.open.as_ref().map(|o| o.page)
    }

    /// The page document's active layer.
    fn active_layer(&self) -> Option<u64> {
        let page = self.page_doc()?;
        let st = self.cap.host.session().documents().iter().find(|st| DocumentId::from(st.doc.id) == page)?;
        st.active_layer.map(|l| l.0)
    }

    /// The text of language `lang` selected on the page (Capishot's active layer: selected on the canvas or on the list).
    pub fn active_text(&self, lang: &str) -> Option<u64> {
        let id = self.active_layer()?;
        let pre = format!("lang_{lang}/");
        self.open.as_ref()?.texts.get(&id).filter(|s| s.path.starts_with(&pre)).map(|_| id)
    }

    /// The text being edited with the type tool on the page document: (its layer, the part selected, if any).
    fn edited_text(&self) -> Option<(u64, Option<[usize; 2]>)> {
        let page = self.page_doc()?;
        let e = self.cap.view.app().ui.text_edit.as_ref().filter(|e| e.document.is_none_or(|d| d == page.0))?;
        Some((e.layer, (e.caret != e.anchor).then(|| [e.caret.min(e.anchor), e.caret.max(e.anchor)])))
    }

    /// What the inspector acts on: the text, and its selected part (None: all of it).
    pub fn target_text(&self, lang: &str) -> Option<(u64, Option<[usize; 2]>)> {
        self.edited_text().or_else(|| self.active_text(lang).map(|id| (id, None)))
    }

    /// The texts of `lang` selected (Capishot's selection: on the canvas or on the list), the active one first.
    pub fn selected_texts(&self, lang: &str) -> Vec<u64> {
        let Some(page) = self.page_doc() else { return vec![] };
        let Some(st) = self.cap.host.session().documents().iter().find(|st| DocumentId::from(st.doc.id) == page) else { return vec![] };
        let Some(o) = self.open.as_ref() else { return vec![] };
        let pre = format!("lang_{lang}/");
        let mut ids: Vec<u64> = st.selected_layers().into_iter().map(|l| l.0).filter(|id| o.texts.get(id).is_some_and(|s| s.path.starts_with(&pre))).collect();
        if let Some(a) = self.active_text(lang) {
            ids.retain(|id| *id != a);
            ids.insert(0, a);
        }
        ids
    }

    /// What the inspector is on.
    pub fn target(&self, lang: &str) -> Target {
        if let Some((id, range)) = self.edited_text() {
            return match range {
                Some(r) => Target::Words(id, r),
                None => Target::Texts(vec![id]),
            };
        }
        let ids = self.selected_texts(lang);
        if ids.is_empty() { Target::Next } else { Target::Texts(ids) }
    }

    fn snap(&self, id: u64) -> Option<&Snap> {
        self.open.as_ref()?.texts.get(&id)
    }

    /// The look the inspector shows: the target's at its selected part or its longest part, or the next text's.
    pub fn text_look(&self, lang: &str) -> Look {
        if let Some((id, range)) = self.target_text(lang)
            && let Some(s) = self.snap(id)
        {
            return Look {
                gradient: s.gradient.clone(),
                shadow: s.shadow.clone(),
                ..Look::of(&s.runs, &s.paras, s.stroke.as_ref(), range.map_or_else(|| textstyle::main_at(&s.runs), |r| r[0]))
            };
        }
        self.next_look(None)
    }

    /// The look of the next new text: what the panel set over the lit chip's. `at`: placed there, an automatic size takes the
    /// nearest text's (asked with no place, size 0 says it's automatic).
    pub fn next_look(&self, at: Option<[f64; 2]>) -> Look {
        let Some(o) = self.open.as_ref() else { return Look::default() };
        let mut look = match (&self.panel.next, &self.new_text_tag) {
            (Some(l), _) => l.clone(),
            (None, Some(t)) => Look::of_tag(t, &o.families, 0.0),
            (None, None) => Look { size: 0.0, ..Look::default() },
        };
        if let Some(at) = at.filter(|_| look.size <= 0.0) {
            let lang = self.panel.lang.as_deref().map_or_else(|| o.view.clone(), str::to_string);
            let pre = format!("lang_{lang}/");
            let mine: Vec<(u64, &[f64; 4])> = o.texts.iter().filter(|(_, s)| s.path.starts_with(&pre)).map(|(id, s)| (*id, &s.bounds)).collect();
            let near = textstyle::nearest(mine, at).or_else(|| textstyle::nearest(o.texts.iter().map(|(id, s)| (*id, &s.bounds)), at));
            look.size = near.and_then(|id| o.texts.get(&id)).map_or(24.0, |s| s.size as f32);
        }
        look
    }

    /// Where Capishot's history of the page is: its steps done.
    pub fn history_pos(&self) -> usize {
        let Some(page) = self.page_doc() else { return 0 };
        let Some(st) = self.cap.host.session().documents().iter().find(|st| DocumentId::from(st.doc.id) == page) else { return 0 };
        st.history.entries().len()
    }

    /// Something undone waits for its Ctrl+Y.
    pub fn has_undone(&self) -> bool {
        let Some(page) = self.page_doc() else { return false };
        self.cap.host.session().documents().iter().find(|st| DocumentId::from(st.doc.id) == page).is_some_and(|st| st.history.can_redo())
    }

    /// The page's resolution: a size in pt is pixels at this.
    pub fn page_dpi(&self) -> f32 {
        let Some(page) = self.page_doc() else { return 72.0 };
        self.cap.host.session().documents().iter().find(|st| DocumentId::from(st.doc.id) == page).map_or(72.0, |st| st.doc.resolution_dpi)
    }

    /// `old` to `new` on `ids`, inside a step already open.
    pub fn look_on(&mut self, ids: &[u64], range: Option<[usize; 2]>, old: &Look, new: &Look, what: &str) -> Result<(), String> {
        let (keys, fx) = (old.keys_to(new), old.fx_to(new));
        for id in ids {
            self.style_text(*id, range, &keys, what)?;
            if !fx.is_empty() && range.is_none() {
                self.text_effects(*id, &fx)?;
            }
        }
        Ok(())
    }

    /// A preview just undone stays out of Ctrl+Y.
    pub fn forget_undone(&mut self) {
        let Some(page) = self.page_doc() else { return };
        if let Some(st) = self.cap.host.session_mut().active_mut().filter(|st| DocumentId::from(st.doc.id) == page) {
            st.history.clear_redo();
        }
    }

    /// The id of the history's state now.
    pub fn history_state(&self) -> u64 {
        let Some(page) = self.page_doc() else { return 0 };
        let Some(st) = self.cap.host.session().documents().iter().find(|st| DocumentId::from(st.doc.id) == page) else { return 0 };
        st.history.row_id(st.history.entries().len().saturating_sub(1)).unwrap_or(0)
    }

    /// Whether state `id` is behind or at where the history is (false: undone, in its redo), None: gone from it.
    pub fn history_has(&self, id: u64) -> Option<bool> {
        let page = self.page_doc()?;
        let st = self.cap.host.session().documents().iter().find(|st| DocumentId::from(st.doc.id) == page)?;
        let row = st.history.row_of(id)?;
        Some(row < st.history.entries().len())
    }

    /// What comes until `end_step` is one Ctrl+Z.
    pub fn begin_step(&mut self) {
        let page = self.page_doc();
        if let Err(e) = self.cap.host.begin_group(page) {
            log::warn!("a step: {e}");
        }
    }

    pub fn end_step(&mut self) {
        if self.cap.host.in_group()
            && let Err(e) = self.cap.host.end_group(true)
        {
            log::warn!("a step: {e}");
        }
    }

    /// The step closed, and one there is even if nothing in the document changed (`was`: the history's place before it; a
    /// step of the tags needs its place in the history).
    pub fn end_step_kept(&mut self, was: usize) {
        self.end_step();
        if was == usize::MAX || self.history_pos() > was {
            return;
        }
        let Some(page) = self.page_doc() else { return };
        let tree = self.cap.host.inspect(page, Default::default()).map(|i| i["layers"].clone()).unwrap_or_default();
        let Some(g) = tree.as_array().and_then(|l| l.iter().find(|l| l["kind"] == "Group")).cloned() else { return };
        let (id, name) = (g["id"].clone(), g["name"].as_str().unwrap_or_default().to_string());
        // (its name there and back: a step with nothing in it)
        let r = self.cap.host.group(Some(page), |h| {
            h.execute_with("layer.setProps", json!({"layer": id, "name": format!("{name} ")}), ExecOptions::on(page))?;
            h.execute_with("layer.setProps", json!({"layer": id, "name": name}), ExecOptions::on(page))
        });
        if let Err(e) = r {
            log::warn!("a step of the tags: {e}");
        }
    }

    /// A text restyled by a plan (textstyle.rs).
    pub fn run_restyle(&mut self, id: u64, plan: &textstyle::Restyle) -> Result<(), String> {
        let Some(page) = self.page_doc() else { return Ok(()) };
        for (range, keys) in &plan.parts {
            self.cap.host.execute_with("type.setStyle", textstyle::part_params(&json!(id), *range, keys), ExecOptions::on(page)).map_err(|e| e.to_string())?;
        }
        if !plan.fx.is_empty() {
            self.text_effects(id, &plan.fx)?;
        }
        Ok(())
    }

    /// A tag's change on a text: what still follows the tag.
    pub fn follow_change(&mut self, id: u64, change: &Value) -> Result<(), String> {
        let Some(s) = self.snap(id).cloned() else { return Ok(()) };
        let plan = textstyle::follow_text(s.as_text(), change);
        self.run_restyle(id, &plan)
    }

    /// The group a new text belongs in: the language on screen, else the step's, else the page's first.
    pub(crate) fn new_text_group(&self) -> String {
        let Some(o) = self.open.as_ref() else { return String::new() };
        if o.view != "raw" && o.view != "up" && o.view != "clean" && !o.view.is_empty() {
            return format!("lang_{}", o.view);
        }
        if let Some(l) = &self.panel.lang {
            return format!("lang_{l}");
        }
        let tree = self.cap.host.inspect(o.page, Default::default()).map(|i| i["layers"].clone()).unwrap_or_default();
        tree.as_array().into_iter().flatten().filter_map(|l| l["name"].as_str()).find(|n| n.starts_with("lang_")).unwrap_or("lang_es").to_string()
    }

    /// A new text just made: what Capishot's options can't say of its look.
    pub(crate) fn dress_new_text(&mut self, layer: u64, session: &str) {
        let Some(page) = self.page_doc() else { return };
        if let Some(fx) = self.placing.take().filter(|f| !f.is_empty()) {
            for (cmd, mut q) in fx.steps(&json!(layer), &Value::Null) {
                q["coalesce"] = json!(session);
                if let Err(e) = self.cap.host.execute_with(cmd, q, ExecOptions::on(page)) {
                    log::warn!("the new text's outline, fill, shadow, glow, opacity or orientation: {e}");
                }
            }
        }
    }

    /// The press is over: the foreground lent to the new text goes back to what it was.
    pub(crate) fn give_back_foreground(&mut self, ctx: &egui::Context) {
        if self.fg_back.is_some() && !ctx.input(|i| i.pointer.any_down()) {
            if let Some(c) = self.fg_back.take() {
                self.set_color("foreground", c);
            }
            self.placing = None;
        }
    }

    /// The page just built: what was selected stays if it's the same page, else nothing is.
    pub(crate) fn after_open(&mut self) {
        // (new documents, a new history: what a step of the tags was tied to is gone, and it stays done)
        self.panel.tag_steps.clear();
        self.panel.replica_steps.clear();
        let Some(o) = self.open.as_ref() else { return };
        let (page, key) = (o.page, o.key.clone());
        let again =
            self.panel.kept.as_ref().filter(|(k, _)| *k == key).and_then(|(_, path)| o.texts.iter().find(|(_, s)| s.path == *path).map(|(id, _)| json!(*id)));
        if self.panel.kept.as_ref().is_some_and(|(k, _)| *k != key) {
            self.panel.next = None;
            self.panel.page_changed();
        }
        let target = again.or_else(|| {
            let tree = self.cap.host.inspect(page, Default::default()).ok()?;
            tree["layers"].as_array()?.iter().find(|l| l["name"].as_str().is_some_and(|n| n.starts_with("lang_"))).map(|l| l["id"].clone())
        });
        if let Some(t) = target
            && let Err(e) = self.cap.host.execute_with("layer.select", json!({"layer": t}), ExecOptions::silent(page))
        {
            log::warn!("the page's selection: {e}");
        }
    }

    /// A text more in the selection.
    pub fn add_to_selection(&mut self, id: u64) {
        let Some(page) = self.page_doc() else { return };
        if let Err(e) = self.cap.host.execute_with("layer.select", json!({"layer": id, "mode": "add"}), ExecOptions::silent(page)) {
            log::warn!("selecting a text: {e}");
        }
    }

    /// The type tool writing in a text, on this page only: the guion's entry stays as it is, and says so.
    pub fn write_in_text(&mut self, id: u64, lang: &str, ctx: &egui::Context) -> Result<(), String> {
        self.set_text_tool(Some(crate::editor::TextTool::Type), lang)?;
        self.select_text(id);
        // (Capishot's session is the view's only while it draws: lent)
        let (h, v) = (&mut self.cap.host, &mut self.cap.view);
        std::mem::swap(h.session_mut(), &mut v.app_mut().session);
        let r = photocraft_ui_egui::menus::invoke(v.app_mut(), ctx, "type.editText", json!({}));
        std::mem::swap(h.session_mut(), &mut v.app_mut().session);
        r.map(|_| ()).map_err(|e| e.to_string())
    }

    /// Selects a text, on any tool.
    pub fn select_text(&mut self, id: u64) {
        let Some(page) = self.page_doc() else { return };
        if let Err(e) = self.cap.host.execute_with("layer.select", json!({"layer": id}), ExecOptions::silent(page)) {
            log::warn!("selecting a text: {e}");
        }
    }

    /// Selects the text at address `path` (a guion entry's layer). -> it's on the page.
    pub fn select_path(&mut self, path: &str) -> bool {
        let Some(id) = self.open.as_ref().and_then(|o| o.texts.iter().find(|(_, s)| s.path == path).map(|(id, _)| *id)) else { return false };
        self.select_text(id);
        true
    }

    /// Selects the first layer of group `group` whose name `f` takes (Revisión: an item's clean). -> it's on the page.
    pub fn select_in_group(&mut self, group: &str, f: impl Fn(&str) -> bool) -> bool {
        let Some(page) = self.page_doc() else { return false };
        let tree = self.cap.host.inspect(page, Default::default()).map(|i| i["layers"].clone()).unwrap_or_default();
        let Some(id) = crate::liveops::find(&tree, group).and_then(|g| g["children"].as_array().and_then(|c| c.iter().find(|l| f(l["name"].as_str().unwrap_or(""))).map(|l| l["id"].clone())))
        else {
            return false;
        };
        if let Err(e) = self.cap.host.execute_with("layer.select", json!({"layer": id}), ExecOptions::silent(page)) {
            log::warn!("selecting a layer: {e}");
            return false;
        }
        true
    }

    /// Nothing selected: the language's group is the active layer.
    pub fn deselect_text(&mut self, lang: &str) {
        let Some(page) = self.page_doc() else { return };
        let tree = self.cap.host.inspect(page, Default::default()).map(|i| i["layers"].clone()).unwrap_or_default();
        if let Some(g) = crate::liveops::find(&tree, &format!("lang_{lang}"))
            && let Err(e) = self.cap.host.execute_with("layer.select", json!({"layer": g["id"]}), ExecOptions::silent(page))
        {
            log::warn!("letting go of a text: {e}");
        }
    }

    /// A click with the hand at `at` (the shown document's px), on the Textos step.
    pub(crate) fn hand_click(&mut self, at: [f64; 2]) {
        if self.cap.host.tool() == "hand" {
            self.pick_at(at);
        }
    }

    /// The text at `at` selected (on nothing: none): a click on a pane on the Textos step, not while an entry waits for
    /// its balloon or the type tool writes.
    pub fn pick_at(&mut self, at: [f64; 2]) {
        let Some(lang) = self.panel.lang.clone() else { return };
        if self.full() || self.paste.is_some() || self.link_arm.is_some() || self.placed_entry.is_some() || self.clean_tool.is_some() || self.typing() {
            return;
        }
        let Some(o) = self.open.as_ref() else { return };
        // (on the raw's pane: the same place of the page)
        let k = match (self.shown_size(), self.page_size_of()) {
            (Some(s), Some(p)) if s[0] > 0.0 => p[0] as f64 / s[0] as f64,
            _ => 1.0,
        };
        let at = [at[0] * k, at[1] * k];
        let pre = format!("lang_{lang}/");
        let hit = textstyle::under(o.texts.iter().filter(|(_, s)| s.path.starts_with(&pre)).map(|(id, s)| (*id, &s.bounds)), at);
        match hit {
            Some(id) => self.select_text(id),
            None => self.deselect_text(&lang),
        }
    }

    /// Enlazar's click at `at`: on a text of the language, that text goes to the waiting entry; on nothing it keeps waiting.
    pub fn link_click(&mut self, at: [f64; 2]) {
        let (Some(k), Some(lang), Some(o)) = (self.link_arm, self.panel.lang.clone(), self.open.as_ref()) else { return };
        let scale = match (self.shown_size(), self.page_size_of()) {
            (Some(s), Some(p)) if s[0] > 0.0 => p[0] as f64 / s[0] as f64,
            _ => 1.0,
        };
        let pre = format!("lang_{lang}/");
        let hit = textstyle::under(o.texts.iter().filter(|(_, s)| s.path.starts_with(&pre)).map(|(id, s)| (*id, &s.bounds)), [at[0] * scale, at[1] * scale]);
        match hit.and_then(|id| o.texts.get(&id)).map(|s| s.path.clone()) {
            Some(path) => {
                self.link_arm = None;
                self.link_picked = Some((k, path));
            }
            None => self.told.push((false, "Ahí no hay un texto. Haz clic en uno, o Esc para cancelar".into())),
        }
    }

    /// The text at `layer`: where it sits on the page.
    pub fn text_bounds(&self, layer: &str) -> Option<[f64; 4]> {
        self.open.as_ref()?.texts.values().find(|s| s.path == layer).map(|s| s.bounds)
    }

    /// The page's texts of `lang`, as "group/name", in the Textos list's order.
    pub fn text_layers(&self, lang: &str) -> Vec<String> {
        self.text_rows(lang, lang).into_iter().map(|r| format!("lang_{lang}/{}", r.name)).collect()
    }

    pub(crate) fn page_size_of(&self) -> Option<[u32; 2]> {
        let o = self.open.as_ref()?;
        self.cap.host.documents().into_iter().find(|d| d.id == o.page).map(|d| [d.width, d.height])
    }

    /// `keys` (`type.setStyle`'s) on the text, on its part when given; the changes of one press are one Ctrl+Z.
    pub fn style_text(&mut self, id: u64, range: Option<[usize; 2]>, keys: &Value, what: &str) -> Result<(), String> {
        let Some(page) = self.page_doc() else { return Ok(()) };
        let mut q = keys.clone();
        if q.as_object().is_none_or(serde_json::Map::is_empty) {
            return Ok(());
        }
        q["layer"] = json!(id);
        // (the type tool's own step while it's typing: its Ctrl+Z goes back through its session)
        q["coalesce"] = json!(self.panel.step_key(what, id));
        if let Some(r) = range {
            q["range"] = json!(r);
        }
        self.touch_hyphens(id, &mut q);
        self.panel.held = true;
        self.cap.host.execute_with("type.setStyle", q, ExecOptions::on(page)).map(|_| ()).map_err(|e| e.to_string())
    }

    /// A text touched: in a shape, its long words break with the hyphen of its language from now (a page's old texts stay
    /// as they are until then, a line that changes alone would surprise).
    fn touch_hyphens(&self, id: u64, q: &mut Value) {
        let Some(s) = self.snap(id) else { return };
        if s.form() == TextForm::Point || s.paras.iter().all(|p| p.keys.get("hyphenate") == Some(&json!(true))) {
            return;
        }
        wrap_hyphens(q, lang_of(&s.path), s.form() != TextForm::Box);
    }

    /// The text's outline, gradient or shadow changed, its other effects kept, one Ctrl+Z.
    pub fn text_effects(&mut self, id: u64, fx: &textstyle::FxChange) -> Result<(), String> {
        let Some(page) = self.page_doc() else { return Ok(()) };
        let tree = self.cap.host.inspect(page, capishot_host::InspectOptions { text_style: true }).map(|i| i["layers"].clone()).unwrap_or_default();
        let Some(layer) = find_id(&tree, id) else { return Ok(()) };
        let coalesce = self.panel.step_key("effects", id);
        self.panel.held = true;
        for (cmd, mut q) in fx.steps(&json!(id), layer) {
            q["coalesce"] = json!(coalesce);
            self.cap.host.execute_with(cmd, q, ExecOptions::on(page)).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// A text just turned vertical or back: its paragraph box as tall as it was wide and as wide as it was tall, round the
    /// same middle (a point text or one in a shape keeps its form).
    pub fn box_turned(&mut self, id: u64) -> Result<(), String> {
        let Some(page) = self.page_doc() else { return Ok(()) };
        let Some(s) = self.snap(id).cloned() else { return Ok(()) };
        let (Some([x, y, w, h]), None) = (s.shape, &s.area) else { return Ok(()) };
        let [cx, cy] = [x + w / 2.0, y + h / 2.0];
        let [ox, oy] = s.at(cx - h / 2.0, cy - w / 2.0);
        let q = json!({"layer": id, "box": [ox.round(), oy.round(), h.max(1.0).round(), w.max(1.0).round()]});
        self.cap.host.execute_with("type.edit", q, ExecOptions::on(page)).map(|_| ()).map_err(|e| e.to_string())
    }

    /// The arrows: the texts moved by (dx, dy) together; the presses of one burst are one Ctrl+Z.
    pub fn nudge_texts(&mut self, ids: &[u64], dx: i32, dy: i32) -> Result<(), String> {
        let (Some(page), Some(first)) = (self.page_doc(), ids.first()) else { return Ok(()) };
        if self.panel.nudged.is_none_or(|t| t.elapsed().as_millis() > NUDGE_BURST_MS) {
            self.panel.nudge_serial += 1;
            crate::telemetry::record(crate::telemetry::Ev::new("text_tool").s("tool", "nudge"));
        }
        self.panel.nudged = Some(Instant::now());
        let key = format!("panel-nudge-{first}-{}", self.panel.nudge_serial);
        for id in ids {
            let q = json!({"layer": id, "move": [dx, dy], "coalesce": key});
            self.cap.host.execute_with("type.edit", q, ExecOptions::on(page)).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// Where the text's lines wrap.
    pub fn text_form(&self, id: u64) -> Option<TextForm> {
        self.snap(id).map(Snap::form)
    }

    /// The text goes to `want`: its words where they are as far as it can, its line breaks with them; one Ctrl+Z.
    pub fn shape_text(&mut self, id: u64, want: TextForm) -> Result<(), String> {
        let Some(page) = self.page_doc() else { return Ok(()) };
        let Some(s) = self.snap(id).cloned() else { return Ok(()) };
        let lang = lang_of(&s.path).to_string();
        let x = |h: &mut capishot_host::Host, cmd: &str, q: Value| h.execute_with(cmd, q, ExecOptions::on(page));
        let center = |b: &[f64]| [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0];
        let bounds = |v: &Value| -> Vec<f64> { v["bounds"].as_array().map_or(vec![], |b| b.iter().filter_map(Value::as_f64).collect()) };
        self.panel.shape_n += 1;
        let m = s.transform;
        let form = s.form();
        let r = self.cap.host.group(Some(page), |h| {
            let info = x(h, "type.info", json!({"layer": id}))?;
            let b = bounds(&info);
            let [x0, y0, x1, y1] = b[..] else { return Ok(()) };
            // (around its letters, in its own space: a turned text's box turns with it)
            let to = crate::textshape::to_text(m);
            let tb = {
                let mut t = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
                for p in [[x0, y0], [x1, y0], [x1, y1], [x0, y1]] {
                    let q = to.as_ref().map_or(p, |f| f(p));
                    t = [t[0].min(q[0]), t[1].min(q[1]), t[2].max(q[0]), t[3].max(q[1])];
                }
                t
            };
            match want {
                TextForm::Point => {
                    // (what it showed: the wrap's breaks real ones)
                    let text = info["text"].as_str().unwrap_or_default();
                    let lines: Vec<(usize, usize)> =
                        info["lines"].as_array().into_iter().flatten().map(|l| (l["start"].as_u64().unwrap_or(0) as usize, l["end"].as_u64().unwrap_or(0) as usize)).collect();
                    let hyphen = s.paras.iter().any(|p| p.keys.get("hyphenate") == Some(&json!(true)));
                    for (at, end, cut) in crate::textshape::soft_breaks(text, &lines, hyphen) {
                        x(h, "type.edit", json!({"layer": id, "replace": {"start": at, "end": end, "text": if cut { "-\n" } else { "\n" }}}))?;
                    }
                    x(h, "type.setStyle", json!({"layer": id, "hyphenate": false}))?;
                    let align = s.paras.first().and_then(|p| p.keys.get("align")).and_then(Value::as_str).unwrap_or("center");
                    let ax = match align {
                        "right" => tb[2],
                        "left" => tb[0],
                        _ => (tb[0] + tb[2]) / 2.0,
                    };
                    let [px, py] = crate::textshape::to_doc(m, [ax, tb[1]]);
                    x(h, "type.edit", json!({"layer": id, "point": [px, py]}))?;
                }
                TextForm::Box => {
                    let (mx, my) = ((tb[2] - tb[0]) * 0.03, (tb[3] - tb[1]) * 0.03);
                    let [ox, oy] = crate::textshape::to_doc(m, [tb[0] - mx, tb[1] - my]);
                    x(h, "type.edit", json!({"layer": id, "box": [ox.round(), oy.round(), (tb[2] - tb[0] + 2.0 * mx).max(1.0).round(), (tb[3] - tb[1] + 2.0 * my).max(1.0).round()]}))?;
                    let mut q = json!({"layer": id});
                    wrap_hyphens(&mut q, &lang, false);
                    x(h, "type.setStyle", q)?;
                }
                TextForm::Ellipse | TextForm::Free => {
                    let mut q = json!({"layer": id});
                    wrap_hyphens(&mut q, &lang, true);
                    x(h, "type.setStyle", q)?;
                    let start = if let (TextForm::Free, TextForm::Ellipse, Some(k)) = (want, form, s.area.as_ref()) {
                        // (an ellipse's own shape, with points of its own to drag)
                        Some(crate::textshape::split_all(k))
                    } else if let (TextForm::Free, Some([bx, by, bw, bh])) = (want, s.shape) {
                        // (Libre from the box it has)
                        Some(crate::textshape::box_knots([bx, by, bx + bw, by + bh]).iter().map(|k| k.map(|p| crate::textshape::to_doc(m, p))).collect())
                    } else {
                        None
                    };
                    // (what doesn't fit in a shape is hidden: as big as it takes for every letter)
                    for grow in [1.0, 1.1, 1.25, 1.42, 1.6, 1.8, 2.1, 2.5, 3.0] {
                        let knots: Vec<crate::textshape::Knot> = match (&start, want) {
                            (Some(k), _) if grow == 1.0 => k.clone(),
                            (None, TextForm::Ellipse) if grow == 1.0 => continue,
                            (_, want) => {
                                let (cx, cy) = ((tb[0] + tb[2]) / 2.0, (tb[1] + tb[3]) / 2.0);
                                let (rx, ry) = ((tb[2] - tb[0]) / 2.0 * grow, (tb[3] - tb[1]) / 2.0 * grow);
                                let e = [cx - rx, cy - ry, cx + rx, cy + ry];
                                let k = if want == TextForm::Ellipse { crate::textshape::ellipse_knots(e) } else { crate::textshape::box_knots(e) };
                                k.iter().map(|k| k.map(|p| crate::textshape::to_doc(m, p))).collect()
                            }
                        };
                        x(h, "type.edit", in_area(&json!(id), &crate::textshape::knots_json(&knots)))?;
                        let info = x(h, "type.info", json!({"layer": id}))?;
                        let chars = info["text"].as_str().map_or(0, |t| t.chars().count()) as u64;
                        if info["lines"].as_array().into_iter().flatten().filter_map(|l| l["end"].as_u64()).max().unwrap_or(0) >= chars {
                            break;
                        }
                    }
                }
            }
            // (its words where they were)
            let after = bounds(&x(h, "type.info", json!({"layer": id}))?);
            if after.len() == 4 && want != TextForm::Ellipse && want != TextForm::Free {
                let (a, c) = (center(&b), center(&after));
                let d = [a[0] - c[0], a[1] - c[1]];
                if d[0].abs() >= 1.0 || d[1].abs() >= 1.0 {
                    x(h, "type.edit", json!({"layer": id, "move": d}))?;
                }
            }
            Ok(())
        });
        r.map_err(|e| e.to_string())
    }

    /// The texts deleted, one Ctrl+Z brings them all back.
    pub fn delete_texts(&mut self, ids: &[u64], lang: &str) -> Result<(), String> {
        let Some(page) = self.page_doc() else { return Ok(()) };
        self.cap
            .host
            .group(Some(page), |h| {
                for id in ids {
                    h.execute("layer.delete", json!({"layer": id}))?;
                }
                Ok(())
            })
            .map_err(|e| e.to_string())?;
        // (no neighbour takes its place: a second Delete must not take another text)
        self.deselect_text(lang);
        Ok(())
    }

    /// Perspectiva asked on a text: selected, with the move tool in hand. The box opens on a later frame, when the canvas
    /// has taken the tool (a box opened under another tool ends itself).
    pub fn ask_perspective(&mut self, id: u64, lang: &str) {
        self.select_text(id);
        if let Err(e) = self.set_text_tool(Some(crate::editor::TextTool::Select), lang) {
            self.told.push((true, e));
            return;
        }
        self.panel.persp_wait = Some(id);
    }

    /// The corners of Perspectiva's box go in pairs (Capishot's Perspective) or each on its own (its Distort): the session's
    /// choice, kept while the box is open.
    pub fn keep_perspective_mode(&mut self) {
        use photocraft_ui_egui::state::TransformMode as M;
        let want = if self.panel.persp_free { M::Distort } else { M::Perspective };
        if let Some(t) = self.cap.view.app_mut().ui.transform.as_mut()
            && t.mode != want
            && matches!(t.mode, M::Distort | M::Perspective)
        {
            t.mode = want;
        }
    }

    /// The box's corners on the page.
    pub fn perspective_quad(&self) -> Option<[[f64; 2]; 4]> {
        self.cap.view.app().ui.transform.as_ref().map(|t| t.quad)
    }

    /// Capishot's transform box on the selected text, in its perspective mode: Enter (or Aplicar) applies, Esc cancels.
    pub fn start_perspective(&mut self, ctx: &egui::Context) {
        // (Capishot's session is the view's only while it draws: lent)
        let (h, v) = (&mut self.cap.host, &mut self.cap.view);
        std::mem::swap(h.session_mut(), &mut v.app_mut().session);
        let r = photocraft_ui_egui::menus::invoke(v.app_mut(), ctx, "edit.transform.perspective", json!({}));
        std::mem::swap(h.session_mut(), &mut v.app_mut().session);
        if let Err(e) = r {
            self.told.push((true, format!("No se pudo abrir la perspectiva: {e}")));
        }
    }

    /// The canvas shows `lang` with the move tool in hand.
    pub fn perspective_ready(&self, lang: &str) -> bool {
        self.open.as_ref().is_some_and(|o| o.view == lang) && matches!(self.cap.view.app().ui.tool, photocraft_ui_egui::state::Tool::Move)
    }

    pub fn perspective_open(&self) -> bool {
        self.cap.view.app().ui.transform.is_some()
    }

    /// The transform box closed: Enter applies it, Escape drops it.
    pub fn end_perspective(&mut self, apply: bool) {
        let (h, v) = (&mut self.cap.host, &mut self.cap.view);
        std::mem::swap(h.session_mut(), &mut v.app_mut().session);
        if apply {
            photocraft_ui_egui::transform_tool::commit(v.app_mut());
        } else {
            photocraft_ui_egui::transform_tool::cancel(v.app_mut());
        }
        std::mem::swap(h.session_mut(), &mut v.app_mut().session);
    }

    /// The perspective taken off the text, one Ctrl+Z.
    pub fn flatten_text(&mut self, id: u64) -> Result<(), String> {
        let Some(page) = self.page_doc() else { return Ok(()) };
        let Some(s) = self.snap(id).cloned() else { return Ok(()) };
        let Some(q) = s.quad else { return Ok(()) };
        let on = ExecOptions::on(page);
        self.cap
            .host
            .group(Some(page), |h| {
                h.execute_with("type.edit", json!({"layer": id, "perspective": null}), on)?;
                // (a text reopened in perspective has its frame at the page's corner, its place only in its corners: it goes
                // back to where it was drawn, as the server's copy does)
                let b: Vec<f64> = h.execute_with("type.info", json!({"layer": id}), on)?["bounds"]
                    .as_array()
                    .map_or(vec![], |v| v.iter().filter_map(Value::as_f64).collect());
                let [x0, y0, w, hh] = textstyle::quad_bounds(&q);
                if let [bx0, by0, bx1, by1] = b[..]
                    && (bx1 <= x0 || bx0 >= x0 + w || by1 <= y0 || by0 >= y0 + hh)
                {
                    h.execute_with("type.edit", json!({"layer": id, "move": [x0 + w / 2.0 - (bx0 + bx1) / 2.0, y0 + hh / 2.0 - (by0 + by1) / 2.0]}), on)?;
                }
                Ok(())
            })
            .map_err(|e| e.to_string())
    }

    /// A font file of the library into the page's fonts: its texts drawn with it from now.
    pub fn add_font(&mut self, file: &str, family: &str, bytes: Vec<u8>) {
        let Some(page) = self.page_doc() else { return };
        let name = file.rsplit('/').next().unwrap_or(file).to_string();
        let f = capishot_host::fonts::FontFile::new(name, bytes).with_aliases(vec![family.to_string()]);
        match self.cap.host.add_document_fonts(page, vec![f]) {
            Ok((got, _)) => {
                crate::fonts::say_refused(&got);
                let mut names = got.into_iter().next().and_then(Result::ok).map(|r| r.families).unwrap_or_default();
                names.push(family.to_string());
                self.cap.host.refresh_fonts(&names, None, false);
            }
            Err(e) => log::warn!("{file}: {e}"),
        }
    }

    /// The manifest's families for the panel's fonts, the ones the open page knows kept.
    pub fn take_families(&mut self, f: HashMap<String, String>) {
        if let Some(o) = self.open.as_mut() {
            o.families.extend(f);
        }
    }

    /// The panel's rows in reading order: each text of `lang`, the base language's words beside it.
    pub fn text_rows(&self, lang: &str, base: &str) -> Vec<Row> {
        let Some(o) = self.open.as_ref() else { return vec![] };
        let pre = format!("lang_{lang}/");
        let base_pre = format!("lang_{base}/");
        let mut mine: Vec<(&u64, &Snap)> = o.texts.iter().filter(|(_, s)| s.path.starts_with(&pre)).collect();
        mine.sort_by_key(|(_, s)| textstyle::reading_key(s.path.rsplit('/').next().unwrap_or(""), s.bounds));
        let base_of = |name: &str| o.texts.values().find(|s| s.path.strip_prefix(&base_pre) == Some(name)).map(|s| s.text.clone());
        mine.into_iter()
            .map(|(id, s)| {
                let name = s.path.rsplit('/').next().unwrap_or("").to_string();
                let base = if base == lang { None } else { base_of(&name) };
                // (no record of it: the letters on the page against the biggest twin's)
                let twin = o
                    .texts
                    .values()
                    .filter(|t| !t.path.starts_with(&pre) && t.path.rsplit('/').next() == Some(name.as_str()) && t.size > 0.0)
                    .max_by(|a, b| a.size.total_cmp(&b.size));
                let small = twin
                    .filter(|t| s.size > 0.0 && s.size < t.size * crate::replica::SMALL)
                    .map(|t| (lang_of(&t.path).to_string(), (s.size / t.size * 100.0).round() as u32));
                Row { id: *id, text: s.text.clone(), base, name, small }
            })
            .collect()
    }
}

/// The hyphens of a wrapped text. In Caja a word is cut at the line's edge, as Photoshop does; in an Elipse or Libre, where
/// each line has its own width, only a word wider than its line: with a longer one its lines come out in pieces.
pub(crate) fn wrap_hyphens(q: &mut Value, lang: &str, shaped: bool) {
    q["hyphenate"] = json!(true);
    q["language"] = json!(lang);
    q["hyphenateMinWord"] = if shaped { json!(WHOLE_WORDS) } else { Value::Null };
}

/// `hyphenateMinWord` no word reaches: what's still cut is what can't fit on a line.
const WHOLE_WORDS: u8 = 99;

/// A text set up in a shape (a box or a contour dragged, a text placed or typed in a box): its long words break with the hyphen
/// of its language; a word wider than its room, too. Capishot lays that out, the text keeps its words. A point text has no
/// line to fit: nothing. In the caller's step.
pub fn hyphenate_words(h: &mut capishot_host::Host, page: DocumentId, id: u64, lang: &str, step: Option<&str>) -> Result<(), String> {
    let frame = h.execute_with("type.frame", json!({"layer": id}), ExecOptions::on(page)).map_err(|e| e.to_string())?;
    let kind = frame["shape"]["kind"].as_str();
    if !matches!(kind, Some("box" | "inPath")) {
        return Ok(());
    }
    let mut q = json!({"layer": id});
    wrap_hyphens(&mut q, lang, kind == Some("inPath"));
    if let Some(s) = step {
        q["coalesce"] = json!(s);
    }
    h.execute_with("type.setStyle", q, ExecOptions::on(page)).map(|_| ()).map_err(|e| e.to_string())
}

/// What the tree doesn't say of a document's texts: the points of their shape.
pub(crate) fn read_paths(h: &capishot_host::Host, page: DocumentId, out: &mut HashMap<u64, Snap>) {
    use capishot_host::unstable::doc::text::TextShape;
    use capishot_host::unstable::doc::{LayerContent, LayerId};
    let Some(st) = h.session().documents().iter().find(|st| DocumentId::from(st.doc.id) == page) else { return };
    for (id, s) in out.iter_mut() {
        if let Some(LayerContent::Text(t)) = st.doc.layer(LayerId(*id)).map(|l| &l.content)
            && let TextShape::InPath { path, .. } = &t.shape
        {
            let round = |[x, y]: [f64; 2]| [(x * 100.0).round() / 100.0, (y * 100.0).round() / 100.0];
            let area = path
                .knots
                .iter()
                .map(|k| {
                    let at = |x: f64, y: f64| round(s.at(x, y));
                    crate::textshape::Knot {
                        anchor: at(k.anchor.x, k.anchor.y),
                        in_ctrl: at(k.in_ctrl.x, k.in_ctrl.y),
                        out_ctrl: at(k.out_ctrl.x, k.out_ctrl.y),
                        smooth: k.smooth,
                    }
                })
                .collect();
            s.area = Some(area);
        }
    }
}

/// A layer's language, by its group.
pub(crate) fn lang_of(path: &str) -> &str {
    path.split('/').next().unwrap_or("").trim_start_matches("lang_")
}

/// The layer with id `id` anywhere in a document.inspect tree.
fn find_id(list: &Value, id: u64) -> Option<&Value> {
    for l in list.as_array()? {
        if l["id"] == id {
            return Some(l);
        }
        if let Some(found) = find_id(&l["children"], id) {
            return Some(found);
        }
    }
    None
}

/// The list of texts as the page's data says it, while its documents get ready: same order, same words.
pub fn rows_of(d: &crate::api::PageData, lang: &str, base: &str) -> Vec<Row> {
    let group = |l: &str| d.layers.as_ref().and_then(|x| x.groups.get(&format!("lang_{l}"))).map_or(&[][..], |g| g.children.as_slice());
    let bounds = |c: &Value| {
        let b = |i: usize| c["bounds"][i].as_f64().unwrap_or(0.0);
        [b(0), b(1), b(2), b(3)]
    };
    let name = |c: &Value| c["name"].as_str().unwrap_or_default().to_string();
    let mut mine: Vec<&Value> = group(lang).iter().collect();
    mine.sort_by_key(|c| textstyle::reading_key(c["name"].as_str().unwrap_or(""), bounds(c)));
    mine.into_iter()
        .map(|c| {
            let n = name(c);
            let base = if base == lang { None } else { group(base).iter().find(|x| name(x) == n).map(|x| x["text"].as_str().unwrap_or_default().to_string()) };
            Row { id: 0, text: c["text"].as_str().unwrap_or_default().to_string(), base, name: n, small: None }
        })
        .collect()
}

/// The smallest size a text's letters are taken to so that its words fit (points).
pub const LEAST_PT: f64 = 8.0;

/// What of a text's look decides whether its words fit.
fn fit_hash(s: &Snap) -> u64 {
    crate::platform::fnv(&format!("{}|{}|{}|{:?}|{:?}|{:?}", s.text, s.font, s.size, s.shape, s.area, s.runs))
}

impl Editor {
    /// Which texts of the page hide letters, looked at again only for those that changed. `all`: the fonts changed, every one.
    pub(crate) fn refresh_cut(&mut self, all: bool) {
        let Some(o) = self.open.as_ref() else { return };
        let page = o.page;
        if self.panel.cut_doc != Some(page) {
            self.panel.cut_doc = Some(page);
            self.panel.cut.clear();
        }
        let todo: Vec<(u64, u64)> = o
            .texts
            .iter()
            .filter(|(_, s)| s.shape.is_some() || s.area.is_some())
            .map(|(id, s)| (*id, fit_hash(s)))
            .filter(|(id, h)| all || self.panel.cut.get(id).is_none_or(|(was, _)| was != h))
            .collect();
        let keep: Vec<u64> = o.texts.iter().filter(|(_, s)| s.shape.is_some() || s.area.is_some()).map(|(id, _)| *id).collect();
        self.panel.cut.retain(|id, _| keep.contains(id));
        for (id, h) in todo {
            if let Ok(info) = self.cap.host.execute_with("type.info", json!({"layer": id}), ExecOptions::on(page)) {
                self.panel.cut.insert(id, (h, crate::replica::letters_left_out(&info)));
            }
        }
    }

    /// How many letters text `id` hides.
    pub fn letters_cut(&self, id: u64) -> usize {
        self.panel.cut.get(&id).map_or(0, |(_, n)| *n)
    }

    /// The page's texts of `lang` that hide letters: (id, the corner of their room in the page, letters).
    pub fn cut_texts(&self, lang: &str) -> Vec<(u64, [f64; 2], usize)> {
        let Some(o) = self.open.as_ref() else { return vec![] };
        let pre = format!("lang_{lang}/");
        o.texts
            .iter()
            .filter(|(id, s)| s.path.starts_with(&pre) && self.letters_cut(**id) > 0)
            .map(|(id, s)| {
                let corner = match (&s.area, s.shape) {
                    (Some(k), _) if !k.is_empty() => {
                        let f = |pick: fn(f64, f64) -> f64, at: usize| k.iter().map(|x| x.anchor[at]).reduce(pick).unwrap_or(0.0);
                        [f(f64::max, 0), f(f64::max, 1)]
                    }
                    (_, Some([x, y, w, h])) => s.at(x + w, y + h),
                    _ => [s.bounds[0] + s.bounds[2], s.bounds[1] + s.bounds[3]],
                };
                (*id, corner, self.letters_cut(*id))
            })
            .collect()
    }

    /// Its letters take a size at which all its words fit: one undo step.
    /// Within a step already open: its size down from `pt` until all its words fit.
    pub fn fit_text_in_step(&mut self, id: u64, pt: f64) -> Result<(), String> {
        let Some(page) = self.page_doc() else { return Ok(()) };
        let least = if pt > 0.0 { (LEAST_PT / pt).min(1.0) } else { 0.1 };
        crate::replica::shrink_letters(&mut self.cap.host, page, id, least).map(|_| ())
    }

    pub fn fit_text_size(&mut self, id: u64) -> Result<(), String> {
        let Some(page) = self.page_doc() else { return Ok(()) };
        // (in the page's pixels: a text's frame may scale its letters)
        let size = self.snap(id).map_or(0.0, |s| s.size * s.transform[3].abs());
        let least = if size > 0.0 { (LEAST_PT / size).min(1.0) } else { 0.1 };
        let mut out = Ok(());
        self.cap
            .host
            .group(Some(page), |h| {
                out = crate::replica::shrink_letters(h, page, id, least).map(|_| ());
                Ok(())
            })
            .map_err(|e| e.to_string())?;
        out
    }

    /// Its box or its shape grown about its middle until all its words fit: one undo step.
    pub fn grow_text_room(&mut self, id: u64) -> Result<(), String> {
        let Some(page) = self.page_doc() else { return Ok(()) };
        let Some(s) = self.snap(id).cloned() else { return Ok(()) };
        let r = self.cap.host.group(Some(page), |h| {
            let x = |h: &mut capishot_host::Host, cmd: &str, q: Value| h.execute_with(cmd, q, ExecOptions::on(page));
            for grow in [1.1, 1.25, 1.42, 1.6, 1.8, 2.1, 2.5, 3.0, 4.0, 6.0, 8.0] {
                if let Some(k) = &s.area {
                    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
                    for p in k {
                        (x0, y0, x1, y1) = (x0.min(p.anchor[0]), y0.min(p.anchor[1]), x1.max(p.anchor[0]), y1.max(p.anchor[1]));
                    }
                    let c = [(x0 + x1) / 2.0, (y0 + y1) / 2.0];
                    let knots: Vec<crate::textshape::Knot> = k.iter().map(|p| p.map(|q| [c[0] + (q[0] - c[0]) * grow, c[1] + (q[1] - c[1]) * grow])).collect();
                    x(h, "type.edit", in_area(&json!(id), &crate::textshape::knots_json(&knots)))?;
                } else if let Some([bx, by, bw, bh]) = s.shape {
                    // (taller first: wider only a little, its lines stay where they break)
                    let (w, tall) = ((bw * f64::min(grow, 1.25)).max(1.0), (bh * grow).max(1.0));
                    let [ox, oy] = s.at(bx - (w - bw) / 2.0, by - (tall - bh) / 2.0);
                    x(h, "type.edit", json!({"layer": id, "box": [ox.round(), oy.round(), w.round(), tall.round()]}))?;
                } else {
                    return Ok(());
                }
                if crate::replica::letters_left_out(&x(h, "type.info", json!({"layer": id}))?) == 0 {
                    break;
                }
            }
            Ok(())
        });
        r.map_err(|e| e.to_string())
    }
}

/// `type.edit`'s words for a text that wraps in these points of the document (page.py's `area`, the same).
pub fn in_area(id: &Value, points: &Value) -> Value {
    json!({"layer": id, "path": {"subpaths": [{"closed": true, "knots": points}]}, "vertical": "center"})
}
