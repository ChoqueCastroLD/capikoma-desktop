//! A work's tags and their fonts as a file, to take them to another work: `.fontpack.capishot`, which is Capishot's own
//! `.proj.capishot` package (format `capiproj`): `manifest.json`, `fonts/` with their SHA-256, a font project whose roles are the
//! tags. Capishot opens it as any font project. What a role can't say exactly (a gradient of more than two colours, a shadow's
//! blur and spread, the role a tag letters as, what it is for) travels in the manifest's `capikoma`, which Capishot's import
//! leaves alone, so nothing is lost coming back. A `.proj.capishot` a person made in Capishot reads here from its roles.
//!
//! The package is made and read here, on the person's PC: the fonts come down from the library (the app has most of them
//! already) and go up through its upload, so the server only ever gets a font and a list of tags, and it checks both again.
//! Reading a package is Capishot's `font_projects::import`, with its limits and allowed names, then every font parsed here
//! (`checked`) before it is offered: what can't be read is named in the sheet and never leaves this PC.

use std::collections::HashMap;
use std::sync::Arc;

use photocraft_engine::font_projects::{self, Project, ProjectFont, Role, RoleGradient, RoleSettings, RoleShadow, RoleStroke};
use photocraft_engine::package::{self, Meta, Writer};
use serde_json::{Map, Value, json};

use crate::api::{Tag, TagStroke};
use crate::guion::norm_tag;
use crate::textstyle::{AS_IS, CAPS, Gradient, Shadow};

pub const EXTENSION: &str = ".fontpack.capishot";
/// A package past this gets said (Capishot's own warning).
pub const LARGE: u64 = font_projects::LARGE_EXPORT;
/// The largest package read (Capishot's limit).
pub const MOST_BYTES: u64 = 512 << 20;
/// The file's own version of what's in `capikoma`.
const OURS: u64 = 1;
/// The most tags read from a package, and the longest of a tag's texts.
const MOST_TAGS: usize = 64;
const MOST_WORDS: usize = 500;
/// As Capishot's (`font_projects::LIMITS`, private there).
const LIMITS: package::Limits = package::Limits { total: 512 << 20, files: 4096, file: 64 << 20 };

/// The files a package may hold (`font_projects::allowed`, private there).
fn allowed(name: &str) -> bool {
    matches!(name, "profile.json" | "typer.json" | "bubbleStyles.json" | "icon.png")
        || name.strip_prefix("fonts/").is_some_and(|f| !f.is_empty() && !f.contains('/'))
}

/// The role a tag letters as, as Capishot says its built-in ones.
const BUILTIN: [(&str, &str); 6] =
    [("dialogue", "dialogue"), ("shout", "shout"), ("thought", "thought"), ("narration", "narration"), ("sound", "sfx"), ("note", "notes")];
/// The default tag's name for each role, for a project that names none.
const DEFAULT_NAMES: [(&str, &str); 8] = [
    ("dialogue", "TEXTO"),
    ("shout", "GRITO"),
    ("thought", "PENSAMIENTO"),
    ("narration", "NARRACION"),
    ("sound", "SFX"),
    ("note", "NOTA"),
    ("title", "TITULO"),
    ("system", "SISTEMA"),
];
const ROLES: [&str; 8] = ["dialogue", "shout", "narration", "thought", "note", "sound", "title", "system"];

fn sha(bytes: &[u8]) -> String {
    photocraft_text::sha256::sha256_hex(bytes)
}

fn safe_name(name: &str) -> String {
    let n: String = name
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(name)
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') { c } else { '_' })
        .take(80)
        .collect();
    if n.is_empty() { "font.ttf".into() } else { n }
}

/// A font of the library going out.
#[derive(Clone)]
pub struct OutFont {
    pub file: String,
    pub family: String,
    pub bytes: Arc<Vec<u8>>,
}

/// What [`export`] made.
pub struct Exported {
    pub bytes: Vec<u8>,
    /// The file names of the fonts in it, once each, with their sizes.
    pub packed: Vec<(String, u64)>,
    /// Fonts left out because their licence forbids sharing them: named in the package, and to the person.
    pub restricted: Vec<String>,
    /// Fonts it names with no file here.
    pub missing: Vec<String>,
    pub large: bool,
}

/// The file's name: the work's.
pub fn file_of(work: &str) -> String {
    format!("{}{EXTENSION}", crate::look::file_name(work))
}

/// A tag's look as the role of a font project holds it.
fn settings_of(t: &Tag) -> RoleSettings {
    RoleSettings {
        size_pt: t.size.as_f64().map(|s| s as f32),
        caps: (t.case == CAPS).then(|| "all".to_string()),
        color: Some(if t.color.is_empty() { "#000000".into() } else { t.color.clone() }),
        stroke: (t.stroke.width > 0.0).then(|| RoleStroke { width: t.stroke.width, color: t.stroke.color.clone(), position: "outside".into() }),
        align: (!t.align.is_empty()).then(|| t.align.clone()),
        gradient: t.gradient.as_ref().filter(|g| g.stops.len() >= 2).map(|g| RoleGradient {
            from: g.stops[0].1.clone(),
            to: g.stops[g.stops.len() - 1].1.clone(),
            angle: g.angle,
            style: if g.radial() { "radial".into() } else { "linear".into() },
        }),
        shadow: t.shadow.as_ref().map(|s| RoleShadow { color: s.color.clone(), distance: s.distance, size: s.blur, angle: s.angle, opacity: s.opacity }),
        ..RoleSettings::default()
    }
}

/// Packs `tags` with `fonts` (the library's files the tags name).
pub fn export(work: &str, tags: &[Tag], fonts: &[OutFont]) -> Result<Exported, String> {
    let fail = |e: photocraft_engine::EngineError| {
        log::warn!("fontpack: {e}");
        "No se pudo armar el archivo de fuentes. Prueba de nuevo.".to_string()
    };
    let id: String = work.chars().filter(|c| c.is_alphanumeric()).take(16).collect::<String>().to_lowercase();
    let mut project = Project::new(if id.is_empty() { "capikoma" } else { &id }, work);
    let mut zip = Writer::new(font_projects::FORMAT, font_projects::FORMAT_VERSION, &Meta::default(), Map::new());
    let (mut entries, mut ours, mut used_builtin): (Vec<Value>, Vec<Value>, Vec<&str>) = (vec![], vec![], vec![]);
    let (mut packed, mut restricted, mut missing): (Vec<(String, u64)>, Vec<String>, Vec<String>) = (vec![], vec![], vec![]);
    let mut paths: HashMap<String, String> = HashMap::new();
    let mut total = 0u64;
    let by_file = |f: &str| fonts.iter().find(|x| x.file == f);
    let plain = |f: &str| f.trim_start_matches("fonts/").to_string();
    for (i, t) in tags.iter().enumerate() {
        // (a built-in role once, for the tag that's that role's; the others a role of their own)
        let builtin = BUILTIN.iter().find(|(r, _)| *r == t.role).map(|(_, b)| *b).filter(|b| !used_builtin.contains(b));
        let role_id = builtin.map_or_else(|| format!("tag{}", i + 1), str::to_string);
        if let Some(b) = builtin {
            used_builtin.push(b);
        }
        match project.roles.iter_mut().find(|r| r.id == role_id) {
            Some(r) => {
                r.settings = settings_of(t);
                r.name.clone_from(&t.name);
            }
            None => project.roles.push(Role { id: role_id.clone(), name: t.name.clone(), builtin: false, settings: settings_of(t) }),
        }
        project.tags.insert(t.name.to_uppercase(), role_id.clone());
        let mut mine = serde_json::to_value(Tag { font: String::new(), fallback: None, ..t.clone() }).unwrap_or(Value::Null);
        for (file, key_sha, key_name) in
            [(plain(&t.font), "fontSha", "fontFamily"), (plain(t.fallback.as_deref().unwrap_or_default()), "fallbackSha", "fallbackFamily")]
        {
            if file.is_empty() {
                continue;
            }
            let family = by_file(&file).map_or_else(|| crate::config::font_name(&file).to_string(), |f| f.family.clone());
            mine[key_name] = json!(family);
            let is_main = key_sha == "fontSha";
            let Some(f) = by_file(&file) else {
                if !missing.contains(&family) {
                    missing.push(family.clone());
                }
                if is_main {
                    entries.push(json!({"family": family, "role": role_id, "referenced": "notHere"}));
                    project.fonts.push(ProjectFont { family, role: role_id.clone(), sha256: None });
                }
                continue;
            };
            if font_projects::restricted(&f.bytes) {
                if !restricted.contains(&family) {
                    restricted.push(family.clone());
                }
                if is_main {
                    entries.push(json!({"family": family, "role": role_id, "referenced": "restricted"}));
                    project.fonts.push(ProjectFont { family, role: role_id.clone(), sha256: None });
                }
                continue;
            }
            let hash = sha(&f.bytes);
            let path = match paths.get(&hash) {
                Some(p) => p.clone(),
                None => {
                    let p = format!("fonts/{}-{}", hash.get(..12).unwrap_or(&hash), safe_name(&f.file));
                    zip.add(&p, &f.bytes).map_err(fail)?;
                    total += f.bytes.len() as u64;
                    packed.push((crate::config::font_name(&f.file).to_string(), f.bytes.len() as u64));
                    paths.insert(hash.clone(), p.clone());
                    p
                }
            };
            mine[key_sha] = json!(hash);
            // (every file listed: Capishot reads what the manifest names)
            entries.push(json!({"family": family, "role": if is_main { role_id.as_str() } else { "" }, "file": path, "sha256": hash}));
            if is_main {
                project.fonts.push(ProjectFont { family, role: role_id.clone(), sha256: Some(hash) });
            }
        }
        ours.push(mine);
    }
    let m = zip.manifest_mut();
    m.insert("name".into(), json!(work));
    m.insert("project".into(), json!(project));
    m.insert("fonts".into(), json!(entries));
    m.insert("sections".into(), json!([]));
    m.insert("capikoma".into(), json!({"version": OURS, "tags": ours}));
    let bytes = zip.finish().map_err(fail)?;
    Ok(Exported { bytes, packed, restricted, missing, large: total > LARGE })
}

// ---- reading one

/// A font a package carries.
#[derive(Clone)]
pub struct InFont {
    /// Its file's name.
    pub name: String,
    pub sha: String,
    /// The names inside it, as far as they could be read.
    pub family: String,
    pub face: String,
    pub bytes: Arc<Vec<u8>>,
    /// Why it can't come.
    pub refused: Option<String>,
}

/// A tag a package says: its look, and which of the package's fonts (or a family it only names).
#[derive(Clone)]
pub struct InTag {
    pub tag: Tag,
    pub sha: Option<String>,
    pub family: Option<String>,
    pub fallback_sha: Option<String>,
}

pub struct Imported {
    pub name: String,
    pub tags: Vec<InTag>,
    pub fonts: Vec<InFont>,
    /// Families it names and doesn't carry.
    pub absent: Vec<String>,
}

/// The font's bytes judged: parsed for real, a file kind the library takes, a licence that lets it travel.
pub fn checked(name: &str, bytes: &[u8]) -> Result<(String, String), String> {
    let lower = name.to_lowercase();
    if !(lower.ends_with(".ttf") || lower.ends_with(".otf")) {
        return Err("no es un archivo .ttf u .otf".into());
    }
    let face = crate::pcfonts::faces_of(name, bytes).into_iter().next().ok_or("el archivo está dañado: no se pudo leer como fuente")?;
    if font_projects::restricted(bytes) || !face.allowed {
        return Err("su licencia no deja compartirla".into());
    }
    Ok((face.family, face.face))
}

fn hex_or(s: &str, or: &str) -> String {
    let ok = s.len() == 7 && s.starts_with('#') && s[1..].bytes().all(|b| b.is_ascii_hexdigit());
    if ok { s.to_string() } else { or.to_string() }
}

/// A tag out of a package, whatever it said: its name a good one, its role a known one, its colours colours; its fonts never by path.
fn clean_tag(mut t: Tag) -> Option<Tag> {
    let name = t.name.trim().to_string();
    if name.is_empty() || name.split_whitespace().count() > 3 || !crate::guion::tag_name_ok(&name) {
        return None;
    }
    t.name = name;
    t.font.clear();
    t.fallback = None;
    if !ROLES.contains(&t.role.as_str()) {
        t.role = "dialogue".into();
    }
    t.color = hex_or(&t.color, "#000000");
    t.stroke = TagStroke { color: hex_or(&t.stroke.color, "#ffffff"), width: t.stroke.width.clamp(0.0, 250.0) };
    if t.case != CAPS {
        t.case = AS_IS.into();
    }
    if !["left", "center", "right", "justify"].contains(&t.align.as_str()) {
        t.align = "center".into();
    }
    if !t.size.as_f64().is_some_and(|s| s > 0.0 && s <= 1296.0) {
        t.size = json!("auto");
    }
    t.gradient = t.gradient.filter(|g| (2..=32).contains(&g.stops.len())).map(|mut g| {
        for (at, c) in &mut g.stops {
            *at = at.clamp(0.0, 1.0);
            *c = hex_or(c, "#000000");
        }
        g
    });
    t.shadow = t.shadow.map(|mut s| {
        s.color = hex_or(&s.color, "#000000");
        s.opacity = s.opacity.clamp(0.0, 100.0);
        s.distance = s.distance.clamp(0.0, 500.0);
        s.blur = s.blur.clamp(0.0, 250.0);
        s.spread = s.spread.clamp(0.0, 100.0);
        s
    });
    let short = |o: Option<String>| o.map(|s| s.chars().filter(|c| !c.is_control()).take(MOST_WORDS).collect::<String>()).filter(|s| !s.is_empty());
    t.usage = short(t.usage.take());
    t.notes = short(t.notes.take());
    Some(t)
}

/// A tag from a role of a project made in Capishot.
fn tag_of_role(role: &Role, project: &Project) -> Option<InTag> {
    let ours_role = BUILTIN.iter().find(|(_, b)| *b == role.id).map_or_else(|| if role.id == "title" { "title" } else { "dialogue" }, |(r, _)| *r);
    let font = project.fonts.iter().find(|f| f.role == role.id);
    let builtin = BUILTIN.iter().any(|(_, b)| *b == role.id);
    // (a built-in role nobody set is nothing to bring)
    if builtin && font.is_none() && role.settings == RoleSettings::default() {
        return None;
    }
    let told: Option<&String> = project.tags.iter().find(|(_, v)| **v == role.id).map(|(k, _)| k);
    let name = if builtin {
        DEFAULT_NAMES.iter().find(|(r, _)| *r == ours_role).map(|(_, n)| (*n).to_string())
    } else {
        told.cloned().or_else(|| Some(role.name.clone()))
    }?;
    let words: Vec<String> = name.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).take(3).map(str::to_uppercase).collect();
    let s = &role.settings;
    let tag = Tag {
        name: words.join(" "),
        role: ours_role.to_string(),
        size: s.size_pt.map_or(json!("auto"), |v| json!(v)),
        color: s.color.clone().unwrap_or_else(|| "#000000".into()),
        stroke: s.stroke.as_ref().map_or_else(|| TagStroke { color: "#ffffff".into(), width: 0.0 }, |x| TagStroke { color: x.color.clone(), width: x.width }),
        gradient: s.gradient.as_ref().map(|g| Gradient { kind: g.style.clone(), angle: g.angle, stops: vec![(0.0, g.from.clone()), (1.0, g.to.clone())] }),
        shadow: s.shadow.as_ref().map(|x| Shadow {
            color: x.color.clone(),
            opacity: x.opacity,
            angle: x.angle,
            distance: x.distance,
            blur: x.size,
            spread: 0.0,
        }),
        align: s.align.clone().unwrap_or_else(|| "center".into()),
        case: if s.caps.as_deref() == Some("all") { CAPS.into() } else { AS_IS.into() },
        ..Tag::default()
    };
    Some(InTag { tag: clean_tag(tag)?, sha: font.and_then(|f| f.sha256.clone()), family: font.map(|f| f.family.clone()), fallback_sha: None })
}

/// Reads a `.fontpack.capishot` or a `.proj.capishot`, with Capishot's checks. Nothing in it is trusted past this.
pub fn read(bytes: &[u8]) -> Result<Imported, String> {
    let imp = font_projects::import(bytes).map_err(|e| {
        log::warn!("fontpack: {e}");
        if e.to_string().contains("newer") {
            "Lo hizo un Capishot más nuevo: actualiza para abrirlo.".to_string()
        } else {
            "Ese archivo no es un paquete de fuentes válido.".to_string()
        }
    })?;
    let pkg = package::Package::open(bytes, "font pack", &[(font_projects::FORMAT, font_projects::FORMAT_VERSION)], allowed, LIMITS).map_err(|e| {
        log::warn!("fontpack: {e}");
        "Ese archivo no es un paquete de fuentes válido.".to_string()
    })?;
    let fonts: Vec<InFont> = imp
        .fonts
        .into_iter()
        .map(|(name, data)| {
            let hash = sha(&data);
            let (family, face, refused) = match checked(&name, &data) {
                Ok((f, s)) => (f, s, None),
                Err(e) => (String::new(), String::new(), Some(e)),
            };
            InFont { name, sha: hash, family, face, bytes: Arc::new(data), refused }
        })
        .collect();
    let said = |v: &Value, k: &str| v[k].as_str().filter(|s| !s.is_empty()).map(str::to_string);
    let mut tags: Vec<InTag> = vec![];
    match pkg.manifest.get("capikoma").and_then(|c| c["tags"].as_array()) {
        Some(list) => {
            for v in list.iter().take(MOST_TAGS) {
                let Some(tag) = serde_json::from_value::<Tag>(v.clone()).ok().and_then(clean_tag) else { continue };
                tags.push(InTag { tag, sha: said(v, "fontSha"), family: said(v, "fontFamily"), fallback_sha: said(v, "fallbackSha") });
            }
        }
        None => {
            if let Some(p) = &imp.project {
                tags = p.roles.iter().filter_map(|r| tag_of_role(r, p)).take(MOST_TAGS).collect();
            }
        }
    }
    // (two alike: the first)
    let mut seen = std::collections::HashSet::new();
    tags.retain(|t| seen.insert(norm_tag(&t.tag.name)));
    if tags.is_empty() && fonts.is_empty() {
        return Err("Ese archivo no trae etiquetas ni fuentes.".into());
    }
    Ok(Imported { name: imp.name, tags, fonts, absent: imp.referenced })
}

// ---- the sheet: what an import would do, and nothing yet

/// What becomes of a tag the work has by that name.
#[derive(Clone, Debug, PartialEq)]
pub enum Choice {
    /// It's new: it joins.
    New,
    Replace,
    Keep,
    /// It joins under this name.
    Other(String),
}

/// What becomes of a font.
#[derive(Clone, Debug, PartialEq)]
pub enum Fate {
    /// The library has it (this file): no copy.
    Here(String),
    /// It joins the library.
    Joins,
    /// It would, and whoever imports may not add to the library.
    OwnersOnly,
    /// It can't come: why.
    Refused(String),
}

#[derive(Clone)]
pub struct SheetFont {
    pub name: String,
    pub family: String,
    pub sha: String,
    pub fate: Fate,
    pub bytes: Option<Arc<Vec<u8>>>,
    pub size: u64,
}

#[derive(Clone)]
pub struct SheetRow {
    pub tag: Tag,
    /// The package's font for it (`SheetFont.sha`), or the library's file (`tag.font`) when it's another work's.
    pub sha: Option<String>,
    pub family: Option<String>,
    pub fallback_sha: Option<String>,
    pub choice: Choice,
}

#[derive(Clone)]
pub struct Sheet {
    /// Where it comes from: a file's name, a work's title.
    pub source: String,
    pub rows: Vec<SheetRow>,
    pub fonts: Vec<SheetFont>,
    /// Fonts it only names.
    pub absent: Vec<String>,
}

/// The sheet of a package against the work's tags and the library (`library`: SHA-256 to file; `families`: file to family).
pub fn sheet(source: &str, imp: Imported, now: &[Tag], library: &HashMap<String, String>, families: &HashMap<String, String>, owner: bool) -> Sheet {
    let fonts: Vec<SheetFont> = imp
        .fonts
        .iter()
        .map(|f| {
            let fate = match (&f.refused, library.get(&f.sha)) {
                (_, Some(file)) => Fate::Here(file.clone()),
                (Some(why), None) => Fate::Refused(why.clone()),
                (None, None) if owner => Fate::Joins,
                (None, None) => Fate::OwnersOnly,
            };
            SheetFont { name: f.name.clone(), family: f.family.clone(), sha: f.sha.clone(), fate, bytes: Some(f.bytes.clone()), size: f.bytes.len() as u64 }
        })
        .collect();
    let rows = imp
        .tags
        .into_iter()
        .map(|t| {
            let mut tag = t.tag;
            // (a font it only names: the library's of that family, if any)
            if t.sha.as_ref().is_none_or(|s| !fonts.iter().any(|f| f.sha == *s))
                && let Some(fam) = &t.family
                && let Some((file, _)) = families.iter().find(|(_, v)| crate::fonts::key(v) == crate::fonts::key(fam))
            {
                tag.font.clone_from(file);
            }
            let choice = if now.iter().any(|x| norm_tag(&x.name) == norm_tag(&tag.name)) { Choice::Keep } else { Choice::New };
            SheetRow { tag, sha: t.sha, family: t.family, fallback_sha: t.fallback_sha, choice }
        })
        .collect();
    Sheet { source: source.to_string(), rows, fonts, absent: imp.absent }
}

/// The sheet of another work on this server: its fonts are the library's already.
pub fn sheet_of_work(source: &str, theirs: &[Tag], now: &[Tag]) -> Sheet {
    let rows = theirs
        .iter()
        .map(|t| {
            let choice = if now.iter().any(|x| norm_tag(&x.name) == norm_tag(&t.name)) { Choice::Keep } else { Choice::New };
            SheetRow { tag: t.clone(), sha: None, family: None, fallback_sha: None, choice }
        })
        .collect();
    Sheet { source: source.to_string(), rows, fonts: vec![], absent: vec![] }
}

impl Sheet {
    /// A name typed for "under another name" that can't be: why, in the person's words.
    pub fn problem(&self, now: &[Tag], at: usize) -> Option<&'static str> {
        let Choice::Other(n) = &self.rows.get(at)?.choice else { return None };
        if let Some(p) = crate::textstyle::tag_name_problem(n, now, None) {
            return Some(p);
        }
        let k = norm_tag(n);
        let twice = self.rows.iter().enumerate().any(|(i, r)| {
            i != at
                && match &r.choice {
                    Choice::Other(o) => norm_tag(o) == k,
                    Choice::New => norm_tag(&r.tag.name) == k,
                    _ => false,
                }
        });
        twice.then_some("Ya hay una etiqueta con ese nombre")
    }

    pub fn ready(&self, now: &[Tag]) -> bool {
        (0..self.rows.len()).all(|i| self.problem(now, i).is_none())
    }

    /// The fonts to send up to the library now, with what's in use: only those a tag taken names.
    pub fn to_upload(&self) -> Vec<&SheetFont> {
        let used = |f: &SheetFont| {
            self.rows
                .iter()
                .any(|r| r.choice != Choice::Keep && (r.sha.as_deref() == Some(f.sha.as_str()) || r.fallback_sha.as_deref() == Some(f.sha.as_str())))
        };
        self.fonts.iter().filter(|f| f.fate == Fate::Joins && used(f)).collect()
    }

    /// The font file a row gets: where its font is in the library by now (`up`: SHA-256 to the file uploaded).
    fn file_of(&self, sha: Option<&str>, up: &HashMap<String, String>) -> Option<String> {
        let s = sha?;
        if let Some(f) = up.get(s) {
            return Some(f.clone());
        }
        self.fonts.iter().find(|f| f.sha == s).and_then(|f| if let Fate::Here(file) = &f.fate { Some(file.clone()) } else { None })
    }

    /// The tags after it, and what each change asks of the texts that follow a tag replaced (the old and new tag).
    pub fn apply(&self, now: &[Tag], up: &HashMap<String, String>) -> (Vec<Tag>, Vec<(Tag, Tag)>) {
        let mut list = now.to_vec();
        let mut replaced = vec![];
        for r in &self.rows {
            let mut t = r.tag.clone();
            if let Some(f) = self.file_of(r.sha.as_deref(), up) {
                t.font = f;
            }
            if let Some(f) = self.file_of(r.fallback_sha.as_deref(), up) {
                t.fallback = Some(f);
            }
            match &r.choice {
                Choice::Keep => {}
                Choice::New => list.push(t),
                Choice::Other(n) => list.push(Tag { name: n.trim().to_string(), ..t }),
                Choice::Replace => {
                    if let Some(i) = list.iter().position(|x| norm_tag(&x.name) == norm_tag(&t.name)) {
                        let old = list[i].clone();
                        // (a font that can't come leaves the one it had)
                        let font = if t.font.is_empty() { old.font.clone() } else { t.font.clone() };
                        let new = Tag { name: old.name.clone(), font, ..t };
                        replaced.push((old, new.clone()));
                        list[i] = new;
                    }
                }
            }
        }
        (list, replaced)
    }

    /// Where a tag's font stands, in words: the row's second line.
    pub fn font_said(&self, r: &SheetRow) -> (String, bool) {
        let name = r.family.clone().unwrap_or_else(|| crate::config::font_name(&r.tag.font).to_string());
        let Some(s) = &r.sha else {
            return if r.tag.font.is_empty() && r.family.is_some() {
                (format!("{name}: el archivo no la trae"), true)
            } else if r.tag.font.is_empty() {
                ("La de TEXTO".into(), false)
            } else {
                (name, false)
            };
        };
        match self.fonts.iter().find(|f| f.sha == *s).map(|f| &f.fate) {
            Some(Fate::Here(_)) => (format!("{name}, ya en la biblioteca"), false),
            Some(Fate::Joins) => (format!("{name}, se suma"), false),
            Some(Fate::OwnersOnly) => (format!("{name}: no entra, solo los operadores suman fuentes"), true),
            Some(Fate::Refused(why)) => (format!("{name}: no entra, {why}"), true),
            None if r.tag.font.is_empty() => (format!("{name}: el archivo no la trae"), true),
            None => (format!("{name}, ya en la biblioteca"), false),
        }
    }
}

/// How much of each kind, for the sheet's summary: joins, already here, can't come.
pub fn counts(s: &Sheet) -> (usize, usize, usize) {
    let (mut joins, mut here, mut out) = (0, 0, s.absent.len());
    for f in &s.fonts {
        match f.fate {
            Fate::Here(_) => here += 1,
            Fate::Joins => joins += 1,
            Fate::OwnersOnly | Fate::Refused(_) => out += 1,
        }
    }
    (joins, here, out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn font_bytes() -> Vec<u8> {
        include_bytes!("../assets/fonts/BricolageGrotesque-Regular.ttf").to_vec()
    }

    /// A second font: the same one with its name table's bytes touched, so another SHA-256.
    fn other_font() -> Vec<u8> {
        include_bytes!("../assets/fonts/BricolageGrotesque-SemiBold.ttf").to_vec()
    }

    /// The font with its licence set to Restricted (OS/2 fsType bit 1).
    fn restricted_font() -> Vec<u8> {
        let mut b = font_bytes();
        let be16 = |b: &[u8], o: usize| u16::from_be_bytes([b[o], b[o + 1]]) as usize;
        let n = be16(&b, 4);
        for i in 0..n {
            let rec = 12 + i * 16;
            if &b[rec..rec + 4] == b"OS/2" {
                let off = u32::from_be_bytes([b[rec + 8], b[rec + 9], b[rec + 10], b[rec + 11]]) as usize;
                b[off + 8] = 0;
                b[off + 9] = 2;
                return b;
            }
        }
        panic!("no OS/2");
    }

    fn out(file: &str, family: &str, bytes: Vec<u8>) -> OutFont {
        OutFont { file: file.into(), family: family.into(), bytes: Arc::new(bytes) }
    }

    fn tags() -> Vec<Tag> {
        let no_outline = TagStroke { color: "#ffffff".into(), width: 0.0 };
        vec![
            Tag {
                stroke: no_outline.clone(),
                name: "TEXTO".into(),
                role: "dialogue".into(),
                font: "a/Reg.ttf".into(),
                size: json!("auto"),
                color: "#000000".into(),
                align: "center".into(),
                case: AS_IS.into(),
                usage: Some("Globos".into()),
                notes: Some("angosta".into()),
                ..Tag::default()
            },
            Tag {
                name: "GRITO".into(),
                role: "shout".into(),
                font: "a/Semi.ttf".into(),
                size: json!(30.0),
                color: "#ff0000".into(),
                stroke: TagStroke { color: "#ffffff".into(), width: 3.0 },
                gradient: Some(Gradient {
                    kind: "linear".into(),
                    angle: 90.0,
                    stops: vec![(0.0, "#111111".into()), (0.5, "#222222".into()), (1.0, "#333333".into())],
                }),
                shadow: Some(Shadow { color: "#000000".into(), opacity: 80.0, angle: 135.0, distance: 4.0, blur: 2.0, spread: 10.0 }),
                align: "left".into(),
                case: CAPS.into(),
                italic: true,
                bold: true,
                fallback: Some("a/Reg.ttf".into()),
                ..Tag::default()
            },
            Tag {
                stroke: no_outline.clone(),
                name: "TITULO".into(),
                role: "title".into(),
                font: "a/Reg.ttf".into(),
                size: json!("auto"),
                color: "#0000ff".into(),
                align: "center".into(),
                case: AS_IS.into(),
                ..Tag::default()
            },
            // (a second tag of a role with a built-in: a role of its own in Capishot, and it comes back as it was)
            Tag {
                stroke: no_outline.clone(),
                name: "OTRO GRITO".into(),
                role: "shout".into(),
                font: "a/Semi.ttf".into(),
                size: json!("auto"),
                color: "#00ff00".into(),
                align: "center".into(),
                case: AS_IS.into(),
                ..Tag::default()
            },
        ]
    }

    fn fonts() -> Vec<OutFont> {
        vec![out("a/Reg.ttf", "Bricolage Grotesque", font_bytes()), out("a/Semi.ttf", "Bricolage Grotesque SemiBold", other_font())]
    }

    #[test]
    fn a_pack_opens_in_capishots_own_import_with_its_fonts_and_roles() {
        let e = export("Fire Punch", &tags(), &fonts()).unwrap();
        assert_eq!(e.packed.len(), 2, "each font once");
        assert!(e.restricted.is_empty() && e.missing.is_empty() && !e.large);
        assert_eq!(file_of("Fire Punch"), "Fire Punch.fontpack.capishot");
        let imp = font_projects::import(&e.bytes).expect("Capishot reads it");
        assert_eq!(imp.fonts.len(), 2);
        let p = imp.project.expect("a project");
        assert_eq!(p.name, "Fire Punch");
        let shout = p.role("shout").unwrap();
        assert_eq!(shout.settings.color.as_deref(), Some("#ff0000"));
        assert_eq!(shout.settings.stroke.as_ref().unwrap().width, 3.0);
        assert_eq!(shout.settings.caps.as_deref(), Some("all"));
        assert_eq!(shout.settings.gradient.as_ref().map(|g| (g.from.as_str(), g.to.as_str())), Some(("#111111", "#333333")));
        assert_eq!(p.font_for("shout"), Some("Bricolage Grotesque SemiBold"));
        assert_eq!(p.font_for("dialogue"), Some("Bricolage Grotesque"));
        assert_eq!(p.role_for_line("GRITO: ¡No!"), Some("shout"));
        let title_role = p.role_for_line("TITULO: x").unwrap();
        assert_eq!(p.font_for(title_role), Some("Bricolage Grotesque"));
        // (and it goes into a Capishot session's projects as any other)
        let mut s = photocraft_engine::Session::new();
        let id = font_projects::add_imported(&mut s, p, true);
        assert_eq!(font_projects::Projects::of(&s).get(&id).unwrap().roles.iter().filter(|r| !r.builtin).count(), 2);
    }

    #[test]
    fn a_pack_out_and_back_loses_nothing() {
        let e = export("Fire Punch", &tags(), &fonts()).unwrap();
        let imp = read(&e.bytes).unwrap();
        assert_eq!(imp.name, "Fire Punch");
        assert!(imp.fonts.iter().all(|f| f.refused.is_none()), "{:?}", imp.fonts.iter().map(|f| f.refused.clone()).collect::<Vec<_>>());
        // (in a library that has them: every tag as it left)
        let library: HashMap<String, String> = fonts().iter().map(|f| (sha(&f.bytes), f.file.clone())).collect();
        let s = sheet("x", imp, &[], &library, &HashMap::new(), true);
        assert!(s.rows.iter().all(|r| r.choice == Choice::New));
        assert_eq!(counts(&s), (0, 2, 0));
        let (got, replaced) = s.apply(&[], &HashMap::new());
        assert_eq!(got, tags());
        assert!(replaced.is_empty());
    }

    #[test]
    fn a_project_made_in_capishot_reads_here() {
        // (written by Capishot's own export)
        let mut p = Project::new("sbr", "Steel Ball Run");
        p.fonts.push(ProjectFont { family: "Bricolage Grotesque".into(), role: "dialogue".into(), sha256: None });
        p.fonts.push(ProjectFont { family: "Bricolage Grotesque SemiBold".into(), role: "shout".into(), sha256: None });
        p.roles.iter_mut().find(|r| r.id == "shout").unwrap().settings = RoleSettings {
            color: Some("#112233".into()),
            size_pt: Some(40.0),
            caps: Some("all".into()),
            stroke: Some(RoleStroke { width: 2.0, color: "#ffffff".into(), position: "outside".into() }),
            shadow: Some(RoleShadow { color: "#000000".into(), distance: 3.0, size: 1.0, angle: 90.0, opacity: 50.0 }),
            ..RoleSettings::default()
        };
        p.roles.push(Role {
            id: "sign".into(),
            name: "Carteles viejos".into(),
            builtin: false,
            settings: RoleSettings { align: Some("left".into()), ..RoleSettings::default() },
        });
        p.tags.insert("CARTEL".into(), "sign".into());
        p.fonts.push(ProjectFont { family: "Falta".into(), role: "sign".into(), sha256: None });
        let files = vec![
            font_projects::FontFile { name: "reg.ttf".into(), families: vec!["Bricolage Grotesque".into()], bytes: Arc::new(font_bytes()) },
            font_projects::FontFile { name: "semi.ttf".into(), families: vec!["Bricolage Grotesque SemiBold".into()], bytes: Arc::new(other_font()) },
        ];
        let made = font_projects::export(&font_projects::Pack { name: "SBR".into(), project: Some(&p), files: &files, ..Default::default() }).unwrap();
        let imp = read(&made.bytes).unwrap();
        assert_eq!(imp.absent, ["Falta"]);
        assert_eq!(imp.fonts.len(), 2);
        let of = |n: &str| imp.tags.iter().find(|t| t.tag.name == n).unwrap_or_else(|| panic!("{n}"));
        assert_eq!(of("TEXTO").tag.role, "dialogue");
        let g = &of("GRITO").tag;
        assert_eq!((g.role.as_str(), g.color.as_str(), g.case.as_str(), g.stroke.width), ("shout", "#112233", CAPS, 2.0));
        assert_eq!(g.size, json!(40.0));
        assert_eq!(g.shadow.as_ref().unwrap().distance, 3.0);
        assert_eq!(of("GRITO").sha.as_deref(), Some(sha(&other_font()).as_str()));
        assert_eq!(of("CARTEL").tag.align, "left");
        assert_eq!(of("CARTEL").family.as_deref(), Some("Falta"));
        assert!(imp.tags.iter().all(|t| t.tag.name != "PENSAMIENTO"), "a role nobody set is nothing");
        // (its fonts go to the library for an owner; the one it only names comes back to the library's family, or is said)
        let s = sheet("SBR.proj.capishot", imp, &[], &HashMap::new(), &HashMap::new(), true);
        assert_eq!(counts(&s), (2, 0, 1));
        let cartel = s.rows.iter().find(|r| r.tag.name == "CARTEL").unwrap();
        assert!(s.font_said(cartel).1, "said");
    }

    #[test]
    fn a_restricted_font_is_left_out_and_named() {
        let f = vec![out("a/Reg.ttf", "Bricolage Grotesque", restricted_font()), out("a/Semi.ttf", "Bricolage Grotesque SemiBold", other_font())];
        let e = export("X", &tags(), &f).unwrap();
        assert_eq!(e.restricted, ["Bricolage Grotesque"]);
        assert_eq!(e.packed.len(), 1);
        let imp = font_projects::import(&e.bytes).unwrap();
        assert_eq!(imp.fonts.len(), 1);
        assert!(imp.referenced.contains(&"Bricolage Grotesque".to_string()));
        assert!(checked("a.ttf", &restricted_font()).unwrap_err().contains("licencia"));
    }

    // ---- a package from anyone

    /// A zip with no compression: names and bytes as given, whatever they are.
    fn zip_of(files: &[(&str, &[u8])]) -> Vec<u8> {
        let crc = |d: &[u8]| {
            let mut c = !0u32;
            for b in d {
                c ^= u32::from(*b);
                for _ in 0..8 {
                    c = if c & 1 == 1 { (c >> 1) ^ 0xEDB8_8320 } else { c >> 1 };
                }
            }
            !c
        };
        let (mut out, mut dir) = (vec![], vec![]);
        for (name, data) in files {
            let at = out.len() as u32;
            let head = |sig: &[u8]| {
                let mut h = sig.to_vec();
                h.extend([20u8, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
                h.extend(crc(data).to_le_bytes());
                h.extend((data.len() as u32).to_le_bytes());
                h.extend((data.len() as u32).to_le_bytes());
                h.extend((name.len() as u16).to_le_bytes());
                h.extend([0u8, 0]);
                h
            };
            out.extend(head(b"PK\x03\x04"));
            out.extend(name.as_bytes());
            out.extend(*data);
            let mut d = b"PK\x01\x02\x14\x00".to_vec();
            d.extend(&head(b"")[..]);
            d.extend([0u8; 10]);
            d.extend(at.to_le_bytes());
            d.extend(name.as_bytes());
            dir.extend(d);
        }
        let (start, size) = (out.len() as u32, dir.len() as u32);
        out.extend(&dir);
        out.extend(b"PK\x05\x06\x00\x00\x00\x00");
        out.extend((files.len() as u16).to_le_bytes());
        out.extend((files.len() as u16).to_le_bytes());
        out.extend(size.to_le_bytes());
        out.extend(start.to_le_bytes());
        out.extend([0u8, 0]);
        out
    }

    fn manifest(fonts: Value, extra: Value) -> Vec<u8> {
        let mut m = json!({"format": font_projects::FORMAT, "version": font_projects::FORMAT_VERSION, "name": "Malo", "project": null, "fonts": fonts});
        if let (Some(a), Some(b)) = (m.as_object_mut(), extra.as_object()) {
            a.extend(b.clone());
        }
        serde_json::to_vec(&m).unwrap()
    }

    #[test]
    fn a_path_out_of_its_folder_is_refused() {
        let m = manifest(json!([]), json!({}));
        for bad in ["../../etc/passwd", "/etc/passwd", "fonts/../../x.ttf", "C:\\x.ttf", "fonts\\x.ttf"] {
            let z = zip_of(&[("manifest.json", &m), (bad, b"x")]);
            assert!(read(&z).is_err(), "{bad}");
        }
    }

    #[test]
    fn not_a_package_is_refused() {
        assert!(read(b"not a zip").is_err());
        assert!(read(&zip_of(&[("readme.txt", b"hola")])).is_err(), "no manifest");
        assert!(read(&zip_of(&[("manifest.json", b"[1,2]")])).is_err(), "not an object");
        let other = serde_json::to_vec(&json!({"format": "capitheme", "version": 1})).unwrap();
        assert!(read(&zip_of(&[("manifest.json", &other)])).is_err(), "another format");
        let newer = serde_json::to_vec(&json!({"format": font_projects::FORMAT, "version": 99})).unwrap();
        assert!(read(&zip_of(&[("manifest.json", &newer)])).err().unwrap().contains("más nuevo"));
    }

    #[test]
    fn past_the_limits_is_refused_before_reading() {
        // (it says more than a file may be: never decompressed)
        let m = manifest(json!([]), json!({}));
        let mut z = zip_of(&[("manifest.json", &m), ("fonts/big.ttf", b"x")]);
        let at = z.windows(4).rposition(|w| w == b"PK\x01\x02").unwrap();
        z[at + 24..at + 28].copy_from_slice(&(65u32 << 20).to_le_bytes());
        assert!(read(&z).is_err());
        // (more files than it may have)
        let many: Vec<String> = (0..4100).map(|i| format!("fonts/{i}.ttf")).collect();
        let mut files: Vec<(&str, &[u8])> = vec![("manifest.json", &m)];
        files.extend(many.iter().map(|n| (n.as_str(), &b""[..])));
        assert!(read(&zip_of(&files)).is_err());
    }

    #[test]
    fn a_damaged_or_false_font_is_named_and_stays_out() {
        let good = font_bytes();
        let bad = b"<html>esto no es una fuente</html>".to_vec();
        let (hg, hb) = (sha(&good), sha(&bad));
        let fonts = json!([{"family": "G", "role": "", "file": format!("fonts/{}-g.ttf", &hg[..12]), "sha256": hg}, {"family": "B", "role": "", "file": format!("fonts/{}-b.ttf", &hb[..12]), "sha256": hb}]);
        let m = manifest(fonts, json!({"capikoma": {"version": 1, "tags": [{"name": "UNO", "fontSha": hb}, {"name": "DOS", "fontSha": hg}]}}));
        let (n1, n2) = (format!("fonts/{}-g.ttf", &hg[..12]), format!("fonts/{}-b.ttf", &hb[..12]));
        let imp = read(&zip_of(&[("manifest.json", &m), (&n1, &good), (&n2, &bad)])).unwrap();
        let s = sheet("m", imp, &[], &HashMap::new(), &HashMap::new(), true);
        assert_eq!(counts(&s), (1, 0, 1));
        assert!(s.to_upload().iter().all(|f| f.sha == hg), "a false font never goes up");
        let uno = s.rows.iter().find(|r| r.tag.name == "UNO").unwrap();
        assert!(s.font_said(uno).1 && s.font_said(uno).0.contains("dañado"));
        // (and its checksum is Capishot's to check)
        let wrong = json!([{"family": "G", "role": "", "file": n1, "sha256": "0000"}]);
        assert!(read(&zip_of(&[("manifest.json", &manifest(wrong, json!({}))), (&n1, &good)])).is_err(), "damaged");
    }

    #[test]
    fn what_a_package_says_of_a_tag_is_checked() {
        let m = manifest(
            json!([]),
            json!({"capikoma": {"version": 1, "tags": [
                {"name": "../../MAL"},
                {"name": "CUATRO PALABRAS AQUI SON"},
                {"name": "BIEN", "role": "root", "font": "../../../etc/passwd", "fallback": "/etc/shadow", "color": "red;drop", "size": 99999, "case": "x", "align": "x"},
                {"name": "bien"},
            ]}}),
        );
        let imp = read(&zip_of(&[("manifest.json", &m)])).unwrap();
        assert_eq!(imp.tags.len(), 1, "bad names out, two alike one");
        let t = &imp.tags[0].tag;
        assert_eq!(
            (t.role.as_str(), t.font.as_str(), t.fallback.as_deref(), t.color.as_str(), t.case.as_str(), t.align.as_str()),
            ("dialogue", "", None, "#000000", AS_IS, "center")
        );
        assert_eq!(t.size, json!("auto"));
    }

    #[test]
    fn a_tag_the_work_has_is_asked_about_and_nothing_changes_until_then() {
        let e = export("X", &tags(), &fonts()).unwrap();
        let mut now = tags();
        now[0].color = "#abcdef".into();
        let lib: HashMap<String, String> = [(sha(&font_bytes()), "b/mine.ttf".to_string())].into();
        let mut s = sheet("x", read(&e.bytes).unwrap(), &now[..2], &lib, &HashMap::new(), true);
        let at = |s: &Sheet, n: &str| s.rows.iter().position(|r| r.tag.name == n).unwrap();
        let (texto, grito, titulo) = (at(&s, "TEXTO"), at(&s, "GRITO"), at(&s, "TITULO"));
        assert_eq!((&s.rows[texto].choice, &s.rows[titulo].choice), (&Choice::Keep, &Choice::New));
        assert_eq!(counts(&s), (1, 1, 0), "by SHA-256: no copy of the one it has");
        // keep: as it was; a new one joins; replace: the look and the file the library has
        let (got, _) = s.apply(&now[..2], &HashMap::new());
        assert_eq!(got[0], now[0]);
        assert!(got.iter().any(|t| t.name == "TITULO" && t.font == "b/mine.ttf"));
        s.rows[texto].choice = Choice::Replace;
        let (got, rep) = s.apply(&now[..2], &HashMap::new());
        assert_eq!((got[0].color.as_str(), got[0].font.as_str()), ("#000000", "b/mine.ttf"));
        assert_eq!(rep.len(), 1);
        // another name: checked against the work and the sheet
        s.rows[grito].choice = Choice::Other("TEXTO".into());
        assert_eq!(s.problem(&now[..2], grito), Some("Ya hay una etiqueta con ese nombre"));
        s.rows[grito].choice = Choice::Other("TITULO".into());
        assert!(!s.ready(&now[..2]), "the sheet brings one by that name");
        s.rows[grito].choice = Choice::Other("GRITO DOS".into());
        assert!(s.ready(&now[..2]));
        // not an owner: the font doesn't go, it says so, the tag stays with what it had
        let s2 = sheet("x", read(&e.bytes).unwrap(), &now[..2], &lib, &HashMap::new(), false);
        assert_eq!(counts(&s2), (0, 1, 1));
        assert!(s2.to_upload().is_empty());
        let otro = s2.rows.iter().find(|r| r.tag.name == "OTRO GRITO").unwrap();
        assert!(s2.font_said(otro).0.contains("solo los operadores"));
        let (got, _) = s2.apply(&now[..2], &HashMap::new());
        assert_eq!(got.iter().find(|t| t.name == "OTRO GRITO").unwrap().font, "", "the font of TEXTO, said in its row");
        // another work: the same sheet, its fonts where they are
        let s3 = sheet_of_work("Otra", &tags(), &now[..1]);
        assert_eq!(s3.apply(&now[..1], &HashMap::new()).0.iter().find(|t| t.name == "GRITO").unwrap().font, "a/Semi.ttf");
    }
}
