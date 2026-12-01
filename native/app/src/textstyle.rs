//! A text's style as the Textos panel and the live ops see it: Capishot's character and paragraph runs read from
//! `document.inspect {textStyle}` as `type.setStyle`'s keys, what changed between two looks at a text (each `style` op),
//! the one look the inspector shows, a tag as that look, the panel's list of texts. No drawing here.

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::api::{Tag, TagStroke};

/// A run's style as `type.setStyle` takes it.
pub type Keys = BTreeMap<String, Value>;

/// Part of a text (characters, end not included) and its style.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Run {
    pub start: usize,
    pub end: usize,
    pub keys: Keys,
}

/// A text's outline: Capishot's stroke effect (document px). As a second outline, `width` is how far it goes past the first.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stroke {
    pub width: f32,
    pub color: String,
}

/// A text's fill when it isn't one colour: Capishot's Gradient Overlay, over the letters and under the outline.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Gradient {
    /// `linear` or `radial`.
    pub kind: String,
    /// Degrees, 0 left to right, 90 bottom to top (a radial's says nothing).
    pub angle: f32,
    /// Where (0 to 1) and which colour, in order.
    pub stops: Vec<(f32, String)>,
}

impl Gradient {
    pub fn radial(&self) -> bool {
        self.kind == "radial"
    }

    /// As `layer.layerStyle.replace` takes it: the stops between the ends only go in an effect's whole snapshot.
    fn entry(&self) -> Value {
        let color = |h: &str| {
            let [r, g, b] = crate::guion::rgb(h).unwrap_or([0, 0, 0]).map(|v| f64::from(v) / 255.0);
            json!({"mode": "Rgb", "c": [r, g, b, 0.0], "alpha": 1.0})
        };
        let stops: Vec<Value> = self.stops.iter().map(|(at, h)| json!([at, color(h)])).collect();
        let style = if self.radial() { "Radial" } else { "Linear" };
        let gradient = json!({"stops": stops, "opacity_stops": [], "style": style, "angle": self.angle, "scale": 1.0, "reverse": false, "align": true, "offset": [0.0, 0.0]});
        json!({"kind": "gradientOverlay", "params": {}, "fx": {"GradientOverlay": {"common": {"blend": "Normal", "enabled": true, "opacity": 1.0}, "dither": false, "gradient": gradient}}})
    }
}

/// A text's shadow: Capishot's Drop Shadow, cast by the letters and their outline (document px).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Shadow {
    pub color: String,
    /// 0 to 100.
    pub opacity: f32,
    /// Where the light comes from, as in Photoshop: 135 casts it down and to the right.
    pub angle: f32,
    pub distance: f32,
    /// 0: a hard edge.
    pub blur: f32,
    /// 0 to 100 of the blur that stays solid; with no blur it changes nothing.
    pub spread: f32,
}

impl Shadow {
    fn entry(&self) -> Value {
        json!({"kind": "dropShadow", "params": {"blend": "Normal", "color": self.color, "opacity": self.opacity, "angle": self.angle, "useGlobalLight": false,
            "distance": self.distance, "size": self.blur, "spread": self.spread, "antiAlias": true, "noise": 0, "source": "fill+stroke"}})
    }
}

/// A text's outer glow: Capishot's Outer Glow, around the letters and their outlines (document px), in Normal so it shows on white.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Glow {
    pub color: String,
    /// 0 to 100.
    pub opacity: f32,
    pub size: f32,
}

impl Glow {
    fn entry(&self) -> Value {
        json!({"kind": "outerGlow", "params": {"blend": "Normal", "color": self.color, "opacity": self.opacity, "size": self.size, "spread": 0, "technique": "softer", "range": 50, "noise": 0}})
    }
}

/// What a text has besides its runs, its outline, gradient and shadow: a second outline, an outer glow, its opacity (the
/// layer's) and whether its letters go one under another (Capishot's vertical type). All of the whole layer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Extra {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stroke2: Option<Stroke>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub glow: Option<Glow>,
    /// 0 to 100.
    #[serde(default = "full")]
    pub opacity: f32,
    #[serde(default)]
    pub vertical: bool,
}

fn full() -> f32 {
    100.0
}

impl Default for Extra {
    fn default() -> Self {
        Extra { stroke2: None, glow: None, opacity: 100.0, vertical: false }
    }
}

impl Extra {
    /// Of a tag (its fields as the server keeps them).
    pub fn of_tag(t: &Tag) -> Extra {
        Extra {
            stroke2: t.stroke2.clone().filter(|s| s.width > 0.0),
            glow: t.glow.clone(),
            opacity: t.opacity.unwrap_or(100.0),
            vertical: t.vertical.unwrap_or(false),
        }
    }

    /// Of a type layer in `document.inspect {textStyle}`.
    pub fn of_layer(layer: &Value) -> Extra {
        Extra {
            stroke2: stroke2_of(layer),
            glow: glow_of(layer),
            opacity: layer["opacity"].as_f64().map_or(100.0, |o| round3(o * 100.0) as f32),
            vertical: layer["text"]["style"]["orientation"] == "Vertical",
        }
    }

    fn opacity_is(&self, o: f32) -> bool {
        (self.opacity - o).abs() < 0.5
    }
}

/// What changes among a text's effects (Some(None): it goes). Effects are of the whole layer: a word has none of its own.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FxChange {
    pub stroke: Option<Option<Stroke>>,
    pub gradient: Option<Option<Gradient>>,
    pub shadow: Option<Option<Shadow>>,
    pub stroke2: Option<Option<Stroke>>,
    pub glow: Option<Option<Glow>>,
    /// The layer's opacity, 0 to 100.
    pub opacity: Option<f32>,
    pub vertical: Option<bool>,
}

impl FxChange {
    pub fn is_empty(&self) -> bool {
        self.stroke.is_none() && self.gradient.is_none() && self.shadow.is_none() && self.effects_more().is_none() && self.opacity.is_none() && self.vertical.is_none()
    }

    fn effects_more(&self) -> Option<()> {
        (self.stroke2.is_some() || self.glow.is_some()).then_some(())
    }

    /// Something of the layer's effects list changes (its opacity and orientation aren't in it).
    pub fn has_effects(&self) -> bool {
        self.stroke.is_some() || self.gradient.is_some() || self.shadow.is_some() || self.effects_more().is_some()
    }

    /// `self` with what changes of the extras from `a` to `b`.
    pub fn with_extra(mut self, a: &Extra, b: &Extra) -> FxChange {
        self.stroke2 = (a.stroke2 != b.stroke2).then(|| b.stroke2.clone());
        self.glow = (a.glow != b.glow).then(|| b.glow.clone());
        self.opacity = (!a.opacity_is(b.opacity)).then_some(b.opacity);
        self.vertical = (a.vertical != b.vertical).then_some(b.vertical);
        self
    }

    /// All the commands on layer `id` (`layer`: its `document.inspect {textStyle}` node, or null): its effects' list when it
    /// changes, its opacity, its orientation.
    pub fn steps(&self, id: &Value, layer: &Value) -> Vec<(&'static str, Value)> {
        let mut out = vec![];
        if self.has_effects() {
            out.push(("layer.layerStyle.replace", json!({"layer": id, "effects": self.list(layer)})));
        }
        out.extend(self.layer_steps(id));
        out
    }

    /// The commands besides the effects' list, on layer `id`: its opacity, its orientation.
    pub fn layer_steps(&self, id: &Value) -> Vec<(&'static str, Value)> {
        let mut out = vec![];
        if let Some(o) = self.opacity {
            out.push(("layer.setProps", json!({"layer": id, "opacity": round3(f64::from(o.clamp(0.0, 100.0)) / 100.0)})));
        }
        if let Some(v) = self.vertical {
            out.push((if v { "type.orientation.vertical" } else { "type.orientation.horizontal" }, json!({"layer": id})));
        }
        out
    }

    /// From `a` to `b`.
    pub fn between(a: (Option<&Stroke>, Option<&Gradient>, Option<&Shadow>), b: (Option<&Stroke>, Option<&Gradient>, Option<&Shadow>)) -> FxChange {
        FxChange {
            stroke: (a.0 != b.0).then(|| b.0.cloned()),
            gradient: (a.1 != b.1).then(|| b.1.cloned()),
            shadow: (a.2 != b.2).then(|| b.2.cloned()),
            ..FxChange::default()
        }
    }

    /// As a `style` op says it.
    pub fn op(&self) -> serde_json::Map<String, Value> {
        let mut m = serde_json::Map::new();
        if let Some(st) = &self.stroke {
            m.insert("stroke".into(), stroke_said(st.as_ref()));
        }
        if let Some(g) = &self.gradient {
            m.insert("gradient".into(), json!(g));
        }
        if let Some(sh) = &self.shadow {
            m.insert("shadow".into(), json!(sh));
        }
        if let Some(st) = &self.stroke2 {
            m.insert("stroke2".into(), stroke_said(st.as_ref()));
        }
        if let Some(g) = &self.glow {
            m.insert("glow".into(), json!(g));
        }
        if let Some(o) = self.opacity {
            m.insert("opacity".into(), json!(round3(f64::from(o))));
        }
        if let Some(v) = self.vertical {
            m.insert("orientation".into(), json!(if v { "vertical" } else { "horizontal" }));
        }
        m
    }

    /// What a `style` op says of them.
    pub fn of_op(d: &Value) -> FxChange {
        FxChange {
            stroke: d.get("stroke").map(stroke_read),
            gradient: d.get("gradient").map(|g| serde_json::from_value(g.clone()).ok()),
            shadow: d.get("shadow").map(|s| serde_json::from_value(s.clone()).ok()),
            stroke2: d.get("stroke2").map(stroke_read),
            glow: d.get("glow").map(|g| serde_json::from_value(g.clone()).ok()),
            opacity: d.get("opacity").and_then(Value::as_f64).map(|o| o as f32),
            vertical: d.get("orientation").and_then(Value::as_str).map(|o| o == "vertical"),
        }
    }

    /// The keys of a `style` op that are this, not `type.setStyle`'s.
    pub const KEYS: [&'static str; 7] = ["stroke", "gradient", "shadow", "stroke2", "glow", "opacity", "orientation"];

    /// The whole list for `layer.layerStyle.replace` on `layer` (a `document.inspect {textStyle}` node): what doesn't change kept as it is.
    /// The outlines go first, the first over the second (Capishot draws a layer's first stroke over the next): the second is
    /// as wide as the first plus its own width.
    pub fn list(&self, layer: &Value) -> Vec<Value> {
        let goes = |id: &Value| {
            id == "stroke" || (self.gradient.is_some() && id == "gradientOverlay") || (self.shadow.is_some() && id == "dropShadow") || (self.glow.is_some() && id == "outerGlow")
        };
        let items = layer["effects"]["items"].as_array().cloned().unwrap_or_default();
        let mut out: Vec<Value> = items.iter().filter(|e| !goes(&e["id"])).map(|e| json!({"kind": e["id"], "params": {}, "fx": e["fx"]})).collect();
        let kept: Vec<Value> = items.iter().filter(|e| e["id"] == "stroke").map(|e| json!({"kind": "stroke", "params": {}, "fx": e["fx"]})).collect();
        let ring = |w: f32, c: &str| json!({"kind": "stroke", "params": {"size": w, "color": c, "position": "outside", "blend": "Normal", "opacity": 100}});
        let rings: Vec<Value> = if self.stroke.is_none() && self.stroke2.is_none() {
            // (neither changes: as they are)
            kept
        } else {
            let first = self.stroke.clone().unwrap_or_else(|| stroke_of(layer));
            let second = self.stroke2.clone().unwrap_or_else(|| stroke2_of(layer));
            match first {
                None => vec![],
                Some(f) => {
                    let one = if self.stroke.is_some() { ring(f.width, &f.color) } else { kept[0].clone() };
                    let two = second.filter(|t| t.width > 0.0).map(|t| match (&self.stroke2, kept.get(1)) {
                        // (only the first changed: the second as it was, as far past it as it went)
                        (None, Some(k)) => {
                            let mut k = k.clone();
                            k["params"] = json!({"size": f.width + t.width});
                            k
                        }
                        _ => ring(f.width + t.width, &t.color),
                    });
                    std::iter::once(one).chain(two).collect()
                }
            }
        };
        out.splice(0..0, rings);
        if let Some(Some(g)) = &self.gradient {
            out.push(g.entry());
        }
        if let Some(Some(s)) = &self.shadow {
            out.push(s.entry());
        }
        if let Some(Some(g)) = &self.glow {
            out.push(g.entry());
        }
        out
    }
}

fn stroke_said(s: Option<&Stroke>) -> Value {
    s.map_or(json!({"width": 0.0, "color": "#ffffff"}), |s| json!({"width": s.width, "color": s.color}))
}

fn stroke_read(d: &Value) -> Option<Stroke> {
    let width = d["width"].as_f64().unwrap_or(0.0) as f32;
    (width > 0.0).then(|| Stroke { width, color: d["color"].as_str().unwrap_or("#ffffff").to_string() })
}

fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

fn num(v: &Value) -> Option<Value> {
    v.as_f64().map(|n| json!(round3(n)))
}

/// A colour of Capishot's (`{mode, c, alpha}`, components 0 to 1) as `#rrggbb`.
pub fn hex_of(c: &Value) -> Option<String> {
    let comp = c["c"].as_array()?;
    let v = |i: usize| comp.get(i).and_then(Value::as_f64).map(|x| (x * 255.0).round().clamp(0.0, 255.0) as u8);
    Some(format!("#{:02x}{:02x}{:02x}", v(0)?, v(1)?, v(2)?))
}

/// A character style of `type.info` as `type.setStyle`'s keys: what the panel and Capishot's own Character panel set.
pub fn char_keys(s: &Value) -> Keys {
    let mut k = Keys::new();
    if let Some(f) = s["font_family"].as_str().filter(|f| !f.is_empty()) {
        k.insert("font".into(), json!(f));
    }
    if let Some(f) = s["font_style"].as_str().filter(|f| !f.is_empty()) {
        k.insert("fontStyle".into(), json!(f));
    }
    // (a face known by a PostScript name has no style's word: its weight and slant say it, or another copy draws it plain)
    if s["font_style"].as_str().is_none_or(str::is_empty) {
        if let Some(w) = s["weight"].as_f64().filter(|w| (*w - 400.0).abs() > 0.5) {
            k.insert("weight".into(), json!(w));
        }
        if s["italic"] == true {
            k.insert("italic".into(), json!(true));
        }
        if let Some(ps) = s["postscript_name"].as_str().filter(|p| !p.is_empty()) {
            k.insert("postscriptName".into(), json!(ps));
        }
    }
    if let Some(c) = hex_of(&s["color"]) {
        k.insert("color".into(), json!(c));
    }
    for (from, to, by) in [
        ("size_pt", "size", 1.0),
        ("tracking", "tracking", 1.0),
        ("baseline_shift_pt", "baselineShift", 1.0),
        ("horizontal_scale", "horizontalScale", 100.0),
        ("vertical_scale", "verticalScale", 100.0),
    ] {
        if let Some(v) = s[from].as_f64() {
            k.insert(to.into(), json!(round3(v * by)));
        }
    }
    k.insert("leading".into(), num(&s["leading_pt"]).unwrap_or_else(|| json!("auto")));
    for (from, to) in [("faux_bold", "fauxBold"), ("faux_italic", "fauxItalic"), ("underline", "underline"), ("strikethrough", "strikethrough")] {
        if let Some(v) = s[from].as_bool() {
            k.insert(to.into(), json!(v));
        }
    }
    if let Some(l) = s["language"].as_str().filter(|l| !l.is_empty()) {
        k.insert("language".into(), json!(l));
    }
    k.insert(
        "caps".into(),
        json!(match s["caps"].as_str() {
            Some("AllCaps") => "all",
            Some("SmallCaps") => "small",
            _ => "normal",
        }),
    );
    k
}

/// A paragraph style of `type.info` as `type.setStyle`'s keys.
pub fn para_keys(s: &Value) -> Keys {
    let mut k = Keys::new();
    if let Some(a) = s["align"].as_str() {
        let a = match a {
            "Center" => "center",
            "Right" => "right",
            "JustifyLeft" => "justify",
            "JustifyCenter" => "justifyCenter",
            "JustifyRight" => "justifyRight",
            "JustifyAll" => "justifyAll",
            _ => "left",
        };
        k.insert("align".into(), json!(a));
    }
    for (from, to) in [
        ("first_line_indent_pt", "firstLineIndent"),
        ("start_indent_pt", "startIndent"),
        ("end_indent_pt", "endIndent"),
        ("space_before_pt", "spaceBefore"),
        ("space_after_pt", "spaceAfter"),
    ] {
        if let Some(v) = s[from].as_f64() {
            k.insert(to.into(), json!(round3(v)));
        }
    }
    if let Some(h) = s["hyphenate"].as_bool() {
        k.insert("hyphenate".into(), json!(h));
    }
    if let Some(n) = s["hyphenate_min_word"].as_u64() {
        k.insert("hyphenateMinWord".into(), json!(n));
    }
    k
}

/// The runs of `type.info` (`runs` or `paragraphs`), each read by `of`.
pub fn read_runs(list: &Value, of: fn(&Value) -> Keys) -> Vec<Run> {
    list.as_array()
        .into_iter()
        .flatten()
        .map(|r| Run { start: r["start"].as_u64().unwrap_or(0) as usize, end: r["end"].as_u64().unwrap_or(0) as usize, keys: of(&r["style"]) })
        .collect()
}

/// A type layer's outline in `document.inspect {textStyle}`: its first stroke effect that is on.
pub fn stroke_of(layer: &Value) -> Option<Stroke> {
    let on = |e: &&Value| e["id"] == "stroke" && e["fx"]["Stroke"]["common"]["enabled"] != false;
    let body = &layer["effects"]["items"].as_array()?.iter().find(on)?["fx"]["Stroke"];
    let width = body["size"].as_f64().unwrap_or(0.0) as f32;
    if width <= 0.0 {
        return None;
    }
    let color = hex_of(&body["paint"]["Color"]).unwrap_or_else(|| "#ffffff".into());
    Some(Stroke { width, color })
}

/// A type layer's second outline: its second stroke effect that is on, as far as it goes past the first.
pub fn stroke2_of(layer: &Value) -> Option<Stroke> {
    let on = |e: &&Value| e["id"] == "stroke" && e["fx"]["Stroke"]["common"]["enabled"] != false;
    let mut rings = layer["effects"]["items"].as_array()?.iter().filter(on).map(|e| &e["fx"]["Stroke"]);
    let (a, b) = (rings.next()?, rings.next()?);
    let width = (b["size"].as_f64().unwrap_or(0.0) - a["size"].as_f64().unwrap_or(0.0)) as f32;
    (width > 0.0).then(|| Stroke { width: round3(f64::from(width)) as f32, color: hex_of(&b["paint"]["Color"]).unwrap_or_else(|| "#000000".into()) })
}

/// A type layer's outer glow in `document.inspect {textStyle}`.
pub fn glow_of(layer: &Value) -> Option<Glow> {
    let g = effect(layer, "outerGlow", "OuterGlow")?;
    Some(Glow {
        color: hex_of(&g["paint"]["Color"]).unwrap_or_else(|| "#ffffff".into()),
        opacity: g["common"]["opacity"].as_f64().map_or(100.0, |v| round3(v * 100.0) as f32),
        size: g["size"].as_f64().map_or(0.0, round3) as f32,
    })
}

/// A type layer's effect `id` that is on, its body under `name`.
fn effect<'a>(layer: &'a Value, id: &str, name: &str) -> Option<&'a Value> {
    let body = &layer["effects"]["items"].as_array()?.iter().find(|e| e["id"] == id && e["fx"][name]["common"]["enabled"] != false)?["fx"][name];
    Some(body)
}

/// A type layer's gradient fill in `document.inspect {textStyle}`.
pub fn gradient_of(layer: &Value) -> Option<Gradient> {
    let g = &effect(layer, "gradientOverlay", "GradientOverlay")?["gradient"];
    // (a PSD keeps a stop's place in 4096ths: 3 decimals read the same before and after one)
    let stops: Vec<(f32, String)> = g["stops"].as_array()?.iter().filter_map(|s| Some((round3(s[0].as_f64()?) as f32, hex_of(&s[1])?))).collect();
    (stops.len() >= 2).then(|| Gradient {
        kind: if g["style"] == "Radial" { "radial" } else { "linear" }.into(),
        angle: g["angle"].as_f64().unwrap_or(90.0) as f32,
        stops,
    })
}

/// A type layer's shadow in `document.inspect {textStyle}`.
pub fn shadow_of(layer: &Value) -> Option<Shadow> {
    let s = effect(layer, "dropShadow", "DropShadow")?;
    let n = |k: &str, by: f64| s[k].as_f64().map_or(0.0, |v| (round3(v * by)) as f32);
    Some(Shadow {
        color: hex_of(&s["color"]).unwrap_or_else(|| "#000000".into()),
        opacity: s["common"]["opacity"].as_f64().map_or(100.0, |v| round3(v * 100.0) as f32),
        angle: n("angle", 1.0),
        distance: n("distance", 1.0),
        blur: n("size", 1.0),
        spread: n("spread", 100.0),
    })
}

/// What a character without a word about a key has.
fn char_default(k: &str) -> Option<Value> {
    Some(match k {
        "fauxBold" | "fauxItalic" | "underline" | "strikethrough" => json!(false),
        "caps" => json!("normal"),
        "tracking" | "baselineShift" => json!(0.0),
        "leading" => json!("auto"),
        "horizontalScale" | "verticalScale" => json!(100.0),
        _ => return None,
    })
}

fn para_default(k: &str) -> Option<Value> {
    Some(match k {
        "firstLineIndent" | "startIndent" | "endIndent" | "spaceBefore" | "spaceAfter" => json!(0.0),
        "hyphenate" => json!(false),
        "hyphenateMinWord" => Value::Null,
        _ => return None,
    })
}

fn same_value(a: &Value, b: &Value) -> bool {
    match (a.as_f64(), b.as_f64()) {
        (Some(x), Some(y)) => (x - y).abs() < 0.0015,
        _ => a == b,
    }
}

fn key_at(runs: &[Run], i: usize) -> Option<&Keys> {
    runs.iter().find(|r| i >= r.start && i < r.end).or(runs.last()).map(|r| &r.keys)
}

/// The cuts of a text's runs: their ends, in order.
fn cuts(runs: &[Run], out: &mut Vec<usize>) {
    for r in runs {
        out.push(r.start);
        out.push(r.end);
    }
}

/// What changed in a text's style from `(old_text, old)` to `(text, now)`: each part with the keys it needs, as few parts
/// as there can be (`None`: the whole text). Characters still there are compared with themselves; typed ones with the
/// character before them, which is what they get anyway. `default`: what a key missing before means.
fn diff(old_text: &str, old: &[Run], text: &str, now: &[Run], default: fn(&str) -> Option<Value>) -> Vec<(Option<[usize; 2]>, Keys)> {
    let (a, b): (Vec<char>, Vec<char>) = (old_text.chars().collect(), text.chars().collect());
    let n = b.len();
    if n == 0 || now.is_empty() {
        return vec![];
    }
    let head = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let tail = a.iter().rev().zip(b.iter().rev()).take(a.len().min(n) - head).take_while(|(x, y)| x == y).count();
    let to_old = |i: usize| -> usize {
        if i >= n - tail {
            i + a.len() - n
        } else if i < head {
            i
        } else {
            head.saturating_sub(1)
        }
    };
    // ---- the cuts: where either side's run ends, in the new text's characters
    let mut at = vec![0, n];
    cuts(now, &mut at);
    for r in old {
        for c in [r.start, r.end] {
            if c <= head {
                at.push(c);
            } else if c + tail >= a.len() {
                at.push((c + n).saturating_sub(a.len()));
            }
        }
    }
    at.retain(|c| *c <= n);
    at.sort_unstable();
    at.dedup();
    let mut parts: Vec<([usize; 2], Keys)> = vec![];
    for w in at.windows(2) {
        let (s, e) = (w[0], w[1]);
        let Some(new) = key_at(now, s) else { continue };
        let was = key_at(old, to_old(s));
        let mut changed = Keys::new();
        for (k, v) in new {
            let before = was.and_then(|o| o.get(k).cloned()).or_else(|| default(k));
            if before.as_ref().is_none_or(|x| !same_value(x, v)) {
                changed.insert(k.clone(), v.clone());
            }
        }
        match parts.last_mut() {
            Some((r, keys)) if *keys == changed => r[1] = e,
            _ => parts.push(([s, e], changed)),
        }
    }
    parts.into_iter().filter(|(_, k)| !k.is_empty()).map(|(r, k)| (if r == [0, n] { None } else { Some(r) }, k)).collect()
}

/// A text's characters' changes: each as the data of a `style` op.
pub fn char_changes(old_text: &str, old: &[Run], text: &str, now: &[Run]) -> Vec<Value> {
    with_range(diff(old_text, old, text, now, char_default))
}

/// A text's paragraphs' changes: each as the data of a `style` op.
pub fn para_changes(old_text: &str, old: &[Run], text: &str, now: &[Run]) -> Vec<Value> {
    with_range(diff(old_text, old, text, now, para_default))
}

fn with_range(parts: Vec<(Option<[usize; 2]>, Keys)>) -> Vec<Value> {
    parts
        .into_iter()
        .map(|(r, k)| {
            let mut m: serde_json::Map<String, Value> = k.into_iter().collect();
            if let Some(r) = r {
                m.insert("range".into(), json!(r));
            }
            Value::Object(m)
        })
        .collect()
}

/// What a new text's `create` op carries of its style, from its first run and paragraph: the rest goes in `style` ops.
pub fn create_keys(run: Option<&Run>, para: Option<&Run>) -> (Keys, Keys) {
    const IN_CREATE: [&str; 6] = ["font", "fontStyle", "size", "color", "leading", "tracking"];
    let chars: Keys = run
        .map_or(Keys::new(), |r| r.keys.iter().filter(|(k, v)| IN_CREATE.contains(&k.as_str()) && *v != "auto").map(|(k, v)| (k.clone(), v.clone())).collect());
    let paras: Keys = para.map_or(Keys::new(), |r| r.keys.iter().filter(|(k, _)| k.as_str() == "align").map(|(k, v)| (k.clone(), v.clone())).collect());
    (chars, paras)
}

// ---- the inspector's one look

/// The text alignments the panel offers, in their order (Capishot's other ones show none of them lit).
pub const ALIGNS: [(&str, &str, &str); 4] = [
    ("left", "align-left", "Alinear a la izquierda"),
    ("center", "align-center", "Centrar"),
    ("right", "align-right", "Alinear a la derecha"),
    ("justify", "align-justify", "Justificar: cada línea llena el ancho de la caja, la última a la izquierda"),
];

/// Whether `align` (as Capishot says it) is `want` of [`ALIGNS`]: its justified ones (justifyLeft…) are Justificar.
pub fn align_is(align: &str, want: &str) -> bool {
    align == want || (want == "justify" && align.starts_with("justify"))
}

/// What the inspector shows and sets: a text's style at its selected part or first character, or the next text's.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    /// The font's family, as Capishot names it, and its face ("Bold Italic").
    pub font: String,
    pub face: String,
    pub size: f32,
    /// `#rrggbb`.
    pub color: String,
    pub stroke: Option<Stroke>,
    /// Its fill when it isn't `color`.
    pub gradient: Option<Gradient>,
    pub shadow: Option<Shadow>,
    /// Its second outline, glow, opacity and orientation.
    pub extra: Extra,
    pub bold: bool,
    pub italic: bool,
    pub align: String,
    /// Line spacing in pt (None: automatic).
    pub leading: Option<f32>,
    pub caps: bool,
}

impl Default for Look {
    fn default() -> Self {
        Look {
            font: String::new(),
            face: String::new(),
            size: 24.0,
            color: "#000000".into(),
            stroke: None,
            gradient: None,
            shadow: None,
            extra: Extra::default(),
            bold: false,
            italic: false,
            align: "center".into(),
            leading: None,
            caps: false,
        }
    }
}

impl Look {
    /// A text's look at character `at`.
    pub fn of(runs: &[Run], paras: &[Run], stroke: Option<&Stroke>, at: usize) -> Look {
        let mut l = Look { stroke: stroke.cloned(), ..Look::default() };
        if let Some(k) = key_at(runs, at) {
            let s = |n: &str| k.get(n).and_then(Value::as_str).map(str::to_string);
            let b = |n: &str| k.get(n).and_then(Value::as_bool).unwrap_or(false);
            l.font = s("font").unwrap_or_default();
            l.face = s("fontStyle").unwrap_or_default();
            l.size = k.get("size").and_then(Value::as_f64).unwrap_or(24.0) as f32;
            l.color = s("color").unwrap_or_else(|| "#000000".into());
            l.bold = b("fauxBold");
            l.italic = b("fauxItalic");
            l.leading = k.get("leading").and_then(Value::as_f64).map(|v| v as f32);
            l.caps = k.get("caps").is_some_and(|c| c == "all");
        }
        if let Some(a) = key_at(paras, at).and_then(|k| k.get("align")).and_then(Value::as_str) {
            l.align = a.to_string();
        }
        l
    }

    /// A tag's look (`families`: the work's font files' families). A size of "auto" takes `size`.
    pub fn of_tag(t: &Tag, families: &HashMap<String, String>, size: f32) -> Look {
        Look {
            font: tag_family(t, families).unwrap_or_default(),
            face: String::new(),
            size: t.size.as_f64().map_or(size, |v| v as f32),
            color: if t.color.is_empty() { "#000000".into() } else { t.color.clone() },
            stroke: (t.stroke.width > 0.0)
                .then(|| Stroke { width: t.stroke.width, color: if t.stroke.color.is_empty() { "#ffffff".into() } else { t.stroke.color.clone() } }),
            gradient: t.gradient.clone(),
            shadow: t.shadow.clone(),
            extra: Extra::of_tag(t),
            bold: t.bold,
            italic: t.italic,
            align: if t.align.is_empty() { "center".into() } else { t.align.clone() },
            leading: None,
            caps: t.case == CAPS,
        }
    }

    /// What changes among its effects from `self` to `to`.
    pub fn fx_to(&self, to: &Look) -> FxChange {
        FxChange::between((self.stroke.as_ref(), self.gradient.as_ref(), self.shadow.as_ref()), (to.stroke.as_ref(), to.gradient.as_ref(), to.shadow.as_ref()))
            .with_extra(&self.extra, &to.extra)
    }

    /// The `type.setStyle` keys that take a text from `self` to `to`, its effects apart.
    pub fn keys_to(&self, to: &Look) -> Value {
        let mut m = serde_json::Map::new();
        if (self.font != to.font || self.face != to.face) && !to.font.is_empty() {
            m.insert("font".into(), json!(to.font));
            m.insert("fontStyle".into(), json!(if to.face.is_empty() { "Regular" } else { to.face.as_str() }));
        }
        if (self.size - to.size).abs() > 0.001 {
            m.insert("size".into(), json!(round3(to.size as f64)));
        }
        if self.color != to.color {
            m.insert("color".into(), json!(to.color));
        }
        if self.bold != to.bold {
            m.insert("fauxBold".into(), json!(to.bold));
        }
        if self.italic != to.italic {
            m.insert("fauxItalic".into(), json!(to.italic));
        }
        if self.align != to.align {
            m.insert("align".into(), json!(to.align));
        }
        if self.leading != to.leading {
            m.insert("leading".into(), to.leading.map_or(json!("auto"), |v| json!(round3(v as f64))));
        }
        if self.caps != to.caps {
            m.insert("caps".into(), json!(if to.caps { "all" } else { "normal" }));
        }
        Value::Object(m)
    }
}

// ---- tags

/// The case a tag in capitals says (script.rs).
pub const CAPS: &str = "MAYÚSCULAS";
pub const AS_IS: &str = "como está";

/// A tag's font's family: its file by the work's manifest, or the name it already is.
pub fn with_fonts(list: &[Tag]) -> std::borrow::Cow<'_, [Tag]> {
    if list.iter().all(|t| !t.font.is_empty()) {
        return std::borrow::Cow::Borrowed(list);
    }
    let texto = list.iter().find(|t| t.role == "dialogue" && !t.font.is_empty()).map(|t| t.font.clone()).unwrap_or_default();
    std::borrow::Cow::Owned(list.iter().map(|t| if t.font.is_empty() { Tag { font: texto.clone(), ..t.clone() } } else { t.clone() }).collect())
}

pub fn tag_family(t: &Tag, families: &HashMap<String, String>) -> Option<String> {
    let file = t.font.trim_start_matches("fonts/");
    if let Some(f) = families.get(file).or_else(|| families.get(&t.font)) {
        return Some(f.clone());
    }
    let is_file = [".ttf", ".otf", ".woff", ".woff2"].iter().any(|e| t.font.to_lowercase().ends_with(e));
    (!t.font.is_empty() && !is_file).then(|| t.font.clone())
}

/// A family's font file by the work's manifest (a tag keeps its font as a file).
pub fn file_of(family: &str, families: &HashMap<String, String>) -> Option<String> {
    let k = crate::fonts::key(family);
    let mut hits: Vec<&String> = families.iter().filter(|(_, f)| crate::fonts::key(f) == k).map(|(file, _)| file).collect();
    hits.sort();
    hits.first().map(|f| f.to_string())
}

/// A family's file of that face (else its first).
pub fn file_of_face(family: &str, face: &str, names: Names<'_>) -> Option<String> {
    let k = crate::fonts::key(family);
    let mut hits: Vec<&String> = names.families.iter().filter(|(_, f)| crate::fonts::key(f) == k).map(|(file, _)| file).collect();
    hits.sort();
    let want = plain_face(face);
    hits.iter().find(|f| names.faces.get(f.as_str()).is_some_and(|x| plain_face(x) == want)).or(hits.first()).map(|f| f.to_string())
}

/// Each font file's face in the font manifest (`family | style | file | ...`), the part `parse_manifest` leaves out.
pub fn manifest_faces(manifest: &str) -> HashMap<String, String> {
    manifest
        .lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .filter_map(|l| {
            let mut f = l.split('|').map(str::trim);
            let (_, face, file) = (f.next()?, f.next()?, f.next()?);
            Some((file.trim_start_matches("fonts/").to_string(), face.to_string()))
        })
        .collect()
}

/// `look` written into tag `t`, its name and role kept.
pub fn tag_with_look(t: &Tag, look: &Look, names: Names<'_>) -> Tag {
    // (the file of that face, when the manifest has one; a look with no font leaves the tag's)
    let font = if look.font.is_empty() { t.font.clone() } else { file_of_face(&look.font, &look.face, names).unwrap_or_else(|| look.font.clone()) };
    // (a font unchanged stays the file it was: two files may share a family)
    let font = if tag_family(t, names.families).is_some_and(|f| crate::fonts::key(&f) == crate::fonts::key(&look.font))
        && names.faces.get(t.font.trim_start_matches("fonts/")).is_none_or(|f| plain_face(f) == plain_face(&look.face))
    {
        t.font.clone()
    } else {
        font
    };
    Tag {
        name: t.name.clone(),
        role: t.role.clone(),
        soft_font: if font == t.font { t.soft_font } else { Some(false) },
        font,
        size: if look.size > 0.0 { json!(round3(look.size as f64)) } else { json!("auto") },
        color: look.color.clone(),
        stroke: look.stroke.as_ref().map_or(TagStroke { color: "#ffffff".into(), width: 0.0 }, |s| TagStroke { color: s.color.clone(), width: s.width }),
        gradient: look.gradient.clone(),
        shadow: look.shadow.clone(),
        stroke2: look.extra.stroke2.clone(),
        glow: look.extra.glow.clone(),
        opacity: (look.extra.opacity < 99.5).then_some(look.extra.opacity),
        vertical: look.extra.vertical.then_some(true),
        align: look.align.clone(),
        case: if look.caps { CAPS.into() } else { AS_IS.into() },
        italic: look.italic,
        bold: look.bold,
        ..t.clone()
    }
}

/// Why `name` can't be a new tag's name (script.rs check_tags: 1 to 3 words of letters and digits, no two alike), in the person's words.
pub fn tag_name_problem(name: &str, tags: &[Tag], own: Option<&str>) -> Option<&'static str> {
    let n = name.trim();
    if n.is_empty() {
        return Some("Escribe un nombre");
    }
    if n.split_whitespace().count() > 3 || !crate::guion::tag_name_ok(n) {
        return Some("De 1 a 3 palabras, con letras y números");
    }
    let k = crate::guion::norm_tag(n);
    if tags.iter().any(|t| crate::guion::norm_tag(&t.name) == k && own.is_none_or(|o| crate::guion::norm_tag(o) != k)) {
        return Some("Ya hay una etiqueta con ese nombre");
    }
    None
}

// ---- what a tag owns of a text, and what a text keeps
//
// A tag owns the font and its face, the colour, the outline, bold, italic, the alignment and capitals. A text keeps
// everything else (its words, place, turn, shape, perspective, line spacing) and its size: the size a tag says is for the
// next text placed, a placed one is fitted to its balloon. There is no record of what's a text's own: the PSD's runs are
// it. A value equal to the tag's follows the tag; a different one is the text's, or those words', and stays.

/// A text or a line with no tag is this one (script.rs).
pub const DEFAULT_TAG: &str = "TEXTO";

/// A colour taken for another this close (per channel): an agent's lettering samples the raw's near-black.
const SAME_COLOR: i32 = 16;

/// Font files' families and faces, as the manifest says them.
#[derive(Clone, Copy)]
pub struct Names<'a> {
    pub families: &'a HashMap<String, String>,
    pub faces: &'a HashMap<String, String>,
}

/// A text as the tags' rules read it.
#[derive(Clone, Copy)]
pub struct Text<'a> {
    pub text: &'a str,
    pub runs: &'a [Run],
    pub paras: &'a [Run],
    pub stroke: Option<&'a Stroke>,
    pub gradient: Option<&'a Gradient>,
    pub shadow: Option<&'a Shadow>,
    pub extra: &'a Extra,
}

/// How a text, or the part of it asked about, stands against its tag.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Differs {
    /// Most of it isn't what the tag says: there's a style to give the tag.
    pub main: bool,
    /// Some part of it isn't.
    pub part: bool,
}

impl Differs {
    pub fn any(self) -> bool {
        self.main || self.part
    }
}

/// What a tag says of a key: the `type.setStyle` keys of its characters. A font only when it names one; `fontStyle` beside
/// it when the manifest says the file's face.
pub fn tag_keys(t: &Tag, names: Names<'_>) -> Keys {
    let mut k = Keys::new();
    if let Some(f) = tag_family(t, names.families) {
        k.insert("font".into(), json!(f));
        if let Some(face) = names.faces.get(t.font.trim_start_matches("fonts/")).filter(|f| !f.is_empty()) {
            k.insert("fontStyle".into(), json!(face));
        }
    }
    k.insert("color".into(), json!(if t.color.is_empty() { "#000000" } else { &t.color }));
    k.insert("fauxBold".into(), json!(t.bold));
    k.insert("fauxItalic".into(), json!(t.italic));
    k.insert("caps".into(), json!(if t.case == CAPS { "all" } else { "normal" }));
    k
}

/// All a tag says of a text's effects.
pub fn tag_fx(t: &Tag) -> FxChange {
    let e = Extra::of_tag(t);
    FxChange {
        stroke: Some(tag_stroke(t)),
        gradient: Some(t.gradient.clone()),
        shadow: Some(t.shadow.clone()),
        stroke2: Some(e.stroke2),
        glow: Some(e.glow),
        opacity: Some(e.opacity),
        vertical: Some(e.vertical),
    }
}

fn tag_align(t: &Tag) -> &str {
    if t.align.is_empty() { "center" } else { &t.align }
}

fn tag_stroke(t: &Tag) -> Option<Stroke> {
    (t.stroke.width > 0.0).then(|| Stroke { width: t.stroke.width, color: if t.stroke.color.is_empty() { "#ffffff".into() } else { t.stroke.color.clone() } })
}

fn near_color(a: &str, b: &str) -> bool {
    match (crate::guion::rgb(a), crate::guion::rgb(b)) {
        (Some(x), Some(y)) => x.iter().zip(y).all(|(p, q)| (i32::from(*p) - i32::from(q)).abs() <= SAME_COLOR),
        _ => a.eq_ignore_ascii_case(b),
    }
}

/// A face's weight and slant: "Regular", "Roman", "Book" are all plain, labels differ from file to file.
fn plain_face(f: &str) -> String {
    let f = f.to_lowercase();
    let mut w: Vec<&str> = f
        .split(|c: char| !c.is_alphanumeric())
        .filter(|x| matches!(*x, "thin" | "light" | "medium" | "semibold" | "bold" | "extrabold" | "black" | "heavy" | "italic" | "oblique" | "condensed"))
        .collect();
    w.sort_unstable();
    w.join(" ")
}

/// A run's `k` the same as `want`: fonts by their family's key, colours near enough, numbers and the rest as they are.
fn same_key(keys: &Keys, k: &str, want: &Value) -> bool {
    let have = keys.get(k).cloned().or_else(|| char_default(k));
    // (a face not read says nothing)
    let Some(have) = have else { return k == "fontStyle" };
    match k {
        "font" => crate::fonts::key(have.as_str().unwrap_or_default()) == crate::fonts::key(want.as_str().unwrap_or_default()),
        // (a face not read says nothing; the plain one has many names)
        "fontStyle" => {
            have.as_str().is_none_or(str::is_empty) || plain_face(have.as_str().unwrap_or_default()) == plain_face(want.as_str().unwrap_or_default())
        }
        "color" => near_color(have.as_str().unwrap_or_default(), want.as_str().unwrap_or_default()),
        _ => same_value(&have, want),
    }
}

/// The characters of `s` in `[a, b)`.
fn slice(s: &str, a: usize, b: usize) -> String {
    s.chars().skip(a).take(b.saturating_sub(a)).collect()
}

/// A run is what the tag says of a key. Capitals the tag asks for may be the characters themselves (a tag's words are set
/// cased), and a tag that asks for none says nothing of characters typed in capitals.
fn run_is(keys: &Keys, k: &str, want: &Value, words: &str) -> bool {
    if k == "caps" {
        return want != "all" && keys.get("caps").is_none_or(|c| c != "all")
            || want == "all" && (keys.get("caps").is_some_and(|c| c == "all") || !words.chars().any(char::is_lowercase));
    }
    same_key(keys, k, want)
}

/// What of `a`'s extras isn't `b`'s, in the words a person reads.
fn extra_is(a: &Extra, b: &Extra) -> Vec<&'static str> {
    let mut out = vec![];
    if !stroke_is(a.stroke2.as_ref(), b.stroke2.as_ref()) {
        out.push("contorno 2");
    }
    if a.glow != b.glow {
        out.push("resplandor");
    }
    if !a.opacity_is(b.opacity) {
        out.push("opacidad");
    }
    if a.vertical != b.vertical {
        out.push("orientación");
    }
    out
}

fn stroke_is(a: Option<&Stroke>, b: Option<&Stroke>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(x), Some(y)) => (x.width - y.width).abs() < 0.05 && near_color(&x.color, &y.color),
        _ => false,
    }
}

/// The longest run, what the text as a whole looks like.
fn main_run(runs: &[Run]) -> Option<&Run> {
    runs.iter().max_by_key(|r| r.end.saturating_sub(r.start))
}

/// Where the longest run starts.
pub fn main_at(runs: &[Run]) -> usize {
    main_run(runs).map_or(0, |r| r.start)
}

/// How the text stands against tag `t`; `part`: only those characters are asked about. Size isn't the tag's (above).
pub fn differs(s: Text<'_>, t: &Tag, names: Names<'_>, part: Option<[usize; 2]>) -> Differs {
    let want = tag_keys(t, names);
    let run_differs = |r: &Run| want.iter().any(|(k, v)| !run_is(&r.keys, k, v, &slice(s.text, r.start, r.end)));
    if let Some([a, b]) = part {
        let hit = s.runs.iter().filter(|r| r.start < b && r.end > a).any(run_differs);
        return Differs { main: hit, part: hit };
    }
    let main_text = main_run(s.runs).is_some_and(run_differs);
    let align = main_run(s.paras).and_then(|p| p.keys.get("align")).and_then(Value::as_str).is_some_and(|a| a != tag_align(t));
    let e = Extra::of_tag(t);
    let main = main_text
        || align
        || !stroke_is(s.stroke, tag_stroke(t).as_ref())
        || s.gradient != t.gradient.as_ref()
        || s.shadow != t.shadow.as_ref()
        || !extra_is(s.extra, &e).is_empty();
    let part = s.runs.iter().any(run_differs) || s.paras.iter().any(|p| p.keys.get("align").and_then(Value::as_str).is_some_and(|a| a != tag_align(t)));
    Differs { main, part: main || part }
}

/// What differs, in the words a person reads (the same keys as `differs`, the size apart).
pub fn what_differs(s: Text<'_>, t: &Tag, names: Names<'_>) -> Vec<&'static str> {
    let want = tag_keys(t, names);
    let any = |ks: &[&str]| s.runs.iter().any(|r| ks.iter().any(|k| want.get(*k).is_some_and(|v| !run_is(&r.keys, k, v, &slice(s.text, r.start, r.end)))));
    let mut out = vec![];
    for (ks, words) in [
        (&["font", "fontStyle"][..], "fuente"),
        (&["color"][..], "color"),
        (&["fauxBold"][..], "negrita"),
        (&["fauxItalic"][..], "cursiva"),
        (&["caps"][..], "mayúsculas"),
    ] {
        if any(ks) {
            out.push(words);
        }
    }
    if !stroke_is(s.stroke, tag_stroke(t).as_ref()) {
        out.push("contorno");
    }
    if s.gradient != t.gradient.as_ref() {
        out.push("degradado");
    }
    if s.shadow != t.shadow.as_ref() {
        out.push("sombra");
    }
    out.extend(extra_is(s.extra, &Extra::of_tag(t)));
    if s.paras.iter().any(|p| p.keys.get("align").and_then(Value::as_str).is_some_and(|a| a != tag_align(t))) {
        out.push("alineación");
    }
    out
}

/// What to run on a text: its parts' `type.setStyle` keys (None: all of it), and its effects that change.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Restyle {
    pub parts: Vec<(Option<[usize; 2]>, Keys)>,
    pub fx: FxChange,
}

impl Restyle {
    pub fn is_empty(&self) -> bool {
        self.parts.is_empty() && self.fx.is_empty()
    }
}

/// The keys each run needs, neighbours asking the same joined; a part that's all of the text says no range.
fn parts_of(runs: &[Run], n: usize, of: impl Fn(&Run) -> Keys) -> Vec<(Option<[usize; 2]>, Keys)> {
    let mut parts: Vec<([usize; 2], Keys)> = vec![];
    for r in runs {
        let k = of(r);
        match parts.last_mut() {
            Some((at, have)) if *have == k && at[1] == r.start => at[1] = r.end,
            _ => parts.push(([r.start, r.end], k)),
        }
    }
    parts.into_iter().filter(|(_, k)| !k.is_empty()).map(|(r, k)| (if r == [0, n] { None } else { Some(r) }, k)).collect()
}

/// The text back to tag `t`: what differs dropped. `part`: only those characters (a word has no alignment or outline of its
/// own). `size`: the tag's size too, when one was chosen by hand (a chip on a text; Volver a leaves the balloon's).
pub fn to_tag(s: Text<'_>, t: &Tag, names: Names<'_>, part: Option<[usize; 2]>, size: bool) -> Restyle {
    let n = s.text.chars().count();
    let want = tag_keys(t, names);
    let pt = t.size.as_f64().filter(|_| size);
    let cut: Vec<Run> = match part {
        Some([a, b]) => {
            s.runs.iter().filter(|r| r.start < b && r.end > a).map(|r| Run { start: r.start.max(a), end: r.end.min(b), keys: r.keys.clone() }).collect()
        }
        None => s.runs.to_vec(),
    };
    let mut parts = parts_of(&cut, n, |r| {
        let words = slice(s.text, r.start, r.end);
        let mut out = Keys::new();
        for (k, v) in &want {
            // (asked for by hand: its colour as it is, not one near it)
            let exact = k == "color" && r.keys.get("color").and_then(Value::as_str).is_some_and(|c| !c.eq_ignore_ascii_case(v.as_str().unwrap_or_default()));
            if exact || !run_is(&r.keys, k, v, &words) {
                out.insert(k.clone(), v.clone());
            }
        }
        // (a font changing says its face: a face of the old one isn't this one's)
        if out.contains_key("font") && !out.contains_key("fontStyle") {
            out.insert("fontStyle".into(), want.get("fontStyle").cloned().unwrap_or_else(|| json!("Regular")));
        }
        if let Some(p) = pt.filter(|p| r.keys.get("size").and_then(Value::as_f64).is_none_or(|v| (v - p).abs() > 0.05)) {
            out.insert("size".into(), json!(round3(p)));
        }
        out
    });
    if part.is_some() {
        return Restyle { parts, fx: FxChange::default() };
    }
    parts.extend(parts_of(s.paras, n, |p| {
        let mut out = Keys::new();
        if p.keys.get("align").and_then(Value::as_str).is_none_or(|a| a != tag_align(t)) {
            out.insert("align".into(), json!(tag_align(t)));
        }
        out
    }));
    let new = tag_stroke(t);
    let fx = FxChange {
        stroke: (!stroke_is(s.stroke, new.as_ref())).then_some(new),
        gradient: (s.gradient != t.gradient.as_ref()).then(|| t.gradient.clone()),
        shadow: (s.shadow != t.shadow.as_ref()).then(|| t.shadow.clone()),
        ..FxChange::default()
    }
    .with_extra(s.extra, &Extra::of_tag(t));
    Restyle { parts, fx }
}

/// The style of a text placed with no tag to style it: Capishot's own, what a tag's first style is told apart from (a value
/// still this one is nothing the text set itself).
pub fn plain_tag(name: &str) -> Tag {
    Tag {
        name: name.to_string(),
        font: "Inter".into(),
        size: json!(12.0),
        color: "#000000".into(),
        stroke: TagStroke { color: "#ffffff".into(), width: 0.0 },
        align: "center".into(),
        case: AS_IS.into(),
        ..Tag::default()
    }
}

/// What a change of a tag from `old` to `new` asks of its texts, as a `style` op's data: the keys that changed, and in
/// `from` what they said: only what still says that follows (`follow_text`). The work's other pages get this; a size chosen
/// by hand reaches only what had the size chosen before.
pub fn tag_change(old: &Tag, new: &Tag, names: Names<'_>) -> Value {
    let (a, b) = (tag_keys(old, names), tag_keys(new, names));
    let (mut to, mut from) = (serde_json::Map::new(), serde_json::Map::new());
    for (k, v) in &b {
        let was = a.get(k);
        if was != Some(v) {
            to.insert(k.clone(), v.clone());
            from.insert(k.clone(), was.cloned().unwrap_or(Value::Null));
        }
    }
    // (a font with no face said: the new font's plain one)
    if to.contains_key("font") && !to.contains_key("fontStyle") {
        to.insert("fontStyle".into(), json!("Regular"));
    }
    if let (Some(x), Some(y)) = (old.size.as_f64(), new.size.as_f64())
        && (x - y).abs() > 0.001
    {
        to.insert("size".into(), json!(round3(y)));
        from.insert("size".into(), json!(round3(x)));
    }
    if tag_align(old) != tag_align(new) {
        to.insert("align".into(), json!(tag_align(new)));
        from.insert("align".into(), json!(tag_align(old)));
    }
    let (sa, sb) = (tag_stroke(old), tag_stroke(new));
    if sa != sb {
        to.insert("stroke".into(), stroke_said(sb.as_ref()));
        from.insert("stroke".into(), stroke_said(sa.as_ref()));
    }
    if old.gradient != new.gradient {
        to.insert("gradient".into(), json!(new.gradient));
        from.insert("gradient".into(), json!(old.gradient));
    }
    if old.shadow != new.shadow {
        to.insert("shadow".into(), json!(new.shadow));
        from.insert("shadow".into(), json!(old.shadow));
    }
    let (ea, eb) = (Extra::of_tag(old), Extra::of_tag(new));
    let was = FxChange { stroke2: Some(ea.stroke2.clone()), glow: Some(ea.glow.clone()), opacity: Some(ea.opacity), vertical: Some(ea.vertical), ..FxChange::default() }.op();
    for (k, v) in FxChange::default().with_extra(&ea, &eb).op() {
        from.insert(k.clone(), was.get(&k).cloned().unwrap_or(Value::Null));
        to.insert(k, v);
    }
    if to.is_empty() {
        return json!({});
    }
    to.insert("from".into(), Value::Object(from));
    Value::Object(to)
}

/// What a `style` op with `from` does on this text: each run and paragraph that still says what `from` says takes the new
/// value; the rest are the text's own and stay. The same rule as page.py's `follow_text`.
pub fn follow_text(s: Text<'_>, change: &Value) -> Restyle {
    let n = s.text.chars().count();
    let from = &change["from"];
    let list = |para: bool| -> Vec<(&String, &Value)> {
        change
            .as_object()
            .into_iter()
            .flatten()
            .filter(|(k, _)| k.as_str() != "from" && !FxChange::KEYS.contains(&k.as_str()) && (k.as_str() == "align") == para)
            .collect()
    };
    let chars = list(false);
    let mut parts = parts_of(s.runs, n, |r| {
        let mut out = Keys::new();
        let font_stays = from.get("font").is_some_and(|f| !same_key(&r.keys, "font", f));
        for (k, v) in &chars {
            // (a face goes with its font: the text's own font keeps its own face)
            if k.as_str() == "fontStyle" {
                if !font_stays {
                    out.insert((*k).clone(), (*v).clone());
                }
                continue;
            }
            if from.get(k.as_str()).is_some_and(|f| same_key(&r.keys, k, f)) {
                out.insert((*k).clone(), (*v).clone());
            }
        }
        out
    });
    if let Some((k, v)) = list(true).first() {
        parts.extend(parts_of(s.paras, n, |p| {
            let mut out = Keys::new();
            if p.keys.get(k.as_str()).is_some_and(|a| Some(a) == from.get(k.as_str())) {
                out.insert((*k).clone(), (*v).clone());
            }
            out
        }));
    }
    // (an effect moves only if it's still what the tag said; `from` says it, a tag from before a gradient says nothing: none)
    let said = FxChange::of_op(change);
    let was = FxChange::of_op(from);
    let fx = FxChange {
        stroke: said.stroke.filter(|_| stroke_is(s.stroke, was.stroke.clone().flatten().as_ref())),
        gradient: said.gradient.filter(|_| s.gradient == was.gradient.clone().flatten().as_ref()),
        shadow: said.shadow.filter(|_| s.shadow == was.shadow.clone().flatten().as_ref()),
        stroke2: said.stroke2.filter(|_| stroke_is(s.extra.stroke2.as_ref(), was.stroke2.clone().flatten().as_ref())),
        glow: said.glow.filter(|_| s.extra.glow == was.glow.clone().flatten()),
        opacity: said.opacity.filter(|_| s.extra.opacity_is(was.opacity.unwrap_or(100.0))),
        vertical: said.vertical.filter(|_| s.extra.vertical == was.vertical.unwrap_or(false)),
    };
    Restyle { parts, fx }
}

/// A part's keys as `type.setStyle` takes them.
pub fn part_params(layer: &Value, range: Option<[usize; 2]>, keys: &Keys) -> Value {
    let mut m: serde_json::Map<String, Value> = keys.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    m.insert("layer".into(), layer.clone());
    if let Some(r) = range {
        m.insert("range".into(), json!(r));
    }
    Value::Object(m)
}

// ---- the list of texts

/// A row of the panel's list of texts.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub id: u64,
    pub name: String,
    pub text: String,
    /// The same text in the page's base language.
    pub base: Option<String>,
    /// Its letters much smaller than its twin's in another language: that language, and how much of them (%).
    pub small: Option<(String, u32)>,
}

/// `fragment_<item>_<k>`: its item and place.
fn fragment(name: &str) -> Option<(u64, u64)> {
    let mut it = name.strip_prefix("fragment_")?.split('_');
    Some((it.next()?.parse().ok()?, it.next().and_then(|k| k.parse().ok()).unwrap_or(0)))
}

/// What the list sorts by: the page's items are in reading order; a text of no item goes after them, top to bottom.
pub fn reading_key(name: &str, bounds: [f64; 4]) -> (u8, u64, u64, i64, i64) {
    match fragment(name) {
        Some((n, k)) => (0, n, k, 0, 0),
        None => (1, 0, 0, bounds[1] as i64, bounds[0] as i64),
    }
}

/// The nearest of `places` to document point `at`, its distance to the box: (their id, `[x, y, w, h]`).
pub fn nearest<'a, I: IntoIterator<Item = (u64, &'a [f64; 4])>>(places: I, at: [f64; 2]) -> Option<u64> {
    let dist = |b: &[f64; 4]| {
        let dx = (b[0] - at[0]).max(at[0] - (b[0] + b[2])).max(0.0);
        let dy = (b[1] - at[1]).max(at[1] - (b[1] + b[3])).max(0.0);
        dx * dx + dy * dy
    };
    let mut best: Option<(u64, f64)> = None;
    for (id, b) in places {
        let d = dist(b);
        if best.is_none_or(|(i, x)| d < x || (d == x && id < i)) {
            best = Some((id, d));
        }
    }
    best.map(|(id, _)| id)
}

/// The smallest of `places` with document point `at` inside: a click's text.
pub fn under<'a, I: IntoIterator<Item = (u64, &'a [f64; 4])>>(places: I, at: [f64; 2]) -> Option<u64> {
    let mut best: Option<(u64, f64)> = None;
    for (id, b) in places {
        if at[0] >= b[0] && at[0] <= b[0] + b[2] && at[1] >= b[1] && at[1] <= b[1] + b[3] {
            let area = b[2] * b[3];
            if best.is_none_or(|(i, x)| area < x || (area == x && id < i)) {
                best = Some((id, area));
            }
        }
    }
    best.map(|(id, _)| id)
}

/// The bounding box of a quad `[x, y, w, h]`.
pub fn quad_bounds(q: &[[f64; 2]; 4]) -> [f64; 4] {
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for p in q {
        (x0, y0, x1, y1) = (x0.min(p[0]), y0.min(p[1]), x1.max(p[0]), y1.max(p[1]));
    }
    [x0, y0, x1 - x0, y1 - y0]
}

/// A box as a quad, clockwise from the top-left.
pub fn box_quad(b: [f64; 4]) -> [[f64; 2]; 4] {
    [[b[0], b[1]], [b[0] + b[2], b[1]], [b[0] + b[2], b[1] + b[3]], [b[0], b[1] + b[3]]]
}

/// Two quads with the same corners, a pixel apart at most: a perspective op this copy of the page already shows.
pub fn same_quad(a: &[[f64; 2]; 4], b: &[[f64; 2]; 4]) -> bool {
    a.iter().zip(b).all(|(p, q)| (p[0] - q[0]).abs() <= 1.0 && (p[1] - q[1]).abs() <= 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    static NO_EXTRA: Extra = Extra { stroke2: None, glow: None, opacity: 100.0, vertical: false };

    fn run(start: usize, end: usize, keys: &[(&str, Value)]) -> Run {
        Run { start, end, keys: keys.iter().map(|(k, v)| (k.to_string(), v.clone())).collect() }
    }

    #[test]
    fn a_change_of_the_whole_text_says_no_range() {
        let a = [run(0, 4, &[("color", json!("#000000")), ("size", json!(20.0))])];
        let b = [run(0, 4, &[("color", json!("#ff0000")), ("size", json!(20.0))])];
        assert_eq!(char_changes("HOLA", &a, "HOLA", &b), [json!({"color": "#ff0000"})]);
        assert_eq!(char_changes("HOLA", &a, "HOLA", &a), Vec::<Value>::new());
    }

    #[test]
    fn a_change_of_a_part_says_its_range() {
        let a = [run(0, 4, &[("color", json!("#000000"))])];
        let b = [run(0, 2, &[("color", json!("#000000"))]), run(2, 4, &[("color", json!("#ff0000"))])];
        assert_eq!(char_changes("HOLA", &a, "HOLA", &b), [json!({"color": "#ff0000", "range": [2, 4]})]);
        // and back: the two parts that were become one op
        assert_eq!(char_changes("HOLA", &b, "HOLA", &a), [json!({"color": "#000000", "range": [2, 4]})]);
    }

    #[test]
    fn a_style_over_two_parts_that_differ_is_one_op() {
        let a = [run(0, 2, &[("fauxBold", json!(true)), ("size", json!(20))]), run(2, 4, &[("fauxBold", json!(false)), ("size", json!(20))])];
        let b = [run(0, 2, &[("fauxBold", json!(true)), ("size", json!(30))]), run(2, 4, &[("fauxBold", json!(false)), ("size", json!(30))])];
        assert_eq!(char_changes("HOLA", &a, "HOLA", &b), [json!({"size": 30})]);
    }

    #[test]
    fn typed_words_alone_are_no_style_change() {
        let a = [run(0, 4, &[("color", json!("#000000"))])];
        let b = [run(0, 9, &[("color", json!("#000000"))])];
        assert_eq!(char_changes("HOLA", &a, "HOLA MUND", &b), Vec::<Value>::new());
        // (a part kept its style with words typed before it)
        let a = [run(0, 2, &[("color", json!("#000000"))]), run(2, 4, &[("color", json!("#ff0000"))])];
        let b = [run(0, 5, &[("color", json!("#000000"))]), run(5, 7, &[("color", json!("#ff0000"))])];
        assert_eq!(char_changes("HOLA", &a, "HOxxxLA", &b), Vec::<Value>::new());
        // (typed words in another colour: said)
        let b = [run(0, 2, &[("color", json!("#000000"))]), run(2, 5, &[("color", json!("#00ff00"))]), run(5, 7, &[("color", json!("#ff0000"))])];
        assert_eq!(char_changes("HOLA", &a, "HOxxxLA", &b), [json!({"color": "#00ff00", "range": [2, 5]})]);
    }

    #[test]
    fn a_key_never_seen_counts_from_its_default() {
        let a = [run(0, 4, &[("size", json!(20))])];
        let b = [run(0, 4, &[("size", json!(20)), ("fauxBold", json!(false)), ("font", json!("X"))])];
        assert_eq!(char_changes("HOLA", &a, "HOLA", &b), [json!({"font": "X"})]);
    }

    #[test]
    fn paragraphs_are_compared_apart() {
        let a = [run(0, 3, &[("align", json!("center"))]), run(3, 5, &[("align", json!("center"))])];
        let b = [run(0, 3, &[("align", json!("center"))]), run(3, 5, &[("align", json!("left"))])];
        assert_eq!(para_changes("AB\nCD", &a, "AB\nCD", &b), [json!({"align": "left", "range": [3, 5]})]);
    }

    #[test]
    fn inspected_styles_read_as_keys() {
        let s = json!({"font_family": "Komika", "font_style": "Bold", "size_pt": 24.0004, "color": {"mode": "Rgb", "c": [1.0, 0.0, 0.5, 0.0], "alpha": 1.0}, "tracking": 0.0, "leading_pt": null,
            "faux_bold": true, "faux_italic": false, "caps": "AllCaps", "horizontal_scale": 1.0, "vertical_scale": 1.0, "baseline_shift_pt": 0.0, "underline": false, "strikethrough": false});
        let k = char_keys(&s);
        assert_eq!(k["font"], "Komika");
        assert_eq!(k["size"], json!(24.0));
        assert_eq!(k["color"], "#ff0080");
        assert_eq!(k["leading"], "auto");
        assert_eq!(k["fauxBold"], true);
        assert_eq!(k["caps"], "all");
        assert_eq!(k["horizontalScale"], json!(100.0));
        let p = para_keys(&json!({"align": "JustifyAll", "start_indent_pt": 3.0}));
        assert_eq!((&p["align"], &p["startIndent"]), (&json!("justifyAll"), &json!(3.0)));
    }

    #[test]
    fn a_look_read_at_a_character() {
        let runs = [
            run(0, 2, &[("color", json!("#111111")), ("size", json!(10.0)), ("font", json!("A"))]),
            run(2, 4, &[("color", json!("#222222")), ("size", json!(20.0)), ("fauxBold", json!(true)), ("leading", json!(30.0))]),
        ];
        let paras = [run(0, 4, &[("align", json!("right"))])];
        let l = Look::of(&runs, &paras, None, 3);
        assert_eq!((l.color.as_str(), l.size, l.bold, l.leading, l.align.as_str()), ("#222222", 20.0, true, Some(30.0), "right"));
        assert_eq!(Look::of(&runs, &paras, None, 0).leading, None);
    }

    #[test]
    fn one_key_at_a_time_from_look_to_look() {
        let a = Look { font: "A".into(), ..Look::default() };
        assert_eq!(a.keys_to(&a), json!({}));
        assert_eq!(a.keys_to(&Look { bold: true, ..a.clone() }), json!({"fauxBold": true}));
        assert_eq!(a.keys_to(&Look { font: "B".into(), ..a.clone() }), json!({"font": "B", "fontStyle": "Regular"}));
        assert_eq!(a.keys_to(&Look { leading: Some(30.0), ..a.clone() }), json!({"leading": 30.0}));
        assert_eq!(Look { leading: Some(30.0), ..a.clone() }.keys_to(&a), json!({"leading": "auto"}));
        assert_eq!(a.keys_to(&Look { caps: true, ..a.clone() }), json!({"caps": "all"}));
    }

    fn families() -> HashMap<String, String> {
        HashMap::from([("komika.ttf".to_string(), "Komika".to_string()), ("x/wild.otf".to_string(), "Wild Words".to_string())])
    }

    fn tag(name: &str) -> Tag {
        Tag {
            name: name.into(),
            role: "shout".into(),
            font: "komika.ttf".into(),
            size: json!("auto"),
            color: "#112233".into(),
            align: "center".into(),
            case: AS_IS.into(),
            ..Tag::default()
        }
    }

    #[test]
    fn a_tag_as_a_look_and_a_look_as_a_tag() {
        let t = tag("GRITO");
        let l = Look::of_tag(&t, &families(), 31.0);
        assert_eq!((l.font.as_str(), l.size, l.color.as_str()), ("Komika", 31.0, "#112233"));
        let faces = HashMap::new();
        let names = Names { families: &families(), faces: &faces };
        let n = tag_with_look(
            &t,
            &Look { font: "Wild Words".into(), bold: true, stroke: Some(Stroke { width: 3.0, color: "#ffffff".into() }), ..l.clone() },
            names,
        );
        assert_eq!((n.font.as_str(), n.bold, n.stroke.width, n.size.clone(), n.role.as_str()), ("x/wild.otf", true, 3.0, json!(31.0), "shout"));
        // (the font it had stays the file it was; an automatic size stays automatic through a size of none)
        let same = tag_with_look(&t, &Look { size: 0.0, ..l.clone() }, names);
        assert_eq!((same.font.as_str(), same.size.clone()), ("komika.ttf", json!("auto")));
    }

    #[test]
    fn a_files_face_in_the_manifest() {
        let f = manifest_faces("# note\nCC Wild | Bold Italic | fonts/a/w.ttf | Latn | - | - | - | x\nKomika | Regular | fonts/k.ttf\nnada\n");
        assert_eq!((f["a/w.ttf"].as_str(), f["k.ttf"].as_str(), f.len()), ("Bold Italic", "Regular", 2));
    }

    #[test]
    fn a_tags_name_is_checked_as_the_server_does() {
        let tags = [tag("GRITO"), tag("Narración")];
        assert_eq!(tag_name_problem("  ", &tags, None), Some("Escribe un nombre"));
        assert_eq!(tag_name_problem("uno dos tres cuatro", &tags, None), Some("De 1 a 3 palabras, con letras y números"));
        assert_eq!(tag_name_problem("SFX 2", &tags, None), None);
        assert_eq!(tag_name_problem("SFX1", &tags, None), None);
        assert_eq!(tag_name_problem("12", &tags, None), Some("De 1 a 3 palabras, con letras y números"), "at least a letter");
        assert_eq!(tag_name_problem("SFX-1", &tags, None), Some("De 1 a 3 palabras, con letras y números"));
        assert_eq!(tag_name_problem(&"a".repeat(41), &tags, None), Some("De 1 a 3 palabras, con letras y números"));
        assert_eq!(tag_name_problem("narracion", &tags, None), Some("Ya hay una etiqueta con ese nombre"));
        assert_eq!(tag_name_problem("GRITO", &tags, Some("grito")), None);
        assert_eq!(tag_name_problem("Cartel", &tags, None), None);
    }

    fn text_runs(color: &str) -> Vec<Run> {
        vec![run(
            0,
            9,
            &[
                ("font", json!("Komika")),
                ("fontStyle", json!("Regular")),
                ("color", json!(color)),
                ("size", json!(31.0)),
                ("fauxBold", json!(false)),
                ("fauxItalic", json!(false)),
                ("caps", json!("normal")),
            ],
        )]
    }

    fn paras() -> Vec<Run> {
        vec![run(0, 9, &[("align", json!("center"))])]
    }

    fn txt<'a>(runs: &'a [Run], paras: &'a [Run], stroke: Option<&'a Stroke>) -> Text<'a> {
        Text { text: "HOLA AMIG", runs, paras, stroke, gradient: None, shadow: None, extra: &NO_EXTRA }
    }

    fn names_of<'a>(f: &'a HashMap<String, String>, g: &'a HashMap<String, String>) -> Names<'a> {
        Names { families: f, faces: g }
    }

    #[test]
    fn what_differs_from_a_tag() {
        let (f, g) = (families(), HashMap::new());
        let n = names_of(&f, &g);
        let t = tag("GRITO");
        let (r, p) = (text_runs("#112233"), paras());
        assert_eq!(differs(txt(&r, &p, None), &t, n, None), Differs::default());
        // (the size fitted to its balloon, an agent's near colour: the tag's still)
        let mut fitted = text_runs("#14242f");
        fitted[0].keys.insert("size".into(), json!(77.0));
        assert_eq!(differs(txt(&fitted, &p, None), &t, n, None), Differs::default());
        // (its colour, its outline, its alignment, its font: the whole text)
        let red = text_runs("#ff0000");
        assert_eq!(differs(txt(&red, &p, None), &t, n, None), Differs { main: true, part: true });
        let st = Stroke { width: 2.0, color: "#ffffff".into() };
        assert!(differs(txt(&r, &p, Some(&st)), &t, n, None).main);
        assert!(differs(txt(&r, &[run(0, 9, &[("align", json!("left"))])], None), &t, n, None).main);
        // (one word: the part, not the whole; asked about those words, they do)
        let mut word = text_runs("#112233");
        word[0].end = 5;
        word.push(run(5, 9, &[("font", json!("Komika")), ("color", json!("#ff0000"))]));
        assert_eq!(differs(txt(&word, &p, None), &t, n, None), Differs { main: false, part: true });
        assert!(differs(txt(&word, &p, None), &t, n, Some([5, 9])).main);
        assert!(!differs(txt(&word, &p, None), &t, n, Some([0, 4])).any());
        // (capitals the tag asks for may be the characters themselves)
        let caps = Tag { case: CAPS.into(), ..t.clone() };
        assert!(!differs(txt(&r, &p, None), &caps, n, None).any());
        let lower = Text { text: "hola amig", runs: &r, paras: &p, stroke: None, gradient: None, shadow: None, extra: &NO_EXTRA };
        assert!(differs(lower, &caps, n, None).main);
    }

    #[test]
    fn back_to_a_tag_drops_only_what_differs() {
        let (f, g) = (families(), HashMap::new());
        let n = names_of(&f, &g);
        let t = tag("GRITO");
        let p = paras();
        let mut word = text_runs("#112233");
        word[0].end = 5;
        word.push(run(5, 9, &[("font", json!("Otra")), ("color", json!("#ff0000")), ("size", json!(31.0))]));
        let st = Stroke { width: 2.0, color: "#ffffff".into() };
        let all = to_tag(txt(&word, &p, Some(&st)), &t, n, None, false);
        assert_eq!(all.parts.len(), 1);
        assert_eq!(all.parts[0].0, Some([5, 9]));
        assert_eq!(all.parts[0].1["color"], "#112233");
        assert_eq!((&all.parts[0].1["font"], &all.parts[0].1["fontStyle"]), (&json!("Komika"), &json!("Regular")));
        assert_eq!(all.fx.stroke, Some(None));
        // (the words alone; nothing of the size unless a chip asks it)
        let w = to_tag(txt(&word, &p, Some(&st)), &t, n, Some([6, 8]), false);
        assert_eq!((w.parts[0].0, w.fx.stroke.clone()), (Some([6, 8]), None));
        let big = Tag { size: json!(40.0), ..t.clone() };
        let r = text_runs("#112233");
        assert!(to_tag(txt(&r, &p, None), &big, n, None, false).is_empty());
        assert_eq!(to_tag(txt(&r, &p, None), &big, n, None, true).parts, [(None, [("size".to_string(), json!(40.0))].into_iter().collect())]);
    }

    #[test]
    fn a_tag_updated_touches_only_what_follows_it() {
        let (f, g) = (families(), HashMap::new());
        let n = names_of(&f, &g);
        let a = tag("GRITO");
        let b = Tag { color: "#ff0000".into(), stroke: TagStroke { color: "#000000".into(), width: 2.0 }, ..a.clone() };
        let ch = tag_change(&a, &b, n);
        assert_eq!(ch["color"], "#ff0000");
        assert_eq!(ch["from"]["color"], "#112233");
        assert_eq!(ch["stroke"], json!({"width": 2.0, "color": "#000000"}));
        assert_eq!(tag_change(&a, &a, n), json!({}));
        let p = paras();
        // (a text of the tag's colour, an agent's near colour: they follow)
        let r = text_runs("#112233");
        let got = follow_text(txt(&r, &p, None), &ch);
        assert_eq!(got.parts, [(None, [("color".to_string(), json!("#ff0000"))].into_iter().collect())]);
        assert_eq!(got.fx.stroke, Some(Some(Stroke { width: 2.0, color: "#000000".into() })));
        assert_eq!(follow_text(txt(&text_runs("#14242f"), &p, None), &ch).parts.len(), 1);
        // (one with its own colour and outline: they stay)
        let own = text_runs("#00ff00");
        let st = Stroke { width: 5.0, color: "#00ff00".into() };
        assert!(follow_text(txt(&own, &p, Some(&st)), &ch).is_empty());
        // (one word its own: the rest follows around it)
        let mut word = text_runs("#112233");
        word[0].end = 5;
        word.push(run(5, 9, &[("color", json!("#00ff00"))]));
        let got = follow_text(txt(&word, &p, None), &ch);
        assert_eq!(got.parts.len(), 1);
        assert_eq!(got.parts[0].0, Some([0, 5]));
        // (a font: its face with it, only where the font followed)
        let c = Tag { font: "x/wild.otf".into(), ..a.clone() };
        let ch = tag_change(&a, &c, n);
        assert_eq!((&ch["font"], &ch["fontStyle"], &ch["from"]["font"]), (&json!("Wild Words"), &json!("Regular"), &json!("Komika")));
        let got = follow_text(txt(&r, &p, None), &ch);
        assert_eq!((&got.parts[0].1["font"], &got.parts[0].1["fontStyle"]), (&json!("Wild Words"), &json!("Regular")));
        let mut other = text_runs("#112233");
        other[0].keys.insert("font".into(), json!("Agente"));
        other[0].keys.insert("fontStyle".into(), json!("Bold"));
        assert!(follow_text(txt(&other, &p, None), &ch).is_empty());
        // (a size chosen by hand reaches only the texts at the one before; from automatic, none: they're fitted)
        let s1 = Tag { size: json!(31.0), ..a.clone() };
        let s2 = Tag { size: json!(40.0), ..a.clone() };
        assert_eq!(follow_text(txt(&r, &p, None), &tag_change(&s1, &s2, n)).parts[0].1["size"], json!(40.0));
        assert!(tag_change(&a, &s2, n).as_object().unwrap().is_empty());
        let mut far = text_runs("#112233");
        far[0].keys.insert("size".into(), json!(77.0));
        assert!(follow_text(txt(&far, &p, None), &tag_change(&s1, &s2, n)).is_empty());
        // (alignment by paragraph)
        let d = Tag { align: "left".into(), ..a.clone() };
        let two = [run(0, 3, &[("align", json!("center"))]), run(3, 9, &[("align", json!("right"))])];
        assert_eq!(
            follow_text(txt(&r, &two, None), &tag_change(&a, &d, n)).parts,
            [(Some([0, 3]), [("align".to_string(), json!("left"))].into_iter().collect())]
        );
    }

    #[test]
    fn a_second_outline_a_glow_opacity_and_vertical() {
        let names = (HashMap::new(), HashMap::new());
        let n = names_of(&names.0, &names.1);
        let ring = |w: f64, c: [f64; 3]| json!({"id": "stroke", "fx": {"Stroke": {"common": {"enabled": true}, "size": w, "paint": {"Color": {"c": c}}}}});
        let glow = json!({"id": "outerGlow", "fx": {"OuterGlow": {"common": {"enabled": true, "opacity": 0.8}, "size": 9.0, "paint": {"Color": {"c": [1.0, 0.0, 0.0]}}}}});
        let layer = json!({"opacity": 0.5, "text": {"style": {"orientation": "Vertical"}}, "effects": {"items": [ring(3.0, [0.0, 0.0, 0.0]), ring(7.0, [1.0, 1.0, 1.0]), glow]}});
        let e = Extra::of_layer(&layer);
        assert_eq!(e.stroke2, Some(Stroke { width: 4.0, color: "#ffffff".into() }), "the second as far as it goes past the first");
        assert_eq!(e.glow, Some(Glow { color: "#ff0000".into(), opacity: 80.0, size: 9.0 }));
        assert_eq!((e.opacity, e.vertical), (50.0, true));
        // ---- the first outline changes: the second keeps its own width past it
        let fx = FxChange { stroke: Some(Some(Stroke { width: 5.0, color: "#000000".into() })), ..FxChange::default() };
        let list = fx.list(&layer);
        assert_eq!(list.iter().map(|x| x["kind"].as_str().unwrap()).collect::<Vec<_>>(), ["stroke", "stroke", "outerGlow"]);
        assert_eq!((list[0]["params"]["size"].as_f64(), list[1]["params"]["size"].as_f64()), (Some(5.0), Some(9.0)));
        // (a second outline needs a first: none, none)
        let none = FxChange { stroke: Some(None), ..FxChange::default() };
        assert!(none.list(&layer).iter().all(|x| x["kind"] != "stroke"));
        // ---- an op says them, its opacity and orientation as the layer's commands
        let all = FxChange::default().with_extra(&Extra::default(), &e);
        assert_eq!(FxChange::of_op(&Value::Object(all.op())), all);
        let steps = all.steps(&json!(7), &layer);
        assert_eq!(steps.iter().map(|(c, _)| *c).collect::<Vec<_>>(), ["layer.layerStyle.replace", "layer.setProps", "type.orientation.vertical"]);
        assert_eq!(steps[1].1, json!({"layer": 7, "opacity": 0.5}));
        // ---- a tag says them; a text that follows takes a change, one with its own keeps it
        let a = tag("TEXTO");
        let b = Tag { glow: Some(Glow { color: "#ff0000".into(), opacity: 80.0, size: 9.0 }), opacity: Some(60.0), vertical: Some(true), ..a.clone() };
        let ch = tag_change(&a, &b, n);
        assert_eq!((&ch["orientation"], &ch["from"]["orientation"], &ch["opacity"], &ch["from"]["opacity"]), (&json!("vertical"), &json!("horizontal"), &json!(60.0), &json!(100.0)));
        let r = text_runs("#112233");
        let got = follow_text(txt(&r, &[], None), &ch);
        assert_eq!((got.fx.vertical, got.fx.opacity, got.fx.glow.clone()), (Some(true), Some(60.0), Some(b.glow.clone())));
        let own = Extra { opacity: 30.0, ..Extra::default() };
        let got = follow_text(Text { extra: &own, ..txt(&r, &[], None) }, &ch);
        assert_eq!(got.fx.opacity, None, "its own opacity stays");
        // (what differs from the tag, in words; back to the tag takes them)
        assert_eq!(what_differs(Text { extra: &own, ..txt(&r, &[], None) }, &a, n), ["opacidad"]);
        assert_eq!(to_tag(Text { extra: &own, ..txt(&r, &[], None) }, &a, n, None, false).fx.opacity, Some(100.0));
        // (a look saved in a tag keeps them)
        let look = Look { extra: e.clone(), ..Look::of_tag(&a, &names.0, 20.0) };
        let t = tag_with_look(&a, &look, n);
        assert_eq!(Extra::of_tag(&t), e);
    }

    #[test]
    fn a_gradient_and_a_shadow_read_back_as_they_were_said() {
        let g = Gradient { kind: "radial".into(), angle: 30.0, stops: vec![(0.0, "#ff0000".into()), (0.5, "#ffff00".into()), (1.0, "#0000ff".into())] };
        let sh = Shadow { color: "#cc0000".into(), opacity: 80.0, angle: 135.0, distance: 12.0, blur: 0.0, spread: 0.0 };
        let fx = FxChange { gradient: Some(Some(g.clone())), shadow: Some(Some(sh.clone())), ..FxChange::default() };
        // (what's asked is the effect's snapshot as Capishot keeps it; a shadow by its params, how it reads them back below)
        let list = fx.list(&json!({"effects": {"items": [{"id": "stroke", "fx": {"Stroke": {}}}, {"id": "dropShadow", "fx": {"DropShadow": {}}}]}}));
        assert_eq!(list.iter().map(|e| e["kind"].as_str().unwrap()).collect::<Vec<_>>(), ["stroke", "gradientOverlay", "dropShadow"]);
        let items = json!({"effects": {"items": [{"id": "gradientOverlay", "fx": list[1]["fx"]}, {"id": "dropShadow", "fx": {"DropShadow": {"common": {"enabled": true, "opacity": 0.8}, "color": {"c": [0.8, 0.0, 0.0, 0.0]}, "angle": 135.0, "distance": 12.0, "size": 0.0, "spread": 0.0}}}]}});
        assert_eq!(gradient_of(&items), Some(g.clone()));
        assert_eq!(shadow_of(&items), Some(sh.clone()));
        // ---- an op says them and says when they go
        let back = FxChange::of_op(&Value::Object(fx.op()));
        assert_eq!(back, fx);
        let none = FxChange { gradient: Some(None), shadow: Some(None), ..FxChange::default() };
        assert_eq!(FxChange::of_op(&Value::Object(none.op())), none);
    }

    #[test]
    fn a_tags_gradient_moves_only_the_texts_that_follow_it() {
        let names = (HashMap::new(), HashMap::new());
        let n = names_of(&names.0, &names.1);
        let a = tag("TEXTO");
        let g = Gradient { kind: "linear".into(), angle: 90.0, stops: vec![(0.0, "#ffcc00".into()), (1.0, "#ff3300".into())] };
        let b = Tag { gradient: Some(g.clone()), ..a.clone() };
        let ch = tag_change(&a, &b, n);
        let runs = text_runs("#000000");
        let p = paras();
        let plain = Text { gradient: None, ..txt(&runs, &p, None) };
        assert_eq!(follow_text(plain, &ch).fx.gradient, Some(Some(g.clone())));
        let own = Gradient { kind: "radial".into(), ..g.clone() };
        let its_own = Text { gradient: Some(&own), ..txt(&runs, &p, None) };
        assert_eq!(follow_text(its_own, &ch).fx.gradient, None);
        // ---- it counts as what differs, and Volver a takes it off
        assert!(differs(its_own, &a, n, None).main);
        assert!(what_differs(its_own, &a, n).contains(&"degradado"));
        assert_eq!(to_tag(its_own, &a, n, None, false).fx.gradient, Some(None));
    }

    #[test]
    fn places_on_the_page() {
        let a = [10.0, 10.0, 10.0, 10.0];
        let b = [100.0, 100.0, 50.0, 50.0];
        let c = [105.0, 105.0, 5.0, 5.0];
        let all = [(1, &a), (2, &b), (3, &c)];
        assert_eq!(nearest(all, [0.0, 0.0]), Some(1));
        assert_eq!(nearest(all, [300.0, 300.0]), Some(2));
        assert_eq!(under(all, [106.0, 106.0]), Some(3), "the smallest under the click");
        assert_eq!(under(all, [120.0, 120.0]), Some(2));
        assert_eq!(under(all, [50.0, 50.0]), None);
        assert_eq!(nearest::<[(u64, &[f64; 4]); 0]>([], [0.0, 0.0]), None);
        let mut k = [
            ("fragment_12_1", [0.0; 4]),
            ("mio", [5.0, 9.0, 1.0, 1.0]),
            ("fragment_2_2", [0.0; 4]),
            ("fragment_2_1", [0.0; 4]),
            ("otro", [5.0, 1.0, 1.0, 1.0]),
        ];
        k.sort_by_key(|(n, b)| reading_key(n, *b));
        assert_eq!(k.iter().map(|(n, _)| *n).collect::<Vec<_>>(), ["fragment_2_1", "fragment_2_2", "fragment_12_1", "otro", "mio"]);
    }

    #[test]
    fn a_perspective_already_there_is_known_by_its_corners() {
        let q = [[10.0, 10.0], [50.0, 12.0], [55.0, 40.0], [8.0, 38.0]];
        assert_eq!(quad_bounds(&q), [8.0, 10.0, 47.0, 30.0]);
        assert!(same_quad(&q, &q));
        // (the same bounds aren't the same perspective)
        assert!(!same_quad(&q, &[[8.0, 10.0], [55.0, 10.0], [55.0, 40.0], [8.0, 40.0]]));
        assert_eq!(box_quad([1.0, 2.0, 3.0, 4.0]), [[1.0, 2.0], [4.0, 2.0], [4.0, 6.0], [1.0, 6.0]]);
    }
}
