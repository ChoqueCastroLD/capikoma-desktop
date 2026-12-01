//! Revisar el glosario, before Traducir con IA translates the pages: the translator reads the chapter first (the server's
//! brief, charged as soon as it returns), its terms come laid against the work's glossary, a row each (those it would
//! change, those it adds, those that stay), the person accepts, keeps, edits, removes or adds, and approves: the server
//! writes that table into the glossary by the rules form and translates with the same reading. Here the table and what
//! it sends; the window is ui/glossary.rs's.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Value, json};

use crate::translate::Sheet;

/// What a row is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// In the glossary; the translator proposes other words.
    Changed,
    /// Not in the glossary; the translator proposes it.
    New,
    /// In the glossary and nothing proposed for it.
    Same,
    /// Added here by the person.
    Added,
}

impl Kind {
    fn of(s: &str) -> Kind {
        match s {
            "changed" => Kind::Changed,
            "new" => Kind::New,
            _ => Kind::Same,
        }
    }

    /// Its marker's word.
    pub fn word(self) -> &'static str {
        match self {
            Kind::Changed => "Cambia",
            Kind::New => "Nuevo",
            Kind::Same => "Igual",
            Kind::Added => "Tuyo",
        }
    }
}

/// A term of the table.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// Its original as it will be written.
    pub original: String,
    /// Its original in the glossary (empty: not there).
    pub was: String,
    pub kind: Kind,
    /// The glossary's translation per language, and the translator's.
    pub current: BTreeMap<String, String>,
    pub proposed: BTreeMap<String, String>,
    /// What will be written, per language.
    pub chosen: BTreeMap<String, String>,
    /// Who or what it is, or why the translator wants it changed.
    pub context: String,
    /// The page it first shows on.
    pub page: Option<String>,
    pub removed: bool,
    /// The cells changed by hand: a language, or "" for the original.
    pub edited: BTreeSet<String>,
}

impl Row {
    fn of(v: &Value, langs: &[String]) -> Row {
        let map = |m: &Value| -> BTreeMap<String, String> { langs.iter().map(|l| (l.clone(), m[l.as_str()].as_str().unwrap_or("").to_string())).collect() };
        let kind = Kind::of(v["kind"].as_str().unwrap_or(""));
        let original = v["original"].as_str().unwrap_or("").to_string();
        let proposed = map(&v["proposed"]);
        Row {
            was: if kind == Kind::New { String::new() } else { original.clone() },
            original,
            kind,
            current: map(&v["current"]),
            chosen: proposed.clone(),
            proposed,
            context: v["context"].as_str().unwrap_or("").to_string(),
            page: v["page"].as_str().map(str::to_string),
            removed: false,
            edited: BTreeSet::new(),
        }
    }

    /// In the glossary now.
    pub fn had(&self) -> bool {
        matches!(self.kind, Kind::Changed | Kind::Same)
    }

    /// What it will do to the glossary.
    pub fn effect(&self) -> Effect {
        if self.removed {
            return if self.had() { Effect::Removes } else { Effect::Nothing };
        }
        if !self.had() {
            return if self.original.trim().is_empty() && self.chosen.values().all(|t| t.trim().is_empty()) { Effect::Nothing } else { Effect::Adds };
        }
        let moved = self.original.trim() != self.was.trim() || self.chosen.iter().any(|(l, t)| t.trim() != self.current.get(l).map(|c| c.trim()).unwrap_or(""));
        if moved { Effect::Changes } else { Effect::Nothing }
    }

    /// The proposal is what will be written.
    pub fn takes_proposal(&self) -> bool {
        !self.removed && self.chosen == self.proposed
    }

    /// The glossary's words are what will be written.
    pub fn keeps_current(&self) -> bool {
        !self.removed && self.had() && self.chosen == self.current
    }

    fn holds(&self, q: &str) -> bool {
        let q = q.trim().to_lowercase();
        q.is_empty()
            || self.original.to_lowercase().contains(&q)
            || self.context.to_lowercase().contains(&q)
            || self.current.values().chain(self.proposed.values()).chain(self.chosen.values()).any(|t| t.to_lowercase().contains(&q))
    }
}

/// A row's effect on the glossary.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    Adds,
    Changes,
    Removes,
    Nothing,
}

/// Where the window stands.
#[derive(Clone, Debug, PartialEq)]
pub enum Phase {
    /// The translator reads the chapter.
    Reading,
    /// It couldn't: why, said plainly.
    Failed(String),
    Ready,
    /// Aprobar y traducir pressed: the server writes the glossary and starts the pages.
    Sending,
}

/// The window's state.
#[derive(Clone, Debug)]
pub struct Review {
    /// What Traducir asked; the approved run goes with it.
    pub sheet: Sheet,
    pub run: Option<u64>,
    pub phase: Phase,
    pub started: web_time::Instant,
    pub langs: Vec<String>,
    /// The language whose columns show (several: a switch).
    pub lang: String,
    pub rows: Vec<Row>,
    /// What reading the chapter cost the person.
    pub charge: f64,
    pub search: String,
    /// The unchanged terms unfolded.
    pub same_open: bool,
    /// The table before each change, the last last: Deshacer.
    pub undo: Vec<Vec<Row>>,
    /// The server's refusal, by row: (field, error).
    pub refused: BTreeMap<usize, (String, String)>,
    /// A row to give the keyboard to (one just added).
    pub focus: Option<usize>,
    /// Each page's state while the chapter is read (ui/progress.rs draws them).
    pub pages: BTreeMap<String, crate::translate::PState>,
}

const UNDO_MOST: usize = 40;

impl PartialEq for Review {
    fn eq(&self, o: &Review) -> bool {
        self.sheet == o.sheet
            && self.run == o.run
            && self.phase == o.phase
            && self.rows == o.rows
            && self.lang == o.lang
            && self.search == o.search
            && self.same_open == o.same_open
            && self.refused == o.refused
    }
}

impl Review {
    pub fn reading(sheet: Sheet) -> Review {
        Review {
            sheet,
            run: None,
            phase: Phase::Reading,
            started: web_time::Instant::now(),
            langs: vec![],
            lang: String::new(),
            rows: vec![],
            charge: 0.0,
            search: String::new(),
            same_open: false,
            undo: vec![],
            refused: BTreeMap::new(),
            focus: None,
            pages: BTreeMap::new(),
        }
    }

    /// The table from the server's proposal (`review` of a run's answer).
    pub fn fill(&mut self, review: &Value) {
        self.langs = review["langs"].as_array().into_iter().flatten().filter_map(|l| l.as_str().map(str::to_string)).collect();
        if self.langs.is_empty() {
            self.langs = vec!["es".into()];
        }
        self.lang = self.langs[0].clone();
        self.rows = review["rows"].as_array().into_iter().flatten().map(|r| Row::of(r, &self.langs)).collect();
        self.charge = review["charge"].as_f64().unwrap_or(0.0);
        self.phase = Phase::Ready;
        self.undo.clear();
        self.refused.clear();
    }

    /// A run's answer taken while it reads. -> it ended.
    pub fn take(&mut self, v: &Value) -> bool {
        if self.run.is_some_and(|r| v["run"].as_u64().is_some_and(|x| x != r)) {
            return false;
        }
        for row in v["pages"].as_array().into_iter().flatten() {
            if let Some(pg) = row["page"].as_str() {
                self.pages.insert(pg.to_string(), crate::translate::PState::of(row));
            }
        }
        let end = &v["end"];
        if end.is_null() {
            return false;
        }
        if !v["review"].is_null() {
            self.fill(&v["review"]);
        } else {
            self.charge = end["charge"].as_f64().unwrap_or(0.0);
            let e = end["error"].as_str().unwrap_or("");
            self.phase = Phase::Failed(if end["stopped"] == true {
                "La lectura se detuvo.".into()
            } else if e.contains("no page's items") {
                "No se pudieron leer los textos de ninguna página.".into()
            } else if e.contains("brief failed") {
                format!("El modelo no pudo leer el capítulo: {}.", crate::translate::why_es(e))
            } else if v["lost"] == true {
                "Se cortó: el servidor se reinició mientras leía el capítulo.".into()
            } else if !e.is_empty() {
                format!("La lectura se detuvo: {}.", crate::translate::why_es(e))
            } else {
                "No hay páginas que leer.".into()
            });
        }
        true
    }

    fn keep(&mut self) {
        self.undo.push(self.rows.clone());
        if self.undo.len() > UNDO_MOST {
            self.undo.remove(0);
        }
        self.refused.clear();
    }

    /// Deshacer: the table before the last change.
    pub fn undo(&mut self) -> bool {
        match self.undo.pop() {
            Some(rows) => {
                self.rows = rows;
                true
            }
            None => false,
        }
    }

    pub fn accept(&mut self, i: usize) {
        self.keep();
        let r = &mut self.rows[i];
        r.chosen = r.proposed.clone();
        r.removed = false;
        r.edited.clear();
        r.original = if r.had() { r.was.clone() } else { r.original.clone() };
    }

    /// Mantener la actual: the glossary's words.
    pub fn keep_current(&mut self, i: usize) {
        self.keep();
        let r = &mut self.rows[i];
        r.chosen = r.current.clone();
        r.original = r.was.clone();
        r.removed = false;
        r.edited.clear();
    }

    pub fn remove(&mut self, i: usize) {
        self.keep();
        self.rows[i].removed = true;
    }

    pub fn restore(&mut self, i: usize) {
        self.keep();
        self.rows[i].removed = false;
    }

    /// A cell about to be typed in: the table kept for Deshacer, once per cell visit.
    pub fn editing(&mut self) {
        self.keep();
    }

    /// A cell's words typed (`lang` "" the original).
    pub fn edit(&mut self, i: usize, lang: &str, text: String) {
        let r = &mut self.rows[i];
        if lang.is_empty() {
            r.original = text;
        } else {
            r.chosen.insert(lang.to_string(), text);
        }
        r.edited.insert(lang.to_string());
        self.refused.remove(&i);
    }

    /// Agregar término: a row at the end, its original to type.
    pub fn add(&mut self) -> usize {
        self.keep();
        let empty: BTreeMap<String, String> = self.langs.iter().map(|l| (l.clone(), String::new())).collect();
        self.rows.push(Row {
            original: String::new(),
            was: String::new(),
            kind: Kind::Added,
            current: empty.clone(),
            proposed: empty.clone(),
            chosen: empty,
            context: String::new(),
            page: None,
            removed: false,
            edited: BTreeSet::new(),
        });
        self.focus = Some(self.rows.len() - 1);
        self.rows.len() - 1
    }

    /// Aceptar todas las propuestas.
    pub fn accept_all(&mut self) {
        self.keep();
        for r in self.rows.iter_mut().filter(|r| matches!(r.kind, Kind::Changed | Kind::New)) {
            r.chosen = r.proposed.clone();
            r.removed = false;
            r.edited.clear();
            if r.had() {
                r.original = r.was.clone();
            }
        }
    }

    /// Mantener el glosario actual: nothing it proposes goes in.
    pub fn keep_all(&mut self) {
        self.keep();
        for r in self.rows.iter_mut() {
            match r.kind {
                Kind::Changed | Kind::Same => {
                    r.chosen = r.current.clone();
                    r.original = r.was.clone();
                    r.removed = false;
                    r.edited.clear();
                }
                Kind::New => r.removed = true,
                Kind::Added => {}
            }
        }
    }

    /// The rows of each part of the table, those the search holds: (changed, new, same, added).
    pub fn parts(&self) -> [Vec<usize>; 4] {
        let mut out: [Vec<usize>; 4] = Default::default();
        for (i, r) in self.rows.iter().enumerate().filter(|(_, r)| r.holds(&self.search) || r.kind == Kind::Added) {
            let k = match r.kind {
                Kind::Changed => 0,
                Kind::New => 1,
                Kind::Same => 2,
                Kind::Added => 3,
            };
            out[k].push(i);
        }
        out
    }

    /// (added, changed, removed).
    pub fn counts(&self) -> (usize, usize, usize) {
        let n = |e: Effect| self.rows.iter().filter(|r| r.effect() == e).count();
        (n(Effect::Adds), n(Effect::Changes), n(Effect::Removes))
    }

    /// What approving does to the glossary, in a line.
    pub fn count_line(&self) -> String {
        let (a, c, r) = self.counts();
        let mut parts = vec![];
        if a > 0 {
            parts.push(if a == 1 { "se agrega 1".to_string() } else { format!("se agregan {a}") });
        }
        if c > 0 {
            parts.push(if c == 1 { "cambia 1".to_string() } else { format!("cambian {c}") });
        }
        if r > 0 {
            parts.push(if r == 1 { "se quita 1".to_string() } else { format!("se quitan {r}") });
        }
        if parts.is_empty() {
            return "El glosario se queda como está.".into();
        }
        let line = match parts.len() {
            1 => parts[0].clone(),
            n => format!("{} y {}", parts[..n - 1].join(", "), parts[n - 1]),
        };
        let mut c = line.chars();
        c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default() + "."
    }

    /// What reading the chapter cost, said.
    pub fn cost_line(&self) -> String {
        if self.charge <= 0.0 {
            "La lectura del capítulo no costó nada.".into()
        } else {
            format!("La lectura del capítulo costó {}.", crate::translate::money(self.charge))
        }
    }

    /// The rules form's own checks on what will be written, by row: (field, error).
    pub fn problems(&self) -> BTreeMap<usize, (String, String)> {
        let norm = |s: &str| s.to_uppercase().split_whitespace().collect::<Vec<_>>().join(" ");
        let mut out = BTreeMap::new();
        let mut seen: Vec<(String, usize)> = vec![];
        let shown = self.shown_order();
        for i in shown {
            let r = &self.rows[i];
            if r.removed || r.effect() == Effect::Nothing && !r.had() {
                continue;
            }
            let o = norm(&r.original);
            if o.is_empty() {
                out.insert(i, ("original".into(), "Falta el original.".into()));
            } else if let Some((_, first)) = seen.iter().find(|(k, _)| *k == o) {
                out.insert(i, ("original".into(), format!("Ya está en la fila de {}.", self.rows[*first].original.trim())));
            } else {
                seen.push((o, i));
                if r.chosen.values().all(|t| t.trim().is_empty()) {
                    out.insert(i, ("traduccion".into(), "Falta la traducción.".into()));
                }
            }
        }
        for (i, p) in &self.refused {
            out.entry(*i).or_insert_with(|| p.clone());
        }
        out
    }

    /// The rows in the order the table shows them.
    pub fn shown_order(&self) -> Vec<usize> {
        let mut out: Vec<usize> = vec![];
        for k in [Kind::Changed, Kind::New, Kind::Same, Kind::Added] {
            out.extend(self.rows.iter().enumerate().filter(|(_, r)| r.kind == k).map(|(i, _)| i));
        }
        out
    }

    /// The table the server writes, and for each of its rows the table's row: every term kept (a row left out is
    /// removed from the glossary).
    pub fn table(&self) -> (Vec<Value>, Vec<usize>) {
        let mut out = vec![];
        let mut from = vec![];
        for i in self.shown_order() {
            let r = &self.rows[i];
            if r.removed || r.effect() == Effect::Nothing && !r.had() {
                continue;
            }
            let mut t = json!({"original": r.original.trim(), "traduccion": r.chosen.iter().map(|(l, x)| (l.clone(), json!(x.trim()))).collect::<serde_json::Map<String, Value>>()});
            if r.had() {
                t["from"] = json!(r.was);
            } else if !r.context.trim().is_empty() {
                t["contexto"] = json!(r.context.trim());
            }
            out.push(t);
            from.push(i);
        }
        (out, from)
    }

    /// The server's refusal (`{ok: false, problems: [{row, field, error}]}`) on the rows it came from.
    pub fn refusal(&mut self, v: &Value, from: &[usize]) {
        self.refused = v["problems"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|p| {
                let i = *from.get(p["row"].as_u64()? as usize)?;
                Some((i, (p["field"].as_str().unwrap_or("original").to_string(), p["error"].as_str().unwrap_or("").to_string())))
            })
            .collect();
        self.phase = Phase::Ready;
    }

    /// The run that approves this review: its brief and the table.
    pub fn approved(&self) -> Sheet {
        let mut s = self.sheet.clone();
        s.reviewed = self.run;
        s.glossary = Some(Value::Array(self.table().0));
        s
    }

    /// Nothing to review: no term proposed and no glossary.
    pub fn empty(&self) -> bool {
        self.rows.iter().all(|r| r.kind == Kind::Added)
    }
}

/// The part of `now` that differs from `was`, in chars: (where it starts, where it ends), for the highlight.
pub fn changed_span(was: &str, now: &str) -> Option<(usize, usize)> {
    let a: Vec<char> = was.chars().collect();
    let b: Vec<char> = now.chars().collect();
    if a == b || b.is_empty() {
        return None;
    }
    let pre = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let room = a.len().min(b.len()) - pre;
    let post = a.iter().rev().zip(b.iter().rev()).take(room).take_while(|(x, y)| x == y).count();
    Some((pre, b.len() - post))
}

// ---- in the app's state

use crate::state::{Cmd, Dialog, State};

impl State {
    /// Traducir pressed with the review on: the window open, the chapter read.
    pub(crate) fn glossary_read(&mut self, sheet: Sheet) -> Vec<Cmd> {
        self.dialog = Some(Dialog::Glossary(Box::new(Review::reading(sheet.clone()))));
        vec![Cmd::GlossaryRead(Box::new(sheet))]
    }

    /// Revisar glosario on an agent's question: the review its Traducir con IA run left, open here as the person's own
    /// (approving it starts the translation with that table, and the agent goes on with that run). Its question, when
    /// it offers the app, answered with that option.
    pub fn glossary_of_agent(&mut self, ask: &crate::api::AgentAsk) -> Vec<Cmd> {
        let Some(run) = ask.review else { return vec![] };
        let mut parts = ask.key.split('/');
        let (Some(work), Some(chapter)) = (parts.next(), parts.next()) else { return vec![] };
        let mut cmds = vec![];
        if ask.state == "waiting"
            && let Some(i) = ask.options.iter().position(|o| o.to_lowercase().contains("app"))
        {
            cmds.extend(self.agent_answer(ask.id, i));
        }
        let mut rv = Review::reading(Sheet::new(work, chapter, "", crate::translate::Choice::default()));
        rv.run = Some(run);
        self.dialog = Some(Dialog::Glossary(Box::new(rv)));
        cmds.push(Cmd::GlossaryWatch { work: work.into(), chapter: chapter.into(), run, after: 0 });
        cmds
    }

    /// Reintentar, after it failed.
    pub fn glossary_again(&mut self) -> Vec<Cmd> {
        let Some(Dialog::Glossary(r)) = &self.dialog else { return vec![] };
        let sheet = r.sheet.clone();
        self.glossary_read(sheet)
    }

    pub(crate) fn glossary_started(&mut self, r: crate::api::Res<Value>) -> Vec<Cmd> {
        let Some(Dialog::Glossary(rv)) = &mut self.dialog else { return vec![] };
        match r {
            Ok(v) => {
                let Some(id) = v["run"].as_u64() else {
                    rv.phase = Phase::Failed("El servidor no empezó la lectura.".into());
                    return vec![];
                };
                rv.run = Some(id);
                if rv.take(&v) {
                    return vec![];
                }
                vec![Cmd::GlossaryWatch { work: rv.sheet.work.clone(), chapter: rv.sheet.chapter.clone(), run: id, after: 0 }]
            }
            Err(e) => {
                if e.signed_out() {
                    return self.update(crate::state::Msg::SignedOut);
                }
                rv.phase = Phase::Failed(e.pay_said().unwrap_or_else(|| e.to_string()));
                vec![]
            }
        }
    }

    pub(crate) fn glossary_answer(&mut self, id: u64, r: crate::api::Res<Value>) -> Vec<Cmd> {
        let Some(Dialog::Glossary(rv)) = &mut self.dialog else { return vec![] };
        if rv.run != Some(id) || rv.phase != Phase::Reading {
            return vec![];
        }
        let (work, chapter) = (rv.sheet.work.clone(), rv.sheet.chapter.clone());
        match r {
            Ok(v) if rv.take(&v) => vec![Cmd::Scans],
            Ok(_) => vec![Cmd::GlossaryWatch { work, chapter, run: id, after: 0 }],
            Err(e) if e.signed_out() => vec![],
            Err(_) => vec![Cmd::GlossaryWatch { work, chapter, run: id, after: 1500 }],
        }
    }

    /// Aprobar y traducir (or Traducir, with nothing to review): the table checked here, then sent with the run.
    pub fn glossary_approve(&mut self) -> Vec<Cmd> {
        let Some(Dialog::Glossary(rv)) = &mut self.dialog else { return vec![] };
        if !matches!(rv.phase, Phase::Ready) {
            return vec![];
        }
        if let Some((&i, _)) = rv.problems().iter().next() {
            // (the first problem shown: its part unfolded)
            if rv.rows[i].kind == Kind::Same {
                rv.same_open = true;
            }
            rv.focus = Some(i);
            return vec![];
        }
        rv.phase = Phase::Sending;
        let sheet = rv.approved();
        vec![Cmd::TranslateStart(Box::new(sheet), false)]
    }

    /// The approving run's answer when the server refused the table: said on its rows, the window stays.
    pub(crate) fn glossary_refused(&mut self, v: &Value) -> bool {
        let Some(Dialog::Glossary(rv)) = &mut self.dialog else { return false };
        if v["ok"] != false {
            return false;
        }
        let (_, from) = rv.table();
        rv.refusal(v, &from);
        true
    }

    /// Cancelar or Esc: a reading still going is stopped (what it already cost stays charged).
    pub(crate) fn glossary_cancel(&mut self, rv: &Review) -> Vec<Cmd> {
        match (&rv.phase, rv.run) {
            (Phase::Reading, Some(run)) => vec![Cmd::TranslateStop { work: rv.sheet.work.clone(), chapter: rv.sheet.chapter.clone(), run }],
            _ => vec![],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::translate::Choice;

    fn review() -> Review {
        let mut r = Review::reading(Sheet::new("w", "c01", "", Choice::default()));
        r.run = Some(41);
        let v = json!({"run": 41, "end": {"charge": 0.004, "review": true}, "review": {"langs": ["es"], "base": "es", "charge": 0.004, "rows": [
            {"original": "Mr. Burns", "kind": "new", "current": {"es": ""}, "proposed": {"es": "Sr. Burns"}, "context": "el jefe", "page": "p001"},
            {"original": "SPRINGFIELD", "kind": "same", "current": {"es": "SPRINGFIELD"}, "proposed": {"es": "SPRINGFIELD"}, "context": "la ciudad"},
            {"original": "Mr. Simpson", "kind": "changed", "current": {"es": "Señor Simpson"}, "proposed": {"es": "Sr. Simpson"}, "context": "en la carta lo abrevian", "page": "p002"},
            {"original": "Moe", "kind": "same", "current": {"es": "Moe"}, "proposed": {"es": "Moe"}, "context": ""}]}});
        assert!(r.take(&v));
        r
    }

    #[test]
    fn the_proposal_read_as_rows_and_said() {
        let r = review();
        assert_eq!(r.phase, Phase::Ready);
        assert_eq!(r.parts(), [vec![2], vec![0], vec![1, 3], vec![]], "changed, new, unchanged");
        assert_eq!(r.count_line(), "Se agrega 1 y cambia 1.");
        assert_eq!(r.cost_line(), "La lectura del capítulo costó menos de US$0.01.");
        assert_eq!(r.rows[0].current["es"], "");
        assert!(r.rows[2].takes_proposal());
        let (t, from) = r.table();
        assert_eq!(from, vec![2, 0, 1, 3]);
        assert_eq!(t[0], json!({"original": "Mr. Simpson", "traduccion": {"es": "Sr. Simpson"}, "from": "Mr. Simpson"}));
        assert_eq!(t[1], json!({"original": "Mr. Burns", "traduccion": {"es": "Sr. Burns"}, "contexto": "el jefe"}));
        assert_eq!(t[2], json!({"original": "SPRINGFIELD", "traduccion": {"es": "SPRINGFIELD"}, "from": "SPRINGFIELD"}));
        let s = r.approved();
        assert_eq!(s.reviewed, Some(41));
        assert_eq!(s.body()["reviewed"], 41);
        assert!(s.body().get("review").is_none_or(|v| v == false), "the approving run reads nothing again");
    }

    #[test]
    fn per_row_choices_bulk_and_undo() {
        let mut r = review();
        r.keep_current(2);
        assert!(r.rows[2].keeps_current());
        assert_eq!(r.count_line(), "Se agrega 1.");
        r.remove(0);
        r.remove(3);
        assert_eq!(r.count_line(), "Se quita 1.", "a new term removed adds nothing; Moe goes");
        assert!(r.undo());
        assert!(!r.rows[3].removed);
        r.editing();
        r.edit(2, "es", "Sr. Homero Simpson".into());
        assert!(r.rows[2].edited.contains("es"));
        assert_eq!(r.rows[2].effect(), Effect::Changes);
        r.accept_all();
        assert!(r.rows[0].takes_proposal() && r.rows[2].takes_proposal() && !r.rows[0].removed);
        assert_eq!(r.count_line(), "Se agrega 1 y cambia 1.");
        r.keep_all();
        assert!(r.rows[0].removed && r.rows[2].keeps_current());
        assert_eq!(r.count_line(), "El glosario se queda como está.");
        assert!(r.undo());
        assert_eq!(r.count_line(), "Se agrega 1 y cambia 1.");
        // (a term of one's own)
        let i = r.add();
        assert_eq!(r.rows[i].kind, Kind::Added);
        assert_eq!(r.count_line(), "Se agrega 1 y cambia 1.", "an empty row adds nothing");
        r.edit(i, "", "Krusty".into());
        r.edit(i, "es", "Krusty".into());
        r.remove(1);
        assert_eq!(r.count_line(), "Se agregan 2, cambia 1 y se quita 1.");
    }

    #[test]
    fn the_rules_forms_checks_and_the_servers_refusal_on_their_rows() {
        let mut r = review();
        let i = r.add();
        r.edit(i, "", "moe".into());
        r.edit(i, "es", "MOE".into());
        let j = r.add();
        r.edit(j, "es", "algo".into());
        let p = r.problems();
        assert_eq!(p[&i], ("original".to_string(), "Ya está en la fila de Moe.".to_string()));
        assert_eq!(p[&j], ("original".to_string(), "Falta el original.".to_string()));
        r.edit(2, "es", " ".into());
        assert_eq!(r.problems()[&2], ("traduccion".to_string(), "Falta la traducción.".to_string()));
        // (the server's word on the table's rows)
        let mut r = review();
        let (_, from) = r.table();
        r.refusal(&json!({"ok": false, "problems": [{"row": 1, "field": "original", "error": "Ya está en la fila 1."}]}), &from);
        assert_eq!(r.problems()[&0], ("original".to_string(), "Ya está en la fila 1.".to_string()));
        r.edit(0, "es", "Sr. Burns".into());
        assert!(r.problems().is_empty(), "typing in the row clears it");
    }

    #[test]
    fn a_failed_reading_said_plainly_and_the_changed_part() {
        let mut r = Review::reading(Sheet::new("w", "c01", "", Choice::default()));
        r.run = Some(5);
        assert!(!r.take(&json!({"run": 5, "pages": []})));
        assert!(!r.take(&json!({"run": 6, "end": {}})), "another run's answer");
        assert!(r.take(&json!({"run": 5, "end": {"error": "the brief failed: RuntimeError: overloaded", "charge": 0}})));
        assert_eq!(r.phase, Phase::Failed("El modelo no pudo leer el capítulo: el modelo estaba saturado.".into()));
        assert_eq!(changed_span("Señor Simpson", "Sr. Simpson"), Some((1, 3)));
        assert_eq!(changed_span("SPRINGFIELD", "SPRINGFIELD"), None);
        assert_eq!(changed_span("", "Sr. Burns"), Some((0, 9)));
        assert_eq!(changed_span("CARRERA", "LA CARRERA"), Some((0, 3)));
    }

    #[test]
    fn an_agents_review_opens_here_and_its_question_takes_the_apps_option() {
        let mut st = State::default();
        let ask = crate::api::AgentAsk {
            id: 9,
            question: "Glosario: cambia OKARIN > OKARÍN".into(),
            options: vec!["Aprobar todo".into(), "Dejar el glosario como está".into(), "Revisar en la app".into()],
            cautious: 1,
            state: "waiting".into(),
            key: "hy/c001/p003".into(),
            review: Some(41),
            ..Default::default()
        };
        let cmds = st.glossary_of_agent(&ask);
        assert!(cmds.iter().any(|c| matches!(c, Cmd::AgentAnswer { id: 9, choice: 2 })), "answered: in the app");
        assert!(cmds.iter().any(|c| matches!(c, Cmd::GlossaryWatch { run: 41, .. })));
        let Some(Dialog::Glossary(rv)) = &st.dialog else { panic!("the review") };
        assert_eq!((rv.run, rv.sheet.work.as_str(), rv.sheet.chapter.as_str()), (Some(41), "hy", "c001"));
        assert!(State::default().glossary_of_agent(&crate::api::AgentAsk { review: None, ..ask }).is_empty());
    }
}
