//! The Textos panel under the guion: the work's tags as chips in one row, the two rows of the inspector and one line that
//! says what they're on. One set of controls: they always show the style of what's selected (a text, words inside it, with
//! nothing selected the lit chip's: what the next text placed takes) and change only that, never a tag. What differs from
//! its tag is offered there: Guardar en, Nueva etiqueta, Volver a. Behind the guion's switch, the list of texts. What each
//! does to the page is text_edit.rs, the rules of what a tag owns textstyle.rs; the ops go by themselves.

use std::sync::atomic::Ordering;

use eframe::egui::{self, Color32, CornerRadius, RichText, Stroke, Vec2};

use crate::api::Tag;
use crate::app::CapikomaApp;
use crate::config::font_name;
use crate::editor::Target;
use crate::fontpreview;
use crate::guion;
use crate::state::{Cmd, Load};
use crate::text_edit::{Got2, TagSide, TagStep, TextForm};
use crate::textstyle::{self, ALIGNS, Differs, Look, Names, Shadow, Stroke as Outline};
use crate::theme::{self, Btn, Seg, Size};

/// The inspector's rows, and a control in them.
pub const ROW_H: f32 = 28.0;
const SEG_H: f32 = 24.0;
/// An icon of a group, a colour's square.
const ICON_W: f32 = 24.0;
const SWATCH_W: f32 = 26.0;
/// Between the block's kinds of thing.
pub const SECTION_GAP: f32 = 6.0;
/// The block's left column: what each part is.
pub const LABEL_W: f32 = 70.0;
/// The block's first column of controls and the second, where a row has two labels.
const FIRST_W: f32 = 48.0;
const SECOND_W: f32 = 42.0;
/// The font's row: as tall as a heavy font's name needs.
const FONT_H: f32 = 32.0;
/// A chip: its height; its sample of the tag's font, and the room it has; the rows before the chips scroll.
const CHIP_H: f32 = 24.0;
const SAMPLE_H: f32 = 14.0;
const SAMPLE_W: f32 = 24.0;
/// The line under the inspector: its height is kept whether it offers anything or not.
/// Two clicks on a chip this close (s) rename it.
const DOUBLE_CLICK: f64 = 0.35;
/// A name in the chips' row or on the line.
const NAME_W: f32 = 104.0;
/// The wheel on the picker: a font not here yet lands this long after the last notch (s); the run ends this long after it.
const WHEEL_LANDS: f64 = 0.25;
const WHEEL_ENDS: f64 = 0.9;
/// The picker's rows.
const PICK_H: f32 = 28.0;
const PICK_W: f32 = 320.0;
const LIST_H: f32 = 24.0;
/// The outline a colour chosen on a text without one starts with.
const OUTLINE_START: f32 = 2.0;

fn used(tool: &'static str) {
    crate::telemetry::record(crate::telemetry::Ev::new("text_tool").s("tool", tool));
}

/// What came off the frame for the panel's pickers, wherever they are on screen.
pub fn take_in(app: &mut CapikomaApp, ui: &egui::Ui, work: &str) {
    let ctx = ui.ctx().clone();
    let client = app.client.clone();
    for g in app.editor.panel.frame(&client, &ctx, work) {
        match g {
            Got2::Families(f) => app.editor.take_families(f),
            Got2::FontBytes(file, bytes) => {
                let family = family_of(app, &file);
                app.editor.add_font(&file, &family, bytes);
            }
        }
    }
    for (error, words) in std::mem::take(&mut app.editor.panel.said) {
        app.state.toast(words, error);
    }
    // (Configuración has no language open: its pickers want the library too)
    if app.worktags.work.as_deref() == Some(work) {
        app.editor.panel.want_fonts(&client, &ctx, work);
    }
}

/// Each frame of the Textos panel: what came off the frame taken in, the tags' PUT when due, what a Deshacer brought back.
pub fn tick(app: &mut CapikomaApp, ui: &egui::Ui, work: &str) -> Vec<Cmd> {
    let mut cmds = vec![];
    let ctx = ui.ctx().clone();
    let client = app.client.clone();
    take_in(app, ui, work);
    app.state.pg.tags_saving = app.editor.panel.tags_waiting();
    if std::mem::take(&mut app.editor.panel.reread_tags) {
        cmds.push(Cmd::Tags(work.to_string()));
    }
    if std::mem::take(&mut app.state.pg.tags_restored) {
        app.editor.panel.save_tags_soon(work, None);
    }
    undo_of_tags(app, work);
    typed_tags(app);
    if let Some(lang) = app.editor.panel.lang.clone() {
        app.editor.letters_tick(&lang);
    }
    if let Some(lang) = app.editor.panel.lang.clone() {
        cmds.extend(super::replica::tick(app, &lang));
    }
    // (every tag's font on its way: a chip is one click from any of them)
    let files: Vec<String> = app.state.pg.tags().iter().filter(|t| !t.font.is_empty()).map(|t| t.font.trim_start_matches("fonts/").to_string()).collect();
    for f in files {
        app.editor.panel.fetch_font(&client, &ctx, &f);
    }
    // (a text typed with the lit chip's style says its tag in the guion)
    for path in std::mem::take(&mut app.editor.typed_new) {
        let lit = lit_tag(app).map(|t| t.name);
        if let Some(name) = lit {
            retag(app, &path, &name);
        }
    }
    let tags = app.state.pg.tags().to_vec();
    let except = app.state.pg.key.split_once('/').map_or(String::new(), |(_, rest)| rest.to_string());
    let lang_now = app.state.pg.guion.lang.clone();
    app.editor.panel.flush_tags(&client, &ctx, &tags, &except, &lang_now);
    if std::mem::take(&mut app.editor.panel.reread_guion) {
        app.state.pg.guion.lang.clear();
    }
    // (a font just uploaded goes to what's selected, if that's still what it was chosen for)
    if let Some(file) = app.editor.panel.uploaded.take() {
        let was = app.editor.panel.up_for.take();
        if was.is_none_or(|w| w == upload_target(app)) {
            let lang = app.editor.panel.lang.clone().unwrap_or_default();
            pick_font(app, &Edits::Text(&lang), &file, &ctx);
        }
    }
    let lang = app.editor.panel.lang.clone().unwrap_or_default();
    let selected = app.editor.active_text(&lang);
    if let (Some(o), Some(id)) = (app.editor.open.as_ref(), selected) {
        app.editor.panel.kept = o.texts.get(&id).map(|s| (o.key.clone(), s.path.clone()));
    } else if let Some(o) = app.editor.open.as_ref() {
        app.editor.panel.kept = Some((o.key.clone(), String::new()));
    }
    cmds
}

/// Ctrl+Z went past a step that changed the tags or a text's tag (Capishot's history holds only the text's look): its other
/// half, now; a redo likewise.
fn undo_of_tags(app: &mut CapikomaApp, work: &str) {
    if app.editor.panel.tag_steps.is_empty() {
        return;
    }
    let now: Vec<Option<bool>> = app.editor.panel.tag_steps.iter().map(|st| app.editor.history_has(st.at)).collect();
    let mut sides = vec![];
    for (st, has) in app.editor.panel.tag_steps.iter_mut().zip(&now).rev() {
        if st.done && *has == Some(false) {
            st.done = false;
            sides.push(st.undo.clone());
        }
    }
    for (st, has) in app.editor.panel.tag_steps.iter_mut().zip(&now) {
        if !st.done && *has == Some(true) {
            st.done = true;
            sides.push(st.redo.clone());
        }
    }
    for side in sides {
        put_side(app, side, work);
    }
}

fn put_side(app: &mut CapikomaApp, side: TagSide, work: &str) {
    if let Some(list) = side.tags {
        match app.state.pg.tags.as_mut() {
            Some((_, have)) => *have = list,
            None => app.state.pg.tags = Some((work.to_string(), list)),
        }
        if let Some((name, change)) = side.follow {
            app.editor.panel.follow_later(&name, change);
        }
        app.editor.panel.save_tags_soon(work, None);
    }
    for (path, name) in side.retag {
        retag(app, &path, &name);
    }
    if let Some(lit) = side.lit {
        app.editor.panel.lit = lit;
    }
}

/// The font file's family, by the manifest (a file it doesn't list: its name).
fn family_of(app: &CapikomaApp, file: &str) -> String {
    let lib = app.editor.panel.lib.ready().and_then(|l| l.families.get(file));
    let open = app.editor.open.as_ref().and_then(|o| o.families.get(file));
    lib.or(open).cloned().unwrap_or_else(|| font_name(file).to_string())
}

/// The file of a family, as the panel knows them.
pub(crate) fn file_of_family(app: &CapikomaApp, family: &str) -> Option<String> {
    let from = |m: &std::collections::HashMap<String, String>| textstyle::file_of(family, m);
    app.editor.panel.lib.ready().and_then(|l| from(&l.families)).or_else(|| app.editor.open.as_ref().and_then(|o| from(&o.families)))
}

fn work_of(app: &CapikomaApp) -> String {
    app.state.pg.key.split('/').next().unwrap_or_default().to_string()
}

/// What the controls shared with Configuración change.
pub enum Edits<'a> {
    /// What's selected on the page, or the next text, in this language.
    Text(&'a str),
    /// This tag of the work.
    Tag(&'a str),
}

pub fn edit_look(app: &mut CapikomaApp, on: &Edits<'_>, tool: &'static str, f: impl FnOnce(&mut Look)) {
    match on {
        Edits::Text(lang) => change(app, lang, tool, f),
        Edits::Tag(name) => super::work_tags::look_changed(app, name, tool, f),
    }
}

/// The look changed by `f`: on what's selected and only that (what changed, every text selected), or on the next text.
fn change(app: &mut CapikomaApp, lang: &str, tool: &'static str, f: impl FnOnce(&mut Look)) {
    let old = app.editor.text_look(lang);
    let mut new = old.clone();
    f(&mut new);
    if new == old {
        return;
    }
    if !app.editor.panel.held {
        used(tool);
    }
    let (ids, range) = match app.editor.target(lang) {
        Target::Next => {
            app.editor.panel.next = Some(new);
            return;
        }
        Target::Words(id, r) => (vec![id], Some(r)),
        Target::Texts(ids) => (ids, None),
    };
    let several = ids.len() > 1;
    let keys = old.keys_to(&new);
    if several {
        app.editor.begin_step();
    }
    let mut failed = None;
    for id in &ids {
        let r = app.editor.style_text(*id, range, &keys, tool);
        // (a word has no outline, gradient or shadow of its own: the layer's)
        let fx = old.fx_to(&new);
        let r2 = if fx.is_empty() || range.is_some() { Ok(()) } else { app.editor.text_effects(*id, &fx) };
        if let Err(e) = r.and(r2) {
            failed = Some(e);
        } else if let Some(path) = app.editor.open.as_ref().and_then(|o| o.texts.get(id)).map(|t| t.path.clone()) {
            touched_by_hand(app, &path, (old.size - new.size).abs() > 0.001);
        }
    }
    if several {
        app.editor.end_step();
    }
    if let Some(e) = failed {
        app.state.toast(format!("No se pudo cambiar el texto: {e}"), true);
    } else {
        app.editor.panel.offer_wait = 30;
    }
    // (a text still being typed isn't among the page's texts: what it shows is what the next one takes)
    if app.editor.new_text.as_ref().is_some_and(|(l, _)| ids.contains(l)) {
        app.editor.panel.next = Some(new);
    }
}

/// A person changed this text's style here: from now it's asked about (a tool's lettering isn't until then), at once; the
/// server keeps that on its entry when the op arrives.
fn touched_by_hand(app: &mut CapikomaApp, path: &str, sized: bool) {
    let key = app.state.pg.key.clone();
    let done = &mut app.editor.panel.restyled;
    if done.0 != key {
        *done = (key, Default::default());
    }
    done.1.insert(path.to_string());
    if sized {
        done.1.insert(format!("{path}#size"));
    }
}

/// What an upload lands on: the page and what's selected in it.
fn upload_target(app: &CapikomaApp) -> (String, Option<u64>) {
    let lang = app.editor.panel.lang.clone().unwrap_or_default();
    (app.state.pg.key.clone(), app.editor.active_text(&lang))
}

/// A row of En esta PC chosen: up to the library and onto the text; what can't go says why.
fn choose_pc(app: &mut CapikomaApp, at: usize, ctx: &egui::Context) {
    let Some(font) = app.editor.panel.pc.all.get(at) else { return };
    if !font.allowed {
        let words = format!("{} no se puede subir: sus permisos no dejan incrustarla", font.name());
        app.state.toast(words, true);
    } else if !app.state.operator() && !app.state.scan_fonts() {
        // (said under the list, where it was chosen: the text keeps its font, nothing falls back quietly)
        app.editor.panel.pc_said = app.editor.panel.picker_in.map(|id| (id, font.name()));
    } else if !app.editor.panel.uploading {
        app.editor.panel.up_for = Some(upload_target(app));
        let (client, to_scan) = (app.client.clone(), !app.state.operator());
        app.editor.panel.from_pc(&client, ctx, at, to_scan);
    }
}

/// A font chosen in the picker: its family on what's selected or the next text, its file on its way to the page.
pub fn pick_font(app: &mut CapikomaApp, on: &Edits<'_>, file: &str, ctx: &egui::Context) {
    let client = app.client.clone();
    app.editor.panel.fetch_font(&client, ctx, file);
    let family = family_of(app, file);
    let face = app.editor.panel.lib.ready().and_then(|l| l.faces.get(file)).cloned().unwrap_or_default();
    used("font");
    edit_look(app, on, "font", |l| {
        l.font = family;
        l.face = face;
    });
}

// ---- what the inspector is on, against its tag

/// What the panel is on right now.
pub struct On {
    pub target: Target,
    pub tag: Option<Tag>,
    pub differs: Differs,
}

/// The tag of the next text: the chip lit with nothing selected, TEXTO until one is chosen.
pub fn lit_tag(app: &CapikomaApp) -> Option<Tag> {
    let tags = app.state.pg.tags();
    let lit = app.editor.panel.lit.as_deref().unwrap_or(textstyle::DEFAULT_TAG);
    let k = guion::norm_tag(lit);
    tags.iter()
        .find(|t| guion::norm_tag(&t.name) == k)
        .or_else(|| tags.iter().find(|t| guion::norm_tag(&t.name) == guion::norm_tag(textstyle::DEFAULT_TAG)))
        .or(tags.first())
        .cloned()
}

/// A text's tag: what the guion's entry placed in it says, the only place that says it; a text with no entry is TEXTO.
fn tag_of_path(app: &CapikomaApp, path: &str) -> Option<Tag> {
    let name = app.state.pg.guion.entries.iter().find(|e| e.layer.as_deref() == Some(path)).map_or(textstyle::DEFAULT_TAG, |e| e.tag.as_str());
    let k = guion::norm_tag(name);
    app.state.pg.tags().iter().find(|t| guion::norm_tag(&t.name) == k).cloned()
}

fn no_faces() -> &'static std::collections::HashMap<String, String> {
    static NONE: std::sync::OnceLock<std::collections::HashMap<String, String>> = std::sync::OnceLock::new();
    NONE.get_or_init(Default::default)
}

fn names_of(app: &CapikomaApp) -> Option<Names<'_>> {
    let families = &app.editor.open.as_ref()?.families;
    Some(Names { families, faces: app.editor.panel.lib.ready().map_or(no_faces(), |l| &l.faces) })
}

/// A tool's lettering, fitted to its balloon and never touched by a person, isn't asked about (it differs from its tag on
/// every text of a page an agent lettered, in font and colour): a chip still takes it to a tag, a tag's change still reaches
/// what follows it.
fn asked_about(app: &CapikomaApp, path: &str) -> bool {
    let tool = app.state.pg.guion.entries.iter().find(|e| e.layer.as_deref() == Some(path)).is_some_and(|e| !e.styled);
    let done = &app.editor.panel.restyled;
    !tool || (done.0 == app.state.pg.key && done.1.contains(path))
}

/// How a text stands against its tag, the one check the chip's mark, Guardar en and the guion's mark read, and whether its
/// size counts in that.
fn standing(app: &CapikomaApp, s: &crate::editor::Snap, t: &Tag, names: Names<'_>) -> (Differs, bool) {
    if !asked_about(app, &s.path) {
        return (Differs::default(), false);
    }
    let mut d = textstyle::differs(s.as_text(), t, names, None);
    // (a size is a text's own; changed here by hand on a tag that says one, it's offered too)
    let done = &app.editor.panel.restyled;
    let by_hand = done.0 == app.state.pg.key && done.1.contains(&format!("{}#size", s.path));
    let sized = by_hand && t.size.as_f64().is_some_and(|p| (p - s.size).abs() > 0.05);
    if sized {
        d.main = true;
        d.part = true;
    }
    (d, sized)
}

/// Each entry of the guion the server knows: what its placed text has left of its tag, in words, when it has; worked out
/// again only when the page's texts, the entries or the tags change.
pub fn guion_marks(app: &mut CapikomaApp) -> std::sync::Arc<Vec<Option<String>>> {
    use std::hash::{Hash, Hasher};
    let g = &app.state.pg.guion;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (&app.state.pg.key, app.editor.panel.texts_gen, app.editor.panel.restyled.1.len()).hash(&mut h);
    for e in &g.entries {
        (&e.tag, &e.layer, e.styled).hash(&mut h);
    }
    format!("{:?}", app.state.pg.tags()).hash(&mut h);
    app.editor.open.as_ref().map_or(0, |o| o.families.len()).hash(&mut h);
    let key = h.finish();
    if let Some((k, m)) = &app.editor.panel.marks
        && *k == key
    {
        return m.clone();
    }
    let marks: Vec<Option<String>> = g
        .entries
        .iter()
        .map(|e| {
            let layer = e.layer.as_deref()?;
            let s = app.editor.open.as_ref()?.texts.values().find(|s| s.path == layer)?;
            let t = tag_of_path(app, layer)?;
            let names = names_of(app)?;
            let (d, sized) = standing(app, s, &t, names);
            d.any().then(|| {
                let mut what = textstyle::what_differs(s.as_text(), &t, names);
                if sized {
                    what.push("tamaño");
                }
                what.join(", ")
            })
        })
        .collect();
    let marks = std::sync::Arc::new(marks);
    app.editor.panel.marks = Some((key, marks.clone()));
    marks
}

/// Text `layer` drops what differs from its tag: the guion's mark clicked. One Ctrl+Z.
pub fn back_to_tag(app: &mut CapikomaApp, layer: &str) {
    let Some(t) = tag_of_path(app, layer) else { return };
    let id = app.editor.open.as_ref().and_then(|o| o.texts.iter().find(|(_, s)| s.path == layer).map(|(id, _)| *id));
    if let Some(id) = id {
        used("tag_back");
        apply_tag_to(app, &[id], None, &t, false, false);
    }
}

/// What the panel is on, its tag, what differs. Every frame: only reads.
pub fn on(app: &CapikomaApp, lang: &str) -> On {
    let target = app.editor.target(lang);
    let snap = |id: u64| app.editor.open.as_ref().and_then(|o| o.texts.get(&id));
    let Some(names) = names_of(app) else { return On { target, tag: None, differs: Differs::default() } };
    let (tag, differs) = match &target {
        Target::Next => {
            let t = lit_tag(app);
            let d = t.as_ref().is_some_and(|t| app.editor.panel.next.as_ref().is_some_and(|n| next_differs(n, t, names)));
            (t, Differs { main: d, part: d })
        }
        Target::Words(id, r) => {
            let Some(s) = snap(*id) else { return On { target, tag: lit_tag(app), differs: Differs::default() } };
            let t = tag_of_path(app, &s.path);
            let d = t.as_ref().map(|t| textstyle::differs(s.as_text(), t, names, Some(*r))).unwrap_or_default();
            (t, d)
        }
        Target::Texts(ids) => {
            let Some(s) = ids.first().and_then(|id| snap(*id)) else { return On { target, tag: lit_tag(app), differs: Differs::default() } };
            let t = tag_of_path(app, &s.path);
            let d = t.as_ref().map_or(Differs::default(), |t| standing(app, s, t, names).0);
            (t, d)
        }
    };
    On { target, tag, differs }
}

/// With nothing selected, the next text's look against the lit chip: here a size counts, it's what a tag's size is for.
fn next_differs(n: &Look, t: &Tag, names: Names<'_>) -> bool {
    let tag = Look::of_tag(t, names.families, 0.0);
    let font = !n.font.is_empty() && crate::fonts::key(&n.font) != crate::fonts::key(&tag.font);
    font || (n.size - tag.size).abs() > 0.05
        || !n.color.eq_ignore_ascii_case(&tag.color)
        || n.stroke != tag.stroke
        || n.gradient != tag.gradient
        || n.shadow != tag.shadow
        || n.bold != tag.bold
        || n.italic != tag.italic
        || n.align != tag.align
        || n.caps != tag.caps
}

/// What the line says the panel is on.
fn on_label(app: &CapikomaApp, target: &Target) -> String {
    match target {
        Target::Next => "Próximo texto".into(),
        Target::Texts(ids) if ids.len() > 1 => format!("{} textos", ids.len()),
        Target::Texts(_) => "1 texto".into(),
        Target::Words(id, [a, b]) => {
            let words = app
                .editor
                .open
                .as_ref()
                .and_then(|o| o.texts.get(id))
                .map_or(0, |s| s.text.chars().skip(*a).take(*b - *a).collect::<String>().split_whitespace().count());
            if words == 1 { "1 palabra".into() } else { format!("{words} palabras") }
        }
    }
}

// ---- the tags: changed only from here, one Ctrl+Z each

/// Owned copies of the names, for what changes the page.
pub(super) fn names_owned(app: &CapikomaApp) -> (std::collections::HashMap<String, String>, std::collections::HashMap<String, String>) {
    let families = app.editor.open.as_ref().map(|o| o.families.clone()).unwrap_or_default();
    let faces = app.editor.panel.lib.ready().map(|l| l.faces.clone()).unwrap_or_default();
    (families, faces)
}

/// The texts of this language with tag `name`, the page's other languages' too: their ids.
fn texts_with_tag(app: &CapikomaApp, name: &str) -> Vec<u64> {
    let Some(o) = app.editor.open.as_ref() else { return vec![] };
    let k = guion::norm_tag(name);
    let lang = &app.state.pg.guion.lang;
    let pre = format!("lang_{lang}/");
    o.texts
        .iter()
        .filter(|(_, s)| s.path.starts_with(&pre) && tag_of_path(app, &s.path).is_some_and(|t| guion::norm_tag(&t.name) == k))
        .map(|(id, _)| *id)
        .collect()
}

/// The placed texts whose guion entries say tag `name`, as the guion reads now: its layers' ids. A tag can be written there
/// before it exists.
fn texts_saying(app: &CapikomaApp, name: &str) -> Vec<u64> {
    let Some(o) = app.editor.open.as_ref() else { return vec![] };
    let k = guion::norm_tag(name);
    let g = &app.state.pg.guion;
    let sp = g.spans(&app.state.pg.tags());
    let pre = format!("lang_{}/", g.lang);
    sp.entries
        .iter()
        .enumerate()
        .filter(|(_, e)| guion::norm_tag(&e.tag_name) == k)
        .filter_map(|(i, _)| g.server(&sp, i)?.layer.clone())
        .filter(|l| l.starts_with(&pre))
        .filter_map(|l| o.texts.iter().find(|(_, s)| s.path == l).map(|(id, _)| *id))
        .collect()
}

/// Text `id`'s entry says tag `t` now, it said `was` before: what it has of its own stays. A value still what a text with no
/// tag gets, or `was`'s, is nothing of its own and takes the tag's. So does its size when no one styled the text or chose
/// its size: the size Capishot gave it is nobody's choice and can be too small to see at a title's scale; in a balloon or a
/// box, as much of the tag's size as lets all its words fit.
fn takes_tag(app: &mut CapikomaApp, id: u64, t: &Tag, was: Option<&Tag>, names: Names<'_>) {
    let Some(s) = app.editor.open.as_ref().and_then(|o| o.texts.get(&id)).cloned() else { return };
    let by_hand = app.editor.panel.restyled.1.contains(&format!("{}#size", s.path));
    let mut from = textstyle::plain_tag(&t.name);
    let unstyled = textstyle::differs(s.as_text(), &from, names, None) == Differs::default();
    let sized = unstyled && !by_hand;
    from.size = if sized { serde_json::json!(s.size) } else { serde_json::json!("auto") };
    let changes = [Some(&from), was].map(|old| old.map(|old| textstyle::tag_change(old, t, names)));
    for c in changes.iter().flatten() {
        if let Err(e) = app.editor.follow_change(id, c) {
            log::warn!("a tag's text: {e}");
        }
    }
    if sized
        && s.form() != TextForm::Point
        && let Some(pt) = t.size.as_f64()
        && let Err(e) = app.editor.fit_text_in_step(id, pt)
    {
        log::warn!("a tag's text: {e}");
    }
    touched_by_hand(app, &s.path, false);
}

/// A tag's name written in the guion on a placed entry, or taken off it: its text follows, as this person's change (the
/// server is told it has its look). Each frame while what's typed hasn't been written: only what the server's entries don't
/// say yet, once.
fn typed_tags(app: &mut CapikomaApp) {
    if app.state.pg.guion.pending.is_none() {
        if !app.editor.panel.typed_tags.is_empty() {
            app.editor.panel.typed_tags.clear();
        }
        return;
    }
    let tags = app.state.pg.tags().to_vec();
    let of = |n: &str| tags.iter().find(|t| guion::norm_tag(&t.name) == guion::norm_tag(n)).cloned();
    let g = &app.state.pg.guion;
    let sp = g.spans(&tags);
    let mut now: Vec<(String, Tag, Option<Tag>)> = vec![];
    for (k, e) in sp.entries.iter().enumerate() {
        let Some(srv) = g.server(&sp, k) else { continue };
        let (Some(layer), Some(new)) = (srv.layer.clone(), of(&e.tag_name)) else { continue };
        if guion::norm_tag(&srv.tag) != guion::norm_tag(&e.tag_name) {
            now.push((layer, new, of(&srv.tag)));
        }
    }
    let seen: Vec<String> = now.iter().map(|(l, t, _)| format!("{l}\n{}", t.name)).collect();
    let fresh: Vec<&(String, Tag, Option<Tag>)> = now.iter().zip(&seen).filter(|(_, k)| !app.editor.panel.typed_tags.contains(*k)).map(|(x, _)| x).collect();
    if !fresh.is_empty() {
        let (f, g) = names_owned(app);
        let names = Names { families: &f, faces: &g };
        app.editor.begin_step();
        for (layer, t, was) in &fresh {
            let id = app.editor.open.as_ref().and_then(|o| o.texts.iter().find(|(_, s)| s.path == *layer).map(|(id, _)| *id));
            if let Some(id) = id {
                takes_tag(app, id, t, was.as_ref(), names);
            }
        }
        app.editor.end_step();
        app.state.pg.guion.keep_look = true;
    }
    app.editor.panel.typed_tags = seen.into_iter().collect();
}

/// What the person sees said when others follow what they did.
fn say_followers(app: &mut CapikomaApp, name: &str, n: usize) {
    if n > 0 {
        let who = if n == 1 { "1 texto más la sigue".to_string() } else { format!("{n} textos más la siguen") };
        app.state.toast(format!("{name}: {who} en esta página"), false);
    }
}

/// A tag's new style: kept here at once, the page's texts that follow it follow, the work's other pages through the server.
/// One Ctrl+Z brings all of it back.
fn update_tag(app: &mut CapikomaApp, old: &Tag, new: Tag, work: &str) {
    update_tag_with(app, old, new, work, |_| {});
}

/// [`update_tag`] with what `inside` does in the same Ctrl+Z.
fn update_tag_with(app: &mut CapikomaApp, old: &Tag, new: Tag, work: &str, inside: impl FnOnce(&mut CapikomaApp)) {
    let (f, g) = names_owned(app);
    let names = Names { families: &f, faces: &g };
    let change = textstyle::tag_change(old, &new, names);
    let back = textstyle::tag_change(&new, old, names);
    let before = app.state.pg.tags().to_vec();
    let mut after = before.clone();
    if let Some(t) = after.iter_mut().find(|t| t.name == old.name) {
        *t = new.clone();
    }
    let ids = texts_with_tag(app, &old.name);
    let was = app.editor.history_pos();
    app.editor.begin_step();
    inside(app);
    for id in ids {
        if let Err(e) = app.editor.follow_change(id, &change) {
            log::warn!("a tag's text: {e}");
        }
    }
    app.editor.end_step_kept(was);
    app.editor.panel.follow_later(&old.name, change.clone());
    let at = app.editor.history_state();
    let (name, lit) = (old.name.clone(), app.editor.panel.lit.clone());
    app.editor.panel.tag_step(TagStep {
        at,
        undo: TagSide { tags: Some(before), follow: Some((name.clone(), back)), retag: vec![], lit: Some(lit.clone()) },
        redo: TagSide { tags: Some(after.clone()), follow: Some((name, change)), retag: vec![], lit: Some(lit) },
        done: true,
    });
    match app.state.pg.tags.as_mut() {
        Some((_, list)) => *list = after,
        None => app.state.pg.tags = Some((work.to_string(), after)),
    }
    app.editor.panel.save_tags_soon(work, None);
    let client = app.client.clone();
    if !new.font.is_empty() {
        let file = new.font.trim_start_matches("fonts/").to_string();
        let ctx = app.editor.panel.ctx.clone();
        if let Some(ctx) = ctx {
            app.editor.panel.fetch_font(&client, &ctx, &file);
        }
    }
}

/// The offer: the tag takes this style. A text's size stays out of it unless it was changed by hand on a tag that says one.
fn do_update(app: &mut CapikomaApp, lang: &str, on: &On) {
    let (Some(t), work) = (on.tag.clone(), work_of(app)) else { return };
    used("tag_update");
    let look = app.editor.text_look(lang);
    let (f, g) = names_owned(app);
    let mut new = textstyle::tag_with_look(&t, &look, Names { families: &f, faces: &g });
    let by_hand = match &on.target {
        Target::Texts(ids) => {
            let path = ids.first().and_then(|id| app.editor.open.as_ref()?.texts.get(id).map(|s| s.path.clone())).unwrap_or_default();
            app.editor.panel.restyled.1.contains(&format!("{path}#size")) && t.size.as_f64().is_some()
        }
        _ => true,
    };
    if !by_hand {
        new.size = t.size.clone();
    }
    update_tag(app, &t, new, &work);
    if matches!(on.target, Target::Next) {
        app.editor.panel.next = None;
    }
    let others = texts_with_tag(app, &t.name).len().saturating_sub(usize::from(matches!(on.target, Target::Texts(_))));
    say_followers(app, &t.name, others);
}

/// Where Buscar fuente's choice is saved.
pub enum SaveTo {
    New(String),
    Update(String),
}

/// Buscar fuente's choice: `look` on what's selected or the next text, the tag saved by the same path as Guardar en and
/// Nueva etiqueta; one Ctrl+Z. `file`: its font's. `whole`: the tag takes the whole look, else only the font. The tag's size
/// stays what it was (a new one's follows the raw's letters): one zone's letters don't say a work's.
pub fn choose_look(app: &mut CapikomaApp, lang: &str, apply: bool, look: &Look, file: Option<&str>, save: Option<(SaveTo, bool)>) {
    let target = app.editor.target(lang);
    let old = app.editor.text_look(lang);
    let on_text = {
        let look = look.clone();
        let target = target.clone();
        move |app: &mut CapikomaApp| {
            if !apply {
                return;
            }
            let (ids, range) = match &target {
                Target::Next => {
                    app.editor.panel.next = Some(look.clone());
                    return;
                }
                Target::Words(id, r) => (vec![*id], Some(*r)),
                Target::Texts(ids) => (ids.clone(), None),
            };
            if let Err(e) = app.editor.look_on(&ids, range, &old, &look, "font-find") {
                app.state.toast(format!("No se pudo aplicar la fuente: {e}"), true);
            }
        }
    };
    let (f, g) = names_owned(app);
    let names = Names { families: &f, faces: &g };
    let tagged = |t: &Tag, whole: bool| {
        let mut new = if whole { textstyle::tag_with_look(t, look, names) } else { t.clone() };
        if let Some(file) = file {
            new.font = file.to_string();
        }
        new.size = t.size.clone();
        new.soft_font = None;
        new
    };
    let work = work_of(app);
    match save {
        None => {
            let was = app.editor.history_pos();
            app.editor.begin_step();
            on_text(app);
            app.editor.end_step_kept(if matches!(target, Target::Next) { usize::MAX } else { was });
        }
        Some((SaveTo::Update(name), whole)) => {
            used("tag_update");
            let Some(t) = app.state.pg.tags().iter().find(|t| t.name == name).cloned() else { return };
            let new = tagged(&t, whole);
            update_tag_with(app, &t, new, &work, on_text);
            if matches!(target, Target::Next) {
                app.editor.panel.next = None;
            }
            let n = texts_with_tag(app, &name).len();
            say_followers(app, &name, n);
        }
        Some((SaveTo::New(name), whole)) => {
            used("tag_save");
            let here = on(app, lang);
            let base = Tag {
                name: name.clone(),
                role: here.tag.as_ref().map_or_else(|| "dialogue".to_string(), |t| t.role.clone()),
                size: serde_json::json!("auto"),
                ..Tag::default()
            };
            let tag = tagged(&base, whole);
            // (not applied: what's selected keeps its tag, the new one is for the next text)
            let on_it = if apply { here } else { On { target: Target::Next, tag: here.tag, differs: here.differs } };
            new_tag_with(app, &name, &on_it, tag, on_text);
        }
    }
}

/// The work's fonts, as families: its tags' and the page's texts'.
pub fn work_families(app: &CapikomaApp) -> Vec<String> {
    let (f, _) = names_owned(app);
    let mut out: Vec<String> = tags_here(app).iter().filter_map(|t| f.get(t.font.trim_start_matches("fonts/")).cloned()).collect();
    if let Some(o) = app.editor.open.as_ref() {
        out.extend(o.texts.values().flat_map(|s| s.runs.iter()).filter_map(|r| r.keys.get("font").and_then(|v| v.as_str()).map(str::to_string)));
    }
    out.sort();
    out.dedup();
    out
}

/// How many of the page's texts follow tag `name`.
pub fn followers(app: &CapikomaApp, name: &str) -> usize {
    texts_with_tag(app, name).len()
}

/// The offer: this text, or these words, drop what differs; one Ctrl+Z.
fn do_back(app: &mut CapikomaApp, on: &On) {
    let Some(t) = on.tag.clone() else { return };
    used("tag_back");
    match &on.target {
        Target::Next => app.editor.panel.next = None,
        Target::Words(id, r) => apply_tag_to(app, &[*id], Some(*r), &t, false, false),
        Target::Texts(ids) => {
            let ids = ids.clone();
            apply_tag_to(app, &ids, None, &t, false, false);
        }
    }
}

/// `ids` (or those words) take tag `t`'s style. `size`: its size too, when it says one. `retags`: the guion says it now.
fn apply_tag_to(app: &mut CapikomaApp, ids: &[u64], part: Option<[usize; 2]>, t: &Tag, size: bool, retags: bool) {
    let (f, g) = names_owned(app);
    let names = Names { families: &f, faces: &g };
    let plans: Vec<(u64, textstyle::Restyle)> = ids
        .iter()
        .filter_map(|id| {
            let s = app.editor.open.as_ref()?.texts.get(id)?;
            Some((*id, textstyle::to_tag(s.as_text(), t, names, part, size)))
        })
        .collect();
    let was = app.editor.history_pos();
    app.editor.begin_step();
    for (id, plan) in &plans {
        if let Err(e) = app.editor.run_restyle(*id, plan) {
            app.state.toast(format!("No se pudo cambiar el texto: {e}"), true);
        }
    }
    let side = |app: &CapikomaApp, name: Option<&str>| -> Vec<(String, String)> {
        ids.iter()
            .filter_map(|id| {
                let path = app.editor.open.as_ref()?.texts.get(id)?.path.clone();
                let n = name.map_or_else(|| tag_of_path(app, &path).map_or(textstyle::DEFAULT_TAG.to_string(), |t| t.name.clone()), str::to_string);
                Some((path, n))
            })
            .collect()
    };
    if retags {
        let (undo, redo) = (side(app, None), side(app, Some(&t.name)));
        let changed = undo != redo;
        app.editor.end_step_kept(if changed { was } else { usize::MAX });
        for (path, name) in &redo {
            retag(app, path, name);
        }
        if changed {
            let at = app.editor.history_state();
            app.editor.panel.tag_step(TagStep {
                at,
                undo: TagSide { retag: undo, ..TagSide::default() },
                redo: TagSide { retag: redo, ..TagSide::default() },
                done: true,
            });
        }
    } else {
        app.editor.end_step();
    }
    for id in ids {
        let path = app.editor.open.as_ref().and_then(|o| o.texts.get(id)).map(|s| s.path.clone());
        if let Some(path) = path {
            touched_by_hand(app, &path, false);
        }
    }
}

/// A chip clicked: a text takes its tag and its style, what it had of its own dropped (every text selected); words take its
/// style; on nothing, the next text's tag. Its font was fetched with the panel: nothing to wait for.
fn chip_clicked(app: &mut CapikomaApp, lang: &str, t: &Tag) {
    used("tag_chip");
    match app.editor.target(lang) {
        Target::Next => {
            app.editor.panel.lit = Some(t.name.clone());
            app.editor.panel.next = None;
        }
        Target::Words(id, r) => apply_tag_to(app, &[id], Some(r), t, false, false),
        Target::Texts(ids) => apply_tag_to(app, &ids, None, t, true, true),
    }
}

/// A new tag with what the inspector shows: the text selected goes on it; with nothing selected, the next text does.
fn new_tag(app: &mut CapikomaApp, lang: &str, name: &str, on: &On) {
    used("tag_save");
    let (f, g) = names_owned(app);
    let names = Names { families: &f, faces: &g };
    let look = app.editor.text_look(lang);
    let base = Tag { name: name.to_string(), role: on.tag.as_ref().map_or_else(|| "dialogue".to_string(), |t| t.role.clone()), ..Tag::default() };
    let tag = textstyle::tag_with_look(&base, &look, names);
    new_tag_with(app, name, on, tag, |_| {});
}

/// The new tag `tag` on what `on` says, with what `inside` does in the same Ctrl+Z.
fn new_tag_with(app: &mut CapikomaApp, name: &str, on: &On, tag: Tag, inside: impl FnOnce(&mut CapikomaApp)) {
    let work = work_of(app);
    let (f, g) = names_owned(app);
    let names = Names { families: &f, faces: &g };
    let before = app.state.pg.tags().to_vec();
    let mut after = before.clone();
    after.push(tag.clone());
    let was = app.editor.history_pos();
    let lit_before = app.editor.panel.lit.clone();
    app.editor.begin_step();
    inside(app);
    let mut retags = (vec![], vec![]);
    // (the texts whose entries already say this name had no tag until now)
    let plain = textstyle::plain_tag(name);
    let change = textstyle::tag_change(&plain, &tag, names);
    let chosen = if let Target::Texts(ids) = &on.target { ids.clone() } else { vec![] };
    let was_default = before.iter().find(|t| guion::norm_tag(&t.name) == guion::norm_tag(textstyle::DEFAULT_TAG)).cloned();
    let followers: Vec<u64> = texts_saying(app, name).into_iter().filter(|id| !chosen.contains(id)).collect();
    for id in &followers {
        takes_tag(app, *id, &tag, was_default.as_ref(), names);
    }
    if let Target::Texts(ids) = &on.target {
        for id in ids {
            let plan = app.editor.open.as_ref().and_then(|o| o.texts.get(id)).map(|s| textstyle::to_tag(s.as_text(), &tag, names, None, false));
            if let Some(plan) = plan.filter(|_| ids.len() > 1)
                && let Err(e) = app.editor.run_restyle(*id, &plan)
            {
                log::warn!("a new tag's text: {e}");
            }
            if let Some(path) = app.editor.open.as_ref().and_then(|o| o.texts.get(id)).map(|s| s.path.clone()) {
                let old = tag_of_path(app, &path).map_or(textstyle::DEFAULT_TAG.to_string(), |t| t.name.clone());
                retags.0.push((path.clone(), old));
                retags.1.push((path, name.to_string()));
            }
        }
    }
    app.editor.end_step_kept(was);
    let at = app.editor.history_state();
    let is_next = matches!(on.target, Target::Next);
    let lit_after = if is_next { Some(name.to_string()) } else { lit_before.clone() };
    let back = textstyle::tag_change(&tag, &plain, names);
    app.editor.panel.follow_later(name, change.clone());
    app.editor.panel.tag_step(TagStep {
        at,
        undo: TagSide { tags: Some(before), follow: Some((name.to_string(), back)), retag: retags.0, lit: Some(lit_before) },
        redo: TagSide { tags: Some(after.clone()), follow: Some((name.to_string(), change)), retag: retags.1.clone(), lit: Some(lit_after.clone()) },
        done: true,
    });
    match app.state.pg.tags.as_mut() {
        Some((_, list)) => *list = after,
        None => app.state.pg.tags = Some((work.clone(), after)),
    }
    for (path, n) in &retags.1 {
        retag(app, path, n);
    }
    if is_next {
        app.editor.panel.lit = lit_after;
        app.editor.panel.next = None;
    }
    app.editor.panel.save_tags_soon(&work, None);
    say_followers(app, name, followers.len());
}

/// Text `path`'s entry in the guion says tag `name` now (its line's `TAG:`, the only place that says a text's tag). A text
/// with no entry has none to say the default; for another tag it gets one at the guion's end, linked to it.
fn retag(app: &mut CapikomaApp, path: &str, name: &str) {
    let tags = app.state.pg.tags().to_vec();
    let lang = app.state.pg.guion.lang.clone();
    if !path.starts_with(&format!("lang_{lang}/")) {
        return;
    }
    let g = &mut app.state.pg.guion;
    let names: Vec<String> = tags.iter().map(|t| t.name.clone()).collect();
    g.said_tags.clone_from(&names);
    g.keep_look = true;
    let Some(k) = g.entries.iter().position(|e| e.layer.as_deref() == Some(path)) else {
        if guion::norm_tag(name) == guion::norm_tag(textstyle::DEFAULT_TAG) {
            return;
        }
        let Some(words) =
            app.editor.open.as_ref().and_then(|o| o.texts.values().find(|s| s.path == path)).map(|s| s.text.split_whitespace().collect::<Vec<_>>().join(" "))
        else {
            return;
        };
        let g = &mut app.state.pg.guion;
        let sep = if g.text.trim().is_empty() { "" } else { "\n\n" };
        g.text = format!("{}{sep}{name}: {words}", g.text.trim_end());
        g.entries.push(crate::api::ScriptEntry {
            tag: name.to_string(),
            text: words.clone(),
            layer: Some(path.to_string()),
            styled: true,
            ..Default::default()
        });
        g.link_new.push((words, path.to_string()));
        app.state.guion_typed();
        return;
    };
    let sp = guion::spans(&g.text, &names);
    let Some(e) = sp.entries.get(k) else { return };
    let new = match &e.tag {
        Some(r) => format!("{}{}{}", &g.text[..r.start], name, &g.text[r.end..]),
        None => format!("{}{}: {}", &g.text[..e.start], name, &g.text[e.start..]),
    };
    g.text = new;
    g.entries[k].tag = name.to_string();
    app.state.guion_typed();
}

/// The page's texts in the guion's language that have words: how many (a page lettered without a guion has some).
pub fn texts_without_guion(app: &CapikomaApp) -> usize {
    let g = &app.state.pg.guion;
    if !g.loaded || !g.text.trim().is_empty() {
        return 0;
    }
    app.editor.open.as_ref().map_or(0, |o| crate::replica::in_order(&o.texts, &g.lang).len())
}

/// Hacer el guion con los textos: an empty guion written from the page's texts in reading order, one entry each with
/// its own line breaks, each linked to its text (the same way a retag links a text that had no entry).
pub fn guion_from_texts(app: &mut CapikomaApp) {
    let lang = app.state.pg.guion.lang.clone();
    let Some(open) = app.editor.open.as_ref() else { return };
    let texts: Vec<(String, String)> = crate::replica::in_order(&open.texts, &lang)
        .into_iter()
        .map(|(_, s)| (s.path.clone(), s.text.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n")))
        .collect();
    let g = &mut app.state.pg.guion;
    if texts.is_empty() || !g.text.trim().is_empty() {
        return;
    }
    g.text = texts.iter().map(|(_, w)| w.as_str()).collect::<Vec<_>>().join("\n\n");
    for (path, words) in texts {
        g.entries.push(crate::api::ScriptEntry { tag: textstyle::DEFAULT_TAG.to_string(), text: words.clone(), layer: Some(path.clone()), ..Default::default() });
        g.link_new.push((words, path));
    }
    app.state.guion_typed();
}

/// A small number field.
pub fn number(
    ui: &mut egui::Ui,
    v: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    speed: f64,
    width: f32,
    (tip, label): (&str, &str),
    zero: Option<&'static str>,
) -> egui::Response {
    let quiet = zero.is_some() && *v <= 0.0;
    let mut d = egui::DragValue::new(v).range(range).speed(speed).max_decimals(1);
    if let Some(z) = zero {
        d = d.custom_formatter(move |n, _| if n <= 0.0 { z.to_string() } else { format!("{}", (n * 10.0).round() / 10.0) });
        // (its digits deleted say the same as its zero: otherwise an empty field goes back to what it had)
        d = d.custom_parser(|t| {
            let t = t.trim().replace(',', ".");
            if t.is_empty() || t.eq_ignore_ascii_case("auto") { Some(0.0) } else { t.parse::<f64>().ok() }
        });
    }
    // (its own slot: the row's centre line whatever came before it)
    let (slot, _) = ui.allocate_exact_size(Vec2::new(width, SEG_H), egui::Sense::hover());
    // (and it stays in it: a DragValue grows to the spacing's size, over what's beside it)
    let r = ui
        .scope_builder(egui::UiBuilder::new().max_rect(slot), |ui| {
            let sp = ui.spacing_mut();
            sp.interact_size = Vec2::new(width, SEG_H);
            // (its height is the slot's, whatever it says: all on the same line)
            sp.button_padding = Vec2::new(2.0, 0.0);
            if quiet {
                ui.visuals_mut().override_text_color = Some(theme::muted());
            }
            ui.put(slot, d)
        })
        .inner;
    let name = label.to_string();
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::SpinButton, true, &name));
    in_sight(&r);
    r.on_hover_text(tip)
}

/// Reached by Tab with the block scrolled: in sight.
pub fn in_sight(r: &egui::Response) {
    if r.gained_focus() {
        r.scroll_to_me(None);
    }
}

/// A colour's square: its colour, one click from its picker. `hollow`: an outline's, a ring of that colour.
fn swatch(ui: &mut egui::Ui, c: [u8; 3], name: &str, tip: &str, hollow: bool, on: bool) -> egui::Response {
    let (rect, r) = ui.allocate_exact_size(Vec2::new(SWATCH_W, SEG_H), egui::Sense::click());
    in_sight(&r);
    let inner = rect.shrink2(Vec2::new(2.0, 3.0));
    let col = Color32::from_rgb(c[0], c[1], c[2]);
    let corners = CornerRadius::same(3);
    if hollow && !on {
        // (none: empty, crossed)
        ui.painter().rect(inner, corners, Color32::TRANSPARENT, Stroke::new(1.0, theme::line2()), egui::StrokeKind::Outside);
        ui.painter().line_segment([inner.left_bottom(), inner.right_top()], Stroke::new(1.5, theme::muted()));
    } else if hollow {
        ui.painter().rect(inner, corners, col, Stroke::new(1.0, theme::line2()), egui::StrokeKind::Outside);
        let hole = inner.shrink(5.0);
        ui.painter().rect(hole, CornerRadius::same(1), theme::panel(), Stroke::new(1.0, theme::line2()), egui::StrokeKind::Outside);
    } else {
        ui.painter().rect(inner, corners, col, Stroke::new(1.0, theme::line2()), egui::StrokeKind::Outside);
    }
    theme::ring(ui, &r);
    let label = name.to_string();
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
    r.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A group of icon buttons tight enough for the panel's one row: (icon, what it's called, on). -> the one clicked.
pub(super) fn icons_group(ui: &mut egui::Ui, items: &[(&str, &str, bool)]) -> Option<usize> {
    let mut clicked = None;
    let frame = egui::Frame::new().fill(theme::panel2()).stroke(Stroke::new(1.0, theme::line2())).corner_radius(CornerRadius::same(theme::radius()));
    // (in a right-to-left row they're laid from the last: they still read left to right)
    let rtl = ui.layout().main_dir() == egui::Direction::RightToLeft;
    let order: Vec<usize> = if rtl { (0..items.len()).rev().collect() } else { (0..items.len()).collect() };
    frame.show(ui, |ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.horizontal(|ui| {
            for i in order {
                let (icon, tip, on) = &items[i];
                let (rect, r) = ui.allocate_exact_size(Vec2::new(ICON_W, SEG_H - 2.0), egui::Sense::click());
                in_sight(&r);
                if *on {
                    ui.painter().rect_filled(rect.shrink(1.0), CornerRadius::same(theme::radius().saturating_sub(2)), theme::raise2());
                } else if r.hovered() {
                    ui.painter().rect_filled(rect.shrink(1.0), CornerRadius::same(theme::radius().saturating_sub(2)), theme::raise());
                }
                let at = egui::Rect::from_center_size(rect.center(), Vec2::splat(14.0));
                theme::icon(icon, 14.0, if *on { theme::text() } else { theme::muted() }).paint_at(ui, at);
                theme::ring(ui, &r);
                let name = tip.to_string();
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
                if r.on_hover_text(*tip).clicked() {
                    clicked = Some(i);
                }
            }
        });
    });
    clicked
}

/// What's left for a row's start, with a group at its end as wide as it was last frame.
pub fn end_room(ui: &egui::Ui, salt: &str) -> f32 {
    let last: f32 = ui.ctx().data(|d| d.get_temp(ui.scope_id().with(("row-end", salt)))).unwrap_or(100.0);
    (ui.available_width() - last - ui.spacing().item_spacing.x).max(0.0)
}

/// The group's width, for the next frame's [`end_room`].
pub fn end_keep(ui: &egui::Ui, salt: &str, width: f32) {
    let id = ui.scope_id().with(("row-end", salt));
    let was: Option<f32> = ui.ctx().data(|d| d.get_temp(id));
    // (never shown laid by the old width: a group wider than it was takes the panel past its edge, and the panel takes the page with it)
    if was.is_none_or(|w| (w - width).abs() > 0.5) {
        ui.ctx().request_discard("the end of a row changed its width");
    }
    ui.ctx().data_mut(|d| d.insert_temp(id, width));
}

/// A row of the block ends here: where it may be cut when it scrolls.
pub fn row_ends(app: &mut CapikomaApp, ui: &egui::Ui) {
    let r = ui.min_rect();
    app.editor.panel.block_rows.push(r.height());
}

/// A part of the block's name, in its left column (a short window: no column).
fn section_label(compact: bool, ui: &mut egui::Ui, words: &str) {
    if compact {
        return;
    }
    let (rect, _) = ui.allocate_exact_size(Vec2::new(LABEL_W, SEG_H), egui::Sense::hover());
    ui.painter().text(egui::pos2(rect.left(), rect.center().y), egui::Align2::LEFT_CENTER, words, egui::FontId::proportional(theme::fs_xs()), theme::muted());
}

/// A row's second label, in a column of its own: the widest of them sets it, so their controls line up too.
fn second_label(compact: bool, ui: &mut egui::Ui, words: &str) {
    if compact {
        return;
    }
    let font = egui::FontId::proportional(theme::fs_xs());
    let w =
        ["Interlineado", "Contorno"].map(|t| ui.painter().layout_no_wrap(t.to_string(), font.clone(), theme::muted()).size().x).into_iter().fold(0.0, f32::max);
    // (painted: the control beside it carries the name)
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w.ceil(), SEG_H), egui::Sense::hover());
    ui.painter().text(egui::pos2(rect.left(), rect.center().y), egui::Align2::LEFT_CENTER, words, font, theme::muted());
}

/// One row of the text's block, under the left column.
pub fn block_row<R>(compact: bool, ui: &mut egui::Ui, h: f32, section: &str, f: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), h), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.set_min_height(h);
        ui.spacing_mut().item_spacing.x = 4.0;
        section_label(compact, ui, section);
        f(ui)
    })
    .inner
}

/// Why a gradient or a shadow can't be on words.
const WHOLE_TEXT: &str = "Es de todo el texto: selecciona el texto, no unas palabras";

/// The tags the pickers go by: Configuración's when a tag is open there, else the open page's.
fn tags_here(app: &CapikomaApp) -> std::borrow::Cow<'_, [Tag]> {
    if app.worktags.active() { std::borrow::Cow::Borrowed(app.worktags.tags()) } else { app.state.pg.tags() }
}

/// The recent colours and the work's (its tags' fills, gradients and outlines), for the pickers.
pub(super) fn color_lists(app: &CapikomaApp) -> (Vec<[u8; 3]>, Vec<[u8; 3]>) {
    let mut work: Vec<[u8; 3]> = vec![];
    let mut add = |h: &str| {
        if let Some(c) = guion::rgb(h)
            && !work.contains(&c)
        {
            work.push(c);
        }
    };
    let tags = tags_here(app);
    for t in tags.iter() {
        add(&t.color);
        if t.stroke.width > 0.0 {
            add(&t.stroke.color);
        }
        for (_, h) in t.gradient.iter().flat_map(|g| &g.stops) {
            add(h);
        }
        if let Some(s) = &t.shadow {
            add(&s.color);
        }
    }
    (app.state.prefs.recent_colors.clone(), work)
}

/// A colour settled on in a picker: the first of the recent ones, on every page and next time.
pub(super) fn color_settled(app: &mut CapikomaApp, c: [u8; 3]) {
    super::color::remember(&mut app.state.prefs.recent_colors, c);
    app.keep_prefs();
}

/// A new shadow: the hard one a title takes, down and to the right, far as its letters ask.
fn first_shadow(size: f32) -> Shadow {
    Shadow { color: "#000000".into(), opacity: 100.0, angle: 135.0, distance: (size * 0.08).max(2.0).round(), blur: 0.0, spread: 0.0 }
}

/// Sombra: on or off and its colour on the row, near Relleno and Contorno; on, what it needs, each with its name.
pub fn shadow_rows(app: &mut CapikomaApp, ui: &mut egui::Ui, on_what: &Edits<'_>, look: &Look, words: bool) {
    let compact = app.editor.panel.compact;
    let on = look.shadow.is_some();
    let sh = look.shadow.clone().unwrap_or_else(|| first_shadow(look.size));
    let rgb = guion::rgb(&sh.color).unwrap_or([0, 0, 0]);
    let field = |ui: &mut egui::Ui, name: &'static str, v: &mut f32, range: std::ops::RangeInclusive<f32>, tip: &str, w: f32| {
        if !compact {
            // (painted: the control beside it carries the name)
            let font = egui::FontId::proportional(theme::fs_xs());
            let g = ui.painter().layout_no_wrap(name.to_string(), font, theme::muted());
            let (rect, _) = ui.allocate_exact_size(Vec2::new(g.size().x.ceil(), SEG_H), egui::Sense::hover());
            ui.painter().galley(egui::pos2(rect.left(), rect.center().y - g.size().y / 2.0), g, theme::muted());
        }
        number(ui, v, range, 0.25, w, (tip, name), None).changed()
    };
    block_row(compact, ui, ROW_H, "Sombra", |ui| {
        if words {
            ui.add_enabled_ui(false, |ui| swatch(ui, rgb, "Sombra", WHOLE_TEXT, true, false));
            return;
        }
        let r = swatch(ui, rgb, "Sombra", if on { "Color de la sombra" } else { "Sin sombra: clic para ponerle una" }, !on, on);
        if !on && r.clicked() {
            edit_look(app, on_what, "shadow_on", |l| l.shadow = Some(sh.clone()));
        }
        if !on {
            ui.add_space(2.0);
            ui.label(RichText::new("Sin sombra").size(theme::fs_xs()).color(theme::muted()));
            return;
        }
        let (recent, work) = color_lists(app);
        let keys = !app.editor.writing();
        let none = Some(("Sin sombra", "Quitar la sombra. Ctrl+Z la trae de vuelta"));
        let out = super::color::popup(&r, super::color::Ask { which: "text-shadow", now: rgb, none, fill: None, recent: &recent, work: &work, keys });
        if let Some(c) = out.color {
            edit_look(app, on_what, "shadow_color", |l| l.shadow = Some(Shadow { color: hex(c), ..sh.clone() }));
        }
        if out.none {
            edit_look(app, on_what, "shadow_off", |l| l.shadow = None);
        }
        if let Some(c) = out.settled {
            color_settled(app, c);
        }
        let (mut angle, mut dist) = (sh.angle, sh.distance);
        if field(ui, "Ángulo", &mut angle, -180.0..=180.0, "De dónde viene la luz: 135 la echa abajo y a la derecha", 42.0) {
            edit_look(app, on_what, "shadow_angle", |l| l.shadow = Some(Shadow { angle, ..sh.clone() }));
        }
        if field(ui, "Distancia", &mut dist, 0.0..=500.0, "Cuánto se separa de las letras, en px", 42.0) {
            edit_look(app, on_what, "shadow_distance", |l| l.shadow = Some(Shadow { distance: dist, ..sh.clone() }));
        }
    });
    row_ends(app, ui);
    if !on || words {
        return;
    }
    block_row(compact, ui, ROW_H, "", |ui| {
        let (mut blur, mut spread, mut opacity) = (sh.blur, sh.spread, sh.opacity);
        if field(ui, "Desenfoque", &mut blur, 0.0..=250.0, "Cuánto se difumina su borde, en px. 0: un borde duro", 40.0) {
            edit_look(app, on_what, "shadow_blur", |l| l.shadow = Some(Shadow { blur, ..sh.clone() }));
        }
        let tip = if sh.blur > 0.0 {
            "Cuánto del desenfoque queda sólido, en %"
        } else {
            "Cuánto del desenfoque queda sólido, en %. Sin desenfoque no cambia nada"
        };
        if field(ui, "Extensión", &mut spread, 0.0..=100.0, tip, 40.0) {
            edit_look(app, on_what, "shadow_spread", |l| l.shadow = Some(Shadow { spread, ..sh.clone() }));
        }
        if field(ui, "Opacidad", &mut opacity, 0.0..=100.0, "Cuánto se ve, en %. 100: sólida", 40.0) {
            edit_look(app, on_what, "shadow_opacity", |l| l.shadow = Some(Shadow { opacity, ..sh.clone() }));
        }
    });
    row_ends(app, ui);
}

/// Relleno and Contorno on one row.
pub fn colors_row(app: &mut CapikomaApp, ui: &mut egui::Ui, on: &Edits<'_>, look: &Look, words: bool) {
    let compact = app.editor.panel.compact;
    block_row(compact, ui, ROW_H, "Relleno", |ui| {
        let rgb = guion::rgb(&look.color).unwrap_or([0, 0, 0]);
        let r = swatch(
            ui,
            rgb,
            "Color",
            if look.gradient.is_some() { "Relleno del texto: un degradado" } else { "Relleno del texto: un color o un degradado" },
            false,
            true,
        );
        if let Some(g) = &look.gradient {
            super::color::paint_stops(ui.painter(), r.rect.shrink2(Vec2::new(2.0, 3.0)), &g.stops);
        }
        let (recent, work) = color_lists(app);
        let keys = !app.editor.writing();
        let fill = if words { Err(WHOLE_TEXT) } else { Ok(look.gradient.as_ref()) };
        let out =
            super::color::popup(&r, super::color::Ask { which: "text-color", now: rgb, none: None, fill: Some(fill), recent: &recent, work: &work, keys });
        if let Some(c) = out.color {
            edit_look(app, on, "color", |l| l.color = hex(c));
        }
        if let Some(g) = out.gradient {
            edit_look(app, on, "gradient", |l| l.gradient = g);
        }
        if let Some(c) = out.settled {
            color_settled(app, c);
        }
        // (the second column, as on the row above)
        if !compact {
            ui.add_space(FIRST_W - SWATCH_W);
        }
        second_label(compact, ui, "Contorno");
        let width = look.stroke.as_ref().map_or(0.0, |s| s.width);
        let out_rgb = look.stroke.as_ref().and_then(|s| guion::rgb(&s.color)).unwrap_or([255, 255, 255]);
        let r = swatch(
            ui,
            out_rgb,
            "Color de contorno",
            if width > 0.0 { "Color del contorno" } else { "Sin contorno: elige un color para ponerle uno" },
            true,
            width > 0.0,
        );
        let none = (width > 0.0).then_some(("Sin contorno", "Quitar el contorno. Ctrl+Z lo trae de vuelta"));
        let out = super::color::popup(&r, super::color::Ask { which: "text-outline", now: out_rgb, none, fill: None, recent: &recent, work: &work, keys });
        if let Some(c) = out.color {
            edit_look(app, on, "outline_color", |l| l.stroke = Some(Outline { width: if width > 0.0 { width } else { OUTLINE_START }, color: hex(c) }));
        }
        if out.none {
            edit_look(app, on, "outline_none", |l| l.stroke = None);
        }
        if let Some(c) = out.settled {
            color_settled(app, c);
        }
        let mut w = width;
        if number(ui, &mut w, 0.0..=100.0, 0.1, 44.0, ("Grosor del contorno, en px. 0: sin contorno", "Grosor del contorno"), Some("0")).changed() {
            edit_look(app, on, "outline_width", |l| l.stroke = (w > 0.0).then(|| Outline { width: w, color: hex(out_rgb) }));
        }
    });
    row_ends(app, ui);
}

/// A row's spacing as the block's rows have it, for `f`.
fn rows<R>(ui: &mut egui::Ui, f: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let spacing = std::mem::replace(&mut ui.spacing_mut().item_spacing.y, 3.0);
    // (a row is at least this high, whatever it holds)
    let row_h = std::mem::replace(&mut ui.spacing_mut().interact_size.y, SEG_H);
    let r = f(ui);
    ui.spacing_mut().item_spacing.y = spacing;
    ui.spacing_mut().interact_size.y = row_h;
    r
}

/// Estilo: the font alone on its row, its size, line spacing and the letter's own, its alignment and orientation, where its
/// lines wrap and its perspective.
pub fn style_rows(app: &mut CapikomaApp, ui: &mut egui::Ui, lang: &str) -> Vec<Cmd> {
    let mut cmds = vec![];
    let ctx = ui.ctx().clone();
    // (the box opens once its language is the live pane's and the canvas has the tool)
    if app.editor.panel.persp_wait.is_some() && app.editor.perspective_ready(lang) {
        app.editor.panel.persp_wait = None;
        app.editor.start_perspective(&ctx);
    }
    let look = app.editor.text_look(lang);
    let selected = app.editor.target_text(lang).map(|(id, _)| id);
    let is_next = matches!(app.editor.target(lang), Target::Next);
    let words = matches!(app.editor.target(lang), Target::Words(..));
    let compact = app.editor.panel.compact;
    rows(ui, |ui| {
        // ---- the font, alone, drawn in itself
        block_row(compact, ui, FONT_H, "Fuente", |ui| {
            let w = ui.available_width();
            if let Some(file) = font_button(app, ui, &look.font, &look.face, w, "font-text") {
                pick_font(app, &Edits::Text(lang), &file, &ctx);
            }
        });
        font_wheel_tick(app, &Edits::Text(lang), &ctx);
        row_ends(app, ui);
        // ---- size, line spacing, the letter's own
        block_row(compact, ui, ROW_H, "Tamaño", |ui| {
            let mut size = look.size;
            // (on the next text an automatic size can be said: like the raw's letters)
            let (range, zero, tip) = if is_next || size <= 0.0 {
                (0.0..=1296.0, Some("Auto"), "Tamaño del próximo texto, en pt. Auto: como las letras de la raw")
            } else {
                (1.0..=1296.0, None, "Tamaño, en pt: arrastra o escribe. No es de la etiqueta: cada texto tiene el suyo")
            };
            if number(ui, &mut size, range, 0.25, FIRST_W, (tip, "Tamaño"), zero).changed() {
                change(app, lang, "size", |l| l.size = size);
            }
            second_label(compact, ui, "Interlineado");
            let mut lead = look.leading.unwrap_or(0.0);
            if number(ui, &mut lead, 0.0..=2000.0, 0.25, SECOND_W, ("Interlineado, en pt. Auto: según el tamaño", "Interlineado"), Some("Auto")).changed() {
                change(app, lang, "leading", |l| l.leading = (lead > 0.0).then_some(lead));
            }
            match icons_group(ui, &[("bold", "Negrita", look.bold), ("italic", "Cursiva", look.italic), ("case-upper", "Versalitas: todo en mayúsculas", look.caps)]) {
                Some(0) => change(app, lang, "bold", |l| l.bold = !l.bold),
                Some(1) => change(app, lang, "italic", |l| l.italic = !l.italic),
                Some(2) => change(app, lang, "caps", |l| l.caps = !l.caps),
                _ => {}
            }
        });
        row_ends(app, ui);
        // ---- its alignment, and its letters side by side or one under another
        block_row(compact, ui, ROW_H, "Alineación", |ui| {
            let aligns: Vec<(&str, &str, bool)> = ALIGNS.iter().map(|(a, icon, tip)| (*icon, *tip, textstyle::align_is(&look.align, a))).collect();
            if let Some(i) = icons_group(ui, &aligns) {
                let a = ALIGNS[i].0.to_string();
                change(app, lang, "align", |l| l.align = a);
            }
            let v = look.extra.vertical;
            let items = [
                (Seg::Text("Horizontal"), if words { WHOLE_TEXT } else { "Horizontal: las letras una al lado de otra" }, !v),
                (Seg::Text("Vertical"), if words { WHOLE_TEXT } else { "Vertical: las letras una bajo otra, como un cartel o un SFX. La caja se pone a lo alto" }, v),
            ];
            ui.add_enabled_ui(!words, |ui| match theme::group_of(ui, &items, SEG_H) {
                Some(0) if v => turn(app, lang, false),
                Some(1) if !v => turn(app, lang, true),
                _ => {}
            });
        });
        row_ends(app, ui);
        // ---- where its lines wrap
        block_row(compact, ui, ROW_H, "Forma", |ui| {
            cmds.extend(shape_row(app, ui, lang, selected));
        });
        row_ends(app, ui);
        // ---- one text's style onto others: copied from one, pasted on those chosen after
        block_row(compact, ui, ROW_H + 2.0, "Copiar", |ui| copy_style_row(app, ui, lang, &look));
        row_ends(app, ui);
    });
    cmds
}

/// Copiar estilo takes the selected text's look (font, size, spacing, alignment, colour, outlines, shadow, glow); Pegar
/// estilo puts it on the texts chosen now, or on the words chosen, or on the next text. One Ctrl+Z.
fn copy_style_row(app: &mut CapikomaApp, ui: &mut egui::Ui, lang: &str, look: &textstyle::Look) {
    let target = app.editor.target(lang);
    let one = match &target {
        Target::Texts(ids) if ids.len() == 1 => Some(ids[0]),
        Target::Words(id, _) => Some(*id),
        _ => None,
    };
    let copy_off = match &target {
        Target::Next => Some("Selecciona el texto cuyo estilo quieres copiar"),
        Target::Texts(ids) if ids.len() > 1 => Some("Con varios textos elegidos: elige uno para copiar su estilo"),
        _ => None,
    };
    let from = app.editor.panel.style_copied.as_ref().map(|(_, w)| w.clone());
    let paste_off = if from.is_none() { Some("Copia antes el estilo de un texto") } else { None };
    let copy_tip = "Copia la fuente, el tamaño, el interlineado, la alineación, el color y los efectos de este texto";
    let paste_tip = match (&target, &from) {
        (Target::Texts(ids), Some(w)) if ids.len() > 1 => format!("Pone el estilo de «{w}» en los {} textos elegidos. Un Ctrl+Z", ids.len()),
        (Target::Next, Some(w)) => format!("El próximo texto toma el estilo de «{w}»"),
        (_, Some(w)) => format!("Pone el estilo de «{w}» en lo elegido. Un Ctrl+Z"),
        _ => String::new(),
    };
    let paste_label = match &target {
        Target::Texts(ids) if ids.len() > 1 => format!("Pegar estilo en {}", ids.len()),
        _ => "Pegar estilo".to_string(),
    };
    let items = vec![
        Btn::secondary("Copiar estilo").icon("copy").size(Size::Sm).tip(copy_tip).disabled(copy_off),
        Btn::secondary(&paste_label).icon("clipboard-paste").size(Size::Sm).tip(&paste_tip).disabled(paste_off),
    ];
    match theme::buttons(ui, items) {
        Some(0) if copy_off.is_none() => {
            used("style_copy");
            let words = one
                .and_then(|id| app.editor.open.as_ref()?.texts.get(&id))
                .map(|s| crate::ui::library::ellipsize(&s.as_text().text.split_whitespace().take(3).collect::<Vec<_>>().join(" "), 18))
                .unwrap_or_default();
            app.editor.panel.style_copied = Some((look.clone(), words.clone()));
            app.state.toast(format!("Estilo de «{words}» copiado: elige otros textos y Pegar estilo"), false);
        }
        Some(1) if paste_off.is_none() => paste_style(app, &target),
        _ => {}
    }
}

fn paste_style(app: &mut CapikomaApp, target: &Target) {
    let Some((look, _)) = app.editor.panel.style_copied.clone() else { return };
    used("style_paste");
    let (f, g) = names_owned(app);
    let names = Names { families: &f, faces: &g };
    let tag = textstyle::tag_with_look(&Tag { name: "estilo copiado".into(), ..Tag::default() }, &look, names);
    match target {
        Target::Next => app.editor.panel.next = Some(look),
        Target::Words(id, r) => apply_tag_to(app, &[*id], Some(*r), &tag, true, false),
        Target::Texts(ids) => {
            let ids = ids.clone();
            apply_tag_to(app, &ids, None, &tag, true, false);
        }
    }
}

/// The text to vertical or back: its letters one under another, and a box as tall as it was wide (the box turned to the
/// height, what Capishot's vertical lines fill), one Ctrl+Z.
fn turn(app: &mut CapikomaApp, lang: &str, vertical: bool) {
    let ids: Vec<u64> = match app.editor.target(lang) {
        Target::Texts(ids) => ids,
        _ => vec![],
    };
    app.editor.begin_step();
    change(app, lang, if vertical { "vertical" } else { "horizontal" }, |l| l.extra.vertical = vertical);
    for id in ids {
        if let Err(e) = app.editor.box_turned(id) {
            log::warn!("a vertical text's box: {e}");
        }
    }
    app.editor.end_step();
}

/// Color y efectos: its fill and outline, its opacity, then what fewer texts have, each one row while it's off: a second
/// outline, the shadow, an outer glow.
pub fn effect_rows(app: &mut CapikomaApp, ui: &mut egui::Ui, lang: &str) {
    let look = app.editor.text_look(lang);
    let words = matches!(app.editor.target(lang), Target::Words(..));
    let on = Edits::Text(lang);
    rows(ui, |ui| {
        colors_row(app, ui, &on, &look, words);
        opacity_row(app, ui, &on, &look, words);
        second_outline_row(app, ui, &on, &look, words);
        shadow_rows(app, ui, &on, &look, words);
        glow_row(app, ui, &on, &look, words);
    });
}

/// Opacidad: the whole text's, 0 to 100 (the layer's: its outlines and shadow with it).
pub fn opacity_row(app: &mut CapikomaApp, ui: &mut egui::Ui, on: &Edits<'_>, look: &Look, words: bool) {
    let compact = app.editor.panel.compact;
    block_row(compact, ui, ROW_H, "Opacidad", |ui| {
        let mut o = look.extra.opacity;
        ui.add_enabled_ui(!words, |ui| {
            let tip = if words { WHOLE_TEXT } else { "Cuánto se ve el texto, con su contorno y su sombra, en %. 100: entero" };
            if number(ui, &mut o, 0.0..=100.0, 0.5, FIRST_W, (tip, "Opacidad"), None).changed() {
                edit_look(app, on, "opacity", |l| l.extra.opacity = o.clamp(0.0, 100.0));
            }
        });
        ui.label(RichText::new("%").size(theme::fs_xs()).color(theme::muted()));
    });
    row_ends(app, ui);
}

/// Contorno 2: a second outline past the first, its colour and how far it goes past it. Only over a first one.
pub fn second_outline_row(app: &mut CapikomaApp, ui: &mut egui::Ui, on: &Edits<'_>, look: &Look, words: bool) {
    let compact = app.editor.panel.compact;
    block_row(compact, ui, ROW_H, "Contorno 2", |ui| {
        let first = look.stroke.as_ref().map_or(0.0, |s| s.width);
        let s2 = look.extra.stroke2.clone();
        let rgb = s2.as_ref().and_then(|s| guion::rgb(&s.color)).unwrap_or([0, 0, 0]);
        let off = if words {
            Some(WHOLE_TEXT)
        } else if first <= 0.0 {
            Some("Va por fuera del contorno: ponle primero un contorno")
        } else {
            None
        };
        if let Some(why) = off {
            ui.add_enabled_ui(false, |ui| swatch(ui, rgb, "Contorno 2", why, true, false));
            ui.label(RichText::new("Sin contorno 2").size(theme::fs_xs()).color(theme::muted())).on_hover_text(why);
            return;
        }
        let r = swatch(
            ui,
            rgb,
            "Contorno 2",
            if s2.is_some() { "Color del segundo contorno" } else { "Sin contorno 2: elige un color para ponerle uno, por fuera del primero" },
            true,
            s2.is_some(),
        );
        let (recent, work) = color_lists(app);
        let keys = !app.editor.writing();
        let none = s2.is_some().then_some(("Sin contorno 2", "Quitar el segundo contorno. Ctrl+Z lo trae de vuelta"));
        let out = super::color::popup(&r, super::color::Ask { which: "text-outline-2", now: rgb, none, fill: None, recent: &recent, work: &work, keys });
        let width = s2.as_ref().map_or(0.0, |s| s.width);
        if let Some(c) = out.color {
            edit_look(app, on, "outline2_color", |l| l.extra.stroke2 = Some(Outline { width: if width > 0.0 { width } else { OUTLINE_START * 2.0 }, color: hex(c) }));
        }
        if out.none {
            edit_look(app, on, "outline2_none", |l| l.extra.stroke2 = None);
        }
        if let Some(c) = out.settled {
            color_settled(app, c);
        }
        if s2.is_none() {
            ui.add_space(2.0);
            ui.label(RichText::new("Sin contorno 2").size(theme::fs_xs()).color(theme::muted()));
            return;
        }
        let mut w = width;
        if number(ui, &mut w, 0.0..=100.0, 0.1, 44.0, ("Cuánto pasa del primer contorno, en px. 0: sin contorno 2", "Grosor del contorno 2"), Some("0")).changed() {
            edit_look(app, on, "outline2_width", |l| l.extra.stroke2 = (w > 0.0).then(|| Outline { width: w, color: hex(rgb) }));
        }
    });
    row_ends(app, ui);
}

/// A new glow: red, as the system windows' titles take it, as wide as a fifth of its letters.
fn first_glow(size: f32) -> textstyle::Glow {
    textstyle::Glow { color: "#ff2a2a".into(), opacity: 75.0, size: (size * 0.2).max(4.0).round() }
}

/// Resplandor: an outer glow round the letters and their outlines, its colour, size and opacity.
pub fn glow_row(app: &mut CapikomaApp, ui: &mut egui::Ui, on: &Edits<'_>, look: &Look, words: bool) {
    let compact = app.editor.panel.compact;
    block_row(compact, ui, ROW_H, "Resplandor", |ui| {
        let g = look.extra.glow.clone();
        let have = g.is_some();
        let gl = g.clone().unwrap_or_else(|| first_glow(look.size));
        let rgb = guion::rgb(&gl.color).unwrap_or([255, 42, 42]);
        if words {
            ui.add_enabled_ui(false, |ui| swatch(ui, rgb, "Resplandor", WHOLE_TEXT, true, false));
            return;
        }
        let r = swatch(ui, rgb, "Resplandor", if have { "Color del resplandor" } else { "Sin resplandor: clic para ponerle uno" }, !have, have);
        if !have && r.clicked() {
            edit_look(app, on, "glow_on", |l| l.extra.glow = Some(gl.clone()));
        }
        if !have {
            ui.add_space(2.0);
            ui.label(RichText::new("Sin resplandor").size(theme::fs_xs()).color(theme::muted()));
            return;
        }
        let (recent, work) = color_lists(app);
        let keys = !app.editor.writing();
        let none = Some(("Sin resplandor", "Quitar el resplandor. Ctrl+Z lo trae de vuelta"));
        let out = super::color::popup(&r, super::color::Ask { which: "text-glow", now: rgb, none, fill: None, recent: &recent, work: &work, keys });
        if let Some(c) = out.color {
            edit_look(app, on, "glow_color", |l| l.extra.glow = Some(textstyle::Glow { color: hex(c), ..gl.clone() }));
        }
        if out.none {
            edit_look(app, on, "glow_off", |l| l.extra.glow = None);
        }
        if let Some(c) = out.settled {
            color_settled(app, c);
        }
        let (mut size, mut opacity) = (gl.size, gl.opacity);
        if small_field(ui, compact, "Tamaño", &mut size, 0.0..=250.0, "Cuánto se extiende alrededor de las letras, en px") {
            edit_look(app, on, "glow_size", |l| l.extra.glow = Some(textstyle::Glow { size, ..gl.clone() }));
        }
        if small_field(ui, compact, "Opacidad", &mut opacity, 0.0..=100.0, "Cuánto se ve, en %") {
            edit_look(app, on, "glow_opacity", |l| l.extra.glow = Some(textstyle::Glow { opacity, ..gl.clone() }));
        }
    });
    row_ends(app, ui);
}

/// A number with its name before it, painted (the control carries the name).
fn small_field(ui: &mut egui::Ui, compact: bool, name: &'static str, v: &mut f32, range: std::ops::RangeInclusive<f32>, tip: &str) -> bool {
    if !compact {
        let font = egui::FontId::proportional(theme::fs_xs());
        let g = ui.painter().layout_no_wrap(name.to_string(), font, theme::muted());
        let (rect, _) = ui.allocate_exact_size(Vec2::new(g.size().x.ceil(), SEG_H), egui::Sense::hover());
        ui.painter().galley(egui::pos2(rect.left(), rect.center().y - g.size().y / 2.0), g, theme::muted());
    }
    number(ui, v, range, 0.25, 42.0, (tip, name), None).changed()
}

/// Etiqueta: which tag what's selected goes by, whether it differs and in what, and three real buttons: Volver a, Guardar
/// en, Nueva etiqueta (its name asked in its place). With nothing selected, the next text's.
pub fn tag_rows(app: &mut CapikomaApp, ui: &mut egui::Ui, lang: &str) {
    let on = on(app, lang);
    let compact = app.editor.panel.compact;
    let next = matches!(on.target, Target::Next);
    let words = matches!(on.target, Target::Words(..));
    let several = matches!(&on.target, Target::Texts(ids) if ids.len() > 1);
    let full = on.tag.as_ref().map(|t| guion::tag_shown(&t.name)).unwrap_or_default();
    // ---- what it is on, which tag and how it stands
    let said = {
        let what: Vec<&str> = match (&on.target, &on.tag, names_of(app)) {
            (Target::Texts(ids), Some(t), Some(n)) if ids.len() == 1 => {
                app.editor.open.as_ref().and_then(|o| o.texts.get(&ids[0])).map(|s| textstyle::what_differs(s.as_text(), t, n)).unwrap_or_default()
            }
            _ => vec![],
        };
        match &on.tag {
            None => on_label(app, &on.target),
            Some(_) if on.differs.any() && !what.is_empty() => format!("Difiere de {full}: {}", what.join(", ")),
            Some(_) if on.differs.any() => format!("Difiere de {full}"),
            Some(_) if next => format!("El próximo texto sigue a {full}"),
            Some(_) => format!("Sigue a {full}"),
        }
    };
    block_row(compact, ui, ROW_H, "Etiqueta", |ui| {
        let color = if on.differs.any() { theme::stale() } else { theme::muted() };
        ui.add(egui::Label::new(RichText::new(&said).size(theme::fs_sm()).color(color)).truncate()).on_hover_text(&said);
    });
    row_ends(app, ui);
    block_row(compact, ui, ROW_H + 2.0, "", |ui| {
        if app.editor.panel.naming.is_some() {
            naming_field(app, ui, lang, &on);
            return;
        }
        let short = on.tag.as_ref().map(|t| crate::ui::library::ellipsize(&guion::tag_shown(&t.name), 9)).unwrap_or_default();
        let back_off = if on.tag.is_none() {
            Some("Sin etiqueta")
        } else if !on.differs.any() {
            Some("Nada que quitar: sigue a su etiqueta")
        } else {
            None
        };
        let why_save = format!("Nada que guardar: cambia algo de este texto y podrás guardarlo en {full}");
        let save_off: Option<&str> = if on.tag.is_none() {
            Some("Sin etiqueta")
        } else if words {
            Some("Unas palabras no se guardan en la etiqueta: selecciona el texto")
        } else if several {
            Some("Con varios textos elegidos: elige uno para guardar su estilo")
        } else if !on.differs.main {
            Some(why_save.as_str())
        } else {
            None
        };
        let n = texts_with_tag(app, &full).len();
        let others = n.saturating_sub(usize::from(!next));
        let save_tip = match others {
            0 => format!("{full} toma este estilo; sus textos de la obra lo siguen, salvo lo que cada uno tiene propio. Un Ctrl+Z"),
            1 => format!("{full} toma este estilo; lo sigue 1 texto más de esta página y los de la obra, salvo lo que cada uno tiene propio. Un Ctrl+Z"),
            n => format!("{full} toma este estilo; lo siguen {n} textos más de esta página y los de la obra, salvo lo que cada uno tiene propio. Un Ctrl+Z"),
        };
        let back_tip = format!("Quitar lo que difiere de {full}. Ctrl+Z lo trae de vuelta");
        let back_label = if short.is_empty() { "Volver".to_string() } else { format!("Volver a {short}") };
        let save_label = if short.is_empty() { "Guardar".to_string() } else { format!("Guardar en {short}") };
        let items = vec![
            Btn::secondary(&back_label).size(Size::Sm).tip(&back_tip).disabled(back_off),
            Btn::secondary(&save_label).size(Size::Sm).tip(&save_tip).disabled(save_off),
            Btn::secondary("Nueva etiqueta").icon("plus").size(Size::Sm).tip("Una etiqueta nueva con este estilo: escribe su nombre aquí, Enter la crea"),
        ];
        match theme::buttons(ui, items) {
            Some(0) if back_off.is_none() => do_back(app, &on),
            Some(1) if save_off.is_none() => do_update(app, lang, &on),
            Some(2) => app.editor.panel.naming = Some(String::new()),
            _ => {}
        }
    });
    row_ends(app, ui);
}

/// Nueva etiqueta's name, in place: Enter creates it, Esc leaves it; why it can't be said beside it.
fn naming_field(app: &mut CapikomaApp, ui: &mut egui::Ui, lang: &str, on: &On) {
    let mut typed = app.editor.panel.naming.clone().unwrap_or_default();
    let te = egui::TextEdit::singleline(&mut typed).hint_text("Nombre de la etiqueta").desired_width(150.0);
    let field = theme::edit(ui, te);
    if !app.editor.panel.naming_focus {
        app.editor.panel.naming_focus = true;
        field.request_focus();
    }
    let name = typed.trim().to_string();
    let problem = textstyle::tag_name_problem(&name, &app.state.pg.tags(), None);
    let shown = if name.is_empty() { None } else { problem };
    ui.add(
        egui::Label::new(RichText::new(shown.unwrap_or("Enter crea, Esc deja")).size(theme::fs_xs()).color(if shown.is_some() {
            theme::err()
        } else {
            theme::muted()
        }))
        .truncate(),
    );
    let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
    let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
    if enter && problem.is_none() {
        new_tag(app, lang, &name, on);
        app.editor.panel.naming = None;
        app.editor.panel.naming_focus = false;
    } else if esc || (field.lost_focus() && !enter) {
        app.editor.panel.naming = None;
        app.editor.panel.naming_focus = false;
    } else {
        app.editor.panel.naming = Some(typed);
    }
}

/// Where its lines wrap, and its perspective.
fn shape_row(app: &mut CapikomaApp, ui: &mut egui::Ui, lang: &str, selected: Option<u64>) -> Vec<Cmd> {
    let mut cmds = vec![];
    let form = selected.and_then(|id| app.editor.text_form(id));
    let forms = [
        ("text-cursor", "Sin ajuste: las líneas solo se cortan donde tú las cortas", form == Some(TextForm::Point)),
        ("square-dashed", "Caja: las líneas se ajustan a una caja", form == Some(TextForm::Box)),
        ("circle-dashed", "Elipse: las líneas se ajustan a una elipse, para un globo redondo", form == Some(TextForm::Ellipse)),
        ("pen-tool", "Libre: un contorno con puntos que arrastras", form == Some(TextForm::Free)),
    ];
    if let Some(i) = icons_group(ui, &forms)
        && let Some(id) = selected
    {
        let want = [TextForm::Point, TextForm::Box, TextForm::Ellipse, TextForm::Free][i];
        if form != Some(want) {
            used("text_shape");
            if let Err(e) = app.editor.shape_text(id, want) {
                app.state.toast(format!("No se pudo cambiar la forma: {e}"), true);
            }
            cmds.extend(want_select(app, lang));
        }
    }
    let why = selected.is_none().then_some("Selecciona un texto para darle perspectiva");
    let has = selected.is_some_and(|id| app.editor.open.as_ref().and_then(|o| o.texts.get(&id)).is_some_and(|s| s.quad.is_some()));
    let tint = if has { theme::accent() } else { theme::muted() };
    let tip = "Perspectiva: arrastra las esquinas del texto. Sigue siendo texto editable";
    let b = if app.editor.panel.compact { Btn::icon_only("perspective", tip) } else { Btn::secondary("Perspectiva").icon("perspective") };
    if b.size(Size::Sm).tip(tip).tint(tint).disabled(why).show(ui).clicked()
        && let Some(id) = selected
    {
        used("perspective");
        // (its language's pane is the live one: the box is drawn on the live canvas)
        let exists = super::page::pane_views(app);
        cmds.extend(app.state.work_in_pane(lang, &exists));
        app.editor.ask_perspective(id, lang);
    }
    cmds
}

/// A shape just given: Seleccionar in hand, its handles are how it's changed.
fn want_select(app: &mut CapikomaApp, lang: &str) -> Vec<Cmd> {
    let exists = super::page::pane_views(app);
    let cmds = app.state.work_in_pane(lang, &exists);
    if let Err(e) = app.editor.set_text_tool(Some(crate::editor::TextTool::Select), lang) {
        app.state.toast(e, true);
    }
    cmds
}

fn hex(c: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

/// The next font of the list the picker shows: `n` notches from the wheel's, or from what the text has.
fn font_after(app: &CapikomaApp, family: &str, face: &str, n: i32) -> Option<String> {
    let rows = picker_rows(app, "")?;
    let fonts: Vec<&String> = rows.iter().filter_map(|r| if let PickRow::Font(f) = r { Some(f) } else { None }).collect();
    let lib = app.editor.panel.lib.ready()?;
    let at = match &app.editor.panel.font_wheel {
        Some(w) => fonts.iter().position(|f| **f == w.file),
        None => {
            let k = crate::fonts::key(family);
            let is_it = |f: &&&String| lib.families.get(f.as_str()).is_some_and(|x| crate::fonts::key(x) == k);
            let exact = fonts
                .iter()
                .position(|f| is_it(&f) && lib.faces.get(f.as_str()).is_none_or(|x| x.is_empty() || face.is_empty() || x.eq_ignore_ascii_case(face)));
            exact.or_else(|| fonts.iter().position(|f| is_it(&f)))
        }
    };
    let to = at.map_or(0, |i| (i as i32 + n).clamp(0, fonts.len() as i32 - 1) as usize);
    fonts.get(to).map(|f| (*f).clone())
}

/// A run of the wheel's notches on the picker: a font that's here goes on the text at once, one that isn't when the wheel
/// stops (nothing is downloaded on the way past it); the run is one Ctrl+Z.
pub fn font_wheel_tick(app: &mut CapikomaApp, on: &Edits<'_>, ctx: &egui::Context) {
    let Some(w) = &app.editor.panel.font_wheel else { return };
    let (file, quiet, landed) = (w.file.clone(), ctx.input(|i| i.time) - w.at, w.landed);
    if !landed && (quiet >= WHEEL_LANDS || app.editor.panel.previews.is_here(&file)) {
        pick_font(app, on, &file, ctx);
        if let Some(w) = app.editor.panel.font_wheel.as_mut() {
            w.landed = true;
        }
    }
    if quiet >= WHEEL_ENDS {
        app.editor.panel.font_wheel = None;
        app.editor.panel.new_step();
    }
    ctx.request_repaint_after(std::time::Duration::from_millis(60));
}

/// The font picker's button: the font's name in that font (under the wheel, the one it's on); its list opens from it. -> a
/// font picked.
pub fn font_button(app: &mut CapikomaApp, ui: &mut egui::Ui, family: &str, face: &str, width: f32, salt: &str) -> Option<String> {
    let previews = app.state.prefs.guion_fonts;
    let wheel = app.editor.panel.font_wheel.as_ref().map(|w| w.file.clone());
    // (under the wheel the row's own name, as the list says it: two faces of a family are two rows)
    let wheel_name = wheel.as_ref().map(|f| {
        let (fam, fc) = (family_of(app, f), app.editor.panel.lib.ready().and_then(|l| l.faces.get(f)).cloned().unwrap_or_default());
        if fc.is_empty() || fc.eq_ignore_ascii_case("regular") { fam } else { format!("{fam} {fc}") }
    });
    let shown_family = wheel_name.as_deref().unwrap_or(family);
    let file = wheel.or_else(|| file_of_family(app, family));
    let shown = if shown_family.is_empty() { "Fuente".to_string() } else { shown_family.to_string() };
    let (rect, r) = ui.allocate_exact_size(Vec2::new(width, FONT_H - 2.0), egui::Sense::click());
    in_sight(&r);
    let look = theme::look_of(true, false, r.hovered(), r.is_pointer_button_down_on());
    let (fill, line, _) = theme::paint(theme::Kind::Secondary, look);
    ui.painter().rect(rect, CornerRadius::same(theme::radius()), fill, Stroke::new(1.0, line), egui::StrokeKind::Inside);
    let room = (rect.width() - 28.0).max(10.0);
    let tex = file.filter(|_| previews).and_then(|f| app.editor.panel.previews.get(&f, &shown));
    let left = egui::pos2(rect.left() + 8.0, rect.center().y);
    let clip = egui::Rect::from_min_max(rect.min, egui::pos2(left.x + room, rect.max.y));
    let cut = if let Some(t) = tex {
        let (size, uv) = fontpreview::fitted(&t, 22.0, 4096.0);
        let at = egui::Rect::from_min_size(egui::pos2(left.x, left.y - size.y / 2.0), size);
        ui.painter().with_clip_rect(clip).image(t.id(), at, uv, theme::text());
        size.x > room
    } else {
        let g = ui.painter().layout_no_wrap(shown.clone(), egui::FontId::proportional(theme::fs_sm()), theme::text());
        let over = g.size().x > room;
        let at = egui::Rect::from_min_size(egui::pos2(left.x, left.y - g.size().y / 2.0), g.size());
        ui.painter().with_clip_rect(clip).galley(at.min, g, theme::text());
        over
    };
    if cut {
        theme::fade_right(ui, egui::Rect::from_min_max(egui::pos2(clip.right() - 24.0, rect.top() + 1.0), egui::pos2(clip.right(), rect.bottom() - 1.0)), fill);
    }
    let chev = egui::Rect::from_center_size(egui::pos2(rect.right() - 12.0, rect.center().y), Vec2::splat(12.0));
    theme::icon("chevron-down", 12.0, theme::muted()).paint_at(ui, chev);
    theme::ring(ui, &r);
    let name = format!("Fuente: {shown}");
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
    let r = r.on_hover_text(format!("Fuente: {shown}\nLa rueda del ratón cambia de fuente"));
    let n = theme::wheel_notches(ui, &r);
    if n != 0
        && let Some(file) = font_after(app, family, face, n)
    {
        let at = ui.input(|i| i.time);
        app.editor.panel.font_wheel = Some(crate::text_edit::FontWheel { file, at, landed: false });
        ui.ctx().request_repaint();
    }
    let mut picked = None;
    let id = egui::Id::unique(("font-picker", salt));
    // (the panel's block is at the window's bottom: it opens upward)
    app.editor.panel.picker_in = Some(id);
    let open = egui::Popup::menu(&r).id(id).align(egui::RectAlign::TOP_START).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        ui.set_width(PICK_W);
        picked = font_list(app, ui, family, face);
        if picked.is_some() || app.editor.panel.close_picker {
            // (the next time it opens with the whole list)
            app.editor.panel.picker_q.clear();
            app.editor.panel.picker_row = 0;
            ui.close();
        }
    });
    // (closed: a font of this PC said under its list isn't said again when it opens)
    if open.is_none() && app.editor.panel.pc_said.as_ref().is_some_and(|(at, _)| *at == id) {
        app.editor.panel.pc_said = None;
    }
    picked
}

/// A row of the picker's list.
#[derive(Clone, Debug, PartialEq)]
pub enum PickRow {
    Head(&'static str),
    Font(String),
    /// A font of this PC, by its place in the panel's list.
    Pc(usize),
}

const PC_HEAD: &str = "En esta PC";

/// The picker's rows for a search, four groups, each font once. Pure, so it's tested: `work` (the work's), `page` (on this
/// page), `lib` (all), each file's name to search, and `pc`, what this PC offers that the library doesn't have.
pub fn pick_rows(q: &str, work: &[String], page: &[String], lib: &[String], pc: &[(usize, String)], name: impl Fn(&str) -> String) -> Vec<PickRow> {
    let q = q.trim().to_lowercase();
    let hit = |f: &str| q.is_empty() || f.to_lowercase().contains(&q) || name(f).to_lowercase().contains(&q);
    let mut seen = std::collections::HashSet::new();
    let mut out = vec![];
    for (head, list) in [("De la obra", work), ("En esta página", page), ("Biblioteca", lib)] {
        let mine: Vec<&String> = list.iter().filter(|f| hit(f)).filter(|f| seen.insert(f.as_str().to_string())).collect();
        if !mine.is_empty() {
            out.push(PickRow::Head(head));
            out.extend(mine.into_iter().map(|f| PickRow::Font(f.clone())));
        }
    }
    let mine: Vec<usize> = pc.iter().filter(|(_, n)| q.is_empty() || n.to_lowercase().contains(&q)).map(|(i, _)| *i).collect();
    if !mine.is_empty() {
        out.push(PickRow::Head(PC_HEAD));
        out.extend(mine.into_iter().map(PickRow::Pc));
    }
    out
}

/// The picker's rows for a search with the panel's fonts, once the library is here.
fn picker_rows(app: &CapikomaApp, q: &str) -> Option<Vec<PickRow>> {
    let (work, page) = picker_lists(app)?;
    let l = app.editor.panel.lib.ready()?;
    let lib: Vec<String> = l.fonts.iter().map(|f| f.file.clone()).collect();
    let fam = &l.families;
    Some(pick_rows(q, &work, &page, &lib, &app.editor.panel.pc.offered, |f| fam.get(f).cloned().unwrap_or_default()))
}

/// The work's fonts and this page's.
fn picker_lists(app: &CapikomaApp) -> Option<(Vec<String>, Vec<String>)> {
    let l = app.editor.panel.lib.ready()?;
    let tag_files: Vec<String> = tags_here(app).iter().filter(|t| !t.font.is_empty()).map(|t| t.font.trim_start_matches("fonts/").to_string()).collect();
    let work: Vec<String> = l.work.iter().cloned().chain(tag_files).collect();
    let mut page: Vec<String> = vec![];
    if let Some(o) = app.editor.open.as_ref().filter(|_| !app.worktags.active()) {
        let mut fams: Vec<&str> = o.texts.values().flat_map(|s| s.runs.iter()).filter_map(|r| r.keys.get("font").and_then(|f| f.as_str())).collect();
        fams.sort_unstable();
        fams.dedup();
        page = fams.iter().filter_map(|f| textstyle::file_of(f, &l.families)).collect();
    }
    Some((work, page))
}

/// [`picker_rows`] for the open list, each frame: the rows go through thousands of names, so they're made again only when
/// the search, the work's or page's fonts or the lists changed.
fn picker_rows_now(app: &mut CapikomaApp, q: &str) -> Option<std::sync::Arc<Vec<PickRow>>> {
    use std::hash::{Hash, Hasher};
    let (work, page) = picker_lists(app)?;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (q, &work, &page, app.editor.panel.fonts_seen).hash(&mut h);
    let stamp = h.finish();
    if let Some((was, rows)) = &app.editor.panel.rows_kept
        && *was == stamp
    {
        return Some(rows.clone());
    }
    let rows = std::sync::Arc::new(picker_rows(app, q)?);
    app.editor.panel.rows_kept = Some((stamp, rows.clone()));
    Some(rows)
}

/// A row of the picker: a font's name in that font when its picture is there, else in the app's. `note`: what's said at its end.
#[allow(clippy::too_many_arguments)]
fn font_row(ui: &mut egui::Ui, tex: Option<egui::TextureHandle>, name: &str, on: bool, lit: bool, dim: bool, note: Option<&str>, busy: bool) -> egui::Response {
    let (rect, r) = ui.allocate_exact_size(Vec2::new(ui.available_width(), PICK_H), egui::Sense::click());
    if r.hovered() || lit {
        ui.painter().rect_filled(rect, CornerRadius::same(theme::radius().saturating_sub(2)), theme::raise());
    }
    let color = if dim { theme::muted() } else { theme::text() };
    let ground = if r.hovered() || lit { theme::raise() } else { ui.visuals().window_fill };
    let note_g = note.map(|n| ui.painter().layout_no_wrap(n.to_string(), egui::FontId::proportional(theme::fs_xs()), theme::muted()));
    let end = note_g.as_ref().map_or(0.0, |g| g.size().x + 8.0) + if busy { 20.0 } else { 0.0 };
    let room = (rect.width() - 36.0 - end).max(10.0);
    let left = rect.left() + 8.0;
    let clip = egui::Rect::from_min_max(rect.min, egui::pos2(left + room, rect.max.y));
    let cut = if let Some(t) = tex {
        let (size, uv) = fontpreview::fitted(&t, 22.0, 4096.0);
        let at = egui::Rect::from_min_size(egui::pos2(left, rect.center().y - size.y / 2.0), size);
        ui.painter().with_clip_rect(clip).image(t.id(), at, uv, color);
        size.x > room
    } else {
        let g = ui.painter().layout_no_wrap(name.to_string(), egui::FontId::proportional(theme::fs_sm()), color);
        let over = g.size().x > room;
        ui.painter().with_clip_rect(clip).galley(egui::pos2(left, rect.center().y - g.size().y / 2.0), g, color);
        over
    };
    if cut {
        theme::fade_right(ui, egui::Rect::from_min_max(egui::pos2(left + room - 28.0, rect.top()), egui::pos2(left + room, rect.bottom())), ground);
    }
    let mut right = rect.right() - 8.0;
    if busy {
        let at = egui::Rect::from_center_size(egui::pos2(right - 7.0, rect.center().y), Vec2::splat(14.0));
        ui.put(at, egui::Spinner::new().size(14.0).color(theme::muted()));
        right -= 20.0;
    }
    if let Some(g) = note_g {
        ui.painter().galley(egui::pos2(right - g.size().x, rect.center().y - g.size().y / 2.0), g, theme::muted());
    }
    if on {
        let at = egui::Rect::from_center_size(egui::pos2(rect.right() - 14.0, rect.center().y), Vec2::splat(14.0));
        theme::icon("check", 14.0, theme::accent()).paint_at(ui, at);
    }
    r
}

/// Search, Subir fuente, the groups: only the rows on screen ask for their previews. -> a font file picked.
fn font_list(app: &mut CapikomaApp, ui: &mut egui::Ui, current: &str, current_face: &str) -> Option<String> {
    let previews = app.state.prefs.guion_fonts;
    let mut picked = None;
    let client = app.client.clone();
    let ctx = ui.ctx().clone();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let owner = app.state.operator();
        let uploading = app.editor.panel.uploading;
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            // (only who may upload sees it: the library is one for every scan, its operators fill it)
            if owner
                && Btn::secondary("Subir fuente")
                    .icon("upload")
                    .size(Size::Sm)
                    .tip("Subir un archivo .ttf u .otf a la biblioteca y usarlo aquí")
                    .loading(uploading)
                    .show(ui)
                    .clicked()
            {
                app.editor.panel.up_for = Some(upload_target(app));
                app.editor.panel.pick_and_upload(&client, &ctx);
            }
            let w = ui.available_width();
            let te = egui::TextEdit::singleline(&mut app.editor.panel.picker_q).hint_text("Buscar fuente").desired_width(w).align(egui::Align2::LEFT_CENTER);
            let field = theme::edit(ui, te);
            if field.changed() {
                app.editor.panel.picker_row = 0;
            }
            if !ctx.memory(|m| m.focused().is_some()) {
                field.request_focus();
            }
        });
    });
    let q = app.editor.panel.picker_q.clone();
    let got = picker_rows_now(app, &q);
    let rows = match (&app.editor.panel.lib, got) {
        (_, Some(rows)) => rows,
        (Load::Failed(e), _) => {
            ui.label(RichText::new(format!("No se pudo leer la biblioteca: {e}")).size(theme::fs_sm()).color(theme::err()));
            return None;
        }
        _ => {
            ui.add(egui::Spinner::new().size(16.0).color(theme::muted()));
            return None;
        }
    };
    let is_font = |r: &PickRow| matches!(r, PickRow::Font(_) | PickRow::Pc(_));
    let n_fonts = rows.iter().filter(|r| is_font(r)).count();
    if n_fonts == 0 {
        let words = if app.editor.panel.pc.reading { "Buscando también en esta PC" } else { "Ninguna fuente coincide" };
        ui.label(RichText::new(words).size(theme::fs_sm()).color(theme::muted()));
        return None;
    }
    // ---- arrows in the search, Enter takes the row lit
    let (down, up, enter) = ui.input(|i| (i.key_pressed(egui::Key::ArrowDown), i.key_pressed(egui::Key::ArrowUp), i.key_pressed(egui::Key::Enter)));
    let mut lit = app.editor.panel.picker_row.min(n_fonts - 1);
    if down {
        lit = (lit + 1).min(n_fonts - 1);
    }
    if up {
        lit = lit.saturating_sub(1);
    }
    app.editor.panel.picker_row = lit;
    let lit_row = rows.iter().enumerate().filter(|(_, r)| is_font(r)).nth(lit).map(|(i, _)| i);
    match lit_row.and_then(|i| rows.get(i)).filter(|_| enter) {
        Some(PickRow::Font(f)) => return Some(f.clone()),
        Some(PickRow::Pc(at)) => choose_pc(app, *at, &ctx),
        _ => {}
    }
    let cur_key = crate::fonts::key(current);
    let mut chosen_pc = None;
    let mut scroller = egui::ScrollArea::vertical().id_salt("font-rows").max_height(360.0).auto_shrink([false, true]);
    if (down || up)
        && let Some(i) = lit_row
    {
        scroller = scroller.vertical_scroll_offset(((i as f32 - 4.0) * PICK_H).max(0.0));
    }
    let owner = app.state.operator();
    let scan_up = app.state.scan_fonts();
    let panel = &mut app.editor.panel;
    // (before the list, which counts its rows' pitch with it: the arrows and the scrollbar reach the last of thousands)
    ui.spacing_mut().item_spacing.y = 0.0;
    scroller.show_rows(ui, PICK_H, rows.len(), |ui, range| {
        for i in range {
            match &rows[i] {
                PickRow::Head(h) => {
                    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), PICK_H), egui::Sense::hover());
                    ui.painter().text(
                        egui::pos2(rect.left() + 4.0, rect.bottom() - 6.0),
                        egui::Align2::LEFT_BOTTOM,
                        *h,
                        theme::semi(theme::fs_xs()),
                        theme::muted(),
                    );
                    if *h == PC_HEAD {
                        let says = if owner {
                            "Se sube a la biblioteca del estudio."
                        } else if scan_up {
                            // (each row offers it)
                            ""
                        } else {
                            "Solo los operadores la suben a la biblioteca."
                        };
                        ui.painter().text(
                            egui::pos2(rect.right() - 8.0, rect.bottom() - 6.0),
                            egui::Align2::RIGHT_BOTTOM,
                            says,
                            egui::FontId::proportional(theme::fs_xs()),
                            theme::muted(),
                        );
                    }
                }
                PickRow::Font(f) => {
                    let l = panel.lib.ready();
                    let family = l.and_then(|l| l.families.get(f)).cloned().unwrap_or_else(|| font_name(f).to_string());
                    let face = l.and_then(|l| l.faces.get(f)).cloned().unwrap_or_default();
                    // (two faces of one family are two rows: the face is said when it isn't the plain one)
                    let plain = face.is_empty() || face.eq_ignore_ascii_case("regular");
                    let name = if plain { family.clone() } else { format!("{family} {face}") };
                    let on = crate::fonts::key(&family) == cur_key && (current_face.is_empty() || face.is_empty() || face.eq_ignore_ascii_case(current_face));
                    let tex = if previews { panel.previews.get(f, &name) } else { None };
                    // (the scan's own library, marked: only its works see it)
                    let own = l.is_some_and(|l| l.fonts.iter().any(|x| x.file == *f && x.scan));
                    let r = font_row(ui, tex, &name, on, lit_row == Some(i), false, own.then_some(SCAN_MARK), false);
                    let label = format!("Usar {name}");
                    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
                    if r.on_hover_text(&name).clicked() {
                        picked = Some(f.clone());
                    }
                }
                PickRow::Pc(at) => {
                    let Some(font) = panel.pc.all.get(*at).cloned() else { continue };
                    let name = font.name();
                    let tex = if previews { panel.previews.get(&font.preview_file(), &name) } else { None };
                    let (busy, note) = if panel.pc.up == Some(*at) {
                        (true, Some("Subiendo"))
                    } else if !font.allowed {
                        (false, Some("No permite subirla"))
                    } else if scan_up {
                        (false, Some(SCAN_UP))
                    } else if !owner {
                        (false, Some(PC_ONLY))
                    } else {
                        (false, None)
                    };
                    let r = font_row(ui, tex, &name, false, lit_row == Some(i), !font.allowed || !(owner || scan_up), note, busy);
                    let label = format!("Usar {name}");
                    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
                    let tip = if !font.allowed {
                        format!("{name}: sus permisos no dejan incrustarla, así que no se sube")
                    } else if scan_up {
                        format!("{name} está solo en tu PC: al elegirla se sube a la biblioteca de tu scan y la ven solo sus obras")
                    } else if !owner {
                        format!("{name}: {PC_ONLY_WHY}")
                    } else {
                        name.clone()
                    };
                    if r.on_hover_text(tip).clicked() {
                        chosen_pc = Some(*at);
                    }
                }
            }
        }
    });
    if let Some(at) = chosen_pc {
        choose_pc(app, at, &ctx);
    }
    // (a font of this PC chosen that can't be used yet: why, under the list, until another is chosen)
    if let Some((_, name)) = app.editor.panel.pc_said.clone().filter(|(at, _)| Some(*at) == app.editor.panel.picker_in) {
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.add(theme::icon("info", 14.0, theme::stale()));
            ui.add(egui::Label::new(RichText::new(format!("{name} está solo en tu PC: {PC_ONLY_WHY}")).size(theme::fs_sm()).color(theme::stale())).wrap());
        });
    }
    if picked.is_some() {
        app.editor.panel.pc_said = None;
    }
    picked
}

/// A font of this PC that the library doesn't have.
pub const PC_ONLY: &str = "Solo en tu PC";
/// What a member does with one: it goes to their scan's own library.
pub const SCAN_UP: &str = "Subir a la biblioteca de tu scan";
/// A font of the scan's own library, in the picker.
pub const SCAN_MARK: &str = "De tu scan";
const PC_ONLY_WHY: &str = "todavía no se puede usar. El texto sigue con su fuente: pídele a un operador de Capikoma que la suba a la biblioteca";

/// Guion, RAW or Textos: what is where the guion is. -> the list is on.
/// `room`: the width it may take in its row; its words shorten when they don't fit it (a laptop's window: the
/// row's icons stay in the panel).
pub fn switch(app: &mut CapikomaApp, ui: &mut egui::Ui, lang: &str, n: usize, room: f32) -> bool {
    let (list, raw) = (app.editor.panel.list, app.editor.panel.raw);
    const TIPS: [&str; 3] = ["El guion de esta página", "El texto del raw en su idioma, leído en tu PC sin costo", "Los textos puestos en la página, en orden de lectura"];
    let on = [!list && !raw, raw, list && !raw];
    // (the language and the count are the head's, «Textos ES, 15 textos»: not said twice. Tight, the list's word
    // gives way to its icon)
    let _ = (n, lang);
    let segs = |t: Option<&str>| -> f32 {
        let third = t.map_or(Seg::Icon("list"), Seg::Text);
        theme::group_width(ui, &[(Seg::Text("Guion"), TIPS[0], on[0]), (Seg::Text("RAW"), TIPS[1], on[1]), (third, TIPS[2], on[2])])
    };
    let guion_label = "Guion";
    let texts_label = if segs(Some("Textos")) <= room { Some("Textos") } else { None };
    let items = [(Seg::Text(guion_label), TIPS[0], on[0]), (Seg::Text("RAW"), TIPS[1], on[1]), (texts_label.map_or(Seg::Icon("list"), Seg::Text), TIPS[2], on[2])];
    match theme::group_of(ui, &items, 22.0) {
        Some(0) => (app.editor.panel.list, app.editor.panel.raw) = (false, false),
        Some(1) => (app.editor.panel.list, app.editor.panel.raw) = (false, true),
        Some(2) => (app.editor.panel.list, app.editor.panel.raw) = (true, false),
        _ => {}
    }
    app.editor.panel.list
}

/// The list of texts, `height` tall: each with the base language's words beside it. A click selects; its X deletes.
pub fn text_list(app: &mut CapikomaApp, ui: &mut egui::Ui, lang: &str, base: &str, height: f32) -> Vec<Cmd> {
    // (while the page opens, what its data says, to read: the rest needs its documents)
    let live = app.editor.open.is_some();
    if !live {
        ui.disable();
    }
    let rows = if live { app.editor.text_rows(lang, base) } else { app.state.pg.data.ready().map_or(vec![], |d| crate::text_edit::rows_of(d, lang, base)) };
    let selected = app.editor.active_text(lang);
    let frame = egui::Frame::new()
        .fill(theme::panel2())
        .stroke(Stroke::new(1.0, theme::line2()))
        .corner_radius(CornerRadius::same(theme::radius()))
        .inner_margin(egui::Margin::symmetric(4, 4));
    let width = ui.available_width();
    let mut pick = None;
    let mut del = None;
    let mut write_in = None;
    let mut do_cut: Option<(u64, bool)> = None;
    let chosen = app.editor.selected_texts(lang);
    let apart = super::guion_link::without_entry(app, lang, &rows);
    let offer = super::replica::offered(app, lang);
    let mut replicate = false;
    let was = ui.ctx().data(|d| d.get_temp::<Option<u64>>(egui::Id::unique("text-list-selected"))).flatten();
    let clip = ui.clip_rect();
    frame.show(ui, |ui| {
        ui.set_width(width - 8.0);
        let out = egui::ScrollArea::vertical().id_salt("text-list").max_height(height - 8.0).min_scrolled_height(height - 8.0).auto_shrink([false, false]).show(
            ui,
            |ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                if rows.is_empty() {
                    ui.add(
                        egui::Label::new(
                            RichText::new("Todavía no hay textos en esta página. Pega una entrada del guion o usa la herramienta Texto.")
                                .size(theme::fs_sm())
                                .color(theme::muted()),
                        )
                        .wrap(),
                    );
                    if let Some((from, n)) = &offer {
                        ui.add_space(6.0);
                        replicate = super::replica::offer_line(ui, from, *n);
                    }
                }
                for row in &rows {
                    let (rect, r) = ui.allocate_exact_size(Vec2::new(ui.available_width(), LIST_H), egui::Sense::click());
                    let on = selected == Some(row.id) || chosen.contains(&row.id);
                    if on {
                        ui.painter().rect_filled(rect, CornerRadius::same(theme::radius().saturating_sub(2)), theme::accent_fill().gamma_multiply(0.35));
                    } else if r.hovered() {
                        ui.painter().rect_filled(rect, CornerRadius::same(theme::radius().saturating_sub(2)), theme::raise());
                    }
                    if on && was != Some(row.id) {
                        r.scroll_to_me(None);
                    }
                    let one_line = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
                    let text = one_line(&row.text);
                    // (hiding letters: its mark and its two presses, instead of more words)
                    let cut = if live { app.editor.letters_cut(row.id) } else { 0 };
                    let room = rect.width() - 30.0 - if cut > 0 { 66.0 } else { 0.0 };
                    let split = if row.base.is_some() { room * 0.5 } else { room };
                    let col = |ui: &egui::Ui, x: f32, w: f32, s: &str, c: Color32| {
                        let clip = egui::Rect::from_min_size(egui::pos2(x, rect.top()), Vec2::new(w, rect.height()));
                        let g = ui.painter().layout_no_wrap(s.to_string(), egui::FontId::proportional(theme::fs_sm()), c);
                        ui.painter().with_clip_rect(clip).galley(egui::pos2(x, rect.center().y - g.size().y / 2.0), g, c);
                    };
                    col(ui, rect.left() + 6.0, split - 8.0, &text, theme::text());
                    if let Some(b) = &row.base {
                        col(ui, rect.left() + 6.0 + split, split - 8.0, &one_line(b), theme::muted());
                    }
                    let label = format!("Texto: {text}");
                    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
                    let r = super::guion_link::apart_mark(ui, rect, r, apart.contains(&row.name));
                    let r = small_mark(ui, rect, r, row.small.as_ref());
                    let r = if cut > 0 {
                        let (fit, grow) = cut_row(ui, rect, row.id, &text, on);
                        if fit {
                            do_cut = Some((row.id, true));
                        }
                        if grow {
                            do_cut = Some((row.id, false));
                        }
                        r.on_hover_text(cut_words(cut))
                    } else {
                        r
                    };
                    let r = r.on_hover_text(format!(
                        "{}\nClic: selecciona; Ctrl o Mayús: varios. Doble clic: escribe en este texto, solo aquí: el guion no cambia",
                        row.name
                    ));
                    if r.double_clicked() {
                        write_in = Some(row.id);
                    } else if r.clicked() {
                        pick = Some((row.id, ui.input(|i| i.modifiers.shift || i.modifiers.command)));
                    }
                    let at = egui::Rect::from_min_size(egui::pos2(rect.right() - 24.0, rect.top() + 2.0), Vec2::new(20.0, LIST_H - 4.0));
                    let name = format!("Eliminar: {text}");
                    let m = super::tools::Mini {
                        icon: "trash-2",
                        name: &name,
                        tip: "Eliminar este texto (también con Supr). Ctrl+Z lo trae de vuelta",
                        strong: on,
                        tint: None,
                    };
                    if super::tools::mini(ui, at, egui::Id::unique(("text-del", row.id)), m).clicked() {
                        del = Some(row.id);
                    }
                }
            },
        );
        app.editor.panel.rows_view = out.inner_rect.intersect(clip);
    });
    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique("text-list-selected"), selected));
    if let Some((id, fit)) = do_cut {
        used(if fit { "text_fit_size" } else { "text_grow_room" });
        let r = if fit { app.editor.fit_text_size(id) } else { app.editor.grow_text_room(id) };
        if let Err(e) = r {
            app.state.toast(format!("No se pudo ajustar el texto: {e}"), true);
        }
    } else if let Some(id) = del {
        used("text_delete");
        if let Err(e) = app.editor.delete_texts(&[id], lang) {
            app.state.toast(format!("No se pudo eliminar el texto: {e}"), true);
        }
    } else if let Some(id) = write_in {
        if let Err(e) = app.editor.write_in_text(id, lang, ui.ctx()) {
            app.state.toast(e, true);
        }
    } else if let Some((id, add)) = pick {
        if add { app.editor.add_to_selection(id) } else { app.editor.select_text(id) }
    }
    if replicate { super::replica::open(app, lang) } else { vec![] }
}

/// A row of the Textos list: a text much smaller than its twin in another language has a quiet mark, its tooltip says why.
/// What a text that hides letters says.
fn cut_words(n: usize) -> String {
    let what = if n == 1 { "1 letra no se ve".to_string() } else { format!("{n} letras no se ven") };
    format!("Este texto no cabe: {what}. Baja su tamaño o agranda su caja")
}

/// Hiding letters: the mark, as on the page, and one press for each way out. -> (fit its size, grow its room).
fn cut_row(ui: &mut egui::Ui, rect: egui::Rect, id: u64, text: &str, strong: bool) -> (bool, bool) {
    cut_glyph(ui, egui::pos2(rect.right() - 80.0, rect.center().y));
    let mini = |ui: &mut egui::Ui, x: f32, icon: &'static str, what: &str, tip: &str, salt: &str| {
        let r = egui::Rect::from_min_size(egui::pos2(x, rect.top() + 2.0), Vec2::new(20.0, LIST_H - 4.0));
        let name = format!("{what}: {text}");
        let m = super::tools::Mini { icon, name: &name, tip, strong, tint: Some(theme::stale()) };
        super::tools::mini(ui, r, egui::Id::unique((salt, id)), m).clicked()
    };
    let fit = mini(ui, rect.right() - 68.0, "minimize-2", "Ajustar el tamaño", "Bajar el tamaño hasta que quepan todas sus palabras", "text-fit");
    let grow = mini(ui, rect.right() - 46.0, "expand", "Agrandar la caja", "Agrandar su caja hasta que quepan todas sus palabras", "text-grow");
    (fit, grow)
}

/// The mark of a text whose box hides letters, on the page and in the list: a small square with a plus.
fn cut_glyph(ui: &egui::Ui, c: egui::Pos2) {
    let at = egui::Rect::from_center_size(c, Vec2::splat(13.0));
    ui.painter().rect(at, 2.0, theme::panel(), Stroke::new(1.0, theme::stale()), egui::StrokeKind::Inside);
    theme::icon("plus", 10.0, theme::stale()).paint_at(ui, egui::Rect::from_center_size(c, Vec2::splat(10.0)));
}

/// On the page, at the corner of each text that hides letters, the mark (Photoshop's): it says so, and a click selects the text
/// with the list open: there are the two ways out.
pub fn cut_marks(app: &mut CapikomaApp, ui: &egui::Ui, panes: &[(String, egui::Rect)]) {
    let Some(lang) = app.editor.panel.lang.clone() else { return };
    if app.editor.full() || !panes.iter().any(|(v, _)| *v == lang) {
        return;
    }
    let Some(size) = app.editor.page_size_of() else { return };
    let Some(rect) = panes.iter().find(|(v, _)| *v == lang).map(|(_, r)| *r) else { return };
    let mut hit = None;
    for (id, corner, n) in app.editor.cut_texts(&lang) {
        let Some(c) = app.editor.pane_point(rect, size, corner) else { continue };
        // (a box past the pane still says so, at its edge)
        let c = c.clamp(rect.min + Vec2::splat(10.0), rect.max - Vec2::splat(10.0));
        let at = egui::Rect::from_center_size(c, Vec2::splat(14.0));
        cut_glyph(ui, c);
        let r = ui
            .interact(at, egui::Id::unique(("text-cut", id)), egui::Sense::click())
            .on_hover_text(cut_words(n))
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Este texto no cabe"));
        if r.clicked() {
            hit = Some(id);
        }
    }
    if let Some(id) = hit {
        app.editor.select_text(id);
        app.editor.panel.list = true;
    }
}

fn small_mark(ui: &egui::Ui, rect: egui::Rect, r: egui::Response, small: Option<&(String, u32)>) -> egui::Response {
    let Some((lang, pct)) = small else { return r };
    let at = egui::Rect::from_center_size(egui::pos2(rect.right() - 52.0, rect.center().y), Vec2::splat(12.0));
    theme::icon("minimize-2", 12.0, theme::stale()).paint_at(ui, at);
    r.on_hover_text(format!(
        "Sus letras son el {pct} % de las de {}: sus palabras no caben a ese tamaño. Acorta la entrada o agranda su forma",
        lang.to_uppercase()
    ))
}

/// The work's tags: chips, each with its whole name and a sample of its font; they wrap, past three rows they scroll inside
/// themselves, + after the last. A click takes the tag; double click, or right click, renames and deletes where the chip is.
pub fn tags_row(app: &mut CapikomaApp, ui: &mut egui::Ui, lang: &str) {
    let tags = app.state.pg.tags().to_vec();
    let previews = app.state.prefs.guion_fonts;
    let on = on(app, lang);
    let lit = on.tag.as_ref().map(|t| t.name.clone());
    let mut clicked: Option<Tag> = None;
    let mut twice: Option<String> = None;
    let mut deleted: Option<Tag> = None;
    let keep_x = std::mem::replace(&mut ui.spacing_mut().item_spacing.x, 4.0);
    // (one row the whole panel's width: what doesn't fit is a drag or the wheel away, the lit one brought in sight)
    let w = ui.available_width();
    egui::ScrollArea::horizontal().id_salt("tags-row").max_width(w).auto_shrink([false, true]).scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(4.0, 3.0);
            ui.spacing_mut().interact_size.y = CHIP_H;
            for t in &tags {
                if app.editor.panel.renaming.as_ref().is_some_and(|(n, _)| *n == t.name) {
                    rename_field(app, ui, t);
                    continue;
                }
                let is_lit = lit.as_deref() == Some(&t.name);
                let r = chip(app, ui, t, is_lit, is_lit && on.differs.any(), previews, w);
                if r.clicked() {
                    // (the first of two is a click like any: instant; the second takes it back)
                    let now = ui.input(|i| i.time);
                    let second = app.editor.panel.chip_at.as_ref().is_some_and(|(n, at, _)| *n == t.name && now - *at < DOUBLE_CLICK);
                    if second {
                        twice = Some(t.name.clone());
                    } else {
                        clicked = Some(t.clone());
                    }
                }
                r.context_menu(|ui| {
                    if ui.button("Renombrar").clicked() {
                        twice = Some(t.name.clone());
                        ui.close();
                    }
                    if ui.button("Eliminar").clicked() {
                        deleted = Some(t.clone());
                        ui.close();
                    }
                });
            }
            adding_field(app, ui, lang, &on);
        });
    });
    ui.spacing_mut().item_spacing.x = keep_x;
    if let Some(t) = clicked {
        app.editor.panel.chip_at = Some((t.name.clone(), ui.input(|i| i.time), app.editor.history_pos()));
        chip_clicked(app, lang, &t);
    }
    if let Some(name) = twice {
        // (the double click's first click took the chip: that goes back, a rename isn't a change of tag)
        if let Some((n, _, pos)) = app.editor.panel.chip_at.take()
            && n == name
            && app.editor.history_pos() > pos
        {
            app.editor.undo(false);
        }
        app.editor.panel.renaming = Some((name.clone(), name));
        app.editor.panel.naming_focus = false;
    }
    if let Some(t) = deleted {
        delete_tag(app, &t);
    }
}

/// + at the row's end, or the new tag's name being typed there: Enter creates it with the inspector's style, Esc leaves it.
fn adding_field(app: &mut CapikomaApp, ui: &mut egui::Ui, lang: &str, on: &On) {
    let Some(mut typed) = app.editor.panel.adding.clone() else {
        if Btn::icon_only("plus", "Nueva etiqueta con el estilo de abajo").size(Size::Sm).show(ui).clicked() {
            app.editor.panel.adding = Some(String::new());
            app.editor.panel.naming_focus = false;
        }
        return;
    };
    let te = egui::TextEdit::singleline(&mut typed).hint_text("Nombre").desired_width(NAME_W - 12.0).min_size(Vec2::new(NAME_W - 12.0, 0.0));
    let field = theme::edit(ui, te);
    if !app.editor.panel.naming_focus {
        app.editor.panel.naming_focus = true;
        field.request_focus();
    }
    let name = typed.trim().to_string();
    let problem = textstyle::tag_name_problem(&name, &app.state.pg.tags(), None);
    let field = if name.is_empty() { field } else { field.on_hover_text(problem.unwrap_or("Enter crea la etiqueta")) };
    let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
    if enter && problem.is_none() {
        new_tag(app, lang, &name, on);
    }
    if enter || field.lost_focus() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        if enter && problem.is_some() && !name.is_empty() {
            app.state.toast(problem.unwrap_or_default(), true);
        }
        app.editor.panel.adding = None;
        app.editor.panel.naming_focus = false;
    } else {
        app.editor.panel.adding = Some(typed);
    }
}

/// A chip being renamed: its name in a field in its place, a small x to delete it. Enter or leaving it renames, Esc doesn't;
/// Supr with the whole name selected, as it starts, deletes.
fn rename_field(app: &mut CapikomaApp, ui: &mut egui::Ui, t: &Tag) {
    let Some((old, mut typed)) = app.editor.panel.renaming.clone() else { return };
    let te = egui::TextEdit::singleline(&mut typed).id(egui::Id::unique("tag-rename")).desired_width(NAME_W - 12.0).min_size(Vec2::new(NAME_W - 12.0, 0.0));
    let field = theme::edit(ui, te);
    let first = !app.editor.panel.naming_focus;
    if first {
        app.editor.panel.naming_focus = true;
        field.request_focus();
        if let Some(mut st) = egui::TextEdit::load_state(ui.ctx(), field.id) {
            st.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(typed.chars().count()))));
            st.store(ui.ctx(), field.id);
        }
    }
    let name = typed.trim().to_string();
    let problem = textstyle::tag_name_problem(&name, &app.state.pg.tags(), Some(&t.name));
    let field = if let Some(p) = problem { field.on_hover_text(p) } else { field };
    let all = egui::TextEdit::load_state(ui.ctx(), field.id)
        .and_then(|s| s.cursor.char_range())
        .is_some_and(|r| r.primary.index.0.abs_diff(r.secondary.index.0) == typed.chars().count());
    let x = Btn::icon_only("x", "Eliminar esta etiqueta (también con Supr). Se puede deshacer").size(Size::Sm).show(ui);
    if first {
        x.scroll_to_me(None);
    }
    let close = x.clicked();
    let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
    if close || (all && field.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Delete))) {
        app.editor.panel.renaming = None;
        app.editor.panel.naming_focus = false;
        delete_tag(app, t);
        return;
    }
    if esc || field.lost_focus() {
        app.editor.panel.renaming = None;
        app.editor.panel.naming_focus = false;
        if !esc && name != old && problem.is_none() {
            used("tag_edit");
            rename_tag(app, t, &name);
        }
        return;
    }
    app.editor.panel.renaming = Some((old, typed));
}

/// A tag's new name: the server writes it in every guion.
fn rename_tag(app: &mut CapikomaApp, t: &Tag, name: &str) {
    let work = work_of(app);
    if let Some((_, list)) = app.state.pg.tags.as_mut()
        && let Some(x) = list.iter_mut().find(|x| x.name == t.name)
    {
        x.name = name.to_string();
    }
    for e in app.state.pg.guion.entries.iter_mut().filter(|e| guion::norm_tag(&e.tag) == guion::norm_tag(&t.name)) {
        e.tag = name.to_string();
    }
    if app.editor.panel.lit.as_deref() == Some(&t.name) {
        app.editor.panel.lit = Some(name.to_string());
    }
    app.editor.panel.follow_renamed(&t.name, name);
    app.editor.panel.save_tags_soon(&work, Some((t.name.clone(), name.to_string())));
}

/// What a tag says, whole: a chip's tooltip.
fn tag_said(app: &CapikomaApp, t: &Tag) -> String {
    let family = app.editor.open.as_ref().and_then(|o| textstyle::tag_family(t, &o.families)).unwrap_or_else(|| {
        let file = t.font.rsplit('/').next().unwrap_or_default();
        if file.is_empty() { "la de la obra".to_string() } else { file.rsplit_once('.').map_or(file, |(n, _)| n).to_string() }
    });
    let size = t.size.as_f64().map_or("automático".to_string(), |s| format!("{s} pt"));
    let outline = if t.stroke.width > 0.0 { format!("{} px, {}", t.stroke.width, t.stroke.color) } else { "sin contorno".to_string() };
    let color = if t.color.is_empty() { "#000000" } else { t.color.as_str() };
    let mut said = format!("{}\nFuente: {family}\nTamaño: {size}\nColor: {color}\nContorno: {outline}", guion::tag_shown(&t.name));
    if t.gradient.is_some() {
        said.push_str("\nRelleno: degradado");
    }
    if let Some(s) = &t.shadow {
        said.push_str(&format!("\nSombra: {}, {} px", s.color, s.distance));
    }
    said
}

/// The font file a tag's sample is drawn in: its own, else the work's.
pub(crate) fn sample_file(app: &CapikomaApp, t: &Tag) -> Option<String> {
    let file = t.font.trim_start_matches("fonts/");
    let lib = app.editor.panel.lib.ready();
    if file.is_empty() {
        return lib.and_then(|l| l.work.first().cloned());
    }
    // (a tag can keep a family's name when the manifest doesn't know the file)
    if [".ttf", ".otf", ".woff", ".woff2"].iter().any(|e| file.to_lowercase().ends_with(e)) {
        return Some(file.to_string());
    }
    file_of_family(app, file)
}

/// A tag's chip: its whole name in the app's font, beside a sample of the tag's font and colour. `mark`: what's selected differs
/// from it. `row`: the most a chip may take: a name wider than that goes on two lines.
fn chip(app: &mut CapikomaApp, ui: &mut egui::Ui, t: &Tag, on: bool, mark: bool, previews: bool, row: f32) -> egui::Response {
    let file = sample_file(app, t);
    let sample = previews;
    let tex = file.filter(|_| sample).and_then(|f| app.editor.panel.previews.get(&f, "Aa"));
    const PAD: f32 = 6.0;
    let room = (row - 2.0 * PAD - if sample { SAMPLE_W + 4.0 } else { 0.0 }).max(40.0);
    let font = egui::FontId::proportional(theme::fs_sm());
    let name = ui.painter().layout(guion::tag_shown(&t.name), font, Color32::PLACEHOLDER, room);
    let width = name.size().x.ceil() + 2.0 * PAD + if sample { SAMPLE_W + 4.0 } else { 0.0 };
    let (rect, r) = ui.allocate_exact_size(Vec2::new(width, CHIP_H.max(name.size().y + 6.0)), egui::Sense::click());
    in_sight(&r);
    let look = theme::look_of(true, false, r.hovered(), r.is_pointer_button_down_on());
    let (fill, line, ink) = if on { theme::paint(theme::Kind::Primary, look) } else { theme::paint(theme::Kind::Secondary, look) };
    ui.painter().rect(rect, CornerRadius::same(theme::radius().saturating_sub(2)), fill, Stroke::new(1.0, line), egui::StrokeKind::Inside);
    let mut x = rect.left() + PAD;
    if sample {
        // (on its own plate: a tag's colour reads the same on any chip, lit or not, in any theme)
        let color = if t.color.is_empty() { "#000000" } else { t.color.as_str() };
        let rgb = guion::rgb(color).unwrap_or([0, 0, 0]);
        let tint = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
        let plate = if guion::lightness(color) < 0.55 { Color32::from_rgb(0xf4, 0xf1, 0xe8) } else { Color32::from_rgb(0x22, 0x22, 0x26) };
        let at = egui::Rect::from_center_size(egui::pos2(x + SAMPLE_W / 2.0, rect.center().y), Vec2::new(SAMPLE_W, CHIP_H - 6.0));
        ui.painter().rect_filled(at, CornerRadius::same(3), plate);
        if let Some(tx) = tex {
            let (size, uv) = fontpreview::fitted(&tx, SAMPLE_H, SAMPLE_W - 2.0);
            ui.painter().image(tx.id(), egui::Rect::from_center_size(at.center(), size), uv, tint);
        } else {
            // (until its font is drawn, or with none to draw it: the same sample in the app's letters)
            ui.painter().text(at.center(), egui::Align2::CENTER_CENTER, "Aa", egui::FontId::proportional(SAMPLE_H - 2.0), tint);
        }
        x += SAMPLE_W + 4.0;
    }
    ui.painter().galley(egui::pos2(x, rect.center().y - name.size().y / 2.0), name, ink);
    if mark {
        // (it shows on the lit chip's fill, in any theme: the panel's colour, ringed in the chip's ink)
        ui.painter().circle(egui::pos2(rect.right() - 4.0, rect.top() + 4.0), 3.0, theme::panel(), Stroke::new(1.5, ink));
    }
    // (lit just now: in sight; after that the row is the person's to scroll)
    if on && app.editor.panel.lit_seen.as_deref() != Some(&t.name) {
        app.editor.panel.lit_seen = Some(t.name.clone());
        // (only when the row hides it: otherwise it would just take the block back up, from under the person's hand)
        let seen = ui.clip_rect().x_range();
        if !seen.contains(r.rect.left()) || !seen.contains(r.rect.right()) {
            r.scroll_to_me(None);
        }
    }
    theme::ring(ui, &r);
    let shown = guion::tag_shown(&t.name);
    let label = if mark { format!("Etiqueta {shown} (difiere)") } else { format!("Etiqueta {shown}") };
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
    let what = tag_said(app, t);
    let tip = if mark {
        format!("{what}\n\nLo seleccionado difiere de ella. Clic: volver a su estilo. Doble clic: renombrar")
    } else {
        format!("{what}\n\nClic: usarla. Doble clic: renombrar o eliminar")
    };
    r.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// The tag leaves the list now; Deshacer brings it back. The entries that say it stay in the guion, their texts as they are.
fn delete_tag(app: &mut CapikomaApp, t: &Tag) {
    used("tag_delete");
    let work = work_of(app);
    let before = app.state.pg.tags().to_vec();
    if let Some((_, list)) = app.state.pg.tags.as_mut() {
        list.retain(|x| x.name != t.name);
    }
    if app.editor.panel.lit.as_deref() == Some(&t.name) {
        app.editor.panel.lit = None;
        app.editor.panel.next = None;
    }
    app.editor.panel.save_tags_soon(&work, None);
    app.state.tag_deleted(&t.name, &work, before);
}

/// The selected text marked in every pane (and the list's selection is this one): what is selected is seen wherever it's
/// looked at. Nothing while it's being typed: the type tool's caret is there.
pub fn highlight(app: &CapikomaApp, ui: &egui::Ui, panes: &[(String, egui::Rect)]) {
    let Some(lang) = app.editor.panel.lang.as_deref() else { return };
    if app.editor.typing() || app.editor.full() || app.editor.perspective_open() {
        return;
    }
    let Some(size) = app.editor.page_size_of() else { return };
    let Some(q) = mirror_quad(app, ui.ctx(), lang) else { return };
    for (_, rect) in panes {
        let corners: Vec<egui::Pos2> = q.iter().filter_map(|p| app.editor.pane_point(*rect, size, *p)).collect();
        if corners.len() == 4 {
            let mut points = corners;
            points.push(points[0]);
            ui.painter_at(*rect).add(egui::Shape::line(points, Stroke::new(1.5, theme::accent())));
        }
    }
}

/// The selected text's frame as the panes mark it, in the page's pixels: where it is now, also while Seleccionar drags it
/// on the live canvas (Capishot moves it as a preview until it's let go: here it goes by the pointer, as its ΔX/ΔY do; with
/// Mayús along one axis). Its handles' turn and box already are the drag's.
pub fn mirror_quad(app: &CapikomaApp, ctx: &egui::Context, lang: &str) -> Option<[[f64; 2]; 4]> {
    let id = app.editor.active_text(lang)?;
    let s = app.editor.open.as_ref().and_then(|o| o.texts.get(&id))?;
    let q = app.editor.text_quad(id).unwrap_or_else(|| s.quad.unwrap_or_else(|| textstyle::box_quad(s.bounds)));
    let t = app.editor.xform?;
    let held = app.editor.text_tool() == Some(crate::editor::TextTool::Select) && !app.editor.grip_held();
    let (down, origin, now, shift) = ctx.input(|i| (i.pointer.primary_down(), i.pointer.press_origin(), i.pointer.latest_pos(), i.modifiers.shift));
    let (Some(o), Some(p)) = (origin, now) else { return Some(q) };
    let on_text = {
        let screen: Vec<egui::Pos2> = q.iter().map(|c| t.to_screen(*c)).collect();
        t.canvas_rect().contains(o) && inside(&screen, o)
    };
    if !(held && down && on_text) {
        return Some(q);
    }
    let (a, b) = (t.to_doc(o), t.to_doc(p));
    let (mut dx, mut dy) = (b[0] - a[0], b[1] - a[1]);
    if shift {
        if dx.abs() >= dy.abs() { dy = 0.0 } else { dx = 0.0 }
    }
    Some(q.map(|c| [c[0] + dx, c[1] + dy]))
}

/// Whether point `p` is inside the polygon `poly` (a text's frame on screen, turned or not).
fn inside(poly: &[egui::Pos2], p: egui::Pos2) -> bool {
    let mut odd = false;
    let n = poly.len();
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + n - 1) % n]);
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            odd = !odd;
        }
    }
    odd
}

/// The keys of a selected text, wherever the pointer is: the arrows move it (Shift: by 10), Delete deletes it, Esc lets
/// go. -> a text is selected: the arrows aren't the pages'.
pub fn keys(app: &mut CapikomaApp, ui: &egui::Ui) -> bool {
    let lang = app.editor.panel.lang.clone();
    let id = lang.as_deref().and_then(|l| app.editor.active_text(l));
    let free = !app.editor.typing()
        && !app.editor.full()
        && !app.editor.perspective_open()
        && app.state.pages_menu.is_none()
        && ui.ctx().memory(|m| m.focused().is_none());
    let on = id.is_some() && free;
    app.editor.moving.store(on, Ordering::Relaxed);
    let (Some(id), Some(lang), true) = (id, lang, on) else { return false };
    let popup = egui::Popup::is_any_open(ui.ctx()) || super::color::picker_is_open(ui.ctx());
    let (mut dx, mut dy) = (0, 0);
    let mut del = false;
    let mut esc = false;
    ui.input_mut(|i| {
        i.events.retain(|e| {
            if let egui::Event::Key { key, pressed: true, modifiers, .. } = e {
                let by = if modifiers.shift { 10 } else { 1 };
                match key {
                    egui::Key::ArrowLeft => dx -= by,
                    egui::Key::ArrowRight => dx += by,
                    egui::Key::ArrowUp => dy -= by,
                    egui::Key::ArrowDown => dy += by,
                    egui::Key::Delete | egui::Key::Backspace => del = true,
                    _ => {
                        return true;
                    }
                }
                return false;
            }
            true
        });
        // (with Buscar fuente in hand, Esc is its: it leaves the tool, the text stays selected)
        esc = app.editor.paste.is_none() && !popup && !app.editor.panel.find.on && i.key_pressed(egui::Key::Escape);
    });
    // (several chosen: they all move, or go, together)
    let mut ids = app.editor.selected_texts(&lang);
    if ids.is_empty() {
        ids.push(id);
    }
    if (dx != 0 || dy != 0)
        && let Err(e) = app.editor.nudge_texts(&ids, dx, dy)
    {
        app.state.toast(format!("No se pudo mover el texto: {e}"), true);
    }
    if del {
        used("text_delete");
        if let Err(e) = app.editor.delete_texts(&ids, &lang) {
            app.state.toast(format!("No se pudo eliminar el texto: {e}"), true);
        }
    }
    if esc {
        app.editor.deselect_text(&lang);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pickers_groups_each_font_once() {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        let (work, page, lib) = (s(&["a.ttf"]), s(&["a.ttf", "b.ttf"]), s(&["a.ttf", "b.ttf", "c.ttf"]));
        let name = |f: &str| if f == "c.ttf" { "Komika Text".to_string() } else { String::new() };
        let rows = pick_rows("", &work, &page, &lib, &[], name);
        let f = |x: &str| PickRow::Font(x.to_string());
        assert_eq!(rows, [PickRow::Head("De la obra"), f("a.ttf"), PickRow::Head("En esta página"), f("b.ttf"), PickRow::Head("Biblioteca"), f("c.ttf")]);
        // (a search by file or by family; a group with nothing left has no title)
        assert_eq!(pick_rows("KOMIKA", &work, &page, &lib, &[], name), [PickRow::Head("Biblioteca"), f("c.ttf")]);
        assert_eq!(pick_rows(" b.t ", &work, &page, &lib, &[], name), [PickRow::Head("En esta página"), f("b.ttf")]);
        assert_eq!(pick_rows("nada", &work, &page, &lib, &[], name), []);
        // (this PC's come last, are searched by their names, and aren't library fonts to the wheel)
        let pc = [(4, "Arial".to_string()), (9, "Times New Roman".to_string())];
        let rows = pick_rows("", &[], &[], &lib[..1], &pc, name);
        assert_eq!(rows, [PickRow::Head("Biblioteca"), f("a.ttf"), PickRow::Head(PC_HEAD), PickRow::Pc(4), PickRow::Pc(9)]);
        assert_eq!(pick_rows("TIMES", &work, &page, &lib, &pc, name), [PickRow::Head(PC_HEAD), PickRow::Pc(9)]);
    }

    /// The rows made once per search: this must stay far under a frame with the library's 1860 names and 600 of this PC
    /// (a release build is ten times this; the frames that reuse them don't come here).
    #[test]
    fn a_search_through_thousands_of_names_fits_a_frame() {
        let lib: Vec<String> = (0..1860).map(|i| format!("Carpeta {}/Fuente número {i}.ttf", i % 40)).collect();
        let fam: std::collections::HashMap<&str, String> = lib.iter().enumerate().map(|(i, f)| (f.as_str(), format!("Family Name {i}"))).collect();
        let pc: Vec<(usize, String)> = (0..600).map(|i| (i, format!("Font Installed {i} Bold Italic"))).collect();
        let name = |f: &str| fam.get(f).cloned().unwrap_or_default();
        let t = std::time::Instant::now();
        let rows = pick_rows("italic", &[], &[], &lib, &pc, name);
        assert_eq!(rows.len(), 601);
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        eprintln!("one search: {ms:.2} ms");
        assert!(ms < 160.0, "{ms} ms");
    }
}
