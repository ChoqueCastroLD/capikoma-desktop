//! Server changes on the open page in place (docs/realtime.md; the web's live-ops.js and capi-diff.js): another
//! person's, an agent's or a job's op `{page, layer: "group/name", kind, data, by, op, ver}` goes into the open page
//! document as the commands it stands for, outside the person's undo history; and a new stamp of the page (its
//! files saved) only rebuilds the documents when the kit's structure changed (a group or a layer added, gone or
//! renamed). Otherwise the texts the server has another way are edited, and the clean view and the base swapped
//! when their pixels' signatures changed. Pure: the planning, apart from the editor.

use std::collections::{BTreeMap, HashSet};

use serde_json::{Value, json};

/// The kinds of op (docs/realtime.md §1).
pub const KINDS: [&str; 8] = ["create", "delete", "props", "text", "style", "pixels", "order", "mask"];

/// One command an op runs: `$new` in its params is the layer the step before made (`out`: where its answer says it).
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub cmd: &'static str,
    pub params: Value,
    pub out: Option<&'static str>,
}

fn step(cmd: &'static str, params: Value) -> Step {
    Step { cmd, params, out: None }
}

/// A layer's address split (`lang_es/fragment_4_1`).
pub fn split(path: &str) -> Vec<&str> {
    path.split('/').filter(|s| !s.is_empty()).collect()
}

/// The layer at `path` in a document.inspect tree.
pub fn find<'a>(tree: &'a Value, path: &str) -> Option<&'a Value> {
    let mut list: &[Value] = tree.as_array()?;
    let mut node = None;
    for name in split(path) {
        let n = list.iter().find(|l| l["name"] == name)?;
        node = Some(n);
        list = n["children"].as_array().map_or(&[], Vec::as_slice);
    }
    node
}

fn pick(d: &Value, keys: &[&str]) -> serde_json::Map<String, Value> {
    keys.iter().filter_map(|k| d.get(*k).filter(|v| !v.is_null()).map(|v| (k.to_string(), v.clone()))).collect()
}

fn with(mut base: serde_json::Map<String, Value>, more: serde_json::Map<String, Value>) -> Value {
    base.extend(more);
    Value::Object(base)
}

fn num(v: &Value) -> i64 {
    v.as_f64().unwrap_or(0.0).round() as i64
}

/// What an op runs on a document whose layers are `tree` (live-ops.js opCommands), or None when it can't go in here
/// (its layer isn't there: the documents are built again).
pub fn op_commands(op: &Value, tree: &Value) -> Option<Vec<Step>> {
    let d = &op["data"];
    let path = op["layer"].as_str()?;
    let parts = split(path);
    let name = *parts.last()?;
    let kind = op["kind"].as_str()?;
    if kind == "create" {
        if find(tree, path).is_some() {
            // (there already: the echo of a create seen before)
            return Some(vec![]);
        }
        let parent = if parts.len() > 1 { Some(find(tree, &parts[..parts.len() - 1].join("/"))?) } else { None };
        let empty = json!([]);
        let siblings = parent.map_or(tree, |p| if p["children"].is_array() { &p["children"] } else { &empty });
        let above = d["above"].as_str().and_then(|a| find(siblings, a));
        let mut out = vec![];
        let sel = above.or_else(|| parent.and_then(|p| p["children"].get(0))).or(parent);
        if let Some(s) = sel {
            out.push(step("layer.select", json!({"layer": s["id"]})));
        }
        let made = match d["type"].as_str() {
            Some("text") => {
                let q = pick(d, &["text", "x", "y", "box", "font", "fontStyle", "size", "color", "align", "leading", "tracking"]);
                Step { cmd: "type.create", params: with(pick(&json!({"text": ""}), &["text"]), q), out: Some("layer") }
            }
            Some("group") => Step { cmd: "layer.new.group", params: json!({"name": name}), out: Some("layer") },
            _ => Step { cmd: "layer.new.layer", params: json!({}), out: Some("layer") },
        };
        out.push(made);
        out.push(step("layer.setProps", with(pick(&json!({"layer": "$new", "name": name}), &["layer", "name"]), pick(d, &["visible", "opacity", "blend"]))));
        if let Some(a) = above {
            out.push(step("layer.moveTo", json!({"layer": "$new", "target": a["id"], "position": "above"})));
        } else if let Some(p) = parent {
            out.push(step("layer.moveTo", json!({"layer": "$new", "target": p["id"], "position": "into"})));
        }
        return Some(out);
    }
    let t = find(tree, path)?;
    let id = t["id"].clone();
    let is_text = t["kind"] == "Type";
    Some(match kind {
        "delete" => {
            let mut out = vec![];
            if t["locked"] == true {
                out.push(step("layer.setProps", json!({"layer": id, "locked": false})));
            }
            out.push(step("layer.delete", json!({"layer": id})));
            out
        }
        "props" => {
            let mut out = vec![];
            let p = pick(d, &["visible", "opacity", "blend", "name", "locked"]);
            if !p.is_empty() {
                out.push(step("layer.setProps", with(pick(&json!({"layer": id}), &["layer"]), p.clone())));
            }
            let (dx, dy) = (num(&d["dx"]), num(&d["dy"]));
            if dx != 0 || dy != 0 {
                if is_text {
                    out.push(step("type.edit", json!({"layer": id, "move": [dx, dy]})));
                } else {
                    // (a hidden layer refuses the move: shown for it, hidden again)
                    let hidden = p.get("visible").unwrap_or(&t["visible"]) == false;
                    if hidden {
                        out.push(step("layer.setProps", json!({"layer": id, "visible": true})));
                    }
                    out.push(step("layer.translate", json!({"layer": id, "dx": dx, "dy": dy})));
                    if hidden {
                        out.push(step("layer.setProps", json!({"layer": id, "visible": false})));
                    }
                }
            }
            if let Some(b) = d["box"].as_array().filter(|b| is_text && b.len() == 4) {
                out.push(step("type.edit", json!({"layer": id, "box": b.iter().map(num).collect::<Vec<_>>()})));
            }
            // (its shape: the points it wraps in)
            if is_text && d["area"].is_array() {
                out.push(step("type.edit", crate::text_edit::in_area(&id, &d["area"])));
            }
            // (no shape: point text, at its frame's origin)
            if is_text && d["point"].is_array() {
                out.push(step("type.edit", json!({"layer": id, "point": d["point"]})));
            }
            // (turned or scaled: its whole frame, absolute)
            if let Some(m) = d["transform"].as_array().filter(|m| is_text && m.len() == 6 && m.iter().all(Value::is_number)) {
                out.push(step("type.edit", json!({"layer": id, "transform": m})));
            }
            // (its perspective, absolute: an op seen twice goes no further, and any copy ends on these corners)
            let persp = &d["perspective"];
            if is_text && persp["flat"] == true {
                out.push(step("type.edit", json!({"layer": id, "perspective": null})));
            } else if is_text && persp["quad"].is_array() {
                out.push(step("type.edit", json!({"layer": id, "perspective": {"quad": persp["quad"]}})));
            }
            out
        }
        "text" => {
            if let Some(text) = d["text"].as_str() {
                vec![step("type.edit", json!({"layer": id, "text": text}))]
            } else {
                let r = &d["replace"];
                let now: Vec<char> = t["text"]["text"].as_str()?.chars().collect();
                let (a, b) = (r["start"].as_u64()? as usize, r["end"].as_u64()? as usize);
                if a > b || b > now.len() {
                    return None;
                }
                let text: String = now[..a].iter().collect::<String>() + r["text"].as_str().unwrap_or("") + &now[b..].iter().collect::<String>();
                vec![step("type.edit", json!({"layer": id, "text": text}))]
            }
        }
        "style" if d.get("from").is_some() => {
            // (a tag's change: only what still says what the tag said; what differs is this text's own)
            let st = &t["text"]["style"];
            use crate::textstyle::{Text, char_keys, follow_text, gradient_of, para_keys, part_params, read_runs, shadow_of, stroke_of};
            let (runs, paras) = (read_runs(&st["runs"], char_keys), read_runs(&st["paragraphs"], para_keys));
            let (stroke, gradient, shadow, extra) = (stroke_of(t), gradient_of(t), shadow_of(t), crate::textstyle::Extra::of_layer(t));
            let plan = follow_text(
                Text {
                    text: t["text"]["text"].as_str()?,
                    runs: &runs,
                    paras: &paras,
                    stroke: stroke.as_ref(),
                    gradient: gradient.as_ref(),
                    shadow: shadow.as_ref(),
                    extra: &extra,
                },
                d,
            );
            let mut out: Vec<Step> = plan.parts.iter().map(|(r, k)| step("type.setStyle", part_params(&id, *r, k))).collect();
            out.extend(plan.fx.steps(&id, t).into_iter().map(|(c, q)| step(c, q)));
            out
        }
        "style" => {
            let mut out = vec![];
            let mut keys = d.as_object().cloned().unwrap_or_default();
            let fx = crate::textstyle::FxChange::of_op(d);
            for k in crate::textstyle::FxChange::KEYS {
                keys.remove(k);
            }
            if !keys.is_empty() {
                out.push(step("type.setStyle", with(pick(&json!({"layer": id}), &["layer"]), keys)));
            }
            out.extend(fx.steps(&id, t).into_iter().map(|(c, q)| step(c, q)));
            out
        }
        "order" => {
            let target = find(tree, d["target"].as_str()?)?;
            let pos = d["position"].as_str().filter(|p| ["above", "below", "into"].contains(p))?;
            vec![step("layer.moveTo", json!({"layer": id, "target": target["id"], "position": pos}))]
        }
        "mask" => {
            if d["reveal"] == true {
                vec![step("layer.layerMask.revealAll", json!({"layer": id}))]
            } else if d["hide"] == true {
                vec![step("layer.layerMask.hideAll", json!({"layer": id}))]
            } else if d["delete"] == true {
                if t["hasMask"] == true { vec![step("layer.layerMask.delete", json!({"layer": id}))] } else { vec![] }
            } else {
                let png = d["png"].as_str().filter(|p| !p.is_empty())?;
                vec![step("layer.layerMask.set", json!({"layer": id, "png": png, "x": num(&d["x"]), "y": num(&d["y"]), "mode": mode(d)}))]
            }
        }
        "pixels" => {
            if t["kind"] == "Group" || is_text {
                return None;
            }
            let png = d["png"].as_str().filter(|p| !p.is_empty())?;
            vec![step("layer.putPixels", json!({"layer": id, "png": png, "x": num(&d["x"]), "y": num(&d["y"]), "mode": mode(d)}))]
        }
        _ => return None,
    })
}

fn mode(d: &Value) -> &'static str {
    if d["mode"] == "over" { "over" } else { "replace" }
}

/// The ops of one event for page `page`, without those applied already (`seen`: their op ids), in order.
pub fn frame_ops(ops: &[Value], page: &str, seen: &mut HashSet<String>) -> Vec<Value> {
    ops.iter()
        .filter(|o| o["page"].as_str().is_none_or(|p| p == page) && o["kind"].as_str().is_some_and(|k| KINDS.contains(&k)))
        .filter(|o| o["op"].as_str().is_none_or(|id| seen.insert(id.to_string())))
        .cloned()
        .collect()
}

/// A page's layers as the server lists them (api/page `layers.groups`): each group's children by name, with a
/// signature of what can change in each (capi-diff.js sigOf: kind, text, style, bounds).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shape {
    /// group -> [(name, signature)], in order.
    pub groups: BTreeMap<String, Vec<(String, String)>>,
}

impl Shape {
    pub fn of(layers: &crate::api::Layers) -> Shape {
        let groups = layers
            .groups
            .iter()
            .map(|(g, v)| {
                let kids = v
                    .children
                    .iter()
                    .map(|c| (c["name"].as_str().unwrap_or_default().to_string(), json!([c["kind"], c["text"], c["style"], c["bounds"]]).to_string()))
                    .collect();
                (g.clone(), kids)
            })
            .collect();
        Shape { groups }
    }

    /// The kit's structure: the language groups and their layers' names (the `clean` group's retouches are in the
    /// clean view already, which goes by its signature), without the layers in `told` (what they are, the documents
    /// show already: the server's page may be a step behind or ahead of them).
    fn structure(&self, told: &HashSet<String>) -> Vec<(&str, Vec<&str>)> {
        self.groups
            .iter()
            .filter(|(g, _)| g.starts_with("lang_"))
            .map(|(g, v)| (g.as_str(), v.iter().map(|(n, _)| n.as_str()).filter(|n| !told.contains(&format!("{g}/{n}"))).collect()))
            .collect()
    }
}

/// An op as it should land on a page `w` wide: it says the width its numbers were written at (`size`, its author's copy
/// of the page), so one sent around a change of size lands where its author meant (page.py live_op_at_size).
pub fn at_size(op: &Value, w: u32) -> Value {
    let from = op["size"][0].as_f64().unwrap_or(0.0);
    if from <= 0.0 || (from - f64::from(w)).abs() < 0.5 {
        return op.clone();
    }
    let k = f64::from(w) / from;
    let mut out = op.clone();
    if let Some(m) = out.as_object_mut() {
        m.remove("size");
    }
    let Some(d) = out["data"].as_object_mut() else { return out };
    for key in ["x", "y", "dx", "dy", "size", "leading", "baselineShift", "firstLineIndent", "startIndent", "endIndent"] {
        if let Some(v) = d.get(key).and_then(Value::as_f64) {
            d.insert(key.into(), json!(v * k));
        }
    }
    let all = |v: &Value| -> Value { json!(v.as_array().map(|a| a.iter().map(|x| x.as_f64().unwrap_or(0.0) * k).collect::<Vec<_>>()).unwrap_or_default()) };
    if let Some(b) = d.get("box").filter(|b| b.is_array()).map(all) {
        d.insert("box".into(), b);
    }
    if let Some(a) = d.get_mut("area").and_then(Value::as_array_mut) {
        for pt in a {
            if let Some(m) = pt.as_object_mut() {
                for v in m.values_mut().filter(|v| v.is_array()) {
                    *v = all(v);
                }
            } else {
                *pt = all(pt);
            }
        }
    }
    if let Some(t) = d.get_mut("transform").and_then(Value::as_array_mut).filter(|t| t.len() == 6) {
        for v in &mut t[4..] {
            *v = json!(v.as_f64().unwrap_or(0.0) * k);
        }
    }
    if let Some(s) = d.get_mut("stroke").and_then(Value::as_object_mut)
        && let Some(v) = s.get("width").and_then(Value::as_f64)
    {
        s.insert("width".into(), json!(v * k));
    }
    if let Some(p) = d.get_mut("perspective").and_then(Value::as_object_mut) {
        for v in p.values_mut() {
            if let Some(q) = v.as_array_mut() {
                for pt in q {
                    *pt = all(pt);
                }
            }
        }
    }
    out
}

/// What a new stamp of the open page needs in its documents.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    /// Build both documents again (the structure changed, or a layer changed in a way no op told).
    pub rebuild: bool,
    /// Texts the server has another way: (layer address, its text).
    pub texts: Vec<(String, String)>,
    /// Texts the server moved and nothing else (their box the same size somewhere else): (layer address, dx, dy). Taken
    /// in place: a copy left where it was would send its old place back with its next change (Fire Punch c003 p100's
    /// BZ and ZT, moved by an agent's commands, went back).
    pub moves: Vec<(String, f64, f64)>,
    /// The clean view's pixels changed (`_fondo` swapped).
    pub clean: bool,
    /// The base's pixels changed (`_base` swapped).
    pub base: bool,
}

/// What changed between the page as the documents were built or last brought up to date (`was`, its picture
/// signatures `was_views`) and the server's now. `touched`: layers ops changed in place since (a change of theirs
/// is what the documents show already).
pub fn plan(was: &Shape, now: &Shape, was_views: &Value, now_views: &Value, touched: &HashSet<String>, up: bool) -> Plan {
    let mut p = Plan::default();
    if was.structure(touched) != now.structure(touched) {
        p.rebuild = true;
        return p;
    }
    for (g, kids) in &now.groups {
        if !g.starts_with("lang_") {
            continue;
        }
        let before = &was.groups[g];
        for (name, sig) in kids {
            // (by name: a layer told may be on one side only)
            let Some((_, old)) = before.iter().find(|(n, _)| n == name) else { continue };
            if sig == old {
                continue;
            }
            let path = format!("{g}/{name}");
            if touched.contains(&path) {
                continue;
            }
            let (a, b): (Value, Value) = (serde_json::from_str(old).unwrap_or_default(), serde_json::from_str(sig).unwrap_or_default());
            let same_style = same_style(&a[2], &b[2]);
            // only its text: edited in place; its style or box another way, which no op told: built again
            if a[0] == b[0] && same_style && a[1] != b[1] && b[1].is_string() {
                p.texts.push((path, b[1].as_str().unwrap_or_default().to_string()));
            } else if a[0] == b[0] && a[1] == b[1] && same_style {
                // (only its bounds: moved, its box the same size, taken in place; else the text laid out again on the
                // server, the same text and style)
                let n = |v: &Value, i: usize| v[3][i].as_f64();
                if let (Some(ax), Some(ay), Some(aw), Some(ah), Some(bx), Some(by), Some(bw), Some(bh)) =
                    (n(&a, 0), n(&a, 1), n(&a, 2), n(&a, 3), n(&b, 0), n(&b, 1), n(&b, 2), n(&b, 3))
                    && (aw - bw).abs() <= 2.0
                    && (ah - bh).abs() <= 2.0
                    && ((bx - ax).abs() >= 1.0 || (by - ay).abs() >= 1.0)
                {
                    p.moves.push((path, bx - ax, by - ay));
                }
                continue;
            } else {
                p.rebuild = true;
                return p;
            }
        }
    }
    let changed = |k: &str| now_views[k].is_string() && was_views[k] != now_views[k];
    p.clean = changed("clean");
    p.base = changed(if up { "up" } else { "raw" });
    p
}

/// Two looks of a layer's style the same: a face's label empty is one not read (the server's cache and its session,
/// or a PSD saved here, say it differently for the same face: its file is the same); no `align` is one from before the server
/// said it, left.
fn same_style(a: &Value, b: &Value) -> bool {
    let label = |v: &Value| v["fontStyle"].as_str().unwrap_or_default().to_string();
    let unread = label(a).is_empty() || label(b).is_empty();
    let bare = |v: &Value| {
        let mut v = v.clone();
        if let Some(m) = v.as_object_mut() {
            if unread {
                m.remove("fontStyle");
            }
            m.entry("align").or_insert_with(|| json!("left"));
        }
        v
    };
    bare(a) == bare(b)
}

/// How many of a person's saves the clean group's retouch layers hold (`retoque_<ms>_<saves>`: page.py joins those of a
/// sitting into one; an older name is one save).
pub fn saves(layers: &[(String, String)]) -> usize {
    layers.iter().filter(|(n, _)| n.starts_with("retoque")).map(|(n, _)| n.split('_').nth(2).and_then(|k| k.parse().ok()).unwrap_or(1)).sum()
}

/// Whether the clean group changed on the server only by the `sent` saves of ours whose stamp hadn't come (capi-diff.js
/// ownEcho): every other layer it had is there as it was, and its retouches hold more saves, no more than those. Then the
/// document already shows those pixels.
pub fn own_echo(before: &[(String, String)], after: &[(String, String)], sent: usize) -> bool {
    let others = |l: &[(String, String)]| -> Vec<(String, String)> { l.iter().filter(|(n, _)| !n.starts_with("retoque")).cloned().collect() };
    (1..=sent).contains(&saves(after).saturating_sub(saves(before))) && others(before) == others(after)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_op_lands_where_its_author_meant_at_another_size() {
        let op = json!({"layer": "lang_es/a", "kind": "props", "size": [3450, 4950], "data": {"dx": 10, "dy": -4, "box": [100, 200, 300, 400], "transform": [1, 0, 0, 1, 50, 60], "name": "a"}});
        let same = at_size(&op, 3450);
        assert_eq!(same, op, "the same size: as it is");
        let half = at_size(&op, 1725);
        assert_eq!(half["data"]["dx"], json!(5.0));
        assert_eq!(half["data"]["box"], json!([50.0, 100.0, 150.0, 200.0]));
        assert_eq!(half["data"]["transform"], json!([1, 0, 0, 1, 25.0, 30.0]), "its turn stays, its place moves");
        assert!(half["size"].is_null());
        assert_eq!(
            at_size(&json!({"kind": "style", "size": [100, 200], "data": {"size": 20, "stroke": {"width": 3, "color": "#fff"}}}), 200)["data"],
            json!({"size": 40.0, "stroke": {"width": 6.0, "color": "#fff"}})
        );
        let plain = json!({"kind": "text", "data": {"text": "HOLA"}});
        assert_eq!(at_size(&plain, 800), plain, "says no size");
    }

    fn tree() -> Value {
        json!([
            {"id": 9, "name": "lang_es", "kind": "Group", "visible": true, "children": [
                {"id": 10, "name": "fragment_1_0", "kind": "Type", "visible": true, "text": {"text": "HOLA AMIGO"}},
                {"id": 11, "name": "fragment_2_0", "kind": "Type", "visible": false, "text": {"text": "¿Y?"}}
            ]},
            {"id": 3, "name": "clean", "kind": "Group", "visible": false, "children": [{"id": 4, "name": "retoque", "kind": "Pixel", "visible": true, "hasMask": true}]},
            {"id": 2, "name": "_fondo", "kind": "Pixel", "visible": true, "locked": true}
        ])
    }

    fn op(layer: &str, kind: &str, data: Value) -> Value {
        json!({"page": "w/c/p", "layer": layer, "kind": kind, "data": data, "op": format!("{layer}{kind}"), "ver": 4})
    }

    fn cmds(o: &Value) -> Vec<(&'static str, Value)> {
        op_commands(o, &tree()).unwrap().into_iter().map(|s| (s.cmd, s.params)).collect()
    }

    #[test]
    fn each_kind_of_op_as_its_commands() {
        assert_eq!(cmds(&op("lang_es/fragment_1_0", "text", json!({"text": "ADIÓS"}))), [("type.edit", json!({"layer": 10, "text": "ADIÓS"}))]);
        // a replace counted in characters
        assert_eq!(
            cmds(&op("lang_es/fragment_1_0", "text", json!({"replace": {"start": 5, "end": 10, "text": "AMIGÓN"}}))),
            [("type.edit", json!({"layer": 10, "text": "HOLA AMIGÓN"}))]
        );
        assert_eq!(
            cmds(&op("lang_es/fragment_1_0", "style", json!({"size": 22, "font": "Komika"}))),
            [("type.setStyle", json!({"layer": 10, "size": 22, "font": "Komika"}))]
        );
        assert_eq!(
            cmds(&op("lang_es/fragment_1_0", "props", json!({"opacity": 0.5, "dx": 3, "dy": -2.4}))),
            [("layer.setProps", json!({"layer": 10, "opacity": 0.5})), ("type.edit", json!({"layer": 10, "move": [3, -2]}))]
        );
        // moved with its frame: the frame last, so it lands where it was sent whatever was there
        assert_eq!(
            cmds(&op("lang_es/fragment_1_0", "props", json!({"dx": 3, "dy": 2, "transform": [1, 0, 0, 1, 13, 22]}))),
            [("type.edit", json!({"layer": 10, "move": [3, 2]})), ("type.edit", json!({"layer": 10, "transform": [1, 0, 0, 1, 13, 22]}))]
        );
        // turned: its whole frame, absolute; a pixel layer has none
        assert_eq!(
            cmds(&op("lang_es/fragment_1_0", "props", json!({"transform": [0.9, 0.1, -0.1, 0.9, 12.5, 40]}))),
            [("type.edit", json!({"layer": 10, "transform": [0.9, 0.1, -0.1, 0.9, 12.5, 40]}))]
        );
        let area = cmds(&op("lang_es/fragment_1_0", "props", json!({"area": [[0, 0], [9, 0], [9, 9]]})));
        assert_eq!(area[0].0, "type.edit");
        assert_eq!(area[0].1["path"]["subpaths"][0]["knots"], json!([[0, 0], [9, 0], [9, 9]]));
        assert_eq!(cmds(&op("clean/retoque", "props", json!({"transform": [1, 0, 0, 1, 0, 0]}))), []);
        // a hidden pixel layer: shown for the move, hidden again
        assert_eq!(
            cmds(&op("clean/retoque", "props", json!({"visible": false, "dx": 1}))),
            [
                ("layer.setProps", json!({"layer": 4, "visible": false})),
                ("layer.setProps", json!({"layer": 4, "visible": true})),
                ("layer.translate", json!({"layer": 4, "dx": 1, "dy": 0})),
                ("layer.setProps", json!({"layer": 4, "visible": false}))
            ]
        );
        assert_eq!(cmds(&op("_fondo", "delete", json!({}))), [("layer.setProps", json!({"layer": 2, "locked": false})), ("layer.delete", json!({"layer": 2}))]);
        assert_eq!(
            cmds(&op("lang_es/fragment_2_0", "order", json!({"target": "clean", "position": "into"}))),
            [("layer.moveTo", json!({"layer": 11, "target": 3, "position": "into"}))]
        );
        assert_eq!(cmds(&op("clean/retoque", "mask", json!({"delete": true}))), [("layer.layerMask.delete", json!({"layer": 4}))]);
        assert_eq!(
            cmds(&op("clean/retoque", "pixels", json!({"png": "AAA", "x": 4, "y": 5, "mode": "over"}))),
            [("layer.putPixels", json!({"layer": 4, "png": "AAA", "x": 4, "y": 5, "mode": "over"}))]
        );
        // a tag's change: what still follows it; the outline as well when it was the tag's
        let mut styled = tree();
        styled[0]["children"][0]["text"] = json!({"text": "HOLA AMIGO", "style": {
            "runs": [{"start": 0, "end": 5, "style": {"color": {"c": [0.0, 0.0, 0.0]}}}, {"start": 5, "end": 10, "style": {"color": {"c": [1.0, 0.0, 0.0]}}}],
            "paragraphs": [{"start": 0, "end": 10, "style": {"align": "Center"}}]}});
        let ch = op(
            "lang_es/fragment_1_0",
            "style",
            json!({"color": "#00ff00", "stroke": {"width": 2, "color": "#000000"}, "from": {"color": "#000000", "stroke": {"width": 0, "color": "#ffffff"}}}),
        );
        let got: Vec<(&str, Value)> = op_commands(&ch, &styled).unwrap().into_iter().map(|s| (s.cmd, s.params)).collect();
        assert_eq!(
            got,
            [
                ("type.setStyle", json!({"layer": 10, "color": "#00ff00", "range": [0, 5]})),
                (
                    "layer.layerStyle.replace",
                    json!({"layer": 10, "effects": [{"kind": "stroke", "params": {"size": 2.0, "color": "#000000", "position": "outside", "blend": "Normal", "opacity": 100}}]})
                )
            ]
        );
        // a text layer's pixels, an unknown layer, an unknown kind: not here (built again)
        for o in [
            op("lang_es/fragment_1_0", "pixels", json!({"png": "A"})),
            op("lang_es/fragment_9_9", "text", json!({"text": "x"})),
            op("lang_es/fragment_1_0", "script", json!({})),
        ] {
            assert_eq!(op_commands(&o, &tree()), None, "{o}");
        }
    }

    #[test]
    fn a_create_goes_into_its_group() {
        let steps = op_commands(
            &op("lang_es/fragment_3_0", "create", json!({"type": "text", "text": "NUEVO", "x": 10, "y": 20, "font": "Komika", "above": "fragment_2_0"})),
            &tree(),
        )
        .unwrap();
        let got: Vec<(&str, Value, Option<&str>)> = steps.into_iter().map(|s| (s.cmd, s.params, s.out)).collect();
        assert_eq!(
            got,
            [
                ("layer.select", json!({"layer": 11}), None),
                ("type.create", json!({"text": "NUEVO", "x": 10, "y": 20, "font": "Komika"}), Some("layer")),
                ("layer.setProps", json!({"layer": "$new", "name": "fragment_3_0"}), None),
                ("layer.moveTo", json!({"layer": "$new", "target": 11, "position": "above"}), None),
            ]
        );
        // a layer of the group's: into it, after its first layer
        let s = op_commands(&op("lang_es/fragment_3_0", "create", json!({"type": "pixel"})), &tree()).unwrap();
        assert_eq!((s[0].cmd, &s[0].params), ("layer.select", &json!({"layer": 10})));
        assert_eq!(s.last().unwrap().params, json!({"layer": "$new", "target": 9, "position": "into"}));
        // the echo of a create already in: nothing; a create in a group the page doesn't have: not here
        assert_eq!(op_commands(&op("lang_es/fragment_1_0", "create", json!({"type": "text"})), &tree()), Some(vec![]));
        assert_eq!(op_commands(&op("lang_fr/fragment_1_0", "create", json!({"type": "text"})), &tree()), None);
    }

    #[test]
    fn an_op_seen_once() {
        let mut seen = HashSet::new();
        let a = op("lang_es/fragment_1_0", "text", json!({"text": "A"}));
        let other = json!({"page": "w/c/p2", "layer": "x", "kind": "text", "op": "o2"});
        let script = json!({"page": "w/c/p", "layer": "script/es", "kind": "script", "op": "o3"});
        assert_eq!(frame_ops(&[a.clone(), other, script, a.clone()], "w/c/p", &mut seen), std::slice::from_ref(&a));
        assert!(frame_ops(&[a], "w/c/p", &mut seen).is_empty());
    }

    #[test]
    fn the_echo_of_our_own_retouches() {
        let l = |n: &str, sig: &str| (n.to_string(), sig.to_string());
        let was = [l("mi_limpieza", "a")];
        // a new layer beside what was there: ours
        assert!(own_echo(&was, &[l("mi_limpieza", "a"), l("retoque_1", "b")], 1));
        // two saves whose stamps come as one, as two layers or joined
        assert!(own_echo(&was, &[l("mi_limpieza", "a"), l("retoque_1", "b"), l("retoque_2", "c")], 2));
        assert!(own_echo(&was, &[l("mi_limpieza", "a"), l("retoque_2_2", "c")], 2));
        // a save joined to a retouch that was there: the layer is another one, and it's ours
        let one = [l("mi_limpieza", "a"), l("retoque_1", "b")];
        assert!(own_echo(&one, &[l("mi_limpieza", "a"), l("retoque_2_2", "c")], 1));
        assert_eq!(saves(&[l("retoque_2_5", "x"), l("retoque_1", "y"), l("fragment_1_1", "z")]), 6);
        // (a generated square, Relleno generativo's: its own layer, one save)
        assert_eq!(saves(&[l("retoque_1778_1_gen", "x")]), 1);
        // more than we sent, or nothing sent: someone else's too, the new view is taken
        assert!(!own_echo(&was, &[l("mi_limpieza", "a"), l("retoque_1", "b"), l("retoque_2", "c")], 1));
        assert!(!own_echo(&was, &[l("mi_limpieza", "a"), l("retoque_1", "b")], 0));
        // nothing new, or another layer changed or gone: someone else's, the new view is taken
        assert!(!own_echo(&was, &was, 1));
        assert!(!own_echo(&was, &[l("mi_limpieza", "z"), l("retoque_1", "b")], 1));
        assert!(!own_echo(&was, &[l("retoque_1", "b"), l("otro", "c")], 2));
    }

    fn shape(kids: Value) -> Shape {
        let l: crate::api::Layers = serde_json::from_value(json!({"groups": {"lang_es": {"children": kids}, "clean": {"children": []}}})).unwrap();
        Shape::of(&l)
    }

    #[test]
    fn a_style_from_before_the_server_said_its_align_is_the_same() {
        let (old, left) = (json!({"font": "A", "fontStyle": "Bold"}), json!({"font": "A", "fontStyle": "Bold", "align": "left"}));
        assert!(same_style(&old, &left) && same_style(&left, &old));
        assert!(!same_style(&old, &json!({"font": "A", "fontStyle": "Bold", "align": "center"})));
        assert!(same_style(&json!({"font": "A"}), &left), "and a face not read");
    }

    #[test]
    fn a_new_stamp_rebuilds_only_when_the_kits_structure_changed() {
        let k = |n: &str, t: &str, size: u32, b: u32| json!({"name": n, "kind": "Text", "text": t, "style": {"font": "Komika", "size": size}, "bounds": [b, 0, 10, 10]});
        let was = shape(json!([k("fragment_1_0", "HOLA", 20, 0), k("fragment_2_0", "¿Y?", 20, 0)]));
        let views = json!({"raw": "r1", "up": null, "clean": "c1"});
        let none = HashSet::new();
        // the same page saved again: nothing
        assert_eq!(plan(&was, &was, &views, &views, &none, false), Plan::default());
        // a text another way (a job's): edited in place; bounds only: nothing; the clean view's pixels: swapped
        let now = shape(json!([k("fragment_1_0", "ADIÓS", 20, 0), k("fragment_2_0", "¿Y?", 20, 5)]));
        let views2 = json!({"raw": "r1", "up": null, "clean": "c2"});
        assert_eq!(
            plan(&was, &now, &views, &views2, &none, false),
            Plan { texts: vec![("lang_es/fragment_1_0".into(), "ADIÓS".into())], moves: vec![("lang_es/fragment_2_0".into(), 5.0, 0.0)], clean: true, ..Plan::default() }
        );
        // (its box another size: laid out again on the server, nothing)
        let k2 = |n: &str, w: u32| json!({"name": n, "kind": "Text", "text": "¿Y?", "style": {"font": "Komika", "size": 20}, "bounds": [0, 0, w, 10]});
        assert_eq!(plan(&shape(json!([k2("fragment_2_0", 10)])), &shape(json!([k2("fragment_2_0", 30)])), &views, &views, &none, false), Plan::default());
        // its style another way, no op told: built again; told by an op (applied in place already): nothing
        let styled = shape(json!([k("fragment_1_0", "HOLA", 30, 0), k("fragment_2_0", "¿Y?", 20, 0)]));
        assert!(plan(&was, &styled, &views, &views, &none, false).rebuild);
        let touched: HashSet<String> = ["lang_es/fragment_1_0".to_string()].into();
        assert_eq!(plan(&was, &styled, &views, &views, &touched, false), Plan::default());
        // a face's label read one way or another: nothing; another face: built again
        let f = |face: &str| {
            shape(
                json!([{"name": "fragment_1_0", "kind": "Text", "text": "HOLA", "style": {"font": "Komika", "fontStyle": face, "size": 20}, "bounds": [0, 0, 10, 10]}]),
            )
        };
        assert_eq!(plan(&f(""), &f("Bold"), &views, &views, &none, false), Plan::default());
        assert_eq!(plan(&f("Bold"), &f(""), &views, &views, &none, false), Plan::default());
        assert!(plan(&f("Regular"), &f("Bold"), &views, &views, &none, false).rebuild);
        // a layer of the person's own, made or gone, on either side: nothing (the stamp is behind or ahead of what the
        // documents show); someone else's, with no op: built again
        let mine: HashSet<String> = ["lang_es/fragment_3_0".to_string()].into();
        let more = shape(json!([k("fragment_1_0", "HOLA", 20, 0), k("fragment_3_0", "NUEVO", 20, 0), k("fragment_2_0", "¿Y?", 20, 0)]));
        assert_eq!(plan(&was, &more, &views, &views, &mine, false), Plan::default());
        assert_eq!(plan(&more, &was, &views, &views, &mine, false), Plan::default());
        assert!(plan(&was, &more, &views, &views, &none, false).rebuild);
        // a layer added, gone or renamed: built again
        for kids in [json!([k("fragment_1_0", "HOLA", 20, 0)]), json!([k("fragment_1_0", "HOLA", 20, 0), k("fragment_3_0", "¿Y?", 20, 0)])] {
            assert!(plan(&was, &shape(kids), &views, &views, &none, false).rebuild);
        }
        // the base: the raw's signature, or the upscale's when the page has one
        let up = json!({"raw": "r1", "up": "u2", "clean": "c1"});
        assert_eq!(plan(&was, &was, &views, &up, &none, false), Plan::default());
        assert_eq!(plan(&was, &was, &views, &up, &none, true), Plan { base: true, ..Plan::default() });
    }
}
