//! Configuración, one screen with its sections on the side, for two things apart. The gear's: what's the person's or
//! their PC's (Cuenta, Preferencias, PCs con GPU, API para agentes, Fuentes: the shared library; for operators Telemetría
//! and Créditos). Configuración de la obra: one work's own (Reglas, Ajustes, Fuentes: its tags), with no way to pick
//! another. The calls out are `Call`s, their answers come back as JSON to `answer`; no network and no drawing here.

use serde::Deserialize;
use serde_json::{Value, json};

use crate::api::{ApiError, Res};
use crate::state::Load;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Account,
    Prefs,
    Pcs,
    Agents,
    /// The shared font library (the gear's).
    Fonts,
    /// Only for operators.
    Telemetry,
    /// Only for operators: whether the server is healthy (`api/health`).
    Health,
    Credits,
    Rules,
    Settings,
    /// The fonts of a work's tags (Configuración de la obra).
    WorkFonts,
    /// The scan's mode and prompts (prompts.rs on the server).
    Prompts,
}

impl Section {
    pub fn label(self) -> &'static str {
        match self {
            Section::Account => "Cuenta",
            Section::Pcs => "PCs con GPU",
            Section::Agents => "API para agentes",
            Section::Fonts | Section::WorkFonts => "Fuentes",
            Section::Credits => "Saldos de los scans",
            Section::Rules => "Reglas",
            Section::Settings => "Ajustes",
            Section::Prefs => "Preferencias",
            Section::Telemetry => "Telemetría",
            Section::Health => "Estado del servidor",
            Section::Prompts => "Prompts",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Section::Account => "user-check",
            Section::Pcs => "cpu",
            Section::Agents => "bot",
            Section::Fonts | Section::WorkFonts => "type",
            Section::Credits => "wallet",
            Section::Rules => "file-code",
            Section::Settings => "sliders-horizontal",
            Section::Prefs => "monitor-smartphone",
            Section::Telemetry => "activity",
            Section::Health => "circle-check",
            Section::Prompts => "wand-sparkles",
        }
    }

    /// A section of Configuración de la obra.
    pub fn of_work(self) -> bool {
        matches!(self, Section::Rules | Section::Settings | Section::WorkFonts)
    }
}

/// The gear's sections in the side's order, by group (Telemetría and Créditos for operators, Créditos with paid AI).
pub fn groups(paid_ai: bool, operator: bool) -> Vec<(&'static str, Vec<Section>)> {
    let mut g =
        vec![("Tú", vec![Section::Account, Section::Prefs]), ("Esta PC", vec![Section::Pcs, Section::Agents]), ("Biblioteca", vec![Section::Fonts])];
    if paid_ai {
        // (the scan the person is on: its AI's mode and prompts)
        g.push(("Tu scan", vec![Section::Prompts]));
    }
    if operator {
        let mut ops = vec![Section::Health, Section::Telemetry];
        if paid_ai {
            ops.push(Section::Credits);
        }
        g.push(("Capikoma", ops));
    }
    g
}

/// The sections of Configuración de la obra.
pub const WORK_SECTIONS: [Section; 3] = [Section::Rules, Section::Settings, Section::WorkFonts];

// ---- what the server answers (the fields read)

/// A scan's Capikoma balance (`api/credits/all`, operators).
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct Wallet {
    #[serde(default)]
    pub scan: i64,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub left: f64,
}

/// A work's Ajustes (projectcfg.rs Settings).
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct WorkSettings {
    #[serde(default)]
    pub paid_ai: bool,
    #[serde(default)]
    pub final_check: bool,
    /// The optional AI look over the sound effects drawn in pieces or on a slant (Retoque de SFX con IA).
    #[serde(default)]
    pub sfx_ai: bool,
    #[serde(default)]
    pub agents: bool,
    /// What the work upscales, its owner's decision.
    #[serde(default)]
    pub escalado: crate::api::Escalado,
}

/// `api/gpu/status`: the PCs connected and what waits for one.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct GpuStatus {
    #[serde(default)]
    pub workers: Vec<GpuWorker>,
    #[serde(default)]
    pub upscales: u64,
    #[serde(default)]
    pub leased: u64,
    #[serde(default)]
    pub redraws: u64,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct GpuWorker {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub device: Option<String>,
    #[serde(default)]
    pub last: u64,
    #[serde(default)]
    pub doing: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct GpuToken {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub created: u64,
    #[serde(default)]
    pub by: String,
}

/// An outside agent at work (`api/agents/live`).
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct LiveAgent {
    #[serde(default)]
    pub token: String,
    #[serde(default)]
    pub name: String,
    /// `work/chapter/page`, when it is on a page.
    #[serde(default)]
    pub key: String,
    #[serde(default)]
    pub paused: bool,
    #[serde(default)]
    pub stopped: bool,
    #[serde(default)]
    pub last: u64,
}

/// An agent that made no call for this long is connected, not working.
const WORKING_MS: u64 = 90_000;

impl LiveAgent {
    pub fn state_es(&self, now: u64) -> &'static str {
        match () {
            _ if self.stopped => "Detenido",
            _ if self.paused => "En pausa",
            _ if now.saturating_sub(self.last) < WORKING_MS => "Trabajando",
            _ => "Conectado, sin actividad",
        }
    }
}

/// A font of the studio's library (`api/fonts/library`).
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct LibFont {
    pub file: String,
    #[serde(default)]
    pub bytes: u64,
    #[serde(default)]
    pub tags: Vec<String>,
    /// Of the scan's own library (`.scan/<scan>/<file>`): only its works see it.
    #[serde(default)]
    pub scan: bool,
}

/// The kinds of text a tag letters (script.rs ROLES), in plain words.
pub const FONT_ROLES: [(&str, &str); 8] = [
    ("dialogue", "Diálogos"),
    ("shout", "Gritos"),
    ("thought", "Pensamientos"),
    ("narration", "Narración"),
    ("note", "Notas"),
    ("sound", "Sonidos en globo"),
    ("title", "Títulos"),
    ("system", "Ventanas de sistema"),
];

/// The line a font is shown with.
pub const FONT_SAMPLE: &str = "¿CREES QUE TODA ESA GENTE TENDRÁ UNA SALIDA JUSTA?";

/// How many of the library's fonts are listed at a time.
pub const FONTS_PAGE: usize = 60;

/// A font's name: its file without the folders and the extension.
pub fn font_name(file: &str) -> &str {
    let leaf = file.rsplit('/').next().unwrap_or(file);
    match leaf.rsplit_once('.') {
        Some((n, e)) if e.eq_ignore_ascii_case("ttf") || e.eq_ignore_ascii_case("otf") => n,
        _ => leaf,
    }
}

/// The library's fonts a search and a tag leave, in the library's order.
pub fn fonts_matching<'a>(lib: &'a [LibFont], q: &str, tag: &str) -> Vec<&'a LibFont> {
    let q = q.trim().to_lowercase();
    lib.iter()
        .filter(|f| tag.is_empty() || f.tags.iter().any(|t| t == tag))
        .filter(|f| q.is_empty() || f.file.to_lowercase().contains(&q) || f.tags.iter().any(|t| t.contains(&q)))
        .collect()
}

/// A worker's task in words (web/config-panel.js doing): `u12` an upscale, `r:<work>/<chapter>/<page>#a,b` Manga LaMa on
/// fragments of a page: (what, where).
pub fn doing_es(d: &str) -> (String, Option<(String, String)>) {
    if d == "busy" {
        return ("Ocupado".into(), None);
    }
    if d.starts_with('u') {
        return ("Escalando".into(), None);
    }
    let parsed = d.strip_prefix("r:").and_then(|r| r.rsplit_once('#')).and_then(|(path, frags)| {
        let (work, rest) = path.split_once('/')?;
        let (chapter, page) = rest.rsplit_once('/')?;
        let n = frags.split(',').count();
        Some((format!("Manga LaMa, {}", crate::library::plural(n, "fragmento", "fragmentos")), (work.to_string(), format!("{chapter} / {page}"))))
    });
    match parsed {
        Some((what, at)) => (what, Some(at)),
        None => (d.to_string(), None),
    }
}

// ---- the calls

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
    Put,
    Delete,
}

/// What a call is for: its answer goes where this says.
#[derive(Debug, Clone, PartialEq)]
pub enum What {
    Telemetry,
    Health,
    Name,
    SignOutAll,
    Gpu,
    GpuTokens,
    NewGpuToken,
    RevokeGpuToken(String),
    Live,
    AgentAct(String),
    Credits,
    Grant(i64),
    FontLibrary,
    FontTags(String),
    DeleteFont(String),
    UploadFont(String),
    PhotoStatus,
    SavePhoto,
    RemovePhoto,
    Rules(String),
    SaveRules(String),
    /// The suggestions from the translator's corrections (`api/translate/suggestions`).
    Suggestions(String),
    /// Aceptar (true) or Rechazar one, by its id.
    SaySuggestion(String, String, bool),
    Settings(String),
    SaveSettings(String),
    SaveEscalado(String),
    /// The scan's mode and prompts, saved, and a prompt tried.
    Prompts,
    SavePrompts,
    TestPrompt,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Call {
    pub what: What,
    pub method: Method,
    pub path: String,
    pub query: Vec<(&'static str, String)>,
    /// A JSON body, plain text (rules.yaml) or a file's bytes (a font).
    pub body: Option<Value>,
    pub text: Option<String>,
    pub bytes: Option<Vec<u8>>,
}

fn call(what: What, method: Method, path: impl Into<String>) -> Call {
    Call { what, method, path: path.into(), query: vec![], body: None, text: None, bytes: None }
}

fn with(mut c: Call, body: Value) -> Call {
    c.body = Some(body);
    c
}

/// How often the live sections ask again (as the web's).
pub const POLL_EVERY: web_time::Duration = web_time::Duration::from_secs(3);

/// A photo picked, before it goes up.
pub struct PhotoDraft {
    pub bytes: Vec<u8>,
    pub image: eframe::egui::ColorImage,
    pub tex: Option<eframe::egui::TextureHandle>,
}

pub struct Config {
    pub section: Section,
    /// Telemetría's summary, over how many days.
    pub telemetry: Load<Value>,
    pub telemetry_days: u32,
    /// Estado del servidor: `api/health`'s report.
    pub health: Load<Value>,
    /// The work Configuración de la obra configures.
    pub work: Option<String>,
    /// This is Configuración de la obra, not the gear's.
    pub of_work: bool,
    /// The server's address (the agents' links point at it).
    pub server: String,
    pub paid_ai: bool,
    pub name: String,
    /// The photo picked, before it goes up, and what went wrong with it.
    pub photo: Option<PhotoDraft>,
    pub photo_err: String,
    /// Whether the server can change the photo (None: not asked yet).
    pub photo_ok: Option<bool>,
    pub gpu: Load<GpuStatus>,
    pub gpu_tokens: Load<Vec<GpuToken>>,
    pub gpu_name: String,
    /// The token just made: (its PC's name, the token). Shown once.
    pub gpu_made: Option<(String, String)>,
    pub live: Load<Vec<LiveAgent>>,
    /// When Personas, PCs con GPU or Agentes last asked again.
    pub polled: Option<web_time::Instant>,
    pub credits: Load<Vec<Wallet>>,
    /// What an operator types to add or take, and why, by scan.
    pub grant: std::collections::BTreeMap<i64, (String, String)>,
    /// Reglas: the work's rules as values and as a file (rules.rs).
    pub rules: Load<crate::rules::Rules>,
    /// What the translator's corrections suggest for the rules (Glosario, Traducción).
    pub suggestions: Vec<crate::translate::Suggestion>,
    /// The warning about unsaved rules was given: the next try leaves them.
    pub rules_warned: bool,
    /// The work `rules` is of.
    pub rules_for: Option<String>,
    /// The font typed for each kind of text, by role.
    pub fonts: Load<Vec<LibFont>>,
    pub font_q: String,
    pub font_tag: String,
    pub font_shown: usize,
    /// The tags being typed, by file.
    pub tag_edit: std::collections::BTreeMap<String, String>,
    /// The font about to leave the library: asked first.
    pub font_del: Option<String>,
    pub font_folder: String,
    pub settings: Load<WorkSettings>,
    /// The work's Ajustes before the change on its way to the server (shown at once, put back if the server refuses).
    settings_was: Option<WorkSettings>,
    /// A call sent and not answered yet (its button waits).
    pub busy: Option<What>,
    /// The thumbnails kept, measured when Preferencias opens: (files, bytes).
    pub cache: Option<(usize, u64)>,
    /// The scan's Prompts as the server says them (`api/prompts`).
    pub prompts: Load<Value>,
    /// The translating prompt in the editor, and the mode chosen (not saved yet when they differ from `prompts`).
    pub prompt_text: String,
    pub prompt_mode: String,
    /// The last try of a prompt (`api/prompts/test`).
    pub prompt_test: Load<Value>,
}

impl Config {
    pub fn new(server: &str, work: Option<String>, paid_ai: bool, name: String) -> Config {
        Config {
            section: Section::Account,
            of_work: false,
            telemetry: Load::Idle,
            health: Load::Idle,
            telemetry_days: 30,
            work,
            server: server.trim_end_matches('/').to_string(),
            paid_ai,
            name,
            photo: None,
            photo_err: String::new(),
            photo_ok: None,
            gpu: Load::Idle,
            gpu_tokens: Load::Idle,
            gpu_name: String::new(),
            gpu_made: None,
            live: Load::Idle,
            polled: None,
            credits: Load::Idle,
            grant: Default::default(),
            rules: Load::Idle,
            suggestions: vec![],
            rules_warned: false,
            rules_for: None,
            fonts: Load::Idle,
            font_q: String::new(),
            font_tag: String::new(),
            font_shown: FONTS_PAGE,
            tag_edit: Default::default(),
            font_del: None,
            font_folder: String::new(),
            settings: Load::Idle,
            settings_was: None,
            busy: None,
            cache: None,
            prompts: Load::Idle,
            prompt_text: String::new(),
            prompt_mode: String::new(),
            prompt_test: Load::Idle,
        }
    }

    /// What the server said of the scan's Prompts: the editor shows the scan's own text, else Capikoma's.
    fn prompts_took(&mut self, v: Value) {
        let own = v["prompts"]["traduccion"].as_str().map(str::to_string);
        self.prompt_text = own.unwrap_or_else(|| v["defaults"]["traduccion"].as_str().unwrap_or("").to_string());
        self.prompt_mode = v["mode"].as_str().unwrap_or("rapido").to_string();
        self.prompts = Load::Ready(v);
    }

    /// The text saved now for the translating prompt (the scan's own, else Capikoma's).
    fn prompt_saved(&self) -> (String, String) {
        match &self.prompts {
            Load::Ready(v) => (
                v["prompts"]["traduccion"].as_str().or(v["defaults"]["traduccion"].as_str()).unwrap_or("").to_string(),
                v["mode"].as_str().unwrap_or("rapido").to_string(),
            ),
            _ => (String::new(), String::new()),
        }
    }

    /// Whether the editor or the mode differ from what is saved.
    pub fn prompts_changed(&self) -> bool {
        matches!(self.prompts, Load::Ready(_)) && self.prompt_saved() != (self.prompt_text.clone(), self.prompt_mode.clone())
    }

    /// Whether the editor holds Capikoma's own text.
    pub fn prompt_is_default(&self) -> bool {
        matches!(&self.prompts, Load::Ready(v) if v["defaults"]["traduccion"].as_str().is_some_and(|d| d.trim() == self.prompt_text.trim()))
    }

    /// Capikoma's own text back in the editor (saved with Guardar).
    pub fn prompt_default(&mut self) {
        if let Load::Ready(v) = &self.prompts {
            self.prompt_text = v["defaults"]["traduccion"].as_str().unwrap_or("").to_string();
        }
    }

    /// Guardar: the mode and the prompt (Capikoma's own text saves as none: it follows Capikoma's changes).
    pub fn save_prompts(&mut self) -> Vec<Call> {
        let text = if self.prompt_is_default() { Value::Null } else { json!(self.prompt_text.trim()) };
        self.busy = Some(What::SavePrompts);
        vec![with(call(What::SavePrompts, Method::Put, "api/prompts"), json!({"mode": self.prompt_mode, "prompts": {"traduccion": text}}))]
    }

    /// Probar: the editor's text and mode on Capikoma's sample page (`image` none) or the person's picture.
    pub fn test_prompt(&mut self, image: Option<&[u8]>) -> Call {
        use base64::Engine;
        self.prompt_test = Load::Loading;
        let mut b = json!({"kind": "traduccion", "prompt": self.prompt_text, "mode": self.prompt_mode});
        if let Some(bytes) = image {
            b["image"] = json!(base64::engine::general_purpose::STANDARD.encode(bytes));
        }
        with(call(What::TestPrompt, Method::Post, "api/prompts/test"), b)
    }

    /// Opens a section: -> the calls that bring what it shows.
    pub fn go(&mut self, s: Section) -> Vec<Call> {
        self.section = s;
        let p = self.work.clone().unwrap_or_default();
        let q = |mut c: Call| {
            c.query = vec![("p", p.clone())];
            c
        };
        match s {
            Section::Account => vec![call(What::PhotoStatus, Method::Get, "api/me/photo")],
            Section::Pcs => {
                self.gpu_tokens = Load::Loading;
                self.polled = Some(web_time::Instant::now());
                vec![call(What::GpuTokens, Method::Get, "api/gpu/tokens"), call(What::Gpu, Method::Get, "api/gpu/status")]
            }
            Section::Agents => {
                self.polled = Some(web_time::Instant::now());
                vec![call(What::Live, Method::Get, "api/agents/live")]
            }
            Section::Credits => {
                self.credits = Load::Loading;
                vec![call(What::Credits, Method::Get, "api/credits/all")]
            }
            Section::Prompts => {
                // (an edit not saved stays while the person looks at another section)
                if self.prompts_changed() {
                    return vec![];
                }
                self.prompts = Load::Loading;
                vec![call(What::Prompts, Method::Get, "api/prompts")]
            }
            Section::Telemetry => self.set_telemetry_days(self.telemetry_days),
            Section::Health => self.ask_health(),
            Section::Rules if !p.is_empty() => {
                // (edits not saved stay while the person looks at another section)
                if self.rules_for.as_deref() == Some(&p) && self.rules_changed() {
                    return vec![];
                }
                self.rules = Load::Loading;
                self.rules_for = Some(p.clone());
                self.rules_warned = false;
                self.suggestions.clear();
                vec![
                    q(call(What::Rules(p.clone()), Method::Get, "api/project/rules")),
                    q(call(What::Suggestions(p.clone()), Method::Get, "api/translate/suggestions")),
                ]
            }
            Section::Fonts => {
                self.fonts = Load::Loading;
                self.font_shown = FONTS_PAGE;
                vec![call(What::FontLibrary, Method::Get, "api/fonts/library")]
            }
            Section::Settings if !p.is_empty() => {
                self.settings = Load::Loading;
                vec![q(call(What::Settings(p.clone()), Method::Get, "api/project/settings"))]
            }
            _ => vec![],
        }
    }

    /// Estado del servidor: asked again.
    pub fn ask_health(&mut self) -> Vec<Call> {
        self.health = Load::Loading;
        vec![call(What::Health, Method::Get, "api/health")]
    }

    /// Telemetría over `days` days: asked again.
    pub fn set_telemetry_days(&mut self, days: u32) -> Vec<Call> {
        self.telemetry_days = days;
        self.telemetry = Load::Loading;
        let mut c = call(What::Telemetry, Method::Get, "api/telemetry/summary");
        c.query = vec![("days", days.to_string())];
        vec![c]
    }

    /// Leaving would lose the rules being edited: true the first time (the person is told; the next try leaves them).
    pub fn holds_rules(&mut self) -> bool {
        if self.rules_changed() && !self.rules_warned {
            self.rules_warned = true;
            return true;
        }
        false
    }

    /// PCs con GPU and Agentes follow what happens while they are open: -> the calls due now.
    pub fn poll(&mut self, now: web_time::Instant) -> Vec<Call> {
        if !matches!(self.section, Section::Pcs | Section::Agents) || self.polled.is_some_and(|t| now.saturating_duration_since(t) < POLL_EVERY) {
            return vec![];
        }
        self.polled = Some(now);
        match self.section {
            Section::Pcs => vec![call(What::Gpu, Method::Get, "api/gpu/status")],
            _ => vec![call(What::Live, Method::Get, "api/agents/live")],
        }
    }

    pub fn make_gpu_token(&mut self) -> Result<Vec<Call>, String> {
        let name = self.gpu_name.trim().to_string();
        if name.is_empty() {
            return Err("Ponle un nombre a la PC.".into());
        }
        Ok(self.send(with(call(What::NewGpuToken, Method::Post, "api/gpu/tokens"), json!({"name": name}))))
    }

    pub fn revoke_gpu_token(&mut self, id: &str) -> Vec<Call> {
        self.send(call(What::RevokeGpuToken(id.into()), Method::Delete, format!("api/gpu/tokens/{}", crate::api::encode(id))))
    }

    /// `pause`, `resume` or `cancel` an agent at work.
    pub fn agent_act(&mut self, token: &str, action: &str) -> Vec<Call> {
        self.send(with(call(What::AgentAct(action.into()), Method::Post, "api/agent-live"), json!({"token": token, "action": action})))
    }

    /// An operator adds to a scan's balance or, negative, takes from it, with why (a refund is one of these).
    pub fn grant(&mut self, scan: i64) -> Result<Vec<Call>, String> {
        let (amount, note) = self.grant.get(&scan).cloned().unwrap_or_default();
        let usd: f64 =
            amount.trim().replace(',', ".").parse().ok().filter(|v: &f64| *v != 0.0 && v.is_finite()).ok_or("Escribe el monto en US$ (negativo: quitar).")?;
        if note.trim().is_empty() {
            return Err("Escribe por qué: queda en la facturación del scan.".into());
        }
        let body = json!({"scan": scan, "usd": usd, "note": note.trim()});
        Ok(self.send(with(call(What::Grant(scan), Method::Post, "api/credits"), body)))
    }

    /// A suggestion accepted (written into the rules by the server) or rejected.
    pub fn say_suggestion(&mut self, id: &str, accept: bool) -> Vec<Call> {
        let Some(p) = self.work.clone() else { return vec![] };
        let mut c =
            with(call(What::SaySuggestion(p.clone(), id.to_string(), accept), Method::Post, "api/translate/suggestions"), json!({"id": id, "accept": accept}));
        c.query = vec![("p", p)];
        self.send(c)
    }

    /// The categories typed for a font saved (nothing when they are the same).
    pub fn save_tags(&mut self, file: &str) -> Vec<Call> {
        let Some(typed) = self.tag_edit.get(file) else { return vec![] };
        let tags: Vec<String> = typed.split(',').map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).collect();
        let same = self
            .fonts
            .ready()
            .and_then(|l| l.iter().find(|f| f.file == file))
            .is_some_and(|f| tags.iter().map(|t| t.to_lowercase()).eq(f.tags.iter().cloned()));
        if same {
            return vec![];
        }
        self.send(with(call(What::FontTags(file.into()), Method::Put, "api/fonts/tags"), json!({"file": file, "tags": tags})))
    }

    pub fn delete_font(&mut self, file: &str) -> Vec<Call> {
        let mut c = call(What::DeleteFont(file.into()), Method::Delete, "api/fonts/library");
        c.query = vec![("file", file.to_string())];
        self.send(c)
    }

    fn send(&mut self, c: Call) -> Vec<Call> {
        if self.busy.is_some() {
            return vec![];
        }
        self.busy = Some(c.what.clone());
        vec![c]
    }

    /// The picker's answer: the preview, or why it can't be used (under it).
    pub fn photo_picked(&mut self, r: Result<(Vec<u8>, eframe::egui::ColorImage), String>) {
        match r {
            Ok((bytes, image)) => {
                self.photo = Some(PhotoDraft { bytes, image, tex: None });
                self.photo_err.clear();
            }
            Err(e) => {
                self.photo = None;
                self.photo_err = e;
            }
        }
    }

    /// Guardar: the photo goes up.
    pub fn save_photo(&mut self) -> Vec<Call> {
        let Some(d) = &self.photo else { return vec![] };
        let mut c = call(What::SavePhoto, Method::Post, "api/me/photo");
        c.bytes = Some(d.bytes.clone());
        self.photo_err.clear();
        self.send(c)
    }

    /// Quitar la foto: back to the initials.
    pub fn remove_photo(&mut self) -> Vec<Call> {
        self.photo_err.clear();
        self.send(call(What::RemovePhoto, Method::Delete, "api/me/photo"))
    }

    pub fn save_name(&mut self) -> Result<Vec<Call>, String> {
        let n = self.name.trim();
        if n.is_empty() {
            return Err("Escribe tu nombre.".into());
        }
        Ok(self.send(with(call(What::Name, Method::Post, "api/me"), json!({"username": n}))))
    }

    pub fn sign_out_all(&mut self) -> Vec<Call> {
        self.send(call(What::SignOutAll, Method::Post, "api/logout/all"))
    }

    /// Guardar in Reglas: the file when it was edited, else the form's changes.
    pub fn save_rules(&mut self) -> Vec<Call> {
        let (Some(p), Some(r)) = (self.work.clone(), self.rules.ready()) else { return vec![] };
        let mut c = with(call(What::SaveRules(p.clone()), Method::Put, "api/project/rules"), r.save_body());
        c.query = vec![("p", p)];
        self.send(c)
    }

    pub fn rules_changed(&self) -> bool {
        self.rules.ready().is_some_and(crate::rules::Rules::changed)
    }

    /// One of the work's switches turned.
    pub fn set_setting(&mut self, key: &str, on: bool) -> Vec<Call> {
        let (Some(p), Some(mut s)) = (self.work.clone(), self.settings.ready().cloned()) else { return vec![] };
        match key {
            "paid_ai" => s.paid_ai = on,
            "final_check" => s.final_check = on,
            "sfx_ai" => s.sfx_ai = on,
            "agents" => s.agents = on,
            _ => return vec![],
        }
        let b = json!({"paid_ai": s.paid_ai, "final_check": s.final_check, "sfx_ai": s.sfx_ai, "agents": s.agents});
        let mut c = with(call(What::SaveSettings(p.clone()), Method::Put, "api/project/settings"), b);
        c.query = vec![("p", p)];
        self.change_settings(s, c)
    }

    /// The work's escalado: what is upscaled, at what scale, with what model.
    pub fn set_escalado(&mut self, e: crate::api::Escalado) -> Vec<Call> {
        let (Some(p), Some(s)) = (self.work.clone(), self.settings.ready().cloned()) else { return vec![] };
        let mut c =
            with(call(What::SaveEscalado(p.clone()), Method::Put, "api/project/escalado"), json!({"escalado": e.of, "scale": e.scale(), "model": e.model}));
        c.query = vec![("p", p)];
        self.change_settings(WorkSettings { escalado: e, ..s }, c)
    }

    /// The new Ajustes on screen at once, their save after (one at a time: the switches wait for the one on its way).
    fn change_settings(&mut self, to: WorkSettings, c: Call) -> Vec<Call> {
        if self.busy.is_some() {
            return vec![];
        }
        let was = std::mem::replace(&mut self.settings, Load::Ready(to));
        self.settings_was = was.ready().cloned();
        self.send(c)
    }

    /// An answer: -> what to say (text, error) and whether the session ended everywhere (Salir en todos los equipos).
    pub fn answer(&mut self, what: What, r: Res<Value>) -> Answer {
        if self.busy.as_ref() == Some(&what) {
            self.busy = None;
        }
        let mut out = Answer::default();
        let fail = |e: &ApiError| Answer { say: Some((e.to_string(), true)), ..Answer::default() };
        let saving_prompts = what == What::SavePrompts;
        match (what, r) {
            (_, Err(e)) if e.signed_out() => out.signed_out = true,
            // (an older server answers anything else than this: no such thing there yet)
            (What::PhotoStatus, r) => self.photo_ok = Some(matches!(&r, Ok(v) if v["photo"].is_boolean())),
            (What::SavePhoto | What::RemovePhoto, Ok(v)) => {
                self.photo = None;
                self.photo_err.clear();
                out.photo = Some(v["imageUrl"].as_str().map(str::to_string));
            }
            (What::SavePhoto | What::RemovePhoto, Err(e)) if e.status == 404 => {
                self.photo = None;
                self.photo_ok = Some(false);
                self.photo_err = crate::photo::NOT_YET.into();
            }
            (What::SavePhoto | What::RemovePhoto, Err(e)) => {
                self.photo_err = if e.status == 413 { crate::photo::TOO_BIG.into() } else { e.to_string() };
            }
            (What::Telemetry, r) => self.telemetry = load(r),
            (What::Health, r) => self.health = load(r),
            (What::Credits, r) => self.credits = load(r.map(|v| if v.is_array() { v } else { json!([v]) })),
            (What::Prompts | What::SavePrompts, Ok(v)) => {
                if saving_prompts {
                    out.say = Some(("Prompts guardados: los próximos trabajos del scan los usan".into(), false));
                }
                self.prompts_took(v);
            }
            (What::Prompts, Err(e)) => self.prompts = Load::Failed(e.to_string()),
            (What::TestPrompt, r) => self.prompt_test = match r {
                Ok(v) if v["cancelled"] == true => Load::Idle,
                Ok(v) => Load::Ready(v),
                Err(e) => Load::Failed(e.pay_said().unwrap_or_else(|| e.to_string())),
            },
            (What::Gpu, r) => self.gpu = load(r),
            (What::GpuTokens, r) => self.gpu_tokens = load(r),
            (What::Live, r) => self.live = load(r.map(|v| v["agents"].clone())),
            (What::FontLibrary, r) => self.fonts = load(r.map(|v| v["fonts"].clone())),
            (What::Rules(p), r) if self.work.as_deref() == Some(&p) => {
                self.rules = match r {
                    Ok(v) => {
                        let mut r = crate::rules::Rules::of(&v);
                        if r.broken.is_some() {
                            r.tab = crate::rules::Tab::Archivo;
                        }
                        Load::Ready(r)
                    }
                    Err(e) => Load::Failed(e.to_string()),
                };
            }
            (What::Settings(p), r) if self.work.as_deref() == Some(&p) => self.settings = load(r),
            (What::Suggestions(p), r) if self.work.as_deref() == Some(&p) => {
                self.suggestions = r.map(|v| crate::translate::Suggestion::list(&v)).unwrap_or_default()
            }
            (What::Rules(_) | What::Settings(_) | What::Suggestions(_), _) => {}
            (What::SaveSettings(p) | What::SaveEscalado(p), Err(e)) => {
                if let Some(was) = self.settings_was.take().filter(|_| self.work.as_deref() == Some(&p)) {
                    self.settings = Load::Ready(was);
                }
                out.say = Some((format!("No se guardó el cambio, quedó como estaba: {e}"), true));
            }
            (_, Err(e)) => out = fail(&e),
            (What::Name, Ok(v)) => {
                self.name = v["username"].as_str().unwrap_or(&self.name).to_string();
                out.me = true;
            }
            (What::SignOutAll, Ok(_)) => out.signed_out = true,
            (What::NewGpuToken, Ok(v)) => {
                let t: GpuToken = serde_json::from_value(v.clone()).unwrap_or_default();
                if let Load::Ready(l) = &mut self.gpu_tokens {
                    l.push(GpuToken { created: crate::library::now_ms(), ..t.clone() });
                }
                self.gpu_made = Some((t.name, v["token"].as_str().unwrap_or("").to_string()));
                self.gpu_name.clear();
                out.say = Some(("Token creado: cópialo ahora, no se vuelve a mostrar".into(), false));
            }
            (What::RevokeGpuToken(id), Ok(_)) => {
                if let Load::Ready(l) = &mut self.gpu_tokens {
                    l.retain(|t| t.id != id);
                }
                out.say = Some(("Token revocado".into(), false));
            }
            (What::AgentAct(a), Ok(_)) => {
                self.polled = None;
                let said = match a.as_str() {
                    "pause" => "Agente en pausa",
                    "resume" => "El agente sigue",
                    _ => "Agente detenido",
                };
                out.say = Some((said.into(), false));
            }
            (What::Grant(scan), Ok(v)) => {
                let left = v["left"].as_f64().unwrap_or(0.0);
                if let Load::Ready(l) = &mut self.credits {
                    match l.iter_mut().find(|x| x.scan == scan) {
                        Some(x) => x.left = left,
                        None => l.push(Wallet { scan, name: format!("Scan {scan}"), left }),
                    }
                }
                self.grant.remove(&scan);
                out.say = Some(("Saldo ajustado".into(), false));
            }
            (What::FontTags(file), Ok(v)) => {
                let tags: Vec<String> = serde_json::from_value(v["tags"].clone()).unwrap_or_default();
                self.tag_edit.insert(file.clone(), tags.join(", "));
                if let Load::Ready(l) = &mut self.fonts
                    && let Some(f) = l.iter_mut().find(|f| f.file == file)
                {
                    f.tags = tags;
                }
                out.say = Some(("Categorías guardadas".into(), false));
            }
            (What::DeleteFont(file), Ok(_)) => {
                if let Load::Ready(l) = &mut self.fonts {
                    l.retain(|f| f.file != file);
                }
                self.font_del = None;
                out.say = Some(("Fuente quitada".into(), false));
            }
            (What::UploadFont(name), Ok(_)) => {
                out.say = Some((format!("{name} subida"), false));
                out.then = vec![call(What::FontLibrary, Method::Get, "api/fonts/library")];
            }
            (What::SaveRules(p), Ok(v)) if self.work.as_deref() == Some(&p) => {
                let Load::Ready(r) = &mut self.rules else { return out };
                if v["ok"] == false {
                    // (said where it is, next to the field or over the form: the toast only points at it)
                    let said = r.refused(&v);
                    // (someone else's save is said over the form, with its two ways out)
                    if r.conflicts.is_empty() {
                        out.say = Some((said, false));
                    }
                } else if v["rules"].is_object() || v["text"].is_string() {
                    *r = r.renewed(&v);
                    out.say = Some(("Reglas guardadas".into(), false));
                } else {
                    // (an answer without the rules: read them again)
                    out.say = Some(("Reglas guardadas".into(), false));
                    let mut c = call(What::Rules(p.clone()), Method::Get, "api/project/rules");
                    c.query = vec![("p", p)];
                    out.then = vec![c];
                }
            }
            (What::SaveRules(_), Ok(_)) => {}
            (What::SaySuggestion(p, id, accept), Ok(v)) => {
                if v["ok"] == false {
                    out.say = Some(("Las reglas cambiaron mientras tanto: vuelve a mirar la sugerencia".into(), true));
                } else {
                    self.suggestions.retain(|s| s.id != id);
                    out.say = Some((if accept { "Guardado en las Reglas".into() } else { "Sugerencia rechazada: no vuelve a salir".into() }, false));
                }
                // (accepted: the rules again, unless the person has edits of their own there)
                let edits = self.rules_changed();
                let mut then = vec![];
                if accept && !edits {
                    let mut c = call(What::Rules(p.clone()), Method::Get, "api/project/rules");
                    c.query = vec![("p", p.clone())];
                    then.push(c);
                }
                let mut c = call(What::Suggestions(p.clone()), Method::Get, "api/translate/suggestions");
                c.query = vec![("p", p)];
                then.push(c);
                out.then = then;
            }
            (What::SaveEscalado(_), Ok(_)) => self.settings_was = None,
            (What::SaveSettings(_), Ok(v)) => {
                self.settings_was = None;
                if let Ok(s) = serde_json::from_value(v) {
                    self.settings = Load::Ready(s);
                }
            }
        }
        out
    }
}

/// The library's list of fonts.
pub fn font_library_call() -> Call {
    call(What::FontLibrary, Method::Get, "api/fonts/library")
}

/// A font file's bytes up to the library (owners), into `folder` (none: the server's Subidas).
pub fn upload_font(folder: &str, name: &str, bytes: Vec<u8>) -> Call {
    let mut c = call(What::UploadFont(name.into()), Method::Post, "api/fonts/upload");
    c.query = vec![("name", name.to_string()), ("folder", folder.trim().to_string())];
    c.bytes = Some(bytes);
    c
}

/// A font file's bytes up to the library of the scan the person is on (any member who may use Capikoma there).
pub fn upload_scan_font(name: &str, bytes: Vec<u8>) -> Call {
    let mut c = call(What::UploadFont(name.into()), Method::Post, "api/fonts/scan");
    c.query = vec![("name", name.to_string())];
    c.bytes = Some(bytes);
    c
}

/// What an answer asks of the app.
#[derive(Debug, Default, PartialEq)]
pub struct Answer {
    pub say: Option<(String, bool)>,
    pub signed_out: bool,
    /// The account's name changed (to `Config::name`).
    pub me: bool,
    /// The account's picture changed: its address now (none: the initials).
    pub photo: Option<Option<String>>,
    /// Calls to make next.
    pub then: Vec<Call>,
}

fn load<T: serde::de::DeserializeOwned>(r: Res<Value>) -> Load<T> {
    match r {
        Ok(v) => serde_json::from_value(v).map(Load::Ready).unwrap_or_else(|e| {
            log::warn!("an answer that doesn't read: {e}");
            Load::Failed("La respuesta del servidor no se entiende. Prueba de nuevo.".into())
        }),
        Err(e) => Load::Failed(e.to_string()),
    }
}

/// The works a member opens, in a few words (the web's worksWord).
pub fn works_word(p: &Option<Vec<String>>, title: impl Fn(&str) -> String) -> String {
    match p {
        None => "Todas las obras".into(),
        Some(l) if l.len() == 1 => title(&l[0]),
        Some(l) => format!("{} obras", l.len()),
    }
}

/// The message a person pastes in their own agent (Claude Code, DeepSeek, GPT, any other): one for every model, the owner's
/// (tried 8 times with new agents on Fire Punch c007 p167: 4 minutes a page to 2:12). `server` the app's server, the job
/// the app knows (the works `titles`, the chapter and page open, `at`). It holds no secret, so it's safe anywhere.
pub fn agent_prompt(server: &str, titles: &[String], at: Option<(&str, &str)>) -> String {
    let base = server.trim_end_matches('/');
    let api = format!("{base}/agent/v1");
    let works = match titles {
        [] => String::new(),
        [one] => format!("work «{one}»"),
        many => format!("works {}", many.iter().map(|t| format!("«{t}»")).collect::<Vec<_>>().join(", ")),
    };
    let here = at.map_or(String::new(), |(ch, pg)| format!("chapter {ch}, page {pg} open"));
    let job = [works, here].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(", ");
    let job = if job.is_empty() { String::new() } else { format!("Job: {job}.\n") };
    format!(
        "Capikoma letterer. Reply Spanish, short.
{job}API+guide: {api}/ . Skill: {api}/skill.md (install if you use skills).
Auth header: curl -H @\"$HOME/.config/capikoma/auth\". Never show token. Missing: ask me (Capikoma > Configuración > API para agentes > token, Letrista perms), wait.
Need: work, chapter, pages, part (tipeo/limpieza/todo), langs, mode. Missing: ask once. Have all: start.
Speed: max 1 min/page. Think little. Batch calls.
Per page: open link + &breve=1; send its block 0 (one call: script all langs + find_text + clean + type_auto + replicate + langs_sheet), then fixes, done. Never page_auto. langs_sheet \"held\" = fix all now (fix_all), then done. Style edits: all langs. No text to do? done.
Guion: pin every entry to its item (\"3| TEXTO: ...\"); same pins in all langs; EN = raw's English (unsure_words: read raw); one entry per balloon lobe; never drop words to fit; keep raw's deliberate misspellings; raw line breaks and punctuation (?! = ¿¡…!?); *italic* **bold** like raw.
Quality: centered, raw size, inside balloon, no border touch. Color/outline like raw. Every SFX/sign translated (ES/PT own onomatopoeia, e.g. BLAM=PAM), styled like raw (keep type_auto SFX font, it follows the owner palette; raw angle, raw stagger). Clean never hurts art. Review warning: zoom that crop and fix; never dismiss unseen.
Free tools only. No upscale, no paid AI (&do=). 403: ask perm. 503 updating: wait, same call.
Page end: review verdict, yours, pending."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> Config {
        Config::new("http://x/capikoma/", Some("sbr".into()), false, "Ana".into())
    }

    fn rules_mut(c: &mut Config) -> &mut crate::rules::Rules {
        let Load::Ready(r) = &mut c.rules else { panic!("no rules") };
        r
    }

    #[test]
    fn the_gear_has_only_what_is_the_persons_and_each_section_asks_what_it_shows() {
        let names: Vec<_> = groups(true, false).iter().flat_map(|g| g.1.clone()).collect();
        assert_eq!(names, vec![Section::Account, Section::Prefs, Section::Pcs, Section::Agents, Section::Fonts, Section::Prompts], "no Telemetría or Créditos for anyone else; Tu scan with paid AI");
        let ops: Vec<_> = groups(true, true).iter().flat_map(|g| g.1.clone()).collect();
        assert!(ops.contains(&Section::Health) && ops.contains(&Section::Telemetry) && ops.contains(&Section::Credits));
        assert!(!groups(false, true).iter().flat_map(|g| g.1.clone()).any(|s| s == Section::Credits), "Créditos only with paid AI");
        assert!(WORK_SECTIONS.iter().all(|s| s.of_work()) && !names.iter().any(|s| s.of_work()), "the two are apart");
        let mut c = cfg();
        let r = c.go(Section::Rules);
        assert_eq!((r[0].path.as_str(), r[0].query.clone()), ("api/project/rules", vec![("p", "sbr".to_string())]));
        assert_eq!(c.go(Section::Credits)[0].path, "api/credits/all");
        let pcs = c.go(Section::Pcs);
        assert_eq!((pcs[0].what.clone(), pcs[1].what.clone()), (What::GpuTokens, What::Gpu));
        assert_eq!(c.go(Section::Agents)[0].what, What::Live);
        assert_eq!(c.go(Section::Telemetry)[0].what, What::Telemetry);
    }

    #[test]
    fn the_account_is_renamed_and_signs_out_everywhere() {
        let mut c = cfg();
        c.name = "  ".into();
        assert!(c.save_name().is_err());
        c.name = "Ana María".into();
        assert_eq!(c.save_name().unwrap()[0].body, Some(json!({"username": "Ana María"})));
        let a = c.answer(What::Name, Ok(json!({"username": "Ana María"})));
        assert!(a.me && a.say.is_none(), "the name on the screen says it");
        c.sign_out_all();
        assert!(c.answer(What::SignOutAll, Ok(json!({"ok": true}))).signed_out);
        let e = ApiError { status: 400, error: "el nombre no puede quedar vacío".into(), left: 0 };
        assert!(c.answer(What::Name, Err(e)).say.unwrap().1, "an error said as one");
    }

    #[test]
    fn a_workers_task_is_said_in_words() {
        assert_eq!(doing_es("u12").0, "Escalando");
        assert_eq!(doing_es("busy").0, "Ocupado");
        let (what, at) = doing_es("r:sbr/vol1/c 2/p003#1,2");
        assert_eq!((what.as_str(), at), ("Manga LaMa, 2 fragmentos", Some(("sbr".to_string(), "vol1/c 2 / p003".to_string()))));
        assert_eq!(doing_es("otra cosa").0, "otra cosa");
        let a = LiveAgent { last: 1_000_000, ..Default::default() };
        assert_eq!((a.state_es(1_000_000 + 1000), a.state_es(1_000_000 + WORKING_MS)), ("Trabajando", "Conectado, sin actividad"));
        assert_eq!(LiveAgent { paused: true, ..a.clone() }.state_es(0), "En pausa");
        assert_eq!(LiveAgent { stopped: true, paused: true, ..a }.state_es(0), "Detenido");
    }

    #[test]
    fn live_sections_ask_again_every_little_while_only_while_open() {
        let mut c = cfg();
        let t = web_time::Instant::now();
        assert!(c.poll(t).is_empty(), "Cuenta follows nothing");
        c.go(Section::Pcs);
        assert!(c.poll(t).is_empty() || c.polled.is_some());
        let later = c.polled.unwrap() + POLL_EVERY;
        assert_eq!(c.poll(later)[0].what, What::Gpu);
        assert!(c.poll(later).is_empty(), "once");
        c.go(Section::Agents);
        assert_eq!(c.poll(c.polled.unwrap() + POLL_EVERY)[0].what, What::Live, "who is at work, for anyone");
    }

    #[test]
    fn a_works_fonts_are_saved_as_the_web_saves_them_and_a_bad_one_is_said() {
        let mut c = cfg();
        c.fonts = Load::Ready(vec![
            LibFont { file: "a/Uno.ttf".into(), ..Default::default() },
            LibFont { file: "Dos.OTF".into(), tags: vec!["gritos".into()], ..Default::default() },
        ]);
        assert_eq!((font_name("a/b/Uno Dos.TTF"), font_name("x.woff")), ("Uno Dos", "x.woff"));
        let l = c.fonts.ready().unwrap();
        assert_eq!((fonts_matching(l, "uno", "").len(), fonts_matching(l, "", "gritos").len(), fonts_matching(l, "uno", "gritos").len()), (1, 1, 0));
        // (the same tags typed: no call)
        c.busy = None;
        c.tag_edit.insert("Dos.OTF".into(), " GRITOS ".into());
        assert!(c.save_tags("Dos.OTF").is_empty());
        c.tag_edit.insert("Dos.OTF".into(), "gritos, a mano".into());
        assert_eq!(c.save_tags("Dos.OTF")[0].body, Some(json!({"file": "Dos.OTF", "tags": ["gritos", "a mano"]})));
    }

    #[test]
    fn rules_being_edited_survive_other_sections_and_leaving_warns_once() {
        let mut c = cfg();
        c.go(Section::Rules);
        c.answer(What::Rules("sbr".into()), Ok(json!({"text": "obra: {titulo: A}\n", "rules": {"obra": {"titulo": "A"}}})));
        assert!(!c.holds_rules(), "nothing to lose");
        rules_mut(&mut c).form.as_mut().unwrap().titulo = "B".into();
        c.go(Section::Prefs);
        assert!(c.go(Section::Rules).is_empty() && c.rules_changed(), "not read over");
        assert!(c.holds_rules());
        assert!(!c.holds_rules(), "the second try leaves them");
    }

    #[test]
    fn rules_and_settings_follow_the_work_picked() {
        let mut c = cfg();
        c.go(Section::Rules);
        c.answer(What::Rules("sbr".into()), Ok(json!({"text": "obra:\n  titulo: SBR\n", "rules": {"obra": {"titulo": "SBR"}}})));
        assert!(!c.rules_changed());
        rules_mut(&mut c).file.push_str("# más\n");
        assert!(c.rules_changed());
        assert_eq!(c.save_rules()[0].body, Some(json!({"text": "obra:\n  titulo: SBR\n# más\n", "was": "obra:\n  titulo: SBR\n"})));
        let said = c.answer(What::SaveRules("sbr".into()), Ok(json!({"ok": false, "problems": [{"field": "archivo", "error": "YAML inválido"}]}))).say;
        assert_eq!(said, Some(("No se guardó: revisa el archivo.".into(), false)));
        assert!(c.rules_changed(), "the edit stays to be fixed");
        c.answer(What::SaveRules("sbr".into()), Ok(json!({"ok": true, "text": "obra:\n  titulo: SBR\n# más\n", "rules": {"obra": {"titulo": "SBR"}}})));
        assert!(!c.rules_changed());
        // (a late answer for another work is let go)
        c.work = Some("dn".into());
        c.answer(What::Settings("sbr".into()), Ok(json!({"agents": true})));
        assert_eq!(c.settings, Load::Idle);
        c.settings = Load::Ready(WorkSettings::default());
        let k = c.set_setting("agents", true);
        assert_eq!(k[0].body.as_ref().unwrap()["agents"], json!(true));
    }

    #[test]
    fn a_work_setting_shows_at_once_and_goes_back_if_refused() {
        let mut c = cfg();
        c.settings = Load::Ready(WorkSettings { paid_ai: true, ..WorkSettings::default() });
        // on screen before the server answers
        let k = c.set_setting("agents", true);
        assert_eq!(k.len(), 1);
        assert!(c.settings.ready().unwrap().agents, "the switch shows its new value at once");
        assert!(c.set_setting("paid_ai", false).is_empty(), "one at a time");
        assert!(c.settings.ready().unwrap().paid_ai, "a change not sent isn't shown either");
        let said = c.answer(What::SaveSettings("sbr".into()), Ok(json!({"paid_ai": true, "agents": true}))).say;
        assert_eq!(said, None, "saved: nothing to say");
        assert!(c.settings.ready().unwrap().agents);
        // refused: back as it was, and said plainly
        let e = crate::api::Escalado { of: crate::api::EscaladoOf::Raw, ..Default::default() };
        assert_eq!(c.set_escalado(e).len(), 1);
        assert_eq!(c.settings.ready().unwrap().escalado.of, crate::api::EscaladoOf::Raw);
        let err = ApiError { status: 403, error: "solo el dueño de la obra".into(), left: 0 };
        let said = c.answer(What::SaveEscalado("sbr".into()), Err(err)).say.unwrap();
        assert!(said.1 && said.0.starts_with("No se guardó el cambio, quedó como estaba"), "{said:?}");
        assert_eq!(c.settings.ready().unwrap().escalado.of, crate::api::EscaladoOf::No);
        assert!(c.settings.ready().unwrap().agents, "only the refused change went back");
        assert!(c.busy.is_none());
    }

    #[test]
    fn the_scans_prompts_save_capikomas_text_as_none_and_try_the_editors() {
        assert!(groups(true, false).iter().any(|g| g.1.contains(&Section::Prompts)), "Tu scan with paid AI");
        assert!(!groups(false, false).iter().any(|g| g.1.contains(&Section::Prompts)));
        let mut c = Config::new("https://x", None, true, String::new());
        assert_eq!(c.go(Section::Prompts)[0].path, "api/prompts");
        c.answer(What::Prompts, Ok(json!({"mode": "rapido", "prompts": {"traduccion": null}, "defaults": {"traduccion": "Traduce bien."}})));
        assert_eq!((c.prompt_text.as_str(), c.prompt_is_default(), c.prompts_changed()), ("Traduce bien.", true, false));
        c.prompt_mode = "economico".into();
        assert!(c.prompts_changed());
        assert_eq!(c.save_prompts()[0].body.as_ref().unwrap()["prompts"]["traduccion"], Value::Null, "Capikoma's own: none");
        c.prompt_text = "Usa vosotros.".into();
        assert_eq!(c.save_prompts()[0].body.as_ref().unwrap()["prompts"]["traduccion"], "Usa vosotros.");
        let t = c.test_prompt(Some(b"png"));
        assert_eq!((t.path.as_str(), t.body.as_ref().unwrap()["prompt"].as_str(), t.body.as_ref().unwrap()["mode"].as_str()), ("api/prompts/test", Some("Usa vosotros."), Some("economico")));
        assert!(t.body.as_ref().unwrap()["image"].is_string());
        c.answer(What::TestPrompt, Ok(json!({"cancelled": true})));
        assert!(matches!(c.prompt_test, Load::Idle));
    }
    #[test]
    fn the_agents_message_is_one_for_all_with_the_job_and_no_secret() {
        let m = agent_prompt("http://x/capikoma/", &["Steel Ball Run".into()], Some(("t01", "p002")));
        assert!(m.starts_with("Capikoma letterer. Reply Spanish, short.\nJob: work «Steel Ball Run», chapter t01, page p002 open.\n"), "{m}");
        assert!(m.contains("http://x/capikoma/agent/v1/skill.md") && m.contains("&breve=1") && m.contains("block 0") && m.contains("*italic* **bold**"));
        assert!(!m.contains("k=") && !m.contains("va_") && !m.contains('—') && !m.contains("{api}"));
        assert!(!agent_prompt("http://x/capikoma", &[], None).contains("Job:"));
    }

}