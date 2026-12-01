//! «Subir a Capibara» (the server's src/publish.rs): the window's state, the calls it makes and what their answers
//! leave. Steps: the work on Capibara, the chapter (number, volume, title, pages left out and why), the review with its
//! tick, and the upload, which ends as a draft there until «Publicar».

use serde_json::{Value, json};
use web_time::{Duration, Instant};

/// How often the upload's progress is asked while it runs.
pub const POLL: Duration = Duration::from_millis(1200);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Work,
    Chapter,
    Review,
    Upload,
}

/// A call of the window (the server's `/api/publish/*`).
#[derive(Debug, Clone, PartialEq)]
pub enum Call {
    Works,
    Plan,
    /// The plan kept (`reviewed` as the person ticked it); then, ticked, the upload.
    Save,
    Upload,
    Status,
    /// `notify`: the scan's followers, Discord and webhooks are told.
    Publish(bool),
    /// Reemplazar en Capibara (the page menu's, no window): this page in its place there.
    Replace(String),
    /// Detener: the upload stops before its next pages.
    Stop,
    /// The work's uploads: the one going now and those queued (`/api/publish/queue`).
    Queue,
    /// The queue ordered by the person: (chapter, language, `remove` | `up`).
    QueueOp(String, String, String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct PageRow {
    pub page: String,
    /// Its picture in this language is up to date.
    pub ready: bool,
    pub approved: bool,
    pub out: bool,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct View {
    pub work: String,
    pub chapter: String,
    pub lang: String,
    pub langs: Vec<String>,
    pub step: Step,
    /// The scan's works there: (id, title, language).
    pub works: Option<Vec<(i64, String, String)>>,
    pub search: String,
    pub chosen: Option<(i64, String)>,
    pub number: String,
    pub volume: String,
    pub title: String,
    pub pages: Vec<PageRow>,
    pub reviewed: bool,
    /// The server's word on the upload (`/api/publish/status`).
    pub status: Value,
    pub busy: bool,
    pub err: Option<String>,
    pub polled: Option<Instant>,
    /// An upload cut before (pages up, of how many): said at the review, which goes on from there when confirmed.
    pub cut: Option<(u64, u64)>,
    /// What happens once it's up: "" a draft, `publicar` out with no notice, `avisar` out and its followers told.
    pub then: String,
    /// Its place in the work's queue while another chapter goes up (1: next).
    pub queued: Option<u64>,
    /// The work's uploads now and queued, as the server says them.
    pub queue: Vec<Value>,
}

impl View {
    pub fn new(work: &str, chapter: &str, langs: Vec<String>) -> View {
        let lang = langs.first().cloned().unwrap_or_else(|| "es".into());
        View {
            work: work.into(),
            chapter: chapter.into(),
            lang,
            langs,
            step: Step::Work,
            works: None,
            search: String::new(),
            chosen: None,
            number: String::new(),
            volume: String::new(),
            title: String::new(),
            pages: vec![],
            reviewed: false,
            status: Value::Null,
            busy: true,
            err: None,
            polled: None,
            cut: None,
            then: String::new(),
            queued: None,
            queue: vec![],
        }
    }

    /// What every call says of where it is.
    pub fn query(&self) -> Vec<(&'static str, String)> {
        vec![("p", self.work.clone()), ("ch", self.chapter.clone()), ("lang", self.lang.clone())]
    }

    /// A call's own query: the upload says what then, the queue's calls name their chapter.
    pub fn query_for(&self, call: &Call) -> Vec<(&'static str, String)> {
        match call {
            Call::Upload => {
                let mut q = self.query();
                q.push(("then", self.then.clone()));
                q
            }
            Call::Queue => vec![("p", self.work.clone())],
            Call::QueueOp(ch, lang, op) => vec![("p", self.work.clone()), ("ch", ch.clone()), ("lang", lang.clone()), ("op", op.clone())],
            _ => self.query(),
        }
    }

    /// Whether this chapter waits in the queue (its place asked again now and then).
    pub fn waiting(&self) -> bool {
        self.queued.is_some() && !self.running() && !self.up()
    }

    /// The first calls: the works there and the plan kept, if any.
    pub fn start() -> Vec<Call> {
        vec![Call::Works, Call::Plan]
    }

    /// Another language: what was chosen for the other one doesn't carry over.
    pub fn set_lang(&mut self, lang: &str) -> Vec<Call> {
        *self = View { langs: std::mem::take(&mut self.langs), ..View::new(&self.work, &self.chapter, vec![]) };
        self.lang = lang.into();
        View::start()
    }

    /// The works shown: those whose title has the search's words.
    pub fn shown_works(&self) -> Vec<(i64, String, String)> {
        let words: Vec<String> = self.search.to_lowercase().split_whitespace().map(str::to_string).collect();
        self.works.iter().flatten().filter(|(_, t, _)| words.iter().all(|w| t.to_lowercase().contains(w))).cloned().collect()
    }

    /// The chapter's number as typed (a comma is a point), when it is one.
    pub fn number_value(&self) -> Option<f64> {
        self.number.trim().replace(',', ".").parse::<f64>().ok().filter(|n| n.is_finite() && *n >= 0.0)
    }

    /// Why Siguiente is off at the chapter's step; None: it can go on.
    pub fn chapter_missing(&self) -> Option<&'static str> {
        if self.number_value().is_none() {
            Some("Escribe el número del capítulo.")
        } else if !self.volume.trim().is_empty() && self.volume.trim().replace(',', ".").parse::<f64>().is_err() {
            Some("El volumen tiene que ser un número.")
        } else if self.pages.iter().all(|p| p.out) {
            Some("Sube al menos una página.")
        } else {
            None
        }
    }

    /// The pages that go up and still have something to fix: their picture not up to date or not approved.
    pub fn to_fix(&self) -> Vec<&PageRow> {
        self.pages.iter().filter(|p| !p.out && (!p.ready || !p.approved)).collect()
    }

    /// The plan as the server keeps it.
    pub fn plan_body(&self) -> Value {
        let (id, title) = self.chosen.clone().unwrap_or((0, String::new()));
        let volume = self.volume.trim().replace(',', ".").parse::<f64>().ok();
        let excluded: Vec<Value> = self.pages.iter().filter(|p| p.out).map(|p| json!({"page": p.page, "reason": p.reason.trim()})).collect();
        json!({"workId": id, "workTitle": title, "number": self.number_value().unwrap_or(0.0), "volumeNumber": volume, "title": self.title.trim(), "excluded": excluded, "reviewed": self.reviewed})
    }

    /// Whether the upload runs now (its progress is asked again).
    pub fn running(&self) -> bool {
        self.status["running"] == true
    }

    /// The chapter is up there (a draft or out).
    pub fn up(&self) -> bool {
        self.status["chapter"].is_object()
    }

    /// What an answer leaves, and the calls it leads to.
    pub fn got(&mut self, call: &Call, r: Result<Value, String>) -> Vec<Call> {
        self.busy = false;
        let v = match r {
            Ok(v) => v,
            Err(e) => {
                self.err = Some(e);
                // (a cut upload: its progress says where it stopped)
                return if matches!(call, Call::Upload) { vec![Call::Status] } else { vec![] };
            }
        };
        self.err = None;
        match call {
            Call::Works => {
                self.works = Some(
                    v["works"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|w| Some((w["id"].as_i64()?, w["title"].as_str().unwrap_or("").to_string(), w["language"].as_str().unwrap_or("").to_string())))
                        .collect(),
                );
                let rem = &v["remembered"][&self.lang];
                if self.chosen.is_none()
                    && let Some(id) = rem["id"].as_i64()
                {
                    self.chosen = Some((id, rem["title"].as_str().unwrap_or("").to_string()));
                }
                vec![]
            }
            Call::Plan => {
                self.read_pages(&v["pages"]);
                let f = &v["ficha"];
                if f.is_object() {
                    if let Some(id) = f["workId"].as_i64() {
                        self.chosen = Some((id, f["work"].as_str().unwrap_or("").to_string()));
                    }
                    self.number = f["number"].as_f64().map(fmt_number).unwrap_or_default();
                    self.volume = f["volumeNumber"].as_f64().map(fmt_number).unwrap_or_default();
                    self.title = f["title"].as_str().unwrap_or("").to_string();
                    self.reviewed = f["humanReview"].is_object();
                } else {
                    self.number = v["suggested"].as_f64().map(fmt_number).unwrap_or_default();
                    self.title = v["title"].as_str().unwrap_or("").to_string();
                }
                // (up there already, or uploading now: straight to its progress)
                if f["chapter"].is_object() || v["running"] == true {
                    self.step = Step::Upload;
                    return vec![Call::Status];
                }
                // (an upload cut before: back at the review with what was chosen, said; nothing goes until confirmed)
                if f["status"] == "SUBIENDO" {
                    let pages = f["pages"].as_array().cloned().unwrap_or_default();
                    self.cut = Some((pages.iter().filter(|p| p["key"].is_string()).count() as u64, pages.len() as u64));
                    self.reviewed = false;
                    self.step = Step::Review;
                }
                vec![]
            }
            Call::Save => {
                self.read_pages(&v["pages"]);
                if self.reviewed && self.step == Step::Review {
                    self.busy = true;
                    return vec![Call::Upload];
                }
                self.step = Step::Review;
                vec![]
            }
            Call::Upload => {
                self.step = Step::Upload;
                // (another chapter of the work going up: this one waits in the queue)
                if let Some(n) = v["queued"].as_u64() {
                    self.queued = Some(n);
                    return vec![Call::Queue];
                }
                self.status["running"] = json!(true);
                vec![Call::Status, Call::Queue]
            }
            Call::Status => {
                self.status = v;
                self.polled = Some(Instant::now());
                if self.running() || self.up() {
                    self.queued = None;
                }
                if let Some(e) = self.status["error"].as_str().filter(|e| !e.is_empty() && !self.running()) {
                    self.err = Some(e.to_string());
                }
                vec![Call::Queue]
            }
            Call::Queue => {
                self.queue = v["items"].as_array().cloned().unwrap_or_default();
                // (its place as the queue says it now)
                if self.queued.is_some() {
                    let mine = self.queue.iter().filter(|x| x["running"] != true).position(|x| x["ch"] == self.chapter.as_str() && x["lang"] == self.lang.as_str());
                    self.queued = mine.map(|i| i as u64 + 1);
                    if self.queued.is_none() {
                        // (out of the queue: started, or taken out)
                        return vec![Call::Status];
                    }
                }
                vec![]
            }
            Call::QueueOp(..) => vec![Call::Queue],
            Call::Publish(_) => vec![Call::Status],
            Call::Replace(_) => vec![],
            Call::Stop => vec![Call::Status],
        }
    }

    fn read_pages(&mut self, pages: &Value) {
        let old: Vec<PageRow> = std::mem::take(&mut self.pages);
        self.pages = pages
            .as_array()
            .into_iter()
            .flatten()
            .map(|p| {
                let page = p["page"].as_str().unwrap_or("").to_string();
                let kept = old.iter().find(|o| o.page == page);
                PageRow {
                    ready: p["render"] == "ok",
                    approved: p["approved"] == true,
                    out: kept.map_or(p["excluded"] == true, |k| k.out),
                    reason: kept.map_or_else(|| p["reason"].as_str().unwrap_or("").to_string(), |k| k.reason.clone()),
                    page,
                }
            })
            .collect();
    }

    /// What the upload does now, as the server says it («Optimizando las páginas 5 a 8 de 37»).
    pub fn doing(&self) -> Option<&str> {
        self.status["doing"].as_str().filter(|d| !d.is_empty() && self.running())
    }

    /// The upload's line: how far, or how it ended.
    pub fn progress_line(&self) -> String {
        let (done, total) = (self.status["done"].as_u64().unwrap_or(0), self.status["total"].as_u64().unwrap_or(0));
        if let Some(n) = self.queued.filter(|_| self.waiting()) {
            return if n == 1 {
                "En la cola: sube en cuanto termine el capítulo que se está subiendo.".into()
            } else {
                format!("En la cola, puesto {n}: sube cuando terminen los anteriores.")
            };
        }
        match self.status["status"].as_str().unwrap_or("") {
            "PUBLICADO" => "Publicado en Capibara Traductor.".into(),
            "BORRADOR" => "Está en Capibara Traductor como borrador: nadie lo ve hasta que lo publiques.".into(),
            // (each page is made WebP on the server before it goes: a few at a time)
            _ if self.running() => format!("Optimizando y subiendo: {done} de {total} páginas"),
            _ => format!("Subidas {done} de {total} páginas"),
        }
    }
}

/// A number as people write it: 12, not 12.0; 12.5 stays.
pub fn fmt_number(n: f64) -> String {
    if n.fract() == 0.0 { format!("{}", n as i64) } else { format!("{n}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view() -> View {
        View::new("w", "c1", vec!["es".into(), "en".into()])
    }

    #[test]
    fn the_steps_from_the_works_to_the_draft() {
        let mut v = view();
        assert_eq!(View::start(), vec![Call::Works, Call::Plan]);
        v.got(&Call::Works, Ok(json!({"works": [{"id": 2734, "title": "Steel Ball Run", "language": "es"}, {"id": 9, "title": "Otra", "language": "es"}], "remembered": {"es": {"id": 2734, "title": "Steel Ball Run"}}})));
        assert_eq!(v.chosen, Some((2734, "Steel Ball Run".into())), "the work remembered for the language");
        v.search = "steel".into();
        assert_eq!(v.shown_works().len(), 1);
        v.got(&Call::Plan, Ok(json!({"ficha": null, "suggested": 5.0, "title": "Uno", "pages": [{"page": "p001", "render": "ok", "approved": true}, {"page": "p002", "render": "stale", "approved": false}]})));
        assert_eq!((v.number.as_str(), v.title.as_str()), ("5", "Uno"));
        assert_eq!(v.chapter_missing(), None);
        v.pages[1].out = true;
        v.pages[1].reason = "créditos".into();
        assert!(v.to_fix().is_empty(), "the page left out isn't asked for");
        let b = v.plan_body();
        assert_eq!((b["workId"].as_i64(), b["number"].as_f64(), b["excluded"][0]["page"].as_str()), (Some(2734), Some(5.0), Some("p002")));
        v.step = Step::Chapter;
        let kept = json!({"pages": [{"page": "p001", "render": "ok", "approved": true}, {"page": "p002", "render": "stale", "approved": false, "excluded": true, "reason": "créditos"}]});
        assert!(v.got(&Call::Save, Ok(kept)).is_empty());
        assert_eq!(v.step, Step::Review);
        // ticked: kept, then the upload
        v.reviewed = true;
        v.pages[1].reason = "créditos de otro equipo".into();
        v.got(&Call::Save, Ok(json!({"pages": [{"page": "p001", "render": "ok", "approved": true}, {"page": "p002", "render": "stale", "approved": false, "excluded": true, "reason": "créditos"}]})));
        assert!(v.pages[1].out, "what the person left out stays out");
        assert_eq!(v.pages[1].reason, "créditos de otro equipo", "what the person typed isn't undone by an answer");
        assert_eq!(v.got(&Call::Upload, Ok(json!({"ok": true}))), vec![Call::Status, Call::Queue]);
        v.got(&Call::Status, Ok(json!({"running": true, "done": 1, "total": 1, "status": "SUBIENDO"})));
        assert_eq!(v.progress_line(), "Optimizando y subiendo: 1 de 1 páginas");
        v.got(&Call::Status, Ok(json!({"running": false, "done": 1, "total": 1, "status": "BORRADOR", "chapter": {"id": 1, "state": "draft"}})));
        assert!(v.up() && v.progress_line().contains("borrador"));
    }

    #[test]
    fn queued_behind_another_chapter_then_up_and_published() {
        let mut v = view();
        v.then = "avisar".into();
        assert!(v.query_for(&Call::Upload).contains(&("then", "avisar".to_string())), "what then goes with the upload");
        assert_eq!(v.got(&Call::Upload, Ok(json!({"ok": true, "queued": 2}))), vec![Call::Queue]);
        assert!(v.waiting());
        assert!(v.progress_line().contains("puesto 2"), "{}", v.progress_line());
        // the queue moved: next
        v.got(&Call::Queue, Ok(json!({"items": [{"ch": "c0", "lang": "es", "running": true}, {"ch": "c1", "lang": "es"}]})));
        assert_eq!(v.queued, Some(1));
        assert!(v.progress_line().contains("en cuanto termine"), "{}", v.progress_line());
        // started: out of the queue, its progress asked
        assert_eq!(v.got(&Call::Queue, Ok(json!({"items": [{"ch": "c1", "lang": "es", "running": true}]}))), vec![Call::Status]);
        v.got(&Call::Status, Ok(json!({"running": false, "done": 1, "total": 1, "status": "PUBLICADO", "chapter": {"id": 1, "state": "published"}})));
        assert!(!v.waiting() && v.progress_line().contains("Publicado"));
        // ordering it: the queue's own query
        let q = v.query_for(&Call::QueueOp("c2".into(), "es".into(), "up".into()));
        assert!(q.contains(&("op", "up".to_string())) && q.contains(&("ch", "c2".to_string())));
    }

    #[test]
    fn a_cut_upload_opens_at_the_review_unconfirmed() {
        let mut v = view();
        let f = json!({"ficha": {"workId": 1, "work": "X", "number": 3.0, "status": "SUBIENDO", "humanReview": {"by": "1"}, "pages": [{"key": "k"}, {}, {}]}, "running": false, "pages": []});
        assert!(v.got(&Call::Plan, Ok(f)).is_empty());
        assert_eq!((v.step, v.cut, v.reviewed), (Step::Review, Some((1, 3)), false), "nothing goes until the person confirms");
    }

    #[test]
    fn a_chapter_up_opens_on_its_progress_and_a_cut_says_why() {
        let mut v = view();
        assert_eq!(v.got(&Call::Plan, Ok(json!({"ficha": {"workId": 1, "work": "X", "number": 12.5, "chapter": {"id": 3}, "humanReview": {"by": "1"}}, "pages": []}))), vec![Call::Status]);
        assert_eq!((v.step, v.number.as_str(), v.reviewed), (Step::Upload, "12.5", true));
        let mut v = view();
        v.got(&Call::Status, Ok(json!({"running": false, "done": 1, "total": 3, "status": "SUBIENDO", "error": "Falló la subida de la página 2."})));
        assert_eq!(v.err.as_deref(), Some("Falló la subida de la página 2."));
        assert_eq!(v.got(&Call::Upload, Err("No se pudo hablar con Capibara Traductor.".into())), vec![Call::Status]);
    }

    #[test]
    fn what_stops_the_chapters_step() {
        let mut v = view();
        v.pages = vec![PageRow { page: "p1".into(), ready: true, approved: true, out: true, reason: String::new() }];
        v.number = "x".into();
        assert_eq!(v.chapter_missing(), Some("Escribe el número del capítulo."));
        v.number = "3,5".into();
        assert_eq!(v.number_value(), Some(3.5));
        v.volume = "uno".into();
        assert_eq!(v.chapter_missing(), Some("El volumen tiene que ser un número."));
        v.volume.clear();
        assert_eq!(v.chapter_missing(), Some("Sube al menos una página."));
        // another language starts over
        v.chosen = Some((1, "X".into()));
        assert_eq!(v.set_lang("en"), View::start());
        assert_eq!((v.lang.as_str(), v.chosen.clone(), v.langs.len()), ("en", None, 2));
    }
}
