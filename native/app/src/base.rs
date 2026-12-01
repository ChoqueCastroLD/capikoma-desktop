//! What Escalar con IA is asked with on Base's panel: the person's choices, what they come to on a page (the same sums as
//! the server's `rawsize::Sized`, which is what the worker gets), each model in plain words. `ui/base.rs` draws it.

use serde_json::{Value, json};

/// Reducir antes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reduce {
    No,
    Real,
    Factor,
}

/// Modelo: what `image.upscaleAi` and the worker run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Model {
    #[default]
    Auto,
    Manga,
    V3,
    V1,
    Fast,
}

impl Model {
    pub const ALL: [Model; 5] = [Model::Auto, Model::Manga, Model::V3, Model::V1, Model::Fast];

    pub fn name(self) -> &'static str {
        match self {
            Model::Auto => "Automático",
            Model::Manga => "MangaJaNai por altura",
            Model::V3 => "IllustrationJaNai V3 detail",
            Model::V1 => "IllustrationJaNai V1",
            Model::Fast => "Rápido",
        }
    }

    pub fn what_for(self) -> &'static str {
        match self {
            Model::Auto => "Elige por la página: IllustrationJaNai V3 detail en color, MangaJaNai por su altura en grises",
            Model::Manga => "Para manga en blanco y negro, una versión para cada altura de página. El resultado sale en grises",
            Model::V3 => "Para color: el que más detalle da; hace la página en color",
            Model::V1 => "Para color: más suave que V3. Se descarga la primera vez que se usa",
            Model::Fast => "Real-ESRGAN Compact: segundos por página, menos calidad; para probar o en un equipo sin GPU fuerte",
        }
    }

    /// As the server and the worker know it, at a scale.
    pub fn id(self, scale: u64) -> String {
        match self {
            Model::Auto => "auto".into(),
            Model::Manga => "manga".into(),
            Model::V3 => format!("illustrationjanai-v3-detail-{scale}x"),
            Model::V1 => format!("illustrationjanai-v1-{scale}x"),
            Model::Fast => "fast".into(),
        }
    }

    /// From what a work saved.
    pub fn of_id(id: &str) -> Model {
        match id {
            "manga" => Model::Manga,
            "fast" => Model::Fast,
            i if i.starts_with("illustrationjanai-v3") => Model::V3,
            i if i.starts_with("illustrationjanai-v1") => Model::V1,
            _ => Model::Auto,
        }
    }
}

/// Tamaño final.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Fit {
    #[default]
    Model,
    Height,
    Width,
    TwiceRaw,
}

impl Fit {
    pub const ALL: [Fit; 4] = [Fit::Model, Fit::Height, Fit::Width, Fit::TwiceRaw];

    pub fn name(self) -> &'static str {
        match self {
            Fit::Model => "El del modelo",
            Fit::Height => "Altura exacta",
            Fit::Width => "Ancho exacto",
            Fit::TwiceRaw => "El doble de la raw",
        }
    }
}

/// Aplicar a.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Apply {
    #[default]
    Page,
    Chapter,
    Chosen,
}

/// What the person chose on the panel; kept across pages of a sitting. `reduce` None: what the page says (marked when its
/// raw has a real size of its own).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Choice {
    pub reduce: Option<Reduce>,
    pub factor: String,
    pub model: Model,
    /// `auto`, `color` or `grayscale`.
    pub content: String,
    /// Empty, `directml`, `wgpu` or `cpu`.
    pub device: String,
    /// Empty: the model's own.
    pub tile: String,
    pub fit: Fit,
    pub fit_px: String,
    pub apply: Apply,
    pub chosen: std::collections::BTreeSet<String>,
}

/// A number as a person types it, with a comma or a point.
pub fn number(s: &str) -> Option<f64> {
    s.trim().replace(',', ".").parse().ok().filter(|v: &f64| v.is_finite() && *v > 0.0)
}

/// The factor as this app writes it.
pub fn factor_es(f: f64) -> String {
    format!("{f:.2}").replace('.', ",")
}

impl Choice {
    /// What's asked of the reduction on a page whose raw has (or not) a real size.
    pub fn reduce_on(&self, real: bool) -> Reduce {
        match self.reduce {
            Some(Reduce::Real) if !real => Reduce::No,
            Some(r) => r,
            None if real => Reduce::Real,
            None => Reduce::No,
        }
    }

    /// Why this can't be asked as it is, in the field's words.
    pub fn problem(&self, real: bool) -> Option<&'static str> {
        if self.reduce_on(real) == Reduce::Factor && !number(&self.factor).is_some_and(|f| (1.0..=16.0).contains(&f)) {
            return Some("El factor va de 1 a 16");
        }
        if !self.tile.trim().is_empty() && !self.tile.trim().parse::<u32>().is_ok_and(|t| (32..=1024).contains(&t)) {
            return Some("El tile va de 32 a 1024");
        }
        if matches!(self.fit, Fit::Height | Fit::Width) && !number(&self.fit_px).is_some_and(|v| (64.0..=30000.0).contains(&v)) {
            return Some("La medida va de 64 a 30000");
        }
        if self.apply == Apply::Chosen && self.chosen.is_empty() {
            return Some("Elige alguna página");
        }
        None
    }

    /// The `reduce` field the server takes.
    fn reduce_field(&self, real: bool) -> String {
        match self.reduce_on(real) {
            Reduce::No => String::new(),
            Reduce::Real => "real".into(),
            Reduce::Factor => number(&self.factor).map_or(String::new(), |f| f.to_string()),
        }
    }

    fn fit_field(&self) -> String {
        let px = || number(&self.fit_px).map_or(String::new(), |v| (v.round() as u32).to_string());
        match self.fit {
            Fit::Model => String::new(),
            Fit::Height => format!("h:{}", px()),
            Fit::Width => format!("w:{}", px()),
            Fit::TwiceRaw => "raw:2".into(),
        }
    }

    /// The body's fields for `api/ai/start` (a chapter's pages with no real size just go as they are, `real` on each its own).
    pub fn fields(&self, scale: u64, real: bool) -> Value {
        let content = if self.content.is_empty() { "auto" } else { self.content.as_str() };
        json!({"model": self.model.id(scale), "content": content, "reduce": self.reduce_field(real || self.apply != Apply::Page), "device": self.device, "tile": self.tile.trim(), "fit": self.fit_field()})
    }

    /// Guardar como predeterminado de la obra.
    pub fn saved_fields(&self, scale: u64, real: bool) -> Value {
        let mut v = self.fields(scale, real);
        v["scale"] = json!(scale);
        v
    }

    /// A work's saved upscale as a choice. The same file holds the work's escalado: without Guardar como predeterminado (it
    /// always writes `content`) only its model counts, and Reducir stays the usual (to the real size when one is found).
    pub fn of_saved(v: &Value) -> Choice {
        let s = |k: &str| v[k].as_str().unwrap_or("").to_string();
        if s("content").is_empty() {
            return Choice { model: Model::of_id(&s("model")), ..Choice::default() };
        }
        let (fit, fit_px) = match s("fit").split_once(':') {
            Some(("h", p)) => (Fit::Height, p.to_string()),
            Some(("w", p)) => (Fit::Width, p.to_string()),
            Some(("raw", _)) => (Fit::TwiceRaw, String::new()),
            _ => (Fit::Model, String::new()),
        };
        let (reduce, factor) = match s("reduce").as_str() {
            "" => (Some(Reduce::No), String::new()),
            "real" => (Some(Reduce::Real), String::new()),
            f => (Some(Reduce::Factor), f.replace('.', ",")),
        };
        let tile = v["tile"].as_u64().filter(|t| *t > 0).map_or_else(|| s("tile"), |t| t.to_string());
        Choice {
            reduce,
            factor,
            model: Model::of_id(&s("model")),
            content: if s("content") == "auto" { String::new() } else { s("content") },
            device: s("device"),
            tile,
            fit,
            fit_px,
            ..Choice::default()
        }
    }
}

/// `w` x `h` reduced `factor` times, the shape kept (the server's `rawsize::reduced_size`).
pub fn reduced_size(w: u32, h: u32, factor: f64) -> [u32; 2] {
    let rw = (f64::from(w) / factor).round().max(1.0);
    [rw as u32, (rw * f64::from(h) / f64::from(w)).round().max(1.0) as u32]
}

/// What a choice comes to on a page: the model's input and the page at the end. `input`: the picture it upscales.
pub fn sizes(c: &Choice, input: [u32; 2], raw: [u32; 2], real: Option<[u32; 2]>, scale: u64) -> ([u32; 2], [u32; 2]) {
    let reduced = match c.reduce_on(real.is_some()) {
        Reduce::No => input,
        Reduce::Real => real.filter(|r| r[0] < input[0]).unwrap_or(input),
        Reduce::Factor => number(&c.factor).filter(|f| *f > 1.0).map_or(input, |f| reduced_size(input[0], input[1], f)),
    };
    let [mw, mh] = reduced.map(|v| v * scale as u32);
    let whole = |v: f64| v.round().max(1.0) as u32;
    let px = number(&c.fit_px);
    let out = match (c.fit, px) {
        (Fit::Height, Some(p)) => [whole(f64::from(mw) * p / f64::from(mh)), whole(p)],
        (Fit::Width, Some(p)) => [whole(p), whole(f64::from(mh) * p / f64::from(mw))],
        (Fit::TwiceRaw, _) => [raw[0] * 2, raw[1] * 2],
        _ => [mw, mh],
    };
    (reduced, out)
}

/// The most pixels a page may have and still open (Capishot's `layer.addImage`; the server's CAPISHOT_MAX_PIXELS).
pub const OPEN_MAX_PX: u64 = 100_000_000;

/// The biggest of the scales (4, 2) up to `want` that keeps a raw of `w` by `h` within OPEN_MAX_PX; 1 when none
/// (the server's `fitting_scale`).
pub fn fitting_scale(w: u32, h: u32, want: u64) -> u64 {
    [4u64, 2].into_iter().find(|s| *s <= want && u64::from(w) * u64::from(h) * s * s <= OPEN_MAX_PX).unwrap_or(1)
}

/// What an upscale to `out` would mean when the page couldn't open, with the scale that can, or None when it opens.
/// Fire Punch's p065-066 spread at 4x, 13800 by 9900, nobody could open.
pub fn too_big(out: [u32; 2], raw: [u32; 2], scale: u64) -> Option<String> {
    let px = u64::from(out[0]) * u64::from(out[1]);
    if px <= OPEN_MAX_PX {
        return None;
    }
    let fit = fitting_scale(raw[0], raw[1], scale);
    let then = if fit >= 2 {
        format!(" Esta página se escala a {fit}x ({} x {}), el tamaño más grande que se abre.", raw[0] * fit as u32, raw[1] * fit as u32)
    } else {
        " Esta página no se puede escalar: queda al tamaño de la raw.".to_string()
    };
    Some(format!(
        "A {scale}x mediría {} x {} ({} millones de píxeles) y Capikoma abre páginas de hasta {} millones: nadie podría abrirla.{then}",
        out[0],
        out[1],
        px / 1_000_000,
        OPEN_MAX_PX / 1_000_000
    ))
}

/// The panel's line under the page's sizes: a raw that's really smaller. `factor`: how many times it was enlarged.
pub fn warning(factor: f64, real: [u32; 2]) -> String {
    format!(
        "Esta raw parece agrandada {} veces con píxeles: su tamaño real es unos {} x {}. Escalarla así copia los bloques.",
        factor_es(factor),
        real[0],
        real[1]
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_spread_past_the_limit_is_said_with_the_scale_that_opens() {
        // (Fire Punch's p065-066: 3450 by 2475, 4x is 13800 by 9900)
        assert_eq!(fitting_scale(3450, 2475, 4), 2);
        assert_eq!(fitting_scale(1725, 2475, 4), 4);
        let said = too_big([13800, 9900], [3450, 2475], 4).unwrap();
        assert!(said.contains("136 millones") && said.contains("2x (6900 x 4950)"), "{said}");
        assert!(too_big([6900, 9900], [1725, 2475], 4).is_none());
    }

    const RAW: [u32; 2] = [2957, 4046];
    const REAL: Option<[u32; 2]> = Some([902, 1234]);

    #[test]
    fn the_same_sums_as_the_server() {
        // (these numbers are the server's own test's, rawsize::tests::what_the_options_come_to)
        let c = |f: &dyn Fn(&mut Choice)| {
            let mut c = Choice::default();
            f(&mut c);
            c
        };
        assert_eq!(sizes(&c(&|_| ()), RAW, RAW, None, 2).1, [5914, 8092]);
        assert_eq!(sizes(&c(&|_| ()), RAW, RAW, REAL, 4).1, [3608, 4936], "found: marked by itself");
        assert_eq!(sizes(&c(&|c| c.reduce = Some(Reduce::No)), RAW, RAW, REAL, 2).1, [5914, 8092], "unmarked");
        assert_eq!(sizes(&c(&|c| (c.reduce, c.factor) = (Some(Reduce::Factor), "3,28".into())), RAW, RAW, None, 4).0, [902, 1234]);
        assert_eq!(sizes(&c(&|c| c.fit = Fit::TwiceRaw), RAW, RAW, REAL, 4).1, [5914, 8092]);
        assert_eq!(sizes(&c(&|c| (c.fit, c.fit_px) = (Fit::Height, "4000".into())), RAW, RAW, REAL, 4).1, [2924, 4000]);
        assert_eq!(sizes(&c(&|c| (c.fit, c.fit_px) = (Fit::Width, "3000".into())), RAW, RAW, REAL, 4).1, [3000, 4104]);
        assert_eq!(sizes(&c(&|_| ()), [5914, 8092], RAW, REAL, 4).0, [902, 1234], "the clean of a scaled page");
    }

    #[test]
    fn nothing_is_marked_where_nothing_was_found_and_only_what_was_asked_goes() {
        let d = Choice::default();
        assert_eq!(d.fields(2, false), json!({"model": "auto", "content": "auto", "reduce": "", "device": "", "tile": "", "fit": ""}));
        assert_eq!(d.fields(4, true)["reduce"], "real", "found");
        let no = Choice { reduce: Some(Reduce::No), ..Choice::default() };
        assert_eq!(no.fields(4, true)["reduce"], "", "the person took it off");
        let c = Choice {
            reduce: Some(Reduce::Factor),
            factor: "3,28".into(),
            model: Model::V3,
            content: "color".into(),
            device: "cpu".into(),
            tile: " 256 ".into(),
            fit: Fit::Height,
            fit_px: "4000".into(),
            ..Choice::default()
        };
        assert_eq!(
            c.fields(4, false),
            json!({"model": "illustrationjanai-v3-detail-4x", "content": "color", "reduce": "3.28", "device": "cpu", "tile": "256", "fit": "h:4000"})
        );
        assert_eq!(Choice::of_saved(&c.saved_fields(4, false)).fields(4, false), c.fields(4, false), "saved and back");
        // (only the work's escalado in the file: Reducir as usual, its model)
        let only = Choice::of_saved(&serde_json::json!({"scale": 4, "escalado": "raw", "model": "", "reduce": "", "fit": ""}));
        assert_eq!((only.reduce_on(true), only.model), (Reduce::Real, Model::Auto));
        // (a whole chapter: each page its own real size, whether this one has one or not)
        let ch = Choice { apply: Apply::Chapter, ..Choice::default() };
        assert_eq!(ch.fields(4, false)["reduce"], "real");
    }

    #[test]
    fn what_cant_be_asked_says_why() {
        let bad = |c: Choice| c.problem(false);
        assert_eq!(bad(Choice::default()), None);
        assert!(bad(Choice { reduce: Some(Reduce::Factor), factor: "0,5".into(), ..Choice::default() }).is_some());
        assert!(bad(Choice { tile: "16".into(), ..Choice::default() }).is_some());
        assert!(bad(Choice { fit: Fit::Height, ..Choice::default() }).is_some());
        assert!(bad(Choice { apply: Apply::Chosen, ..Choice::default() }).is_some());
    }

    #[test]
    fn the_warning_reads_whole() {
        assert_eq!(
            warning(3.2783, [902, 1234]),
            "Esta raw parece agrandada 3,28 veces con píxeles: su tamaño real es unos 902 x 1234. Escalarla así copia los bloques."
        );
    }
}
