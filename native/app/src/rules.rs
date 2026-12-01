//! Configuración, Reglas: the work's rules.yaml as a form (Obra, Traducción, Estilo, Glosario) and its file (Avanzado).
//! The server reads and writes the YAML (`GET`/`PUT api/project/rules`): the form holds the values it has a control
//! for and sends only what changed, each with what it was when the person started, so the server writes those in the
//! file where they were (every other key and comment stays) and refuses what someone else changed meanwhile.

use serde_json::{Value, json};
use std::collections::BTreeMap;

/// The languages a work is translated into (the pipeline's), with their names.
pub const LANGS: &[(&str, &str)] = &[("es", "Español"), ("en", "Inglés"), ("pt", "Portugués")];

/// The original's languages offered, by name.
pub const ORIGINALS: &[(&str, &str)] =
    &[("ja", "Japonés"), ("ko", "Coreano"), ("zh", "Chino"), ("en", "Inglés"), ("es", "Español"), ("pt", "Portugués"), ("fr", "Francés")];

pub fn lang_name(code: &str) -> String {
    LANGS.iter().chain(ORIGINALS).find(|(c, _)| *c == code).map(|(_, n)| n.to_string()).unwrap_or_else(|| code.to_uppercase())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
    #[default]
    Obra,
    Traduccion,
    Estilo,
    Glosario,
    Archivo,
}

impl Tab {
    pub const ALL: [Tab; 5] = [Tab::Obra, Tab::Traduccion, Tab::Estilo, Tab::Glosario, Tab::Archivo];

    pub fn label(self) -> &'static str {
        match self {
            Tab::Obra => "Obra",
            Tab::Traduccion => "Traducción",
            Tab::Estilo => "Estilo",
            Tab::Glosario => "Glosario",
            Tab::Archivo => "Avanzado: el archivo",
        }
    }

    /// The tab a field's path is on.
    pub fn of(path: &str) -> Tab {
        match path.split('.').next().unwrap_or("") {
            "obra" => Tab::Obra,
            "traduccion" => Tab::Traduccion,
            "estilo" => Tab::Estilo,
            "glosario" => Tab::Glosario,
            _ => Tab::Archivo,
        }
    }
}

/// A glossary row: its original, its translation in each of the work's languages (empty: the base one's), its context,
/// and what else the rules said of it, kept as it was.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Term {
    pub original: String,
    pub tr: BTreeMap<String, String>,
    pub contexto: String,
    /// The translation was one text for every language.
    pub one: bool,
    /// The row's other keys and the translation's other languages, as they were.
    pub rest: serde_json::Map<String, Value>,
    pub tr_rest: serde_json::Map<String, Value>,
}

impl Term {
    pub fn new() -> Term {
        Term { one: true, ..Term::default() }
    }

    fn of(v: &Value, base: &str) -> Term {
        let s = |v: &Value| match v {
            Value::String(x) => x.clone(),
            Value::Null => String::new(),
            o => o.to_string(),
        };
        let mut t = Term { original: s(&v["original"]), contexto: s(&v["contexto"]), ..Term::default() };
        match &v["traduccion"] {
            Value::Object(m) => {
                for (k, x) in m {
                    if LANGS.iter().any(|(c, _)| c == k) {
                        t.tr.insert(k.clone(), s(x));
                    } else {
                        t.tr_rest.insert(k.clone(), x.clone());
                    }
                }
            }
            x => {
                t.one = true;
                t.tr.insert(base.to_string(), s(x));
            }
        }
        if let Some(m) = v.as_object() {
            t.rest = m.iter().filter(|(k, _)| !matches!(k.as_str(), "original" | "traduccion" | "contexto")).map(|(k, v)| (k.clone(), v.clone())).collect();
        }
        t
    }

    /// The translation in `lang` as written (empty: none of its own).
    pub fn in_lang(&self, lang: &str) -> &str {
        self.tr.get(lang).map(String::as_str).unwrap_or("")
    }

    fn value(&self, base: &str) -> Value {
        let mut m = serde_json::Map::new();
        m.insert("original".into(), json!(self.original.trim()));
        let own: Vec<(&String, &String)> = self.tr.iter().filter(|(_, x)| !x.trim().is_empty()).collect();
        let only_base = own.iter().all(|(l, _)| l.as_str() == base) && self.tr_rest.is_empty();
        let tr = if self.one && only_base {
            json!(self.in_lang(base).trim())
        } else {
            // (the work's languages first, as the person reads them)
            let mut t = serde_json::Map::new();
            for (c, _) in LANGS {
                if let Some(x) = self.tr.get(*c).filter(|x| !x.trim().is_empty()) {
                    t.insert(c.to_string(), json!(x.trim()));
                }
            }
            t.extend(self.tr_rest.clone());
            Value::Object(t)
        };
        m.insert("traduccion".into(), tr);
        if !self.contexto.trim().is_empty() {
            m.insert("contexto".into(), json!(self.contexto.trim()));
        }
        m.extend(self.rest.clone());
        Value::Object(m)
    }

    /// The row holds `q` somewhere (a search).
    pub fn holds(&self, q: &str) -> bool {
        let q = q.to_lowercase();
        self.original.to_lowercase().contains(&q) || self.contexto.to_lowercase().contains(&q) || self.tr.values().any(|x| x.to_lowercase().contains(&q))
    }
}

/// Negrita: what `obra.negrita` says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bold {
    Auto,
    Yes,
    No,
}

/// What the form holds, as the person edits it.
#[derive(Debug, Clone, PartialEq)]
pub struct Form {
    pub titulo: String,
    pub original: String,
    pub idiomas: Vec<String>,
    pub base: String,
    pub bold: Bold,
    pub contorno: f32,
    pub contorno_color: [u8; 3],
    /// `rtl`, `ltr` or empty (by the original's language).
    pub sentido: String,
    /// `traducir` (cleaned and lettered again), `nota` (left as drawn, a small translation beside), `dejar` (left as
    /// drawn) or empty (by the rules' lines and the original's alphabet).
    pub sfx: String,
    /// A language's own way with the sound effects, over the work's (`obra.sfx_idiomas`).
    pub sfx_langs: BTreeMap<String, String>,
    pub traduccion: Vec<String>,
    pub estilo: BTreeMap<String, Vec<String>>,
    pub glosario: Vec<Term>,
}

fn text_of(v: &Value) -> String {
    match v {
        Value::String(x) => x.clone(),
        Value::Null => String::new(),
        o => o.to_string(),
    }
}

fn lines_of(v: &Value) -> Vec<String> {
    match v {
        Value::Array(a) => a.iter().map(text_of).collect(),
        Value::Null => vec![],
        x => vec![text_of(x)],
    }
}

fn hex_rgb(s: &str) -> Option<[u8; 3]> {
    let h = s.strip_prefix('#')?;
    if h.len() != 6 {
        return None;
    }
    let p = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
    Some([p(0)?, p(2)?, p(4)?])
}

pub fn hex(c: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

impl Form {
    pub fn of(v: &Value) -> Form {
        let o = &v["obra"];
        let idiomas: Vec<String> = match &o["idiomas"] {
            Value::Array(a) => a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect(),
            _ => vec![],
        };
        let base = o["idioma_base"].as_str().map(str::to_string).or_else(|| idiomas.first().cloned()).unwrap_or_else(|| "es".into());
        let bold = match &o["negrita"] {
            Value::Bool(true) => Bold::Yes,
            Value::String(s) if s.eq_ignore_ascii_case("auto") => Bold::Auto,
            _ => Bold::No,
        };
        let sfx = match &o["sfx"] {
            Value::Bool(true) => "traducir".into(),
            Value::Bool(false) => "dejar".into(),
            Value::String(s) => s.clone(),
            _ => String::new(),
        };
        let sfx_langs: BTreeMap<String, String> = o["sfx_idiomas"]
            .as_object()
            .map(|m| m.iter().filter_map(|(l, x)| x.as_str().filter(|x| !x.is_empty()).map(|x| (l.clone(), x.to_string()))).collect())
            .unwrap_or_default();
        let mut estilo = BTreeMap::new();
        if let Some(e) = v["estilo"].as_object() {
            for (l, x) in e {
                estilo.insert(l.clone(), lines_of(x));
            }
        }
        Form {
            titulo: text_of(&o["titulo"]),
            original: text_of(&o["idioma_original"]),
            idiomas,
            base: base.clone(),
            bold,
            contorno: o["contorno"].as_f64().unwrap_or(0.0) as f32,
            contorno_color: o["contorno_color"].as_str().and_then(hex_rgb).unwrap_or([255, 255, 255]),
            sentido: o["sentido"].as_str().unwrap_or("").to_string(),
            sfx,
            sfx_langs,
            traduccion: lines_of(&v["traduccion"]),
            estilo,
            glosario: v["glosario"].as_array().into_iter().flatten().map(|g| Term::of(g, &base)).collect(),
        }
    }

    /// The languages Estilo shows: the work's, then any other the rules have a style for.
    pub fn style_langs(&self) -> Vec<String> {
        let mut out: Vec<String> = LANGS.iter().map(|(c, _)| c.to_string()).filter(|c| self.idiomas.contains(c)).collect();
        let more: Vec<String> = self.estilo.keys().filter(|l| !out.contains(l)).cloned().collect();
        out.extend(more);
        out
    }

    /// The glossary's translation columns: the base language first, then the work's others.
    pub fn term_langs(&self) -> Vec<String> {
        let mut out = vec![self.base.clone()];
        out.extend(LANGS.iter().map(|(c, _)| c.to_string()).filter(|c| self.idiomas.contains(c) && *c != self.base));
        out
    }

    /// Each value the form holds, by path, as the rules would say it.
    fn values(&self) -> Vec<(String, Value)> {
        let s = |x: &str| if x.trim().is_empty() { Value::Null } else { json!(x.trim()) };
        let list = |l: &[String]| -> Value {
            let kept: Vec<&str> = l.iter().map(|x| x.trim()).filter(|x| !x.is_empty()).collect();
            if kept.is_empty() { Value::Null } else { json!(kept) }
        };
        let w = (self.contorno * 10.0).round() / 10.0;
        let mut out = vec![
            ("obra.titulo".into(), s(&self.titulo)),
            ("obra.idioma_original".into(), s(&self.original)),
            ("obra.idiomas".into(), json!(LANGS.iter().map(|(c, _)| *c).filter(|c| self.idiomas.iter().any(|x| x == c)).collect::<Vec<_>>())),
            ("obra.idioma_base".into(), s(&self.base)),
            (
                "obra.negrita".into(),
                match self.bold {
                    Bold::Auto => json!("auto"),
                    Bold::Yes => json!(true),
                    Bold::No => json!(false),
                },
            ),
            ("obra.contorno".into(), if w.fract() == 0.0 { json!(w as i64) } else { json!(w) }),
            ("obra.contorno_color".into(), if self.contorno_color == [255, 255, 255] { Value::Null } else { json!(hex(self.contorno_color)) }),
            ("obra.sentido".into(), s(&self.sentido)),
            ("obra.sfx".into(), s(&self.sfx)),
            ("obra.sfx_idiomas".into(), if self.sfx_langs.is_empty() { Value::Null } else { json!(self.sfx_langs) }),
            ("traduccion".into(), list(&self.traduccion)),
        ];
        for (l, x) in &self.estilo {
            out.push((format!("estilo.{l}"), list(x)));
        }
        let rows: Vec<Value> = self
            .glosario
            .iter()
            .filter(|t| !(t.original.trim().is_empty() && t.tr.values().all(|x| x.trim().is_empty()) && t.contexto.trim().is_empty()))
            .map(|t| t.value(&self.base))
            .collect();
        out.push(("glosario".into(), json!(rows)));
        out
    }

    /// One part of the form taken from `other` (theirs, after a conflict).
    pub fn take(&mut self, path: &str, other: &Form) {
        match path {
            "obra.titulo" => self.titulo = other.titulo.clone(),
            "obra.idioma_original" => self.original = other.original.clone(),
            "obra.idiomas" => self.idiomas = other.idiomas.clone(),
            "obra.idioma_base" => self.base = other.base.clone(),
            "obra.negrita" => self.bold = other.bold,
            "obra.contorno" => self.contorno = other.contorno,
            "obra.contorno_color" => self.contorno_color = other.contorno_color,
            "obra.sentido" => self.sentido = other.sentido.clone(),
            "obra.sfx" => self.sfx = other.sfx.clone(),
            "obra.sfx_idiomas" => self.sfx_langs = other.sfx_langs.clone(),
            "traduccion" => self.traduccion = other.traduccion.clone(),
            "glosario" => self.glosario = other.glosario.clone(),
            p => {
                if let Some(l) = p.strip_prefix("estilo.") {
                    match other.estilo.get(l) {
                        Some(x) => self.estilo.insert(l.to_string(), x.clone()),
                        None => self.estilo.remove(l),
                    };
                }
            }
        }
    }
}

/// What a value's path is called on screen.
pub fn path_name(path: &str) -> String {
    match path {
        "obra.titulo" => "el título".into(),
        "obra.idioma_original" => "el idioma original".into(),
        "obra.idiomas" => "los idiomas".into(),
        "obra.idioma_base" => "el idioma base".into(),
        "obra.negrita" => "la negrita".into(),
        "obra.contorno" => "el contorno".into(),
        "obra.contorno_color" => "el color del contorno".into(),
        "obra.sentido" => "el sentido de lectura".into(),
        "obra.sfx" => "las onomatopeyas".into(),
        "obra.sfx_idiomas" => "las onomatopeyas por idioma".into(),
        "traduccion" => "las reglas de traducción".into(),
        "glosario" => "el glosario".into(),
        "archivo" => "el archivo".into(),
        p => p.strip_prefix("estilo.").map(|l| format!("el estilo en {}", lang_name(l).to_lowercase())).unwrap_or_else(|| p.to_string()),
    }
}

fn at<'a>(v: &'a Value, path: &str) -> &'a Value {
    path.split('.').fold(v, |v, k| &v[k])
}

fn set_at(v: &mut Value, path: &str, now: Value) {
    let (head, last) = path.rsplit_once('.').map_or(("", path), |(h, l)| (h, l));
    let mut cur = v;
    for k in head.split('.').filter(|k| !k.is_empty()) {
        if !cur[k].is_object() {
            cur[k] = json!({});
        }
        cur = &mut cur[k];
    }
    if let Some(o) = cur.as_object_mut() {
        if now.is_null() {
            o.remove(last);
        } else {
            o.insert(last.to_string(), now);
        }
    }
}

/// Reglas for one work: what the server has, what the person edits, and what the last save was refused for.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Rules {
    /// The file as the server has it.
    pub text: String,
    /// Its values (Null: the file isn't YAML the form can show; `broken` says why).
    pub values: Value,
    pub broken: Option<String>,
    /// The form as the values give it, and as it's being edited.
    pub saved: Option<Form>,
    pub form: Option<Form>,
    /// The file as it's being edited (Avanzado).
    pub file: String,
    pub tab: Tab,
    /// The fields refused at the last save, with why.
    pub problems: BTreeMap<String, String>,
    /// What someone else saved meanwhile: (path, their value).
    pub conflicts: Vec<(String, Value)>,
    pub search: String,
    /// What Descartar took away, for Recuperar until the next edit: (the form, the file).
    pub discarded: Option<(Option<Form>, String)>,
    /// The glossary row whose original takes the keyboard next (a row just added).
    pub focus: Option<usize>,
}

impl Rules {
    /// From `GET api/project/rules` or a save's answer.
    pub fn of(v: &Value) -> Rules {
        let text = v["text"].as_str().unwrap_or("").to_string();
        let values = v["rules"].clone();
        let broken = if values.is_object() { None } else { Some(v["error"].as_str().unwrap_or("no es un mapa").to_string()) };
        let form = values.is_object().then(|| Form::of(&values));
        Rules { file: text.clone(), text, values, broken, saved: form.clone(), form, ..Rules::default() }
    }

    /// A new answer, kept on the tab the person is on.
    pub fn renewed(&self, v: &Value) -> Rules {
        let mut r = Rules::of(v);
        r.tab = if r.broken.is_some() { Tab::Archivo } else { self.tab };
        r.search = self.search.clone();
        r
    }

    pub fn form_changed(&self) -> bool {
        self.form != self.saved
    }

    pub fn file_changed(&self) -> bool {
        self.file != self.text
    }

    pub fn changed(&self) -> bool {
        self.form_changed() || self.file_changed()
    }

    /// The form's changes: each value that differs from the saved form's, with what the rules said.
    pub fn changes(&self) -> Vec<Value> {
        let (Some(f), Some(s)) = (&self.form, &self.saved) else { return vec![] };
        let before: BTreeMap<String, Value> = s.values().into_iter().collect();
        let mut out: Vec<Value> = f
            .values()
            .into_iter()
            .filter(|(p, v)| before.get(p).unwrap_or(&Value::Null) != v)
            .map(|(p, v)| json!({"path": p, "was": at(&self.values, &p), "now": v}))
            .collect();
        // (a language whose style was emptied)
        for p in before.keys().filter(|p| p.starts_with("estilo.") && !f.estilo.contains_key(&p["estilo.".len()..])) {
            out.push(json!({"path": p, "was": at(&self.values, p), "now": Value::Null}));
        }
        out
    }

    /// The body of a save: the file's text when it was edited, else the form's changes.
    pub fn save_body(&self) -> Value {
        if self.file_changed() { json!({"text": self.file, "was": self.text}) } else { json!({"changes": self.changes()}) }
    }

    /// A refused save's answer: its problems by field and what someone else saved. -> what to say.
    pub fn refused(&mut self, v: &Value) -> String {
        self.problems = v["problems"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|p| (p["field"].as_str().unwrap_or("").to_string(), p["error"].as_str().unwrap_or("").to_string()))
            .collect();
        self.conflicts = v["conflicts"].as_array().into_iter().flatten().map(|c| (c["path"].as_str().unwrap_or("").to_string(), c["now"].clone())).collect();
        if let Some((p, _)) = self.conflicts.first() {
            return format!("Otra persona cambió {} mientras lo editabas. Elige qué queda.", path_name(p));
        }
        match self.problems.iter().next() {
            Some((f, _)) if self.problems.len() == 1 => {
                self.tab = Tab::of(f);
                format!("No se guardó: revisa {}.", self.field_name(f))
            }
            Some((f, _)) => {
                self.tab = Tab::of(f);
                format!("No se guardó: hay {} valores por corregir.", self.problems.len())
            }
            None => "No se guardó.".into(),
        }
    }

    /// A field's name for a person: a glossary cell by its row.
    pub fn field_name(&self, field: &str) -> String {
        let p: Vec<&str> = field.split('.').collect();
        match p.as_slice() {
            ["glosario", i, col] => {
                format!("la fila {} del glosario ({})", i.parse::<usize>().unwrap_or(0) + 1, if *col == "original" { "original" } else { "traducción" })
            }
            ["traduccion", i] => format!("la regla {} de traducción", i.parse::<usize>().unwrap_or(0) + 1),
            ["estilo", l, i] => format!("la regla {} del estilo en {}", i.parse::<usize>().unwrap_or(0) + 1, lang_name(l).to_lowercase()),
            _ => path_name(field),
        }
    }

    /// A field's error, if the last save refused it.
    pub fn problem(&self, field: &str) -> &str {
        self.problems.get(field).map(String::as_str).unwrap_or("")
    }

    /// The glossary row whose cells a refused field names, by its place in what was sent: the rows sent are the ones
    /// not left empty, in order.
    pub fn term_problem(&self, row: usize, col: &str) -> &str {
        let Some(f) = &self.form else { return "" };
        let sent = f
            .glosario
            .iter()
            .take(row)
            .filter(|t| !(t.original.trim().is_empty() && t.tr.values().all(|x| x.trim().is_empty()) && t.contexto.trim().is_empty()))
            .count();
        self.problem(&format!("glosario.{sent}.{col}"))
    }

    /// Conflicts: keep what they saved for those values.
    pub fn take_theirs(&mut self) {
        let conflicts = std::mem::take(&mut self.conflicts);
        for (p, v) in &conflicts {
            if p == "archivo" {
                self.text = v.as_str().unwrap_or("").to_string();
                self.file = self.text.clone();
                continue;
            }
            set_at(&mut self.values, p, v.clone());
        }
        let theirs = Form::of(&self.values);
        if let (Some(f), Some(s)) = (&mut self.form, &mut self.saved) {
            for (p, _) in &conflicts {
                f.take(p, &theirs);
                s.take(p, &theirs);
            }
        }
    }

    /// Conflicts: what's on screen is saved over theirs (the next save says their values as what was).
    pub fn keep_mine(&mut self) {
        for (p, v) in std::mem::take(&mut self.conflicts) {
            if p == "archivo" {
                self.text = v.as_str().unwrap_or("").to_string();
                continue;
            }
            set_at(&mut self.values, &p, v);
            // (the saved form says theirs: the person's value differs and is sent)
            let theirs = Form::of(&self.values);
            if let Some(s) = &mut self.saved {
                s.take(&p, &theirs);
            }
        }
    }

    /// Descartar: back to what the server has.
    pub fn discard(&mut self) {
        self.discarded = Some((self.form.clone(), self.file.clone()));
        self.form = self.saved.clone();
        self.file = self.text.clone();
        self.problems.clear();
        self.conflicts.clear();
    }

    /// Recuperar: what Descartar took away, back.
    pub fn undiscard(&mut self) {
        if let Some((form, file)) = self.discarded.take() {
            self.form = form;
            self.file = file;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer() -> Value {
        json!({"text": "obra: {titulo: X}\n", "rules": {
            "obra": {"titulo": "X", "idioma_original": "ja", "idiomas": ["es", "en"], "idioma_base": "es", "negrita": "auto", "contorno": 4, "escala": 2},
            "traduccion": ["Una", "Dos"],
            "estilo": {"es": ["risa: JA JA"]},
            "glosario": [
                {"original": "GYRO", "traduccion": "GYRO", "contexto": "nombre"},
                {"original": "RACE", "traduccion": {"es": "CARRERA", "en": "RACE", "fr": "COURSE"}, "nota": "de una persona"}
            ],
            "voces": [{"personaje": "A", "como_habla": "b"}]
        }})
    }

    #[test]
    fn nothing_touched_sends_nothing() {
        let r = Rules::of(&answer());
        assert!(!r.changed());
        assert_eq!(r.changes(), Vec::<Value>::new());
        assert_eq!(r.form.as_ref().unwrap().term_langs(), ["es", "en"]);
    }

    #[test]
    fn each_change_says_what_it_was() {
        let mut r = Rules::of(&answer());
        let f = r.form.as_mut().unwrap();
        f.titulo = "Nueva".into();
        f.bold = Bold::Yes;
        f.traduccion.swap(0, 1);
        f.traduccion.push("  ".into());
        f.glosario[1].tr.insert("en".into(), "THE RACE".into());
        let mut t = Term::new();
        t.original = "JOHNNY".into();
        t.tr.insert("es".into(), "JOHNNY".into());
        f.glosario.push(t);
        f.glosario.push(Term::new());
        f.estilo.remove("es");
        let c = r.changes();
        let paths: Vec<&str> = c.iter().map(|c| c["path"].as_str().unwrap()).collect();
        assert_eq!(paths, ["obra.titulo", "obra.negrita", "traduccion", "glosario", "estilo.es"]);
        assert_eq!(c[0]["was"], "X");
        assert_eq!(c[2]["now"], json!(["Dos", "Una"]), "empty lines dropped");
        let g = &c[3]["now"];
        assert_eq!(g[0], json!({"original": "GYRO", "traduccion": "GYRO", "contexto": "nombre"}), "one text for every language stays one");
        assert_eq!(
            g[1],
            json!({"original": "RACE", "traduccion": {"es": "CARRERA", "en": "THE RACE", "fr": "COURSE"}, "nota": "de una persona"}),
            "what the form doesn't show stays"
        );
        assert_eq!(g[2], json!({"original": "JOHNNY", "traduccion": "JOHNNY"}));
        assert_eq!(g.as_array().unwrap().len(), 3, "an empty row isn't sent");
        assert_eq!(c[4]["now"], Value::Null);
    }

    #[test]
    fn a_term_in_one_text_gets_its_own_words_in_another_language() {
        let mut r = Rules::of(&answer());
        r.form.as_mut().unwrap().glosario[0].tr.insert("en".into(), "GYRO Z.".into());
        assert_eq!(r.changes()[0]["now"][0]["traduccion"], json!({"es": "GYRO", "en": "GYRO Z."}));
    }

    #[test]
    fn refused_fields_conflicts_and_their_ways_out() {
        let mut r = Rules::of(&answer());
        r.form.as_mut().unwrap().glosario.insert(0, Term::new());
        r.form.as_mut().unwrap().glosario[2].tr.insert("es".into(), String::new());
        let said = r.refused(&json!({"ok": false, "problems": [{"field": "glosario.1.traduccion", "error": "Falta la traducción."}]}));
        assert_eq!(said, "No se guardó: revisa la fila 2 del glosario (traducción).");
        assert_eq!(r.tab, Tab::Glosario);
        assert_eq!(r.term_problem(2, "traduccion"), "Falta la traducción.", "the empty row on top wasn't sent");
        // (someone renamed the work meanwhile)
        r.form.as_mut().unwrap().titulo = "Mía".into();
        let said = r.refused(&json!({"ok": false, "conflicts": [{"path": "obra.titulo", "now": "Suya"}]}));
        assert_eq!(said, "Otra persona cambió el título mientras lo editabas. Elige qué queda.");
        let mut mine = r.clone();
        mine.keep_mine();
        assert_eq!(mine.changes().iter().find(|c| c["path"] == "obra.titulo").unwrap()["was"], "Suya");
        r.take_theirs();
        assert_eq!(r.form.as_ref().unwrap().titulo, "Suya");
        assert!(!r.changes().iter().any(|c| c["path"] == "obra.titulo"));
        assert!(r.form_changed(), "the person's other edits stay");
    }

    #[test]
    fn the_file_edited_is_sent_whole_with_what_it_was() {
        let mut r = Rules::of(&answer());
        r.file.push_str("# nota\n");
        assert_eq!(r.save_body(), json!({"text": "obra: {titulo: X}\n# nota\n", "was": "obra: {titulo: X}\n"}));
        let broken = Rules::of(&json!({"text": "obra: [", "rules": null, "error": "line 1"}));
        assert_eq!(broken.broken.as_deref(), Some("line 1"));
        assert!(broken.form.is_none());
    }
}

/// How a language's sound effects are done.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SfxMode {
    /// Cleaned and lettered again in the language, as the raw's.
    Full,
    /// Left as drawn, a small translation beside.
    Note,
    /// Left as drawn.
    Keep,
}

/// Language `lang`'s way with sound effects by the work's rules (`obra.sfx_idiomas`, else `obra.sfx`): automatic and
/// unknown words are the full way.
pub fn sfx_mode(rules: &Value, lang: &str) -> SfxMode {
    // (the server's answer has the values under `rules`; the values themselves have `obra`)
    let o = if rules["rules"].is_object() { &rules["rules"]["obra"] } else { &rules["obra"] };
    let v = o["sfx_idiomas"][lang].as_str().filter(|x| !x.is_empty()).map(str::to_string).or_else(|| match &o["sfx"] {
        Value::Bool(false) => Some("dejar".into()),
        Value::String(x) => Some(x.clone()),
        _ => None,
    });
    match v.as_deref().map(str::to_lowercase).as_deref() {
        Some("nota") => SfxMode::Note,
        Some(x) if x.starts_with("dejar") || x.starts_with("keep") => SfxMode::Keep,
        _ => SfxMode::Full,
    }
}

#[cfg(test)]
mod sfx_tests {
    use super::*;

    #[test]
    fn a_language_has_its_own_way_with_the_sounds_over_the_work() {
        let r = json!({"obra": {"sfx": "traducir", "sfx_idiomas": {"en": "nota", "pt": "dejar"}}});
        assert_eq!(sfx_mode(&r, "es"), SfxMode::Full);
        assert_eq!(sfx_mode(&r, "en"), SfxMode::Note);
        assert_eq!(sfx_mode(&r, "pt"), SfxMode::Keep);
        assert_eq!(sfx_mode(&json!({"obra": {"sfx": false}}), "es"), SfxMode::Keep);
        assert_eq!(sfx_mode(&json!({}), "es"), SfxMode::Full);
        assert_eq!(sfx_mode(&json!({"text": "", "rules": {"obra": {"sfx": "nota"}}}), "es"), SfxMode::Note, "as the server answers");
        let f = Form::of(&r);
        assert_eq!(f.sfx_langs.get("en").map(String::as_str), Some("nota"));
        assert!(f.values().iter().any(|(p, v)| p == "obra.sfx_idiomas" && v["pt"] == "dejar"));
    }
}
