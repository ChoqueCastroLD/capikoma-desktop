//! Capibot in the app: Capikoma's own agent, run on the server and paid from the work's scan's Capikoma balance, for
//! whoever has no agent of their own (src/capibot.rs). On the screens it is an outside agent like any other (its card,
//! its calls, its face where it works); here only what's its own: starting it (a range of the chapter's real pages, the
//! part, Rápido or Máxima calidad, a spending cap, and what it would do there measured from the pages), what it's busy
//! on for the whole scan, stopping that to use it elsewhere, and its conversation: one a run, on the server, where it
//! says what it does, asks, and takes what the people of the scan write. Read once a work; then the events stream keeps
//! it (Event::Capibot), never a poll. Pure state; ui/capibot.rs draws it.

use serde::Deserialize;
use serde_json::{Value, json};

/// Its name, as the server's token says it.
pub const NAME: &str = "Capibot";
/// A read of the scan's Capibot for a work isn't asked again within this while (the same frame asking twice).
pub const ASK_GAP_MS: u64 = 3_000;
/// With no work open, the scan's Capibot is read again this often (its events keep a live one current).
pub const HOME_GAP_MS: u64 = 30_000;

/// A run as the server says it (`api/capibot`).
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct Run {
    #[serde(default)]
    pub id: u64,
    #[serde(default)]
    pub scan_name: String,
    #[serde(default)]
    pub project: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub chapter: String,
    #[serde(default)]
    pub pages: String,
    #[serde(default)]
    pub count: usize,
    #[serde(default)]
    pub modo: String,
    #[serde(default)]
    pub by: String,
    #[serde(default)]
    pub at: u64,
    /// queued | running | ended
    #[serde(default)]
    pub state: String,
    #[serde(default)]
    pub cap: f64,
    #[serde(default)]
    pub charged: f64,
    /// done | cap | balance | stopped | failed
    #[serde(default)]
    pub end: String,
    #[serde(default)]
    pub said: String,
    /// Its place in the server's line (0: it works).
    #[serde(default)]
    pub place: usize,
    /// What it's doing now, in the agent API's words, and on which page.
    #[serde(default)]
    pub doing: String,
    #[serde(default)]
    pub on: String,
    #[serde(default)]
    pub token: String,
    #[serde(default)]
    pub parte: String,
    /// A run a restart cut: the pages it didn't get to.
    #[serde(default)]
    pub left: String,
    /// The page it's on now.
    #[serde(default)]
    pub page: String,
    /// What it's doing this moment, in the chat's words («Preparando», «Capibot está pensando», «Leyendo p003»): the
    /// line under its last message. Empty: not working.
    #[serde(default)]
    pub busy: String,
}

impl Run {
    pub fn live(&self) -> bool {
        self.state != "ended" && !self.state.is_empty()
    }

    /// The pages in words: `todo c012`, `p003 a p007`.
    pub fn pages_es(&self) -> String {
        match self.pages.as_str() {
            "" | "all" => "todo el capítulo".into(),
            // (each page short: «images-2..images-14» is «p002 a p014»)
            p => p
                .split(',')
                .map(|r| r.split("..").map(|x| crate::follow::page_short(x.trim())).collect::<Vec<_>>().join(" a "))
                .collect::<Vec<_>>()
                .join(", "),
        }
    }

    /// Who asked for it, as a person reads it (the administrator's password is «human» on the server).
    fn who(&self) -> &str {
        if self.by == "human" || self.by.is_empty() { "el administrador" } else { &self.by }
    }

    /// The line where it's started: what it's on, for whom; waiting in line; or how it ended.
    pub fn line(&self) -> String {
        let place = format!("{}, {}", self.title, self.chapter);
        match self.state.as_str() {
            "queued" => format!("{NAME} espera su turno para {place} (lo pidió {}): el servidor ya tiene el máximo trabajando. Va {} en la fila.", self.who(), ordinal(self.place)),
            "running" => format!("{NAME} está trabajando en {place} (lo pidió {})", self.who()),
            _ => match self.end.as_str() {
                "cap" => format!("{NAME} se detuvo en {place}: llegó al tope de gasto de US${:.2}.", self.cap),
                "balance" => format!("{NAME} se detuvo en {place}: el saldo de Capikoma de {} llegó a cero.", self.scan_name),
                "stopped" => format!("{NAME} se detuvo en {place}. {}", self.said.trim()),
                "failed" => format!("{NAME} no terminó {place}. {}", self.said.trim()),
                "restart" => format!("{NAME} se detuvo en {place} porque el servidor se reinició."),
                _ => format!("{NAME} terminó {place}."),
            },
        }
    }

    /// What it spent so far, against its cap.
    pub fn spent_es(&self) -> String {
        format!("Lleva US${:.2} de un tope de US${:.2}", self.charged.max(0.0), self.cap)
    }

    /// The same, short: the panel's header and its card.
    pub fn spent_short(&self) -> String {
        format!("US${:.2} de US${:.2}", self.charged.max(0.0), self.cap)
    }

    /// Where it is and what it does, in a few words (the panel's header).
    pub fn now_es(&self) -> String {
        match self.state.as_str() {
            "queued" => format!("Espera su turno, va {} en la fila", ordinal(self.place)),
            "running" if !self.page.is_empty() => format!("Trabajando en {}", crate::follow::page_short(&self.page)),
            "running" => format!("Trabajando en {}", self.chapter),
            _ => match self.end.as_str() {
                "cap" => "Se detuvo en el tope de gasto".into(),
                "balance" => "Se detuvo: el saldo llegó a cero".into(),
                "stopped" => "Detenido".into(),
                "failed" => "No terminó".into(),
                "restart" => "Lo cortó un reinicio del servidor".into(),
                _ => "Terminó".into(),
            },
        }
    }
}

fn ordinal(n: usize) -> String {
    match n {
        1 => "primero".into(),
        2 => "segundo".into(),
        3 => "tercero".into(),
        n => format!("en el puesto {n}"),
    }
}

/// The estimate for the pages chosen: how many it would work on, the charge, the default cap, and what Revisar el
/// capítulo would cost instead.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct Estimate {
    #[serde(default)]
    pub pages: usize,
    #[serde(default)]
    pub charge: f64,
    #[serde(default)]
    pub cap: f64,
    #[serde(default)]
    pub review: f64,
}

/// What a run would do on the pages chosen, measured from their state by the server (`chat::plan`).
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct Plan {
    /// The pages it would work on, and all of them.
    #[serde(default)]
    pub todo: usize,
    #[serde(default)]
    pub total: usize,
    /// In words: «3 páginas sin limpiar, 5 sin guion y 12 ya terminadas».
    #[serde(default)]
    pub said: String,
}

impl Plan {
    /// Nothing left for a run there: the window offers the review instead.
    pub fn nothing(&self) -> bool {
        self.total > 0 && self.todo == 0
    }
}

/// The scan's Capibot, as last read for a work.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Status {
    pub work: String,
    pub run: Option<Run>,
    pub at: u64,
}

impl Status {
    pub fn read(work: &str, v: &Value, at: u64) -> Status {
        let run = v.get("run").filter(|r| !r.is_null()).and_then(|r| serde_json::from_value(r.clone()).ok());
        Status { work: work.to_string(), run, at }
    }

    /// Its run, live or ended in the last hour.
    pub fn live(&self) -> Option<&Run> {
        self.run.as_ref().filter(|r| r.live())
    }
}

/// Which part, as the outside agent's onboarding asks it.
pub const PARTES: [(&str, &str, &str); 3] = [
    ("todo", "Todo", "Limpia y letrea las páginas"),
    ("tipeo", "Solo textos", "Su texto sobre la raw, sin limpiar"),
    ("limpieza", "Solo limpieza", "Quita las letras de la raw, sin letrear"),
];
/// Rápido or Máxima calidad.
pub const MODOS: [(&str, &str, &str); 2] = [
    ("rapido", "Rápido", "Más o menos un minuto por página: el guion, la página entera y una tanda de arreglos"),
    ("calidad", "Máxima calidad", "Varias pasadas: mira cada máscara y cada texto de cerca. Puede usar las herramientas de pago que suben la calidad, y pregunta antes del Relleno generativo"),
];

/// The window that starts it.
#[derive(Debug, Clone, PartialEq)]
pub struct Sheet {
    pub work: String,
    pub chapter: String,
    /// The pages, from and to, among the chapter's own (empty: the first, the last). Nothing else can be chosen.
    pub from: String,
    pub to: String,
    pub parte: String,
    pub modo: String,
    /// The cap typed (US$); empty: the default, twice the estimate.
    pub cap: String,
    /// What the person wrote for it, from the conversation: its first message when it starts.
    pub note: String,
    pub estimate: Option<Estimate>,
    pub plan: Option<Plan>,
    /// The estimate was asked for these (pages, modo, parte).
    pub priced: (String, String, String),
    /// Who has it now in the scan, when it's busy: the takeover asks a confirmation first.
    pub busy: Option<Run>,
    pub confirm: bool,
    pub sending: bool,
    pub err: String,
    /// The start was refused for no balance: Recargar beside it.
    pub topup: bool,
}

impl Sheet {
    pub fn new(work: &str, chapter: &str, page: Option<&str>) -> Sheet {
        let page = page.unwrap_or_default().to_string();
        Sheet {
            work: work.into(),
            chapter: chapter.into(),
            from: page.clone(),
            to: page,
            parte: "todo".into(),
            modo: "rapido".into(),
            cap: String::new(),
            note: String::new(),
            estimate: None,
            plan: None,
            priced: Default::default(),
            busy: None,
            confirm: false,
            sending: false,
            err: String::new(),
            topup: false,
        }
    }

    /// The pages as the server takes them: `all`, `p003`, `p003..p007`; from and to in the chapter's order, whichever
    /// way they were chosen. A page the chapter no longer has falls back to its end.
    /// The one page it works on: the one chosen if the chapter has it, else its first. Never a range nor the whole
    /// chapter (the owner's rule: the AI works a page at a time).
    pub fn pages(&self, chapter: &[String]) -> String {
        chapter.iter().find(|x| **x == self.from).or_else(|| chapter.first()).cloned().unwrap_or_default()
    }

    /// The cap to send: what's typed if it reads as an amount above zero, else the default.
    pub fn cap_usd(&self) -> Result<Option<f64>, String> {
        let t = self.cap.trim().trim_start_matches("US$").trim().replace(',', ".");
        if t.is_empty() {
            return Ok(None);
        }
        match t.parse::<f64>() {
            Ok(x) if x > 0.0 && x.is_finite() => Ok(Some(x)),
            _ => Err("El tope es un monto en dólares, mayor que cero".into()),
        }
    }

    /// The estimate is of what's chosen now.
    pub fn priced_now(&self, chapter: &[String]) -> bool {
        self.priced == (self.pages(chapter), self.modo.clone(), self.parte.clone())
    }

    pub fn body(&self, chapter: &[String], takeover: bool, parte: &str) -> Result<Value, String> {
        let mut b = json!({"p": self.work, "ch": self.chapter, "pages": self.pages(chapter), "parte": parte, "modo": self.modo, "takeover": takeover});
        if let Some(c) = self.cap_usd()? {
            b["cap"] = json!(c);
        }
        if !self.note.trim().is_empty() {
            b["note"] = json!(self.note.trim());
        }
        Ok(b)
    }

    /// What the cap field shows when nothing is typed.
    pub fn cap_hint(&self) -> String {
        self.estimate.as_ref().map_or_else(String::new, |e| format!("{:.2}", e.cap))
    }

    /// What was typed in the conversation between runs, read for the window: pages it names (`p003`, `p003 a p007`,
    /// `p003..p007`) and Máxima calidad; the words go with it as its first message.
    pub fn prefill(&mut self, text: &str, chapter: &[String]) {
        let t = text.to_lowercase();
        let named: Vec<String> = t.split(|c: char| !c.is_alphanumeric()).filter(|w| chapter.iter().any(|p| p == w)).map(str::to_string).collect();
        match named.as_slice() {
            [] => {}
            [one] => {
                self.from = one.clone();
                self.to = one.clone();
            }
            [a, .., b] => {
                self.from = a.clone();
                self.to = b.clone();
            }
        }
        if t.contains("máxima calidad") || t.contains("maxima calidad") || t.contains("en calidad") {
            self.modo = "calidad".into();
        }
        self.note = text.trim().to_string();
    }
}

/// The cap Revisar el capítulo starts with: twice its estimate, in cents (the server's own default).
pub fn review_cap(estimate: f64) -> f64 {
    ((estimate * 2.0) * 100.0).ceil() / 100.0
}

/// The estimate's line: `Unos US$0.09 del saldo de Capikoma de Mi Scan por 3 páginas`.
pub fn price_line(e: &Estimate, scan: &str) -> String {
    let pages = if e.pages == 1 { "1 página".to_string() } else { format!("{} páginas", e.pages) };
    format!("Unos US${:.2} {} por {pages}. Se cobra cada llamada al volver, y se detiene solo al llegar al tope.", e.charge, crate::billing::from_balance(scan))
}

// ---- the conversation

/// A question of Capibot's in its conversation: its options, the cautious one, until when, and its answer.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct Ask {
    #[serde(default)]
    pub id: u64,
    #[serde(default)]
    pub options: Vec<String>,
    #[serde(default)]
    pub cautious: usize,
    #[serde(default)]
    pub until: u64,
    #[serde(default)]
    pub choice: Option<usize>,
    #[serde(default)]
    pub by: String,
}

/// One message of a run's conversation, as the server keeps it.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct Said {
    #[serde(default)]
    pub id: u64,
    #[serde(default)]
    pub at: u64,
    /// capibot | person | ask | note
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub who: String,
    #[serde(default, rename = "imageUrl")]
    pub image: Option<String>,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub page: String,
    #[serde(default)]
    pub ask: Option<Ask>,
    /// «Lo recordaré…»: the memory note it kept, for Ver and Deshacer.
    #[serde(default)]
    pub memory: Option<u64>,
}

impl Said {
    /// Capibot's own (its words, its questions, its notes): its face beside it.
    pub fn capibots(&self) -> bool {
        self.kind != "person"
    }
}

/// Capibot's conversation panel: on a work, the run it shows (the live one, else the last), its messages, what's being
/// written and why it didn't go.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Chat {
    pub open: bool,
    pub work: String,
    pub run: Option<Run>,
    pub said: Vec<Said>,
    /// The conversation was asked for this work (and answered).
    pub asked: bool,
    pub loaded: bool,
    pub draft: String,
    pub sending: bool,
    /// Why the last message didn't go (in its own room under the composer).
    pub err: String,
    /// Memoria de Capibot open in the panel, its notes as read, the one being edited and its words.
    pub memory_open: bool,
    pub memory: Option<Memory>,
    pub editing: Option<(u64, String)>,
    pub memory_err: String,
    /// The notes undone from the conversation (Deshacer under «Lo recordaré…»).
    pub undone: Vec<u64>,
}

/// A note of Capibot's memory of a scan (src/capibot/memory.rs).
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct Note {
    #[serde(default)]
    pub id: u64,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub work: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub by: String,
    #[serde(default)]
    pub at: u64,
}

/// Capibot's memory of the work's scan.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct Memory {
    #[serde(default)]
    pub scan_name: String,
    #[serde(default)]
    pub notes: Vec<Note>,
}

impl Chat {
    /// A message new or changed (an answer to its question): in its place, the order kept.
    pub fn put(&mut self, m: Said) {
        match self.said.iter_mut().find(|x| x.id == m.id) {
            Some(x) => *x = m,
            None => {
                let i = self.said.iter().position(|x| x.id > m.id).unwrap_or(self.said.len());
                self.said.insert(i, m);
            }
        }
    }

    pub fn live(&self) -> bool {
        self.run.as_ref().is_some_and(Run::live)
    }
}

/// Whether a message may go: something written, and not too long (the server's limit).
pub fn say_ok(t: &str) -> Result<(), &'static str> {
    let t = t.trim();
    if t.is_empty() {
        return Err("Escribe algo para Capibot");
    }
    if t.chars().count() > 1000 {
        return Err("Hasta 1000 letras por mensaje");
    }
    Ok(())
}

// ---- on the app's state

use crate::state::{Cmd, Dialog, State};

impl State {
    /// The scan's Capibot for the work on screen, read once (then the events stream keeps it).
    pub fn capibot_due(&mut self) -> Vec<Cmd> {
        let now = crate::library::now_ms();
        let Some(work) = self.nav.work.clone() else {
            // (no work open: the scan's live run, so its face is in the top bar from sign-in; asked again now and then)
            let fresh = self.capibot.as_ref().is_some_and(|s| s.work.is_empty() && now.saturating_sub(s.at) < HOME_GAP_MS);
            if !self.signed_in() || fresh || now.saturating_sub(self.capibot_asked) < HOME_GAP_MS {
                return vec![];
            }
            self.capibot_asked = now;
            return vec![Cmd::CapibotRead { work: String::new(), chapter: String::new(), pages: String::new(), modo: String::new(), parte: String::new() }];
        };
        let read = self.capibot.as_ref().is_some_and(|s| s.work == work);
        if read || now.saturating_sub(self.capibot_asked) < ASK_GAP_MS {
            return vec![];
        }
        self.capibot_asked = now;
        vec![Cmd::CapibotRead { work, chapter: String::new(), pages: String::new(), modo: String::new(), parte: String::new() }]
    }

    /// The events stream came back after a while down: what Capibot did meanwhile is read once more, its conversation too.
    pub fn capibot_stale(&mut self) {
        if let Some(s) = &mut self.capibot {
            s.work.clear();
        }
        self.capibot_asked = 0;
        self.capibot_chat.asked = false;
    }

    /// Seguir con las que faltan, after a restart cut it: the window with the pages it didn't get to, its part and mode.
    pub fn capibot_resume(&mut self, r: &Run) -> Vec<Cmd> {
        let left: Vec<String> = r.left.split(',').filter(|p| !p.is_empty()).map(str::to_string).collect();
        let mut cmds = self.open_capibot(&r.project, &r.chapter, None);
        if let Some(Dialog::Capibot(d)) = &mut self.dialog {
            d.from = left.first().cloned().unwrap_or_default();
            d.to = left.last().cloned().unwrap_or_default();
            if !r.parte.is_empty() && r.parte != "revision" {
                d.parte = r.parte.clone();
            }
            if !r.modo.is_empty() {
                d.modo = r.modo.clone();
            }
            d.priced = Default::default();
        }
        cmds.extend(self.capibot_price());
        cmds
    }

    /// Usar Capibot: the window, on the chapter (and page) open.
    pub fn open_capibot(&mut self, work: &str, chapter: &str, page: Option<&str>) -> Vec<Cmd> {
        let mut s = Sheet::new(work, chapter, page);
        s.busy = self.capibot.as_ref().filter(|c| c.work == work).and_then(|c| c.live().cloned());
        self.dialog = Some(Dialog::Capibot(Box::new(s)));
        self.capibot_price()
    }

    /// The chapter's own pages, for the window's range.
    pub fn capibot_pages(&self) -> Vec<String> {
        self.chapter_pages().into_iter().map(|p| p.page).collect()
    }

    /// The estimate and what it would do, for what's chosen now, when it changed.
    pub fn capibot_price(&mut self) -> Vec<Cmd> {
        let pages = self.capibot_pages();
        let Some(Dialog::Capibot(d)) = &mut self.dialog else { return vec![] };
        if d.priced_now(&pages) {
            return vec![];
        }
        d.priced = (d.pages(&pages), d.modo.clone(), d.parte.clone());
        vec![Cmd::CapibotRead { work: d.work.clone(), chapter: d.chapter.clone(), pages: d.priced.0.clone(), modo: d.modo.clone(), parte: d.parte.clone() }]
    }

    pub(crate) fn capibot_read(&mut self, work: &str, r: crate::api::Res<Value>) -> Vec<Cmd> {
        let Ok(v) = r else { return vec![] };
        // (the scan's, asked with no work open: a work opened meanwhile has its own)
        if work.is_empty() && self.nav.work.is_some() {
            return vec![];
        }
        let status = Status::read(work, &v, crate::library::now_ms());
        let pages = self.capibot_pages();
        if let Some(Dialog::Capibot(d)) = &mut self.dialog
            && d.work == work
        {
            // (only the answer for what's chosen now: an older one for other pages is let go)
            if v.get("estimate").is_some() && d.priced_now(&pages) {
                d.estimate = serde_json::from_value::<Estimate>(v["estimate"].clone()).ok();
                d.plan = serde_json::from_value::<Plan>(v["plan"].clone()).ok();
            }
            // (busy in the scan: kept current while the window is open; a takeover confirmed stays)
            d.busy = status.live().cloned();
            if d.busy.is_none() {
                d.confirm = false;
            }
        }
        if v.get("estimate").is_some() {
            // (the window's question: the scan's Capibot came with it, but the status is the events stream's)
            if self.capibot.as_ref().is_some_and(|s| s.work == work) {
                return vec![];
            }
        }
        self.restart_told(work, status.run.as_ref());
        self.capibot = Some(status);
        vec![]
    }

    /// A run seen working that a restart cut: said once, wherever the person is.
    fn restart_told(&mut self, work: &str, now: Option<&Run>) {
        let was = self.capibot.as_ref().and_then(|s| s.run.as_ref()).filter(|r| r.live() && r.project == work).map(|r| r.id);
        if let Some(r) = now.filter(|r| r.end == "restart" && was == Some(r.id)) {
            let more = if r.left.is_empty() { String::new() } else { " Puedes seguir con las que faltan en la pestaña Agente.".to_string() };
            self.toast(format!("{} {}{more}", r.line(), r.said.trim_start_matches("Se detuvo porque el servidor se reinició.").trim()), true);
        }
    }

    /// A Capibot event: the run as it is now (its spending, its page, its end) and a message of its conversation.
    pub(crate) fn capibot_event(&mut self, e: &crate::api::Event) -> Vec<Cmd> {
        let crate::api::Event::Capibot(project, run, said) = e else { return vec![] };
        let Ok(run) = serde_json::from_value::<Run>(run.clone()) else { return vec![] };
        let mut cmds = vec![];
        // (the status of the work on screen: its scan's Capibot, whichever of its works it's on)
        let mine = self.capibot.as_ref().is_some_and(|s| s.run.as_ref().is_some_and(|r| r.id == run.id) || s.work == *project);
        if mine {
            let work = self.capibot.as_ref().map(|s| s.work.clone()).unwrap_or_default();
            let moved = self.capibot.as_ref().and_then(|s| s.run.as_ref()).is_none_or(|r| r.page != run.page);
            self.restart_told(&work, Some(&run));
            self.capibot = Some(Status { work, run: Some(run.clone()), at: crate::library::now_ms() });
            // (Seguir on Capibot: its page, as its run says it, takes the view there)
            let followed = self.watch.follow.on && self.watch.follow.agent.as_deref() == Some(run.token.as_str()) && !run.token.is_empty();
            if followed && moved && !run.page.is_empty() && run.live() {
                cmds.extend(self.follow_to(&format!("{}/{}/{}", run.project, run.chapter, run.page)));
            }
        }
        let c = &mut self.capibot_chat;
        if c.work == *project || c.run.as_ref().is_some_and(|r| r.id == run.id) {
            let same = c.run.as_ref().is_some_and(|r| r.id == run.id);
            let newer = c.run.as_ref().is_none_or(|r| run.id > r.id);
            if same {
                c.run = Some(run.clone());
                if let Some(m) = said.as_ref().and_then(|m| serde_json::from_value::<Said>(m.clone()).ok()) {
                    c.put(m);
                }
            } else if newer && c.work == *project {
                // (a new run on this work: its conversation from the start)
                c.run = Some(run.clone());
                c.said = said.as_ref().and_then(|m| serde_json::from_value::<Said>(m.clone()).ok()).into_iter().collect();
                c.err.clear();
                if c.open {
                    cmds.push(Cmd::CapibotChat { work: project.clone(), run: run.id });
                }
            }
        }
        cmds
    }

    /// The conversation panel, open or closed; open, on the work on screen, its run's conversation asked once.
    pub fn capibot_chat_toggle(&mut self, open: bool) -> Vec<Cmd> {
        self.capibot_chat.open = open;
        if open { self.capibot_chat_due() } else { vec![] }
    }

    /// The panel open on a work it hasn't read: its last run's conversation.
    pub fn capibot_chat_due(&mut self) -> Vec<Cmd> {
        let Some(work) = self.nav.work.clone() else { return vec![] };
        let c = &mut self.capibot_chat;
        if !c.open {
            return vec![];
        }
        if c.work != work {
            *c = Chat { open: true, work: work.clone(), draft: std::mem::take(&mut c.draft), ..Chat::default() };
        }
        if c.asked {
            return vec![];
        }
        c.asked = true;
        vec![Cmd::CapibotChat { work, run: 0 }]
    }

    pub(crate) fn capibot_chat_read(&mut self, work: &str, r: crate::api::Res<Value>) -> Vec<Cmd> {
        let c = &mut self.capibot_chat;
        if c.work != work {
            return vec![];
        }
        match r {
            Ok(v) => {
                let run: Option<Run> = v.get("run").filter(|r| !r.is_null()).and_then(|r| serde_json::from_value(r.clone()).ok());
                // (an event of a newer run came first: it stays)
                if c.run.as_ref().is_some_and(|x| run.as_ref().is_none_or(|r| r.id < x.id)) {
                    return vec![];
                }
                let said: Vec<Said> = serde_json::from_value(v["said"].clone()).unwrap_or_default();
                let keep = std::mem::take(&mut c.said);
                c.run = run;
                c.said = said;
                // (what arrived over the stream meanwhile)
                for m in keep {
                    if !c.said.iter().any(|x| x.id == m.id) {
                        c.put(m);
                    }
                }
                c.loaded = true;
            }
            Err(e) => {
                c.asked = false;
                c.err = e.said();
            }
        }
        vec![]
    }

    /// Memoria de Capibot, open or closed in the panel (read each time it opens).
    pub fn capibot_memory_toggle(&mut self, open: bool) -> Vec<Cmd> {
        let c = &mut self.capibot_chat;
        c.memory_open = open;
        c.editing = None;
        c.memory_err.clear();
        match self.nav.work.clone() {
            Some(work) if open => vec![Cmd::CapibotMemory { work }],
            _ => vec![],
        }
    }

    pub(crate) fn capibot_memory_read(&mut self, work: &str, r: crate::api::Res<Value>) -> Vec<Cmd> {
        if self.nav.work.as_deref() != Some(work) {
            return vec![];
        }
        let c = &mut self.capibot_chat;
        match r {
            Ok(v) => c.memory = serde_json::from_value(v).ok(),
            Err(e) => c.memory_err = e.said(),
        }
        vec![]
    }

    /// Guardar on a note being edited.
    pub fn capibot_memory_save(&mut self) -> Vec<Cmd> {
        let Some(work) = self.nav.work.clone() else { return vec![] };
        let Some((id, text)) = self.capibot_chat.editing.clone() else { return vec![] };
        if text.trim().is_empty() {
            self.capibot_chat.memory_err = "Escribe la nota, o bórrala".into();
            return vec![];
        }
        vec![Cmd::CapibotMemorySave { work, id, text: text.trim().to_string() }]
    }

    /// Deshacer under «Lo recordaré…»: that note forgotten, said where it was.
    pub fn capibot_memory_undo(&mut self, id: u64) -> Vec<Cmd> {
        if !self.capibot_chat.undone.contains(&id) {
            self.capibot_chat.undone.push(id);
        }
        self.capibot_memory_delete(id)
    }

    /// Borrar: the note forgotten.
    pub fn capibot_memory_delete(&mut self, id: u64) -> Vec<Cmd> {
        let Some(work) = self.nav.work.clone() else { return vec![] };
        if let Some(m) = &mut self.capibot_chat.memory {
            m.notes.retain(|n| n.id != id);
        }
        vec![Cmd::CapibotMemoryDelete { work, id }]
    }

    pub(crate) fn capibot_memory_saved(&mut self, work: &str, r: crate::api::Res<Value>) -> Vec<Cmd> {
        let c = &mut self.capibot_chat;
        match r {
            Ok(_) => {
                c.editing = None;
                c.memory_err.clear();
            }
            Err(e) => c.memory_err = e.said(),
        }
        vec![Cmd::CapibotMemory { work: work.to_string() }]
    }

    /// Enviar: to the working run; with no run going, the window that starts one, with what was written in it.
    pub fn capibot_send(&mut self) -> Vec<Cmd> {
        let c = &mut self.capibot_chat;
        if c.sending {
            return vec![];
        }
        if let Err(e) = say_ok(&c.draft) {
            c.err = e.into();
            return vec![];
        }
        c.err.clear();
        match c.run.clone().filter(Run::live) {
            Some(r) => {
                c.sending = true;
                vec![Cmd::CapibotSay { run: r.id, text: c.draft.trim().to_string() }]
            }
            None => self.capibot_from_chat(),
        }
    }

    /// Between runs: Usar Capibot, prefilled from what was written (pages, mode, and the words as its first message).
    fn capibot_from_chat(&mut self) -> Vec<Cmd> {
        let Some(work) = self.nav.work.clone() else { return vec![] };
        let Some(chapter) = self.nav.chapter.clone().or_else(|| self.capibot_chat.run.as_ref().map(|r| r.chapter.clone())) else {
            self.capibot_chat.err = "Abre un capítulo para empezar a Capibot".into();
            return vec![];
        };
        let text = self.capibot_chat.draft.clone();
        let pages = self.capibot_pages();
        let mut cmds = self.open_capibot(&work, &chapter, None);
        if let Some(Dialog::Capibot(d)) = &mut self.dialog {
            d.prefill(&text, &pages);
        }
        cmds.extend(self.capibot_price());
        cmds
    }

    pub(crate) fn capibot_said(&mut self, r: crate::api::Res<Value>) -> Vec<Cmd> {
        let c = &mut self.capibot_chat;
        c.sending = false;
        match r {
            Ok(v) => {
                if let Ok(m) = serde_json::from_value::<Said>(v["said"].clone()) {
                    c.put(m);
                }
                c.draft.clear();
                vec![]
            }
            // (it ended meanwhile: the words start a new run)
            Err(e) if e.status == 409 => {
                if let Some(r) = &mut c.run {
                    r.state = "ended".into();
                }
                self.capibot_from_chat()
            }
            Err(e) => {
                c.err = e.said();
                vec![]
            }
        }
    }

    /// Empezar, Revisar el capítulo (`parte` revision), or Detener eso y usarlo aquí (`takeover`, after its confirmation).
    pub fn capibot_start(&mut self, takeover: bool, review: bool) -> Vec<Cmd> {
        let pages = self.capibot_pages();
        let here = self.here();
        let Some(Dialog::Capibot(d)) = &mut self.dialog else { return vec![] };
        if d.sending {
            return vec![];
        }
        let parte = if review { "revision".to_string() } else { d.parte.clone() };
        match d.body(&pages, takeover, &parte) {
            Ok(mut b) => {
                // (where the person is: its first words start there)
                if let Some(h) = here.filter(|h| h.work == d.work && h.chapter == d.chapter)
                    && let Some(pg) = h.page
                {
                    b["at"] = json!(pg);
                    b["step"] = json!(crate::wording::step_es(&h.step));
                }
                d.sending = true;
                d.err.clear();
                d.topup = false;
                vec![Cmd::CapibotStart(b)]
            }
            Err(e) => {
                d.err = e;
                vec![]
            }
        }
    }

    pub(crate) fn capibot_started(&mut self, r: crate::api::Res<Value>) -> Vec<Cmd> {
        let Some(Dialog::Capibot(d)) = &mut self.dialog else { return vec![] };
        d.sending = false;
        match r {
            Ok(v) if v.get("busy").is_some_and(|b| !b.is_null()) => {
                // (someone started it in the scan meanwhile: what it's on, and the takeover)
                d.busy = serde_json::from_value(v["busy"].clone()).ok();
                d.confirm = false;
                vec![]
            }
            Ok(v) => {
                let run: Option<Run> = serde_json::from_value(v["run"].clone()).ok();
                let work = d.work.clone();
                self.dialog = None;
                let mut cmds = vec![];
                if let Some(run) = run {
                    if run.state == "queued" {
                        self.toast(run.line(), false);
                    }
                    self.capibot = Some(Status { work: work.clone(), run: Some(run.clone()), at: crate::library::now_ms() });
                    // (its conversation opens on the new run: what it does, it says there)
                    let c = &mut self.capibot_chat;
                    *c = Chat { open: true, work: work.clone(), run: Some(run.clone()), asked: true, ..Chat::default() };
                    cmds.push(Cmd::CapibotChat { work, run: run.id });
                }
                cmds
            }
            Err(e) => {
                d.topup = e.status == 402;
                d.err = e.said();
                vec![]
            }
        }
    }

    pub fn capibot_stop(&mut self, run: u64) -> Vec<Cmd> {
        vec![Cmd::CapibotStop(run)]
    }

    pub fn agent_answer(&mut self, id: u64, choice: usize) -> Vec<Cmd> {
        // (said at once on the card and in the conversation: the server's event confirms it)
        for a in &mut self.watch.agents {
            if let Some(q) = a.asks.iter_mut().find(|q| q.id == id) {
                q.state = "answered".into();
                q.choice = Some(choice);
            }
        }
        let me = self.me.as_ref().and_then(|m| m.user.as_ref()).map_or_else(|| "Tú".to_string(), |u| u.username.clone());
        for m in &mut self.capibot_chat.said {
            if let Some(a) = m.ask.as_mut().filter(|a| a.id == id && a.choice.is_none()) {
                a.choice = Some(choice);
                a.by = me.clone();
            }
        }
        vec![Cmd::AgentAnswer { id, choice }]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(state: &str, end: &str) -> Run {
        Run { title: "Steel Ball Run".into(), chapter: "c012".into(), by: "Ana".into(), state: state.into(), end: end.into(), cap: 0.4, charged: 0.12, scan_name: "Mi Scan".into(), place: 2, ..Run::default() }
    }

    fn pages(n: usize) -> Vec<String> {
        (1..=n).map(|i| format!("p{i:03}")).collect()
    }

    #[test]
    fn its_line_says_what_its_on_for_whom_and_how_it_ended() {
        assert_eq!(run("running", "").line(), "Capibot está trabajando en Steel Ball Run, c012 (lo pidió Ana)");
        assert!(run("queued", "").line().contains("Va segundo en la fila"));
        assert!(run("ended", "cap").line().contains("llegó al tope de gasto de US$0.40"));
        assert!(run("ended", "balance").line().contains("saldo de Capikoma de Mi Scan llegó a cero"));
        assert_eq!(run("ended", "done").line(), "Capibot terminó Steel Ball Run, c012.");
        assert_eq!(run("running", "").spent_es(), "Lleva US$0.12 de un tope de US$0.40");
        let none = Run { charged: -0.0, cap: 0.5, ..Default::default() };
        assert_eq!(none.spent_short(), "US$0.00 de US$0.50", "never «US$-0.00»");
        assert_eq!(run("running", "").spent_short(), "US$0.12 de US$0.40");
        assert_eq!(Run { page: "p004".into(), ..run("running", "") }.now_es(), "Trabajando en p004");
        assert!(run("running", "").live() && !run("ended", "done").live() && !Run::default().live());
        for r in [run("running", ""), run("queued", ""), run("ended", "cap"), run("ended", "stopped")] {
            assert!(!r.line().contains('—') && !r.line().contains(" - "), "no dashes: {}", r.line());
        }
    }

    #[test]
    fn one_page_only_the_chapters_own_and_nothing_else_can_be_sent() {
        let ch = pages(20);
        let mut s = Sheet::new("sbr", "c012", Some("p003"));
        assert_eq!(s.pages(&ch), "p003", "the page open");
        s.to = "p007".into();
        assert_eq!(s.pages(&ch), "p003", "never a range");
        s.from.clear();
        assert_eq!(s.pages(&ch), "p001", "nothing chosen: the first, never the whole chapter");
        // (whatever was in the field, only one of the chapter's pages goes)
        s.from = "p001fgdfgdfg".into();
        assert_eq!(s.pages(&ch), "p001");
        s.from = "p005".into();
        assert_eq!(s.body(&ch, false, "todo").unwrap(), json!({"p": "sbr", "ch": "c012", "pages": "p005", "parte": "todo", "modo": "rapido", "takeover": false}), "no cap typed: the server's default, twice the estimate");
        s.cap = "US$ 0,50".into();
        s.modo = "calidad".into();
        let b = s.body(&ch, true, "revision").unwrap();
        assert_eq!((b["cap"].as_f64(), b["takeover"].as_bool(), b["modo"].as_str(), b["parte"].as_str()), (Some(0.5), Some(true), Some("calidad"), Some("revision")));
        s.cap = "-1".into();
        assert!(s.body(&ch, false, "todo").is_err());
        s.cap = "mucho".into();
        assert!(s.cap_usd().is_err());
        assert!(!s.priced_now(&ch));
        s.priced = (s.pages(&ch), s.modo.clone(), s.parte.clone());
        assert!(s.priced_now(&ch));
        let e = Estimate { pages: 3, charge: 0.092, cap: 0.19, review: 0.02 };
        s.estimate = Some(e.clone());
        assert_eq!(s.cap_hint(), "0.19");
        assert_eq!(price_line(&e, "Mi Scan"), "Unos US$0.09 del saldo de Capikoma de Mi Scan por 3 páginas. Se cobra cada llamada al volver, y se detiene solo al llegar al tope.");
    }

    #[test]
    fn nothing_to_do_is_the_plans_word() {
        assert!(Plan { todo: 0, total: 20, said: "Las 20 páginas ya están terminadas.".into() }.nothing());
        assert!(!Plan { todo: 3, total: 20, said: String::new() }.nothing());
        assert!(!Plan::default().nothing(), "not measured yet");
    }

    #[test]
    fn what_was_written_between_runs_prefills_the_window() {
        let ch = pages(12);
        let mut s = Sheet::new("sbr", "c012", None);
        s.prefill("Haz p003 a p007 en Máxima calidad, sin Relleno generativo", &ch);
        assert_eq!((s.from.as_str(), s.to.as_str(), s.modo.as_str()), ("p003", "p007", "calidad"));
        assert_eq!(s.note, "Haz p003 a p007 en Máxima calidad, sin Relleno generativo");
        assert_eq!(s.body(&ch, false, "todo").unwrap()["note"], "Haz p003 a p007 en Máxima calidad, sin Relleno generativo");
        let mut t = Sheet::new("sbr", "c012", None);
        t.prefill("revisa la p099 y la p010", &ch);
        assert_eq!((t.from.as_str(), t.to.as_str()), ("p010", "p010"), "a page the chapter doesn't have isn't taken");
    }

    #[test]
    fn its_face_from_sign_in() {
        let mut st = State::default();
        assert!(st.capibot_due().is_empty(), "signed out: nothing asked");
        st.update(crate::state::Msg::Me(Ok(serde_json::from_value(json!({"admin": true})).unwrap())));
        assert!(matches!(st.capibot_due().as_slice(), [Cmd::CapibotRead { work, .. }] if work.is_empty()), "no work open: the scan's");
        assert!(st.capibot_due().is_empty(), "once");
        st.capibot_read("", Ok(json!({"run": {"id": 7, "project": "sbr", "title": "SBR", "chapter": "c1", "by": "Ana", "state": "running"}})));
        assert_eq!(st.capibot.as_ref().and_then(|s| s.live()).map(|r| r.id), Some(7), "its face shows on the first screen");
        st.capibot_asked = 0;
        assert!(st.capibot_due().is_empty(), "read a moment ago");
        // (a work opened: its own read, and the scan's late answer let go)
        st.nav.work = Some("sbr".into());
        assert!(matches!(st.capibot_due().as_slice(), [Cmd::CapibotRead { work, .. }] if work == "sbr"));
        st.capibot_read("", Ok(json!({"run": null})));
        assert_eq!(st.capibot.as_ref().and_then(|s| s.live()).map(|r| r.id), Some(7));
    }

    #[test]
    fn a_run_a_restart_cut_is_told_once_and_goes_on_from_what_is_left() {
        let mut st = State::default();
        st.nav.work = Some("sbr".into());
        let live = json!({"run": {"id": 7, "project": "sbr", "title": "SBR", "chapter": "c1", "by": "Ana", "state": "running", "parte": "tipeo", "modo": "calidad"}});
        st.capibot_read("sbr", Ok(live));
        assert!(st.capibot_due().is_empty(), "read once a work: never asked again by itself");
        let cut = json!({"id": 7, "project": "sbr", "title": "SBR", "chapter": "c1", "by": "Ana", "state": "ended", "end": "restart", "parte": "tipeo", "modo": "calidad",
            "said": "Se detuvo porque el servidor se reinició. Hizo p001. Faltan p002, p003.", "left": "p002,p003"});
        // (the stream came back: read once more, and the answer says the restart)
        st.capibot_stale();
        assert_eq!(st.capibot_due().len(), 1);
        st.capibot_read("sbr", Ok(json!({"run": cut.clone()})));
        let said: Vec<&str> = st.toasts.iter().map(|t| t.text.as_str()).collect();
        assert_eq!(said, ["Capibot se detuvo en SBR, c1 porque el servidor se reinició. Hizo p001. Faltan p002, p003. Puedes seguir con las que faltan en la pestaña Agente."]);
        st.capibot_event(&crate::api::Event::Capibot("sbr".into(), cut, None));
        assert_eq!(st.toasts.len(), 1, "told once");
        let r = st.capibot.as_ref().and_then(|s| s.run.clone()).unwrap();
        st.capibot_resume(&r);
        let Some(Dialog::Capibot(d)) = &st.dialog else { panic!("Usar Capibot") };
        assert_eq!((d.from.as_str(), d.to.as_str(), d.parte.as_str(), d.modo.as_str()), ("p002", "p003", "tipeo", "calidad"));
    }

    #[test]
    fn the_events_stream_keeps_its_spending_and_its_conversation() {
        let mut st = State::default();
        st.nav.work = Some("sbr".into());
        st.capibot_read("sbr", Ok(json!({"run": {"id": 7, "project": "sbr", "chapter": "c1", "state": "running", "cap": 0.3, "charged": 0.0}})));
        st.capibot_chat_toggle(true);
        st.capibot_chat_read("sbr", Ok(json!({"run": {"id": 7, "project": "sbr", "state": "running", "cap": 0.3}, "said": [{"id": 1, "kind": "note", "who": "Capibot", "text": "Ana pidió…"}]})));
        let ev = |charged: f64, said: Option<Value>| crate::api::Event::Capibot("sbr".into(), json!({"id": 7, "project": "sbr", "chapter": "c1", "state": "running", "cap": 0.3, "charged": charged, "page": "p004"}), said);
        st.capibot_event(&ev(0.08, Some(json!({"id": 2, "kind": "capibot", "who": "Capibot", "text": "Empiezo por p004", "page": "p004"}))));
        assert_eq!(st.capibot.as_ref().and_then(|s| s.run.as_ref()).map(|r| r.spent_short()), Some("US$0.08 de US$0.30".to_string()), "spending as each charged call lands");
        assert_eq!(st.capibot_chat.run.as_ref().map(|r| r.charged), Some(0.08));
        assert_eq!(st.capibot_chat.said.iter().map(|m| m.id).collect::<Vec<_>>(), [1, 2]);
        // (its question, then answered by someone: changed in place)
        st.capibot_event(&ev(0.09, Some(json!({"id": 3, "kind": "ask", "who": "Capibot", "text": "¿Qué hago?", "ask": {"id": 50, "options": ["Esperar", "Relleno"], "cautious": 0}}))));
        st.capibot_event(&ev(0.09, Some(json!({"id": 3, "kind": "ask", "who": "Capibot", "text": "¿Qué hago?", "ask": {"id": 50, "options": ["Esperar", "Relleno"], "cautious": 0, "choice": 0, "by": "Beto"}}))));
        assert_eq!(st.capibot_chat.said.len(), 3);
        assert_eq!(st.capibot_chat.said[2].ask.as_ref().map(|a| (a.choice, a.by.as_str())), Some((Some(0), "Beto")));
        // (writing: to the live run; empty or too long never goes)
        st.capibot_chat.draft = "  ".into();
        assert!(st.capibot_send().is_empty() && st.capibot_chat.err == "Escribe algo para Capibot");
        st.capibot_chat.draft = "salta p012".into();
        assert!(matches!(st.capibot_send().as_slice(), [Cmd::CapibotSay { run: 7, text }] if text == "salta p012"));
        assert!(st.capibot_send().is_empty(), "once while it goes");
        st.capibot_said(Err(crate::api::ApiError { status: 429, error: "Más despacio: van 5 mensajes en 30 segundos.".into(), left: 0 }));
        assert!(st.capibot_chat.err.contains("Más despacio") && st.capibot_chat.draft == "salta p012", "said why, the words kept");
    }

    #[test]
    fn never_a_silent_wait_and_what_it_remembers_can_be_undone() {
        use crate::ui::capibot::busy_words;
        let run = |state: &str, busy: &str| Run { state: state.into(), busy: busy.into(), ..Default::default() };
        assert_eq!(busy_words(&run("running", ""), false).as_deref(), Some("Preparando"), "let in, before its first words");
        assert_eq!(busy_words(&run("running", "Capibot está pensando"), false).as_deref(), Some("Capibot está pensando"));
        assert_eq!(busy_words(&run("running", "Leyendo p003"), false).as_deref(), Some("Leyendo p003"));
        assert_eq!(busy_words(&run("running", "Leyendo p003"), true), None, "its open question says what it waits for");
        assert_eq!(busy_words(&run("queued", ""), false), None, "the head says it waits its turn");
        assert_eq!(busy_words(&run("ended", "Leyendo p003"), false), None);
        let r: Run = serde_json::from_value(json!({"id": 7, "state": "running", "busy": "Leyendo p003"})).unwrap();
        assert_eq!(r.busy, "Leyendo p003");
        // («Lo recordaré…» carries its note: Deshacer forgets it and says so where it was)
        let m: Said = serde_json::from_value(json!({"id": 4, "kind": "capibot", "text": "Lo recordaré para Luna: ¡JA!", "memory": 31})).unwrap();
        assert_eq!(m.memory, Some(31));
        let mut st = State::default();
        st.nav.work = Some("sbr".into());
        assert!(matches!(st.capibot_memory_undo(31).as_slice(), [Cmd::CapibotMemoryDelete { id: 31, .. }]));
        assert_eq!(st.capibot_chat.undone, [31]);
        assert!(matches!(st.capibot_memory_toggle(true).as_slice(), [Cmd::CapibotMemory { .. }]), "Ver opens its memory");
    }

    #[test]
    fn it_starts_where_the_person_is() {
        let mut st = State { screen: crate::state::Screen::Page, ..Default::default() };
        st.nav.work = Some("sbr".into());
        st.nav.chapter = Some("c1".into());
        st.dialog = Some(Dialog::Capibot(Box::new(Sheet::new("sbr", "c1", Some("p003")))));
        let page = |p: &str| crate::api::PageStatus { page: p.into(), raw: true, mask: false, clean: crate::api::Stage::Missing, up: crate::api::Stage::Missing, langs: vec![], stamp: 1, scaled: None };
        st.nav.pages = crate::state::Load::Ready(crate::api::Chapter { pages: vec![page("p001"), page("p002"), page("p003")], ..Default::default() });
        st.nav.page = Some(2);
        st.pg.step = "texts".into();
        let cmds = st.capibot_start(false, false);
        let Some(Cmd::CapibotStart(b)) = cmds.first() else { panic!("{cmds:?}") };
        assert_eq!((b["at"].as_str(), b["step"].as_str()), (Some("p003"), Some("Textos")));
    }

    #[test]
    fn between_runs_what_is_written_opens_the_window_never_a_run() {
        let mut st = State::default();
        st.nav.work = Some("sbr".into());
        st.nav.chapter = Some("c1".into());
        st.capibot_chat_toggle(true);
        st.capibot_chat_read("sbr", Ok(json!({"run": {"id": 7, "project": "sbr", "chapter": "c1", "state": "ended", "end": "done"}, "said": []})));
        st.capibot_chat.draft = "sigue en calidad".into();
        let cmds = st.capibot_send();
        assert!(!cmds.iter().any(|c| matches!(c, Cmd::CapibotSay { .. } | Cmd::CapibotStart(_))), "no run starts from the panel");
        let Some(Dialog::Capibot(d)) = &st.dialog else { panic!("Usar Capibot") };
        assert_eq!((d.modo.as_str(), d.note.as_str()), ("calidad", "sigue en calidad"));
    }

    #[test]
    fn the_status_reads_the_servers_answer() {
        let v = json!({"run": {"id": 7, "title": "SBR", "chapter": "c1", "by": "Ana", "state": "running", "doing": "Escribe el guion del capítulo", "cap": 0.2}, "max": 6});
        let s = Status::read("sbr", &v, 10);
        assert_eq!(s.live().map(|r| (r.id, r.doing.as_str())), Some((7, "Escribe el guion del capítulo")));
        assert!(Status::read("sbr", &json!({"run": null}), 10).live().is_none());
    }
}
