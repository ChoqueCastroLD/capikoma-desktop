//! Who is where, small: a person's photo or their initials in a circle of their colour; an agent's face, the same one
//! it has everywhere (ui/follow.rs: its colour and its eyes, no letters), so the two are told apart at a glance; several
//! half stacked, the first on top, as many circles as the room takes (the last one says +N when there are more) and one
//! tooltip that names them and what they do. The account's own face too. Each place asks with one call (`at`). This person isn't among them: they know where they are.

use eframe::egui::{self, Color32, Pos2, Rect, Stroke, Vec2};

use crate::api::Client;
use crate::app::{CapikomaApp, Images, Tex};
use crate::presence::Face;
use crate::theme;

/// How much of a circle the next one lets show.
const STEP: f32 = 0.7;

/// The hash the colours come from.
fn hash(s: &str) -> u32 {
    s.chars().fold(2_166_136_261u32, |h, c| (h ^ c as u32).wrapping_mul(16_777_619))
}

fn hsl(h: f32, s: f32, l: f32) -> Color32 {
    let a = s * l.min(1.0 - l);
    let f = |n: f32| {
        let k = (n + h / 30.0) % 12.0;
        ((l - a * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)) * 255.0) as u8
    };
    Color32::from_rgb(f(0.0), f(8.0), f(4.0))
}

/// A name's initials: two letters, one if the circle is too small to read two.
pub fn initials(name: &str, two: bool) -> String {
    let i: String = name.split_whitespace().filter_map(|w| w.chars().next()).take(if two { 2 } else { 1 }).flat_map(char::to_uppercase).collect();
    if i.is_empty() { "?".into() } else { i }
}

/// The most circles a stack draws, the count's included.
const MOST: usize = 4;

/// How a stack of `n` goes in `room` points of circles of `size`: the faces shown and how many the last circle counts.
pub fn fit(n: usize, size: f32, room: f32) -> (usize, usize) {
    // (never more than three faces and the count: a crowd over a cover hides it; the hover says them all)
    let circles = ((((room - size) / (size * STEP)).floor() as isize + 1).max(1) as usize).min(MOST);
    if n <= circles { (n, 0) } else { (circles - 1, n - (circles - 1)) }
}

/// A stack's width.
pub fn width(n: usize, size: f32, room: f32) -> f32 {
    let (shown, more) = fit(n, size, room);
    let circles = shown + usize::from(more > 0);
    if circles == 0 { 0.0 } else { size + size * STEP * (circles as f32 - 1.0) }
}

/// A person's circle: their photo, else their initials on their colour.
pub fn paint_person(ui: &egui::Ui, rect: Rect, name: &str, seed: &str, pic: Option<&egui::TextureHandle>) {
    if let Some(t) = pic {
        egui::Image::from_texture(egui::load::SizedTexture::from_handle(t)).corner_radius(rect.width() / 2.0).paint_at(ui, rect);
        return;
    }
    let size = rect.width();
    let p = ui.painter();
    p.circle_filled(rect.center(), size / 2.0, hsl((hash(seed) % 360) as f32, 0.5, 0.4));
    p.text(rect.center(), egui::Align2::CENTER_CENTER, initials(name, size >= 20.0), theme::semi((size * 0.44).max(9.0)), Color32::WHITE);
}

/// A picture of the server's (a path of it, or of the account's provider) when it is here.
pub fn pic(images: &mut Images, client: &Client, ctx: &egui::Context, url: &str) -> Option<egui::TextureHandle> {
    let full = if url.starts_with("http") { url.to_string() } else { client.url(url, &[]) };
    match images.get(client, ctx, &full) {
        Tex::Ready(t) => Some(t.clone()),
        _ => None,
    }
}

/// The stack ending at `end` (its middle right), in at most `room` points: one hover says them all. -> where it went.
pub fn stack(app: &mut CapikomaApp, ui: &egui::Ui, faces: &[Face], end: Pos2, size: f32, room: f32) -> Option<Rect> {
    if faces.is_empty() {
        return None;
    }
    let (shown, more) = fit(faces.len(), size, room);
    let w = width(faces.len(), size, room);
    let left = end.x - w;
    let at = |i: usize| Rect::from_min_size(egui::pos2(left + size * STEP * i as f32, end.y - size / 2.0), Vec2::splat(size));
    // (a ring of the ground around each, so the overlap reads; from the last, the first one on top, the count over all)
    let ground = theme::panel();
    for (i, g) in faces[..shown].iter().enumerate().rev() {
        let rect = at(i);
        ui.painter().circle_filled(rect.center(), size / 2.0 + 1.0, ground);
        if g.agent && g.seed == crate::capibot::NAME {
            super::capibot::paint_face(ui, rect);
        } else if g.agent {
            super::follow::paint_face(ui.painter(), rect.center(), size / 2.0, &g.seed);
        } else {
            let t = g.image.as_deref().and_then(|u| pic(&mut app.images, &app.client, ui.ctx(), u));
            paint_person(ui, rect, &g.name, &g.seed, t.as_ref());
        }
    }
    if more > 0 {
        let rect = at(shown);
        let p = ui.painter();
        p.circle_filled(rect.center(), size / 2.0 + 1.0, ground);
        p.circle_filled(rect.center(), size / 2.0, theme::raise2());
        p.text(rect.center(), egui::Align2::CENTER_CENTER, format!("+{more}"), egui::FontId::proportional((size * 0.46).max(9.0)), theme::text());
    }
    let all = Rect::from_min_max(egui::pos2(left, end.y - size / 2.0), egui::pos2(end.x, end.y + size / 2.0));
    let tip = faces.iter().map(|f| f.tip.as_str()).collect::<Vec<_>>().join("\n");
    let r = ui.interact(all, ui.scope_id().with(("faces", all.min.x as i32, all.min.y as i32)), egui::Sense::hover());
    // (read aloud as who is there: «Capibot trabajando en Limpieza, Ana»)
    let said = faces.iter().map(|f| f.tip.as_str()).collect::<Vec<_>>().join(", ");
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, format!("Aquí: {said}")));
    r.on_hover_text(tip);
    Some(all)
}

/// Who is at a work (and one of its chapters, and a page of it): their stack, ending at `end`, in `room` points.
pub fn at(app: &mut CapikomaApp, ui: &egui::Ui, (p, ch, pg): (&str, Option<&str>, Option<&str>), end: Pos2, size: f32, room: f32) -> Option<Rect> {
    let faces = faces_at(app, Some(p), ch, pg);
    stack(app, ui, &faces, end, size, room)
}

/// The faces at a place, none while nobody else is around.
pub fn faces_at(app: &CapikomaApp, p: Option<&str>, ch: Option<&str>, pg: Option<&str>) -> Vec<Face> {
    let s = &app.state;
    match &s.online {
        Some(a) if !(a.people.is_empty() && a.agents.is_empty()) => {
            // (an agent this app watches is where its latest call is: the same page Seguir goes to, even before who-is-where says so;
            // the list copied only then: asked once per thumbnail of the strip, a copy each was most of its cost)
            if !a.agents.iter().any(|x| s.watch.get(&x.id).is_some_and(|w| !w.ended)) {
                return a.faces(p, ch, pg, crate::library::now_ms(), &|w| s.title(w));
            }
            let mut a = a.clone();
            for x in a.agents.iter_mut() {
                if let Some(w) = s.watch.get(&x.id).filter(|w| !w.ended)
                    && let Some((wp, wch, wpg)) = crate::pagestate::split_key(&w.key)
                {
                    (x.project, x.chapter, x.page) = (wp, wch, wpg);
                }
            }
            a.faces(p, ch, pg, crate::library::now_ms(), &|w| s.title(w))
        }
        _ => vec![],
    }
}

/// The account's own face as a button.
pub fn avatar(app: &mut CapikomaApp, ui: &mut egui::Ui, name: &str, seed: &str, url: Option<&str>, size: f32) -> egui::Response {
    let (rect, r) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::click());
    let t = url.and_then(|u| pic(&mut app.images, &app.client, ui.ctx(), u));
    paint_person(ui, rect, name, seed, t.as_ref());
    if r.hovered() {
        ui.painter().circle_stroke(rect.center(), size / 2.0 + 1.0, Stroke::new(1.5, theme::line2()));
    }
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Someone's face in a list.
pub fn listed(ui: &mut egui::Ui, name: &str, pic: Option<&egui::TextureHandle>, size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::hover());
    paint_person(ui, rect, name, name, pic);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn as_many_circles_as_fit_the_last_says_how_many_more() {
        assert_eq!(fit(1, 18.0, 100.0), (1, 0));
        assert_eq!(fit(4, 18.0, 100.0), (4, 0));
        assert_eq!(fit(5, 18.0, 100.0), (3, 2), "three faces and the count, room or not");
        assert_eq!(fit(9, 18.0, 100.0), (3, 6));
    }

    #[test]
    fn a_narrow_thumbnail_takes_what_fits() {
        // (a tall page's thumbnail: two circles)
        assert_eq!(fit(1, 18.0, 31.0), (1, 0));
        assert_eq!(fit(3, 18.0, 31.0), (1, 2));
        assert!(width(3, 18.0, 31.0) <= 31.0);
        // (nothing fits but one: it counts them)
        assert_eq!(fit(2, 18.0, 18.0), (0, 2));
        assert_eq!(fit(1, 18.0, 18.0), (1, 0));
        assert_eq!(width(0, 18.0, 100.0), 0.0);
        assert!((width(3, 20.0, 100.0) - (20.0 + 2.0 * 20.0 * STEP)).abs() < 0.01);
    }

    #[test]
    fn initials_never_a_blank_circle() {
        assert_eq!(initials("Ana María Díaz", true), "AM");
        assert_eq!(initials("ana", true), "A");
        assert_eq!(initials("Ana María", false), "A");
        assert_eq!(initials("  ", true), "?");
    }
}
