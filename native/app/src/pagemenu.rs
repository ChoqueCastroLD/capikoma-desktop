//! A page's actions, the same wherever the page is shown (the chapter's grid, the sidebar's list, the strip under the
//! page): what each item does, its words and, when it can't be chosen now, why. ui/overlays.rs draws them.

use crate::api::Stage;
use crate::state::{Cmd, Dialog, State};

/// What a page's item does.
#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    Open,
    Move,
    /// Mover a otro capítulo: this page to a chapter of the work, or a new one.
    ToChapter,
    /// Nuevo capítulo desde aquí: this page and every one after it to a new chapter (a volume split by hand).
    SplitHere,
    Insert,
    /// Agregar raw (none yet) or Reemplazar la raw.
    Raw,
    Link,
    Export,
    /// Quitar el texto of a language.
    ClearText(String),
    ClearClean,
    ClearUpscale,
    ApproveAll,
    Unapprove,
    Delete,
    /// Reemplazar en Capibara: this page, in that language, in its place in the chapter already up there.
    Replace(String),
}

/// An item: what it does, its icon, its words, why not now.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub act: Act,
    pub icon: &'static str,
    pub label: String,
    pub why: Option<String>,
}

fn item(act: Act, icon: &'static str, label: impl Into<String>, why: Option<String>) -> Option<Item> {
    Some(Item { act, icon, label: label.into(), why })
}

/// What the page has, as far as the app knows (a page of a chapter not open: everything unknown, the server answers).
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Facts {
    /// The chapter is open: what follows is known.
    pub known: bool,
    pub raw: bool,
    /// Its PSD is made.
    pub psd: bool,
    pub clean: bool,
    pub scaled: bool,
    /// The work's languages with texts on the page.
    pub texts: Vec<String>,
    /// The steps it has approved (`up`, `clean`, a language).
    pub approved: Vec<String>,
    /// Its steps an approval can take (`clean`, `up` when scaled, each language with texts).
    pub steps: Vec<String>,
    /// Pages in the chapter.
    pub pages: usize,
}

impl State {
    /// What `page` has, read from the open chapter.
    pub fn page_facts(&self, work: &str, chapter: &str, page: &str) -> Facts {
        let here = self.nav.work.as_deref() == Some(work) && self.nav.chapter.as_deref() == Some(chapter);
        let Some(c) = self.nav.pages.ready().filter(|_| here) else { return Facts::default() };
        let Some(ps) = c.pages.iter().find(|p| p.page == page) else { return Facts::default() };
        let counts = c.counts.get(page);
        let n = |g: &str| counts.and_then(|m| m.get(g)).copied();
        let langs = self.project(work).map(|p| p.langs.clone()).unwrap_or_default();
        let texts: Vec<String> = langs
            .iter()
            .filter(|l| n(&format!("lang_{l}")).map_or_else(|| ps.langs.iter().any(|x| &x.lang == *l && x.render != Stage::Missing), |k| k > 0))
            .cloned()
            .collect();
        let clean = n("clean").map_or(ps.clean != Stage::Missing, |k| k > 0) || c.waiting.get(page).copied().unwrap_or(0) > 0;
        let approved: Vec<String> = c.reviews.get(page).map(|r| r.iter().filter(|(_, v)| *v == "approved").map(|(k, _)| k.clone()).collect()).unwrap_or_default();
        let mut steps = vec!["clean".to_string()];
        if ps.scaled.is_some() {
            steps.push("up".into());
        }
        steps.extend(texts.iter().cloned());
        Facts { known: true, raw: ps.raw, psd: ps.mask, clean, scaled: ps.scaled.is_some(), texts, approved, steps, pages: c.pages.len() }
    }

    /// Why nothing can change `page` now: the AI at work on it, or it's the page open here (only for Eliminar).
    pub fn page_busy(&self, work: &str, chapter: &str, page: &str) -> Option<String> {
        let working = self.jobs.active.values().any(|j| j.project == work && j.chapter == chapter && j.page == page);
        working.then(|| "Hay un trabajo en curso en esta página: espera a que termine o detenlo en Trabajos".to_string())
    }

    /// The page's menu: the same in the chapter's grid, the sidebar's list and the strip under the page (None between
    /// groups).
    pub fn page_items(&self, work: &str, chapter: &str, page: &str) -> Vec<Option<Item>> {
        let f = self.page_facts(work, chapter, page);
        let busy = self.page_busy(work, chapter, page);
        let unknown = !f.known;
        let at_it = self.screen == crate::state::Screen::Page
            && self.nav.work.as_deref() == Some(work)
            && self.nav.chapter.as_deref() == Some(chapter)
            && self.open_page().is_some_and(|p| p.page == page);
        let no_psd = (f.known && !f.psd).then(|| "La página todavía no tiene su PSD: espera a que se prepare".to_string());
        let why_off = |has: bool, none: &str| busy.clone().or(no_psd.clone()).or((!unknown && !has).then(|| none.to_string()));
        let mut v = vec![
            item(Act::Open, "book-open", "Abrir", None),
            item(
                Act::Move,
                "move-vertical",
                "Mover…",
                if !self.nav_here(work, chapter) {
                    Some("Abre el capítulo para cambiar el orden de sus páginas".to_string())
                } else if f.pages < 2 {
                    Some("Es la única página del capítulo".to_string())
                } else {
                    None
                },
            ),
            item(Act::ToChapter, "folder-input", "Mover a otro capítulo…", busy.clone()),
            item(
                Act::SplitHere,
                "folder-plus",
                "Nuevo capítulo desde aquí…",
                if !self.nav_here(work, chapter) { Some("Abre el capítulo para partirlo".to_string()) } else { busy.clone() },
            ),
            item(Act::Insert, "plus", "Insertar páginas después", None),
            item(Act::Raw, "file-up", if f.known && !f.raw { "Agregar raw…" } else { "Reemplazar la raw…" }, busy.clone()),
            None,
            item(Act::Link, "link", "Copiar enlace", None),
            item(Act::Export, "download", "Exportar esta página", crate::export::UNAVAILABLE.map(str::to_string)),
            None,
        ];
        // (whom Capibara lets upload chapters: the page again in a chapter already up there, one per language)
        if self.may_publish(work) {
            let langs = self.project(work).map(|p| p.langs.clone()).unwrap_or_default();
            let many = langs.len() > 1;
            for l in langs {
                let words = if many { format!("Reemplazar en Capibara ({})", l.to_uppercase()) } else { "Reemplazar en Capibara".to_string() };
                v.push(item(Act::Replace(l), "cloud", words, None));
            }
            v.push(None);
        }
        // (Quitar el texto, one per language when the work has several with texts)
        let langs: Vec<String> = if unknown { self.project(work).map(|p| p.langs.clone()).unwrap_or_default() } else { f.texts.clone() };
        if langs.len() > 1 {
            for l in &langs {
                v.push(item(Act::ClearText(l.clone()), "type", format!("Quitar el texto ({})", l.to_uppercase()), why_off(true, "")));
            }
        } else {
            let l = langs.first().cloned().or_else(|| self.project(work).map(|p| p.base_lang.clone())).unwrap_or_else(|| "es".into());
            v.push(item(Act::ClearText(l), "type", "Quitar el texto", why_off(!langs.is_empty(), "La página no tiene textos")));
        }
        v.push(item(Act::ClearClean, "eraser", "Quitar la limpieza", why_off(f.clean, "La página no tiene limpieza")));
        v.push(item(Act::ClearUpscale, "minimize-2", "Quitar el escalado", why_off(f.scaled, "La página está al tamaño de la raw")));
        v.push(None);
        let to_approve = f.steps.iter().any(|s| !f.approved.contains(s));
        v.push(item(Act::ApproveAll, "badge-check", "Aprobar todo", (!unknown && !to_approve).then(|| "Ya está todo aprobado".to_string())));
        v.push(item(Act::Unapprove, "circle-x", "Quitar las aprobaciones", (!unknown && f.approved.is_empty()).then(|| "No tiene aprobaciones".to_string())));
        v.push(None);
        let del = if at_it { Some("Es la página abierta: elimínala desde la pantalla del capítulo".to_string()) } else { busy };
        v.push(item(Act::Delete, "trash-2", "Eliminar", del));
        v
    }

    /// The chapter is open (its pages read), so its order can change from here.
    fn nav_here(&self, work: &str, chapter: &str) -> bool {
        self.nav.work.as_deref() == Some(work) && self.nav.chapter.as_deref() == Some(chapter) && self.nav.pages.ready().is_some()
    }
}

/// Where Mover puts the page.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Where {
    Before,
    After,
    At,
}

/// A page's question (Quitar…, Reemplazar la raw, Eliminar) or Mover's choice.
#[derive(Debug, Clone, PartialEq)]
pub struct Ask {
    pub work: String,
    pub chapter: String,
    pub page: String,
    pub act: Act,
    /// Mover: before or after `other`, or at `pos` (typed, 1-based).
    pub how: Where,
    pub other: String,
    pub pos: String,
    pub err: String,
    /// Reemplazar la raw with an image dropped on the page's tile (None: picked after the question).
    pub file: Option<crate::platform::Dropped>,
}

impl State {
    /// A page's item chosen (`Copiar enlace` is the menu's own: it needs the clipboard).
    pub fn page_act(&mut self, work: &str, chapter: &str, page: &str, act: &Act) -> Vec<Cmd> {
        let ask = |act: Act, other: String, pos: String| {
            Dialog::Page(Box::new(Ask {
                work: work.into(),
                chapter: chapter.into(),
                page: page.into(),
                act,
                how: Where::After,
                other,
                pos,
                err: String::new(),
                file: None,
            }))
        };
        match act {
            Act::Open => self.go(work, chapter, page),
            Act::Insert => self.add_pages(work, chapter, Some(page.to_string()), None),
            Act::Export => self.ask_export(work, chapter, Some(page)),
            Act::Replace(lang) => {
                let query = vec![("p", work.to_string()), ("ch", chapter.to_string()), ("lang", lang.clone()), ("pg", page.to_string())];
                vec![Cmd::Publish { call: crate::publish::Call::Replace(page.to_string()), query, body: serde_json::json!({}) }]
            }
            Act::Link => vec![],
            Act::Move => {
                let names: Vec<String> = self.nav.pages.ready().map(|c| c.pages.iter().map(|p| p.page.clone()).collect()).unwrap_or_default();
                let at = names.iter().position(|p| p == page).unwrap_or(0);
                let other = names.iter().find(|p| *p != page).cloned().unwrap_or_default();
                self.dialog = Some(ask(Act::Move, other, (at + 1).to_string()));
                vec![]
            }
            Act::Raw if self.page_facts(work, chapter, page).known && !self.page_facts(work, chapter, page).raw => {
                vec![Cmd::PageRaw { p: work.into(), ch: chapter.into(), pg: page.into(), file: None }]
            }
            Act::ApproveAll | Act::Unapprove => {
                let f = self.page_facts(work, chapter, page);
                let on = *act == Act::ApproveAll;
                let steps: Vec<String> = if !f.known {
                    let langs = self.project(work).map(|p| p.langs.clone()).unwrap_or_default();
                    ["clean".to_string(), "up".to_string()].into_iter().chain(langs).collect()
                } else if on {
                    f.steps.iter().filter(|s| !f.approved.contains(s)).cloned().collect()
                } else {
                    f.approved.clone()
                };
                self.toast(if on { format!("{page}: todo aprobado") } else { format!("{page}: sin aprobaciones") }, false);
                steps.into_iter().map(|rev| Cmd::Review { p: work.into(), ch: chapter.into(), pg: page.into(), rev, approved: on }).collect()
            }
            Act::ToChapter | Act::SplitHere => {
                self.dialog = Some(ask(act.clone(), String::new(), String::new()));
                vec![]
            }
            Act::Raw | Act::ClearText(_) | Act::ClearClean | Act::ClearUpscale | Act::Delete => {
                self.dialog = Some(ask(act.clone(), String::new(), String::new()));
                vec![]
            }
        }
    }

    /// An image dropped on a page's tile: its raw, asked first when it replaces one.
    pub fn page_raw_from(&mut self, work: &str, chapter: &str, page: &str, file: crate::platform::Dropped) -> Vec<Cmd> {
        let f = self.page_facts(work, chapter, page);
        if let Some(why) = self.page_busy(work, chapter, page) {
            self.toast(why, true);
            return vec![];
        }
        if f.known && !f.raw {
            return vec![Cmd::PageRaw { p: work.into(), ch: chapter.into(), pg: page.into(), file: Some(file) }];
        }
        self.menu = None;
        self.dialog = Some(Dialog::Page(Box::new(Ask {
            work: work.into(),
            chapter: chapter.into(),
            page: page.into(),
            act: Act::Raw,
            how: Where::After,
            other: String::new(),
            pos: String::new(),
            err: String::new(),
            file: Some(file),
        })));
        vec![]
    }

    /// A page's question answered.
    pub(crate) fn page_confirm(&mut self) -> Vec<Cmd> {
        let Some(Dialog::Page(a)) = &mut self.dialog else { return vec![] };
        let (p, ch, pg) = (a.work.clone(), a.chapter.clone(), a.page.clone());
        let clear = |what: &str, lang: &str| vec![Cmd::PageClear { p: p.clone(), ch: ch.clone(), pg: pg.clone(), what: what.into(), lang: lang.into() }];
        let cmds = match a.act.clone() {
            Act::Move => {
                let names: Vec<String> = self.nav.pages.ready().map(|c| c.pages.iter().map(|p| p.page.clone()).collect()).unwrap_or_default();
                let rest: Vec<&String> = names.iter().filter(|x| **x != pg).collect();
                let to = match a.how {
                    Where::At => match a.pos.trim().parse::<usize>() {
                        Ok(n) if (1..=names.len()).contains(&n) => n,
                        _ => {
                            a.err = format!("Escribe un número del 1 al {}.", names.len());
                            return vec![];
                        }
                    },
                    Where::Before | Where::After => match rest.iter().position(|x| **x == a.other) {
                        Some(i) => i + 1 + usize::from(a.how == Where::After),
                        None => {
                            a.err = "Elige la página.".into();
                            return vec![];
                        }
                    },
                };
                self.dialog = None;
                return self.order_pages(moved_order(&names, &pg, to));
            }
            Act::ToChapter | Act::SplitHere => {
                let to = a.other.trim().trim_matches('/').to_string();
                if to.is_empty() || to == ch {
                    a.err = "Escribe el capítulo al que van.".into();
                    return vec![];
                }
                // (from this page to the chapter's end, in its order)
                let pages = if a.act == Act::SplitHere {
                    let names: Vec<String> = self.nav.pages.ready().map(|c| c.pages.iter().map(|p| p.page.clone()).collect()).unwrap_or_default();
                    names.iter().skip_while(|x| **x != pg).cloned().collect()
                } else {
                    vec![pg.clone()]
                };
                self.dialog = None;
                return vec![Cmd::Org(crate::organize::Call::MovePages { work: p, chapter: ch, pages, to })];
            }
            Act::ClearText(l) => clear("text", &l),
            Act::ClearClean => clear("clean", ""),
            Act::ClearUpscale => clear("upscale", ""),
            Act::Raw => vec![Cmd::PageRaw { p, ch, pg, file: a.file.clone() }],
            Act::Delete => {
                self.dialog = None;
                self.delete_page_later(&p, &ch, &pg);
                return vec![];
            }
            _ => vec![],
        };
        self.dialog = None;
        cmds
    }
}

/// What a page's question says before its action: its title, its words and its button.
pub fn asked(act: &Act, page: &str) -> (String, String, &'static str) {
    let back = "Lo que tiene ahora queda en Versiones: desde ahí se recupera.";
    match act {
        Act::ClearText(l) => (
            format!("Quitar el texto ({})", l.to_uppercase()),
            format!("Los textos en {} de {page} se quitan; el guion queda, sin colocar. {back}", crate::rules::lang_name(l)),
            "Quitar",
        ),
        Act::ClearClean => ("Quitar la limpieza".into(), format!("La limpieza de {page} se quita y la página vuelve a mostrar la raw. {back}"), "Quitar"),
        Act::ClearUpscale => (
            "Quitar el escalado".into(),
            format!("{page} vuelve al tamaño de la raw, con sus textos y su limpieza a esa escala. {back}"),
            "Quitar",
        ),
        Act::Raw => (
            "Reemplazar la raw".into(),
            format!("La imagen elegida pasa a ser la raw de {page} y la base de la página. {back}"),
            "Reemplazar",
        ),
        Act::Delete => ("Eliminar la página".into(), format!("{page} va a la papelera del servidor."), "Eliminar"),
        _ => (String::new(), String::new(), ""),
    }
}

/// Where a page lands (1 to `n`) when it goes before or after the page at `at` (1-based), or at the position typed.
pub fn moved_order(pages: &[String], page: &str, to: usize) -> Vec<String> {
    let mut v: Vec<String> = pages.iter().filter(|p| *p != page).cloned().collect();
    if v.len() == pages.len() {
        return pages.to_vec();
    }
    v.insert(to.saturating_sub(1).min(v.len()), page.to_string());
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::{Chapter, LangStatus, PageStatus, Scaled};
    use crate::state::{Load, Screen};

    fn page(p: &str) -> PageStatus {
        PageStatus { page: p.into(), raw: true, mask: true, clean: Stage::Missing, up: Stage::Missing, langs: vec![], stamp: 1, scaled: None }
    }

    /// Chapter c1 of work w (es and en) open: p1 bare, p2 cleaned with Spanish texts and scaled, p3 with no raw.
    fn on_chapter() -> State {
        let mut s = State { screen: Screen::Library, ..State::default() };
        s.lib.insert("w".into(), Load::Ready(serde_json::from_value(serde_json::json!({"id": "w", "langs": ["es", "en"], "base_lang": "es"})).unwrap()));
        s.nav.work = Some("w".into());
        s.nav.chapter = Some("c1".into());
        let mut p2 = page("p2");
        p2.clean = Stage::Ok;
        p2.langs = vec![LangStatus { lang: "es".into(), render: Stage::Ok }];
        p2.scaled = Some(serde_json::from_value::<Scaled>(serde_json::json!({"from": "raw", "times": 2.0})).unwrap());
        let p3 = PageStatus { raw: false, ..page("p3") };
        let mut c = Chapter { pages: vec![page("p1"), p2, p3], ..Default::default() };
        c.reviews.insert("p2".into(), [("clean".to_string(), "approved".to_string())].into_iter().collect());
        s.nav.pages = Load::Ready(c);
        s
    }

    fn row(s: &State, page: &str, label: &str) -> Item {
        s.page_items("w", "c1", page).into_iter().flatten().find(|i| i.label == label).unwrap_or_else(|| panic!("no {label} on {page}"))
    }

    #[test]
    fn every_item_off_says_why() {
        let s = on_chapter();
        for pg in ["p1", "p2", "p3", "elsewhere"] {
            for i in s.page_items("w", "c1", pg).into_iter().flatten() {
                assert!(i.why.as_deref().is_none_or(|w| !w.trim().is_empty()), "{pg}: {} off with no reason", i.label);
            }
        }
        // (a bare page: nothing to take off, nothing to unapprove)
        assert_eq!(row(&s, "p1", "Quitar el texto").why.as_deref(), Some("La página no tiene textos"));
        assert_eq!(row(&s, "p1", "Quitar la limpieza").why.as_deref(), Some("La página no tiene limpieza"));
        assert_eq!(row(&s, "p1", "Quitar el escalado").why.as_deref(), Some("La página está al tamaño de la raw"));
        assert_eq!(row(&s, "p1", "Quitar las aprobaciones").why.as_deref(), Some("No tiene aprobaciones"));
        assert!(row(&s, "p1", "Eliminar").why.is_none(), "the grid's Eliminar is on");
        assert!(row(&s, "p1", "Mover…").why.is_none());
        // (p2 has them all)
        for l in ["Quitar el texto", "Quitar la limpieza", "Quitar el escalado", "Aprobar todo", "Quitar las aprobaciones"] {
            assert!(row(&s, "p2", l).why.is_none(), "p2 {l}");
        }
        assert_eq!(row(&s, "p2", "Quitar el texto").act, Act::ClearText("es".into()));
        // (no raw: Agregar raw; with one: Reemplazar la raw)
        assert_eq!(row(&s, "p3", "Agregar raw…").act, Act::Raw);
        assert_eq!(row(&s, "p1", "Reemplazar la raw…").act, Act::Raw);
    }

    #[test]
    fn the_ai_at_work_or_the_open_page_says_so() {
        let mut s = on_chapter();
        s.jobs.active.insert(7, serde_json::from_value(serde_json::json!({"id": 7, "project": "w", "chapter": "c1", "page": "p2", "state": "queued"})).unwrap());
        let why = row(&s, "p2", "Eliminar").why.unwrap();
        assert!(why.contains("Trabajos"), "{why}");
        assert_eq!(row(&s, "p2", "Quitar la limpieza").why.as_deref(), Some(why.as_str()));
        assert!(row(&s, "p1", "Eliminar").why.is_none(), "only that page");
        s.screen = Screen::Page;
        s.nav.page = Some(0);
        assert!(row(&s, "p1", "Eliminar").why.unwrap().contains("página abierta"));
    }

    #[test]
    fn several_languages_one_item_each() {
        let mut s = on_chapter();
        if let Load::Ready(c) = &mut s.nav.pages {
            c.pages[1].langs.push(LangStatus { lang: "en".into(), render: Stage::Ok });
        }
        let labels: Vec<String> = s.page_items("w", "c1", "p2").into_iter().flatten().map(|i| i.label).filter(|l| l.starts_with("Quitar el texto")).collect();
        assert_eq!(labels, ["Quitar el texto (ES)", "Quitar el texto (EN)"]);
    }

    #[test]
    fn the_actions_ask_once_and_send_one_call() {
        let mut s = on_chapter();
        assert!(s.page_act("w", "c1", "p2", &Act::ClearClean).is_empty(), "asked first");
        assert!(matches!(&s.dialog, Some(Dialog::Page(a)) if a.act == Act::ClearClean));
        let cmds = s.confirm();
        assert!(matches!(&cmds[..], [Cmd::PageClear { pg, what, .. }] if pg == "p2" && what == "clean"), "{cmds:?}");
        assert!(s.dialog.is_none());
        s.page_act("w", "c1", "p2", &Act::ClearText("es".into()));
        assert!(matches!(&s.confirm()[..], [Cmd::PageClear { what, lang, .. }] if what == "text" && lang == "es"));
        s.page_act("w", "c1", "p2", &Act::ClearUpscale);
        assert!(matches!(&s.confirm()[..], [Cmd::PageClear { what, .. }] if what == "upscale"));
        // (Agregar raw picks at once; Reemplazar asks first)
        assert!(matches!(&s.page_act("w", "c1", "p3", &Act::Raw)[..], [Cmd::PageRaw { pg, file: None, .. }] if pg == "p3"));
        assert!(s.page_act("w", "c1", "p1", &Act::Raw).is_empty());
        assert!(matches!(&s.confirm()[..], [Cmd::PageRaw { pg, .. }] if pg == "p1"));
        // (Aprobar todo: the steps not approved; Quitar las aprobaciones: the ones that are)
        let rev = |c: &[Cmd]| c.iter().map(|c| match c { Cmd::Review { rev, approved, .. } => (rev.clone(), *approved), _ => panic!() }).collect::<Vec<_>>();
        assert_eq!(rev(&s.page_act("w", "c1", "p2", &Act::ApproveAll)), [("up".to_string(), true), ("es".to_string(), true)]);
        assert_eq!(rev(&s.page_act("w", "c1", "p2", &Act::Unapprove)), [("clean".to_string(), false)]);
        // (Eliminar asks, then goes as before: with its Deshacer)
        s.page_act("w", "c1", "p1", &Act::Delete);
        assert!(s.confirm().is_empty());
        assert!(s.toasts.last().unwrap().undo.is_some());
    }

    #[test]
    fn a_page_and_those_after_it_go_to_a_new_chapter() {
        let mut s = on_chapter();
        let pages: Vec<String> = s.nav.pages.ready().unwrap().pages.iter().map(|p| p.page.clone()).collect();
        let at = pages[1].clone();
        assert!(s.page_act("w", "c1", &at, &Act::SplitHere).is_empty());
        assert!(s.page_confirm().is_empty(), "no chapter written: asked");
        let Some(Dialog::Page(a)) = &mut s.dialog else { panic!("the question stays") };
        assert!(!a.err.is_empty());
        a.other = "c2".into();
        let c = s.page_confirm();
        assert_eq!(c, vec![Cmd::Org(crate::organize::Call::MovePages { work: "w".into(), chapter: "c1".into(), pages: pages[1..].to_vec(), to: "c2".into() })]);
        // (one page alone, to a chapter that exists)
        s.page_act("w", "c1", &at, &Act::ToChapter);
        if let Some(Dialog::Page(a)) = &mut s.dialog {
            a.other = "c3".into();
        }
        assert_eq!(s.page_confirm(), vec![Cmd::Org(crate::organize::Call::MovePages { work: "w".into(), chapter: "c1".into(), pages: vec![at], to: "c3".into() })]);
    }

    #[test]
    fn mover_before_after_or_at() {
        let mut s = on_chapter();
        let order = |s: &State| s.nav.pages.ready().unwrap().pages.iter().map(|p| p.page.clone()).collect::<Vec<_>>();
        s.page_act("w", "c1", "p1", &Act::Move);
        if let Some(Dialog::Page(a)) = &mut s.dialog {
            assert_eq!((a.pos.as_str(), a.other.as_str()), ("1", "p2"));
            a.how = Where::After;
            a.other = "p3".into();
        }
        assert!(matches!(&s.confirm()[..], [Cmd::Org(_)]));
        assert_eq!(order(&s), ["p2", "p3", "p1"]);
        s.page_act("w", "c1", "p1", &Act::Move);
        if let Some(Dialog::Page(a)) = &mut s.dialog {
            a.how = Where::Before;
            a.other = "p2".into();
        }
        s.confirm();
        assert_eq!(order(&s), ["p1", "p2", "p3"]);
        s.page_act("w", "c1", "p3", &Act::Move);
        if let Some(Dialog::Page(a)) = &mut s.dialog {
            a.how = Where::At;
            a.pos = "9".into();
        }
        assert!(s.confirm().is_empty(), "out of range");
        assert!(matches!(&s.dialog, Some(Dialog::Page(a)) if a.err.contains("1 al 3")));
        if let Some(Dialog::Page(a)) = &mut s.dialog {
            a.pos = "2".into();
        }
        s.confirm();
        assert_eq!(order(&s), ["p1", "p3", "p2"]);
    }

    fn names(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn a_page_goes_to_the_place_asked() {
        let p = names(&["p1", "p2", "p3", "p4"]);
        assert_eq!(moved_order(&p, "p4", 1), names(&["p4", "p1", "p2", "p3"]));
        assert_eq!(moved_order(&p, "p1", 3), names(&["p2", "p3", "p1", "p4"]));
        assert_eq!(moved_order(&p, "p1", 99), names(&["p2", "p3", "p4", "p1"]), "past the end: last");
        assert_eq!(moved_order(&p, "p2", 0), names(&["p2", "p1", "p3", "p4"]), "0: first");
        assert_eq!(moved_order(&p, "x", 1), p, "not in the chapter: as it was");
    }
}
