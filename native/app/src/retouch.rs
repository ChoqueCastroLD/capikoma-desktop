//! The Limpieza's retouches on their way to the server, with nothing for the person to press: a moment after a stroke
//! ends (or on leaving the page, or Ctrl+S) the clean view before them and after is rendered off the frame, kept on this
//! PC and posted, one at a time, in order; the same queue as the texts' ops (unsent.rs). Pure but for the files.

use capishot_host::render::Rgba;
use serde_json::{Value, json};
use web_time::{Duration, Instant};

/// How long after the last change a retouch goes.
pub const AFTER: Duration = Duration::from_millis(1200);
/// It goes by this long after its first change, also while the person keeps at it (never during a stroke).
pub const AT_MOST: Duration = Duration::from_secs(15);

/// When the retouches not sent yet are due.
#[derive(Clone, Copy, Debug, Default)]
pub struct Timer {
    first: Option<Instant>,
    last: Option<Instant>,
    forced: bool,
}

impl Timer {
    /// A pixel changed.
    pub fn changed(&mut self, now: Instant) {
        self.first.get_or_insert(now);
        self.last = Some(now);
    }

    /// Now, not after the wait (Ctrl+S, the page left): as soon as no stroke is under way.
    pub fn force(&mut self) {
        self.forced = true;
    }

    pub fn clear(&mut self) {
        *self = Timer::default();
    }

    /// Due now? Never with a stroke under way or the AI filling something in: that would cut them in two.
    pub fn due(&self, now: Instant, stroking: bool, busy: bool) -> bool {
        if stroking || busy {
            return false;
        }
        self.forced
            || self.last.is_some_and(|l| now.saturating_duration_since(l) >= AFTER)
            || self.first.is_some_and(|f| now.saturating_duration_since(f) >= AT_MOST)
    }
}

/// What differs between two pictures of the same size: `[x, y, w, h]`.
pub fn changed_rect(a: &[u8], b: &[u8], w: u32, h: u32) -> Option<[u32; 4]> {
    let (w, h) = (w as usize, h as usize);
    if a.len() != b.len() || a.len() != w * h * 4 {
        return Some([0, 0, w as u32, h as u32]);
    }
    let row = |y: usize| a[y * w * 4..(y + 1) * w * 4] != b[y * w * 4..(y + 1) * w * 4];
    let top = (0..h).find(|&y| row(y))?;
    let bottom = (top..h).rev().find(|&y| row(y)).unwrap_or(top);
    let (mut left, mut right) = (w, 0);
    for y in top..=bottom {
        let (ra, rb) = (&a[y * w * 4..(y + 1) * w * 4], &b[y * w * 4..(y + 1) * w * 4]);
        for x in 0..w {
            if ra[x * 4..x * 4 + 4] != rb[x * 4..x * 4 + 4] {
                left = left.min(x);
                right = right.max(x);
            }
        }
    }
    Some([left as u32, top as u32, (right - left + 1) as u32, (bottom - top + 1) as u32])
}

/// A picture on white as RGB, black outside `rect`: the server compares the two and takes only what differs, so what is
/// outside weighs nothing (a stroke on a page is some kilobytes, not two whole pages).
pub fn flat_within(p: &[u8], w: u32, rect: [u32; 4]) -> Vec<u8> {
    let [x0, y0, rw, rh] = rect.map(|v| v as usize);
    let w = w as usize;
    let h = p.len() / 4 / w.max(1);
    let mut out = vec![0u8; w * h * 3];
    for y in y0..(y0 + rh).min(h) {
        for x in x0..(x0 + rw).min(w) {
            let (s, d) = ((y * w + x) * 4, (y * w + x) * 3);
            let a = p[s + 3] as u32;
            for c in 0..3 {
                out[d + c] = ((p[s + c] as u32 * a + 255 * (255 - a) + 127) / 255) as u8;
            }
        }
    }
    out
}

/// (grey, every pixel r = g = b, as one channel: a third to send; a retouch over most of a big page went past the
/// 100 MB a request may carry and was sent again and again, 2026-11-22)
fn png(rgb: &[u8], w: u32, h: u32) -> Result<Vec<u8>, String> {
    use image::ImageEncoder as _;
    let mut out = Vec::new();
    let grey = rgb.as_chunks::<3>().0.iter().all(|p| p[0] == p[1] && p[1] == p[2]);
    let one: Vec<u8>;
    let (data, kind) = if grey {
        one = rgb.as_chunks::<3>().0.iter().map(|p| p[0]).collect();
        (&one[..], image::ExtendedColorType::L8)
    } else {
        (rgb, image::ExtendedColorType::Rgb8)
    };
    image::codecs::png::PngEncoder::new_with_quality(&mut out, image::codecs::png::CompressionType::Fast, image::codecs::png::FilterType::Adaptive)
        .write_image(data, w, h, kind)
        .map_err(|e| e.to_string())?;
    Ok(out)
}

/// The clean view before a retouch and after, PNGs.
pub type Pair = (Vec<u8>, Vec<u8>);

/// A retouch as it goes to the server: the two PNGs of the page's size. None: nothing changed.
pub fn pair(before: &Rgba, after: &Rgba) -> Result<Option<Pair>, String> {
    let Some(rect) = changed_rect(&before.pixels, &after.pixels, after.width, after.height) else { return Ok(None) };
    let (a, b) = (flat_within(&before.pixels, after.width, rect), flat_within(&after.pixels, after.width, rect));
    Ok(Some((png(&a, after.width, after.height)?, png(&b, after.width, after.height)?)))
}

/// What a kept retouch changed, put over `page` (RGBA of its size): the page as the person left it, before the server has
/// taken it. Both PNGs read as they were sent.
pub fn lay_over(page: &mut [u8], w: u32, before: &[u8], after: &[u8]) -> Result<(), String> {
    let dec = |b: &[u8]| image::load_from_memory(b).map(|i| i.to_rgb8()).map_err(|e| e.to_string());
    let (a, b) = (dec(before)?, dec(after)?);
    if a.dimensions() != b.dimensions() || a.width() != w || page.len() != (a.width() * a.height() * 4) as usize {
        return Err("no es del tamaño de la página".into());
    }
    for (i, (x, y)) in a.as_raw().as_chunks::<3>().0.iter().zip(b.as_raw().as_chunks::<3>().0).enumerate() {
        if x != y {
            page[i * 4..i * 4 + 3].copy_from_slice(y);
            page[i * 4 + 3] = 255;
        }
    }
    Ok(())
}

/// What a request may carry: Cloudflare cuts anything past 100 MB.
pub const SEND_MAX: usize = 95 << 20;

/// A kept pair too big to send, made again as small as it goes (grey as one channel): ones kept on a PC before
/// 3.76.55 were RGB and a big page's went past 100 MB, sent again and again for ever. None: as it was.
pub fn slimmed(before: &[u8], after: &[u8]) -> Option<Pair> {
    if before.len() + after.len() <= SEND_MAX {
        return None;
    }
    let dec = |b: &[u8]| image::load_from_memory(b).map(|i| i.to_rgb8()).ok();
    let (a, b) = (dec(before)?, dec(after)?);
    let (w, h) = a.dimensions();
    Some((png(a.as_raw(), w, h).ok()?, png(b.as_raw(), w, h).ok()?))
}

/// A retouch's entry in the queue: its id, by which its two files are named.
pub fn entry(id: &str, own: bool) -> Value {
    json!({"op": id, "retouch": true, "own": own})
}

/// The queue's entry's id.
pub fn entry_id(v: &Value) -> &str {
    v["op"].as_str().unwrap_or_default()
}

/// Relleno generativo's retouch: a layer of its own on the server, never joined with the sitting's.
pub fn entry_own(v: &Value) -> bool {
    v["own"] == true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_big_kept_pair_is_sent_grey() {
        let (w, h) = (64u32, 48u32);
        let grey: Vec<u8> = (0..w * h).flat_map(|i| { let v = (i % 251) as u8; [v, v, v] }).collect();
        let rgb = |px: &[u8]| { use image::ImageEncoder as _; let mut o = Vec::new();
            image::codecs::png::PngEncoder::new(&mut o).write_image(px, w, h, image::ExtendedColorType::Rgb8).unwrap(); o };
        let a = rgb(&grey);
        assert!(slimmed(&a, &a).is_none(), "small pairs go as they are");
        let x = png(&grey, w, h).unwrap();
        assert_eq!(image::load_from_memory(&x).unwrap().to_rgb8().as_raw(), &grey);
        assert_eq!(image::load_from_memory(&x).unwrap().color(), image::ColorType::L8);
    }

    #[test]
    fn it_waits_for_the_stroke_and_the_pause() {
        let t = Instant::now();
        let mut d = Timer::default();
        assert!(!d.due(t, false, false), "nothing changed");
        d.changed(t);
        assert!(!d.due(t + Duration::from_millis(500), false, false));
        assert!(d.due(t + AFTER, false, false));
        assert!(!d.due(t + AFTER, true, false), "a stroke under way is never cut");
        assert!(!d.due(t + AFTER, false, true), "nor the AI's fill");
        // the person keeps at it: it goes all the same, between two strokes
        let mut d = Timer::default();
        d.changed(t);
        d.changed(t + AT_MOST - Duration::from_millis(100));
        assert!(!d.due(t + AT_MOST - Duration::from_millis(50), false, false));
        assert!(d.due(t + AT_MOST, false, false));
        assert!(!d.due(t + AT_MOST, true, false));
        // Ctrl+S: now, once the stroke ends
        let mut d = Timer::default();
        d.changed(t);
        d.force();
        assert!(d.due(t, false, false));
        assert!(!d.due(t, true, false));
        d.clear();
        assert!(!d.due(t + AT_MOST, false, false));
    }

    fn px(w: usize, h: usize, v: u8) -> Vec<u8> {
        [v, v, v, 255].repeat(w * h)
    }

    #[test]
    fn only_the_changed_part_weighs() {
        let (w, h) = (40, 30);
        let a = px(w, h, 200);
        let mut b = a.clone();
        assert_eq!(changed_rect(&a, &b, w as u32, h as u32), None);
        for (x, y) in [(5, 7), (12, 3), (9, 11)] {
            b[(y * w + x) * 4] = 10;
        }
        let r = changed_rect(&a, &b, w as u32, h as u32).unwrap();
        assert_eq!(r, [5, 3, 8, 9]);
        let f = flat_within(&b, w as u32, r);
        assert_eq!(f.len(), w * h * 3);
        assert_eq!(f[(7 * w + 5) * 3], 10, "inside: its pixels");
        assert_eq!(f[(29 * w + 39) * 3], 0, "outside: nothing");
        // (transparent, on white, as the server's clean view)
        let clear = vec![0u8; 4];
        assert_eq!(flat_within(&clear, 1, [0, 0, 1, 1]), [255, 255, 255]);
    }

    #[test]
    fn a_kept_retouch_lays_over_the_page_only_where_it_changed() {
        let (w, h) = (20u32, 10u32);
        let opaque = |v: u8| Rgba { width: w, height: h, rect: [0, 0, w as i32, h as i32], pixels: [v, v, v, 255].repeat((w * h) as usize) };
        let before = opaque(200);
        let mut after = opaque(200);
        after.pixels[(3 * 20 + 4) * 4..(3 * 20 + 4) * 4 + 3].copy_from_slice(&[1, 2, 3]);
        let (a, b) = pair(&before, &after).unwrap().unwrap();
        assert!(pair(&before, &before).unwrap().is_none());
        // the page changed around it meanwhile: that stays
        let mut page = opaque(90).pixels;
        lay_over(&mut page, w, &a, &b).unwrap();
        assert_eq!(page[(3 * 20 + 4) * 4..(3 * 20 + 4) * 4 + 4], [1, 2, 3, 255]);
        assert_eq!(page[0..4], [90, 90, 90, 255]);
        assert!(lay_over(&mut [0; 8], 2, &a, &b).is_err());
    }
}
