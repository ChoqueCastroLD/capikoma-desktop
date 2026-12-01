//! A chapter from raw to approved, its logic: the next step and the next page with work (A, N), what Revertir goes back
//! to, the page's versions and fragments in words, a comment's box, the Limpieza's AI text by text. `ui/flow.rs` draws
//! it; no network, no drawing here.

use serde_json::Value;

use crate::api::{HistoryEntry, Note, NoteStatus};
use crate::pagestate::{PageMark, Step};

/// What the page screen holds for the flow.
#[derive(Debug, Default, Clone)]
pub struct Flow {
    /// C pressed: the next drag on the page draws a comment's box.
    pub drawing: bool,
    /// A box drawn, its comment being typed.
    pub draft: Option<Draft>,
    /// The comment selected from its mark (its row marked in the panel, its box on the page).
    pub selected: Option<String>,
    /// A comment's words being edited.
    pub editing: Option<(String, String)>,
    /// The panel's comments and versions lines open.
    pub comments_open: bool,
    pub versions_open: bool,
    /// The long list of fragments unfolded.
    pub fragments_open: bool,
    /// A fragment under the pointer in the list: its box on the page (0..1).
    pub hover: Option<[f64; 4]>,
    /// Base: what's chosen beyond the scale, its Más opciones.
    pub choice: Option<crate::base::Choice>,
    /// Base: the page whose raw's real size was asked, and what it is when it has one: (its size, how many times enlarged).
    pub real_of: String,
    pub real: Option<([u32; 2], f64)>,
    /// Base: where the upscale runs (`None`: as it was last).
    pub here: Option<bool>,
    /// An act on the base that replaces it, waiting for its Reemplazar.
    pub confirm: Option<BaseAct>,
    /// This page just went to the raw's size with nothing to confirm: the rest of the chapter is offered.
    pub offer_chapter: bool,
    /// Limpiar con IA, text by text.
    pub run: Option<CleanRun>,
}

/// What replaces the base.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BaseAct {
    Upscale,
    /// The upscale of the clean page (it becomes the base with its cleaning inside).
    UpscaleClean,
    Upload,
    UseRaw,
}

/// The page is the raw as it is: at the raw's size, its base the raw. (A page from before the base's source was kept and
/// at the raw's size is that too.)
pub fn base_is_raw(raw: Option<[u32; 2]>, page: Option<[u32; 2]>, source: Option<&str>) -> bool {
    raw.is_some() && raw == page && source.is_none_or(|s| s == "raw")
}

/// What the Base card says of the page, so the buttons can be read: the raw's size and the page's.
pub fn raw_words(raw: Option<[u32; 2]>) -> String {
    raw.map_or(String::new(), |[w, h]| format!("Raw {w} x {h}"))
}

pub fn size_words(page: Option<[u32; 2]>) -> String {
    page.map_or(String::new(), |[w, h]| format!("Página {w} x {h}"))
}

/// Times as the page says them: "2x", "1,5x".
pub fn times_short(t: f64) -> String {
    let t = (t * 10.0).round() / 10.0;
    if t.fract() == 0.0 { format!("{t:.0}x") } else { format!("{t:.1}x").replace('.', ",") }
}

/// What the page is, at a glance: "Raw sin escalar", "Escalada 2x desde la raw", "Limpia escalada 4x".
pub fn scaled_words(raw: Option<[u32; 2]>, page: Option<[u32; 2]>, source: Option<&str>) -> String {
    let (Some(r), Some(p)) = (raw, page.or(raw)) else { return String::new() };
    if base_is_raw(raw, Some(p), source) {
        return "Raw sin escalar".into();
    }
    let x = times_short(p[0] as f64 / r[0].max(1) as f64);
    let bigger = p[0] as f64 > r[0] as f64 * 1.01;
    match source {
        _ if !bigger => "Raw con otra base, a su tamaño".into(),
        Some("resize") => format!("Raw ampliada {x} sin IA"),
        Some("upscale_clean") => format!("Limpia escalada {x}"),
        _ => format!("Escalada {x} desde la raw"),
    }
}

/// An upscale of the page on its way, in words: queued or on a PC.
pub fn upscale_now_words(j: &crate::api::Job) -> String {
    let a = j.steps.first().map(|s| &s["arg"][0]);
    let x = a.and_then(|a| a["scale"].as_u64()).unwrap_or(2);
    let of = if a.is_some_and(|a| a["from"] == "clean") { "la limpia " } else { "" };
    match j.gpu.as_ref().and_then(|g| g.holder.as_ref()) {
        Some(pc) if !pc.label.is_empty() => format!("Escalando {of}{x}x en {}…", pc.label),
        Some(_) => format!("Escalando {of}{x}x…"),
        None => format!("En cola para escalar {of}{x}x"),
    }
}

/// The work's escalado in a line, as the page reads it.
pub fn escalado_words(e: &crate::api::Escalado) -> String {
    use crate::api::EscaladoOf;
    match e.of {
        EscaladoOf::No => "Esta obra no se escala: sus páginas se quedan al tamaño de la raw.".into(),
        EscaladoOf::Raw => format!("Esta obra escala la raw {}x, antes de limpiar.", e.scale()),
        EscaladoOf::Clean => format!("Esta obra escala la limpia {}x, después de limpiar: se hace en Limpieza.", e.scale()),
    }
}

/// A page scaled the way its work doesn't scale now (made before its owner decided): it keeps it, and says so.
pub fn other_rule(e: &crate::api::Escalado, raw: Option<[u32; 2]>, page: Option<[u32; 2]>, source: Option<&str>) -> bool {
    use crate::api::EscaladoOf;
    let bigger = matches!((raw, page), (Some(r), Some(p)) if p[0] as f64 > r[0] as f64 * 1.01);
    let from_clean = source == Some("upscale_clean");
    bigger
        && match e.of {
            EscaladoOf::No => true,
            EscaladoOf::Raw => from_clean || page.zip(raw).is_some_and(|(p, r)| p[0] != r[0] * e.scale() as u32),
            EscaladoOf::Clean => !from_clean,
        }
}

/// Where only an owner changes the escalado.
pub const ESCALADO_WHO: &str = "Se decide en Configuración de la obra, Ajustes";

/// Whether an upscale job is this one: this size, of the clean page or of the raw.
pub fn upscale_is(j: &crate::api::Job, scale: u64, clean: bool, reduce: &str) -> bool {
    let a = j.steps.first().map(|s| &s["arg"][0]);
    a.is_some_and(|a| a["scale"].as_u64() == Some(scale) && (a["from"] == "clean") == clean && a["reduce"].as_str().unwrap_or("") == reduce)
}

/// Why the clean page can't be upscaled now, its words as the server's. `cleaned`: clean layers on the page; `waiting`:
/// texts waiting for Manga LaMa; the page's and the raw's widths at `scale`. None: it can.
pub fn clean_upscale_blocked(cleaned: usize, waiting: usize, page_w: u32, raw_w: u32, scale: u64) -> Option<String> {
    if cleaned == 0 {
        Some("No hay limpieza para escalar".into())
    } else if waiting > 0 {
        Some(if waiting == 1 { "Falta limpiar 1 texto".into() } else { format!("Faltan limpiar {waiting} textos") })
    } else if raw_w > 0 && u64::from(page_w) * scale > u64::from(raw_w) * 8 {
        Some("A esa escala la página pasaría de 8 veces la raw".into())
    } else {
        None
    }
}

/// The confirmation's one line for what replaces the base. `w`, `h`: the raw's size; `inside`: the base holds the cleaning.
pub fn base_confirm(a: BaseAct, w: u32, h: u32, inside: bool) -> String {
    let gone = "La limpieza está dentro de la base de ahora y se va con ella; si no quieres eso, usa Revertir.";
    match a {
        BaseAct::UpscaleClean => "La limpieza pasa a ser parte de la base; Revertir la devuelve.".into(),
        BaseAct::UseRaw if inside => {
            format!("La base vuelve a ser la raw, con sus píxeles, y la página a {w} x {h}; los textos se achican con ella en su lugar. {gone}")
        }
        BaseAct::UseRaw => format!(
            "La base vuelve a ser la raw, con sus píxeles, y la página a {w} x {h}. La limpieza y los textos se achican con ella en su lugar. Revertir en Base deshace esto."
        ),
        _ if inside => format!("Esto reemplaza la base de ahora. {gone}"),
        _ => "Esto reemplaza la base de ahora. La limpieza y los textos se quedan en su lugar; Revertir la devuelve.".into(),
    }
}

/// Volver al tamaño de la raw's tooltip: what goes back and what follows.
pub const BACK_TO_RAW_TIP: &str = "La base vuelve a ser la raw, sin IA, y la página a su tamaño. La limpieza y los textos se achican con ella y quedan en su lugar; una limpieza que se escaló dentro de la base se va con ella. Revertir en Base lo deshace";

/// What the base holds of the cleaning in words: "3 limpiezas y 1 retoque a mano".
pub fn in_base_words(names: &[String]) -> String {
    let hand = names.iter().filter(|n| n.starts_with("retoque") || n.as_str() == "mi_limpieza").count();
    let rest = names.len() - hand;
    let (a, b) = (crate::library::plural(rest, "limpieza", "limpiezas"), crate::library::plural(hand, "retoque a mano", "retoques a mano"));
    match (rest, hand) {
        (0, _) => b,
        (_, 0) => a,
        _ => format!("{a} y {b}"),
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Draft {
    /// Fractions of the page: x, y, w, h.
    pub rect: [f64; 4],
    pub text: String,
}

/// A comment's box from the two corners of a drag (page fractions). None: too small to be a box.
pub fn box_of(a: [f64; 2], b: [f64; 2]) -> Option<[f64; 4]> {
    let (x0, x1) = (a[0].min(b[0]).clamp(0.0, 1.0), a[0].max(b[0]).clamp(0.0, 1.0));
    let (y0, y1) = (a[1].min(b[1]).clamp(0.0, 1.0), a[1].max(b[1]).clamp(0.0, 1.0));
    (x1 - x0 > 0.005 && y1 - y0 > 0.005).then_some([x0, y0, x1 - x0, y1 - y0])
}

/// The comments with a place on the page, numbered for their marks: every open one, in the order they were made.
pub fn marks(notes: &[Note]) -> Vec<(usize, &Note)> {
    let mut l: Vec<&Note> = notes.iter().filter(|n| n.status == NoteStatus::Open && n.rect.is_some_and(|r| r[2] > 0.0 && r[3] > 0.0)).collect();
    l.sort_by_key(|n| n.created);
    l.into_iter().enumerate().map(|(i, n)| (i + 1, n)).collect()
}

/// What A does after approving the step.
#[derive(Debug, PartialEq, Eq)]
pub enum After {
    Step(String),
    NextPage,
}

pub fn after_approve(steps: &[Step], at: &str) -> After {
    let i = steps.iter().position(|s| s.id == at).unwrap_or(0);
    match steps.get(i + 1) {
        Some(s) => After::Step(s.id.clone()),
        None => After::NextPage,
    }
}

/// The next page with work to do after `at` (going round): not approved, nothing of it at work. None: none left.
pub fn next_with_work(marks: &[PageMark], at: usize) -> Option<usize> {
    let n = marks.len();
    (1..n).map(|d| (at + d) % n).find(|&i| !marks[i].approved && !marks[i].running && !marks[i].queued)
}

/// The version a step's Revertir goes back to (page.py revert_source): before the group's last change; right after a
/// revert, the one before that. `all`: every group of the page (an entry without tags changed them all).
pub fn revert_target<'a>(history: &'a [HistoryEntry], group: &str, all: &[String]) -> Option<&'a HistoryEntry> {
    let tags = |e: &HistoryEntry| if e.tags.is_empty() { all.to_vec() } else { e.tags.clone() };
    let undo = format!("{group}~undo");
    let rel: Vec<&HistoryEntry> =
        history.iter().filter(|e| e.id.ends_with(".psd")).filter(|e| tags(e).iter().any(|t| t == group || t.starts_with(&undo))).collect();
    let first = rel.first()?;
    if let Some(t) = tags(first).iter().find(|t| t.starts_with(&undo)) {
        let since: u64 = t[undo.len()..].parse().unwrap_or(0);
        return rel.iter().copied().find(|e| tags(e).iter().any(|t| t == group) && e.at < since);
    }
    Some(first)
}

/// The step a group belongs to (its title for a person).
fn group_title(steps: &[Step], g: &str) -> String {
    steps.iter().find(|s| s.group == g).map_or_else(|| g.to_string(), |s| s.title.clone())
}

/// What a version was the page before of, in words.
pub fn version_what(e: &HistoryEntry, steps: &[Step]) -> String {
    let mut seen: Vec<String> = vec![];
    for t in e.tags.iter().filter(|t| *t != "none") {
        let w = match t.split_once("~undo") {
            Some((g, _)) => format!("revertir {}", group_title(steps, g).to_lowercase()),
            None => format!("cambiar {}", group_title(steps, t).to_lowercase()),
        };
        if !seen.contains(&w) {
            seen.push(w);
        }
    }
    if seen.is_empty() { "antes de un cambio de toda la página".into() } else { format!("antes de {}", seen.join(", ")) }
}

/// Who made a version, in words: the name the server gives it (an account's, an agent's), else from `by` (`psd@<ms>@<by>`).
pub fn version_who(e: &HistoryEntry) -> String {
    if !e.name.is_empty() {
        return e.name.clone();
    }
    match e.by.as_str() {
        "human" | "" => "una persona".into(),
        "restore" => "al restaurar".into(),
        b if b.starts_with("ai") => "la IA".into(),
        b => b.strip_prefix("agente:").unwrap_or(b).to_string(),
    }
}

/// A row of the Limpieza's list of fragments: a text's cleaning or a retouch.
#[derive(Debug, Clone, PartialEq)]
pub struct Fragment {
    /// The clean group's layer.
    pub name: String,
    /// A text's number (`fragment_<n>_<k>`).
    pub n: Option<u64>,
    /// `[x, y, w, h]` in PSD pixels.
    pub bounds: Option<[f64; 4]>,
    /// Still waiting for Manga LaMa (no layer yet).
    pub waiting: bool,
}

pub fn fragment_n(name: &str) -> Option<u64> {
    name.strip_prefix("fragment_")?.split('_').next()?.parse().ok()
}

/// The page's fragments: each text's cleaning first in its order, the hand's retouches apart (many, one a stroke: the list
/// says how many and Revertir is for them), what waits for Manga LaMa marked. -> (fragments, the retouches' layers).
pub fn fragments(children: &[Value], redraw: &[Value]) -> (Vec<Fragment>, Vec<String>) {
    let bounds = |c: &Value| c["bounds"].as_array().filter(|a| a.len() == 4).map(|a| [0, 1, 2, 3].map(|i| a[i].as_f64().unwrap_or(0.0)));
    let (mut list, mut hand) = (vec![], vec![]);
    for c in children {
        let name = c["name"].as_str().unwrap_or_default();
        match fragment_n(name) {
            Some(n) => list.push(Fragment { name: name.to_string(), n: Some(n), bounds: bounds(c), waiting: false }),
            None if name.starts_with("retoque") => hand.push(name.to_string()),
            None => list.push(Fragment { name: name.to_string(), n: None, bounds: bounds(c), waiting: false }),
        }
    }
    for r in redraw {
        let name = r["name"].as_str().unwrap_or_default();
        if !name.is_empty() && !list.iter().any(|f| f.name == name) {
            let b = r["box"].as_array().filter(|a| a.len() == 4).map(|a| [0, 1, 2, 3].map(|i| a[i].as_f64().unwrap_or(0.0)));
            list.push(Fragment { name: name.to_string(), n: fragment_n(name), bounds: b, waiting: true });
        }
    }
    list.sort_by_key(|f| (f.n.is_none(), f.n.unwrap_or(0), f.name.clone()));
    (list, hand)
}

/// A list of fragments this long or less shows whole; a longer one, its first [`FOLDED`].
pub const FOLD_PAST: usize = 6;
pub const FOLDED: usize = 5;

/// A fragment's words, if the page's reading left them: on one line. None: only its number says which it is.
pub fn fragment_words(mask: &Value, n: u64) -> Option<String> {
    let f = mask["fragments"].as_array()?.iter().find(|f| f["n"].as_u64() == Some(n))?;
    let t = [&f["text"], &f["translation"]].into_iter().filter_map(|v| v.as_str()).find(|t| !t.trim().is_empty())?;
    Some(t.split_whitespace().collect::<Vec<_>>().join(" "))
}

/// Limpiar con IA, a text at a time (web/app.js cleanStepByStep): each of the page's marked texts cleaned on its own, shown
/// on the page as it goes; Detener stops after the one under way.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CleanRun {
    pub todo: Vec<u64>,
    pub total: usize,
    pub now: Option<u64>,
    pub stopping: bool,
    /// When the one under way was asked for (its job comes a moment later).
    pub asked_ms: u64,
}

impl CleanRun {
    pub fn done(&self) -> usize {
        self.total - self.todo.len() - usize::from(self.now.is_some())
    }

    /// The one under way ended: the next. -> the text to clean, or None: the run is over.
    pub fn next(&mut self, at_ms: u64) -> Option<u64> {
        self.now = None;
        if self.stopping || self.todo.is_empty() {
            return None;
        }
        let n = self.todo.remove(0);
        self.now = Some(n);
        self.asked_ms = at_ms;
        Some(n)
    }
}

/// The page's marked texts not cleaned yet (the mask's fragments with their shapes, without a clean layer or a wait).
pub fn texts_to_clean(mask: &Value, list: &[Fragment], in_base: &[String]) -> Vec<u64> {
    let mut v: Vec<u64> = mask["fragments"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|f| f["shapes"].as_array().is_some_and(|s| !s.is_empty()))
        .filter_map(|f| f["n"].as_u64())
        .filter(|n| !list.iter().any(|x| x.n == Some(*n)) && !in_base.iter().any(|x| fragment_n(x) == Some(*n)))
        .collect();
    v.sort_unstable();
    v
}

/// The pages to have ready around page `at` of `n`, the nearest key's first: the next, the one after, the one before.
pub fn around(at: usize, n: usize) -> Vec<usize> {
    let mut v = vec![];
    for i in [at + 1, at + 2] {
        if i < n {
            v.push(i);
        }
    }
    if at > 0 && at <= n {
        v.push(at - 1);
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clean_upscale_says_why_not() {
        assert_eq!(clean_upscale_blocked(0, 0, 760, 760, 2).as_deref(), Some("No hay limpieza para escalar"));
        assert_eq!(clean_upscale_blocked(3, 1, 760, 760, 2).as_deref(), Some("Falta limpiar 1 texto"));
        assert_eq!(clean_upscale_blocked(3, 2, 760, 760, 2).as_deref(), Some("Faltan limpiar 2 textos"));
        assert_eq!(clean_upscale_blocked(3, 0, 760, 760, 2), None);
        assert_eq!(clean_upscale_blocked(3, 0, 760, 760, 4), None);
        assert_eq!(clean_upscale_blocked(3, 0, 3040, 760, 2), None, "4x of the raw, at 2x: 8x");
        assert!(clean_upscale_blocked(3, 0, 3040, 760, 4).is_some(), "past 8x of the raw");
        // (the card's line and the confirmation, once)
        let (raw, big) = (Some([760, 1200]), Some([1520, 2400]));
        assert_eq!(scaled_words(raw, big, Some("upscale_clean")), "Limpia escalada 2x");
        assert!(!base_is_raw(raw, big, Some("upscale_clean")));
        assert!(base_confirm(BaseAct::UseRaw, 760, 1200, true).contains("se va con ella"));
        assert!(base_confirm(BaseAct::UseRaw, 760, 1200, false).contains("se achican con ella"));
        assert_eq!(base_confirm(BaseAct::UpscaleClean, 760, 1200, false), "La limpieza pasa a ser parte de la base; Revertir la devuelve.");
        assert_eq!(in_base_words(&["fragment_1_1".into(), "fragment_2_1".into(), "retoque_1_2".into()]), "2 limpiezas y 1 retoque a mano");
        assert_eq!(in_base_words(&["retoque_1".into()]), "1 retoque a mano");
    }

    #[test]
    fn the_base_card_says_what_the_page_is() {
        let (raw, big) = (Some([1725, 2475]), Some([3450, 4950]));
        assert!(!base_is_raw(raw, big, Some("resize")), "enlarged: the button shows");
        assert!(!base_is_raw(raw, big, Some("upscale")));
        assert!(!base_is_raw(raw, big, None));
        assert!(base_is_raw(raw, raw, Some("raw")), "already that: no button");
        assert!(base_is_raw(raw, raw, None), "an old page at the raw's size");
        assert!(!base_is_raw(raw, raw, Some("upscale")), "an image of the raw's size as its base");
        assert!(!base_is_raw(None, None, None), "not known yet");
        assert_eq!(raw_words(raw), "Raw 1725 x 2475");
        assert_eq!(scaled_words(raw, big, Some("resize")), "Raw ampliada 2x sin IA");
        assert_eq!(scaled_words(raw, big, Some("upscale")), "Escalada 2x desde la raw");
        assert_eq!(scaled_words(raw, big, None), "Escalada 2x desde la raw", "an old page bigger than its raw");
        assert_eq!(scaled_words(raw, raw, Some("raw")), "Raw sin escalar");
        assert_eq!(scaled_words(raw, raw, Some("upscale")), "Raw con otra base, a su tamaño");
        assert_eq!(scaled_words(raw, Some([6900, 9900]), Some("upscale_clean")), "Limpia escalada 4x");
        assert_eq!(scaled_words(raw, Some([3608, 4936]), Some("upscale")), "Escalada 2,1x desde la raw");
        assert_eq!(size_words(big), "Página 3450 x 4950");
        // (the work's rule, and a page made under another one)
        use crate::api::{Escalado, EscaladoOf};
        let e = |of, scale| Escalado { of, scale, model: String::new() };
        assert_eq!(escalado_words(&e(EscaladoOf::No, 0)), "Esta obra no se escala: sus páginas se quedan al tamaño de la raw.");
        assert_eq!(escalado_words(&e(EscaladoOf::Clean, 4)), "Esta obra escala la limpia 4x, después de limpiar: se hace en Limpieza.");
        assert!(other_rule(&e(EscaladoOf::No, 2), raw, big, Some("upscale")));
        assert!(!other_rule(&e(EscaladoOf::Raw, 2), raw, big, Some("upscale")));
        assert!(other_rule(&e(EscaladoOf::Raw, 4), raw, big, Some("upscale")), "2x in a 4x work");
        assert!(other_rule(&e(EscaladoOf::Clean, 2), raw, big, Some("upscale")));
        assert!(!other_rule(&e(EscaladoOf::Clean, 2), raw, big, Some("upscale_clean")));
        assert!(!other_rule(&e(EscaladoOf::No, 2), raw, raw, Some("raw")), "at the raw's size: nothing to say");
    }

    #[test]
    fn the_pages_around_one() {
        assert_eq!(around(0, 5), [1, 2]);
        assert_eq!(around(2, 5), [3, 4, 1]);
        assert_eq!(around(3, 5), [4, 2]);
        assert_eq!(around(4, 5), [3]);
        assert_eq!(around(0, 1), [] as [usize; 0]);
    }
    use crate::api::NoteStatus;
    use crate::pagestate::{Mark, steps};
    use serde_json::json;

    fn he(at: u64, tags: &[&str]) -> HistoryEntry {
        HistoryEntry { id: format!("psd@{at}@human.psd"), at, by: "human".into(), tags: tags.iter().map(|t| t.to_string()).collect(), ..Default::default() }
    }

    #[test]
    fn a_box_from_a_drag_any_way_round() {
        assert_eq!(box_of([0.5, 0.5], [0.25, 0.75]), Some([0.25, 0.5, 0.25, 0.25]));
        assert_eq!(box_of([0.9, 0.1], [1.5, -0.5]), Some([0.9, 0.0, 1.0 - 0.9, 0.1]));
        assert_eq!(box_of([0.5, 0.5], [0.501, 0.7]), None, "a click isn't a box");
    }

    #[test]
    fn marks_are_the_open_comments_with_a_place_numbered() {
        let n = |id: &str, st: NoteStatus, rect: Option<[f64; 4]>, created: u64| Note { id: id.into(), status: st, rect, created, ..Note::default() };
        let all = [
            n("b", NoteStatus::Open, Some([0.1, 0.1, 0.2, 0.2]), 20),
            n("a", NoteStatus::Open, Some([0.1, 0.1, 0.2, 0.2]), 10),
            n("done", NoteStatus::Done, Some([0.1, 0.1, 0.2, 0.2]), 5),
            n("general", NoteStatus::Open, Some([0.0, 0.0, 0.0, 0.0]), 1),
            n("none", NoteStatus::Open, None, 2),
        ];
        let got: Vec<(usize, &str)> = marks(&all).into_iter().map(|(i, x)| (i, x.id.as_str())).collect();
        assert_eq!(got, [(1, "a"), (2, "b")]);
    }

    #[test]
    fn a_goes_to_the_next_step_then_the_next_page() {
        let st = steps("es", &["es".to_string(), "en".to_string()]);
        let ids: Vec<&str> = st.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, ["base", "clean", "texts", "tr:en", "review"]);
        assert_eq!(after_approve(&st, "clean"), After::Step("texts".into()));
        assert_eq!(after_approve(&st, "tr:en"), After::Step("review".into()));
        assert_eq!(after_approve(&st, "review"), After::NextPage);
    }

    #[test]
    fn n_finds_the_next_page_with_work() {
        let m = |approved: bool, running: bool| PageMark { approved, running, ..PageMark::default() };
        let marks = [m(false, false), m(true, false), m(false, true), m(false, false)];
        assert_eq!(next_with_work(&marks, 0), Some(3), "past the approved and the one at work");
        assert_eq!(next_with_work(&marks, 3), Some(0), "going round");
        assert_eq!(next_with_work(&[m(true, false), m(true, false)], 0), None);
        assert_eq!(next_with_work(&[m(false, false)], 0), None, "this page isn't the next one");
        let _ = Mark::Missing;
    }

    #[test]
    fn revertir_goes_before_the_groups_last_change() {
        let all = ["base".to_string(), "clean".to_string(), "lang_es".to_string()];
        // newest first
        let h = [he(50, &["lang_es"]), he(40, &["clean"]), he(30, &["clean"]), he(20, &["base"])];
        assert_eq!(revert_target(&h, "clean", &all).unwrap().at, 40);
        assert_eq!(revert_target(&h, "base", &all).unwrap().at, 20);
        assert!(revert_target(&h, "lang_en", &all).is_none());
        // right after a revert: the one before that
        let h = [he(60, &["clean~undo40"]), he(40, &["clean"]), he(30, &["clean"])];
        assert_eq!(revert_target(&h, "clean", &all).unwrap().at, 30);
        // an old version without tags changed them all
        let h = [he(10, &[])];
        assert_eq!(revert_target(&h, "clean", &all).unwrap().at, 10);
    }

    #[test]
    fn a_version_in_words() {
        let st = steps("es", &["es".to_string()]);
        assert_eq!(version_what(&he(1, &["clean", "lang_es"]), &st), "antes de cambiar limpieza, cambiar textos es");
        assert_eq!(version_what(&he(1, &["clean~undo5"]), &st), "antes de revertir limpieza");
        assert_eq!(version_what(&he(1, &[]), &st), "antes de un cambio de toda la página");
        let by = |by: &str, name: &str| version_who(&HistoryEntry { by: by.into(), name: name.into(), ..Default::default() });
        assert_eq!((by("human", ""), by("ai:x", ""), by("agente:Ana", "")), ("una persona".to_string(), "la IA".to_string(), "Ana".to_string()));
        // (the server's name for it wins: an account's name, not its handle)
        assert_eq!(by("ana-perez", "Ana Pérez"), "Ana Pérez");
    }

    #[test]
    fn fragments_and_the_hands_retouches() {
        let kids = [
            json!({"name": "fragment_3_1", "bounds": [1, 2, 3, 4]}),
            json!({"name": "retoque_1", "bounds": [1, 2, 3, 4]}),
            json!({"name": "retoque_2"}),
            json!({"name": "fragment_1_1", "bounds": [5, 6, 7, 8]}),
            json!({"name": "mi_limpieza"}),
        ];
        let (l, hand) = fragments(&kids, &[json!({"name": "fragment_2_1", "box": [9, 9, 9, 9]})]);
        assert_eq!(l.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["fragment_1_1", "fragment_2_1", "fragment_3_1", "mi_limpieza"]);
        assert_eq!(hand, ["retoque_1", "retoque_2"]);
        assert!(l[1].waiting && !l[0].waiting);
        assert_eq!(l[0].bounds, Some([5.0, 6.0, 7.0, 8.0]));
        let mask = json!({"fragments": [{"n": 1, "shapes": [1]}, {"n": 2, "shapes": [1]}, {"n": 4, "shapes": [1]}, {"n": 5, "shapes": []}]});
        assert_eq!(texts_to_clean(&mask, &l, &[]), [4]);
        assert!(texts_to_clean(&mask, &l, &["fragment_4_1".to_string()]).is_empty(), "inside the base: done, not offered again");
    }

    #[test]
    fn a_fragment_says_its_words_when_the_data_has_them() {
        let mask = json!({"fragments": [
            {"n": 1, "text": "YOU'D BE\n  DEAD NOW!", "translation": "¡YA ESTARÍAS MUERTO!"},
            {"n": 2, "text": "", "translation": "SOLO TRADUCIDO"},
            {"n": 3, "text": " ", "translation": ""},
            {"n": 4},
        ]});
        assert_eq!(fragment_words(&mask, 1).as_deref(), Some("YOU'D BE DEAD NOW!"), "as on the raw, on one line");
        assert_eq!(fragment_words(&mask, 2).as_deref(), Some("SOLO TRADUCIDO"));
        assert_eq!(fragment_words(&mask, 3), None);
        assert_eq!(fragment_words(&mask, 4), None);
        assert_eq!(fragment_words(&mask, 9), None);
        assert_eq!(fragment_words(&Value::Null, 1), None);
    }

    #[test]
    fn the_ai_runs_a_text_at_a_time_and_stops_when_told() {
        let mut r = CleanRun { todo: vec![1, 2, 3], total: 3, ..CleanRun::default() };
        assert_eq!(r.next(10), Some(1));
        assert_eq!(r.done(), 0);
        assert_eq!(r.next(20), Some(2));
        assert_eq!((r.done(), r.asked_ms), (1, 20));
        r.stopping = true;
        assert_eq!(r.next(30), None);
        assert_eq!(r.now, None);
        assert_eq!(r.done(), 2);
    }
}
