//! A work's list and a chapter's pages, as the library screens keep them: the search and Por hacer, the keyboard, what is
//! being dragged, the chapter's pages reordered, removed (with Deshacer: the server is asked when its toast leaves) or
//! added, and files dropped on the window sent where the screen says. No drawing here.

use web_time::{Duration, Instant};

use crate::api::{Client, Res};
use crate::library;
use crate::platform::{self, Dropped};
use crate::state::{Cmd, Dialog, Load, Msg, Screen, State};

/// How long Deshacer stays on a page removed.
pub const UNDO_FOR: Duration = Duration::from_secs(7);

/// A chapter or a folder being dragged in a work's list, and the folder under the pointer.
#[derive(Debug, Clone, PartialEq)]
pub struct RowDrag {
    pub path: String,
    pub folder: bool,
    pub into: Option<String>,
}

/// A page being dragged among its chapter's, and the position it would take.
#[derive(Debug, Clone, PartialEq)]
pub struct PageDrag {
    pub page: String,
    pub slot: usize,
}

/// A page removed that can still be taken back.
#[derive(Debug, Clone, PartialEq)]
pub struct Going {
    pub id: u64,
    pub work: String,
    pub chapter: String,
    pub page: String,
    pub until: Instant,
    /// The server was asked: hidden until it answers.
    pub sent: bool,
}

/// What goes when its Deshacer leaves, besides a page.
#[derive(Debug, Clone, PartialEq)]
pub enum Later {
    Note { p: String, id: String },
    Fragment { p: String, ch: String, pg: String, name: String },
}

impl Later {
    pub fn cmd(self) -> Cmd {
        match self {
            Later::Note { p, id } => Cmd::Flow(crate::app::FlowCmd::DelNote { p, id }),
            Later::Fragment { p, ch, pg, name } => Cmd::Edit { p, ch, pg, ops: serde_json::json!([{"op": "delete", "group": "clean", "name": name}]) },
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Shelf {
    /// The work the search and Por hacer belong to (another work starts without them).
    pub of: Option<String>,
    pub todo: bool,
    pub q: String,
    /// The row of the work's list the arrows are on.
    pub row: Option<usize>,
    /// The page of the chapter's grid the arrows are on.
    pub tile: Option<usize>,
    pub drag: Option<RowDrag>,
    pub page_drag: Option<PageDrag>,
    pub going: Vec<Going>,
    /// Comments and fragments going, each with its Deshacer's id and until when.
    pub later: Vec<(u64, Instant, Later)>,
    next: u64,
    /// Pages going up to the chapter: done and how many.
    pub adding: Option<(usize, usize)>,
    /// Files dropped, taken in the frame after the last one arrives.
    pub drops: Vec<Dropped>,
    /// The page whose tile (the grid's, the strip's) files are held over now: one image dropped there is its raw.
    pub over_tile: Option<(String, String, String)>,
}

/// A call of the chapter's screen.
#[derive(Debug, Clone, PartialEq)]
pub enum Call {
    Order {
        work: String,
        chapter: String,
        pages: Vec<String>,
    },
    DeletePage {
        id: u64,
        work: String,
        chapter: String,
        page: String,
    },
    /// Pages to another chapter of the work (a new one when it doesn't exist).
    MovePages {
        work: String,
        chapter: String,
        pages: Vec<String>,
        to: String,
    },
    /// Images added to a chapter with `pages`, after page `after` (else at the end): the ones dropped, else picked now.
    AddPages {
        work: String,
        chapter: String,
        pages: Vec<String>,
        after: Option<String>,
        files: Option<Vec<Dropped>>,
    },
}

#[derive(Debug)]
pub enum Answer {
    Ordered {
        work: String,
        chapter: String,
        r: Res<()>,
    },
    PageDeleted {
        id: u64,
        work: String,
        chapter: String,
        r: Res<()>,
    },
    /// Pages moved to chapter `to`, or why not.
    Moved {
        work: String,
        chapter: String,
        to: String,
        r: Res<Vec<String>>,
    },
    /// How many went up so far, of how many.
    Adding(usize, usize),
    /// The pages added (0: nothing picked), or why they weren't.
    Added {
        work: String,
        chapter: String,
        r: Result<usize, String>,
    },
}

/// Makes a call; the answers come back as messages.
pub async fn run(c: Client, call: Call, send: impl Fn(Msg) + Clone + 'static) {
    match call {
        Call::Order { work, chapter, pages } => {
            let r = c.chapter_order(&work, &chapter, &pages).await;
            send(Msg::Org(Answer::Ordered { work, chapter, r }));
        }
        Call::MovePages { work, chapter, pages, to } => {
            let r = c.move_pages(&work, &chapter, &pages, &to).await;
            send(Msg::Org(Answer::Moved { work, chapter, to, r }));
        }
        Call::DeletePage { id, work, chapter, page } => {
            let r = c.delete_page(&work, &chapter, &page).await;
            send(Msg::Org(Answer::PageDeleted { id, work, chapter, r }));
        }
        Call::AddPages { work, chapter, pages, after, files } => {
            let got = match files {
                Some(f) => platform::dropped(f).await.0,
                None => platform::pick_images().await,
            };
            let r = add_pages(&c, &work, &chapter, &pages, after.as_deref(), got, &send).await;
            send(Msg::Org(Answer::Added { work, chapter, r }));
        }
    }
}

/// The images up, one after another, each named after its file, then put where they go in its order.
async fn add_pages(
    c: &Client,
    work: &str,
    chapter: &str,
    pages: &[String],
    after: Option<&str>,
    got: Vec<(library::Picked, platform::Source)>,
    send: &impl Fn(Msg),
) -> Result<usize, String> {
    // (what can't go up is said before anything is sent)
    let mut ignored = vec![];
    let got = library::fit_to_upload(got, &mut ignored);
    if let Some(why) = ignored.first() {
        return Err(format!("{why}. No se subió nada."));
    }
    let items: Vec<library::Picked> = got.iter().map(|(p, _)| p.clone()).collect();
    let named = library::added_names(pages, &items);
    let (mut done, mut failed) = (vec![], None);
    for (i, name) in &named {
        send(Msg::Org(Answer::Adding(done.len(), named.len())));
        // (the server has the last word on a name: someone else's page may have taken it meanwhile)
        match crate::app::put_source(c, work, chapter, name, &got[*i].1).await {
            Ok(n) => done.push(n),
            // (the one that didn't go, by its name and why; what went before it stays, in its place)
            Err(e) => {
                failed = Some(format!("{}: {e}", items[*i].name()));
                break;
            }
        }
    }
    if !done.is_empty() {
        c.chapter_order(work, chapter, &library::with_inserted(pages, &done, after)).await.map_err(|e| e.to_string())?;
    }
    match failed {
        Some(why) if done.is_empty() => Err(why),
        Some(why) => Err(format!("{why} Antes de esa subieron {}.", done.len())),
        None => Ok(done.len()),
    }
}

/// Where files dropped now go.
#[derive(Debug, Clone, PartialEq)]
pub enum DropTo {
    /// Signed out, or something over the screen that takes no files.
    Nowhere,
    /// Nueva obra, or Añadir capítulo, is open.
    Dialog,
    NewWork,
    Chapter(String),
    /// A chapter on screen: images are its pages (after the page open), anything else a new chapter of its work.
    Pages {
        work: String,
        chapter: String,
        after: Option<String>,
    },
}

impl State {
    pub fn drop_to(&self) -> DropTo {
        if !self.signed_in() || self.config.is_some() || self.finder.is_some() {
            return DropTo::Nowhere;
        }
        match &self.dialog {
            Some(Dialog::NewWork(f)) if f.upload.is_none() && !f.picking => return DropTo::Dialog,
            Some(_) => return DropTo::Nowhere,
            None => {}
        }
        let (Some(work), true) = (self.nav.work.clone(), matches!(self.screen, Screen::Library | Screen::Page)) else { return DropTo::NewWork };
        match (self.nav.chapter.clone(), &self.nav.pages) {
            (Some(chapter), Load::Ready(_)) => {
                let after = self.open_page().filter(|_| self.screen == Screen::Page).map(|p| p.page.clone());
                DropTo::Pages { work, chapter, after }
            }
            _ => DropTo::Chapter(work),
        }
    }

    /// What the window says while files are held over it.
    pub fn drop_words(&self) -> Option<String> {
        if let (Some((_, _, page)), DropTo::Pages { .. }) = (&self.shelf.over_tile, self.drop_to()) {
            return Some(format!("Suelta una imagen para que sea la raw de {page}"));
        }
        match self.drop_to() {
            DropTo::Nowhere => None,
            DropTo::Dialog => Some("Suelta para usar estos archivos".into()),
            DropTo::NewWork => Some("Suelta para crear una obra con estos archivos".into()),
            DropTo::Chapter(w) => Some(format!("Suelta para añadir capítulos a {}", self.title(&w))),
            DropTo::Pages { chapter, .. } => {
                Some(format!("Suelta imágenes para añadirlas a {}: una carpeta, un ZIP o un CBZ es un capítulo nuevo", library::leaf(&chapter)))
            }
        }
    }

    /// Files dropped on the window: the same path as Nueva obra and Añadir capítulo; images on a chapter are its pages.
    pub fn dropped(&mut self, files: Vec<Dropped>) -> Vec<Cmd> {
        if files.is_empty() {
            return vec![];
        }
        let mut cmds = vec![];
        // (one image on a page's tile: that page's raw)
        if let (Some((work, chapter, page)), DropTo::Pages { .. }, [f]) = (self.shelf.over_tile.take(), self.drop_to(), &files[..])
            && library::is_image(&f.name)
        {
            return self.page_raw_from(&work, &chapter, &page, f.clone());
        }
        match self.drop_to() {
            DropTo::Nowhere => return vec![],
            DropTo::Dialog => {}
            DropTo::NewWork => {
                self.go_library();
                self.new_work();
            }
            DropTo::Pages { work, chapter, after } if files.iter().all(|f| library::is_image(&f.name)) => {
                return self.add_pages(&work, &chapter, after, Some(files));
            }
            DropTo::Pages { work, .. } | DropTo::Chapter(work) => cmds = self.add_chapter(&work),
        }
        self.menu = None;
        if let Some(Dialog::NewWork(f)) = &mut self.dialog {
            f.picking = true;
        }
        cmds.push(Cmd::Dropped(files));
        cmds
    }

    /// Images added to a chapter: picked now (`files` None) or dropped.
    pub fn add_pages(&mut self, work: &str, chapter: &str, after: Option<String>, files: Option<Vec<Dropped>>) -> Vec<Cmd> {
        if self.shelf.adding.is_some() {
            self.toast("Espera a que terminen de subir las páginas de antes", true);
            return vec![];
        }
        let pages = self.page_names(work, chapter);
        if files.is_some() {
            self.shelf.adding = Some((0, 0));
        }
        vec![Cmd::Org(Call::AddPages { work: work.into(), chapter: chapter.into(), pages, after, files })]
    }

    /// A chapter's pages as last read.
    fn page_names(&self, work: &str, chapter: &str) -> Vec<String> {
        let open = self.nav.pages.ready().filter(|_| self.nav.work.as_deref() == Some(work) && self.nav.chapter.as_deref() == Some(chapter));
        open.or_else(|| self.pages.get(&(work.to_string(), chapter.to_string()))).map(|c| c.pages.iter().map(|p| p.page.clone()).collect()).unwrap_or_default()
    }

    /// The pages of the chapter on screen, without the ones on their way out.
    pub fn shown_pages(&self) -> Vec<crate::api::PageStatus> {
        let (Some(w), Some(ch), Some(c)) = (&self.nav.work, &self.nav.chapter, self.nav.pages.ready()) else { return vec![] };
        c.pages.iter().filter(|p| !self.page_gone(w, ch, &p.page)).cloned().collect()
    }

    /// The pages of the chapter on screen put in this order (`shown`: the ones the person sees): on screen at once.
    pub fn order_pages(&mut self, shown: Vec<String>) -> Vec<Cmd> {
        let (Some(work), Some(chapter)) = (self.nav.work.clone(), self.nav.chapter.clone()) else { return vec![] };
        let Load::Ready(c) = &mut self.nav.pages else { return vec![] };
        let all: Vec<String> = c.pages.iter().map(|p| p.page.clone()).collect();
        let pages = library::with_hidden(&all, &shown);
        if pages == all {
            return vec![];
        }
        c.pages.sort_by_key(|p| pages.iter().position(|x| *x == p.page));
        vec![Cmd::Org(Call::Order { work, chapter, pages })]
    }

    /// A page goes from the screen at once; the server is asked when its Deshacer leaves.
    pub fn delete_page_later(&mut self, work: &str, chapter: &str, page: &str) {
        self.shelf.next += 1;
        let id = self.shelf.next;
        self.shelf.going.push(Going { id, work: work.into(), chapter: chapter.into(), page: page.into(), until: Instant::now() + UNDO_FOR, sent: false });
        self.toast(format!("{page} eliminada"), false);
        if let Some(t) = self.toasts.last_mut() {
            t.undo = Some(id);
        }
    }

    /// A comment or a fragment's cleaning goes from the screen at once; the server is asked when its Deshacer leaves.
    pub fn delete_later(&mut self, said: String, what: Later) {
        self.shelf.next += 1;
        let id = self.shelf.next;
        self.shelf.later.push((id, Instant::now() + UNDO_FOR, what));
        self.toast(said, false);
        if let Some(t) = self.toasts.last_mut() {
            t.undo = Some(id);
        }
    }

    pub fn note_going(&self, note: &str) -> bool {
        self.shelf.later.iter().any(|(_, _, w)| matches!(w, Later::Note { id, .. } if id == note))
    }

    pub fn fragment_going(&self, key: &str, name: &str) -> bool {
        self.shelf.later.iter().any(|(_, _, w)| matches!(w, Later::Fragment { p, ch, pg, name: n } if n == name && format!("{p}/{ch}/{pg}") == key))
    }

    /// The app closes: what was still waiting for its Deshacer to run out.
    pub fn later_going(&mut self) -> Vec<Later> {
        self.shelf.later.drain(..).map(|(_, _, w)| w).collect()
    }

    /// Deshacer: the page is back where it was; a comment or a fragment stays.
    pub fn undo(&mut self, id: u64) {
        self.shelf.going.retain(|g| g.id != id || g.sent);
        self.shelf.later.retain(|(i, _, _)| *i != id);
        self.toasts.retain(|t| t.undo != Some(id));
        if let Some((_, version)) = self.pg.guion.undo.take_if(|(x, _)| *x == id) {
            self.pg.guion.undo_now = Some(version);
        }
        if let Some((_, work, list)) = self.pg.tag_gone.take_if(|(x, _, _)| *x == id) {
            self.pg.tags = Some((work, list));
            self.pg.tags_restored = true;
        }
    }

    /// A toast with Deshacer: -> its id, for `undo`.
    pub fn undo_toast(&mut self, said: String) -> u64 {
        self.shelf.next += 1;
        let id = self.shelf.next;
        self.toast(said, false);
        if let Some(t) = self.toasts.last_mut() {
            t.undo = Some(id);
        }
        id
    }

    /// A tag left the work's list: its toast's Deshacer brings the list back.
    pub fn tag_deleted(&mut self, name: &str, work: &str, before: Vec<crate::api::Tag>) {
        self.shelf.next += 1;
        let id = self.shelf.next;
        self.pg.tag_gone = Some((id, work.to_string(), before));
        self.toast(format!("Etiqueta {name} eliminada"), false);
        if let Some(t) = self.toasts.last_mut() {
            t.undo = Some(id);
        }
    }

    pub fn page_gone(&self, work: &str, chapter: &str, page: &str) -> bool {
        self.shelf.going.iter().any(|g| g.work == work && g.chapter == chapter && g.page == page)
    }

    /// The pages whose Deshacer has run out: the server is asked now.
    pub fn shelf_due(&mut self, now: Instant) -> Vec<Cmd> {
        let mut cmds = vec![];
        let (due, stay): (Vec<_>, Vec<_>) = std::mem::take(&mut self.shelf.later).into_iter().partition(|(_, until, _)| now >= *until);
        self.shelf.later = stay;
        cmds.extend(due.into_iter().map(|(_, _, w)| w.cmd()));
        for g in self.shelf.going.iter_mut().filter(|g| !g.sent && now >= g.until) {
            g.sent = true;
            cmds.push(Cmd::Org(Call::DeletePage { id: g.id, work: g.work.clone(), chapter: g.chapter.clone(), page: g.page.clone() }));
        }
        cmds
    }

    /// The app closes: what was still waiting for its Deshacer to run out.
    pub fn pages_going(&mut self) -> Vec<(String, String, String)> {
        self.shelf.going.drain(..).filter(|g| !g.sent).map(|g| (g.work, g.chapter, g.page)).collect()
    }

    /// A call of the chapter's screen answered.
    pub fn shelf_answer(&mut self, a: Answer) -> Vec<Cmd> {
        let (work, chapter, err) = match a {
            Answer::Adding(done, total) => {
                self.shelf.adding = Some((done, total));
                return vec![];
            }
            Answer::Ordered { work, chapter, r } => {
                let Err(e) = r else { return vec![Cmd::Project(work)] };
                (work, chapter, Some(format!("No se pudo cambiar el orden. {e}")))
            }
            Answer::Moved { work, chapter, to, r } => match r {
                Ok(moved) => {
                    self.toast(format!("{} a {}", library::plural(moved.len(), "página movida", "páginas movidas"), library::leaf(&to)), false);
                    (work, chapter, None)
                }
                Err(e) => (work, chapter, Some(format!("No se pudieron mover las páginas. {e}"))),
            },
            Answer::PageDeleted { id, work, chapter, r } => {
                let page = self.shelf.going.iter().find(|g| g.id == id).map(|g| g.page.clone()).unwrap_or_default();
                self.shelf.going.retain(|g| g.id != id);
                (work, chapter, r.err().map(|e| format!("No se pudo eliminar {page}. {e}")))
            }
            Answer::Added { work, chapter, r } => {
                self.shelf.adding = None;
                match r {
                    Ok(0) => return vec![],
                    Ok(n) => {
                        self.toast(format!("{} en {}", library::plural(n, "página añadida", "páginas añadidas"), library::leaf(&chapter)), false);
                        (work, chapter, None)
                    }
                    Err(e) => (work, chapter, Some(format!("No se pudieron añadir las páginas. {e}"))),
                }
            }
        };
        if let Some(e) = err {
            self.toast(e, true);
        }
        vec![Cmd::Project(work.clone()), Cmd::Chapter(work, chapter)]
    }

    /// The search and the keyboard start over in another work.
    pub fn shelf_for(&mut self, work: &str) {
        if self.shelf.of.as_deref() != Some(work) {
            self.shelf.of = Some(work.to_string());
            self.shelf.todo = false;
            self.shelf.q.clear();
            self.shelf.row = None;
            self.shelf.drag = None;
        }
    }

    /// A chapter or a folder let go over a folder: moved there (the folder opened to show it).
    pub fn drop_row(&mut self, work: &str, d: RowDrag) -> Vec<Cmd> {
        let Some(into) = d.into else { return vec![] };
        let Some(to) = library::drop_to(&d.path, d.folder, &into) else { return vec![] };
        let busy = if d.folder { self.busy_in(work, &d.path) } else { self.busy_on(work, Some(&d.path)) };
        if let Some(why) = busy {
            self.toast(why, true);
            return vec![];
        }
        self.prefs.shut.remove(&format!("{work}/{into}"));
        vec![Cmd::KeepPrefs, Cmd::Move { work: work.to_string(), from: d.path, to, folder: d.folder }]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::{Chapter, PageStatus, Stage};

    fn page(p: &str) -> PageStatus {
        PageStatus { page: p.into(), raw: true, mask: false, clean: Stage::Missing, up: Stage::Missing, langs: vec![], stamp: 1, scaled: None }
    }

    fn on_chapter() -> State {
        let mut s =
            State { me: Some(serde_json::from_str(r#"{"user":null,"waitlist":null,"admin":true}"#).unwrap()), screen: Screen::Library, ..State::default() };
        s.nav.work = Some("w".into());
        s.nav.chapter = Some("c1".into());
        s.nav.pages = Load::Ready(Chapter { pages: vec![page("p1"), page("p2"), page("p3")], ..Default::default() });
        s
    }

    fn names(s: &State) -> Vec<String> {
        s.shown_pages().into_iter().map(|p| p.page).collect()
    }

    #[test]
    fn a_comment_or_a_fragment_can_be_taken_back_until_its_toast_leaves() {
        let mut s = State::default();
        s.delete_later("Comentario eliminado".into(), Later::Note { p: "w".into(), id: "n1".into() });
        assert!(s.note_going("n1") && !s.note_going("n2"));
        assert_eq!(s.toasts.last().unwrap().lasts(), UNDO_FOR);
        let id = s.toasts.last().unwrap().undo.unwrap();
        assert!(s.shelf_due(Instant::now()).is_empty(), "the server waits");
        s.undo(id);
        assert!(!s.note_going("n1"));
        assert!(s.shelf_due(Instant::now() + UNDO_FOR + Duration::from_secs(1)).is_empty(), "taken back: nothing goes");
        s.delete_later("Quitado".into(), Later::Fragment { p: "w".into(), ch: "c".into(), pg: "p1".into(), name: "fragment_1_1".into() });
        assert!(s.fragment_going("w/c/p1", "fragment_1_1") && !s.fragment_going("w/c/p2", "fragment_1_1"));
        let cmds = s.shelf_due(Instant::now() + UNDO_FOR + Duration::from_secs(1));
        assert!(matches!(&cmds[..], [Cmd::Edit { ops, .. }] if ops[0]["op"] == "delete" && ops[0]["name"] == "fragment_1_1"), "{cmds:?}");
        assert!(s.later_going().is_empty());
        s.delete_later("x".into(), Later::Note { p: "w".into(), id: "n3".into() });
        assert_eq!(s.later_going().len(), 1, "closing: it goes then");
    }

    #[test]
    fn a_page_removed_can_be_taken_back_until_its_toast_leaves() {
        let mut s = on_chapter();
        s.delete_page_later("w", "c1", "p2");
        assert_eq!(names(&s), ["p1", "p3"], "off the screen at once");
        assert_eq!(s.toasts[0].undo, Some(1));
        assert_eq!(s.toasts[0].lasts(), UNDO_FOR);
        assert!(s.shelf_due(Instant::now()).is_empty(), "the server isn't asked yet");
        s.undo(1);
        assert_eq!(names(&s), ["p1", "p2", "p3"], "Deshacer: back in its place");
        assert!(s.toasts.is_empty());
        // (left to run out: asked once, hidden until the answer, the chapter read again)
        s.delete_page_later("w", "c1", "p2");
        let later = Instant::now() + UNDO_FOR + Duration::from_millis(1);
        assert_eq!(s.shelf_due(later), [Cmd::Org(Call::DeletePage { id: 2, work: "w".into(), chapter: "c1".into(), page: "p2".into() })]);
        assert!(s.shelf_due(later).is_empty());
        assert_eq!(names(&s), ["p1", "p3"]);
        let c = s.shelf_answer(Answer::PageDeleted { id: 2, work: "w".into(), chapter: "c1".into(), r: Ok(()) });
        assert!(c.contains(&Cmd::Chapter("w".into(), "c1".into())));
        assert!(s.shelf.going.is_empty());
        // (refused: said, and back)
        s.delete_page_later("w", "c1", "p3");
        s.shelf_due(later + UNDO_FOR);
        s.shelf_answer(Answer::PageDeleted {
            id: 3,
            work: "w".into(),
            chapter: "c1".into(),
            r: Err(crate::api::ApiError { status: 409, error: "ocupada".into(), left: 0 }),
        });
        assert_eq!(names(&s), ["p1", "p2", "p3"]);
        assert!(s.toasts.iter().any(|t| t.error && t.text.starts_with("No se pudo eliminar p3")));
    }

    #[test]
    fn closing_the_app_sends_what_was_waiting() {
        let mut s = on_chapter();
        s.delete_page_later("w", "c1", "p2");
        assert_eq!(s.pages_going(), [("w".to_string(), "c1".to_string(), "p2".to_string())]);
        assert!(s.pages_going().is_empty());
    }

    #[test]
    fn pages_are_reordered_on_screen_at_once() {
        let mut s = on_chapter();
        let c = s.order_pages(vec!["p3".into(), "p1".into(), "p2".into()]);
        assert_eq!(c, [Cmd::Org(Call::Order { work: "w".into(), chapter: "c1".into(), pages: vec!["p3".into(), "p1".into(), "p2".into()] })]);
        assert_eq!(names(&s), ["p3", "p1", "p2"]);
        assert!(s.order_pages(names(&s)).is_empty(), "the same order: nothing asked");
        // (a page on its way out keeps its place)
        s.delete_page_later("w", "c1", "p1");
        let c = s.order_pages(vec!["p2".into(), "p3".into()]);
        assert_eq!(c, [Cmd::Org(Call::Order { work: "w".into(), chapter: "c1".into(), pages: vec!["p2".into(), "p1".into(), "p3".into()] })]);
    }

    #[test]
    fn files_dropped_go_where_the_screen_says() {
        let f = |n: &str| Dropped { name: n.into(), path: n.into(), file: None };
        // (a chapter: images are its pages; a folder or an archive, a new chapter of the work)
        let mut s = on_chapter();
        assert!(matches!(s.dropped(vec![f("1.jpg"), f("2.PNG")])[..], [Cmd::Org(Call::AddPages { .. })]));
        assert_eq!(s.shelf.adding, Some((0, 0)));
        s.shelf.adding = None;
        let c = s.dropped(vec![f("1.jpg"), f("vol.cbz")]);
        assert!(matches!(&s.dialog, Some(Dialog::NewWork(n)) if n.adding && n.picking && n.id.as_deref() == Some("w")));
        assert!(c.iter().any(|x| matches!(x, Cmd::Dropped(_))));
        // (a dialog that takes them: read into it, once at a time)
        assert_eq!(s.drop_to(), DropTo::Nowhere, "still reading");
        s.dialog = None;
        // (a work: Añadir capítulo)
        s.nav.chapter = None;
        s.nav.pages = Load::Idle;
        assert_eq!(s.drop_to(), DropTo::Chapter("w".into()));
        // (the works: Nueva obra, which takes its name from what came)
        s.go_library();
        let c = s.dropped(vec![f("Berserk")]);
        assert!(c.iter().any(|x| matches!(x, Cmd::Dropped(_))));
        assert!(matches!(&s.dialog, Some(Dialog::NewWork(n)) if !n.adding && n.picking));
        let it = library::Picked { path: "Berserk/c1/01.jpg".into(), size: 1 };
        s.update(Msg::Picked(vec![it], vec![]));
        assert!(matches!(&s.dialog, Some(Dialog::NewWork(n)) if n.name == "Berserk" && n.plan.len() == 1 && !n.picking));
        // (another dialog over the screen, Configuración, signed out: nothing)
        s.dialog = None;
        s.ask_folder("w", "");
        assert!(s.dropped(vec![f("1.jpg")]).is_empty());
        s.dialog = None;
        s.me = None;
        assert!(s.dropped(vec![f("1.jpg")]).is_empty());
    }

    #[test]
    fn a_chapter_let_go_on_a_folder_moves_there() {
        let mut s = on_chapter();
        s.prefs.shut.insert("w/vol1".into());
        let d = |into: Option<&str>| RowDrag { path: "c1".into(), folder: false, into: into.map(str::to_string) };
        assert!(s.drop_row("w", d(None)).is_empty(), "let go outside the list");
        assert!(s.drop_row("w", d(Some(""))).is_empty(), "where it is");
        let c = s.drop_row("w", d(Some("vol1")));
        assert!(c.contains(&Cmd::Move { work: "w".into(), from: "c1".into(), to: "vol1/c1".into(), folder: false }));
        assert!(!s.folder_shut("w", "vol1"), "the folder opens to show it");
    }
}
