//! Replicar tipeo: a language's texts take the place and form of another's (the owner's case: ES finished, EN with its own
//! guion, only the positions wanted). Three parts: what goes where (`plan`, pure, table-tested), the line that says it
//! before pressing, and the doing on a page document (`lay_all`): the open page's, inside one step of its history, so its
//! ops, its Ctrl+Z and the other copies are those of any text a person changes; or for Todo el capítulo a document of the
//! page's kit in a Capishot of its own off the frame, its ops the difference (`text_ops`), posted as a person's are.
//!
//! The fit is page.py's for a translation in its base's place (`refit_like`, `best_layout`, `wrap_options`) and
//! script.rs's `fit_words` for new words in a text: lines as wide as it was if that fits, else the room's biggest letters,
//! the text's middle where it was, an entry's own line breaks win. Here the letters are measured by Capishot, which is
//! what draws them. A box or a shape wraps by itself: only its letters shrink, until none is left out. Nothing grows.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
#[cfg(not(target_arch = "wasm32"))]
use std::sync::atomic::Ordering;

use capishot_host::{DocumentId, ExecOptions, Host};
use serde_json::{Value, json};

use crate::api::{ScriptEntry, ScriptView, Tag};
use crate::editor::Snap;
use crate::textstyle::{self, FxChange, Keys, Names, Run, Text};

/// A text set under this much of its source's size is marked (Textos list, the notice): the words don't really fit.
pub const SMALL: f64 = 0.7;
/// The smallest letters a fit goes to, against the source's: a long translation stops here, and is said.
const LEAST: f64 = 0.35;
/// A point text's room over its source's letters (page.py refit_like's `grow`).
const GROW: (f64, f64) = (1.12, 1.10);
/// A balloon's margin, as a paste takes it (script.rs room_of).
const BALLOON_INSET: f64 = 0.14;

// ---- what goes where

/// An entry of a guion as the plan reads it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ent {
    pub id: String,
    pub tag: String,
    pub text: String,
    pub layer: Option<String>,
    /// A person changed its text's style (a tool's lettering differs from its tag in every text, and that says nothing).
    pub styled: bool,
}

impl From<&ScriptEntry> for Ent {
    fn from(e: &ScriptEntry) -> Ent {
        Ent { id: e.id.clone(), tag: e.tag.clone(), text: e.text.clone(), layer: e.layer.clone(), styled: e.styled }
    }
}

/// A text on the page, in reading order: its address and its words.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Txt {
    pub path: String,
    pub words: String,
}

/// Where a source text's copy goes.
#[derive(Clone, Debug, PartialEq)]
pub enum Put {
    /// A new layer, named so.
    New(String),
    /// A text of this language already there moves to it and takes its form.
    Move(String),
}

/// One source text and what it becomes.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub src: usize,
    pub put: Put,
    /// New words (None: it keeps its own).
    pub words: Option<String>,
    /// The entry of this language to link it to.
    pub entry: Option<usize>,
    /// It has its entry already.
    pub linked: bool,
    /// The entry's tag when the source text's is another; with that one when a person styled the text: what differs from it
    /// stays. A tool's lettering takes the entry's tag whole.
    pub tag: Option<(String, Option<String>)>,
}

/// What a page's replica does, in numbers.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    pub items: Vec<Item>,
    /// Texts of this language deleted first (Reemplazar todo).
    pub remove: Vec<String>,
    /// Entries left without a text.
    pub unplaced: usize,
    /// Source texts no entry takes.
    pub uncopied: usize,
    /// Texts of this language that stay where they are.
    pub stay: usize,
    /// The words are this language's guion (else the source's as they are, or a guion just copied).
    pub by_guion: bool,
    /// Entries left without a text whose text isn't on the page: an old link of theirs, to a name just made again, isn't taken back.
    pub loose: Vec<usize>,
}

impl Plan {
    pub fn made(&self) -> usize {
        self.items.iter().filter(|i| matches!(i.put, Put::New(_))).count()
    }

    pub fn moved(&self) -> usize {
        self.items.iter().filter(|i| matches!(i.put, Put::Move(_))).count()
    }

    /// Entries that end on the page.
    pub fn placed(&self) -> usize {
        self.items.iter().filter(|i| i.entry.is_some() || i.linked).count()
    }
}

fn fragment(name: &str) -> Option<(u64, u64)> {
    let mut it = name.strip_prefix("fragment_")?.split('_');
    Some((it.next()?.parse().ok()?, it.next().and_then(|k| k.parse().ok()).unwrap_or(0)))
}

fn name_of(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn plain(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

/// A free layer name in the group for a copy of `source`: the same item, so what waits for Manga LaMa holds it as it holds
/// the source. `taken`: every name of the group, those to be deleted too (a create and a delete of one name would cross).
fn free_name(source: &str, taken: &mut HashSet<String>) -> String {
    let n = fragment(source).map(|f| f.0);
    let n = n.unwrap_or_else(|| taken.iter().filter_map(|t| fragment(t)).map(|f| f.0).max().unwrap_or(0) + 1);
    let name = if !taken.contains(source) && fragment(source).is_some() {
        source.to_string()
    } else {
        (1..).map(|k| format!("fragment_{n}_{k}")).find(|c| !taken.contains(c)).unwrap_or_default()
    };
    taken.insert(name.clone());
    name
}

/// Which entry goes on which source text: entry N on text N; when the two guiones run side by side (as many entries, or a
/// guion just copied) by the source's own links, which beat the reading order where a person placed them out of it.
fn entry_of_source(src: &[Txt], src_ents: &[Ent], ents: &[Ent], from: usize, copied: bool) -> Vec<Option<usize>> {
    let mut out: Vec<Option<usize>> = vec![None; src.len()];
    let at = |layer: &str| src.iter().position(|t| t.path == layer);
    let n = ents.len().saturating_sub(from);
    let side_by_side = copied || (n == src_ents.len() && src_ents.iter().any(|e| e.layer.is_some()));
    if side_by_side {
        for (k, se) in src_ents.iter().enumerate().take(n) {
            if let Some(i) = se.layer.as_deref().and_then(at) {
                out[i] = Some(from + k);
            }
        }
        if copied {
            return out;
        }
        // (what no link says, in order)
        let taken: HashSet<usize> = out.iter().flatten().copied().collect();
        let mut free = (from..ents.len()).filter(|e| !taken.contains(e));
        for s in out.iter_mut().filter(|s| s.is_none()) {
            *s = free.next();
        }
        return out;
    }
    for (i, s) in out.iter_mut().enumerate() {
        *s = (from + i < ents.len()).then_some(from + i);
    }
    out
}

/// What a page's replica does. `src`, `have`: the source's texts and this language's, in reading order; `ents`: this
/// language's guion as it is when the words go in (a copy written first); `copied_from`: the entries from there on were just
/// copied from `src_ents` (an Añadir al final's are the last ones); `replace_all`: this language's texts go first.
pub fn plan(src: &[Txt], src_ents: &[Ent], have: &[Txt], ents: &[Ent], copied_from: Option<usize>, replace_all: bool) -> Plan {
    let mut taken: HashSet<String> = have.iter().map(|t| name_of(&t.path).to_string()).collect();
    let mut p = Plan { by_guion: !ents.is_empty() && copied_from.is_none(), ..Plan::default() };
    if replace_all {
        p.remove = have.iter().map(|t| t.path.clone()).collect();
    }
    let have: &[Txt] = if replace_all { &[] } else { have };
    let from = copied_from.unwrap_or(0);
    let of_src = entry_of_source(src, src_ents, ents, from, copied_from.is_some());
    let exists = |layer: &str| have.iter().any(|t| t.path == layer);
    let linked: HashSet<&str> = ents.iter().filter_map(|e| e.layer.as_deref()).filter(|l| exists(l)).collect();
    let src_ent = |t: &Txt| src_ents.iter().find(|e| e.layer.as_deref() == Some(&t.path));
    let mut moved: HashSet<String> = HashSet::new();
    for (i, t) in src.iter().enumerate() {
        let entry = of_src[i];
        let tag_of = |e: usize| -> Option<(String, Option<String>)> {
            let (now, was) = (&ents[e].tag, src_ent(t));
            (was.map_or(textstyle::DEFAULT_TAG, |w| w.tag.as_str()) != now).then(|| (now.clone(), was.filter(|w| w.styled).map(|w| w.tag.clone())))
        };
        // ---- this entry's text, there already: it moves, with its words
        if let Some(e) = entry
            && let Some(l) = ents[e].layer.clone().filter(|l| exists(l))
        {
            moved.insert(l.clone());
            p.items.push(Item { src: i, put: Put::Move(l), words: None, entry: None, linked: true, tag: tag_of(e) });
            continue;
        }
        // ---- a text of this language in the same item and no one's: never a second copy on top
        let same_item = fragment(name_of(&t.path)).map(|f| f.0).and_then(|n| {
            have.iter().find(|h| !linked.contains(h.path.as_str()) && !moved.contains(&h.path) && fragment(name_of(&h.path)).is_some_and(|f| f.0 == n))
        });
        if let Some(h) = same_item {
            moved.insert(h.path.clone());
            // (its words stay; only the same words link it, Enlazar en orden does the rest)
            let link = entry.filter(|e| plain(&ents[*e].text) == plain(&h.words));
            if entry.is_some() && link.is_none() {
                p.unplaced += 1;
            }
            p.items.push(Item { src: i, put: Put::Move(h.path.clone()), words: None, entry: link, linked: false, tag: link.and_then(tag_of) });
            continue;
        }
        match entry {
            Some(e) => p.items.push(Item {
                src: i,
                put: Put::New(free_name(name_of(&t.path), &mut taken)),
                words: Some(ents[e].text.clone()),
                entry: Some(e),
                linked: false,
                tag: tag_of(e),
            }),
            // (this language has its guion and no entry for it: there are no words to put)
            None if p.by_guion => p.uncopied += 1,
            None => p.items.push(Item {
                src: i,
                put: Put::New(free_name(name_of(&t.path), &mut taken)),
                words: Some(t.words.clone()),
                entry: None,
                linked: false,
                tag: None,
            }),
        }
    }
    let on_src: HashSet<usize> = of_src.iter().flatten().copied().collect();
    p.unplaced += ents
        .iter()
        .enumerate()
        .filter(|(k, e)| !on_src.contains(k) && !e.layer.as_deref().is_some_and(exists) && (copied_from.is_none() || *k >= from))
        .count();
    p.stay = have.iter().filter(|t| !moved.contains(&t.path)).count();
    let on_page: HashSet<usize> = p.items.iter().filter_map(|i| i.entry).collect();
    p.loose = (0..ents.len()).filter(|k| !on_page.contains(k) && !ents[*k].layer.as_deref().is_some_and(exists)).collect();
    p
}

fn many(n: usize, one: &str, more: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { more })
}

fn up(lang: &str) -> String {
    lang.to_uppercase()
}

/// The line under the choices: what will happen, in numbers.
pub fn line(p: &Plan, n_src: usize, n_ents: usize, from: &str, to: &str, copied: bool) -> String {
    let (from_u, to_u) = (up(from), up(to));
    let texts = |n: usize| many(n, "texto", "textos");
    let mut out = if p.by_guion {
        let mut s = format!("{} de {from_u}, {} de {to_u}: ", texts(n_src), many(n_ents, "entrada", "entradas"));
        s += &if p.placed() == 1 { "1 queda colocada".to_string() } else { format!("{} quedan colocadas", p.placed()) };
        if p.unplaced > 0 {
            s += &format!(" y {} sin colocar", p.unplaced);
        }
        if p.uncopied > 0 {
            s += &format!(", {} de {from_u} sin copiar", many(p.uncopied, "texto", "textos"));
        }
        s
    } else if copied {
        format!("{} con su entrada del guion copiado de {from_u}", texts(p.items.len()))
    } else {
        format!("{to_u} no tiene guion: {} con las palabras de {from_u}, tal como están", texts(p.items.len()))
    };
    out.push('.');
    if !p.remove.is_empty() {
        out += &format!(" Se borran los {} de {to_u} antes de copiar.", texts(p.remove.len()));
    }
    if p.moved() > 0 {
        let m = p.moved();
        out += &format!(" {} de {to_u} ya {} a su sitio con sus palabras.", texts(m), if m == 1 { "colocado va" } else { "colocados van" });
    }
    if p.stay > 0 {
        out += &format!(
            " {} de {to_u} {} donde {}.",
            texts(p.stay),
            if p.stay == 1 { "se queda" } else { "se quedan" },
            if p.stay == 1 { "está" } else { "están" }
        );
    }
    out
}

/// What the guion does with the source's entries.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GuionHow {
    /// Nothing.
    #[default]
    Off,
    /// This language has none: the source's, as it is.
    Copy,
    Append,
    Replace,
}

/// The guion written, or None when it stays: its text and where the copied entries start in it (`had`: this language's
/// entries before).
pub fn guion_after(how: GuionHow, mine: &str, had: usize, source: &str) -> Option<(String, usize)> {
    match how {
        GuionHow::Off => None,
        GuionHow::Copy | GuionHow::Replace => Some((source.to_string(), 0)),
        GuionHow::Append if mine.trim().is_empty() => Some((source.to_string(), 0)),
        GuionHow::Append => Some((format!("{}\n\n{}", mine.trim_end(), source.trim_start()), had)),
    }
}

/// Ways to break `words` into lines (page.py `wrap_options`, script.rs's): as written with its own breaks and nothing else;
/// without any, 1 to 12 balanced lines.
pub fn wrap_options(words: &str) -> Vec<String> {
    if words.contains('\n') {
        return vec![words.to_string()];
    }
    let w: Vec<&str> = words.split_whitespace().collect();
    let total: usize = w.iter().map(|x| x.chars().count()).sum::<usize>() + w.len().saturating_sub(1);
    let mut out: Vec<String> = vec![];
    for k in 1..=w.len().clamp(1, 12) {
        let each = total as f64 / k as f64;
        let (mut lines, mut cur) = (vec![], String::new());
        for x in &w {
            if !cur.is_empty() && (cur.chars().count() + 1 + x.chars().count()) as f64 > each * 1.15 && lines.len() < k - 1 {
                lines.push(std::mem::take(&mut cur));
            }
            if !cur.is_empty() {
                cur.push(' ');
            }
            cur.push_str(x);
        }
        lines.push(cur);
        let o = lines.join("\n");
        if !out.contains(&o) {
            out.push(o);
        }
    }
    out
}

/// Of each way's letters measured `(w, h)`, the one to use and how much it has to shrink: as wide as the source was if that
/// fits at its size, else the first that fits, else the biggest letters (script.rs fit_words).
pub fn pick_fit(options: &[(f64, f64)], src: (f64, f64), room: (f64, f64)) -> (usize, f64) {
    let shrink = |(w, h): (f64, f64)| (room.0 / w.max(1.0)).min(room.1 / h.max(1.0)).min(1.0);
    if let Some(i) = options.iter().position(|o| o.0 <= src.0 * 1.1 && shrink(*o) >= 1.0) {
        return (i, 1.0);
    }
    if let Some(i) = options.iter().position(|o| shrink(*o) >= 1.0) {
        return (i, 1.0);
    }
    let best = options.iter().enumerate().max_by(|a, b| shrink(*a.1).total_cmp(&shrink(*b.1))).map_or(0, |(i, _)| i);
    (best, options.get(best).map_or(1.0, |o| shrink(*o)))
}

// ---- the doing

/// A text's perspective as the document keeps it: from its plain frame to where it's drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Persp {
    pub h: [f64; 9],
    pub frame: [f64; 4],
}

impl Persp {
    /// The map from `frame` `[x0, y0, x1, y1]` to the corners `quad` (top left, clockwise), as `document.inspect` says them. A
    /// frame or corners with no area: none.
    pub fn of(frame: [f64; 4], quad: [[f64; 2]; 4]) -> Option<Persp> {
        let (w, h) = (frame[2] - frame[0], frame[3] - frame[1]);
        let [[x0, y0], [x1, y1], [x2, y2], [x3, y3]] = quad;
        // (the unit square to the corners, Heckbert's)
        let (dx1, dx2, sx) = (x1 - x2, x3 - x2, x0 - x1 + x2 - x3);
        let (dy1, dy2, sy) = (y1 - y2, y3 - y2, y0 - y1 + y2 - y3);
        let det = dx1 * dy2 - dx2 * dy1;
        if w.abs() < 1e-9 || h.abs() < 1e-9 || det.abs() < 1e-9 {
            return None;
        }
        let g = (sx * dy2 - dx2 * sy) / det;
        let k = (dx1 * sy - sx * dy1) / det;
        let (a, b, c) = (x1 - x0 + g * x1, x3 - x0 + k * x3, x0);
        let (d, e, f) = (y1 - y0 + g * y1, y3 - y0 + k * y3, y0);
        // (the frame to the unit square first)
        let (u, v) = (-frame[0] / w, -frame[1] / h);
        Some(Persp { h: [a / w, b / h, a * u + b * v + c, d / w, e / h, d * u + e * v + f, g / w, k / h, g * u + k * v + 1.0], frame })
    }

    fn at(&self, p: [f64; 2]) -> [f64; 2] {
        let m = &self.h;
        let w = (m[6] * p[0] + m[7] * p[1] + m[8]).max(1e-9);
        [(m[0] * p[0] + m[1] * p[1] + m[2]) / w, (m[3] * p[0] + m[4] * p[1] + m[5]) / w]
    }
}

/// What every text of a page's replica needs.
pub struct Ask<'a> {
    pub to: &'a str,
    pub tags: &'a [Tag],
    pub names: Names<'a>,
    /// The room of each item of the page, for a point text: `[w, h]` in the page's px.
    pub rooms: &'a HashMap<u64, [f64; 2]>,
}

/// What a page's replica did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Done {
    pub made: usize,
    pub moved: usize,
    /// (Its layer, how much of the source's size it has) for what shrank under `SMALL`.
    pub small: Vec<(String, f64)>,
    /// (Entry, layer) of the new texts.
    pub links: Vec<(usize, String)>,
    /// `Plan::loose`.
    pub loose: Vec<usize>,
}

/// Where the lines of `type.info` are, in the text's own space: `[x0, y0, x1, y1]`.
fn extent(info: &Value) -> Option<[f64; 4]> {
    let lines = info["lines"].as_array().filter(|l| !l.is_empty())?;
    let f = |l: &Value, k: &str| l[k].as_f64().unwrap_or(0.0);
    let mut e = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    for l in lines {
        let base = f(l, "baseline");
        e = [e[0].min(f(l, "x0")), e[1].min(base - f(l, "ascent")), e[2].max(f(l, "x1")), e[3].max(base + f(l, "descent"))];
    }
    Some(e)
}

/// How many letters of its words `type.info` left out: what's past the last line its shape has room for is laid nowhere.
pub(crate) fn letters_left_out(info: &Value) -> usize {
    let end = info["lines"].as_array().into_iter().flatten().filter_map(|l| l["end"].as_u64()).max().unwrap_or(0) as usize;
    info["text"].as_str().map_or(0, |t| t.chars().skip(end).filter(|c| !c.is_whitespace()).count())
}

/// Whether `type.info`'s lines break badly: a line that starts with a closing mark («.», «,», «!»), or a word cut leaving
/// two letters or fewer on a side («SIENT / O», «RIND / O»). A shape too narrow for its words at their size.
pub(crate) fn breaks_badly(info: &Value) -> bool {
    let Some(text) = info["text"].as_str() else { return false };
    let chars: Vec<char> = text.chars().collect();
    let lines: Vec<(usize, usize)> =
        info["lines"].as_array().into_iter().flatten().map(|l| (l["start"].as_u64().unwrap_or(0) as usize, l["end"].as_u64().unwrap_or(0) as usize)).collect();
    let letter = |i: usize| chars.get(i).is_some_and(|c| c.is_alphanumeric());
    for pair in lines.windows(2) {
        let (prev_end, next_start) = (pair[0].1, pair[1].0);
        let first = (next_start..chars.len()).find(|&i| !chars[i].is_whitespace());
        if first.is_some_and(|i| ".,;:!?…»)".contains(chars[i])) {
            return true;
        }
        // (a word cut: letters on both sides of the break)
        if prev_end > 0 && letter(prev_end - 1) && letter(next_start) {
            let before = (0..prev_end).rev().take_while(|&i| letter(i)).count();
            let after = (next_start..chars.len()).take_while(|&i| letter(i)).count();
            if before <= 2 || after <= 2 {
                return true;
            }
        }
    }
    false
}

fn every_letter_laid(info: &Value) -> bool {
    letters_left_out(info) == 0
}

/// Text `id`'s letters made smaller, a step at a time, until its lines break well (see [`breaks_badly`]), keeping
/// `least` of their size at least; inside the caller's step.
pub(crate) fn unbreak_words(h: &mut Host, page: DocumentId, id: u64, least: f64) -> Result<(), String> {
    let mut on = On { h, page };
    let base = on.info(id)?["runs"].clone();
    let mut k = 1.0;
    for _ in 0..6 {
        if !breaks_badly(&on.info(id)?) || k * 0.9 < least {
            break;
        }
        k *= 0.9;
        on.scale(id, &base, k)?;
    }
    Ok(())
}

/// A text with no balloon, wider than `room` lets it be: its words broken in lines as a letterer does (balanced, the
/// first that fits as big as it is), its middle where it was; one line more of room below the raw's at most. -> how much
/// of their size its letters still need to give (1.0: none).
pub(crate) fn wrap_to_room(h: &mut Host, page: DocumentId, id: u64, room: (f64, f64)) -> Result<f64, String> {
    let mut on = On { h, page };
    let info = on.info(id)?;
    let Some(words) = info["text"].as_str().map(str::to_string) else { return Ok(1.0) };
    let Some(was) = extent(&info) else { return Ok(1.0) };
    let options = wrap_options(&words);
    if options.len() < 2 {
        return Ok(1.0);
    }
    let mut sizes = vec![];
    for o in &options {
        on.x("type.edit", json!({"layer": id, "text": o}))?;
        let e = extent(&on.info(id)?).unwrap_or([0.0, 0.0, 1.0, 1.0]);
        sizes.push((e[2] - e[0], e[3] - e[1]));
    }
    let line = sizes[0].1;
    let (best, k) = pick_fit(&sizes, room, (room.0, room.1 + line));
    on.x("type.edit", json!({"layer": id, "text": options[best]}))?;
    let now = extent(&on.info(id)?).unwrap_or(was);
    let (dx, dy) = (((was[0] + was[2]) - (now[0] + now[2])) / 2.0, ((was[1] + was[3]) - (now[1] + now[3])) / 2.0);
    if dx.abs() > 0.5 || dy.abs() > 0.5 {
        on.x("type.edit", json!({"layer": id, "move": [dx.round() as i64, dy.round() as i64]}))?;
    }
    Ok(k)
}

/// Where a Spanish word may be cut with a hyphen, as a letterer cuts it («ESCLA-VOS», «AGRADE-CEMOS»): between a vowel
/// and the consonant that starts the next syllable, or between two consonants that don't go together (BL, BR, CH, CL,
/// CR, DR, FL, FR, GL, GR, LL, PL, PR, RR, TR stay together); at least three letters on each side. -> char positions.
pub(crate) fn hyphen_points(word: &str) -> Vec<usize> {
    let c: Vec<char> = word.chars().collect();
    let vowel = |x: char| "AEIOUÁÉÍÓÚÜaeiouáéíóúü".contains(x);
    let letter = |x: char| x.is_alphabetic();
    let pair = |a: char, b: char| {
        let p: String = [a, b].iter().flat_map(|x| x.to_uppercase()).collect();
        matches!(p.as_str(), "BL" | "BR" | "CH" | "CL" | "CR" | "DR" | "FL" | "FR" | "GL" | "GR" | "LL" | "PL" | "PR" | "RR" | "TR")
    };
    let mut out = vec![];
    for i in 3..c.len().saturating_sub(2) {
        if !(letter(c[i - 1]) && letter(c[i]) && c[i..].iter().filter(|x| letter(**x)).count() >= 3) {
            continue;
        }
        // V|CV
        let v_cv = vowel(c[i - 1]) && !vowel(c[i]) && c.get(i + 1).is_some_and(|x| vowel(*x));
        // VC|CV (not a pair that goes together)
        let vc_cv = !vowel(c[i - 1]) && !vowel(c[i]) && i >= 2 && vowel(c[i - 2]) && c.get(i + 1).is_some_and(|x| vowel(*x)) && !pair(c[i - 1], c[i]);
        // V|pair V
        let v_pair = vowel(c[i - 1]) && c.get(i + 1).is_some_and(|x| !vowel(*x) && pair(c[i], *x)) && c.get(i + 2).is_some_and(|x| vowel(*x));
        if v_cv || vc_cv || v_pair {
            out.push(i);
        }
    }
    out
}

/// `wrap_options` and the same with each long word cut once at its hyphen point nearest its middle, a cut's halves
/// joined back when they fall on one line.
fn wrap_options_hyphen(words: &str) -> Vec<String> {
    let mut out = wrap_options(words);
    let cut: Vec<String> = words
        .split_whitespace()
        .map(|w| {
            let n = w.chars().count();
            let pts = hyphen_points(w);
            match pts.iter().min_by_key(|p| (2 * **p as i64 - n as i64).abs()) {
                // (a letterer never cuts a short word, «¡LE-CHE?», «CÓR-TALO»: eight letters at least)
                Some(&p) if w.chars().filter(|c| c.is_alphabetic()).count() >= 8 => {
                    let (a, b): (String, String) = (w.chars().take(p).collect(), w.chars().skip(p).collect());
                    format!("{a}-\u{1}{b}")
                }
                _ => w.to_string(),
            }
        })
        .collect();
    let joined = cut.join(" ").replace('\u{1}', " ");
    if joined != words {
        for o in wrap_options(&joined) {
            // (the halves of a cut word on one line are the word whole again)
            let o: String = o.lines().map(|l| l.replace("- ", "")).collect::<Vec<_>>().join("\n");
            if !out.contains(&o) {
                out.push(o);
            }
        }
    }
    out
}

/// A text alone in its balloon laid as a letterer lays it: its letters kept at their size, its words broken in the lines
/// that best fill the balloon's oval (as wide as about two thirds of it, no line past its curve), the block at the
/// balloon's middle. Only when no way fits do its letters shrink, to the size the best way needs. `balloon`: `[x0, y0,
/// x1, y1]` of its white. -> how much of their size its letters kept.
pub(crate) fn lay_in_balloon(h: &mut Host, page: DocumentId, id: u64, balloon: [f64; 4], raw: [f64; 4], oval: bool, least: f64) -> Result<f64, String> {
    let mut on = On { h, page };
    let info = on.info(id)?;
    let Some(words) = info["text"].as_str().map(|t| t.split_whitespace().collect::<Vec<_>>().join(" ")) else { return Ok(1.0) };
    let (bw, bh) = (balloon[2] - balloon[0], balloon[3] - balloon[1]);
    if bw < 4.0 || bh < 4.0 || words.is_empty() {
        return Ok(1.0);
    }
    // (the oval inside the balloon's white, a little in from its edge; a box's whole room)
    let (a, b) = if oval { (bw / 2.0 * 0.88, bh / 2.0 * 0.88) } else { (bw / 2.0, bh / 2.0) };
    let mut options = wrap_options_hyphen(&words);
    if options.is_empty() {
        options.push(words.clone());
    }
    // each way: (how much it must shrink to fit, how far its width is from two thirds of the balloon's); letters narrowed
    // to 92 % or 85 % before they shrink, as the approved lettering does when a text won't go in a balloon at its size
    let mut chosen: Option<((usize, f64, f64), f64)> = None;
    for narrow in [100.0, 92.0, 85.0] {
        if narrow < 100.0 {
            on.x("type.setStyle", json!({"layer": id, "horizontalScale": narrow}))?;
        }
        let mut best: Option<(usize, f64, f64)> = None;
        for (i, o) in options.iter().enumerate() {
            on.x("type.edit", json!({"layer": id, "text": o}))?;
            let li = on.info(id)?;
            let lines: Vec<(f64, f64)> = li["lines"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|l| {
                    let f = |k: &str| l[k].as_f64().unwrap_or(0.0);
                    (f("x1") - f("x0"), f("ascent") + f("descent"))
                })
                .collect();
            if lines.is_empty() {
                continue;
            }
            let pitch = lines.iter().map(|l| l.1).fold(0.0, f64::max).max(1.0);
            let total = pitch * lines.len() as f64;
            let widest = lines.iter().map(|l| l.0).fold(0.0, f64::max);
            // (the scale at which every line is inside the oval at its height: top and bottom edges of the line)
            let mut k: f64 = (2.0 * b / total).min(1.0);
            for (n, (w, _)) in lines.iter().enumerate() {
                let y_top = -total / 2.0 + n as f64 * pitch;
                let y = y_top.abs().max((y_top + pitch).abs());
                // (scaled by s, the line at s*y has room 2a*sqrt(1-(s*y/b)^2) for s*w: solve for the largest s, by halving)
                // (an oval's room narrows towards its top and bottom; a box's doesn't)
                let fits = |s: f64| {
                    let yy = (s * y / b).min(1.0);
                    // (a balloon's white is rounder than a box and squarer than an oval: a superellipse of power 3, as the
                    // approved lines run about as wide near its top and bottom as in its middle)
                    s * w <= 2.0 * a * if oval { (1.0 - yy.powi(3)).max(0.0).cbrt() } else { 1.0 }
                };
                if !fits(k) {
                    let (mut lo, mut hi) = (0.0, k);
                    for _ in 0..20 {
                        let m = (lo + hi) / 2.0;
                        if fits(m) { lo = m } else { hi = m }
                    }
                    k = lo;
                }
            }
            // (as wide as the raw's letters were, a little more: the approved Fire Punch's block is 1.08 times the raw's)
            // (a cut word only when it pays: a letterer cuts few)
            let cuts = o.matches("-\n").count() as f64;
            let shape = ((widest * k) / ((raw[2] - raw[0]) * 1.08).max(1.0) - 1.0).abs() + 0.6 * cuts;
            let better = match best {
                None => true,
                // (a way that keeps the letters bigger wins; among those that keep them whole, the one shaped as a letterer's)
                Some((_, bk, bs)) => (k >= 0.999 && bk < 0.999) || ((k >= 0.999) == (bk >= 0.999) && if k >= 0.999 { shape < bs } else { k > bk + 1e-6 }),
            };
            if better {
                best = Some((i, k, shape));
            }
        }
        if let Some(b) = best {
            if chosen.is_none_or(|(c, _)| b.1 > c.1 + 1e-6) {
                chosen = Some((b, narrow));
            }
            if b.1 >= 0.999 {
                break;
            }
        }
    }
    let Some(((i, k, s0), narrow)) = chosen else { return Ok(1.0) };
    on.x("type.setStyle", json!({"layer": id, "horizontalScale": narrow}))?;
    let best = Some((i, k, s0));
    let Some((i, k, _)) = best else { return Ok(1.0) };
    on.x("type.edit", json!({"layer": id, "text": options[i]}))?;
    let k = k.max(least);
    if k < 0.999 {
        let base = on.info(id)?["runs"].clone();
        on.scale(id, &base, k)?;
    }
    // (the block where the raw's letters were, as the approved Fire Punch has it 96 times in 100; kept inside the balloon)
    let bounds = on.info(id)?["bounds"].clone();
    if let (Some(x0), Some(y0), Some(x1), Some(y1)) = (bounds[0].as_f64(), bounds[1].as_f64(), bounds[2].as_f64(), bounds[3].as_f64()) {
        let (hw, hh) = ((x1 - x0) / 2.0, (y1 - y0) / 2.0);
        let inside = |c: f64, lo: f64, hi: f64, half: f64| if hi - lo > 2.0 * half { c.clamp(lo + half, hi - half) } else { (lo + hi) / 2.0 };
        let cx = inside((raw[0] + raw[2]) / 2.0, balloon[0], balloon[2], hw);
        let cy = inside((raw[1] + raw[3]) / 2.0, balloon[1], balloon[3], hh);
        let (dx, dy) = (cx - (x0 + x1) / 2.0, cy - (y0 + y1) / 2.0);
        if dx.abs() > 0.5 || dy.abs() > 0.5 {
            on.x("type.edit", json!({"layer": id, "move": [dx.round() as i64, dy.round() as i64]}))?;
        }
    }
    Ok(k)
}

/// Text `id`'s letters at `k` of their size, inside the caller's step.
pub(crate) fn scale_letters(h: &mut Host, page: DocumentId, id: u64, k: f64) -> Result<(), String> {
    let mut on = On { h, page };
    let base = on.info(id)?["runs"].clone();
    on.scale(id, &base, k)
}

/// Text `id`'s letters shrunk until none is left out, keeping `least` of their size at least, inside the caller's step.
/// -> how much of their size they have.
pub(crate) fn shrink_letters(h: &mut Host, page: DocumentId, id: u64, least: f64) -> Result<f64, String> {
    On { h, page }.shrink_to_fit(id, least)
}

struct On<'h> {
    h: &'h mut Host,
    page: DocumentId,
}

impl On<'_> {
    fn x(&mut self, cmd: &str, q: Value) -> Result<Value, String> {
        self.h.execute_with(cmd, q, ExecOptions::on(self.page)).map_err(|e| format!("{cmd}: {e}"))
    }

    fn info(&mut self, id: u64) -> Result<Value, String> {
        self.x("type.info", json!({"layer": id}))
    }

    fn effects(&mut self, id: u64, fx: &textstyle::FxChange, node: Option<&Value>) -> Result<(), String> {
        for (cmd, q) in fx.steps(&json!(id), node.unwrap_or(&Value::Null)) {
            self.x(cmd, q)?;
        }
        Ok(())
    }

    /// Every run's letters and leading at `k` of what they are (`base`: as they were at 1).
    fn scale(&mut self, id: u64, base: &Value, k: f64) -> Result<(), String> {
        for r in base.as_array().into_iter().flatten() {
            let st = &r["style"];
            let Some(size) = st["size_pt"].as_f64() else { continue };
            let mut q = json!({"layer": id, "range": [r["start"], r["end"]], "size": (size * k * 100.0).round() / 100.0});
            if let Some(l) = st["leading_pt"].as_f64() {
                q["leading"] = json!((l * k * 100.0).round() / 100.0);
            }
            self.x("type.setStyle", q)?;
        }
        Ok(())
    }

    /// A box's or a shape's letters shrunk until none is left out. -> how much of their size they have.
    fn shrink_to_fit(&mut self, id: u64, least: f64) -> Result<f64, String> {
        let info = self.info(id)?;
        if every_letter_laid(&info) {
            return Ok(1.0);
        }
        let base = info["runs"].clone();
        let (mut lo, mut hi) = (least, 1.0);
        self.scale(id, &base, lo)?;
        if !every_letter_laid(&self.info(id)?) {
            return Ok(lo);
        }
        for _ in 0..6 {
            let mid = (lo + hi) / 2.0;
            self.scale(id, &base, mid)?;
            if every_letter_laid(&self.info(id)?) {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        self.scale(id, &base, lo)?;
        Ok(lo)
    }
}

/// The source's style on text `id`, whose words now are `words`: run by run when they are the source's words, else the most
/// of it on all of them. Then its entry's tag, when it isn't the source's: what still says the source's tag follows.
fn style_like(
    on: &mut On<'_>,
    id: u64,
    s: &Snap,
    node: Option<&Value>,
    words: &str,
    tag: Option<&(String, Option<String>)>,
    ask: &Ask<'_>,
) -> Result<(), String> {
    let same = words == s.text;
    let n = words.chars().count();
    let main = s.runs.iter().max_by_key(|r| r.end - r.start).cloned();
    let runs: Vec<Run> = if same { s.runs.clone() } else { main.iter().map(|m| Run { start: 0, end: n, keys: m.keys.clone() }).collect() };
    let paras: Vec<Run> = if same { s.paras.clone() } else { s.paras.first().iter().map(|p| Run { start: 0, end: n, keys: p.keys.clone() }).collect() };
    for r in runs.iter().chain(&paras) {
        let keys: Keys = r.keys.iter().filter(|(k, _)| k.as_str() != "hyphenate").map(|(k, v)| (k.clone(), v.clone())).collect();
        on.x("type.setStyle", textstyle::part_params(&json!(id), Some([r.start, r.end]), &keys))?;
    }
    let all = FxChange {
        stroke: Some(s.stroke.clone()),
        gradient: Some(s.gradient.clone()),
        shadow: Some(s.shadow.clone()),
        stroke2: Some(s.extra.stroke2.clone()),
        glow: Some(s.extra.glow.clone()),
        opacity: Some(s.extra.opacity),
        vertical: Some(s.extra.vertical),
    };
    on.effects(id, &all, node)?;
    let Some((name, was)) = tag else { return Ok(()) };
    let Some(t) = ask.tags.iter().find(|t| t.name.eq_ignore_ascii_case(name)) else { return Ok(()) };
    let text = Text { text: words, runs: &runs, paras: &paras, stroke: s.stroke.as_ref(), gradient: s.gradient.as_ref(), shadow: s.shadow.as_ref(), extra: &s.extra };
    let plan = match was.as_ref().and_then(|w| ask.tags.iter().find(|t| t.name.eq_ignore_ascii_case(w))) {
        Some(old) => textstyle::follow_text(text, &textstyle::tag_change(old, t, ask.names)),
        // (a text with no tag of its own, or a tool's: the entry's tag whole, its size stays)
        None => textstyle::to_tag(text, t, ask.names, None, false),
    };
    for (r, k) in &plan.parts {
        on.x("type.setStyle", textstyle::part_params(&json!(id), *r, k))?;
    }
    if !plan.fx.is_empty() {
        // (what the copy above left: the same list, this change on it)
        let mut now = all;
        now.stroke = plan.fx.stroke.or(now.stroke);
        now.gradient = plan.fx.gradient.or(now.gradient);
        now.shadow = plan.fx.shadow.or(now.shadow);
        on.effects(id, &now, node)?;
    }
    Ok(())
}

/// A text made in `group`, empty of style, at the document's origin, named. -> its id.
fn made(on: &mut On<'_>, group: &str, name: &str, words: &str) -> Result<u64, String> {
    let tree = on.h.inspect(on.page, capishot_host::InspectOptions::default()).map_err(|e| e.to_string())?["layers"].clone();
    let g = tree.as_array().and_then(|a| a.iter().find(|l| l["name"] == group)).ok_or_else(|| format!("la página no tiene {group}"))?;
    let (gid, first) = (g["id"].clone(), g["children"].get(0).map(|k| k["id"].clone()));
    on.x("layer.select", json!({"layer": first.clone().unwrap_or_else(|| gid.clone())}))?;
    let r = on.x("type.create", json!({"text": words, "x": 0, "y": 0}))?;
    on.x("layer.setProps", json!({"layer": r["layer"], "name": name}))?;
    // (a first child, or a text that didn't land inside)
    on.x("layer.moveTo", json!({"layer": r["layer"], "target": gid, "position": "into"}))?;
    r["layer"].as_u64().ok_or_else(|| "type.create: no layer".to_string())
}

/// One source text's place and form on text `id` (just made, or there already), with `words`. -> how much of its size it has.
#[allow(clippy::too_many_arguments)]
fn lay(
    on: &mut On<'_>,
    id: u64,
    s: &Snap,
    src_info: &Value,
    node: Option<&Value>,
    words: &str,
    tag: Option<&(String, Option<String>)>,
    ask: &Ask<'_>,
) -> Result<f64, String> {
    // ---- flat, upright, as plain text
    let frame = on.x("type.frame", json!({"layer": id}))?;
    on.x("type.edit", json!({"layer": id, "perspective": null}))?;
    if frame["shape"]["kind"] != "point" {
        on.x("type.edit", json!({"layer": id, "point": [0.0, 0.0]}))?;
    }
    on.x("type.edit", json!({"layer": id, "transform": [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]}))?;
    on.x("type.edit", json!({"layer": id, "text": words}))?;
    style_like(on, id, s, node, words, tag, ask)?;
    let wrapped = s.area.is_some() || s.shape.is_some();
    let mut hyphens = json!({"layer": id, "hyphenate": false});
    if wrapped {
        crate::text_edit::wrap_hyphens(&mut hyphens, ask.to, s.area.is_some());
    }
    on.x("type.setStyle", hyphens)?;
    let mut fit = 1.0;
    // ---- its form
    if let Some(points) = &s.area {
        on.x("type.edit", json!({"layer": id, "transform": s.transform}))?;
        on.x("type.edit", crate::text_edit::in_area(&json!(id), &crate::textshape::knots_json(points)))?;
        fit = on.shrink_to_fit(id, LEAST)?;
    } else if let Some([x, y, w, h]) = s.shape {
        on.x("type.edit", json!({"layer": id, "box": [0.0, 0.0, w.max(1.0), h.max(1.0)]}))?;
        fit = on.shrink_to_fit(id, LEAST)?;
        let mut m = s.transform;
        [m[4], m[5]] = s.at(x, y);
        on.x("type.edit", json!({"layer": id, "transform": m}))?;
    } else if words == s.text {
        on.x("type.edit", json!({"layer": id, "transform": s.transform}))?;
    } else {
        // ---- no shape: its lines, measured, as big as they fit, its middle where the source's is
        let se = extent(src_info).unwrap_or([0.0, 0.0, 1.0, 1.0]);
        let (src_w, src_h) = (se[2] - se[0], se[3] - se[1]);
        let k = s.transform[0].hypot(s.transform[1]).max(1e-6);
        let item = fragment(name_of(&s.path)).and_then(|f| ask.rooms.get(&f.0)).copied().unwrap_or([0.0, 0.0]);
        let room = ((src_w * GROW.0).max(item[0] / k), (src_h * GROW.1).max(item[1] / k));
        let options = wrap_options(words);
        let mut sizes = vec![];
        for o in &options {
            on.x("type.edit", json!({"layer": id, "text": o}))?;
            let e = extent(&on.info(id)?).unwrap_or([0.0, 0.0, 1.0, 1.0]);
            sizes.push((e[2] - e[0], e[3] - e[1]));
        }
        let (best, k_fit) = pick_fit(&sizes, (src_w, src_h), room);
        on.x("type.edit", json!({"layer": id, "text": options[best]}))?;
        if k_fit < 0.98 {
            let info = on.info(id)?;
            fit = k_fit.max(LEAST);
            on.scale(id, &info["runs"], fit)?;
        }
        let e = extent(&on.info(id)?).unwrap_or([0.0, 0.0, 1.0, 1.0]);
        let (cx, cy) = ((e[0] + e[2]) / 2.0, (e[1] + e[3]) / 2.0);
        let [mx, my] = s.at((se[0] + se[2]) / 2.0, (se[1] + se[3]) / 2.0);
        let [a, b, c, d, ..] = s.transform;
        on.x("type.edit", json!({"layer": id, "transform": [a, b, c, d, mx - (a * cx + c * cy), my - (b * cx + d * cy)]}))?;
    }
    // ---- its perspective: the source's map, on where this one's corners are
    if let Some(p) = s.persp {
        let b = on.info(id)?["bounds"].clone();
        let b: Vec<f64> = b.as_array().map_or(vec![], |v| v.iter().filter_map(Value::as_f64).collect());
        if let [x0, y0, x1, y1] = b[..] {
            let from = textstyle::box_quad([x0, y0, x1 - x0, y1 - y0]);
            let to = from.map(|c| p.at(c));
            on.x("type.edit", json!({"layer": id, "perspective": {"quad": to}}))?;
        }
    }
    Ok(fit)
}

/// The source's and this language's texts of a document's texts, each in reading order.
pub fn in_order<'a>(texts: &'a HashMap<u64, Snap>, lang: &str) -> Vec<(u64, &'a Snap)> {
    let pre = format!("lang_{lang}/");
    let mut v: Vec<(u64, &Snap)> = texts.iter().filter(|(_, s)| s.path.starts_with(&pre) && !s.text.trim().is_empty()).map(|(id, s)| (*id, s)).collect();
    v.sort_by_key(|(_, s)| textstyle::reading_key(name_of(&s.path), s.bounds));
    v
}

pub fn txts(list: &[(u64, &Snap)]) -> Vec<Txt> {
    list.iter().map(|(_, s)| Txt { path: s.path.clone(), words: s.text.clone() }).collect()
}

/// The plan done on a page document: inside the caller's step. `texts`: the document's texts as `Editor::texts_of` reads them.
pub fn lay_all(h: &mut Host, page: DocumentId, plan: &Plan, from: &str, texts: &HashMap<u64, Snap>, ask: &Ask<'_>) -> Result<Done, String> {
    let src = in_order(texts, from);
    let id_of = |path: &str| texts.iter().find(|(_, s)| s.path == path).map(|(id, _)| *id);
    let mut done = Done { loose: plan.loose.clone(), ..Done::default() };
    let tree = h.inspect(page, capishot_host::InspectOptions { text_style: true }).map_err(|e| e.to_string())?["layers"].clone();
    let group = format!("lang_{}", ask.to);
    let mut on = On { h, page };
    for path in &plan.remove {
        if let Some(id) = id_of(path) {
            on.x("layer.setProps", json!({"layer": id, "locked": false}))?;
            on.x("layer.delete", json!({"layer": id}))?;
        }
    }
    // (each text laid and its marked words: the words, bold, italic)
    type Marks = Vec<(String, bool, bool)>;
    let mut marked: Vec<(u64, Marks)> = vec![];
    for it in &plan.items {
        let (src_id, s) = src[it.src];
        let src_info = on.info(src_id)?;
        let node = crate::liveops::find(&tree, &s.path);
        let (id, words) = match &it.put {
            Put::New(name) => {
                // (the guion's **bold** and *italic*: off the letters, set on their words once laid out)
                let (words, marks) = crate::guion::split_marks(it.words.as_deref().unwrap_or_default());
                let id = made(&mut on, &group, name, &words)?;
                marked.push((id, marks));
                (id, words)
            }
            Put::Move(path) => {
                let id = id_of(path).ok_or_else(|| format!("no está {path}"))?;
                (id, texts[&id].text.clone())
            }
        };
        let fit = lay(&mut on, id, s, &src_info, node, &words, it.tag.as_ref(), ask)?;
        let path = match &it.put {
            Put::New(name) => {
                done.made += 1;
                let p = format!("{group}/{name}");
                if let Some(e) = it.entry {
                    done.links.push((e, p.clone()));
                }
                p
            }
            Put::Move(path) => {
                done.moved += 1;
                if let Some(e) = it.entry {
                    done.links.push((e, path.clone()));
                }
                path.clone()
            }
        };
        if fit < SMALL {
            done.small.push((path, fit));
        }
    }
    for (id, marks) in marked.into_iter().filter(|(_, m)| !m.is_empty()) {
        let info = on.info(id)?;
        let now = info["text"].as_str().unwrap_or_default().to_string();
        let family = info["runs"].as_array().and_then(|r| r.first()).and_then(|r| r["style"]["font_family"].as_str()).unwrap_or_default().to_string();
        for (words, bold, italic) in marks {
            // (a real face, never a faux one: Capishot draws none)
            let face = crate::guion::marked_face(&family, bold, italic, ask.names.families, ask.names.faces);
            if let (Some((a, b)), Some((_, fam, st))) = (crate::guion::find_words(&now, &words), face) {
                on.x("type.setStyle", json!({"layer": id, "range": [a, b], "font": fam, "fontStyle": st}))?;
            }
        }
    }
    Ok(done)
}

/// The rooms of a page's items as a paste takes them (script.rs room_of), in the page's px.
pub fn rooms_of(items: &[crate::api::ScriptItem]) -> HashMap<u64, [f64; 2]> {
    items
        .iter()
        .filter_map(|it| {
            let b = it.bx?;
            let inset = if it.kind == "balloon" { BALLOON_INSET } else { 0.0 };
            Some((it.n, [b[2] * (1.0 - 2.0 * inset), b[3] * (1.0 - 2.0 * inset)]))
        })
        .collect()
}

/// A page's error as the person reads it.
pub fn why_es(e: &str) -> String {
    let low = e.to_lowercase();
    if low.contains("connect") || low.contains("timed out") || low.contains("network") || low.contains("error sending") {
        "Sin conexión con el servidor.".to_string()
    } else if low.contains("not found") || low.contains("404") {
        "La página ya no está en el capítulo.".to_string()
    } else if e.chars().any(|c| "áéíóúñ".contains(c)) || e.starts_with("La página") || e.starts_with("No ") || e.starts_with("no ") {
        e.to_string()
    } else {
        format!("No se pudo replicar esta página ({e}).")
    }
}

/// A word on a text set much smaller than its source's: the notice's sentence, or nothing.
pub fn small_said(n: usize) -> Option<String> {
    match n {
        0 => None,
        1 => Some("1 texto quedó mucho más pequeño: sus palabras no caben. Lleva una marca en la lista de textos.".to_string()),
        n => Some(format!("{n} textos quedaron mucho más pequeños: sus palabras no caben. Llevan una marca en la lista de textos.")),
    }
}

// ---- the sheet

/// One other language as the sheet offers it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Other {
    pub lang: String,
    pub texts: usize,
    pub guion: ScriptView,
}

impl Other {
    pub fn entries(&self) -> usize {
        self.guion.entries.len()
    }

    pub fn has_some(&self) -> bool {
        self.texts > 0 || self.entries() > 0
    }
}

/// The language offered first: most placed texts on this page, the base on a tie, else the first.
pub fn best_source(others: &[Other], base: &str) -> Option<String> {
    let most = others.iter().filter(|o| o.has_some()).map(|o| o.texts).max()?;
    let tied: Vec<&Other> = others.iter().filter(|o| o.has_some() && o.texts == most).collect();
    tied.iter().find(|o| o.lang == base).or(tied.first()).map(|o| o.lang.clone())
}

/// Why there's nothing to replicate from, when there isn't: said on the disabled button.
pub const NOTHING: &str = "Ningún otro idioma tiene textos ni guion en esta página";

/// Why there's no chapter here.
pub const NO_CHAPTER: Option<&str> = if cfg!(target_arch = "wasm32") { Some("Todo el capítulo se hace desde la app de escritorio") } else { None };

/// The sheet's state.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sheet {
    pub work: String,
    pub chapter: String,
    pub page: String,
    pub to: String,
    pub from: String,
    pub sheet_on: bool,
    pub guion: GuionHow,
    pub all: bool,
    /// Reemplazar todo.
    pub replace_all: bool,
    /// The press that asks before deleting.
    pub asked: bool,
    /// Each page of the chapter's texts by language (None: being read).
    pub pages: Option<Vec<(String, BTreeMap<String, usize>)>>,
}

impl Sheet {
    pub fn new(work: &str, chapter: &str, page: &str, to: &str) -> Sheet {
        Sheet { work: work.into(), chapter: chapter.into(), page: page.into(), to: to.into(), sheet_on: true, ..Sheet::default() }
    }

    /// The pages of the chapter with something to copy from the chosen language.
    pub fn pages_with(&self) -> Option<(usize, usize)> {
        let p = self.pages.as_ref()?;
        Some((p.iter().filter(|(_, n)| n.get(&self.from).copied().unwrap_or(0) > 0).count(), p.len()))
    }
}

// ---- Todo el capítulo: a job of this PC's

/// A replica of a chapter in Trabajos.
#[derive(Clone, Debug)]
pub struct Job {
    pub id: u64,
    pub work: String,
    pub chapter: String,
    pub run: Choice,
    pub pages: Vec<String>,
    pub done: usize,
    pub texts: usize,
    pub small: usize,
    /// (Page, why): those that didn't go.
    pub errors: Vec<(String, String)>,
    pub cancel: Arc<AtomicBool>,
    pub running: bool,
    pub started: web_time::Instant,
    pub tags: Vec<Tag>,
    pub faces: HashMap<String, String>,
    /// What was chosen, for the telemetry's line.
    pub how: &'static str,
}

impl Job {
    pub fn doing(&self) -> String {
        format!("Replicando tipeo de {} a {}: {} de {} páginas", up(&self.run.from), up(&self.run.to), self.done, self.pages.len())
    }

    pub fn failed(&self) -> bool {
        !self.running && !self.errors.is_empty()
    }
}

/// The sheet's choices, as each page takes them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Choice {
    pub from: String,
    pub to: String,
    pub sheet_on: bool,
    pub guion: GuionHow,
    pub replace_all: bool,
}

/// How far a job is.
#[derive(Clone, Debug)]
pub enum Step {
    Page { page: String, result: Result<PageDone, String> },
    End,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PageDone {
    pub texts: usize,
    pub small: usize,
}

/// One page's guion mode: a page with a guion of its own never loses it to a Copiar.
pub fn page_how(how: GuionHow, mine_has: bool, source_has: bool) -> GuionHow {
    match how {
        _ if !source_has => GuionHow::Off,
        GuionHow::Copy if mine_has => GuionHow::Off,
        h => h,
    }
}

/// The ids and sizes a batch of ops travels with, as `send_texts` gives them.
#[cfg(not(target_arch = "wasm32"))]
fn sealed(ops: &mut [Value], run: &str, key: &str, size: [u32; 2]) {
    for (n, op) in ops.iter_mut().enumerate() {
        op["op"] = json!(format!("{run}#{n}"));
        op["page"] = json!(key);
        op["size"] = json!(size);
    }
}

/// A page's kit in a Capishot of its own: the plan done, the ops that take the server's page there, what was done.
#[cfg(not(target_arch = "wasm32"))]
#[allow(clippy::too_many_arguments)]
fn lay_kit(
    kit: Vec<u8>,
    fonts: &crate::fonts::Loaded,
    run: &Choice,
    src_ents: &[Ent],
    ents: &[Ent],
    copied_from: Option<usize>,
    tags: &[Tag],
    faces: &HashMap<String, String>,
    rooms: &HashMap<u64, [f64; 2]>,
) -> Result<(Vec<Value>, Done, [u32; 2]), String> {
    let mut h = Host::new();
    let page = h.open(kit, capishot_host::OpenOptions { name: Some("page.psd".into()), hidden: true }).map_err(|e| e.to_string())?.document;
    if !fonts.files.is_empty() {
        let files = fonts.files.iter().map(|x| capishot_host::fonts::FontFile::new(x.name.clone(), x.bytes.clone()).with_aliases(x.names.clone())).collect();
        match h.add_document_fonts(page, files) {
            Ok((got, _)) => crate::fonts::say_refused(&got),
            Err(e) => log::warn!("the work's fonts: {e}"),
        }
    }
    let read = |h: &Host| crate::editor::texts_on(h, page);
    let before = read(&h);
    let p = plan(&txts(&in_order(&before, &run.from)), src_ents, &txts(&in_order(&before, &run.to)), ents, copied_from, run.replace_all);
    let ask = Ask { to: &run.to, tags, names: Names { families: &fonts.families, faces }, rooms };
    let done = lay_all(&mut h, page, &p, &run.from, &before, &ask)?;
    let ops = crate::editor::text_ops(&before, &read(&h));
    let size = h.documents().into_iter().find(|d| d.id == page).map_or([0, 0], |d| [d.width, d.height]);
    Ok((ops, done, size))
}

/// One page of the chapter on the server.
#[cfg(not(target_arch = "wasm32"))]
#[allow(clippy::too_many_arguments)]
async fn one_page(
    c: &crate::api::Client,
    work: &str,
    ch: &str,
    pg: &str,
    run: &Choice,
    fonts: &crate::fonts::Loaded,
    tags: &[Tag],
    faces: &HashMap<String, String>,
    n: u64,
) -> Result<PageDone, String> {
    let why = |e: crate::api::ApiError| e.error;
    let (source, mine) = futures_util::join!(c.script(work, ch, pg, &run.from), c.script(work, ch, pg, &run.to));
    let (source, mut mine) = (source.map_err(why)?, mine.map_err(why)?);
    let src_ents: Vec<Ent> = source.entries.iter().map(Ent::from).collect();
    let how = page_how(run.guion, !mine.entries.is_empty(), !source.entries.is_empty());
    let mut copied_from = None;
    if let Some((text, from)) = guion_after(how, mine.text.as_deref().unwrap_or(""), mine.entries.len(), source.text.as_deref().unwrap_or("")) {
        let body = json!({"text": text, "base_version": mine.base_version.or(Some(mine.version))});
        mine = c.put_script(work, ch, pg, &run.to, &body).await.map_err(why)?;
        copied_from = Some(from);
    }
    if !run.sheet_on {
        return Ok(PageDone::default());
    }
    let data = c.page(work, ch, pg, true).await.map_err(why)?;
    let has_text =
        data.layers.as_ref().and_then(|l| l.groups.get(&format!("lang_{}", run.from))).is_some_and(|g| g.children.iter().any(|k| k["kind"] == "Type"));
    if !has_text {
        return Ok(PageDone::default());
    }
    let stamp = data.status.as_ref().map_or(0, |s| s.stamp);
    let kit =
        c.bytes(&c.url("api/kit", &[("p", work.to_string()), ("ch", ch.to_string()), ("pg", pg.to_string()), ("v", stamp.to_string())])).await.map_err(why)?;
    let ents: Vec<Ent> = mine.entries.iter().map(Ent::from).collect();
    let rooms = rooms_of(&mine.items);
    let (mut ops, done, size) = tokio::task::block_in_place(|| lay_kit(kit, fonts, run, &src_ents, &ents, copied_from, tags, faces, &rooms))?;
    sealed(&mut ops, &format!("replica-{}", n), &format!("{work}/{ch}/{pg}"), size);
    if !ops.is_empty() {
        c.post_ops(work, ch, pg, &Value::Array(ops)).await.map_err(why)?;
    }
    if !ents.is_empty() {
        let mut placed: serde_json::Map<String, Value> = done.links.iter().filter_map(|(e, l)| Some((ents.get(*e)?.id.clone(), json!(l)))).collect();
        for e in done.loose.iter().filter_map(|k| ents.get(*k)) {
            placed.insert(e.id.clone(), Value::Null);
        }
        let body = json!({"text": mine.text.clone().unwrap_or_default(), "base_version": mine.base_version.or(Some(mine.version)), "placed": placed});
        c.put_script(work, ch, pg, &run.to, &body).await.map_err(why)?;
    }
    Ok(PageDone { texts: done.made + done.moved, small: done.small.len() })
}

/// The job: page after page, off the frame, until it's done or cancelled.
#[cfg(not(target_arch = "wasm32"))]
#[allow(clippy::too_many_arguments)]
pub async fn go(
    c: crate::api::Client,
    work: String,
    ch: String,
    pages: Vec<String>,
    run: Choice,
    tags: Vec<Tag>,
    faces: HashMap<String, String>,
    cancel: Arc<AtomicBool>,
    id: u64,
    send: impl Fn(Step),
) {
    let fonts = crate::fonts::load_work(&c, &work).await.unwrap_or_default();
    for (i, pg) in pages.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let r = one_page(&c, &work, &ch, pg, &run, &fonts, &tags, &faces, id * 1000 + i as u64).await;
        send(Step::Page { page: pg.clone(), result: r });
    }
    send(Step::End);
}

/// The pages' texts by language (what the sheet's line counts).
pub async fn read_pages(c: crate::api::Client, work: String, ch: String, pages: Vec<String>) -> Vec<(String, BTreeMap<String, usize>)> {
    let mut out = vec![];
    for pg in pages {
        let mut counts = BTreeMap::new();
        if let Ok(d) = c.page(&work, &ch, &pg, true).await
            && let Some(l) = d.layers
        {
            for (g, v) in &l.groups {
                if let Some(lang) = g.strip_prefix("lang_") {
                    counts.insert(lang.to_string(), v.children.iter().filter(|k| k["kind"] == "Type").count());
                }
            }
        }
        out.push((pg, counts));
    }
    out
}

#[cfg(test)]
mod tests {

    #[test]
    fn spanish_words_cut_where_a_letterer_cuts_them() {
        let cut = |w: &str| super::hyphen_points(w).iter().map(|p| { let c: Vec<char> = w.chars().collect(); format!("{}-{}", c[..*p].iter().collect::<String>(), c[*p..].iter().collect::<String>()) }).collect::<Vec<_>>();
        assert!(cut("ESCLAVOS").contains(&"ESCLA-VOS".to_string()), "{:?}", cut("ESCLAVOS"));
        assert!(cut("AGRADECEMOS").contains(&"AGRADE-CEMOS".to_string()), "{:?}", cut("AGRADECEMOS"));
        assert!(cut("NOSOTROS").contains(&"NOSO-TROS".to_string()), "{:?}", cut("NOSOTROS"));
        assert!(!super::wrap_options_hyphen("CÓRTALO").iter().any(|o| o.contains('-')), "seven letters stay whole");
        assert!(!cut("NOSOTROS").iter().any(|c| c.contains("T-R")), "TR stays together");
        let opts = super::wrap_options_hyphen("¡¿ESCLAVOS?!");
        assert!(opts.iter().any(|o| o.contains("-\n")), "{opts:?}");
    }


    #[test]
    fn a_line_that_starts_with_a_mark_or_a_word_cut_short_breaks_badly() {
        let info = |text: &str, lines: &[(u64, u64)]| json!({"text": text, "lines": lines.iter().map(|(a, b)| json!({"start": a, "end": b})).collect::<Vec<_>>()});
        assert!(breaks_badly(&info("UN BUEN HOMBRE.", &[(0, 8), (9, 14), (14, 15)])), "the period alone");
        assert!(breaks_badly(&info("LO SIENTO, PERO", &[(0, 8), (8, 15)])), "SIENT / O");
        assert!(!breaks_badly(&info("LO SIENTO, PERO", &[(0, 10), (11, 15)])), "at the space");
        assert!(!breaks_badly(&info("DEFINITIVAMENTE", &[(0, 10), (10, 15)])), "a long word cut in two halves");
    }

    use super::*;

    fn t(path: &str, words: &str) -> Txt {
        Txt { path: path.into(), words: words.into() }
    }

    fn es(n: usize) -> Vec<Txt> {
        (1..=n).map(|i| t(&format!("lang_es/fragment_{i}_1"), &format!("ES {i}"))).collect()
    }

    fn e(text: &str) -> Ent {
        Ent { id: format!("id-{text}"), tag: "TEXTO".into(), text: text.into(), ..Ent::default() }
    }

    fn ents(n: usize) -> Vec<Ent> {
        (1..=n).map(|i| e(&format!("EN {i}"))).collect()
    }

    #[test]
    fn counts_differing_both_ways() {
        // (the owner's example: 6 texts, 7 entries)
        let p = plan(&es(6), &[], &[], &ents(7), None, false);
        assert_eq!((p.items.len(), p.unplaced, p.uncopied, p.placed()), (6, 1, 0, 6));
        assert_eq!(line(&p, 6, 7, "es", "en", false), "6 textos de ES, 7 entradas de EN: 6 quedan colocadas y 1 sin colocar.");
        assert_eq!(p.items[0].words.as_deref(), Some("EN 1"));
        assert_eq!(p.items[0].put, Put::New("fragment_1_1".into()));
        // (more texts than entries: no words for the rest)
        let p = plan(&es(7), &[], &[], &ents(6), None, false);
        assert_eq!((p.items.len(), p.unplaced, p.uncopied), (6, 0, 1));
        assert_eq!(line(&p, 7, 6, "es", "en", false), "7 textos de ES, 6 entradas de EN: 6 quedan colocadas, 1 texto de ES sin copiar.");
        // (one and one)
        let p = plan(&es(1), &[], &[], &ents(1), None, false);
        assert_eq!(line(&p, 1, 1, "es", "pt", false), "1 texto de ES, 1 entrada de PT: 1 queda colocada.");
    }

    #[test]
    fn no_guion_the_words_of_the_source_said_plainly() {
        let p = plan(&es(3), &[], &[], &[], None, false);
        assert_eq!((p.by_guion, p.items.len(), p.items[2].words.as_deref()), (false, 3, Some("ES 3")));
        assert_eq!(p.items[0].entry, None);
        assert_eq!(line(&p, 3, 0, "es", "en", false), "EN no tiene guion: 3 textos con las palabras de ES, tal como están.");
    }

    #[test]
    fn a_guion_copied_follows_the_sources_own_links() {
        let src = es(2);
        // (three entries in ES: the second unplaced; the copy's third goes on the second text)
        let mut se = vec![e("ES 1"), e("ES libre"), e("ES 2")];
        se[0].layer = Some(src[0].path.clone());
        se[2].layer = Some(src[1].path.clone());
        let p = plan(&src, &se, &[], &se.iter().map(|x| Ent { layer: None, ..x.clone() }).collect::<Vec<_>>(), Some(0), false);
        assert_eq!(p.items.iter().map(|i| i.entry).collect::<Vec<_>>(), [Some(0), Some(2)]);
        assert_eq!(p.items[1].words.as_deref(), Some("ES 2"));
        assert_eq!(p.unplaced, 1);
        assert_eq!(line(&p, 2, 3, "es", "en", true), "2 textos con su entrada del guion copiado de ES.");
        // (appended after two of its own: only the copied ones are placed, the others are no one's business)
        let mut mine = ents(2);
        mine.extend(se.iter().map(|x| Ent { layer: None, ..x.clone() }));
        let p = plan(&src, &se, &[], &mine, Some(2), false);
        assert_eq!(p.items.iter().map(|i| i.entry).collect::<Vec<_>>(), [Some(2), Some(4)]);
    }

    #[test]
    fn two_guiones_side_by_side_go_by_the_sources_links() {
        let src = es(3);
        // (ES placed its second entry on the page's third text)
        let mut se = vec![e("uno"), e("dos"), e("tres")];
        se[0].layer = Some(src[0].path.clone());
        se[1].layer = Some(src[2].path.clone());
        se[2].layer = Some(src[1].path.clone());
        let p = plan(&src, &se, &[], &ents(3), None, false);
        let of = |i: usize| p.items.iter().find(|x| x.src == i).and_then(|x| x.entry);
        assert_eq!((of(0), of(1), of(2)), (Some(0), Some(2), Some(1)));
        // (another count: entry N on text N)
        let p = plan(&src, &se, &[], &ents(4), None, false);
        assert_eq!(p.items.iter().map(|i| i.entry).collect::<Vec<_>>(), [Some(0), Some(1), Some(2)]);
        assert_eq!(p.unplaced, 1);
    }

    #[test]
    fn texts_already_there_move_with_their_words_and_never_a_second_copy() {
        let src = es(3);
        let mut mine = ents(3);
        mine[0].layer = Some("lang_en/fragment_1_1".into());
        // (entry 1's text; another in item 2 with no entry; one in an item of its own)
        let have = vec![t("lang_en/fragment_1_1", "EN 1"), t("lang_en/fragment_2_1", "OTRO"), t("lang_en/fragment_9_1", "SUELTO")];
        let p = plan(&src, &[], &have, &mine, None, false);
        assert_eq!(p.items[0].put, Put::Move("lang_en/fragment_1_1".into()));
        assert_eq!(p.items[0].words, None);
        assert_eq!(p.items[1].put, Put::Move("lang_en/fragment_2_1".into()));
        // (its words aren't the entry's: it keeps them and isn't linked; the entry says it's not on the page)
        assert_eq!(p.items[1].entry, None);
        assert_eq!(p.items[2].put, Put::New("fragment_3_1".into()));
        assert_eq!((p.moved(), p.made(), p.stay, p.unplaced), (2, 1, 1, 1));
        let said = line(&p, 3, 3, "es", "en", false);
        assert!(said.starts_with("3 textos de ES, 3 entradas de EN: 2 quedan colocadas y 1 sin colocar."), "{said}");
        assert!(said.contains("2 textos de EN ya colocados van a su sitio con sus palabras."), "{said}");
        assert!(said.ends_with("1 texto de EN se queda donde está."), "{said}");
        // (the same words: linked)
        let mut mine = ents(2);
        mine[1].text = "otro".into();
        let p = plan(&src[..2], &[], &have[1..2], &mine, None, false);
        assert_eq!(p.items.iter().find(|i| i.src == 1).unwrap().entry, Some(1), "the same words: linked");
    }

    #[test]
    fn reemplazar_todo_goes_first_with_names_of_its_own() {
        let have = vec![t("lang_en/fragment_1_1", "EN 1"), t("lang_en/fragment_2_1", "EN 2")];
        let p = plan(&es(2), &[], &have, &ents(2), None, true);
        assert_eq!(p.remove.len(), 2);
        assert_eq!(p.items[0].put, Put::New("fragment_1_2".into()), "a create and a delete of one name would cross");
        assert_eq!((p.moved(), p.made(), p.stay), (0, 2, 0));
        assert!(line(&p, 2, 2, "es", "en", false).contains("Se borran los 2 textos de EN antes de copiar."));
    }

    #[test]
    fn a_text_of_no_item_gets_a_new_number() {
        let src = vec![t("lang_es/Capa 1", "X")];
        let have = vec![t("lang_en/fragment_4_1", "Y")];
        let p = plan(&src, &[], &have, &[], None, false);
        assert_eq!(p.items[0].put, Put::New("fragment_5_1".into()));
    }

    #[test]
    fn a_tag_differs_only_when_it_does() {
        let src = es(2);
        let mut se = vec![e("uno"), e("dos")];
        se[0].layer = Some(src[0].path.clone());
        se[0].tag = "GRITO".into();
        se[1].layer = Some(src[1].path.clone());
        let mut mine = ents(2);
        mine[0].tag = "GRITO".into();
        mine[1].tag = "NARRACION".into();
        let p = plan(&src, &se, &[], &mine, None, false);
        assert_eq!(p.items[0].tag, None);
        assert_eq!(p.items[1].tag, Some(("NARRACION".to_string(), None)), "a tool's lettering: the tag whole");
        se[1].styled = true;
        let p = plan(&src, &se, &[], &mine, None, false);
        assert_eq!(p.items[1].tag, Some(("NARRACION".to_string(), Some("TEXTO".to_string()))), "a person's: what differs stays");
    }

    #[test]
    fn guion_written_each_way() {
        assert_eq!(guion_after(GuionHow::Off, "a", 1, "b"), None);
        assert_eq!(guion_after(GuionHow::Copy, "", 0, "b"), Some(("b".to_string(), 0)));
        assert_eq!(guion_after(GuionHow::Replace, "a", 1, "b"), Some(("b".to_string(), 0)));
        assert_eq!(guion_after(GuionHow::Append, "a\n", 1, "b"), Some(("a\n\nb".to_string(), 1)));
        assert_eq!(guion_after(GuionHow::Append, " ", 0, "b"), Some(("b".to_string(), 0)));
        assert_eq!(page_how(GuionHow::Copy, true, true), GuionHow::Off, "never over a guion of its own");
        assert_eq!(page_how(GuionHow::Copy, false, true), GuionHow::Copy);
        assert_eq!(page_how(GuionHow::Replace, true, false), GuionHow::Off, "nothing to copy");
    }

    #[test]
    fn the_language_offered() {
        let o = |l: &str, n| Other { lang: l.into(), texts: n, ..Other::default() };
        assert_eq!(best_source(&[o("en", 3), o("pt", 5)], "es"), Some("pt".to_string()));
        assert_eq!(best_source(&[o("en", 3), o("es", 3)], "es"), Some("es".to_string()), "a tie: the base");
        assert_eq!(best_source(&[o("en", 0), o("es", 0)], "es"), None);
    }

    #[test]
    fn fits_as_page_py_does() {
        assert_eq!(wrap_options("UNO\nDOS TRES"), ["UNO\nDOS TRES"], "its own breaks win");
        assert_eq!(wrap_options("UNO DOS"), ["UNO DOS", "UNO\nDOS"]);
        // (as wide as it was and at its size)
        let src = (100.0, 40.0);
        assert_eq!(pick_fit(&[(200.0, 20.0), (105.0, 40.0)], src, (112.0, 44.0)), (1, 1.0));
        // (wider than it was, in a big balloon: the first that fits, wide)
        assert_eq!(pick_fit(&[(300.0, 20.0), (150.0, 40.0)], src, (200.0, 100.0)), (1, 1.0));
        // (nothing fits: the biggest letters)
        let (i, k) = pick_fit(&[(400.0, 20.0), (200.0, 40.0), (100.0, 160.0)], src, (112.0, 44.0));
        assert_eq!(i, 1);
        assert!((k - 0.56).abs() < 1e-6, "{k}");
    }

    // ---- on a real document

    fn page_doc() -> (Host, DocumentId) {
        let mut h = Host::new();
        h.execute("file.new", json!({"width": 800, "height": 1000})).unwrap();
        let doc = h.active_document().unwrap();
        let base = h.inspect(doc, Default::default()).unwrap()["layers"][0]["id"].clone();
        for g in ["lang_en", "lang_es"] {
            h.execute("layer.select", json!({"layer": base})).unwrap();
            h.execute("layer.new.group", json!({"name": g})).unwrap();
        }
        (h, doc)
    }

    fn put(h: &mut Host, doc: DocumentId, name: &str, words: &str, q: Value) -> Value {
        let tree = h.inspect(doc, Default::default()).unwrap()["layers"].clone();
        let es = tree.as_array().unwrap().iter().find(|l| l["name"] == "lang_es").unwrap()["id"].clone();
        let mut q2 = json!({"text": words, "x": 0, "y": 0, "size": 24, "color": "#112233"});
        for (k, v) in q.as_object().unwrap() {
            q2[k] = v.clone();
        }
        let id = h.execute("type.create", q2).unwrap()["layer"].clone();
        h.execute("layer.setProps", json!({"layer": id, "name": name})).unwrap();
        h.execute("layer.moveTo", json!({"layer": id, "target": es, "position": "into"})).unwrap();
        id
    }

    fn ask<'a>(rooms: &'a HashMap<u64, [f64; 2]>, none: &'a HashMap<String, String>) -> Ask<'a> {
        Ask { to: "en", tags: &[], names: Names { families: none, faces: none }, rooms }
    }

    /// The two copies of what ops say: the document's new texts sent to another, compared by their snaps.
    fn after(h: &Host, doc: DocumentId, path: &str) -> Snap {
        crate::editor::texts_on(h, doc).values().find(|s| s.path == path).cloned().unwrap_or_else(|| panic!("no {path}"))
    }

    fn run(h: &mut Host, doc: DocumentId, entries: &[Ent]) -> Done {
        let texts = crate::editor::texts_on(h, doc);
        let p = plan(&txts(&in_order(&texts, "es")), &[], &txts(&in_order(&texts, "en")), entries, None, false);
        let (rooms, none) = (HashMap::new(), HashMap::new());
        lay_all(h, doc, &p, "es", &texts, &ask(&rooms, &none)).unwrap()
    }

    #[test]
    fn each_form_goes_across_and_the_source_stays() {
        let (mut h, doc) = page_doc();
        let turned = put(&mut h, doc, "fragment_1_1", "GIRADO", json!({}));
        h.execute("type.edit", json!({"layer": turned, "transform": [0.866, 0.5, -0.5, 0.866, 300.0, 300.0]})).unwrap();
        let boxed = put(&mut h, doc, "fragment_2_1", "EN UNA CAJA", json!({"size": 30}));
        h.execute("type.edit", json!({"layer": boxed, "box": [50, 60, 200, 120]})).unwrap();
        let oval = put(&mut h, doc, "fragment_3_1", "EN UNA ELIPSE", json!({}));
        let knots = crate::textshape::ellipse_knots([400.0, 100.0, 700.0, 300.0]);
        h.execute("type.edit", crate::text_edit::in_area(&oval, &crate::textshape::knots_json(&knots))).unwrap();
        let persp = put(&mut h, doc, "fragment_4_1", "PERSPECTIVA", json!({}));
        h.execute("type.edit", json!({"layer": persp, "transform": [1.0, 0.0, 0.0, 1.0, 200.0, 700.0]})).unwrap();
        let b: Vec<f64> = h.execute("type.info", json!({"layer": persp})).unwrap()["bounds"].as_array().unwrap().iter().filter_map(Value::as_f64).collect();
        let from = [[b[0], b[1]], [b[2], b[1]], [b[2], b[3]], [b[0], b[3]]];
        let quad = [[b[0] + 10.0, b[1] + 8.0], [b[2] - 10.0, b[1] - 4.0], [b[2] + 16.0, b[3] + 6.0], [b[0] - 16.0, b[3] + 2.0]];
        h.execute("edit.transform", json!({"layer": persp, "quad": quad, "from": from})).unwrap();
        let own = put(&mut h, doc, "fragment_5_1", "CON SU TAMAÑO", json!({"size": 40}));
        h.execute("type.edit", json!({"layer": own, "transform": [1.0, 0.0, 0.0, 1.0, 100.0, 900.0]})).unwrap();
        h.execute("type.setStyle", json!({"layer": own, "color": "#aa0000", "range": [0, 3]})).unwrap();
        let before = crate::editor::texts_on(&h, doc);
        let entries: Vec<Ent> = ["TURNED", "IN A BOX", "IN AN ELLIPSE", "PERSPECTIVE", "ITS OWN SIZE"].iter().map(|w| e(w)).collect();
        let done = run(&mut h, doc, &entries);
        assert_eq!((done.made, done.moved, done.links.len()), (5, 0, 5));
        // ---- the source untouched
        let now = crate::editor::texts_on(&h, doc);
        for (id, s) in before.iter() {
            assert_eq!(now.get(id), Some(s), "{}", s.path);
        }
        // ---- turned: its frame's turn, its middle
        let (s, n) = (&before.values().find(|s| s.path.ends_with("fragment_1_1")).unwrap(), after(&h, doc, "lang_en/fragment_1_1"));
        assert_eq!(n.text, "TURNED");
        assert_eq!(n.transform[..4], s.transform[..4]);
        let mid = |b: [f64; 4]| (b[0] + b[2] / 2.0, b[1] + b[3] / 2.0);
        let (m0, m1) = (mid(s.bounds), mid(n.bounds));
        assert!((m0.0 - m1.0).abs() < 4.0 && (m0.1 - m1.1).abs() < 4.0, "{m0:?} {m1:?}");
        // ---- a box: the same box, wraps, hyphens on, the same size
        let (s, n) = (&before.values().find(|s| s.path.ends_with("fragment_2_1")).unwrap(), after(&h, doc, "lang_en/fragment_2_1"));
        assert_eq!((n.shape.map(|b| [b[2], b[3]]), n.transform), (s.shape.map(|b| [b[2], b[3]]), s.transform));
        assert_eq!(n.size, s.size);
        assert_eq!(n.paras[0].keys.get("hyphenate"), Some(&json!(true)));
        // ---- an ellipse: the same points
        let (s, n) = (&before.values().find(|s| s.path.ends_with("fragment_3_1")).unwrap(), after(&h, doc, "lang_en/fragment_3_1"));
        assert_eq!(n.form(), crate::text_edit::TextForm::Ellipse);
        assert_eq!(n.area, s.area);
        // ---- perspective: the same map, on its own corners
        let (s, n) = (&before.values().find(|s| s.path.ends_with("fragment_4_1")).unwrap(), after(&h, doc, "lang_en/fragment_4_1"));
        let (a, b) = (s.persp.unwrap(), n.persp.unwrap_or_else(|| panic!("flat: {n:?}")));
        // (the words differ: a map up to scale; the same corner goes to the same place)
        let at = [(a.frame[0] + a.frame[2]) / 2.0, (a.frame[1] + a.frame[3]) / 2.0];
        let (p, q) = (a.at(at), b.at(at));
        assert!((p[0] - q[0]).abs() < 1.0 && (p[1] - q[1]).abs() < 1.0, "{p:?} {q:?}");
        // ---- its own size, and its most common colour
        let (s, n) = (&before.values().find(|s| s.path.ends_with("fragment_5_1")).unwrap(), after(&h, doc, "lang_en/fragment_5_1"));
        assert_eq!(n.size, s.size);
        assert_eq!(n.runs[0].keys.get("color"), Some(&json!("#112233")));
    }

    #[test]
    fn a_map_from_its_frame_to_its_corners() {
        let quad = [[120.0, 40.0], [300.0, 70.0], [310.0, 200.0], [90.0, 180.0]];
        let p = Persp::of([10.0, 20.0, 110.0, 80.0], quad).unwrap();
        for (from, to) in [[10.0, 20.0], [110.0, 20.0], [110.0, 80.0], [10.0, 80.0]].into_iter().zip(quad) {
            let got = p.at(from);
            assert!((got[0] - to[0]).abs() < 1e-6 && (got[1] - to[1]).abs() < 1e-6, "{from:?} -> {got:?}, not {to:?}");
        }
        assert!(Persp::of([0.0, 0.0, 0.0, 10.0], quad).is_none(), "a frame with no area");
    }

    #[test]
    fn the_same_words_keep_their_runs() {
        let (mut h, doc) = page_doc();
        let id = put(&mut h, doc, "fragment_1_1", "HOLA MUNDO", json!({}));
        h.execute("type.setStyle", json!({"layer": id, "color": "#aa0000", "range": [0, 4]})).unwrap();
        run(&mut h, doc, &[]);
        let n = after(&h, doc, "lang_en/fragment_1_1");
        assert_eq!(n.runs.len(), 2);
        assert_eq!(n.runs[0].keys.get("color"), Some(&json!("#aa0000")));
        assert_eq!(n.text, "HOLA MUNDO");
    }

    #[test]
    fn a_long_translation_shrinks_by_the_rule_and_is_said() {
        let (mut h, doc) = page_doc();
        // (a short point text, a small box)
        let p = put(&mut h, doc, "fragment_1_1", "NO", json!({}));
        h.execute("type.edit", json!({"layer": p, "transform": [1.0, 0.0, 0.0, 1.0, 300.0, 300.0]})).unwrap();
        let b = put(&mut h, doc, "fragment_2_1", "CORTO", json!({}));
        h.execute("type.edit", json!({"layer": b, "box": [100, 100, 150, 60]})).unwrap();
        let long = "THIS IS A MUCH LONGER SENTENCE THAN THE ONE IT REPLACES AND IT WILL NOT FIT AT ALL IN THERE";
        let done = run(&mut h, doc, &[e(long), e(long)]);
        assert_eq!(done.small.len(), 2, "{done:?}");
        let (n1, n2) = (after(&h, doc, "lang_en/fragment_1_1"), after(&h, doc, "lang_en/fragment_2_1"));
        assert!(n1.size < 24.0 * SMALL && n1.size >= 24.0 * LEAST - 0.01, "{}", n1.size);
        assert!(n1.text.contains('\n'), "laid in lines: {:?}", n1.text);
        assert!(n2.size < 24.0 * SMALL, "{}", n2.size);
        assert_eq!(n2.shape.map(|s| [s[2], s[3]]), Some([150.0, 60.0]), "a box isn't made bigger");
        // (a translation that fits stays at its size)
        let (mut h, doc) = page_doc();
        let b = put(&mut h, doc, "fragment_2_1", "UN TEXTO", json!({}));
        h.execute("type.edit", json!({"layer": b, "box": [100, 100, 300, 200]})).unwrap();
        let done = run(&mut h, doc, &[e("A TEXT")]);
        assert_eq!(done.small.len(), 0);
        assert_eq!(after(&h, doc, "lang_en/fragment_2_1").size, 24.0);
    }

    #[test]
    fn a_text_there_moves_keeps_its_words_and_id() {
        let (mut h, doc) = page_doc();
        let src = put(&mut h, doc, "fragment_1_1", "ORIGEN", json!({"size": 36}));
        h.execute("type.edit", json!({"layer": src, "transform": [0.866, 0.5, -0.5, 0.866, 300.0, 300.0]})).unwrap();
        // (put in the other group by hand)
        let tree = h.inspect(doc, Default::default()).unwrap()["layers"].clone();
        let en = tree.as_array().unwrap().iter().find(|l| l["name"] == "lang_en").unwrap()["id"].clone();
        let mine = h.execute("type.create", json!({"text": "MINE", "x": 10, "y": 10, "size": 12})).unwrap()["layer"].clone();
        h.execute("layer.setProps", json!({"layer": mine, "name": "fragment_1_1"})).unwrap();
        h.execute("layer.moveTo", json!({"layer": mine, "target": en, "position": "into"})).unwrap();
        let done = run(&mut h, doc, &[]);
        assert_eq!((done.moved, done.made), (1, 0));
        let n = after(&h, doc, "lang_en/fragment_1_1");
        assert_eq!((n.text.as_str(), n.size), ("MINE", 36.0));
        assert_eq!(n.transform[..4], [0.866, 0.5, -0.5, 0.866]);
        assert!(crate::editor::texts_on(&h, doc).contains_key(&mine.as_u64().unwrap()));
        // (again: nothing doubles)
        let done = run(&mut h, doc, &[]);
        assert_eq!((done.moved, done.made), (1, 0));
    }

    #[test]
    fn one_undo_and_one_redo() {
        let (mut h, doc) = page_doc();
        put(&mut h, doc, "fragment_1_1", "UNO", json!({}));
        put(&mut h, doc, "fragment_2_1", "DOS", json!({}));
        let texts = crate::editor::texts_on(&h, doc);
        let p = plan(&txts(&in_order(&texts, "es")), &[], &[], &[e("ONE"), e("TWO")], None, false);
        let (rooms, none) = (HashMap::new(), HashMap::new());
        let a = ask(&rooms, &none);
        h.group(Some(doc), |h| {
            lay_all(h, doc, &p, "es", &texts, &a).unwrap();
            Ok(())
        })
        .unwrap();
        assert_eq!(crate::editor::texts_on(&h, doc).len(), 4);
        assert!(h.undo(doc).unwrap());
        assert_eq!(crate::editor::texts_on(&h, doc).len(), 2, "one Ctrl+Z");
        assert!(h.redo(doc).unwrap());
        assert_eq!(crate::editor::texts_on(&h, doc).len(), 4, "one Ctrl+Y");
    }

    #[test]
    fn its_ops_take_another_copy_there() {
        let (mut h, doc) = page_doc();
        let turned = put(&mut h, doc, "fragment_1_1", "GIRADO", json!({}));
        h.execute("type.edit", json!({"layer": turned, "transform": [0.866, 0.5, -0.5, 0.866, 300.0, 300.0]})).unwrap();
        let boxed = put(&mut h, doc, "fragment_2_1", "EN UNA CAJA", json!({"size": 30}));
        h.execute("type.edit", json!({"layer": boxed, "box": [50, 60, 200, 120]})).unwrap();
        let oval = put(&mut h, doc, "fragment_3_1", "EN UNA ELIPSE", json!({}));
        let knots = crate::textshape::ellipse_knots([400.0, 100.0, 700.0, 300.0]);
        h.execute("type.edit", crate::text_edit::in_area(&oval, &crate::textshape::knots_json(&knots))).unwrap();
        let persp = put(&mut h, doc, "fragment_4_1", "PERSPECTIVA", json!({}));
        h.execute("type.edit", json!({"layer": persp, "transform": [1.0, 0.0, 0.0, 1.0, 200.0, 700.0]})).unwrap();
        let b: Vec<f64> = h.execute("type.info", json!({"layer": persp})).unwrap()["bounds"].as_array().unwrap().iter().filter_map(Value::as_f64).collect();
        let from = [[b[0], b[1]], [b[2], b[1]], [b[2], b[3]], [b[0], b[3]]];
        let quad = [[b[0] + 10.0, b[1] + 8.0], [b[2] - 10.0, b[1] - 4.0], [b[2] + 16.0, b[3] + 6.0], [b[0] - 16.0, b[3] + 2.0]];
        h.execute("edit.transform", json!({"layer": persp, "quad": quad, "from": from})).unwrap();
        // ---- a second copy of the page, as a kit
        let kit = h.save_psd(doc).unwrap();
        let mut other = Host::new();
        let copy = other.open(kit, capishot_host::OpenOptions { name: Some("o.psd".into()), hidden: true }).unwrap().document;
        let before = crate::editor::texts_on(&h, doc);
        let entries: Vec<Ent> = ["TURNED", "IN A BOX", "IN AN ELLIPSE", "PERSPECTIVE"].iter().map(|w| e(w)).collect();
        run(&mut h, doc, &entries);
        let now = crate::editor::texts_on(&h, doc);
        let ops = crate::editor::text_ops(&before, &now);
        for op in &ops {
            let tree = other.inspect(copy, capishot_host::InspectOptions { text_style: true }).unwrap()["layers"].clone();
            let steps = crate::liveops::op_commands(op, &tree).unwrap_or_else(|| panic!("{op}"));
            let mut made = Value::Null;
            for st in steps {
                let mut q = st.params.clone();
                for v in q.as_object_mut().unwrap().values_mut() {
                    if *v == "$new" {
                        *v = made.clone();
                    }
                }
                let r = other.execute_with(st.cmd, q, ExecOptions::silent(copy)).unwrap();
                if let Some(k) = st.out {
                    made = r[k].clone();
                }
            }
        }
        let theirs = crate::editor::texts_on(&other, copy);
        for s in now.values().filter(|s| s.path.starts_with("lang_en/")) {
            let t = theirs.values().find(|t| t.path == s.path).unwrap_or_else(|| panic!("no {}", s.path));
            assert_eq!(t.text, s.text, "{}", s.path);
            assert_eq!(t.form(), s.form(), "{}", s.path);
            assert_eq!(t.size, s.size, "{}", s.path);
            let near = |a: f64, b: f64| (a - b).abs() <= 2.0;
            assert!((0..4).all(|i| near(t.bounds[i], s.bounds[i])), "{}: {:?} {:?}", s.path, t.bounds, s.bounds);
            assert_eq!(t.quad.is_some(), s.quad.is_some(), "{}", s.path);
            let (x, y) = (t.transform, s.transform);
            assert!((0..6).all(|i| (x[i] - y[i]).abs() < 1.0), "{}: {x:?} {y:?}", s.path);
        }
    }
}
