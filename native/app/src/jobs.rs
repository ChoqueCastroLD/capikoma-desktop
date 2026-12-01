//! The Trabajos panel: what runs or waits and what failed, kept up to date by the job events, in three groups: Esta PC
//! (what this PC's worker does and did, for any scan), Mi scan o grupo (what runs and waits in the works this person
//! sees, by work and chapter, whichever PC does it) and Con error. A failed job stays until a newer job on the same page
//! takes over (Reintentar is one) or a day goes by; what finished well leaves by itself. A row's log is asked when its
//! Registro opens. No network and no drawing here.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use crate::api::{Job, JobState};
use crate::state::Load;

/// What a failed job stays on the panel for (ms): past it nobody is waiting for it.
pub const ERROR_KEEP: u64 = 24 * 3_600_000;
/// What is kept of a log (its end: what went wrong is there).
const LOG_TAIL: usize = 6000;

/// What the panel shows: Todo, Corriendo, En cola or Con error.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Filter {
    #[default]
    All,
    Running,
    Queued,
    Errors,
}

impl Filter {
    pub const ALL: [Filter; 4] = [Filter::All, Filter::Running, Filter::Queued, Filter::Errors];

    pub fn label(self) -> &'static str {
        match self {
            Filter::All => "Todo",
            Filter::Running => "Corriendo",
            Filter::Queued => "En cola",
            Filter::Errors => "Con error",
        }
    }

    pub fn tip(self) -> &'static str {
        match self {
            Filter::All => "Esta PC, lo de tu scan o grupo y lo que falló",
            Filter::Running => "Lo que se está haciendo ahora",
            Filter::Queued => "Lo que espera su turno",
            Filter::Errors => "Lo que falló en el último día y nadie volvió a pedir",
        }
    }

    /// Whether a job that runs (or waits) shows under it.
    pub fn shows(self, running: bool) -> bool {
        match self {
            Filter::All => true,
            Filter::Running => running,
            Filter::Queued => !running,
            Filter::Errors => false,
        }
    }
}

/// The panel: open or not, its filter, the folded works and chapters, the rows with their Registro open and those logs,
/// Detener todo being asked.
#[derive(Debug, Clone, Default)]
pub struct Panel {
    pub open: bool,
    pub filter: Filter,
    /// Folded groups: `<section>:<work>` and `<section>:<work>/<chapter>`.
    pub folded: BTreeSet<String>,
    pub logs: BTreeMap<u64, Load<String>>,
    pub stopping: bool,
    /// Limpiar asked what to take off the list.
    pub clearing: bool,
    /// What ended well (and what failed) up to these moments is off the list: Limpiar.
    pub cleared_done: u64,
    pub cleared_failed: u64,
    /// An export opened it, and takes it away when it ends.
    pub for_export: bool,
}

impl Panel {
    /// Limpiar: what ended (`done`) and what failed (`failed`) until `now` leaves the list. What runs or waits stays.
    pub fn clear(&mut self, done: bool, failed: bool, now: u64) {
        if done {
            self.cleared_done = now;
        }
        if failed {
            self.cleared_failed = now;
        }
        self.clearing = false;
    }

    /// Whether something that ended at `at` (`failed` or well) is still listed.
    pub fn listed(&self, at: u64, failed: bool) -> bool {
        at > if failed { self.cleared_failed } else { self.cleared_done }
    }

    /// Registro on a row: -> whether its log has to be asked for.
    pub fn toggle_log(&mut self, id: u64) -> bool {
        if self.logs.remove(&id).is_some() {
            return false;
        }
        self.logs.insert(id, Load::Loading);
        true
    }

    /// A work's or chapter's group folded or open.
    pub fn fold(&mut self, key: &str) {
        if !self.folded.remove(key) {
            self.folded.insert(key.to_string());
        }
    }

    /// A job came by the events: the log of an open Registro follows it.
    pub fn follow(&mut self, j: &Job) {
        if !j.log.is_empty()
            && let Some(l) = self.logs.get_mut(&j.id)
        {
            *l = Load::Ready(clean_log(&j.log));
        }
    }
}

/// The failed jobs of a list (newest first or not) still worth showing: recent, and with no newer job on their page.
pub fn errors_of(list: &[Job], now: u64) -> BTreeMap<u64, Job> {
    let mut seen = BTreeSet::new();
    let mut by_new: Vec<&Job> = list.iter().collect();
    by_new.sort_by_key(|j| std::cmp::Reverse(j.id));
    let mut out = BTreeMap::new();
    for j in by_new {
        // (only the newest job of each page counts)
        if seen.insert((&j.project, &j.chapter, &j.page)) && failed_now(j, now) {
            out.insert(j.id, j.clone());
        }
    }
    out
}

fn failed_now(j: &Job, now: u64) -> bool {
    j.state == JobState::Failed && now.saturating_sub(j.ended) < ERROR_KEEP
}

/// A job's new state on the errors: it takes over from the older failures of its page, and is one itself if it failed.
pub fn note_error(errors: &mut BTreeMap<u64, Job>, j: &Job, now: u64) {
    errors.retain(|id, e| *id >= j.id || (&e.project, &e.chapter, &e.page) != (&j.project, &j.chapter, &j.page));
    if failed_now(j, now) {
        errors.insert(j.id, j.clone());
    } else {
        errors.remove(&j.id);
    }
}

/// What runs and waits as the panel lists it: what runs first, then in the order it came; an editor's own saves aren't
/// work to show.
pub fn active_rows(active: &BTreeMap<u64, Job>) -> Vec<&Job> {
    let mut v: Vec<&Job> = active.values().filter(|j| !crate::pagestate::quiet_save(j)).collect();
    v.sort_by_key(|j| (j.state != JobState::Running, j.id));
    v
}

/// Jobs by work and chapter, each in the order its first job came.
pub type ByPlace<'a> = Vec<(String, Vec<(String, Vec<&'a Job>)>)>;

pub fn by_place<'a>(rows: impl IntoIterator<Item = &'a Job>) -> ByPlace<'a> {
    let mut out: ByPlace<'a> = vec![];
    for j in rows {
        let w = match out.iter().position(|(w, _)| *w == j.project) {
            Some(i) => i,
            None => {
                out.push((j.project.clone(), vec![]));
                out.len() - 1
            }
        };
        let chs = &mut out[w].1;
        match chs.iter_mut().find(|(c, _)| *c == j.chapter) {
            Some((_, l)) => l.push(j),
            None => chs.push((j.chapter.clone(), vec![j])),
        }
    }
    out
}

/// What the summary on top counts.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Counts {
    pub scaling: usize,
    /// Running, not upscales: the AI's pages, exports, copies, Traducir con IA.
    pub working: usize,
    pub queued: usize,
    pub errors: usize,
    /// Connected PCs with nothing to do (None: nobody said).
    pub free_pcs: Option<usize>,
}

/// The summary on top: «3 escalando, 12 en cola, 1 PC libre».
pub fn summary_es(c: Counts) -> String {
    let mut parts = vec![];
    if c.scaling > 0 {
        parts.push(format!("{} escalando", c.scaling));
    }
    if c.working > 0 {
        parts.push(format!("{} trabajando", c.working));
    }
    if c.queued > 0 {
        parts.push(format!("{} en cola", c.queued));
    }
    if c.errors > 0 {
        parts.push(format!("{} con error", c.errors));
    }
    if parts.is_empty() {
        parts.push("Nada corriendo ni en cola".into());
    }
    match c.free_pcs {
        Some(1) => parts.push("1 PC libre".into()),
        Some(n) if n > 1 => parts.push(format!("{n} PCs libres")),
        Some(_) => parts.push("ninguna PC libre".into()),
        None => {}
    }
    parts.join(", ")
}

/// What this PC ended, in words: another scan's work says only that it was another scan's page.
pub fn did_es(d: &crate::worker::Did, ours: bool, title: &dyn Fn(&str) -> String) -> String {
    let verb = match (d.upscale, d.cancelled, d.error.is_some()) {
        (true, true, _) => "Dejó de escalar",
        (false, true, _) => "Dejó de limpiar",
        (true, _, true) => "No pudo escalar",
        (false, _, true) => "No pudo limpiar",
        (true, ..) => "Escaló",
        (false, ..) => "Limpió",
    };
    if ours { format!("{verb} {} {}, {}", title(&d.work), d.chapter, page_es(&d.page)) } else { format!("{verb} una página de otro scan") }
}

/// What this PC does now, in words; None when it isn't on a page. Another scan's page says only that.
pub fn now_es(h: &crate::worker::Here, ours: &dyn Fn(&str) -> bool, title: &dyn Fn(&str) -> String) -> Option<String> {
    let (p, pg) = h.on.as_ref()?;
    let verb = if h.line.starts_with("Upscale") { "Escalando" } else { "Limpiando" };
    Some(if ours(p) {
        // (the line has the work's id, its fragments or tiles after the page)
        let rest = h.line.split_once(page_es(pg).as_str()).map(|(_, r)| r.trim_start_matches(", ")).filter(|r| !r.is_empty());
        let base = format!("{verb} {} {}", title(p), page_es(pg));
        match rest {
            Some(r) => format!("{base}, {r}"),
            None => base,
        }
    } else {
        format!("{verb} una página de otro scan")
    })
}

/// Whether this PC is on another scan's page now (the bottom bar says so).
pub fn busy_for_another(h: &crate::worker::Here, ours: &dyn Fn(&str) -> bool) -> bool {
    h.on.as_ref().is_some_and(|(p, _)| !ours(p))
}

/// The PC on a job's page now, for a job that isn't an upscale (those say it in their own row).
pub fn pc_on(j: &Job, workers: &[crate::api::Worker], my_pc: Option<&str>) -> Option<String> {
    let key = format!("{}/{}/{}", j.project, j.chapter, j.page);
    let x = workers.iter().find(|x| x.kind != "browser" && x.page.as_deref() == Some(key.as_str()))?;
    Some(pc_name(&crate::api::OnPc { pc: x.pc.clone(), person: x.person.clone(), label: x.label.clone(), ..Default::default() }, my_pc))
}

/// A job's log as people read it: without the lines the AI's trace draws over the page, the end of it.
pub fn clean_log(log: &str) -> String {
    let text = log.lines().filter(|l| !l.starts_with("@@capikoma")).collect::<Vec<_>>().join("\n");
    let n = text.chars().count();
    if n > LOG_TAIL { text.chars().skip(n - LOG_TAIL).collect() } else { text }
}

/// A step of a job in words.
pub fn step_es(st: &Value) -> String {
    let arg = &st["arg"];
    match st["tool"].as_str().unwrap_or("") {
        "auto-to" => match arg.as_str().unwrap_or("").split(',').next().unwrap_or("") {
            "upscale" => "Escalando con IA".into(),
            "mask" | "clean" => "Limpiando con IA".into(),
            _ => "La IA hace la página".into(),
        },
        "auto" => "La IA hace la página".into(),
        "translate" => "Traduciendo".into(),
        "translate-to" => {
            let langs: Vec<String> = arg.as_array().into_iter().flatten().filter_map(Value::as_str).filter(|l| *l != "redo").map(str::to_uppercase).collect();
            format!("Traduciendo a {}", langs.join(", "))
        }
        "render" => "Preparando las vistas de la página".into(),
        "init" => "Preparando la página para editarla".into(),
        "edit" if arg[0]["source"] == "worker" && arg[0]["from"] == "clean" => "Esperando a una PC que escale la limpia".into(),
        "edit" if arg[0]["source"] == "worker" => "Esperando a una PC que lo escale".into(),
        "edit" if arg[0]["op"] == "rebase" && arg[0]["source"] == "raw" => "Volver al tamaño de la raw".into(),
        "edit" if arg[0]["op"] == "rebase" && arg[0]["flatten"].is_array() => "Poniendo la limpia escalada como base".into(),
        "edit" if arg[0]["op"] == "rebase" => "Poniendo la base nueva".into(),
        "edit" => "Guardando los cambios".into(),
        "restore" => "Volviendo a una versión anterior".into(),
        "optimize" => "Optimizando la página en WebP".into(),
        _ => "Trabajo".into(),
    }
}

/// What a job does now: its step, with how far it is when it has several.
pub fn doing_es(j: &Job) -> String {
    let Some(st) = j.steps.get(j.current).or(j.steps.last()) else { return "Trabajo".into() };
    if j.steps.len() > 1 { format!("{} ({} de {})", step_es(st), j.current + 1, j.steps.len()) } else { step_es(st) }
}

/// Who made a job, in words: an agent by its name.
pub fn by_es(by: &str) -> String {
    match by {
        "" | "human" => "a mano".into(),
        "ai" => "IA".into(),
        "capikoma" => "Capikoma".into(),
        b => match b.strip_prefix("agente:") {
            Some(a) => a.to_string(),
            None if b.starts_with("ai:") => "IA".into(),
            None => b.to_string(),
        },
    }
}

/// What an upscale's watcher knows beyond the job: this PC and who is connected.
pub struct Watching<'a> {
    /// This PC's token's id.
    pub my_pc: Option<&'a str>,
    /// This PC's worker (none in the browser).
    pub here: Option<&'a crate::worker::Here>,
    pub workers: &'a [crate::api::Worker],
    /// A work's title.
    pub title: &'a dyn Fn(&str) -> String,
    /// Upscales waiting before this one.
    pub ahead: usize,
    pub now: u64,
}

/// An upscale's row: the same in Trabajos and in the page's panel.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct UpscaleRow {
    pub title: String,
    /// Something is moving (the spinner); else it waits (the clock).
    pub moving: bool,
    /// How far, 0 to 1.
    pub bar: Option<f32>,
    /// "DirectML, tile 121 de 192", what it does; waiting, why and what to do.
    pub detail: String,
    /// The time left, once the tiles say it.
    pub left: Option<String>,
}

/// The server's name for a PC of another scan working on this person's works.
pub const COMMUNITY: &str = "Una PC de la comunidad";

/// A PC's name for whoever watches.
fn pc_name(pc: &crate::api::OnPc, my_pc: Option<&str>) -> String {
    if !pc.pc.is_empty() && my_pc == Some(pc.pc.as_str()) {
        "esta PC".into()
    } else if !pc.person.is_empty() {
        format!("la PC de {}", pc.person)
    } else if pc.label == COMMUNITY {
        "una PC de la comunidad".into()
    } else if !pc.label.is_empty() {
        pc.label.strip_prefix("Capikoma en ").unwrap_or(&pc.label).to_string()
    } else {
        "otra PC".into()
    }
}

/// Seconds left, as a person says it.
pub fn left_es(secs: u64) -> String {
    match secs {
        0..=44 => "Falta menos de un minuto".into(),
        45..=89 => "Falta cerca de un minuto".into(),
        _ => match (secs + 30) / 60 {
            m if m < 90 => format!("Faltan unos {m} min"),
            m => format!("Faltan unas {} horas", (m + 30) / 60),
        },
    }
}

/// The page's name, as the worker's line says it.
fn page_es(pg: &str) -> String {
    if pg.chars().next().is_some_and(|c| c.is_ascii_digit()) { format!("p{pg}") } else { pg.to_string() }
}

/// `work/chapter/page` in words: its work's title and page.
fn place_es(key: &str, title: &dyn Fn(&str) -> String) -> Option<String> {
    let (work, rest) = key.split_once('/')?;
    let (_, pg) = rest.rsplit_once('/')?;
    Some(format!("{} {}", title(work), page_es(pg)))
}

/// An upscale whose options no PC connected can run.
pub const NEEDS_NEWER: &str = "Las PC conectadas no saben hacer esto. Actualízalas, o pídelo sin esas opciones.";

const WHERE_PC: &str = "Configuración, PCs con GPU";

/// How an upscale stands, in words, for anyone watching.
pub fn upscale_row(j: &Job, w: &Watching) -> UpscaleRow {
    let now = j.gpu.clone().unwrap_or_default();
    let Some(h) = &now.holder else {
        if now.needs_newer {
            return UpscaleRow {
                title: format!("{}: espera una versión nueva", state_es(JobState::Queued)), detail: NEEDS_NEWER.into(), ..Default::default()
            };
        }
        return UpscaleRow {
            title: format!("{}: {}", state_es(JobState::Queued), waiting_for(&now, w)),
            detail: waiting_why(j, &now, w),
            ..Default::default()
        };
    };
    let on = pc_name(h, w.my_pc);
    let share = (h.total > 0).then(|| (h.done as f32 / h.total as f32).clamp(0.0, 1.0));
    let mut row = UpscaleRow { title: format!("Escalando en {on}"), moving: true, ..Default::default() };
    match h.stage.as_str() {
        "wait" => {
            row.moving = false;
            row.detail = "Tu IA va primero; empieza sola al terminar.".into();
        }
        "download" => row.detail = "Bajando la página".into(),
        "models" => {
            row.detail = format!("Descargando los modelos de IA, {} %", h.done);
            row.bar = share;
        }
        "upscale" if h.total > 0 => {
            let tiles = format!("tile {} de {}", h.done, h.total);
            row.detail = if h.device.is_empty() { tiles } else { format!("{}, {tiles}", h.device) };
            row.bar = share;
            row.left = h.left.map(left_es);
        }
        "upscale" => row.detail = "Cargando el modelo".into(),
        "save" => {
            row.detail = "Guardando".into();
            row.bar = Some(1.0);
        }
        "send" => {
            row.title = format!("Enviando desde {on}");
            row.detail = format!("{} de {} MB", h.done, h.total);
            row.bar = share;
        }
        // (a worker of an older version says nothing: it has it, no more is known)
        _ => {}
    }
    row
}

/// Who an upscale in the queue waits for.
fn waiting_for(now: &crate::api::UpscaleNow, w: &Watching) -> String {
    match &now.only {
        Some(o) if !o.pc.is_empty() => format!("Esperando a {}", pc_name(o, w.my_pc)),
        _ => "Esperando a una PC que lo escale".into(),
    }
}

/// Why this PC isn't on it, and what to do; None when it takes it as soon as it can.
fn here_why(h: &crate::worker::Here, w: &Watching) -> Option<String> {
    use crate::worker::{Kind, Rest};
    match h.rest {
        Some(Rest::Paused) => return Some(format!("Esta PC está en pausa. Reanúdalo en {WHERE_PC}.")),
        Some(Rest::Off) => return Some(format!("Esta PC está en Apagado. Cámbialo en {WHERE_PC}.")),
        Some(Rest::OwnAi) => return Some("Esta PC espera a que termine tu IA; empieza solo después.".into()),
        Some(Rest::Uploading) => return Some("Esta PC espera a que la app termine de subir páginas; empieza solo después.".into()),
        Some(Rest::InUse) => return Some("Esta PC espera a que dejes de usar la PC; empieza solo después.".into()),
        None => {}
    }
    match h.kind {
        Kind::Starting => Some(format!("Esta PC se está preparando: {}", h.line.trim_end_matches('…'))),
        Kind::Problem => Some(h.line.clone()),
        Kind::Working => Some(match &h.on {
            Some((p, pg)) => format!("Esta PC termina {} {} y sigue con esta.", (w.title)(p), page_es(pg)),
            None => "Esta PC termina lo que está haciendo y sigue con esta.".into(),
        }),
        _ => None,
    }
}

/// Why an upscale waits and what to do, from what the app knows: one line.
fn waiting_why(j: &Job, now: &crate::api::UpscaleNow, w: &Watching) -> String {
    let mine = |pc: &str| !pc.is_empty() && w.my_pc == Some(pc);
    let line = match &now.only {
        // ---- asked for one PC
        Some(o) if o.pc.is_empty() => "La PC para la que se pidió ya no está en el estudio. Cancélalo y vuelve a pedirlo.".to_string(),
        Some(o) => {
            let name = pc_name(o, w.my_pc);
            let failed = now.failed.as_ref().filter(|f| f.pc == o.pc && f.until > w.now);
            let there = w.workers.iter().find(|x| x.pc == o.pc);
            if let Some(f) = failed {
                format!("Falló en {name}; vuelve a probar en {} min. Registro dice por qué.", (f.until - w.now).div_ceil(60_000))
            } else if let Some(why) = w.here.filter(|_| mine(&o.pc)).and_then(|h| here_why(h, w)) {
                why
            } else if mine(&o.pc) && w.here.is_some() {
                "Esta PC lo toma en unos segundos.".into()
            } else {
                match there {
                    None => format!("{} no está conectada. Cancélalo o pídelo en Estudio.", capital(&name)),
                    Some(x) if x.free() => format!("{} lo toma en unos segundos.", capital(&name)),
                    Some(x) => match x.page.as_deref().and_then(|k| place_es(k, w.title)) {
                        Some(at) => format!("{} termina {at} y sigue con esta.", capital(&name)),
                        None => format!("{} termina otra página y sigue con esta.", capital(&name)),
                    },
                }
            }
        }
        // ---- any PC of the studio
        None => {
            let pcs: Vec<_> = w.workers.iter().filter(|x| x.kind != "browser").collect();
            // (in "Solo yo" a PC takes only what its person asked for)
            let can: Vec<_> = pcs.iter().filter(|x| !x.mine || x.user == j.by).collect();
            let here = w.here.and_then(|h| here_why(h, w));
            if pcs.is_empty() {
                match here {
                    Some(why) => format!("Ninguna PC conectada. {why}"),
                    None => "Ninguna PC conectada. Abre Capikoma en una PC con GPU.".into(),
                }
            } else if can.is_empty() {
                let own = pcs.iter().any(|x| mine(&x.pc));
                if own {
                    format!("Esta PC está en Solo yo y esto lo pidió otra persona. Cámbialo a Mi scan o grupo en {WHERE_PC}.")
                } else {
                    "Las PCs conectadas están en Solo yo y esto no es de sus dueños.".into()
                }
            } else if can.iter().any(|x| x.free()) {
                "Una PC lo toma en unos segundos.".into()
            } else if let [one] = can.as_slice() {
                let name = capital(&pc_name(
                    &crate::api::OnPc { pc: one.pc.clone(), person: one.person.clone(), label: one.label.clone(), ..Default::default() },
                    w.my_pc,
                ));
                match one.page.as_deref().and_then(|k| place_es(k, w.title)) {
                    Some(at) => format!("{name} termina {at} y sigue con esta."),
                    None => format!("{name} termina otra página y sigue con esta."),
                }
            } else {
                format!("Las {} PCs conectadas están ocupadas; la primera libre lo toma.", can.len())
            }
        }
    };
    match w.ahead {
        0 => line,
        1 => format!("{line} Antes va 1 página."),
        n => format!("{line} Antes van {n} páginas."),
    }
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or_else(String::new, |f| f.to_uppercase().chain(c).collect())
}

/// The upscales in the queue before this one, for the same PCs.
pub fn upscales_ahead(active: &BTreeMap<u64, Job>, j: &Job) -> usize {
    let only = |x: &Job| x.gpu.as_ref().and_then(|g| g.only.as_ref()).map(|o| o.pc.clone());
    active.values().filter(|x| x.id < j.id && x.is_upscale() && x.state == JobState::Queued && only(x) == only(j)).count()
}

/// The button in the bottom line, while an upscale runs: how far the first one is.
pub fn upscale_button(active: &BTreeMap<u64, Job>) -> Option<String> {
    let h = active.values().filter(|j| j.is_upscale()).find_map(|j| j.gpu.as_ref()?.holder.as_ref())?;
    Some(match h.stage.as_str() {
        "send" => "Enviando".to_string(),
        "upscale" if h.total > 0 => format!("Escalando {} %", h.done * 100 / h.total),
        _ => "Escalando".to_string(),
    })
}

pub fn state_es(s: JobState) -> &'static str {
    match s {
        JobState::Queued => "En cola",
        JobState::Running => "Trabajando",
        JobState::Done => "Listo",
        JobState::Failed => "Falló",
        JobState::Canceled => "Cancelado",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const NOW: u64 = 100 * 3_600_000;

    fn job(id: u64, st: JobState, pg: &str) -> Job {
        Job { id, project: "w".into(), chapter: "c".into(), page: pg.into(), state: st, ended: NOW - 1000, ..Job::test() }
    }

    fn ids(m: &BTreeMap<u64, Job>) -> Vec<u64> {
        m.keys().copied().collect()
    }

    #[test]
    fn a_failure_with_a_newer_job_on_its_page_is_over() {
        let list = [
            job(5, JobState::Failed, "p1"),
            job(6, JobState::Done, "p1"),
            job(7, JobState::Failed, "p2"),
            job(3, JobState::Failed, "p2"),
            job(8, JobState::Done, "p3"),
        ];
        assert_eq!(ids(&errors_of(&list, NOW)), [7]);
    }

    #[test]
    fn a_failure_leaves_after_a_day() {
        let old = Job { ended: NOW - ERROR_KEEP - 1, ..job(5, JobState::Failed, "p1") };
        assert!(errors_of(&[old], NOW).is_empty());
    }

    #[test]
    fn reintentar_takes_the_failure_off_and_a_new_failure_comes_in() {
        let mut e = errors_of(&[job(5, JobState::Failed, "p1"), job(4, JobState::Failed, "p2")], NOW);
        assert_eq!(ids(&e), [4, 5]);
        note_error(&mut e, &job(9, JobState::Queued, "p1"), NOW);
        assert_eq!(ids(&e), [4]);
        note_error(&mut e, &job(9, JobState::Failed, "p1"), NOW);
        assert_eq!(ids(&e), [4, 9]);
        // (an older job's news doesn't take a newer failure off)
        note_error(&mut e, &job(2, JobState::Done, "p1"), NOW);
        assert_eq!(ids(&e), [4, 9]);
    }

    #[test]
    fn what_runs_first_and_no_saves() {
        let mut m = BTreeMap::new();
        let save = Job { steps: vec![json!({"tool": "edit", "arg": [{"op": "clean_image"}, {"op": "merge_kit"}]})], ..job(1, JobState::Running, "p1") };
        assert!(crate::pagestate::quiet_save(&save));
        m.insert(1, save);
        m.insert(2, job(2, JobState::Queued, "p2"));
        m.insert(3, job(3, JobState::Running, "p3"));
        assert_eq!(active_rows(&m).iter().map(|j| j.id).collect::<Vec<_>>(), [3, 2]);
    }

    fn upscale(state: JobState, gpu: crate::api::UpscaleNow) -> Job {
        Job {
            id: (1 << 40) + 5,
            state,
            by: "ana".into(),
            steps: vec![json!({"tool": "edit", "arg": [{"op": "rebase", "source": "worker", "scale": 2}]})],
            gpu: Some(Box::new(gpu)),
            ..Job::test()
        }
    }

    fn pc(id: &str, person: &str) -> crate::api::OnPc {
        crate::api::OnPc { pc: id.into(), person: person.into(), label: format!("Capikoma en {id}"), ..Default::default() }
    }

    fn here(kind: crate::worker::Kind, rest: Option<crate::worker::Rest>) -> crate::worker::Here {
        crate::worker::Here {
            line: "Detenido: el token de esta PC ya no sirve. Vuelve a entrar en Capikoma.".into(),
            kind,
            device: String::new(),
            runs_on: "",
            scope: crate::worker::Scope::Scan,
            paused: false,
            today: (0, 0),
            today_secs: 0.0,
            close_to_tray: false,
            autostart: false,
            start_background: false,
            rest,
            on: None,
            did: vec![],
        }
    }

    fn worker(id: &str, user: &str, doing: Option<&str>, page: Option<&str>, mine: bool) -> crate::api::Worker {
        crate::api::Worker {
            kind: "pc".into(),
            pc: id.into(),
            user: user.into(),
            person: user.into(),
            label: format!("Capikoma en {id}"),
            doing: doing.map(|d| json!(d)),
            page: page.map(str::to_string),
            mine,
        }
    }

    fn row_of(j: &Job, my_pc: Option<&str>, h: Option<&crate::worker::Here>, workers: &[crate::api::Worker]) -> UpscaleRow {
        upscale_row(j, &Watching { my_pc, here: h, workers, title: &|w| w.to_uppercase(), ahead: 0, now: NOW })
    }

    #[test]
    fn an_upscale_someone_holds_says_where_and_how_far() {
        let held = |stage: &str, done, total, left| {
            upscale(
                JobState::Running,
                crate::api::UpscaleNow {
                    holder: Some(crate::api::OnPc { stage: stage.into(), done, total, device: "DirectML".into(), left, ..pc("aa", "lucia") }),
                    ..Default::default()
                },
            )
        };
        let mine = row_of(&held("upscale", 121, 192, None), Some("aa"), None, &[]);
        assert_eq!((mine.title.as_str(), mine.detail.as_str(), mine.moving), ("Escalando en esta PC", "DirectML, tile 121 de 192", true));
        assert!((mine.bar.unwrap() - 121.0 / 192.0).abs() < 0.001);
        assert_eq!(mine.left, None, "not enough tiles yet");
        assert_eq!(row_of(&held("upscale", 121, 192, Some(150)), Some("aa"), None, &[]).left.as_deref(), Some("Faltan unos 3 min"));
        assert_eq!(row_of(&held("upscale", 121, 192, None), Some("bb"), None, &[]).title, "Escalando en la PC de lucia", "a colleague's app");
        assert_eq!(row_of(&held("upscale", 121, 192, None), None, None, &[]).title, "Escalando en la PC de lucia", "the browser");
        assert_eq!(row_of(&held("upscale", 0, 0, None), Some("aa"), None, &[]).detail, "Cargando el modelo");
        assert_eq!(row_of(&held("download", 0, 0, None), Some("aa"), None, &[]).detail, "Bajando la página");
        assert_eq!(row_of(&held("models", 42, 100, None), Some("aa"), None, &[]).detail, "Descargando los modelos de IA, 42 %");
        assert_eq!(row_of(&held("save", 0, 0, None), Some("aa"), None, &[]).detail, "Guardando");
        let send = row_of(&held("send", 12, 40, None), Some("aa"), None, &[]);
        assert_eq!((send.title.as_str(), send.detail.as_str(), send.moving, send.bar), ("Enviando desde esta PC", "12 de 40 MB", true, Some(0.3)));
        let wait = row_of(&held("wait", 0, 0, None), Some("aa"), None, &[]);
        assert!(!wait.moving && wait.detail.contains("tu IA".replace("tu", "Tu").as_str()));
        // (a worker of an older version says nothing)
        let old = row_of(&held("", 0, 0, None), Some("bb"), None, &[]);
        assert_eq!((old.title.as_str(), old.detail.as_str(), old.bar), ("Escalando en la PC de lucia", "", None));
    }

    #[test]
    fn the_time_left_in_words() {
        assert_eq!(left_es(20), "Falta menos de un minuto");
        assert_eq!(left_es(60), "Falta cerca de un minuto");
        assert_eq!(left_es(95), "Faltan unos 2 min");
        assert_eq!(left_es(600), "Faltan unos 10 min");
        assert_eq!(left_es(3 * 3600), "Faltan unas 3 horas");
    }

    #[test]
    fn asked_for_this_pc_it_says_why_it_waits() {
        use crate::worker::{Kind, Rest};
        let j = upscale(JobState::Queued, crate::api::UpscaleNow { only: Some(pc("aa", "ana")), ..Default::default() });
        let why = |h: &crate::worker::Here| row_of(&j, Some("aa"), Some(h), &[]).detail;
        assert_eq!(row_of(&j, Some("aa"), None, &[]).title, "En cola: Esperando a esta PC");
        assert!(!row_of(&j, Some("aa"), None, &[]).moving, "the clock, not the spinner");
        assert_eq!(why(&here(Kind::Resting, Some(Rest::Paused))), "Esta PC está en pausa. Reanúdalo en Configuración, PCs con GPU.");
        assert_eq!(why(&here(Kind::Resting, Some(Rest::Off))), "Esta PC está en Apagado. Cámbialo en Configuración, PCs con GPU.");
        assert_eq!(why(&here(Kind::Resting, Some(Rest::OwnAi))), "Esta PC espera a que termine tu IA; empieza solo después.");
        assert_eq!(why(&here(Kind::Resting, Some(Rest::Uploading))), "Esta PC espera a que la app termine de subir páginas; empieza solo después.");
        assert_eq!(why(&here(Kind::Resting, Some(Rest::InUse))), "Esta PC espera a que dejes de usar la PC; empieza solo después.");
        assert_eq!(why(&here(Kind::Problem, None)), "Detenido: el token de esta PC ya no sirve. Vuelve a entrar en Capikoma.");
        assert_eq!(why(&here(Kind::Waiting, None)), "Esta PC lo toma en unos segundos.");
        let busy = crate::worker::Here { on: Some(("obra".into(), "016".into())), ..here(Kind::Working, None) };
        assert_eq!(why(&busy), "Esta PC termina OBRA p016 y sigue con esta.");
    }

    #[test]
    fn a_failure_on_its_pc_says_so_and_when_it_tries_again() {
        let j = upscale(
            JobState::Queued,
            crate::api::UpscaleNow {
                only: Some(pc("aa", "ana")),
                failed: Some(crate::api::OnPc { until: NOW + 150_000, ..pc("aa", "ana") }),
                ..Default::default()
            },
        );
        assert_eq!(
            row_of(&j, Some("aa"), Some(&here(crate::worker::Kind::Waiting, None)), &[]).detail,
            "Falló en esta PC; vuelve a probar en 3 min. Registro dice por qué."
        );
    }

    #[test]
    fn asked_for_a_colleagues_pc() {
        let j = upscale(JobState::Queued, crate::api::UpscaleNow { only: Some(pc("aa", "ana")), ..Default::default() });
        assert_eq!(row_of(&j, Some("bb"), None, &[]).title, "En cola: Esperando a la PC de ana");
        assert_eq!(row_of(&j, Some("bb"), None, &[]).detail, "La PC de ana no está conectada. Cancélalo o pídelo en Estudio.");
        assert_eq!(row_of(&j, Some("bb"), None, &[worker("aa", "ana", None, None, false)]).detail, "La PC de ana lo toma en unos segundos.");
        assert_eq!(
            row_of(&j, Some("bb"), None, &[worker("aa", "ana", Some("u3"), Some("obra/t01/p016"), false)]).detail,
            "La PC de ana termina OBRA p016 y sigue con esta."
        );
        assert_eq!(
            row_of(&j, Some("bb"), None, &[worker("aa", "ana", Some("busy"), None, false)]).detail,
            "La PC de ana termina otra página y sigue con esta."
        );
        // (its token was revoked, or this PC's was made again: nothing will ever take it)
        let gone = upscale(
            JobState::Queued,
            crate::api::UpscaleNow { only: Some(crate::api::OnPc { label: "X".into(), ..Default::default() }), ..Default::default() },
        );
        assert_eq!(row_of(&gone, Some("bb"), None, &[]).detail, "La PC para la que se pidió ya no está en el estudio. Cancélalo y vuelve a pedirlo.");
    }

    #[test]
    fn asked_for_the_studio() {
        use crate::worker::{Kind, Rest};
        let j = upscale(JobState::Queued, crate::api::UpscaleNow::default());
        assert_eq!(row_of(&j, None, None, &[]).detail, "Ninguna PC conectada. Abre Capikoma en una PC con GPU.");
        assert_eq!(
            row_of(&j, Some("aa"), Some(&here(Kind::Resting, Some(Rest::Paused))), &[]).detail,
            "Ninguna PC conectada. Esta PC está en pausa. Reanúdalo en Configuración, PCs con GPU."
        );
        assert_eq!(row_of(&j, None, None, &[worker("aa", "beto", None, None, false)]).detail, "Una PC lo toma en unos segundos.");
        // "Solo yo": the person's own, no one else's
        assert_eq!(row_of(&j, None, None, &[worker("aa", "beto", None, None, true)]).detail, "Las PCs conectadas están en Solo yo y esto no es de sus dueños.");
        assert_eq!(
            row_of(&j, Some("aa"), None, &[worker("aa", "beto", None, None, true)]).detail,
            "Esta PC está en Solo yo y esto lo pidió otra persona. Cámbialo a Mi scan o grupo en Configuración, PCs con GPU."
        );
        assert_eq!(row_of(&j, None, None, &[worker("aa", "ana", None, None, true)]).detail, "Una PC lo toma en unos segundos.", "its person's");
        // busy
        assert_eq!(
            row_of(&j, None, None, &[worker("aa", "beto", Some("u3"), Some("obra/t01/016"), false)]).detail,
            "La PC de beto termina OBRA p016 y sigue con esta."
        );
        assert_eq!(
            row_of(&j, None, None, &[worker("aa", "beto", Some("u3"), None, false), worker("bb", "ana", Some("busy"), None, false)]).detail,
            "Las 2 PCs conectadas están ocupadas; la primera libre lo toma."
        );
        // the queue's order
        let w = Watching { my_pc: None, here: None, workers: &[], title: &|w| w.to_string(), ahead: 3, now: NOW };
        assert_eq!(upscale_row(&j, &w).detail, "Ninguna PC conectada. Abre Capikoma en una PC con GPU. Antes van 3 páginas.");
    }

    #[test]
    fn the_queues_order_and_the_button() {
        let mut m = BTreeMap::new();
        let q = |id, g: crate::api::UpscaleNow| Job { id, ..upscale(JobState::Queued, g) };
        m.insert(1, q(1, Default::default()));
        m.insert(2, q(2, Default::default()));
        m.insert(3, q(3, crate::api::UpscaleNow { only: Some(pc("aa", "ana")), ..Default::default() }));
        assert_eq!(upscales_ahead(&m, &m[&2]), 1);
        assert_eq!(upscales_ahead(&m, &m[&3]), 0, "for another PC: it doesn't wait for those");
        assert_eq!(upscale_button(&m), None, "nobody on them");
        m.insert(
            4,
            Job {
                id: 4,
                ..upscale(
                    JobState::Running,
                    crate::api::UpscaleNow {
                        holder: Some(crate::api::OnPc { stage: "upscale".into(), done: 96, total: 192, ..pc("aa", "ana") }),
                        ..Default::default()
                    },
                )
            },
        );
        assert_eq!(upscale_button(&m).as_deref(), Some("Escalando 50 %"));
    }

    #[test]
    fn registro_opens_once_and_follows_the_job() {
        let mut p = Panel::default();
        assert!(p.toggle_log(4));
        assert_eq!(p.logs.get(&4), Some(&Load::Loading));
        p.follow(&Job { log: "uno\n@@capikoma {\"a\":1}\ndos\n".into(), ..job(4, JobState::Running, "p") });
        assert_eq!(p.logs.get(&4), Some(&Load::Ready("uno\ndos".into())));
        assert!(!p.toggle_log(4));
        assert!(p.logs.is_empty());
    }

    #[test]
    fn a_long_log_keeps_its_end() {
        let c = clean_log(&format!("primero\n{}", "x".repeat(7000)));
        assert_eq!(c.chars().count(), 6000);
        assert!(!c.contains("primero"));
    }

    #[test]
    fn steps_and_people_in_words() {
        assert_eq!(step_es(&json!({"tool": "translate-to", "arg": ["en", "redo", "pt"]})), "Traduciendo a EN, PT");
        assert_eq!(step_es(&json!({"tool": "auto-to", "arg": "upscale,local"})), "Escalando con IA");
        assert_eq!(step_es(&json!({"tool": "auto-to", "arg": "all"})), "La IA hace la página");
        assert_eq!(step_es(&json!({"tool": "optimize", "arg": "es"})), "Optimizando la página en WebP");
        assert_eq!(by_es("human"), "a mano");
        assert_eq!(by_es("agente:Claude de Ana"), "Claude de Ana");
        assert_eq!(by_es("ai:r12"), "IA");
        assert_eq!(by_es("ana"), "ana");
        let j = Job { steps: vec![json!({"tool": "render"}), json!({"tool": "edit", "arg": []})], current: 1, ..job(1, JobState::Running, "p") };
        assert_eq!(doing_es(&j), "Guardando los cambios (2 de 2)");
    }

    #[test]
    fn by_work_and_chapter_in_the_order_they_came() {
        let j = |id, w: &str, c: &str| Job { id, project: w.into(), chapter: c.into(), ..Job::test() };
        let list = [j(1, "a", "c1"), j(2, "b", "c1"), j(3, "a", "c2"), j(4, "a", "c1")];
        let g = by_place(&list);
        let shape: Vec<String> =
            g.iter().flat_map(|(w, chs)| chs.iter().map(move |(c, l)| format!("{w}/{c}: {:?}", l.iter().map(|j| j.id).collect::<Vec<_>>()))).collect();
        assert_eq!(shape, ["a/c1: [1, 4]", "a/c2: [3]", "b/c1: [2]"]);
    }

    #[test]
    fn the_summary_on_top() {
        let c = Counts { scaling: 3, queued: 12, free_pcs: Some(1), ..Default::default() };
        assert_eq!(summary_es(c), "3 escalando, 12 en cola, 1 PC libre");
        assert_eq!(summary_es(Counts { working: 2, errors: 1, free_pcs: Some(0), ..Default::default() }), "2 trabajando, 1 con error, ninguna PC libre");
        assert_eq!(summary_es(Counts { free_pcs: Some(4), ..Default::default() }), "Nada corriendo ni en cola, 4 PCs libres");
        assert_eq!(summary_es(Counts::default()), "Nada corriendo ni en cola");
    }

    #[test]
    fn the_filters() {
        assert!(Filter::All.shows(true) && Filter::All.shows(false));
        assert!(Filter::Running.shows(true) && !Filter::Running.shows(false));
        assert!(!Filter::Queued.shows(true) && Filter::Queued.shows(false));
        assert!(!Filter::Errors.shows(true) && !Filter::Errors.shows(false));
        let mut p = Panel::default();
        p.fold("s:obra/c1");
        assert!(p.folded.contains("s:obra/c1"));
        p.fold("s:obra/c1");
        assert!(p.folded.is_empty());
    }

    #[test]
    fn this_pc_says_another_scans_page_only_as_that() {
        use crate::worker::{Did, Kind};
        let title = |w: &str| w.to_uppercase();
        let ours = |w: &str| w == "obra";
        let d = |w: &str, up, error: Option<&str>, cancelled| Did {
            upscale: up,
            work: w.into(),
            chapter: "c1".into(),
            page: "016".into(),
            at: 1,
            error: error.map(str::to_string),
            cancelled,
        };
        assert_eq!(did_es(&d("obra", true, None, false), true, &title), "Escaló OBRA c1, p016");
        assert_eq!(did_es(&d("obra", false, Some("x"), false), true, &title), "No pudo limpiar OBRA c1, p016");
        assert_eq!(did_es(&d("otra", false, None, false), false, &title), "Limpió una página de otro scan");
        assert_eq!(did_es(&d("otra", true, None, true), false, &title), "Dejó de escalar una página de otro scan");
        let mut h = here(Kind::Working, None);
        h.line = "Trabajando en obra p027, 1 de 3 fragmentos".into();
        h.on = Some(("obra".into(), "027".into()));
        assert_eq!(now_es(&h, &ours, &title).as_deref(), Some("Limpiando OBRA p027, 1 de 3 fragmentos"));
        assert!(!busy_for_another(&h, &ours));
        h.line = "Upscale de otra p003, tile 4 de 9".into();
        h.on = Some(("otra".into(), "003".into()));
        assert_eq!(now_es(&h, &ours, &title).as_deref(), Some("Escalando una página de otro scan"));
        assert!(busy_for_another(&h, &ours));
        h.on = None;
        assert_eq!(now_es(&h, &ours, &title), None);
    }

    #[test]
    fn which_pc_is_on_a_page_and_the_communitys() {
        let j = Job { project: "obra".into(), chapter: "c1".into(), page: "016".into(), state: JobState::Running, ..Job::test() };
        let mut w = worker("aa", "ana", Some("redraw"), Some("obra/c1/016"), false);
        assert_eq!(pc_on(&j, std::slice::from_ref(&w), Some("bb")).as_deref(), Some("la PC de ana"));
        assert_eq!(pc_on(&j, std::slice::from_ref(&w), Some("aa")).as_deref(), Some("esta PC"));
        w.person = String::new();
        w.label = COMMUNITY.into();
        w.pc = String::new();
        assert_eq!(pc_on(&j, std::slice::from_ref(&w), Some("aa")).as_deref(), Some("una PC de la comunidad"));
        assert_eq!(pc_on(&j, &[worker("aa", "ana", None, Some("obra/c1/017"), false)], None), None);
    }
}
