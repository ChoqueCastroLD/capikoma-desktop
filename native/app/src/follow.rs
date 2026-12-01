//! The outside agents as the person watches them (web/agent-follow.js, agent-identity.js): every agent the server tells
//! of, on any page, with its calls; Seguir, which takes the view to its page, its step and the zone it works on until
//! the person moves on their own; the notices when one arrives and when it ends; where the view flies. Server events
//! in, where to go out; no drawing here.

use std::collections::BTreeSet;

use serde_json::Value;

use crate::api::{AgentCall, AgentSession, Job};
use crate::state::{Cmd, State};

/// How many of an agent's calls are kept (the Agente tab lists them, newest first). The server keeps none: what's older,
/// or came before the app opened, can't be had.
pub const FEED: usize = 120;
/// How many rows the list shows once unfolded, and how many Cargar más adds.
pub const PAGE: usize = 15;
/// How many of its newest calls a card shows folded, as it starts (Ver todas unfolds them).
pub const FOLDED: usize = 3;
/// A call running this long with no end has lost its end (the server restarted, say).
pub const RUN_MAX_MS: u64 = 15 * 60_000;
/// How long a call may still end after its agent ended or was stopped.
pub const GONE_GRACE_MS: u64 = 10_000;
/// How long the server keeps a call's pictures (agentshots.rs), with a bit of room.
pub const SHOT_KEEP_MS: u64 = 31 * 60_000;
/// An agent with no call for this long, having changed pages, has ended without saying so.
pub const ENDED_MS: u64 = 4 * 60_000;
/// Back after this long without a call: it arrives again.
pub const AWAY_MS: u64 = 15 * 60_000;
/// An agent with no call running for this long is no longer "thinking".
pub const THINKING_MS: u64 = 90_000;
/// Its box on the page stays this long after its last zone.
pub const BOX_MS: u64 = 60_000;
/// A notice of an agent arriving stays this long; one of an agent that ended stays until it's closed.
pub const ARRIVED_MS: u64 = 30_000;
/// How long the view takes to fly to a zone.
pub const FLIGHT_MS: f32 = 450.0;
/// The share of the canvas a zone takes when the view flies to it.
const ZONE_SHARE: f32 = 0.55;

/// The call that says it ended, in the server's words.
const DONE_CALL: &str = "Avisa que terminó";

fn upper_first(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or_else(String::new, |f| f.to_uppercase().chain(c).collect())
}

/// The step an agent's call works in, by what it says it does (agentapi.rs describe): cleaning is Limpieza, lettering
/// Textos, a review or a comparison Revisión; looking, measuring and reading stay where the person is.
pub fn step_for_call(what: &str) -> Option<&'static str> {
    let w = what.to_lowercase();
    let first = w.split_whitespace().next().unwrap_or("");
    if ["mira", "lee", "busca", "espera"].contains(&first) {
        return None;
    }
    let any = |ks: &[&str]| ks.iter().any(|k| w.contains(k));
    if any(&["clean", "erase", "ai_remove", "ai_mask", "bubble", "fill", "reclean", "limpia", "máscara"]) {
        return Some("clean");
    }
    if any(&["review", "revisa", "compara", "comentario"]) {
        return Some("review");
    }
    if any(&["letter", "_text", " text", "font", "style", " fit", "outline", "fade", "escribe los textos", "traduce", "type.", "/script", "guion"]) {
        return Some("texts");
    }
    None
}

/// The step a tool works in (a job's trace says which tool runs now, inside page_auto too).
pub fn step_for_tool(tool: &str) -> Option<&'static str> {
    match tool {
        "clean_items" | "bubble_clean" | "clean_zone" | "erase" | "ai_remove" | "remove_clean" | "redo_clean" | "clean_fragment" => Some("clean"),
        "letter_items" | "edit_text" | "add_text" | "reletter" | "center_in_balloon" | "delete_text" | "translate_text" | "set_style" => Some("texts"),
        "review" => Some("review"),
        _ => None,
    }
}

/// A zone of a page, raw px `[x0, y0, x1, y1]`.
pub type Rect = [f64; 4];

fn rect_of(v: &[f64]) -> Option<Rect> {
    match v {
        [a, b, c, d] if c > a && d > b => Some([*a, *b, *c, *d]),
        _ => None,
    }
}

/// What a call shows under its row, from the server's pictures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shot {
    /// The picture it got.
    Seen,
    /// A before and an after of what it changed.
    Change,
}

impl Shot {
    pub fn kinds(self) -> &'static [&'static str] {
        match self {
            Shot::Seen => &["img"],
            Shot::Change => &["before", "after"],
        }
    }
}

/// One call of an agent, as the Agente tab lists it.
#[derive(Debug, Clone, PartialEq)]
pub struct Call {
    pub id: u64,
    pub key: String,
    /// In plain words.
    pub what: String,
    pub step: Option<&'static str>,
    /// run, ok, bad, denied, canceled (its job was), lost (its end never came: nothing is known of how it went).
    pub state: String,
    pub ms: u64,
    pub at: u64,
    pub zone: Option<Rect>,
    pub shot: Option<Shot>,
    /// The first words of what it writes.
    pub says: String,
}

/// An outside agent: its link's id is the agent, the same on every page.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Watched {
    pub id: String,
    pub name: String,
    /// Its token was revoked: its calls are refused for good.
    pub revoked: bool,
    /// The permissions its last refused call lacked (shown while its token still lacks them).
    pub denied: Vec<String>,
    /// What its token may do, in words.
    pub scope: String,
    /// Who made its link.
    pub by: String,
    /// What it says it is (its header or its user agent).
    pub harness: String,
    /// Its session on the page it is on: what Pausar and Cancelar name.
    pub token: String,
    /// The page it is on; empty until it names one.
    pub key: String,
    pub since: u64,
    pub last: u64,
    pub calls: u64,
    pub bad: u64,
    pub paused: bool,
    pub stopped: bool,
    pub verdict: String,
    /// Fragments of the work still waiting for Manga LaMa when it ended.
    pub waiting: u64,
    /// What it said when it ended.
    pub said: String,
    pub ended: bool,
    pub feed: Vec<Call>,
    /// Cargar más pressed, how many times.
    pub pages: usize,
    /// Calls that arrived while the person read down the list: what they read stays on it.
    pub held: usize,
    /// The pages it changed.
    pub changed: BTreeSet<String>,
    /// Where it works now, and since when (ms).
    pub zone: Option<(String, Rect, u64)>,
    /// Its questions to the person (`preguntar`): open ones answered with one click, the others said.
    pub asks: Vec<crate::api::AgentAsk>,
    /// Ver todas pressed: its calls unfolded (folded, the newest few).
    pub all: bool,
}

impl Watched {
    /// Its call running, if one is.
    pub fn current(&self) -> Option<&Call> {
        self.feed.iter().rev().find(|c| c.state == "run")
    }

    /// How many rows its list shows.
    pub fn listed(&self) -> usize {
        if !self.all {
            return FOLDED.min(self.feed.len());
        }
        (PAGE * (self.pages + 1) + self.held).min(self.feed.len())
    }

    /// What's kept and not on its list yet.
    pub fn left(&self) -> usize {
        self.feed.len() - self.listed()
    }

    /// Its list: the newest first.
    pub fn rows(&self) -> impl Iterator<Item = &Call> {
        self.feed.iter().rev().take(self.listed())
    }

    /// What it is doing, in a word or two.
    pub fn state_es(&self, now: u64) -> &'static str {
        match () {
            _ if self.revoked => "Token revocado",
            _ if self.stopped => "Detenido",
            _ if self.paused => "En pausa",
            _ if self.ended => "Terminó",
            _ if self.current().is_some() => "Trabajando",
            _ if self.key.is_empty() => "Conectado",
            _ if now.saturating_sub(self.last) < THINKING_MS => "Pensando",
            _ => "Sin llamadas",
        }
    }

    /// The model behind it, when its name or what it sends say it.
    /// Capikoma's own agent (the server keeps its name for it: no person's token is called so).
    pub fn capibot(&self) -> bool {
        self.name == crate::capibot::NAME
    }

    pub fn model(&self) -> &'static str {
        let s = format!("{} {}", self.harness, self.name).to_lowercase();
        const NAMES: [(&str, &str); 12] = [
            ("opus", "Claude Opus"),
            ("sonnet", "Claude Sonnet"),
            ("haiku", "Claude Haiku"),
            ("fable", "Claude Fable"),
            ("claude", "Claude"),
            ("deepseek", "DeepSeek"),
            ("codex", "Codex"),
            ("gpt", "GPT"),
            ("gemini", "Gemini"),
            ("qwen", "Qwen"),
            ("kimi", "Kimi"),
            ("grok", "Grok"),
        ];
        NAMES.iter().find(|(k, _)| s.contains(k)).map_or("", |(_, n)| n)
    }

    /// What it did, for the notice when it ends.
    pub fn summary_es(&self) -> String {
        let pages = crate::library::plural(self.changed.len(), "página", "páginas");
        let calls = crate::library::plural(self.calls as usize, "llamada", "llamadas");
        let mut s = format!("{pages}, {calls}");
        if self.bad > 0 {
            s.push_str(&format!(", {}", crate::library::plural(self.bad as usize, "falló", "fallaron")));
        }
        if !self.verdict.is_empty() {
            s.push_str(&format!(". Revisión: {}", crate::wording::agent_verdict_es(&self.verdict)));
        }
        s
    }
}

/// Seguir: off until the person presses it; the view goes where that agent works until they move on their own.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Follow {
    pub on: bool,
    /// The agent followed, or the one left (the tab offers Seguir again).
    pub agent: Option<String>,
}

/// Where a move of the agent followed takes the view.
#[derive(Debug, Clone, PartialEq)]
pub enum Go {
    Page(String),
    Step(&'static str),
    Zone(String, Rect),
}

impl Follow {
    /// A move of agent `id` on page `key` with `here` open -> where the view goes (in this order).
    pub fn moved(&self, id: &str, key: &str, here: &str, step: Option<&'static str>, zone: Option<Rect>) -> Vec<Go> {
        if !self.on || self.agent.as_deref() != Some(id) || !key.contains('/') {
            return vec![];
        }
        let mut go = vec![];
        if key != here {
            go.push(Go::Page(key.to_string()));
        }
        go.extend(step.map(Go::Step));
        go.extend(zone.map(|z| Go::Zone(key.to_string(), z)));
        go
    }

    /// The person moved (a step chosen, a page opened, the canvas panned): following ends -> whether to say so.
    pub fn manual(&mut self) -> bool {
        std::mem::replace(&mut self.on, false)
    }

    pub fn start(&mut self, id: &str) {
        self.on = true;
        self.agent = Some(id.to_string());
    }
}

/// A notice beside the work: an agent came, or it ended.
#[derive(Debug, Clone, PartialEq)]
pub struct Notice {
    pub agent: String,
    pub ended: bool,
    pub title: String,
    pub text: String,
    /// When it came (ms).
    pub at: u64,
}

/// Several notices at once, in one line: "3 agentes llegaron", "2 agentes terminaron", "2 llegaron, 1 terminó".
pub fn notices_line(list: &[Notice]) -> String {
    let ended = list.iter().filter(|n| n.ended).count();
    let came = list.len() - ended;
    let (l, t) = (|n: usize| if n == 1 { "llegó" } else { "llegaron" }, |n: usize| if n == 1 { "terminó" } else { "terminaron" });
    // (their names while they fit: who came is what the person wants to know)
    let names = |ended: bool| -> Vec<&str> {
        // (an agent's name is its title: `agent` is its token's id)
        let mut v: Vec<&str> = list.iter().filter(|n| n.ended == ended).map(|n| n.title.as_str()).filter(|a| !a.is_empty()).collect();
        v.dedup();
        v
    };
    let who = |v: Vec<&str>, n: usize| if (1..=3).contains(&v.len()) && v.len() == n { join_es(&v) } else { format!("{n} agentes") };
    match (came, ended) {
        (n, 0) => format!("{} {}", who(names(false), n), l(n)),
        (0, n) => format!("{} {}", who(names(true), n), t(n)),
        (c, e) => format!("{} {}, {} {}", who(names(false), c), l(c), who(names(true), e), t(e)),
    }
}

/// "Ana", "Ana y Luis", "Ana, Luis y Capibot".
fn join_es(v: &[&str]) -> String {
    match v {
        [] => String::new(),
        [a] => a.to_string(),
        [rest @ .., last] => format!("{} y {last}", rest.join(", ")),
    }
}

/// The view's camera on the page's document: device px per document px, the document's point at the canvas's centre.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cam {
    pub zoom: f32,
    pub center: [f32; 2],
}

/// The view flying somewhere.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Flight {
    pub from: Cam,
    pub to: Cam,
    /// How long it has flown, ms.
    pub t: f32,
}

impl Flight {
    /// The camera `t` ms into the flight (eased; the zoom by ratio, so it looks even).
    pub fn at(&self, t: f32) -> Cam {
        let x = (t / FLIGHT_MS).clamp(0.0, 1.0);
        let e = x * x * (3.0 - 2.0 * x);
        Cam {
            zoom: self.from.zoom * (self.to.zoom / self.from.zoom).powf(e),
            center: [self.from.center[0] + (self.to.center[0] - self.from.center[0]) * e, self.from.center[1] + (self.to.center[1] - self.from.center[1]) * e],
        }
    }

    pub fn done(&self) -> bool {
        self.t >= FLIGHT_MS
    }
}

/// Where the view goes for `zone` (document px) on a canvas `canvas` device px, a document `doc` px: the zone takes a
/// bit over half the canvas, the page never smaller than it fits, never more than 3 times that; a zone close to the
/// zoom it has keeps it, so a run of balloons pans instead of pumping.
pub fn camera_for(zone: [f32; 4], canvas: [f32; 2], doc: [f32; 2], now: Cam) -> Cam {
    let (w, h) = ((zone[2] - zone[0]).max(1.0), (zone[3] - zone[1]).max(1.0));
    let fit = (canvas[0] / doc[0]).min(canvas[1] / doc[1]);
    let want = (canvas[0] * ZONE_SHARE / w).min(canvas[1] * ZONE_SHARE / h).clamp(fit, fit * 3.0);
    let ratio = want / now.zoom;
    let zoom = if (0.8..=1.25).contains(&ratio) { now.zoom } else { want };
    Cam { zoom, center: [(zone[0] + zone[2]) / 2.0, (zone[1] + zone[3]) / 2.0] }
}

/// Every agent watched, and the view that follows one.
#[derive(Debug, Default)]
pub struct Watch {
    pub agents: Vec<Watched>,
    pub follow: Follow,
    pub notices: Vec<Notice>,
    /// The notices' one line (more than one at once) open as their list.
    pub notices_open: bool,
    /// A zone to fly to, and how many were asked (a new one replaces it).
    pub target: Option<(String, Rect)>,
    pub flight: Option<Flight>,
    /// The camera as this code left it, by document (what differs after the person acted, they moved).
    pub cam: Option<(u64, Cam)>,
    /// The zone under the pointer in the calls' list.
    pub hover: Option<(String, Rect)>,
    /// The newest picture of a job's cleaning on the open page: its trace's mark, and whether it's taken.
    pub preview: Option<(String, u64)>,
    /// The whole page asked for (Revisar).
    pub fit: bool,
    /// Conectar un agente pressed for this work: its message copied, the next step shown.
    pub connecting: Option<String>,
    /// The name being edited in a card.
    pub rename: Option<(String, String)>,
    /// The person is down the Agente tab's list: what arrives doesn't take a row off it.
    pub reading: bool,
    /// `api/activity` has been read once: an agent it brings after that is new.
    seeded: bool,
    /// The last trace mark read of each job.
    traced: std::collections::HashMap<u64, u64>,
    /// What the AI does on the open page now, step by step (its job's trace): drawn over the canvas.
    pub live: Option<Live>,
}

/// One piece of the page the AI is working on, in raw px: what it is, where, and since when (ms).
#[derive(Clone, Debug, PartialEq)]
pub struct LivePiece {
    pub n: u64,
    pub zone: Rect,
    pub text: String,
    pub at: u64,
    pub done: bool,
}

/// A job's work on the open page as its trace tells it: the reading's texts, the letters being cleaned one by one,
/// the texts being set, and the step it is on (the owner: "ver cómo cada letra se va limpiando").
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Live {
    pub key: String,
    pub job: u64,
    pub step: String,
    pub read: Vec<LivePiece>,
    pub cleaning: Vec<LivePiece>,
    pub typed: Vec<LivePiece>,
    pub total_clean: u64,
    pub ended: Option<u64>,
}

fn rect4(v: &Value, wh: bool) -> Option<Rect> {
    let b: Vec<f64> = v.as_array()?.iter().filter_map(Value::as_f64).collect();
    if b.len() != 4 {
        return None;
    }
    Some(if wh { [b[0], b[1], b[0] + b[2], b[1] + b[3]] } else { [b[0], b[1], b[2], b[3]] })
}

impl Live {
    /// One trace event of the job.
    pub fn event(&mut self, t: &Value, at: u64) {
        let n = t["n"].as_u64().unwrap_or(0);
        match t["stage"].as_str().unwrap_or("") {
            "plan" => self.step = "Empezando".into(),
            "read" if t["state"] == "start" => self.step = "Leyendo la página".into(),
            "read" if t["state"] == "done" => {
                self.step = "Traduciendo".into();
                self.read = t["blocks"].as_array().into_iter().flatten().filter_map(|b| {
                    Some(LivePiece { n: b["n"].as_u64()?, zone: rect4(&b["box"], false)?, text: b["text"].as_str().unwrap_or("").to_string(), at, done: false })
                }).collect();
            }
            "translate" if t["state"] == "done" => {
                for x in t["texts"].as_array().into_iter().flatten() {
                    if let (Some(k), Some(es)) = (x["n"].as_u64(), x["es"].as_str())
                        && let Some(r) = self.read.iter_mut().find(|r| r.n == k)
                    {
                        r.text = es.to_string();
                        r.done = true;
                    }
                }
            }
            "clean" if t["state"] == "all" => {
                self.step = "Limpiando".into();
                self.total_clean = t["total"].as_u64().unwrap_or(0);
            }
            "clean" => {
                let Some(z) = rect4(&t["box"], true) else { return };
                let done = t["state"] == "done";
                self.step = "Limpiando".into();
                match self.cleaning.iter_mut().find(|c| c.n == n) {
                    Some(c) => {
                        c.zone = z;
                        c.done |= done;
                        c.at = at;
                    }
                    None => self.cleaning.push(LivePiece { n, zone: z, text: String::new(), at, done }),
                }
            }
            "redraw" => {
                for c in &mut self.cleaning {
                    c.done = true;
                }
            }
            "fonts" if t["state"] == "start" => self.step = "Eligiendo las fuentes".into(),
            "type" if t["state"] == "start" => self.step = "Poniendo los textos".into(),
            "type" => {
                if let Some(z) = rect4(&t["box"], false) {
                    self.typed.retain(|x| x.n != n);
                    self.typed.push(LivePiece { n, zone: z, text: t["text"].as_str().unwrap_or("").to_string(), at, done: true });
                }
            }
            "fit" => self.step = "Acomodando los textos en sus globos".into(),
            "check" if t["state"] == "start" => self.step = "Revisando".into(),
            "save" => self.step = "Guardando".into(),
            "done" => {
                self.step = "Listo".into();
                self.ended = Some(at);
            }
            _ => {}
        }
    }

    /// The cleaned pieces so far, of how many.
    pub fn cleaned(&self) -> (usize, u64) {
        (self.cleaning.iter().filter(|c| c.done).count(), self.total_clean.max(self.cleaning.len() as u64))
    }
}

impl Watch {
    pub fn get(&self, id: &str) -> Option<&Watched> {
        self.agents.iter().find(|a| a.id == id)
    }

    fn entry(&mut self, id: &str) -> &mut Watched {
        if let Some(i) = self.agents.iter().position(|a| a.id == id) {
            return &mut self.agents[i];
        }
        self.agents.push(Watched { id: id.to_string(), ..Watched::default() });
        self.agents.last_mut().expect("just pushed")
    }

    /// An agent's event on `key` (a page, or a work when it only connected) with `here` open -> where the view goes.
    pub fn event(&mut self, key: &str, d: &AgentCall, here: &str) -> Vec<Go> {
        let id = d.agent().to_string();
        if id.is_empty() {
            return vec![];
        }
        let known = self.get(&id).map(|a| (a.last, a.ended));
        let at = d.at;
        let on_page = key.contains('/');
        let reading = self.reading;
        let a = self.entry(&id);
        if !d.name.is_empty() {
            a.name = d.name.clone();
        }
        if a.since == 0 {
            a.since = at;
        }
        a.last = a.last.max(at);
        if on_page {
            a.key = key.to_string();
            a.token = d.token.clone();
        } else if a.token.is_empty() {
            a.token = d.token.clone();
        }
        let mut step = None;
        let mut zone = None;
        match d.kind.as_str() {
            "call" => {
                let refused = d.state == "denied";
                // (what it lacks first: a long call's words are cut at the row's end)
                let what = if d.lacks.is_empty() {
                    crate::wording::agent_call_es(&d.what)
                } else {
                    format!("{}: {}", upper_first(&d.lacks), crate::wording::agent_call_es(&d.what))
                };
                // (refused, it did nothing: no step of the page to follow, and a word for the person)
                step = if refused { None } else { step_for_call(&d.what) };
                if refused {
                    a.denied.clone_from(&d.denied);
                }
                zone = d.zone.as_deref().and_then(rect_of);
                let shot = match d.shot.as_deref() {
                    Some("seen") => Some(Shot::Seen),
                    Some("change") => Some(Shot::Change),
                    _ => None,
                };
                let state = if d.canceled { "canceled".to_string() } else { d.state.clone() };
                let call = Call { id: d.id, key: key.to_string(), what, step, state, ms: d.ms, at, zone, shot, says: d.says.clone().unwrap_or_default() };
                let running = d.state == "run";
                match a.feed.iter_mut().find(|c| c.id == d.id) {
                    Some(c) => {
                        // (its end says no more than its start did)
                        let (z, says, shot) = (c.zone, std::mem::take(&mut c.says), c.shot);
                        *c = call;
                        c.zone = c.zone.or(z);
                        c.shot = c.shot.or(shot);
                        if c.says.is_empty() {
                            c.says = says;
                        }
                    }
                    None => {
                        a.calls += 1;
                        a.feed.push(call);
                        if reading {
                            a.held += 1;
                        }
                    }
                }
                if d.state == "bad" && !d.canceled {
                    a.bad += 1;
                }
                if a.feed.len() > FEED {
                    a.feed.remove(0);
                }
                if let Some(v) = &d.verdict {
                    a.verdict = v.clone();
                }
                if let Some(z) = zone {
                    a.zone = Some((key.to_string(), z, at));
                }
                if step.is_some_and(|s| s != "review") {
                    a.changed.insert(key.to_string());
                }
                // (a new call: it's at work; the end of one on its way when the person paused it says nothing of that, nor
                // the end of the call that says it ended)
                if !running {
                    return vec![];
                }
                if d.what != DONE_CALL {
                    a.ended = false;
                }
                a.stopped = false;
                a.paused = false;
            }
            "where" => {
                zone = d.zone.as_deref().and_then(rect_of);
                if let Some(z) = zone {
                    a.zone = Some((key.to_string(), z, at));
                }
            }
            "revoked" => {
                a.revoked = true;
                a.paused = false;
                a.stopped = false;
                a.denied.clear();
            }
            "paused" | "pause" => a.paused = true,
            "resume" => {
                a.paused = false;
                a.stopped = false;
            }
            "cancel" => {
                a.stopped = true;
                a.paused = false;
            }
            "ask" | "answered" => {
                if let Some(q) = &d.ask {
                    a.asks.retain(|x| x.id != q.id);
                    a.asks.push((**q).clone());
                    a.asks.sort_by_key(|x| x.id);
                }
            }
            "done" => {
                a.said = d.said.clone().unwrap_or_default();
                a.waiting = d.waiting;
                a.ended = true;
            }
            _ => {}
        }
        let name = a.name.clone();
        let ended = a.ended && d.kind == "done";
        // ---- the notices: the first time it is seen, or back after a long while; and when it says it ended
        if ended {
            self.end_notice(&id, at);
            return vec![];
        }
        if known.is_none_or(|(last, _)| at.saturating_sub(last) > AWAY_MS) {
            let place = if on_page { format!("Empezó en {}", place_es(key)) } else { "Se conectó a Capikoma".to_string() };
            self.notices.retain(|n| n.agent != id);
            self.notices.push(Notice { agent: id.clone(), ended: false, title: name, text: place, at });
        } else if on_page && d.kind == "call" && known.is_some() {
            // (it had only connected: now it says where it works)
            if let Some(n) = self.notices.iter_mut().find(|n| n.agent == id && !n.ended && n.text.starts_with("Se conectó")) {
                n.text = format!("Empezó en {}", place_es(key));
            }
        }
        self.follow.moved(&id, key, here, step, zone)
    }

    /// A job's event: the tool it runs now, inside a long call too (page_auto), and the picture of its cleaning.
    /// `here`: the page open.
    pub fn job(&mut self, j: &Job, here: &str) -> Vec<Go> {
        let key = format!("{}/{}/{}", j.project, j.chapter, j.page);
        let seen = self.traced.get(&j.id).copied().unwrap_or(0);
        let mut mark = seen;
        let mut tool: Option<(String, Option<Rect>)> = None;
        for t in j.log.lines().filter_map(|l| l.strip_prefix("@@capikoma ")).filter_map(|l| serde_json::from_str::<Value>(l).ok()) {
            let i = t["i"].as_u64().unwrap_or(0);
            if i <= seen {
                continue;
            }
            mark = mark.max(i);
            if key == here && j.by.strip_prefix("agente:").is_none() {
                let at = crate::library::now_ms();
                if self.live.as_ref().is_none_or(|l| l.key != key || l.job != j.id) {
                    self.live = Some(Live { key: key.clone(), job: j.id, ..Live::default() });
                }
                if let Some(l) = &mut self.live {
                    l.event(&t, at);
                }
            }
            match t["stage"].as_str() {
                Some("preview") if key == here => self.preview = Some((key.clone(), i)),
                Some("agent") if t["state"] == "tool" => {
                    let b: Vec<f64> = t["box"].as_array().map(|a| a.iter().filter_map(Value::as_f64).collect()).unwrap_or_default();
                    tool = Some((t["tool"].as_str().unwrap_or("").to_string(), rect_of(&b)));
                }
                _ => {}
            }
        }
        if j.active() {
            self.traced.insert(j.id, mark);
        } else {
            self.traced.remove(&j.id);
            // (it ended, said or not: the live view says so and goes)
            if let Some(l) = &mut self.live
                && l.job == j.id
                && l.ended.is_none()
            {
                l.step = if j.state == crate::api::JobState::Failed { "No se pudo terminar".into() } else { "Listo".into() };
                l.ended = Some(crate::library::now_ms());
            }
        }
        let Some((tool, zone)) = tool else { return vec![] };
        let Some(name) = j.by.strip_prefix("agente:") else { return vec![] };
        let Some(a) = self.agents.iter_mut().find(|a| a.name == name) else { return vec![] };
        let at = crate::library::now_ms();
        a.last = a.last.max(at);
        let step = step_for_tool(&tool);
        if step.is_some_and(|s| s != "review") {
            a.changed.insert(key.clone());
        }
        if let Some(z) = zone {
            a.zone = Some((key.clone(), z, at));
        }
        let id = a.id.clone();
        self.follow.moved(&id, &key, here, step, zone)
    }

    /// The open questions of an agent at `now`: still waiting, and not past their 10 minutes.
    pub fn open_asks(a: &Watched, now: u64) -> Vec<&crate::api::AgentAsk> {
        a.asks.iter().filter(|q| q.state == "waiting" && now < q.until).collect()
    }

    /// What `api/agent-live` says of the page's agents: who made the link, what it is, its verdict.
    pub fn sessions(&mut self, list: &[AgentSession]) {
        for s in list {
            let a = self.entry(&s.id);
            a.name = s.name.clone();
            if !s.by.is_empty() {
                a.by = s.by.clone();
            }
            if !s.scope.is_empty() {
                a.scope = s.scope.clone();
            }
            // (a session that says less of what it is doesn't take away what another said)
            let said = Watched { harness: s.harness.clone(), ..Watched::default() }.model();
            if !said.is_empty() && (a.harness.is_empty() || a.model() == "Claude" || said != "Claude") || a.harness.is_empty() {
                a.harness = s.harness.clone();
            }
            if a.since == 0 || (s.since > 0 && s.since < a.since) {
                a.since = s.since;
            }
            if s.last >= a.last {
                a.last = s.last;
                a.key = s.key.clone();
                a.token = s.token.clone();
                a.paused = s.paused;
                a.stopped = s.stopped;
            }
            a.calls = a.calls.max(s.calls);
            if !s.verdict.is_empty() {
                a.verdict = s.verdict.clone();
            }
        }
    }

    /// `api/activity`'s agents, read now and then: those at work when the app opened, without a notice; a new one
    /// the live stream missed, with one.
    pub fn activity(&mut self, list: &[crate::api::AgentAt], now: u64) {
        for s in list.iter().filter(|s| !s.id.is_empty()) {
            let new = self.get(&s.id).is_none();
            let a = self.entry(&s.id);
            a.name = s.name.clone();
            let key = format!("{}/{}/{}", s.project, s.chapter, s.page);
            if s.last >= a.last {
                a.last = s.last;
                a.key = key.clone();
                a.paused = s.paused;
                a.stopped = s.stopped;
                if let Some(t) = &s.token {
                    a.token = t.clone();
                }
            }
            if new {
                a.since = s.last;
                if self.seeded && now.saturating_sub(s.last) < THINKING_MS {
                    let (id, name) = (s.id.clone(), s.name.clone());
                    self.notices.push(Notice { agent: id, ended: false, title: name, text: format!("Empezó en {}", place_es(&key)), at: now });
                }
            }
        }
        self.seeded = true;
    }

    fn end_notice(&mut self, id: &str, at: u64) {
        let Some(a) = self.get(id) else { return };
        let title = format!("{} terminó", a.name);
        let mut text = a.summary_es();
        if !a.said.is_empty() {
            text = format!("{}\n{text}", a.said);
        }
        if a.waiting > 0 {
            text = format!("{text}\nSin terminar: falta limpiar {}.", crate::library::plural(a.waiting as usize, "texto", "textos"));
        }
        let agent = id.to_string();
        self.notices.retain(|n| n.agent != agent);
        self.notices.push(Notice { agent, ended: true, title, text, at });
        if self.follow.agent.as_deref() == Some(id) {
            self.follow.on = false;
            self.target = None;
        }
    }

    /// The person is down the list or back at its top (there, what arrived while reading leaves the list's end).
    pub fn set_reading(&mut self, on: bool) {
        self.reading = on;
        if !on {
            for a in &mut self.agents {
                a.held = 0;
            }
        }
    }

    /// The server no longer has a call's pictures: its row shows none.
    pub fn shot_gone(&mut self, id: u64) {
        for c in self.agents.iter_mut().flat_map(|a| a.feed.iter_mut()).filter(|c| c.id == id) {
            c.shot = None;
        }
    }

    /// The live stream dropped: an end told meanwhile didn't reach here, and a server that restarted won't tell the ones
    /// it had on its way. If the end does come, its row takes it.
    pub fn stream_down(&mut self) {
        for c in self.agents.iter_mut().flat_map(|a| a.feed.iter_mut()).filter(|c| c.state == "run") {
            c.state = "lost".into();
        }
    }

    /// A call whose end didn't come stops looking like it runs: its agent is gone, or it has been too long.
    fn lost_ends(&mut self, now: u64) {
        for a in &mut self.agents {
            let gone = (a.ended || a.stopped || a.revoked) && now.saturating_sub(a.last) >= GONE_GRACE_MS;
            for c in a.feed.iter_mut().filter(|c| c.state == "run") {
                if gone || now.saturating_sub(c.at) >= RUN_MAX_MS {
                    c.state = "lost".into();
                }
            }
        }
    }

    /// Each frame: calls that lost their end; an agent quiet for long after changing pages has ended; old notices of
    /// arrivals go.
    pub fn due(&mut self, now: u64) {
        self.lost_ends(now);
        let quiet: Vec<String> = self
            .agents
            .iter()
            .filter(|a| !a.ended && !a.paused && !a.stopped && !a.changed.is_empty() && a.current().is_none() && now.saturating_sub(a.last) > ENDED_MS)
            .map(|a| a.id.clone())
            .collect();
        for id in quiet {
            if let Some(a) = self.agents.iter_mut().find(|a| a.id == id) {
                a.ended = true;
            }
            self.end_notice(&id, now);
        }
        self.notices.retain(|n| n.ended || now.saturating_sub(n.at) < ARRIVED_MS);
    }

    /// The page an agent ended on that it changed last, for Revisar.
    pub fn review_place(&self, id: &str) -> Option<String> {
        let a = self.get(id)?;
        a.feed.iter().rev().map(|c| &c.key).find(|k| a.changed.contains(*k)).cloned().or_else(|| a.changed.iter().next_back().cloned())
    }

    /// The agents to show on a work: those on it, working first; the ones of other works aren't the person's concern here.
    pub fn on_work(&self, work: &str) -> Vec<&Watched> {
        let mut l: Vec<&Watched> = self.agents.iter().filter(|a| a.key.is_empty() || a.key.split('/').next() == Some(work)).collect();
        l.sort_by_key(|a| (a.ended || a.stopped, std::cmp::Reverse(a.last)));
        l
    }

    /// The boxes on page `key` now: an agent's last zone there while it is recent.
    pub fn boxes(&self, key: &str, now: u64) -> Vec<(&Watched, Rect)> {
        self.agents
            .iter()
            .filter(|a| !a.ended && !a.stopped)
            .filter_map(|a| a.zone.as_ref().filter(|(k, _, at)| k == key && now.saturating_sub(*at) < BOX_MS).map(|(_, z, _)| (a, *z)))
            .collect()
    }
}

/// A page's place, as the notices say it: "t01, p001".
pub fn place_es(key: &str) -> String {
    match crate::pagestate::split_key(key) {
        Some((_, ch, pg)) if pg.is_empty() => ch,
        Some((_, ch, pg)) => format!("{ch}, {}", page_short(&pg)),
        None => key.to_string(),
    }
}

/// A page as a line about an agent says it: «p003» as it is, a long file name by its number («images-14» is p014), and
/// one with no number cut short (the whole name is where the page is listed).
pub fn page_short(page: &str) -> String {
    let n = page.chars().count();
    let numbered = page.strip_prefix('p').is_some_and(|d| !d.is_empty() && d.chars().all(|c| c.is_ascii_digit()));
    if numbered || n <= 6 {
        return page.to_string();
    }
    let stem = page.rsplit_once('.').map_or(page, |(s, ext)| if ext.len() <= 4 { s } else { page });
    let digits: String = stem.chars().rev().take_while(char::is_ascii_digit).collect::<Vec<_>>().into_iter().rev().collect();
    match digits.parse::<u64>() {
        Ok(k) if !digits.is_empty() && digits.len() <= 5 => format!("p{k:03}"),
        _ => crate::ui::library::ellipsize(page, 12),
    }
}

impl State {
    /// An agent's event or a job's, for the person watching: its card and feed, the notices, the view if it's followed.
    pub fn watch_event(&mut self, e: &crate::api::Event) -> Vec<Cmd> {
        let here = self.page_key().filter(|_| self.screen == crate::state::Screen::Page).unwrap_or_default();
        let go = match e {
            crate::api::Event::Agent(k, d) => self.watch.event(k, d, &here),
            crate::api::Event::Job(j) => self.watch.job(j, &here),
            _ => return vec![],
        };
        self.watch_go(go)
    }

    fn watch_go(&mut self, go: Vec<Go>) -> Vec<Cmd> {
        let mut cmds = vec![];
        for g in go {
            match g {
                Go::Page(to) => cmds.extend(self.follow_to(&to)),
                Go::Step(s) => {
                    if s != self.pg.step && self.steps().iter().any(|x| x.id == s) {
                        self.set_step(s, false);
                    }
                }
                Go::Zone(k, z) => self.watch.target = Some((k, z)),
            }
        }
        cmds
    }

    /// The followed agent went to another page: the view goes there too.
    pub fn follow_to(&mut self, key: &str) -> Vec<Cmd> {
        let Some((p, ch, pg)) = crate::pagestate::split_key(key) else { return vec![] };
        if self.nav.work.as_deref() == Some(p.as_str())
            && self.nav.chapter.as_deref() == Some(ch.as_str())
            && let Some(i) = self.nav.pages.ready().and_then(|c| c.pages.iter().position(|s| s.page == pg))
        {
            self.open_page_at(i);
            return vec![];
        }
        self.go(&p, &ch, &pg)
    }

    /// Seguir: the view goes where this agent is now and stays with it; the Agente tab opens.
    pub fn follow(&mut self, agent: &str) -> Vec<Cmd> {
        self.watch.follow.start(agent);
        self.watch.notices.retain(|n| n.agent != agent || n.ended);
        let mut cmds = self.set_page_tab(crate::pagestate::Side::Agent);
        self.config = None;
        let Some(a) = self.watch.get(agent).cloned() else { return cmds };
        if a.key.contains('/') && (a.key != self.pg.key || self.screen != crate::state::Screen::Page) {
            cmds.extend(self.follow_to(&a.key));
        }
        if let Some(s) = a.feed.iter().rev().find_map(|c| c.step)
            && s != self.pg.step
            && self.steps().iter().any(|x| x.id == s)
        {
            self.set_step(s, false);
        }
        if let Some((k, z, _)) = a.zone {
            self.watch.target = Some((k, z));
        }
        cmds
    }

    /// Dejar de seguir, by the button.
    pub fn unfollow(&mut self) {
        self.watch.follow.on = false;
        self.watch.target = None;
        self.watch.flight = None;
    }

    /// The person moved on their own: following ends, and they're told how to go back.
    pub fn follow_manual(&mut self) {
        if self.watch.follow.manual() {
            self.watch.target = None;
            self.watch.flight = None;
            let name = self.watch.follow.agent.as_deref().and_then(|a| self.watch.get(a)).map_or("al agente".to_string(), |a| format!("a {}", a.name));
            self.toast(format!("Dejaste de seguir {name}: Seguir, en Agente, vuelve a seguirlo"), false);
        }
    }

    /// A call of the list clicked: the view goes to that page, its step and its zone, and following ends if it was on.
    pub fn go_to_call(&mut self, c: &Call) -> Vec<Cmd> {
        self.follow_manual();
        let mut cmds = vec![];
        if c.key.contains('/') && c.key != self.pg.key {
            cmds.extend(self.follow_to(&c.key));
        }
        if let Some(s) = c.step
            && s != self.pg.step
            && self.steps().iter().any(|x| x.id == s)
        {
            self.set_step(s, false);
        }
        if let Some(z) = c.zone {
            self.watch.target = Some((c.key.clone(), z));
        }
        cmds
    }

    /// Ver, on a square a question asks about: its page, the camera on it.
    pub fn go_to_square(&mut self, key: &str, z: Rect) -> Vec<Cmd> {
        self.follow_manual();
        let mut cmds = vec![];
        if key.contains('/') && key != self.pg.key {
            cmds.extend(self.follow_to(key));
        }
        self.watch.target = Some((key.to_string(), z));
        cmds
    }

    /// Revisar, in the notice of an agent that ended: its last page's Revisión.
    pub fn review_agent(&mut self, agent: &str) -> Vec<Cmd> {
        self.watch.notices.retain(|n| n.agent != agent);
        self.config = None;
        self.watch.fit = true;
        let mut cmds = self.set_page_tab(crate::pagestate::Side::Step);
        if let Some(k) = self.watch.review_place(agent)
            && (k != self.pg.key || self.screen != crate::state::Screen::Page)
        {
            cmds.extend(self.follow_to(&k));
        }
        if self.steps().iter().any(|x| x.id == "review") {
            self.set_step("review", false);
        }
        cmds
    }

    /// Renombrar: every card and box says the new name as soon as the server takes it.
    pub fn rename_agent(&mut self, id: &str, name: &str) -> Vec<Cmd> {
        let name = name.trim();
        if name.is_empty() {
            return vec![];
        }
        for a in self.watch.agents.iter_mut().filter(|a| a.id == id) {
            a.name = name.to_string();
        }
        vec![Cmd::AgentRename { id: id.to_string(), name: name.to_string() }]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    impl Watch {
        fn get_for_test(&mut self, id: &str) -> &mut Watched {
            self.entry(id)
        }
    }

    fn call(token: &str, what: &str, state: &str, at: u64) -> AgentCall {
        AgentCall {
            token: token.into(),
            name: "Claude".into(),
            kind: "call".into(),
            id: at,
            state: state.into(),
            what: what.into(),
            at,
            ..AgentCall::default()
        }
    }

    const K: &str = "w/c1/p001";

    #[test]
    fn the_live_view_follows_the_clean_and_the_texts() {
        let mut l = Live::default();
        let ev = |s: &str| serde_json::from_str::<Value>(s).unwrap();
        l.event(&ev(r#"{"stage":"read","state":"done","blocks":[{"n":1,"box":[10,10,50,30],"text":""}]}"#), 1);
        l.event(&ev(r#"{"stage":"translate","state":"done","texts":[{"n":1,"es":"HOLA"}]}"#), 2);
        assert_eq!(l.read[0].text, "HOLA");
        l.event(&ev(r#"{"stage":"clean","state":"all","total":2}"#), 3);
        l.event(&ev(r#"{"stage":"clean","n":1,"k":1,"state":"start","box":[10,10,40,20]}"#), 4);
        assert_eq!(l.cleaned(), (0, 2));
        assert_eq!(l.cleaning[0].zone, [10.0, 10.0, 50.0, 30.0]);
        l.event(&ev(r#"{"stage":"clean","n":1,"k":1,"state":"done","box":[10,10,40,20]}"#), 5);
        assert_eq!(l.cleaned(), (1, 2));
        l.event(&ev(r#"{"stage":"type","lang":"es","n":1,"box":[10,10,50,30],"text":"HOLA"}"#), 6);
        assert_eq!(l.typed.len(), 1);
        l.event(&ev(r#"{"stage":"done"}"#), 7);
        assert_eq!(l.ended, Some(7));
    }

    #[test]
    fn an_agent_arrives_once_with_a_notice_and_nothing_moves_unless_followed() {
        let mut w = Watch::default();
        let mut c = call("a|w/c1/p001", "Limpia el texto 3", "run", 1000);
        c.zone = Some(vec![10.0, 20.0, 110.0, 220.0]);
        assert_eq!(w.event(K, &c, K), vec![], "nobody follows it: the view stays");
        assert_eq!(w.notices.len(), 1);
        assert_eq!(w.notices[0].text, "Empezó en c1, p001");
        assert_eq!(w.get("a").unwrap().zone.as_ref().unwrap().1, [10.0, 20.0, 110.0, 220.0], "its box is there all the same");
        w.event(K, &call("a|w/c1/p001", "Mira", "run", 2000), K);
        assert_eq!(w.notices.len(), 1, "once");
        assert_eq!(w.get("a").unwrap().calls, 2);
    }

    #[test]
    fn it_connects_first_and_the_notice_says_where_it_starts() {
        let mut w = Watch::default();
        let c = AgentCall { token: "a".into(), name: "Claude".into(), kind: "connected".into(), at: 1000, ..AgentCall::default() };
        assert_eq!(w.event("w", &c, ""), vec![]);
        assert_eq!(w.notices[0].text, "Se conectó a Capikoma");
        assert_eq!(w.get("a").unwrap().state_es(1000), "Conectado");
        // (Seguir before it names a page: nothing to go to yet, it goes when it does)
        w.follow.start("a");
        let go = w.event(K, &call("a|w/c1/p001", "Lee la guía de la API", "run", 2000), "");
        assert_eq!(go, vec![Go::Page(K.into())]);
        assert_eq!(w.notices[0].text, "Empezó en c1, p001");
    }

    #[test]
    fn following_goes_to_its_page_its_step_and_its_zone() {
        let mut w = Watch::default();
        w.event(K, &call("a|w/c1/p001", "Mira", "run", 1000), K);
        w.follow.start("a");
        let mut c = call("a|w/c1/p002", "Usa bubble_clean", "run", 2000);
        c.zone = Some(vec![1.0, 2.0, 3.0, 4.0]);
        assert_eq!(w.event("w/c1/p002", &c, K), vec![Go::Page("w/c1/p002".into()), Go::Step("clean"), Go::Zone("w/c1/p002".into(), [1.0, 2.0, 3.0, 4.0])]);
        // (a look at the page takes the view nowhere; another agent neither)
        assert_eq!(w.event("w/c1/p002", &call("a|w/c1/p002", "Mira la vista ES", "run", 3000), "w/c1/p002"), vec![]);
        assert_eq!(w.event("w/c1/p009", &call("b|w/c1/p009", "Limpia el texto 1", "run", 3100), "w/c1/p002"), vec![]);
        // (the call's end moves nothing)
        c.state = "ok".into();
        assert_eq!(w.event("w/c1/p002", &c, "w/c1/p002"), vec![]);
    }

    #[test]
    fn the_person_moving_lets_go_and_says_so_once() {
        let mut w = Watch::default();
        w.event(K, &call("a|w/c1/p001", "Mira", "run", 1000), K);
        assert!(!w.follow.manual(), "not following: nothing to say");
        w.follow.start("a");
        assert!(w.follow.manual());
        assert!(!w.follow.manual());
        assert_eq!(w.follow.agent.as_deref(), Some("a"), "the tab offers Seguir again");
        assert_eq!(w.event(K, &call("a|w/c1/p001", "Limpia el texto 1", "run", 2000), "w/c1/p002"), vec![], "let go: it stays");
    }

    #[test]
    fn inside_a_long_call_the_jobs_trace_moves_step_zone_and_preview() {
        let mut w = Watch::default();
        w.event(K, &call("a|w/c1/p001", "Mira", "run", 1000), K);
        w.follow.start("a");
        let mut j = Job {
            id: 7,
            project: "w".into(),
            chapter: "c1".into(),
            page: "p001".into(),
            by: "agente:Claude".into(),
            state: crate::api::JobState::Running,
            log: "tool\n@@capikoma {\"i\":5,\"stage\":\"agent\",\"state\":\"tool\",\"tool\":\"page_auto\",\"box\":null}\n@@capikoma {\"i\":6,\"stage\":\"agent\",\"state\":\"tool\",\"tool\":\"clean_items\",\"box\":[1,2,30,40]}\n@@capikoma {\"i\":7,\"stage\":\"preview\",\"what\":\"quick\"}".into(),
            ..Job::default()
        };
        assert_eq!(w.job(&j, K), vec![Go::Step("clean"), Go::Zone(K.into(), [1.0, 2.0, 30.0, 40.0])]);
        assert_eq!(w.preview, Some((K.into(), 7)));
        assert_eq!(w.job(&j, K), vec![], "what was read isn't read again");
        j.log.push_str("\n@@capikoma {\"i\":8,\"stage\":\"agent\",\"state\":\"tool\",\"tool\":\"letter_items\",\"box\":[5,6,70,80]}");
        assert_eq!(w.job(&j, K), vec![Go::Step("texts"), Go::Zone(K.into(), [5.0, 6.0, 70.0, 80.0])]);
        assert!(w.get("a").unwrap().changed.contains(K));
        // (another person's job moves nothing)
        let other = Job { id: 8, by: "human".into(), ..j.clone() };
        assert_eq!(w.job(&other, K), vec![]);
    }

    #[test]
    fn calls_are_kept_with_their_end_and_the_error_counted() {
        let mut w = Watch::default();
        let mut c = call("a|w/c1/p001", "Usa clean_zone", "run", 1000);
        c.zone = Some(vec![1.0, 2.0, 3.0, 4.0]);
        w.event(K, &c, K);
        assert_eq!(w.get("a").unwrap().current().unwrap().what, "Limpia una zona");
        let mut e = call("a|w/c1/p001", "Usa clean_zone", "bad", 1000);
        e.ms = 40;
        w.event(K, &e, K);
        let a = w.get("a").unwrap();
        assert_eq!((a.calls, a.bad, a.feed.len(), a.current().is_none()), (1, 1, 1, true));
        assert_eq!(a.feed[0].zone, Some([1.0, 2.0, 3.0, 4.0]), "its zone stays");
    }

    #[test]
    fn a_card_starts_folded_on_its_newest_3() {
        let mut w = Watch::default();
        for i in 0..24 {
            w.event(K, &call("a|w/c1/p001", "Mira", "ok", 1000 + i), K);
        }
        let a = w.agents.first_mut().unwrap();
        assert_eq!((a.listed(), a.left(), a.rows().next().unwrap().id), (FOLDED, 21, 1023), "the newest 3");
        a.all = true;
        assert_eq!(a.listed(), PAGE, "Ver todas: the list as it was");
    }

    #[test]
    fn a_page_said_short_and_no_dangling_comma() {
        assert_eq!(page_short("p003"), "p003");
        assert_eq!(page_short("images-14"), "p014");
        assert_eq!(page_short("Obra_c001_007.jpg"), "p007");
        assert_eq!(page_short("portada"), "portada");
        assert_eq!(page_short("una portada muy larga"), crate::ui::library::ellipsize("una portada muy larga", 12));
        assert_eq!(place_es("w/supes/"), "supes");
        assert_eq!(place_es("w/supes/images-2"), "supes, p002");
    }

    #[test]
    fn the_list_shows_the_newest_15_and_cargar_adds_15_up_to_what_is_kept() {
        let mut w = Watch::default();
        for i in 0..(FEED as u64 + 30) {
            w.event(K, &call("a|w/c1/p001", "Mira", "ok", 1000 + i), K);
        }
        w.agents.first_mut().unwrap().all = true;
        let a = w.get("a").unwrap();
        assert_eq!((a.calls, a.feed.len(), a.listed(), a.left()), (FEED as u64 + 30, FEED, PAGE, FEED - PAGE));
        assert_eq!(a.rows().next().unwrap().id, 1000 + FEED as u64 + 29, "the newest first");
        assert_eq!(a.rows().last().unwrap().id, 1000 + FEED as u64 + 15);
        let a = w.agents.first_mut().unwrap();
        a.pages += 1;
        assert_eq!(a.listed(), 30);
        a.pages = 100;
        assert_eq!((a.listed(), a.left()), (FEED, 0), "it ends where the app's list ends");
    }

    #[test]
    fn what_arrives_while_reading_keeps_the_rows_being_read() {
        let mut w = Watch::default();
        for i in 0..20 {
            w.event(K, &call("a|w/c1/p001", "Mira", "ok", 1000 + i), K);
        }
        w.agents.first_mut().unwrap().all = true;
        let oldest = w.get("a").unwrap().rows().last().unwrap().id;
        w.set_reading(true);
        w.event(K, &call("a|w/c1/p001", "Mira", "run", 2000), K);
        w.event(K, &call("a|w/c1/p001", "Mira", "ok", 2000), K);
        w.event(K, &call("a|w/c1/p001", "Mira", "ok", 2001), K);
        let a = w.get("a").unwrap();
        assert_eq!((a.listed(), a.held, a.rows().last().unwrap().id), (17, 2, oldest), "the same call's end adds no row");
        // (back at the top: 15 again)
        w.set_reading(false);
        assert_eq!(w.get("a").unwrap().listed(), PAGE);
        w.event(K, &call("a|w/c1/p001", "Mira", "ok", 2002), K);
        assert_eq!(w.get("a").unwrap().listed(), PAGE);
    }

    #[test]
    fn a_call_whose_end_never_came_stops_running_without_saying_it_failed() {
        let t = "a|w/c1/p001";
        // ---- too long
        let mut w = Watch::default();
        w.event(K, &call(t, "Hace la página entera", "run", 1000), K);
        w.event(K, &call(t, "Mira", "ok", 2000), K);
        w.due(1000 + RUN_MAX_MS - 1);
        assert_eq!(w.get("a").unwrap().current().unwrap().what, "Hace la página entera");
        w.due(1000 + RUN_MAX_MS);
        let a = w.get("a").unwrap();
        assert!(a.current().is_none());
        assert_eq!((a.feed[0].state.as_str(), a.bad), ("lost", 0), "it doesn't say it failed");
        // (its end comes after all: it takes it)
        let mut e = call(t, "Hace la página entera", "ok", 1000);
        e.ms = 900_000;
        w.event(K, &e, K);
        assert_eq!((w.get("a").unwrap().feed[0].state.as_str(), w.get("a").unwrap().feed[0].ms), ("ok", 900_000));
        // ---- its agent gone: at once, once the end it could still send had its moment
        let mut w = Watch::default();
        w.event(K, &call(t, "Usa letter_items", "run", 1000), K);
        w.get_for_test("a").ended = true;
        w.due(1000 + GONE_GRACE_MS - 1);
        assert!(w.get("a").unwrap().current().is_some());
        w.due(1000 + GONE_GRACE_MS);
        assert!(w.get("a").unwrap().current().is_none());
        // (stopped and revoked too)
        for how in ["cancel", "revoked"] {
            let mut w = Watch::default();
            w.event(K, &call(t, "Usa letter_items", "run", 1000), K);
            w.event(K, &AgentCall { token: t.into(), kind: how.into(), at: 1100, ..AgentCall::default() }, K);
            w.due(1100 + GONE_GRACE_MS);
            assert_eq!(w.get("a").unwrap().feed[0].state, "lost", "{how}");
        }
        // ---- the stream dropped (a server restarting): at once
        let mut w = Watch::default();
        w.event(K, &call(t, "Usa letter_items", "run", 1000), K);
        w.stream_down();
        assert_eq!(w.get("a").unwrap().feed[0].state, "lost");
        // ---- a run stuck no longer stops the quiet one from having ended
        let mut w = Watch::default();
        w.event(K, &call(t, "Usa letter_items", "run", 1000), K);
        w.due(1000 + RUN_MAX_MS + ENDED_MS + 1);
        assert!(w.get("a").unwrap().ended);
    }

    #[test]
    fn a_calls_picture_and_words_come_with_its_events() {
        let mut w = Watch::default();
        let t = "a|w/c1/p001";
        let mut c = call(t, "PUT /script", "run", 1000);
        c.says = Some("TEXTO: Hola".into());
        w.event(K, &c, K);
        let mut e = call(t, "PUT /script", "ok", 1000);
        e.shot = Some("change".into());
        w.event(K, &e, K);
        let f = &w.get("a").unwrap().feed[0];
        assert_eq!((f.says.as_str(), f.shot), ("TEXTO: Hola", Some(Shot::Change)), "its end doesn't take its words");
        w.shot_gone(1000);
        assert_eq!(w.get("a").unwrap().feed[0].shot, None, "gone from the server: no room for it");
        // (a cancelled job's end: bad for an older app, not a failure here)
        let mut e = call(t, "Hace la página entera", "bad", 2000);
        e.canceled = true;
        w.event(K, &e, K);
        let a = w.get("a").unwrap();
        assert_eq!((a.feed[1].state.as_str(), a.bad), ("canceled", 0));
    }

    #[test]
    fn it_says_it_ended_or_it_goes_quiet_and_the_notice_says_what_it_did() {
        let mut w = Watch::default();
        w.event(K, &call("a|w/c1/p001", "Usa letter_items", "run", 1000), K);
        w.event(K, &call("a|w/c1/p001", "Usa letter_items", "ok", 1000), K);
        w.follow.start("a");
        w.due(1000 + ENDED_MS);
        assert!(!w.get("a").unwrap().ended, "not yet");
        let d = AgentCall {
            token: "a|w/c1/p001".into(),
            name: "Claude".into(),
            kind: "done".into(),
            said: Some("Dos globos quedan justos.".into()),
            at: 5000,
            ..AgentCall::default()
        };
        w.event(K, &d, K);
        let n = w.notices.last().unwrap();
        assert!(n.ended && n.title == "Claude terminó" && n.text.contains("Dos globos") && n.text.contains("1 página"), "{n:?}");
        assert!(!w.follow.on, "nothing left to follow");
        let mut e = call("a|w/c1/p001", DONE_CALL, "run", 5000);
        w.event(K, &e, K);
        e.state = "ok".into();
        w.event(K, &e, K);
        assert!(w.get("a").unwrap().ended, "its saying so is no new work");
        assert!(w.boxes(K, 5000).is_empty(), "its box goes");
        assert_eq!(w.review_place("a").as_deref(), Some(K));
        // (one that goes silent, having changed pages, ends too; one that only looked doesn't)
        let mut w = Watch::default();
        w.event(K, &call("a|w/c1/p001", "Usa letter_items", "ok", 1000), K);
        w.event(K, &call("b|w/c1/p001", "Mira la vista ES", "ok", 1000), K);
        w.due(2000 + ENDED_MS);
        assert!(w.get("a").unwrap().ended && !w.get("b").unwrap().ended);
        assert_eq!(w.notices.iter().filter(|n| n.ended).count(), 1);
    }

    #[test]
    fn its_hand_on_it_shows() {
        let mut w = Watch::default();
        let t = "a|w/c1/p001";
        w.event(K, &call(t, "Mira", "ok", 1000), K);
        assert_eq!(w.get("a").unwrap().state_es(1000), "Pensando");
        assert_eq!(w.get("a").unwrap().state_es(1000 + THINKING_MS), "Sin llamadas");
        let k = |kind: &str| AgentCall { token: t.into(), kind: kind.into(), at: 1100, ..AgentCall::default() };
        w.event(K, &k("pause"), K);
        assert_eq!(w.get("a").unwrap().state_es(1100), "En pausa");
        w.event(K, &call(t, "Mira", "ok", 1000), K);
        assert_eq!(w.get("a").unwrap().state_es(1100), "En pausa", "the end of a call on its way doesn't lift it");
        w.event(K, &k("resume"), K);
        w.event(K, &k("cancel"), K);
        assert_eq!(w.get("a").unwrap().state_es(1100), "Detenido");
        assert!(w.agents.len() == 1 && w.get("a").unwrap().token == t);
    }

    #[test]
    fn the_model_comes_from_what_it_sends() {
        let a = Watched { harness: "claude-sonnet-5-5".into(), ..Watched::default() };
        assert_eq!(a.model(), "Claude Sonnet");
        assert_eq!(Watched { harness: "curl/8.1".into(), ..Watched::default() }.model(), "");
        assert_eq!(Watched { name: "Mi DeepSeek".into(), ..Watched::default() }.model(), "DeepSeek");
    }

    #[test]
    fn flying_to_a_zone() {
        let canvas = [1000.0, 800.0];
        let doc = [3000.0, 4000.0];
        let fit = 0.2;
        let now = Cam { zoom: fit, center: [1500.0, 2000.0] };
        // a balloon of 300 x 400: over half the canvas's height, but within 3 times the fit
        let c = camera_for([600.0, 800.0, 900.0, 1200.0], canvas, doc, now);
        assert_eq!(c.center, [750.0, 1000.0]);
        assert!((c.zoom - fit * 3.0).abs() < 1e-3, "{}", c.zoom);
        // a big zone: the page's fit at least
        assert!((camera_for([0.0, 0.0, 3000.0, 4000.0], canvas, doc, c).zoom - fit).abs() < 1e-3);
        // a zoom close to it stays: a run of balloons pans
        let near = Cam { zoom: 0.55, center: [0.0, 0.0] };
        assert_eq!(camera_for([600.0, 800.0, 900.0, 1200.0], canvas, doc, near).zoom, 0.55);
        // the flight starts where it is and ends on it, smoothly
        let f = Flight { from: now, to: c, t: 0.0 };
        assert_eq!(f.at(0.0), now);
        assert_eq!(f.at(FLIGHT_MS * 2.0).center, c.center);
        let mid = f.at(FLIGHT_MS / 2.0);
        assert!(mid.center[0] < now.center[0] && mid.center[0] > c.center[0] && mid.zoom > now.zoom && mid.zoom < c.zoom);
    }

    #[test]
    fn steps_by_what_a_call_says() {
        assert_eq!(step_for_call("Limpia el texto 3"), Some("clean"));
        assert_eq!(step_for_call("Usa letter_items"), Some("texts"));
        assert_eq!(step_for_call("PUT /script"), Some("texts"));
        assert_eq!(step_for_call("Revisa la página contra la raw"), Some("review"));
        assert_eq!(step_for_call("Mira la vista CLEAN"), None);
        assert_eq!(step_for_call("Lee la guía de la API"), None);
        assert_eq!(step_for_tool("clean_items"), Some("clean"));
        assert_eq!(step_for_tool("page_auto"), None);
    }

    #[test]
    fn several_notices_in_one_line() {
        let n = |ended: bool| Notice { agent: "a".into(), ended, title: "a".into(), text: String::new(), at: 0 };
        assert_eq!(notices_line(&[n(false), n(false), n(false)]), "3 agentes llegaron");
        assert_eq!(notices_line(&[n(true), n(true)]), "2 agentes terminaron");
        assert_eq!(notices_line(&[n(false), n(true), n(false)]), "2 agentes llegaron, a terminó");
        assert_eq!(notices_line(&[n(false), n(true)]), "a llegó, a terminó");
        let named = |title: &str, ended: bool| Notice { agent: "8313d8a7".into(), ended, title: title.into(), text: String::new(), at: 0 };
        assert_eq!(notices_line(&[named("Claude de Ana", false), named("Capibot", false)]), "Claude de Ana y Capibot llegaron");
        assert_eq!(notices_line(&[named("A", false), named("B", false), named("C", false), named("D", false)]), "4 agentes llegaron", "four: counted");
    }

    #[test]
    fn a_rename_shows_at_once() {
        let mut s = State::default();
        s.watch.event(K, &call("a|w/c1/p001", "Mira", "ok", 1000), K);
        assert_eq!(s.rename_agent("a", "  Ana IA "), vec![Cmd::AgentRename { id: "a".into(), name: "Ana IA".into() }]);
        assert_eq!(s.watch.get("a").unwrap().name, "Ana IA");
        assert_eq!(s.rename_agent("a", " "), vec![], "a name is needed");
    }

    #[test]
    fn an_agents_question_shows_with_its_options_and_then_what_came_of_it() {
        let mut w = Watch::default();
        let q = |state: &str, choice: Option<usize>| crate::api::AgentAsk {
            id: 9,
            question: "¿Uso Relleno generativo en el cartel?".into(),
            options: vec!["Sí".into(), "No, esperar a una PC".into()],
            cautious: 1,
            state: state.into(),
            choice,
            by: choice.map(|_| "Ana".into()),
            until: 700_000,
            ..Default::default()
        };
        let ask = AgentCall {
            token: "c|w/c1/p001".into(),
            name: "Capibot".into(),
            kind: "ask".into(),
            at: 1000,
            ask: Some(Box::new(q("waiting", None))),
            ..AgentCall::default()
        };
        w.event("w/c1/p001", &ask, "");
        let a = w.get("c").unwrap();
        assert!(a.capibot());
        assert_eq!(Watch::open_asks(a, 2000).len(), 1);
        assert!(Watch::open_asks(a, 700_000).is_empty(), "past its 10 minutes: the cautious option holds");
        let answered = AgentCall { kind: "answered".into(), ask: Some(Box::new(q("answered", Some(0)))), at: 3000, ..ask.clone() };
        w.event("w/c1/p001", &answered, "");
        let a = w.get("c").unwrap();
        assert_eq!((a.asks.len(), a.asks[0].choice), (1, Some(0)), "one question, now answered");
        assert!(Watch::open_asks(a, 4000).is_empty());
    }
}
