//! Configuración, Fuentes: a work's tags edited with no page open. The same tags as Textos (`api/project/tags`): each change
//! is saved after a short pause, with what changed in each tag for the texts on the work's pages that still say what the tag
//! said (`textstyle::tag_change`, the server's `follow_tags`), and comes back to whoever is on the work by the tags' event.
//! Deshacer and Ctrl+Z here go back a change at a time; an import or a copy from another work is one change.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

use eframe::egui;
use serde_json::Value;
use web_time::Instant;

use crate::api::{Client, Tag};
use crate::fontpack::{self, OutFont, Sheet};
use crate::guion::norm_tag;
use crate::platform;
use crate::state::Load;
use crate::textstyle::{self, Names};

/// A change waits this long for the next, so a drag is one save.
const SAVE_AFTER_MS: u128 = 350;
/// Changes of one thing this close are one Deshacer.
const ONE_STEP_MS: u128 = 1500;

/// A step back: the list as it was, and the name to take back if it was a rename.
struct Step {
    what: String,
    key: (String, &'static str),
    at: Instant,
    before: Vec<Tag>,
    rename: Option<(String, String)>,
}

/// Exportar: which tags, their fonts coming down, what they'd make.
#[derive(Default)]
pub struct Exporting {
    pub ticks: Vec<(String, bool)>,
    pub fonts: HashMap<String, Arc<Vec<u8>>>,
    /// Fonts that couldn't be read from the library.
    pub failed: Vec<String>,
    pub busy: bool,
}

pub enum Got {
    List(String, Result<Vec<Tag>, String>),
    Use(String, HashMap<String, (usize, usize)>),
    Saved(Result<(), String>),
    Font(String, Result<Vec<u8>, String>),
    /// A file picked or dropped, read: the sheet to show, or why not.
    Sheet(Result<Box<Sheet>, String>),
    /// The sheet's fonts sent up: their files by SHA-256, and those that couldn't go.
    Applied(HashMap<String, String>, Vec<String>),
    /// Saved where, and what's said.
    Saved2(String),
    Other(String),
}

pub struct WorkTags {
    pub work: Option<String>,
    pub list: Load<Vec<Tag>>,
    /// The texts and pages that say each tag.
    pub uses: HashMap<String, (usize, usize)>,
    /// The tag open under its row.
    pub open: Option<String>,
    /// What's open wants to be seen whole.
    pub reveal: bool,
    /// The new tag's name being typed, and the tag it copies.
    pub naming: Option<(String, Option<String>)>,
    pub renaming: Option<(String, String)>,
    pub asked_delete: Option<String>,
    /// What can't be done now, or what failed: the block's reserved line.
    pub said: Option<String>,
    pub sheet: Option<Sheet>,
    pub exporting: Option<Exporting>,
    /// Copiar de otra obra: choosing the work, and the work asked for.
    pub picking: bool,
    pub copying: Option<String>,
    pub applying: bool,
    steps: Vec<Step>,
    /// The list as the server has it, to tell what changed.
    sent: Vec<Tag>,
    due: Option<Instant>,
    rename: Option<(String, String)>,
    saving: usize,
    stale: bool,
    tx: Sender<Got>,
    rx: Receiver<Got>,
}

impl Default for WorkTags {
    fn default() -> Self {
        let (tx, rx) = channel();
        WorkTags {
            work: None,
            list: Load::Idle,
            uses: HashMap::new(),
            open: None,
            reveal: false,
            naming: None,
            renaming: None,
            asked_delete: None,
            said: None,
            sheet: None,
            exporting: None,
            picking: false,
            copying: None,
            applying: false,
            steps: vec![],
            sent: vec![],
            due: None,
            rename: None,
            saving: 0,
            stale: false,
            tx,
            rx,
        }
    }
}

impl WorkTags {
    pub fn tags(&self) -> &[Tag] {
        self.list.ready().map_or(&[], Vec::as_slice)
    }

    pub fn tag(&self, name: &str) -> Option<&Tag> {
        self.tags().iter().find(|t| t.name == name)
    }

    /// Editing a tag here: the pickers offer this list.
    pub fn active(&self) -> bool {
        self.open.is_some()
    }

    pub fn undo_said(&self) -> Option<&str> {
        self.steps.last().map(|s| s.what.as_str())
    }

    /// This work's tags on screen: read when it's another's.
    pub fn show(&mut self, client: &Client, ctx: &egui::Context, work: &str) {
        if self.work.as_deref() == Some(work) {
            return;
        }
        let tx = std::mem::replace(&mut self.tx, channel().0);
        let rx = std::mem::replace(&mut self.rx, channel().1);
        *self = WorkTags { work: Some(work.to_string()), list: Load::Loading, tx, rx, ..WorkTags::default() };
        self.read(client, ctx);
    }

    fn read(&self, client: &Client, ctx: &egui::Context) {
        let Some(work) = self.work.clone() else { return };
        let (c, tx, ctx) = (client.clone(), self.tx.clone(), ctx.clone());
        platform::spawn(async move {
            let (tags, uses) = futures_util::join!(c.tags(&work), c.tag_use(&work));
            let _ = tx.send(Got::List(work.clone(), tags.map_err(|e| e.to_string())));
            if let Ok(u) = uses {
                let _ = tx.send(Got::Use(work, u));
            }
            ctx.request_repaint();
        });
    }

    /// Someone changed this work's tags (the tags' event).
    pub fn told(&mut self, project: &str, client: &Client, ctx: &egui::Context) {
        if self.work.as_deref() != Some(project) {
            return;
        }
        if self.due.is_some() || self.saving > 0 {
            self.stale = true;
        } else {
            self.read(client, ctx);
        }
    }

    /// One thing changed in a tag; `tool` and the tag tell what makes one step.
    pub fn edit(&mut self, name: &str, tool: &'static str, what: &str, f: impl FnOnce(&mut Tag)) {
        let Load::Ready(list) = &self.list else { return };
        let Some(i) = list.iter().position(|t| t.name == name) else { return };
        let mut t = list[i].clone();
        f(&mut t);
        if t == list[i] {
            return;
        }
        let before = list.clone();
        let key = (name.to_string(), tool);
        let merged = self.steps.last_mut().filter(|s| s.key == key && s.at.elapsed().as_millis() < ONE_STEP_MS).map(|s| s.at = Instant::now()).is_some();
        if !merged {
            self.steps.push(Step { what: what.to_string(), key, at: Instant::now(), before, rename: None });
        }
        if let Load::Ready(list) = &mut self.list {
            list[i] = t;
        }
        self.due = Some(Instant::now());
    }

    fn step(&mut self, what: String, rename: Option<(String, String)>) {
        let before = self.tags().to_vec();
        self.steps.push(Step { what, key: (String::new(), ""), at: Instant::now(), before, rename });
        self.due = Some(Instant::now());
    }

    /// A new tag: from `like`'s look, or plain with TEXTO's font; it opens.
    pub fn add(&mut self, name: &str, like: Option<&str>) {
        let name = name.trim().to_string();
        let from = like.and_then(|l| self.tag(l)).cloned();
        self.step(format!("crear {name}"), None);
        let t = from.map_or_else(
            || Tag {
                name: name.clone(),
                role: "dialogue".into(),
                size: serde_json::json!("auto"),
                color: "#000000".into(),
                stroke: crate::api::TagStroke { color: "#ffffff".into(), width: 0.0 },
                align: "center".into(),
                case: textstyle::AS_IS.into(),
                ..Tag::default()
            },
            |f| Tag { name: name.clone(), usage: None, notes: None, ..f },
        );
        if let Load::Ready(list) = &mut self.list {
            list.push(t);
        }
        self.open = Some(name);
        self.reveal = true;
    }

    pub fn rename(&mut self, old: &str, new: &str, client: &Client, ctx: &egui::Context) {
        let new = new.trim().to_string();
        // (one rename at a time goes with a save)
        if self.rename.is_some() {
            self.flush(client, ctx);
        }
        self.step(format!("renombrar {old}"), Some((new.clone(), old.to_string())));
        if let Load::Ready(list) = &mut self.list
            && let Some(t) = list.iter_mut().find(|t| t.name == old)
        {
            t.name.clone_from(&new);
        }
        for t in &mut self.sent {
            if t.name == old {
                t.name.clone_from(&new);
            }
        }
        if self.open.as_deref() == Some(old) {
            self.open = Some(new.clone());
        }
        if let Some(u) = self.uses.remove(old) {
            self.uses.insert(new.clone(), u);
        }
        self.rename = Some((old.to_string(), new));
    }

    pub fn delete(&mut self, name: &str) {
        self.step(format!("eliminar {name}"), None);
        if let Load::Ready(list) = &mut self.list {
            list.retain(|t| t.name != name);
        }
        if self.open.as_deref() == Some(name) {
            self.open = None;
        }
    }

    /// The order: a tag up or down. The first of a role is the one the page's lettering reads.
    pub fn shift(&mut self, name: &str, by: i32) {
        let Some(i) = self.tags().iter().position(|t| t.name == name) else { return };
        let to = i as i32 + by;
        if to < 0 || to as usize >= self.tags().len() {
            return;
        }
        self.step(format!("mover {name}"), None);
        if let Load::Ready(list) = &mut self.list {
            list.swap(i, to as usize);
        }
    }

    /// Back a step: the list as it was, to the server and through the texts as any change. -> what went back.
    pub fn undo(&mut self, client: &Client, ctx: &egui::Context) -> Option<String> {
        let s = self.steps.pop()?;
        if let Some((now, was)) = &s.rename {
            if self.rename.is_some() {
                self.flush(client, ctx);
            }
            self.rename = Some((now.clone(), was.clone()));
            for t in &mut self.sent {
                if t.name == *now {
                    t.name.clone_from(was);
                }
            }
            if self.open.as_deref() == Some(now) {
                self.open = Some(was.clone());
            }
        }
        if self.open.as_deref().is_some_and(|o| !s.before.iter().any(|t| t.name == o)) {
            self.open = None;
        }
        self.list = Load::Ready(s.before);
        self.due = Some(Instant::now());
        Some(s.what)
    }

    /// What changed in each tag since the last save, for its texts.
    fn follow_of(&self, names: Names<'_>) -> Vec<(String, Value)> {
        self.tags()
            .iter()
            .filter_map(|t| {
                let was = self.sent.iter().find(|s| s.name == t.name)?;
                let change = textstyle::tag_change(was, t, names);
                change.as_object().filter(|o| !o.is_empty())?;
                Some((t.name.clone(), change))
            })
            .collect()
    }

    fn flush(&mut self, client: &Client, ctx: &egui::Context) {
        self.flush_with(client, ctx, vec![]);
    }

    fn flush_with(&mut self, client: &Client, ctx: &egui::Context, follow: Vec<(String, Value)>) {
        let Some(work) = self.work.clone() else { return };
        self.due = None;
        let (c, tx, ctx2, list, rename) = (client.clone(), self.tx.clone(), ctx.clone(), self.tags().to_vec(), self.rename.take());
        self.sent = list.clone();
        self.saving += 1;
        platform::spawn(async move {
            let r = c.put_tags(&work, &list, rename, follow, "", "").await.map_err(|e| e.to_string());
            let _ = tx.send(Got::Saved(r));
            ctx2.request_repaint();
        });
    }

    /// Each frame: what came, the save when its pause is over.
    pub fn tick(&mut self, client: &Client, ctx: &egui::Context, names: Names<'_>) {
        while let Ok(g) = self.rx.try_recv() {
            match g {
                Got::List(w, r) if self.work.as_deref() == Some(w.as_str()) => match r {
                    Ok(t) => {
                        if self.due.is_none() && self.saving == 0 {
                            self.sent.clone_from(&t);
                            self.list = Load::Ready(t);
                            if self.open.as_deref().is_some_and(|o| !self.tags().iter().any(|x| x.name == o)) {
                                self.open = None;
                            }
                            self.said = None;
                        }
                    }
                    Err(e) => {
                        if self.list.ready().is_none() {
                            self.list = Load::Failed(e);
                        }
                    }
                },
                Got::Use(w, u) if self.work.as_deref() == Some(w.as_str()) => self.uses = u,
                Got::List(..) | Got::Use(..) => {}
                Got::Saved(r) => {
                    self.saving -= 1;
                    match r {
                        Ok(()) => self.said = None,
                        Err(e) => {
                            self.said = Some(format!("No se pudo guardar: {e}"));
                            self.stale = true;
                        }
                    }
                }
                Got::Font(file, r) => {
                    if let Some(x) = self.exporting.as_mut() {
                        match r {
                            Ok(b) => {
                                x.fonts.insert(file, Arc::new(b));
                            }
                            Err(_) => x.failed.push(file),
                        }
                    }
                }
                Got::Sheet(r) => {
                    self.copying = None;
                    match r {
                        Ok(s) => {
                            self.sheet = Some(*s);
                            self.open = None;
                            self.said = None;
                        }
                        Err(e) => self.said = Some(e),
                    }
                }
                Got::Applied(up, failed) => {
                    self.applying = false;
                    if let Some(s) = self.sheet.take() {
                        let what = format!("importar {}", s.source);
                        let (list, replaced) = s.apply(self.tags(), &up);
                        self.step(what, None);
                        self.list = Load::Ready(list);
                        // (a replaced tag's texts take the change as any other)
                        let follow = replaced
                            .iter()
                            .filter_map(|(old, new)| {
                                let change = textstyle::tag_change(old, new, names);
                                change.as_object().filter(|o| !o.is_empty())?;
                                Some((new.name.clone(), change))
                            })
                            .collect();
                        self.flush_with(client, ctx, follow);
                    }
                    if !failed.is_empty() {
                        self.said = Some(format!("No entraron a la biblioteca: {}.", failed.join(", ")));
                    }
                }
                Got::Saved2(words) => {
                    self.exporting = None;
                    self.said = Some(words);
                }
                Got::Other(e) => {
                    if let Some(x) = self.exporting.as_mut() {
                        x.busy = false;
                    }
                    if !e.is_empty() {
                        self.said = Some(e);
                    }
                }
            }
        }
        if let Some(at) = self.due {
            if at.elapsed().as_millis() >= SAVE_AFTER_MS {
                let follow = self.follow_of(names);
                self.flush_with(client, ctx, follow);
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(60));
            }
        }
        if self.stale && self.due.is_none() && self.saving == 0 {
            self.stale = false;
            self.read(client, ctx);
        }
    }

    /// A package's bytes read off the frame into the sheet: nothing changes until the person agrees.
    pub fn take_bytes(&self, client: &Client, ctx: &egui::Context, name: String, bytes: Vec<u8>, owner: bool, families: HashMap<String, String>) {
        let (c, tx, ctx, now) = (client.clone(), self.tx.clone(), ctx.clone(), self.tags().to_vec());
        platform::spawn(async move {
            let _ = tx.send(Got::Sheet(sheet_of(&c, &name, &bytes, &now, owner, &families).await));
            ctx.request_repaint();
        });
    }

    /// A file dropped on the block.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn take_dropped(&self, client: &Client, ctx: &egui::Context, d: platform::Dropped, owner: bool, families: HashMap<String, String>) {
        match std::fs::metadata(&d.path).map(|m| m.len()) {
            Ok(n) if n <= fontpack::MOST_BYTES => match std::fs::read(&d.path) {
                Ok(bytes) => self.take_bytes(client, ctx, d.name, bytes, owner, families),
                Err(e) => {
                    let _ = self.tx.send(Got::Other(format!("No se pudo leer {}: {e}", d.name)));
                }
            },
            Ok(_) => {
                let _ = self.tx.send(Got::Other(format!("No se pudo leer {}: pesa más de 512 MB", d.name)));
            }
            Err(e) => {
                let _ = self.tx.send(Got::Other(format!("No se pudo leer {}: {e}", d.name)));
            }
        }
    }

    /// In the browser a dropped file's bytes aren't at hand here: the button still reads it.
    #[cfg(target_arch = "wasm32")]
    pub fn take_dropped(&self, _: &Client, _: &egui::Context, d: platform::Dropped, _: bool, _: HashMap<String, String>) {
        let _ = self.tx.send(Got::Other(format!("No se pudo leer {}: en el navegador, usa Importar", d.name)));
    }

    /// The system's dialog, then the same as a dropped file.
    pub fn pick_file(&self, client: &Client, ctx: &egui::Context, owner: bool, families: HashMap<String, String>) {
        let (c, tx, ctx, now) = (client.clone(), self.tx.clone(), ctx.clone(), self.tags().to_vec());
        platform::spawn(async move {
            let Some(picked) = platform::pick_one("Importar etiquetas y fuentes", "Paquete de fuentes de Capishot", &["capishot", "capiproj"]).await else {
                return;
            };
            let got = match picked {
                Err(e) => Err(e),
                Ok((name, bytes)) => sheet_of(&c, &name, &bytes, &now, owner, &families).await,
            };
            let _ = tx.send(Got::Sheet(got));
            ctx.request_repaint();
        });
    }

    /// Copiar de otra obra: its tags into the same sheet.
    pub fn copy_from(&mut self, client: &Client, ctx: &egui::Context, other: &str, title: &str) {
        self.copying = Some(other.to_string());
        let (c, tx, ctx, now, other, title) = (client.clone(), self.tx.clone(), ctx.clone(), self.tags().to_vec(), other.to_string(), title.to_string());
        platform::spawn(async move {
            let got = c
                .tags(&other)
                .await
                .map(|t| Box::new(fontpack::sheet_of_work(&title, &t, &now)))
                .map_err(|e| format!("No se pudieron leer las etiquetas de {title}: {e}"));
            let _ = tx.send(Got::Sheet(got));
            ctx.request_repaint();
        });
    }

    /// El sheet agreed: its fonts up to the library first, then the tags as one change.
    pub fn apply_sheet(&mut self, client: &Client, ctx: &egui::Context) {
        let Some(s) = &self.sheet else { return };
        self.applying = true;
        let ups: Vec<(String, String, Arc<Vec<u8>>)> = s.to_upload().iter().filter_map(|f| Some((f.sha.clone(), f.name.clone(), f.bytes.clone()?))).collect();
        let (c, tx, ctx) = (client.clone(), self.tx.clone(), ctx.clone());
        platform::spawn(async move {
            let (mut done, mut failed) = (HashMap::new(), vec![]);
            for (sha, name, bytes) in ups {
                let mut call = crate::config::upload_font("", &name, bytes.to_vec());
                let mut got = c.call(&call).await;
                // (the name is another font's: this one is another file)
                if matches!(&got, Err(e) if e.status == 409) {
                    call = crate::config::upload_font("", &crate::pcfonts::other_name(&name, &bytes), bytes.to_vec());
                    got = c.call(&call).await;
                }
                match got {
                    Ok(v) => {
                        done.insert(sha, v["file"].as_str().unwrap_or_default().to_string());
                    }
                    Err(e) => {
                        log::warn!("fontpack upload {name}: {e}");
                        failed.push(name);
                    }
                }
            }
            let _ = tx.send(Got::Applied(done, failed));
            ctx.request_repaint();
        });
    }

    /// Exportar opened: every tag ticked, its fonts on their way down.
    pub fn open_export(&mut self, client: &Client, ctx: &egui::Context) {
        let ticks: Vec<(String, bool)> = self.tags().iter().map(|t| (t.name.clone(), true)).collect();
        let mut files: Vec<String> = self
            .tags()
            .iter()
            .flat_map(|t| [t.font.clone(), t.fallback.clone().unwrap_or_default()])
            .map(|f| f.trim_start_matches("fonts/").to_string())
            .filter(|f| !f.is_empty())
            .collect();
        files.sort();
        files.dedup();
        self.open = None;
        self.exporting = Some(Exporting { ticks, ..Exporting::default() });
        for file in files {
            let (c, tx, ctx) = (client.clone(), self.tx.clone(), ctx.clone());
            platform::spawn(async move {
                let name = crate::fonts::cache_name(&format!("fonts/{file}"));
                let bytes = match platform::font_get(&name) {
                    Some(b) => Ok(b),
                    None => c.bytes(&c.font_url(&file)).await.inspect(|b| platform::font_put(&name, b)).map_err(|e| e.to_string()),
                };
                let _ = tx.send(Got::Font(file, bytes));
                ctx.request_repaint();
            });
        }
    }

    /// The tags ticked, and the fonts of them that came down.
    pub fn export_set(&self, families: &HashMap<String, String>) -> (Vec<Tag>, Vec<OutFont>, u64) {
        let Some(x) = &self.exporting else { return (vec![], vec![], 0) };
        let tags: Vec<Tag> = self.tags().iter().filter(|t| x.ticks.iter().any(|(n, on)| *on && *n == t.name)).cloned().collect();
        let mut fonts: Vec<OutFont> = vec![];
        for t in &tags {
            for f in [t.font.as_str(), t.fallback.as_deref().unwrap_or_default()] {
                let f = f.trim_start_matches("fonts/");
                if !f.is_empty()
                    && !fonts.iter().any(|o| o.file == f)
                    && let Some(b) = x.fonts.get(f)
                {
                    fonts.push(OutFont {
                        file: f.to_string(),
                        family: families.get(f).cloned().unwrap_or_else(|| crate::config::font_name(f).to_string()),
                        bytes: b.clone(),
                    });
                }
            }
        }
        let total = fonts.iter().map(|f| f.bytes.len() as u64).sum();
        (tags, fonts, total)
    }

    /// Makes the file on this PC and asks where to save it.
    pub fn export_now(&mut self, ctx: &egui::Context, work_title: &str, families: &HashMap<String, String>) {
        let (tags, fonts, _) = self.export_set(families);
        let got = fontpack::export(work_title, &tags, &fonts);
        let e = match got {
            Ok(e) => e,
            Err(e) => {
                self.said = Some(e);
                return;
            }
        };
        if let Some(x) = self.exporting.as_mut() {
            x.busy = true;
        }
        let (tx, ctx, name) = (self.tx.clone(), ctx.clone(), fontpack::file_of(work_title));
        let left = if e.restricted.is_empty() { String::new() } else { format!(" Quedaron fuera por su licencia: {}.", e.restricted.join(", ")) };
        platform::spawn(async move {
            match platform::save_as("Exportar etiquetas y fuentes", &name, e.bytes).await {
                Some(Ok(path)) => {
                    let _ = tx.send(Got::Saved2(format!("Guardado en {path}.{left}")));
                }
                Some(Err(err)) => {
                    let _ = tx.send(Got::Other(format!("No se pudo guardar: {err}")));
                }
                None => {
                    let _ = tx.send(Got::Other(String::new()));
                }
            }
            ctx.request_repaint();
        });
    }
}

async fn sheet_of(c: &Client, name: &str, bytes: &[u8], now: &[Tag], owner: bool, families: &HashMap<String, String>) -> Result<Box<Sheet>, String> {
    let imp = fontpack::read(bytes)?;
    let by_file = c.font_shas().await.map_err(|e| format!("No se pudo leer la biblioteca: {e}"))?;
    let library: HashMap<String, String> = by_file.into_iter().map(|(file, sha)| (sha, file)).collect();
    Ok(Box::new(fontpack::sheet(name, imp, now, &library, families, owner)))
}

/// The name a tag would take by "under another name": the first free.
pub fn free_name(name: &str, now: &[Tag]) -> String {
    let taken = |n: &str| now.iter().any(|t| norm_tag(&t.name) == norm_tag(n));
    let base: Vec<&str> = name.split_whitespace().take(2).collect();
    let base = base.join(" ");
    (2..).map(|i| format!("{base} {i}")).find(|n| !taken(n)).unwrap_or_else(|| base.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tag(n: &str) -> Tag {
        Tag { name: n.into(), role: "dialogue".into(), font: "a.ttf".into(), color: "#000000".into(), ..Tag::default() }
    }

    fn ready() -> WorkTags {
        WorkTags { work: Some("w".into()), list: Load::Ready(vec![tag("TEXTO"), tag("GRITO")]), sent: vec![tag("TEXTO"), tag("GRITO")], ..WorkTags::default() }
    }

    #[test]
    fn a_drag_is_one_step_back() {
        let mut w = ready();
        for c in ["#100000", "#200000", "#300000"] {
            w.edit("GRITO", "color", "cambiar el color de GRITO", |t| t.color = c.into());
        }
        w.edit("GRITO", "font", "cambiar la fuente de GRITO", |t| t.font = "b.ttf".into());
        assert_eq!(w.steps.len(), 2);
        assert_eq!(w.undo_said(), Some("cambiar la fuente de GRITO"));
        // (no change, no step)
        w.edit("GRITO", "font", "x", |t| t.font = "b.ttf".into());
        assert_eq!(w.steps.len(), 2);
    }

    #[test]
    fn free_names() {
        assert_eq!(free_name("GRITO", &[tag("GRITO"), tag("GRITO 2")]), "GRITO 3");
        assert_eq!(free_name("MUY LARGO NOMBRE", &[]), "MUY LARGO 2");
    }
}
