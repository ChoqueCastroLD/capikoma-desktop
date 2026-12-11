//! The app's state and how it moves: what the server answered (`Msg`) and what the person did change it, and say
//! which calls to make next (`Cmd`). No network and no drawing here, so every step is tested on its own.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use web_time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::api::{self, Activity, AgentSession, ApiError, Chapter, Event, Job, Me, NoteStatus, PageData, Project, Res, ScriptView, Standing, Tag, Work};
use crate::library::{self, Picked, PlanChapter, Sort};

/// What the server (or a task) answered.
/// The name being edited on the welcome: what's typed, a save on its way, why the last one failed, the keyboard not there yet.
/// Pages from which a chapter that goes up is likely a whole volume.
pub const VOLUME_PAGES: usize = 80;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct NameEdit {
    pub text: String,
    pub err: String,
    pub busy: bool,
    pub fresh: bool,
}

#[derive(Debug)]
pub enum Msg {
    Me(Res<Me>),
    /// Capikoma on this PC is ready at this address (the app moves to it: someone with no account, or after signing in
    /// from it for the paid AI).
    PcReady(String),
    /// Descargar mis obras going: how far, or its end (Capikoma on this PC's address when every work came down).
    ToPc(ToPcEv),
    /// A `.koma` went in (Importar .koma, or one opened with the app): the server's answer, or the file left alone.
    KomaIn(Option<Res<serde_json::Value>>),
    /// Exportar la obra ended: where it is, or why not (None: nothing chosen).
    KomaOut(Option<Result<String, String>>),
    CodeSent(Res<String>),
    /// The code typed back answered: the session opened (with what went wrong taking the invitation, if one went).
    Verified(Res<()>),
    /// The name edited on the welcome saved (`api/me`).
    NameSaved(Res<()>),
    SignedOut,
    Works(Res<Vec<Work>>),
    Project(String, Box<Res<Project>>),
    Chapter(String, String, Res<Chapter>),
    Event(Event),
    /// The live events stream ended (the server restarted, the network dropped).
    EventsDown(String),
    /// The server answered in this many milliseconds.
    Ping(Res<u32>),
    Activity(Res<Activity>),
    /// A rename or a delete answered.
    Done(Act, Res<()>),
    /// Nueva obra made the work (its id).
    Created(Res<String>),
    /// The raws picked (their files stay with the app, in the same order), and the files that don't go up (why, said).
    Picked(Vec<Picked>, Vec<String>),
    /// The archived works (owners).
    Archived(Res<Vec<api::Archived>>),
    /// One page of the upload went up (or failed for good).
    Uploaded {
        ok: bool,
        /// Why it didn't: the page's name and the reason.
        why: Option<String>,
    },
    /// The upload ended (its error, when a chapter could not be made).
    UploadEnd(Res<()>),
    /// The page screen's answers, each for the page (`project/chapter/page`) it was asked for.
    PageData(String, Res<PageData>),
    /// A page around the open one, read for its turn.
    PageAhead(String, Res<PageData>),
    Script {
        key: String,
        lang: String,
        saved: bool,
        r: Res<ScriptView>,
    },
    ScriptUndone {
        key: String,
        lang: String,
        r: Res<ScriptView>,
    },
    /// A guion's write that didn't reach the server, of a page left meanwhile: kept with the page's ops until it does.
    ScriptKept {
        key: String,
        op: serde_json::Value,
    },
    Tags(String, Res<Vec<Tag>>),
    PageJobs(Res<Vec<Job>>),
    Agents(String, Res<Vec<AgentSession>>),
    /// A link for an outside agent made in the Agente tab: its work, name and the link.
    /// `api/agent-tokens`: the list and the sheet's words.
    Tokens(Result<serde_json::Value, String>),
    /// The scan's Capibot for a work (and the estimate asked with it).
    Capibot(String, Res<serde_json::Value>),
    CapibotStarted(Res<serde_json::Value>),
    CapibotChat(String, Res<serde_json::Value>),
    CapibotSaid(Res<serde_json::Value>),
    CapibotMemory(String, Res<serde_json::Value>),
    CapibotMemorySaved(String, Res<serde_json::Value>),
    CapibotStopped(Res<serde_json::Value>),
    /// A token made, or changed (None: an answer about the secret never reaches a log).
    TokenSaved(Res<serde_json::Value>),
    TokenRevoked(String, Res<serde_json::Value>),
    PaidAi(Res<(bool, Option<String>)>),
    Reviewed(String, Res<api::Review>),
    /// The work's last jobs, for a tool's times.
    ToolJobs(String, Res<Vec<api::Job>>),
    /// An action of the page answered (said in a toast when it went).
    Acted(String, Res<()>),
    /// A page's raw's real size came back.
    RealSize(String, Option<([u32; 2], f64)>),
    /// What the export's sheet reads.
    ExportRead(Res<crate::export::Info>),
    /// The folder chosen in the sheet.
    ExportPicked(Option<String>),
    /// How an export goes.
    ExportStep(u64, crate::export::Step),
    /// The other languages' guiones of a page, for Replicar tipeo.
    ReplicaRead {
        key: String,
        to: String,
        read: Vec<(String, api::ScriptView)>,
    },
    ReplicaPages(Vec<(String, BTreeMap<String, usize>)>),
    ReplicaStep(u64, crate::replica::Step),
    /// Traducir con IA: the price asked for the sheet's key.
    TranslatePrice(String, Res<crate::translate::Price>),
    /// A run started (`retry`: a page again, into the run followed).
    TranslateStarted(Box<crate::translate::Sheet>, bool, Res<serde_json::Value>),
    /// A run's answer, by its id.
    TranslateRun(u64, Res<serde_json::Value>),
    /// The reading before the glossary's review started, and its run's answer.
    GlossaryStarted(Res<serde_json::Value>),
    GlossaryRun(u64, Res<serde_json::Value>),
    /// The person's scans, fresh (each minute, after a charge).
    Scans(Res<api::ScanList>),
    /// The scan the person moved to.
    /// Crea tu grupo answered: the person's scans and Groups, on the new one.
    GroupMade(Res<api::ScanList>),
    /// A Group as the person sees it, by its id (opened, or after a change of its people or invitations).
    Group(u64, Res<api::GroupInfo>),
    /// «Subir a Capibara»: a call's answer.
    Publish(crate::publish::Call, Res<serde_json::Value>),
    /// An invitation mailed to that email.
    GroupInvited(u64, String, Res<api::GroupInfo>),
    /// Joined with an invitation's link: the person's scans and Groups, on that one.
    GroupJoined(Res<api::ScanList>),
    /// Left a Group: the person's scans and Groups.
    GroupLeft(Res<api::ScanList>),
    ScanSet(Res<api::ScanList>),
    /// Facturación del scan, by its scan.
    Billing(i64, Res<api::Billing>),
    /// A call of Configuración answered.
    Cfg(crate::config::What, Res<serde_json::Value>),
    /// What the Trabajos panel lists.
    JobLists(Res<Vec<Job>>),
    /// A job's Registro.
    JobLog(u64, Res<Job>),
    /// The photo chosen: its bytes and how it will look, or why it can't be used.
    PhotoPicked(Result<(Vec<u8>, eframe::egui::ColorImage), String>),
    /// A chapter's pages reordered, removed or added (organize.rs).
    Org(crate::organize::Answer),
}

/// What a rename or a delete was.
#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    Renamed {
        work: String,
        chapter: Option<String>,
        to: String,
    },
    Deleted {
        work: String,
        chapter: Option<String>,
        /// `chapter` is a folder (its chapters went with it).
        folder: bool,
    },
    /// A folder made.
    Folder {
        work: String,
        path: String,
    },
    /// A chapter or a folder moved (or a folder renamed).
    Moved {
        work: String,
        from: String,
        to: String,
        folder: bool,
    },
    Archived {
        work: String,
        archived: bool,
    },
}

impl Act {
    /// The call that did it, to send it again.
    pub fn again(&self) -> Cmd {
        match self.clone() {
            Act::Renamed { work, chapter, to } => Cmd::Rename { work, chapter, to },
            Act::Deleted { work, chapter, folder } => Cmd::Delete { work, chapter, folder },
            Act::Folder { work, path } => Cmd::NewFolder { work, path },
            Act::Moved { work, from, to, folder } => Cmd::Move { work, from, to, folder },
            Act::Archived { work, archived } => Cmd::Archive { work, archived },
        }
    }
}

/// A call to make.
#[derive(Debug, Clone, PartialEq)]
pub enum Cmd {
    Me,
    /// From Capikoma on this PC: the sign-in of the official server, for the paid AI (the works stay on the PC).
    SignInForPc,
    /// Descargar mis obras: every work of the person's scans to this PC, then the app opens them from there.
    DownloadWorks,
    /// Back to Capikoma on this PC without signing in.
    BackToPc,
    /// Importar .koma: pick a file (None) or this one (opened with the app), and send it in.
    KomaIn(Option<String>),
    /// Exportar la obra: where to (the system's dialog), then the work as one `.koma` there.
    KomaOut(String),
    SaveName(String),
    SendCode(String),
    Verify {
        email: String,
        code: String,
    },
    SignOut,
    /// Keep (or forget) the session on this device.
    KeepSession,
    Works,
    Project(String),
    Chapter(String, String),
    Events,
    Ping,
    Activity,
    /// Keep the place last opened on this device (`State::last`).
    KeepLast,
    /// Keep the library's choices on this device (`State::prefs`).
    KeepPrefs,
    /// What the export's sheet reads.
    ExportRead {
        work: String,
        chapter: String,
    },
    ReplicaRead {
        p: String,
        ch: String,
        pg: String,
        to: String,
        langs: Vec<String>,
    },
    ReplicaPages {
        work: String,
        chapter: String,
        pages: Vec<String>,
    },
    ReplicaGo(u64),
    ReplicaAgain(u64),
    ReplicaStop(u64),
    /// Traducir con IA: what the sheet's choices would do and cost.
    TranslatePrice(Box<crate::translate::Sheet>),
    TranslateStart(Box<crate::translate::Sheet>, bool),
    /// The run's answer, a second at most, asked `after` ms from now (an answer that failed: a pause first).
    TranslateWatch {
        work: String,
        chapter: String,
        run: u64,
        after: u64,
    },
    TranslateStop {
        work: String,
        chapter: String,
        run: u64,
    },
    /// The chapter read for the glossary's review (the brief alone), and its run followed.
    GlossaryRead(Box<crate::translate::Sheet>),
    GlossaryWatch {
        work: String,
        chapter: String,
        run: u64,
        after: u64,
    },
    /// The person's scans, asked again (`api/scans`).
    Scans,
    /// The scan the person moves to.
    SetScan(i64),
    /// Crea tu grupo with this name.
    NewGroup(String),
    /// A Group's people and invitations, asked.
    Group(u64),
    /// «Subir a Capibara»: a call of the window.
    Publish { call: crate::publish::Call, query: Vec<(&'static str, String)>, body: serde_json::Value },
    /// The Group's link (`correo` empty) or an invitation mailed.
    GroupInvite { id: u64, correo: String },
    GroupRevoke { id: u64, invite: u64 },
    GroupMember { id: u64, user: u64, usar: bool, gastar: bool, invitar: bool },
    GroupRemove { id: u64, user: u64 },
    GroupLeave { id: u64, me: u64 },
    /// Joining with an invitation's link (or its token).
    JoinGroup(String),
    /// Facturación del scan, asked.
    Billing(i64),
    /// The system's dialog for the sheet's folder, starting here.
    ExportPick(String),
    /// An export runs from where it stands (or cleans up, if it was canceled).
    ExportGo(u64),
    /// Reintentar.
    ExportAgain(u64),
    /// Cancelar.
    ExportStop(u64),
    Rename {
        work: String,
        chapter: Option<String>,
        to: String,
    },
    Delete {
        work: String,
        chapter: Option<String>,
        folder: bool,
    },
    CreateWork(api::NewWork),
    NewFolder {
        work: String,
        path: String,
    },
    /// A chapter (or a folder: `folder`) to another place in its work.
    Move {
        work: String,
        from: String,
        to: String,
        folder: bool,
    },
    Archive {
        work: String,
        archived: bool,
    },
    /// The archived works (owners).
    Archived,
    /// The raws to upload: the system's picker (`folder`: a folder of them).
    Pick {
        folder: bool,
    },
    /// Files or folders dropped on the window: read as the picker's.
    Dropped(Vec<crate::platform::Dropped>),
    /// A chapter's pages reordered, removed or added (organize.rs).
    Org(crate::organize::Call),
    /// The picked raws up, chapter by chapter.
    Upload {
        work: String,
        chapters: Vec<PlanChapter>,
    },
    /// The page screen (pagestate.rs): its state (`quiet`: nothing made), its guion read and written, the work's tags,
    /// the chapter's jobs, the agents on the page, the server's paid AI.
    PageData {
        p: String,
        ch: String,
        pg: String,
        quiet: bool,
    },
    /// A page around the open one read for its turn.
    PageAhead {
        key: String,
        p: String,
        ch: String,
        pg: String,
    },
    Script {
        p: String,
        ch: String,
        pg: String,
        lang: String,
    },
    PutScript {
        p: String,
        ch: String,
        pg: String,
        lang: String,
        text: String,
        /// Each entry's pin, in the text's order.
        pins: Vec<Option<u64>>,
        base: Option<u64>,
        /// Entries placed on the page (or unlinked) since the last write.
        placed: serde_json::Map<String, serde_json::Value>,
        /// Enlazar: [{entry, layer}].
        link: Vec<serde_json::Value>,
        /// A chip changed a tag in it, or its Ctrl+Z: the texts have their look.
        keep_look: bool,
    },
    /// Deshacer of the write that made this version of the guion.
    UndoScript {
        p: String,
        ch: String,
        pg: String,
        lang: String,
        version: u64,
    },
    Tags(String),
    PageJobs(String, String),
    Agents(String),
    PaidAi,
    /// The page's review measured (page.py review).
    ToolJobs {
        p: String,
    },
    ReviewPage {
        p: String,
        ch: String,
        pg: String,
    },
    NoteEdit {
        p: String,
        id: String,
        status: Option<NoteStatus>,
        reply: Option<String>,
    },
    Review {
        p: String,
        ch: String,
        pg: String,
        rev: String,
        approved: bool,
    },
    /// `retry` or `cancel` a job.
    JobAction {
        id: u64,
        what: String,
    },
    /// What the chapter's flow asks (ui/flow.rs).
    Flow(crate::app::FlowCmd),
    /// Trabajos: what runs and what failed.
    JobLists,
    JobLog(u64),
    /// Detener todo.
    StopJobs(Vec<u64>),
    /// Cuenta: the system's picker for the photo.
    PickPhoto,
    /// A step taken off a page: `text` (of `lang`), `clean` or `upscale` (the page's menu).
    PageClear {
        p: String,
        ch: String,
        pg: String,
        what: String,
        lang: String,
    },
    /// An image picked here as a page's raw (the page's menu: Agregar raw, Reemplazar la raw).
    PageRaw {
        p: String,
        ch: String,
        pg: String,
        /// Dropped on its tile; None: picked now.
        file: Option<crate::platform::Dropped>,
    },
    /// Operations on the page's PSD (api/edit).
    Edit {
        p: String,
        ch: String,
        pg: String,
        ops: serde_json::Value,
    },
    RunSteps {
        p: String,
        ch: String,
        pg: String,
        steps: Vec<String>,
    },
    /// A link for an outside agent on the work.
    TokensRead,
    /// The scan's Capibot for a work; with a chapter, the estimate for those pages in that mode.
    CapibotRead {
        work: String,
        chapter: String,
        pages: String,
        modo: String,
        parte: String,
    },
    CapibotStart(serde_json::Value),
    CapibotStop(u64),
    /// A run's conversation (0: the work's scan's last run).
    CapibotChat { work: String, run: u64 },
    /// A person's message to a working run.
    CapibotSay { run: u64, text: String },
    /// Capibot's memory of the work's scan; a note's words (id 0: a new one); a note forgotten.
    CapibotMemory { work: String },
    CapibotMemorySave { work: String, id: u64, text: String },
    CapibotMemoryDelete { work: String, id: u64 },
    /// An agent's question answered.
    AgentAnswer {
        id: u64,
        choice: usize,
    },
    /// A token made (`id` None) or changed.
    TokenSave {
        id: Option<String>,
        body: serde_json::Value,
    },
    TokenRevoke {
        id: String,
    },
    /// A new name for an agent's link.
    AgentRename {
        id: String,
        name: String,
    },
    AgentControl {
        token: String,
        action: String,
    },
    /// A call of Configuración (config.rs).
    Cfg(crate::config::Call),
    /// Subir fuentes: the system's picker, then each file up to the library (into `folder`).
    /// Probar a prompt with a picture of the person's: the file picked, then the call (`api/prompts/test`) with it.
    PickPromptImage(Box<crate::config::Call>),
    PickFonts {
        folder: String,
    },
    /// Where this app is, told as a web tab tells it (`api/presence`): the works, a work, a chapter, a page and its step.
    Presence(Place),
}

/// Where the app is for the others (their "En línea", Configuración's Personas, the agents): empty fields are the
/// works list.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Place {
    pub tab: String,
    pub project: String,
    pub chapter: String,
    pub page: String,
    pub step: String,
}

/// The same place is told again this often (the server forgets a tab not heard from in 75 s).
pub const PRESENCE_EVERY: Duration = Duration::from_secs(25);

/// The library's choices kept on this device: the sidebar shown, the works open in its tree, the home's order and
/// view, and the places opened last.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub side: bool,
    pub open_works: BTreeSet<String>,
    /// The folders shut, in the tree and in a work's chapters (`work/folder`).
    pub shut: BTreeSet<String>,
    pub sort: Sort,
    pub grid: bool,
    pub recent: Vec<Here>,
    /// The colours last chosen in a picker, the last first.
    pub recent_colors: Vec<[u8; 3]>,
    /// The size of everything (Preferencias): 1 is the web's.
    pub scale: f32,
    /// A downloaded update goes in when Capikoma closes (not only when the person restarts for it).
    pub install_on_quit: bool,
    /// Which versions this PC takes.
    pub update_channel: crate::update::Channel,
    /// The page's side panel: the step's or Agente.
    pub page_tab: crate::pagestate::Side,
    /// Capishot completo in Capishot's own theme (else in the app's).
    pub capishot_theme: bool,
    /// How long the tools took on this PC (tools.rs), by tool.
    pub tool_times: BTreeMap<String, crate::tools::Times>,
    /// The guion's tags drawn in their fonts (off: the app's font, the work's fonts not even loaded for it).
    pub guion_fonts: bool,
    /// The chapter and page last open in each work (Seguir en pNNN).
    pub left: BTreeMap<String, (String, String)>,
    /// The page's panes stacked (else side by side).
    pub panes_stacked: bool,
    /// The columns each step keeps, by the step's id.
    pub pane_columns: BTreeMap<String, Vec<String>>,
    /// The page's strip and side panel hidden (O).
    pub panels_hidden: bool,
    /// The step's side panel folded to a narrow rail (its button in the panel's head), the strip kept.
    #[serde(default)]
    pub side_folded: bool,
    /// The export's last choices.
    pub export: crate::export::Last,
    /// Base's Más opciones left open.
    pub base_more: bool,
    /// Traducir con IA's choices, by work.
    pub translate: BTreeMap<String, crate::translate::Choice>,
    /// The model last used in any work: a work's first run starts with it.
    pub translate_model: Option<crate::translate::Model>,
    /// Revisar el glosario's window, its size as last left.
    pub glossary_size: Option<[f32; 2]>,
    /// Where the page's strip goes (Preferencias), and folded under the page (its button, Mayús+O).
    pub strip_at: crate::pagestate::StripAt,
    pub strip_folded: bool,
    /// The Textos panel's sections folded (ui/textos.rs: estilo, color, mascaras, etiqueta, guion).
    pub textos_folded: BTreeSet<String>,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs {
            side: true,
            open_works: BTreeSet::new(),
            shut: BTreeSet::new(),
            sort: Sort::Recent,
            grid: true,
            recent: vec![],
            recent_colors: vec![],
            panels_hidden: false,
            side_folded: false,
            export: crate::export::Last::default(),
            base_more: false,
            translate: BTreeMap::new(),
            translate_model: None,
            glossary_size: None,
            scale: 1.0,
            install_on_quit: false,
            update_channel: crate::update::Channel::Stable,
            page_tab: crate::pagestate::Side::Step,
            capishot_theme: false,
            tool_times: BTreeMap::new(),
            guion_fonts: true,
            left: BTreeMap::new(),
            panes_stacked: false,
            pane_columns: BTreeMap::new(),
            strip_at: crate::pagestate::StripAt::Bottom,
            strip_folded: false,
            textos_folded: crate::ui::textos::FOLDED_FIRST.iter().map(|k| k.to_string()).collect(),
        }
    }
}

/// The sizes Preferencias offers.
pub const SCALES: [f32; 5] = [0.9, 1.0, 1.1, 1.25, 1.5];

/// How many places Recientes keeps.
pub const RECENT: usize = 5;

/// Where the arrows go: the home's works or the sidebar's tree.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Keys {
    #[default]
    Works,
    Tree,
    /// A work's chapters and folders.
    Chapters,
    /// A chapter's pages.
    Pages,
}

/// The home's view: the filter typed, the work focused with the keyboard.
#[derive(Debug, Clone, Default)]
pub struct Home {
    pub q: String,
    pub focus: Option<usize>,
    /// The tree row focused with the keyboard.
    pub tree_focus: Option<usize>,
    pub keys: Keys,
    /// The tree's chapters open into their pages.
    pub peek: BTreeSet<(String, String)>,
    /// The archived works shown instead of the others (owners).
    pub archived: bool,
}

/// Ctrl+K: what is typed and the place chosen in the list.
#[derive(Debug, Clone, Default)]
pub struct Finder {
    pub q: String,
    pub sel: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Dialog {
    /// Exportar el capítulo, or a page.
    Export(Box<crate::export::Sheet>),
    /// Replicar tipeo.
    Replica(Box<crate::replica::Sheet>),
    /// Traducir con IA.
    Translate(Box<crate::translate::Sheet>),
    /// Facturación del scan.
    Billing(Box<crate::billing::View>),
    /// A Group's people and invitations.
    Group(Box<crate::groups::View>),
    /// Subir a Capibara.
    Publish(Box<crate::publish::View>),
    /// Crear o unirme a un grupo.
    GroupJoin(Box<crate::groups::Join>),
    /// Usar Capibot.
    Capibot(Box<crate::capibot::Sheet>),
    /// Revisar el glosario, before the pages are translated.
    Glossary(Box<crate::glossary::Review>),
    /// Traducir con IA while a chapter is translated and lettered: each page moving (ui/progress.rs).
    Translating { work: String, chapter: String },
    /// Buscar fuente: what to do with the option chosen.
    FontChoice(Box<crate::fontfind::Sheet>),
    /// Nuevo token, or Editar (ui/tokens.rs).
    Token(Box<crate::tokens::Sheet>),
    /// Hacer todo en el capítulo: its pages, the work's languages, before it starts.
    DoAll { work: String, chapter: String, pages: Vec<String>, langs: usize },
    /// A work's title, a chapter's or a folder's (`folder`) name.
    Rename {
        work: String,
        chapter: Option<String>,
        folder: bool,
        text: String,
        err: String,
        busy: bool,
    },
    /// A work asks its id typed to go; a chapter or a folder (`folder`, its path in `chapter`), the click.
    Delete {
        work: String,
        chapter: Option<String>,
        folder: bool,
        typed: String,
        err: String,
        busy: bool,
    },
    NewWork(Box<NewWork>),
    /// Nueva carpeta, at the top of the work or inside `parent`.
    NewFolder {
        work: String,
        parent: String,
        text: String,
        err: String,
        busy: bool,
    },
    /// A page's action that asks first, or Mover (pagemenu.rs).
    Page(Box<crate::pagemenu::Ask>),
    /// Mover a: a chapter or a folder (`folder`) into one of `targets` ("" the top of the work).
    Move {
        work: String,
        path: String,
        folder: bool,
        targets: Vec<String>,
        to: Option<String>,
        err: String,
        busy: bool,
    },
}

/// Nueva obra: the work's languages and pages first, then its raws.
#[derive(Debug, Clone, PartialEq)]
pub struct NewWork {
    pub name: String,
    pub source: String,
    pub base: String,
    pub langs: Vec<String>,
    pub color: Option<bool>,
    pub err: String,
    pub busy: bool,
    /// Made: its id (the raws come next).
    pub id: Option<String>,
    pub picking: bool,
    pub picked: Vec<Picked>,
    /// The files picked that don't go up, each with why.
    pub ignored: Vec<String>,
    pub plan: Vec<PlanChapter>,
    pub upload: Option<Upload>,
    /// Añadir capítulo: the work is there already (its chapters number the new ones).
    pub adding: bool,
    /// The work whose tags it starts with.
    pub tags_from: Option<String>,
    /// What its pages upscale (none by default) and at what scale.
    pub escalado: api::EscaladoOf,
    pub scale: u64,
}

impl Default for NewWork {
    fn default() -> Self {
        NewWork {
            name: String::new(),
            source: "en".into(),
            base: "es".into(),
            langs: vec!["es".into(), "en".into(), "pt".into()],
            color: None,
            err: String::new(),
            busy: false,
            id: None,
            picking: false,
            picked: vec![],
            ignored: vec![],
            plan: vec![],
            upload: None,
            adding: false,
            tags_from: None,
            escalado: api::EscaladoOf::No,
            scale: 2,
        }
    }
}

/// The raws going up.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Upload {
    pub done: usize,
    pub failed: usize,
    pub total: usize,
    /// The pages that didn't go up, each with why (`p003: …`).
    pub why: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub enum Load<T> {
    #[default]
    Idle,
    Loading,
    Ready(T),
    Failed(String),
}

impl<T> Load<T> {
    pub fn ready(&self) -> Option<&T> {
        if let Load::Ready(t) = self { Some(t) } else { None }
    }

    /// A reload that failed: what was loaded stays on screen (the top bar says the server is away); else the error.
    pub fn keep_or_fail(&mut self, e: String) {
        if !matches!(self, Load::Ready(_)) {
            *self = Load::Failed(e);
        }
    }
}

/// The way in: the account (email or username) and the code by mail.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Login {
    /// The account's email or username on Capibara.
    pub email: String,
    pub email_err: String,
    pub form_err: String,
    pub busy: bool,
    /// The code was asked at: the code screen, and Reenviar waits after it.
    pub sent_at: Option<Instant>,
    pub code: String,
    pub code_err: String,
    /// The way the code went: `capikoma` (an email with no Capibara account here) or `capibara`.
    pub way: String,
    /// The person said the email is their Capibara account's: Capibara's way whatever the server knows.
    pub capibara: bool,
    /// Crea tu grupo: the name typed, what's wrong with it.
    pub group: String,
    pub group_err: String,
    /// Crea tu grupo's other way: the link of an invitation pasted, what's wrong with it.
    pub join: String,
    pub join_err: String,
}

/// Capibara sends a code at most every 3 minutes for an account.
pub const RESEND_AFTER: Duration = Duration::from_secs(180);

impl Login {
    /// Seconds before the code may be asked again.
    pub fn resend_in(&self, now: Instant) -> u64 {
        self.sent_at.map(|t| RESEND_AFTER.saturating_sub(now.saturating_duration_since(t)).as_secs_f32().ceil() as u64).unwrap_or(0)
    }
}

/// What the sign-in says when the server ended the session of someone at work.
pub const SESSION_ENDED: &str = "Tu sesión se cerró. Vuelve a entrar para seguir: lo que guardaste sigue en el servidor.";

#[derive(Debug, Clone, PartialEq)]
pub enum Screen {
    /// Asking the server who we are.
    Boot,
    Login,
    Code,
    /// Signed in with no scan where it has the permission.
    NoPermission,
    /// Signed in with a Capikoma code and in no Group: Crea tu grupo.
    NoGroup,
    /// Signed in, and Capibara can't confirm what it may do.
    CantCheck,
    /// Signed in: the welcome before the works.
    Welcome,
    Library,
    Page,
}

impl Screen {
    /// The screens drawn as the welcome (the account on one side, what's new and the studio on the other).
    pub fn is_welcome(&self) -> bool {
        matches!(self, Screen::Login | Screen::Code | Screen::NoPermission | Screen::NoGroup | Screen::CantCheck | Screen::Welcome)
    }
}

/// The place last opened on this device: Seguir donde lo dejaste.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Here {
    pub work: String,
    /// The work's title when it was opened (shown before the library loads).
    pub title: String,
    /// Empty: the work's list.
    pub chapter: String,
    pub page: Option<String>,
    /// The page's step, empty without a page.
    #[serde(default)]
    pub step: String,
    /// The page's version (its picture's URL), 0 without one.
    #[serde(default)]
    pub v: u64,
    /// When it was left (ms); 0 before 3.5.0 kept it.
    #[serde(default)]
    pub at: u64,
}

/// Whether the server answers, and how fast.
#[derive(Debug, Clone, PartialEq)]
pub enum Reach {
    Unknown,
    Ms(u32),
    Down(String),
}

/// How often the welcome asks the server again (its latency, who is online).
pub const WELCOME_EVERY: Duration = Duration::from_secs(30);
/// How often the library and the page ask who is where.
pub const ACTIVITY_EVERY: Duration = Duration::from_secs(20);
/// The waits before asking who is where, after someone moved and after a job ended.
const ACTIVITY_AFTER_MOVE: Duration = Duration::from_millis(400);
const ACTIVITY_AFTER_JOB: Duration = Duration::from_millis(1500);
/// How often the person's scans are asked again while signed in (a permission removed, the balance).
const SCANS_EVERY: Duration = Duration::from_secs(60);

/// Where the person is in the library: a work, one of its chapters, a page of it open or not.
#[derive(Debug, Clone)]
pub struct Nav {
    pub work: Option<String>,
    pub project: Load<Project>,
    pub chapter: Option<String>,
    pub pages: Load<Chapter>,
    /// The page open (an index into `pages`).
    pub page: Option<usize>,
    /// The view shown of it: raw, clean or a language.
    /// The active pane's view.
    pub layer: String,
    /// The views turned on, each with its pane (panes.rs).
    pub columns: Vec<String>,
    /// The page to open when the chapter arrives (Seguir donde lo dejaste).
    pub want: Option<String>,
}

impl Default for Nav {
    fn default() -> Self {
        Nav { work: None, project: Load::Idle, chapter: None, pages: Load::Idle, page: None, layer: "raw".into(), columns: vec![], want: None }
    }
}

/// The jobs line: what runs now, and the last one that ended for a little while.
#[derive(Debug, Default)]
pub struct Jobs {
    pub active: BTreeMap<u64, Job>,
    /// The failures still worth showing (jobs.rs).
    pub errors: BTreeMap<u64, Job>,
    /// The Trabajos panel.
    pub panel: crate::jobs::Panel,
    pub ended: Option<(Job, Instant)>,
    /// The live stream is down since then (the line says so, quietly).
    pub down_since: Option<Instant>,
}

/// How long the last job that ended stays on the line.
pub const ENDED_SHOWN: Duration = Duration::from_secs(8);
/// The wait before the live stream is asked again.
pub const EVENTS_RETRY: Duration = Duration::from_secs(3);

/// Descargar mis obras: where it is.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ToPc {
    pub done: usize,
    pub total: usize,
    /// The work coming down now, or what is being made ready.
    pub work: String,
    /// Why it stopped (empty: it goes on).
    pub error: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ToPcEv {
    Step { done: usize, total: usize, work: String },
    Failed(String),
    /// Every work here: Capikoma on this PC's address.
    Done(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Toast {
    pub text: String,
    pub error: bool,
    pub at: Instant,
    /// How many times it was said (the same text again is this toast, counted and shown again from now).
    pub count: u32,
    /// Deshacer takes this back (organize.rs), until it leaves.
    pub undo: Option<u64>,
    /// Abrir la carpeta opens this.
    pub open: Option<String>,
    /// A paid start refused for no balance: Recargar beside it, the same button as everywhere a balance stops something.
    pub recargar: bool,
    /// Reintentar sends these again (a call the connection or the server dropped).
    pub retry: Option<Vec<Cmd>>,
}

/// Toasts on screen at once (the newest); older ones wait their time out of sight.
pub const TOASTS_SHOWN: usize = 3;
/// Toasts kept at all: past it the oldest go.
const TOASTS_KEPT: usize = 12;

impl Toast {
    /// How long it stays: by the length of its text; an error twice as long (and it can be closed before).
    pub fn lasts(&self) -> Duration {
        if self.undo.is_some() {
            return crate::organize::UNDO_FOR;
        }
        if self.open.is_some() {
            return Duration::from_secs(60);
        }
        let d = Duration::from_millis(2500 + 45 * self.text.chars().count() as u64);
        if self.error { d * 2 + Duration::from_secs(4) } else { d }
    }

    /// Its text, with how many times it was said when more than once.
    pub fn shown(&self) -> String {
        if self.count > 1 { format!("{} ({})", self.text, self.count) } else { self.text.clone() }
    }
}

pub struct State {
    /// A toast's Reintentar: its calls, sent on the next frame.
    pub retry_cmds: Vec<Cmd>,
    /// The data of the pages around the open one, for their turn (`None`: on its way).
    pub ahead_pages: HashMap<String, Option<api::PageData>>,
    /// Pages not open that got live ops since the last frame.
    pub ops_elsewhere: Vec<String>,
    pub screen: Screen,
    pub login: Login,
    /// The person chose Salir: the sign-in that follows has nothing to explain.
    pub leaving: bool,
    pub me: Option<Me>,
    pub works: Load<Vec<Work>>,
    pub nav: Nav,
    pub jobs: Jobs,
    pub toasts: Vec<Toast>,
    /// Selección de texto's bar is on the canvas this frame (the toasts go above it).
    pub pieces_bar: bool,
    /// Buscar texto con IA is reading the page (ui/reading.rs): the page can't be left meanwhile.
    pub reading_text: bool,
    /// The live events stream should run (signed in).
    pub events_on: bool,
    /// A stream of `api/events` is open (asked and not yet down): never a second one beside it.
    pub events_live: bool,
    pub last: Option<Here>,
    /// Capikoma was updated since this PC last ran it: the version, announced once (gone when dismissed).
    pub updated_to: Option<String>,
    /// The version this PC ran before it, with `updated_to`.
    pub updated_from: Option<String>,
    /// Capikoma never ran on this PC before: the welcome says what it is and how it works, not what changed.
    pub first_run: bool,
    /// No account here and Capikoma on this PC is being made ready: the sign-in says the app opens without one soon.
    pub pc_coming: bool,
    /// The app runs on this PC (localserver.rs): its account menu offers the sign-in for the paid AI.
    pub on_pc: bool,
    /// The sign-in shown from Capikoma on this PC: it can go back without one.
    pub pc_signin: bool,
    /// Signed in on the official server with works not on this PC yet: the notice with Descargar mis obras.
    pub pc_offer: bool,
    /// Descargar mis obras under way or ended badly.
    pub to_pc: Option<ToPc>,
    /// The welcome shows all of the version's news, not only its highlights.
    pub news_all: bool,
    /// The name being edited on the welcome.
    pub name_edit: Option<NameEdit>,
    pub reach: Reach,
    /// When the welcome last asked the server (its latency, who is online).
    pub asked_at: Option<Instant>,
    /// Who else is on the works, and the agents at work (`api/activity`).
    pub online: Option<Activity>,
    /// Every work's chapters with their summaries (the progress), as they come.
    pub lib: BTreeMap<String, Load<Project>>,
    /// Chapters' pages read for the tree and the finder.
    pub pages: BTreeMap<(String, String), Chapter>,
    pub prefs: Prefs,
    /// This PC's exports (Trabajos).
    pub exports: crate::export::Exports,
    /// This PC's replicas of a chapter (Trabajos).
    pub replicas: BTreeMap<u64, crate::replica::Job>,
    pub replica_n: u64,
    /// Traducir con IA: the run followed (translate.rs), one at a time.
    pub translate: Option<crate::translate::Run>,
    /// Its answers that failed in a row.
    pub translate_misses: u32,
    /// The sidebar asked for over a page (web/sidebar.js edOpen): hidden there unless asked, not remembered.
    pub side_page: bool,
    pub home: Home,
    pub finder: Option<Finder>,
    pub dialog: Option<Dialog>,
    /// A right-click menu open: what it acts on and where.
    pub menu: Option<CtxMenu>,
    /// The archived works (owners; None until asked).
    pub archived: Option<Vec<api::Archived>>,
    /// Guion writes for the page's unsent ops (the editor's): (page, op).
    pub guion_kept: Vec<(String, serde_json::Value)>,
    /// The page screen: its step, state, guion, notes, jobs and agents.
    pub pg: crate::pagestate::PageScreen,
    /// The outside agents at work and the view following one.
    pub watch: crate::follow::Watch,
    pub tokens: crate::tokens::Tokens,
    /// This app's own id as a tab, and the place told last and when.
    pub tab: String,
    pub told: Option<(Place, Instant)>,
    /// Configuración open (over the library or the page).
    pub config: Option<crate::config::Config>,
    /// The server stopped answering: since when, and when it was asked again (the top bar says so, with Reintentar;
    /// what was loaded stays on screen).
    /// The person's changes as the status line says them (unsent.rs).
    pub save_word: crate::unsent::Word,
    pub offline: Option<Offline>,
    /// An invitation on its way in (opened from its link or pasted).
    /// A place's link that opened the app, waiting for the sign-in and the models.
    pub link: Option<crate::link::Place>,
    /// Who is where is asked again then (something moved).
    pub activity_soon: Option<Instant>,
    /// The chapter the server is bringing back from its bucket now (work, chapter): its screen says so.
    pub fetching: Option<(String, String)>,
    /// When who is where was asked last, off the welcome.
    pub activity_at: Option<Instant>,
    /// When the person's scans were last asked for.
    pub scans_at: Option<Instant>,
    /// When Recargar opened Capibara's finance page (ms): coming back to the app asks for the balance again.
    pub recargar_at: Option<u64>,
    /// The scan's Capibot, as last read for the work on screen (capibot.rs), and when it was asked (ms): read once a
    /// work, then kept by the events stream.
    pub capibot: Option<crate::capibot::Status>,
    pub capibot_asked: u64,
    /// Capibot's conversation panel (capibot.rs Chat).
    pub capibot_chat: crate::capibot::Chat,
    /// Whether the window had the focus last frame.
    pub focused: bool,
    /// The page's crumb open: the chapter's pages.
    pub pages_menu: Option<PagesMenu>,
    /// A work's list and a chapter's pages: the search, the keyboard, what is dragged, what is on its way out.
    pub shelf: crate::organize::Shelf,
    /// Works whose tags changed, for Configuración.
    pub tags_told: Vec<String>,
}

/// The server not reached.
#[derive(Debug, Clone, PartialEq)]
pub struct Offline {
    pub since: Instant,
    pub asked: Instant,
    /// Reintentar asked: the button turns while the answer comes.
    pub retrying: bool,
}

/// Nueva obra without its name.
pub const NO_WORK_NAME: &str = "Escribe el nombre de la obra.";

/// How often the app asks the server again by itself while it doesn't answer.
pub const OFFLINE_EVERY: Duration = Duration::from_secs(15);

/// The list of the chapter's pages under the page's crumb.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PagesMenu {
    pub q: String,
    /// The row chosen, among the ones the filter leaves.
    pub sel: usize,
    /// Where it opens, and the crumb's rect (x, y, w, h).
    pub at: (f32, f32),
    pub crumb: (f32, f32, f32, f32),
    /// The arrows moved: the row comes into view.
    pub follow: bool,
}

/// What a right-click menu acts on.
#[derive(Debug, Clone, PartialEq)]
pub enum Target {
    Work(String),
    Folder { work: String, path: String },
    Chapter { work: String, chapter: String },
    Page { work: String, chapter: String, page: String },
}

#[derive(Debug, Clone, PartialEq)]
pub struct CtxMenu {
    pub target: Target,
    /// Where it opens (points on screen).
    pub at: (f32, f32),
}

impl Default for State {
    fn default() -> Self {
        State {
            guion_kept: vec![],
            retry_cmds: vec![],
            ahead_pages: HashMap::new(),
            ops_elsewhere: vec![],
            watch: Default::default(),
            tokens: Default::default(),
            screen: Screen::Boot,
            login: Login::default(),
            leaving: false,
            me: None,
            works: Load::Idle,
            nav: Nav::default(),
            jobs: Jobs::default(),
            toasts: vec![],
            pieces_bar: false,
            reading_text: false,
            events_on: false,
            events_live: false,
            last: None,
            updated_to: None,
            updated_from: None,
            first_run: false,
            pc_coming: false,
            on_pc: false,
            pc_signin: false,
            pc_offer: false,
            to_pc: None,
            news_all: false,
            name_edit: None,
            reach: Reach::Unknown,
            asked_at: None,
            online: None,
            lib: BTreeMap::new(),
            pages: BTreeMap::new(),
            prefs: Prefs::default(),
            exports: Default::default(),
            replicas: BTreeMap::new(),
            replica_n: 0,
            translate: None,
            translate_misses: 0,
            side_page: false,
            home: Home::default(),
            finder: None,
            dialog: None,
            menu: None,
            archived: None,
            pg: crate::pagestate::PageScreen::default(),
            tab: tab_id(),
            told: None,
            config: None,
            save_word: Default::default(),
            offline: None,
            link: None,
            activity_soon: None,
            fetching: None,
            activity_at: None,
            scans_at: None,
            recargar_at: None,
            capibot: None,
            capibot_asked: 0,
            capibot_chat: Default::default(),
            focused: true,
            pages_menu: None,
            shelf: Default::default(),
            tags_told: vec![],
        }
    }
}

/// An id for this run of the app as a tab (`nat` and a few letters, as the server takes them).
fn tab_id() -> String {
    let t = web_time::SystemTime::now().duration_since(web_time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    format!("nat{:010x}", crate::platform::fnv(&t.to_string()) & 0xff_ffff_ffff)
}

/// The digits of what was typed or pasted for the code, at most six.
/// Capibara's code as it's typed: letters and digits in capitals, the dash after four.
pub const CODE_LEN: usize = 9;

pub fn code_of(s: &str) -> String {
    let raw: String = s.chars().filter(char::is_ascii_alphanumeric).take(8).collect::<String>().to_uppercase();
    if raw.len() > 4 { format!("{}-{}", &raw[..4], &raw[4..]) } else { raw }
}

/// Where the caret goes in `code_of(typed)` when it was at char `caret` of `typed`: after the same letters, and after the
/// dash when the dash came before it (typing the 5th letter leaves the caret at the end, not before the letter).
pub fn code_caret(typed: &str, caret: usize) -> usize {
    let n = typed.chars().take(caret).filter(char::is_ascii_alphanumeric).count().min(8);
    let shown = code_of(typed).chars().count();
    (if n > 4 { n + 1 } else { n }).min(shown)
}

impl State {
    /// Starts with the place last opened on this device.
    pub fn boot(last: Option<Here>, prefs: Option<Prefs>) -> (State, Vec<Cmd>) {
        (State { last, prefs: prefs.unwrap_or_default(), ..State::default() }, vec![Cmd::Me])
    }

    pub fn signed_in(&self) -> bool {
        self.me.as_ref().is_some_and(|m| m.standing() == Standing::In)
    }

    pub fn toast(&mut self, text: impl Into<String>, error: bool) {
        let text = text.into();
        if error {
            crate::telemetry::shown(&text);
        }
        // (the same message twice is one toast, counted and shown again from now, on top)
        let count = self.toasts.iter().position(|t| t.text == text).map_or(0, |i| self.toasts.remove(i).count);
        // (a plain one takes the place of the plain one before: what has something to press or to read stays)
        if !error {
            self.toasts.retain(|t| t.error || t.undo.is_some() || t.open.is_some());
        }
        let recargar = error && crate::billing::no_balance(&text);
        self.toasts.push(Toast { text, error, at: Instant::now(), count: count + 1, undo: None, open: None, recargar, retry: None });
        if self.toasts.len() > TOASTS_KEPT {
            self.toasts.remove(0);
        }
    }

    /// The toasts on screen: the newest first, at most [`TOASTS_SHOWN`].
    pub fn toasts_shown(&self) -> impl Iterator<Item = (usize, &Toast)> {
        self.toasts.iter().enumerate().rev().take(TOASTS_SHOWN)
    }

    pub fn update(&mut self, msg: Msg) -> Vec<Cmd> {
        match msg {
            Msg::Me(Ok(me)) => {
                self.offline = None;
                // (it answered: the welcome's line asks again instead of keeping "sin respuesta")
                if matches!(self.reach, Reach::Down(_)) {
                    self.reach = Reach::Unknown;
                    self.asked_at = None;
                }
                let s = me.standing();
                self.me = Some(me);
                match s {
                    Standing::Out => {
                        self.screen = Screen::Login;
                        vec![]
                    }
                    Standing::NoPermission => {
                        self.screen = Screen::NoPermission;
                        vec![Cmd::KeepSession]
                    }
                    Standing::NoGroup => {
                        self.screen = Screen::NoGroup;
                        vec![Cmd::KeepSession]
                    }
                    Standing::CantCheck => {
                        self.screen = Screen::CantCheck;
                        vec![Cmd::KeepSession]
                    }
                    Standing::In => {
                        // (back from a screen of no access, or the first answer: the welcome; already working: where it is)
                        if !matches!(self.screen, Screen::Library | Screen::Page) {
                            self.screen = Screen::Welcome;
                        }
                        if self.works.ready().is_none() {
                            self.works = Load::Loading;
                        }
                        self.events_on = true;
                        // (`auth/me` is asked again now and then: the stream already open stays the only one; a second
                        // per answer kept the server's connections growing until it could take no more)
                        let mut cmds = vec![Cmd::KeepSession, Cmd::Works, Cmd::Activity, Cmd::JobLists];
                        if !std::mem::replace(&mut self.events_live, true) {
                            cmds.insert(2, Cmd::Events);
                        }
                        cmds
                    }
                }
            }
            Msg::Me(Err(e)) => {
                // (no server: the sign-in screen says so under its form, and the server's line says it doesn't answer)
                if e.status == 0 {
                    self.reach = Reach::Down(e.to_string());
                }
                self.screen = Screen::Login;
                self.login.form_err = e.to_string();
                vec![]
            }
            Msg::CodeSent(r) => {
                self.login.busy = false;
                match r {
                    Ok(way) => {
                        self.login.way = way;
                        self.login.sent_at = Some(Instant::now());
                        self.login.code.clear();
                        self.login.code_err.clear();
                        self.screen = Screen::Code;
                    }
                    Err(e) if self.screen == Screen::Code => self.toast(e.said(), true),
                    Err(e) => self.login.form_err = e.said(),
                }
                vec![]
            }
            Msg::Verified(r) => {
                self.login.busy = false;
                match r {
                    Ok(()) => vec![Cmd::Me],
                    Err(e) => {
                        self.login.code_err = e.said();
                        self.login.code.clear();
                        vec![]
                    }
                }
            }
            Msg::Cfg(what, r) => {
                let Some(c) = &mut self.config else { return vec![] };
                // (the work's Reglas saved: its languages and steps may have changed, read again where it's open)
                let saved = match (&what, &r) {
                    (crate::config::What::SaveRules(p), Ok(_)) => Some(p.clone()),
                    _ => None,
                };
                let a = c.answer(what, r);
                let name = c.name.clone();
                if let Some(url) = a.photo.clone()
                    && let Some(u) = self.me.as_mut().and_then(|m| m.user.as_mut())
                {
                    u.image_url = url;
                }
                if a.signed_out {
                    self.leaving = true;
                    return vec![Cmd::SignOut];
                }
                if let Some((t, e)) = a.say {
                    self.toast(t, e);
                }
                let then: Vec<Cmd> = a.then.into_iter().map(Cmd::Cfg).collect();
                // (the name changed: the top bar and the menus say the new one)
                if a.me
                    && let Some(u) = self.me.as_mut().and_then(|m| m.user.as_mut())
                {
                    u.username = name;
                }
                let mut then = then;
                if let Some(p) = saved {
                    then.push(Cmd::Project(p.clone()));
                    if let Some(ch) = self.nav.chapter.clone().filter(|_| self.nav.work.as_deref() == Some(&p)) {
                        then.push(Cmd::Chapter(p, ch));
                    }
                }
                then
            }
            Msg::NameSaved(r) => {
                let Some(e) = self.name_edit.as_mut() else { return vec![] };
                e.busy = false;
                match r {
                    Ok(()) => {
                        let name = e.text.trim().to_string();
                        self.name_edit = None;
                        if let Some(u) = self.me.as_mut().and_then(|m| m.user.as_mut()) {
                            u.username = name;
                        }
                    }
                    Err(x) => e.err = crate::wording::server_error_es(x.status, &x.error),
                }
                vec![]
            }
            Msg::SignedOut => {
                // (the server ended it under someone at work, not their own Salir: the sign-in says so)
                let ended = !std::mem::take(&mut self.leaving) && matches!(self.screen, Screen::Welcome | Screen::Library | Screen::Page);
                let email = std::mem::take(&mut self.login.email);
                let (last, reach, prefs) = (self.last.take(), std::mem::replace(&mut self.reach, Reach::Unknown), std::mem::take(&mut self.prefs));
                let link = self.link.take();
                let exports = std::mem::take(&mut self.exports);
                *self = State { screen: Screen::Login, last, reach, prefs, link, exports, ..State::default() };
                self.login.email = email;
                if ended {
                    self.login.form_err = SESSION_ENDED.into();
                }
                vec![Cmd::KeepSession]
            }
            Msg::KomaIn(None) | Msg::KomaOut(None) => vec![],
            // (the app takes it: app.rs go_pc)
            Msg::PcReady(_) => vec![],
            Msg::ToPc(ToPcEv::Step { done, total, work }) => {
                self.to_pc = Some(ToPc { done, total, work, error: String::new() });
                vec![]
            }
            // (the app takes a good end: app.rs)
            Msg::ToPc(ToPcEv::Failed(why)) => {
                let t = self.to_pc.get_or_insert_with(ToPc::default);
                t.error = why;
                vec![]
            }
            Msg::ToPc(ToPcEv::Done(_)) => vec![],
            Msg::KomaOut(Some(Ok(path))) => {
                self.toast(format!("Obra exportada en {path}"), false);
                vec![]
            }
            Msg::KomaOut(Some(Err(e))) => {
                self.toast(format!("No se pudo exportar la obra. {e}"), true);
                vec![]
            }
            Msg::KomaIn(Some(Err(e))) => {
                self.toast(format!("No se pudo importar el .koma. {}", crate::wording::server_error_es(e.status, &e.error)), true);
                vec![]
            }
            Msg::KomaIn(Some(Ok(v))) => {
                let name = v["name"].as_str().filter(|n| !n.is_empty()).or(v["id"].as_str()).unwrap_or("La obra").to_string();
                let n = |k: &str| v[k].as_u64().unwrap_or(0) as usize;
                let conflicts = v["conflicts"].as_array().map_or(0, Vec::len);
                let mut line = if v["new"] == true {
                    format!("{name} está en tus obras.")
                } else {
                    let changed = n("added") + n("replaced");
                    if changed == 0 { format!("{name} ya estaba al día.") } else { format!("{name}: {} actualizados.", crate::library::plural(changed, "archivo", "archivos")) }
                };
                if conflicts > 0 {
                    line.push_str(&format!(
                        " {} cambiadas en los dos lados: quedó la tuya y la otra está aparte para elegir.",
                        crate::library::plural(conflicts, "página", "páginas")
                    ));
                }
                self.toast(line, false);
                vec![Cmd::Works]
            }
            Msg::Works(r) => {
                let works = match r {
                    Ok(w) => w,
                    Err(e) => return self.failed(e, |s, m| s.works.keep_or_fail(m)),
                };
                self.offline = None;
                // (each work's chapters, for its progress; the ones gone are forgotten)
                self.lib.retain(|id, _| works.iter().any(|w| &w.id == id));
                let mut cmds = vec![];
                for w in &works {
                    if !self.lib.contains_key(&w.id) {
                        self.lib.insert(w.id.clone(), Load::Loading);
                        cmds.push(Cmd::Project(w.id.clone()));
                    }
                }
                self.works = Load::Ready(works);
                cmds.push(Cmd::Archived);
                let n = self.home_works().len();
                self.home.focus = self.home.focus.filter(|i| *i < n);
                cmds
            }
            Msg::Project(p, r) => {
                match &*r {
                    Ok(proj) => {
                        self.offline = None;
                        self.lib.insert(p.clone(), Load::Ready(proj.clone()));
                    }
                    Err(e) if !matches!(self.lib.get(&p), Some(Load::Ready(_))) => {
                        self.lib.insert(p.clone(), Load::Failed(e.to_string()));
                    }
                    Err(_) => {}
                }
                if self.nav.work.as_deref() != Some(&p) {
                    return vec![];
                }
                match *r {
                    Ok(proj) => {
                        let ch = self.nav.chapter.clone();
                        let gone = ch.as_ref().is_some_and(|c| !proj.chapters.contains(c));
                        self.nav.project = Load::Ready(proj);
                        match ch {
                            // (someone moved or removed the chapter open: the work's list says what is there now)
                            Some(c) if gone => {
                                self.toast(format!("{c} ya no está en la obra"), true);
                                self.nav.want = None;
                                self.go_work();
                                vec![]
                            }
                            Some(c) if self.nav.pages == Load::Idle => self.open_chapter(&c),
                            _ => vec![],
                        }
                    }
                    Err(e) => self.failed(e, |s, m| s.nav.project.keep_or_fail(m)),
                }
            }
            Msg::Chapter(p, ch, r) => {
                if let Ok(c) = &r {
                    self.offline = None;
                    self.pages.insert((p.clone(), ch.clone()), c.clone());
                }
                if self.nav.work.as_deref() != Some(&p) || self.nav.chapter.as_deref() != Some(&ch) {
                    return vec![];
                }
                match r {
                    Ok(c) => {
                        // (the page open stays the same page when the list changes)
                        let open = self.open_page().map(|s| s.page.clone());
                        self.nav.page = open.and_then(|pg| c.pages.iter().position(|s| s.page == pg)).or(self.nav.page.filter(|i| *i < c.pages.len()));
                        if self.nav.page.is_none() && self.screen == Screen::Page {
                            self.screen = Screen::Library;
                        }
                        let want = self.nav.want.take().and_then(|pg| c.pages.iter().position(|s| s.page == pg));
                        self.nav.pages = Load::Ready(c);
                        if let Some(i) = want {
                            self.open_page_at(i);
                        }
                        vec![]
                    }
                    Err(e) => self.failed(e, |s, m| s.nav.pages.keep_or_fail(m)),
                }
            }
            Msg::Event(e) => self.event(e),
            Msg::EventsDown(_) => {
                self.events_live = false;
                if self.events_on && self.jobs.down_since.is_none() {
                    self.jobs.down_since = Some(Instant::now());
                    self.watch.stream_down();
                    // (the stream dropped: is it the server, or only the stream?)
                    return vec![Cmd::Ping];
                }
                vec![]
            }
            Msg::Ping(r) => {
                let was = self.offline.take();
                self.reach = match r {
                    Ok(ms) => {
                        // (back: what failed while it was away is asked again)
                        if was.is_some() && self.signed_in() {
                            self.reach = Reach::Ms(ms);
                            return self.reload().into_iter().filter(|c| *c != Cmd::Ping).collect();
                        }
                        Reach::Ms(ms)
                    }
                    Err(e) => {
                        if e.status == 0 && self.signed_in() {
                            let now = Instant::now();
                            self.offline = Some(Offline { since: was.map_or(now, |o| o.since), asked: now, retrying: false });
                        }
                        Reach::Down(e.to_string())
                    }
                };
                vec![]
            }
            Msg::Activity(Ok(mut a)) => {
                self.offline = None;
                self.watch.activity(&a.agents, library::now_ms());
                // (a question asked while this app wasn't listening: shown as its event would have)
                let mut cmds = vec![];
                for q in std::mem::take(&mut a.asks) {
                    let known = self.watch.get(q["session"].as_str().unwrap_or("").split('|').next().unwrap_or("")).is_some_and(|w| w.asks.iter().any(|x| x.id == q["id"].as_u64().unwrap_or(0)));
                    let call = serde_json::json!({"token": q["session"], "name": q["name"], "kind": "ask", "at": q["at"], "ask": q});
                    if let (false, Ok(d)) = (known, serde_json::from_value::<api::AgentCall>(call)) {
                        let key = q["key"].as_str().unwrap_or_default().to_string();
                        cmds.extend(self.watch_event(&api::Event::Agent(key, d)));
                    }
                }
                a.mine(&self.tab);
                self.online = Some(a);
                cmds
            }
            // (the welcome shows nothing of it then: who is online is a nicety)
            Msg::Activity(Err(_)) => vec![],
            Msg::Done(act, r) => self.done(act, r),
            Msg::Created(r) => {
                let Some(Dialog::NewWork(f)) = &mut self.dialog else { return vec![] };
                f.busy = false;
                match r {
                    Ok(id) => {
                        f.id = Some(id);
                        vec![Cmd::Works]
                    }
                    Err(e) if e.signed_out() => self.update(Msg::SignedOut),
                    Err(e) => {
                        f.err = e.to_string();
                        vec![]
                    }
                }
            }
            Msg::Picked(items, ignored) => {
                let known = match &self.dialog {
                    Some(Dialog::NewWork(f)) => library::known_of(f.id.as_deref().and_then(|id| self.project(id))),
                    _ => return vec![],
                };
                let Some(Dialog::NewWork(f)) = &mut self.dialog else { return vec![] };
                f.picking = false;
                if items.is_empty() {
                    if let Some(why) = ignored.first() {
                        f.err = format!("Nada para subir: {why}");
                    }
                    return vec![];
                }
                f.plan = library::plan(&items, &known);
                // (dropped on the works: the work takes the name of the folder or archive they came in)
                if f.id.is_none() && f.name.trim().is_empty() {
                    f.name = library::name_from(&items);
                }
                f.picked = items;
                f.ignored = ignored;
                f.err.clear();
                vec![]
            }
            Msg::Archived(r) => {
                match r {
                    Ok(a) => self.archived = Some(a),
                    Err(e) if e.signed_out() => return self.update(Msg::SignedOut),
                    // (not an owner after all, or an older server: nothing archived to show)
                    Err(_) => self.archived = Some(vec![]),
                }
                if self.archived.as_ref().is_some_and(Vec::is_empty) {
                    self.home.archived = false;
                }
                vec![]
            }
            Msg::Uploaded { ok, why } => {
                if let Some(Dialog::NewWork(f)) = &mut self.dialog
                    && let Some(u) = &mut f.upload
                {
                    if ok {
                        u.done += 1
                    } else {
                        u.failed += 1
                    }
                    if let Some(w) = why {
                        u.why.push(w);
                    }
                }
                vec![]
            }
            Msg::UploadEnd(r) => {
                let Some(Dialog::NewWork(f)) = self.dialog.take() else { return vec![] };
                let id = f.id.clone().unwrap_or_default();
                let failed = f.upload.as_ref().map(|u| u.failed).unwrap_or(0);
                let why = f.upload.as_ref().map(|u| u.why.clone()).unwrap_or_default();
                match r {
                    Err(e) => {
                        self.toast(format!("No se pudo subir. {e}"), true);
                    }
                    Ok(()) if failed > 0 => self.toast(library::upload_failures(failed, &why), true),
                    Ok(()) => {
                        let names: Vec<&str> = f.plan.iter().filter(|c| c.goes()).map(|c| c.name.as_str()).collect();
                        self.toast(format!("Listo: {}", names.join(", ")), false);
                        // (a volume that went up as one chapter: Fire Punch's 207 pages held 8 chapters, found after
                        // a night of work)
                        if let Some(big) = f.plan.iter().filter(|c| c.goes()).find(|c| c.pages.len() >= VOLUME_PAGES) {
                            self.toast(
                                format!(
                                    "{} tiene {} páginas: si es un tomo con varios capítulos, pártelo antes de trabajarlo. Un agente lo hace con «parte este tomo en capítulos».",
                                    big.name,
                                    big.pages.len()
                                ),
                                false,
                            );
                        }
                    }
                }
                let mut cmds = vec![Cmd::Works];
                self.lib.remove(&id);
                // (one chapter: its pages; several: the work, with all of them)
                let going: Vec<String> = f.plan.iter().filter(|c| c.goes()).map(|c| c.name.clone()).collect();
                match going.as_slice() {
                    [one] => cmds.extend(self.go(&id, one, "")),
                    _ if self.nav.work.as_deref() == Some(&id) => self.go_work(),
                    _ => cmds.extend(self.open_work(&id)),
                }
                // (Añadir capítulo on the work open: its chapters read again)
                if !cmds.contains(&Cmd::Project(id.clone())) {
                    cmds.push(Cmd::Project(id));
                }
                cmds
            }
            Msg::JobLists(Ok(list)) => {
                self.jobs.active = list.iter().filter(|j| j.active()).map(|j| (j.id, j.clone())).collect();
                self.jobs.errors = crate::jobs::errors_of(&list, library::now_ms());
                let p = &self.jobs.panel;
                self.jobs.errors.retain(|_, j| p.listed(j.ended, true));
                vec![]
            }
            Msg::JobLists(Err(e)) => self.failed(e, |_, _| {}),
            Msg::JobLog(id, r) => {
                let Some(l) = self.jobs.panel.logs.get_mut(&id) else { return vec![] };
                *l = match r {
                    Ok(j) => Load::Ready(crate::jobs::clean_log(&j.log)),
                    Err(e) => Load::Failed(e.to_string()),
                };
                vec![]
            }
            Msg::PhotoPicked(r) => {
                if let Some(c) = &mut self.config {
                    c.photo_picked(r);
                }
                vec![]
            }
            Msg::Scans(r) => self.scans_answered(r),
            Msg::Billing(scan, r) => {
                if let Some(Dialog::Billing(v)) = &mut self.dialog
                    && v.scan == scan
                {
                    v.load = match r {
                        Ok(b) => Load::Ready(b),
                        Err(e) => Load::Failed(e.said()),
                    };
                }
                vec![]
            }
            Msg::GroupMade(r) => {
                self.login.busy = false;
                match r {
                    Ok(list) => {
                        self.login.group.clear();
                        if matches!(self.dialog, Some(Dialog::GroupJoin(_))) {
                            self.dialog = None;
                            self.toast("Grupo creado. Ya estás en él", false);
                        }
                        self.scans_answered(Ok(list))
                    }
                    Err(e) if e.signed_out() => self.update(Msg::SignedOut),
                    Err(e) => {
                        match &mut self.dialog {
                            Some(Dialog::GroupJoin(j)) => (j.busy, j.name_err) = (false, e.said()),
                            _ => self.login.group_err = e.said(),
                        }
                        vec![]
                    }
                }
            }
            Msg::Group(id, r) => {
                let Some(Dialog::Group(v)) = &mut self.dialog else { return vec![] };
                if v.id != id {
                    return vec![];
                }
                (v.busy, v.removing) = (false, None);
                match r {
                    Ok(g) => {
                        v.name = g.nombre.clone();
                        // (the link asked for, here: the window copies it)
                        v.copy &= g.enlace.is_some();
                        v.load = Load::Ready(g);
                        vec![]
                    }
                    Err(e) if e.signed_out() => self.update(Msg::SignedOut),
                    Err(e) => {
                        v.copy = false;
                        if matches!(v.load, Load::Ready(_)) {
                            self.toast(e.said(), true);
                        } else {
                            v.load = Load::Failed(e.said());
                        }
                        vec![]
                    }
                }
            }
            Msg::GroupInvited(id, email, r) => {
                let Some(Dialog::Group(v)) = &mut self.dialog else { return vec![] };
                if v.id != id {
                    return vec![];
                }
                v.sending = false;
                match r {
                    Ok(g) => {
                        v.email.clear();
                        v.load = Load::Ready(g);
                        self.toast(format!("Invitación enviada a {email}"), false);
                        vec![]
                    }
                    Err(e) if e.signed_out() => self.update(Msg::SignedOut),
                    Err(e) => {
                        v.email_err = e.said();
                        vec![]
                    }
                }
            }
            Msg::GroupJoined(r) => {
                self.login.busy = false;
                match r {
                    Ok(list) => {
                        self.login.join.clear();
                        if matches!(self.dialog, Some(Dialog::GroupJoin(_))) {
                            self.dialog = None;
                        }
                        let name = list.scan.and_then(|id| list.scans.iter().find(|s| s.id == id)).map(|s| s.nombre.clone()).unwrap_or_default();
                        self.toast(format!("Ya estás en {name}"), false);
                        self.scans_answered(Ok(list))
                    }
                    Err(e) if e.signed_out() => self.update(Msg::SignedOut),
                    Err(e) => {
                        match &mut self.dialog {
                            Some(Dialog::GroupJoin(j)) => (j.busy, j.link_err) = (false, e.said()),
                            _ => self.login.join_err = e.said(),
                        }
                        vec![]
                    }
                }
            }
            Msg::Publish(crate::publish::Call::Replace(pg), r) => {
                match r {
                    Ok(_) => self.toast(format!("{pg} reemplazada en Capibara Traductor, en su lugar del capítulo"), false),
                    Err(e) => self.toast(e.said(), true),
                }
                vec![]
            }
            Msg::Publish(call, r) => {
                let Some(Dialog::Publish(v)) = &mut self.dialog else { return vec![] };
                let next = v.got(&call, r.map_err(|e| e.said()));
                self.publish_cmds(next)
            }
            Msg::GroupLeft(r) => match r {
                Ok(list) => {
                    if let Some(Dialog::Group(v)) = &self.dialog {
                        self.toast(format!("Saliste de {}", v.name), false);
                    }
                    self.dialog = None;
                    self.scans_answered(Ok(list))
                }
                Err(e) if e.signed_out() => self.update(Msg::SignedOut),
                Err(e) => {
                    if let Some(Dialog::Group(v)) = &mut self.dialog {
                        (v.busy, v.leaving) = (false, false);
                    }
                    self.toast(e.said(), true);
                    vec![]
                }
            },
            Msg::ScanSet(r) => match r {
                Ok(list) => self.scans_answered(Ok(list)),
                Err(e) => {
                    self.toast(e.said(), true);
                    vec![]
                }
            },
            Msg::PageData(key, r) => self.page_data(key, r),
            Msg::PageAhead(key, r) => {
                if let (Ok(d), Some(slot)) = (r, self.ahead_pages.get_mut(&key)) {
                    *slot = Some(d);
                }
                vec![]
            }
            Msg::Script { key, lang, saved, r } => self.script(key, lang, r, saved),
            Msg::ScriptKept { key, op } => {
                if key != self.pg.key {
                    self.guion_kept.push((key, op));
                }
                vec![]
            }
            Msg::ScriptUndone { key, lang, r } => {
                self.script_undone(key, lang, r);
                vec![]
            }
            Msg::Tags(p, r) => {
                match r {
                    Ok(t) => self.pg.tags = Some((p, t)),
                    // (the guion is drawn plain then: its tags are a nicety)
                    Err(e) if e.signed_out() => return self.update(Msg::SignedOut),
                    Err(_) => {}
                }
                vec![]
            }
            Msg::PageJobs(r) => {
                self.page_jobs(r);
                vec![]
            }
            Msg::Capibot(work, r) => self.capibot_read(&work, r),
            Msg::CapibotChat(work, r) => self.capibot_chat_read(&work, r),
            Msg::CapibotSaid(r) => self.capibot_said(r),
            Msg::CapibotMemory(work, r) => self.capibot_memory_read(&work, r),
            Msg::CapibotMemorySaved(work, r) => self.capibot_memory_saved(&work, r),
            Msg::CapibotStarted(r) => self.capibot_started(r),
            Msg::CapibotStopped(r) => {
                match r {
                    Ok(_) => self.toast("Capibot se detuvo. Lo que ya hizo queda hecho", false),
                    Err(e) => self.toast(format!("No se pudo detener: {}", e.said()), true),
                }
                vec![]
            }
            Msg::Tokens(r) => {
                self.tokens.answer(r);
                vec![]
            }
            Msg::TokenSaved(r) => self.token_saved(r),
            Msg::TokenRevoked(id, r) => {
                match r {
                    Ok(_) => {
                        if let Load::Ready(l) = &mut self.tokens.list {
                            l.retain(|t| t.id != id);
                        }
                        self.toast("Token revocado: su agente ya no puede llamar", false);
                    }
                    Err(e) => self.toast(e.to_string(), true),
                }
                self.tokens_refresh(true)
            }
            Msg::Agents(key, r) => {
                self.agents(key, r);
                vec![]
            }
            Msg::PaidAi(r) => {
                let (on, down) = r.unwrap_or((false, None));
                self.pg.paid_ai = Some(on);
                self.pg.claude_down = down;
                if let Some(c) = &mut self.config {
                    c.paid_ai = self.pg.paid_ai == Some(true);
                }
                vec![]
            }
            Msg::Acted(said, r) => self.acted(said, r),
            Msg::RealSize(key, found) => {
                if self.pg.flow.real_of == key {
                    self.pg.flow.real = found;
                }
                vec![]
            }
            Msg::ExportRead(r) => {
                if let Some(Dialog::Export(d)) = &mut self.dialog {
                    match r {
                        Ok(info) => d.read(info),
                        Err(e) => d.info = Load::Failed(e.to_string()),
                    }
                }
                vec![]
            }
            Msg::ExportPicked(dir) => {
                if let (Some(Dialog::Export(d)), Some(dir)) = (&mut self.dialog, dir) {
                    d.parent = dir;
                    d.err.clear();
                }
                vec![]
            }
            Msg::ExportStep(id, step) => self.export_step(id, step),
            Msg::ReplicaRead { key, to, read } => {
                if key == self.pg.key {
                    self.pg.others_guion = Some((format!("{key}/{to}"), read));
                }
                vec![]
            }
            Msg::ReplicaPages(p) => {
                if let Some(Dialog::Replica(d)) = &mut self.dialog {
                    d.pages = Some(p);
                }
                vec![]
            }
            Msg::ReplicaStep(id, step) => self.replica_step(id, step),
            Msg::TranslatePrice(key, r) => self.translate_priced(&key, r),
            Msg::TranslateStarted(sheet, retry, r) => self.translate_started(*sheet, retry, r),
            Msg::TranslateRun(id, r) => self.translate_answer(id, r),
            Msg::GlossaryStarted(r) => self.glossary_started(r),
            Msg::GlossaryRun(id, r) => self.glossary_answer(id, r),
            Msg::Org(a) => self.shelf_answer(a),
            Msg::Reviewed(key, r) => {
                if key == self.pg.key {
                    self.pg.review = Some(match r {
                        Ok(v) => Load::Ready(v),
                        Err(e) => Load::Failed(e.to_string()),
                    });
                    self.pg.review_stale = false;
                    self.pg.review_nav = Default::default();
                    let ok = matches!(self.pg.review, Some(Load::Ready(_)));
                    if let Some(at) = self.pg.review_since.take().filter(|_| ok) {
                        return self.tool_ran(crate::tools::REVIEW_PAGE, crate::library::now_ms().saturating_sub(at) as f64, "");
                    }
                }
                vec![]
            }
            Msg::ToolJobs(p, r) => {
                if crate::pagestate::split_key(&self.pg.key).is_some_and(|(w, _, _)| w == p) {
                    self.pg.tool_jobs = match r {
                        Ok(v) => Load::Ready(v),
                        Err(e) => Load::Failed(e.to_string()),
                    };
                }
                vec![]
            }
        }
    }

    /// A rename or a delete answered: said in a toast, the library read again.
    fn done(&mut self, act: Act, r: Res<()>) -> Vec<Cmd> {
        let busy = matches!(
            &self.dialog,
            Some(
                Dialog::Rename { busy: true, .. } | Dialog::Delete { busy: true, .. } | Dialog::NewFolder { busy: true, .. } | Dialog::Move { busy: true, .. }
            )
        );
        if let Err(e) = r {
            if e.signed_out() {
                return self.update(Msg::SignedOut);
            }
            match &mut self.dialog {
                Some(
                    Dialog::Rename { err, busy, .. } | Dialog::Delete { err, busy, .. } | Dialog::NewFolder { err, busy, .. } | Dialog::Move { err, busy, .. },
                ) => {
                    *err = e.to_string();
                    *busy = false;
                }
                _ => {
                    self.toast(e.to_string(), true);
                    // (what the connection or the server dropped can go again from the toast; a refusal can't)
                    if e.retriable()
                        && let Some(t) = self.toasts.last_mut()
                    {
                        t.retry = Some(vec![act.again()]);
                    }
                }
            }
            return vec![];
        }
        if busy {
            self.dialog = None;
        }
        let work = match &act {
            Act::Renamed { work, .. } | Act::Deleted { work, .. } | Act::Folder { work, .. } | Act::Moved { work, .. } | Act::Archived { work, .. } => {
                work.clone()
            }
        };
        let mut cmds = vec![Cmd::Works, Cmd::Project(work.clone())];
        match act {
            Act::Renamed { chapter: None, .. } => {}
            Act::Renamed { chapter: Some(ch), to, .. } => {
                if self.nav.work.as_deref() == Some(&work) && self.nav.chapter.as_deref() == Some(&ch) {
                    self.nav.chapter = Some(to);
                }
            }
            Act::Deleted { chapter: None, .. } => {
                self.toast("Obra eliminada", false);
                self.lib.remove(&work);
                self.prefs.open_works.remove(&work);
                self.prefs.recent.retain(|h| h.work != work);
                cmds = vec![Cmd::Works, Cmd::KeepPrefs];

                if self.nav.work.as_deref() == Some(&work) {
                    self.go_library();
                }
            }
            Act::Folder { path, .. } => {
                // (the folder it went into shows it)
                let p = library::parent(&path);
                if !p.is_empty() {
                    self.prefs.shut.remove(&format!("{work}/{p}"));
                }
            }
            Act::Moved { from, to, folder, .. } => {
                // (the chapter open, or one inside the folder moved, follows)
                if self.nav.work.as_deref() == Some(&work)
                    && let Some(ch) = self.nav.chapter.clone()
                {
                    let now = if ch == from {
                        Some(to.clone())
                    } else if folder {
                        ch.strip_prefix(&format!("{from}/")).map(|rest| format!("{to}/{rest}"))
                    } else {
                        None
                    };
                    if let Some(now) = now {
                        self.pages.remove(&(work.clone(), ch));
                        self.nav.chapter = Some(now.clone());
                        cmds.push(Cmd::Chapter(work.clone(), now));
                    }
                }
            }
            Act::Archived { archived, .. } => {
                let title = self.title(&work);
                if archived {
                    self.toast(format!("{title} archivada: la recuperas en Archivadas"), false);
                    self.prefs.open_works.remove(&work);
                    self.prefs.recent.retain(|h| h.work != work);
                    self.lib.remove(&work);
                    cmds = vec![Cmd::Works, Cmd::KeepPrefs];
                    if self.nav.work.as_deref() == Some(&work) {
                        self.go_library();
                    }
                } else {
                    self.toast("Obra recuperada", false);
                }
            }
            Act::Deleted { chapter: Some(path), folder: true, .. } => {
                self.toast(format!("Carpeta {path} eliminada"), false);
                let pre = format!("{path}/");
                self.pages.retain(|(w, c), _| !(*w == work && c.starts_with(&pre)));
                self.prefs.shut.remove(&format!("{work}/{path}"));
                // (the chapter open was inside it: back to the work)
                if self.nav.work.as_deref() == Some(&work) && self.nav.chapter.as_ref().is_some_and(|c| c.starts_with(&pre)) {
                    self.nav.chapter = None;
                    self.nav.pages = Load::Idle;
                    self.nav.page = None;
                    self.screen = Screen::Library;
                }
            }
            Act::Deleted { chapter: Some(ch), .. } => {
                self.toast("Capítulo eliminado", false);
                self.pages.remove(&(work.clone(), ch.clone()));
                if self.nav.work.as_deref() == Some(&work) && self.nav.chapter.as_deref() == Some(&ch) {
                    self.nav.chapter = None;
                    self.nav.pages = Load::Idle;
                    self.nav.page = None;
                    self.screen = Screen::Library;
                }
            }
        }
        cmds
    }

    /// A call that failed: signed out sends back to the sign-in, anything else is shown where it was asked.
    fn failed(&mut self, e: ApiError, set: impl FnOnce(&mut State, String)) -> Vec<Cmd> {
        if e.signed_out() {
            return self.update(Msg::SignedOut);
        }
        set(self, e.to_string());
        if e.status == 0 && self.signed_in() && self.offline.is_none() {
            let now = Instant::now();
            self.offline = Some(Offline { since: now, asked: now, retrying: false });
        }
        vec![]
    }

    /// Reintentar (or the server back): the server asked again, and what is on screen reloaded.
    pub fn retry(&mut self) -> Vec<Cmd> {
        if let Some(o) = self.offline.as_mut() {
            if o.retrying {
                return vec![];
            }
            o.retrying = true;
            o.asked = Instant::now();
        }
        vec![Cmd::Ping]
    }

    /// Reintentar on what failed to load: the server asked again and what is on screen reloaded.
    pub fn retry_all(&mut self) -> Vec<Cmd> {
        let mut cmds = self.retry();
        cmds.extend(self.reload().into_iter().filter(|c| *c != Cmd::Ping));
        if self.works.ready().is_none() {
            self.works = Load::Loading;
        }
        if self.nav.chapter.is_some() && self.nav.pages.ready().is_none() {
            self.nav.pages = Load::Loading;
        }
        cmds
    }

    /// While the server doesn't answer, it is asked again every so often by itself.
    pub fn offline_due(&mut self, now: Instant) -> Vec<Cmd> {
        match &mut self.offline {
            Some(o) if !o.retrying && now.saturating_duration_since(o.asked) >= OFFLINE_EVERY => {
                o.asked = now;
                vec![Cmd::Ping]
            }
            _ => vec![],
        }
    }

    /// What the screen shows, asked again (also the lists' reload button).
    pub fn reload(&mut self) -> Vec<Cmd> {
        let mut cmds = vec![Cmd::Works, Cmd::Activity, Cmd::Ping, Cmd::JobLists];
        if let Some(w) = self.nav.work.clone() {
            cmds.push(Cmd::Project(w.clone()));
            if let Some(ch) = self.nav.chapter.clone() {
                cmds.push(Cmd::Chapter(w, ch));
            }
        }
        if !self.events_on || self.jobs.down_since.is_some() {
            self.events_on = true;
        }
        cmds
    }

    fn event(&mut self, e: Event) -> Vec<Cmd> {
        // (the first event after the stream came back: what Capibot did meanwhile is read once more)
        if self.jobs.down_since.take().is_some() {
            self.capibot_stale();
        }
        let mut cmds = self.watch_event(&e);
        cmds.extend(self.capibot_event(&e));
        cmds.extend(self.page_event(&e));
        cmds.extend(self.library_event(e));
        cmds
    }

    fn library_event(&mut self, e: Event) -> Vec<Cmd> {
        match e {
            // (who is connected says why an upscale waits)
            Event::Compute => {
                self.activity_within(Duration::ZERO);
                vec![]
            }
            Event::Job(j) => {
                crate::jobs::note_error(&mut self.jobs.errors, &j, library::now_ms());
                let p = &self.jobs.panel;
                self.jobs.errors.retain(|_, j| p.listed(j.ended, true));
                self.jobs.panel.follow(&j);
                if j.active() {
                    self.jobs.active.insert(j.id, j);
                    vec![]
                } else {
                    self.jobs.active.remove(&j.id);
                    // (what it did may be what a GPU was waiting for)
                    self.activity_within(ACTIVITY_AFTER_JOB);
                    // (its work's progress read again)
                    let p = j.project.clone();
                    self.jobs.ended = Some((j, Instant::now()));
                    if self.lib.contains_key(&p) { vec![Cmd::Project(p)] } else { vec![] }
                }
            }
            // (its pictures' versions changed: the chapter is asked again)
            Event::Page(key) => {
                let mut cmds = match (&self.nav.work, &self.nav.chapter) {
                    (Some(p), Some(ch)) if key.strip_prefix(&format!("{p}/{ch}/")).is_some_and(|pg| !pg.contains('/')) => {
                        vec![Cmd::Chapter(p.clone(), ch.clone())]
                    }
                    _ => vec![],
                };
                // (a chapter open in the tree follows too)
                if let Some(k) = self.home.peek.iter().find(|(p, ch)| key.strip_prefix(&format!("{p}/{ch}/")).is_some_and(|pg| !pg.contains('/'))) {
                    let c = Cmd::Chapter(k.0.clone(), k.1.clone());
                    if !cmds.contains(&c) {
                        cmds.push(c);
                    }
                }
                cmds
            }
            // (the works read again bring Archivadas along: someone may have archived one)
            Event::Library(p, data) => {
                self.activity_within(ACTIVITY_AFTER_MOVE);
                if self.nav.work.as_deref() == Some(&p) {
                    self.open_chapter_changed(&data);
                }
                // (someone reordered, added or removed pages: the chapter on screen follows)
                let open = self.nav.chapter.clone().filter(|_| self.nav.work.as_deref() == Some(&p));
                let mut cmds = vec![Cmd::Project(p.clone()), Cmd::Works];
                cmds.extend(open.map(|ch| Cmd::Chapter(p, ch)));
                cmds
            }
            // (who has them open reads them again; a page's panel with a change of its own waiting saves first, and its save is told too)
            Event::Tags(p, _) => {
                if self.config.is_some() {
                    self.tags_told.push(p.clone());
                }
                if self.pg.tags.as_ref().is_some_and(|(w, _)| *w == p) && !self.pg.tags_saving { vec![Cmd::Tags(p)] } else { vec![] }
            }
            Event::Presence => {
                self.activity_within(ACTIVITY_AFTER_MOVE);
                vec![]
            }
            // (a chapter that left the server's disk: the one on screen says it's coming, and is read again once it's back)
            Event::Fetch(p, ch, done) => {
                let here = self.nav.work.as_deref() == Some(&p) && self.nav.chapter.as_deref() == Some(&ch);
                if !done {
                    if here {
                        self.fetching = Some((p, ch));
                    }
                    return vec![];
                }
                if self.fetching.as_ref().is_some_and(|f| f.0 == p && f.1 == ch) {
                    self.fetching = None;
                }
                if here { vec![Cmd::Chapter(p, ch)] } else { vec![] }
            }
            Event::Agent(..) | Event::Ops(..) | Event::Capibot(..) | Event::Other => vec![],
        }
    }

    /// Who is where is asked again within this while (a few changes together are one question).
    fn activity_within(&mut self, d: Duration) {
        let at = Instant::now() + d;
        if self.activity_soon.is_none_or(|t| t > at) {
            self.activity_soon = Some(at);
        }
    }

    /// Who is where follows what moves (and every little while, for the agents that go idle); the person's scans, every
    /// minute.
    pub fn people_due(&mut self, now: Instant) -> Vec<Cmd> {
        if !self.signed_in() {
            return vec![];
        }
        let mut cmds = vec![];
        let every = !self.screen.is_welcome() && self.activity_at.is_none_or(|t| now.saturating_duration_since(t) >= ACTIVITY_EVERY);
        if every || self.activity_soon.is_some_and(|t| now >= t) {
            self.activity_soon = None;
            self.activity_at = Some(now);
            cmds.push(Cmd::Activity);
        }
        cmds
    }

    /// The person's scans, asked every minute while connected (a permission removed, a balance moved), on the screens with
    /// no access too (so they change by themselves when it's given).
    pub fn scans_due(&mut self, now: Instant) -> Vec<Cmd> {
        if self.me.as_ref().and_then(|m| m.user.as_ref()).is_none() || self.scans_at.is_some_and(|t| now.saturating_duration_since(t) < SCANS_EVERY) {
            return vec![];
        }
        self.scans_at = Some(now);
        vec![Cmd::Scans]
    }

    /// `api/scans` answered: kept; a change of the scan it's on, or of which way it goes, takes the screens with it.
    fn scans_answered(&mut self, r: Res<api::ScanList>) -> Vec<Cmd> {
        let list = match r {
            Ok(l) => l,
            Err(e) if e.signed_out() => return self.update(Msg::SignedOut),
            // (503 and the like: the screen stays, it's asked again in a minute)
            Err(_) => return vec![],
        };
        let Some(me) = self.me.as_mut() else { return vec![] };
        let (was_scan, was_gate) = (me.scan, std::mem::replace(&mut me.gate, list.gate.clone()));
        me.scans = list.scans;
        me.scan = list.scan;
        let scan = me.scan;
        // (no access any more, or back: the screen said by `auth/me`)
        if list.gate != was_gate && (list.gate != "in" || was_gate != "in") {
            return vec![Cmd::Me];
        }
        if scan != was_scan { self.scan_changed() } else { vec![] }
    }

    /// The person is on another scan: the library is that scan's, what belongs to the other is closed, nothing stale.
    fn scan_changed(&mut self) -> Vec<Cmd> {
        if matches!(self.screen, Screen::Library | Screen::Page) {
            self.screen = Screen::Library;
        }
        self.config = None;
        self.menu = None;
        self.finder = None;
        self.translate = None;
        self.dialog = None;
        self.last = None;
        self.nav = Nav::default();
        self.works = Load::Loading;
        self.lib.clear();
        self.archived = None;
        vec![Cmd::KeepPrefs, Cmd::Works, Cmd::Activity, Cmd::JobLists]
    }

    /// Facturación del scan, opened from the scan's list (only with `puedeGastar`).
    pub fn open_billing(&mut self, s: &api::Scan) -> Vec<Cmd> {
        if !s.puede_gastar {
            return vec![];
        }
        self.dialog = Some(Dialog::Billing(Box::new(crate::billing::View::new(s))));
        vec![Cmd::Billing(s.id)]
    }

    /// Recargar: Capibara's finance page opened (the caller opens it); back in the app the balance is asked again.
    pub fn recargar(&mut self) {
        self.recargar_at = Some(crate::library::now_ms());
    }

    /// The window got the focus back: after Recargar, the balance (and the billing open) asked again at once, so a
    /// top-up just made shows within seconds.
    pub fn focus_changed(&mut self, focused: bool) -> Vec<Cmd> {
        let back = focused && !self.focused;
        self.focused = focused;
        let recent = self.recargar_at.is_some_and(|at| crate::library::now_ms().saturating_sub(at) < crate::billing::RECARGA_WATCH_MS);
        if !back || !recent {
            return vec![];
        }
        self.scans_at = Some(Instant::now());
        let mut cmds = vec![Cmd::Scans];
        if let Some(Dialog::Billing(v)) = &self.dialog {
            cmds.push(Cmd::Billing(v.scan));
        }
        cmds
    }

    /// Moved to another scan from the top bar's list.
    pub fn choose_scan(&mut self, id: i64) -> Vec<Cmd> {
        if self.me.as_ref().and_then(|m| m.scan) == Some(id) {
            return vec![];
        }
        vec![Cmd::SetScan(id)]
    }

    /// The window's title: the place, then the name and the version running ([`crate::title()`]), on every screen.
    pub fn window_title(&self) -> String {
        let app = crate::app_title();
        if !matches!(self.screen, Screen::Library | Screen::Page) {
            return app;
        }
        let Some(w) = &self.nav.work else { return app };
        let work = self.title(w);
        match (&self.nav.chapter, self.open_page().filter(|_| self.screen == Screen::Page)) {
            (Some(ch), Some(pg)) => format!("{} de {ch}, {work} | {app}", pg.page),
            (Some(ch), None) => format!("{ch}, {work} | {app}"),
            _ => format!("{work} | {app}"),
        }
    }

    /// The link to the place open: the work, its chapter, the page and its step.
    pub fn here_link(&self) -> Option<crate::link::Place> {
        let work = self.nav.work.clone()?;
        let mut l = crate::link::Place { work, ..Default::default() };
        if let Some(ch) = &self.nav.chapter {
            l.chapter = ch.clone();
            if self.screen == Screen::Page
                && let Some(pg) = self.open_page()
            {
                l.page = pg.page.clone();
                l.step = self.pg.step.clone();
            }
        }
        Some(l)
    }

    /// A link that opened the app: a place opens now if the works are open, else after the sign-in and the models
    /// (`follow_link`).
    pub fn link_arrived(&mut self, text: &str) -> Vec<Cmd> {
        if text.to_lowercase().ends_with(".koma") {
            return vec![Cmd::KomaIn(Some(text.to_string()))];
        }
        let Some(place) = crate::link::parse(text) else {
            self.toast("Ese enlace no lleva a ninguna parte.", true);
            return vec![];
        };
        self.link = Some(place);
        if matches!(self.screen, Screen::Library | Screen::Page) { self.follow_link() } else { vec![] }
    }

    /// The place of the link waiting, opened.
    pub fn follow_link(&mut self) -> Vec<Cmd> {
        let Some(l) = self.link.take() else { return vec![] };
        self.config = None;
        self.dialog = None;
        if !l.step.is_empty() {
            self.set_step(&l.step, false);
        }
        self.go(&l.work, &l.chapter, &l.page)
    }

    /// The stream went down a while ago: ask for it again.
    pub fn events_due(&self, now: Instant) -> bool {
        self.events_on && self.jobs.down_since.is_some_and(|t| now.saturating_duration_since(t) >= EVENTS_RETRY)
    }

    pub fn events_retrying(&mut self) {
        self.jobs.down_since = Some(Instant::now());
        self.events_live = true;
    }

    /// Where the app is now, as the server's presence takes it (none signed out).
    pub fn place(&self) -> Option<Place> {
        if !self.signed_in() {
            return None;
        }
        let mut p = Place { tab: self.tab.clone(), ..Place::default() };
        if matches!(self.screen, Screen::Library | Screen::Page)
            && let Some(w) = &self.nav.work
        {
            p.project = w.clone();
            if let Some(ch) = &self.nav.chapter {
                p.chapter = ch.clone();
                if self.screen == Screen::Page
                    && let Some(pg) = self.open_page()
                {
                    p.page = pg.page.clone();
                    p.step = self.pg.step.clone();
                }
            }
        }
        Some(p)
    }

    /// The place told when it changes, and again every little while as a heartbeat.
    pub fn presence_due(&mut self, now: Instant) -> Vec<Cmd> {
        let Some(p) = self.place() else {
            self.told = None;
            return vec![];
        };
        if self.told.as_ref().is_some_and(|(q, at)| *q == p && now.saturating_duration_since(*at) < PRESENCE_EVERY) {
            return vec![];
        }
        self.told = Some((p.clone(), now));
        vec![Cmd::Presence(p)]
    }

    /// The welcome asks the server again every little while: how fast it answers and, signed in, who is online.
    pub fn welcome_due(&mut self, now: Instant) -> Vec<Cmd> {
        if self.asked_at.is_some_and(|t| now.saturating_duration_since(t) < WELCOME_EVERY) {
            return vec![];
        }
        match (self.screen.is_welcome(), self.signed_in()) {
            (true, true) => {
                self.asked_at = Some(now);
                vec![Cmd::Ping, Cmd::Activity]
            }
            (true, false) => {
                self.asked_at = Some(now);
                vec![Cmd::Ping]
            }
            // (off the welcome: people_due)
            (false, _) => vec![],
        }
    }

    /// The place open now, to keep for the next start (none on the welcome, or while a place is being reopened).
    pub fn here(&self) -> Option<Here> {
        if !matches!(self.screen, Screen::Library | Screen::Page) || self.nav.want.is_some() {
            return None;
        }
        let work = self.nav.work.clone()?;
        let chapter = self.nav.chapter.clone().unwrap_or_default();
        let title = self
            .works
            .ready()
            .and_then(|w| w.iter().find(|w| w.id == work).map(|w| w.name().to_string()))
            .or_else(|| self.nav.project.ready().and_then(|p| p.rules_title.clone()))
            .unwrap_or_else(|| work.clone());
        let pg = self.open_page().filter(|_| self.screen == Screen::Page);
        let step = if pg.is_some() { self.pg.step.clone() } else { String::new() };
        Some(Here { work, title, chapter, page: pg.map(|p| p.page.clone()), step, v: pg.map_or(0, |p| p.stamp), at: 0 })
    }

    /// The place open changed: keep it.
    pub fn remember(&mut self) -> Vec<Cmd> {
        match self.here() {
            // (the same place, whenever it was left)
            Some(mut h) if self.last.as_ref().map(|l| Here { at: 0, ..l.clone() }) != Some(h.clone()) => {
                h.at = crate::library::now_ms();
                // (Recientes: one place per work, the newest first)
                let r = &mut self.prefs.recent;
                r.retain(|x| x.work != h.work);
                r.insert(0, h.clone());
                r.truncate(RECENT);
                if let Some(pg) = &h.page {
                    self.prefs.left.insert(h.work.clone(), (h.chapter.clone(), pg.clone()));
                }
                self.last = Some(h);
                vec![Cmd::KeepLast, Cmd::KeepPrefs]
            }
            _ => vec![],
        }
    }

    // ---- what the person does

    /// The logo: back to the welcome (the work open stays open behind it).
    pub fn welcome(&mut self) {
        self.screen = Screen::Welcome;
        // (asked again at once: the numbers there are fresh)
        self.asked_at = None;
    }

    /// Ir a las obras: the works list.
    pub fn go_library(&mut self) {
        self.nav = Nav::default();
        self.screen = Screen::Library;
    }

    /// Seguir donde lo dejaste: the work, its chapter and the page, opened again.
    pub fn resume(&mut self) -> Vec<Cmd> {
        let Some(h) = self.last.clone() else { return vec![] };
        if !h.step.is_empty() {
            self.pg.step = h.step;
        }
        self.nav =
            Nav { work: Some(h.work.clone()), project: Load::Loading, chapter: (!h.chapter.is_empty()).then_some(h.chapter), want: h.page, ..Nav::default() };
        self.screen = Screen::Library;
        vec![Cmd::Project(h.work)]
    }

    /// Mandarme el código.
    pub fn send_code(&mut self) -> Vec<Cmd> {
        let l = &mut self.login;
        let who = l.email.trim().to_string();
        l.email_err = if who.is_empty() { "Escribe tu correo o tu usuario de Capibara.".into() } else { String::new() };
        l.form_err.clear();
        if !l.email_err.is_empty() || l.busy {
            return vec![];
        }
        l.busy = true;
        vec![Cmd::SendCode(who)]
    }

    pub fn resend(&mut self) -> Vec<Cmd> {
        if self.login.resend_in(Instant::now()) > 0 || self.login.busy {
            return vec![];
        }
        self.login.busy = true;
        vec![Cmd::SendCode(self.login.email.trim().to_string())]
    }

    /// The code field changed: XXXX-XXXX as it's typed or pasted; whole, it goes by itself.
    pub fn code_typed(&mut self) -> Vec<Cmd> {
        let d = code_of(&self.login.code);
        self.login.code = d.clone();
        if d.len() < CODE_LEN {
            if !d.is_empty() {
                self.login.code_err.clear();
            }
            return vec![];
        }
        if self.login.busy {
            return vec![];
        }
        self.login.code_err.clear();
        self.login.busy = true;
        vec![Cmd::Verify { email: self.login.email.trim().to_string(), code: d }]
    }

    /// «Es el correo de mi cuenta de Capibara»: the code asked again, Capibara's way.
    pub fn use_capibara(&mut self) -> Vec<Cmd> {
        if self.login.busy {
            return vec![];
        }
        self.login.capibara = true;
        self.login.busy = true;
        self.login.code.clear();
        self.login.code_err.clear();
        vec![Cmd::SendCode(self.login.email.trim().to_string())]
    }

    /// Crear el grupo.
    pub fn create_group(&mut self) -> Vec<Cmd> {
        let l = &mut self.login;
        let name = crate::groups::group_name(&l.group).map_err(|e| l.group_err = e.to_string());
        let Ok(name) = name.inspect(|_| l.group_err.clear()) else { return vec![] };
        if l.busy {
            return vec![];
        }
        l.busy = true;
        vec![Cmd::NewGroup(name)]
    }

    /// Unirme, on Crea tu grupo: the link of an invitation pasted.
    pub fn join_from_login(&mut self) -> Vec<Cmd> {
        let l = &mut self.login;
        match crate::groups::link_typed(&l.join) {
            Err(e) => {
                l.join_err = e.to_string();
                vec![]
            }
            Ok(_) if l.busy => vec![],
            Ok(link) => {
                l.join_err.clear();
                l.busy = true;
                vec![Cmd::JoinGroup(link)]
            }
        }
    }

    /// Miembros e invitaciones of a Group of the person's.
    pub fn open_group_people(&mut self, s: &api::Scan) -> Vec<Cmd> {
        if !s.grupo || s.id >= 0 {
            return vec![];
        }
        let id = s.id.unsigned_abs();
        self.dialog = Some(Dialog::Group(Box::new(crate::groups::View::new(id, &s.nombre))));
        vec![Cmd::Group(id)]
    }

    /// Crear o unirme a un grupo.
    pub fn open_group_join(&mut self) {
        self.dialog = Some(Dialog::GroupJoin(Box::default()));
    }

    fn group_view(&mut self) -> Option<&mut crate::groups::View> {
        match &mut self.dialog {
            Some(Dialog::Group(v)) => Some(v),
            _ => None,
        }
    }

    /// Invitar por correo.
    pub fn group_invite_email(&mut self) -> Vec<Cmd> {
        let Some(v) = self.group_view().filter(|v| !v.sending) else { return vec![] };
        match v.email_typed() {
            Err(e) => {
                v.email_err = e.to_string();
                vec![]
            }
            Ok(correo) => {
                v.email_err.clear();
                v.sending = true;
                vec![Cmd::GroupInvite { id: v.id, correo }]
            }
        }
    }

    /// Copiar el enlace with no link yet: one is asked for and copied when it comes.
    pub fn group_link(&mut self) -> Vec<Cmd> {
        let Some(v) = self.group_view().filter(|v| !v.copy) else { return vec![] };
        v.copy = true;
        vec![Cmd::GroupInvite { id: v.id, correo: String::new() }]
    }

    pub fn group_revoke(&mut self, invite: u64) -> Vec<Cmd> {
        let Some(v) = self.group_view().filter(|v| !v.busy) else { return vec![] };
        v.busy = true;
        vec![Cmd::GroupRevoke { id: v.id, invite }]
    }

    /// What a member may do, changed by the owner (the window shows it at once; the answer says how it stayed).
    pub fn group_member(&mut self, user: u64, usar: bool, gastar: bool, invitar: bool) -> Vec<Cmd> {
        let Some(v) = self.group_view() else { return vec![] };
        if let Load::Ready(g) = &mut v.load
            && let Some(m) = g.miembros.iter_mut().find(|m| m.id == user)
        {
            (m.usar, m.gastar, m.invitar) = (usar, gastar, invitar);
        }
        v.busy = true;
        vec![Cmd::GroupMember { id: v.id, user, usar, gastar, invitar }]
    }

    /// Quitar del grupo: the first press asks, the second removes.
    pub fn group_remove(&mut self, user: u64) -> Vec<Cmd> {
        let Some(v) = self.group_view().filter(|v| !v.busy) else { return vec![] };
        if v.removing != Some(user) {
            v.removing = Some(user);
            return vec![];
        }
        v.busy = true;
        vec![Cmd::GroupRemove { id: v.id, user }]
    }

    /// Salir del grupo: the first press asks, the second leaves.
    pub fn group_leave(&mut self) -> Vec<Cmd> {
        let me = self.me.as_ref().and_then(|m| m.user.as_ref()).map(|u| u.id);
        let Some(v) = self.group_view().filter(|v| !v.busy) else { return vec![] };
        let Some(me) = me else { return vec![] };
        if !v.leaving {
            v.leaving = true;
            return vec![];
        }
        v.busy = true;
        vec![Cmd::GroupLeave { id: v.id, me }]
    }

    /// Crear o unirme: Crear el grupo.
    pub fn join_dialog_create(&mut self) -> Vec<Cmd> {
        let Some(Dialog::GroupJoin(j)) = &mut self.dialog else { return vec![] };
        if j.busy {
            return vec![];
        }
        match crate::groups::group_name(&j.name) {
            Err(e) => {
                j.name_err = e.to_string();
                vec![]
            }
            Ok(name) => {
                (j.name_err, j.busy) = (String::new(), true);
                vec![Cmd::NewGroup(name)]
            }
        }
    }

    /// Crear o unirme: Unirme.
    pub fn join_dialog_join(&mut self) -> Vec<Cmd> {
        let Some(Dialog::GroupJoin(j)) = &mut self.dialog else { return vec![] };
        if j.busy {
            return vec![];
        }
        match crate::groups::link_typed(&j.link) {
            Err(e) => {
                j.link_err = e.to_string();
                vec![]
            }
            Ok(link) => {
                (j.link_err, j.busy) = (String::new(), true);
                vec![Cmd::JoinGroup(link)]
            }
        }
    }

    pub fn other_email(&mut self) {
        self.login.capibara = false;
        self.login.way.clear();
        self.login.sent_at = None;
        self.login.code.clear();
        self.login.code_err.clear();
        self.screen = Screen::Login;
    }

    pub fn open_work(&mut self, p: &str) -> Vec<Cmd> {
        if self.nav.work.as_deref() == Some(p) {
            return vec![];
        }
        self.nav = Nav { work: Some(p.to_string()), project: Load::Loading, ..Nav::default() };
        self.screen = Screen::Library;
        vec![Cmd::Project(p.to_string())]
    }

    pub fn open_chapter(&mut self, ch: &str) -> Vec<Cmd> {
        let Some(p) = self.nav.work.clone() else { return vec![] };
        self.nav.chapter = Some(ch.to_string());
        self.nav.pages = Load::Loading;
        self.nav.page = None;
        vec![Cmd::Chapter(p, ch.to_string())]
    }

    pub fn open_page_at(&mut self, i: usize) {
        if self.still_reading() {
            return;
        }
        let Some(c) = self.nav.pages.ready() else { return };
        if i >= c.pages.len() {
            return;
        }
        self.nav.page = Some(i);
        self.screen = Screen::Page;
    }

    /// The page's strip and side panel hidden or back (O).
    pub fn toggle_panels(&mut self) -> Vec<Cmd> {
        self.prefs.panels_hidden = !self.prefs.panels_hidden;
        vec![Cmd::KeepPrefs]
    }

    /// A section of the Textos panel folded, or opened again.
    pub fn fold_textos(&mut self, key: &str) {
        if !self.prefs.textos_folded.remove(key) {
            self.prefs.textos_folded.insert(key.to_string());
        }
    }

    /// The strip under the page folded to a thin row of its pages, or unfolded (its button, Mayús+O).
    pub fn toggle_strip(&mut self) -> Vec<Cmd> {
        self.prefs.strip_folded = !self.prefs.strip_folded;
        vec![Cmd::KeepPrefs]
    }

    /// Where the strip goes (Preferencias); out of the panel, its tab gives way to the step's.
    pub fn set_strip_at(&mut self, at: crate::pagestate::StripAt) -> Vec<Cmd> {
        self.prefs.strip_at = at;
        if at != crate::pagestate::StripAt::Side && self.prefs.page_tab == crate::pagestate::Side::Pages {
            self.prefs.page_tab = crate::pagestate::Side::Step;
        }
        vec![Cmd::KeepPrefs]
    }

    /// The person opens another page of the chapter: following an agent pauses.
    pub fn pick_page(&mut self, i: usize) {
        if self.nav.page != Some(i) {
            self.follow_manual();
            self.open_page_at(i);
        }
    }

    /// The server says someone changed the work open: the chapter open moved goes with it, gone goes back to the work's
    /// list; a change of someone else's is said.
    fn open_chapter_changed(&mut self, d: &serde_json::Value) {
        let Some(ch) = self.nav.chapter.clone() else { return };
        let word = |k: &str| d[k].as_str().unwrap_or_default();
        let by = word("by");
        let mine = self.me.as_ref().is_some_and(|m| m.user.as_ref().map_or("human", api::User::handle) == by);
        let inside = ch.strip_prefix(&format!("{}/", word("from"))).map(str::to_string);
        let moved = match word("kind") {
            "moved" if word("from") == ch => Some(word("to").to_string()),
            "folder_moved" => inside.as_ref().map(|rest| format!("{}/{rest}", word("to"))),
            _ => None,
        };
        let gone = match word("kind") {
            "deleted" => word("chapter") == ch,
            "folder_deleted" => inside.is_some(),
            _ => false,
        };
        if let Some(now) = moved {
            if !mine {
                self.toast(format!("{by} movió este capítulo a {now}"), false);
            }
            if let Some(w) = self.nav.work.clone() {
                self.pages.remove(&(w, ch));
            }
            self.nav.chapter = Some(now);
        } else if gone {
            if !mine {
                self.toast(format!("{by} eliminó este capítulo, {ch}"), true);
            }
            self.nav.want = None;
            self.go_work();
        } else if word("kind") == "page_deleted"
            && word("chapter") == ch
            && !mine
            && self.screen == Screen::Page
            && self.open_page().is_some_and(|p| p.page == word("page"))
        {
            // (the page open is gone: said, and back on the chapter's pages. It is in the work's trash, whole)
            self.toast(format!("{by} eliminó la página {}, que tenías abierta. Volviste al capítulo", word("page")), true);
            self.close_page();
            self.nav.page = None;
        }
    }

    /// The next (`+1`) or the previous (`-1`) page; false at either end.
    pub fn step_page(&mut self, by: isize) -> bool {
        let (Some(i), Some(c)) = (self.nav.page, self.nav.pages.ready()) else { return false };
        let j = i as isize + by;
        if j < 0 || j as usize >= c.pages.len() {
            return false;
        }
        self.pick_page(j as usize);
        true
    }

    pub fn close_page(&mut self) {
        self.follow_manual();
        self.screen = Screen::Library;
    }

    /// The work's name in the top bar: its chapters.
    pub fn go_work(&mut self) {
        self.nav.chapter = None;
        self.nav.pages = Load::Idle;
        self.nav.page = None;
        self.screen = Screen::Library;
    }

    pub fn open_page(&self) -> Option<&api::PageStatus> {
        self.nav.pages.ready()?.pages.get(self.nav.page?)
    }

    pub fn sign_out(&mut self) -> Vec<Cmd> {
        self.name_edit = None;
        self.leaving = true;
        self.toasts.clear();
        vec![Cmd::SignOut]
    }

    // ---- Configuración

    /// Opens Configuración, the person's and this PC's (`server`: where the agents' links point), at a section.
    pub fn open_config(&mut self, server: &str, at: Option<crate::config::Section>) -> Vec<Cmd> {
        self.config_at(server, None, at)
    }

    /// Opens Configuración de la obra: that work's own settings.
    pub fn open_work_config(&mut self, server: &str, work: &str, at: Option<crate::config::Section>) -> Vec<Cmd> {
        self.config_at(server, Some(work.to_string()), at.or(Some(crate::config::Section::Rules)))
    }

    fn config_at(&mut self, server: &str, work: Option<String>, at: Option<crate::config::Section>) -> Vec<Cmd> {
        use crate::config::{Config, Section};
        let of_work = work.is_some();
        self.menu = None;
        self.finder = None;
        let name = self.me.as_ref().and_then(|m| m.user.as_ref()).map(|u| u.username.clone()).unwrap_or_default();
        let paid = self.pg.paid_ai.unwrap_or(false);
        let mut c = Config::new(server, work, paid, name);
        let at = at.unwrap_or(if self.me.as_ref().is_some_and(|m| m.user.is_some()) { Section::Account } else { Section::Prefs });
        c.of_work = of_work;
        let mut cmds: Vec<Cmd> = c.go(at).into_iter().map(Cmd::Cfg).collect();
        self.config = Some(c);
        if self.pg.paid_ai.is_none() {
            cmds.push(Cmd::PaidAi);
        }
        cmds
    }

    /// The page's crumb: the list of the chapter's pages, on the page open.
    pub fn toggle_pages_menu(&mut self, at: (f32, f32), crumb: (f32, f32, f32, f32)) {
        if self.pages_menu.take().is_some() {
            return;
        }
        self.pages_menu = Some(PagesMenu { sel: self.nav.page.unwrap_or(0), at: (at.0, at.1 + 8.0), crumb, follow: true, ..PagesMenu::default() });
    }

    /// A folder of the chapter's path in the top bar: the work's list with it open and the arrows on it.
    pub fn go_folder(&mut self, path: &str) -> Vec<Cmd> {
        let Some(work) = self.nav.work.clone() else { return vec![] };
        let mut upto = path;
        loop {
            self.prefs.shut.remove(&format!("{work}/{upto}"));
            match upto.rfind('/') {
                Some(i) => upto = &upto[..i],
                None => break,
            }
        }
        self.go_work();
        if let Some(p) = self.project(&work) {
            let tree = library::chapter_tree(&p.chapters, &p.folders, |f| self.prefs.shut.contains(&format!("{work}/{f}")));
            self.shelf.row = tree.iter().position(|n| matches!(n, library::Node::Folder(f) if f == path));
            self.home.keys = Keys::Chapters;
        }
        vec![Cmd::KeepPrefs]
    }

    /// The activity line's click: the PCs with a GPU.
    pub fn open_config_at_pcs(&mut self, server: &str) -> Vec<Cmd> {
        let mut cmds = self.open_config(server, Some(crate::config::Section::Pcs));
        cmds.push(Cmd::Activity);
        cmds
    }

    /// Configuración closes, unless that loses rules being edited: the person is told once, the next try leaves them.
    /// -> whether it is closed.
    pub fn close_config(&mut self) -> bool {
        if self.config.as_mut().is_some_and(crate::config::Config::holds_rules) {
            self.toast("Las reglas tienen cambios sin guardar: guárdalas, o sal otra vez para descartarlos.", false);
            return false;
        }
        self.config = None;
        true
    }

    /// PCs con GPU and Agentes follow what happens while they are open.
    pub fn config_due(&mut self, now: Instant) -> Vec<Cmd> {
        let Some(c) = &mut self.config else { return vec![] };
        let section = c.section;
        let mut cmds: Vec<Cmd> = c.poll(now).into_iter().map(Cmd::Cfg).collect();
        // (what waits for a GPU comes with who is around)
        if section == crate::config::Section::Pcs && !cmds.is_empty() {
            cmds.push(Cmd::Activity);
        }
        cmds
    }

    /// A section of Configuración opened.
    pub fn config_go(&mut self, s: crate::config::Section) -> Vec<Cmd> {
        let Some(c) = &mut self.config else { return vec![] };
        if s == crate::config::Section::Prefs {
            c.cache = crate::platform::cache_size();
        }
        let mut cmds: Vec<Cmd> = c.go(s).into_iter().map(Cmd::Cfg).collect();
        // (PCs con GPU says what waits)
        if s == crate::config::Section::Pcs {
            cmds.push(Cmd::Activity);
        }
        cmds
    }

    /// The tokens' list read (`force`: now; else only if it isn't here).
    pub fn tokens_refresh(&mut self, force: bool) -> Vec<Cmd> {
        if !force && !matches!(self.tokens.list, Load::Idle | Load::Failed(_)) {
            return vec![];
        }
        if self.tokens.list.ready().is_none() {
            self.tokens.list = Load::Loading;
        }
        self.tokens.asked = Some(web_time::Instant::now());
        vec![Cmd::TokensRead]
    }

    /// The sheet's Guardar or Crear token.
    pub fn token_save(&mut self) -> Vec<Cmd> {
        let Some(Dialog::Token(d)) = &mut self.dialog else { return vec![] };
        if d.busy {
            return vec![];
        }
        match d.body() {
            Ok(body) => {
                d.busy = true;
                d.err.clear();
                vec![Cmd::TokenSave { id: d.editing.clone(), body }]
            }
            Err(e) => {
                d.err = e;
                vec![]
            }
        }
    }

    fn token_saved(&mut self, r: Res<serde_json::Value>) -> Vec<Cmd> {
        let Some(Dialog::Token(d)) = &mut self.dialog else { return self.tokens_refresh(true) };
        d.busy = false;
        match r {
            Err(e) => d.err = e.to_string(),
            Ok(v) => match v["token"].as_str() {
                Some(secret) => {
                    d.made = Some(secret.to_string());
                    let told = d.told(&self.tokens);
                    crate::telemetry::record(told);
                }
                None => {
                    let name = d.name.trim().to_string();
                    self.dialog = None;
                    self.toast(format!("«{name}» cambió: su agente lo tiene desde su próxima llamada"), false);
                }
            },
        }
        self.tokens_refresh(true)
    }

    /// The calls a Configuración action asked for, or its error said.
    pub fn config_calls(&mut self, r: Result<Vec<crate::config::Call>, String>) -> Vec<Cmd> {
        match r {
            Ok(c) => c.into_iter().map(Cmd::Cfg).collect(),
            Err(e) => {
                self.toast(e, true);
                vec![]
            }
        }
    }

    /// Preferencias: the size of everything.
    /// Updates installed when Capikoma closes, or only when the person restarts for one.
    pub fn set_install_on_quit(&mut self, on: bool) -> Vec<Cmd> {
        // (no toast: the top bar and the welcome say it already)
        self.prefs.install_on_quit = on;
        vec![Cmd::KeepPrefs]
    }

    /// Estable or Experimental (the caller tells the updater).
    pub fn set_update_channel(&mut self, channel: crate::update::Channel) -> Vec<Cmd> {
        self.prefs.update_channel = channel;
        vec![Cmd::KeepPrefs]
    }

    /// Capishot completo in Capishot's own theme or in the app's.
    pub fn set_capishot_theme(&mut self, on: bool) -> Vec<Cmd> {
        self.prefs.capishot_theme = on;
        vec![Cmd::KeepPrefs]
    }

    /// The one-time notice of an update read: gone, also from the welcome.
    pub fn dismiss_updated(&mut self) {
        self.updated_to = None;
        self.updated_from = None;
    }

    /// Ver novedades: the welcome with all of this version's news.
    pub fn see_news(&mut self) {
        self.news_all = true;
        self.updated_to = None;
        self.welcome();
    }

    /// The page's side panel shown: the step's or Agente (kept for every page).
    pub fn set_page_tab(&mut self, t: crate::pagestate::Side) -> Vec<Cmd> {
        self.prefs.page_tab = t;
        vec![Cmd::KeepPrefs]
    }

    pub fn set_scale(&mut self, s: f32) -> Vec<Cmd> {
        self.prefs.scale = s;
        vec![Cmd::KeepPrefs]
    }

    // ---- the library

    /// The works on the home, filtered and in the order chosen.
    pub fn home_works(&self) -> Vec<&Work> {
        let Some(ws) = self.works.ready() else { return vec![] };
        library::shown_works(ws, &self.home.q, self.prefs.sort, |id| self.project(id).map(library::last_change).unwrap_or(0))
    }

    /// A work's chapters with their summaries, once in.
    pub fn project(&self, id: &str) -> Option<&Project> {
        self.lib.get(id).and_then(Load::ready)
    }

    pub fn title(&self, id: &str) -> String {
        self.works.ready().and_then(|w| w.iter().find(|w| w.id == id)).map(|w| w.name().to_string()).unwrap_or_else(|| id.to_string())
    }

    /// One of Capikoma's operators (Telemetría, Créditos), or the server's password.
    pub fn operator(&self) -> bool {
        self.me.as_ref().is_some_and(|m| m.operator)
    }

    /// A member who uploads fonts to the library of the scan they're on (`puedeUsar` there); operators upload to the
    /// common one.
    pub fn scan_fonts(&self) -> bool {
        self.me.as_ref().is_some_and(|m| !m.operator && m.scan.is_some_and(|id| m.scans.iter().any(|s| s.id == id && s.puede_usar)))
    }

    /// Why a work (or one of its chapters) can't be renamed or removed now: the AI at work on it (the server refuses
    /// it too).
    pub fn busy_on(&self, work: &str, chapter: Option<&str>) -> Option<&'static str> {
        let on = self.jobs.active.values().any(|j| j.project == work && chapter.is_none_or(|c| j.chapter == c));
        on.then_some(if chapter.is_some() {
            "La IA está trabajando en este capítulo: espera a que termine"
        } else {
            "La IA está trabajando en esta obra: espera a que termine"
        })
    }

    /// Why a folder can't be renamed or moved now: the AI at work on a chapter inside it.
    pub fn busy_in(&self, work: &str, folder: &str) -> Option<&'static str> {
        let pre = format!("{folder}/");
        let on = self.jobs.active.values().any(|j| j.project == work && j.chapter.starts_with(&pre));
        on.then_some("La IA está trabajando en un capítulo de esta carpeta: espera a que termine")
    }

    /// A folder in the tree or in a work's chapters opened or shut.
    pub fn toggle_folder(&mut self, work: &str, path: &str) -> Vec<Cmd> {
        let k = format!("{work}/{path}");
        if !self.prefs.shut.remove(&k) {
            self.prefs.shut.insert(k);
        }
        vec![Cmd::KeepPrefs]
    }

    pub fn folder_shut(&self, work: &str, path: &str) -> bool {
        self.prefs.shut.contains(&format!("{work}/{path}"))
    }

    /// A work's chapters and folders as the tree shows them.
    pub fn chapter_tree(&self, work: &str) -> Vec<library::Node> {
        let Some(p) = self.project(work).or(self.nav.project.ready().filter(|p| p.id == work)) else { return vec![] };
        library::chapter_tree(&p.chapters, &p.folders, |f| self.folder_shut(work, f))
    }

    /// Archivadas shown instead of the works, or back.
    pub fn show_archived(&mut self, on: bool) -> Vec<Cmd> {
        self.home.archived = on;
        self.home.focus = None;
        if on { vec![Cmd::Archived] } else { vec![] }
    }

    /// Archivar a work (out of every list, its files kept) or bring it back.
    pub fn archive(&mut self, work: &str, archived: bool) -> Vec<Cmd> {
        vec![Cmd::Archive { work: work.to_string(), archived }]
    }

    /// Ctrl+B or the top bar's button: the library's sidebar (remembered), or the one over a page (only asked for).
    pub fn toggle_side(&mut self) -> Vec<Cmd> {
        if self.screen == Screen::Page {
            self.side_page = !self.side_page;
            return vec![];
        }
        self.prefs.side = !self.prefs.side;
        vec![Cmd::KeepPrefs]
    }

    /// The sidebar shows on this screen.
    pub fn side_shown(&self) -> bool {
        match self.screen {
            Screen::Page => self.side_page,
            Screen::Library => self.prefs.side,
            _ => false,
        }
    }

    pub fn set_sort(&mut self, s: Sort) -> Vec<Cmd> {
        self.prefs.sort = s;
        self.home.focus = None;
        vec![Cmd::KeepPrefs]
    }

    pub fn set_grid(&mut self, grid: bool) -> Vec<Cmd> {
        self.prefs.grid = grid;
        vec![Cmd::KeepPrefs]
    }

    /// A work in the tree opened into its chapters, or shut.
    pub fn toggle_work(&mut self, id: &str) -> Vec<Cmd> {
        let mut cmds = vec![Cmd::KeepPrefs];
        if !self.prefs.open_works.remove(id) {
            self.prefs.open_works.insert(id.to_string());
            if !self.lib.contains_key(id) {
                self.lib.insert(id.to_string(), Load::Loading);
                cmds.push(Cmd::Project(id.to_string()));
            }
        }
        cmds
    }

    /// A chapter in the tree opened into its pages, or shut.
    pub fn toggle_chapter(&mut self, work: &str, ch: &str) -> Vec<Cmd> {
        let k = (work.to_string(), ch.to_string());
        if self.home.peek.remove(&k) {
            return vec![];
        }
        self.home.peek.insert(k.clone());
        if self.pages.contains_key(&k) { vec![] } else { vec![Cmd::Chapter(k.0, k.1)] }
    }

    /// The tree's rows as drawn now.
    pub fn tree(&self) -> Vec<library::Row> {
        let ws: Vec<&Work> = match self.works.ready() {
            Some(w) => {
                let mut v: Vec<&Work> = w.iter().collect();
                v.sort_by(|a, b| library::natural(a.name(), b.name()));
                v
            }
            None => vec![],
        };
        library::tree_rows(
            &ws,
            |w| self.prefs.open_works.contains(w),
            |w| self.project(w).map(|p| (p.chapters.clone(), p.folders.clone())),
            |w, f| self.folder_shut(w, f),
            |w, ch| {
                let k = (w.to_string(), ch.to_string());
                if !self.home.peek.contains(&k) {
                    return None;
                }
                self.pages.get(&k).map(|c| c.pages.iter().filter(|p| !self.page_gone(w, ch, &p.page)).map(|p| p.page.clone()).collect())
            },
        )
    }

    /// Buscar texto con IA reads the page: it stays until that ends or is cancelled (said once).
    fn still_reading(&mut self) -> bool {
        if self.reading_text && self.screen == Screen::Page {
            self.toast("Buscar texto con IA está leyendo esta página: espera o cancélalo", false);
            return true;
        }
        false
    }

    /// Goes to a place: a work, one of its chapters, a page of it.
    pub fn go(&mut self, work: &str, chapter: &str, page: &str) -> Vec<Cmd> {
        if self.still_reading() {
            return vec![];
        }
        self.finder = None;
        if chapter.is_empty() {
            self.nav = Nav::default();
            self.screen = Screen::Library;
            return self.open_work(work);
        }
        let want = (!page.is_empty()).then(|| page.to_string());
        if self.nav.work.as_deref() == Some(work) && self.nav.project.ready().is_some() {
            self.screen = Screen::Library;
            let cmds = self.open_chapter(chapter);
            self.nav.want = want;
            return cmds;
        }
        self.nav = Nav { work: Some(work.into()), project: Load::Loading, chapter: Some(chapter.into()), want, ..Nav::default() };
        self.screen = Screen::Library;
        vec![Cmd::Project(work.into())]
    }

    // ---- Ctrl+K

    pub fn open_finder(&mut self) {
        // (the place chosen takes over the screen)
        if !self.close_config() {
            return;
        }
        self.finder = Some(Finder::default());
    }

    /// Every place the finder knows: the works, the chapters of those read, the pages of the chapters read, the
    /// recent places.
    pub fn places(&self) -> Vec<library::Place> {
        let mut out = vec![];
        let place = |w: &str, c: &str, p: &str| library::Place {
            work: w.into(),
            title: self.title(w),
            chapter: c.into(),
            page: p.into(),
            recent: self.prefs.recent.iter().position(|h| h.work == w && h.chapter == c && h.page.as_deref().unwrap_or("") == p),
        };
        for w in self.works.ready().into_iter().flatten() {
            out.push(place(&w.id, "", ""));
            for ch in self.project(&w.id).map(|p| p.chapters.as_slice()).unwrap_or_default() {
                out.push(place(&w.id, ch, ""));
            }
        }
        for ((w, ch), c) in &self.pages {
            out.extend(c.pages.iter().map(|p| place(w, ch, &p.page)));
        }
        for h in &self.prefs.recent {
            let pg = h.page.as_deref().unwrap_or("");
            if !out.iter().any(|p| p.work == h.work && p.chapter == h.chapter && p.page == pg) {
                out.push(place(&h.work, &h.chapter, pg));
            }
        }
        out
    }

    // ---- renames, deletes, Nueva obra

    pub fn ask_rename(&mut self, work: &str, chapter: Option<&str>) {
        let text = match chapter {
            Some(c) => library::leaf(c).to_string(),
            None => self.title(work),
        };
        self.dialog = Some(Dialog::Rename { work: work.into(), chapter: chapter.map(str::to_string), folder: false, text, err: String::new(), busy: false });
    }

    pub fn ask_rename_folder(&mut self, work: &str, path: &str) {
        let text = library::leaf(path).to_string();
        self.dialog = Some(Dialog::Rename { work: work.into(), chapter: Some(path.into()), folder: true, text, err: String::new(), busy: false });
    }

    /// Exportar: the sheet, its languages and pages on their way.
    /// «Subir a Capibara» on a chapter: the window, and its first calls.
    pub fn ask_publish(&mut self, work: &str, chapter: &str) -> Vec<Cmd> {
        let langs = self.nav.project.ready().filter(|p| p.id == work).map(|p| p.langs.clone()).unwrap_or_default();
        self.dialog = Some(Dialog::Publish(Box::new(crate::publish::View::new(work, chapter, langs))));
        self.publish_cmds(crate::publish::View::start())
    }

    /// The window's calls, with where it is and (Guardar) its plan.
    pub fn publish_cmds(&mut self, calls: Vec<crate::publish::Call>) -> Vec<Cmd> {
        let Some(Dialog::Publish(v)) = &mut self.dialog else { return vec![] };
        if !calls.is_empty() {
            v.busy = true;
        }
        calls
            .into_iter()
            .map(|call| {
                let body = if call == crate::publish::Call::Save { v.plan_body() } else { serde_json::json!({}) };
                Cmd::Publish { query: v.query_for(&call), call, body }
            })
            .collect()
    }

    /// Whether this person may upload `work`'s chapters to Capibara (Capibara's own permission on the work's scan).
    pub fn may_publish(&self, work: &str) -> bool {
        let Some(me) = self.me.as_ref() else { return false };
        let scan = self.works.ready().and_then(|l| l.iter().find(|w| w.id == work)).and_then(|w| w.scan);
        scan.is_some_and(|id| me.scans.iter().any(|s| s.id == id && s.puede_publicar && !s.grupo))
    }

    pub fn ask_export(&mut self, work: &str, chapter: &str, page: Option<&str>) -> Vec<Cmd> {
        let mut last = self.prefs.export.clone();
        if last.parent.is_empty() {
            last.parent = crate::platform::exports_dir();
        }
        self.dialog = Some(Dialog::Export(Box::new(crate::export::Sheet::new(work, chapter, page, &last))));
        vec![Cmd::ExportRead { work: work.to_string(), chapter: chapter.to_string() }]
    }

    /// The sheet's Exportar: the job in Trabajos, its choices kept for the next one. It starts when what the person did
    /// last has reached the server (`exports_due`).
    fn export_start(&mut self) -> Vec<Cmd> {
        use crate::export::{Dest, Export, Stage};
        let Some(Dialog::Export(d)) = &self.dialog else { return vec![] };
        let d = d.as_ref().clone();
        let items = d.items();
        if items.is_empty() {
            return vec![];
        }
        if d.parent.is_empty() {
            if let Some(Dialog::Export(x)) = &mut self.dialog {
                x.err = "Elige una carpeta donde guardarlo.".into();
            }
            return vec![];
        }
        let title = self.title(&d.work);
        let parent = std::path::PathBuf::from(&d.parent);
        let taken = |n: &str| parent.join(n).exists() || crate::export::tmp_of(&parent.join(n)).exists();
        // (a .koma is one file, whatever it holds)
        let single = d.page.is_some() || d.format == crate::export::Format::Koma;
        let ext = if single {
            d.format.ext()
        } else if d.dest == Dest::Zip {
            "zip"
        } else {
            ""
        };
        let name = crate::export::free_name(&d.stem(&title), ext, taken);
        self.prefs.export = d.last();
        self.exports.next += 1;
        let id = self.exports.next;
        let e = Export {
            id,
            work: d.work.clone(),
            chapter: d.chapter.clone(),
            place: match &d.page {
                Some(p) => format!("{title} / {} / {p}", d.chapter),
                None => format!("{title} / {}", d.chapter),
            },
            format: d.format,
            dest: d.dest,
            single,
            optimize: d.optimize,
            before: 0,
            after: 0,
            items,
            done: 0,
            path: parent.join(name),
            stage: Stage::Saving,
            cancel: Default::default(),
            entries: vec![],
            asked: Instant::now(),
            ms: 0.0,
            run_at: None,
        };
        self.exports.list.insert(id, e);
        self.dialog = None;
        // (it says how far it goes where every job does)
        self.jobs.panel.for_export |= !self.jobs.panel.open;
        self.jobs.panel.open = true;
        self.jobs.panel.filter = crate::jobs::Filter::All;
        vec![Cmd::KeepPrefs]
    }

    /// Exports whose turn has come: what the person did reached the server, or it won't soon. `all_sent`: nothing of theirs
    /// is on its way.
    pub fn exports_due(&mut self, all_sent: bool) -> Vec<Cmd> {
        let mut out = vec![];
        for e in self.exports.list.values_mut().filter(|e| e.stage == crate::export::Stage::Saving) {
            if all_sent || e.asked.elapsed().as_millis() >= crate::export::SAVE_WAIT_MS {
                e.stage = crate::export::Stage::Running;
                e.run_at = Some(Instant::now());
                out.push(Cmd::ExportGo(e.id));
            }
        }
        out
    }

    /// Reintentar: from the page it stopped at.
    pub fn export_again(&mut self, id: u64) -> Vec<Cmd> {
        let Some(e) = self.exports.list.get_mut(&id).filter(|e| e.failed()) else { return vec![] };
        e.stage = crate::export::Stage::Running;
        e.run_at = Some(Instant::now());
        self.jobs.panel.filter = crate::jobs::Filter::All;
        vec![Cmd::ExportGo(id)]
    }

    /// Cancelar: what runs stops at its next chunk and cleans up; what failed or hasn't started, cleaned up now.
    pub fn export_stop(&mut self, id: u64) -> Vec<Cmd> {
        use crate::export::Stage;
        let Some(e) = self.exports.list.get_mut(&id) else { return vec![] };
        e.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        match e.stage {
            Stage::Running => vec![],
            Stage::Failed(_) => vec![Cmd::ExportGo(id)],
            Stage::Saving => {
                self.exports.list.remove(&id);
                vec![]
            }
        }
    }

    /// The panel an export opened leaves with the last one, if nothing else came to it.
    fn export_panel_done(&mut self) {
        if self.jobs.panel.for_export && self.exports.list.is_empty() && crate::jobs::active_rows(&self.jobs.active).is_empty() && self.jobs.errors.is_empty() {
            self.jobs.panel.open = false;
            self.jobs.panel.for_export = false;
        }
    }

    /// The pages of the chapter open, in order.
    pub fn chapter_pages(&self) -> Vec<api::PageStatus> {
        self.nav.pages.ready().map(|c| c.pages.clone()).unwrap_or_default()
    }

    /// Todo el capítulo: its job in Trabajos.
    pub fn replica_job(
        &mut self,
        work: &str,
        chapter: &str,
        pages: Vec<String>,
        choice: crate::replica::Choice,
        faces: HashMap<String, String>,
        how: &'static str,
    ) -> Vec<Cmd> {
        self.replica_n += 1;
        let id = self.replica_n;
        let tags = self.pg.tags().to_vec();
        self.replicas.insert(
            id,
            crate::replica::Job {
                id,
                work: work.to_string(),
                chapter: chapter.to_string(),
                run: choice,
                pages,
                done: 0,
                texts: 0,
                small: 0,
                errors: vec![],
                cancel: Default::default(),
                running: true,
                started: Instant::now(),
                tags,
                faces,
                how,
            },
        );
        vec![Cmd::ReplicaGo(id)]
    }

    /// Reintentar: the pages that failed, again.
    pub fn replica_again(&mut self, id: u64) -> Vec<Cmd> {
        let Some(j) = self.replicas.get_mut(&id) else { return vec![] };
        j.pages = std::mem::take(&mut j.errors).into_iter().map(|(p, _)| p).collect();
        j.done = 0;
        j.running = true;
        j.cancel = Default::default();
        vec![Cmd::ReplicaGo(id)]
    }

    /// Cancelar, or Quitar what failed: what's done stays.
    pub fn replica_stop(&mut self, id: u64) -> Vec<Cmd> {
        let Some(j) = self.replicas.get(&id) else { return vec![] };
        if j.running {
            j.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        } else {
            self.replicas.remove(&id);
        }
        vec![]
    }

    fn replica_step(&mut self, id: u64, step: crate::replica::Step) -> Vec<Cmd> {
        use crate::replica::Step;
        let Some(j) = self.replicas.get_mut(&id) else { return vec![] };
        match step {
            Step::Page { page, result } => {
                j.done += 1;
                match result {
                    Ok(d) => {
                        j.texts += d.texts;
                        j.small += d.small;
                    }
                    Err(e) => j.errors.push((page, crate::replica::why_es(&e))),
                }
            }
            Step::End => {
                j.running = false;
                let (done, of, texts, small, failed) = (j.done, j.pages.len(), j.texts, j.small, j.errors.len());
                let stopped = j.cancel.load(std::sync::atomic::Ordering::Relaxed);
                crate::telemetry::replica(j.run.sheet_on, j.how, j.run.replace_all, "chapter", texts, done, failed, j.started.elapsed().as_secs_f64() * 1000.0);
                if failed == 0 {
                    self.replicas.remove(&id);
                    let mut said = if stopped {
                        format!("Replicar tipeo cancelado: {done} de {of} páginas hechas, se quedan así.")
                    } else {
                        format!("Tipeo replicado en {} más: {texts} textos.", if of == 1 { "1 página".to_string() } else { format!("{of} páginas") })
                    };
                    if let Some(s) = crate::replica::small_said(small) {
                        said = format!("{said} {s}");
                    }
                    self.toast(said, false);
                } else {
                    self.jobs.panel.filter = crate::jobs::Filter::Errors;
                }
            }
        }
        vec![]
    }

    fn export_step(&mut self, id: u64, step: crate::export::Step) -> Vec<Cmd> {
        use crate::export::{Dest, Stage, Step};
        let Some(e) = self.exports.list.get_mut(&id) else { return vec![] };
        let spent = e.run_at.take().map_or(0.0, |t| t.elapsed().as_secs_f64() * 1000.0);
        match step {
            Step::Page { done, entry, sizes } => {
                e.done = done;
                e.entries.extend(entry);
                if let Some((b, a)) = sizes {
                    e.before += b;
                    e.after += a;
                }
                // (still on its way)
                e.run_at = Some(Instant::now());
                e.ms += spent;
            }
            Step::Failed { why } => {
                e.ms += spent;
                e.telemetry("failed", Some(&why));
                let at = format!("La exportación se detuvo en la página {} de {}. {why}", (e.done + 1).min(e.items.len()), e.items.len());
                e.stage = Stage::Failed(why);
                self.jobs.panel.filter = crate::jobs::Filter::Errors;
                // (with the panel open its row says it, with Reintentar)
                if !self.jobs.panel.open {
                    self.toast(at, true);
                }
            }
            Step::Canceled => {
                e.ms += spent;
                e.telemetry("canceled", None);
                self.exports.list.remove(&id);
                self.export_panel_done();
                self.toast("Exportación cancelada: no quedó nada a medias", false);
            }
            Step::Finished => {
                e.ms += spent;
                e.telemetry("ok", None);
                let Some(e) = self.exports.list.remove(&id) else { return vec![] };
                self.export_panel_done();
                let pages = library::plural(e.items.len(), "página", "páginas");
                let what = if e.single {
                    "Página exportada".to_string()
                } else if e.dest == Dest::Zip {
                    format!("ZIP listo: {pages} en {}", e.format.word())
                } else {
                    format!("Capítulo exportado: {pages} en {}", e.format.word())
                };
                let what = match crate::export::saved_line(e.before, e.after) {
                    Some(s) => format!("{what}. {s}"),
                    None => what,
                };
                self.toast(what, false);
                if let Some(t) = self.toasts.last_mut() {
                    t.open = Some(e.path.display().to_string());
                }
            }
        }
        vec![]
    }

    /// Nueva carpeta at the top of a work, or inside one of its folders.
    pub fn ask_folder(&mut self, work: &str, parent: &str) {
        self.dialog = Some(Dialog::NewFolder { work: work.into(), parent: parent.into(), text: String::new(), err: String::new(), busy: false });
    }

    /// Mover a: a chapter or a folder (`folder`) of a work into another folder.
    pub fn ask_move(&mut self, work: &str, path: &str, folder: bool) {
        let all = self.project(work).map(|p| library::all_folders(&p.chapters, &p.folders)).unwrap_or_default();
        let targets = library::move_targets(path, &all, folder);
        self.dialog = Some(Dialog::Move { work: work.into(), path: path.into(), folder, targets, to: None, err: String::new(), busy: false });
    }

    /// Añadir capítulo: a work's raws picked, named on from its chapters, uploaded.
    pub fn add_chapter(&mut self, work: &str) -> Vec<Cmd> {
        let name = self.title(work);
        self.dialog = Some(Dialog::NewWork(Box::new(NewWork { name, id: Some(work.to_string()), adding: true, ..NewWork::default() })));
        // (its chapters number the new ones: asked if they are not in yet)
        if self.project(work).is_some() {
            return vec![];
        }
        self.lib.insert(work.to_string(), Load::Loading);
        vec![Cmd::Project(work.to_string())]
    }

    pub fn ask_delete(&mut self, work: &str, chapter: Option<&str>) {
        self.dialog = Some(Dialog::Delete {
            work: work.into(),
            chapter: chapter.map(str::to_string),
            folder: false,
            typed: String::new(),
            err: String::new(),
            busy: false,
        });
    }

    /// Eliminar a folder: its chapters go to the work's trash with it (the web's folder delete).
    pub fn ask_delete_folder(&mut self, work: &str, path: &str) {
        self.dialog =
            Some(Dialog::Delete { work: work.into(), chapter: Some(path.into()), folder: true, typed: String::new(), err: String::new(), busy: false });
    }

    /// The chapters inside folder `path` of `work` (at any depth).
    pub fn chapters_in(&self, work: &str, path: &str) -> usize {
        let pre = format!("{path}/");
        self.project(work).map_or(0, |p| p.chapters.iter().filter(|c| c.starts_with(&pre)).count())
    }

    pub fn new_work(&mut self) {
        self.dialog = Some(Dialog::NewWork(Box::default()));
    }

    /// The dialog's main button.
    /// Hacer todo en el capítulo: asked first, with its pages and what it may cost.
    pub fn ask_do_all(&mut self, work: &str, chapter: &str, pages: Vec<String>) -> Vec<Cmd> {
        let langs = self.project(work).map_or(1, |p| p.langs.len().max(1));
        self.dialog = Some(Dialog::DoAll { work: work.to_string(), chapter: chapter.to_string(), pages, langs });
        vec![]
    }

    pub fn confirm(&mut self) -> Vec<Cmd> {
        // (what Nueva carpeta checks a name against: the work's chapters and folders)
        let taken: Vec<String> = match &self.dialog {
            Some(Dialog::NewFolder { work, .. }) => {
                self.project(work).map(|p| p.chapters.iter().cloned().chain(library::all_folders(&p.chapters, &p.folders)).collect()).unwrap_or_default()
            }
            _ => vec![],
        };
        // (a work goes with its name typed, as the person sees it: never its id)
        let name = match &self.dialog {
            Some(Dialog::Delete { work, .. }) => self.title(work),
            _ => String::new(),
        };
        if matches!(self.dialog, Some(Dialog::Token(_))) {
            return self.token_save();
        }
        if matches!(self.dialog, Some(Dialog::Export(_))) {
            return self.export_start();
        }
        if matches!(self.dialog, Some(Dialog::Page(_))) {
            return self.page_confirm();
        }
        let Some(d) = &mut self.dialog else { return vec![] };
        match d {
            Dialog::Export(_)
            | Dialog::Replica(_)
            | Dialog::Translate(_)
            | Dialog::FontChoice(_)
            | Dialog::Token(_)
            | Dialog::Billing(_)
            | Dialog::Group(_)
            | Dialog::GroupJoin(_)
            | Dialog::Capibot(_)
            | Dialog::Publish(_)
            | Dialog::Page(_)
            | Dialog::Translating { .. } => vec![],
            Dialog::Glossary(_) => self.glossary_approve(),
            Dialog::DoAll { work, chapter, pages, .. } => {
                let (w, ch) = (work.clone(), chapter.clone());
                let pages = std::mem::take(pages);
                self.dialog = None;
                self.toast(format!("Hacer todo: {} en cola. Lo ves en Trabajos.", library::plural(pages.len(), "página", "páginas")), true);
                pages.into_iter().map(|pg| Cmd::RunSteps { p: w.clone(), ch: ch.clone(), pg, steps: vec!["auto".into()] }).collect()
            }
            Dialog::Rename { work, chapter, folder, text, err, busy } => {
                let t = text.trim().trim_matches('/').to_string();
                if *busy {
                    return vec![];
                }
                if t.is_empty() {
                    *err = "Escribe el nombre nuevo.".into();
                    return vec![];
                }
                let to = match chapter {
                    Some(c) if !library::parent(c).is_empty() => format!("{}/{t}", library::parent(c)),
                    _ => t,
                };
                if chapter.as_deref() == Some(&to)
                    || (chapter.is_none() && self.works.ready().and_then(|w| w.iter().find(|w| &w.id == work)).is_some_and(|w| w.name() == to))
                {
                    self.dialog = None;
                    return vec![];
                }
                *busy = true;
                err.clear();
                if *folder {
                    return vec![Cmd::Move { work: work.clone(), from: chapter.clone().unwrap_or_default(), to, folder: true }];
                }
                vec![Cmd::Rename { work: work.clone(), chapter: chapter.clone(), to }]
            }
            Dialog::NewFolder { work, parent, text, err, busy } => {
                if *busy {
                    return vec![];
                }
                let name = library::clean_path(text.trim());
                if name.is_empty() {
                    *err = "Escribe el nombre de la carpeta.".into();
                    return vec![];
                }
                let path = if parent.is_empty() { name } else { format!("{parent}/{name}") };
                if taken.contains(&path) {
                    *err = format!("Ya hay una carpeta o un capítulo {path}.");
                    return vec![];
                }
                *busy = true;
                err.clear();
                vec![Cmd::NewFolder { work: work.clone(), path }]
            }
            Dialog::Move { work, path, folder, to, err, busy, .. } => {
                if *busy {
                    return vec![];
                }
                let Some(into) = to.clone() else {
                    *err = "Elige a dónde moverlo.".into();
                    return vec![];
                };
                *busy = true;
                err.clear();
                vec![Cmd::Move { work: work.clone(), from: path.clone(), to: library::moved_to(path, &into), folder: *folder }]
            }
            Dialog::Delete { work, chapter, folder, typed, err, busy } => {
                if *busy {
                    return vec![];
                }
                if chapter.is_none() && typed.trim() != name.trim() {
                    *err = format!("Escribe «{}» para confirmar.", name.trim());
                    return vec![];
                }
                *busy = true;
                err.clear();
                vec![Cmd::Delete { work: work.clone(), chapter: chapter.clone(), folder: *folder }]
            }
            Dialog::NewWork(f) => {
                if f.busy || f.upload.is_some() {
                    return vec![];
                }
                if let Some(id) = f.id.clone() {
                    if f.plan.is_empty() {
                        f.err = "Elige los raws primero.".into();
                        return vec![];
                    }
                    f.plan.iter_mut().for_each(|c| c.name = library::clean_path(&c.name));
                    if f.plan.iter().any(|c| c.name.is_empty()) {
                        f.err = "Un capítulo se quedó sin nombre.".into();
                        return vec![];
                    }
                    if f.plan.iter().enumerate().any(|(i, c)| f.plan[..i].iter().any(|d| d.name == c.name)) {
                        f.err = "Hay dos capítulos con el mismo nombre.".into();
                        return vec![];
                    }
                    if !f.plan.iter().any(PlanChapter::goes) {
                        f.err = "No queda nada para subir.".into();
                        return vec![];
                    }
                    f.upload = Some(Upload { total: f.plan.iter().filter(|c| c.goes()).map(|c| c.pages.len()).sum(), ..Upload::default() });
                    return vec![Cmd::Upload { work: id, chapters: f.plan.clone() }];
                }
                let name = f.name.trim().to_string();
                if name.is_empty() {
                    f.err = NO_WORK_NAME.into();
                    return vec![];
                }
                if f.langs.is_empty() {
                    f.err = "Elige al menos un idioma.".into();
                    return vec![];
                }
                f.err.clear();
                f.busy = true;
                vec![Cmd::CreateWork(api::NewWork {
                    name,
                    langs: f.langs.clone(),
                    source_lang: f.source.clone(),
                    base_lang: f.base.clone(),
                    color: f.color,
                    tags_from: f.tags_from.clone(),
                    escalado: f.escalado,
                    scale: f.scale,
                })]
            }
        }
    }

    /// The dialog closed: Nueva obra made already goes to its work (its raws can come later).
    pub fn close_dialog(&mut self) -> Vec<Cmd> {
        match self.dialog.take() {
            Some(Dialog::NewWork(f)) if f.upload.is_some() => {
                self.dialog = Some(Dialog::NewWork(f));
                vec![]
            }
            Some(Dialog::NewWork(f)) if f.id.is_some() && !f.adding => self.open_work(f.id.as_deref().unwrap_or_default()),
            Some(Dialog::Glossary(r)) if r.phase == crate::glossary::Phase::Sending => {
                self.dialog = Some(Dialog::Glossary(r));
                vec![]
            }
            Some(Dialog::Glossary(r)) => self.glossary_cancel(&r),
            _ => vec![],
        }
    }

    /// A chapter of the import plan renamed (`to`) or its «ya existe» choice changed.
    pub fn edit_plan(&mut self, i: usize, to: Option<&str>, mode: Option<library::Existing>) {
        let known = match &self.dialog {
            Some(Dialog::NewWork(f)) => library::known_of(f.id.as_deref().and_then(|id| self.project(id))),
            _ => return,
        };
        let Some(Dialog::NewWork(f)) = &mut self.dialog else { return };
        if f.upload.is_some() {
            return;
        }
        let Some(c) = f.plan.get_mut(i) else { return };
        if let Some(to) = to {
            c.rename(to, &known);
        }
        if let Some(m) = mode {
            c.mode = m;
        }
        f.err.clear();
    }

    pub fn pick(&mut self, folder: bool) -> Vec<Cmd> {
        match &mut self.dialog {
            Some(Dialog::NewWork(f)) if !f.picking && f.upload.is_none() => {
                f.picking = true;
                vec![Cmd::Pick { folder }]
            }
            _ => vec![],
        }
    }

    /// Toasts past their time leave.
    pub fn tick(&mut self, now: Instant) {
        self.toasts.retain(|t| now.saturating_duration_since(t.at) < t.lasts());
        let ms = library::now_ms();
        self.jobs.errors.retain(|_, j| ms.saturating_sub(j.ended) < crate::jobs::ERROR_KEEP);
        if self.jobs.ended.as_ref().is_some_and(|(_, at)| now.saturating_duration_since(*at) >= ENDED_SHOWN) {
            self.jobs.ended = None;
        }
    }
}

/// "Ana, Bea y Ceci" (the names once each, in the order given).
pub fn names_es(names: &[String]) -> String {
    let mut seen: Vec<&str> = vec![];
    for n in names {
        if !n.is_empty() && !seen.contains(&n.as_str()) {
            seen.push(n);
        }
    }
    match seen.split_last() {
        None => String::new(),
        Some((last, [])) => last.to_string(),
        Some((last, rest)) => format!("{} y {last}", rest.join(", ")),
    }
}

/// The jobs running and waiting in the studio now.
pub fn jobs_es(n: usize) -> String {
    match n {
        0 => "Nada en curso".into(),
        1 => "1 trabajo en curso".into(),
        n => format!("{n} trabajos en curso"),
    }
}

/// "4 de noviembre de 2026" from ms since the epoch (UTC).
pub fn date_es(ms: u64) -> String {
    const MONTHS: [&str; 12] = ["enero", "febrero", "marzo", "abril", "mayo", "junio", "julio", "agosto", "septiembre", "octubre", "noviembre", "diciembre"];
    // (days to a civil date: Howard Hinnant's algorithm)
    let z = (ms / 86_400_000) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{d} de {} de {y}", MONTHS[(m - 1) as usize])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::{JobState, PageStatus, Stage, User};

    /// Who answers: none, or someone with this `gate` and one scan to work in.
    fn me(gate: Option<&str>) -> Me {
        Me {
            user: gate.map(|_| User { id: 1, username: "ana".into(), image_url: None, slug: None }),
            scans: vec![api::Scan {
                id: 12,
                nombre: "Mi Scan".into(),
                puede_usar: true,
                puede_publicar: false,
                    puede_gastar: true,
                saldo_usd: Some(1.0),
                logo: None,
                recarga_url: None,
                grupo: false,
                es_dueno: false,
            }],
            scan: Some(12),
            gate: gate.unwrap_or("in").to_string(),
            ..Default::default()
        }
    }

    fn page(pg: &str) -> PageStatus {
        PageStatus { page: pg.into(), raw: true, mask: true, clean: Stage::Ok, up: Stage::Missing, langs: vec![], stamp: 1, scaled: None }
    }

    fn signed_in() -> State {
        let mut s = State::default();
        s.update(Msg::Me(Ok(me(Some("in")))));
        s
    }

    #[test]
    fn who_uploads_fonts_to_their_scan() {
        let mut s = State { me: Some(me(Some("in"))), ..State::default() };
        assert!(s.scan_fonts(), "a member who may use Capikoma on the scan they're on");
        s.me.as_mut().unwrap().scans[0].puede_usar = false;
        assert!(!s.scan_fonts(), "not without puedeUsar there");
        s.me.as_mut().unwrap().scans[0].puede_usar = true;
        s.me.as_mut().unwrap().scan = None;
        assert!(!s.scan_fonts(), "not on no scan");
        s.me = Some(Me { operator: true, ..me(Some("in")) });
        assert!(!s.scan_fonts(), "an operator uploads to the common library");
    }

    #[test]
    fn a_waiting_question_comes_with_the_activity_too() {
        let mut s = State::default();
        let q = serde_json::json!({"id": 9, "question": "¿Cambio las Reglas?", "options": ["Sí", "No"], "cautious": 1, "state": "waiting", "until": u64::MAX, "key": "w", "session": "tok|w", "name": "Claude", "at": 5});
        let a: api::Activity = serde_json::from_value(serde_json::json!({"asks": [q]})).unwrap();
        s.update(Msg::Activity(Ok(a.clone())));
        s.update(Msg::Activity(Ok(a)));
        let w = s.watch.get("tok").expect("the agent is known by its question");
        assert_eq!((w.asks.len(), w.asks[0].question.as_str()), (1, "¿Cambio las Reglas?"), "once, however often the activity says it");
    }

    #[test]
    fn one_events_stream_however_often_me_answers() {
        let mut s = State::default();
        let events = |c: &Vec<Cmd>| c.iter().filter(|c| **c == Cmd::Events).count();
        assert_eq!(events(&s.update(Msg::Me(Ok(me(Some("in")))))), 1);
        for _ in 0..5 {
            assert_eq!(events(&s.update(Msg::Me(Ok(me(Some("in")))))), 0, "the open stream stays the only one");
        }
        s.update(Msg::EventsDown("eof".into()));
        assert_eq!(events(&s.update(Msg::Me(Ok(me(Some("in")))))), 1, "down: a new one");
    }

    #[test]
    fn me_routes_to_its_screen() {
        let mut s = State::default();
        assert_eq!(s.update(Msg::Me(Ok(me(None)))), vec![]);
        assert_eq!(s.screen, Screen::Login);
        for (gate, screen) in [("no_permission", Screen::NoPermission), ("unknown", Screen::CantCheck)] {
            assert_eq!(s.update(Msg::Me(Ok(me(Some(gate))))), vec![Cmd::KeepSession]);
            assert_eq!(s.screen, screen);
            assert!(!s.signed_in(), "{gate}: signed in but it can't work");
        }
        let cmds = s.update(Msg::Me(Ok(me(Some("in")))));
        assert_eq!((s.screen.clone(), cmds), (Screen::Welcome, vec![Cmd::KeepSession, Cmd::Works, Cmd::Events, Cmd::Activity, Cmd::JobLists]));
    }

    #[test]
    fn the_form_asks_for_an_email_or_username() {
        let mut s = State { screen: Screen::Login, ..State::default() };
        assert!(s.send_code().is_empty());
        assert_eq!(s.login.email_err, "Escribe tu correo o tu usuario de Capibara.");
        s.login.email = " lucia ".into();
        assert_eq!(s.send_code(), vec![Cmd::SendCode("lucia".into())]);
        assert!(s.login.email_err.is_empty());
        // (a second press while it is sent does nothing)
        assert!(s.send_code().is_empty());
        s.update(Msg::CodeSent(Ok("capibara".into())));
        assert_eq!(s.screen, Screen::Code);
        assert!(s.login.resend_in(Instant::now()) > 170, "Capibara sends one code every 3 minutes");
    }

    #[test]
    fn a_groups_people_invitations_and_leaving_ask_once_and_say_what_happened() {
        let mut s = State { screen: Screen::Library, me: Some(me(Some("in"))), ..State::default() };
        let scan = api::Scan { id: -3, nombre: "Los del sótano".into(), grupo: true, ..s.me.as_ref().unwrap().scans[0].clone() };
        assert!(s.open_group_people(&s.me.as_ref().unwrap().scans[0].clone()).is_empty(), "a scan has no group window");
        assert_eq!(s.open_group_people(&scan), vec![Cmd::Group(3)]);
        let g = api::GroupInfo {
            id: 3,
            nombre: "Los del sótano".into(),
            es_dueno: true,
            puede_invitar: true,
            miembros: vec![api::GroupMember { id: 1, es_dueno: true, usar: true, gastar: true, invitar: true, ..Default::default() }, api::GroupMember { id: 2, usar: true, ..Default::default() }],
            ..Default::default()
        };
        s.update(Msg::Group(3, Ok(g.clone())));
        let view = |s: &State| match &s.dialog {
            Some(Dialog::Group(v)) => (**v).clone(),
            _ => panic!("no group window"),
        };
        assert_eq!(view(&s).load, Load::Ready(g.clone()));
        // (by email: checked first, sent once, said in a toast; the server's no, under the field)
        assert!(s.group_invite_email().is_empty() && view(&s).email_err.contains("quien quieres invitar"));
        if let Some(Dialog::Group(v)) = &mut s.dialog {
            v.email = " Carl@Correo.com".into();
        }
        assert_eq!(s.group_invite_email(), vec![Cmd::GroupInvite { id: 3, correo: "carl@correo.com".into() }]);
        assert!(s.group_invite_email().is_empty(), "once while it goes");
        s.update(Msg::GroupInvited(3, "carl@correo.com".into(), Err(ApiError { status: 503, error: "Invitar por correo aún no está disponible".into(), left: 0 })));
        assert!(!view(&s).sending && view(&s).email_err.contains("no está disponible"));
        s.group_invite_email();
        s.update(Msg::GroupInvited(3, "carl@correo.com".into(), Ok(g.clone())));
        assert!(view(&s).email.is_empty() && s.toasts.iter().any(|t| t.text == "Invitación enviada a carl@correo.com"));
        // (the link: asked once, copied by the window when it comes)
        assert_eq!(s.group_link(), vec![Cmd::GroupInvite { id: 3, correo: String::new() }]);
        assert!(s.group_link().is_empty());
        s.update(Msg::Group(3, Ok(api::GroupInfo { enlace: Some("https://x.test/unirse/AAAA-BBBB-CCCC-DDDD".into()), ..g.clone() })));
        assert!(view(&s).copy, "copied on the next frame");
        // (a member's permissions show at once; removing asks first)
        assert_eq!(s.group_member(2, true, true, false), vec![Cmd::GroupMember { id: 3, user: 2, usar: true, gastar: true, invitar: false }]);
        assert!(matches!(&view(&s).load, Load::Ready(x) if x.miembros[1].gastar));
        s.update(Msg::Group(3, Ok(g.clone())));
        assert!(s.group_remove(2).is_empty() && view(&s).removing == Some(2));
        assert_eq!(s.group_remove(2), vec![Cmd::GroupRemove { id: 3, user: 2 }]);
        s.update(Msg::Group(3, Err(ApiError { status: 403, error: "Solo el dueño del grupo puede hacer eso.".into(), left: 0 })));
        assert!(view(&s).removing.is_none() && matches!(view(&s).load, Load::Ready(_)), "an error keeps the list, said in a toast");
        // (leaving: asked once more, then the window closes and the scans come)
        assert!(s.group_leave().is_empty() && view(&s).leaving);
        assert_eq!(s.group_leave(), vec![Cmd::GroupLeave { id: 3, me: 1 }]);
        s.update(Msg::GroupLeft(Ok(api::ScanList { gate: "in".into(), scan: Some(12), scans: s.me.as_ref().unwrap().scans.clone() })));
        assert!(s.dialog.is_none() && s.toasts.iter().any(|t| t.text == "Saliste de Los del sótano"));
        // ---- Crear o unirme: each checked, its error in its own field
        s.open_group_join();
        assert!(s.join_dialog_join().is_empty() && s.join_dialog_create().is_empty());
        let Some(Dialog::GroupJoin(j)) = &mut s.dialog else { panic!() };
        assert_eq!((j.link_err.as_str(), j.name_err.as_str()), ("Pega el enlace de la invitación.", "Escribe el nombre del grupo."));
        j.link = " https://x.test/unirse/AAAA ".into();
        assert_eq!(s.join_dialog_join(), vec![Cmd::JoinGroup("https://x.test/unirse/AAAA".into())]);
        s.update(Msg::GroupJoined(Err(ApiError { status: 400, error: "Esa invitación no es válida o ya venció. Pide otra.".into(), left: 0 })));
        assert!(matches!(&s.dialog, Some(Dialog::GroupJoin(j)) if j.link_err.contains("ya venció") && !j.busy));
        s.join_dialog_join();
        s.update(Msg::GroupJoined(Ok(api::ScanList { gate: "in".into(), scan: Some(-3), scans: vec![scan.clone()] })));
        assert!(s.dialog.is_none() && s.toasts.iter().any(|t| t.text == "Ya estás en Los del sótano"));
        // ---- Crea tu grupo's other way: the link pasted
        let mut s = State::default();
        s.update(Msg::Me(Ok(me(Some("no_group")))));
        assert!(s.join_from_login().is_empty() && s.login.join_err == "Pega el enlace de la invitación.");
        s.login.join = "AAAA-BBBB-CCCC-DDDD".into();
        assert_eq!(s.join_from_login(), vec![Cmd::JoinGroup("AAAA-BBBB-CCCC-DDDD".into())]);
        s.update(Msg::GroupJoined(Err(ApiError { status: 400, error: "Esa invitación no es válida o ya venció. Pide otra.".into(), left: 0 })));
        assert!(s.login.join_err.contains("ya venció") && !s.login.busy);
    }

    #[test]
    fn an_account_with_no_scan_makes_its_group_and_a_capikoma_code_may_go_capibaras_way() {
        let mut s = State::default();
        assert_eq!(s.update(Msg::Me(Ok(me(Some("no_group"))))), vec![Cmd::KeepSession]);
        assert_eq!(s.screen, Screen::NoGroup);
        assert!(!s.signed_in());
        assert!(s.create_group().is_empty());
        assert_eq!(s.login.group_err, "Escribe el nombre del grupo.");
        s.login.group = "x".into();
        assert!(s.create_group().is_empty() && s.login.group_err.contains("2 letras"));
        s.login.group = "  Los   del sótano ".into();
        assert_eq!(s.create_group(), vec![Cmd::NewGroup("Los del sótano".into())]);
        assert!(s.create_group().is_empty(), "once while it's sent");
        s.update(Msg::GroupMade(Err(ApiError { status: 400, error: "Ya tienes 3 grupos, el máximo por cuenta.".into(), left: 0 })));
        assert_eq!((s.login.busy, s.login.group_err.as_str()), (false, "Ya tienes 3 grupos, el máximo por cuenta."));
        // (made: on it, and `auth/me` takes the screens to the welcome)
        s.create_group();
        assert_eq!(s.update(Msg::GroupMade(Ok(api::ScanList { gate: "in".into(), scan: Some(-1), scans: vec![] }))), vec![Cmd::Me]);
        assert_eq!(s.me.as_ref().unwrap().scan, Some(-1));
        // ---- the code: the way it went is kept; «es de Capibara» asks again that way; Usar otra cuenta forgets both
        let mut s = State { screen: Screen::Login, ..State::default() };
        s.login.email = "bea@correo.test".into();
        s.send_code();
        s.update(Msg::CodeSent(Ok("capikoma".into())));
        assert_eq!((s.screen.clone(), s.login.way.as_str()), (Screen::Code, "capikoma"));
        assert_eq!(s.use_capibara(), vec![Cmd::SendCode("bea@correo.test".into())]);
        assert!(s.login.capibara);
        s.update(Msg::CodeSent(Ok("capibara".into())));
        s.other_email();
        assert!(!s.login.capibara && s.login.way.is_empty());
    }

    #[test]
    fn a_server_that_no_longer_serves_this_version_says_to_update() {
        // (the server's appver.rs: 426 at the sign-in and at the session's check, its own sentence for older apps)
        let old = || ApiError {
            status: 426,
            error: "ya existe una versión nueva de Capikoma: descárgala en capichan.com/capikoma y vuelve a entrar".into(),
            left: 0,
        };
        let mut s = State { screen: Screen::Login, ..State::default() };
        s.login.email = "lucia".into();
        s.send_code();
        s.update(Msg::CodeSent(Err(old())));
        assert_eq!(s.login.form_err, crate::wording::UPDATE_APP);
        assert_eq!(s.screen, Screen::Login);
        let mut s = State::default();
        s.update(Msg::Me(Err(old())));
        assert_eq!(s.screen, Screen::Login, "a session kept from before: the sign-in, with what to do");
        assert_eq!(s.login.form_err, crate::wording::UPDATE_APP);
        assert!(crate::wording::UPDATE_APP.contains("capichan.com/capikoma"));
    }

    #[test]
    fn capibaras_refusals_are_said_in_its_words() {
        let mut s = State { screen: Screen::Login, ..State::default() };
        s.login.email = "x".into();
        s.send_code();
        s.update(Msg::CodeSent(Err(ApiError { status: 429, error: "Demasiados intentos Espera 3 minutos y vuelve a intentarlo.".into(), left: 0 })));
        assert_eq!(s.login.form_err, "Demasiados intentos Espera 3 minutos y vuelve a intentarlo.");
        assert_eq!(s.screen, Screen::Login);
    }

    #[test]
    fn a_move_the_server_dropped_has_reintentar() {
        let mut s = State::default();
        let act = Act::Moved { work: "w".into(), from: "vol1/c1".into(), to: "vol2/c1".into(), folder: false };
        s.update(Msg::Done(act.clone(), Err(ApiError { status: 0, error: "El servidor no responde.".into(), left: 0 })));
        let t = s.toasts.last().unwrap();
        assert!(t.error && t.retry.as_deref() == Some(&[act.again()][..]), "Reintentar sends the same move");
        // (a refusal: nothing to retry)
        s.update(Msg::Done(act, Err(ApiError { status: 409, error: "ya existe vol2/c1".into(), left: 0 })));
        assert!(s.toasts.last().unwrap().retry.is_none());
    }

    #[test]
    fn the_code_is_xxxx_xxxx_and_goes_by_itself_when_whole() {
        assert_eq!(code_of(" k7qm 2xpa"), "K7QM-2XPA");
        assert_eq!(code_of("K7Q"), "K7Q");
        assert_eq!(code_of("K7QM-"), "K7QM");
        let mut s = State::default();
        s.login.email = "lucia".into();
        s.login.code = "k7qm-2x".into();
        assert!(s.code_typed().is_empty());
        assert_eq!(s.login.code, "K7QM-2X");
        s.login.code = "k7qm2xpa".into();
        assert_eq!(s.code_typed(), vec![Cmd::Verify { email: "lucia".into(), code: "K7QM-2XPA".into() }]);
        s.update(Msg::Verified(Err(ApiError { status: 402, error: "El código no es válido".into(), left: 0 })));
        assert_eq!(s.login.code_err, "El código no es válido");
        assert!(s.login.code.is_empty(), "to type it again");
        s.login.code = "K7QM-2XPA".into();
        s.code_typed();
        assert_eq!(s.update(Msg::Verified(Ok(()))), vec![Cmd::Me]);
    }

    /// Mory's case: «U5PQ» and then «A» left the caret before the A, so the next letter went in before it.
    #[test]
    fn the_caret_stays_after_what_was_typed() {
        let mut s = State::default();
        s.login.email = "mory".into();
        let mut caret = 0;
        for c in "u5pqa7bc".chars() {
            let mut typed: Vec<char> = s.login.code.chars().collect();
            typed.insert(caret, c);
            let typed: String = typed.into_iter().collect();
            caret = code_caret(&typed, caret + 1);
            s.login.code = typed;
            s.code_typed();
            assert_eq!(caret, s.login.code.chars().count(), "at the end after {c}: {}", s.login.code);
        }
        assert_eq!(s.login.code, "U5PQ-A7BC");
        // (the whole code pasted, with or without its dash and spaces: the caret at the end)
        for pasted in ["U5PQ-A7BC", "u5pq a7bc", "U5PQA7BC"] {
            assert_eq!(code_caret(pasted, pasted.chars().count()), 9, "{pasted}");
        }
        // (a letter typed in the middle keeps the caret after it)
        assert_eq!(code_caret("U5XPQ-A7B", 3), 3);
        assert_eq!(code_caret("U5PQ-AX7B", 7), 7);
        assert_eq!(code_caret("U5PQX", 5), 6);
        assert_eq!(code_caret("U5PQ", 4), 4);
    }

    /// `api/scans` as it answers.
    fn list(gate: &str, scan: Option<i64>, ids: &[i64]) -> api::ScanList {
        api::ScanList {
            gate: gate.into(),
            scan,
            scans: ids
                .iter()
                .map(|id| api::Scan {
                    id: *id,
                    nombre: format!("S{id}"),
                    puede_usar: true,
                    puede_gastar: true,
                    puede_publicar: false,
                    saldo_usd: Some(1.0),
                    logo: None,
                    recarga_url: None,
                    grupo: false,
                    es_dueno: false,
                })
                .collect(),
        }
    }

    #[test]
    fn the_scans_are_asked_every_minute_and_a_change_reloads_what_belongs_to_the_other() {
        let mut s = signed_in();
        s.update(Msg::Works(Ok(works(&["a"]))));
        s.nav.work = Some("a".into());
        s.screen = Screen::Page;
        s.last = Some(Here { work: "a".into(), title: "A".into(), chapter: String::new(), page: None, step: String::new(), v: 0, at: 0 });
        let t = Instant::now();
        assert_eq!(s.scans_due(t), vec![Cmd::Scans]);
        assert!(s.scans_due(t).is_empty());
        assert_eq!(s.scans_due(t + SCANS_EVERY), vec![Cmd::Scans]);
        // (the same scan, the balance moved: nothing else)
        let mut l = list("in", Some(12), &[12]);
        l.scans[0].saldo_usd = Some(0.4);
        assert!(s.update(Msg::Scans(Ok(l))).is_empty());
        assert_eq!(s.me.as_ref().unwrap().scans[0].saldo_usd, Some(0.4));
        assert_eq!(s.screen, Screen::Page, "what's open stays");
        // (moved to another: the library is that one's, nothing open and nothing stale)
        let c = s.update(Msg::Scans(Ok(list("in", Some(13), &[12, 13]))));
        assert_eq!(c, vec![Cmd::KeepPrefs, Cmd::Works, Cmd::Activity, Cmd::JobLists]);
        assert_eq!((s.screen.clone(), s.nav.work.clone()), (Screen::Library, None));
        assert!(matches!(s.works, Load::Loading) && s.last.is_none());
        // (the permission taken away: its screen, by the server's word)
        assert_eq!(s.update(Msg::Scans(Ok(list("no_permission", None, &[])))), vec![Cmd::Me]);
        // (a session Capibara ended: back to sign-in)
        s.update(Msg::Scans(Err(ApiError { status: 401, error: "login required".into(), left: 0 })));
        assert_eq!(s.screen, Screen::Login);
    }

    #[test]
    fn back_from_recargar_the_balance_and_the_billing_are_asked_again() {
        let mut s = signed_in();
        assert!(s.focus_changed(false).is_empty());
        assert!(s.focus_changed(true).is_empty(), "back without Recargar: nothing");
        let scan = s.me.as_ref().unwrap().scans[0].clone();
        assert_eq!(s.open_billing(&scan), vec![Cmd::Billing(scan.id)]);
        s.recargar();
        assert!(s.focus_changed(true).is_empty(), "still here: nothing yet");
        assert!(s.focus_changed(false).is_empty(), "off to Capibara");
        assert_eq!(s.focus_changed(true), vec![Cmd::Scans, Cmd::Billing(scan.id)], "back: at once");
        // (its answer lands in the window open)
        let b = api::Billing { scan: scan.id, left: 5.0, ..Default::default() };
        s.update(Msg::Billing(scan.id, Ok(b.clone())));
        assert!(matches!(&s.dialog, Some(Dialog::Billing(v)) if v.load == Load::Ready(b)));
        // (no puedeGastar: no billing)
        assert!(s.open_billing(&api::Scan { puede_gastar: false, ..scan }).is_empty());
    }

    #[test]
    fn choosing_a_scan_goes_to_the_server_and_the_one_on_is_no_change() {
        let mut s = signed_in();
        assert!(s.choose_scan(12).is_empty(), "already on it");
        assert_eq!(s.choose_scan(13), vec![Cmd::SetScan(13)]);
        s.update(Msg::ScanSet(Err(ApiError { status: 403, error: "No tienes permiso para usar Capikoma en ese scan.".into(), left: 0 })));
        assert!(s.toasts.last().unwrap().error, "said, the scan doesn't change");
        assert_eq!(s.me.as_ref().unwrap().scan, Some(12));
    }

    #[test]
    fn a_folders_crumb_opens_it_in_the_work() {
        let mut s = signed_in();
        let p: Project = serde_json::from_value(serde_json::json!({"id": "w", "langs": [], "base_lang": "es", "chapters": ["Tomo 1/Arco/c1", "c2"], "folders": ["Tomo 1", "Tomo 1/Arco"], "summary": {}})).unwrap();
        s.lib.insert("w".into(), Load::Ready(p.clone()));
        s.nav = Nav { work: Some("w".into()), project: Load::Ready(p), chapter: Some("Tomo 1/Arco/c1".into()), ..Nav::default() };
        s.screen = Screen::Page;
        s.prefs.shut.extend(["w/Tomo 1".to_string(), "w/Tomo 1/Arco".to_string()]);
        assert_eq!(s.go_folder("Tomo 1/Arco"), vec![Cmd::KeepPrefs]);
        assert_eq!((s.screen.clone(), s.nav.chapter.clone()), (Screen::Library, None));
        assert!(s.prefs.shut.is_empty(), "it and what holds it, open");
        assert_eq!(s.shelf.row, Some(2), "the arrows on it: after c2 and the folder that holds it");
    }

    #[test]
    fn the_pages_crumb_opens_on_the_page_and_shuts_on_a_second_click() {
        let mut s = signed_in();
        s.nav.page = Some(4);
        s.toggle_pages_menu((10.0, 44.0), (10.0, 12.0, 30.0, 20.0));
        assert_eq!(s.pages_menu.as_ref().map(|m| m.sel), Some(4));
        s.toggle_pages_menu((10.0, 44.0), (10.0, 12.0, 30.0, 20.0));
        assert!(s.pages_menu.is_none());
    }

    #[test]
    fn a_place_link_waits_for_the_sign_in() {
        let mut s = State { screen: Screen::Login, ..State::default() };
        assert!(s.link_arrived("capikoma://w/c1/p001/clean").is_empty());
        assert_eq!(s.link.as_ref().map(|l| l.step.as_str()), Some("clean"));
        // (signing out on the way keeps it)
        s.update(Msg::SignedOut);
        assert!(s.link.is_some());
        s.update(Msg::Me(Ok(owner_me())));
        assert_eq!(s.screen, Screen::Welcome);
        assert!(s.link.is_some(), "the welcome opens it once the models are here");
        assert_eq!(s.follow_link(), vec![Cmd::Project("w".into())]);
        assert!(s.link.is_none());
        assert_eq!(
            (s.nav.work.as_deref(), s.nav.chapter.as_deref(), s.nav.want.as_deref(), s.pg.step.as_str()),
            (Some("w"), Some("c1"), Some("p001"), "clean")
        );
    }

    #[test]
    fn a_link_with_the_works_open_goes_at_once() {
        let mut s = signed_in();
        s.screen = Screen::Library;
        assert_eq!(s.link_arrived("capikoma://w/Tomo%201%2Fc1"), vec![Cmd::Project("w".into())]);
        assert_eq!(s.nav.chapter.as_deref(), Some("Tomo 1/c1"));
        assert!(s.link_arrived("capikoma://").is_empty());
        assert!(s.toasts.last().unwrap().error);
    }

    #[test]
    fn every_screens_title_ends_with_the_name_and_the_version_running() {
        assert_eq!(crate::title(), format!("Capikoma {}", crate::version()));
        // (with this PC's code after it once telemetry gave the install its id)
        let named = crate::app_title();
        assert!(named.starts_with(&crate::title()));
        // (signed out, the sign-in screen)
        let mut s = State::default();
        assert_eq!(s.window_title(), named);
        // (the library, a work, its chapter, a page)
        let mut s2 = signed_in();
        s2.screen = Screen::Library;
        assert_eq!(s2.window_title(), named);
        s2.update(Msg::Works(Ok(vec![Work {
            id: "w".into(),
            title: Some("Banco q7s Sonnet: Fire Punch".into()),
            langs: vec![],
            chapters: 1,
            cover: None,
            scan: None,
        }])));
        s2.open_work("w");
        assert_eq!(s2.window_title(), format!("Banco q7s Sonnet: Fire Punch | {named}"));
        s2.nav.chapter = Some("t01".into());
        s2.nav.pages = Load::Ready(serde_json::from_value(serde_json::json!({"pages": [{"page": "p018"}]})).unwrap());
        s2.nav.page = Some(0);
        s2.screen = Screen::Page;
        assert_eq!(s2.window_title(), format!("p018 de t01, Banco q7s Sonnet: Fire Punch | {named}"));
        for screen in [Screen::Login, Screen::Welcome, Screen::Library, Screen::Page] {
            s.screen = screen;
            assert!(s.window_title().ends_with(&named), "{}", s.window_title());
        }
    }

    #[test]
    fn the_title_says_the_place_and_the_link_too() {
        let mut s = signed_in();
        s.screen = Screen::Library;
        assert_eq!(s.window_title(), crate::app_title());
        assert!(s.here_link().is_none());
        s.update(Msg::Works(Ok(vec![Work { id: "w".into(), title: Some("Berserk".into()), langs: vec![], chapters: 1, cover: None, scan: None }])));
        s.open_work("w");
        assert_eq!(s.window_title(), format!("Berserk | {}", crate::app_title()));
        assert_eq!(s.here_link().unwrap().link(), "capikoma://w");
        s.nav.chapter = Some("c1".into());
        assert_eq!(s.window_title(), format!("c1, Berserk | {}", crate::app_title()));
        s.nav.pages = Load::Ready(serde_json::from_value(serde_json::json!({"pages": [{"page": "p001"}]})).unwrap());
        s.nav.page = Some(0);
        s.screen = Screen::Page;
        s.pg.step = "tr:en".into();
        assert_eq!(s.window_title(), format!("p001 de c1, Berserk | {}", crate::app_title()));
        assert_eq!(s.here_link().unwrap().link(), "capikoma://w/c1/p001/tr-en");
        s.welcome();
        assert_eq!(s.window_title(), crate::app_title());
    }

    #[test]
    fn who_is_where_follows_what_moves_and_asks_once() {
        let mut s = signed_in();
        s.screen = Screen::Library;
        let t0 = Instant::now();
        assert!(s.people_due(t0).contains(&Cmd::Activity), "asked when the library opens");
        assert!(!s.people_due(t0).contains(&Cmd::Activity));
        s.update(Msg::Event(Event::Presence));
        s.update(Msg::Event(Event::Presence));
        assert!(!s.people_due(Instant::now()).contains(&Cmd::Activity), "not at once");
        let later = Instant::now() + Duration::from_secs(1);
        assert!(s.people_due(later).contains(&Cmd::Activity));
        assert!(!s.people_due(later).contains(&Cmd::Activity), "two moves, one question");
        assert!(s.people_due(later + ACTIVITY_EVERY).contains(&Cmd::Activity), "and every little while");
    }

    #[test]
    fn jobs_fail_and_recover_live() {
        let mut s = signed_in();
        let job = |id, state, ended| Job {
            id,
            project: "w".into(),
            chapter: "c1".into(),
            page: "p001".into(),
            state,
            ended,
            error: Some("boom".into()),
            ..Job::test()
        };
        let now = library::now_ms();
        s.update(Msg::JobLists(Ok(vec![job(3, JobState::Failed, now), job(4, JobState::Queued, 0)])));
        assert_eq!(s.jobs.active.len(), 1);
        assert!(s.jobs.errors.is_empty(), "the newer job on its page took over");
        s.update(Msg::Event(Event::Job(job(4, JobState::Failed, now))));
        assert_eq!(s.jobs.errors.keys().copied().collect::<Vec<_>>(), [4]);
        assert!(s.jobs.active.is_empty());
        // (Reintentar: a new job on the page, and the failure leaves)
        s.update(Msg::Event(Event::Job(job(5, JobState::Queued, 0))));
        assert!(s.jobs.errors.is_empty());
        // (what ends well doesn't stay anywhere)
        s.update(Msg::Event(Event::Job(job(5, JobState::Done, now))));
        assert!(s.jobs.active.is_empty() && s.jobs.errors.is_empty());
        // (a log asked for after the row closed: nothing)
        assert!(s.update(Msg::JobLog(5, Ok(job(5, JobState::Done, now)))).is_empty());
        assert!(s.jobs.panel.logs.is_empty());
    }

    fn owner_me() -> Me {
        Me { user: Some(api::User { id: 1, username: "Luis".into(), image_url: None, slug: None }), operator: true, gate: "in".into(), ..Me::default() }
    }

    #[test]
    fn offline_keeps_what_was_loaded_and_comes_back() {
        let mut s = State { screen: Screen::Login, ..State::default() };
        s.update(Msg::Me(Ok(owner_me())));
        s.update(Msg::Works(Ok(works(&["a", "b"]))));
        s.go_library();
        let net = || ApiError { status: 0, error: "refused".into(), left: 0 };
        s.update(Msg::Works(Err(net())));
        assert_eq!(s.works.ready().map(Vec::len), Some(2), "the works stay on screen");
        assert!(s.offline.is_some());
        let t = s.offline.as_ref().unwrap().asked;
        assert!(s.offline_due(t + Duration::from_secs(3)).is_empty());
        assert_eq!(s.offline_due(t + OFFLINE_EVERY), vec![Cmd::Ping], "asked again by itself");
        assert_eq!(s.retry(), vec![Cmd::Ping]);
        assert!(s.retry().is_empty(), "once while it answers");
        s.update(Msg::Ping(Err(net())));
        assert!(s.offline.as_ref().is_some_and(|o| !o.retrying));
        s.nav.work = Some("a".into());
        let c = s.update(Msg::Ping(Ok(12)));
        assert!(s.offline.is_none() && s.reach == Reach::Ms(12));
        assert!(c.contains(&Cmd::Works) && c.contains(&Cmd::Project("a".into())), "back: reloaded {c:?}");
        // nothing loaded yet: the error, with Reintentar
        let mut s = State { screen: Screen::Login, ..State::default() };
        s.update(Msg::Me(Ok(owner_me())));
        s.update(Msg::Works(Err(net())));
        assert!(matches!(s.works, Load::Failed(_)));
        let c = s.retry_all();
        assert!(c.contains(&Cmd::Ping) && c.contains(&Cmd::Works) && s.works == Load::Loading, "{c:?}");
    }

    #[test]
    fn no_server_at_start_is_said_plainly() {
        let mut s = State { reach: Reach::Ms(1), ..State::default() };
        s.update(Msg::Me(Err(ApiError { status: 0, error: "error sending request for url (http://x/api/auth/me)".into(), left: 0 })));
        assert_eq!(s.login.form_err, "No se pudo conectar con el servidor. Revisa tu conexión a internet.");
        assert!(matches!(s.reach, Reach::Down(_)), "not the last answer's time");
    }

    #[test]
    fn library_navigation() {
        let mut s = signed_in();
        assert_eq!(s.open_work("w"), vec![Cmd::Project("w".into())]);
        let proj = Project {
            id: "w".into(),
            langs: vec!["es".into()],
            base_lang: "es".into(),
            chapters: vec!["c1".into(), "c2".into()],
            folders: vec![],
            rules_title: None,
            summary: Default::default(),
        };
        assert!(s.update(Msg::Project("w".into(), Box::new(Ok(proj.clone())))).is_empty(), "a work opens on its list, no chapter yet");
        assert_eq!(s.nav.chapter, None);
        // (an answer for a chapter no longer open is dropped)
        assert!(s.open_chapter("c1").len() == 1);
        assert!(s.open_chapter("c2").len() == 1);
        s.update(Msg::Chapter("w".into(), "c1".into(), Ok(Chapter { pages: vec![page("p009")], ..Default::default() })));
        assert_eq!(s.nav.pages, Load::Loading);
        s.update(Msg::Chapter("w".into(), "c2".into(), Ok(Chapter { pages: vec![page("p001"), page("p002"), page("p003")], ..Default::default() })));
        s.open_page_at(1);
        assert_eq!((s.screen.clone(), s.open_page().unwrap().page.as_str()), (Screen::Page, "p002"));
        assert!(s.step_page(1) && !s.step_page(1));
        assert!(s.step_page(-2) && !s.step_page(-1));
        // (the list asked again with a page added before: the open page is still the open page)
        s.open_page_at(1);
        s.update(Msg::Chapter(
            "w".into(),
            "c2".into(),
            Ok(Chapter { pages: vec![page("p000"), page("p001"), page("p002"), page("p003")], ..Default::default() }),
        ));
        assert_eq!(s.open_page().unwrap().page, "p002");
        // (someone removed the chapter open: told, and back on the work's list)
        s.update(Msg::Project("w".into(), Box::new(Ok(Project { chapters: vec!["c1".into()], ..proj }))));
        assert_eq!((s.nav.chapter.clone(), s.screen.clone()), (None, Screen::Library));
        assert!(s.toasts.iter().any(|t| t.error && t.text == "c2 ya no está en la obra"));
    }

    #[test]
    fn someone_moves_or_deletes_the_chapter_open() {
        let mut s = signed_in();
        let proj = Project {
            id: "w".into(),
            langs: vec![],
            base_lang: "es".into(),
            chapters: vec!["c1".into(), "vol/c2".into()],
            folders: vec![],
            rules_title: None,
            summary: Default::default(),
        };
        s.update(Msg::Project("w".into(), Box::new(Ok(proj))));
        s.nav.work = Some("w".into());
        s.nav.chapter = Some("vol/c2".into());
        s.update(Msg::Chapter("w".into(), "vol/c2".into(), Ok(Chapter { pages: vec![page("p001"), page("p002")], ..Default::default() })));
        s.open_page_at(1);
        let lib = |d: serde_json::Value| Msg::Event(Event::Library("w".into(), d));
        // (another chapter: nothing)
        s.update(lib(serde_json::json!({"kind": "moved", "from": "c1", "to": "c9", "by": "bea"})));
        assert_eq!(s.nav.chapter.as_deref(), Some("vol/c2"));
        assert!(s.toasts.is_empty());
        // (its folder moved: it follows, on the same page, asked again, and it's said)
        let c = s.update(lib(serde_json::json!({"kind": "folder_moved", "from": "vol", "to": "tomo", "chapters": 1, "by": "bea"})));
        assert_eq!(s.nav.chapter.as_deref(), Some("tomo/c2"));
        assert!(c.contains(&Cmd::Chapter("w".into(), "tomo/c2".into())), "{c:?}");
        assert_eq!((s.screen.clone(), s.open_page().unwrap().page.as_str()), (Screen::Page, "p002"));
        assert_eq!(s.window_title(), format!("p002 de tomo/c2, w | {}", crate::title()));
        assert!(s.toasts.iter().any(|t| !t.error && t.text == "bea movió este capítulo a tomo/c2"));
        // (the open page removed)
        s.update(lib(serde_json::json!({"kind": "page_deleted", "chapter": "tomo/c2", "page": "p002", "by": "bea"})));
        assert!(s.toasts.iter().any(|t| t.error && t.text == "bea eliminó la página p002, que tenías abierta. Volviste al capítulo"));
        assert_eq!(
            (s.screen.clone(), s.nav.chapter.as_deref(), s.nav.page),
            (Screen::Library, Some("tomo/c2"), None),
            "out of the page that is gone, on its chapter"
        );
        // (deleted: told, back on the work's list; the person's own isn't told)
        s.update(lib(serde_json::json!({"kind": "deleted", "chapter": "tomo/c2", "by": "bea"})));
        assert_eq!((s.nav.chapter.clone(), s.screen.clone()), (None, Screen::Library));
        assert!(s.toasts.iter().any(|t| t.error && t.text == "bea eliminó este capítulo, tomo/c2"));
        let n = s.toasts.len();
        s.nav.chapter = Some("c1".into());
        let me = s.me.as_ref().unwrap().user.as_ref().map_or("human".to_string(), |u| u.handle().to_string());
        s.update(lib(serde_json::json!({"kind": "moved", "from": "c1", "to": "c3", "by": me})));
        assert_eq!((s.nav.chapter.as_deref(), s.toasts.len()), (Some("c3"), n));
    }

    #[test]
    fn events_drive_jobs_and_refreshes() {
        let mut s = signed_in();
        s.open_work("w");
        s.nav.chapter = Some("c1".into());
        let job = |state| Job {
            gpu: None,
            log: String::new(),
            id: 9,
            project: "w".into(),
            chapter: "c1".into(),
            page: "p001".into(),
            steps: vec![],
            current: 0,
            state,
            error: None,
            by: String::new(),
            started: 0,
            created: 0,
            ended: 0,
        };
        s.update(Msg::Event(Event::Job(job(JobState::Running))));
        assert_eq!(s.jobs.active.len(), 1);
        s.update(Msg::Event(Event::Job(job(JobState::Done))));
        assert!(s.jobs.active.is_empty() && s.jobs.ended.is_some());
        assert_eq!(s.update(Msg::Event(Event::Page("w/c1/p001".into()))), vec![Cmd::Chapter("w".into(), "c1".into())]);
        assert!(s.update(Msg::Event(Event::Page("w/c10/p001".into()))).is_empty());
        assert!(s.update(Msg::Event(Event::Page("other/c1/p001".into()))).is_empty());
        s.update(Msg::EventsDown("eof".into()));
        assert!(!s.events_due(Instant::now()));
        assert!(s.events_due(Instant::now() + EVENTS_RETRY));
    }

    #[test]
    fn signed_out_answers_go_back_to_sign_in() {
        let mut s = signed_in();
        s.login.email = "ana@capichan.com".into();
        let c = s.update(Msg::Works(Err(ApiError { status: 401, error: "login required".into(), left: 0 })));
        assert_eq!((s.screen.clone(), c), (Screen::Login, vec![Cmd::KeepSession]));
        assert_eq!(s.login.email, "ana@capichan.com");
        assert!(!s.events_on);
        assert_eq!(s.login.form_err, SESSION_ENDED, "the session ended under someone at work: the sign-in says why they're there");
        // (their own Salir: nothing to explain)
        let mut s = signed_in();
        assert_eq!(s.sign_out(), vec![Cmd::SignOut]);
        s.update(Msg::SignedOut);
        assert_eq!((s.screen.clone(), s.login.form_err.as_str()), (Screen::Login, ""));
        // (nobody was in: the first answer of a PC with no session)
        let mut s = State::default();
        s.update(Msg::SignedOut);
        assert_eq!(s.login.form_err, "");
    }

    #[test]
    fn toasts_collapse_count_cap_and_leave() {
        let mut s = State::default();
        s.toast("Listo", false);
        s.toast("No se pudo", true);
        s.toast("Listo", false);
        assert_eq!(s.toasts.len(), 2);
        let shown: Vec<String> = s.toasts_shown().map(|(_, t)| t.shown()).collect();
        assert_eq!(shown, ["Listo (2)", "No se pudo"], "the same text is one toast, counted, back on top");
        // (small acts in a row: the newest in place of the one before; an error and a Deshacer stay)
        for i in 0..5 {
            s.toast(format!("Hecho {i}"), false);
        }
        let shown: Vec<&str> = s.toasts_shown().map(|(_, t)| t.text.as_str()).collect();
        assert_eq!(shown, ["Hecho 4", "No se pudo"]);
        s.toasts.last_mut().unwrap().undo = Some(1);
        s.toast("Otro", false);
        assert_eq!(s.toasts.len(), 3, "a Deshacer isn't replaced");
        for i in 0..5 {
            s.toast(format!("No se pudo {i}"), true);
        }
        assert_eq!(s.toasts_shown().count(), TOASTS_SHOWN, "three at most, the newest first");
        for i in 0..20 {
            s.toast(format!("n{i}"), true);
        }
        assert_eq!(s.toasts.len(), TOASTS_KEPT);
        // (a plain one leaves after its time, an error stays longer, then leaves too)
        let mut s = State::default();
        s.toast("Listo", false);
        s.toast("No se pudo", true);
        let now = Instant::now();
        s.tick(now + Duration::from_secs(5));
        assert_eq!(s.toasts.len(), 1);
        assert!(s.toasts[0].error);
        s.tick(now + Duration::from_secs(60));
        assert!(s.toasts.is_empty());
    }

    #[test]
    fn the_welcome_comes_first_and_resumes_the_last_place() {
        let here = Here { work: "w".into(), title: "Mi obra".into(), chapter: "c2".into(), page: Some("p002".into()), step: "clean".into(), v: 0, at: 0 };
        let (mut s, _) = State::boot(Some(here.clone()), None);
        s.update(Msg::Me(Ok(me(Some("owner")))));
        assert_eq!(s.screen, Screen::Welcome);
        assert!(s.remember().is_empty(), "nothing open: the place kept stays");
        assert_eq!(s.resume(), vec![Cmd::Project("w".into())]);
        let proj = Project {
            id: "w".into(),
            langs: vec![],
            base_lang: "es".into(),
            chapters: vec!["c1".into(), "c2".into()],
            folders: vec![],
            rules_title: None,
            summary: Default::default(),
        };
        // (the chapter kept opens, not the first)
        assert_eq!(s.update(Msg::Project("w".into(), Box::new(Ok(proj)))), vec![Cmd::Chapter("w".into(), "c2".into())]);
        assert!(s.remember().is_empty(), "reopening: nothing kept half way");
        s.update(Msg::Chapter("w".into(), "c2".into(), Ok(Chapter { pages: vec![page("p001"), page("p002")], ..Default::default() })));
        assert_eq!((s.screen.clone(), s.open_page().unwrap().page.as_str()), (Screen::Page, "p002"));
        assert_eq!(s.pg.step, "clean", "and its step");
        // (a work's list and a chapter are places too)
        s.go("w", "", "");
        s.update(Msg::Project(
            "w".into(),
            Box::new(Ok(Project {
                id: "w".into(),
                langs: vec![],
                base_lang: "es".into(),
                chapters: vec!["c1".into()],
                folders: vec![],
                rules_title: None,
                summary: Default::default(),
            })),
        ));
        s.remember();
        let there = s.last.clone().unwrap();
        assert_eq!((there.chapter.as_str(), there.page.as_deref(), there.step.as_str()), ("", None, ""));
        s.welcome();
        assert_eq!(s.resume(), vec![Cmd::Project("w".into())]);
        assert_eq!((s.screen.clone(), s.nav.chapter.clone()), (Screen::Library, None));
        s.last = Some(here.clone());
        s.resume();
        s.update(Msg::Project(
            "w".into(),
            Box::new(Ok(Project {
                id: "w".into(),
                langs: vec![],
                base_lang: "es".into(),
                chapters: vec!["c1".into(), "c2".into()],
                folders: vec![],
                rules_title: None,
                summary: Default::default(),
            })),
        ));
        s.update(Msg::Chapter("w".into(), "c2".into(), Ok(Chapter { pages: vec![page("p001"), page("p002")], ..Default::default() })));
        // (the works list not loaded: the work's id stands for its title)
        assert_eq!(s.remember(), vec![Cmd::KeepLast, Cmd::KeepPrefs]);
        assert_eq!(s.last.as_ref().unwrap().title, "w");
        s.step_page(-1);
        s.remember();
        assert_eq!(s.last.as_ref().unwrap().page.as_deref(), Some("p001"));
        s.welcome();
        assert_eq!(s.screen, Screen::Welcome);
        s.go_library();
        assert_eq!((s.screen.clone(), s.nav.work.clone()), (Screen::Library, None));
        // (signing out keeps this device's place)
        s.update(Msg::SignedOut);
        assert_eq!(s.last.as_ref().unwrap().page.as_deref(), Some("p001"));
    }

    #[test]
    fn the_welcome_asks_the_server_every_little_while() {
        let mut s = State { screen: Screen::Login, ..State::default() };
        let t = Instant::now();
        assert_eq!(s.welcome_due(t), vec![Cmd::Ping]);
        assert!(s.welcome_due(t + Duration::from_secs(5)).is_empty());
        s.update(Msg::Me(Ok(me(Some("in")))));
        assert_eq!(s.welcome_due(t + WELCOME_EVERY), vec![Cmd::Ping, Cmd::Activity]);
        s.go_library();
        assert!(s.welcome_due(t + WELCOME_EVERY * 3).is_empty(), "the library has people_due");
        s.welcome();
        assert_eq!(s.welcome_due(t + WELCOME_EVERY * 3).len(), 2);
        s.update(Msg::Ping(Ok(42)));
        assert_eq!(s.reach, Reach::Ms(42));
        s.update(Msg::Ping(Err(ApiError { status: 0, error: "refused".into(), left: 0 })));
        assert!(matches!(s.reach, Reach::Down(_)));
    }

    #[test]
    fn welcome_words() {
        let n = |v: &[&str]| names_es(&v.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!(
            (n(&[]), n(&["Ana"]), n(&["Ana", "Bea", "Ana"]), n(&["Ana", "Bea", "Ceci"])),
            ("".into(), "Ana".into(), "Ana y Bea".into(), "Ana, Bea y Ceci".into())
        );
        assert_eq!((jobs_es(0), jobs_es(1), jobs_es(3)), ("Nada en curso".into(), "1 trabajo en curso".into(), "3 trabajos en curso".into()));
    }

    fn proj(id: &str, chapters: &[&str]) -> Project {
        Project {
            id: id.into(),
            langs: vec!["es".into()],
            base_lang: "es".into(),
            chapters: chapters.iter().map(|c| c.to_string()).collect(),
            folders: vec![],
            rules_title: None,
            summary: Default::default(),
        }
    }

    fn works(ids: &[&str]) -> Vec<Work> {
        ids.iter().map(|id| Work { id: id.to_string(), title: None, langs: vec![], chapters: 1, cover: None, scan: None }).collect()
    }

    #[test]
    fn the_library_reads_every_works_progress() {
        let mut s = signed_in();
        let c = s.update(Msg::Works(Ok(works(&["a", "b"]))));
        assert_eq!(c, vec![Cmd::Project("a".into()), Cmd::Project("b".into()), Cmd::Archived]);
        // (asked once: the list again asks only for a new work)
        assert_eq!(s.update(Msg::Works(Ok(works(&["a", "b", "c"])))), vec![Cmd::Project("c".into()), Cmd::Archived]);
        // (an answer for a work not open still fills the library, and opens nothing)
        assert!(s.update(Msg::Project("a".into(), Box::new(Ok(proj("a", &["c1"]))))).is_empty());
        assert_eq!(s.project("a").unwrap().chapters, ["c1"]);
        assert_eq!(s.nav.work, None);
        // (a work gone from the list is forgotten)
        s.update(Msg::Works(Ok(works(&["b"]))));
        assert!(s.project("a").is_none() && s.lib.len() == 1);
        // (a job that ends reads its work's progress again)
        let job = Job {
            gpu: None,
            log: String::new(),
            id: 1,
            project: "b".into(),
            chapter: "c1".into(),
            page: "p001".into(),
            steps: vec![],
            current: 0,
            state: JobState::Done,
            error: None,
            by: String::new(),
            started: 0,
            created: 0,
            ended: 0,
        };
        assert_eq!(s.update(Msg::Event(Event::Job(job))), vec![Cmd::Project("b".into())]);
        assert_eq!(s.update(Msg::Event(Event::Library("b".into(), serde_json::json!({"kind": "pages"})))), vec![Cmd::Project("b".into()), Cmd::Works]);
    }

    #[test]
    fn a_chapter_back_from_the_bucket() {
        let mut s = signed_in();
        s.nav.work = Some("a".into());
        s.nav.chapter = Some("c1".into());
        let ev = |p: &str, ch: &str, done| Msg::Event(Event::Fetch(p.into(), ch.into(), done));
        // (another chapter's: nothing on this screen)
        assert!(s.update(ev("a", "c2", false)).is_empty());
        assert_eq!(s.fetching, None);
        assert!(s.update(ev("a", "c1", false)).is_empty());
        assert_eq!(s.fetching, Some(("a".into(), "c1".into())));
        assert!(s.update(ev("a", "c2", true)).is_empty());
        assert!(s.fetching.is_some());
        assert_eq!(s.update(ev("a", "c1", true)), vec![Cmd::Chapter("a".into(), "c1".into())]);
        assert_eq!(s.fetching, None);
        assert_eq!(Event::parse(r#"{"type":"fetch","project":"a","chapter":"v/c1","done":false}"#), Some(Event::Fetch("a".into(), "v/c1".into(), false)));
    }

    #[test]
    fn the_tree_opens_and_remembers() {
        let mut s = signed_in();
        s.update(Msg::Works(Ok(works(&["b", "a"]))));
        assert_eq!(s.tree(), vec![library::Row::Work("a".into()), library::Row::Work("b".into())]);
        assert_eq!(s.toggle_work("a"), vec![Cmd::KeepPrefs], "its chapters are being read already");
        s.update(Msg::Project("a".into(), Box::new(Ok(proj("a", &["c2", "c1"])))));
        assert_eq!(s.tree().len(), 4);
        assert_eq!(s.toggle_chapter("a", "c1"), vec![Cmd::Chapter("a".into(), "c1".into())]);
        s.update(Msg::Chapter("a".into(), "c1".into(), Ok(Chapter { pages: vec![page("p001"), page("p002")], ..Default::default() })));
        let t = s.tree();
        assert_eq!(t[2], library::Row::Page { work: "a".into(), chapter: "c1".into(), page: "p001".into() });
        assert_eq!(t.len(), 6);
        // (a page changing in a chapter open in the tree reads it again)
        assert_eq!(s.update(Msg::Event(Event::Page("a/c1/p002".into()))), vec![Cmd::Chapter("a".into(), "c1".into())]);
        assert!(s.toggle_chapter("a", "c1").is_empty());
        s.toggle_work("a");
        assert_eq!(s.tree().len(), 2);
        assert!(s.prefs.open_works.is_empty());
        // (the choices survive signing out)
        s.toggle_side();
        s.update(Msg::SignedOut);
        assert!(!s.prefs.side);
    }

    #[test]
    fn the_sidebar_over_a_page_is_only_asked_for() {
        let mut s = signed_in();
        s.screen = Screen::Library;
        assert!(s.side_shown());
        s.screen = Screen::Page;
        assert!(!s.side_shown(), "hidden over a page unless asked");
        assert!(s.toggle_side().is_empty(), "not remembered");
        assert!(s.side_shown() && s.prefs.side);
        s.toggle_side();
        assert!(!s.side_shown());
        s.screen = Screen::Library;
        assert_eq!(s.toggle_side(), vec![Cmd::KeepPrefs]);
        assert!(!s.side_shown() && !s.prefs.side);
        // the work's name in the top bar: its chapters
        s.nav = Nav { work: Some("a".into()), chapter: Some("c1".into()), page: Some(2), ..Nav::default() };
        s.screen = Screen::Page;
        s.go_work();
        assert_eq!((s.screen.clone(), s.nav.chapter.clone(), s.nav.page), (Screen::Library, None, None));
    }

    #[test]
    fn recientes_keeps_one_place_per_work() {
        let mut s = signed_in();
        for (w, ch) in [("a", "c1"), ("b", "c1"), ("a", "c2")] {
            s.go(w, ch, "");
            s.update(Msg::Project(w.into(), Box::new(Ok(proj(w, &["c1", "c2"])))));
            s.update(Msg::Chapter(w.into(), ch.into(), Ok(Chapter { pages: vec![page("p001")], ..Default::default() })));
            assert!(s.remember().contains(&Cmd::KeepPrefs));
        }
        let r: Vec<_> = s.prefs.recent.iter().map(|h| format!("{}/{}", h.work, h.chapter)).collect();
        assert_eq!(r, ["a/c2", "b/c1"]);
        // (the finder offers them first with nothing typed)
        let places = s.places();
        assert_eq!(library::matches(&places, "", "", 3)[0].chapter, "c2");
        // (a page asked by the finder opens once its chapter is in)
        s.go("a", "c1", "p001");
        assert_eq!(s.nav.want.as_deref(), Some("p001"));
        s.update(Msg::Chapter("a".into(), "c1".into(), Ok(Chapter { pages: vec![page("p001")], ..Default::default() })));
        assert_eq!(s.screen, Screen::Page);
    }

    #[test]
    fn the_app_tells_where_it_is_as_a_tab_does() {
        let mut s = State::default();
        let t0 = Instant::now();
        assert!(s.presence_due(t0).is_empty(), "signed out: nothing");
        let mut s = signed_in();
        s.update(Msg::Works(Ok(works(&["a"]))));
        let t0 = Instant::now();
        let Some(Cmd::Presence(p)) = s.presence_due(t0).pop() else { panic!() };
        assert!(p.tab.starts_with("nat") && p.tab.len() <= 40 && p.project.is_empty(), "the works list");
        assert!(s.presence_due(t0 + Duration::from_secs(5)).is_empty(), "the same place: only as a beat");
        assert_eq!(s.presence_due(t0 + PRESENCE_EVERY).len(), 1);
        s.go("a", "c1", "");
        let Some(Cmd::Presence(p)) = s.presence_due(t0 + PRESENCE_EVERY).pop() else { panic!() };
        assert_eq!((p.project.as_str(), p.chapter.as_str(), p.page.as_str()), ("a", "c1", ""), "moved: told at once");
    }

    #[test]
    fn a_folder_is_deleted_with_its_chapters() {
        let mut s = signed_in();
        s.update(Msg::Works(Ok(works(&["a"]))));
        s.go("a", "vol1/c1", "");
        s.ask_delete_folder("a", "vol1");
        assert_eq!(s.confirm(), vec![Cmd::Delete { work: "a".into(), chapter: Some("vol1".into()), folder: true }]);
        s.update(Msg::Done(Act::Deleted { work: "a".into(), chapter: Some("vol1".into()), folder: true }, Ok(())));
        assert!(s.dialog.is_none() && s.toasts[0].text == "Carpeta vol1 eliminada");
        assert_eq!((s.nav.chapter.as_deref(), &s.screen), (None, &Screen::Library), "the chapter open was inside it");
    }

    #[test]
    fn rename_and_delete() {
        let mut s = signed_in();
        s.update(Msg::Works(Ok(works(&["a"]))));
        s.ask_rename("a", Some("vol1/c1"));
        let Some(Dialog::Rename { text, .. }) = &mut s.dialog else { panic!() };
        assert_eq!(text, "c1");
        *text = " c01 ".into();
        assert_eq!(s.confirm(), vec![Cmd::Rename { work: "a".into(), chapter: Some("vol1/c1".into()), to: "vol1/c01".into() }]);
        assert!(s.confirm().is_empty(), "once");
        let act = Act::Renamed { work: "a".into(), chapter: Some("vol1/c1".into()), to: "vol1/c01".into() };
        s.update(Msg::Done(act.clone(), Err(ApiError { status: 409, error: "ya existe vol1/c01".into(), left: 0 })));
        assert!(matches!(&s.dialog, Some(Dialog::Rename { err, busy: false, .. }) if err == "Ya existe vol1/c01."), "the error in the dialog");
        s.confirm();
        assert_eq!(s.update(Msg::Done(act, Ok(()))), vec![Cmd::Works, Cmd::Project("a".into())]);
        assert!(s.dialog.is_none() && s.toasts.is_empty(), "the list shows it");
        // a work goes only with its name typed (no list loaded here: its name is its id)
        s.go("a", "", "");
        s.ask_delete("a", None);
        assert!(s.confirm().is_empty());
        let Some(Dialog::Delete { typed, err, .. }) = &mut s.dialog else { panic!() };
        assert_eq!(err, "Escribe «a» para confirmar.");
        *typed = "a".into();
        assert_eq!(s.confirm(), vec![Cmd::Delete { work: "a".into(), chapter: None, folder: false }]);
        s.update(Msg::Done(Act::Deleted { work: "a".into(), chapter: None, folder: false }, Ok(())));
        assert_eq!((s.nav.work.clone(), s.dialog.clone()), (None, None), "its screen left");
        // (the AI at work on it: refused, with the reason)
        s.update(Msg::Event(Event::Job(Job {
            gpu: None,
            log: String::new(),
            id: 3,
            project: "b".into(),
            chapter: "c1".into(),
            page: "p001".into(),
            steps: vec![],
            current: 0,
            state: JobState::Running,
            error: None,
            by: String::new(),
            started: 0,
            created: 0,
            ended: 0,
        })));
        assert!(s.busy_on("b", Some("c1")).is_some() && s.busy_on("b", Some("c2")).is_none() && s.busy_on("b", None).is_some());
    }

    #[test]
    fn nueva_obra_makes_the_work_then_uploads_its_raws() {
        let mut s = signed_in();
        s.new_work();
        assert!(s.confirm().is_empty(), "no name");
        let Some(Dialog::NewWork(f)) = &mut s.dialog else { panic!() };
        f.name = "Steel Ball Run".into();
        f.langs = vec!["es".into()];
        let c = s.confirm();
        assert_eq!(
            c,
            vec![Cmd::CreateWork(api::NewWork {
                name: "Steel Ball Run".into(),
                langs: vec!["es".into()],
                source_lang: "en".into(),
                base_lang: "es".into(),
                color: None,
                tags_from: None,
                escalado: api::EscaladoOf::No,
                scale: 2
            })]
        );
        s.update(Msg::Created(Ok("steel-ball-run".into())));
        assert!(s.confirm().is_empty(), "no raws yet");
        assert_eq!(s.pick(true), vec![Cmd::Pick { folder: true }]);
        assert!(s.pick(false).is_empty(), "one picker at a time");
        let it = |p: &str| Picked { path: p.into(), size: 10 };
        s.update(Msg::Picked(vec![it("cap 1/2.jpg"), it("cap 1/1.jpg")], vec![]));
        let c = s.confirm();
        let Cmd::Upload { work, chapters } = &c[0] else { panic!() };
        assert_eq!((work.as_str(), chapters[0].name.as_str(), chapters[0].pages.clone()), ("steel-ball-run", "cap 1", vec![(1, "1".into()), (0, "2".into())]));
        assert!(s.close_dialog().is_empty(), "not closed while it uploads");
        s.update(Msg::Uploaded { ok: true, why: None });
        s.update(Msg::Uploaded { ok: true, why: None });
        let c = s.update(Msg::UploadEnd(Ok(())));
        assert_eq!(c, vec![Cmd::Works, Cmd::Project("steel-ball-run".into())]);
        assert_eq!((s.dialog.clone(), s.toasts[0].text.as_str()), (None, "Listo: cap 1"));
        // (closed before the raws: its work opens, they come later)
        s.new_work();
        let Some(Dialog::NewWork(f)) = &mut s.dialog else { panic!() };
        f.id = Some("otra".into());
        assert_eq!(s.close_dialog(), vec![Cmd::Project("otra".into())]);
    }

    #[test]
    fn folders_open_move_and_are_made() {
        let mut s = signed_in();
        let mut p = proj("w", &["vol1/c1", "vol1/c2", "c0"]);
        p.folders = vec!["vol2".into()];
        s.update(Msg::Works(Ok(works(&["w"]))));
        s.update(Msg::Project("w".into(), Box::new(Ok(p))));
        let tree = |s: &State| s.chapter_tree("w");
        use library::Node::{Chapter as C, Folder as F};
        assert_eq!(tree(&s), [C("c0".into()), F("vol1".into()), C("vol1/c1".into()), C("vol1/c2".into()), F("vol2".into())]);
        assert_eq!(s.toggle_folder("w", "vol1"), vec![Cmd::KeepPrefs]);
        assert_eq!(tree(&s), [C("c0".into()), F("vol1".into()), F("vol2".into())], "shut, kept on this device");
        assert!(s.prefs.shut.contains("w/vol1"));
        s.toggle_folder("w", "vol1");
        // Mover a: the chapter into vol2, said in a toast; the chapter open follows
        s.ask_move("w", "vol1/c1", false);
        let Some(Dialog::Move { targets, .. }) = &s.dialog else { panic!() };
        assert_eq!(targets, &["", "vol2"]);
        assert!(s.confirm().is_empty(), "nothing chosen yet");
        let Some(Dialog::Move { to, err, .. }) = &mut s.dialog else { panic!() };
        assert_eq!(err, "Elige a dónde moverlo.");
        *to = Some("vol2".into());
        let c = s.confirm();
        assert_eq!(c, vec![Cmd::Move { work: "w".into(), from: "vol1/c1".into(), to: "vol2/c1".into(), folder: false }]);
        s.nav.work = Some("w".into());
        s.nav.chapter = Some("vol1/c1".into());
        let c = s.update(Msg::Done(Act::Moved { work: "w".into(), from: "vol1/c1".into(), to: "vol2/c1".into(), folder: false }, Ok(())));
        assert!(c.contains(&Cmd::Chapter("w".into(), "vol2/c1".into())));
        assert_eq!((s.dialog.clone(), s.nav.chapter.as_deref()), (None, Some("vol2/c1")));
        // a folder renamed carries the chapter open inside it
        s.ask_rename_folder("w", "vol2");
        let Some(Dialog::Rename { text, .. }) = &mut s.dialog else { panic!() };
        *text = "Tomo 2".into();
        assert_eq!(s.confirm(), vec![Cmd::Move { work: "w".into(), from: "vol2".into(), to: "Tomo 2".into(), folder: true }]);
        s.update(Msg::Done(Act::Moved { work: "w".into(), from: "vol2".into(), to: "Tomo 2".into(), folder: true }, Ok(())));
        assert_eq!(s.nav.chapter.as_deref(), Some("Tomo 2/c1"));
        // Nueva carpeta: inside a folder, a taken name refused, the server's error in the dialog
        s.ask_folder("w", "vol1");
        let Some(Dialog::NewFolder { text, .. }) = &mut s.dialog else { panic!() };
        *text = " c2 ".into();
        assert!(s.confirm().is_empty());
        let Some(Dialog::NewFolder { text, err, .. }) = &mut s.dialog else { panic!() };
        assert_eq!(err, "Ya hay una carpeta o un capítulo vol1/c2.");
        *text = "extras".into();
        assert_eq!(s.confirm(), vec![Cmd::NewFolder { work: "w".into(), path: "vol1/extras".into() }]);
        s.update(Msg::Done(
            Act::Folder { work: "w".into(), path: "vol1/extras".into() },
            Err(ApiError { status: 409, error: "ya existe vol1/extras".into(), left: 0 }),
        ));
        assert!(matches!(&s.dialog, Some(Dialog::NewFolder { err, busy: false, .. }) if err == "Ya existe vol1/extras."));
        assert_eq!(s.confirm().len(), 1, "tried again");
        s.update(Msg::Done(Act::Folder { work: "w".into(), path: "vol1/extras".into() }, Ok(())));
        assert_eq!(s.dialog, None);
    }

    #[test]
    fn works_are_archived_and_brought_back() {
        let mut s = State::default();
        s.update(Msg::Me(Ok(me(Some("owner")))));
        assert!(s.update(Msg::Works(Ok(works(&["a", "b"])))).contains(&Cmd::Archived), "owners see Archivadas");
        s.update(Msg::Archived(Ok(vec![api::Archived { id: "z".into(), title: Some("Zeta".into()) }])));
        assert_eq!(s.show_archived(true), vec![Cmd::Archived]);
        assert_eq!(s.archive("a", true), vec![Cmd::Archive { work: "a".into(), archived: true }]);
        s.nav.work = Some("a".into());
        s.prefs.open_works.insert("a".into());
        let c = s.update(Msg::Done(Act::Archived { work: "a".into(), archived: true }, Ok(())));
        assert_eq!(c, vec![Cmd::Works, Cmd::KeepPrefs]);
        assert_eq!((s.nav.work.clone(), s.prefs.open_works.contains("a")), (None, false), "the work open closes");
        assert_eq!(s.toasts[0].text, "a archivada: la recuperas en Archivadas");
        s.update(Msg::Done(Act::Archived { work: "z".into(), archived: false }, Ok(())));
        assert_eq!(s.toasts.last().unwrap().text, "Obra recuperada");
        // (nothing archived left: the works again)
        s.update(Msg::Archived(Ok(vec![])));
        assert!(!s.home.archived);
    }

    #[test]
    fn a_chapter_is_added_to_a_work() {
        let mut s = signed_in();
        s.update(Msg::Works(Ok(works(&["w"]))));
        let mut p = proj("w", &["c1"]);
        p.summary.insert("c1".into(), api::ChapterSummary { pages: 12, first: Some("p001".into()), last: Some("p011-p012".into()), ..Default::default() });
        // (asked for the numbers when its chapters are not in)
        assert_eq!(s.add_chapter("w"), vec![Cmd::Project("w".into())]);
        s.update(Msg::Project("w".into(), Box::new(Ok(p))));
        let it = |p: &str| Picked { path: p.into(), size: 10 };
        s.update(Msg::Picked(vec![], vec!["c2.cbr (formato no soportado: usa ZIP o CBZ)".into()]));
        let Some(Dialog::NewWork(f)) = &s.dialog else { panic!() };
        assert_eq!(f.err, "Nada para subir: c2.cbr (formato no soportado: usa ZIP o CBZ)");
        s.update(Msg::Picked(vec![it("c2/01.jpg"), it("c2/02.jpg"), it("c1/13.jpg")], vec!["c2/info.txt (no es imagen)".into()]));
        let Cmd::Upload { work, chapters } = &s.confirm()[0] else { panic!() };
        let got: Vec<_> = chapters.iter().map(|c| (c.name.as_str(), c.exists, c.pages.iter().map(|p| p.1.as_str()).collect::<Vec<_>>())).collect();
        assert_eq!(work, "w");
        assert_eq!(got, vec![("c1", true, vec!["13"]), ("c2", false, vec!["01", "02"])], "each its file's name");
        s.update(Msg::Uploaded { ok: true, why: None });
        // (closing after the upload keeps the work as it is open)
        s.nav.work = Some("w".into());
        let c = s.update(Msg::UploadEnd(Ok(())));
        assert_eq!(c, vec![Cmd::Works, Cmd::Project("w".into())]);
    }

    #[test]
    fn the_name_edited_on_the_welcome_is_saved_or_says_why() {
        let mut s = State {
            me: Some(Me { user: Some(api::User { id: 1, username: "luis.choque".into(), image_url: None, slug: None }), ..Default::default() }),
            name_edit: Some(NameEdit { text: " Luis ".into(), busy: true, ..Default::default() }),
            ..Default::default()
        };
        s.update(Msg::NameSaved(Err(ApiError { status: 400, error: "el nombre no puede quedar vacío".into(), left: 0 })));
        let e = s.name_edit.as_ref().unwrap();
        assert!(!e.busy && !e.err.is_empty(), "stays open, saying why");
        s.update(Msg::NameSaved(Ok(())));
        assert!(s.name_edit.is_none());
        assert_eq!(s.me.unwrap().user.unwrap().username, "Luis");
    }

    #[test]
    fn helpers() {
        assert_eq!(date_es(1_762_214_400_000), "4 de noviembre de 2025");
        assert_eq!(date_es(0), "1 de enero de 1970");
    }
}
