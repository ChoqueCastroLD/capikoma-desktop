//! From the text mask's pieces to what gets read: the page's balloons (the pieces that share a balloon's white, or
//! lie together on the art), each cut into its lines or columns, in reading order. No model here: pixels only.

use photocraft_ai_textmask::regions::Detection;

/// `[x0, y0, x1, y1]`, in page pixels, the end not included.
pub type Rect = [u32; 4];

/// A line (or a column) of a balloon.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub rect: Rect,
    /// A column, read top to bottom.
    pub vertical: bool,
    /// Nothing but dots, this many: written as they are, never sent to the model (a crop of three dots is no letter
    /// it knows).
    pub dots: u32,
    /// A line drawn at a slant (a sound on the art), in radians, positive down to the right: read along it, its
    /// rect the box it lies in.
    pub tilt: f32,
}

/// A balloon's text, or a text on the art.
#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    pub rect: Rect,
    /// In a balloon or a box (white around it); else on the art: a sound, a sign.
    pub in_balloon: bool,
    /// Its letters are much bigger than the page's: a shout or a sound.
    pub big: bool,
    /// Its lines may be cut wrong by pixels alone: letters with a halo or light on dark, on the art, or lines twice
    /// as thick as the page's. The reader cuts them again with its line model when it has one.
    pub doubt: bool,
    /// In the order they are read.
    pub lines: Vec<Line>,
    /// Found as a small balloon holding a mark or two the text model left out: kept only when it reads as marks
    /// («?», «!», «?!»).
    pub marks: bool,
    /// Its letters are ringed by a light halo on the art: lettered with an outline too.
    pub halo: bool,
    /// The balloon it is in, its white's box on the page: the room a translation may take.
    pub balloon: Option<Rect>,
}

/// How a page is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reading {
    /// Balloons right to left (manga, and its translations); else left to right.
    pub rtl: bool,
    /// The raw's letters may run in columns (Japanese); else lines only.
    pub columns: bool,
}

fn union(a: Rect, b: Rect) -> Rect {
    [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]
}

/// The page's white regions at a reduced size, the texts painted white first.
struct Regions {
    /// How many of the page's pixels one of its own is, and its size.
    k: usize,
    sw: usize,
    sh: usize,
    /// White, before the edges were taken off.
    white: Vec<bool>,
    /// Each pixel's region, 0 for none.
    lab: Vec<u32>,
    /// Each region's area and box (its own pixels); [0] is no region.
    stats: Vec<(usize, Rect)>,
}

impl Regions {
    /// A region the size of a balloon: not the page's margin and gutters, not a panel's whole white ground.
    fn balloon(&self, l: u32) -> bool {
        let (area, bb) = self.stats[l as usize];
        let (bw, bh) = ((bb[2] - bb[0]) as usize, (bb[3] - bb[1]) as usize);
        l != 0 && area * 100 < self.sw * self.sh * 12 && bw * 10 < self.sw * 6 && bh * 10 < self.sh * 6
    }
}

fn regions(rgb: &[u8], w: usize, h: usize, rects: &[Rect]) -> Regions {
    let k = (w.max(h) / 900).max(1);
    let (sw, sh) = (w.div_ceil(k), h.div_ceil(k));
    let mut white = vec![false; sw * sh];
    for y in 0..sh {
        for x in 0..sw {
            let p = ((y * k).min(h - 1) * w + (x * k).min(w - 1)) * 3;
            let l = (rgb[p] as u32 * 299 + rgb[p + 1] as u32 * 587 + rgb[p + 2] as u32 * 114) / 1000;
            white[y * sw + x] = l > 180;
        }
    }
    let small = |r: &Rect| [r[0] as usize / k, r[1] as usize / k, (r[2] as usize).div_ceil(k).min(sw), (r[3] as usize).div_ceil(k).min(sh)];
    for r in rects {
        let [x0, y0, x1, y1] = small(r);
        for y in y0..y1 {
            white[y * sw + x0..y * sw + x1].fill(true);
        }
    }
    // (a pixel's gap in an outline doesn't join two balloons)
    let mut open = white.clone();
    for y in 0..sh {
        for x in 0..sw {
            if white[y * sw + x] {
                let all = (y > 0 && white[(y - 1) * sw + x]) && (y + 1 < sh && white[(y + 1) * sw + x]) && (x > 0 && white[y * sw + x - 1]) && (x + 1 < sw && white[y * sw + x + 1]);
                open[y * sw + x] = all;
            }
        }
    }
    let mut lab = vec![0u32; sw * sh];
    let mut stats: Vec<(usize, Rect)> = vec![(0, [0; 4])];
    let mut stack = Vec::new();
    for s in 0..sw * sh {
        if !open[s] || lab[s] != 0 {
            continue;
        }
        let id = stats.len() as u32;
        let (mut area, mut bb) = (0usize, [u32::MAX, u32::MAX, 0, 0]);
        lab[s] = id;
        stack.push(s);
        while let Some(p) = stack.pop() {
            let (x, y) = (p % sw, p / sw);
            area += 1;
            bb = union(bb, [x as u32, y as u32, x as u32 + 1, y as u32 + 1]);
            let mut go = |q: usize| {
                if open[q] && lab[q] == 0 {
                    lab[q] = id;
                    stack.push(q);
                }
            };
            if x > 0 {
                go(p - 1);
            }
            if x + 1 < sw {
                go(p + 1);
            }
            if y > 0 {
                go(p - sw);
            }
            if y + 1 < sh {
                go(p + sw);
            }
        }
        stats.push((area, bb));
    }
    Regions { k, sw, sh, white, lab, stats }
}

/// A balloon is one white region, the page's margin and gutters another (too big to be one). -> for each rect, its
/// region (0: on the art).
fn balloon_of(reg: &Regions, rects: &[Rect]) -> Vec<u32> {
    let (k, sw, sh) = (reg.k, reg.sw, reg.sh);
    let small = |r: &Rect| [r[0] as usize / k, r[1] as usize / k, (r[2] as usize).div_ceil(k).min(sw), (r[3] as usize).div_ceil(k).min(sh)];
    rects
        .iter()
        .map(|r| {
            let [x0, y0, x1, y1] = small(r);
            let l = reg.lab[((y0 + y1) / 2).min(sh - 1) * sw + ((x0 + x1) / 2).min(sw - 1)];
            if reg.balloon(l) { l } else { 0 }
        })
        .collect()
}

/// The balloons that say nothing but dots («...», a silence): the text model often leaves a lone row of dots out, and a
/// balloon of dots is said like any other. A white region the size of a balloon with no text in it, whose only ink is a
/// few dark specks alike in size, in a row (or a column) and evenly apart. -> a block of one line of dots each.
fn silent_dots(r: &Regions, taken: &[Rect]) -> Vec<Block> {
    let (k, sw) = (r.k, r.sw);
    let mut out = Vec::new();
    for l in 1..r.stats.len() as u32 {
        if !r.balloon(l) {
            continue;
        }
        let (area, bb) = r.stats[l as usize];
        let (x0, y0, x1, y1) = (bb[0] as usize, bb[1] as usize, bb[2] as usize, bb[3] as usize);
        let (bw, bh) = (x1 - x0, y1 - y0);
        // (a balloon, not a sliver of paper between two strokes; two small round ones touching fill a third of their box)
        if bw < 12 || bh < 8 || area * 3 < bw * bh {
            continue;
        }
        let full = area * 2 >= bw * bh;
        let page = |v: usize| (v * k) as u32;
        let rect = [page(x0), page(y0), page(x1), page(y1)];
        if taken.iter().any(|t| t[0] < rect[2] && rect[0] < t[2] && t[1] < rect[3] && rect[1] < t[3]) {
            continue;
        }
        // its holes: what isn't the region inside its box and can't be reached from the box's edge
        let at = |x: usize, y: usize| (y0 + y) * sw + x0 + x;
        let mut seen = vec![false; bw * bh];
        let mut stack = Vec::new();
        for y in 0..bh {
            for x in 0..bw {
                if (x == 0 || y == 0 || x + 1 == bw || y + 1 == bh) && r.lab[at(x, y)] != l && !seen[y * bw + x] {
                    seen[y * bw + x] = true;
                    stack.push((x, y));
                }
            }
        }
        while let Some((x, y)) = stack.pop() {
            for (dx, dy) in [(-1i32, 0i32), (1, 0), (0, -1), (0, 1)] {
                let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                if nx < 0 || ny < 0 || nx >= bw as i32 || ny >= bh as i32 {
                    continue;
                }
                let (nx, ny) = (nx as usize, ny as usize);
                if !seen[ny * bw + nx] && r.lab[at(nx, ny)] != l {
                    seen[ny * bw + nx] = true;
                    stack.push((nx, ny));
                }
            }
        }
        // (x0, y0, x1, y1, dark pixels) of each hole
        let mut holes: Vec<[usize; 5]> = Vec::new();
        'holes: for s in 0..bw * bh {
            let (sx, sy) = (s % bw, s / bw);
            if seen[s] || r.lab[at(sx, sy)] == l {
                continue;
            }
            seen[s] = true;
            stack.push((sx, sy));
            let mut b = [sx, sy, sx, sy, 0];
            while let Some((x, y)) = stack.pop() {
                b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y), b[4] + usize::from(!r.white[at(x, y)])];
                for (dx, dy) in [(-1i32, 0i32), (1, 0), (0, -1), (0, 1), (-1, -1), (1, 1), (-1, 1), (1, -1)] {
                    let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                    if nx < 0 || ny < 0 || nx >= bw as i32 || ny >= bh as i32 {
                        continue;
                    }
                    let (nx, ny) = (nx as usize, ny as usize);
                    if !seen[ny * bw + nx] && r.lab[at(nx, ny)] != l {
                        seen[ny * bw + nx] = true;
                        stack.push((nx, ny));
                    }
                }
            }
            // (a hole with no ink in it is paper the edge took off: no mark)
            if b[4] > 0 {
                holes.push(b);
                if holes.len() > 6 {
                    break 'holes;
                }
            }
        }
        // (a mark or two in a small balloon, or in two small ones touching, the text model left out: a «?», a «!»,
        // each a stroke and a dot one over the other, tall in its balloon; the reader keeps them only when they read
        // as marks)
        let small = bw * 14 <= r.sw && bh * 7 <= r.sw;
        if small && (1..=4).contains(&holes.len()) {
            // the holes one over the other are one mark
            let mut marks: Vec<[usize; 4]> = Vec::new();
            for b in &holes {
                match marks.iter_mut().find(|m| m[0] <= b[2] && b[0] <= m[2]) {
                    Some(m) => *m = [m[0].min(b[0]), m[1].min(b[1]), m[2].max(b[2] + 1), m[3].max(b[3] + 1)],
                    None => marks.push([b[0], b[1], b[2] + 1, b[3] + 1]),
                }
            }
            let one = marks.len() == 1;
            for u in &marks {
                let (uw, uh) = (u[2] - u[0], u[3] - u[1]);
                let (cx, cy) = ((u[0] + u[2]) as f32 / 2.0 / bw as f32, (u[1] + u[3]) as f32 / 2.0 / bh as f32);
                let placed = !one || ((0.3..=0.7).contains(&cx) && (0.25..=0.75).contains(&cy));
                if uh * 10 >= bh * 3 && uh * 10 <= bh * 8 && uw <= uh && placed {
                    let line = [page(x0 + u[0]), page(y0 + u[1]), page(x0 + u[2]), page(y0 + u[3])];
                    out.push(Block { rect: line, in_balloon: true, big: false, doubt: false, marks: true, halo: false, balloon: None, lines: vec![Line { rect: line, vertical: false, dots: 0, tilt: 0.0 }] });
                }
            }
            continue;
        }
        if !full {
            continue;
        }
        // (three or more: two specks alone are a face's eyes as often as a pause)
        if !(3..=6).contains(&holes.len()) {
            continue;
        }
        let size = |b: &[usize; 5]| (b[2] - b[0] + 1).max(b[3] - b[1] + 1);
        let (small, big) = (holes.iter().map(size).min().unwrap_or(0), holes.iter().map(size).max().unwrap_or(0));
        // alike, about round, small in their balloon
        if big > small * 2 + 1 || big * 5 > bw.min(bh) * 2 || holes.iter().any(|b| (b[2] - b[0] + 1).abs_diff(b[3] - b[1] + 1) > size(b) / 2 + 1) {
            continue;
        }
        // solid marks (a hatching's tick is a thin stroke across its box), in the balloon's middle and not at its rim
        if holes.iter().any(|b| b[4] * 100 < (b[2] - b[0] + 1) * (b[3] - b[1] + 1) * 20) {
            continue;
        }
        let mid = |b: &[usize; 5]| ((b[0] + b[2]) as f32 / 2.0, (b[1] + b[3]) as f32 / 2.0);
        let (cx, cy) = (holes.iter().map(|b| mid(b).0).sum::<f32>() / holes.len() as f32, holes.iter().map(|b| mid(b).1).sum::<f32>() / holes.len() as f32);
        if !(0.25..=0.75).contains(&(cx / bw as f32)) || !(0.2..=0.8).contains(&(cy / bh as f32)) {
            continue;
        }
        let (xs, ys): (Vec<f32>, Vec<f32>) = holes.iter().map(mid).unzip();
        let spread = |v: &[f32]| v.iter().cloned().fold(f32::MIN, f32::max) - v.iter().cloned().fold(f32::MAX, f32::min);
        let (row, column) = (spread(&ys) <= big as f32 * 0.8, spread(&xs) <= big as f32 * 0.8);
        if row == column {
            continue;
        }
        // evenly apart along their line
        let mut along = if row { xs.clone() } else { ys.clone() };
        along.sort_by(f32::total_cmp);
        let gaps: Vec<f32> = along.windows(2).map(|p| p[1] - p[0]).collect();
        let (g0, g1) = (gaps.iter().cloned().fold(f32::MAX, f32::min), gaps.iter().cloned().fold(f32::MIN, f32::max));
        if g1 > g0 * 2.2 + 1.0 || g1 > big as f32 * 6.0 {
            continue;
        }
        let u = holes.iter().fold([usize::MAX, usize::MAX, 0, 0], |u, b| [u[0].min(b[0]), u[1].min(b[1]), u[2].max(b[2] + 1), u[3].max(b[3] + 1)]);
        let line = [page(x0 + u[0]), page(y0 + u[1]), page(x0 + u[2]), page(y0 + u[3])];
        out.push(Block { rect: line, in_balloon: true, big: false, doubt: false, marks: false, halo: false, balloon: None, lines: vec![Line { rect: line, vertical: column, dots: holes.len() as u32, tilt: 0.0 }] });
    }
    out
}

/// The stretches of `profile` with something in them.
fn runs(profile: &[u32]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut from = None;
    for (i, &v) in profile.iter().enumerate() {
        match (v > 0, from) {
            (true, None) => from = Some(i),
            (false, Some(f)) => {
                out.push((f, i));
                from = None;
            }
            _ => {}
        }
    }
    if let Some(f) = from {
        out.push((f, profile.len()));
    }
    out
}

/// A block's pixels, as wide and high as its rect.
struct Bits {
    w: usize,
    h: usize,
    on: Vec<bool>,
}

impl Bits {
    fn rows(&self, x0: usize, x1: usize) -> Vec<u32> {
        (0..self.h).map(|y| self.on[y * self.w + x0..y * self.w + x1].iter().filter(|b| **b).count() as u32).collect()
    }
    fn cols(&self, y0: usize, y1: usize) -> Vec<u32> {
        (0..self.w).map(|x| (y0..y1).filter(|y| self.on[y * self.w + x]).count() as u32).collect()
    }
    /// The connected pieces in a window: each one's (width, height, area).
    fn pieces(&self, x0: usize, y0: usize, x1: usize, y1: usize) -> Vec<(usize, usize, usize)> {
        let (w, h) = (x1 - x0, y1 - y0);
        let mut seen = vec![false; w * h];
        let mut out = Vec::new();
        let mut stack = Vec::new();
        let on = |x: usize, y: usize| self.on[(y0 + y) * self.w + x0 + x];
        for s in 0..w * h {
            if seen[s] || !on(s % w, s / w) {
                continue;
            }
            seen[s] = true;
            stack.push(s);
            let (mut a, mut bx, mut by) = (0usize, (usize::MAX, 0usize), (usize::MAX, 0usize));
            while let Some(p) = stack.pop() {
                let (x, y) = (p % w, p / w);
                a += 1;
                bx = (bx.0.min(x), bx.1.max(x));
                by = (by.0.min(y), by.1.max(y));
                for (dx, dy) in [(-1i32, 0i32), (1, 0), (0, -1), (0, 1), (-1, -1), (1, 1), (-1, 1), (1, -1)] {
                    let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                    if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                        continue;
                    }
                    let q = ny as usize * w + nx as usize;
                    if !seen[q] && on(nx as usize, ny as usize) {
                        seen[q] = true;
                        stack.push(q);
                    }
                }
            }
            out.push((bx.1 - bx.0 + 1, by.1 - by.0 + 1, a));
        }
        out
    }
}

impl Bits {
    /// A window of it, as its own.
    fn window(&self, x0: usize, y0: usize, x1: usize, y1: usize) -> Bits {
        let (w, h) = (x1 - x0, y1 - y0);
        let mut on = Vec::with_capacity(w * h);
        for y in y0..y1 {
            on.extend_from_slice(&self.on[y * self.w + x0..y * self.w + x1]);
        }
        Bits { w, h, on }
    }
}

/// The texts a block really holds, as windows of it: a balloon of two lobes comes from the mask as one text when
/// its lobes' letters are close. Two texts side by side leave a channel with no ink from top to bottom between them;
/// a paragraph does too where its spaces happen to line up, so the channel parts two texts only when each side has
/// two lines or more that aren't level with the other's (or it is as wide as a letter is high). Columns the other
/// way: only a channel wider than a letter (columns of one text stand closer than that).
fn lobes(bits: &Bits, letter: usize, columns: bool) -> Vec<(usize, usize, usize, usize)> {
    let whole = vec![(0, 0, bits.w, bits.h)];
    if letter == 0 {
        return whole;
    }
    // (the channel is looked for in the block's middle: at its top and bottom the balloon's own outline, the notch
    // between two lobes or a tail, crosses it)
    let (m0, m1) = if bits.h >= letter * 3 { (bits.h * 15 / 100, bits.h - bits.h * 15 / 100) } else { (0, bits.h) };
    let stretches = runs(&bits.cols(m0, m1));
    if stretches.len() < 2 {
        return whole;
    }
    let rows_in = |x0: usize, x1: usize| runs(&bits.rows(x0, x1));
    // (the two sides' lines are one text's when each line of the side with fewer is level with a line of the other:
    // a paragraph cut by its spaces; a text beside another has its lines where it likes)
    let level = |a: &[(usize, usize)], b: &[(usize, usize)]| {
        let (few, many) = if a.len() <= b.len() { (a, b) } else { (b, a) };
        few.iter().all(|p| many.iter().any(|q| (p.1.min(q.1)).saturating_sub(p.0.max(q.0)) * 10 >= (p.1 - p.0).min(q.1 - q.0) * 7))
    };
    // the widest channel that parts two texts
    let mut best: Option<(usize, usize)> = None;
    for k in 0..stretches.len() - 1 {
        let (a, b) = (stretches[k].1, stretches[k + 1].0);
        let wide = b - a;
        let parts = if columns {
            wide * 10 >= letter * 11
        } else {
            let (left, right) = (rows_in(0, a), rows_in(b, bits.w));
            // (as wide as a letter is high: no space of a line is; narrower, only between texts of several lines)
            wide * 10 >= letter * 9 || (wide * 4 >= letter && (left.len() >= 2 || right.len() >= 2) && !left.is_empty() && !right.is_empty() && !level(&left, &right))
        };
        if parts && best.is_none_or(|(x, y)| wide > y - x) {
            best = Some((a, b));
        }
    }
    let Some((a, b)) = best else { return whole };
    let trim = |x0: usize, x1: usize| -> Option<(usize, usize, usize, usize)> {
        let r = rows_in(x0, x1);
        Some((x0, r.first()?.0, x1, r.last()?.1))
    };
    let mut out = Vec::new();
    for side in [trim(0, a), trim(b, bits.w)].into_iter().flatten() {
        let sub = bits.window(side.0, side.1, side.2, side.3);
        out.extend(lobes(&sub, letter, columns).into_iter().map(|(x0, y0, x1, y1)| (side.0 + x0, side.1 + y0, side.0 + x1, side.1 + y1)));
    }
    if out.is_empty() { whole } else { out }
}

/// The texts a block holds, found from its letters: each connected piece of ink a letter (or a mark), letters of
/// about one height side by side and close a line, lines one under the other and overlapping across a text. What
/// [`lobes`] can't part: two texts of a double balloon set in a stair, each beside the other's lines, and a big drawn
/// sound beside a balloon's lines that the mask took as one text with them. Several texts: each one's ink alone
/// (another's letters out of it) and its window; one: nothing. Lines across the page only (a Latin script's).
/// The letters' height in `bits` by its own pieces (the middle one of those over a few pixels): for ink whose lines
/// the page's measure got wrong, halos run together.
fn letter_in(bits: &Bits) -> usize {
    let (w, h) = (bits.w, bits.h);
    let mut seen = vec![false; w * h];
    let mut heights = Vec::new();
    let mut stack = Vec::new();
    for s in 0..w * h {
        if !bits.on[s] || seen[s] {
            continue;
        }
        seen[s] = true;
        stack.push(s);
        let (mut y0, mut y1, mut n) = (usize::MAX, 0usize, 0usize);
        while let Some(p) = stack.pop() {
            let (x, y) = (p % w, p / w);
            n += 1;
            y0 = y0.min(y);
            y1 = y1.max(y + 1);
            for (dx, dy) in [(-1i32, 0i32), (1, 0), (0, -1), (0, 1)] {
                let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                    continue;
                }
                let q = ny as usize * w + nx as usize;
                if bits.on[q] && !seen[q] {
                    seen[q] = true;
                    stack.push(q);
                }
            }
        }
        if n >= 20 && y1 - y0 >= 6 {
            heights.push(y1 - y0);
        }
    }
    median(&mut heights)
}

/// A text [`texts_of`] found: its ink alone, its window in the block, its slant, its lines.
type Part = (Bits, (usize, usize, usize, usize), f32, usize);

fn texts_of(bits: &Bits, letter: usize) -> Vec<Part> {
    if letter < 4 || bits.h < letter * 2 {
        return vec![];
    }
    // ---- the pieces: their box and pixels
    let (w, h) = (bits.w, bits.h);
    let mut label = vec![u32::MAX; w * h];
    let mut boxes: Vec<[usize; 4]> = Vec::new();
    let mut stack = Vec::new();
    for s in 0..w * h {
        if !bits.on[s] || label[s] != u32::MAX {
            continue;
        }
        let id = boxes.len() as u32;
        label[s] = id;
        stack.push(s);
        let mut b = [usize::MAX, usize::MAX, 0, 0];
        let mut area = 0usize;
        while let Some(p) = stack.pop() {
            let (x, y) = (p % w, p / w);
            area += 1;
            b = [b[0].min(x), b[1].min(y), b[2].max(x + 1), b[3].max(y + 1)];
            for (dx, dy) in [(-1i32, 0i32), (1, 0), (0, -1), (0, 1), (-1, -1), (1, 1), (-1, 1), (1, -1)] {
                let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                    continue;
                }
                let q = ny as usize * w + nx as usize;
                if bits.on[q] && label[q] == u32::MAX {
                    label[q] = id;
                    stack.push(q);
                }
            }
        }
        // (a screentone's dot, a speck of a few pixels: no letter nor a mark; left out, its id unused)
        boxes.push(if area * 120 < letter * letter { [0, 0, 0, 0] } else { b });
    }
    let specks = boxes.iter().filter(|b| b[2] == 0).count();
    if boxes.len() - specks < 2 || boxes.len() - specks > 4000 {
        return vec![];
    }
    let bh = |b: &[usize; 4]| b[3] - b[1];
    // (a letter is at least half a letter high; dots, commas and accents are marks, they go with what they lie by)
    let is_letter = |b: &[usize; 4]| b[2] > 0 && bh(b) * 2 >= letter;
    let mut parent: Vec<usize> = (0..boxes.len()).collect();
    fn find(p: &mut [usize], mut i: usize) -> usize {
        while p[i] != i {
            p[i] = p[p[i]];
            i = p[i];
        }
        i
    }
    // ---- letters into lines: level, of about one height, a word's space apart at most (a letter's height)
    let letters: Vec<usize> = (0..boxes.len()).filter(|&i| is_letter(&boxes[i])).collect();
    for (ai, &a) in letters.iter().enumerate() {
        for &b in &letters[ai + 1..] {
            let (p, q) = (&boxes[a], &boxes[b]);
            let (ha, hb) = (bh(p), bh(q));
            if ha.max(hb) * 10 > ha.min(hb) * 18 {
                continue;
            }
            let over = p[3].min(q[3]).saturating_sub(p[1].max(q[1]));
            let gap = p[0].max(q[0]).saturating_sub(p[2].min(q[2]));
            if over * 2 >= ha.min(hb) && gap <= letter {
                let (ra, rb) = (find(&mut parent, a), find(&mut parent, b));
                parent[ra] = rb;
            }
        }
    }
    // the lines' boxes
    let mut line_of = std::collections::HashMap::new();
    let mut lines: Vec<[usize; 4]> = Vec::new();
    for &a in &letters {
        let r = find(&mut parent, a);
        let k = *line_of.entry(r).or_insert_with(|| {
            lines.push([usize::MAX, usize::MAX, 0, 0]);
            lines.len() - 1
        });
        let (l, b) = (&mut lines[k], &boxes[a]);
        *l = [l[0].min(b[0]), l[1].min(b[1]), l[2].max(b[2]), l[3].max(b[3])];
    }
    if lines.len() < 2 {
        return vec![];
    }
    // ---- lines into texts: one under the other, close (a line's gap), overlapping across, of about one height
    let mut tp: Vec<usize> = (0..lines.len()).collect();
    let lh = |l: &[usize; 4]| l[3] - l[1];
    for a in 0..lines.len() {
        for b in a + 1..lines.len() {
            let (p, q) = (&lines[a], &lines[b]);
            if lh(p).max(lh(q)) * 10 > lh(p).min(lh(q)) * 18 {
                continue;
            }
            let across = p[2].min(q[2]).saturating_sub(p[0].max(q[0]));
            let apart = p[1].max(q[1]).saturating_sub(p[3].min(q[3]));
            let level = p[3].min(q[3]).saturating_sub(p[1].max(q[1]));
            // (a line's gap is measured against its own letters: a balloon of big letters has wider gaps)
            let gap_ok = apart * 10 <= lh(p).min(lh(q)).max(letter) * 12;
            if across * 10 >= (p[2] - p[0]).min(q[2] - q[0]) * 2 && gap_ok && level * 2 < lh(p).min(lh(q)) {
                let (ra, rb) = (find(&mut tp, a), find(&mut tp, b));
                tp[ra] = rb;
            }
        }
    }
    let mut text_of = std::collections::HashMap::new();
    let mut texts: Vec<Vec<usize>> = Vec::new();
    for k in 0..lines.len() {
        let r = find(&mut tp, k);
        let t = *text_of.entry(r).or_insert_with(|| {
            texts.push(vec![]);
            texts.len() - 1
        });
        texts[t].push(k);
    }
    if texts.len() < 2 {
        return vec![];
    }
    // (a text of one letter is a stroke of the balloon, its tail or a scratch, as often as a «I»: it goes with the
    // nearest text of several)
    let mut counts = vec![0usize; texts.len()];
    for &a in &letters {
        let k = line_of[&find(&mut parent, a)];
        counts[text_of[&find(&mut tp, k)]] += 1;
    }
    let real: Vec<usize> = (0..texts.len()).filter(|&t| counts[t] >= 2).collect();
    if real.len() < 2 {
        return vec![];
    }
    let tbox = |t: usize| texts[t].iter().fold([usize::MAX, usize::MAX, 0, 0], |u, &k| {
        let l = &lines[k];
        [u[0].min(l[0]), u[1].min(l[1]), u[2].max(l[2]), u[3].max(l[3])]
    });
    let boxes_t: Vec<[usize; 4]> = (0..texts.len()).map(tbox).collect();
    let gap_to = |a: &[usize; 4], b: &[usize; 4]| {
        let dx = a[0].max(b[0]).saturating_sub(a[2].min(b[2]));
        let dy = a[1].max(b[1]).saturating_sub(a[3].min(b[3]));
        dx * dx + dy * dy
    };
    // (texts side by side or in a stair keep to their own room: windows over one another are one text cut wrong,
    // a halo's or a hatching's, and go together)
    let area = |r: &[usize; 4]| (r[2] - r[0]) * (r[3] - r[1]);
    let mut joined: Vec<usize> = (0..texts.len()).collect();
    let mut boxes_t = boxes_t;
    loop {
        let mut merged = false;
        for (i, &a) in real.iter().enumerate() {
            for &b in &real[i + 1..] {
                let (ra, rb) = (find(&mut joined, a), find(&mut joined, b));
                if ra == rb {
                    continue;
                }
                let (p, q) = (boxes_t[ra], boxes_t[rb]);
                let ov = p[2].min(q[2]).saturating_sub(p[0].max(q[0])) * p[3].min(q[3]).saturating_sub(p[1].max(q[1]));
                let size = |t: usize| texts[t].iter().map(|&k| lh(&lines[k])).max().unwrap_or(0);
                let alike = size(a).max(size(b)) * 10 <= size(a).min(size(b)) * 18;
                if ov * 10 > area(&p).min(area(&q)) {
                    if !alike {
                        // (a drawn sound of one line over a balloon's corner is its own; a shout of several lines
                        // cut in two over a balloon is the pixels' cut's to read, nothing parted)
                        let big = if size(a) > size(b) { a } else { b };
                        if texts[big].len() == 1 {
                            continue;
                        }
                        return vec![];
                    }
                    joined[rb] = ra;
                    boxes_t[ra] = [p[0].min(q[0]), p[1].min(q[1]), p[2].max(q[2]), p[3].max(q[3])];
                    merged = true;
                }
            }
        }
        if !merged {
            break;
        }
    }
    let real: Vec<usize> = {
        let mut r: Vec<usize> = real.iter().map(|&t| find(&mut joined, t)).collect();
        r.sort_unstable();
        r.dedup();
        r
    };
    if real.len() < 2 {
        return vec![];
    }
    let root: Vec<usize> = (0..texts.len()).map(|t| find(&mut joined, t)).collect();
    let home: Vec<usize> = (0..texts.len()).map(|t| if real.contains(&root[t]) { root[t] } else { *real.iter().min_by_key(|&&r| gap_to(&boxes_t[t], &boxes_t[r])).unwrap() }).collect();
    // each piece to its text: a letter by its line, a mark to the line it lies nearest
    let line_text: Vec<usize> = (0..lines.len()).map(|k| home[text_of[&find(&mut tp, k)]]).collect();
    // (a mark goes with a line of the page's letters before a big one: the «...» under a balloon's last line isn't
    // the drawn sound's beside it)
    let usual: Vec<usize> = (0..lines.len()).filter(|&k| lh(&lines[k]) * 10 <= letter * 18).collect();
    let dist = |b: &[usize; 4], k: usize| -> usize {
        let (cx, cy) = ((b[0] + b[2]) / 2, (b[1] + b[3]) / 2);
        let l = &lines[k];
        let dx = l[0].saturating_sub(cx).max(cx.saturating_sub(l[2]));
        let dy = l[1].saturating_sub(cy).max(cy.saturating_sub(l[3]));
        dx * dx + dy * dy
    };
    // (within two letters of a line of the page's letters: that line's; farther, the nearest of any, a scratch of the
    // art beside a drawn sound is the sound's)
    let near = |b: &[usize; 4]| -> usize {
        let best = |pool: &mut dyn Iterator<Item = usize>| pool.min_by_key(|&k| dist(b, k));
        match best(&mut usual.iter().copied()) {
            Some(k) if dist(b, k) <= 4 * letter * letter => k,
            _ => best(&mut (0..lines.len())).unwrap_or(0),
        }
    };
    let piece_text: Vec<usize> = (0..boxes.len())
        .map(|i| if boxes[i][2] == 0 { usize::MAX } else if is_letter(&boxes[i]) { line_text[line_of[&find(&mut parent, i)]] } else { line_text[near(&boxes[i])] })
        .collect();
    let mut out = Vec::new();
    for &t in &real {
        let mut bb = [usize::MAX, usize::MAX, 0, 0];
        for (i, b) in boxes.iter().enumerate() {
            if piece_text[i] == t {
                bb = [bb[0].min(b[0]), bb[1].min(b[1]), bb[2].max(b[2]), bb[3].max(b[3])];
            }
        }
        let (bw, bhh) = (bb[2] - bb[0], bb[3] - bb[1]);
        let mut on = vec![false; bw * bhh];
        for y in 0..bhh {
            for x in 0..bw {
                let l = label[(bb[1] + y) * w + bb[0] + x];
                on[y * bw + x] = l != u32::MAX && piece_text[l as usize] == t;
            }
        }
        // (one line of three letters or more whose letters climb or fall: its slant, read along it)
        let mut tilt = 0.0f32;
        if texts[t].len() == 1 && lh(&lines[texts[t][0]]) * 10 > letter * 18 {
            let mine: Vec<(f32, f32)> = (0..boxes.len())
                .filter(|&i| piece_text[i] == t && is_letter(&boxes[i]))
                .map(|i| ((boxes[i][0] + boxes[i][2]) as f32 / 2.0, (boxes[i][1] + boxes[i][3]) as f32 / 2.0))
                .collect();
            if mine.len() >= 3 {
                let n = mine.len() as f32;
                let (mx, my) = (mine.iter().map(|p| p.0).sum::<f32>() / n, mine.iter().map(|p| p.1).sum::<f32>() / n);
                let (sxy, sxx) = mine.iter().fold((0.0, 0.0), |(a, b), p| (a + (p.0 - mx) * (p.1 - my), b + (p.0 - mx) * (p.0 - mx)));
                if sxx > 0.0 {
                    let a = (sxy / sxx).atan();
                    if a.abs() > 0.25 && a.abs() < 0.8 {
                        tilt = a;
                    }
                }
            }
        }
        let n_lines = (0..lines.len()).filter(|&k| line_text[k] == t).count();
        out.push((Bits { w: bw, h: bhh, on }, (bb[0], bb[1], bb[2], bb[3]), tilt, n_lines));
    }
    out
}

fn median(v: &mut [usize]) -> usize {
    if v.is_empty() {
        return 0;
    }
    v.sort_unstable();
    v[v.len() / 2]
}

/// A cut of a block one way: its stretches across (lines' tops and bottoms, or columns' lefts and rights), each
/// trimmed along.
fn cut(bits: &Bits, vertical: bool, thick: usize) -> Vec<(usize, usize, usize, usize)> {
    let across = if vertical { bits.cols(0, bits.h) } else { bits.rows(0, bits.w) };
    let mut r = runs(&across);
    // two lines whose ink meets by a pixel (close columns, a descender on the next line's accent) come as one stretch,
    // twice as thick as the page's lines: cut where it is thinnest, near where a line would end
    if thick > 0 {
        let mut k = 0;
        while k < r.len() {
            let (a, b) = r[k];
            let n = ((b - a) as f32 / thick as f32).round() as usize;
            if n < 2 || (b - a) * 10 < thick * 16 {
                k += 1;
                continue;
            }
            let mean = across[a..b].iter().sum::<u32>() / (b - a) as u32;
            let (want, reach) = (a + (b - a) / n, (thick * 35 / 100).max(1));
            let at = (want.saturating_sub(reach).max(a + 1)..(want + reach).min(b - 1)).min_by_key(|&i| across[i]);
            match at {
                Some(i) if across[i] * 10 <= mean * 3 => {
                    r[k] = (a, i);
                    r.insert(k + 1, (i, b));
                    k += 1;
                }
                _ => k += 1,
            }
        }
    }
    r.into_iter()
        .filter_map(|(a, b)| {
            let along = if vertical { bits.rows(a, b) } else { bits.cols(a, b) };
            let r = runs(&along);
            Some((a, b, r.first()?.0, r.last()?.1))
        })
        .collect()
}

/// How long its stretches are for how thick, on average: the way a text runs, its stretches are long.
fn stretch(c: &[(usize, usize, usize, usize)]) -> f32 {
    if c.is_empty() {
        return 0.0;
    }
    c.iter().map(|&(a, b, s, e)| (e - s) as f32 / (b - a).max(1) as f32).sum::<f32>() / c.len() as f32
}

/// Nothing but dots: a few pieces, each about as wide as high, solid, alike, and small beside the page's letters.
fn dots_in(bits: &Bits, x0: usize, y0: usize, x1: usize, y1: usize, letter: usize) -> u32 {
    let p = bits.pieces(x0, y0, x1, y1);
    if p.is_empty() || p.len() > 12 {
        return 0;
    }
    let small = p.iter().all(|&(w, h, a)| {
        let (lo, hi) = (w.min(h), w.max(h));
        hi * 10 <= lo * 22 && a * 100 >= w * h * 55 && (letter == 0 || hi * 100 <= letter * 45)
    });
    let (min, max) = (p.iter().map(|x| x.2).min().unwrap_or(0), p.iter().map(|x| x.2).max().unwrap_or(0));
    if small && max <= min * 3 + 4 && (letter > 0 || p.len() >= 2) { p.len() as u32 } else { 0 }
}

/// A block's lines. `letter`: how thick the page's lines are (0: not known yet), for telling dots and small marks.
fn lines_of(bits: &Bits, at: (u32, u32), columns: bool, letter: usize) -> Vec<Line> {
    let (h_cut, v_cut) = (cut(bits, false, 0), cut(bits, true, 0));
    let vertical = columns && stretch(&v_cut) > stretch(&h_cut);
    let c = if vertical { v_cut } else { h_cut };
    let mut thick: Vec<usize> = c.iter().map(|x| x.1 - x.0).collect();
    // (a block of one stretch has nothing of its own to tell a line's thickness by: the page's)
    let hint = if c.len() > 2 { median(&mut thick) } else { letter };
    let mut c = if hint > 0 { cut(bits, vertical, hint) } else { c };
    let mut thick: Vec<usize> = c.iter().map(|x| x.1 - x.0).collect();
    let mid = median(&mut thick).max(1);
    // marks apart from their line: an accent over it or a comma under it joins it (lines of a Latin script), a thin
    // column or row beside a Japanese one is its reading (ruby), which nobody letters
    let mut k = 0;
    while k < c.len() {
        let (a, b, s, e) = c[k];
        let thin = (b - a) * 100 < mid * 45 && c.len() > 1;
        let window = if vertical { (a, s, b, e) } else { (s, a, e, b) };
        if !thin {
            k += 1;
            continue;
        }
        // (a mark right at its line is the line's, a dot too: the accent of «Á», the dot of «¡»)
        let tight = |g: usize| g * 100 <= mid * 20;
        let at_a_line = (k + 1 < c.len() && tight(c[k + 1].0 - b)) || (k > 0 && tight(a - c[k - 1].1));
        if !(at_a_line && !columns) && dots_in(bits, window.0, window.1, window.2, window.3, letter.max(mid)) > 0 {
            k += 1;
            continue;
        }
        if columns {
            c.remove(k);
            continue;
        }
        let near = |g: usize| g * 100 <= mid * 35;
        if k + 1 < c.len() && near(c[k + 1].0 - b) {
            let n = c[k + 1];
            c[k + 1] = (a, n.1, s.min(n.2), e.max(n.3));
            c.remove(k);
        } else if k > 0 && near(a - c[k - 1].1) {
            let p = c[k - 1];
            c[k - 1] = (p.0, b, s.min(p.2), e.max(p.3));
            c.remove(k);
        } else {
            k += 1;
        }
    }
    if vertical {
        // (columns right to left)
        c.reverse();
    }
    c.into_iter()
        .map(|(a, b, s, e)| {
            let (x0, y0, x1, y1) = if vertical { (a, s, b, e) } else { (s, a, e, b) };
            let dots = dots_in(bits, x0, y0, x1, y1, letter);
            Line { rect: [at.0 + x0 as u32, at.1 + y0 as u32, at.0 + x1 as u32, at.1 + y1 as u32], vertical, dots, tilt: 0.0 }
        })
        .collect()
}

/// Whether two stretches `[a0, a1)` and `[b0, b1)` share more than a sliver (a tenth of the shorter).
fn share(a0: u32, a1: u32, b0: u32, b1: u32) -> bool {
    let both = a1.min(b1).saturating_sub(a0.max(b0));
    both * 10 > (a1 - a0).min(b1 - b0).max(1)
}

/// Rects in the order a page is read, by cuts: bands top to bottom wherever a line across parts them; where none
/// does, sides from the one the page is read from; a knot no cut parts, by its tops. -> their indices.
pub fn cut_order(rects: &[Rect], rtl: bool) -> Vec<usize> {
    fn go(rects: &[Rect], mut ids: Vec<usize>, rtl: bool, out: &mut Vec<usize>) {
        if ids.len() <= 1 {
            out.extend(ids);
            return;
        }
        // bands: by their tops, a new one where nothing above reaches down into it
        ids.sort_by_key(|&i| (rects[i][1], rects[i][0]));
        let mut bands: Vec<Vec<usize>> = Vec::new();
        let mut reach = (0u32, 0u32);
        for &i in &ids {
            let r = rects[i];
            match bands.last_mut() {
                Some(b) if share(reach.0, reach.1, r[1], r[3]) => {
                    b.push(i);
                    reach = (reach.0.min(r[1]), reach.1.max(r[3]));
                }
                _ => {
                    bands.push(vec![i]);
                    reach = (r[1], r[3]);
                }
            }
        }
        if bands.len() > 1 {
            for b in bands {
                go(rects, b, rtl, out);
            }
            return;
        }
        // sides
        ids.sort_by_key(|&i| (rects[i][0], rects[i][1]));
        let mut sides: Vec<Vec<usize>> = Vec::new();
        let mut reach = (0u32, 0u32);
        for &i in &ids {
            let r = rects[i];
            match sides.last_mut() {
                Some(b) if share(reach.0, reach.1, r[0], r[2]) => {
                    b.push(i);
                    reach = (reach.0.min(r[0]), reach.1.max(r[2]));
                }
                _ => {
                    sides.push(vec![i]);
                    reach = (r[0], r[2]);
                }
            }
        }
        if sides.len() > 1 {
            if rtl {
                sides.reverse();
            }
            for b in sides {
                go(rects, b, rtl, out);
            }
            return;
        }
        // (a knot: by where each starts, from the side the page is read)
        ids.sort_by_key(|&i| (rects[i][1], if rtl { u32::MAX - rects[i][2] } else { rects[i][0] }));
        out.extend(ids);
    }
    let mut out = Vec::with_capacity(rects.len());
    go(rects, (0..rects.len()).collect(), rtl, &mut out);
    out
}

/// The page's panels: what the paper around them (the margin and the gutters, reached from the page's edge) leaves,
/// when it is big enough to be one. A balloon over a panel's border lets the paper in, into the balloon only.
/// A page without white gutters has none. -> their rects, in page pixels.
pub fn panels(rgb: &[u8], w: usize, h: usize) -> Vec<Rect> {
    let k = (w.max(h) / 900).max(1);
    let (sw, sh) = (w.div_ceil(k), h.div_ceil(k));
    let mut paper = vec![false; sw * sh];
    for y in 0..sh {
        for x in 0..sw {
            let p = ((y * k).min(h - 1) * w + (x * k).min(w - 1)) * 3;
            paper[y * sw + x] = (rgb[p] as u32 * 299 + rgb[p + 1] as u32 * 587 + rgb[p + 2] as u32 * 114) / 1000 > 200;
        }
    }
    // (a gap of a few pixels in a border is no way in: paper is where its neighbours two away are paper too)
    let mut open = vec![false; sw * sh];
    for y in 2..sh.saturating_sub(2) {
        for x in 2..sw.saturating_sub(2) {
            open[y * sw + x] = (y - 2..=y + 2).all(|yy| paper[yy * sw + x - 2..=yy * sw + x + 2].iter().all(|b| *b));
        }
    }
    // (the edge itself counts as paper: a page scanned to its border still starts outside)
    for x in 0..sw {
        for y in [0, 1, sh - 2, sh - 1] {
            open[y.min(sh - 1) * sw + x] = true;
        }
    }
    for y in 0..sh {
        for x in [0, 1, sw - 2, sw - 1] {
            open[y * sw + x.min(sw - 1)] = true;
        }
    }
    let mut outside = vec![false; sw * sh];
    let mut stack = vec![0usize];
    outside[0] = true;
    while let Some(p) = stack.pop() {
        let (x, y) = (p % sw, p / sw);
        let mut go = |q: usize| {
            if open[q] && !outside[q] {
                outside[q] = true;
                stack.push(q);
            }
        };
        if x > 0 {
            go(p - 1);
        }
        if x + 1 < sw {
            go(p + 1);
        }
        if y > 0 {
            go(p - sw);
        }
        if y + 1 < sh {
            go(p + sw);
        }
    }
    let mut seen = outside.clone();
    let mut out = Vec::new();
    for s in 0..sw * sh {
        if seen[s] {
            continue;
        }
        seen[s] = true;
        stack.push(s);
        let (mut area, mut bb) = (0usize, [u32::MAX, u32::MAX, 0, 0]);
        while let Some(p) = stack.pop() {
            let (x, y) = (p % sw, p / sw);
            area += 1;
            bb = union(bb, [x as u32, y as u32, x as u32 + 1, y as u32 + 1]);
            let mut go = |q: usize| {
                if !seen[q] {
                    seen[q] = true;
                    stack.push(q);
                }
            };
            if x > 0 {
                go(p - 1);
            }
            if x + 1 < sw {
                go(p + 1);
            }
            if y > 0 {
                go(p - sw);
            }
            if y + 1 < sh {
                go(p + sw);
            }
        }
        let (bw, bh) = ((bb[2] - bb[0]) as usize, (bb[3] - bb[1]) as usize);
        if area * 100 >= sw * sh * 2 && bw * 100 >= sw * 8 && bh * 100 >= sh * 5 {
            out.push([bb[0] * k as u32, bb[1] * k as u32, (bb[2] * k as u32).min(w as u32), (bb[3] * k as u32).min(h as u32)]);
        }
    }
    out
}

/// The blocks as a page is read: panel after panel ([`cut_order`]), in each its texts the same way. A text in no panel
/// (in a gutter, on a page of open art) stands as a panel of its own.
fn in_order(blocks: Vec<Block>, panels: &[Rect], rtl: bool) -> Vec<Block> {
    let mut units: Vec<(Rect, Vec<usize>)> = panels.iter().map(|p| (*p, Vec::new())).collect();
    for (k, b) in blocks.iter().enumerate() {
        let (cx, cy) = ((b.rect[0] + b.rect[2]) / 2, (b.rect[1] + b.rect[3]) / 2);
        // (the smallest panel its middle is in: a panel inside another holds its own)
        let home = (0..panels.len())
            .filter(|&i| panels[i][0] <= cx && cx < panels[i][2] && panels[i][1] <= cy && cy < panels[i][3])
            .min_by_key(|&i| (panels[i][2] - panels[i][0]) as u64 * (panels[i][3] - panels[i][1]) as u64);
        match home {
            Some(i) => units[i].1.push(k),
            None => units.push((b.rect, vec![k])),
        }
    }
    units.retain(|u| !u.1.is_empty());
    let rects: Vec<Rect> = units.iter().map(|u| u.0).collect();
    let mut order = Vec::with_capacity(blocks.len());
    for u in cut_order(&rects, rtl) {
        let inside: Vec<Rect> = units[u].1.iter().map(|&k| blocks[k].rect).collect();
        order.extend(cut_order(&inside, rtl).into_iter().map(|i| units[u].1[i]));
    }
    let mut slots: Vec<Option<Block>> = blocks.into_iter().map(Some).collect();
    order.into_iter().filter_map(|k| slots[k].take()).collect()
}

/// A drawn sound caught with a balloon's text: a block's first or last line far thicker than its others and off to
/// their side is no line of it, it is a sound of its own on the art (a shout in the balloon, however big, sits over or
/// under its lines, not aside).
fn strangers_apart(blocks: Vec<Block>, columns: bool) -> Vec<Block> {
    let thick = |l: &Line| if l.vertical { l.rect[2] - l.rect[0] } else { l.rect[3] - l.rect[1] };
    let mut out = Vec::with_capacity(blocks.len());
    for mut b in blocks {
        let n = b.lines.len();
        let mut apart = None;
        if b.in_balloon && n >= 2 {
            for k in [0, n - 1] {
                let rest: Vec<&Line> = b.lines.iter().enumerate().filter(|(i, _)| *i != k).map(|(_, l)| l).collect();
                let mut t: Vec<usize> = rest.iter().map(|l| thick(l) as usize).collect();
                let usual = median(&mut t) as u32;
                // (along the lines' run: across the page for lines, down it for columns)
                let (lo, hi) = if columns { (1, 3) } else { (0, 2) };
                let (r0, r1) = (rest.iter().map(|l| l.rect[lo]).min().unwrap_or(0), rest.iter().map(|l| l.rect[hi]).max().unwrap_or(0));
                let l = &b.lines[k];
                let mid = (l.rect[lo] + l.rect[hi]) / 2;
                if l.dots == 0 && usual > 0 && thick(l) * 10 > usual * 22 && (mid < r0 || mid > r1) {
                    apart = Some(k);
                    break;
                }
            }
        }
        if let Some(k) = apart {
            let l = b.lines.remove(k);
            b.rect = b.lines.iter().skip(1).fold(b.lines[0].rect, |u, x| union(u, x.rect));
            out.push(b);
            out.push(Block { rect: l.rect, in_balloon: false, big: true, doubt: true, marks: false, halo: false, balloon: None, lines: vec![l] });
        } else {
            out.push(b);
        }
    }
    out
}

/// The page's balloons and texts on the art, with their lines, as they are read.
pub fn blocks(det: &Detection, rgb: &[u8], reading: Reading) -> Vec<Block> {
    let (w, h) = (det.width, det.height);
    if w == 0 || h == 0 || rgb.len() < w * h * 3 {
        return Vec::new();
    }
    // the mask's words
    let top = det.regions.iter().map(|r| r.id).max().unwrap_or(0) as usize;
    let mut group_of = vec![0u32; top + 1];
    let mut words: Vec<(u32, Rect)> = Vec::new();
    for r in &det.regions {
        group_of[r.id as usize] = r.group;
        match words.iter_mut().find(|(g, _)| *g == r.group) {
            Some((_, bb)) => *bb = union(*bb, r.bbox),
            None => words.push((r.group, r.bbox)),
        }
    }
    let rects: Vec<Rect> = words.iter().map(|w| w.1).collect();
    let white = regions(rgb, w, h, &rects);
    let balloon = balloon_of(&white, &rects);
    let bits_of = |groups: &[u32], bb: Rect| {
        let (bw, bh) = ((bb[2] - bb[0]) as usize, (bb[3] - bb[1]) as usize);
        let mut on = vec![false; bw * bh];
        let lum = |p: usize| (rgb[p * 3] as u32 * 299 + rgb[p * 3 + 1] as u32 * 587 + rgb[p * 3 + 2] as u32 * 114) / 1000;
        let (mut sum, mut n) = (0u64, 0u64);
        for y in 0..bh {
            let row = (bb[1] as usize + y) * w + bb[0] as usize;
            for x in 0..bw {
                let l = det.labels[row + x] as usize;
                if l != 0 && l <= top && groups.contains(&group_of[l]) {
                    on[y * bw + x] = true;
                    sum += lum(row + x) as u64;
                    n += 1;
                }
            }
        }
        // the letters' own pixels, not the mask's (it is drawn fat: two columns side by side touch in it): the ink
        // under it, dark on a light page or light on a dark one, by which most of it is
        let light = n > 0 && sum / n > 150;
        let mut ink = 0u64;
        let mask = on.clone();
        for y in 0..bh {
            let row = (bb[1] as usize + y) * w + bb[0] as usize;
            for x in 0..bw {
                if on[y * bw + x] {
                    let v = lum(row + x);
                    on[y * bw + x] = if light { v > 160 } else { v < 128 };
                    ink += on[y * bw + x] as u64;
                }
            }
        }
        // (a text that isn't ink on paper, drawn in tones: the mask as it is)
        if ink * 20 < n { (Bits { w: bw, h: bh, on: mask }, true) } else { (Bits { w: bw, h: bh, on }, light) }
    };
    // (the page's letter size first: what is a dot, and what is apart, is told against it)
    let mut thick: Vec<usize> = words
        .iter()
        .flat_map(|(g, bb)| lines_of(&bits_of(&[*g], *bb).0, (bb[0], bb[1]), reading.columns, 0))
        .map(|l| if l.vertical { l.rect[2] - l.rect[0] } else { l.rect[3] - l.rect[1] } as usize)
        .collect();
    let letter = median(&mut thick) as u32;
    // (the page's letters measured word by word: what the parting by letters is told against, the blocks' lines below
    // may be halos run together)
    let word_letter = letter as usize;
    let apart = (letter * 11 / 10).max(2);
    // (side by side along the way the text runs, only what a space parts: a balloon of several lobes holds a text in
    // each, beside one another)
    let beside = (letter * 45 / 100).max(1);
    // words of one balloon, near each other, are one block (two balloons drawn as one keep their texts apart); on the
    // art each word is its own
    let mut sets: Vec<(Vec<u32>, Rect, bool, u32)> = Vec::new();
    for (k, (g, bb)) in words.iter().enumerate() {
        let b = balloon[k];
        let joins = |a: Rect, b: Rect| {
            let (dx, dy) = (a[0].max(b[0]).saturating_sub(a[2].min(b[2])), a[1].max(b[1]).saturating_sub(a[3].min(b[3])));
            // (lines stack down the page, columns stack across it)
            let (along, across) = if reading.columns { (dy, dx) } else { (dx, dy) };
            // (beside one another only two pieces of one line, each a line thick and level with the other; two texts of
            // several lines side by side are two lobes' texts, however close)
            let thick = |r: Rect| if reading.columns { r[2] - r[0] } else { r[3] - r[1] };
            let level = {
                let (a0, a1, b0, b1) = if reading.columns { (a[0], a[2], b[0], b[2]) } else { (a[1], a[3], b[1], b[3]) };
                (a1.min(b1).saturating_sub(a0.max(b0))) * 10 >= (a1 - a0).min(b1 - b0) * 6
            };
            let one_line = |r: Rect| thick(r) * 10 <= letter.max(1) * 16;
            // (one under the other: a line of the same text is close, a line's gap away at most, and under it, not
            // off to a side; a shout lower and aside in the same balloon is another text)
            let under = {
                let (a0, a1, b0, b1) = if reading.columns { (a[1], a[3], b[1], b[3]) } else { (a[0], a[2], b[0], b[2]) };
                (a1.min(b1).saturating_sub(a0.max(b0))) * 2 >= (a1 - a0).min(b1 - b0)
            };
            if along == 0 { across <= apart * 7 / 11 && under } else { across == 0 && along <= beside && level && one_line(a) && one_line(b) }
        };
        match sets.iter_mut().find(|s| b != 0 && s.3 == b && joins(s.1, *bb)) {
            Some(s) => {
                s.0.push(*g);
                s.1 = union(s.1, *bb);
            }
            None => sets.push((vec![*g], *bb, b != 0, b)),
        }
    }
    let all: Vec<((Bits, bool), Rect, bool)> = sets.iter().map(|(g, bb, inb, _)| (bits_of(g, *bb), *bb, *inb)).collect();
    let mut thick: Vec<usize> = all
        .iter()
        .flat_map(|((bits, _), bb, _)| lines_of(bits, (bb[0], bb[1]), reading.columns, 0))
        .map(|l| if l.vertical { l.rect[2] - l.rect[0] } else { l.rect[3] - l.rect[1] } as usize)
        .collect();
    let letter = median(&mut thick);
    // (the parts of halo texts, by their rect: their letters ringed in white, an outline when lettered)
    let haloed: std::sync::Mutex<Vec<Rect>> = std::sync::Mutex::new(Vec::new());
    // (the slanted lines found, by their block's rect)
    let tilted: std::sync::Mutex<Vec<(Rect, f32)>> = std::sync::Mutex::new(Vec::new());
    // (a block of two lobes' texts is two blocks)
    let all: Vec<((Bits, bool), Rect, bool)> = all
        .into_iter()
        .flat_map(|((bits, light), bb, inb)| {
            // (texts in a stair, or a drawn sound beside a balloon's lines: parted by their letters)
            // (on the art only when it parts texts of several lines, two at least: the mask's one word over two
            // balloons and a sound between them; the screentone's specks make no paragraphs)
            // (letters with a white halo over the screentone, light by their mask: parted by their own dark ink, what
            // lies within the halos, when that makes paragraphs: three narrations in a stair)
            let dark = light.then(|| {
                let (w0, h0) = (bits.w, bits.h);
                let near = |x: usize, y: usize| {
                    let (xa, xb, ya, yb) = (x.saturating_sub(3), (x + 4).min(w0), y.saturating_sub(3), (y + 4).min(h0));
                    (ya..yb).any(|yy| (xa..xb).any(|xx| bits.on[yy * w0 + xx]))
                };
                let lum = |px: usize, py: usize| {
                    let p = (py * w + px) * 3;
                    (rgb[p] as u32 * 299 + rgb[p + 1] as u32 * 587 + rgb[p + 2] as u32 * 114) / 1000
                };
                let on = (0..w0 * h0).map(|i| lum(bb[0] as usize + i % w0, bb[1] as usize + i / w0) < 100 && near(i % w0, i / w0)).collect();
                Bits { w: w0, h: h0, on }
            });
            if !reading.columns && (!light || dark.is_some()) {
                let parts = match &dark {
                    Some(d) => texts_of(d, letter_in(d).min(word_letter).max(4)),
                    None => texts_of(&bits, letter),
                };
                let paragraphs = parts.iter().filter(|p| p.3 >= 2).count();
                let light = light && parts.len() < 2;
                if parts.len() >= 2 && ((inb && dark.is_none()) || paragraphs >= 2) {
                    return parts
                        .into_iter()
                        .map(|(b, (x0, y0, x1, y1), tilt, n)| {
                            let r = [bb[0] + x0 as u32, bb[1] + y0 as u32, bb[0] + x1 as u32, bb[1] + y1 as u32];
                            if tilt != 0.0 {
                                tilted.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push((r, tilt));
                            }
                            if dark.is_some() {
                                haloed.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push(r);
                            }
                            // (lines of the page's letters, several: a balloon's text, wherever the mask's box fell)
                            ((b, light), r, inb || n >= 2)
                        })
                        .collect();
                }
            }
            let parts = lobes(&bits, letter, reading.columns);
            if parts.len() < 2 {
                return vec![((bits, light), bb, inb)];
            }
            parts
                .into_iter()
                .map(|(x0, y0, x1, y1)| ((bits.window(x0, y0, x1, y1), light), [bb[0] + x0 as u32, bb[1] + y0 as u32, bb[0] + x1 as u32, bb[1] + y1 as u32], inb))
                .collect()
        })
        .collect();
    let out: Vec<Block> = all
        .iter()
        .map(|((bits, light), bb, inb)| {
            let slant = tilted.lock().unwrap_or_else(std::sync::PoisonError::into_inner).iter().find(|(r, _)| r == bb).map(|t| t.1);
            let lines = match slant {
                Some(tilt) => vec![Line { rect: *bb, vertical: false, dots: 0, tilt }],
                None => lines_of(bits, (bb[0], bb[1]), reading.columns, letter),
            };
            let mut t: Vec<usize> = lines.iter().filter(|l| l.dots == 0).map(|l| if l.vertical { l.rect[2] - l.rect[0] } else { l.rect[3] - l.rect[1] } as usize).collect();
            let thick = letter > 0 && t.iter().any(|&x| x * 10 > letter * 16);
            Block { rect: *bb, in_balloon: *inb, marks: false, balloon: None, halo: *light || haloed.lock().unwrap_or_else(std::sync::PoisonError::into_inner).contains(bb), big: letter > 0 && median(&mut t) * 10 > letter * 22, doubt: !*inb || *light || thick, lines }
        })
        .filter(|b| !b.lines.is_empty())
        .collect();
    let mut out = strangers_apart(out, reading.columns);
    // (the silences the model left out)
    let taken: Vec<Rect> = out.iter().map(|b| b.rect).collect();
    out.extend(silent_dots(&regions(rgb, w, h, &[]), &taken));
    // (each text's balloon: the white region most of a few points about its box lie in)
    for b in &mut out {
        if !b.in_balloon {
            continue;
        }
        let k = white.k;
        let r = b.rect;
        let (cx, cy) = ((r[0] + r[2]) / 2, (r[1] + r[3]) / 2);
        let points = [(cx, cy), (r[0] + 2, cy), (r[2].saturating_sub(2), cy), (cx, r[1] + 2), (cx, r[3].saturating_sub(2)), (r[0] + 2, r[1] + 2), (r[2].saturating_sub(2), r[3].saturating_sub(2))];
        let mut votes: Vec<(u32, usize)> = Vec::new();
        for (x, y) in points {
            let (sx, sy) = ((x as usize / k).min(white.sw - 1), (y as usize / k).min(white.sh - 1));
            let l = white.lab[sy * white.sw + sx];
            if l != 0 && white.balloon(l) {
                match votes.iter_mut().find(|v| v.0 == l) {
                    Some(v) => v.1 += 1,
                    None => votes.push((l, 1)),
                }
            }
        }
        if let Some((l, _)) = votes.into_iter().max_by_key(|v| v.1) {
            let bb = white.stats[l as usize].1;
            b.balloon = Some([bb[0] * k as u32, bb[1] * k as u32, bb[2] * k as u32, bb[3] * k as u32]);
        }
    }
    in_order(out, &panels(rgb, w, h), reading.rtl)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bits(rows: &[&str]) -> Bits {
        let w = rows[0].len();
        Bits { w, h: rows.len(), on: rows.iter().flat_map(|r| r.bytes().map(|b| b == b'#')).collect() }
    }

    #[test]
    fn lines_top_to_bottom_and_columns_right_to_left() {
        let two_lines = bits(&["########", "########", "........", "######..", "######.."]);
        let l = lines_of(&two_lines, (10, 20), false, 0);
        assert_eq!(l.iter().map(|x| x.rect).collect::<Vec<_>>(), vec![[10, 20, 18, 22], [10, 23, 16, 25]]);
        assert!(l.iter().all(|x| !x.vertical));
        let two_columns = bits(&["##.##", "##.##", "##.##", "##.##", "##.##", "...##"]);
        let c = lines_of(&two_columns, (0, 0), true, 0);
        assert_eq!(c.iter().map(|x| x.rect).collect::<Vec<_>>(), vec![[3, 0, 5, 6], [0, 0, 2, 5]], "the right column first");
        assert!(c.iter().all(|x| x.vertical));
        // (a Latin script never runs in columns, whatever its shape)
        assert!(lines_of(&two_columns, (0, 0), false, 0).iter().all(|x| !x.vertical));
    }

    #[test]
    fn an_accent_joins_its_line_and_a_reading_beside_a_column_goes() {
        let accent = bits(&["...#....", "........", "########", "########", "########", "########", "########", "........", "........", "........", "########", "########", "########", "########", "########"]);
        let l = lines_of(&accent, (0, 0), false, 0);
        assert_eq!(l.iter().map(|x| x.rect).collect::<Vec<_>>(), vec![[0, 0, 8, 7], [0, 10, 8, 15]]);
        let ruby = bits(&["######.##", "######.##", "######.##", "######.##", "######.##", "######...", "######.##", "######.##", "######.##", "######.##", "######.##", "######..."]);
        let c = lines_of(&ruby, (0, 0), true, 0);
        assert_eq!(c.iter().map(|x| x.rect).collect::<Vec<_>>(), vec![[0, 0, 6, 12]]);
    }

    #[test]
    fn two_lobes_texts_part_and_a_paragraph_stays() {
        // left: three lines; right: two, lower; a channel of 3 between
        let two = bits(&[
            "#####........", "#####........", ".............", "#####...#####", "#####...#####", ".............", "#####...#####", "#####...#####",
        ]);
        let l = lobes(&two, 2, false);
        assert_eq!(l, vec![(0, 0, 5, 8), (8, 3, 13, 8)]);
        // (a paragraph whose spaces line up: its lines are level on both sides)
        let para = bits(&["####.####", "####.####", ".........", "####.####", "####.####"]);
        assert_eq!(lobes(&para, 4, false).len(), 1);
        // (a shout of one line beside a text of three, between its lines: two texts; level with one of them: its word)
        let beside = bits(&["#####........", "#####........", ".............", "#####...#####", ".....   #####".replace(' ', ".").as_str(), "#####........", "#####........"]);
        assert_eq!(lobes(&beside, 2, false).len(), 2);
        let word = bits(&["#####...#####", "#####...#####", ".............", "#####........", "#####........"]);
        assert_eq!(lobes(&word, 6, false).len(), 1);
        // (one line of two words, a space apart; two shouts side by side, far apart)
        let line = bits(&["####.####", "####.####"]);
        assert_eq!(lobes(&line, 2, false).len(), 1);
        let far = bits(&["####...####", "####...####"]);
        assert_eq!(lobes(&far, 2, false).len(), 2);
        // columns: apart by more than a letter
        let cols = bits(&["##.##....##", "##.##....##", "##.##....##", "##.##....##"]);
        assert_eq!(lobes(&cols, 2, true), vec![(0, 0, 5, 4), (9, 0, 11, 4)]);
    }

    #[test]
    fn a_balloon_of_dots_alone_is_found() {
        // 300 x 200, grey art; a white balloon with three dots in a row, another with a letter-like stroke
        let (w, h) = (300usize, 200usize);
        let mut rgb = vec![120u8; w * h * 3];
        let mut fill = |x0: usize, y0: usize, x1: usize, y1: usize, v: u8| {
            for y in y0..y1 {
                for x in x0..x1 {
                    rgb[(y * w + x) * 3..(y * w + x) * 3 + 3].fill(v);
                }
            }
        };
        fill(30, 30, 130, 90, 255);
        for x in [60, 76, 92] {
            fill(x, 57, x + 6, 63, 0);
        }
        fill(170, 100, 270, 170, 255);
        fill(200, 115, 206, 155, 0);
        let got = silent_dots(&regions(&rgb, w, h, &[]), &[]);
        assert_eq!(got.len(), 1, "{got:?}");
        assert_eq!(got[0].lines[0].dots, 3);
        assert!(got[0].rect[0] >= 56 && got[0].rect[2] <= 102, "{:?}", got[0].rect);
        // (a balloon that has a text is the text's)
        assert!(silent_dots(&regions(&rgb, w, h, &[]), &[[40, 40, 120, 80]]).is_empty());
    }

    #[test]
    fn dots_are_counted_never_read() {
        let d = bits(&["##..##..##", "##..##..##"]);
        let l = lines_of(&d, (0, 0), false, 20);
        assert_eq!(l.len(), 1);
        assert_eq!(l[0].dots, 3);
        // (letters as big as the page's are letters)
        assert_eq!(lines_of(&d, (0, 0), false, 2)[0].dots, 0);
    }

    #[test]
    fn panels_then_their_texts_from_the_side_the_page_is_read() {
        let b = |r: Rect| Block { rect: r, in_balloon: true, big: false, doubt: false, marks: false, halo: false, balloon: None, lines: vec![] };
        // two panels side by side over a wide one; in the right panel a balloon top right, one lower left
        let panels = [[0, 0, 100, 100], [110, 0, 210, 100], [0, 110, 210, 200]];
        let page = vec![b([10, 10, 40, 40]), b([120, 50, 150, 90]), b([170, 10, 200, 40]), b([60, 130, 90, 160])];
        let rtl: Vec<u32> = in_order(page.clone(), &panels, true).iter().map(|x| x.rect[0]).collect();
        assert_eq!(rtl, vec![170, 120, 10, 60], "the right panel first, its top right balloon first");
        let ltr: Vec<u32> = in_order(page.clone(), &panels, false).iter().map(|x| x.rect[0]).collect();
        assert_eq!(ltr, vec![10, 170, 120, 60], "what is higher first, either way");
        // (no panels found: the texts themselves, the same way)
        let alone: Vec<u32> = in_order(page, &[], true).iter().map(|x| x.rect[0]).collect();
        assert_eq!(alone, vec![170, 10, 120, 60], "a band across the page, then what is under it");
    }

    #[test]
    fn a_tall_balloon_beside_two_is_read_before_them() {
        // right: one tall; left: two, one over the other
        let r = [[60, 0, 90, 100], [0, 0, 30, 40], [0, 60, 30, 100]];
        assert_eq!(cut_order(&r, true), vec![0, 1, 2]);
        assert_eq!(cut_order(&r, false), vec![1, 2, 0]);
    }

    #[test]
    fn panels_are_what_the_gutters_leave() {
        // 400 x 300: white, two grey panels with a gutter of 20 between
        let (w, h) = (400usize, 300usize);
        let mut rgb = vec![255u8; w * h * 3];
        for (x0, x1) in [(20, 190), (210, 380)] {
            for y in 20..280 {
                for x in x0..x1 {
                    rgb[(y * w + x) * 3..(y * w + x) * 3 + 3].fill(120);
                }
            }
        }
        let mut p = panels(&rgb, w, h);
        p.sort();
        assert_eq!(p.len(), 2);
        assert!(p[0][0] <= 20 && p[0][2] >= 190 && p[0][2] < 210, "{:?}", p[0]);
        assert!(p[1][0] > 190 && p[1][0] <= 210, "{:?}", p[1]);
    }
}
