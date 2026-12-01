//! A page's text masks: polygons fixed to the page that a text shows through. A positive one: the text shows only inside it;
//! a negative one: the text is hidden inside it. A text takes the masks that name it, or the ones that name no text; several
//! combine (inside some positive, if there's one, and outside every negative). Each text keeps them as its vector mask,
//! unlinked so it stays where the page has it when the text moves (Capishot's `layer.vectorMask`, kept in the PSD and read
//! by Photoshop). The list is the page's, one `masks` op (`layer: masks/page`, the whole list, the last one wins) that the
//! server keeps beside the PSD and page.py lays on the texts. No drawing here: ui/masks.rs.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// The op's layer: no layer of the PSD.
pub const LAYER: &str = "masks/page";
pub const KIND: &str = "masks";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TextMask {
    pub id: String,
    pub name: String,
    /// `positive` or `negative`.
    #[serde(default = "positive")]
    pub kind: String,
    /// Off: kept, but no text takes it.
    #[serde(default = "yes")]
    pub shown: bool,
    /// Its corners in the page's px, in order.
    pub points: Vec<[f64; 2]>,
    /// The texts it takes (their layers, `lang_es/fragment_3_1`); none: every text of the page.
    #[serde(default)]
    pub texts: Vec<String>,
}

fn positive() -> String {
    "positive".into()
}

fn yes() -> bool {
    true
}

impl TextMask {
    pub fn positive(&self) -> bool {
        self.kind != "negative"
    }

    /// It's on text `path`.
    pub fn takes(&self, path: &str) -> bool {
        self.shown && self.points.len() >= 3 && (self.texts.is_empty() || self.texts.iter().any(|t| t == path))
    }

    /// Where `p` falls inside it (even-odd).
    pub fn holds(&self, p: [f64; 2]) -> bool {
        inside(&self.points, p)
    }
}

/// Point `p` in polygon `poly` (even-odd).
pub fn inside(poly: &[[f64; 2]], p: [f64; 2]) -> bool {
    let mut on = false;
    let n = poly.len();
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + n - 1) % n]);
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0] {
            on = !on;
        }
    }
    on
}

/// Text `path`'s vector mask as Capishot's path (`{subpaths: [{closed, op, knots}]}`) on a page of `size` px, or None when
/// no mask takes it. The positives combine; with none, the whole page is the start; the negatives are taken out of it.
pub fn path_for(list: &[TextMask], path: &str, size: [f64; 2]) -> Option<Value> {
    let on: Vec<&TextMask> = list.iter().filter(|m| m.takes(path)).collect();
    if on.is_empty() {
        return None;
    }
    let knots = |pts: &[[f64; 2]]| Value::Array(pts.iter().map(|p| json!([round2(p[0]), round2(p[1])])).collect());
    let mut subs = vec![];
    let pos: Vec<&&TextMask> = on.iter().filter(|m| m.positive()).collect();
    if pos.is_empty() {
        let [w, h] = size;
        subs.push(json!({"closed": true, "op": "combine", "knots": knots(&[[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]])}));
    }
    for m in pos {
        subs.push(json!({"closed": true, "op": "combine", "knots": knots(&m.points)}));
    }
    for m in on.iter().filter(|m| !m.positive()) {
        subs.push(json!({"closed": true, "op": "subtract", "knots": knots(&m.points)}));
    }
    Some(json!({"subpaths": subs, "fillRule": "nonzero"}))
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// Whether point `p` of the page shows the texts that `list` takes for `path` (what the vector mask leaves).
pub fn shows(list: &[TextMask], path: &str, p: [f64; 2]) -> bool {
    let on: Vec<&TextMask> = list.iter().filter(|m| m.takes(path)).collect();
    let pos: Vec<&&TextMask> = on.iter().filter(|m| m.positive()).collect();
    (pos.is_empty() || pos.iter().any(|m| m.holds(p))) && on.iter().filter(|m| !m.positive()).all(|m| !m.holds(p))
}

/// The commands that give text layer `id` (at `path`) its vector mask from `list`: set and unlinked, or taken off when it
/// has one and no mask takes it now. `has`: it has a vector mask now.
pub fn commands(list: &[TextMask], id: &Value, path: &str, size: [f64; 2], has: bool) -> Vec<(&'static str, Value)> {
    match path_for(list, path, size) {
        Some(p) => vec![("layer.vectorMask.add", json!({"layer": id, "path": p})), ("layer.vectorMask.edit", json!({"layer": id, "linked": false}))],
        None if has => vec![("layer.vectorMask.delete", json!({"layer": id}))],
        None => vec![],
    }
}

/// The op that says the page's whole list.
pub fn op(list: &[TextMask]) -> Value {
    json!({"layer": LAYER, "kind": KIND, "data": {"list": list}})
}

/// The list an op says, or None when it isn't one.
pub fn of_op(op: &Value) -> Option<Vec<TextMask>> {
    (op["kind"] == KIND).then(|| serde_json::from_value(op["data"]["list"].clone()).ok()).flatten()
}

/// A name no mask of the list has: «Máscara 3».
pub fn free_name(list: &[TextMask]) -> String {
    (1..).map(|n| format!("Máscara {n}")).find(|n| !list.iter().any(|m| &m.name == n)).unwrap_or_default()
}

/// An id no mask of the list has.
pub fn free_id(list: &[TextMask], salt: u64) -> String {
    (0..).map(|n| format!("m{salt:x}{n}")).find(|id| !list.iter().any(|m| &m.id == id)).unwrap_or_default()
}

/// The point of a polygon nearest `p` within `reach` (its index), and the edge nearest within it (where a new point goes).
pub fn vertex_near(points: &[[f64; 2]], p: [f64; 2], reach: f64) -> Option<usize> {
    points.iter().enumerate().map(|(i, q)| (i, (q[0] - p[0]).hypot(q[1] - p[1]))).filter(|(_, d)| *d <= reach).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(i, _)| i)
}

pub fn edge_near(points: &[[f64; 2]], p: [f64; 2], reach: f64) -> Option<usize> {
    let n = points.len();
    (0..n)
        .map(|i| {
            let (a, b) = (points[i], points[(i + 1) % n]);
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let len2 = dx * dx + dy * dy;
            let t = if len2 > 0.0 { (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len2).clamp(0.0, 1.0) } else { 0.0 };
            (i, (a[0] + t * dx - p[0]).hypot(a[1] + t * dy - p[1]))
        })
        .filter(|(_, d)| *d <= reach)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mask(id: &str, kind: &str, pts: &[[f64; 2]], texts: &[&str]) -> TextMask {
        TextMask { id: id.into(), name: id.into(), kind: kind.into(), shown: true, points: pts.to_vec(), texts: texts.iter().map(|t| t.to_string()).collect() }
    }

    const SQ: [[f64; 2]; 4] = [[10.0, 10.0], [50.0, 10.0], [50.0, 50.0], [10.0, 50.0]];
    const IN: [[f64; 2]; 4] = [[20.0, 20.0], [30.0, 20.0], [30.0, 30.0], [20.0, 30.0]];

    #[test]
    fn positive_negative_and_which_texts() {
        let pos = mask("a", "positive", &SQ, &[]);
        let neg = mask("b", "negative", &IN, &["lang_es/fragment_2_1"]);
        let list = vec![pos.clone(), neg.clone()];
        // (a positive: only inside; a negative on one text: that one hidden inside it too)
        assert!(shows(&list, "lang_es/fragment_1_1", [25.0, 25.0]) && !shows(&list, "lang_es/fragment_1_1", [60.0, 60.0]));
        assert!(!shows(&list, "lang_es/fragment_2_1", [25.0, 25.0]) && shows(&list, "lang_es/fragment_2_1", [15.0, 15.0]));
        let p = path_for(&list, "lang_es/fragment_2_1", [100.0, 100.0]).unwrap();
        assert_eq!(p["subpaths"].as_array().unwrap().iter().map(|s| s["op"].as_str().unwrap()).collect::<Vec<_>>(), ["combine", "subtract"]);
        // (only negatives: the whole page first, the negative out of it)
        let only = vec![mask("b", "negative", &IN, &[])];
        let p = path_for(&only, "lang_en/x", [100.0, 80.0]).unwrap();
        assert_eq!(p["subpaths"][0]["knots"], json!([[0.0, 0.0], [100.0, 0.0], [100.0, 80.0], [0.0, 80.0]]));
        assert!(shows(&only, "lang_en/x", [5.0, 5.0]) && !shows(&only, "lang_en/x", [25.0, 25.0]));
        // (one hidden, or of too few points: nothing)
        let off = vec![TextMask { shown: false, ..pos.clone() }, mask("c", "positive", &SQ[..2], &[])];
        assert_eq!(path_for(&off, "lang_es/fragment_1_1", [100.0, 100.0]), None);
        // ---- the commands: set and unlinked (fixed to the page), or taken off
        let c = commands(&list, &json!(7), "lang_es/fragment_1_1", [100.0, 100.0], false);
        assert_eq!(c.iter().map(|(k, _)| *k).collect::<Vec<_>>(), ["layer.vectorMask.add", "layer.vectorMask.edit"]);
        assert_eq!(c[1].1, json!({"layer": 7, "linked": false}));
        assert_eq!(commands(&[], &json!(7), "x", [1.0, 1.0], true), [("layer.vectorMask.delete", json!({"layer": 7}))]);
        assert!(commands(&[], &json!(7), "x", [1.0, 1.0], false).is_empty());
        // ---- its op and back
        assert_eq!(of_op(&op(&list)), Some(list.clone()));
        assert_eq!(free_name(&list), "Máscara 1");
        // ---- editing by the pointer: the vertex near, the edge a new point goes on
        assert_eq!(vertex_near(&SQ, [49.0, 11.0], 4.0), Some(1));
        assert_eq!(edge_near(&SQ, [30.0, 11.0], 4.0), Some(1));
        assert_eq!(edge_near(&SQ, [11.0, 30.0], 4.0), Some(4));
    }
}
