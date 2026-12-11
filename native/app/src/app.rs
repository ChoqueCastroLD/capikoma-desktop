//! The eframe app: runs the state's calls against the server, keeps the pages' pictures as textures and draws the
//! screen the state is on.

use serde_json::Value;
use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender, channel};

use eframe::egui;
use web_time::{Duration, Instant};

use crate::api::{self, Client};
use crate::library::PlanChapter;
use crate::platform;
use crate::state::{Act, Cmd, Here, Msg, Screen, State};
use crate::ui;
use crate::update::{self, UpdateState, Updates};

/// A picture of the server's, by its URL (versioned: a URL never changes its picture).
#[derive(Clone)]
pub enum Tex {
    Loading,
    Ready(egui::TextureHandle),
    Failed(String),
}

pub struct Images {
    /// Each picture and the frame it was last drawn in.
    map: HashMap<String, (Tex, u64)>,
    frame: u64,
    tx: Sender<(String, Result<egui::ColorImage, String>)>,
    rx: Receiver<(String, Result<egui::ColorImage, String>)>,
    /// The picture last seen of each page's view, by its `last` key: what shows while the page's new one comes.
    lasts: HashMap<String, String>,
}

/// Pictures kept at most; past it the ones not drawn for longest go (covers, thumbnails and a few full pages).
const KEEP: usize = 600;
/// Pictures of a whole page kept as textures (23 MB each at 2000 x 2870): the rest are on the disk.
const KEEP_BIG: usize = 16;
/// A picture this wide is a whole page's.
const BIG_W: usize = 1000;

/// How a picture of a page's view is on its way to the screen.
pub enum Standin {
    /// The picture (or the last one seen of that view, while it comes).
    Shown(egui::TextureHandle),
    Waiting,
    Failed(String),
}

impl Images {
    fn new() -> Images {
        let (tx, rx) = channel();
        Images { map: HashMap::new(), frame: 0, tx, rx, lasts: HashMap::new() }
    }

    /// The picture at `url`, asked for the first time it is wanted (only what is on screen asks: a long library loads
    /// as it scrolls in). Thumbnails come from the disk when they were seen before; they are decoded off the frame.
    pub fn get(&mut self, client: &Client, ctx: &egui::Context, url: &str) -> &Tex {
        self.get_kept(client, ctx, url, None)
    }

    /// The pictures that failed to come, forgotten: the next frame asks for them again (Recargar).
    pub fn forget_failed(&mut self) {
        self.map.retain(|_, (t, _)| !matches!(t, Tex::Failed(_)));
    }

    /// A page's view as it stands in for its documents: `url` (None: which one isn't known yet), kept on this PC with the rest
    /// of the page, else the last one seen of that view (`last`: the page and the view), from memory or the disk.
    pub fn standin(&mut self, client: &Client, ctx: &egui::Context, url: Option<&str>, last: &str) -> Standin {
        if let Some(url) = url {
            match self.get_kept(client, ctx, url, Some(last)).clone() {
                Tex::Ready(t) => {
                    self.lasts.insert(last.to_string(), url.to_string());
                    return Standin::Shown(t);
                }
                Tex::Failed(e) => return self.seen_last(ctx, last).map_or(Standin::Failed(e), Standin::Shown),
                Tex::Loading => {}
            }
        }
        self.seen_last(ctx, last).map_or(Standin::Waiting, Standin::Shown)
    }

    /// The last picture seen of a page's view: in memory by its URL, or read once from the disk.
    fn seen_last(&mut self, ctx: &egui::Context, last: &str) -> Option<egui::TextureHandle> {
        let frame = self.frame;
        if let Some((Tex::Ready(t), f)) = self.lasts.get(last).and_then(|u| self.map.get_mut(u)) {
            *f = frame;
            return Some(t.clone());
        }
        let key = format!("last:{last}");
        if let Some((t, f)) = self.map.get_mut(&key) {
            *f = frame;
            return if let Tex::Ready(t) = t { Some(t.clone()) } else { None };
        }
        self.map.insert(key.clone(), (Tex::Loading, frame));
        let (tx, ctx, max) = (self.tx.clone(), ctx.clone(), ctx.input(|i| i.max_texture_side));
        platform::spawn(async move {
            let r = crate::editor::off_frame(|| crate::piccache::get(&key)).ok_or_else(|| "todavía no".to_string()).and_then(|b| decode(&b, max));
            let _ = tx.send((key, r));
            ctx.request_repaint();
        });
        None
    }

    fn get_kept(&mut self, client: &Client, ctx: &egui::Context, url: &str, last: Option<&str>) -> &Tex {
        let frame = self.frame;
        if let Some(e) = self.map.get_mut(url) {
            e.1 = frame;
        } else {
            if self.map.len() >= KEEP {
                // (the half not drawn for longest goes; what is still on its way stays)
                let mut seen: Vec<u64> = self.map.values().filter(|(t, _)| !matches!(t, Tex::Loading)).map(|(_, f)| *f).collect();
                seen.sort_unstable();
                let cut = seen.get(seen.len() / 2).copied().unwrap_or(0);
                self.map.retain(|_, (t, f)| matches!(t, Tex::Loading) || *f > cut);
            }
            self.map.insert(url.to_string(), (Tex::Loading, frame));
            let (c, tx, ctx, url) = (client.clone(), self.tx.clone(), ctx.clone(), url.to_string());
            let thumb = is_thumb(&url);
            let max = ctx.input(|i| i.max_texture_side);
            let last = last.map(|l| format!("last:{l}"));
            platform::spawn(async move {
                let kept = crate::editor::off_frame(|| {
                    if thumb {
                        platform::cache_get(&url)
                    } else if last.is_some() {
                        crate::piccache::get(&url)
                    } else {
                        None
                    }
                });
                let was_kept = kept.is_some();
                let bytes = match kept {
                    Some(b) => Ok(b),
                    None => c.bytes(&url).await.map_err(|e| e.to_string()).inspect(|b| {
                        if thumb {
                            platform::cache_put(&url, b);
                        } else if last.is_some() {
                            crate::editor::off_frame(|| crate::piccache::put(&url, b));
                        }
                    }),
                };
                // (the last one seen of its view: a new stamp finds it while its own picture comes)
                if let (Some(l), Ok(b), false) = (&last, &bytes, was_kept) {
                    crate::editor::off_frame(|| crate::piccache::put(l, b));
                }
                let r = bytes.and_then(|b| decode(&b, max));
                let _ = tx.send((url, r));
                ctx.request_repaint();
            });
        }
        &self.map[url].0
    }

    /// Pictures asked for and not arrived yet.
    pub fn pending(&self) -> usize {
        self.map.values().filter(|(t, _)| matches!(t, Tex::Loading)).count()
    }

    fn receive(&mut self, ctx: &egui::Context) {
        self.frame += 1;
        while let Ok((url, r)) = self.rx.try_recv() {
            let t = match r {
                Ok(img) => Tex::Ready(ctx.load_texture(&url, img, egui::TextureOptions::LINEAR)),
                Err(e) => Tex::Failed(e),
            };
            let f = self.map.get(&url).map(|e| e.1).unwrap_or(self.frame);
            self.map.insert(url, (t, f));
        }
        // (past the most whole pages: the ones not drawn for longest leave the card)
        let mut big: Vec<(u64, String)> =
            self.map.iter().filter(|(_, (t, _))| matches!(t, Tex::Ready(t) if t.size()[0] >= BIG_W)).map(|(u, (_, f))| (*f, u.clone())).collect();
        if big.len() > KEEP_BIG {
            big.sort_unstable();
            for (_, u) in &big[..big.len() - KEEP_BIG] {
                self.map.remove(u);
            }
        }
    }
}

/// A server preview (`w` set and at most the largest one the server keeps): kept on disk.
fn is_thumb(url: &str) -> bool {
    url.split(['?', '&']).find_map(|kv| kv.strip_prefix("w=")).and_then(|w| w.parse::<u32>().ok()).is_some_and(|w| w > 0 && w <= 480)
}

/// A picture decoded, scaled down when a side is longer than the GPU takes (`max`).
fn decode(bytes: &[u8], max: usize) -> Result<egui::ColorImage, String> {
    let mut img = image::load_from_memory(bytes).map_err(|e| e.to_string())?;
    let long = img.width().max(img.height()) as usize;
    if max > 0 && long > max {
        let k = max as f32 / long as f32;
        img = img.resize(((img.width() as f32 * k) as u32).max(1), ((img.height() as f32 * k) as u32).max(1), image::imageops::FilterType::Triangle);
    }
    let img = img.to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    Ok(egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw()))
}

/// The fonts of the work's tags, loaded from the server's fonts folder into egui as a family each (named by the file),
/// so the guion draws each tag word in its tag's font.
pub struct TagFonts {
    /// Each font file: its bytes once in and the frame it came in (None: on its way; empty bytes: it failed).
    files: HashMap<String, Option<(Vec<u8>, u64)>>,
    frame: u64,
    pub(crate) dirty: bool,
    tx: Sender<(String, Option<Vec<u8>>)>,
    rx: Receiver<(String, Option<Vec<u8>>)>,
}

impl TagFonts {
    fn new() -> TagFonts {
        let (tx, rx) = channel();
        TagFonts { files: HashMap::new(), frame: 0, dirty: false, tx, rx }
    }

    /// A font file already at hand, as if it had just been downloaded.
    pub fn take(&mut self, file: &str, bytes: Vec<u8>) {
        let _ = self.tx.send((file.to_string(), Some(bytes)));
    }

    /// The family a font file is drawn with, once loaded (asked for the first time it is wanted).
    pub fn family(&mut self, client: &Client, ctx: &egui::Context, file: &str) -> Option<egui::FontFamily> {
        if file.is_empty() {
            return None;
        }
        match self.files.get(file) {
            // (set_fonts takes effect from the next frame: drawn with it from then on)
            Some(Some((b, at))) if *at < self.frame && !b.is_empty() => Some(egui::FontFamily::Name(file.into())),
            Some(_) => None,
            None => {
                self.files.insert(file.to_string(), None);
                let (c, tx, ctx, f) = (client.clone(), self.tx.clone(), ctx.clone(), file.to_string());
                platform::spawn(async move {
                    // (kept on this PC with the work's fonts; only what looks like a TrueType or OpenType font: egui gives up on anything else)
                    let name = crate::fonts::cache_name(&format!("fonts/{f}"));
                    let kept = platform::font_get(&name);
                    let got = match kept {
                        Some(b) => Some(b),
                        None => c.bytes(&c.font_url(&f)).await.ok().inspect(|b| platform::font_put(&name, b)),
                    };
                    let b = got.filter(|b| b.len() > 12 && (b.starts_with(b"\x00\x01\x00\x00") || b.starts_with(b"OTTO") || b.starts_with(b"true")));
                    let _ = tx.send((f, b));
                    ctx.request_repaint();
                });
                None
            }
        }
    }

    /// How many font files were read for the guion's tags.
    pub fn asked(&self) -> usize {
        self.files.len()
    }

    fn receive(&mut self, ctx: &egui::Context) {
        self.frame += 1;
        while let Ok((f, b)) = self.rx.try_recv() {
            // (a font that failed stays failed: its tag is drawn in the app's font)
            self.dirty |= b.is_some();
            self.files.insert(f, Some((b.unwrap_or_default(), self.frame)));
        }
        if self.dirty {
            self.dirty = false;
            let extra: Vec<(String, Vec<u8>)> =
                self.files.iter().filter_map(|(k, v)| v.as_ref().filter(|(b, _)| !b.is_empty()).map(|(b, _)| (k.clone(), b.clone()))).collect();
            ctx.set_fonts(crate::theme::font_defs(&extra));
            ctx.request_repaint();
        }
    }
}

pub struct CapikomaApp {
    /// The window's title as last told.
    title: String,
    pub state: State,
    pub client: Client,
    pub images: Images,
    /// The pictures under the agents' calls.
    pub agent_shots: ui::agent_shots::Shots,
    /// The chapters' and pages' answers on their way.
    lists: crate::api::OnItsWay,
    pub fonts: TagFonts,
    pub view: ui::page::View,
    /// The scale the page's pictures are drawn at now (points per page pixel), for the bar's zoom.
    pub picture_zoom: Option<f32>,
    /// Capishot's editor with the open page's documents (editor.rs).
    pub editor: crate::editor::Editor,
    /// Capikoma's own updates (Windows only).
    pub updates: Box<dyn Updates>,
    /// This PC's graphics card, for the AI that will run on it ("NVIDIA GeForce RTX 3060, DirectML disponible").
    pub gpu: Option<String>,
    /// The window asked to close: the app's own answer.
    pub quit: Quit,
    /// The page left (to another page, the chapter, the library) with retouches not saved: the place it was.
    /// The theme and the profile (look.rs), kept on this PC.
    pub look: crate::look::Look,
    /// Configuración, Fuentes: a work's tags.
    pub worktags: crate::worktags::WorkTags,
    /// Themes and profiles picked or saved with the system's dialog, arriving.
    pub filed_tx: Sender<crate::look::Filed>,
    filed_rx: Receiver<crate::look::Filed>,
    /// The raws picked for Nueva obra, in the order of the dialog's list.
    sources: Vec<platform::Source>,
    picks: Option<Receiver<Vec<platform::Source>>>,
    /// This PC's worker was given a token by the account signed in (asked once per account).
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    worker_for: Option<String>,
    /// This PC's worker's day counts when last looked at (tools.rs).
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    worker_seen: Option<(u64, u64, f64)>,
    /// The window's size and place, kept when it rests (window.rs).
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    window: crate::window::Keeper,
    /// The official server (its sign-in and paid AI), and Capikoma on this PC's address when the app runs there.
    official: String,
    pc_url: Option<String>,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
}

impl CapikomaApp {
    /// The app onto Capikoma on this PC at `url` (its tools just got ready, or it came back after a sign-in): what the
    /// person does now stays as it is when they're already in on the official server with works of their own there.
    fn go_pc(&mut self, url: String) -> Vec<Cmd> {
        if !self.state.on_pc && !self.state.pc_signin && self.state.to_pc.is_none() && (self.state.signed_in() || self.state.login.sent_at.is_some()) {
            return vec![];
        }
        self.client = Client::new(&url, None);
        self.pc_url = Some(url.clone());
        self.state.on_pc = true;
        self.state.leaving = false;
        self.state.pc_coming = false;
        self.state.pc_signin = false;
        self.state.pc_offer = false;
        self.state.me = None;
        #[cfg(not(target_arch = "wasm32"))]
        if platform::load_session(&self.official).is_some() {
            // (signed in from here: that account's works come down too)
            Self::move_to_pc(self.official.clone(), Some(url), |_| {});
        }
        vec![Cmd::Me]
    }

    /// In the background, with nothing shown: this PC's tools fetched (or brought up to date), then the person's works
    /// on the official server brought to the PC's library (only those new or changed there). `local`: the PC's server
    /// the app already runs on, else one started for the move alone.
    #[cfg(not(target_arch = "wasm32"))]
    fn move_to_pc(official_url: String, mut local: Option<String>, ready: impl Fn(Msg) + Send + 'static) {
        platform::spawn(async move {
            let Ok(rt) = crate::localserver::ensure(|_| {}).await else { return };
            // (the app already on Capikoma here, from an older runtime: onto the new one now, not at the next start)
            if local.is_some()
                && crate::localserver::running().is_some_and(|r| r != rt)
            {
                let (rt2, session) = (rt.clone(), platform::load_session(&official_url));
                if let Ok(Ok(u)) = tokio::task::spawn_blocking(move || crate::localserver::start(&rt2, session.as_deref())).await {
                    ready(Msg::PcReady(u.clone()));
                    local = Some(u);
                }
            }
            let Some(session) = platform::load_session(&official_url) else {
                // (no account: nothing to bring; Capikoma here opens as soon as its tools are ready)
                if local.is_none()
                    && let Ok(Ok(u)) = tokio::task::spawn_blocking(move || crate::localserver::start(&rt, None)).await
                {
                    crate::migrate::mark_pc();
                    ready(Msg::PcReady(u));
                }
                return;
            };
            let official = Client::new(&official_url, Some(session.clone()));
            // (still on the official server: the works come down when the person presses Descargar mis obras; the
            // tools are already here for it. On the PC: what changed there or is new comes down now)
            let Some(base) = local else { return };
            let (ok, bad) = crate::migrate::run(&official, &Client::new(&base, None)).await;
            log::info!("works to this PC: {ok} moved, {bad} failed");
        });
    }

    pub fn new(cc: &eframe::CreationContext<'_>) -> CapikomaApp {
        // (only the fonts the work's library gives, as the server's pictures: an installed copy of another version would lay out
        // otherwise, and Capishot's unregistering a file takes the installed copy too. Before the engine starts, or it has no
        // effect)
        if !capishot_host::fonts::use_system_fonts(false) {
            log::warn!("the text engine started before the system fonts were turned off");
        }
        crate::theme::install(&cc.egui_ctx);
        // (the type tool's IME hooks from the first frame on)
        capishot_host::view::CapishotView::install(&cc.egui_ctx);
        let server = platform::server();
        // (Capikoma on this PC: its server beside the app, once its tools are here and every work came down; the
        // kept places and preferences stay the official server's, the same as before the move: localserver.rs, migrate.rs)
        let mut local = None;
        let official = !platform::server_given() && server == platform::DEFAULT_SERVER;
        // (no account kept here: Capikoma on this PC, nothing asked)
        let no_account = platform::load_session(&server).is_none();
        #[cfg(not(target_arch = "wasm32"))]
        if official && (crate::migrate::use_local() || no_account)
            && let Some(rt) = crate::localserver::current()
        {
            match crate::localserver::start(&rt, platform::load_session(&server).as_deref()) {
                Ok(url) => {
                    if no_account {
                        crate::migrate::mark_pc();
                    }
                    local = Some(url)
                }
                Err(e) => log::warn!("local server: {e}"),
            }
        }
        let client = match &local {
            Some(url) => Client::new(url, None),
            None => Client::new(&server, platform::load_session(&server)),
        };

        let last = platform::load_kept("last", &server).and_then(|j| serde_json::from_str::<Here>(&j).ok());
        let prefs = platform::load_kept("prefs", &server).and_then(|j| serde_json::from_str(&j).ok());
        let (mut state, cmds) = State::boot(last, prefs);
        let update_channel = state.prefs.update_channel;
        // (the version this PC ran last: a newer one now is announced once)
        let seen = platform::load_kept("seen", "capikoma");
        state.updated_to = update::updated_to(seen.as_deref(), crate::version());
        state.first_run = seen.is_none();
        state.updated_from = state.updated_to.is_some().then(|| seen.unwrap_or_default().trim().to_string());
        platform::save_kept("seen", "capikoma", crate::version());
        let (tx, rx) = channel();
        let (filed_tx, filed_rx) = channel();
        let gpu = cc.wgpu_render_state.as_ref().and_then(gpu_of);
        // (usage goes to the official server, also when the app works on Capikoma on this PC)
        let tele = if local.is_some() { Client::new(&server, platform::load_session(&server)) } else { client.clone() };
        crate::telemetry::connect(&tele, cc.wgpu_render_state.as_ref());
        let mut app = CapikomaApp {
            title: crate::title().to_string(),
            state,
            client,
            images: Images::new(),
            agent_shots: Default::default(),
            lists: Default::default(),
            fonts: TagFonts::new(),
            view: ui::page::View::default(),
            picture_zoom: None,
            editor: crate::editor::Editor::new(cc.wgpu_render_state.clone()),
            updates: update::start(&cc.egui_ctx, update_channel),
            gpu,
            quit: Quit::default(),
            look: crate::look::Look::kept(),
            worktags: Default::default(),
            filed_tx,
            filed_rx,
            sources: vec![],
            picks: None,
            worker_for: None,
            worker_seen: None,
            window: crate::window::Keeper::default(),
            official: String::new(),
            pc_url: None,
            tx,
            rx,
        };
        app.state.on_pc = local.is_some();
        // (signed in, the works still on the official server: the notice with Descargar mis obras)
        app.state.pc_offer = official && local.is_none() && !no_account && cfg!(not(target_arch = "wasm32"));
        app.state.pc_coming = official && local.is_none() && no_account && cfg!(not(target_arch = "wasm32"));
        app.official = server.clone();
        app.pc_url = local.clone();
        #[cfg(not(target_arch = "wasm32"))]
        if official {
            let (tx, ctx) = (app.tx.clone(), cc.egui_ctx.clone());
            Self::move_to_pc(server.clone(), local.clone(), move |m| {
                let _ = tx.send(m);
                ctx.request_repaint();
            });
        }
        app.use_look(&cc.egui_ctx);
        crate::desk::init(cc);
        crate::models::start(&cc.egui_ctx);
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(m) = crate::worker::machine() {
            let ctx = cc.egui_ctx.clone();
            m.on_change(move || ctx.request_repaint_after(Duration::from_millis(200)));
        }
        app.run(&cc.egui_ctx, cmds);
        app
    }

    /// Signed in on a PC whose worker has no token of this account: one made with the session (PCs con GPU lists
    /// it as "Capikoma en <PC>"), once per account and run.
    #[cfg(target_arch = "wasm32")]
    fn connect_worker(&mut self) {}

    /// The tools' times measured since the last frame: the editor's, and what this PC's worker finished.
    fn tools_ran(&mut self) -> Vec<Cmd> {
        let mut cmds = vec![];
        for (key, ms, place) in std::mem::take(&mut self.editor.ran) {
            cmds.extend(self.state.tool_ran(key, ms, &place));
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(m) = crate::worker::machine() {
            let h = m.here();
            let now = (h.today.0, h.today.1, h.today_secs);
            let before = self.worker_seen.replace(now);
            if let Some((n, secs)) = before.and_then(|b| crate::tools::worker_upscaled(b, now)) {
                for _ in 0..n {
                    cmds.extend(self.state.tool_ran(crate::tools::UPSCALE, secs * 1000.0, h.runs_on));
                }
            }
        }
        cmds
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn connect_worker(&mut self) {
        let Some(m) = crate::worker::machine() else { return };
        let Some(account) = self.state.me.as_ref().and_then(|me| me.user.as_ref()).map(|u| u.username.clone()) else { return };
        if !self.state.signed_in() || self.worker_for.as_deref() == Some(account.as_str()) {
            return;
        }
        self.worker_for = Some(account.clone());
        if !m.needs_token(&account) {
            return;
        }
        let c = self.client.clone();
        let host = std::env::var("COMPUTERNAME").or_else(|_| std::env::var("HOSTNAME")).ok();
        platform::spawn(async move {
            match c.new_gpu_token(&crate::worker::token_name(host.as_deref())).await {
                Ok(t) => {
                    if let Err(e) = m.connect(&t, &account) {
                        log::warn!("worker: {e}");
                    }
                }
                Err(e) => capikoma_core::warn!("No pude crear el token de esta PC: {e}"),
            }
        });
    }

    /// Makes the calls the state asked for; their answers come back as messages.
    pub fn run(&mut self, ctx: &egui::Context, cmds: Vec<Cmd>) {
        let outer = ctx;
        for cmd in cmds {
            let (c, tx, ctx) = (self.client.clone(), self.tx.clone(), outer.clone());
            let send = move |m: Msg| {
                let _ = tx.send(m);
                ctx.request_repaint();
            };
            match cmd {
                Cmd::Me => platform::spawn(async move { send(Msg::Me(c.me().await)) }),
                #[cfg(not(target_arch = "wasm32"))]
                Cmd::DownloadWorks => {
                    if self.state.to_pc.as_ref().is_some_and(|t| t.error.is_empty()) {
                        continue;
                    }
                    self.state.to_pc = Some(crate::state::ToPc { work: "Preparando Capikoma en tu PC".into(), ..Default::default() });
                    let official_url = self.official.clone();
                    platform::spawn(async move {
                        let fail = |why: String| send(Msg::ToPc(crate::state::ToPcEv::Failed(why)));
                        let step = |done: usize, total: usize, work: String| send(Msg::ToPc(crate::state::ToPcEv::Step { done, total, work }));
                        let rt = match crate::localserver::ensure(|w| step(0, 0, w)).await {
                            Ok(rt) => rt,
                            Err(e) => return fail(e),
                        };
                        let Some(session) = platform::load_session(&official_url) else { return fail("Entra con tu cuenta otra vez".into()) };
                        let s2 = session.clone();
                        let base = match tokio::task::spawn_blocking(move || crate::localserver::start(&rt, Some(&s2))).await {
                            Ok(Ok(u)) => u,
                            Ok(Err(e)) => return fail(e),
                            Err(e) => return fail(e.to_string()),
                        };
                        let official = Client::new(&official_url, Some(session));
                        let say = |done: usize, total: usize, work: &str| {
                            step(done, total, if work.is_empty() { String::new() } else { format!("Bajando {work}") })
                        };
                        let (_, bad) = crate::migrate::run_saying(&official, &Client::new(&base, None), &say).await;
                        if crate::migrate::read().done {
                            send(Msg::ToPc(crate::state::ToPcEv::Done(base)));
                        } else {
                            fail(if bad > 0 {
                                if bad == 1 {
                                    "No se pudo bajar 1 obra. Las demás ya están en tu PC.".to_string()
                                } else {
                                    format!("No se pudieron bajar {bad} obras. Las demás ya están en tu PC.")
                                }
                            } else {
                                "No se pudieron leer tus obras de Capikoma. Revisa tu internet.".into()
                            });
                        }
                    });
                }
                Cmd::SignInForPc => {
                    self.client = Client::new(&self.official, None);
                    self.state.pc_signin = true;
                    self.state.me = None;
                    self.state.screen = Screen::Login;
                }
                Cmd::BackToPc => {
                    if let Some(u) = self.pc_url.clone() {
                        let more = self.go_pc(u);
                        self.run(outer, more);
                    }
                }
                Cmd::SendCode(who) => {
                    let capibara = self.state.login.capibara;
                    platform::spawn(async move { send(Msg::CodeSent(c.login_code(&who, capibara).await)) })
                }
                Cmd::SaveName(name) => platform::spawn(async move { send(Msg::NameSaved(c.set_name(&name).await)) }),
                Cmd::Verify { email, code } => {
                    let capibara = self.state.login.capibara;
                    platform::spawn(async move { send(Msg::Verified(c.login_verify(&email, &code, capibara).await)) })
                }
                // (Capikoma on this PC: the account leaves this PC, the works stay; Capikoma here again without it)
                #[cfg(not(target_arch = "wasm32"))]
                Cmd::SignOut if self.state.on_pc => {
                    platform::save_session(&self.official, None);
                    if let Some(rt) = crate::localserver::current() {
                        platform::spawn(async move {
                            if let Ok(Ok(u)) = tokio::task::spawn_blocking(move || crate::localserver::start(&rt, None)).await {
                                send(Msg::PcReady(u));
                            }
                        });
                    }
                }
                Cmd::SignOut => {
                    let tab = self.state.tab.clone();
                    platform::spawn(async move {
                        let _ = c.presence_leave(&tab).await;
                        let _ = c.logout().await;
                        send(Msg::SignedOut)
                    });
                }
                Cmd::KeepSession => platform::save_session(self.client.base(), self.client.session().as_deref()),
                Cmd::Works => platform::spawn(async move { send(Msg::Works(c.works().await)) }),
                #[cfg(not(target_arch = "wasm32"))]
                Cmd::KomaIn(path) => platform::spawn(async move {
                    let path = match path {
                        Some(p) => Some(std::path::PathBuf::from(p)),
                        None => rfd::AsyncFileDialog::new().set_title("Importar .koma").add_filter("Proyecto de Capikoma", &["koma"]).pick_file().await.map(|f| f.path().to_path_buf()),
                    };
                    match path {
                        Some(p) => send(Msg::KomaIn(Some(c.import_koma(&p, None).await))),
                        None => send(Msg::KomaIn(None)),
                    }
                }),
                #[cfg(target_arch = "wasm32")]
                Cmd::KomaIn(_) | Cmd::KomaOut(_) => {}
                #[cfg(not(target_arch = "wasm32"))]
                Cmd::KomaOut(work) => platform::spawn(async move {
                    let name = format!("{}.koma", crate::export::safe_name(&work));
                    let Some(f) = rfd::AsyncFileDialog::new().set_title("Exportar la obra").set_file_name(&name).add_filter("Proyecto de Capikoma", &["koma"]).save_file().await
                    else {
                        send(Msg::KomaOut(None));
                        return;
                    };
                    let path = f.path().to_path_buf();
                    let part = crate::export::tmp_of(&path);
                    let got = async {
                        use futures_util::StreamExt;
                        let res = c.export_koma(&work, "", &[]).await.map_err(|e| crate::wording::server_error_es(e.status, &e.error))?;
                        let mut out = tokio::fs::File::create(&part).await.map_err(|e| crate::export::disk_why(&e))?;
                        let mut s = res.bytes_stream();
                        while let Some(ch) = s.next().await {
                            let ch = ch.map_err(|_| "Sin conexión con el servidor.".to_string())?;
                            tokio::io::AsyncWriteExt::write_all(&mut out, &ch).await.map_err(|e| crate::export::disk_why(&e))?;
                        }
                        drop(out);
                        tokio::fs::rename(&part, &path).await.map_err(|e| crate::export::disk_why(&e))?;
                        Ok::<_, String>(path.display().to_string())
                    }
                    .await;
                    if got.is_err() {
                        let _ = tokio::fs::remove_file(&part).await;
                    }
                    send(Msg::KomaOut(Some(got)));
                }),
                Cmd::Project(p) => platform::spawn(async move { send(Msg::Project(p.clone(), Box::new(c.project(&p).await))) }),
                Cmd::Chapter(p, ch) => {
                    let (lists, what) = (self.lists.clone(), format!("chapter {p}/{ch}"));
                    if lists.ask(&what) {
                        platform::spawn(async move {
                            loop {
                                let r = c.chapter(&p, &ch).await;
                                if !lists.answered(&what) {
                                    send(Msg::Chapter(p, ch, r));
                                    break;
                                }
                            }
                        });
                    }
                }
                Cmd::Events => platform::spawn(async move {
                    let tx2 = send.clone();
                    let r = c.events(move |e| tx2(Msg::Event(e))).await;
                    send(Msg::EventsDown(r.err().map(|e| e.to_string()).unwrap_or_default()))
                }),
                Cmd::Ping => platform::spawn(async move { send(Msg::Ping(c.ping().await)) }),
                Cmd::Activity => platform::spawn(async move { send(Msg::Activity(c.activity().await)) }),
                Cmd::Cfg(call) => platform::spawn(async move { send(Msg::Cfg(call.what.clone(), c.call(&call).await)) }),
                Cmd::PickPromptImage(call) => platform::spawn(async move {
                    let file = rfd::AsyncFileDialog::new().set_title("Una página para probar el prompt").add_filter("Imagen", &["png", "jpg", "jpeg", "webp", "PNG", "JPG", "JPEG", "WEBP"]).pick_file().await;
                    let Some(f) = file else {
                        send(Msg::Cfg(crate::config::What::TestPrompt, Ok(serde_json::json!({"cancelled": true}))));
                        return;
                    };
                    let bytes = f.read().await;
                    let mut call = *call;
                    if let Some(b) = call.body.as_mut() {
                        use base64::Engine;
                        b["image"] = serde_json::json!(base64::engine::general_purpose::STANDARD.encode(&bytes));
                    }
                    send(Msg::Cfg(call.what.clone(), c.call(&call).await));
                }),
                Cmd::PickFonts { folder } => platform::spawn(async move {
                    let files = rfd::AsyncFileDialog::new()
                        .set_title("Subir fuentes")
                        .add_filter("Fuentes", &["ttf", "otf", "TTF", "OTF"])
                        .pick_files()
                        .await
                        .unwrap_or_default();
                    for f in files {
                        let name = f.file_name();
                        let call = crate::config::upload_font(&folder, &name, f.read().await);
                        send(Msg::Cfg(call.what.clone(), c.call(&call).await));
                    }
                }),
                // (a beat refused or lost is told again on the next one)
                Cmd::Presence(p) => platform::spawn(async move {
                    if let Err(e) = c.presence(&p).await {
                        log::debug!("presence: {e}");
                    }
                }),
                Cmd::KeepLast => {
                    if let Some(j) = self.state.last.as_ref().and_then(|h| serde_json::to_string(h).ok()) {
                        platform::save_kept("last", self.client.base(), &j);
                    }
                }
                Cmd::ExportRead { work, chapter } => platform::spawn(async move {
                    let r = match futures_util::join!(c.project(&work), c.chapter(&work, &chapter)) {
                        (Ok(project), Ok(chapter)) => Ok(crate::export::Info { project, chapter }),
                        (Err(e), _) | (_, Err(e)) => Err(e),
                    };
                    send(Msg::ExportRead(r))
                }),
                Cmd::ExportPick(from) => platform::spawn(async move { send(Msg::ExportPicked(platform::pick_dir("Dónde exportar", &from).await)) }),
                Cmd::ReplicaRead { p, ch, pg, to, langs } => platform::spawn(async move {
                    let mut read = vec![];
                    for l in langs {
                        if let Ok(v) = c.script(&p, &ch, &pg, &l).await {
                            read.push((l, v));
                        }
                    }
                    send(Msg::ReplicaRead { key: format!("{p}/{ch}/{pg}"), to, read })
                }),
                Cmd::TranslatePrice(sheet) => {
                    platform::spawn(async move { send(Msg::TranslatePrice(sheet.key(), c.translate_price(&sheet.price_query()).await)) })
                }
                Cmd::TranslateStart(sheet, retry) => platform::spawn(async move {
                    let r = c.translate_start(&sheet.work, &sheet.chapter, &sheet.body()).await;
                    send(Msg::TranslateStarted(sheet, retry, r))
                }),
                Cmd::Scans => platform::spawn(async move { send(Msg::Scans(c.scans().await)) }),
                Cmd::NewGroup(name) => platform::spawn(async move { send(Msg::GroupMade(c.new_group(&name).await)) }),
                Cmd::Group(id) => platform::spawn(async move { send(Msg::Group(id, c.group(id).await)) }),
                Cmd::Publish { call, query, body } => platform::spawn(async move {
                    let r = c.publish(&call, &query, &body).await;
                    send(Msg::Publish(call, r))
                }),
                Cmd::GroupInvite { id, correo } if correo.is_empty() => platform::spawn(async move { send(Msg::Group(id, c.group_invite(id, "").await)) }),
                Cmd::GroupInvite { id, correo } => platform::spawn(async move {
                    let r = c.group_invite(id, &correo).await;
                    send(Msg::GroupInvited(id, correo, r))
                }),
                Cmd::GroupRevoke { id, invite } => platform::spawn(async move { send(Msg::Group(id, c.group_revoke(id, invite).await)) }),
                Cmd::GroupMember { id, user, usar, gastar, invitar } => platform::spawn(async move { send(Msg::Group(id, c.group_member(id, user, usar, gastar, invitar).await)) }),
                Cmd::GroupRemove { id, user } => platform::spawn(async move { send(Msg::Group(id, c.group_remove(id, user).await)) }),
                Cmd::GroupLeave { id, me } => platform::spawn(async move { send(Msg::GroupLeft(c.group_leave(id, me).await)) }),
                Cmd::JoinGroup(link) => platform::spawn(async move { send(Msg::GroupJoined(c.join_group(&link).await)) }),
                Cmd::SetScan(id) => platform::spawn(async move { send(Msg::ScanSet(c.set_scan(id).await)) }),
                Cmd::Billing(scan) => platform::spawn(async move { send(Msg::Billing(scan, c.billing(scan).await)) }),
                Cmd::TranslateWatch { work, chapter, run, after } => platform::spawn(async move {
                    if after > 0 {
                        wait_ms(after).await;
                    }
                    send(Msg::TranslateRun(run, c.translate_get(&work, &chapter, run, 1).await))
                }),
                Cmd::GlossaryRead(sheet) => {
                    platform::spawn(async move { send(Msg::GlossaryStarted(c.translate_start(&sheet.work, &sheet.chapter, &sheet.read_body()).await)) })
                }
                Cmd::GlossaryWatch { work, chapter, run, after } => platform::spawn(async move {
                    if after > 0 {
                        wait_ms(after).await;
                    }
                    send(Msg::GlossaryRun(run, c.translate_get(&work, &chapter, run, 1).await))
                }),
                Cmd::TranslateStop { work, chapter, run } => platform::spawn(async move {
                    // (its end comes with the run's next answer)
                    let _ = c.translate_stop(&work, &chapter, run).await;
                }),
                Cmd::ReplicaPages { work, chapter, pages } => {
                    platform::spawn(async move { send(Msg::ReplicaPages(crate::replica::read_pages(c, work, chapter, pages).await)) })
                }
                Cmd::ReplicaAgain(id) => {
                    let more = self.state.replica_again(id);
                    self.run(outer, more);
                }
                Cmd::ReplicaStop(id) => {
                    let more = self.state.replica_stop(id);
                    self.run(outer, more);
                }
                Cmd::ReplicaGo(id) => {
                    #[cfg(not(target_arch = "wasm32"))]
                    if let Some(j) = self.state.replicas.get(&id) {
                        let (work, ch, pages, run, tags, faces, cancel) =
                            (j.work.clone(), j.chapter.clone(), j.pages.clone(), j.run.clone(), j.tags.clone(), j.faces.clone(), j.cancel.clone());
                        platform::spawn(async move {
                            crate::replica::go(c, work, ch, pages, run, tags, faces, cancel, id, move |step| send(Msg::ReplicaStep(id, step))).await
                        });
                    }
                    #[cfg(target_arch = "wasm32")]
                    let _ = id;
                }
                Cmd::ExportAgain(id) => {
                    let more = self.state.export_again(id);
                    self.run(outer, more);
                }
                Cmd::ExportStop(id) => {
                    let more = self.state.export_stop(id);
                    self.run(outer, more);
                }
                Cmd::ExportGo(id) => {
                    #[cfg(not(target_arch = "wasm32"))]
                    if let Some(e) = self.state.exports.list.get(&id) {
                        let r = crate::export::Run {
                            work: e.work.clone(),
                            chapter: e.chapter.clone(),
                            items: e.items.clone(),
                            from: e.done,
                            format: e.format,
                            dest: e.dest,
                            single: e.single,
                            optimize: e.optimize,
                            tmp: e.tmp(),
                            path: e.path.clone(),
                            cancel: e.cancel.clone(),
                            entries: e.entries.clone(),
                        };
                        platform::spawn(async move { crate::export::go(c, r, move |step| send(Msg::ExportStep(id, step))).await });
                    }
                    #[cfg(target_arch = "wasm32")]
                    let _ = (id, send);
                }
                Cmd::KeepPrefs => self.keep_prefs(),
                Cmd::Rename { work, chapter, to } => platform::spawn(async move {
                    let r = match &chapter {
                        Some(ch) => c.rename_chapter(&work, ch, &to).await,
                        None => c.rename_work(&work, &to).await,
                    };
                    send(Msg::Done(Act::Renamed { work, chapter, to }, r))
                }),
                Cmd::Delete { work, chapter, folder } => platform::spawn(async move {
                    let r = match &chapter {
                        Some(f) if folder => c.delete_folder(&work, f).await,
                        Some(ch) => c.delete_chapter(&work, ch).await,
                        None => c.delete_work(&work).await,
                    };
                    send(Msg::Done(Act::Deleted { work, chapter, folder }, r))
                }),
                Cmd::CreateWork(w) => platform::spawn(async move { send(Msg::Created(c.create_work(&w).await)) }),
                Cmd::NewFolder { work, path } => platform::spawn(async move {
                    let r = c.new_folder(&work, &path).await;
                    send(Msg::Done(Act::Folder { work, path }, r))
                }),
                Cmd::Move { work, from, to, folder } => platform::spawn(async move {
                    let r = if folder { c.move_folder(&work, &from, &to).await } else { c.rename_chapter(&work, &from, &to).await };
                    send(Msg::Done(Act::Moved { work, from, to, folder }, r))
                }),
                Cmd::Archive { work, archived } => platform::spawn(async move {
                    let r = c.archive_work(&work, archived).await;
                    send(Msg::Done(Act::Archived { work, archived }, r))
                }),
                Cmd::Archived => platform::spawn(async move { send(Msg::Archived(c.archived().await)) }),
                Cmd::Pick { folder } => {
                    let (tx, ctx) = (self.tx.clone(), outer.clone());
                    let (ptx, prx) = channel();
                    self.picks = Some(prx);
                    platform::spawn(async move {
                        let (got, mut ignored) = platform::pick(folder).await;
                        let got = crate::library::fit_to_upload(got, &mut ignored);
                        let (items, sources): (Vec<_>, Vec<_>) = got.into_iter().unzip();
                        let _ = ptx.send(sources);
                        let _ = tx.send(Msg::Picked(items, ignored));
                        ctx.request_repaint();
                    });
                }
                Cmd::Dropped(files) => {
                    let (tx, ctx) = (self.tx.clone(), outer.clone());
                    let (ptx, prx) = channel();
                    self.picks = Some(prx);
                    platform::spawn(async move {
                        let (got, mut ignored) = platform::dropped(files).await;
                        let got = crate::library::fit_to_upload(got, &mut ignored);
                        let (items, sources): (Vec<_>, Vec<_>) = got.into_iter().unzip();
                        let _ = ptx.send(sources);
                        let _ = tx.send(Msg::Picked(items, ignored));
                        ctx.request_repaint();
                    });
                }
                Cmd::Org(call) => {
                    // (the GPU worker takes no new task while pages go up)
                    let hold = matches!(call, crate::organize::Call::AddPages { .. }).then(crate::worker::hold);
                    platform::spawn(async move {
                        crate::organize::run(c, call, send).await;
                        drop(hold);
                    });
                }
                Cmd::Upload { work, chapters } => {
                    let sources = self.sources.clone();
                    // (the GPU worker takes no new task while pages go up)
                    let hold = crate::worker::hold();
                    platform::spawn(async move {
                        upload(c, work, chapters, sources, send).await;
                        drop(hold);
                    });
                }
                Cmd::PageAhead { key, p, ch, pg } => platform::spawn(async move { send(Msg::PageAhead(key, c.page(&p, &ch, &pg, true).await)) }),
                Cmd::PageData { p, ch, pg, quiet } => {
                    let (lists, key) = (self.lists.clone(), format!("{p}/{ch}/{pg}"));
                    if lists.ask(&key) {
                        platform::spawn(async move {
                            loop {
                                let r = c.page(&p, &ch, &pg, quiet).await;
                                if !lists.answered(&key) {
                                    send(Msg::PageData(key, r));
                                    break;
                                }
                            }
                        });
                    }
                }
                Cmd::Script { p, ch, pg, lang } => platform::spawn(async move {
                    let r = c.script(&p, &ch, &pg, &lang).await;
                    send(Msg::Script { key: format!("{p}/{ch}/{pg}"), lang, saved: false, r })
                }),
                Cmd::UndoScript { p, ch, pg, lang, version } => platform::spawn(async move {
                    let r = c.put_script(&p, &ch, &pg, &lang, &serde_json::json!({"undo": version})).await;
                    send(Msg::ScriptUndone { key: format!("{p}/{ch}/{pg}"), lang, r })
                }),
                Cmd::PutScript { p, ch, pg, lang, text, pins, base, placed, link, keep_look } => platform::spawn(async move {
                    let at = Instant::now();
                    let body = serde_json::json!({"text": text, "pins": pins, "base_version": base, "placed": placed, "link": link, "keep_look": keep_look});
                    let r = c.put_script(&p, &ch, &pg, &lang, &body).await;
                    crate::telemetry::saved("guion", at, r.as_ref().err().map(|e| e.error.as_str()));
                    if let Err(e) = &r
                        && crate::unsent::Answer::of(Some(e.status)) == crate::unsent::Answer::Later
                    {
                        send(Msg::ScriptKept {
                            key: format!("{p}/{ch}/{pg}"),
                            op: serde_json::json!({"layer": format!("script/{lang}"), "kind": "script", "data": body}),
                        });
                    }
                    send(Msg::Script { key: format!("{p}/{ch}/{pg}"), lang, saved: true, r })
                }),
                Cmd::Tags(p) => platform::spawn(async move { send(Msg::Tags(p.clone(), c.tags(&p).await)) }),
                Cmd::PageJobs(p, ch) => platform::spawn(async move { send(Msg::PageJobs(c.chapter_jobs(&p, &ch).await)) }),
                Cmd::Agents(key) => platform::spawn(async move { send(Msg::Agents(key.clone(), c.agents(&key).await)) }),
                Cmd::ReviewPage { p, ch, pg } => {
                    platform::spawn(async move { send(Msg::Reviewed(format!("{p}/{ch}/{pg}"), c.review_page(&p, &ch, &pg).await)) })
                }
                Cmd::PaidAi => platform::spawn(async move { send(Msg::PaidAi(c.paid_ai().await)) }),
                Cmd::NoteEdit { p, id, status, reply } => {
                    platform::spawn(async move { send(Msg::Acted(String::new(), c.edit_note(&p, &id, status, reply.as_deref()).await)) })
                }
                Cmd::Review { p, ch, pg, rev, approved } => {
                    platform::spawn(async move { send(Msg::Acted(String::new(), c.review(&p, &ch, &pg, &rev, approved).await)) })
                }
                Cmd::JobAction { id, what } => platform::spawn(async move {
                    let said = if what == "retry" { "Otra vez en cola" } else { "Trabajo cancelado" };
                    send(Msg::Acted(said.into(), c.job_action(id, &what).await))
                }),
                Cmd::Flow(f) => platform::spawn(async move { send(flow_cmd(&c, f).await) }),
                Cmd::JobLists => platform::spawn(async move { send(Msg::JobLists(c.job_lists().await)) }),
                Cmd::JobLog(id) => platform::spawn(async move { send(Msg::JobLog(id, c.job(id).await)) }),
                Cmd::StopJobs(ids) => platform::spawn(async move {
                    let mut last = Ok(());
                    for id in ids {
                        if let Err(e) = c.job_action(id, "cancel").await {
                            last = Err(e);
                        }
                    }
                    send(Msg::Acted("Trabajos detenidos".into(), last))
                }),
                Cmd::PickPhoto => platform::spawn(async move {
                    let _ = &c;
                    let Some(picked) = platform::pick_one("Foto de la cuenta", "Imágenes", &["png", "jpg", "jpeg", "webp", "PNG", "JPG", "JPEG", "WEBP"]).await
                    else {
                        return;
                    };
                    send(Msg::PhotoPicked(picked.map_err(|_| crate::photo::UNREADABLE.to_string()).and_then(|(_, b)| {
                        let prev = crate::photo::preview(&b).map_err(str::to_string)?;
                        Ok((b, prev))
                    })))
                }),
                Cmd::PageClear { p, ch, pg, what, lang } => platform::spawn(async move {
                    let said = match what.as_str() {
                        "text" => format!("{pg}: quitando el texto"),
                        "clean" => format!("{pg}: quitando la limpieza"),
                        _ => format!("{pg}: volviendo al tamaño de la raw"),
                    };
                    send(Msg::Acted(said, c.page_clear(&p, &ch, &pg, &what, &lang).await))
                }),
                Cmd::PageRaw { p, ch, pg, file } => platform::spawn(async move {
                    let picked = match file {
                        Some(f) => match platform::dropped(vec![f]).await.0.into_iter().next() {
                            Some((_, src)) => Some(platform::read(&src).await.map(|b| (String::new(), b))),
                            None => Some(Err(String::new())),
                        },
                        None => platform::pick_one(&format!("Raw de {pg}"), "Imágenes", &["png", "jpg", "jpeg", "webp", "PNG", "JPG", "JPEG", "WEBP"]).await,
                    };
                    let Some(picked) = picked else {
                        return;
                    };
                    let r = match picked {
                        Ok((_, b)) => c.page_raw(&p, &ch, &pg, b).await,
                        Err(_) => Err(crate::api::ApiError { status: 0, error: "No se pudo leer la imagen elegida.".into(), left: 0 }),
                    };
                    send(Msg::Acted(format!("{pg}: raw nueva"), r))
                }),
                Cmd::Edit { p, ch, pg, ops } => platform::spawn(async move { send(Msg::Acted(String::new(), c.edit(&p, &ch, &pg, &ops).await)) }),
                Cmd::RunSteps { p, ch, pg, steps } => platform::spawn(async move { send(Msg::Acted(String::new(), c.run_steps(&p, &ch, &pg, &steps).await)) }),
                Cmd::ToolJobs { p } => platform::spawn(async move {
                    let r = c.work_jobs(&p).await;
                    send(Msg::ToolJobs(p, r))
                }),
                Cmd::CapibotRead { work, chapter, pages, modo, parte } => platform::spawn(async move {
                    let r = c.capibot(&work, &chapter, &pages, &modo, &parte).await;
                    send(Msg::Capibot(work, r))
                }),
                Cmd::CapibotChat { work, run } => platform::spawn(async move {
                    let r = c.capibot_chat(&work, run).await;
                    send(Msg::CapibotChat(work, r))
                }),
                Cmd::CapibotMemory { work } => platform::spawn(async move {
                    let r = c.capibot_memory(&work).await;
                    send(Msg::CapibotMemory(work, r))
                }),
                Cmd::CapibotMemorySave { work, id, text } => platform::spawn(async move {
                    let r = c.capibot_memory_save(&work, id, &text).await;
                    send(Msg::CapibotMemorySaved(work, r))
                }),
                Cmd::CapibotMemoryDelete { work, id } => platform::spawn(async move {
                    let r = c.capibot_memory_delete(&work, id).await;
                    send(Msg::CapibotMemorySaved(work, r))
                }),
                Cmd::CapibotSay { run, text } => platform::spawn(async move { send(Msg::CapibotSaid(c.capibot_say(run, &text).await)) }),
                Cmd::CapibotStart(body) => platform::spawn(async move { send(Msg::CapibotStarted(c.capibot_start(&body).await)) }),
                Cmd::CapibotStop(run) => platform::spawn(async move { send(Msg::CapibotStopped(c.capibot_stop(run).await)) }),
                Cmd::AgentAnswer { id, choice } => {
                    platform::spawn(async move { send(Msg::Acted("Respuesta enviada".into(), c.agent_answer(id, choice).await.map(|_| ()))) })
                }
                Cmd::TokensRead => platform::spawn(async move { send(Msg::Tokens(c.agent_tokens().await.map_err(|e| e.to_string()))) }),
                Cmd::TokenSave { id, body } => platform::spawn(async move { send(Msg::TokenSaved(c.agent_token_save(id.as_deref(), &body).await)) }),
                Cmd::TokenRevoke { id } => platform::spawn(async move {
                    let r = c.agent_token_revoke(&id).await;
                    send(Msg::TokenRevoked(id, r))
                }),
                Cmd::AgentRename { id, name } => platform::spawn(async move { send(Msg::Acted(String::new(), c.agent_rename(&id, &name).await)) }),
                Cmd::AgentControl { token, action } => platform::spawn(async move {
                    let said = match action.as_str() {
                        "pause" => "Agente en pausa",
                        "cancel" => "Agente detenido",
                        _ => "El agente sigue",
                    };
                    send(Msg::Acted(said.into(), c.agent_control(&token, &action).await))
                }),
            }
        }
    }

    /// Raws picked for Nueva obra or Añadir capítulo (the picker's answer; tests hand files over here), with the
    /// files that don't go up.
    pub fn picked(&mut self, got: Vec<(crate::library::Picked, platform::Source)>, mut ignored: Vec<String>) -> Vec<Cmd> {
        let got = crate::library::fit_to_upload(got, &mut ignored);
        let (items, sources): (Vec<_>, Vec<_>) = got.into_iter().unzip();
        self.sources = sources;
        self.state.update(Msg::Picked(items, ignored))
    }

    /// A tag's font is in (or failed for good): the guion draws it as it will stay.
    pub fn fonts_ready(&self, file: &str) -> bool {
        self.fonts.files.get(file).is_some_and(|f| f.as_ref().is_some_and(|(_, at)| *at < self.fonts.frame))
    }

    /// A picture of a page, at `w` pixels wide (0: as big as it is).
    /// A picture of the page by what it shows: `v` its pixels' signature or its stamp.
    pub fn picture_url(&self, p: &str, ch: &str, pg: &str, layer: &str, w: u32, v: &str) -> String {
        let (path, q) = api::img_path_of(p, ch, pg, layer, w, v);
        self.client.url(&path, &q)
    }

    pub fn page_url(&self, p: &str, ch: &str, pg: &api::PageStatus, layer: &str, w: u32) -> String {
        let (path, q) = api::img_path(p, ch, &pg.page, layer, w, pg.stamp);
        self.client.url(&path, &q)
    }
}

/// What the chapter's flow asks of the server (ui/flow.rs).
#[derive(Debug, Clone, PartialEq)]
pub enum FlowCmd {
    Upscale {
        p: String,
        ch: String,
        pages: Vec<String>,
        scale: u64,
        only: Option<String>,
        clean: bool,
        up: Value,
    },
    /// What this page's raw really measures.
    RealSize {
        key: String,
        p: String,
        ch: String,
        pg: String,
    },
    /// Guardar como predeterminado de la obra.
    SaveUpscale {
        p: String,
        body: Value,
    },
    UploadBase {
        p: String,
        ch: String,
        pg: String,
    },
    RawChapter {
        p: String,
        ch: String,
    },
    AddNote {
        p: String,
        ch: String,
        pg: String,
        layer: String,
        step: String,
        rect: [f64; 4],
        text: String,
    },
    NoteText {
        p: String,
        id: String,
        text: String,
    },
    DelNote {
        p: String,
        id: String,
    },
    Restore {
        p: String,
        ch: String,
        pg: String,
        id: String,
    },
}

async fn flow_cmd(c: &crate::api::Client, f: FlowCmd) -> Msg {
    match f {
        FlowCmd::RealSize { key, p, ch, pg } => {
            let found = c.real_size(&p, &ch, &pg).await.ok().and_then(|v| {
                let f = &v["found"];
                let size = [f["size"][0].as_u64()? as u32, f["size"][1].as_u64()? as u32];
                Some((size, f["factor"].as_f64()?))
            });
            Msg::RealSize(key, found)
        }
        FlowCmd::SaveUpscale { p, body } => Msg::Acted("Guardado para toda la obra".into(), c.save_upscale(&p, &body).await),
        FlowCmd::Upscale { p, ch, pages, scale, only, clean, up } => {
            let said = if only.is_some() { "Escalando en esta PC" } else { "En cola para una PC del estudio" };
            match c.upscale_page(&p, &ch, &pages, scale, only.as_deref(), clean, &up).await {
                Ok(v) if pages.len() > 1 => {
                    let (n, left) = (v["gpu_upscales"].as_array().map_or(0, Vec::len), v["skipped"].as_u64().unwrap_or(0) as usize);
                    let up = crate::library::plural(n, "página en cola", "páginas en cola");
                    Msg::Acted(if left > 0 { format!("{up}; {} sin poder escalar", crate::library::plural(left, "página", "páginas")) } else { up }, Ok(()))
                }
                r => Msg::Acted(said.into(), r.map(|_| ())),
            }
        }
        FlowCmd::RawChapter { p, ch } => match c.raw_as_is_chapter(&p, &ch).await {
            Ok(0) => Msg::Acted("Todas las páginas del capítulo ya están así".into(), Ok(())),
            Ok(n) => Msg::Acted(format!("{} en Trabajos", crate::library::plural(n, "página", "páginas")), Ok(())),
            Err(e) => Msg::Acted(String::new(), Err(e)),
        },
        FlowCmd::UploadBase { p, ch, pg } => {
            let Some(picked) = platform::pick_one("La imagen escalada", "Imágenes", &["png", "jpg", "jpeg", "webp"]).await else {
                return Msg::Acted(String::new(), Ok(()));
            };
            let png = picked
                .map_err(|e| crate::api::ApiError { status: 400, error: e, left: 0 })
                .and_then(|(_, b)| to_png(&b).map_err(|e| crate::api::ApiError { status: 400, error: e, left: 0 }));
            match png {
                Ok(png) => Msg::Acted("Poniendo tu imagen como base".into(), c.upload_base(&p, &ch, &pg, png).await),
                Err(e) => Msg::Acted(String::new(), Err(e)),
            }
        }
        FlowCmd::AddNote { p, ch, pg, layer, step, rect, text } => Msg::Acted(String::new(), c.add_note(&p, &ch, &pg, &layer, &step, rect, &text).await),
        FlowCmd::NoteText { p, id, text } => Msg::Acted(String::new(), c.note_text(&p, &id, &text).await),
        FlowCmd::DelNote { p, id } => Msg::Acted(String::new(), c.delete_note(&p, &id).await),
        FlowCmd::Restore { p, ch, pg, id } => Msg::Acted("Restaurando la página".into(), c.restore_version(&p, &ch, &pg, &id).await),
    }
}

/// An image as the PNG the server keeps for a base.
fn to_png(bytes: &[u8]) -> Result<Vec<u8>, String> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Ok(bytes.to_vec());
    }
    let img = image::load_from_memory(bytes).map_err(|e| format!("no se pudo leer la imagen: {e}"))?;
    let mut out = std::io::Cursor::new(vec![]);
    img.write_to(&mut out, image::ImageFormat::Png).map_err(|e| e.to_string())?;
    Ok(out.into_inner())
}

/// Closing the window (its X, Alt+F4, the tray's Salir: each a close request of the root viewport), decided by the
/// app: at once, nothing is ever lost (what isn't on the server waits on this PC).
#[derive(Default, Debug)]
pub struct Quit {
    /// Leaving: the next close request goes through.
    pub going: bool,
}

impl CapikomaApp {
    /// The window's close request answered (Capishot's view never holds it back: File › Exit in Capishot completo
    /// comes here too, as a close of the window).
    fn closing(&mut self, ctx: &egui::Context) {
        let asked = ctx.input(|i| i.viewport().close_requested());
        // (leaving: eframe already saw the request, and nobody holds it back)
        if asked && !self.quit.going && crate::desk::to_tray() {
            // (Al cerrar la ventana: into the background, the worker goes on, the retouches on their way too)
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            crate::desk::background();
        } else if asked && !self.quit.going {
            // (eframe closes after this frame: the retouches so far on disk first, they go at the next start)
            let client = self.client.clone();
            self.editor.keep_for_later(&client, ctx);
            self.quit = Quit { going: true };
        }
    }
}

impl CapikomaApp {
    /// What Capishot asked of the window (Capikoma's): closing goes the app's way, the rest is done.
    pub fn window(&mut self, ctx: &egui::Context, asked: Vec<capishot_host::view::WindowRequest>) {
        use capishot_host::view::WindowRequest as W;
        for w in asked {
            let cmd = match w {
                W::Close => egui::ViewportCommand::Close,
                W::Title(t) => egui::ViewportCommand::Title(format!("{t} - Capikoma")),
                W::Fullscreen(b) => egui::ViewportCommand::Fullscreen(b),
                W::Maximized(b) => egui::ViewportCommand::Maximized(b),
                W::Minimized(b) => egui::ViewportCommand::Minimized(b),
                W::Focus => egui::ViewportCommand::Focus,
                W::InnerSize([w, h]) => egui::ViewportCommand::InnerSize(egui::vec2(w, h)),
                W::Other(c) => c,
                _ => continue,
            };
            ctx.send_viewport_cmd(cmd);
        }
    }
}

impl CapikomaApp {
    /// The preferences on disk, now.
    pub fn keep_prefs(&self) {
        if let Ok(j) = serde_json::to_string(&self.state.prefs) {
            platform::save_kept("prefs", self.client.base(), &j);
        }
    }
}

impl eframe::App for CapikomaApp {
    /// Files dropped over a page are the library's (Capishot would open them as documents); in Capishot completo, its own.
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw: &mut egui::RawInput) {
        if self.state.screen == Screen::Page && !self.editor.full() {
            self.state.shelf.drops.extend(raw.dropped_files.iter().map(platform::Dropped::from));
            raw.dropped_files.clear();
        }
    }

    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.closing(ctx);
    }

    /// The app closes: gone at once for the others, not a minute later (a moment at most: nothing else waits on it).
    #[cfg(not(target_arch = "wasm32"))]
    fn on_exit(&mut self) {
        let _usage = crate::telemetry::thread::closing();
        crate::localserver::stop();
        // (Al cerrar Capikoma: the ready version's installer starts as the app goes, and doesn't open it again)
        update::on_quit(self.updates.as_ref(), self.state.prefs.install_on_quit);
        if !self.state.signed_in() {
            return;
        }
        let (c, tab) = (self.client.clone(), self.state.tab.clone());
        let (tx, rx) = channel();
        // (pages whose Deshacer was still on screen go now)
        let gone = self.state.pages_going();
        let later = self.state.later_going();
        platform::spawn(async move {
            for (w, ch, pg) in gone {
                let _ = c.delete_page(&w, &ch, &pg).await;
            }
            for l in later {
                let _ = match l {
                    crate::organize::Later::Note { p, id } => c.delete_note(&p, &id).await,
                    crate::organize::Later::Fragment { p, ch, pg, name } => {
                        c.edit(&p, &ch, &pg, &serde_json::json!([{"op": "delete", "group": "clean", "name": name}])).await
                    }
                };
            }
            let _ = c.presence_leave(&tab).await;
            let _ = tx.send(());
        });
        let _ = rx.recv_timeout(Duration::from_millis(400));
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let _usage = crate::telemetry::frame(&ctx, frame.info().cpu_usage);
        let frame_at = web_time::Instant::now();
        // (seen every frame: the Tab that moves the focus may land on no control yet)
        crate::theme::keyboard_focus(&ctx);
        let mut cmds = vec![];
        while let Ok(m) = self.rx.try_recv() {
            // (the files picked arrive just before their names)
            if matches!(m, Msg::Picked(..))
                && let Some(s) = self.picks.take().and_then(|r| r.try_recv().ok())
            {
                self.sources = s;
            }
            match m {
                Msg::PcReady(url) => cmds.extend(self.go_pc(url)),
                // (every work here: the app opens them from this PC's files from now on)
                Msg::ToPc(crate::state::ToPcEv::Done(url)) => {
                    cmds.extend(self.go_pc(url));
                    self.state.to_pc = None;
                    self.state.toast("Listo: tus obras están en tu PC y se abren desde tus archivos", false);
                    if let Some(t) = self.state.toasts.last_mut() {
                        t.open = Some(crate::localserver::library().display().to_string());
                    }
                }
                // (signed in from Capikoma on this PC: the session kept, Capikoma here started again with it for the
                // paid AI, and the app back there)
                #[cfg(not(target_arch = "wasm32"))]
                Msg::Verified(Ok(())) if self.state.pc_signin => {
                    self.state.login.busy = false;
                    platform::save_session(&self.official, self.client.session().as_deref());
                    let session = self.client.session();
                    let (tx, ctx) = (self.tx.clone(), ctx.clone());
                    if let Some(rt) = crate::localserver::current() {
                        platform::spawn(async move {
                            match tokio::task::spawn_blocking(move || crate::localserver::start(&rt, session.as_deref())).await {
                                Ok(Ok(u)) => {
                                    let _ = tx.send(Msg::PcReady(u));
                                    ctx.request_repaint();
                                }
                                _ => log::warn!("local server again after the sign-in: it didn't start"),
                            }
                        });
                    }
                }
                m => cmds.extend(self.state.update(m)),
            }
        }
        while let Ok(f) = self.filed_rx.try_recv() {
            self.filed(&ctx, f);
        }
        self.images.receive(&ctx);
        self.fonts.receive(&ctx);
        let now = Instant::now();
        if self.state.events_due(now) {
            self.state.events_retrying();
            cmds.push(Cmd::Events);
        }
        self.state.tick(now);
        // (Preferencias: the size of everything)
        if (ctx.zoom_factor() - self.state.prefs.scale).abs() > 0.001 {
            ctx.set_zoom_factor(self.state.prefs.scale);
        }
        cmds.extend(self.state.welcome_due(now));
        cmds.extend(self.state.page_due(now));
        self.state.watch.due(crate::library::now_ms());
        cmds.extend(self.state.presence_due(now));
        cmds.extend(self.state.people_due(now));
        cmds.extend(self.state.scans_due(now));
        cmds.extend(self.state.focus_changed(ctx.input(|i| i.viewport().focused).unwrap_or(true)));
        cmds.extend(self.state.config_due(now));
        cmds.extend(self.state.offline_due(now));
        cmds.extend(self.state.shelf_due(now));
        cmds.extend(self.state.capibot_due());
        cmds.extend(self.state.capibot_chat_due());
        if !self.state.exports.list.is_empty() {
            let all_sent = !self.editor.saving() && self.editor.unsent.is_empty();
            cmds.extend(self.state.exports_due(all_sent));
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            if let Some(link) = crate::desk::link_arrived() {
                crate::telemetry::link();
                cmds.extend(self.state.link_arrived(&link));
            }
            if let Some(k) = self.window.frame(crate::window::Kept::now(&ctx), now) {
                crate::window::save(k);
            }
        }
        crate::desk::frame(&ctx, self.editor.retouched_unkept());
        self.connect_worker();
        {
            let _t = crate::telemetry::stage(crate::telemetry::Part::Tick);
            self.editor.tick(&ctx);
        }
        if self.state.screen != Screen::Page {
            self.editor.no_ahead();
        }
        // (not only signed in: started with the server down, the session in the client is what they go with)
        let client = self.client.clone();
        self.editor.send_unsent(&client, &ctx);
        self.state.save_word = self.editor.save_word();
        // (minimized, or the few frames Windows gives a window at a size of nothing while Alt+Tab goes past it: nothing laid
        // out. Laid out there, the panels, the floating windows and the canvas's camera took that size and kept it when the
        // window came back: overlapped and shifted)
        let (rect, minimized) = (ctx.content_rect(), ctx.input(|i| i.viewport().minimized.unwrap_or(false)));
        if drawable(rect, minimized) {
            let _t = crate::telemetry::stage(crate::telemetry::Part::Draw);
            cmds.extend(ui::draw(self, ui));
        } else {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
        for (error, text) in std::mem::take(&mut self.editor.told) {
            self.state.toast(text, error);
        }
        // (a generation's answer moved the scan's balance: the top bar's follows)
        if std::mem::take(&mut self.editor.genfill.charged) {
            self.state.scans_at = None;
        }
        cmds.extend(self.tools_ran());
        for (key, op) in std::mem::take(&mut self.state.guion_kept) {
            self.editor.unsent.push(&key, vec![op]);
            platform::save_kept("unsent", self.client.base(), &self.editor.unsent.to_json());
        }
        let links = std::mem::take(&mut self.editor.links);
        if !links.is_empty() {
            cmds.extend(self.state.link_entries(links));
        }
        cmds.extend(self.state.remember());
        self.run(&ctx, cmds);
        self.agent_shots.frame_end(&mut self.state.watch);
        // (the window says where the person is)
        let title = self.state.window_title();
        if title != self.title {
            platform::set_title(&ctx, &title);
            self.title = title;
        }
        crate::telemetry::seen(self, &ctx);
        // (the clocks on screen: Reenviar's countdown, toasts leaving, the stream's retry)
        let ticking = !self.state.toasts.is_empty()
            || self.state.exports.list.values().any(|e| e.stage == crate::export::Stage::Saving)
            || self.state.jobs.ended.is_some()
            || self.state.jobs.down_since.is_some()
            || self.state.activity_soon.is_some()
            || self.state.pg.guion.pending.is_some()
            || (self.state.screen == Screen::Code && self.state.login.resend_in(now) > 0);
        if ticking {
            ctx.request_repaint_after(Duration::from_millis(500));
        }
        // (PCs con GPU and Agentes ask again while they are open; the place is told again while signed in)
        if self.state.config.as_ref().is_some_and(|c| matches!(c.section, crate::config::Section::Pcs | crate::config::Section::Agents)) {
            ctx.request_repaint_after(crate::config::POLL_EVERY);
        }
        if self.state.signed_in() {
            ctx.request_repaint_after(crate::state::PRESENCE_EVERY);
        }
        // (the welcome's numbers come again every little while; the updater's progress is read each frame)
        if matches!(self.state.screen, Screen::Library | Screen::Page) {
            ctx.request_repaint_after(crate::state::WELCOME_EVERY);
        }
        // (the updater's progress shows in the top bar too: read again while it moves)
        let busy = matches!(
            self.updates.state(),
            UpdateState::Checking | UpdateState::Available { .. } | UpdateState::Downloading { .. } | UpdateState::Installing { .. }
        );
        if busy {
            ctx.request_repaint_after(Duration::from_millis(250));
        } else if self.state.screen.is_welcome() {
            ctx.request_repaint_after(crate::state::WELCOME_EVERY);
        }
        // (a frame that hung: said with where it went)
        crate::telemetry::frame_end(frame_at.elapsed().as_secs_f64() * 1000.0, self.state.nav.columns.len(), self.editor.render_path());
    }
}

/// Whether the window can be laid out: not minimized, and at least as big as anything that holds a page (well under
/// the window's minimum, `window::MIN`; a size of nothing is what a hidden window reports).
pub fn drawable(rect: egui::Rect, minimized: bool) -> bool {
    !minimized && rect.width() >= 320.0 && rect.height() >= 240.0
}

/// The picked raws up: each chapter made, then its pages a few at a time, each tried again on a server hiccup, then its
/// order: Explorer's, after what it had.
async fn upload(c: Client, work: String, chapters: Vec<PlanChapter>, sources: Vec<platform::Source>, send: impl Fn(Msg) + Clone + 'static) {
    use futures_util::StreamExt;
    for ch in chapters.iter().filter(|c| c.goes()) {
        // (a chapter the work has, added to: only the pages it lacks)
        let have = match c.import_chapter(&work, &ch.name, ch.import_mode()).await {
            Ok(h) => h,
            Err(e) => {
                send(Msg::UploadEnd(Err(e)));
                return;
            }
        };
        let has = |to: &str| have.iter().any(|h| h.to_lowercase() == to.to_lowercase());
        for _ in ch.pages.iter().filter(|(_, to)| has(to)) {
            send(Msg::Uploaded { ok: true, why: None });
        }
        let todo: Vec<(usize, String)> = ch.pages.iter().filter(|(_, to)| !has(to)).cloned().collect();
        let up: Vec<Option<String>> = futures_util::stream::iter(todo)
            .map(|(i, to)| {
                let (c, work, name, send, src) = (c.clone(), work.clone(), ch.name.clone(), send.clone(), sources.get(i).cloned());
                async move {
                    let got = match src {
                        Some(src) => put_source(&c, &work, &name, &to, &src).await,
                        None => Err("el archivo ya no está".to_string()),
                    };
                    send(Msg::Uploaded { ok: got.is_ok(), why: got.as_ref().err().map(|e| format!("{to}: {e}")) });
                    got.ok()
                }
            })
            .buffered(4)
            .collect()
            .await;
        let order: Vec<String> = have.iter().cloned().chain(up.into_iter().flatten()).filter(|p| p != "credits").collect();
        if !order.is_empty()
            && let Err(e) = c.chapter_order(&work, &ch.name, &order).await
        {
            log::warn!("the order of a chapter that went up: {e}");
        }
    }
    send(Msg::UploadEnd(Ok(())));
}

/// A picked image up as a page, tried again on a server hiccup. -> the name it got, or why it didn't go.
pub(crate) async fn put_source(c: &Client, work: &str, chapter: &str, page: &str, src: &platform::Source) -> Result<String, String> {
    let bytes = platform::read(src).await?;
    let mut last = String::new();
    for t in 0..4u32 {
        match c.put_page(work, chapter, page, bytes.clone(), t > 0).await {
            Ok(name) => return Ok(name),
            // (refused for what it is: trying again changes nothing)
            Err(e) if e.status != 0 && e.status < 500 && e.status != 408 && e.status != 429 => return Err(e.to_string()),
            Err(e) => {
                last = e.to_string();
                wait_ms(1000 * 3u64.pow(t)).await;
            }
        }
    }
    Err(last)
}

pub(crate) async fn wait_ms(ms: u64) {
    #[cfg(not(target_arch = "wasm32"))]
    tokio::time::sleep(Duration::from_millis(ms)).await;
    #[cfg(target_arch = "wasm32")]
    {
        let p = js_sys_sleep(ms);
        let _ = wasm_bindgen_futures::JsFuture::from(p).await;
    }
}

#[cfg(target_arch = "wasm32")]
fn js_sys_sleep(ms: u64) -> web_sys::js_sys::Promise {
    web_sys::js_sys::Promise::new(&mut |res, _| {
        if let Some(w) = web_sys::window() {
            let _ = w.set_timeout_with_callback_and_timeout_and_arguments_0(&res, ms as i32);
        }
    })
}

/// The card the AI will use: a dedicated one if this PC has it, else the one drawing the app. In the browser only a
/// name it tells (WebGL often hides it, and its software fallback says nothing of the PC).
fn gpu_of(rs: &eframe::egui_wgpu::RenderState) -> Option<String> {
    use eframe::wgpu::DeviceType;
    #[cfg(not(target_arch = "wasm32"))]
    let all: Vec<_> = rs.available_adapters.iter().map(|a| a.get_info()).collect();
    #[cfg(target_arch = "wasm32")]
    let all: Vec<eframe::wgpu::AdapterInfo> = vec![];
    let info = all.into_iter().find(|i| i.device_type == DeviceType::DiscreteGpu).unwrap_or_else(|| rs.adapter.get_info());
    let name = match (info.device_type, info.name.trim()) {
        (DeviceType::Cpu, _) if cfg!(target_arch = "wasm32") => return None,
        (DeviceType::Cpu, _) => "Sin GPU, dibuja el procesador".to_string(),
        (_, "") => return None,
        (_, n) => n.to_string(),
    };
    Some(if platform::directml() { format!("{name}, DirectML disponible") } else { name })
}

#[cfg(test)]
mod tests {
    use eframe::egui;

    #[test]
    fn a_window_of_nothing_is_not_laid_out() {
        let r = |w: f32, h: f32| egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
        assert!(super::drawable(r(1920.0, 1080.0), false));
        assert!(super::drawable(r(960.0, 600.0), false), "the window's minimum");
        assert!(!super::drawable(r(1920.0, 1080.0), true), "minimized");
        assert!(!super::drawable(r(0.0, 0.0), false), "Alt+Tab's size of nothing");
        assert!(!super::drawable(r(160.0, 27.0), false), "a title bar's worth");
    }
}
