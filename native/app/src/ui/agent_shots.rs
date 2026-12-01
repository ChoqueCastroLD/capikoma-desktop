//! The pictures under an agent's calls in the Agente tab (`api/agent-shot`): fetched and decoded off the frame only for
//! rows near what's on screen, made as small as they're shown, freed as soon as their row leaves the list, its agent's
//! card goes or the tab is closed, under a fixed ceiling. What the server no longer has collapses with no word. Also
//! what keeps the place of someone reading down the list while rows arrive above.

use std::collections::{HashMap, VecDeque};
use std::sync::mpsc::{Receiver, Sender, channel};

use eframe::egui::{self, Vec2};

use crate::api::Client;
use crate::platform;

/// The most the pictures of the list take, as textures (RGBA, bytes): past it the ones longest away from the screen go,
/// and nothing new is asked for.
pub const CEILING: usize = 24 << 20;
/// How many are on their way at once.
const FLYING: usize = 4;
/// One picture a frame goes to the GPU: a list of them arriving never costs a frame.
const UPLOADS: usize = 1;
/// A failure that isn't a 404 is tried this many times, a bit later each.
const TRIES: u32 = 3;
const RETRY_MS: u64 = 3000;

/// Which picture of a call: img (what it saw), before or after (the area it changed).
pub type Which = &'static str;

enum Slot {
    /// Asked, its try number.
    Flying(u32),
    /// Failed; asked again at this time, its try number.
    Later(u64, u32),
    /// The frame it was last near the screen in.
    Ready(egui::TextureHandle, u64),
}

/// What comes back from a fetch: the picture, gone for good, or try later.
enum Got {
    Picture(egui::ColorImage),
    Gone,
    Failed,
}

type Back = ((u64, Which), Got);

/// One picture bigger, on demand: its row stays as it is.
pub struct Big {
    pub id: u64,
    pub what: String,
    pub kinds: Vec<Which>,
    pics: HashMap<Which, Option<egui::TextureHandle>>,
}

pub struct Shots {
    map: HashMap<(u64, Which), Slot>,
    tx: Sender<Back>,
    rx: Receiver<Back>,
    /// Decoded, waiting for their turn to the GPU.
    arrived: VecDeque<Back>,
    flying: usize,
    frame: u64,
    /// The panel drew in this frame.
    used: bool,
    pub big: Option<Big>,
    big_tx: Sender<(u64, Which, Option<egui::ColorImage>)>,
    big_rx: Receiver<(u64, Which, Option<egui::ColorImage>)>,
    /// Each listed row's top this frame (screen points): what keeps the reader's place.
    pub tops: Vec<(u64, f32)>,
    /// Where the list's content starts this frame (screen points).
    origin: f32,
    /// A row of what's being read and its place in the list's content.
    anchor: Option<(u64, f32)>,
    /// Where the list scrolls next frame.
    pub scroll_to: Option<f32>,
    /// Each picture's rect on screen this frame, by call (for the tests' real pointer).
    pub rects: HashMap<(u64, Which), egui::Rect>,
    /// Asked for since the start (how many fetches a list costs).
    pub asked: usize,
}

impl Default for Shots {
    fn default() -> Shots {
        let (tx, rx) = channel();
        let (big_tx, big_rx) = channel();
        Shots {
            map: HashMap::new(),
            tx,
            rx,
            arrived: VecDeque::new(),
            flying: 0,
            frame: 0,
            used: false,
            big: None,
            big_tx,
            big_rx,
            tops: vec![],
            origin: 0.0,
            anchor: None,
            scroll_to: None,
            rects: HashMap::new(),
            asked: 0,
        }
    }
}

fn tex_bytes(t: &egui::TextureHandle) -> usize {
    let [w, h] = t.size();
    w * h * 4
}

fn url(client: &Client, id: u64, which: Which) -> String {
    client.url("api/agent-shot", &[("id", id.to_string()), ("k", which.to_string())])
}

impl Shots {
    /// The start of the panel, whose content starts at `origin`: what came back. -> the calls whose pictures the server
    /// no longer has.
    pub fn begin(&mut self, ctx: &egui::Context, origin: f32) -> Vec<u64> {
        self.used = true;
        self.frame += 1;
        self.origin = origin;
        self.tops.clear();
        self.rects.clear();
        let mut gone = vec![];
        while let Ok(b) = self.rx.try_recv() {
            self.flying = self.flying.saturating_sub(1);
            self.arrived.push_back(b);
        }
        let now = crate::library::now_ms();
        let mut uploads = 0;
        while uploads < UPLOADS || self.arrived.front().is_some_and(|(_, g)| !matches!(g, Got::Picture(_))) {
            let Some((key, got)) = self.arrived.pop_front() else { break };
            // (its row left the list while it came)
            let Some(Slot::Flying(tries)) = self.map.get(&key) else { continue };
            let tries = *tries;
            match got {
                Got::Picture(img) => {
                    uploads += 1;
                    let t = ctx.load_texture(format!("agent-shot-{}-{}", key.0, key.1), img, egui::TextureOptions::LINEAR);
                    self.map.insert(key, Slot::Ready(t, self.frame));
                }
                Got::Gone => {
                    self.map.remove(&key);
                    gone.push(key.0);
                }
                Got::Failed if tries >= TRIES => {
                    self.map.remove(&key);
                    gone.push(key.0);
                }
                Got::Failed => {
                    self.map.insert(key, Slot::Later(now + RETRY_MS * u64::from(tries), tries + 1));
                    ctx.request_repaint_after(std::time::Duration::from_millis(RETRY_MS * u64::from(tries)));
                }
            }
        }
        if !self.arrived.is_empty() {
            ctx.request_repaint();
        }
        while let Ok((id, which, img)) = self.big_rx.try_recv() {
            if let Some(b) = self.big.as_mut().filter(|b| b.id == id) {
                b.pics.insert(which, img.map(|i| ctx.load_texture(format!("agent-big-{id}-{which}"), i, egui::TextureOptions::LINEAR)));
            }
        }
        gone
    }

    /// What the pictures take now, bytes.
    pub fn bytes(&self) -> usize {
        let row: usize = self.map.values().map(|s| if let Slot::Ready(t, _) = s { tex_bytes(t) } else { 0 }).sum();
        let big: usize = self.big.iter().flat_map(|b| b.pics.values().flatten()).map(tex_bytes).sum();
        row + big
    }

    /// How many are textures now.
    pub fn textures(&self) -> usize {
        self.map.values().filter(|s| matches!(s, Slot::Ready(..))).count() + self.big.iter().flat_map(|b| b.pics.values().flatten()).count()
    }

    /// Whether this call's picture is a texture now.
    pub fn loaded(&self, id: u64, which: Which) -> bool {
        matches!(self.map.get(&(id, which)), Some(Slot::Ready(..)))
    }

    /// The picture if it's here. `near`: its row is close to the screen, so it's kept and asked for if it isn't; `px`: the
    /// size it's shown at.
    pub fn get(&mut self, client: &Client, ctx: &egui::Context, id: u64, which: Which, near: bool, px: [u32; 2]) -> Option<egui::TextureHandle> {
        let key = (id, which);
        let frame = self.frame;
        let mut tries = 1;
        match self.map.get_mut(&key) {
            Some(Slot::Ready(t, f)) => {
                if near {
                    *f = frame;
                }
                return Some(t.clone());
            }
            Some(Slot::Flying(_)) => return None,
            Some(Slot::Later(at, n)) => {
                if crate::library::now_ms() < *at {
                    return None;
                }
                tries = *n;
            }
            None => {}
        }
        if !near || self.flying >= FLYING || self.bytes() >= CEILING {
            return None;
        }
        self.map.insert(key, Slot::Flying(tries));
        self.flying += 1;
        self.asked += 1;
        let (c, tx, ctx, u) = (client.clone(), self.tx.clone(), ctx.clone(), url(client, id, which));
        platform::spawn(async move {
            let got = match c.bytes(&u).await {
                Ok(b) => decode(&b, Some(px)).map_or(Got::Gone, Got::Picture),
                Err(e) if e.status == 404 => Got::Gone,
                Err(_) => Got::Failed,
            };
            let _ = tx.send((key, got));
            ctx.request_repaint();
        });
        None
    }

    /// After the rows: what's no longer on any list goes, and past the ceiling the pictures longest off the screen.
    pub fn keep_only(&mut self, listed: &std::collections::HashSet<u64>) {
        self.map.retain(|(id, _), _| listed.contains(id));
        self.arrived.retain(|((id, _), _)| listed.contains(id));
        if self.big.as_ref().is_some_and(|b| !listed.contains(&b.id)) {
            self.big = None;
        }
        while self.bytes() > CEILING {
            let frame = self.frame;
            let oldest = self
                .map
                .iter()
                .filter_map(|(k, s)| if let Slot::Ready(_, f) = s { Some((*f, *k)) } else { None })
                .filter(|(f, _)| *f < frame)
                .min_by_key(|(f, _)| *f);
            let Some((_, k)) = oldest else { break };
            self.map.remove(&k);
        }
    }

    /// The end of a frame: the tab isn't on screen, so nothing of it stays.
    pub fn frame_end(&mut self, watch: &mut crate::follow::Watch) {
        if !std::mem::take(&mut self.used) && (!self.map.is_empty() || self.big.is_some() || watch.reading || self.anchor.is_some()) {
            self.map.clear();
            self.arrived.clear();
            self.big = None;
            self.anchor = None;
            self.scroll_to = None;
            watch.set_reading(false);
        }
    }

    /// One picture bigger: its whole pictures come as the server has them.
    pub fn open_big(&mut self, client: &Client, ctx: &egui::Context, id: u64, what: &str, kinds: Vec<Which>) {
        self.big = Some(Big { id, what: what.to_string(), kinds: kinds.clone(), pics: HashMap::new() });
        for which in kinds {
            let (c, tx, ctx, u) = (client.clone(), self.big_tx.clone(), ctx.clone(), url(client, id, which));
            platform::spawn(async move {
                let img = c.bytes(&u).await.ok().and_then(|b| decode(&b, None));
                let _ = tx.send((id, which, img));
                ctx.request_repaint();
            });
        }
    }

    pub fn big_pic(&self, which: Which) -> Option<Option<egui::TextureHandle>> {
        self.big.as_ref().and_then(|b| b.pics.get(which).cloned())
    }

    /// After the list is laid out: rows that changed above what's being read (one arrived, a picture came or left) move
    /// the scroll by as much, in this same frame's next pass. -> whether the person is down the list.
    pub fn keep_place(&mut self, ctx: &egui::Context, offset: f32, view: egui::Rect) -> bool {
        // (from the content's start, not the view's: the person's own scroll is no shift)
        let origin = self.origin;
        let in_content = |top: f32| top - origin;
        let reading = offset > 1.0;
        if reading
            && let Some((id, was)) = self.anchor
            && let Some((_, top)) = self.tops.iter().find(|(i, _)| *i == id)
        {
            let shift = in_content(*top) - was;
            if shift.abs() > 0.5 {
                self.scroll_to = Some(offset + shift);
                self.anchor = Some((id, was + shift));
                ctx.request_discard("the rows above what's being read changed");
                return reading;
            }
        }
        // (a row a bit below the view's top: a new one coming in above it never takes its place)
        let line = view.top() + view.height() * 0.25;
        let row = self.tops.iter().find(|(_, top)| *top >= line).or(self.tops.last());
        self.anchor = reading.then(|| row.map(|(i, top)| (*i, in_content(*top)))).flatten();
        reading
    }
}

/// A picture off the frame: as small as it's shown when that's given.
fn decode(bytes: &[u8], px: Option<[u32; 2]>) -> Option<egui::ColorImage> {
    let img = image::load_from_memory(bytes).ok()?;
    let img = match px {
        Some([w, h]) if img.width() > w || img.height() > h => img.thumbnail(w.max(1), h.max(1)),
        _ => img,
    };
    let img = img.to_rgba8();
    Some(egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw()))
}

/// A picture inside `room`: whole, at its left and top, never larger than it fits.
pub fn fitted(tex: &egui::TextureHandle, room: egui::Rect) -> egui::Rect {
    let [w, h] = tex.size();
    let k = (room.width() / w.max(1) as f32).min(room.height() / h.max(1) as f32);
    egui::Rect::from_min_size(room.left_top(), Vec2::new(w as f32 * k, h as f32 * k))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tex(ctx: &egui::Context, w: usize, h: usize) -> egui::TextureHandle {
        ctx.load_texture("t", egui::ColorImage::filled([w, h], egui::Color32::WHITE), egui::TextureOptions::LINEAR)
    }

    #[test]
    fn a_row_off_the_list_frees_its_texture_and_the_ceiling_holds() {
        let ctx = egui::Context::default();
        let mut s = Shots { frame: 5, ..Shots::default() };
        s.map.insert((1, "img"), Slot::Ready(tex(&ctx, 100, 100), 5));
        s.map.insert((2, "before"), Slot::Ready(tex(&ctx, 100, 100), 5));
        s.map.insert((2, "after"), Slot::Ready(tex(&ctx, 100, 100), 5));
        assert_eq!((s.textures(), s.bytes()), (3, 120_000));
        s.keep_only(&[2].into_iter().collect());
        assert_eq!(s.textures(), 2, "row 1 left the list");
        assert!(!s.loaded(1, "img") && s.loaded(2, "after"));
        // (past the ceiling the pictures longest off the screen go first, what's near stays)
        s.map.insert((3, "img"), Slot::Ready(tex(&ctx, 2000, 2000), 1));
        s.map.insert((4, "img"), Slot::Ready(tex(&ctx, 2000, 2000), 2));
        s.map.insert((5, "img"), Slot::Ready(tex(&ctx, 2000, 2000), 3));
        s.map.insert((6, "img"), Slot::Ready(tex(&ctx, 2000, 2000), 4));
        s.keep_only(&[2, 3, 4, 5, 6].into_iter().collect());
        assert!(s.bytes() <= CEILING, "{}", s.bytes());
        assert!(!s.loaded(3, "img") && s.loaded(6, "img") && s.loaded(2, "after"));
    }

    #[test]
    fn the_tab_closed_leaves_nothing() {
        let ctx = egui::Context::default();
        let mut s = Shots::default();
        let mut w = crate::follow::Watch::default();
        w.set_reading(true);
        s.map.insert((1, "img"), Slot::Ready(tex(&ctx, 10, 10), 0));
        s.used = true;
        s.frame_end(&mut w);
        assert_eq!(s.textures(), 1, "drawn this frame: it stays");
        s.frame_end(&mut w);
        assert_eq!(s.textures(), 0);
        assert!(!w.reading);
    }

    #[test]
    fn a_row_arriving_above_keeps_what_is_being_read_in_place() {
        let ctx = egui::Context::default();
        let view = egui::Rect::from_min_size(egui::pos2(0.0, 100.0), Vec2::new(300.0, 500.0));
        let mut s = Shots::default();
        // (scrolled 200: rows every 50 from the content's top; row 11 is the first past a quarter of the view)
        let layout = |s: &mut Shots, ids: &[u64], offset: f32| {
            s.origin = view.top() - offset;
            s.tops = ids.iter().enumerate().map(|(i, id)| (*id, s.origin + 50.0 * i as f32)).collect();
        };
        let ids: Vec<u64> = (10..=18).rev().collect();
        layout(&mut s, &ids, 200.0);
        assert!(s.keep_place(&ctx, 200.0, view));
        assert_eq!(s.anchor.unwrap().0, 11);
        // (one arrives: everything goes 50 down, the scroll follows)
        let mut more = vec![19];
        more.extend(&ids);
        layout(&mut s, &more, 200.0);
        s.keep_place(&ctx, 200.0, view);
        assert_eq!(s.scroll_to, Some(250.0));
        s.scroll_to = None;
        // (the person's own scroll is no shift)
        layout(&mut s, &more, 300.0);
        s.keep_place(&ctx, 300.0, view);
        assert_eq!(s.scroll_to, None);
        // (at the top nothing holds: the new one is seen)
        layout(&mut s, &more, 0.0);
        assert!(!s.keep_place(&ctx, 0.0, view));
        layout(&mut s, &[20, 19], 0.0);
        s.keep_place(&ctx, 0.0, view);
        assert_eq!((s.scroll_to, s.anchor), (None, None));
    }

    #[test]
    fn it_fits_whole_at_its_top_left() {
        let ctx = egui::Context::default();
        let room = egui::Rect::from_min_size(egui::pos2(10.0, 20.0), Vec2::new(300.0, 100.0));
        let r = fitted(&tex(&ctx, 200, 400), room);
        assert_eq!((r.left_top(), r.size()), (room.left_top(), Vec2::new(50.0, 100.0)));
        let r = fitted(&tex(&ctx, 600, 100), room);
        assert_eq!(r.size(), Vec2::new(300.0, 50.0));
    }
}
