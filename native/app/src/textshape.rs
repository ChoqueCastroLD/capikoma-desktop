//! Where a text's lines wrap, as geometry: the four forms (Sin ajuste, Caja, Elipse, Libre) read from what the PSD holds,
//! the handles of Seleccionar and what a drag on each does. Pure, no drawing: a free contour and an ellipse are the same
//! thing in the file, a closed path, and its points tell them apart.

use serde_json::{Value, json};

/// A closed path's point: its anchor and its handles, in document px (or text space, by who reads it).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Knot {
    pub anchor: [f64; 2],
    pub in_ctrl: [f64; 2],
    pub out_ctrl: [f64; 2],
    pub smooth: bool,
}

/// How far a circle's handle reaches, per radius, for a cubic to draw its quarter.
const KAPPA: f64 = 0.552_284_75;

impl Knot {
    pub fn corner(p: [f64; 2]) -> Knot {
        Knot { anchor: p, in_ctrl: p, out_ctrl: p, smooth: false }
    }

    fn is_corner(&self) -> bool {
        self.in_ctrl == self.anchor && self.out_ctrl == self.anchor
    }

    /// Moved with its handles.
    pub fn moved(&self, d: [f64; 2]) -> Knot {
        let m = |p: [f64; 2]| [p[0] + d[0], p[1] + d[1]];
        Knot { anchor: m(self.anchor), in_ctrl: m(self.in_ctrl), out_ctrl: m(self.out_ctrl), smooth: self.smooth }
    }

    /// Each of its points through `f`.
    pub fn map(&self, f: impl Fn([f64; 2]) -> [f64; 2]) -> Knot {
        Knot { anchor: f(self.anchor), in_ctrl: f(self.in_ctrl), out_ctrl: f(self.out_ctrl), smooth: self.smooth }
    }
}

fn r2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

fn p2(p: [f64; 2]) -> [f64; 2] {
    [r2(p[0]), r2(p[1])]
}

/// Points as the `area` op and `type.edit`'s path say them: a corner as `[x, y]`, a point with handles whole.
pub fn knots_json(knots: &[Knot]) -> Value {
    knots
        .iter()
        .map(
            |k| {
                if k.is_corner() {
                    json!(p2(k.anchor))
                } else {
                    json!({"anchor": p2(k.anchor), "in": p2(k.in_ctrl), "out": p2(k.out_ctrl), "smooth": k.smooth})
                }
            },
        )
        .collect()
}

/// An ellipse inside the box `[x0, y0, x1, y1]`: four smooth points.
pub fn ellipse_knots(b: [f64; 4]) -> Vec<Knot> {
    let (cx, cy) = ((b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0);
    let (rx, ry) = ((b[2] - b[0]) / 2.0, (b[3] - b[1]) / 2.0);
    let (kx, ky) = (rx * KAPPA, ry * KAPPA);
    vec![
        Knot { anchor: [cx, b[1]], in_ctrl: [cx - kx, b[1]], out_ctrl: [cx + kx, b[1]], smooth: true },
        Knot { anchor: [b[2], cy], in_ctrl: [b[2], cy - ky], out_ctrl: [b[2], cy + ky], smooth: true },
        Knot { anchor: [cx, b[3]], in_ctrl: [cx + kx, b[3]], out_ctrl: [cx - kx, b[3]], smooth: true },
        Knot { anchor: [b[0], cy], in_ctrl: [b[0], cy + ky], out_ctrl: [b[0], cy - ky], smooth: true },
    ]
}

/// The box's four corners, clockwise from its top-left.
pub fn box_knots(b: [f64; 4]) -> Vec<Knot> {
    [[b[0], b[1]], [b[2], b[1]], [b[2], b[3]], [b[0], b[3]]].into_iter().map(Knot::corner).collect()
}

/// `[x0, y0, x1, y1]` around the points.
pub fn bbox(knots: &[Knot]) -> [f64; 4] {
    let mut b = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    for k in knots {
        b = [b[0].min(k.anchor[0]), b[1].min(k.anchor[1]), b[2].max(k.anchor[0]), b[3].max(k.anchor[1])];
    }
    b
}

/// The closed path an ellipse (in text space, so a turned one still is): four smooth points at a circle's handles, or a
/// polygon of many points on one (what the panel made before; page.py's area). Anything else is a free contour.
pub fn is_ellipse(knots: &[Knot]) -> bool {
    let [x0, y0, x1, y1] = bbox(knots);
    let (cx, cy, rx, ry) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0, (x1 - x0) / 2.0, (y1 - y0) / 2.0);
    if rx < 1.0 || ry < 1.0 {
        return false;
    }
    let on_it = |p: [f64; 2], slack: f64| (((p[0] - cx) / rx).powi(2) + ((p[1] - cy) / ry).powi(2) - 1.0).abs() < slack;
    match knots.len() {
        4 => {
            let reach = |k: &Knot| {
                let across = (k.anchor[1] - cy).abs() > (k.anchor[0] - cx).abs();
                let want = if across { rx * KAPPA } else { ry * KAPPA };
                let got = if across { (k.out_ctrl[0] - k.anchor[0]).abs() } else { (k.out_ctrl[1] - k.anchor[1]).abs() };
                (got - want).abs() <= (want * 0.1).max(1.0)
            };
            knots.iter().all(|k| on_it(k.anchor, 0.05) && reach(k))
        }
        n if n >= 12 => knots.iter().all(|k| k.is_corner() && on_it(k.anchor, 0.08 + 2.0 / rx.min(ry))),
        _ => false,
    }
}

/// The point of a segment at its middle, and the two segments it leaves (de Casteljau): where a new point goes.
fn split(a: &Knot, b: &Knot) -> (Knot, Knot, Knot) {
    let mid = |p: [f64; 2], q: [f64; 2]| [(p[0] + q[0]) / 2.0, (p[1] + q[1]) / 2.0];
    let (p1, p2, q) = (mid(a.anchor, a.out_ctrl), mid(a.out_ctrl, b.in_ctrl), mid(b.in_ctrl, b.anchor));
    let (r1, r2) = (mid(p1, p2), mid(p2, q));
    let c = mid(r1, r2);
    (Knot { out_ctrl: p1, ..*a }, Knot { anchor: c, in_ctrl: r1, out_ctrl: r2, smooth: !(a.is_corner() && b.is_corner()) }, Knot { in_ctrl: q, ..*b })
}

/// Where the segment after point `i` passes at its middle: the handle that adds a point there.
pub fn segment_middle(knots: &[Knot], i: usize) -> [f64; 2] {
    let (a, b) = (&knots[i], &knots[(i + 1) % knots.len()]);
    split(a, b).1.anchor
}

/// A new point in the middle of the segment after point `i`; the contour's shape stays.
pub fn with_point(knots: &[Knot], i: usize) -> Vec<Knot> {
    let n = knots.len();
    let j = (i + 1) % n;
    let (a, c, b) = split(&knots[i], &knots[j]);
    let mut out = knots.to_vec();
    out[i] = a;
    out[j] = b;
    out.insert(i + 1, c);
    out
}

/// Point `i` gone; a contour needs three.
pub fn without_point(knots: &[Knot], i: usize) -> Option<Vec<Knot>> {
    if knots.len() <= 3 {
        return None;
    }
    let mut out = knots.to_vec();
    out.remove(i);
    Some(out)
}

/// An ellipse with twice its points, the same shape: what Libre starts from on one (four are the ellipse's own).
pub fn split_all(knots: &[Knot]) -> Vec<Knot> {
    let mut out = knots.to_vec();
    for i in (0..knots.len()).rev() {
        out = with_point(&out, i);
    }
    out
}

/// A box's handle: 0 top-left, clockwise, every other a corner.
pub const BOX_HANDLES: [[f64; 2]; 8] = [[0.0, 0.0], [0.5, 0.0], [1.0, 0.0], [1.0, 0.5], [1.0, 1.0], [0.5, 1.0], [0.0, 1.0], [0.0, 0.5]];

/// A text's transform `m` (its space to the page) with its frame `from` (`[x, y, w, h]`, its own space) taken to `to`: the
/// letters scale with it.
pub fn frame_scaled(m: [f64; 6], from: [f64; 4], to: [f64; 4]) -> [f64; 6] {
    let (sx, sy) = (to[2] / from[2].max(1e-6), to[3] / from[3].max(1e-6));
    let (tx, ty) = (to[0] - from[0] * sx, to[1] - from[1] * sy);
    let [a, b, c, d, e, f] = m;
    [a * sx, b * sx, c * sy, d * sy, a * tx + c * ty + e, b * tx + d * ty + f]
}

/// The box `[x, y, w, h]` with handle `h` at point `p`: the opposite side stays. Never smaller than `min`.
pub fn box_dragged(b: [f64; 4], h: usize, p: [f64; 2], min: f64) -> [f64; 4] {
    let [fx, fy] = BOX_HANDLES[h];
    let (mut x0, mut y0, mut x1, mut y1) = (b[0], b[1], b[0] + b[2], b[1] + b[3]);
    if fx == 0.0 {
        x0 = p[0].min(x1 - min);
    } else if fx == 1.0 {
        x1 = p[0].max(x0 + min);
    }
    if fy == 0.0 {
        y0 = p[1].min(y1 - min);
    } else if fy == 1.0 {
        y1 = p[1].max(y0 + min);
    }
    [x0, y0, x1 - x0, y1 - y0]
}

/// `m` (text space to document) turned by `angle` about document point `c`.
pub fn turned(m: [f64; 6], c: [f64; 2], angle: f64) -> [f64; 6] {
    let (s, k) = angle.sin_cos();
    let at = |x: f64, y: f64| [k * x - s * y, s * x + k * y];
    let [a, b] = at(m[0], m[1]);
    let [cc, d] = at(m[2], m[3]);
    let [e, f] = at(m[4] - c[0], m[5] - c[1]);
    [a, b, cc, d, e + c[0], f + c[1]]
}

/// Whether `m` slants its text, or stretches it more one way than the other: its frame drawn as a trapezoid or a
/// rhombus rather than a rectangle.
pub fn slanted(m: [f64; 6]) -> bool {
    let (ux, vx) = (m[0].hypot(m[1]), m[2].hypot(m[3]));
    if ux < 1e-9 || vx < 1e-9 {
        return false;
    }
    let cos = (m[0] * m[2] + m[1] * m[3]) / (ux * vx);
    cos.abs() > 0.005 || (ux / vx - 1.0).abs() > 0.005
}

/// `m` upright and square again about document point `c`: no turn, no slant, the same size its letters had on average.
pub fn upright(m: [f64; 6], c: [f64; 2]) -> [f64; 6] {
    let k = (m[0] * m[3] - m[1] * m[2]).abs().sqrt().max(1e-6);
    // (text space's point under c stays under c)
    let Some(back) = to_text(m) else { return m };
    let p = back(c);
    [k, 0.0, 0.0, k, c[0] - k * p[0], c[1] - k * p[1]]
}

/// The step a turn snaps to, in degrees: 45 and 90 and the rest are on it.
pub const TURN_STEP: f64 = 15.0;

/// How far `m` is turned, clockwise on screen, in degrees (-180, 180].
pub fn angle_of(m: [f64; 6]) -> f64 {
    let a = m[1].atan2(m[0]).to_degrees();
    let a = (a * 100.0).round() / 100.0;
    if a <= -180.0 { a + 360.0 } else { a }
}

/// A drag of `delta` radians from a text at `from` degrees: where it ends up, in radians from where it was. On a step of
/// [`TURN_STEP`] of the page's own angles, unless it's `free`.
pub fn turn_of(from: f64, delta: f64, free: bool) -> f64 {
    if free {
        return delta;
    }
    let to = ((from + delta.to_degrees()) / TURN_STEP).round() * TURN_STEP;
    (to - from).to_radians()
}

/// The box with handle `h` at `p`, as [`box_dragged`]; a corner keeps its proportion (the opposite corner stays).
pub fn box_dragged_kept(b: [f64; 4], h: usize, p: [f64; 2], min: f64) -> [f64; 4] {
    let n = box_dragged(b, h, p, min);
    let [fx, fy] = BOX_HANDLES[h];
    if (fx != 0.0 && fx != 1.0) || (fy != 0.0 && fy != 1.0) || b[2] <= 0.0 || b[3] <= 0.0 {
        return n;
    }
    let k = (n[2] / b[2]).max(n[3] / b[3]).max((min / b[2]).max(min / b[3]));
    let (w, ht) = (b[2] * k, b[3] * k);
    let x = if fx == 0.0 { b[0] + b[2] - w } else { b[0] };
    let y = if fy == 0.0 { b[1] + b[3] - ht } else { b[1] };
    [x, y, w, ht]
}

/// The inverse of `m`, as a function of a document point: None when it's flat.
pub fn to_text(m: [f64; 6]) -> Option<impl Fn([f64; 2]) -> [f64; 2]> {
    let det = m[0] * m[3] - m[1] * m[2];
    (det.abs() > 1e-9).then_some(move |p: [f64; 2]| {
        let (x, y) = (p[0] - m[4], p[1] - m[5]);
        [(m[3] * x - m[2] * y) / det, (-m[1] * x + m[0] * y) / det]
    })
}

/// Text space to document through `m`.
pub fn to_doc(m: [f64; 6], p: [f64; 2]) -> [f64; 2] {
    [m[0] * p[0] + m[2] * p[1] + m[4], m[1] * p[0] + m[3] * p[1] + m[5]]
}

/// Where a text's lines break by the wrapping alone (not at a line break it has): `(at, its end, hyphen)`, last first, to be
/// made real breaks one by one. `lines`: `type.info`'s (start, end). `hyphen`: the text breaks words with a hyphen.
pub fn soft_breaks(text: &str, lines: &[(usize, usize)], hyphen: bool) -> Vec<(usize, usize, bool)> {
    let c: Vec<char> = text.chars().collect();
    let mut out = vec![];
    for w in lines.windows(2) {
        let (a, b) = (w[0].1.min(c.len()), w[1].0.min(c.len()));
        // (the wrap's space at the line's end goes with the break)
        let mut at = a.min(b);
        while at > 0 && c[at - 1] == ' ' {
            at -= 1;
        }
        if at > 0 && c[at - 1] == '\n' {
            continue;
        }
        if (a..b).any(|i| c[i] == '\n') {
            continue;
        }
        let word_cut = hyphen && at == b && b < c.len() && c[at - 1].is_alphabetic() && c[b].is_alphabetic();
        out.push((at, b, word_cut));
    }
    out.reverse();
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_slanted_text_comes_back_square_where_it_was() {
        // (a trapezoid: its top level, its sides leaning)
        let m = [1.2, 0.0, 0.45, 1.2, 300.0, 200.0];
        assert!(super::slanted(m));
        let c = super::to_doc(m, [50.0, 20.0]);
        let u = super::upright(m, c);
        assert!(!super::slanted(u), "{u:?}");
        assert!(super::angle_of(u).abs() < 0.01);
        let back = super::to_doc(u, [50.0, 20.0]);
        assert!((back[0] - c[0]).abs() < 1e-6 && (back[1] - c[1]).abs() < 1e-6, "its middle stays: {back:?} {c:?}");
        assert!((u[0] - 1.2).abs() < 1e-6, "its size stays: {u:?}");
        assert!(!super::slanted(super::turned([1.0, 0.0, 0.0, 1.0, 0.0, 0.0], [0.0, 0.0], 0.4)), "a turn alone isn't a slant");
    }

    use super::*;

    #[test]
    fn an_ellipse_is_told_from_a_free_contour() {
        let e = ellipse_knots([0.0, 0.0, 200.0, 100.0]);
        assert!(is_ellipse(&e));
        // (the polygon the panel made before, whole pixels)
        let poly: Vec<Knot> = (0..32)
            .map(|i| {
                let a = f64::from(i) / 32.0 * std::f64::consts::TAU;
                Knot::corner([(100.0 + 100.0 * a.cos()).round(), (50.0 + 50.0 * a.sin()).round()])
            })
            .collect();
        assert!(is_ellipse(&poly));
        assert!(!is_ellipse(&box_knots([0.0, 0.0, 200.0, 100.0])));
        // (a point dragged off it, more points with the same shape: free)
        let mut moved = e.clone();
        moved[1] = moved[1].moved([30.0, 0.0]);
        assert!(!is_ellipse(&moved));
        assert!(!is_ellipse(&split_all(&e)));
    }

    #[test]
    fn a_new_point_leaves_the_shape_alone() {
        let e = ellipse_knots([0.0, 0.0, 200.0, 200.0]);
        let more = with_point(&e, 0);
        assert_eq!(more.len(), 5);
        // (a circle's middle of a quarter is on the circle)
        let c = more[1].anchor;
        assert!(((c[0] - 100.0).hypot(c[1] - 100.0) - 100.0).abs() < 0.5, "{c:?}");
        // (straight sides: a corner point on the side, no handles)
        let b = box_knots([0.0, 0.0, 100.0, 50.0]);
        let more = with_point(&b, 1);
        assert_eq!(more[2].anchor, [100.0, 25.0]);
        assert_eq!(segment_middle(&b, 3), [0.0, 25.0]);
        assert_eq!(without_point(&more, 2).unwrap().len(), 4);
        let three = &b[..3];
        assert!(without_point(three, 0).is_none());
    }

    #[test]
    fn a_box_handle_moves_its_sides() {
        let b = [10.0, 10.0, 100.0, 50.0];
        assert_eq!(box_dragged(b, 4, [200.0, 100.0], 8.0), [10.0, 10.0, 190.0, 90.0]);
        assert_eq!(box_dragged(b, 3, [200.0, 100.0], 8.0), [10.0, 10.0, 190.0, 50.0]);
        assert_eq!(box_dragged(b, 0, [0.0, 0.0], 8.0), [0.0, 0.0, 110.0, 60.0]);
        // (past the other side: as small as it goes)
        assert_eq!(box_dragged(b, 2, [0.0, 500.0], 8.0), [10.0, 52.0, 8.0, 8.0]);
    }

    #[test]
    fn a_turn_snaps_unless_its_free() {
        let close = |a: f64, b: f64| assert!((a - b).abs() < 1e-6, "{a} {b}");
        // (a little past a step: the step; from a free angle: the page's steps, not steps from there)
        close(turn_of(0.0, 17f64.to_radians(), false).to_degrees(), 15.0);
        close(turn_of(0.0, 7f64.to_radians(), false).to_degrees(), 0.0);
        close(turn_of(23.0, 25f64.to_radians(), false).to_degrees() + 23.0, 45.0);
        close(turn_of(0.0, 88f64.to_radians(), false).to_degrees(), 90.0);
        close(turn_of(0.0, 17f64.to_radians(), true).to_degrees(), 17.0);
        close(angle_of(turned([1.0, 0.0, 0.0, 1.0, 5.0, 5.0], [0.0, 0.0], 30f64.to_radians())), 30.0);
        close(angle_of(turned([1.0, 0.0, 0.0, 1.0, 5.0, 5.0], [0.0, 0.0], -30f64.to_radians())), -30.0);
    }

    #[test]
    fn a_corner_keeps_its_proportion() {
        let b = [10.0, 10.0, 100.0, 50.0];
        assert_eq!(box_dragged_kept(b, 4, [210.0, 70.0], 8.0), [10.0, 10.0, 200.0, 100.0]);
        assert_eq!(box_dragged_kept(b, 0, [-90.0, 50.0], 8.0), [-90.0, -40.0, 200.0, 100.0]);
        // (a side is a side)
        assert_eq!(box_dragged_kept(b, 3, [210.0, 70.0], 8.0), [10.0, 10.0, 200.0, 50.0]);
    }

    #[test]
    fn turning_and_back() {
        let m = [1.0, 0.0, 0.0, 1.0, 50.0, 20.0];
        let t = turned(m, [60.0, 30.0], std::f64::consts::FRAC_PI_2);
        // (a point on the centre stays)
        let at = to_doc(t, [10.0, 10.0]);
        assert!((at[0] - 60.0).abs() < 1e-9 && (at[1] - 30.0).abs() < 1e-9);
        let back = to_text(t).unwrap()([60.0, 30.0]);
        assert!((back[0] - 10.0).abs() < 1e-9 && (back[1] - 10.0).abs() < 1e-9);
    }

    #[test]
    fn soft_breaks_become_real_ones() {
        // (a space the wrap took, a word cut with a hyphen, a line break already there)
        let t = "HOLA ENSERIO AMIGO\nFIN";
        assert_eq!(soft_breaks(t, &[(0, 5), (5, 9), (9, 18), (19, 22)], true), [(9, 9, true), (4, 5, false)]);
        assert_eq!(soft_breaks(t, &[(0, 5), (5, 9), (9, 18), (19, 22)], false), [(9, 9, false), (4, 5, false)]);
        assert_eq!(soft_breaks("UNO", &[(0, 3)], true), []);
    }

    #[test]
    fn points_as_their_op_says_them() {
        let k = [Knot::corner([1.004, 2.0]), Knot { anchor: [5.0, 5.0], in_ctrl: [4.0, 5.0], out_ctrl: [6.0, 5.0], smooth: true }];
        assert_eq!(knots_json(&k), json!([[1.0, 2.0], {"anchor": [5.0, 5.0], "in": [4.0, 5.0], "out": [6.0, 5.0], "smooth": true}]));
    }
}
