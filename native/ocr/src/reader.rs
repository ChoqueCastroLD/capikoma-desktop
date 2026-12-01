//! A script's recognition model on ONNX Runtime (the process's one environment, Capishot's), on the processor: a
//! line is a few milliseconds there, and no card is asked for anything.

use std::path::Path;
use std::sync::Mutex;

use ort::session::Session;
use ort::session::builder::GraphOptimizationLevel;
use ort::value::Tensor;

use crate::layout::{Block, Line};
use crate::{Read, Script, ctc};

/// The height a line is read at; its width follows.
const HEIGHT: usize = 48;
/// A line wider than this for its height is squeezed to it (the models were taught on lines far shorter).
const WIDEST: usize = 48 * 40;

pub struct Reader {
    script: Script,
    session: Mutex<Session>,
    dict: Vec<String>,
    /// The line model, when its file is there: the lines of a text the pixels alone cut wrong.
    lines: Option<Mutex<Session>>,
    /// The sounds' reader, when its file is there: taught on letters drawn on the art, it reads sounds better and
    /// balloons worse, so it reads the sounds only (Fire Punch c001: 18 sounds read wrong where the other has 23).
    sounds: Option<Mutex<Session>>,
}

fn session(path: &Path) -> Result<Session, String> {
    let env = photocraft_ai_ort::environment()?;
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Result<Session, String> {
        let b = Session::builder(env).map_err(|e| e.to_string())?.with_optimization_level(GraphOptimizationLevel::All).map_err(|e| e.to_string())?;
        let threads = photocraft_ai_ort::cpu_threads(0).min(4);
        let mut b = b.with_intra_threads(if threads > 0 { threads } else { 4 }).map_err(|e| e.to_string())?;
        b.commit_from_file(path).map_err(|e| e.to_string())
    }))
    .unwrap_or_else(|_| Err(format!("{} failed to load", path.display())))
}

impl Reader {
    /// The model and dictionary of `script` in `dir`.
    pub fn open(dir: &Path, script: Script) -> Result<Reader, String> {
        let (model, dict) = script.files();
        let dict = ctc::dictionary(&std::fs::read_to_string(dir.join(dict)).map_err(|e| format!("{dict}: {e}"))?);
        let lines = dir.join(Script::LINES);
        let lines = if lines.is_file() { Some(Mutex::new(session(&lines)?)) } else { None };
        let sounds = dir.join(Script::SOUNDS);
        let sounds = if script == Script::Latin && sounds.is_file() { Some(Mutex::new(session(&sounds)?)) } else { None };
        let main = session(&dir.join(model))?;
        Ok(Reader { script, session: Mutex::new(main), dict, lines, sounds })
    }

    pub fn script(&self) -> Script {
        self.script
    }

    /// A line of the page (`rgb`, `w` wide): its text and how sure.
    pub fn line(&self, rgb: &[u8], w: usize, h: usize, line: &Line) -> Result<(String, f32), String> {
        self.line_on(&self.session, rgb, w, h, line)
    }

    fn line_on(&self, model: &Mutex<Session>, rgb: &[u8], w: usize, h: usize, line: &Line) -> Result<(String, f32), String> {
        if line.dots > 0 {
            return Ok((crate::dots(line.dots, self.script), 1.0));
        }
        let (x, lw) = crop(rgb, w, h, line);
        let input = Tensor::from_array(([1usize, 3, HEIGHT, lw], x)).map_err(|e| e.to_string())?;
        let mut session = model.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let name = session.inputs()[0].name().to_string();
        let out = session.run(ort::inputs![name => input]).map_err(|e| e.to_string())?;
        let (shape, data) = out[0].try_extract_tensor::<f32>().map_err(|e| e.to_string())?;
        let (steps, classes) = (shape[1] as usize, shape[2] as usize);
        let (text, sure) = ctc::decode(data, steps, classes, &self.dict);
        Ok((if self.script == Script::Latin { crate::tidy_latin(&text) } else { text }, sure))
    }

    /// The page's balloons read. What reads as nothing, or as a mark the model isn't sure of (a scratch of the art
    /// the mask took for a letter), is left out; dots stay (a balloon of «...» is said). `each`: after every balloon,
    /// how many of how many; false stops.
    pub fn page(&self, rgb: &[u8], w: usize, h: usize, blocks: &[Block], each: &mut dyn FnMut(usize, usize) -> bool) -> Result<Vec<Read>, String> {
        let mut out = Vec::new();
        for (k, b) in blocks.iter().enumerate() {
            let mut r = self.block(rgb, w, h, b)?;
            // (a small balloon found by its marks: kept when it reads as marks, nothing else)
            if b.marks && (r.text.is_empty() || !r.text.chars().all(|c| "?!¿¡？！ ".contains(c))) {
                if !each(k + 1, blocks.len()) {
                    break;
                }
                continue;
            }
            // (a Japanese sound is drawn by hand, and the model guesses at it: a «?» in its place says there is one
            // to write, where letters of nothing would be believed)
            // (a Latin sound the model is far from sure of is the same: «SA» for a drawn crash)
            // (a Latin sound: unsure, or of one letter and not sure: «S .» for a drawn FSHH)
            let letters = r.text.chars().filter(|c| c.is_alphanumeric()).count();
            let unsure = if self.script == Script::Japanese { r.sure < 0.9 } else { r.sure < 0.5 || (r.sure < 0.7 && letters < 2) };
            if r.sound && unsure && !r.text.chars().all(|c| "…。、！？!?.・ー〜".contains(c)) {
                r.text = crate::UNREAD.into();
                r.sure = 0.5;
            }
            let n = r.text.chars().filter(|c| !c.is_whitespace()).count();
            // (a letter or a mark alone is a scratch of the art as often as a text: kept when the model is sure of it
            // in a balloon, or very sure anywhere; a number, a page's, stays)
            let tiny = n <= 2 && !r.text.chars().any(|c| c.is_ascii_digit()) && !r.text.chars().all(|c| c == '.' || c == '…');
            // (big letters are a sound's, however few and however unsure: every sound goes in the script)
            // (a lone consonant that isn't a sound is a stroke of the art read as a letter, «L» by a balloon's tail: no word
            // is one consonant; A, E, I, O, U and Y are)
            let lone = self.script == Script::Latin && !r.sound && r.text.trim().chars().count() == 1 && r.text.trim().chars().all(|c| c.is_alphabetic() && !"AEIOUYaeiouy".contains(c));
            let keep = if lone { false } else if tiny { b.big || (r.in_balloon && r.sure >= 0.9) || r.sure >= 0.97 } else { r.sure >= 0.6 || n > 3 || b.big };
            // (a sound there and not read: in the script for the person to write; every sound goes in it)
            if n > 0 && (keep || r.text == crate::UNREAD) {
                out.push(r);
            }
            if !each(k + 1, blocks.len()) {
                break;
            }
        }
        Ok(if self.script == Script::Latin { gathered(out) } else { out })
    }

    /// The lines of a text as the line model finds them (page pixels, in reading order); none when it finds nothing
    /// or isn't there.
    pub fn lines_of(&self, rgb: &[u8], w: usize, h: usize, rect: crate::layout::Rect) -> Result<Vec<Line>, String> {
        let Some(model) = &self.lines else { return Ok(Vec::new()) };
        // the text with room around it, at the size the model saw pages at (their long side 1280)
        let pad = ((rect[3] - rect[1]).min(rect[2] - rect[0]) / 3).clamp(12, 60) as usize;
        let (x0, y0) = ((rect[0] as usize).saturating_sub(pad), (rect[1] as usize).saturating_sub(pad));
        let (x1, y1) = ((rect[2] as usize + pad).min(w), (rect[3] as usize + pad).min(h));
        let (cw, ch) = ((x1 - x0).max(1), (y1 - y0).max(1));
        let k = (1280.0 / w.max(h) as f32).min(1.0);
        let (nw, nh) = ((((cw as f32 * k) / 32.0).ceil() as usize * 32).max(32), (((ch as f32 * k) / 32.0).ceil() as usize * 32).max(32));
        const MEAN: [f32; 3] = [0.485, 0.456, 0.406];
        const STD: [f32; 3] = [0.229, 0.224, 0.225];
        let mut x = vec![0f32; 3 * nw * nh];
        for y in 0..nh {
            let sy = (y0 + (y * ch / nh).min(ch - 1)).min(h - 1);
            for xx in 0..nw {
                let p = (sy * w + (x0 + (xx * cw / nw).min(cw - 1)).min(w - 1)) * 3;
                for c in 0..3 {
                    // (blue first, as the model was taught)
                    x[c * nw * nh + y * nw + xx] = (rgb[p + 2 - c] as f32 / 255.0 - MEAN[c]) / STD[c];
                }
            }
        }
        let input = Tensor::from_array(([1usize, 3, nh, nw], x)).map_err(|e| e.to_string())?;
        let prob: Vec<f32> = {
            let mut session = model.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let name = session.inputs()[0].name().to_string();
            let out = session.run(ort::inputs![name => input]).map_err(|e| e.to_string())?;
            let (_, data) = out[0].try_extract_tensor::<f32>().map_err(|e| e.to_string())?;
            data.to_vec()
        };
        // the pieces of what it is sure of, each grown back to its line (the model draws them shrunk)
        let mut seen = vec![false; nw * nh];
        let mut found: Vec<crate::layout::Rect> = Vec::new();
        let mut stack = Vec::new();
        for s in 0..nw * nh {
            if seen[s] || prob[s] <= 0.3 {
                continue;
            }
            seen[s] = true;
            stack.push(s);
            let (mut area, mut sum, mut bx, mut by) = (0usize, 0f32, (usize::MAX, 0usize), (usize::MAX, 0usize));
            while let Some(p) = stack.pop() {
                let (px, py) = (p % nw, p / nw);
                area += 1;
                sum += prob[p];
                bx = (bx.0.min(px), bx.1.max(px));
                by = (by.0.min(py), by.1.max(py));
                for (dx, dy) in [(-1i32, 0i32), (1, 0), (0, -1), (0, 1)] {
                    let (qx, qy) = (px as i32 + dx, py as i32 + dy);
                    if qx < 0 || qy < 0 || qx >= nw as i32 || qy >= nh as i32 {
                        continue;
                    }
                    let q = qy as usize * nw + qx as usize;
                    if !seen[q] && prob[q] > 0.3 {
                        seen[q] = true;
                        stack.push(q);
                    }
                }
            }
            let (bw, bh) = (bx.1 - bx.0 + 1, by.1 - by.0 + 1);
            if area < 6 || sum / (area as f32) < 0.5 {
                continue;
            }
            let grow = area as f32 * 1.6 / (2 * (bw + bh)) as f32;
            let (fx, fy) = (cw as f32 / nw as f32, ch as f32 / nh as f32);
            let to = |v: f32, f: f32, o: usize, top: usize| ((v * f) as usize + o).min(top) as u32;
            let r = [
                to((bx.0 as f32 - grow).max(0.0), fx, x0, w),
                to((by.0 as f32 - grow).max(0.0), fy, y0, h),
                to(bx.1 as f32 + 1.0 + grow, fx, x0, w),
                to(by.1 as f32 + 1.0 + grow, fy, y0, h),
            ];
            // (only what is the block's own: its room took in its neighbours' edges)
            let (cx, cy) = ((r[0] + r[2]) / 2, (r[1] + r[3]) / 2);
            if rect[0] <= cx && cx < rect[2] && rect[1] <= cy && cy < rect[3] {
                found.push(r);
            }
        }
        let columns = self.script == Script::Japanese;
        let tall = found.iter().filter(|r| (r[3] - r[1]) * 2 > (r[2] - r[0]) * 3).count();
        let vertical = columns && tall * 2 > found.len();
        if vertical {
            found.sort_by_key(|r| std::cmp::Reverse(r[2]));
        } else {
            found.sort_by_key(|r| (r[1], r[0]));
        }
        Ok(found.into_iter().map(|rect| Line { rect, vertical: vertical && (rect[3] - rect[1]) > (rect[2] - rect[0]), dots: 0, tilt: 0.0 }).collect())
    }

    /// A balloon: its lines read and joined. One whose lines the pixels may have cut wrong is cut again by the line
    /// model, and what reads surer of the two stays.
    pub fn block(&self, rgb: &[u8], w: usize, h: usize, block: &Block) -> Result<Read, String> {
        let r = self.block_on(&self.session, rgb, w, h, block)?;
        // (a sound read again by the sounds' reader, when there is one)
        match &self.sounds {
            Some(m) if r.sound => {
                let again = self.block_on(m, rgb, w, h, block)?;
                Ok(if again.text.chars().any(char::is_alphanumeric) { again } else { r })
            }
            _ => Ok(r),
        }
    }

    fn block_on(&self, model: &Mutex<Session>, rgb: &[u8], w: usize, h: usize, block: &Block) -> Result<Read, String> {
        let first = self.read_lines(model, rgb, w, h, block, &block.lines)?;
        if !block.doubt || self.lines.is_none() {
            return Ok(first);
        }
        let again = self.lines_of(rgb, w, h, block.rect)?;
        let again = if again.is_empty() { block.lines.clone() } else { again };
        let second = self.read_lines(model, rgb, w, h, block, &again)?;
        let letters = |r: &Read| r.text.chars().filter(|c| c.is_alphanumeric()).count();
        // (surer, or as sure with more read)
        let better = |a: &Read, b: &Read| a.sure > b.sure + 0.03 || (a.sure + 0.03 >= b.sure && letters(a) > letters(b));
        // (the line model's cut is the one to trust where the pixels' is in doubt: its reading stays when it is sure
        // enough, whatever the other says of itself; and letters win over dots counted where there were letters)
        // (a reading with far fewer letters than the other lost most of the text, however sure it is of what it has)
        let (lf, ls) = (letters(&first), letters(&second));
        let take_second = if ls * 10 < lf * 6 && first.sure >= 0.6 {
            false
        } else if lf * 10 < ls * 6 && second.sure >= 0.6 {
            true
        } else {
            second.sure >= 0.85 || better(&second, &first)
        };
        let mut best = if take_second { second } else { first };
        // a sound drawn on the art, turned or slanted: its whole box as one line, as the reader was taught them
        if (block.big || !block.in_balloon) && self.script == Script::Latin && block.lines.len() <= 3 {
            let whole = [Line { rect: block.rect, vertical: false, dots: 0, tilt: 0.0 }];
            let third = self.read_lines(model, rgb, w, h, block, &whole)?;
            if third.sure > best.sure + 0.05 && letters(&third) >= 2 {
                best = third;
            }
        }
        Ok(best)
    }

    fn read_lines(&self, model: &Mutex<Session>, rgb: &[u8], w: usize, h: usize, block: &Block, block_lines: &[Line]) -> Result<Read, String> {
        let (mut lines, mut sure, mut n) = (Vec::new(), 0.0f32, 0u32);
        for l in block_lines {
            let (t, s) = self.line_on(model, rgb, w, h, l)?;
            if !t.trim().is_empty() {
                sure += s;
                n += 1;
            }
            lines.push(t);
        }
        let text = crate::joined(&lines, self.script);
        // (a sound is short, and on the art or far bigger than the page's letters: a thought, a narration or a long shout is none)
        let letters = text.chars().filter(|c| c.is_alphanumeric()).count();
        let short = letters <= if self.script == Script::Japanese { 6 } else { 12 };
        // (three words or more are said, not drawn: «OW! IT HURTS» in a balloon the finder missed)
        let words = text.split_whitespace().filter(|w| w.chars().any(char::is_alphabetic)).count();
        let sound = short && words < 3 && (block.big || !block.in_balloon);
        let mut thick: Vec<u32> = block_lines.iter().map(|l| if l.vertical { l.rect[2].saturating_sub(l.rect[0]) } else { l.rect[3].saturating_sub(l.rect[1]) }).collect();
        thick.sort_unstable();
        let letter = thick.get(thick.len() / 2).copied().unwrap_or(0);
        // (a cry drawn down a column, a letter a line, «A/A/A/H/!»: a shout, lettered in the shout's font)
        let column = self.script == Script::Latin && lines.iter().filter(|t| !t.trim().is_empty()).count() >= 3 && lines.iter().all(|t| t.trim().chars().count() <= 2);
        Ok(Read { rect: block.rect, in_balloon: block.in_balloon, sound, shout: (block.big || column) && !sound, text, letter, color: ink(rgb, w, h, block_lines), tilt: block_lines.first().map_or(0.0, |l| l.tilt), halo: block.halo, balloon: block.balloon, sure: if n > 0 { sure / n as f32 } else { 0.0 }, pieces: vec![] })
    }
}

/// A sound drawn a letter here and a letter there («F  S S S  S S» down a panel) comes as several reads: the pieces
/// of one sound are one entry. Pieces: sounds of three letters at most, of like size, each within a letter and a half
/// of another; never two of the same word (HA beside HA are two laughs). Read along the way they run: across when
/// they spread more across than down, else down.
fn gathered(reads: Vec<Read>) -> Vec<Read> {
    let piece = |r: &Read| {
        let n = r.text.chars().filter(|c| c.is_alphanumeric()).count();
        r.sound && ((1..=3).contains(&n) || r.text == crate::UNREAD) && !r.text.chars().any(|c| c.is_ascii_digit())
    };
    // (a letter's size: a piece's short side, by how many letters lie along its long one)
    let size = |r: &Read| ((r.rect[2] - r.rect[0]).min(r.rect[3] - r.rect[1])).max(1) as f32;
    let gap = |a: &Read, b: &Read| {
        let dx = a.rect[0].max(b.rect[0]).saturating_sub(a.rect[2].min(b.rect[2]));
        let dy = a.rect[1].max(b.rect[1]).saturating_sub(a.rect[3].min(b.rect[3]));
        dx.max(dy) as f32
    };
    let n = reads.len();
    let mut of: Vec<usize> = (0..n).collect();
    fn root(of: &mut [usize], mut i: usize) -> usize {
        while of[i] != i {
            of[i] = of[of[i]];
            i = of[i];
        }
        i
    }
    for i in 0..n {
        for j in i + 1..n {
            let (a, b) = (&reads[i], &reads[j]);
            // (pieces of a word cut across the art gather into one sound, «SHU … NK» SHUNK; each keeps its place, lettered
            // there with its part of the translation)
            if !piece(a) || !piece(b) || (a.text.chars().count() > 1 && a.text == b.text && a.text != crate::UNREAD) {
                continue;
            }
            let (sa, sb) = (size(a), size(b));
            if sa.max(sb) <= sa.min(sb) * 1.8 && gap(a, b) <= sa.min(sb) * 1.5 {
                let (ri, rj) = (root(&mut of, i), root(&mut of, j));
                of[ri] = rj;
            }
        }
    }
    let mut out: Vec<Read> = Vec::new();
    let mut done = vec![false; n];
    for i in 0..n {
        if done[i] {
            continue;
        }
        let r = root(&mut of, i);
        let mut mine: Vec<usize> = (i..n).filter(|&j| root(&mut of, j) == r).collect();
        for &j in &mine {
            done[j] = true;
        }
        if mine.len() == 1 {
            out.push(reads[i].clone());
            continue;
        }
        let mid = |j: usize| ((reads[j].rect[0] + reads[j].rect[2]) as f32 / 2.0, (reads[j].rect[1] + reads[j].rect[3]) as f32 / 2.0);
        let spread = |f: &dyn Fn(usize) -> f32| mine.iter().map(|&j| f(j)).fold(f32::MIN, f32::max) - mine.iter().map(|&j| f(j)).fold(f32::MAX, f32::min);
        let across = spread(&|j| mid(j).0) >= 0.6 * spread(&|j| mid(j).1);
        mine.sort_by(|&a, &b| if across { mid(a).0.total_cmp(&mid(b).0) } else { mid(a).1.total_cmp(&mid(b).1) });
        let rect = mine.iter().fold([u32::MAX, u32::MAX, 0, 0], |u, &j| {
            let q = reads[j].rect;
            [u[0].min(q[0]), u[1].min(q[1]), u[2].max(q[2]), u[3].max(q[3])]
        });
        let text: String = mine.iter().map(|&j| reads[j].text.replace(' ', "")).collect();
        let sure = mine.iter().map(|&j| reads[j].sure).sum::<f32>() / mine.len() as f32;
        let letter = mine.iter().map(|&j| reads[j].letter).max().unwrap_or(0);
        let color = reads[mine[0]].color;
        let count = |j: usize| reads[j].text.chars().filter(|c| c.is_alphanumeric()).count().max(1);
        // (a piece the reading couldn't make out makes the whole sound one to write by hand)
        let text = if mine.iter().any(|&j| reads[j].text == crate::UNREAD) { crate::UNREAD.to_string() } else { text };
        let pieces = mine.iter().map(|&j| (reads[j].rect, count(j))).collect();
        out.push(Read { rect, in_balloon: false, sound: true, shout: false, text, letter, color, tilt: 0.0, halo: false, balloon: None, sure, pieces });
    }
    out
}

/// The line's pixels as the model takes them: a little room around, a column turned to lie (its top to the left),
/// 48 high, planes of `(v / 255 - 0.5) / 0.5`. -> (planes, width).
/// The colour of the letters in `lines`: of the pixels in their boxes, the fifth farthest from the ground's mean (the
/// letters, not the paper or the balloon around them; a sound filled in red with a black outline comes out a dark red).
fn ink(rgb: &[u8], w: usize, h: usize, lines: &[Line]) -> [u8; 3] {
    let mut px: Vec<(u32, [u8; 3])> = Vec::new();
    for l in lines {
        let [x0, y0, x1, y1] = l.rect.map(|v| v as usize);
        for y in (y0..y1.min(h)).step_by(2) {
            for x in (x0..x1.min(w)).step_by(2) {
                let p = (y * w + x) * 3;
                let c = [rgb[p], rgb[p + 1], rgb[p + 2]];
                px.push((c[0] as u32 * 299 + c[1] as u32 * 587 + c[2] as u32 * 114, c));
            }
        }
    }
    if px.is_empty() {
        return [0, 0, 0];
    }
    px.sort_unstable_by_key(|p| p.0);
    // (the ground is what lies around the letters, a ring just outside their box: a bold letter fills its own box and
    // its middle there is ink, «K» black on the art; then the letters are what stands apart from it: on a light ground
    // its darkest fifth, on a dark one, white letters on a black title box, its lightest)
    let lum = |x: usize, y: usize| {
        let p = (y * w + x) * 3;
        rgb[p] as u32 * 299 + rgb[p + 1] as u32 * 587 + rgb[p + 2] as u32 * 114
    };
    let mut ring: Vec<u32> = Vec::new();
    for l in lines {
        let [x0, y0, x1, y1] = l.rect.map(|v| v as usize);
        let pad = ((x1 - x0).min(y1 - y0) / 6).clamp(3, 12);
        let (a0, b0, a1, b1) = (x0.saturating_sub(pad), y0.saturating_sub(pad), (x1 + pad).min(w.saturating_sub(1)), (y1 + pad).min(h.saturating_sub(1)));
        for x in (a0..=a1).step_by(2) {
            ring.push(lum(x, b0));
            ring.push(lum(x, b1));
        }
        for y in (b0..=b1).step_by(2) {
            ring.push(lum(a0, y));
            ring.push(lum(a1, y));
        }
    }
    ring.sort_unstable();
    let ground = if ring.is_empty() { px[px.len() / 2].0 } else { ring[ring.len() / 2] };
    let n5 = (px.len() / 5).max(1);
    let dark = if ground < 100_000 { &px[px.len() - n5..] } else { &px[..n5] };
    let n = dark.len() as u32;
    let sum = dark.iter().fold([0u32; 3], |a, p| [a[0] + p.1[0] as u32, a[1] + p.1[1] as u32, a[2] + p.1[2] as u32]);
    [(sum[0] / n) as u8, (sum[1] / n) as u8, (sum[2] / n) as u8]
}

fn crop(rgb: &[u8], w: usize, h: usize, line: &Line) -> (Vec<f32>, usize) {
    let [x0, y0, x1, y1] = line.rect.map(|v| v as usize);
    let thick = if line.vertical { x1 - x0 } else { y1 - y0 };
    let pad = (thick / 8).max(2);
    let (x0, y0, x1, y1) = (x0.saturating_sub(pad), y0.saturating_sub(pad), (x1 + pad).min(w), (y1 + pad).min(h));
    let (cw, ch) = ((x1 - x0).max(1), (y1 - y0).max(1));
    // the lying line's size, and where each of its pixels is on the page
    let (mut sw, mut sh) = if line.vertical { (ch, cw) } else { (cw, ch) };
    // a slanted line: the box it lies in is W = L cos t + T sin t wide and H = L sin t + T cos t high; read along it
    let t = line.tilt;
    let (cs, sn) = (t.cos(), t.sin().abs());
    if t != 0.0 && !line.vertical {
        let (bw, bh) = (cw as f32, ch as f32);
        let k = (cs * cs - sn * sn).max(0.2);
        sw = ((bw * cs - bh * sn) / k).max(bh * 0.5).round() as usize;
        sh = ((bh * cs - bw * sn) / k).max(8.0).round() as usize;
    }
    let (mx, my) = ((x0 + x1) as f32 / 2.0, (y0 + y1) as f32 / 2.0);
    let at = |sx: usize, sy: usize| -> usize {
        let (px, py) = if t != 0.0 && !line.vertical {
            // (from the middle, along the slant and across it)
            let (u, v) = (sx as f32 - sw as f32 / 2.0, sy as f32 - sh as f32 / 2.0);
            let (px, py) = (mx + u * t.cos() - v * t.sin(), my + u * t.sin() + v * t.cos());
            (px.clamp(0.0, (w - 1) as f32) as usize, py.clamp(0.0, (h - 1) as f32) as usize)
        } else if line.vertical {
            // (turned a quarter against the clock: the column's top is the line's left)
            (x1 - 1 - sy.min(cw - 1), y0 + sx.min(ch - 1))
        } else {
            (x0 + sx.min(cw - 1), y0 + sy.min(ch - 1))
        };
        (py.min(h - 1) * w + px.min(w - 1)) * 3
    };
    let lw = ((sw * HEIGHT) as f32 / sh as f32).round().clamp(16.0, WIDEST as f32) as usize;
    let mut out = vec![0f32; 3 * HEIGHT * lw];
    let (fx, fy) = (sw as f32 / lw as f32, sh as f32 / HEIGHT as f32);
    for y in 0..HEIGHT {
        let v = ((y as f32 + 0.5) * fy - 0.5).max(0.0);
        let (ya, ty) = (v as usize, v.fract());
        let yb = (ya + 1).min(sh - 1);
        for x in 0..lw {
            let u = ((x as f32 + 0.5) * fx - 0.5).max(0.0);
            let (xa, tx) = (u as usize, u.fract());
            let xb = (xa + 1).min(sw - 1);
            let (p00, p01, p10, p11) = (at(xa, ya), at(xb, ya), at(xa, yb), at(xb, yb));
            for c in 0..3 {
                let top = rgb[p00 + c] as f32 * (1.0 - tx) + rgb[p01 + c] as f32 * tx;
                let bot = rgb[p10 + c] as f32 * (1.0 - tx) + rgb[p11 + c] as f32 * tx;
                out[c * HEIGHT * lw + y * lw + x] = ((top * (1.0 - ty) + bot * ty) / 255.0 - 0.5) / 0.5;
            }
        }
    }
    (out, lw)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(rect: [u32; 4], text: &str, sound: bool) -> Read {
        Read { rect, in_balloon: !sound, sound, shout: false, text: text.into(), letter: 0, color: [0, 0, 0], tilt: 0.0, halo: false, balloon: None, sure: 0.9, pieces: vec![] }
    }

    #[test]
    fn a_sounds_pieces_are_one_entry() {
        // down a panel: F, then SSS, then S S; a laugh beside a laugh stays two; a balloon's word is no piece
        let got = gathered(vec![
            r([100, 500, 160, 590], "SSS", true),
            r([100, 100, 160, 190], "F", true),
            r([100, 250, 160, 340], "S S", true),
            r([100, 380, 160, 470], "S", true),
            r([600, 100, 660, 150], "HA", true),
            r([680, 100, 740, 150], "HA", true),
            r([900, 100, 960, 150], "NO", false),
        ]);
        let texts: Vec<&str> = got.iter().map(|x| x.text.as_str()).collect();
        assert_eq!(texts, vec!["FSSSSSS", "HA", "HA", "NO"]);
        assert_eq!(got[0].rect, [100, 100, 160, 590]);
        // across: letters left to right
        let row = gathered(vec![r([300, 100, 360, 170], "O", true), r([100, 100, 160, 170], "B", true), r([200, 100, 260, 170], "O", true), r([400, 100, 460, 170], "M", true)]);
        assert_eq!(row[0].text, "BOOM");
    }
}
