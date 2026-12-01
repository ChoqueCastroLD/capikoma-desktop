//! Traducir con IA: a chapter's guion translated from its raws by the server's translator (src/agentapi/translate.rs),
//! one model call per page. Here what is chosen (Sonnet or DeepSeek, the pages, the languages, kept per work), the line
//! that says what a run will do and its price before it starts, and each page's state as the run answers, then what it
//! charged to the work's scan on Capibara Traductor (by the server).
//! The sheet and the rows are ui/translate.rs's.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// The two models a person chooses from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Model {
    Sonnet,
    DeepSeek,
    #[default]
    Gemini,
}

impl Model {
    pub const ALL: [Model; 3] = [Model::Gemini, Model::DeepSeek, Model::Sonnet];

    /// The server's name for it.
    pub fn id(self) -> &'static str {
        match self {
            Model::Sonnet => "sonnet",
            Model::DeepSeek => "deepseek",
            Model::Gemini => "gemini",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Model::Sonnet => "Sonnet",
            Model::DeepSeek => "DeepSeek",
            Model::Gemini => "Gemini",
        }
    }

    pub fn tip(self) -> &'static str {
        match self {
            Model::Sonnet => "Muy fina y la más cara. Unos 45 segundos por capítulo",
            Model::DeepSeek => "Lo más barato, menos preciso: revisa la traducción. Unos 30 segundos por capítulo",
            Model::Gemini => "La traducción más fina y natural en nuestras pruebas, a la mitad del precio de Sonnet",
        }
    }
}

/// A work's choices, kept on this device: the next run starts from them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Choice {
    pub model: Model,
    /// Pages that have a guion are written anew.
    pub overwrite: bool,
    /// The coherence pass over the whole chapter at the end: off unless asked (the owner, 2026-11-17; kept under a
    /// new name so the choices saved while it was on by default start off).
    #[serde(rename = "repaso")]
    pub coherence: bool,
    /// The guiones written; empty: the work's languages.
    pub langs: Vec<String>,
    /// Revisar el glosario antes de traducir (glossary.rs).
    pub review: bool,
    /// The first reading looks at the pages too, not only their words.
    pub images: bool,
    /// Each page lettered as soon as its guion is written (fonts and tags like the raw).
    pub letter: bool,
}

impl Default for Choice {
    fn default() -> Self {
        Choice { model: Model::Gemini, overwrite: false, coherence: false, langs: vec![], review: true, images: false, letter: true }
    }
}

/// The sheet's state.
#[derive(Clone, Debug, PartialEq)]
pub struct Sheet {
    pub work: String,
    pub chapter: String,
    /// The first page; empty: the first without a guion.
    pub from: String,
    /// The last page; empty: the chapter's end.
    pub to: String,
    pub choice: Choice,
    /// Más opciones unfolded.
    pub more: bool,
    /// Reescribir was pressed once: the second press confirms it.
    pub asked: bool,
    /// What the price was asked for, and its answer (None: on its way).
    pub priced: String,
    pub price: Option<Result<Price, String>>,
    /// The reviewed reading this run takes, with the table approved (glossary.rs).
    pub reviewed: Option<u64>,
    pub glossary: Option<Value>,
}

impl Sheet {
    /// One page only (the owner's rule: never a whole chapter at once): `from` is that page, the sheet's end too.
    pub fn new(work: &str, chapter: &str, from: &str, choice: Choice) -> Sheet {
        Sheet {
            work: work.into(),
            chapter: chapter.into(),
            from: from.into(),
            to: from.into(),
            choice,
            more: false,
            asked: false,
            priced: String::new(),
            price: None,
            reviewed: None,
            glossary: None,
        }
    }

    /// What the price depends on.
    pub fn key(&self) -> String {
        format!("{}|{}|{}|{}|{}|{}", self.chapter, self.choice.model.id(), self.from, self.to, self.choice.langs.join(","), self.choice.overwrite)
    }

    /// The pages asked, as the server takes them: (`from`, `pages`).
    pub fn range(&self) -> (String, String) {
        if self.to.is_empty() {
            (self.from.clone(), String::new())
        } else if self.from.is_empty() {
            // (to a page, from the first without a guion: the server keeps those that have one)
            (String::new(), format!("..{}", self.to))
        } else {
            (String::new(), format!("{}..{}", self.from, self.to))
        }
    }

    /// The price's query.
    pub fn price_query(&self) -> Vec<(&'static str, String)> {
        let (from, pages) = self.range();
        vec![
            ("p", self.work.clone()),
            ("ch", self.chapter.clone()),
            ("model", self.choice.model.id().into()),
            ("from", from),
            ("pages", pages),
            ("langs", self.choice.langs.join(",")),
            ("overwrite", self.choice.overwrite.to_string()),
        ]
    }

    /// The run's body.
    pub fn body(&self) -> Value {
        let (from, pages) = self.range();
        let mut b = json!({"model": self.choice.model.id(), "from": from, "pages": pages, "langs": self.choice.langs, "overwrite": self.choice.overwrite, "coherence": self.choice.coherence, "letter": self.choice.letter});
        if let Some(r) = self.reviewed {
            b["reviewed"] = json!(r);
            b["glossary"] = self.glossary.clone().unwrap_or(json!([]));
        }
        b
    }

    /// The reading before the review: the brief alone, the pages looked at when chosen.
    pub fn read_body(&self) -> Value {
        let mut b = self.body();
        b["review"] = json!(true);
        b["images"] = json!(self.choice.images);
        b
    }
}

/// `api/chapter/translate/price`: what a run would do and cost.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Price {
    pub langs: Vec<String>,
    /// Pages to translate.
    pub pages: usize,
    /// Pages in the range kept, they have a guion.
    pub kept: usize,
    pub first: Option<String>,
    /// The estimate of what the person pays, in US$.
    pub charge: f64,
    /// Suggestions for Reglas from the corrections, waiting for a word.
    pub suggestions: usize,
}

/// A scan's balance as a person reads it: `US$3.46`, `Debe US$0.42`.
pub fn balance(x: f64) -> String {
    let abs = x.abs();
    let digits = if abs > 0.0 && abs < 0.01 { format!("{abs:.3}") } else { format!("{abs:.2}") };
    if x < 0.0 { format!("Debe US${digits}") } else { format!("US${digits}") }
}

/// What every paid tool says to whoever can't spend the scan's balance.
pub const NO_SPEND: &str = "Necesitas permiso para gastar: pídeselo al dueño del scan";

/// Why this scan can't pay for something paid, said before the button is off; None: it can. Its Capikoma balance at
/// zero or below says how to top it up (Recargar beside it: `needs_topup`).
pub fn scan_blocked(s: &crate::api::Scan) -> Option<String> {
    let left = s.saldo_usd.unwrap_or(0.0);
    if !s.puede_gastar {
        Some(NO_SPEND.to_string())
    } else if left < 0.0 {
        Some(format!("Sin saldo: {} debe US${:.2} de su saldo de Capikoma", s.nombre, -left))
    } else if left == 0.0 {
        Some(format!("Sin saldo de Capikoma en {}", s.nombre))
    } else {
        None
    }
}

/// Whether what stops it is the scan's balance (Recargar fixes it).
pub fn needs_topup(s: &crate::api::Scan) -> bool {
    s.puede_gastar && s.saldo_usd.unwrap_or(0.0) <= 0.0
}

pub fn money(x: f64) -> String {
    if x > 0.0 && x < 0.005 {
        return "menos de US$0.01".into();
    }
    format!("US${:.2}", (x * 100.0).round() / 100.0)
}

fn many(n: usize, one: &str, more: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{n} {more}") }
}

fn langs_said(langs: &[String]) -> String {
    let up: Vec<String> = langs.iter().map(|l| l.to_uppercase()).collect();
    match up.len() {
        0 => String::new(),
        1 => up[0].clone(),
        n => format!("{} y {}", up[..n - 1].join(", "), up[n - 1]),
    }
}

/// The one line before a run: what it translates, with what, what stays.
pub fn line(p: &Price, last: &str, model: Model) -> String {
    if p.pages == 0 {
        return if p.kept > 0 {
            "Todas estas páginas ya tienen guion: no hay nada que traducir. Para reescribirlas, abre Más opciones.".into()
        } else {
            "No hay páginas que traducir.".into()
        };
    }
    let first = p.first.clone().unwrap_or_default();
    let which = if p.pages == 1 { format!("la página {first}") } else { format!("{} desde {first} hasta {last}", many(p.pages, "página", "páginas")) };
    let kept = if p.kept > 0 {
        format!(
            " {} con guion se {} como {}.",
            many(p.kept, "página", "páginas"),
            if p.kept == 1 { "queda" } else { "quedan" },
            if p.kept == 1 { "está" } else { "están" }
        )
    } else {
        String::new()
    };
    format!("Traduce {which} a {} con {}.{kept}", langs_said(&p.langs), model.name())
}

/// The price's line: the estimate and, when chosen, the scan that pays.
pub fn price_line(p: &Price, scan: Option<&str>) -> String {
    match scan {
        Some(name) => format!("Unos {} {}, un estimado.", money(p.charge), crate::billing::from_balance(name)),
        None => format!("Unos {}, un estimado.", money(p.charge)),
    }
}

/// Where a page stands in a run.
#[derive(Clone, Debug, PartialEq)]
pub enum PState {
    Queued,
    Reading,
    Translating,
    Written,
    Adjusted,
    Kept,
    Stopped,
    Failed(String),
}

impl PState {
    pub fn of(row: &Value) -> PState {
        match row["state"].as_str().unwrap_or("") {
            "reading" => PState::Reading,
            "translating" => PState::Translating,
            "written" => PState::Written,
            "adjusted" => PState::Adjusted,
            "kept" => PState::Kept,
            "stopped" => PState::Stopped,
            "failed" => PState::Failed(why_es(row["error"].as_str().unwrap_or(""))),
            _ => PState::Queued,
        }
    }

    pub fn running(&self) -> bool {
        matches!(self, PState::Reading | PState::Translating)
    }

    pub fn done(&self) -> bool {
        !matches!(self, PState::Queued | PState::Reading | PState::Translating)
    }

    /// What its mark's tooltip says.
    pub fn words(&self) -> String {
        match self {
            PState::Queued => "Traducción con IA: en cola".into(),
            PState::Reading => "Traducción con IA: leyendo sus textos".into(),
            PState::Translating => "Traducción con IA: traduciendo".into(),
            PState::Written => "Traducción con IA: guion escrito".into(),
            PState::Adjusted => "Traducción con IA: guion escrito y ajustado en el repaso".into(),
            PState::Kept => "Traducción con IA: ya tenía guion, se quedó así".into(),
            PState::Stopped => "Traducción con IA: detenida antes de llegar a ella".into(),
            PState::Failed(why) => format!("Traducción con IA: falló, {why}"),
        }
    }
}

/// The server's words of a page that failed, said in Spanish.
pub fn why_es(e: &str) -> String {
    let l = e.to_lowercase();
    if l.contains("raw does not open") {
        "su imagen no se pudo abrir".into()
    } else if l.contains("items couldn't be read") {
        "no se pudieron leer sus textos".into()
    } else if l.contains("ended before") {
        "el traductor terminó antes de llegar a ella".into()
    } else if l.contains("out of balance") {
        "el scan se quedó sin saldo de Capikoma antes de llegar a ella".into()
    } else if l.contains("restarted") {
        "se cortó al reiniciarse el servidor".into()
    } else if l.contains("timeout") || l.contains("timed out") {
        "el modelo tardó demasiado".into()
    } else if l.contains("overloaded") || l.contains("529") || l.contains("rate") || l.contains("429") {
        "el modelo estaba saturado".into()
    } else {
        "el modelo no respondió bien".into()
    }
}

/// A run as the app follows it: one at a time. Reintentar a page starts a run of its own whose rows land here too.
#[derive(Clone, Debug)]
pub struct Run {
    pub work: String,
    pub chapter: String,
    /// The server's run being followed now.
    pub id: u64,
    pub sheet: Sheet,
    /// Every page of the chapter it touches, in the chapter's order.
    pub pages: Vec<(String, PState)>,
    /// What the runs that ended charged, added up.
    pub charge: f64,
    /// The scan's balance after, the last one said.
    pub left: Option<f64>,
    /// The scan that paid, by name.
    pub scan: Option<String>,
    /// The scan's Capikoma balance ran out during it: no new call started.
    pub out_of_balance: bool,
    pub ended: bool,
    /// Why the whole run stopped short (a restart, the translator not starting).
    pub error: Option<String>,
    pub stopping: bool,
    pub stopped: bool,
    pub started: web_time::Instant,
    /// The error toast its end gave: it leaves when the person goes on.
    pub said: Option<String>,
}

impl Run {
    pub fn new(sheet: Sheet, id: u64) -> Run {
        Run {
            work: sheet.work.clone(),
            chapter: sheet.chapter.clone(),
            id,
            sheet,
            pages: vec![],
            charge: 0.0,
            left: None,
            scan: None,
            out_of_balance: false,
            ended: false,
            error: None,
            stopping: false,
            stopped: false,
            started: web_time::Instant::now(),
            said: None,
        }
    }

    pub fn state_of(&self, page: &str) -> Option<&PState> {
        self.pages.iter().find(|(p, _)| p == page).map(|(_, s)| s)
    }

    /// The server's answer taken (`order`: the chapter's pages). -> it ended.
    pub fn take(&mut self, v: &Value, order: &[String]) -> bool {
        if v["run"].as_u64().is_some_and(|r| r != self.id) {
            return false;
        }
        let mut rows: BTreeMap<String, PState> = self.pages.drain(..).collect();
        for r in v["pages"].as_array().into_iter().flatten() {
            if let Some(pg) = r["page"].as_str() {
                rows.insert(pg.to_string(), PState::of(r));
            }
        }
        let end = &v["end"];
        let ended = !end.is_null();
        if ended {
            self.ended = true;
            self.stopping = false;
            self.charge += end["charge"].as_f64().unwrap_or(0.0);
            self.left = end["left"].as_f64().or(self.left);
            if let Some(name) = end["scan"].as_str().filter(|n| !n.is_empty()) {
                self.scan = Some(name.to_string());
            }
            self.out_of_balance |= end["out_of_balance"] == true;
            self.stopped |= end["stopped"] == true;
            if v["lost"] == true && end["restarted"] == true {
                self.error = Some("Se cortó: el servidor se reinició durante la traducción. Las páginas ya escritas se quedan.".into());
            } else if let Some(e) = end["error"].as_str() {
                self.error = Some(if e.contains("no page's items") {
                    "No se pudieron leer los textos de ninguna página.".into()
                } else {
                    format!("La traducción se detuvo: {}.", why_es(e))
                });
            }
            // (what was still on its way when the run ended, by a restart or an error, didn't come)
            let cut = self
                .error
                .as_deref()
                .map(|_| if v["lost"] == true { "se cortó al reiniciarse el servidor" } else { "el traductor terminó antes de llegar a ella" });
            for s in rows.values_mut().filter(|s| !s.done()) {
                *s = match cut {
                    Some(w) => PState::Failed(w.into()),
                    None => PState::Stopped,
                };
            }
        }
        let mut pages: Vec<(String, PState)> = order.iter().filter_map(|p| rows.remove(p).map(|s| (p.clone(), s))).collect();
        pages.extend(rows);
        self.pages = pages;
        ended
    }

    fn count(&self, f: impl Fn(&PState) -> bool) -> usize {
        self.pages.iter().filter(|(_, s)| f(s)).count()
    }

    /// The pages it translates (not those kept).
    pub fn todo(&self) -> usize {
        self.count(|s| !matches!(s, PState::Kept))
    }

    pub fn written(&self) -> usize {
        self.count(|s| matches!(s, PState::Written | PState::Adjusted))
    }

    pub fn failed(&self) -> Vec<(String, String)> {
        self.pages.iter().filter_map(|(p, s)| if let PState::Failed(w) = s { Some((p.clone(), w.clone())) } else { None }).collect()
    }

    /// Its row's title.
    pub fn doing(&self) -> String {
        let (done, of) = (self.count(|s| s.done() && !matches!(s, PState::Kept)), self.todo());
        if !self.ended {
            if self.stopping {
                return "Deteniendo la traducción".into();
            }
            if of > 0 && self.count(|s| matches!(s, PState::Reading)) == of - done && done == 0 {
                return format!("Traducir con IA: leyendo los textos de {}", many(of, "página", "páginas"));
            }
            // (after Revisar el glosario, its second step said as such)
            let step = if self.sheet.choice.review { "Paso 2 de 2: traducción, " } else { "Traduciendo con IA, " };
            return format!("{step}{done} de {}", many(of, "página", "páginas"));
        }
        let failed = self.failed().len();
        if self.error.is_some() {
            return "Traducción con IA cortada".into();
        }
        match failed {
            0 => format!("Traducción con IA: {} con guion", many(self.written(), "página", "páginas")),
            1 => "Traducción con IA: 1 página falló".into(),
            n => format!("Traducción con IA: {n} páginas fallaron"),
        }
    }

    /// The toast at its end when nothing failed.
    pub fn done_said(&self) -> String {
        let n = self.written();
        let what = match (self.stopped, n) {
            (true, 0) => "Traducción detenida antes de escribir ninguna página.".to_string(),
            (true, _) => format!("Traducción detenida: {} con guion, se {} así.", many(n, "página", "páginas"), if n == 1 { "queda" } else { "quedan" }),
            (false, 0) => "Nada que traducir: esas páginas ya tenían guion.".to_string(),
            _ => format!("Capítulo traducido: {} con guion.", many(n, "página", "páginas")),
        };
        format!("{what} {}", self.charged())
    }

    /// What it charged and to which scan, as its end says it.
    pub fn charged(&self) -> String {
        if self.charge <= 0.0 {
            return "No se cobró nada.".into();
        }
        let whom = self.scan.as_deref().map(|s| format!(" {}", crate::billing::from_balance(s))).unwrap_or_default();
        let said = format!("Cobrado {}{whom}.", money(self.charge));
        if self.out_of_balance { format!("{said} Se acabó el saldo: no empezó ninguna llamada más.") } else { said }
    }
}

/// A suggestion from the corrections (`api/translate/suggestions`).
#[derive(Clone, Debug, PartialEq)]
pub struct Suggestion {
    pub id: String,
    /// `glossary` or `voice`.
    pub kind: String,
    /// What would change, said plainly.
    pub what: String,
    pub count: u64,
    /// Up to three of the corrections it comes from: (page, was, now).
    pub examples: Vec<(String, String, String)>,
}

impl Suggestion {
    pub fn of(v: &Value) -> Option<Suggestion> {
        let kind = v["kind"].as_str()?.to_string();
        let what = match kind.as_str() {
            "glossary" => {
                // (the translator's own word, as the server's context says it: «…»)
                let ctx = v["term"]["contexto"].as_str().unwrap_or("");
                let was = ctx.split_once('«').and_then(|(_, r)| r.split_once('»')).map(|(w, _)| w);
                let said = format!("{} se traduce {}", v["term"]["original"].as_str()?, v["term"]["traduccion"].as_str()?);
                match was {
                    Some(w) => format!("{said}, no {w}"),
                    None => said,
                }
            }
            "voice" => format!("{}: {}", v["voice"]["personaje"].as_str()?, v["voice"]["como_habla"].as_str()?),
            _ => return None,
        };
        let examples = v["examples"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|e| (e["page"].as_str().unwrap_or("").to_string(), e["was"].as_str().unwrap_or("").to_string(), e["now"].as_str().unwrap_or("").to_string()))
            .collect();
        Some(Suggestion { id: v["id"].as_str()?.to_string(), kind, what, count: v["count"].as_u64().unwrap_or(0), examples })
    }

    pub fn list(v: &Value) -> Vec<Suggestion> {
        v["suggestions"].as_array().into_iter().flatten().filter_map(Suggestion::of).collect()
    }

    /// How often, said.
    pub fn often(&self) -> String {
        if self.count == 1 { "corregido 1 vez".into() } else { format!("corregido {} veces", self.count) }
    }
}

// ---- in the app's state

use crate::state::{Cmd, Dialog, State};

/// Tries of a run's answer that may fail in a row, `WATCH_PAUSE` apart, before the run is said lost (a server restarting
/// takes some seconds: then its answer says the run was cut).
const WATCH_TRIES: u32 = 30;
const WATCH_PAUSE: u64 = 1500;

impl State {
    /// The sheet open on one page (`from`), with the work's last choices: a page at a time, never a chapter.
    pub fn ask_translate(&mut self, work: &str, chapter: &str, from: &str) -> Vec<Cmd> {
        if from.is_empty() {
            return vec![];
        }
        let choice =
            self.prefs.translate.get(work).cloned().unwrap_or_else(|| Choice { model: self.prefs.translate_model.unwrap_or_default(), ..Choice::default() });
        let sheet = Sheet::new(work, chapter, from, choice);
        self.dialog = Some(Dialog::Translate(Box::new(sheet.clone())));
        self.translate_price(sheet)
    }

    /// The sheet's choices changed: its price asked again.
    pub fn translate_price(&mut self, mut sheet: Sheet) -> Vec<Cmd> {
        sheet.priced = sheet.key();
        sheet.price = None;
        if let Some(Dialog::Translate(d)) = &mut self.dialog {
            **d = sheet.clone();
        }
        vec![Cmd::TranslatePrice(Box::new(sheet))]
    }

    pub(crate) fn translate_priced(&mut self, key: &str, r: crate::api::Res<Price>) -> Vec<Cmd> {
        if let Some(Dialog::Translate(d)) = &mut self.dialog
            && d.priced == key
        {
            d.price = Some(r.map_err(|e| e.to_string()));
        }
        vec![]
    }

    /// Traducir pressed: the choices kept for the work, the run asked for (with the review on, the chapter read first).
    pub fn translate_go(&mut self, sheet: Sheet) -> Vec<Cmd> {
        self.dialog = None;
        self.prefs.translate.insert(sheet.work.clone(), sheet.choice.clone());
        self.prefs.translate_model = Some(sheet.choice.model);
        if sheet.choice.review {
            let mut cmds = vec![Cmd::KeepPrefs];
            cmds.extend(self.glossary_read(sheet));
            return cmds;
        }
        vec![Cmd::KeepPrefs, Cmd::TranslateStart(Box::new(sheet), false)]
    }

    fn order_of(&self, work: &str, chapter: &str) -> Vec<String> {
        if self.nav.work.as_deref() == Some(work) && self.nav.chapter.as_deref() == Some(chapter) {
            return self.chapter_pages().into_iter().map(|p| p.page).collect();
        }
        self.translate.as_ref().map(|r| r.pages.iter().map(|(p, _)| p.clone()).collect()).unwrap_or_default()
    }

    pub(crate) fn translate_started(&mut self, mut sheet: Sheet, retry: bool, r: crate::api::Res<Value>) -> Vec<Cmd> {
        let approving = sheet.reviewed.is_some() && matches!(self.dialog, Some(Dialog::Glossary(_)));
        let v = match r {
            Ok(v) if approving && self.glossary_refused(&v) => return vec![],
            Ok(v) => v,
            Err(e) if approving => {
                if e.signed_out() {
                    return self.update(crate::state::Msg::SignedOut);
                }
                if let Some(Dialog::Glossary(rv)) = &mut self.dialog {
                    rv.phase = crate::glossary::Phase::Ready;
                }
                self.toast(format!("No se pudo traducir: {}", e.pay_said().unwrap_or_else(|| e.to_string())), true);
                return vec![];
            }
            Err(e) => {
                let why = e.pay_said().unwrap_or_else(|| e.to_string());
                if retry && let Some(run) = &mut self.translate {
                    run.ended = true;
                    for (p, s) in run.pages.iter_mut() {
                        if *p == sheet.from && *s == PState::Queued {
                            *s = PState::Failed(why.clone());
                        }
                    }
                }
                // (the session is over: back to sign-in, as any other call)
                if e.signed_out() {
                    return self.update(crate::state::Msg::SignedOut);
                }
                self.toast(format!("No se pudo traducir: {why}"), true);
                return vec![];
            }
        };
        let Some(id) = v["run"].as_u64() else { return vec![] };
        // (the chapter's pages seen moving while they translate and letter: closed, it goes on in Trabajos)
        if approving || matches!(self.dialog, Some(Dialog::Translate(_)) | None) {
            self.dialog = Some(Dialog::Translating { work: sheet.work.clone(), chapter: sheet.chapter.clone() });
        }
        // (a page tried again later is a run of its own: it reads the chapter anew, the glossary is written)
        sheet.reviewed = None;
        sheet.glossary = None;
        let order = self.order_of(&sheet.work, &sheet.chapter);
        let (work, chapter) = (sheet.work.clone(), sheet.chapter.clone());
        let run = match self.translate.take() {
            Some(mut was) if retry && was.work == work && was.chapter == chapter => {
                was.id = id;
                was.ended = false;
                was.error = None;
                was
            }
            _ => Run::new(sheet, id),
        };
        let run = self.translate.insert(run);
        let ended = run.take(&v, &order);
        if ended {
            return self.translate_ended();
        }
        vec![Cmd::TranslateWatch { work, chapter, run: id, after: 0 }]
    }

    pub(crate) fn translate_answer(&mut self, id: u64, r: crate::api::Res<Value>) -> Vec<Cmd> {
        let Some(run) = &self.translate else { return vec![] };
        if run.id != id || run.ended {
            return vec![];
        }
        let (work, chapter) = (run.work.clone(), run.chapter.clone());
        let order = self.order_of(&work, &chapter);
        let Some(run) = &mut self.translate else { return vec![] };
        match r {
            Ok(v) => {
                self.translate_misses = 0;
                if run.take(&v, &order) {
                    return self.translate_ended();
                }
            }
            Err(e) if e.signed_out() => return vec![],
            Err(e) => {
                self.translate_misses += 1;
                if self.translate_misses > WATCH_TRIES {
                    let lost = json!({"run": id, "lost": true, "pages": [], "end": {"error": e.to_string()}});
                    run.take(&lost, &order);
                    run.error = Some(format!("Se perdió la conexión con la traducción: {e}. Las páginas ya escritas se quedan."));
                    return self.translate_ended();
                }
                return vec![Cmd::TranslateWatch { work, chapter, run: id, after: WATCH_PAUSE }];
            }
        }
        vec![Cmd::TranslateWatch { work, chapter, run: id, after: 0 }]
    }

    /// The run ended: said in a toast when all went well (and gone), else its row stays in Trabajos, Con error.
    fn translate_ended(&mut self) -> Vec<Cmd> {
        let Some(run) = &self.translate else { return vec![] };
        // (the scan's balance moved: the top bar's follows)
        let cmds = vec![Cmd::Chapter(run.work.clone(), run.chapter.clone()), Cmd::Scans];
        if run.failed().is_empty() && run.error.is_none() {
            let said = run.done_said();
            self.translate = None;
            self.toast(said, false);
        } else {
            let said = run.error.clone().unwrap_or_else(|| format!("{}. {}", run.doing(), run.charged()));
            self.jobs.panel.filter = crate::jobs::Filter::Errors;
            // (with Trabajos open its row says it, with Reintentar)
            if !self.jobs.panel.open {
                self.toast(said.clone(), true);
                if let Some(r) = &mut self.translate {
                    r.said = Some(said);
                }
            }
        }
        cmds
    }

    /// Detener.
    pub fn translate_stop(&mut self) -> Vec<Cmd> {
        let Some(run) = &mut self.translate else { return vec![] };
        if run.ended {
            return vec![];
        }
        run.stopping = true;
        vec![Cmd::TranslateStop { work: run.work.clone(), chapter: run.chapter.clone(), run: run.id }]
    }

    /// Reintentar a page that failed: a run of that page alone, its row in the run followed.
    pub fn translate_retry(&mut self, page: &str) -> Vec<Cmd> {
        self.translate_unsay();
        let Some(run) = &mut self.translate else { return vec![] };
        let mut sheet = run.sheet.clone();
        sheet.from = page.to_string();
        sheet.to = page.to_string();
        run.ended = false;
        run.error = None;
        for (p, s) in run.pages.iter_mut() {
            if p == page {
                *s = PState::Queued;
            }
        }
        vec![Cmd::TranslateStart(Box::new(sheet), true)]
    }

    /// The error its end said, gone: the person is going on.
    fn translate_unsay(&mut self) {
        if let Some(said) = self.translate.as_mut().and_then(|r| r.said.take()) {
            self.toasts.retain(|t| t.text != said);
        }
    }

    /// Seguir con las que faltan, after a run was cut: the same pages again, those that have a guion now kept.
    pub fn translate_resume(&mut self) -> Vec<Cmd> {
        self.translate_unsay();
        let Some(run) = &mut self.translate else { return vec![] };
        let mut sheet = run.sheet.clone();
        sheet.choice.overwrite = false;
        run.ended = false;
        run.error = None;
        for (_, s) in run.pages.iter_mut().filter(|(_, s)| matches!(s, PState::Failed(_))) {
            *s = PState::Queued;
        }
        vec![Cmd::TranslateStart(Box::new(sheet), true)]
    }

    /// Quitar: the run's row leaves (what was written stays).
    pub fn translate_drop(&mut self) {
        if self.translate.as_ref().is_some_and(|r| r.ended) {
            self.translate_unsay();
            self.translate = None;
        }
    }

    /// A page's state in the run followed, when it's of this chapter.
    pub fn translate_state(&self, work: &str, chapter: &str, page: &str) -> Option<&PState> {
        self.translate.as_ref().filter(|r| r.work == work && r.chapter == chapter).and_then(|r| r.state_of(page))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn traducir_con_ia_is_one_page_never_a_chapter() {
        let sh = Sheet::new("w", "c1", "p003", Choice::default());
        assert_eq!((sh.from.as_str(), sh.to.as_str()), ("p003", "p003"));
        assert_eq!(sh.range(), (String::new(), "p003..p003".to_string()), "that page alone");
        let mut s = crate::state::State::default();
        assert!(s.ask_translate("w", "c1", "").is_empty() && s.dialog.is_none(), "no page: no sheet");
    }

    use super::*;

    fn order() -> Vec<String> {
        (1..=5).map(|i| format!("p{i:03}")).collect()
    }

    #[test]
    fn the_range_as_the_server_takes_it() {
        let mut s = Sheet::new("w", "c", "", Choice::default());
        assert_eq!(s.range(), (String::new(), String::new()), "from the first without a guion to the end");
        s.from = "p003".into();
        assert_eq!(s.range(), ("p003".into(), String::new()));
        s.to = "p004".into();
        assert_eq!(s.range(), (String::new(), "p003..p004".into()));
        s.from.clear();
        assert_eq!(s.range(), (String::new(), "..p004".into()));
        assert_eq!(s.body()["model"], "gemini");
        assert_eq!(s.body()["coherence"], false, "Repaso off unless asked");
        assert_eq!(s.body()["letter"], true, "each page lettered as it is translated");
    }

    #[test]
    fn the_line_before_says_what_and_what_stays() {
        let p = Price { langs: vec!["es".into()], pages: 17, kept: 3, first: Some("p004".into()), charge: 1.122, suggestions: 0 };
        assert_eq!(line(&p, "p020", Model::Sonnet), "Traduce 17 páginas desde p004 hasta p020 a ES con Sonnet. 3 páginas con guion se quedan como están.");
        assert_eq!(price_line(&p, Some("Mi Scan")), "Unos US$1.12 del saldo de Capikoma de Mi Scan, un estimado.");
        assert_eq!(price_line(&p, None), "Unos US$1.12, un estimado.");
        let one = Price { langs: vec!["es".into(), "en".into(), "pt".into()], pages: 1, kept: 1, first: Some("p002".into()), charge: 0.005, suggestions: 0 };
        assert_eq!(line(&one, "p002", Model::DeepSeek), "Traduce la página p002 a ES, EN y PT con DeepSeek. 1 página con guion se queda como está.");
        assert!(line(&Price { kept: 4, ..Price::default() }, "", Model::Sonnet).starts_with("Todas estas páginas ya tienen guion"));
    }

    #[test]
    fn a_run_follows_its_pages_and_adds_what_it_charged() {
        let s = Sheet::new("w", "c", "", Choice::default());
        let mut r = Run::new(s, 9);
        let ended = r.take(&json!({"run": 9, "pages": [{"page": "p001", "state": "kept"}, {"page": "p003", "state": "translating"}, {"page": "p002", "state": "written"}, {"page": "p004", "state": "queued"}]}), &order());
        assert!(!ended);
        assert_eq!(r.pages.iter().map(|(p, _)| p.as_str()).collect::<Vec<_>>(), ["p001", "p002", "p003", "p004"], "in the chapter's order");
        assert_eq!(r.doing(), "Paso 2 de 2: traducción, 1 de 3 páginas", "after the glossary, its second step");
        r.sheet.choice.review = false;
        assert_eq!(r.doing(), "Traduciendo con IA, 1 de 3 páginas");
        assert!(r.take(&json!({"run": 9, "pages": [{"page": "p003", "state": "adjusted"}, {"page": "p004", "state": "failed", "error": "RuntimeError: overloaded"}], "end": {"charge": 0.4, "left": 3.0}}), &order()));
        assert_eq!(r.failed(), vec![("p004".to_string(), "el modelo estaba saturado".to_string())]);
        assert_eq!(r.doing(), "Traducción con IA: 1 página falló");
        // (Reintentar: a run of its own, its rows and charge land here)
        r.id = 10;
        r.ended = false;
        assert!(!r.take(&json!({"run": 11, "pages": [{"page": "p004", "state": "written"}]}), &order()), "another run's answer");
        assert!(r.take(&json!({"run": 10, "pages": [{"page": "p004", "state": "written"}], "end": {"charge": 0.1, "left": 2.9, "scan": "Mi Scan"}}), &order()));
        assert!(r.failed().is_empty());
        assert_eq!(r.done_said(), "Capítulo traducido: 3 páginas con guion. Cobrado US$0.50 del saldo de Capikoma de Mi Scan.");
    }

    #[test]
    fn a_restart_and_a_stop_said_plainly() {
        let mut r = Run::new(Sheet::new("w", "c", "", Choice::default()), 9);
        r.take(&json!({"run": 9, "pages": [{"page": "p001", "state": "written"}, {"page": "p002", "state": "translating"}]}), &order());
        r.take(&json!({"run": 9, "lost": true, "pages": [], "end": {"error": "the server restarted during the run", "restarted": true}}), &order());
        assert!(r.error.as_deref().unwrap().starts_with("Se cortó: el servidor se reinició"));
        assert_eq!(r.doing(), "Traducción con IA cortada");
        assert_eq!(r.state_of("p001"), Some(&PState::Written), "what was written stays");
        assert_eq!(r.state_of("p002"), Some(&PState::Failed("se cortó al reiniciarse el servidor".into())));
        let mut r = Run::new(Sheet::new("w", "c", "", Choice::default()), 9);
        r.take(
            &json!({"run": 9, "pages": [{"page": "p001", "state": "written"}, {"page": "p002", "state": "stopped"}], "end": {"stopped": true, "charge": 0.02}}),
            &order(),
        );
        assert!(r.failed().is_empty());
        assert_eq!(r.done_said(), "Traducción detenida: 1 página con guion, se queda así. Cobrado US$0.02.");
        let mut r = Run::new(Sheet::new("w", "c", "", Choice::default()), 9);
        r.take(&json!({"run": 9, "pages": [{"page": "p001", "state": "kept"}], "end": {"charge": 0}}), &order());
        assert_eq!(r.done_said(), "Nada que traducir: esas páginas ya tenían guion. No se cobró nada.");
        assert_eq!(money(0.004), "menos de US$0.01");
        assert_eq!(money(0.0), "US$0.00");
    }

    #[test]
    fn what_a_scan_owes_and_what_a_charge_says() {
        assert_eq!(balance(3.456), "US$3.46");
        assert_eq!(balance(-0.42), "Debe US$0.42");
        assert_eq!(balance(0.004), "US$0.004");
        let s = crate::api::Scan {
            id: 1,
            nombre: "Mi Scan".into(),
            puede_usar: true,
            puede_gastar: true,
            saldo_usd: Some(-0.42),
            ..Default::default()
        };
        assert_eq!(scan_blocked(&s).unwrap(), "Sin saldo: Mi Scan debe US$0.42 de su saldo de Capikoma");
        assert!(needs_topup(&s));
        assert_eq!(
            scan_blocked(&crate::api::Scan { saldo_usd: Some(0.0), ..s.clone() }).unwrap(),
            "Sin saldo de Capikoma en Mi Scan"
        );
        assert_eq!(
            scan_blocked(&crate::api::Scan { puede_gastar: false, saldo_usd: None, ..s.clone() }).unwrap(),
            "Necesitas permiso para gastar: pídeselo al dueño del scan"
        );
        assert!(!needs_topup(&crate::api::Scan { puede_gastar: false, saldo_usd: None, ..s.clone() }), "Recargar is for who may spend");
        assert_eq!(scan_blocked(&crate::api::Scan { saldo_usd: Some(0.01), ..s.clone() }), None);
        assert!(!needs_topup(&crate::api::Scan { saldo_usd: Some(0.01), ..s }));
        let mut r = Run::new(Sheet::new("w", "c", "", Choice::default()), 9);
        r.take(&json!({"run": 9, "pages": [{"page": "p001", "state": "written"}], "end": {"charge": 0.2, "scan": "Mi Scan"}}), &order());
        assert_eq!(r.done_said(), "Capítulo traducido: 1 página con guion. Cobrado US$0.20 del saldo de Capikoma de Mi Scan.");
        let mut r = Run::new(Sheet::new("w", "c", "", Choice::default()), 9);
        r.take(
            &json!({"run": 9, "pages": [{"page": "p001", "state": "written"}], "end": {"charge": 0.2, "scan": "Mi Scan", "out_of_balance": true}}),
            &order(),
        );
        assert_eq!(r.charged(), "Cobrado US$0.20 del saldo de Capikoma de Mi Scan. Se acabó el saldo: no empezó ninguna llamada más.");
    }

    #[test]
    fn suggestions_said_plainly() {
        let v = json!({"suggestions": [
            {"id": "s1", "kind": "glossary", "term": {"original": "OLD MAN VANA", "traduccion": "VIEJO VANA", "contexto": "corregido 2 veces (el traductor puso «ANCIANO VANÁ»)"}, "count": 2, "examples": [{"page": "c01/p003", "was": "ANCIANO VANÁ", "now": "VIEJO VANA"}]},
            {"id": "s2", "kind": "voice", "voice": {"personaje": "Agni", "como_habla": "trata de usted a Doma"}, "count": 1, "examples": []},
            {"id": "s3", "kind": "other"}]});
        let l = Suggestion::list(&v);
        assert_eq!(l.len(), 2);
        assert_eq!(l[0].what, "OLD MAN VANA se traduce VIEJO VANA, no ANCIANO VANÁ");
        assert_eq!(l[0].often(), "corregido 2 veces");
        assert_eq!(l[1].what, "Agni: trata de usted a Doma");
    }
}
