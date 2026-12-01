//! The opacity brush of the Textos panel: Capishot's brush on the chosen texts' raster masks (black lowers a text's opacity
//! where it paints, white gives it back). The active text's mask is the one painted; the others of the choice take each
//! change of it (the rect that changed, no history step: Ctrl+Z undoes the stroke and the undo reaches them the same way).
//! A text's mask that changed goes to the server as a `mask` op (liveops.rs, page.py: `layer.layerMask.set`), the whole
//! mask; one taken off, as `delete`.

use std::collections::HashMap;

use base64::Engine as _;
use capishot_host::{DocumentId, ExecOptions, GetPixels, LayerId};
use serde_json::{Value, json};

use crate::editor::{Editor, Snap};

/// The brush in hand.
#[derive(Clone, Debug, PartialEq)]
pub struct Brush {
    /// The texts it paints, the active one first.
    pub texts: Vec<u64>,
    /// White in hand (gives the opacity back); else black.
    pub white: bool,
    /// The active text's mask as last seen (its revision, its gray rows over the canvas), what the next change is measured from.
    seen: Option<(u64, Vec<u8>)>,
}

/// The texts whose mask changed from `before` to `now`: (its id, its path, it has one now). A text new with a mask is one.
pub fn mask_changes(before: &HashMap<u64, Snap>, now: &HashMap<u64, Snap>) -> Vec<(u64, String, bool)> {
    let mut out: Vec<(u64, String, bool)> = now
        .iter()
        .filter(|(id, n)| before.get(id).map_or(n.mask.is_some(), |b| b.mask != n.mask && (n.mask.is_some() || b.mask.is_some())))
        .map(|(id, n)| (*id, n.path.clone(), n.mask.is_some()))
        .collect();
    out.sort();
    out
}

/// The rect where two gray pictures of `w` columns differ, `[x, y, w, h]`.
pub fn changed(a: &[u8], b: &[u8], w: usize) -> Option<[usize; 4]> {
    if a.len() != b.len() || w == 0 {
        return None;
    }
    let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0, 0);
    for (i, _) in a.iter().zip(b).enumerate().filter(|(_, (p, q))| p != q) {
        let (x, y) = (i % w, i / w);
        x0 = x0.min(x);
        y0 = y0.min(y);
        x1 = x1.max(x);
        y1 = y1.max(y);
    }
    (x0 != usize::MAX).then(|| [x0, y0, x1 - x0 + 1, y1 - y0 + 1])
}

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

impl Editor {
    /// The opacity brush in hand on the texts chosen in `lang` (each without a mask given a white one, one Ctrl+Z), black in
    /// hand; or out of hand (`on` false): Seleccionar again.
    pub fn opacity_brush(&mut self, on: bool, lang: &str) -> Result<(), String> {
        let page = self.open.as_ref().map(|o| o.page).ok_or("sin página")?;
        if !on {
            if self.panel.opacity.take().is_some() {
                let _ = self.cap.host.execute_with("channel.target", json!({"channel": "composite"}), ExecOptions::on(page));
                self.set_text_tool(Some(crate::editor::TextTool::Select), lang)?;
            }
            return Ok(());
        }
        let texts = self.selected_texts(lang);
        if texts.is_empty() {
            return Err("Elige uno o más textos para pintar su opacidad".into());
        }
        self.set_text_tool(None, lang)?;
        let bare: Vec<u64> = texts.iter().copied().filter(|id| self.open.as_ref().and_then(|o| o.texts.get(id)).is_none_or(|s| s.mask.is_none())).collect();
        if !bare.is_empty() {
            self.cap
                .host
                .group(Some(page), |h| {
                    for id in &bare {
                        h.execute("layer.layerMask.revealAll", json!({"layer": id}))?;
                    }
                    Ok(())
                })
                .map_err(err)?;
        }
        // (the active one is the one painted; the selection stays as it was)
        self.cap.host.execute_with("channel.target", json!({"channel": "mask"}), ExecOptions::on(page)).map_err(err)?;
        self.cap.host.set_tool("brush").map_err(err)?;
        let seen = self.mask_rows(page, texts[0]);
        self.panel.opacity = Some(Brush { texts, white: false, seen });
        self.opacity_color(false);
        Ok(())
    }

    /// The brush put down by another tool, or its text gone: the composite targeted again.
    pub fn opacity_check(&mut self) {
        let Some(b) = self.panel.opacity.as_ref() else { return };
        let gone = self.open.as_ref().is_none_or(|o| !o.texts.contains_key(&b.texts[0]));
        if gone || self.cap.host.tool() != "brush" {
            self.panel.opacity = None;
            if let Some(page) = self.open.as_ref().map(|o| o.page) {
                let _ = self.cap.host.execute_with("channel.target", json!({"channel": "composite"}), ExecOptions::on(page));
            }
        }
    }

    /// Black (lowers) or white (gives back) in hand.
    pub fn opacity_color(&mut self, white: bool) {
        if let Some(b) = self.panel.opacity.as_mut() {
            b.white = white;
        }
        self.set_color("foreground", if white { [255, 255, 255] } else { [0, 0, 0] });
    }

    /// The chosen texts' masks taken off, one Ctrl+Z; the brush out of hand.
    pub fn opacity_clear(&mut self, lang: &str) -> Result<(), String> {
        let page = self.open.as_ref().map(|o| o.page).ok_or("sin página")?;
        let texts = self.panel.opacity.as_ref().map(|b| b.texts.clone()).unwrap_or_else(|| self.selected_texts(lang));
        self.opacity_brush(false, lang)?;
        let with: Vec<u64> = texts.into_iter().filter(|id| self.open.as_ref().and_then(|o| o.texts.get(id)).is_some_and(|s| s.mask.is_some())).collect();
        if with.is_empty() {
            return Ok(());
        }
        self.cap
            .host
            .group(Some(page), |h| {
                for id in &with {
                    h.execute("layer.layerMask.delete", json!({"layer": id}))?;
                }
                Ok(())
            })
            .map_err(err)
    }

    /// Whether any of the texts chosen in `lang` has an opacity mask.
    pub fn opacity_painted(&self, lang: &str) -> bool {
        let Some(o) = self.open.as_ref() else { return false };
        self.selected_texts(lang).iter().any(|id| o.texts.get(id).is_some_and(|s| s.mask.is_some()))
    }

    /// The gray rows of a layer's mask over the canvas, with its revision.
    fn mask_rows(&mut self, page: DocumentId, id: u64) -> Option<(u64, Vec<u8>)> {
        let p = self.cap.host.get_pixels(page, LayerId(id), GetPixels { mask: true, raw: true, rect: None }).ok()?;
        (p.channels == 1).then_some((p.pixel_rev, p.data))
    }

    /// What the brush changed on the active text's mask, laid on the others of the choice (no history step of their own).
    pub(crate) fn opacity_mirror(&mut self) {
        let Some(page) = self.open.as_ref().map(|o| o.page) else { return };
        let Some(b) = self.panel.opacity.as_ref() else { return };
        let (first, others, seen) = (b.texts[0], b.texts[1..].to_vec(), b.seen.clone());
        let Some((rev, now)) = self.mask_rows(page, first) else { return };
        if seen.as_ref().is_some_and(|(r, _)| *r == rev) {
            return;
        }
        let w = self.page_size().map_or(0, |s| s.0 as usize);
        if let Some((_, was)) = &seen
            && !others.is_empty()
            && let Some([x, y, rw, rh]) = changed(was, &now, w)
        {
            let rect = [x as i32, y as i32, rw as i32, rh as i32];
            if let Ok(p) = self.cap.host.get_pixels(page, LayerId(first), GetPixels { mask: true, raw: false, rect: Some(rect) }) {
                let png = base64::engine::general_purpose::STANDARD.encode(&p.data);
                for id in others {
                    let set = json!({"layer": id, "png": png, "x": p.rect[0], "y": p.rect[1], "mode": "replace"});
                    if let Err(e) = self.cap.host.execute_with("layer.layerMask.set", set, ExecOptions::silent(page)) {
                        log::warn!("opacity brush on {id}: {e}");
                    }
                }
            }
        }
        if let Some(b) = self.panel.opacity.as_mut() {
            b.seen = Some((rev, now));
        }
    }

    /// The `mask` ops of the texts whose mask changed (`changes`: mask_changes), each its whole mask.
    pub(crate) fn mask_ops(&mut self, page: DocumentId, changes: &[(u64, String, bool)]) -> Vec<Value> {
        let mut ops = vec![];
        for (id, path, has) in changes {
            if !has {
                ops.push(json!({"layer": path, "kind": "mask", "data": {"delete": true}}));
                continue;
            }
            match self.cap.host.get_pixels(page, LayerId(*id), GetPixels { mask: true, raw: false, rect: None }) {
                Ok(p) => {
                    let png = base64::engine::general_purpose::STANDARD.encode(&p.data);
                    ops.push(json!({"layer": path, "kind": "mask", "data": {"png": png, "x": p.rect[0], "y": p.rect[1]}}));
                }
                Err(e) => log::warn!("the mask of {path}: {e}"),
            }
        }
        ops
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_masks_change_is_said_once_and_only_then() {
        let s = |path: &str, mask: Option<u64>| Snap { path: path.into(), mask, ..Snap::default() };
        let before = HashMap::from([(1, s("lang_es/a", None)), (2, s("lang_es/b", Some(3))), (3, s("lang_es/c", Some(4))), (4, s("lang_es/d", None))]);
        let now = HashMap::from([(1, s("lang_es/a", Some(7))), (2, s("lang_es/b", Some(3))), (3, s("lang_es/c", None)), (4, s("lang_es/d", None)), (5, s("lang_es/e", Some(1)))]);
        assert_eq!(
            mask_changes(&before, &now),
            [(1, "lang_es/a".to_string(), true), (3, "lang_es/c".to_string(), false), (5, "lang_es/e".to_string(), true)]
        );
        assert_eq!(mask_changes(&now, &now), []);
    }

    #[test]
    fn the_rect_a_stroke_changed() {
        let a = vec![255u8; 5 * 4];
        let mut b = a.clone();
        b[5 + 1] = 0;
        b[2 * 5 + 3] = 10;
        assert_eq!(changed(&a, &b, 5), Some([1, 1, 3, 2]));
        assert_eq!(changed(&a, &a, 5), None);
        assert_eq!(changed(&a, &b[1..], 5), None);
    }

    /// On a real document: a text given a mask, painted black on part of it, reads as a mask op whose png has the black,
    /// and Capishot draws the text fainter there.
    #[test]
    fn a_painted_mask_goes_as_its_op() {
        let mut h = capishot_host::Host::new();
        h.execute("file.new", json!({"width": 40, "height": 20})).unwrap();
        let page = h.active_document().unwrap();
        let base = h.inspect(page, Default::default()).unwrap()["layers"][0]["id"].clone();
        h.execute("layer.select", json!({"layer": base})).unwrap();
        let g = h.execute("layer.new.group", json!({"name": "lang_es"})).unwrap();
        let _ = g;
        let es = h.inspect(page, Default::default()).unwrap()["layers"].as_array().unwrap().iter().find(|l| l["name"] == "lang_es").unwrap()["id"].clone();
        let id = h.execute("type.create", json!({"text": "HOLA", "x": 2, "y": 2, "size": 12})).unwrap()["layer"].as_u64().unwrap();
        h.execute("layer.moveTo", json!({"layer": id, "target": es, "position": "into"})).unwrap();
        h.execute("layer.layerMask.revealAll", json!({"layer": id})).unwrap();
        let before = crate::editor::texts_on(&h, page);
        let black = image::GrayImage::from_pixel(10, 10, image::Luma([0u8]));
        let mut png = vec![];
        black.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        let b64 = base64::engine::general_purpose::STANDARD.encode(&png);
        h.execute("layer.layerMask.set", json!({"layer": id, "png": b64, "x": 0, "y": 0, "mode": "replace"})).unwrap();
        let now = crate::editor::texts_on(&h, page);
        let ch = mask_changes(&before, &now);
        assert_eq!(ch.len(), 1, "{ch:?}");
        assert!(ch[0].2);
        let p = h.get_pixels(page, LayerId(id), GetPixels { mask: true, raw: true, rect: None }).unwrap();
        assert_eq!((p.width, p.height, p.data[0], p.data[15 * 40 + 30]), (40, 20, 0, 255));
    }
}
