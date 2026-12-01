//! Capikoma's look: the web's dark theme (web/styles.css) with its GTA VI accents, the brand type (Bricolage
//! Grotesque) and the few widgets every screen shares (buttons, button groups, icon buttons, fields with their error
//! line kept in place).

use std::cell::Cell;

use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, RichText, Stroke, TextStyle, Vec2};
use photocraft_ui_egui::theme::{ThemeKind, Tokens, css};

/// Capikoma's own theme in Capishot's format (`--base: studio` and every colour of web/styles.css): the default.
pub const CAPIKOMA_CSS: &str = include_str!("../assets/capikoma.theme.css");
/// Its id among the themes (a custom theme of Capishot's that every Capikoma has).
pub const CAPIKOMA_ID: &str = "capikoma";

/// The body size Capikoma's type scale is drawn for: a theme's `--font-body` scales the whole scale.
const BODY: f32 = 13.5;

/// The face the screens are written in: Bricolage Grotesque (the brand, Capikoma's theme) or Inter (Capishot's).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Face {
    Brand,
    Inter,
}

/// The colours, sizes and face Capikoma draws with, read from the active Capishot theme's tokens ([`Palette::of`]).
/// Every screen reads them through [`bg`], [`text`], [`fs_md`]… so a theme changes the whole app at once.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Palette {
    /// The screens' ground (--dock).
    pub bg: Color32,
    /// Panels: the sidebar, Configuración's sections, dialogs (--card).
    pub panel: Color32,
    /// Fields and the ground of controls (--field).
    pub panel2: Color32,
    /// A control under the pointer (--hover) and pressed or chosen (--pressed).
    pub raise: Color32,
    pub raise2: Color32,
    /// Lines between rows (--separator) and around controls (--field-border).
    pub line: Color32,
    pub line2: Color32,
    pub text: Color32,
    /// What reads second (--text-dim, made readable on the ground).
    pub muted: Color32,
    /// Links and the accent's marks (--accent, readable on the ground).
    pub accent: Color32,
    /// Primary buttons (--primary-bg) under the pointer and pressed, and their words (--primary-text).
    pub accent_fill: Color32,
    pub accent_fill_hi: Color32,
    pub accent_fill_down: Color32,
    pub on_accent: Color32,
    /// The keyboard's focus ring (--accent-border, opaque).
    pub focus: Color32,
    /// A work's name under the pointer (--accent-text).
    pub name_hover: Color32,
    /// Done, waiting and failed (green; --warning; --danger), each readable on the ground.
    pub ok: Color32,
    pub stale: Color32,
    pub err: Color32,
    /// A danger button under the pointer and pressed (--danger as a fill).
    pub err_hi: Color32,
    pub err_down: Color32,
    /// The progress stages up to date and with a PSD (blue and purple, for a dark or a light ground).
    pub st_ok: Color32,
    pub st_psd: Color32,
    pub dark: bool,
    /// The type scale's factor (--font-body over Capikoma's 13.5).
    pub scale: f32,
    /// The corner radius (--radius).
    pub radius: u8,
    pub face: Face,
}

thread_local! {
    static PALETTE: Cell<Palette> = Cell::new(Palette::capikoma());
    /// The theme's own tokens, for Capishot's canvas and its whole interface (`host_theme`).
    static TOKENS: std::cell::RefCell<Option<Tokens>> = const { std::cell::RefCell::new(None) };
}

/// The palette in use (the UI thread's).
pub fn palette() -> Palette {
    PALETTE.with(Cell::get)
}

fn set_palette(p: Palette) {
    PALETTE.with(|c| c.set(p));
}

pub fn bg() -> Color32 {
    palette().bg
}
pub fn panel() -> Color32 {
    palette().panel
}
pub fn panel2() -> Color32 {
    palette().panel2
}
pub fn raise() -> Color32 {
    palette().raise
}
pub fn raise2() -> Color32 {
    palette().raise2
}
pub fn line() -> Color32 {
    palette().line
}
pub fn line2() -> Color32 {
    palette().line2
}
pub fn text() -> Color32 {
    palette().text
}
pub fn muted() -> Color32 {
    palette().muted
}
pub fn accent() -> Color32 {
    palette().accent
}
pub fn accent_fill() -> Color32 {
    palette().accent_fill
}
pub fn ok() -> Color32 {
    palette().ok
}
pub fn stale() -> Color32 {
    palette().stale
}
pub fn err() -> Color32 {
    palette().err
}
/// The ring a button shows when the keyboard is on it (styles.css :focus-visible: --accent-r, 2 px, offset 2 px).
pub fn focus() -> Color32 {
    palette().focus
}
/// A work's name under the pointer (styles.css .wk-name a:hover).
pub fn name_hover() -> Color32 {
    palette().name_hover
}

/// The type scale (styles.css --fs-*), times the theme's.
pub fn fs_xs() -> f32 {
    11.0 * palette().scale
}
pub fn fs_sm() -> f32 {
    12.0 * palette().scale
}
pub fn fs_md() -> f32 {
    13.5 * palette().scale
}
pub fn fs_lg() -> f32 {
    15.0 * palette().scale
}
pub fn fs_xl() -> f32 {
    18.0 * palette().scale
}
pub fn fs_2xl() -> f32 {
    24.0 * palette().scale
}

/// Control heights (--h, --h-sm): the same in every theme, so no screen's layout moves with it.
pub const H: f32 = 30.0;
/// The corner radius (--r): the theme's.
pub fn radius() -> u8 {
    palette().radius
}

/// WCAG's contrast ratio of two opaque colours (1 to 21).
pub fn contrast(a: Color32, b: Color32) -> f32 {
    fn lum(c: Color32) -> f32 {
        let f = |v: u8| {
            let v = v as f32 / 255.0;
            if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
    }
    let (x, y) = (lum(a), lum(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// `a` towards `b` by `t` (0 to 1), opaque.
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

/// `c` laid on `ground` (a token with alpha, as the theme draws it there).
fn over(c: Color32, ground: Color32) -> Color32 {
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    mix(ground, Color32::from_rgb(r, g, b), a as f32 / 255.0)
}

/// `fg`, moved towards black or white (whichever the ground is far from) until it reads at `min` on every `grounds`:
/// a theme's colour kept where it is readable, nudged where it isn't (a low-contrast theme's dim text, a yellow on
/// white).
pub fn readable(fg: Color32, grounds: &[Color32], min: f32) -> Color32 {
    let worst = |c: Color32| grounds.iter().map(|g| contrast(c, *g)).fold(f32::MAX, f32::min);
    if worst(fg) >= min {
        return fg;
    }
    let lum = |c: Color32| contrast(c, Color32::BLACK);
    let towards = if grounds.iter().map(|g| lum(*g)).sum::<f32>() / grounds.len().max(1) as f32 > 4.6 { Color32::BLACK } else { Color32::WHITE };
    (1..=20).map(|i| mix(fg, towards, i as f32 / 20.0)).find(|c| worst(*c) >= min).unwrap_or(towards)
}

impl Palette {
    /// Capikoma's own theme: what the app looks like before any choice.
    pub fn capikoma() -> Palette {
        Palette::of(&capikoma_tokens(), Face::Brand)
    }

    /// The palette a theme's tokens give: each colour from its token (Capishot's names: dock, card, field, hover,
    /// pressed, separator, field-border, text, text-dim, accent, primary-bg…), the ones Capishot has no token for
    /// (done, the stages) as fixed hues for a dark or a light ground, and every colour that carries words made
    /// readable on the grounds it is drawn on.
    pub fn of(t: &Tokens, face: Face) -> Palette {
        let dark = t.dark();
        let bg = over(t.dock, t.chrome);
        let panel = over(t.card, bg);
        let panel2 = over(t.field, panel);
        let raise = over(t.hover, panel2);
        let raise2 = over(t.pressed, raise);
        let grounds = [bg, panel, panel2];
        // (a separator the colour of the panels, as Pro's, still shows a line)
        let mut line = over(t.separator, panel);
        if contrast(line, panel) < 1.12 {
            line = mix(panel, over(t.field_border, panel), 0.6);
        }
        let mut line2 = over(t.field_border, panel2);
        if contrast(line2, panel2) < 1.2 {
            line2 = mix(panel2, if dark { Color32::WHITE } else { Color32::BLACK }, 0.18);
        }
        let text = readable(over(t.text, bg), &[bg, panel, panel2, raise, raise2], 7.0);
        let muted = readable(over(t.text_dim, bg), &grounds, 4.5);
        let accent = readable(over(t.accent, bg), &grounds, 3.0);
        let accent_fill = over(t.primary_bg, panel2);
        let accent_fill_hi = mix(accent_fill, Color32::BLACK, 0.1);
        let accent_fill_down = mix(accent_fill, Color32::BLACK, 0.22);
        let on = over(t.primary_text, accent_fill);
        let on_accent = if contrast(on, accent_fill_hi).min(contrast(on, accent_fill)) >= 4.5 {
            on
        } else if contrast(Color32::WHITE, accent_fill_hi) >= contrast(Color32::BLACK, accent_fill) {
            Color32::WHITE
        } else {
            Color32::BLACK
        };
        let focus = readable(over(t.accent_border, bg), &grounds, 3.0);
        let name_hover = readable(over(t.accent_text, bg), &grounds, 4.5);
        let ok = readable(if dark { Color32::from_rgb(0x3f, 0xbf, 0x72) } else { Color32::from_rgb(0x1e, 0x8a, 0x4c) }, &grounds, 3.0);
        let stale = readable(over(t.warning, bg), &grounds, 3.0);
        let err = readable(over(t.danger, bg), &grounds, 4.5);
        let danger_fill = over(t.danger, bg);
        let err_hi = mix(danger_fill, Color32::BLACK, 0.15);
        let err_down = mix(danger_fill, Color32::BLACK, 0.28);
        let (st_ok, st_psd) = if dark {
            (Color32::from_rgb(0x5a, 0xa8, 0xff), Color32::from_rgb(0x9a, 0x6c, 0xf0))
        } else {
            (Color32::from_rgb(0x1f, 0x6f, 0xd1), Color32::from_rgb(0x70, 0x40, 0xc8))
        };
        let scale = if t.style.font_body > 0.0 { (t.style.font_body / BODY).clamp(0.8, 1.4) } else { 1.0 };
        Palette {
            bg,
            panel,
            panel2,
            raise,
            raise2,
            line,
            line2,
            text,
            muted,
            accent,
            accent_fill,
            accent_fill_hi,
            accent_fill_down,
            on_accent,
            focus,
            name_hover,
            ok,
            stale,
            err,
            err_hi,
            err_down,
            st_ok,
            st_psd,
            dark,
            scale,
            radius: t.radius.clamp(0.0, 16.0).round() as u8,
            face,
        }
    }
}

/// Capikoma's theme read as Capishot reads a theme file.
pub fn capikoma_tokens() -> Tokens {
    css::parse(CAPIKOMA_CSS).tokens
}

/// A theme on offer: Capikoma's, one of Capishot's built-in ones, or one imported (`custom`: its id).
#[derive(Debug, Clone, PartialEq)]
pub enum Choice {
    Capikoma,
    Builtin(ThemeKind),
    Custom { id: String, name: String, css: String },
}

/// One of Capishot's own themes as the picker calls it: its name, and whether it is dark or light in Spanish
/// (`Pro (Dark)`, `Soft Light`: Capishot's labels are English).
pub fn builtin_name_es(label: &str) -> String {
    let said = [("(Medium Gray)", "(gris medio)"), ("(Light Gray)", "(gris claro)"), ("(Dark)", "(oscuro)"), ("(Light)", "(claro)")];
    if let Some((en, es)) = said.iter().find(|(en, _)| label.ends_with(en)) {
        return format!("{}{es}", &label[..label.len() - en.len()]);
    }
    match label {
        "Classic" => "Clásico".into(),
        l => match l.rsplit_once(' ') {
            Some((name, "Dark")) => format!("{name} (oscuro)"),
            Some((name, "Light")) => format!("{name} (claro)"),
            _ => l.to_string(),
        },
    }
}

impl Choice {
    /// What it is called in the picker.
    pub fn name(&self) -> String {
        match self {
            Choice::Capikoma => "Capikoma".into(),
            Choice::Builtin(k) => builtin_name_es(k.label()),
            Choice::Custom { name, .. } => name.clone(),
        }
    }
    pub fn tokens(&self) -> Tokens {
        match self {
            Choice::Capikoma => capikoma_tokens(),
            Choice::Builtin(k) => Tokens::for_kind(*k),
            Choice::Custom { css, .. } => css::parse(css).tokens,
        }
    }
    /// Bricolage for Capikoma's theme (the brand), Capishot's Inter for the others.
    pub fn face(&self) -> Face {
        if *self == Choice::Capikoma { Face::Brand } else { Face::Inter }
    }
    pub fn palette(&self) -> Palette {
        Palette::of(&self.tokens(), self.face())
    }
}

/// Makes `choice` the look of the whole app: Capikoma's palette and fonts, egui's style, and its tokens kept for
/// Capishot's canvas and its whole interface (`host_theme`). -> the face changed: the host sets its fonts again (with
/// the work's).
pub fn apply(ctx: &egui::Context, choice: &Choice) -> bool {
    let tokens = choice.tokens();
    let p = Palette::of(&tokens, choice.face());
    let face_changed = palette().face != p.face;
    set_palette(p);
    TOKENS.with(|t| *t.borrow_mut() = Some(tokens));
    style(ctx);
    ctx.request_repaint();
    face_changed
}

/// The active theme as Capishot's view takes it: its canvas chrome (the pasteboard, rulers, handles, its cards) and,
/// in Capishot completo, its whole interface follow the theme chosen in Preferencias.
pub fn host_theme() -> capishot_host::view::HostTheme {
    let t = TOKENS.with(|t| *t.borrow()).unwrap_or_else(capikoma_tokens);
    capishot_host::view::HostTheme {
        dark: t.dark,
        accent: t.accent,
        accent_text: t.accent_text,
        pasteboard: t.canvas,
        pasteboard_dots: Some(t.canvas_dot),
        chrome: t.chrome,
        card: t.card,
        border: t.card_border,
        text: t.text,
        text_dim: t.text_dim,
        danger: t.danger,
        warning: t.warning,
    }
}

const SEMI: &str = "semi";

pub fn semi(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(SEMI.into()))
}

/// The app's fonts, with `extra` font files (the work's tags' fonts) each as a family of its own named by its file,
/// Bricolage behind it for the characters it lacks.
pub fn font_defs(extra: &[(String, Vec<u8>)]) -> FontDefinitions {
    let mut fonts = FontDefinitions::empty();
    let (regular, semi_face) = match palette().face {
        Face::Brand => {
            fonts.font_data.insert("ui".into(), FontData::from_static(include_bytes!("../assets/fonts/BricolageGrotesque-Regular.ttf")).into());
            fonts.font_data.insert("ui-semi".into(), FontData::from_static(include_bytes!("../assets/fonts/BricolageGrotesque-SemiBold.ttf")).into());
            ("ui", "ui-semi")
        }
        Face::Inter => {
            fonts.font_data.insert("ui".into(), FontData::from_static(photocraft_text::fonts::INTER_REGULAR.as_slice()).into());
            fonts.font_data.insert("ui-semi".into(), FontData::from_static(photocraft_text::fonts::INTER_SEMIBOLD.as_slice()).into());
            ("ui", "ui-semi")
        }
    };
    // behind them, for what they lack (Capishot completo's arrows, marks and symbols): Inter, then the symbol faces
    fonts.font_data.insert("inter".into(), FontData::from_static(photocraft_text::fonts::INTER_REGULAR.as_slice()).into());
    let tweak = |bytes: &'static [u8], scale: f32| FontData::from_static(bytes).tweak(egui::FontTweak { scale, ..Default::default() }).into();
    fonts.font_data.insert("noto-emoji".into(), tweak(epaint_default_fonts::NOTO_EMOJI_REGULAR, 0.81));
    fonts.font_data.insert("emoji-icons".into(), tweak(epaint_default_fonts::EMOJI_ICON, 0.90));
    // (Japanese, Chinese and Korean, a raw's script read on this PC: the system's own font for them, when it has one)
    let cjk = cjk_font().map(|b| fonts.font_data.insert("cjk".into(), FontData::from_static(b).into())).is_some();
    let stack = |first: &str| -> Vec<String> {
        [first, "inter"].into_iter().chain(cjk.then_some("cjk")).chain(["noto-emoji", "emoji-icons"]).map(|s| s.to_string()).collect()
    };
    fonts.families.insert(FontFamily::Proportional, stack(regular));
    fonts.families.insert(FontFamily::Monospace, stack(regular));
    fonts.families.insert(FontFamily::Name(SEMI.into()), stack(semi_face));
    // the families Capishot's canvas and its interface draw with (rulers, tool readouts, its panels), in the app's font
    fonts.families.insert(FontFamily::Name("medium".into()), stack(regular));
    fonts.families.insert(FontFamily::Name("semibold".into()), stack(semi_face));
    for (file, bytes) in extra {
        fonts.font_data.insert(format!("tag:{file}"), FontData::from_owned(bytes.clone()).into());
        let mut st = stack(regular);
        st.insert(0, format!("tag:{file}"));
        fonts.families.insert(FontFamily::Name(file.as_str().into()), st);
    }
    fonts
}

/// A font of the system's with Japanese, Chinese and Korean letters, read once: Windows' Yu Gothic, Meiryo or MS Gothic,
/// macOS's Hiragino, Linux's Noto Sans CJK or IPA Gothic. None: there is none (the letters show as boxes).
fn cjk_font() -> Option<&'static [u8]> {
    static FONT: std::sync::OnceLock<Option<Vec<u8>>> = std::sync::OnceLock::new();
    FONT.get_or_init(|| {
        #[cfg(target_arch = "wasm32")]
        return None;
        #[cfg(not(target_arch = "wasm32"))]
        {
            let windir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
            let places = [
                format!(r"{windir}\Fonts\YuGothM.ttc"),
                format!(r"{windir}\Fonts\YuGothR.ttc"),
                format!(r"{windir}\Fonts\meiryo.ttc"),
                format!(r"{windir}\Fonts\msgothic.ttc"),
                "/System/Library/Fonts/ヒラギノ角ゴシック W3.ttc".into(),
                "/System/Library/Fonts/Hiragino Sans GB.ttc".into(),
                "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc".into(),
                "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc".into(),
                "/usr/share/fonts/opentype/ipafont-gothic/ipag.ttf".into(),
            ];
            places.iter().find_map(|p| std::fs::read(p).ok())
        }
    })
    .as_deref()
}

pub fn install(ctx: &egui::Context) {
    // (the size of everything is Preferencias': Ctrl and + would be undone on the next frame)
    ctx.options_mut(|o| o.zoom_with_keyboard = false);
    egui_extras::install_image_loaders(ctx);
    apply(ctx, &Choice::Capikoma);
    ctx.set_fonts(font_defs(&[]));
}

/// egui's style from the palette (both of egui's branches: the screens never follow the system's light or dark).
fn style(ctx: &egui::Context) {
    let p = palette();
    ctx.set_theme(if p.dark { egui::Theme::Dark } else { egui::Theme::Light });
    ctx.all_styles_mut(|s| {
        s.text_styles = [
            (TextStyle::Small, FontId::proportional(fs_sm())),
            (TextStyle::Body, FontId::proportional(fs_md())),
            (TextStyle::Button, semi(fs_md())),
            (TextStyle::Heading, semi(fs_2xl())),
            (TextStyle::Monospace, FontId::monospace(fs_md())),
        ]
        .into();
        s.spacing.item_spacing = Vec2::new(8.0, 8.0);
        s.spacing.button_padding = Vec2::new(12.0, 6.0);
        s.spacing.interact_size.y = H;
        s.spacing.text_edit_width = 320.0;
        s.interaction.tooltip_delay = 0.35;
        let v = &mut s.visuals;
        *v = if p.dark { egui::Visuals::dark() } else { egui::Visuals::light() };
        // (Capishot's own buttons on the page, Selección de texto's bars, take the hand as the app's do)
        v.interact_cursor = Some(egui::CursorIcon::PointingHand);
        v.panel_fill = p.bg;
        v.window_fill = p.panel;
        v.extreme_bg_color = p.panel2;
        v.faint_bg_color = p.panel;
        v.code_bg_color = p.panel2;
        v.override_text_color = Some(p.text);
        v.hyperlink_color = p.accent;
        v.warn_fg_color = p.stale;
        v.error_fg_color = p.err;
        v.selection.bg_fill = p.accent_fill;
        v.selection.stroke = Stroke::new(1.0, p.on_accent);
        v.text_cursor.stroke = Stroke::new(2.0, p.accent);
        v.window_stroke = Stroke::new(1.0, p.line2);
        v.window_corner_radius = CornerRadius::same(p.radius.saturating_add(2));
        v.menu_corner_radius = CornerRadius::same(p.radius);
        v.window_shadow = egui::Shadow { offset: [0, 10], blur: 30, spread: 0, color: Color32::from_black_alpha(if p.dark { 115 } else { 50 }) };
        v.popup_shadow = v.window_shadow;
        let r = CornerRadius::same(p.radius);
        let [fr, fg, fb, _] = p.focus.to_array();
        for (w, fill, stroke) in [
            (&mut v.widgets.noninteractive, p.panel, p.line),
            (&mut v.widgets.inactive, p.raise, p.line2),
            (&mut v.widgets.hovered, p.raise2, p.line2),
            (&mut v.widgets.active, p.raise2, Color32::from_rgba_unmultiplied(fr, fg, fb, 107)),
            (&mut v.widgets.open, p.raise2, p.line2),
        ] {
            w.bg_fill = fill;
            w.weak_bg_fill = fill;
            w.bg_stroke = Stroke::new(1.0, stroke);
            w.corner_radius = r;
            w.expansion = 0.0;
        }
        v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, p.text);
        v.widgets.inactive.fg_stroke = Stroke::new(1.0, p.text);
        v.widgets.hovered.fg_stroke = Stroke::new(1.0, p.text);
        v.widgets.active.fg_stroke = Stroke::new(1.0, p.text);
    });
}

/// The logo tile: the white manga K on the brand gradient (the only place the gradient goes).
pub fn logo(ui: &mut egui::Ui, size: f32) -> egui::Response {
    ui.add(egui::Image::from_bytes("bytes://capikoma-logo.svg", include_bytes!("../assets/logo.svg").as_slice()).fit_to_exact_size(Vec2::splat(size)))
}

/// A Lucide icon, tinted.
pub fn icon(name: &str, size: f32, tint: Color32) -> egui::Image<'static> {
    let svg = crate::icons_data::ICONS
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, s)| *s)
        .unwrap_or(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"/>"#);
    egui::Image::from_bytes(format!("bytes://icon-{name}.svg"), svg.as_bytes()).fit_to_exact_size(Vec2::splat(size)).tint(tint)
}

/// The icon that says something is at work: it turns, as a spinner, and asks for frames only while it's on screen.
pub const AT_WORK: &str = "loader-circle";

/// A state's icon, placed by the layout.
pub fn state_icon(ui: &mut egui::Ui, name: &str, size: f32, tint: Color32) -> egui::Response {
    if name == AT_WORK { ui.add(egui::Spinner::new().size(size).color(tint)) } else { ui.add(icon(name, size, tint)) }
}

/// A state's icon, painted in `rect`.
pub fn paint_state_icon(ui: &egui::Ui, name: &str, rect: egui::Rect, tint: Color32) {
    if name == AT_WORK {
        egui::Spinner::new().size(rect.height()).color(tint).paint_at(ui, rect);
    } else {
        icon(name, rect.height(), tint).paint_at(ui, rect);
    }
}

/// The look a button can be in. Primary: the screen's one main action (accent fill). Secondary: the other actions (a
/// raised fill and a line). Quiet: the actions that stay out of the way (no fill until the pointer is on them, icon
/// buttons). Danger: removes or ends something (red words, red fill on hover). Seg and SegOn: a segment of a
/// [`group`], not chosen (muted words) and chosen (raised fill).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Primary,
    Secondary,
    Quiet,
    Danger,
    Seg,
    SegOn,
}

/// The three heights (--h-sm, --h and the welcome's and dialogs' main action), each with its padding and type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Size {
    Sm,
    Md,
    Lg,
}

impl Size {
    pub fn h(self) -> f32 {
        match self {
            Size::Sm => 26.0,
            Size::Md => H,
            Size::Lg => 36.0,
        }
    }
    fn pad(self) -> f32 {
        match self {
            Size::Sm => 10.0,
            Size::Md => 12.0,
            Size::Lg => 16.0,
        }
    }
    fn font(self) -> f32 {
        if self == Size::Sm { fs_sm() } else { fs_md() }
    }
    fn icon(self) -> f32 {
        match self {
            Size::Sm => 14.0,
            Size::Md => 15.0,
            Size::Lg => 16.0,
        }
    }
}

/// Where a button is in its frame: what its colours come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    Idle,
    Hover,
    Pressed,
    /// Can't be done now (its reason is the tooltip).
    Disabled,
    /// Working: a spinner where the words were, the width kept, no second click.
    Loading,
}

pub fn look_of(enabled: bool, loading: bool, hovered: bool, pressed: bool) -> Look {
    match (enabled, loading, pressed, hovered) {
        (false, _, _, _) => Look::Disabled,
        (_, true, _, _) => Look::Loading,
        (_, _, true, _) => Look::Pressed,
        (_, _, _, true) => Look::Hover,
        _ => Look::Idle,
    }
}

/// A button's fill, line and words for its kind and look.
pub fn paint(kind: Kind, look: Look) -> (Color32, Color32, Color32) {
    let none = Color32::TRANSPARENT;
    let p = palette();
    let off = p.muted.gamma_multiply(0.7);
    match (kind, look) {
        (Kind::Primary, Look::Disabled) => (p.raise, none, p.muted),
        (Kind::Primary, Look::Hover) => (p.accent_fill_hi, none, p.on_accent),
        (Kind::Primary, Look::Pressed) => (p.accent_fill_down, none, p.on_accent),
        (Kind::Primary, _) => (p.accent_fill, none, p.on_accent),
        (Kind::Secondary, Look::Disabled) => (p.panel2, p.line, off),
        (Kind::Secondary, Look::Hover) => (p.raise2, p.line2, p.text),
        (Kind::Secondary, Look::Pressed) => (p.raise, p.line2, p.text),
        (Kind::Secondary, _) => (p.panel2, p.line2, p.text),
        (Kind::Quiet, Look::Disabled) => (none, none, p.muted.gamma_multiply(0.6)),
        (Kind::Quiet, Look::Hover) => (p.raise, none, p.text),
        (Kind::Quiet, Look::Pressed) => (p.raise2, none, p.text),
        (Kind::Quiet, _) => (none, none, p.text),
        (Kind::Danger, Look::Disabled) => (p.panel2, p.line, off),
        (Kind::Danger, Look::Hover) => (p.err_hi, none, Color32::WHITE),
        (Kind::Danger, Look::Pressed) => (p.err_down, none, Color32::WHITE),
        (Kind::Danger, _) => (p.panel2, p.line2, p.err),
        (Kind::Seg, Look::Disabled) => (none, none, p.muted.gamma_multiply(0.6)),
        (Kind::Seg, Look::Hover) => (p.raise, none, p.text),
        (Kind::Seg, Look::Pressed) => (p.raise2, none, p.text),
        (Kind::Seg, _) => (none, none, p.muted),
        (Kind::SegOn, Look::Disabled) => (p.raise2, none, p.muted),
        (Kind::SegOn, _) => (p.raise2, none, p.text),
    }
}

/// The keyboard moves the focus (Tab, the arrows): the focused control shows its ring until the pointer is used.
pub fn keyboard_focus(ctx: &egui::Context) -> bool {
    let id = egui::Id::unique("capikoma-keyboard-focus");
    let keys_used = [egui::Key::Tab, egui::Key::ArrowUp, egui::Key::ArrowDown, egui::Key::ArrowLeft, egui::Key::ArrowRight];
    let (keys, pointer) = ctx.input(|i| (keys_used.iter().any(|k| i.key_pressed(*k)), i.pointer.any_pressed()));
    ctx.data_mut(|d| {
        let on = d.get_temp_mut_or(id, false);
        if keys {
            *on = true;
        } else if pointer {
            *on = false;
        }
        *on
    })
}

/// A field that takes the keyboard when its form opens and whenever nothing has it, so Tab can still leave it (asking
/// for the focus every frame would hold Tab inside).
pub fn autofocus(ui: &egui::Ui, r: &egui::Response) {
    let (id, pass) = (r.id.with("autofocus"), ui.ctx().cumulative_pass_nr());
    let last = ui.ctx().data_mut(|d| d.get_temp::<u64>(id));
    ui.ctx().data_mut(|d| d.insert_temp(id, pass));
    let opened = last.is_none_or(|l| pass > l + 1);
    if opened || ui.memory(|m| m.focused().is_none()) {
        r.request_focus();
    }
}

/// The width and height a group of buttons takes (they overlap by their line).
fn items_size(ui: &egui::Ui, items: &[Btn<'_>]) -> Vec2 {
    let sizes: Vec<Vec2> = items.iter().map(|b| b.measure(ui)).collect();
    Vec2::new(sizes.iter().map(|s| s.x).sum::<f32>() - sizes.len().saturating_sub(1) as f32, sizes.iter().fold(0.0, |h, s| s.y.max(h)))
}

/// The keyboard's ring around a control of its own drawing (a row, a card, a link) while it has the focus; the same
/// ring `Btn` draws.
pub fn ring(ui: &egui::Ui, r: &egui::Response) {
    if r.has_focus() && keyboard_focus(ui.ctx()) {
        ui.painter().rect_stroke(r.rect.expand(2.0), CornerRadius::same(radius() + 2), Stroke::new(2.0, focus()), egui::StrokeKind::Outside);
    }
}

/// A text field in egui's own frame: its border with the keyboard in the theme's focus colour.
pub fn edit(ui: &mut egui::Ui, te: egui::TextEdit<'_>) -> egui::Response {
    ui.scope(|ui| {
        ui.visuals_mut().selection.stroke = Stroke::new(1.5, focus());
        ui.add(te)
    })
    .inner
}

/// A checkbox with the keyboard's ring; no words, one without text.
pub fn check(ui: &mut egui::Ui, on: &mut bool, words: &str, enabled: bool) -> egui::Response {
    let b = if words.is_empty() { egui::Checkbox::without_text(on) } else { egui::Checkbox::new(on, RichText::new(words).size(fs_md())) };
    let r = ui.add_enabled(enabled, b);
    ring(ui, &r);
    r
}

/// What sits at the right of a row, laid left to right so Tab goes through it in the order it reads (a right-to-left
/// layout registers from the last). Its width is the frame before's; a change asks for the frame again.
pub fn at_right<R>(ui: &mut egui::Ui, salt: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let id = egui::Id::unique("at-right").with(salt);
    let w = ui.ctx().data(|d| d.get_temp::<f32>(id)).unwrap_or(0.0);
    let all = ui.available_rect_before_wrap();
    let rect = egui::Rect::from_min_max(egui::pos2(all.right() - w, all.top()), egui::pos2(all.right().max(all.right() - w + 2000.0), all.bottom()));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::left_to_right(egui::Align::Center)));
    let out = add(&mut child);
    let used = child.min_rect().width();
    if (used - w).abs() > 0.5 {
        ui.ctx().data_mut(|d| d.insert_temp(id, used));
        ui.ctx().request_discard("the right of a row changed its width");
    }
    out
}

/// A list to choose from with the keyboard's ring ([`wheel_pick`] takes the notches and says so).
pub fn combo<R>(ui: &mut egui::Ui, c: egui::ComboBox, add: impl FnOnce(&mut egui::Ui) -> R) -> egui::InnerResponse<Option<R>> {
    let shown = c.show_ui(ui, add);
    ring(ui, &shown.response);
    shown
}

/// What a dropdown's tooltip says of the wheel.
pub const WHEEL_TIP: &str = "La rueda del ratón cambia el valor";
/// How long the pointer is on a dropdown before the wheel is its (s), and how long a scroll going past it must stop for.
const WHEEL_SETTLES: f64 = 0.15;
const WHEEL_PASSES: f64 = 0.35;
/// A trackpad's points that make one notch of a wheel.
const NOTCH_PT: f32 = 40.0;

/// Pure, so it's tested: `acc` (what a trackpad's small deltas have added up to) after `delta` lines -> whole notches, down is
/// positive: the next value; a turn the other way forgets what was added.
pub fn notches_of(acc: &mut f32, delta: f32) -> i32 {
    if delta * *acc < 0.0 {
        *acc = 0.0;
    }
    *acc += delta;
    let n = acc.trunc();
    *acc -= n;
    -(n as i32)
}

/// The wheel's notches over a closed dropdown this frame: its scroll is taken, the panel under it doesn't move. None while
/// it's off, or with a list open: then the wheel is that list's. Nor when a scroll brought it under the pointer: a panel
/// that scrolls goes on scrolling past it, the wheel only counts once the pointer has been on it and the wheel has stopped.
pub fn wheel_notches(ui: &egui::Ui, r: &egui::Response) -> i32 {
    let (over, passing) = (r.id.with("wheel-over"), r.id.with("wheel-passing"));
    if !r.enabled() || !r.hovered() || egui::Popup::is_any_open(ui.ctx()) {
        ui.ctx().data_mut(|d| {
            d.remove_temp::<f64>(over);
            d.remove_temp::<f64>(passing);
        });
        return 0;
    }
    let (now, wheel) = ui.input(|i| (i.time, i.events.iter().any(|e| matches!(e, egui::Event::MouseWheel { .. }))));
    let since = ui.ctx().data_mut(|d| *d.get_temp_mut_or_insert_with(over, || now));
    let passed = ui.ctx().data(|d| d.get_temp::<f64>(passing));
    let still = passed.is_some_and(|t| now - t < WHEEL_PASSES);
    if wheel && (now - since < WHEEL_SETTLES || still) {
        ui.ctx().data_mut(|d| d.insert_temp(passing, now));
        return 0;
    }
    if still {
        return 0;
    }
    let id = r.id.with("wheel");
    let mut acc: f32 = ui.ctx().data(|d| d.get_temp(id)).unwrap_or(0.0);
    let mut n = 0;
    ui.ctx().input_mut(|i| {
        for e in &i.events {
            if let egui::Event::MouseWheel { unit, delta, modifiers, .. } = e
                && !modifiers.command
                && !modifiers.ctrl
            {
                let lines = match unit {
                    egui::MouseWheelUnit::Point => delta.y / NOTCH_PT,
                    egui::MouseWheelUnit::Line | egui::MouseWheelUnit::Page => delta.y,
                };
                n += notches_of(&mut acc, lines);
            }
        }
        i.smooth_scroll_delta = Vec2::ZERO;
    });
    ui.ctx().data_mut(|d| d.insert_temp(id, acc));
    n
}

/// The value the wheel takes a dropdown to, among `values`: the next or the previous one; none past the ends.
pub fn wheel_pick<T: PartialEq + Clone>(ui: &egui::Ui, r: &egui::Response, values: &[T], current: &T) -> Option<T> {
    let _ = r.clone().on_hover_text(WHEEL_TIP);
    let n = wheel_notches(ui, r);
    if n == 0 || values.is_empty() {
        return None;
    }
    let at = values.iter().position(|v| v == current).map_or(0, |i| i as i32);
    let to = (at + n).clamp(0, values.len() as i32 - 1) as usize;
    (to as i32 != at).then(|| values[to].clone())
}

/// The border of a field that has the keyboard, by mouse or by Tab: the theme's focus colour on its frame.
pub fn field_ring(ui: &egui::Ui, frame: egui::Rect, has_focus: bool) {
    if has_focus {
        ui.painter().rect_stroke(frame, CornerRadius::same(radius()), Stroke::new(1.5, focus()), egui::StrokeKind::Inside);
    }
}

fn roving_id() -> egui::Id {
    egui::Id::unique("roving-row")
}

/// The arrows and Enter are a list's: nothing has the keyboard, or only one of those rows (a field or a button keeps them).
pub fn keys_for_lists(ctx: &egui::Context) -> bool {
    let row = ctx.data(|d| d.get_temp::<egui::Id>(roving_id()));
    ctx.memory(|m| m.focused()).is_none_or(|f| Some(f) == row)
}

/// A list the arrows walk (the tree, the works) is one stop for Tab: only its current row can take the focus, and the
/// arrows stay with the list instead of moving egui's focus to whatever is nearest.
pub fn roving(stop: bool) -> egui::Sense {
    if stop { egui::Sense::click() } else { egui::Sense::CLICK }
}

/// What a list's current row does with the keyboard: the arrows held for the list, the focus taken when `follow`
/// (the arrows just made this row the current one).
pub fn roving_focus(ui: &egui::Ui, r: &egui::Response, follow: bool) {
    if follow {
        r.request_focus();
    }
    if r.has_focus() {
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(r.id, egui::EventFilter { horizontal_arrows: true, vertical_arrows: true, ..Default::default() });
        });
        ui.ctx().data_mut(|d| d.insert_temp(roving_id(), r.id));
    }
}

/// A button: `Btn::primary("Ir a las obras").size(Size::Lg).show(ui)`. One for the whole app: every screen's
/// buttons are this, in a few kinds and sizes; its tooltip is its shortcut or what it does, or why it can't be done
/// now when it is disabled.
#[must_use = "a button does nothing until shown"]
#[derive(Debug, Clone)]
pub struct Btn<'a> {
    kind: Kind,
    size: Size,
    label: &'a str,
    icon: Option<&'a str>,
    tip: Option<&'a str>,
    why_not: Option<&'a str>,
    loading: bool,
    width: Option<f32>,
    /// The icon's own colour (a state: approved, failed), else the words'.
    tint: Option<Color32>,
    faint: bool,
    /// Which of its corners are round (a group rounds only its ends).
    corners: CornerRadius,
    /// Its height when not its size's (a group's segments, inside the group's frame).
    h: Option<f32>,
    /// A small icon after its words: what it costs to run ([`PAID`], [`LOCAL`]).
    mark: Option<&'static str>,
}

/// After an action's words: it is paid from the scan's balance.
pub const PAID: &str = "coins";
/// After an action's words: it runs on this PC, free.
pub const LOCAL: &str = "monitor";
/// The mark's size and its gap from the words.
const MARK: f32 = 12.0;
const MARK_GAP: f32 = 5.0;

impl<'a> Btn<'a> {
    pub fn new(kind: Kind, label: &'a str) -> Self {
        Btn {
            kind,
            size: Size::Md,
            label,
            icon: None,
            tip: None,
            why_not: None,
            loading: false,
            width: None,
            tint: None,
            faint: false,
            corners: CornerRadius::same(radius()),
            h: None,
            mark: None,
        }
    }
    /// Paid from the scan's balance: a coin after its words.
    pub fn paid(mut self) -> Self {
        self.mark = Some(PAID);
        self
    }
    /// Runs on this PC, free: a screen after its words.
    pub fn local(mut self) -> Self {
        self.mark = Some(LOCAL);
        self
    }
    pub fn primary(label: &'a str) -> Self {
        Self::new(Kind::Primary, label)
    }
    pub fn secondary(label: &'a str) -> Self {
        Self::new(Kind::Secondary, label)
    }
    pub fn quiet(label: &'a str) -> Self {
        Self::new(Kind::Quiet, label)
    }
    pub fn danger(label: &'a str) -> Self {
        Self::new(Kind::Danger, label)
    }
    /// An icon alone, square, quiet; its tooltip says what it does (every icon button has one).
    pub fn icon_only(name: &'a str, tip: &'a str) -> Self {
        Self::new(Kind::Quiet, "").icon(name).tip(tip)
    }
    pub fn kind(mut self, k: Kind) -> Self {
        self.kind = k;
        self
    }
    pub fn icon(mut self, name: &'a str) -> Self {
        self.icon = Some(name);
        self
    }
    /// Fainter words: something not there yet.
    pub fn faint(mut self) -> Self {
        self.faint = true;
        self
    }
    /// The icon in its own colour (a state's), not the words'.
    pub fn tint(mut self, c: Color32) -> Self {
        self.tint = Some(c);
        self
    }
    pub fn size(mut self, s: Size) -> Self {
        self.size = s;
        self
    }
    pub fn tip(mut self, t: &'a str) -> Self {
        self.tip = Some(t).filter(|t| !t.is_empty());
        self
    }
    /// Disabled, saying why (None: it can be done).
    pub fn disabled(mut self, why_not: Option<&'a str>) -> Self {
        self.why_not = why_not;
        self
    }
    pub fn loading(mut self, on: bool) -> Self {
        self.loading = on;
        self
    }
    /// As wide as `w` (the words centred); else as wide as its words.
    pub fn width(mut self, w: f32) -> Self {
        self.width = Some(w);
        self
    }

    /// The tooltip it shows: why not when disabled, else its own.
    pub fn tooltip(&self) -> Option<&'a str> {
        self.why_not.or(self.tip)
    }

    /// The size it takes (the same while loading: nothing moves).
    pub fn measure(&self, ui: &egui::Ui) -> Vec2 {
        let h = self.h.unwrap_or(self.size.h());
        if let Some(w) = self.width {
            return Vec2::new(w, h);
        }
        let ic = if self.icon.is_some() { self.size.icon() } else { 0.0 };
        if self.label.is_empty() {
            // (a group's icon segment: as wide as a button is high, a little lower)
            return Vec2::new(if self.h.is_some() { H } else { h }, h);
        }
        let text = ui.painter().layout_no_wrap(self.label.to_owned(), semi(self.size.font()), text()).size().x;
        let gap = if ic > 0.0 { 6.0 } else { 0.0 };
        let mark = if self.mark.is_some() { MARK + MARK_GAP } else { 0.0 };
        Vec2::new((self.size.pad() * 2.0 + ic + gap + text + mark).ceil().max(h), h)
    }

    pub fn show(self, ui: &mut egui::Ui) -> egui::Response {
        let size = self.measure(ui);
        let enabled = self.why_not.is_none();
        let sense = if enabled && !self.loading { egui::Sense::click() } else { egui::Sense::hover() };
        let (rect, mut r) = ui.allocate_exact_size(size, sense);
        // (reached by Tab in something that scrolls: in sight)
        if r.gained_focus() {
            r.scroll_to_me(None);
        }
        let look = look_of(enabled, self.loading, r.hovered(), r.is_pointer_button_down_on());
        if ui.is_rect_visible(rect) {
            let (fill, line, ink) = paint(self.kind, look);
            let ink = if self.faint { ink.gamma_multiply(0.55) } else { ink };
            let p = ui.painter();
            p.rect(rect, self.corners, fill, Stroke::new(if line == Color32::TRANSPARENT { 0.0 } else { 1.0 }, line), egui::StrokeKind::Inside);
            if r.has_focus() && keyboard_focus(ui.ctx()) {
                p.rect_stroke(rect.expand(2.0), CornerRadius::same(radius() + 2), Stroke::new(2.0, focus()), egui::StrokeKind::Outside);
            }
            if self.loading {
                // (the spinner where the words were: the button keeps its width)
                let s = self.size.icon();
                egui::Spinner::new().size(s).color(ink).paint_at(ui, egui::Rect::from_center_size(rect.center(), Vec2::splat(s)));
            } else {
                let ic = self.icon.map(|_| self.size.icon()).unwrap_or(0.0);
                let galley = (!self.label.is_empty()).then(|| ui.painter().layout_no_wrap(self.label.to_owned(), semi(self.size.font()), ink));
                let gap = if ic > 0.0 && galley.is_some() { 6.0 } else { 0.0 };
                let mk = if self.mark.is_some() && galley.is_some() { MARK + MARK_GAP } else { 0.0 };
                let tw = galley.as_ref().map_or(0.0, |g| g.size().x) + mk;
                let mut x = (rect.center().x - (ic + gap + tw) / 2.0).max(rect.left() + self.size.pad().min((rect.width() - ic - gap - tw) / 2.0));
                if let Some(name) = self.icon {
                    let tint = self.tint.filter(|_| look != Look::Disabled).unwrap_or(ink);
                    paint_state_icon(ui, name, egui::Rect::from_min_size(egui::pos2(x, rect.center().y - ic / 2.0), Vec2::splat(ic)), tint);
                    x += ic + gap;
                }
                if let Some(g) = galley {
                    let end = x + g.size().x;
                    ui.painter().galley(egui::pos2(x, rect.center().y - g.size().y / 2.0), g, ink);
                    if let Some(m) = self.mark {
                        icon(m, MARK, ink.gamma_multiply(0.8)).paint_at(ui, egui::Rect::from_min_size(egui::pos2(end + MARK_GAP, rect.center().y - MARK / 2.0), Vec2::splat(MARK)));
                    }
                }
            }
        }
        if let Some(t) = self.tooltip() {
            r = r.on_hover_text(t);
        }
        if look != Look::Disabled && look != Look::Loading {
            r = r.on_hover_cursor(egui::CursorIcon::PointingHand);
        }
        let label = self.label.to_owned();
        let tip = self.tip.unwrap_or_default().to_owned();
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, if label.is_empty() { &tip } else { &label }));
        r
    }
}

/// Buttons joined as one control, without seams (styles.css .btn-group): the lines between them shared, only the
/// ends rounded. Returns the index clicked.
pub fn buttons(ui: &mut egui::Ui, items: Vec<Btn<'_>>) -> Option<usize> {
    let mut clicked = None;
    let n = items.len();
    // (in a right-to-left row the group keeps its place at the right, laid left to right all the same: they read, and
    // Tab goes, from the first)
    let rtl = ui.layout().main_dir() == egui::Direction::RightToLeft;
    let row = egui::Layout::left_to_right(egui::Align::Center);
    let size = items_size(ui, &items);
    let add = |ui: &mut egui::Ui| {
        ui.spacing_mut().item_spacing.x = -1.0;
        for (i, mut b) in items.into_iter().enumerate() {
            let (l, rr) = (if i == 0 { radius() } else { 0 }, if i + 1 == n { radius() } else { 0 });
            b.corners = CornerRadius { nw: l, sw: l, ne: rr, se: rr };
            // (a quiet one in a group gets the group's line, so the group reads as one)
            if b.kind == Kind::Quiet {
                b.kind = Kind::Secondary;
            }
            if b.show(ui).clicked() {
                clicked = Some(i);
            }
        }
    };
    if rtl {
        let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        add(&mut ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(row)));
    } else if ui.layout().is_horizontal() {
        ui.with_layout(*ui.layout(), add);
    } else {
        ui.with_layout(row, add);
    }
    clicked
}

/// A row of buttons drawn as one control: a shared frame, the chosen one filled ([`Kind::SegOn`]).
/// Each item: (what it shows, tooltip, selected). Returns the index clicked.
pub fn group(ui: &mut egui::Ui, items: &[(Seg, &str, bool)]) -> Option<usize> {
    group_of(ui, items, H - 4.0)
}

/// [`group`] with its segments this high (the page's side panel, tighter than a screen's).
pub fn group_of(ui: &mut egui::Ui, items: &[(Seg, &str, bool)], seg_h: f32) -> Option<usize> {
    let mut clicked = None;
    let frame = egui::Frame::new().fill(panel2()).stroke(Stroke::new(1.0, line2())).corner_radius(CornerRadius::same(radius())).inner_margin(Margin::same(2));
    frame.show(ui, |ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        // (a row is at least this high)
        ui.spacing_mut().interact_size.y = seg_h;
        // (in a right-to-left row the buttons are laid from the last: they still read left to right)
        let rtl = ui.layout().main_dir() == egui::Direction::RightToLeft;
        ui.horizontal(|ui| {
            let order: Vec<usize> = if rtl { (0..items.len()).rev().collect() } else { (0..items.len()).collect() };
            for i in order {
                let (seg, tip, on) = &items[i];
                if seg_btn(*seg, tip, *on, seg_h).show(ui).clicked() {
                    clicked = Some(i);
                }
            }
        });
    });
    clicked
}

/// A group's segment.
fn seg_btn<'a>(seg: Seg<'a>, tip: &'a str, on: bool, seg_h: f32) -> Btn<'a> {
    let mut b = match seg {
        Seg::Text(t) => Btn::new(Kind::Seg, t),
        Seg::Icon(n) => Btn::new(Kind::Seg, "").icon(n),
        Seg::IconText(n, tint, t) => Btn::new(Kind::Seg, t).icon(n).tint(tint),
        Seg::Faint(t) => Btn::new(Kind::Seg, t).faint(),
    }
    .tip(tip);
    if on {
        b.kind = Kind::SegOn;
    }
    b.corners = CornerRadius::same(radius().saturating_sub(2));
    b.h = Some(seg_h);
    b
}

/// How wide [`group`] draws these, before it does (what gives way when a bar doesn't fit).
pub fn group_width(ui: &egui::Ui, items: &[(Seg, &str, bool)]) -> f32 {
    let segs: f32 = items.iter().map(|(seg, tip, on)| seg_btn(*seg, tip, *on, H - 4.0).measure(ui).x).sum();
    // (the frame's margins and line, the gaps between)
    segs + 2.0 * items.len().saturating_sub(1) as f32 + 6.0
}

#[derive(Clone, Copy)]
pub enum Seg<'a> {
    Text(&'a str),
    Icon(&'a str),
    /// Words after an icon in its own colour (a step and its state).
    IconText(&'a str, Color32, &'a str),
    /// Words of something not there yet (a view the page doesn't have): fainter.
    Faint(&'a str),
}

/// A labelled text field with the line under it kept for its error (no layout shift when one shows).
pub fn field(ui: &mut egui::Ui, label: &str, text: &mut String, hint: &str, error: &str, width: f32) -> egui::Response {
    ui.label(RichText::new(label).size(fs_sm()).color(muted()));
    ui.add_space(-2.0);
    let bad = !error.is_empty();
    let shown = egui::Frame::new()
        .fill(panel2())
        .stroke(Stroke::new(1.0, if bad { err() } else { line2() }))
        .corner_radius(CornerRadius::same(radius()))
        .inner_margin(Margin::symmetric(10, 7))
        .show(ui, |ui| {
            ui.add(
                egui::TextEdit::singleline(text)
                    .hint_text(RichText::new(hint).color(muted()))
                    .frame(egui::Frame::NONE)
                    .desired_width(width - 22.0)
                    .font(FontId::proportional(fs_lg()))
                    .align(egui::Align2::LEFT_CENTER),
            )
        });
    let r = shown.inner;
    field_ring(ui, shown.response.rect, r.has_focus() && !bad);
    error_line(ui, error);
    r
}

/// The line under a field or a form: its error, or empty space of the same height.
pub fn error_line(ui: &mut egui::Ui, error: &str) {
    // (two lines kept: a long error wraps inside its column instead of running into the next one, and nothing moves when it shows)
    let w = ui.available_width();
    let h = 2.0 * (fs_sm() + 4.0) + 2.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, h), egui::Sense::hover());
    if !error.is_empty() {
        let galley = ui.painter().layout(error.to_owned(), FontId::proportional(fs_sm()), err(), w);
        ui.painter().galley(rect.left_top(), galley, err());
    }
}

/// The four progress stages' colours (styles.css .st-*): approved, up to date, with a PSD, without one.
pub fn st_ok() -> Color32 {
    palette().st_ok
}

/// One line of text at `pos` cut with "…" to `max_w`; its rect.
pub fn text_fit(p: &egui::Painter, pos: egui::Pos2, align: egui::Align2, text: &str, font: FontId, color: Color32, max_w: f32) -> egui::Rect {
    let mut job = egui::text::LayoutJob::single_section(text.to_owned(), egui::TextFormat::simple(font, color));
    job.wrap = egui::text::TextWrapping { max_width: max_w.max(1.0), max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
    let g = p.layout_job(job);
    let rect = align.anchor_size(pos, g.size());
    p.galley(rect.min, g, color);
    rect
}

/// `s` in `keep` characters and an ellipsis in the middle: a page's name differs at its end.
pub fn middle(s: &str, keep: usize) -> String {
    let c: Vec<char> = s.chars().collect();
    if c.len() <= keep + 1 {
        return s.to_string();
    }
    let (a, b) = (keep.div_ceil(2), keep / 2);
    c[..a].iter().chain(&['…']).chain(&c[c.len() - b..]).collect()
}

/// `facts` within `max_w`: the longest part gives up its middle.
pub fn facts_in(p: &egui::Painter, pos: egui::Pos2, parts: &[String], size: f32, color: Color32, max_w: f32) -> f32 {
    let w = |t: &str| p.layout_no_wrap(t.to_owned(), FontId::proportional(size), color).size().x;
    let mut parts: Vec<String> = parts.iter().filter(|t| !t.is_empty()).cloned().collect();
    let gaps = 14.0 * parts.len().saturating_sub(1) as f32;
    let widths: Vec<f32> = parts.iter().map(|t| w(t)).collect();
    if widths.iter().sum::<f32>() + gaps > max_w
        && let Some(long) = widths.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).map(|(i, _)| i)
    {
        let room = max_w - gaps - (widths.iter().sum::<f32>() - widths[long]);
        let (mut lo, mut hi) = (0, parts[long].chars().count());
        while lo < hi {
            let k = (lo + hi).div_ceil(2);
            if w(&middle(&parts[long], k)) <= room { lo = k } else { hi = k - 1 }
        }
        parts[long] = middle(&parts[long], lo);
    }
    facts(p, pos, &parts, size, color)
}

/// Facts in a row with thin dividers between them (no symbols as separators); the width taken.
pub fn facts(p: &egui::Painter, pos: egui::Pos2, parts: &[String], size: f32, color: Color32) -> f32 {
    let mut x = pos.x;
    for (i, t) in parts.iter().filter(|t| !t.is_empty()).enumerate() {
        if i > 0 {
            x += 7.0;
            p.line_segment([egui::pos2(x, pos.y + 2.0), egui::pos2(x, pos.y + size)], Stroke::new(1.0, line2()));
            x += 7.0;
        }
        x = p.text(egui::pos2(x, pos.y), egui::Align2::LEFT_TOP, t, FontId::proportional(size), color).right();
    }
    x - pos.x
}

/// How far pages are, as one thin bar of its four stages (approved, up to date, with a PSD, without one); None:
/// still loading.
pub fn stage_bar(p: &egui::Painter, rect: egui::Rect, st: Option<&crate::library::Stages>) {
    let r = CornerRadius::same((rect.height() / 2.0) as u8);
    let Some(st) = st.filter(|s| s.pages > 0) else {
        p.rect_filled(rect, r, panel2());
        return;
    };
    let pal = palette();
    let segs = [(st.appr, pal.ok), (st.ok, pal.st_ok), (st.psd, pal.st_psd), (st.none, pal.line2)];
    let shown: Vec<_> = segs.iter().filter(|(n, _)| *n > 0).collect();
    let gap = 2.0;
    let free = rect.width() - gap * (shown.len().saturating_sub(1)) as f32;
    let mut x = rect.left();
    for (i, (n, c)) in shown.iter().enumerate() {
        let w = if i + 1 == shown.len() { rect.right() - x } else { (free * *n as f32 / st.pages as f32).max(3.0) };
        p.rect_filled(egui::Rect::from_min_size(egui::pos2(x, rect.top()), Vec2::new(w, rect.height())), r, *c);
        x += w + gap;
    }
}

/// The stages in words, for a bar's tooltip.
pub fn stages_tip(st: &crate::library::Stages) -> String {
    if st.pages == 0 {
        return "Sin páginas".into();
    }
    // (in the bar's order and colours: green, blue, violet, grey)
    format!("Aprobadas: {}\nCon su texto: {}\nEmpezadas: {}\nSin empezar: {}", st.appr, st.ok, st.psd, st.none)
}

/// The preview width the server keeps (images.rs THUMBS) for `css` points on this screen.
pub fn thumb_w(ui: &egui::Ui, css: f32) -> u32 {
    let px = css * ui.ctx().pixels_per_point();
    [64, 160, 320, 480].into_iter().find(|t| *t as f32 >= px).unwrap_or(480)
}

/// A row of a menu: its icon, its words, greyed with the reason when it can't be done now, red when it removes.
pub fn menu_item(ui: &mut egui::Ui, icon_name: &str, label: &str, why_not: Option<&str>, danger: bool) -> bool {
    menu_item_on(ui, icon_name, label, why_not, danger, false)
}

/// A menu's item, `on` when the arrows are on it (as if the pointer were).
pub fn menu_item_on(ui: &mut egui::Ui, icon_name: &str, label: &str, why_not: Option<&str>, danger: bool, on: bool) -> bool {
    let color = if why_not.is_some() {
        muted().gamma_multiply(0.6)
    } else if danger {
        err()
    } else {
        text()
    };
    let w = ui.available_width().max(190.0);
    // (an item that can't be chosen says why in its row, under its words, as well as on hover)
    let why_g = why_not.map(|t| ui.painter().layout(t.to_string(), FontId::proportional(fs_xs()), muted(), w - 42.0));
    let h = 28.0 + why_g.as_ref().map_or(0.0, |g| g.size().y + 2.0);
    let (rect, r) = ui.allocate_exact_size(Vec2::new(w, h), if why_not.is_some() { egui::Sense::hover() } else { egui::Sense::click() });
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::MenuItem, why_not.is_none(), label));
    if (r.hovered() || r.has_focus() || on) && why_not.is_none() {
        ui.painter().rect_filled(rect, CornerRadius::same(radius().saturating_sub(2)), raise2());
    }
    let mid = rect.top() + 14.0;
    let ic = icon(icon_name, 15.0, color);
    ic.paint_at(ui, egui::Rect::from_center_size(egui::pos2(rect.left() + 18.0, mid), Vec2::splat(15.0)));
    ui.painter().text(egui::pos2(rect.left() + 34.0, mid), egui::Align2::LEFT_CENTER, label, FontId::proportional(fs_md()), color);
    if let Some(g) = why_g {
        ui.painter().galley(egui::pos2(rect.left() + 34.0, rect.top() + 25.0), g, muted());
    }
    let r = match why_not {
        Some(w) => r.on_hover_text(w),
        None => r.on_hover_cursor(egui::CursorIcon::PointingHand),
    };
    r.clicked()
}

/// A soft end over `rect`, from nothing to `ground`: what's cut there doesn't stop at a hard edge.
pub fn fade_right(ui: &egui::Ui, rect: egui::Rect, ground: Color32) {
    let mut m = egui::Mesh::default();
    let clear = ground.gamma_multiply(0.0);
    m.colored_vertex(rect.left_top(), clear);
    m.colored_vertex(rect.right_top(), ground);
    m.colored_vertex(rect.right_bottom(), ground);
    m.colored_vertex(rect.left_bottom(), clear);
    m.add_triangle(0, 1, 2);
    m.add_triangle(0, 2, 3);
    ui.painter().add(egui::Shape::mesh(m));
}

/// A name on one line at `pos` in at most `room` px: what doesn't fit fades over `ground`. -> where it is and whether it was cut.
pub fn name_faded(ui: &egui::Ui, pos: egui::Pos2, text: &str, font: egui::FontId, color: Color32, room: f32, ground: Color32) -> (egui::Rect, bool) {
    let g = ui.painter().layout_no_wrap(text.to_string(), font, color);
    let size = egui::vec2(g.size().x.min(room), g.size().y);
    let rect = egui::Rect::from_min_size(pos, size);
    let cut = g.size().x > room;
    ui.painter_at(rect.expand2(egui::vec2(0.0, 2.0))).galley(pos, g, color);
    if cut {
        fade_right(ui, egui::Rect::from_min_max(egui::pos2(rect.right() - 18.0, rect.top()), rect.right_bottom()), ground);
    }
    (rect, cut)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_trackpads_small_deltas_make_a_notch() {
        let mut acc = 0.0;
        // (a wheel's notch: one line, down is the next value)
        assert_eq!(super::notches_of(&mut acc, -1.0), 1);
        assert_eq!(super::notches_of(&mut acc, 1.0), -1);
        // (small deltas add up; a turn the other way starts over)
        for _ in 0..3 {
            assert_eq!(super::notches_of(&mut acc, -0.3), 0);
        }
        assert_eq!(super::notches_of(&mut acc, -0.3), 1);
        assert_eq!(super::notches_of(&mut acc, 0.5), 0);
        assert!((acc - 0.5).abs() < 1e-6);
    }

    use super::*;

    #[test]
    fn capishots_themes_by_their_names_in_spanish() {
        for (en, es) in [
            ("Pro (Dark)", "Pro (oscuro)"),
            ("Pro (Medium Gray)", "Pro (gris medio)"),
            ("Pro (Light Gray)", "Pro (gris claro)"),
            ("Studio (Light)", "Studio (claro)"),
            ("Classic", "Clásico"),
            ("Solarized Dark", "Solarized (oscuro)"),
            ("Breeze Light", "Breeze (claro)"),
            ("Soft Dark", "Soft (oscuro)"),
            ("Adwaita (Light)", "Adwaita (claro)"),
            ("Manga (Dark)", "Manga (oscuro)"),
        ] {
            assert_eq!(builtin_name_es(en), es);
        }
        assert_eq!(builtin_name_es("Capikoma"), "Capikoma");
    }
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;

    #[test]
    fn looks_for_each_state() {
        assert_eq!(look_of(true, false, false, false), Look::Idle);
        assert_eq!(look_of(true, false, true, false), Look::Hover);
        assert_eq!(look_of(true, false, true, true), Look::Pressed);
        assert_eq!(look_of(false, true, true, true), Look::Disabled, "disabled wins over everything");
        assert_eq!(look_of(true, true, true, true), Look::Loading, "a working button doesn't press");
        for k in [Kind::Primary, Kind::Secondary, Kind::Quiet, Kind::Danger] {
            let (idle, hover, pressed, off) = (paint(k, Look::Idle), paint(k, Look::Hover), paint(k, Look::Pressed), paint(k, Look::Disabled));
            assert!(idle.0 != hover.0 && hover.0 != pressed.0, "{k:?}: the pointer on it and pressing it show");
            assert!(off.2 != idle.2, "{k:?}: disabled words are dimmer");
        }
        assert_eq!(paint(Kind::Primary, Look::Idle).0, accent_fill());
        assert_eq!(paint(Kind::Primary, Look::Loading).0, accent_fill(), "loading keeps its colour");
        assert_eq!(paint(Kind::Danger, Look::Idle).2, err());
        assert_eq!(paint(Kind::Quiet, Look::Idle).0, Color32::TRANSPARENT);
        let b = Btn::primary("Guardar").tip("Ctrl+S");
        assert_eq!(b.tooltip(), Some("Ctrl+S"));
        assert_eq!(b.disabled(Some("Sin cambios que guardar")).tooltip(), Some("Sin cambios que guardar"), "disabled: its reason as tooltip");
        assert_eq!(Btn::icon_only("x", "Cerrar").tooltip(), Some("Cerrar"));
    }

    #[derive(Default)]
    struct T {
        clicks: Vec<String>,
        sizes: Vec<Vec2>,
        group: Option<usize>,
        keyboard: bool,
    }

    fn screen(ui: &mut egui::Ui, t: &mut T) {
        // (the app's fonts first: they count from the next frame)
        let id = egui::Id::unique("test-fonts");
        if !ui.ctx().data(|d| d.get_temp::<bool>(id)).unwrap_or(false) {
            install(ui.ctx());
            ui.ctx().data_mut(|d| d.insert_temp(id, true));
            return;
        }
        t.sizes.clear();
        for (label, b) in [
            ("Guardar", Btn::primary("Guardar")),
            ("Subir", Btn::secondary("Subir").disabled(Some("Solo los operadores suben fuentes"))),
            ("Invitar", Btn::primary("Invitar").icon("send")),
            ("Invitando", Btn::primary("Invitar").icon("send").loading(true)),
            ("Borrar", Btn::danger("Borrar").size(Size::Sm)),
            ("Cerrar", Btn::icon_only("x", "Cerrar")),
            ("Ancho", Btn::secondary("Ir").size(Size::Lg).width(240.0)),
        ] {
            let r = b.show(ui);
            t.sizes.push(r.rect.size());
            if r.clicked() {
                t.clicks.push(label.into());
            }
        }
        if let Some(i) = buttons(ui, vec![Btn::secondary("Uno"), Btn::secondary("Dos"), Btn::quiet("Tres")]) {
            t.group = Some(i);
        }
        t.keyboard = keyboard_focus(ui.ctx());
    }

    #[test]
    fn clicks_sizes_and_the_keyboard() {
        let mut h = Harness::new_ui_state(screen, T::default());
        h.run_steps(3);
        let s = h.state().sizes.clone();
        assert_eq!(s[0].y, H, "Md is --h");
        assert_eq!(s[4].y, 26.0, "Sm is --h-sm");
        assert_eq!(s[6], Vec2::new(240.0, 36.0), "Lg, as wide as asked");
        assert_eq!(s[5], Vec2::splat(H), "an icon button is square");
        assert_eq!(s[2], s[3], "loading keeps the width: nothing moves");

        h.get_by_label("Guardar").click();
        h.run_steps(3);
        h.get_by_label("Subir").click();
        h.run_steps(3);
        h.get_all_by_label("Invitar").nth(1).unwrap().click();
        h.run_steps(3);
        assert_eq!(h.state().clicks, ["Guardar"], "disabled and loading buttons don't click");

        h.get_by_label("Dos").click();
        h.run_steps(3);
        assert_eq!(h.state().group, Some(1));

        // Tab moves to a button and shows its ring; Enter presses it; the pointer hides the ring again
        assert!(!h.state().keyboard);
        h.key_press(egui::Key::Tab);
        h.run_steps(3);
        assert!(h.state().keyboard);
        h.state_mut().clicks.clear();
        h.key_press(egui::Key::Enter);
        h.run_steps(3);
        assert_eq!(h.state().clicks, ["Guardar"], "the first button has the keyboard");
        h.get_by_label("Borrar").click();
        h.run_steps(3);
        assert!(!h.state().keyboard);
    }
}

#[cfg(test)]
mod middle_tests {
    #[test]
    fn a_long_name_keeps_both_ends() {
        assert_eq!(super::middle("pagina-2", 20), "pagina-2");
        let m = super::middle("pdfcoffee-free-images-2", 8);
        assert!(m.starts_with("pdfc") && m.ends_with("es-2") && m.contains('…') && m.chars().count() == 9, "{m}");
    }
}
