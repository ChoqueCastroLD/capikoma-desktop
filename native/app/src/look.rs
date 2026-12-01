//! The look and the profile (Configuración › Preferencias): the theme chosen (Capikoma's own, one of Capishot's
//! built-in themes or one imported as a `.theme.capishot`) and the profiles, Capishot's `.proj.capishot` with a
//! `capikoma` section of the app's own preferences beside Capishot's (theme, shortcuts, workspace, preferences).
//!
//! The theme is kept the way Capishot keeps it (`interface.customThemes`, `interface.customTheme`, the appearance
//! mode and its dark or light theme): Capikoma's theme is a custom theme of Capishot's with the id `capikoma`, so
//! the canvas and a profile's `theme` section read the same choice. Kept per PC (no account endpoint holds it).

use eframe::egui;
use photocraft_engine::prefs::CustomTheme;
use photocraft_engine::{font_projects, theme_cmds};
use photocraft_ui_egui::theme::{ThemeKind, builtin_css, css};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::state::Prefs;
use crate::theme::{CAPIKOMA_CSS, CAPIKOMA_ID, Choice};

/// Capishot's sections a Capikoma profile carries besides the theme (the editor's own).
pub const CAPISHOT_SECTIONS: [&str; 3] = ["shortcuts", "workspace", "preferences"];
/// The section with Capikoma's own preferences.
pub const SECTION: &str = "capikoma";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    /// The theme in use: `capikoma`, a built-in's id (`pro`, `proLight`…) or an imported theme's id.
    pub theme: String,
    /// The themes imported on this PC.
    pub themes: Vec<CustomTheme>,
    /// The profiles kept on this PC, and the one in use (its name; empty: none, Capikoma's defaults).
    pub profiles: Vec<Profile>,
    pub profile: String,
    /// Capishot's sections of the profile in use (shortcuts, workspace, preferences): put in its editor at start.
    pub capishot: Map<String, Value>,
}

impl Default for Look {
    fn default() -> Self {
        Look { theme: CAPIKOMA_ID.into(), themes: vec![], profiles: vec![], profile: String::new(), capishot: Map::new() }
    }
}

/// A profile kept: its name and its sections (`theme`, Capishot's, `capikoma`), as in a `.proj.capishot`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    pub name: String,
    pub data: Map<String, Value>,
}

/// Capikoma's theme as one of Capishot's custom themes.
pub fn capikoma_theme() -> CustomTheme {
    CustomTheme { id: CAPIKOMA_ID.into(), name: "Capikoma".into(), css: CAPIKOMA_CSS.into(), ..Default::default() }
}

impl Look {
    /// Every theme on offer, Capikoma's first: (id, theme).
    pub fn choices(&self) -> Vec<(String, Choice)> {
        let mut out = vec![(CAPIKOMA_ID.to_string(), Choice::Capikoma)];
        out.extend(ThemeKind::ALL.iter().map(|k| (k.id().to_string(), Choice::Builtin(*k))));
        out.extend(self.themes.iter().map(|t| (t.id.clone(), Choice::Custom { id: t.id.clone(), name: t.name.clone(), css: t.css.clone() })));
        out
    }

    /// The theme in use (Capikoma's when its id is unknown: a theme deleted, a profile from another PC).
    pub fn choice(&self) -> Choice {
        self.choices().into_iter().find(|(id, _)| *id == self.theme).map(|(_, c)| c).unwrap_or(Choice::Capikoma)
    }

    /// The theme as Capishot's `theme` profile section: its preference paths and values.
    pub fn theme_section(&self) -> Value {
        let mut all = vec![capikoma_theme()];
        all.extend(self.themes.iter().cloned());
        let mut m = Map::new();
        m.insert("interface.customThemes".into(), serde_json::to_value(&all).unwrap_or(Value::Null));
        match self.choice() {
            Choice::Builtin(k) => {
                let dark = k.is_dark();
                m.insert("interface.customTheme".into(), json!(""));
                m.insert("interface.theme".into(), json!(k.id()));
                m.insert("interface.appearanceMode".into(), json!(if dark { "dark" } else { "light" }));
                m.insert((if dark { "interface.darkTheme" } else { "interface.lightTheme" }).into(), json!(k.id()));
            }
            Choice::Capikoma => {
                m.insert("interface.customTheme".into(), json!(CAPIKOMA_ID));
                m.insert("interface.appearanceMode".into(), json!("dark"));
            }
            Choice::Custom { id, .. } => {
                m.insert("interface.customTheme".into(), json!(id));
            }
        }
        Value::Object(m)
    }

    /// A `theme` section read (a profile's, Capishot's): its custom themes added (by id), the one it uses chosen.
    pub fn take_theme_section(&mut self, v: &Value) {
        let get = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or_default();
        if let Ok(list) = serde_json::from_value::<Vec<CustomTheme>>(v.get("interface.customThemes").cloned().unwrap_or(Value::Null)) {
            for t in list.into_iter().filter(|t| t.id != CAPIKOMA_ID && theme_cmds::check_css(&t.css).is_ok()) {
                match self.themes.iter_mut().find(|x| x.id == t.id) {
                    Some(x) => *x = t,
                    None => self.themes.push(t),
                }
            }
        }
        let custom = get("interface.customTheme");
        self.theme = if !custom.is_empty() {
            custom.to_string()
        } else {
            let mode = get("interface.appearanceMode");
            let slot = if mode == "light" { "interface.lightTheme" } else { "interface.darkTheme" };
            [get(slot), get("interface.theme")].into_iter().find_map(ThemeKind::from_name).map(|k| k.id().to_string()).unwrap_or_else(|| CAPIKOMA_ID.into())
        };
        if !self.choices().iter().any(|(id, _)| *id == self.theme) {
            self.theme = CAPIKOMA_ID.into();
        }
    }

    /// A `.theme.capishot` read with Capishot's own checks, added and chosen. -> its name and what its stylesheet
    /// had that Capishot skips (unknown properties, bad values), said once.
    pub fn import_theme(&mut self, bytes: &[u8]) -> Result<(String, Vec<String>), String> {
        let pkg = theme_cmds::import(bytes).map_err(|e| {
            log::warn!("theme import: {e}");
            "Ese archivo no es un tema de Capishot válido.".to_string()
        })?;
        let parsed = css::parse(&pkg.css);
        let mut warnings = pkg.warnings.clone();
        warnings.extend(parsed.warnings);
        let base: String = pkg.name.chars().filter(char::is_ascii_alphanumeric).take(24).collect::<String>().to_lowercase();
        let base = if base.is_empty() || base == CAPIKOMA_ID || ThemeKind::from_name(&base).is_some() { format!("tema{base}") } else { base };
        // (the same name again replaces that theme: a theme fixed and imported anew)
        let id = match self.themes.iter().find(|t| t.name == pkg.name) {
            Some(t) => t.id.clone(),
            None => (1..).map(|n| if n == 1 { base.clone() } else { format!("{base}{n}") }).find(|id| !self.themes.iter().any(|t| &t.id == id)).unwrap_or(base),
        };
        let t = CustomTheme { id: id.clone(), name: pkg.name.clone(), css: pkg.css, meta: pkg.meta, icon: String::new() };
        match self.themes.iter_mut().find(|x| x.id == id) {
            Some(x) => *x = t,
            None => self.themes.push(t),
        }
        self.theme = id;
        Ok((pkg.name, warnings))
    }

    /// Theme `id` as a `.theme.capishot`: (its file's name, the file).
    pub fn export_theme(&self, id: &str) -> Result<(String, Vec<u8>), String> {
        let (name, css) = match self.choices().into_iter().find(|(i, _)| i == id).map(|(_, c)| c) {
            Some(Choice::Capikoma) => ("Capikoma".to_string(), CAPIKOMA_CSS.to_string()),
            Some(Choice::Builtin(k)) => (k.label().to_string(), builtin_css(k).to_string()),
            Some(Choice::Custom { name, css, .. }) => (name, css),
            None => return Err("Ese tema ya no existe.".into()),
        };
        let pkg = theme_cmds::ThemePackage { name: name.clone(), css, ..Default::default() };
        let bytes = theme_cmds::export(&pkg).map_err(|e| {
            log::warn!("theme export: {e}");
            "No se pudo exportar el tema. Prueba de nuevo.".to_string()
        })?;
        Ok((format!("{}{}", file_name(&name), theme_cmds::EXTENSION), bytes))
    }

    /// An imported theme removed (Capikoma's theme back if it was in use).
    pub fn delete_theme(&mut self, id: &str) {
        self.themes.retain(|t| t.id != id);
        if self.theme == id {
            self.theme = CAPIKOMA_ID.into();
        }
    }

    /// The profile in use as its sections: the theme, Capishot's (`capishot`: captured from its editor now) and
    /// Capikoma's own.
    pub fn profile_data(&self, capishot: Map<String, Value>, prefs: &Prefs, window: Option<[f32; 2]>) -> Map<String, Value> {
        let mut data = capishot;
        data.insert("theme".into(), self.theme_section());
        data.insert(SECTION.into(), capikoma_section(prefs, window));
        data
    }

    /// A profile's sections taken: its theme, its Capishot sections kept for the editor, Capikoma's into `prefs`.
    /// -> the window's size it asks for.
    pub fn take_profile(&mut self, name: &str, data: &Map<String, Value>, prefs: &mut Prefs) -> Option<[f32; 2]> {
        if let Some(t) = data.get("theme") {
            self.take_theme_section(t);
        }
        self.capishot = data.iter().filter(|(k, _)| CAPISHOT_SECTIONS.contains(&k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect();
        self.profile = name.into();
        data.get(SECTION).and_then(|v| take_capikoma_section(v, prefs))
    }

    /// The profile `name` kept (replaced if it exists).
    pub fn keep_profile(&mut self, name: &str, data: Map<String, Value>) {
        match self.profiles.iter_mut().find(|p| p.name == name) {
            Some(p) => p.data = data,
            None => self.profiles.push(Profile { name: name.into(), data }),
        }
        self.profile = name.into();
    }

    /// Back to Capikoma's defaults: its theme, Capishot's editor as it comes, the app's own preferences. The
    /// profiles kept and the themes imported stay.
    pub fn reset(&mut self, prefs: &mut Prefs) {
        self.theme = CAPIKOMA_ID.into();
        self.capishot = Map::new();
        self.profile = String::new();
        let d = Prefs::default();
        (prefs.side, prefs.sort, prefs.grid, prefs.scale, prefs.install_on_quit, prefs.page_tab) =
            (d.side, d.sort, d.grid, d.scale, d.install_on_quit, d.page_tab);
        prefs.panes_stacked = d.panes_stacked;
    }
}

/// Capikoma's preferences a profile carries: the sidebar, the library's view and order, the size of everything, the
/// page's side panel (the step's or Agente), updates on closing and the window's size.
pub fn capikoma_section(p: &Prefs, window: Option<[f32; 2]>) -> Value {
    let mut v = json!({
        "sidebar": p.side,
        "libraryGrid": p.grid,
        "librarySort": p.sort,
        "scale": p.scale,
        "pagePanel": p.page_tab,
        "installOnQuit": p.install_on_quit,
    });
    if let Some([w, h]) = window {
        v["window"] = json!([w.round(), h.round()]);
    }
    v
}

/// A `capikoma` section into `prefs` (each value checked; what is missing or wrong stays). -> the window's size.
pub fn take_capikoma_section(v: &Value, p: &mut Prefs) -> Option<[f32; 2]> {
    if let Some(b) = v.get("sidebar").and_then(Value::as_bool) {
        p.side = b;
    }
    if let Some(b) = v.get("libraryGrid").and_then(Value::as_bool) {
        p.grid = b;
    }
    if let Some(s) = v.get("librarySort").and_then(|s| serde_json::from_value(s.clone()).ok()) {
        p.sort = s;
    }
    if let Some(s) = v.get("scale").and_then(Value::as_f64).map(|s| s as f32).filter(|s| crate::state::SCALES.iter().any(|x| (x - s).abs() < 0.001)) {
        p.scale = s;
    }
    if let Some(t) = v.get("pagePanel").and_then(|s| serde_json::from_value(s.clone()).ok()) {
        p.page_tab = t;
    }
    if let Some(b) = v.get("installOnQuit").and_then(Value::as_bool) {
        p.install_on_quit = b;
    }
    let w = v.get("window").and_then(Value::as_array)?;
    let (w, h) = (w.first()?.as_f64()? as f32, w.get(1)?.as_f64()? as f32);
    ((640.0..=10000.0).contains(&w) && (480.0..=10000.0).contains(&h)).then_some([w, h])
}

/// A profile as a `.proj.capishot` (Capishot's own packing; no font files): (its file's name, the file).
pub fn export_profile(name: &str, data: Map<String, Value>) -> Result<(String, Vec<u8>), String> {
    let out = font_projects::export(&font_projects::Pack { name: name.into(), profile: data, ..Default::default() }).map_err(|e| {
        log::warn!("profile export: {e}");
        "No se pudo exportar el perfil. Prueba de nuevo.".to_string()
    })?;
    Ok((format!("{}{}", file_name(name), font_projects::EXTENSION), out.bytes))
}

/// A `.proj.capishot` (or `.capiproj`) read with Capishot's checks: its name and sections.
pub fn import_profile(bytes: &[u8]) -> Result<(String, Map<String, Value>), String> {
    let imp = font_projects::import(bytes).map_err(|e| {
        log::warn!("profile import: {e}");
        "Ese archivo no es un perfil de Capishot válido.".to_string()
    })?;
    if imp.profile.is_empty() {
        return Err("Ese archivo no trae un perfil: es un proyecto de fuentes.".into());
    }
    Ok((imp.name, imp.profile))
}

/// A name as a file's: letters, digits, spaces and dashes.
pub(crate) fn file_name(name: &str) -> String {
    let f: String = name.chars().map(|c| if c.is_alphanumeric() || c == ' ' || c == '-' { c } else { '_' }).collect();
    let f = f.trim().to_string();
    if f.is_empty() { "Capikoma".into() } else { f }
}

// ---- in the app

/// A file picked or saved for Preferencias, arriving from its dialog.
pub enum Filed {
    Theme(Result<(String, Vec<u8>), String>),
    Profile(Result<(String, Vec<u8>), String>),
    /// Saved: (what, where or why not).
    Saved(&'static str, Result<String, String>),
}

/// Capishot's sections (shortcuts, workspace, preferences) as a new editor has them.
fn editor_defaults() -> &'static Map<String, Value> {
    static D: std::sync::OnceLock<Map<String, Value>> = std::sync::OnceLock::new();
    D.get_or_init(|| {
        let mut s = photocraft_engine::Session::new();
        s.execute("profile.capture", json!({"sections": CAPISHOT_SECTIONS})).ok().and_then(|v| v.as_object().cloned()).unwrap_or_default()
    })
}

impl Look {
    /// The look kept on this PC (Capikoma's theme the first time).
    pub fn kept() -> Look {
        crate::platform::load_kept("look", "capikoma").and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default()
    }
}

impl crate::app::CapikomaApp {
    /// The look in use applied everywhere: the app's palette and fonts, and the theme and the profile's sections in
    /// Capishot's editor (its canvas reads the same theme).
    pub fn use_look(&mut self, ctx: &egui::Context) {
        if crate::theme::apply(ctx, &self.look.choice()) {
            self.fonts.dirty = true;
        }
        // (Capishot's sections as they come first: a section the profile lacks doesn't keep the last one's)
        let mut profile = editor_defaults().clone();
        profile.extend(self.look.capishot.clone());
        profile.insert("theme".into(), self.look.theme_section());
        if let Err(e) = self.editor.cap.host.execute("profile.apply", json!({"profile": Value::Object(profile)})) {
            log::warn!("the profile didn't go into Capishot's editor: {e}");
        }
    }

    fn keep_look(&self) {
        if let Ok(j) = serde_json::to_string(&self.look) {
            crate::platform::save_kept("look", "capikoma", &j);
        }
    }

    /// Theme `id` chosen: the whole app and the canvas take it now, and this PC keeps it.
    pub fn set_theme(&mut self, ctx: &egui::Context, id: &str) {
        self.look.theme = id.into();
        self.use_look(ctx);
        self.keep_look();
    }

    pub fn delete_theme(&mut self, ctx: &egui::Context, id: &str) {
        self.look.delete_theme(id);
        self.use_look(ctx);
        self.keep_look();
        self.state.toast("Tema eliminado", false);
    }

    pub fn pick_theme(&self) {
        let tx = self.filed_tx.clone();
        crate::platform::spawn(async move {
            if let Some(r) = crate::platform::pick_one("Importar un tema", "Tema de Capishot", &["capishot"]).await {
                let _ = tx.send(Filed::Theme(r));
            }
        });
    }

    pub fn export_theme(&mut self, id: &str) {
        match self.look.export_theme(id) {
            Ok((name, bytes)) => self.save_file("El tema", name, bytes),
            Err(e) => self.state.toast(e, true),
        }
    }

    pub fn pick_profile(&self) {
        let tx = self.filed_tx.clone();
        crate::platform::spawn(async move {
            if let Some(r) = crate::platform::pick_one("Importar un perfil", "Perfil de Capishot", &["capishot", "capiproj"]).await {
                let _ = tx.send(Filed::Profile(r));
            }
        });
    }

    /// The profile in use now (the theme, Capishot's editor as it is, the app's preferences and its window).
    fn profile_now(&mut self, ctx: &egui::Context) -> Map<String, Value> {
        let capishot = self.editor.cap.host.execute("profile.capture", json!({"sections": CAPISHOT_SECTIONS})).ok();
        let capishot = capishot.and_then(|v| v.as_object().cloned()).unwrap_or_default();
        let window = ctx.input(|i| i.viewport().inner_rect).map(|r| [r.width() * ctx.zoom_factor(), r.height() * ctx.zoom_factor()]);
        self.look.profile_data(capishot, &self.state.prefs, window)
    }

    pub fn export_profile(&mut self, ctx: &egui::Context) {
        let name = if self.look.profile.is_empty() { "Capikoma".to_string() } else { self.look.profile.clone() };
        let data = self.profile_now(ctx);
        match export_profile(&name, data) {
            Ok((file, bytes)) => self.save_file("El perfil", file, bytes),
            Err(e) => self.state.toast(e, true),
        }
    }

    /// The profile in use kept on this PC as `name` (Guardar como perfil).
    pub fn save_profile(&mut self, ctx: &egui::Context, name: &str) {
        let name = name.trim();
        if name.is_empty() {
            return self.state.toast("Ponle un nombre al perfil.", true);
        }
        let data = self.profile_now(ctx);
        self.look.keep_profile(name, data);
        self.keep_look();
        self.state.toast(format!("Perfil {name} guardado en esta PC"), false);
    }

    /// Profile `name` (kept on this PC) in use: its theme, the editor's sections, the app's preferences, its window.
    pub fn switch_profile(&mut self, ctx: &egui::Context, name: &str) {
        let Some(p) = self.look.profiles.iter().find(|p| p.name == name).cloned() else { return };
        self.take_profile(ctx, &p.name, &p.data);
        self.state.toast(format!("Perfil {name} en uso"), false);
    }

    pub fn delete_profile(&mut self, name: &str) {
        self.look.profiles.retain(|p| p.name != name);
        if self.look.profile == name {
            self.look.profile.clear();
        }
        self.keep_look();
    }

    fn take_profile(&mut self, ctx: &egui::Context, name: &str, data: &Map<String, Value>) {
        let window = self.look.take_profile(name, data, &mut self.state.prefs);
        self.use_look(ctx);
        if let Some([w, h]) = window {
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(w, h) / ctx.zoom_factor()));
        }
        self.keep_look();
        self.run(ctx, vec![crate::state::Cmd::KeepPrefs]);
    }

    /// Restablecer: Capikoma's theme, Capishot's editor as it comes and the app's preferences by default.
    pub fn reset_look(&mut self, ctx: &egui::Context) {
        self.look.reset(&mut self.state.prefs);
        self.use_look(ctx);
        self.keep_look();
        self.run(ctx, vec![crate::state::Cmd::KeepPrefs]);
        self.state.toast("Apariencia y preferencias como vienen en Capikoma", false);
    }

    fn save_file(&mut self, what: &'static str, name: String, bytes: Vec<u8>) {
        let tx = self.filed_tx.clone();
        crate::platform::spawn(async move {
            if let Some(r) = crate::platform::save_as("Exportar", &name, bytes).await {
                let _ = tx.send(Filed::Saved(what, r));
            }
        });
    }

    pub fn filed(&mut self, ctx: &egui::Context, f: Filed) {
        match f {
            Filed::Theme(Ok((_, bytes))) => match self.look.import_theme(&bytes) {
                Ok((name, warnings)) => {
                    self.use_look(ctx);
                    self.keep_look();
                    let skipped = if warnings.is_empty() { String::new() } else { format!(" ({} líneas que Capishot no usa)", warnings.len()) };
                    self.state.toast(format!("Tema {name} importado y en uso{skipped}"), false);
                }
                Err(e) => self.state.toast(e, true),
            },
            Filed::Profile(Ok((_, bytes))) => match import_profile(&bytes) {
                Ok((name, data)) => {
                    self.look.keep_profile(&name, data.clone());
                    self.take_profile(ctx, &name, &data);
                    self.state.toast(format!("Perfil {name} importado y en uso"), false);
                }
                Err(e) => self.state.toast(e, true),
            },
            Filed::Theme(Err(e)) | Filed::Profile(Err(e)) => {
                log::warn!("reading a file: {e}");
                self.state.toast("No se pudo leer el archivo. Elige uno exportado desde Capikoma.", true);
            }
            Filed::Saved(what, Ok(path)) => self.state.toast(format!("{what} se guardó en {path}"), false),
            Filed::Saved(_, Err(e)) => self.state.toast(e, true),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{Palette, contrast};

    /// Every theme on offer read into Capikoma's palette: each surface from its token, and every colour that carries
    /// words readable on the grounds it is drawn on.
    #[test]
    fn every_theme_maps_and_reads() {
        let look = Look::default();
        let choices = look.choices();
        assert_eq!(choices.len(), 1 + ThemeKind::ALL.len());
        for (id, c) in &choices {
            let t = c.tokens();
            let p = Palette::of(&t, c.face());
            assert_eq!(p.dark, t.dark(), "{id}");
            assert_eq!(p.radius as f32, t.radius.round(), "{id}: the corners are the theme's");
            assert!(p.scale > 0.8 && p.scale <= 1.0, "{id}: the type scale follows --font-body ({})", p.scale);
            for (what, fg, min) in [
                ("text", p.text, 7.0),
                ("muted", p.muted, 4.5),
                ("err", p.err, 4.5),
                ("accent", p.accent, 3.0),
                ("ok", p.ok, 3.0),
                ("stale", p.stale, 3.0),
                ("focus", p.focus, 3.0),
                ("name_hover", p.name_hover, 4.5),
            ] {
                for (ground, g) in [("bg", p.bg), ("panel", p.panel), ("panel2", p.panel2)] {
                    let c = contrast(fg, g);
                    assert!(c >= min - 0.01, "{id}: {what} on {ground} reads at {c:.2} (needs {min})");
                }
            }
            for (ground, g) in [("raise", p.raise), ("raise2", p.raise2)] {
                assert!(contrast(p.text, g) >= 4.5, "{id}: text on {ground}");
            }
            assert!(contrast(p.on_accent, p.accent_fill) >= 4.5, "{id}: a primary button's words");
            assert!(contrast(p.on_accent, p.accent_fill_hi) >= 3.0, "{id}: a primary button's words under the pointer");
            assert!(contrast(p.line, p.panel) >= 1.1 && contrast(p.line2, p.panel2) >= 1.15, "{id}: lines show");
            assert!(p.panel2 != p.raise && p.raise != p.raise2 || t.hover == t.pressed, "{id}: hover and pressed differ");
        }
    }

    /// Capikoma's theme file gives exactly web/styles.css's colours and type (its own look, unchanged).
    #[test]
    fn capikoma_theme_is_the_web_look() {
        let parsed = css::parse(CAPIKOMA_CSS);
        assert!(parsed.warnings.is_empty(), "Capishot reads every line: {:?}", parsed.warnings);
        let p = Palette::capikoma();
        use eframe::egui::Color32 as C;
        assert_eq!(p.bg, C::from_rgb(0x11, 0x12, 0x15));
        assert_eq!(p.panel, C::from_rgb(0x17, 0x18, 0x1c));
        assert_eq!(p.panel2, C::from_rgb(0x1d, 0x1f, 0x24));
        assert_eq!(p.raise, C::from_rgb(0x25, 0x27, 0x2e));
        assert_eq!(p.raise2, C::from_rgb(0x2d, 0x30, 0x38));
        assert_eq!(p.text, C::from_rgb(0xec, 0xeb, 0xe7));
        assert_eq!(p.muted, C::from_rgb(0x8d, 0x90, 0x99));
        assert_eq!(p.accent, C::from_rgb(0xff, 0x4f, 0xa3));
        assert_eq!(p.accent_fill, C::from_rgb(0xd6, 0x28, 0x7a));
        assert_eq!(p.err, C::from_rgb(0xef, 0x53, 0x50));
        assert_eq!(p.stale, C::from_rgb(0xe0, 0xa9, 0x2e));
        assert_eq!(p.focus, C::from_rgb(0xff, 0x7d, 0xbc));
        assert_eq!(p.name_hover, C::from_rgb(0xff, 0xb0, 0x8f));
        assert_eq!(p.on_accent, C::WHITE);
        assert_eq!(p.scale, 1.0);
        assert_eq!(p.radius, 8);
        assert_eq!(p.face, crate::theme::Face::Brand);
    }

    /// The theme as Capishot's `theme` section and back, for each kind of choice; Capishot's own session takes it.
    #[test]
    fn theme_section_round_trip() {
        let mut look = Look::default();
        let (name, warnings) = look.import_theme(&look.export_theme("softDark").unwrap().1).unwrap();
        assert_eq!(name, "Soft Dark");
        assert!(warnings.is_empty(), "{warnings:?}");
        let imported = look.theme.clone();
        assert!(matches!(look.choice(), Choice::Custom { .. }));
        for id in [CAPIKOMA_ID, "pro", "proLight", "adwaita", imported.as_str()] {
            look.theme = id.into();
            let sec = look.theme_section();
            let mut back = Look::default();
            back.take_theme_section(&sec);
            assert_eq!(back.theme, id);
            assert_eq!(back.themes, look.themes);
            // Capishot's session takes the section and resolves the same theme
            let mut s = photocraft_engine::Session::new();
            s.execute("profile.apply", json!({"profile": {"theme": sec}})).unwrap();
            let captured = s.execute("profile.capture", json!({"sections": ["theme"]})).unwrap();
            let mut again = Look::default();
            again.take_theme_section(&captured["theme"]);
            assert_eq!(again.theme, id, "through Capishot's session");
        }
        // a broken file is refused with Capishot's reason
        assert!(look.import_theme(b"not a zip").unwrap_err().starts_with("Ese archivo no es un tema de Capishot"));
        look.delete_theme(&imported);
        assert_eq!(look.theme, CAPIKOMA_ID);
    }

    /// A profile: the theme, Capishot's sections and Capikoma's own in one `.proj.capishot`, and back.
    #[test]
    fn profile_round_trip() {
        let mut look = Look { theme: "proLight".into(), ..Default::default() };
        let mut prefs = Prefs { side: false, grid: false, scale: 1.25, page_tab: crate::pagestate::Side::Agent, ..Default::default() };
        let mut s = photocraft_engine::Session::new();
        s.execute("prefs.set", json!({"path": "general.zoomWithScrollWheel", "value": true})).unwrap();
        let capishot = s.execute("profile.capture", json!({"sections": CAPISHOT_SECTIONS})).unwrap();
        let data = look.profile_data(capishot.as_object().unwrap().clone(), &prefs, Some([1280.0, 800.0]));
        let (file, bytes) = export_profile("Mi estudio", data).unwrap();
        assert_eq!(file, "Mi estudio.proj.capishot");

        let (name, data) = import_profile(&bytes).unwrap();
        assert_eq!(name, "Mi estudio");
        let (mut look2, mut prefs2) = (Look::default(), Prefs::default());
        let win = look2.take_profile(&name, &data, &mut prefs2);
        assert_eq!(win, Some([1280.0, 800.0]));
        assert_eq!(look2.theme, "proLight");
        assert_eq!((prefs2.side, prefs2.grid, prefs2.scale, prefs2.page_tab), (false, false, 1.25, crate::pagestate::Side::Agent));
        assert_eq!(look2.profile, "Mi estudio");
        // Capishot's sections go to a new editor as they were
        let mut t = photocraft_engine::Session::new();
        t.execute("profile.apply", json!({"profile": Value::Object(look2.capishot.clone())})).unwrap();
        assert_eq!(t.prefs_value()["general"]["zoomWithScrollWheel"], true);
        // Capishot itself reads the file and leaves Capikoma's section alone
        let mut u = photocraft_engine::Session::new();
        let b64 = {
            use base64::Engine;
            base64::engine::general_purpose::STANDARD.encode(&bytes)
        };
        let r = u.execute("profile.import", json!({ "data": b64 })).unwrap();
        assert!(r["ignored"].as_array().unwrap().iter().any(|x| x == SECTION));

        look.keep_profile("Mi estudio", data.clone());
        look.reset(&mut prefs);
        assert_eq!((look.theme.as_str(), prefs.side, prefs.scale), (CAPIKOMA_ID, true, 1.0));
        assert_eq!(look.profiles.len(), 1, "reset keeps the profiles");
        // a font project without a profile is not a profile
        let fp = font_projects::export(&font_projects::Pack { name: "F".into(), ..Default::default() }).unwrap();
        assert!(import_profile(&fp.bytes).is_err());
    }
}
