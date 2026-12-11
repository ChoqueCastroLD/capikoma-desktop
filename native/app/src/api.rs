//! The server's API (src/api.rs in the repo root) as the app reads it: its types, the URLs, and a client that runs the
//! same on the desktop (reqwest over rustls) and in the browser (reqwest over fetch). On the desktop the session is the
//! `vs_session` cookie the code sign-in sets, kept by the app and sent by hand; in the browser it is the browser's own
//! cookie (same origin), never seen by the app.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// What a failed call answered: the HTTP status, the server's `error` (`no_account`, `wrong`, `waitlist`, a sentence)
/// and, for a wrong code, the tries left.
#[derive(Debug, Clone, PartialEq)]
pub struct ApiError {
    /// 0: the server was not reached.
    pub status: u16,
    pub error: String,
    pub left: u32,
}

impl ApiError {
    fn net(e: reqwest::Error) -> ApiError {
        // (what reqwest says stays in the log: a person reads that there is no connection)
        log::warn!("no connection: {e}");
        crate::telemetry::net_failed(&e);
        ApiError { status: 0, error: e.to_string(), left: 0 }
    }

    /// The error a non-2xx answer carries in its body (`{"error": ..., "left": ...}`), or its status alone.
    pub fn from_body(status: u16, body: &[u8]) -> ApiError {
        let v: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
        let error = v["error"].as_str().map(str::to_string).unwrap_or_else(|| format!("HTTP {status}"));
        // (a person reads a known one in Spanish, any other by its status: the server's own words stay here)
        if !crate::wording::server_error_known(&error) {
            log::warn!("server {status}: {error}");
        }
        ApiError { status, error, left: v["left"].as_u64().unwrap_or(0) as u32 }
    }

    pub fn signed_out(&self) -> bool {
        self.status == 401
    }

    /// The connection or the server dropped it (not a refusal): the same call may go through again.
    pub fn retriable(&self) -> bool {
        self.status == 0 || self.status >= 500
    }

    /// The server's own words, for a person, when the answer brings them (Capibara's reasons: they're Spanish, and shown
    /// as they come); else the status said.
    pub fn said(&self) -> String {
        if self.status == 426 {
            return crate::wording::UPDATE_APP.into();
        }
        if self.status > 0 && !self.error.starts_with("HTTP ") { self.error.clone() } else { self.to_string() }
    }

    /// The reason a run couldn't be paid (Capibara's refusal), when this is one.
    pub fn pay_said(&self) -> Option<String> {
        ([402, 503].contains(&self.status) && !self.error.starts_with("HTTP ")).then(|| self.error.clone())
    }
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.status == 0 {
            f.write_str("No se pudo conectar con el servidor. Revisa tu conexión a internet.")
        } else {
            f.write_str(&crate::wording::server_error_es(self.status, &self.error))
        }
    }
}

pub type Res<T> = Result<T, ApiError>;

// ---- types (the fields the app reads; the server sends more)

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct User {
    #[serde(default)]
    pub id: u64,
    #[serde(default)]
    pub username: String,
    #[serde(default, rename = "imageUrl")]
    pub image_url: Option<String>,
    #[serde(default)]
    pub slug: Option<String>,
}

/// `api/auth/me`: who the session is.
impl User {
    /// How the server calls this account in what it tells (`by`).
    pub fn handle(&self) -> &str {
        self.slug.as_deref().filter(|s| !s.is_empty()).unwrap_or(&self.username)
    }
}

/// The lists asked of the server that can come back out of order, by what they ask: at most one on its way each, the one
/// asked meanwhile sent when it answers, so an answer that left earlier never replaces a newer one (a page's stamp going
/// back, and nothing asking again until the next event).
#[derive(Clone, Default)]
pub struct OnItsWay(std::sync::Arc<std::sync::Mutex<std::collections::HashMap<String, bool>>>);

impl OnItsWay {
    /// -> true: ask it now. False: one is on its way and it will ask again when it answers.
    pub fn ask(&self, what: &str) -> bool {
        let mut m = self.0.lock().unwrap();
        match m.get_mut(what) {
            Some(again) => {
                *again = true;
                false
            }
            None => {
                m.insert(what.to_string(), false);
                true
            }
        }
    }

    /// An answer arrived. -> true: it's old, ask again and drop it.
    pub fn answered(&self, what: &str) -> bool {
        let mut m = self.0.lock().unwrap();
        if m.get_mut(what).is_some_and(std::mem::take) {
            return true;
        }
        m.remove(what);
        false
    }
}

/// One of a person's scans on Capibara (capibara.rs Scan). Its Capikoma balance and where to top it up are only there
/// with `puedeGastar`.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct Scan {
    pub id: i64,
    #[serde(default)]
    pub nombre: String,
    #[serde(default)]
    pub logo: Option<String>,
    #[serde(default, rename = "puedeUsar")]
    pub puede_usar: bool,
    #[serde(default, rename = "puedeGastar")]
    pub puede_gastar: bool,
    /// May upload its chapters to Capibara Traductor from here (Capibara's own permission; «Subir a Capibara»).
    #[serde(default, rename = "puedePublicar")]
    pub puede_publicar: bool,
    /// The scan's Capikoma balance (credits.rs), never its earnings on Capibara.
    #[serde(default, rename = "saldoUsd")]
    pub saldo_usd: Option<f64>,
    /// Capibara's finance page of this scan, where a top-up is made.
    #[serde(default, rename = "recargaUrl")]
    pub recarga_url: Option<String>,
    /// A Capikoma Group (for people with no scan on Capibara), not a scan.
    #[serde(default)]
    pub grupo: bool,
    /// The person owns it (a Group's).
    #[serde(default, rename = "esDueno")]
    pub es_dueno: bool,
}

/// Facturación del scan (`api/billing`): its balance, its top-ups and adjustments, its spending by day.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct Billing {
    #[serde(default)]
    pub scan: i64,
    #[serde(default)]
    pub nombre: String,
    #[serde(default)]
    pub added: f64,
    #[serde(default)]
    pub charged: f64,
    #[serde(default)]
    pub left: f64,
    #[serde(default)]
    pub topups: Vec<Topup>,
    #[serde(default)]
    pub days: Vec<BillDay>,
}

/// A top-up from Capibara, or an operator's adjustment by hand.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct Topup {
    #[serde(default)]
    pub at: u64,
    #[serde(default)]
    pub by: String,
    #[serde(default)]
    pub usd: f64,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub recarga: bool,
}

/// A day of spending: its total, by tool, and its calls.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct BillDay {
    #[serde(default)]
    pub day: String,
    #[serde(default)]
    pub total: f64,
    #[serde(default)]
    pub tools: Vec<BillTool>,
    #[serde(default)]
    pub calls: Vec<BillCall>,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct BillTool {
    #[serde(default)]
    pub tool: String,
    #[serde(default)]
    pub total: f64,
}

/// One paid call: when, who, where, with what, what it charged.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct BillCall {
    #[serde(default)]
    pub at: u64,
    #[serde(default)]
    pub who: String,
    #[serde(default)]
    pub work: String,
    #[serde(default)]
    pub page: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub tool: String,
    #[serde(default)]
    pub usd: f64,
}

impl Scan {
    /// `puedeUsar`: the work of it opens.
    pub fn usable(&self) -> bool {
        self.puede_usar
    }
}

/// `api/scans`: a person's scans, the one they're on and which way they go.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct ScanList {
    #[serde(default)]
    pub scans: Vec<Scan>,
    #[serde(default)]
    pub scan: Option<i64>,
    #[serde(default)]
    pub gate: String,
}

/// One person in a Group and what they may do there (`api/groups/{id}`).
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct GroupMember {
    pub id: u64,
    #[serde(default)]
    pub nombre: String,
    #[serde(default, rename = "imageUrl")]
    pub image_url: Option<String>,
    #[serde(default)]
    pub usar: bool,
    #[serde(default)]
    pub gastar: bool,
    #[serde(default)]
    pub invitar: bool,
    #[serde(default, rename = "esDueno")]
    pub es_dueno: bool,
}

/// An invitation mailed and waiting.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct GroupInvite {
    pub id: u64,
    #[serde(default)]
    pub correo: String,
    /// When it stops working (ms).
    #[serde(default)]
    pub vence: u64,
}

/// A Group as one of its members sees it: its people; for those who may invite, its link and the emails invited.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct GroupInfo {
    pub id: u64,
    #[serde(default)]
    pub scan: i64,
    #[serde(default)]
    pub nombre: String,
    #[serde(default, rename = "esDueno")]
    pub es_dueno: bool,
    #[serde(default, rename = "puedeInvitar")]
    pub puede_invitar: bool,
    #[serde(default)]
    pub miembros: Vec<GroupMember>,
    #[serde(default)]
    pub enlace: Option<String>,
    #[serde(default)]
    pub invitaciones: Vec<GroupInvite>,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct Me {
    pub user: Option<User>,
    #[serde(default)]
    pub admin: bool,
    /// A Capikoma operator (Telemetría, loads credits).
    #[serde(default)]
    pub operator: bool,
    /// The account's scans on Capibara and Groups, and the one it's on; `gate`: which way it goes (`in`,
    /// `no_permission`, `no_group`, `unknown`).
    #[serde(default)]
    pub scans: Vec<Scan>,
    #[serde(default)]
    pub scan: Option<i64>,
    #[serde(default)]
    pub gate: String,
}

/// Where a session stands.
#[derive(Debug, Clone, PartialEq)]
pub enum Standing {
    /// Not signed in.
    Out,
    /// Signed in: no scan where it has the permission.
    NoPermission,
    /// Signed in with a Capikoma code (no Capibara account) and in no Group yet: it makes one.
    NoGroup,
    /// Signed in: Capibara can't confirm what it may do.
    CantCheck,
    In,
}

impl Me {
    pub fn standing(&self) -> Standing {
        match &self.user {
            // (a server without accounts, or the administrator's password)
            None if self.admin => Standing::In,
            None => Standing::Out,
            Some(_) => standing_of(&self.gate),
        }
    }

    /// The scan it's on.
    pub fn current_scan(&self) -> Option<&Scan> {
        self.scan.and_then(|id| self.scans.iter().find(|s| s.id == id))
    }
}

/// `gate` as the screens read it.
pub fn standing_of(gate: &str) -> Standing {
    match gate {
        "no_permission" => Standing::NoPermission,
        "no_group" => Standing::NoGroup,
        "unknown" => Standing::CantCheck,
        _ => Standing::In,
    }
}

/// Nueva obra's answers (api.rs NewProject).
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct NewWork {
    pub name: String,
    pub langs: Vec<String>,
    pub source_lang: String,
    pub base_lang: String,
    /// The pages in colour (None: detected).
    pub color: Option<bool>,
    /// A work whose tags it starts with.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tags_from: Option<String>,
    /// What its pages upscale and at what scale: decided with the work.
    pub escalado: EscaladoOf,
    pub scale: u64,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct Cover {
    pub ch: String,
    pub pg: String,
    #[serde(default)]
    pub v: u64,
}

/// A work in `api/projects`.
#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct Work {
    pub id: String,
    pub title: Option<String>,
    #[serde(default)]
    pub langs: Vec<String>,
    #[serde(default)]
    pub chapters: usize,
    pub cover: Option<Cover>,
    /// The scan it belongs to, on Capibara (none: only the administrator's password sees it).
    #[serde(default)]
    pub scan: Option<i64>,
}

impl Work {
    pub fn name(&self) -> &str {
        self.title.as_deref().filter(|t| !t.trim().is_empty()).unwrap_or(&self.id)
    }
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct ChapterSummary {
    #[serde(default)]
    pub pages: usize,
    #[serde(default)]
    pub ok: usize,
    #[serde(default)]
    pub stale: usize,
    #[serde(default)]
    pub open_notes: usize,
    pub first: Option<String>,
    pub last: Option<String>,
    /// Pages with their PSD.
    #[serde(default)]
    pub psd: usize,
    /// Pages approved, per language.
    #[serde(default)]
    pub approved: BTreeMap<String, usize>,
    /// Its newest page's change (ms).
    #[serde(default)]
    pub changed: u64,
    /// «Subir a Capibara» per language: its upload sheet's state (`ficha`, `subido`) and whether it is out there.
    #[serde(default)]
    pub publish: BTreeMap<String, ChapterPub>,
}

/// A chapter in one language on Capibara Traductor, as its summary says it.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct ChapterPub {
    #[serde(default)]
    pub state: String,
    #[serde(default)]
    pub published: bool,
}

impl ChapterSummary {
    /// The languages up on Capibara Traductor, in the work's order: (language, out for readers). A draft is up too.
    pub fn on_capibara(&self, langs: &[String]) -> Vec<(String, bool)> {
        langs.iter().filter_map(|l| self.publish.get(l).filter(|p| p.state == "subido" || p.published).map(|p| (l.clone(), p.published))).collect()
    }
}

/// An archived work (`api/projects/archived`).
#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct Archived {
    pub id: String,
    pub title: Option<String>,
}

impl Archived {
    pub fn name(&self) -> &str {
        self.title.as_deref().filter(|t| !t.trim().is_empty()).unwrap_or(&self.id)
    }
}

/// `api/project`: a work with its chapters, in their order.
#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct Project {
    pub id: String,
    #[serde(default)]
    pub langs: Vec<String>,
    #[serde(default)]
    pub base_lang: String,
    #[serde(default)]
    pub chapters: Vec<String>,
    /// The folders that hold no pages themselves (the ones holding chapters, the empty ones made to put chapters in).
    #[serde(default)]
    pub folders: Vec<String>,
    pub rules_title: Option<String>,
    #[serde(default)]
    pub summary: BTreeMap<String, ChapterSummary>,
}

#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Stage {
    #[default]
    Missing,
    Ok,
    Stale,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct LangStatus {
    pub lang: String,
    pub render: Stage,
}

/// A page in `api/chapter` (library.rs PageStatus).
#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct PageStatus {
    pub page: String,
    #[serde(default)]
    pub raw: bool,
    /// It has its PSD.
    #[serde(default)]
    pub mask: bool,
    #[serde(default)]
    pub clean: Stage,
    /// The upscaled base.
    #[serde(default)]
    pub up: Stage,
    #[serde(default)]
    pub langs: Vec<LangStatus>,
    /// The newest change of any of its files (ms): the version in its pictures' URLs.
    #[serde(default)]
    pub stamp: u64,
    /// Bigger than its raw: from what and how many times.
    #[serde(default)]
    pub scaled: Option<Scaled>,
}

impl PageStatus {
    /// The views it has to show: the raw, the clean page once made, each language once rendered.
    pub fn layers(&self) -> Vec<String> {
        let mut out = vec![];
        if self.raw {
            out.push("raw".to_string());
        }
        if self.clean != Stage::Missing {
            out.push("clean".to_string());
        }
        out.extend(self.langs.iter().filter(|l| l.render != Stage::Missing).map(|l| l.lang.clone()));
        out
    }
}

/// Where a page stands, in the words its tile says (the chapter's grid): what's next for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageStep {
    /// Every step it has approved.
    Approved,
    /// Its texts are in: a look and an approval left.
    ToReview,
    /// Cleaned, no text in the base language yet.
    NoText,
    /// Cleaned in part: some of it waits for Manga LaMa.
    WaitingClean,
    /// Nothing cleaned yet.
    NotCleaned,
}

impl PageStep {
    pub fn words(self) -> &'static str {
        match self {
            PageStep::Approved => "Aprobada",
            PageStep::ToReview => "Por revisar",
            PageStep::NoText => "Sin texto",
            PageStep::WaitingClean => "Esperando limpieza",
            PageStep::NotCleaned => "Sin limpiar",
        }
    }
}

impl Chapter {
    /// What's next for `page` (`base`: the work's base language). The layers' counts when its PSD was read, else what
    /// its files say (a clean page made, the language rendered).
    pub fn step_of(&self, page: &str, base: &str) -> PageStep {
        let status = self.pages.iter().find(|p| p.page == page);
        let rendered = status.is_some_and(|s| s.langs.iter().any(|l| l.lang == base && l.render != Stage::Missing));
        let cleaned = status.is_some_and(|s| s.clean != Stage::Missing);
        let reviews = self.reviews.get(page);
        let approved = |k: &str| reviews.and_then(|r| r.get(k)).is_some_and(|v| v == "approved");
        let counts = self.counts.get(page);
        let n = |g: &str| counts.and_then(|c| c.get(g)).copied().unwrap_or(0);
        if approved("clean") && approved(base) {
            return PageStep::Approved;
        }
        if n(&format!("lang_{base}")) > 0 || rendered {
            return PageStep::ToReview;
        }
        if self.waiting.get(page).copied().unwrap_or(0) > 0 {
            return PageStep::WaitingClean;
        }
        if n("clean") > 0 || approved("clean") || cleaned {
            return PageStep::NoText;
        }
        PageStep::NotCleaned
    }
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct Chapter {
    pub pages: Vec<PageStatus>,
    /// Each page's approvals: page, what's approved (`up`, `clean`, a language), its state.
    #[serde(default)]
    pub reviews: BTreeMap<String, BTreeMap<String, String>>,
    /// Each page's open comments (only the pages with some).
    #[serde(default)]
    pub open_notes: BTreeMap<String, usize>,
    /// Each page's layers per group, as last read (a page with its PSD not read yet: not here).
    #[serde(default)]
    pub counts: BTreeMap<String, BTreeMap<String, usize>>,
    /// The items waiting for Manga LaMa of each page (only the pages with some).
    #[serde(default)]
    pub waiting: BTreeMap<String, usize>,
}

#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum JobState {
    #[default]
    Queued,
    Running,
    Done,
    Failed,
    Canceled,
}

/// A queued job (jobs.rs Job).
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct Job {
    pub id: u64,
    pub project: String,
    pub chapter: String,
    pub page: String,
    #[serde(default)]
    pub steps: Vec<Value>,
    #[serde(default)]
    pub current: usize,
    pub state: JobState,
    pub error: Option<String>,
    /// `human`, `ai:<run>`, an agent's name.
    #[serde(default)]
    pub by: String,
    /// When it started running (ms; 0: not yet).
    #[serde(default)]
    pub started: u64,
    /// When it was asked for (ms).
    #[serde(default)]
    pub created: u64,
    /// When it ended (ms; 0: not yet).
    #[serde(default)]
    pub ended: u64,
    /// What it wrote, its end (empty in lists; a running job's events bring it): its `@@capikoma` lines say what it does now (follow.rs).
    #[serde(default)]
    pub log: String,
    /// An upscale: who holds it and how far (the server's gpu.rs UpscaleNow).
    #[serde(default)]
    pub gpu: Option<Box<UpscaleNow>>,
}

/// An upscale's truth as the server has it, the same for whoever watches.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct UpscaleNow {
    #[serde(default)]
    pub holder: Option<OnPc>,
    /// The PC it was asked for; its token gone, `pc` is empty.
    #[serde(default)]
    pub only: Option<OnPc>,
    /// The PC it failed on last, which gets it back at `until` (ms).
    #[serde(default)]
    pub failed: Option<OnPc>,
    /// It has options only a newer app runs, and no PC connected can.
    #[serde(default)]
    pub needs_newer: bool,
}

/// A PC as a job names it, and what it says of the task it holds.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct OnPc {
    /// Its token's id (this app's own: "esta PC"); empty for a browser.
    #[serde(default)]
    pub pc: String,
    #[serde(default)]
    pub label: String,
    /// Whose it is, by name.
    #[serde(default)]
    pub person: String,
    /// `wait`, `download`, `models`, `upscale`, `save`, `send`; empty: an old worker, or nothing said yet.
    #[serde(default)]
    pub stage: String,
    #[serde(default)]
    pub done: u64,
    #[serde(default)]
    pub total: u64,
    #[serde(default)]
    pub device: String,
    #[serde(default)]
    pub since: u64,
    /// Seconds left, once enough tiles say it.
    #[serde(default)]
    pub left: Option<u64>,
    #[serde(default)]
    pub until: u64,
}

impl Job {
    /// An upscale waiting for a PC's worker (the server shows it among the jobs).
    pub fn is_upscale(&self) -> bool {
        self.steps.first().is_some_and(|s| s["arg"][0]["source"] == "worker")
    }

    /// What it does now, in the words of the step running (or the last one).
    pub fn what(&self) -> &'static str {
        if self.is_upscale() {
            return if self.steps.first().is_some_and(|s| s["arg"][0]["from"] == "clean") { "Escalar la limpia" } else { "Escalar con IA" };
        }
        let step = self.steps.get(self.current).or(self.steps.last());
        match step.and_then(|s| s["tool"].as_str()).unwrap_or("") {
            "init" => "Preparar",
            "auto" | "auto-to" => "Hacer todo",
            "translate" | "translate-to" => "Traducir",
            "render" => "Renderizar",
            "edit" => match step.and_then(|s| s["arg"].as_array()).and_then(|a| a.first()).and_then(|o| o["op"].as_str()).unwrap_or("") {
                "retype" => "Escribir los textos",
                "check" => "Revisar",
                "ai_review" => "Revisar a fondo",
                "ai_fix" => "Aplicar correcciones",
                "clean" | "clean_fragment" | "reclean" | "redraw" => "Limpiar",
                // (Manga LaMa's answer laid on the page: a PC's, or the server's own on its processor)
                "raster" => "Limpiar con Manga LaMa",
                "rebase" if step.and_then(|s| s["arg"][0]["source"].as_str()) == Some("raw") => "Volver al tamaño de la raw",
                "rebase" => "Poner la base nueva",
                _ => "Editar",
            },
            "restore" => "Restaurar",
            _ => "Trabajo",
        }
    }

    pub fn active(&self) -> bool {
        matches!(self.state, JobState::Queued | JobState::Running)
    }

    #[cfg(test)]
    pub fn test() -> Job {
        Job {
            gpu: None,
            id: 0,
            project: String::new(),
            chapter: String::new(),
            page: String::new(),
            steps: vec![],
            current: 0,
            state: JobState::Queued,
            error: None,
            by: String::new(),
            started: 0,
            created: 0,
            ended: 0,
            log: String::new(),
        }
    }
}

/// `api/activity`: who is on the works the caller may open (their tabs) and the outside agents at work.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct Activity {
    #[serde(default)]
    pub people: Vec<Present>,
    #[serde(default)]
    pub agents: Vec<AgentAt>,
    /// The studio's GPUs connected now: PCs (the worker) and browsers.
    #[serde(default)]
    pub workers: Vec<Worker>,
    /// What waits for a GPU: pages by work and chapter.
    #[serde(default)]
    pub waiting: BTreeMap<String, BTreeMap<String, u64>>,
    /// The agents' questions still waiting (each as its `ask` event shows it, with `session`, `name`, `at`).
    #[serde(default)]
    pub asks: Vec<Value>,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct Worker {
    /// `browser`, else a PC.
    #[serde(default)]
    pub kind: String,
    /// What it does now (none: free).
    #[serde(default)]
    pub doing: Option<Value>,
    /// Its token's id (this app's own: "esta PC").
    #[serde(default)]
    pub pc: String,
    /// Whose it is: the account's handle and the person's name.
    #[serde(default)]
    pub user: String,
    #[serde(default)]
    pub person: String,
    #[serde(default)]
    pub label: String,
    /// The page of what it does (`work/chapter/page`), when it is in a work this person opens.
    #[serde(default)]
    pub page: Option<String>,
    /// In "Solo yo": it takes only its person's.
    #[serde(default)]
    pub mine: bool,
}

impl Worker {
    pub fn free(&self) -> bool {
        self.doing.as_ref().is_none_or(|d| d.is_null() || d.as_str() == Some(""))
    }
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct Present {
    #[serde(default)]
    pub name: String,
    /// The account (none: the administrator's password).
    #[serde(default)]
    pub user: Option<u64>,
    #[serde(default)]
    pub project: String,
    #[serde(default)]
    pub chapter: String,
    #[serde(default)]
    pub page: String,
    /// This person, in any tab or PC; once it reached the app, this very tab (`Activity::mine`).
    #[serde(default)]
    pub me: bool,
    /// The tab's id.
    #[serde(default)]
    pub tab: String,
    /// This person on another PC or tab.
    #[serde(skip)]
    pub elsewhere: bool,
    #[serde(default)]
    pub slug: Option<String>,
    #[serde(default, rename = "imageUrl")]
    pub image_url: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct AgentAt {
    #[serde(default)]
    pub name: String,
    /// Its link's id (its face comes from it).
    #[serde(default)]
    pub id: String,
    /// What it says it does.
    #[serde(default)]
    pub what: String,
    #[serde(default)]
    pub project: String,
    #[serde(default)]
    pub chapter: String,
    #[serde(default)]
    pub page: String,
    #[serde(default)]
    pub paused: bool,
    #[serde(default)]
    pub stopped: bool,
    /// Its last call (ms).
    #[serde(default)]
    pub last: u64,
    /// Its session (owners only).
    #[serde(default)]
    pub token: Option<String>,
    /// Capibot, Capikoma's own agent: its own face, where its run says it is.
    #[serde(default)]
    pub capibot: bool,
}

impl Activity {
    /// The studio's GPU in a few words, as the web's sidebar says it: "1 PC libre", "2 PCs, 1 libre", "Sin PCs con GPU".
    pub fn gpu_line(&self) -> String {
        let ws = &self.workers;
        let free = ws.iter().filter(|w| w.free()).count();
        match ws.len() {
            0 => "Sin PCs con GPU".into(),
            1 if ws[0].kind == "browser" => format!("1 navegador {}", if free > 0 { "libre" } else { "ocupado" }),
            1 => format!("1 PC {}", if free > 0 { "libre" } else { "ocupada" }),
            n => {
                let what = if ws.iter().all(|w| w.kind == "browser") { "navegadores" } else { "PCs" };
                let free = match free {
                    0 => "ninguna libre".to_string(),
                    1 => "1 libre".to_string(),
                    f => format!("{f} libres"),
                };
                format!("{n} {what}, {free}")
            }
        }
    }

    /// The other people's names, and the agents still at work.
    pub fn others(&self) -> (Vec<String>, Vec<String>) {
        (self.people.iter().filter(|p| !p.me).map(|p| p.name.clone()).collect(), self.agents.iter().filter(|a| !a.stopped).map(|a| a.name.clone()).collect())
    }
}

/// What the server pushes over `api/events` (main.rs Event); the kinds the app doesn't follow yet are `Other`.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Job(Job),
    /// Files of a page changed (`project/chapter/page`).
    Page(String),
    /// A work's tags changed: its id and who.
    Tags(String, String),
    /// A work's chapters changed shape.
    /// A work's files changed shape: its id and what happened ({kind, from?, to?, chapter?, page?, by}).
    Library(String, Value),
    /// Someone moved: who is where changed.
    Presence,
    /// What an outside agent does on a page (`project/chapter/page`).
    Agent(String, AgentCall),
    /// Live ops on a page: the guions written among them (`script/<lang>` layers), each with the guion's view; and
    /// every op as it came (liveops.rs applies the layers' to the open documents).
    Ops(String, Vec<(String, ScriptView)>, Vec<Value>),
    /// The GPU workers changed: one came or went, or how many are busy.
    Compute,
    /// A Capibot run of a work changed: the run as the server says it, and a message of its conversation, new or changed.
    Capibot(String, Value, Option<Value>),
    /// A chapter coming back from the server's bucket (bucket.rs): work, chapter, and whether it's back.
    Fetch(String, String, bool),
    Other,
}

impl Event {
    pub fn parse(data: &str) -> Option<Event> {
        let v: Value = serde_json::from_str(data).ok()?;
        Some(match v["type"].as_str()? {
            "job" => Event::Job(serde_json::from_value(v).ok()?),
            "page" => Event::Page(v["key"].as_str()?.to_string()),
            "library" => Event::Library(v["project"].as_str()?.to_string(), v["data"].clone()),
            "presence" => Event::Presence,
            "tags" => Event::Tags(v["project"].as_str()?.to_string(), v["by"].as_str().unwrap_or_default().to_string()),
            "compute" => Event::Compute,
            "fetch" => Event::Fetch(v["project"].as_str()?.to_string(), v["chapter"].as_str()?.to_string(), v["done"].as_bool()?),
            "capibot" => Event::Capibot(v["project"].as_str()?.to_string(), v["data"]["run"].clone(), v["data"].get("said").filter(|s| !s.is_null()).cloned()),
            "agent" => Event::Agent(v["key"].as_str()?.to_string(), serde_json::from_value(v["data"].clone()).ok()?),
            "ops" => Event::Ops(
                v["key"].as_str()?.to_string(),
                v["data"]["ops"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|o| o["kind"] == "script")
                    .filter_map(|o| {
                        let lang = o["layer"].as_str()?.strip_prefix("script/")?.to_string();
                        Some((lang, serde_json::from_value(o["data"].clone()).ok()?))
                    })
                    .collect(),
                v["data"]["ops"].as_array().cloned().unwrap_or_default(),
            ),
            _ => Event::Other,
        })
    }
}

/// The clean layers an upscale of the clean view flattened into the base, and when.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct InBase {
    #[serde(default)]
    pub at: u64,
    #[serde(default)]
    pub names: Vec<String>,
}

/// `api/page`: a page's state as its steps read it (the fields the app reads).
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct PageData {
    /// Layers on the open page now, by group: what the editor has, ahead of what the server said when the page was read.
    #[serde(skip)]
    pub live: std::collections::HashMap<String, usize>,
    pub status: Option<PageStatus>,
    pub raw_size: Option<[u32; 2]>,
    pub up_size: Option<[u32; 2]>,
    /// `upscale`, `upscale_clean`, `resize`, `raw`.
    #[serde(default)]
    pub base_source: Option<String>,
    /// What the base holds of the page's cleaning (`upscale_clean`).
    #[serde(default)]
    pub in_base: InBase,
    /// Fragments the clean left for Manga LaMa.
    #[serde(default)]
    pub redraw: Vec<Value>,
    #[serde(default)]
    pub layers: Option<Layers>,
    /// The signature of the pixels of the raw, the upscale and the clean view (a picture changed: another one).
    #[serde(default)]
    pub views: Value,
    #[serde(default)]
    pub notes: Vec<Note>,
    /// Approvals by step (`up`, `clean`, a language).
    #[serde(default)]
    pub reviews: BTreeMap<String, String>,
    /// The page's versions, the newest first.
    #[serde(default)]
    pub history: Vec<HistoryEntry>,
    /// The page's marked texts (`fragments`), or null.
    #[serde(default)]
    pub mask: Value,
    /// What Escalar con IA starts with (`scale`, `saved`), or null.
    #[serde(default)]
    pub upscale: Value,
    /// What the work upscales, its owner's decision.
    #[serde(default)]
    pub escalado: Escalado,
    /// Its text masks (masks.rs).
    #[serde(default)]
    pub masks: Vec<crate::masks::TextMask>,
}

/// What a work upscales on its pages (projectcfg.rs Escalado): decided by its owner, refused anywhere else by the server.
#[derive(Debug, Clone, Copy, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum EscaladoOf {
    #[default]
    No,
    Raw,
    Clean,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct Escalado {
    #[serde(default)]
    pub of: EscaladoOf,
    /// 2 or 4.
    #[serde(default)]
    pub scale: u64,
    /// The model it's made with (`""`: by the page).
    #[serde(default)]
    pub model: String,
}

impl Escalado {
    pub fn scale(&self) -> u64 {
        if self.scale == 4 { 4 } else { 2 }
    }
}

/// A page bigger than its raw: of what (`raw`, `clean`) and how many times.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct Scaled {
    #[serde(default)]
    pub from: String,
    #[serde(default)]
    pub times: f64,
}

impl Scaled {
    /// "2x", "1,5x".
    pub fn short(&self) -> String {
        crate::flow::times_short(self.times)
    }
}

/// A version of the page's PSD (`psd@<ms>@<by>[@<groups>]`).
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct HistoryEntry {
    pub id: String,
    #[serde(default)]
    pub at: u64,
    #[serde(default)]
    pub by: String,
    /// `by` in words, from the server: an account's name, an agent's.
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct Layers {
    #[serde(default)]
    pub groups: BTreeMap<String, Group>,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct Group {
    #[serde(default)]
    pub children: Vec<Value>,
}

impl PageData {
    /// The layers a group of its PSD has (`clean`, `lang_es`).
    pub fn count(&self, group: &str) -> usize {
        if let Some(n) = self.live.get(group) {
            return *n;
        }
        self.layers.as_ref().and_then(|l| l.groups.get(group)).map(|g| g.children.len()).unwrap_or(0)
    }

    pub fn approved(&self, rev: &str) -> bool {
        self.reviews.get(rev).is_some_and(|r| r == "approved")
    }

    /// The families its texts use (of the page's `lang_*` groups): what its documents wait for.
    pub fn text_fonts(&self) -> Vec<String> {
        let mut out: Vec<String> = vec![];
        for (g, v) in self.layers.iter().flat_map(|l| l.groups.iter()) {
            if g.starts_with("lang_") {
                for f in v.children.iter().filter_map(|c| c["style"]["font"].as_str()).map(str::trim).filter(|f| !f.is_empty()) {
                    if !out.iter().any(|x| x == f) {
                        out.push(f.to_string());
                    }
                }
            }
        }
        out
    }

    /// The page's size, as its documents will have it.
    pub fn page_size(&self) -> Option<[u32; 2]> {
        self.up_size.or(self.raw_size)
    }

    /// The base was made by an upscale (bigger than the raw, or said so).
    pub fn real_up(&self) -> bool {
        let up = self.status.as_ref().is_some_and(|s| s.up != Stage::Missing);
        let bigger = matches!((self.raw_size, self.up_size), (Some(r), Some(u)) if u[0] as f32 > r[0] as f32 * 1.01);
        up && self.base_source.as_deref().map_or(bigger, |s| s == "upscale" || s == "upscale_clean")
    }
}

#[derive(Debug, Clone, Copy, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum NoteStatus {
    #[default]
    Open,
    Done,
    Dismissed,
}

/// A comment on a page (store.rs Note).
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct Note {
    pub id: String,
    #[serde(default)]
    pub layer: String,
    /// The step it is about (`base`, `clean`, `texts`, `tr:en`, `review`); older notes have none.
    #[serde(default)]
    pub step: String,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub status: NoteStatus,
    /// What was done about it.
    #[serde(default)]
    pub reply: String,
    /// Its box on the page: fractions x, y, w, h.
    #[serde(default)]
    pub rect: Option<[f64; 4]>,
    /// `human`, `ai`, `check`, `ai-review`, an agent.
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub severity: String,
    #[serde(default)]
    pub created: u64,
}

/// A guion entry as the server links it (script.rs view).
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct ScriptEntry {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub tag: String,
    #[serde(default)]
    pub text: String,
    /// The item it is (or will be) lettered in.
    pub n: Option<u64>,
    /// The text layer placed from it.
    pub layer: Option<String>,
    /// A person changed that layer's style by hand (else it's as a tool lettered it).
    #[serde(default)]
    pub styled: bool,
    /// Why it is not lettered, the room its item has, a text longer than it.
    pub why: Option<String>,
    pub room: Option<String>,
    pub long: Option<String>,
    /// The item it is pinned to: never in the guion's text, the editor's gutter shows it.
    pub item: Option<u64>,
    /// Someone changed its text's words on the page: it doesn't follow the entry.
    #[serde(default)]
    pub edited: bool,
    /// Those words, when they differ from the entry's.
    pub layer_text: Option<String>,
}

/// A write's guess: texts that took new words (script.rs Guessed).
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct Relinked {
    #[serde(default)]
    pub texts: usize,
    #[serde(default)]
    pub step: String,
    /// The version its Deshacer works from.
    pub undo: Option<u64>,
}

/// An item of the page as the guion sees it: the room it has at the raw's size.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct ScriptItem {
    #[serde(default)]
    pub n: u64,
    pub room: Option<Room>,
    /// Its box in the page's px `[x, y, w, h]`.
    #[serde(default, rename = "box")]
    pub bx: Option<[f64; 4]>,
    #[serde(default)]
    pub kind: String,
}

/// Lines × letters a line an item holds at the raw's size (script.rs Room).
#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq)]
pub struct Room {
    pub lines: u64,
    pub chars: u64,
}

/// `api/page/script`: the page's guion in one language.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct ScriptView {
    pub text: Option<String>,
    #[serde(default)]
    pub version: u64,
    pub base_version: Option<u64>,
    #[serde(default)]
    pub by: String,
    #[serde(default)]
    pub entries: Vec<ScriptEntry>,
    #[serde(default)]
    pub items: Vec<ScriptItem>,
    pub notice: Option<Value>,
    pub relinked: Option<Relinked>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct TagStroke {
    #[serde(default)]
    pub color: String,
    #[serde(default)]
    pub width: f32,
}

fn tag_size_auto() -> Value {
    Value::String("auto".into())
}

/// A tag of the work's Fuentes (script.rs Tag).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Tag {
    pub name: String,
    #[serde(default)]
    pub role: String,
    /// Its font file under the fonts folder.
    #[serde(default)]
    pub font: String,
    /// "auto" (like the raw's letters) or pt.
    #[serde(default = "tag_size_auto")]
    pub size: Value,
    #[serde(default)]
    pub color: String,
    #[serde(default)]
    pub stroke: TagStroke,
    /// Its fill when it isn't `color`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gradient: Option<crate::textstyle::Gradient>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shadow: Option<crate::textstyle::Shadow>,
    /// A second outline past the first (its width beyond it), an outer glow, the text's opacity (0 to 100, none: whole) and
    /// its letters one under another (textstyle.rs Extra).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stroke2: Option<crate::textstyle::Stroke>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub glow: Option<crate::textstyle::Glow>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opacity: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vertical: Option<bool>,
    #[serde(default)]
    pub align: String,
    #[serde(default)]
    pub case: String,
    #[serde(default)]
    pub italic: bool,
    #[serde(default)]
    pub bold: bool,
    /// Its font is its role's, not chosen for it (script.rs). Goes when someone picks one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub soft_font: Option<bool>,
    /// What it is for, what to mind when using it, a file to take when its font lacks a letter (script.rs).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback: Option<String>,
    /// Someone saved a look in it: lettering and review take its colour, outline and effects over the raw's (script.rs).
    /// The server sets it only when it's sent: `put_tags` sends it for a tag whose look a person changed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub look: Option<bool>,
}

/// A tag's change that says more than its font, size and setting (its colour, outline, effects): a look a person saved,
/// from now on said over the raw's.
pub fn change_is_look(style: &Value) -> bool {
    style.as_object().is_some_and(|o| o.keys().any(|k| !["font", "fontStyle", "size", "align", "caps", "leading", "from"].contains(&k.as_str())))
}

/// The page's review as the agents measure it (page.py review): a verdict, and each item with its problems.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct Review {
    #[serde(default)]
    pub verdict: String,
    #[serde(default)]
    pub items: Vec<ReviewItem>,
    /// The page's own problems (alike texts lettered apart, drawing erased, a rejected item's letters left).
    #[serde(default)]
    pub page: Vec<Problem>,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct ReviewItem {
    #[serde(default)]
    pub n: u64,
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub problems: Vec<Problem>,
    #[serde(default)]
    pub measures: serde_json::Map<String, Value>,
    /// Its text box, raw px `[x0, y0, x1, y1]` (where Revisión takes the canvas).
    #[serde(default, rename = "box")]
    pub bx: Option<[f64; 4]>,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct Problem {
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub why: String,
    #[serde(default)]
    pub fix: String,
    #[serde(default)]
    pub severity: String,
    /// Said when this fix was given before and the item still has it.
    pub tried: Option<String>,
    /// A page problem's items.
    #[serde(default)]
    pub items: Vec<u64>,
}

/// An outside agent on a page (agentapi.rs Session).
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct AgentSession {
    pub token: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub key: String,
    #[serde(default)]
    pub paused: bool,
    #[serde(default)]
    pub stopped: bool,
    #[serde(default)]
    pub last: u64,
    /// The link's id: the agent, the same on every page.
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub harness: String,
    #[serde(default)]
    pub calls: u64,
    #[serde(default)]
    pub what: String,
    #[serde(default)]
    pub verdict: String,
    /// Who made its token.
    #[serde(default)]
    pub by: String,
    /// What its token may do, in words.
    #[serde(default)]
    pub scope: String,
    /// Its first call on this page (ms).
    #[serde(default)]
    pub since: u64,
}

/// An outside agent's question to the person, with its options (agentapi/ask.rs).
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct AgentAsk {
    #[serde(default)]
    pub id: u64,
    #[serde(default)]
    pub question: String,
    #[serde(default)]
    pub options: Vec<String>,
    #[serde(default)]
    pub cautious: usize,
    /// waiting | answered | timed_out
    #[serde(default)]
    pub state: String,
    #[serde(default)]
    pub choice: Option<usize>,
    #[serde(default)]
    pub by: Option<String>,
    /// Until when it waits (ms): then the cautious option holds.
    #[serde(default)]
    pub until: u64,
    /// Where it shows: `work/chapter/page`, or the work.
    #[serde(default)]
    pub key: String,
    /// The Traducir con IA review it's about: the card offers Revisar glosario on it.
    #[serde(default)]
    pub review: Option<u64>,
    /// Relleno generativo's squares it asks about (raw px): the card shows each on the page.
    #[serde(default)]
    pub squares: Vec<[f64; 4]>,
}

/// One call of an outside agent, as it starts and ends (`kind` call), or where it looks (`kind` where).
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct AgentCall {
    #[serde(default)]
    pub token: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub id: u64,
    /// run, ok, bad, denied.
    #[serde(default)]
    pub state: String,
    #[serde(default)]
    pub what: String,
    /// A denied call: the words of what its token lacks.
    #[serde(default)]
    pub lacks: String,
    /// A denied call: the permissions its token lacks.
    #[serde(default)]
    pub denied: Vec<String>,
    #[serde(default)]
    pub ms: u64,
    #[serde(default)]
    pub at: u64,
    #[serde(default)]
    pub verdict: Option<String>,
    /// The zone it is about (raw px), when it names one.
    #[serde(default, rename = "box")]
    pub zone: Option<Vec<f64>>,
    /// What it said when it ended (`kind` done).
    #[serde(default)]
    pub said: Option<String>,
    /// The call's end brings a picture: `seen` (what it got), `change` (a before and an after).
    #[serde(default)]
    pub shot: Option<String>,
    /// The first words of what the call writes.
    #[serde(default)]
    pub says: Option<String>,
    /// Its job was cancelled: `bad` to an older app, no failure here.
    #[serde(default)]
    pub canceled: bool,
    /// A question to the person (`kind` ask, answered).
    #[serde(default)]
    pub ask: Option<Box<AgentAsk>>,
    /// Fragments of the work still waiting for Manga LaMa when it ended.
    #[serde(default)]
    pub waiting: u64,
}

impl AgentCall {
    /// The agent behind it (its sessions are one per page: `<agent id>|<page>`).
    pub fn agent(&self) -> &str {
        self.token.split('|').next().unwrap_or("")
    }
}

/// Server-sent events from a byte stream that arrives in pieces: complete events out, the rest kept for the next piece.
#[derive(Default)]
pub struct SseParser {
    buf: String,
}

impl SseParser {
    pub fn push(&mut self, chunk: &[u8]) -> Vec<String> {
        self.buf.push_str(&String::from_utf8_lossy(chunk).replace("\r\n", "\n"));
        let mut out = vec![];
        while let Some(end) = self.buf.find("\n\n") {
            let block: String = self.buf.drain(..end + 2).collect();
            let data: Vec<&str> = block.lines().filter_map(|l| l.strip_prefix("data:")).map(|d| d.strip_prefix(' ').unwrap_or(d)).collect();
            if !data.is_empty() {
                out.push(data.join("\n"));
            }
        }
        out
    }
}

/// The session cookie a sign-in answer sets (`vs_session=...`), as sent back.
pub fn session_cookie<'a>(set_cookies: impl IntoIterator<Item = &'a str>) -> Option<String> {
    set_cookies.into_iter().find_map(|c| {
        let pair = c.split(';').next()?.trim();
        let (k, v) = pair.split_once('=')?;
        (k == "vs_session" && !v.is_empty()).then(|| pair.to_string())
    })
}

/// A page's picture: `layer` raw, clean or a language; `w` its width (0: full size); `v` its version (the page's stamp).
pub fn img_path(p: &str, ch: &str, pg: &str, layer: &str, w: u32, v: u64) -> (String, Vec<(&'static str, String)>) {
    img_path_of(p, ch, pg, layer, w, &v.to_string())
}

/// The same, `v` whatever says which picture it is (the page's stamp, the signature of its pixels).
pub fn img_path_of(p: &str, ch: &str, pg: &str, layer: &str, w: u32, v: &str) -> (String, Vec<(&'static str, String)>) {
    let q =
        vec![("p", p.to_string()), ("ch", ch.to_string()), ("pg", pg.to_string()), ("layer", layer.to_string()), ("w", w.to_string()), ("v", v.to_string())];
    ("img".to_string(), q)
}

/// The app's server and its session. Cheap to clone: every call runs on its own task.
#[derive(Clone)]
pub struct Client {
    base: String,
    http: reqwest::Client,
    /// `name=value` of the session cookie (desktop only).
    session: Arc<Mutex<Option<String>>>,
}

/// The connections: a server that doesn't take one in 15 s isn't there, and an idle one is checked every 30 s, so a
/// connection the way dropped (a server restarted, the PC's network changed) fails instead of holding a call for ever.
/// No time limit on a whole call here: the events' stream and the downloads last as long as they last.
#[cfg(not(target_arch = "wasm32"))]
fn http() -> reqwest::Client {
    reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(15))
        .tcp_keepalive(std::time::Duration::from_secs(30))
        .build()
        .unwrap_or_default()
}

#[cfg(target_arch = "wasm32")]
fn http() -> reqwest::Client {
    reqwest::Client::new()
}

/// How long a save in the queue (texts' ops, a retouch) may take before it counts as not sent and goes again: one that
/// never answered held the queue, «Sin guardar: se enviará al volver la conexión» on screen while everything else
/// worked (2026-11-12). A retouch carries two pictures of the page, so more.
pub const OPS_FOR: std::time::Duration = std::time::Duration::from_secs(if cfg!(test) { 2 } else { 60 });
pub const RETOUCH_FOR: std::time::Duration = std::time::Duration::from_secs(300);

/// A save of the queue with its time limit (the browser has none of its own to set).
#[cfg(not(target_arch = "wasm32"))]
fn limited(r: reqwest::RequestBuilder, d: std::time::Duration) -> reqwest::RequestBuilder {
    r.timeout(d)
}

#[cfg(target_arch = "wasm32")]
fn limited(r: reqwest::RequestBuilder, _d: std::time::Duration) -> reqwest::RequestBuilder {
    r
}

impl Client {
    /// `base`: the server's address with its prefix (`https://capichan.com/capikoma`).
    pub fn new(base: &str, session: Option<String>) -> Client {
        Client { base: base.trim_end_matches('/').to_string(), http: http(), session: Arc::new(Mutex::new(session)) }
    }

    pub fn base(&self) -> &str {
        &self.base
    }

    pub fn session(&self) -> Option<String> {
        self.session.lock().unwrap().clone()
    }

    pub fn url(&self, path: &str, query: &[(&str, String)]) -> String {
        let mut u = format!("{}/{}", self.base, path.trim_start_matches('/'));
        for (i, (k, v)) in query.iter().enumerate() {
            u.push(if i == 0 { '?' } else { '&' });
            u.push_str(k);
            u.push('=');
            u.push_str(&encode(v));
        }
        u
    }

    fn req(&self, method: reqwest::Method, url: &str) -> reqwest::RequestBuilder {
        let mut r = self.http.request(method, url);
        // (the session goes only to its server: an account's photo may live elsewhere)
        if let Some(c) = self.session().filter(|_| url.starts_with(self.base())) {
            r = r.header("cookie", c);
        }
        // (its version, to its server: one that no longer serves it says so, `UPDATE_APP`)
        if url.starts_with(self.base()) {
            r = r.header("x-capikoma-app", crate::version());
        }
        r
    }

    async fn send(&self, r: reqwest::RequestBuilder) -> Res<reqwest::Response> {
        let at = web_time::Instant::now();
        let res = r.send().await.inspect_err(|_| crate::telemetry::server_reply(at, false)).map_err(ApiError::net)?;
        let status = res.status().as_u16();
        crate::telemetry::server_reply(at, status < 500);
        if (200..300).contains(&status) {
            return Ok(res);
        }
        let body = res.bytes().await.unwrap_or_default();
        Err(ApiError::from_body(status, &body))
    }

    async fn get<T: serde::de::DeserializeOwned>(&self, path: &str, query: &[(&str, String)]) -> Res<T> {
        let url = self.url(path, query);
        let read = || async { self.send(self.req(reqwest::Method::GET, &url)).await?.bytes().await.map_err(ApiError::net) };
        // (a read cut on the way is asked once more: the owner's PC had answers cut short a few times an hour, 173
        // «api decode eof» in two days, each one an error on screen for a list that came whole a moment later)
        let bytes = match read().await {
            Err(e) if e.status == 0 => {
                crate::app::wait_ms(400).await;
                read().await?
            }
            r => r?,
        };
        serde_json::from_slice(&bytes).map_err(|e| ApiError { status: 200, error: format!("respuesta inesperada: {e}"), left: 0 })
    }

    async fn post(&self, path: &str, body: &Value) -> Res<reqwest::Response> {
        self.send(self.req(reqwest::Method::POST, &self.url(path, &[])).json(body)).await
    }

    async fn post_json<T: serde::de::DeserializeOwned>(&self, path: &str, query: &[(&str, String)], body: &Value) -> Res<T> {
        let res = self.send(self.req(reqwest::Method::POST, &self.url(path, query)).json(body)).await?;
        let bytes = res.bytes().await.map_err(ApiError::net)?;
        serde_json::from_slice(&bytes).map_err(|e| ApiError { status: 200, error: format!("respuesta inesperada: {e}"), left: 0 })
    }

    /// A call of «Subir a Capibara» (`api/publish/*`, publish.rs), its answer as the server gives it.
    pub async fn publish(&self, call: &crate::publish::Call, query: &[(&str, String)], body: &Value) -> Res<Value> {
        use crate::publish::Call;
        match call {
            Call::Works => self.get("api/publish/works", query).await,
            Call::Plan => self.get("api/publish/plan", query).await,
            Call::Status => self.get("api/publish/status", query).await,
            Call::Save => {
                let res = self.send(self.req(reqwest::Method::PUT, &self.url("api/publish/plan", query)).json(body)).await?;
                let bytes = res.bytes().await.map_err(ApiError::net)?;
                serde_json::from_slice(&bytes).map_err(|e| ApiError { status: 200, error: format!("respuesta inesperada: {e}"), left: 0 })
            }
            Call::Upload => self.post_json("api/publish/upload", query, body).await,
            Call::Replace(_) => self.post_json("api/publish/replace", query, body).await,
            Call::Stop => self.post_json("api/publish/stop", query, body).await,
            Call::Queue => self.get("api/publish/queue", query).await,
            Call::QueueOp(..) => self.post_json("api/publish/queue", query, body).await,
            Call::Publish(notify) => {
                let mut q = query.to_vec();
                q.push(("notify", notify.to_string()));
                self.post_json("api/publish/publish", &q, body).await
            }
        }
    }

    /// A new work (`api/projects`): its id back.
    pub async fn create_work(&self, w: &NewWork) -> Res<String> {
        let v: Value = self.post_json("api/projects", &[], &serde_json::to_value(w).unwrap_or(Value::Null)).await?;
        v["id"].as_str().map(str::to_string).ok_or_else(|| ApiError { status: 200, error: "respuesta inesperada: sin id".into(), left: 0 })
    }

    /// A work's title (what Capikoma shows; its folder and links stay).
    pub async fn rename_work(&self, p: &str, title: &str) -> Res<()> {
        self.post_json::<Value>("api/project/title", &[("p", p.to_string())], &serde_json::json!({"title": title})).await.map(|_| ())
    }

    /// A work to the server's trash.
    pub async fn delete_work(&self, p: &str) -> Res<()> {
        self.post_json::<Value>("api/project/delete", &[("p", p.to_string())], &serde_json::json!({})).await.map(|_| ())
    }

    pub async fn rename_chapter(&self, p: &str, ch: &str, to: &str) -> Res<()> {
        self.post_json::<Value>("api/chapter/rename", &[("p", p.to_string()), ("ch", ch.to_string())], &serde_json::json!({"to": to})).await.map(|_| ())
    }

    pub async fn delete_chapter(&self, p: &str, ch: &str) -> Res<()> {
        self.post_json::<Value>("api/chapter/delete", &[("p", p.to_string()), ("ch", ch.to_string())], &serde_json::json!({})).await.map(|_| ())
    }

    /// A chapter made to upload its pages into (`mode`: `new`, `add` one the work has with its pages kept, `replace`
    /// one the work has with its pages to the trash): the pages it has.
    pub async fn import_chapter(&self, p: &str, ch: &str, mode: &str) -> Res<Vec<String>> {
        let q = [("p", p.to_string()), ("ch", ch.to_string())];
        let b = serde_json::json!({"mode": mode, "upscaled": false});
        let v: Value = self.post_json("api/chapter/import", &q, &b).await?;
        Ok(v["pages"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default())
    }

    /// An empty folder in a work, to put chapters in (organize.rs).
    pub async fn new_folder(&self, p: &str, path: &str) -> Res<()> {
        self.post_json::<Value>("api/folder/new", &[("p", p.to_string())], &serde_json::json!({"path": path})).await.map(|_| ())
    }

    /// A folder and its chapters to the work's trash.
    pub async fn delete_folder(&self, p: &str, path: &str) -> Res<()> {
        self.post_json::<Value>("api/folder/delete", &[("p", p.to_string())], &serde_json::json!({"path": path})).await.map(|_| ())
    }

    /// A folder renamed or moved: its chapters go with it.
    pub async fn move_folder(&self, p: &str, path: &str, to: &str) -> Res<()> {
        self.post_json::<Value>("api/folder/rename", &[("p", p.to_string())], &serde_json::json!({"path": path, "to": to})).await.map(|_| ())
    }

    /// A work archived (out of every list, its files kept) or brought back.
    pub async fn archive_work(&self, p: &str, archived: bool) -> Res<()> {
        self.post_json::<Value>("api/project/archive", &[("p", p.to_string())], &serde_json::json!({"archived": archived})).await.map(|_| ())
    }

    pub async fn archived(&self) -> Res<Vec<Archived>> {
        self.get("api/projects/archived", &[]).await
    }

    /// A chapter's pages in this order.
    /// Pages of a chapter moved to another (made when new): every file, note and approval with them.
    pub async fn move_pages(&self, p: &str, ch: &str, pages: &[String], to: &str) -> Res<Vec<String>> {
        let url = self.url("api/pages/move", &[("p", p.to_string()), ("ch", ch.to_string())]);
        let b = serde_json::to_vec(&serde_json::json!({"pages": pages, "to": to})).unwrap_or_default();
        let res = self.send(self.req(reqwest::Method::POST, &url).header("content-type", "application/json").body(b)).await?;
        let v: Value = res.json().await.map_err(ApiError::net)?;
        Ok(v["moved"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(str::to_string)).collect())
    }

    pub async fn chapter_order(&self, p: &str, ch: &str, pages: &[String]) -> Res<()> {
        let url = self.url("api/chapter/order", &[("p", p.to_string()), ("ch", ch.to_string())]);
        let b = serde_json::to_vec(&serde_json::json!({"pages": pages})).unwrap_or_default();
        self.send(self.req(reqwest::Method::PUT, &url).header("content-type", "application/json").body(b)).await.map(|_| ())
    }

    /// A step taken off a page (`text` of `lang`, `clean`, `upscale`): one job; the page before it stays in Versiones.
    pub async fn page_clear(&self, p: &str, ch: &str, pg: &str, what: &str, lang: &str) -> Res<()> {
        let q = [("p", p.to_string()), ("ch", ch.to_string()), ("pg", pg.to_string())];
        self.post_json::<Value>("api/page/clear", &q, &serde_json::json!({"what": what, "lang": lang})).await.map(|_| ())
    }

    /// An image (JPG, PNG or WebP) as a page's raw: the old one to the work's trash, the page's base made of the new one.
    pub async fn page_raw(&self, p: &str, ch: &str, pg: &str, bytes: Vec<u8>) -> Res<()> {
        let url = self.url("api/page/raw", &Self::pq(p, ch, pg));
        self.send(self.req(reqwest::Method::PUT, &url).body(bytes)).await.map(|_| ())
    }

    /// A page and what was made from it to the work's trash.
    pub async fn delete_page(&self, p: &str, ch: &str, pg: &str) -> Res<()> {
        let q = [("p", p.to_string()), ("ch", ch.to_string()), ("pg", pg.to_string())];
        self.post_json::<Value>("api/page/delete", &q, &serde_json::json!({})).await.map(|_| ())
    }

    /// One page's image (JPG, PNG or WebP) into a chapter being imported. `retry`: this same upload again, its answer
    /// didn't come. -> the name the server gave it (the one asked, or with " (2)" when the chapter has that).
    pub async fn put_page(&self, p: &str, ch: &str, pg: &str, bytes: Vec<u8>, retry: bool) -> Res<String> {
        let mut q = vec![("p", p.to_string()), ("ch", ch.to_string()), ("pg", pg.to_string())];
        if retry {
            q.push(("retry", "true".to_string()));
        }
        let url = self.url("api/chapter/page", &q);
        let r = self.send(self.req(reqwest::Method::PUT, &url).header("content-type", "application/octet-stream").body(bytes)).await?;
        let v: Value = r.json().await.unwrap_or_default();
        Ok(v["page"].as_str().unwrap_or(pg).to_string())
    }

    pub async fn me(&self) -> Res<Me> {
        self.get("api/auth/me", &[]).await
    }

    /// Asks for a sign-in code for an email or username. The server decides the way: an email no Capibara account signed
    /// in with gets a Capikoma code, the rest go to Capibara (which answers the same either way); `capibara` sends it to
    /// Capibara whatever the email. -> the way taken (`capikoma` or `capibara`).
    pub async fn login_code(&self, who: &str, capibara: bool) -> Res<String> {
        let res = self.post("api/login/code", &serde_json::json!({"identificador": who, "capibara": capibara})).await?;
        let v: Value = res.json().await.unwrap_or_default();
        Ok(v["way"].as_str().unwrap_or("capibara").to_string())
    }

    /// The code typed back: the session opens. Errors in Capibara's words (`codigo_invalido`, what it said) or ours.
    pub async fn login_verify(&self, who: &str, code: &str, capibara: bool) -> Res<()> {
        let res = self.post("api/login/verify", &serde_json::json!({"identificador": who, "codigo": code, "capibara": capibara})).await?;
        let set = res.headers().get_all("set-cookie").iter().filter_map(|v| v.to_str().ok()).map(str::to_string).collect::<Vec<_>>();
        if let Some(c) = session_cookie(set.iter().map(String::as_str)) {
            *self.session.lock().unwrap() = Some(c);
        }
        Ok(())
    }

    /// A new Group named `name`, the person its owner and on it now. -> the person's scans and Groups, as `api/scans`.
    pub async fn new_group(&self, name: &str) -> Res<ScanList> {
        self.post_json("api/groups", &[], &serde_json::json!({"nombre": name})).await
    }

    /// A Group as the person sees it.
    pub async fn group(&self, id: u64) -> Res<GroupInfo> {
        self.get(&format!("api/groups/{id}"), &[]).await
    }

    /// The Group's link (`correo` empty) or an invitation mailed to `correo`. -> the Group.
    pub async fn group_invite(&self, id: u64, correo: &str) -> Res<GroupInfo> {
        self.post_json(&format!("api/groups/{id}/invites"), &[], &serde_json::json!({"correo": correo})).await
    }

    async fn group_call<T: serde::de::DeserializeOwned>(&self, method: reqwest::Method, path: &str, body: &Value) -> Res<T> {
        let res = self.send(self.req(method, &self.url(path, &[])).json(body)).await?;
        let bytes = res.bytes().await.map_err(ApiError::net)?;
        serde_json::from_slice(&bytes).map_err(|e| ApiError { status: 200, error: format!("respuesta inesperada: {e}"), left: 0 })
    }

    /// An invitation taken back. -> the Group.
    pub async fn group_revoke(&self, id: u64, invite: u64) -> Res<GroupInfo> {
        self.group_call(reqwest::Method::DELETE, &format!("api/groups/{id}/invites/{invite}"), &Value::Null).await
    }

    /// What a member may do, set by the owner. -> the Group.
    pub async fn group_member(&self, id: u64, user: u64, usar: bool, gastar: bool, invitar: bool) -> Res<GroupInfo> {
        self.group_call(reqwest::Method::PUT, &format!("api/groups/{id}/members/{user}"), &serde_json::json!({"usar": usar, "gastar": gastar, "invitar": invitar})).await
    }

    /// A member removed by the owner. -> the Group.
    pub async fn group_remove(&self, id: u64, user: u64) -> Res<GroupInfo> {
        self.group_call(reqwest::Method::DELETE, &format!("api/groups/{id}/members/{user}"), &Value::Null).await
    }

    /// The person leaves Group `id` (`me`: their account). -> their scans and Groups.
    pub async fn group_leave(&self, id: u64, me: u64) -> Res<ScanList> {
        self.group_call(reqwest::Method::DELETE, &format!("api/groups/{id}/members/{me}"), &Value::Null).await
    }

    /// The person joins with an invitation's link (or its token). -> their scans and Groups, on that one.
    pub async fn join_group(&self, invitation: &str) -> Res<ScanList> {
        self.post_json("api/groups/join", &[], &serde_json::json!({"invitacion": invitation})).await
    }

    /// The person's scans, fresh (`api/scans`).
    pub async fn scans(&self) -> Res<ScanList> {
        self.get("api/scans", &[]).await
    }

    /// Facturación del scan.
    pub async fn billing(&self, scan: i64) -> Res<Billing> {
        // (the days are the person's own: the server groups them by this offset)
        self.get("api/billing", &[("scan", scan.to_string()), ("tz", (crate::billing::local_offset_secs() / 60).to_string())]).await
    }

    /// The scan the person works on, remembered on the server.
    pub async fn set_scan(&self, id: i64) -> Res<ScanList> {
        let v: Value = self.post_json("api/scan", &[], &serde_json::json!({"id": id})).await?;
        serde_json::from_value(v).map_err(|e| ApiError { status: 500, error: e.to_string(), left: 0 })
    }

    pub async fn set_name(&self, name: &str) -> Res<()> {
        self.post("api/me", &serde_json::json!({"username": name})).await.map(|_| ())
    }

    pub async fn logout(&self) -> Res<()> {
        let r = self.post("api/logout", &serde_json::json!({})).await.map(|_| ());
        *self.session.lock().unwrap() = None;
        r
    }

    pub async fn works(&self) -> Res<Vec<Work>> {
        self.get("api/projects", &[]).await
    }

    /// Every work the person may open, of all their scans (the move to the PC brings them all).
    pub async fn works_all(&self) -> Res<Vec<Work>> {
        self.get("api/projects", &[("all", "true".to_string())]).await
    }

    /// On Capikoma on this PC: a work told the scan it is of.
    pub async fn koma_set_scan(&self, p: &str, scan: i64) -> Res<serde_json::Value> {
        self.post_json("api/koma/scan", &[("p", p.to_string()), ("scan", scan.to_string())], &serde_json::json!({})).await
    }

    pub async fn project(&self, p: &str) -> Res<Project> {
        self.get("api/project", &[("p", p.to_string())]).await
    }

    pub async fn chapter(&self, p: &str, ch: &str) -> Res<Chapter> {
        self.get("api/chapter", &[("p", p.to_string()), ("ch", ch.to_string())]).await
    }

    /// How long the server takes to answer (`api/auth/me`, the lightest call every server has), in ms.
    pub async fn ping(&self) -> Res<u32> {
        let t = web_time::Instant::now();
        self.send(self.req(reqwest::Method::GET, &self.url("api/auth/me", &[]))).await?;
        Ok(t.elapsed().as_millis().min(u32::MAX as u128) as u32)
    }

    /// Where this app is (`api/presence`), as a web tab says it.
    pub async fn presence(&self, p: &crate::state::Place) -> Res<()> {
        let b = serde_json::json!({"tab": p.tab, "project": p.project, "chapter": p.chapter, "page": p.page, "step": p.step});
        self.post("api/presence", &b).await.map(|_| ())
    }

    /// A token for this PC's GPU worker, made by the signed-in account (shown once: kept by the worker).
    pub async fn new_gpu_token(&self, name: &str) -> Res<String> {
        let v: Value = self.post_json("api/gpu/tokens", &[], &serde_json::json!({"name": name})).await?;
        v["token"].as_str().map(str::to_string).ok_or_else(|| ApiError { status: 200, error: "el servidor no dio el token".into(), left: 0 })
    }

    /// A call of Configuración (config.rs): its JSON answer (null when it has none).
    pub async fn call(&self, c: &crate::config::Call) -> Res<Value> {
        use crate::config::Method;
        let m = match c.method {
            Method::Get => reqwest::Method::GET,
            Method::Post => reqwest::Method::POST,
            Method::Put => reqwest::Method::PUT,
            Method::Delete => reqwest::Method::DELETE,
        };
        let q: Vec<(&str, String)> = c.query.iter().map(|(k, v)| (*k, v.clone())).collect();
        let mut r = self.req(m, &self.url(&c.path, &q));
        if let Some(b) = &c.bytes {
            r = r.header("content-type", "application/octet-stream").body(b.clone());
        } else if let Some(t) = &c.text {
            r = r.header("content-type", "text/plain; charset=utf-8").body(t.clone());
        } else if let Some(b) = &c.body {
            r = r.json(b);
        }
        let bytes = self.send(r).await?.bytes().await.map_err(ApiError::net)?;
        if bytes.is_empty() {
            return Ok(Value::Null);
        }
        serde_json::from_slice(&bytes).map_err(|e| ApiError { status: 200, error: format!("respuesta inesperada: {e}"), left: 0 })
    }

    /// This app closes or signs out: it is gone at once for the others.
    pub async fn presence_leave(&self, tab: &str) -> Res<()> {
        self.post("api/presence", &serde_json::json!({"tab": tab, "leave": true})).await.map(|_| ())
    }

    pub async fn activity(&self) -> Res<Activity> {
        self.get("api/activity", &[]).await
    }

    fn pq(p: &str, ch: &str, pg: &str) -> Vec<(&'static str, String)> {
        vec![("p", p.to_string()), ("ch", ch.to_string()), ("pg", pg.to_string())]
    }

    /// `quiet`: the server makes nothing missing (the page is only read again).
    pub async fn page(&self, p: &str, ch: &str, pg: &str, quiet: bool) -> Res<PageData> {
        let mut q = Self::pq(p, ch, pg);
        if quiet {
            q.push(("quiet", "true".into()));
        }
        self.get("api/page", &q).await
    }

    pub async fn script(&self, p: &str, ch: &str, pg: &str, lang: &str) -> Res<ScriptView> {
        let mut q = Self::pq(p, ch, pg);
        q.push(("lang", lang.to_string()));
        self.get("api/page/script", &q).await
    }

    /// The guion written: `body` is `{text, base_version, placed, link}` (`base_version`: the version it was typed on;
    /// `placed`: entry id -> its layer "group/name", null to unlink it, a paste or its undo; `link`: links by hand), or
    /// `{undo}` to take back the write of that version.
    pub async fn put_script(&self, p: &str, ch: &str, pg: &str, lang: &str, body: &Value) -> Res<ScriptView> {
        let mut q = Self::pq(p, ch, pg);
        q.push(("lang", lang.to_string()));
        let url = self.url("api/page/script", &q);
        let res = self.send(self.req(reqwest::Method::PUT, &url).json(body)).await?;
        let bytes = res.bytes().await.map_err(ApiError::net)?;
        serde_json::from_slice(&bytes).map_err(|e| ApiError { status: 200, error: format!("respuesta inesperada: {e}"), left: 0 })
    }

    /// The work's tags replaced (the whole list); `rename`: (from, to) written in every guion of the work.
    /// `follow`: what changed in each tag, for its texts on the work's other pages than `except` (`chapter/page`).
    pub async fn put_tags(
        &self,
        p: &str,
        tags: &[Tag],
        rename: Option<(String, String)>,
        follow: Vec<(String, Value)>,
        except: &str,
        except_lang: &str,
    ) -> Res<()> {
        // (a tag whose colour, outline or effects a person changed: its look wins over the raw's from now on)
        let tags: Vec<Tag> = tags
            .iter()
            .map(|t| match follow.iter().any(|(name, style)| *name == t.name && change_is_look(style)) {
                true => Tag { look: Some(true), ..t.clone() },
                false => t.clone(),
            })
            .collect();
        let mut body = serde_json::json!({"tags": tags});
        if let Some((from, to)) = rename {
            body["rename"] = serde_json::json!({"from": from, "to": to});
        }
        if !follow.is_empty() {
            body["follow"] = follow.into_iter().map(|(tag, style)| serde_json::json!({"tag": tag, "style": style})).collect();
            body["follow_except"] = Value::String(except.to_string());
            body["follow_except_lang"] = Value::String(except_lang.to_string());
        }
        let url = self.url("api/project/tags", &[("p", p.to_string())]);
        self.send(self.req(reqwest::Method::PUT, &url).json(&body)).await.map(|_| ())
    }

    pub async fn tags(&self, p: &str) -> Res<Vec<Tag>> {
        let v: Value = self.get("api/project/tags", &[("p", p.to_string())]).await?;
        serde_json::from_value(v["tags"].clone()).map_err(|e| ApiError { status: 200, error: format!("respuesta inesperada: {e}"), left: 0 })
    }

    /// How many texts and pages say each of the work's tags.
    pub async fn tag_use(&self, p: &str) -> Res<std::collections::HashMap<String, (usize, usize)>> {
        let v: Value = self.get("api/project/tags/use", &[("p", p.to_string())]).await?;
        let of = |x: &Value, k: &str| x[k].as_u64().unwrap_or(0) as usize;
        Ok(v["use"].as_object().map(|o| o.iter().map(|(k, x)| (k.clone(), (of(x, "texts"), of(x, "pages")))).collect()).unwrap_or_default())
    }

    /// The library's fonts by file, each with its SHA-256.
    pub async fn font_shas(&self) -> Res<std::collections::HashMap<String, String>> {
        let v: Value = self.get("api/fonts/sha", &[]).await?;
        Ok(v["sha"].as_object().map(|o| o.iter().filter_map(|(k, x)| Some((k.clone(), x.as_str()?.to_string()))).collect()).unwrap_or_default())
    }

    /// A note's status or reply changed.
    pub async fn edit_note(&self, p: &str, id: &str, status: Option<NoteStatus>, reply: Option<&str>) -> Res<()> {
        let mut b = serde_json::json!({});
        if let Some(s) = status {
            b["status"] = serde_json::to_value(s).unwrap_or(Value::Null);
        }
        if let Some(r) = reply {
            b["reply"] = Value::String(r.to_string());
        }
        let url = self.url(&format!("api/notes/{}", encode(id)), &[("p", p.to_string())]);
        self.send(self.req(reqwest::Method::PATCH, &url).json(&b)).await.map(|_| ())
    }

    /// A comment's words.
    pub async fn note_text(&self, p: &str, id: &str, text: &str) -> Res<()> {
        let url = self.url(&format!("api/notes/{}", encode(id)), &[("p", p.to_string())]);
        self.send(self.req(reqwest::Method::PATCH, &url).json(&serde_json::json!({"text": text}))).await.map(|_| ())
    }

    pub async fn delete_note(&self, p: &str, id: &str) -> Res<()> {
        let url = self.url(&format!("api/notes/{}", encode(id)), &[("p", p.to_string())]);
        self.send(self.req(reqwest::Method::DELETE, &url)).await.map(|_| ())
    }

    /// A comment with its box on the page.
    #[allow(clippy::too_many_arguments)]
    pub async fn add_note(&self, p: &str, ch: &str, pg: &str, layer: &str, step: &str, rect: [f64; 4], text: &str) -> Res<()> {
        let b = serde_json::json!({"chapter": ch, "page": pg, "layer": layer, "step": step, "rect": rect, "text": text});
        self.post_json::<Value>("api/notes", &[("p", p.to_string())], &b).await.map(|_| ())
    }

    /// The page back to a version of its history, as a job.
    pub async fn restore_version(&self, p: &str, ch: &str, pg: &str, id: &str) -> Res<()> {
        let mut q = Self::pq(p, ch, pg);
        q.push(("id", id.to_string()));
        self.post_json::<Value>("api/history/restore", &q, &serde_json::json!({})).await.map(|_| ())
    }

    /// The page's upscale queued for a PC's worker (`only`: that one, by its token's id), its result the new base.
    /// `up`: the model, the content and the other options (`base::Choice::fields`).
    #[allow(clippy::too_many_arguments)]
    pub async fn upscale_page(&self, p: &str, ch: &str, pages: &[String], scale: u64, only: Option<&str>, clean: bool, up: &Value) -> Res<Value> {
        let mut b = serde_json::json!({"project": p, "chapter": ch, "pages": pages, "from": if clean { "clean" } else { "" }, "until": "upscale", "image": "worker", "model": "auto", "content": "auto", "scale": scale, "only": only.unwrap_or_default()});
        if let (Some(m), Some(o)) = (b.as_object_mut(), up.as_object()) {
            m.extend(o.clone());
        }
        self.post_json("api/ai/start", &[], &b).await
    }

    /// A work's rules (its glossary among them), as Configuración reads them.
    pub async fn rules(&self, p: &str) -> Res<Value> {
        self.get("api/project/rules", &[("p", p.to_string())]).await
    }

    /// What a page's raw really measures (`found`: null when it's what it says), read once on the server.
    pub async fn real_size(&self, p: &str, ch: &str, pg: &str) -> Res<Value> {
        self.get("api/page/real-size", &[("p", p.to_string()), ("ch", ch.to_string()), ("pg", pg.to_string())]).await
    }

    /// What Escalar con IA starts with on a work's pages.
    pub async fn save_upscale(&self, p: &str, body: &Value) -> Res<()> {
        self.send(self.req(reqwest::Method::PUT, &self.url("api/project/upscale", &[("p", p.to_string())])).json(body)).await.map(|_| ())
    }

    /// Usar la raw tal cual on every page of the chapter that isn't so already, each a job. -> how many.
    pub async fn raw_as_is_chapter(&self, p: &str, ch: &str) -> Res<usize> {
        let v = self.post_json::<Value>("api/chapter/raw_as_is", &[("p", p.to_string()), ("ch", ch.to_string())], &serde_json::json!({})).await?;
        Ok(v["jobs"].as_array().map_or(0, Vec::len))
    }

    /// An image made elsewhere (PNG) as the page's new base.
    pub async fn upload_base(&self, p: &str, ch: &str, pg: &str, png: Vec<u8>) -> Res<()> {
        let url = self.url("api/page/base", &Self::pq(p, ch, pg));
        self.send(self.req(reqwest::Method::POST, &url).header("content-type", "image/png").body(png)).await?;
        self.edit(p, ch, pg, &serde_json::json!([{"op": "rebase", "source": "cache"}])).await
    }

    /// A step approved (`state` approved) or not (None).
    pub async fn review(&self, p: &str, ch: &str, pg: &str, rev: &str, approved: bool) -> Res<()> {
        let b = serde_json::json!({"lang": rev, "state": if approved { Value::String("approved".into()) } else { Value::Null }});
        self.post_json::<Value>("api/review", &Self::pq(p, ch, pg), &b).await.map(|_| ())
    }

    /// A chapter's newest jobs.
    pub async fn chapter_jobs(&self, p: &str, ch: &str) -> Res<Vec<Job>> {
        let v: Value = self.get("api/jobs", &[("limit", "40".into()), ("project", p.to_string()), ("chapter", ch.to_string())]).await?;
        Ok(v["jobs"].as_array().into_iter().flatten().filter_map(|j| serde_json::from_value(j.clone()).ok()).collect())
    }

    /// A work's newest jobs (the tools' times).
    pub async fn work_jobs(&self, p: &str) -> Res<Vec<Job>> {
        let v: Value = self.get("api/jobs", &[("limit", "100".into()), ("project", p.to_string())]).await?;
        Ok(v["jobs"].as_array().into_iter().flatten().filter_map(|j| serde_json::from_value(j.clone()).ok()).collect())
    }

    /// What the Trabajos panel lists: everything active, and the newest of any state (the failures still worth showing
    /// are read from them).
    pub async fn job_lists(&self) -> Res<Vec<Job>> {
        let mut out = vec![];
        for state in ["active", ""] {
            let mut q = vec![("limit", "100".to_string())];
            if !state.is_empty() {
                q.push(("state", state.to_string()));
            }
            let v: Value = self.get("api/jobs", &q).await?;
            for j in v["jobs"].as_array().into_iter().flatten().filter_map(|j| serde_json::from_value::<Job>(j.clone()).ok()) {
                if !out.iter().any(|x: &Job| x.id == j.id) {
                    out.push(j);
                }
            }
        }
        Ok(out)
    }

    /// One job with its log.
    pub async fn job(&self, id: u64) -> Res<Job> {
        self.get(&format!("api/jobs/{id}"), &[]).await
    }

    /// `retry` or `cancel`.
    pub async fn job_action(&self, id: u64, what: &str) -> Res<()> {
        self.post_json::<Value>(&format!("api/jobs/{id}/{what}"), &[], &serde_json::json!({})).await.map(|_| ())
    }

    /// Operations on the page's PSD (`api/edit`), run as a job.
    pub async fn edit(&self, p: &str, ch: &str, pg: &str, ops: &Value) -> Res<()> {
        self.post_json::<Value>("api/edit", &Self::pq(p, ch, pg), &serde_json::json!({"ops": ops})).await.map(|_| ())
    }

    /// Live ops on the page (`api/page/ops`, docs/realtime.md): the others and the agents see them at once.
    pub async fn post_ops(&self, p: &str, ch: &str, pg: &str, ops: &Value) -> Res<()> {
        let body = serde_json::json!({"page": format!("{p}/{ch}/{pg}"), "ops": ops});
        let res = self.send(limited(self.req(reqwest::Method::POST, &self.url("api/page/ops", &Self::pq(p, ch, pg))).json(&body), OPS_FOR)).await?;
        res.bytes().await.map_err(ApiError::net).map(|_| ())
    }

    /// What the server says of Relleno generativo on this page (`api/page/genfill`): whether it's set up, its prices.
    pub async fn genfill_info(&self, p: &str, ch: &str, pg: &str) -> Res<crate::genfill::Info> {
        self.get("api/page/genfill", &Self::pq(p, ch, pg)).await
    }

    /// A square repainted (`api/page/genfill`): the picture at its exact size and what it charged.
    pub async fn genfill(&self, p: &str, ch: &str, pg: &str, body: &Value) -> Res<crate::genfill::Answer> {
        self.post_json("api/page/genfill", &Self::pq(p, ch, pg), body).await
    }

    /// What the server says of Regenerar con IA (`api/page/regen`): whether it's set up, its presets and models.
    pub async fn regen_info(&self, p: &str, ch: &str, pg: &str) -> Res<crate::regen::Info> {
        self.get("api/page/regen", &Self::pq(p, ch, pg)).await
    }

    /// The page regenerated (`api/page/regen`): the run started on the server, answered at once.
    pub async fn regen(&self, p: &str, ch: &str, pg: &str, body: &Value) -> Res<crate::regen::Answer> {
        self.post_json("api/page/regen", &Self::pq(p, ch, pg), body).await
    }

    /// A run of Regenerar con IA asked for (`api/page/regen/run`): still working, or its picture and what it charged.
    pub async fn regen_run(&self, p: &str, run: &str) -> Res<crate::regen::Answer> {
        self.get("api/page/regen/run", &[("p", p.to_string()), ("run", run.to_string())]).await
    }

    /// Buscar fuente on a zone of the page's base (src/fontfind.rs).
    pub async fn font_find(&self, p: &str, ch: &str, pg: &str, body: &Value) -> Res<crate::fontfind::Answer> {
        self.post_json("api/page/font-find", &Self::pq(p, ch, pg), body).await
    }

    /// Pipeline steps on the page (`api/run`: `translate:en`).
    pub async fn run_steps(&self, p: &str, ch: &str, pg: &str, steps: &[String]) -> Res<()> {
        self.post_json::<Value>("api/run", &Self::pq(p, ch, pg), &serde_json::json!({"steps": steps})).await.map(|_| ())
    }

    /// The page's review, measured now on the server (read only).
    pub async fn review_page(&self, p: &str, ch: &str, pg: &str) -> Res<Review> {
        self.post_json("api/agent/tool", &Self::pq(p, ch, pg), &serde_json::json!({"name": "review", "args": {}})).await
    }

    /// The outside agents on a page (`project/chapter/page`).
    /// Retouches of the clean view (`api/page/clean`, `id=retouch`): the view before them and after, both PNG; the
    /// server makes what changed a layer of the clean group.
    pub async fn clean_retouch(&self, p: &str, ch: &str, pg: &str, before: &[u8], after: &[u8], own: bool) -> Res<Value> {
        let mut q = Self::pq(p, ch, pg);
        q.push(("id", "retouch".to_string()));
        if own {
            q.push(("own", "1".to_string()));
        }
        let body = [before, after].concat();
        let req = self
            .req(reqwest::Method::POST, &self.url("api/page/clean", &q))
            .header("content-type", "application/octet-stream")
            .header("x-parts", format!("[{},{}]", before.len(), after.len()))
            .body(body);
        let res = self.send(limited(req, RETOUCH_FOR)).await?;
        let bytes = res.bytes().await.map_err(ApiError::net)?;
        Ok(serde_json::from_slice(&bytes).unwrap_or(Value::Null))
    }

    /// The fonts a work uses (`api/project/work-fonts`: the pages' families, the rules' fonts by role).
    pub async fn work_fonts(&self, p: &str) -> Res<Value> {
        self.get("api/project/work-fonts", &[("p", p.to_string())]).await
    }

    pub async fn agents(&self, key: &str) -> Res<Vec<AgentSession>> {
        let v: Value = self.get("api/agent-live", &[("key", key.to_string())]).await?;
        serde_json::from_value(v["agents"].clone()).map_err(|e| ApiError { status: 200, error: format!("respuesta inesperada: {e}"), left: 0 })
    }

    /// `pause`, `resume` or `cancel` an agent's session.
    pub async fn agent_control(&self, token: &str, action: &str) -> Res<()> {
        self.post_json::<Value>("api/agent-live", &[], &serde_json::json!({"token": token, "action": action})).await.map(|_| ())
    }

    /// The scan's Capibot for a work, and the estimate for those pages (`api/capibot`).
    pub async fn capibot(&self, work: &str, ch: &str, pages: &str, modo: &str, parte: &str) -> Res<Value> {
        self.get("api/capibot", &[("p", work.to_string()), ("ch", ch.to_string()), ("pages", pages.to_string()), ("modo", modo.to_string()), ("parte", parte.to_string())]).await
    }

    /// A Capibot run's conversation (`run` 0: the work's scan's last run).
    pub async fn capibot_chat(&self, work: &str, run: u64) -> Res<Value> {
        self.get("api/capibot/chat", &[("p", work.to_string()), ("run", run.to_string())]).await
    }

    /// Capibot's memory of a work's scan.
    pub async fn capibot_memory(&self, work: &str) -> Res<Value> {
        self.get("api/capibot/memory", &[("p", work.to_string())]).await
    }

    /// A note of Capibot's memory: its new words (id 0: a new note).
    pub async fn capibot_memory_save(&self, work: &str, id: u64, text: &str) -> Res<Value> {
        self.post_json("api/capibot/memory", &[], &serde_json::json!({"p": work, "id": id, "text": text})).await
    }

    /// A note of Capibot's memory forgotten.
    pub async fn capibot_memory_delete(&self, work: &str, id: u64) -> Res<Value> {
        let url = self.url("api/capibot/memory", &[("p", work.to_string()), ("id", id.to_string())]);
        self.send(self.req(reqwest::Method::DELETE, &url)).await.map(|_| serde_json::json!({"ok": true}))
    }

    /// A person's message to a working Capibot run.
    pub async fn capibot_say(&self, run: u64, text: &str) -> Res<Value> {
        self.post_json("api/capibot/chat", &[], &serde_json::json!({"run": run, "text": text})).await
    }

    /// Capibot started (or `busy`: what it's on).
    pub async fn capibot_start(&self, body: &Value) -> Res<Value> {
        self.post_json("api/capibot", &[], body).await
    }

    pub async fn capibot_stop(&self, run: u64) -> Res<Value> {
        self.post_json("api/capibot/stop", &[], &serde_json::json!({"run": run})).await
    }

    /// An agent's question answered with one of its options.
    pub async fn agent_answer(&self, id: u64, choice: usize) -> Res<Value> {
        self.post_json("api/agent-ask", &[], &serde_json::json!({"id": id, "choice": choice})).await
    }

    /// The person's tokens for outside agents, and the words for the sheet.
    pub async fn agent_tokens(&self) -> Res<Value> {
        self.get("api/agent-tokens", &[]).await
    }

    /// A token made (`id` None: the answer has its secret, shown once) or changed.
    pub async fn agent_token_save(&self, id: Option<&str>, body: &Value) -> Res<Value> {
        match id {
            None => self.post_json("api/agent-tokens", &[], body).await,
            Some(id) => {
                let path = format!("api/agent-tokens/{}", encode(id));
                self.send(self.req(reqwest::Method::PATCH, &self.url(&path, &[])).json(body)).await?;
                Ok(Value::Null)
            }
        }
    }

    pub async fn agent_token_revoke(&self, id: &str) -> Res<Value> {
        let path = format!("api/agent-tokens/{}", encode(id));
        let res = self.send(self.req(reqwest::Method::DELETE, &self.url(&path, &[]))).await?;
        let b = res.bytes().await.map_err(ApiError::net)?;
        Ok(serde_json::from_slice(&b).unwrap_or(Value::Null))
    }

    /// A new name for an agent's token: it shows with it everywhere.
    pub async fn agent_rename(&self, id: &str, name: &str) -> Res<()> {
        let path = format!("api/agent-tokens/{}", encode(id));
        self.send(self.req(reqwest::Method::PATCH, &self.url(&path, &[])).json(&serde_json::json!({"name": name}))).await.map(|_| ())
    }

    /// Traducir con IA: what a run would do and cost (`api/chapter/translate/price`).
    pub async fn translate_price(&self, q: &[(&str, String)]) -> Res<crate::translate::Price> {
        self.get("api/chapter/translate/price", q).await
    }

    /// A run started: each page queued, the run's id.
    pub async fn translate_start(&self, p: &str, ch: &str, body: &Value) -> Res<Value> {
        self.post_json("api/chapter/translate", &[("p", p.to_string()), ("ch", ch.to_string())], body).await
    }

    /// A run as it stands, waiting up to `wait` seconds for its end.
    pub async fn translate_get(&self, p: &str, ch: &str, run: u64, wait: u64) -> Res<Value> {
        self.get("api/chapter/translate", &[("p", p.to_string()), ("ch", ch.to_string()), ("run", run.to_string()), ("wait", wait.to_string())]).await
    }

    /// Detener: what's written stays.
    pub async fn translate_stop(&self, p: &str, ch: &str, run: u64) -> Res<Value> {
        self.post_json("api/chapter/translate/stop", &[("p", p.to_string()), ("ch", ch.to_string()), ("run", run.to_string())], &Value::Null).await
    }

    /// The server's switches (`api/config`): whether Capikoma's paid AI is on, and why Claude can't be used now (its key
    /// refused: the steps that need it are off, the rest goes on).
    pub async fn paid_ai(&self) -> Res<(bool, Option<String>)> {
        let v: Value = self.get("api/config", &[]).await?;
        Ok((v["paid_ai"].as_bool().unwrap_or(false), v["claude_down"].as_str().map(str::to_string)))
    }

    /// A font file of the server's fonts folder.
    pub fn font_url(&self, file: &str) -> String {
        format!("{}/fonts/{}", self.base, file.split('/').map(encode).collect::<Vec<_>>().join("/"))
    }

    /// A page as an export takes it (`layer`: a language, `raw` or `psd`), to read as it arrives.
    #[cfg(not(target_arch = "wasm32"))]
    /// `opt`: Optimizar on the server, in that format (`webp`, `png`, `jpg`); its size before in `x-capikoma-before`.
    pub async fn export_page(&self, p: &str, ch: &str, pg: &str, layer: &str, opt: Option<&str>) -> Res<reqwest::Response> {
        let mut q = Self::pq(p, ch, pg);
        q.push(("layer", layer.to_string()));
        if let Some(o) = opt {
            q.push(("opt", o.to_string()));
        }
        self.send(self.req(reqwest::Method::GET, &self.url("api/page/export", &q))).await
    }

    /// A work, a chapter or some of its pages as one `.koma` file (api/koma), to read as it arrives. `ch` empty: the work.
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn export_koma(&self, p: &str, ch: &str, pages: &[String]) -> Res<reqwest::Response> {
        let mut q = vec![("p", p.to_string())];
        if !ch.is_empty() {
            q.push(("ch", ch.to_string()));
        }
        if !pages.is_empty() {
            q.push(("pages", pages.join(",")));
        }
        self.send(self.req(reqwest::Method::GET, &self.url("api/koma", &q))).await
    }

    /// Whether a PC's server has its tools working (api/local/check): {ok, failed}.
    pub async fn local_check(&self) -> Res<Value> {
        self.get("api/local/check", &[]).await
    }

    /// The newest change of a work's own files (api/koma/stamp), ms.
    pub async fn koma_stamp(&self, p: &str) -> Res<u64> {
        let v: Value = self.get("api/koma/stamp", &[("p", p.to_string())]).await?;
        Ok(v["stamp"].as_u64().unwrap_or(0))
    }

    /// The work is whole on this PC, at `stamp` (api/koma/moved): the server lets it go after its days.
    pub async fn koma_moved(&self, p: &str, stamp: u64) -> Res<()> {
        let q = [("p", p.to_string()), ("stamp", stamp.to_string())];
        self.send(self.req(reqwest::Method::POST, &self.url("api/koma/moved", &q))).await.map(|_| ())
    }

    /// A `.koma` file into the library (api/koma/import), streamed from the disk: merged into the same work when it is
    /// here, else a new work. -> the server's answer (id, new, added, replaced, conflicts).
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn import_koma(&self, path: &std::path::Path, scan: Option<i64>) -> Res<serde_json::Value> {
        let disk = |e: std::io::Error| ApiError { status: 0, error: e.to_string(), left: 0 };
        let f = std::fs::File::open(path).map_err(disk)?;
        let len = f.metadata().map(|m| m.len()).unwrap_or(0);
        // (read a MB at a time off the frame, as it goes up: a work of tens of GB never sits in memory)
        let chunks = futures_util::stream::unfold(Some(f), |f| async move {
            let mut f = f?;
            let got = tokio::task::spawn_blocking(move || {
                use std::io::Read;
                let mut buf = vec![0u8; 1 << 20];
                let n = f.read(&mut buf)?;
                buf.truncate(n);
                Ok::<_, std::io::Error>((buf, f))
            })
            .await;
            match got {
                Ok(Ok((buf, _))) if buf.is_empty() => None,
                Ok(Ok((buf, f))) => Some((Ok::<_, std::io::Error>(buf), Some(f))),
                Ok(Err(e)) => Some((Err(e), None)),
                Err(e) => Some((Err(std::io::Error::other(e.to_string())), None)),
            }
        });
        let q: Vec<(&str, String)> = scan.map(|s| ("scan", s.to_string())).into_iter().collect();
        let req = self.req(reqwest::Method::POST, &self.url("api/koma/import", &q)).header("content-length", len).body(reqwest::Body::wrap_stream(chunks));
        let res = self.send(req).await?;
        res.json().await.map_err(ApiError::net)
    }

    /// The bytes of a URL of this server (a page's picture).
    pub async fn bytes(&self, url: &str) -> Res<Vec<u8>> {
        let res = self.send(self.req(reqwest::Method::GET, url)).await?;
        res.bytes().await.map(|b| b.to_vec()).map_err(ApiError::net)
    }

    /// What `url` has now, unless it's still version `tag` (None then): its bytes and their version.
    pub async fn bytes_unless(&self, url: &str, tag: Option<&str>) -> Res<Option<(Vec<u8>, Option<String>)>> {
        let mut req = self.req(reqwest::Method::GET, url);
        if let Some(t) = tag {
            req = req.header("if-none-match", t);
        }
        let res = match self.send(req).await {
            Err(e) if e.status == 304 => return Ok(None),
            r => r?,
        };
        let got = res.headers().get("etag").and_then(|v| v.to_str().ok()).map(str::to_string);
        let b = res.bytes().await.map_err(ApiError::net)?;
        Ok(Some((b.to_vec(), got)))
    }

    /// Follows `api/events` until the stream ends or fails, each event to `on`.
    pub async fn events(&self, mut on: impl FnMut(Event)) -> Res<()> {
        let res = self.send(self.req(reqwest::Method::GET, &self.url("api/events", &[])).header("accept", "text/event-stream")).await?;
        let mut stream = res.bytes_stream();
        let mut sse = SseParser::default();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(ApiError::net)?;
            for data in sse.push(&chunk) {
                if let Some(e) = Event::parse(&data) {
                    on(e);
                }
            }
        }
        Ok(())
    }
}

/// Percent-encoding for a query value (RFC 3986 unreserved characters kept).
pub fn encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    /// A tag's font changed is no saved look (the raw's colours stay the raw's); its colour or outline changed is.
    #[test]
    fn only_a_change_of_look_saves_a_look() {
        use serde_json::json;
        assert!(!super::change_is_look(&json!({"font": "Lora", "fontStyle": "Bold", "from": {"font": "Lora"}})));
        assert!(!super::change_is_look(&json!({"size": 20, "align": "left"})));
        assert!(super::change_is_look(&json!({"color": "#ff0000", "from": {"color": "#000000"}})));
        assert!(super::change_is_look(&json!({"stroke": {"width": 2, "color": "#ffffff"}})));
        let t = super::Tag { name: "RELATO".into(), ..super::Tag::default() };
        assert!(!serde_json::to_value(&t).unwrap().as_object().unwrap().contains_key("look"), "not said: the server keeps what it had");
    }

    /// A save the server never answers (a connection the way dropped) ends within its limit as not sent, to go again: it
    /// no longer holds the queue with «Sin guardar: se enviará al volver la conexión» on screen.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_save_never_answered_ends_and_waits_its_turn() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async {
            let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let at = l.local_addr().unwrap();
            // (it takes the call and keeps it, never a word back)
            tokio::spawn(async move {
                let mut held = vec![];
                while let Ok((s, _)) = l.accept().await {
                    held.push(s);
                }
            });
            let c = super::Client::new(&format!("http://{at}"), Some("capikoma=x".into()));
            let t = std::time::Instant::now();
            let r = c.post_ops("w", "c", "p", &serde_json::json!([{"op": "a#1"}])).await;
            let e = r.expect_err("never answered");
            assert!(t.elapsed() < super::OPS_FOR + std::time::Duration::from_secs(3), "it held {:?}", t.elapsed());
            assert_eq!(crate::unsent::Answer::of(Some(e.status)), crate::unsent::Answer::Later, "{e:?}");
        });
    }

    #[test]
    fn a_pages_next_step() {
        let c: Chapter = serde_json::from_value(serde_json::json!({
            "pages": [],
            "reviews": {"p1": {"clean": "approved", "es": "approved"}, "p2": {"clean": "approved"}},
            "counts": {"p2": {"clean": 3, "lang_es": 4}, "p3": {"clean": 2}, "p4": {"clean": 1}},
            "waiting": {"p4": 1}
        }))
        .unwrap();
        assert_eq!(c.step_of("p1", "es"), PageStep::Approved);
        assert_eq!(c.step_of("p2", "es"), PageStep::ToReview);
        assert_eq!(c.step_of("p3", "es"), PageStep::NoText);
        assert_eq!(c.step_of("p4", "es"), PageStep::WaitingClean);
        assert_eq!(c.step_of("p5", "es"), PageStep::NotCleaned);
        assert_eq!(c.step_of("p2", "en"), PageStep::NoText, "another base language");
        // (no counts: its PSD not read yet; its files say it)
        let c: Chapter = serde_json::from_value(serde_json::json!({"pages": [
            {"page": "q1", "raw": true, "mask": true, "clean": "ok", "up": "missing", "langs": [{"lang": "es", "render": "ok"}], "stamp": 1},
            {"page": "q2", "raw": true, "mask": true, "clean": "ok", "up": "missing", "langs": [], "stamp": 1},
            {"page": "q3", "raw": true, "mask": false, "clean": "missing", "up": "missing", "langs": [], "stamp": 1}
        ]}))
        .unwrap();
        assert_eq!([c.step_of("q1", "es"), c.step_of("q2", "es"), c.step_of("q3", "es")], [PageStep::ToReview, PageStep::NoText, PageStep::NotCleaned]);
    }

    #[test]
    fn an_older_answer_never_replaces_a_newer_one() {
        let w = super::OnItsWay::default();
        assert!(w.ask("a"), "nothing on its way: asked");
        assert!(w.ask("b"), "each list its own");
        assert!(!w.ask("a") && !w.ask("a"), "one on its way: it waits");
        assert!(w.answered("a"), "the answer is old: asked again");
        assert!(!w.answered("a"), "the new one stands");
        assert!(w.ask("a"), "and the next goes at once");
        assert!(!w.answered("b"));
    }

    use super::*;

    #[test]
    fn a_chapter_on_capibara_per_language() {
        let s: ChapterSummary = serde_json::from_value(serde_json::json!({"publish": {
            "en": {"state": "subido", "published": false},
            "es": {"state": "subido", "published": true},
            "pt": {"state": "ficha"}
        }}))
        .unwrap();
        let langs: Vec<String> = ["es", "pt", "en"].map(String::from).to_vec();
        assert_eq!(s.on_capibara(&langs), vec![("es".to_string(), true), ("en".to_string(), false)], "the work's order; a sheet alone isn't up");
        assert_eq!(
            crate::ui::library::pub_tip(&s.on_capibara(&langs)).as_deref(),
            Some("Publicado en Capibara Traductor: ES. Como borrador: EN")
        );
        let old: ChapterSummary = serde_json::from_value(serde_json::json!({"publish": {"es": {"state": "subido"}}})).unwrap();
        assert_eq!(old.on_capibara(&langs), vec![("es".to_string(), false)], "a server before `published`: up, a draft");
        assert_eq!(crate::ui::library::pub_tip(&[]), None);
    }

    #[test]
    fn urls_encode_their_query() {
        let c = Client::new("http://127.0.0.1:7894/capikoma/", None);
        assert_eq!(
            c.url("api/chapter", &[("p", "mi obra".into()), ("ch", "vol1/c003".into())]),
            "http://127.0.0.1:7894/capikoma/api/chapter?p=mi%20obra&ch=vol1%2Fc003"
        );
        assert_eq!(c.url("/api/auth/me", &[]), "http://127.0.0.1:7894/capikoma/api/auth/me");
        let (path, q) = img_path("w", "c1", "p002", "es", 320, 17);
        let q: Vec<(&str, String)> = q;
        assert_eq!(c.url(&path, &q), "http://127.0.0.1:7894/capikoma/img?p=w&ch=c1&pg=p002&layer=es&w=320&v=17");
        assert_eq!(encode("ñ"), "%C3%B1");
    }

    #[test]
    fn errors_read_the_body() {
        let e = ApiError::from_body(400, br#"{"error":"wrong","left":3}"#);
        assert_eq!((e.status, e.error.as_str(), e.left), (400, "wrong", 3));
        let e = ApiError::from_body(502, b"<html>bad gateway</html>");
        assert_eq!(e.error, "HTTP 502");
        assert!(ApiError::from_body(401, br#"{"error":"login required"}"#).signed_out());
    }

    #[test]
    fn the_session_cookie_is_picked_from_set_cookie() {
        let set = ["capikoma=; Path=/capikoma/; Max-Age=0", "vs_session=abc123; Path=/capikoma/; HttpOnly; SameSite=Lax; Max-Age=2592000"];
        assert_eq!(session_cookie(set), Some("vs_session=abc123".into()));
        assert_eq!(session_cookie(["vs_session=; Max-Age=0"]), None);
    }

    #[test]
    fn standing_from_me() {
        let me: Me = serde_json::from_str(r#"{"user":null,"admin":false}"#).unwrap();
        assert_eq!(me.standing(), Standing::Out);
        let with = |gate: &str| serde_json::from_str::<Me>(&format!(r#"{{"user":{{"id":3,"username":"ana"}},"gate":"{gate}"}}"#)).unwrap().standing();
        assert_eq!(with("in"), Standing::In);
        assert_eq!(with("no_permission"), Standing::NoPermission);
        assert_eq!(with("no_group"), Standing::NoGroup);
        assert_eq!(with("unknown"), Standing::CantCheck);
        let me: Me = serde_json::from_str(r#"{"user":null,"admin":true}"#).unwrap();
        assert_eq!(me.standing(), Standing::In);
    }

    #[test]
    fn sse_events_split_across_chunks() {
        let mut p = SseParser::default();
        assert!(p.push(b"data: {\"type\":\"page\",").is_empty());
        let out = p.push(b"\"key\":\"w/c1/p001\"}\n\n:keep-alive\n\ndata: {\"type\":\"compute\"}\r\n\r\n");
        assert_eq!(out.len(), 2);
        assert_eq!(Event::parse(&out[0]), Some(Event::Page("w/c1/p001".into())));
        assert_eq!(Event::parse(&out[1]), Some(Event::Compute));
        assert_eq!(Event::parse(r#"{"type":"something_new"}"#), Some(Event::Other));
    }

    #[test]
    fn job_events_parse() {
        let d = r#"{"type":"job","id":7,"project":"w","chapter":"c1","page":"p003","steps":[{"tool":"init"},{"tool":"auto"}],"current":1,"state":"running","log":"","warnings":[],"error":null,"by":"human","created":1,"started":2,"ended":0}"#;
        let Some(Event::Job(j)) = Event::parse(d) else { panic!() };
        assert_eq!((j.id, j.what(), j.active()), (7, "Hacer todo", true));
    }

    #[test]
    fn activity_others() {
        let a: Activity = serde_json::from_str(
            r#"{"now":1,"people":[{"tab":"t1","name":"Luis","me":true},{"tab":"t2","name":"Ana","project":"w"}],"agents":[{"name":"traductor","stopped":false},{"name":"viejo","stopped":true}],"workers":[]}"#,
        )
        .unwrap();
        assert_eq!(a.others(), (vec!["Ana".to_string()], vec!["traductor".to_string()]));
        assert_eq!(a.gpu_line(), "Sin PCs con GPU");
        let g = |j: &str| serde_json::from_str::<Activity>(j).unwrap().gpu_line();
        assert_eq!(g(r#"{"workers":[{"name":"gpu:A","kind":"pc","doing":null}]}"#), "1 PC libre");
        assert_eq!(g(r#"{"workers":[{"kind":"browser","doing":"lama"}]}"#), "1 navegador ocupado");
        assert_eq!(g(r#"{"workers":[{"kind":"pc"},{"kind":"browser","doing":"lama"}]}"#), "2 PCs, 1 libre");
        assert_eq!(g(r#"{"workers":[{"kind":"pc","doing":"x"},{"kind":"pc","doing":"y"}]}"#), "2 PCs, ninguna libre");
    }

    #[test]
    fn page_layers_follow_its_status() {
        let s: PageStatus = serde_json::from_str(r#"{"page":"p001","raw":true,"mask":true,"clean":"ok","up":"missing","langs":[{"lang":"es","json":true,"render":"stale","psd":true,"psd_edited":false},{"lang":"en","json":true,"render":"missing","psd":true,"psd_edited":false}],"stamp":5}"#).unwrap();
        assert_eq!(s.layers(), ["raw", "clean", "es"]);
    }
}
