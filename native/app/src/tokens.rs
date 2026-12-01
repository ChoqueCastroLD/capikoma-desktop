//! The person's API tokens for outside agents: the list, and the sheet that makes or edits one (Configuración, API para
//! agentes, and the Agente tab). The permissions' words come from the server, which enforces them. No drawing here. A
//! token's secret lives only in the sheet that shows it once, never in a list, a log or telemetry.

use std::collections::BTreeSet;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::state::Load;

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct Perm {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub says: String,
    /// Leer: always on.
    #[serde(default)]
    pub always: bool,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct Preset {
    pub id: String,
    pub name: String,
    pub perms: Vec<String>,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct Token {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub projects: Vec<String>,
    #[serde(default)]
    pub new_works: bool,
    #[serde(default)]
    pub perms: Vec<String>,
    #[serde(default)]
    pub by: String,
    #[serde(default)]
    pub created: u64,
    #[serde(default)]
    pub used: u64,
    #[serde(default)]
    pub calls: u64,
    #[serde(default)]
    pub expires: u64,
    /// What it may do, in the server's words ("Letrista, 1 obra").
    #[serde(default)]
    pub scope: String,
    /// The works it opens only because its person made them after it.
    #[serde(default)]
    pub made: Vec<String>,
}

impl Token {
    pub fn all_works(&self) -> bool {
        self.projects.iter().any(|p| p == "*")
    }

    /// Whether it opens `work` by what it says (a work its person lost is the server's to refuse).
    pub fn opens(&self, work: &str) -> bool {
        self.all_works() || self.projects.iter().any(|p| p == work) || self.made.iter().any(|p| p == work)
    }
}

/// Every token of the person (an owner: everyone's) and the words for the sheet.
#[derive(Debug, Default)]
pub struct Tokens {
    pub list: Load<Vec<Token>>,
    pub perms: Vec<Perm>,
    pub presets: Vec<Preset>,
    /// When the list was last asked for (it says last used and how many calls: it moves while an agent works).
    pub asked: Option<web_time::Instant>,
}

impl Tokens {
    /// The server's answer to `api/agent-tokens`.
    pub fn answer(&mut self, r: Result<Value, String>) {
        match r {
            Ok(v) => {
                self.perms = serde_json::from_value(v["perms"].clone()).unwrap_or_default();
                self.presets = serde_json::from_value(v["presets"].clone()).unwrap_or_default();
                self.list = Load::Ready(serde_json::from_value(v["tokens"].clone()).unwrap_or_default());
            }
            // (a refresh that failed doesn't take the list away)
            Err(e) if self.list.ready().is_none() => self.list = Load::Failed(e),
            Err(_) => {}
        }
    }

    pub fn opening(&self, work: &str) -> usize {
        self.list.ready().map_or(0, |l| l.iter().filter(|t| t.opens(work)).count())
    }

    /// The names of some permissions' ids.
    pub fn names(&self, ids: &[String]) -> Vec<String> {
        ids.iter().map(|i| self.perms.iter().find(|p| p.id == *i).map_or_else(|| i.clone(), |p| p.name.clone())).collect()
    }
}

/// Which way the works go in the sheet.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Works {
    #[default]
    Chosen,
    All,
}

/// Nuevo token, or Editar: what the person is choosing; and, once made, its secret, shown once.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Sheet {
    /// The token being edited; None: a new one.
    pub editing: Option<String>,
    pub name: String,
    pub works: Works,
    pub picked: BTreeSet<String>,
    pub new_works: bool,
    pub search: String,
    pub perms: BTreeSet<String>,
    /// Days it lasts (0: never), for a new one.
    pub days: u64,
    /// When it ends, for one being edited (0: never).
    pub expires: u64,
    pub err: String,
    pub busy: bool,
    /// The secret just made. Only here, and gone with the sheet.
    pub made: Option<String>,
    pub copied: bool,
}

/// The default preset's permissions (Letrista): the catalog's first.
fn default_perms(t: &Tokens) -> BTreeSet<String> {
    t.presets.first().map(|p| p.perms.iter().cloned().collect()).unwrap_or_else(|| ["read".to_string()].into())
}

impl Sheet {
    /// A new token, with these works ticked.
    pub fn new(t: &Tokens, works: &[String]) -> Sheet {
        Sheet { picked: works.iter().cloned().collect(), perms: default_perms(t), ..Sheet::default() }
    }

    /// The same token's name, works and permissions, to change.
    pub fn edit(t: &Token) -> Sheet {
        Sheet {
            editing: Some(t.id.clone()),
            name: t.name.clone(),
            works: if t.all_works() { Works::All } else { Works::Chosen },
            picked: t.projects.iter().filter(|p| *p != "*").cloned().collect(),
            new_works: t.new_works,
            perms: t.perms.iter().cloned().collect(),
            expires: t.expires,
            ..Sheet::default()
        }
    }

    /// The preset these permissions are.
    pub fn preset<'a>(&self, t: &'a Tokens) -> Option<&'a Preset> {
        // (Todo means what the server offers: Gastar créditos isn't one with its paid AI off)
        t.presets.iter().find(|p| {
            let want: BTreeSet<&String> = p.perms.iter().filter(|i| t.perms.iter().any(|x| x.id == **i)).collect();
            want == self.perms.iter().filter(|i| t.perms.iter().any(|x| x.id == **i)).collect()
        })
    }

    pub fn use_preset(&mut self, p: &Preset) {
        self.perms = p.perms.iter().cloned().collect();
    }

    /// What goes to the server, or what's missing, in the person's words.
    pub fn body(&self) -> Result<Value, String> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err("Ponle un nombre: su agente se ve con él en todas partes.".into());
        }
        let all = self.works == Works::All;
        if !all && self.picked.is_empty() && !self.new_works {
            return Err("Elige al menos una obra, todas o las obras nuevas.".into());
        }
        let projects: Vec<String> = if all { vec!["*".into()] } else { self.picked.iter().cloned().collect() };
        let perms: Vec<&String> = self.perms.iter().collect();
        let mut b = json!({"name": name, "projects": projects, "new_works": !all && self.new_works, "perms": perms});
        if self.editing.is_none() {
            b["days"] = json!(self.days);
        }
        Ok(b)
    }

    /// The telemetry of a token made: which preset and how many, no names.
    pub fn told(&self, t: &Tokens) -> crate::telemetry::Ev {
        let preset = match self.preset(t).map(|p| p.id.as_str()) {
            Some("letrista") => "letrista",
            Some("lectura") => "lectura",
            Some("todo") => "todo",
            _ => "otro",
        };
        crate::telemetry::Ev::new("agent_token")
            .s("preset", preset)
            .n("n", self.picked.len() as f64)
            .n("perms", self.perms.len() as f64)
            .n("days", self.days as f64)
            .b("all_works", self.works == Works::All)
            .b("new_works", self.works != Works::All && self.new_works)
    }
}

/// The works of a list that a search finds (by id or title, no matter the case or the accents' absence).
pub fn found<'a>(works: &'a [(String, String)], search: &str) -> Vec<&'a (String, String)> {
    let s = search.trim().to_lowercase();
    works.iter().filter(|(id, title)| s.is_empty() || id.to_lowercase().contains(&s) || title.to_lowercase().contains(&s)).collect()
}

/// A token's works in words.
pub fn works_es(t: &Token, title: impl Fn(&str) -> String) -> String {
    if t.all_works() {
        return "Todas las obras".into();
    }
    let names: Vec<String> = t.projects.iter().map(|p| title(p)).collect();
    let mut line = match names.as_slice() {
        [] => String::new(),
        [a] => a.clone(),
        [a, b] => format!("{a}, {b}"),
        many => format!("{} obras", many.len()),
    };
    if t.new_works {
        line = match (line.is_empty(), t.made.len()) {
            (true, _) => "Las obras nuevas".into(),
            (false, 0) => format!("{line} y las obras nuevas"),
            (false, n) => format!("{line} y {} nuevas", n),
        };
    }
    line
}

/// What it may do, in words: its preset's name, or its permissions'.
pub fn perms_es(t: &Tokens, tok: &Token) -> String {
    let set: BTreeSet<&String> = tok.perms.iter().filter(|i| t.perms.iter().any(|x| x.id == **i)).collect();
    if let Some(p) = t.presets.iter().find(|p| set == p.perms.iter().filter(|i| t.perms.iter().any(|x| x.id == **i)).collect()) {
        return p.name.clone();
    }
    t.perms.iter().filter(|p| tok.perms.contains(&p.id)).map(|p| p.name.clone()).collect::<Vec<_>>().join(", ")
}

/// When it ends, in words.
pub fn ends_es(expires: u64, now: u64) -> Option<String> {
    (expires > 0).then(|| {
        if now >= expires {
            return "Caducó".to_string();
        }
        match (expires - now).div_ceil(24 * 3_600_000) {
            1 => "Caduca en 1 día".to_string(),
            d => format!("Caduca en {d} días"),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tokens() -> Tokens {
        let mut t = Tokens::default();
        t.answer(Ok(json!({
            "perms": [{"id": "read", "name": "Leer", "says": "Ver", "always": true}, {"id": "texts", "name": "Escribir textos y guion"}, {"id": "clean", "name": "Limpiar"}, {"id": "comment", "name": "Comentar"}, {"id": "delete", "name": "Borrar"}],
            "presets": [{"id": "letrista", "name": "Letrista", "perms": ["read", "texts", "clean", "comment"]}, {"id": "lectura", "name": "Solo lectura", "perms": ["read"]}, {"id": "todo", "name": "Todo", "perms": ["read", "texts", "clean", "comment", "spend", "delete"]}],
            "tokens": [{"id": "a", "name": "Uno", "projects": ["sbr"], "perms": ["read"]}, {"id": "b", "name": "Dos", "projects": ["*"], "perms": ["read"]}, {"id": "c", "name": "Tres", "projects": ["dn"], "new_works": true, "made": ["nueva"]}],
        })));
        t
    }

    #[test]
    fn the_list_says_which_tokens_open_a_work() {
        let t = tokens();
        assert_eq!((t.opening("sbr"), t.opening("otra"), t.opening("nueva")), (2, 1, 2));
        assert_eq!(t.names(&["delete".into(), "x".into()]), ["Borrar", "x"]);
        let mut gone = tokens();
        gone.answer(Err("sin red".into()));
        assert_eq!(gone.list.ready().unwrap().len(), 3, "a refresh that failed leaves the list");
        let mut none = Tokens::default();
        none.answer(Err("sin red".into()));
        assert!(matches!(none.list, Load::Failed(_)));
    }

    #[test]
    fn a_new_token_starts_as_letrista_with_its_work_ticked_and_presets_fill_it() {
        let t = tokens();
        let mut s = Sheet::new(&t, &["sbr".to_string()]);
        assert_eq!(s.preset(&t).unwrap().id, "letrista");
        assert!(!s.perms.contains("spend") && !s.perms.contains("delete"), "off by default");
        assert!(s.picked.contains("sbr") && s.days == 0);
        assert!(s.body().unwrap_err().contains("nombre"));
        s.name = "  Claude en mi PC ".into();
        let b = s.body().unwrap();
        assert_eq!((&b["name"], &b["projects"], &b["new_works"], &b["days"]), (&json!("Claude en mi PC"), &json!(["sbr"]), &json!(false), &json!(0)));
        s.picked.clear();
        assert!(s.body().unwrap_err().contains("obra"));
        s.new_works = true;
        assert_eq!(s.body().unwrap()["projects"], json!([]), "only the new ones is a choice");
        s.works = Works::All;
        let b = s.body().unwrap();
        assert_eq!((&b["projects"], &b["new_works"]), (&json!(["*"]), &json!(false)), "Todas holds the new ones already");
        s.use_preset(&t.presets[1]);
        assert_eq!(s.preset(&t).unwrap().name, "Solo lectura");
        s.use_preset(&t.presets[2]);
        assert_eq!(s.preset(&t).unwrap().name, "Todo");
        s.perms.remove("comment");
        assert!(s.preset(&t).is_none(), "by hand, no preset lit");
    }

    #[test]
    fn editing_starts_from_the_token_and_sends_no_new_end() {
        let tok = Token {
            id: "a".into(),
            name: "Uno".into(),
            projects: vec!["sbr".into()],
            new_works: true,
            perms: vec!["read".into()],
            expires: 9,
            ..Token::default()
        };
        let s = Sheet::edit(&tok);
        assert_eq!((s.editing.as_deref(), s.works, s.new_works, s.expires), (Some("a"), Works::Chosen, true, 9));
        assert!(s.body().unwrap().get("days").is_none());
        assert_eq!(Sheet::edit(&Token { projects: vec!["*".into()], ..tok }).works, Works::All);
    }

    #[test]
    fn the_search_finds_by_title_or_id() {
        let w = vec![("sbr".to_string(), "Steel Ball Run".to_string()), ("dn".to_string(), "Death Note".to_string())];
        assert_eq!(found(&w, " steel ").len(), 1);
        assert_eq!(found(&w, "dn")[0].1, "Death Note");
        assert_eq!(found(&w, "").len(), 2);
        assert!(found(&w, "zzz").is_empty());
    }

    #[test]
    fn its_works_and_end_in_words() {
        let t = |p: &[&str], n: bool, m: &[&str]| Token {
            projects: p.iter().map(|s| s.to_string()).collect(),
            new_works: n,
            made: m.iter().map(|s| s.to_string()).collect(),
            ..Token::default()
        };
        let up = |s: &str| s.to_uppercase();
        assert_eq!(works_es(&t(&["*"], false, &[]), up), "Todas las obras");
        assert_eq!(works_es(&t(&["a"], false, &[]), up), "A");
        assert_eq!(works_es(&t(&["a", "b", "c"], false, &[]), up), "3 obras");
        assert_eq!(works_es(&t(&["a"], true, &[]), up), "A y las obras nuevas");
        assert_eq!(works_es(&t(&["a"], true, &["n"]), up), "A y 1 nuevas");
        assert_eq!(works_es(&t(&[], true, &[]), up), "Las obras nuevas");
        assert_eq!(ends_es(0, 5), None);
        assert_eq!(ends_es(5, 9).as_deref(), Some("Caducó"));
        assert_eq!(ends_es(24 * 3_600_000 + 1, 1).as_deref(), Some("Caduca en 1 día"));
    }
}
