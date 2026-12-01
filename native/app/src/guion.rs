//! The page's guion as the Texto steps edit it (web/guion.js, the server's script.rs): entries apart by blank lines,
//! `TAG:` first (none: TEXTO), the lines of an entry kept, `#` and `//` comments. The text is the only list of entries there is:
//! here they are read from it with where each sits in it, so the editor draws each tag word in its tag's look, the
//! placed entries muted and the notes dimmed, and the caret's entry is known. No drawing here.

use std::collections::HashMap;
use std::ops::Range;

use crate::api::Tag;

/// A tag's name as matched: case and accents ignored, spaces squeezed (NARRACION = Narración).
pub fn norm_tag(n: &str) -> String {
    let plain: String = n
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'ä' | 'â' | 'Á' | 'À' | 'Ä' | 'Â' => 'A',
            'é' | 'è' | 'ë' | 'ê' | 'É' | 'È' | 'Ë' | 'Ê' => 'E',
            'í' | 'ì' | 'ï' | 'î' | 'Í' | 'Ì' | 'Ï' | 'Î' => 'I',
            'ó' | 'ò' | 'ö' | 'ô' | 'Ó' | 'Ò' | 'Ö' | 'Ô' => 'O',
            'ú' | 'ù' | 'ü' | 'û' | 'Ú' | 'Ù' | 'Ü' | 'Û' => 'U',
            'ñ' | 'Ñ' => 'N',
            c => c,
        })
        .flat_map(char::to_uppercase)
        .collect();
    plain.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A tag's name as shown to the person: its Spanish accents back on a name stored without them (NARRACION is shown
/// NARRACIÓN, TITULO TÍTULO), the stored name untouched. A word that already has an accent, or isn't known, stays.
pub fn tag_shown(n: &str) -> String {
    const WORDS: [(&str, &str); 15] = [
        ("TITULO", "TÍTULO"),
        ("SUBTITULO", "SUBTÍTULO"),
        ("MUSICA", "MÚSICA"),
        ("TELEFONO", "TELÉFONO"),
        ("PAGINA", "PÁGINA"),
        ("CAPITULO", "CAPÍTULO"),
        ("SIMBOLO", "SÍMBOLO"),
        ("ENFASIS", "ÉNFASIS"),
        ("DIALOGO", "DIÁLOGO"),
        ("CRONICA", "CRÓNICA"),
        ("LAPIDA", "LÁPIDA"),
        ("ROTULO", "RÓTULO"),
        ("ATRAS", "ATRÁS"),
        ("AQUI", "AQUÍ"),
        ("MAS", "MÁS"),
    ];
    let word = |w: &str| -> String {
        if let Some((_, to)) = WORDS.iter().find(|(from, _)| *from == w) {
            return (*to).to_string();
        }
        // (-CION and -SION are always -CIÓN and -SIÓN in Spanish: NARRACION, CANCION, EXPLICACION, TELEVISION)
        for (end, to) in [("CION", "CIÓN"), ("SION", "SIÓN")] {
            if w.len() > end.len() && w.ends_with(end) {
                return format!("{}{to}", &w[..w.len() - end.len()]);
            }
        }
        w.to_string()
    };
    let mut out = String::with_capacity(n.len() + 2);
    let mut cur = String::new();
    for c in n.chars() {
        if c.is_ascii_uppercase() {
            cur.push(c);
        } else {
            out.push_str(&word(&cur));
            cur.clear();
            out.push(c);
        }
    }
    out.push_str(&word(&cur));
    out
}

/// One entry of the guion and where it sits in the text (byte offsets): `start..end` the entry (its last character
/// included), `tag` its tag's range (None: TEXTO, untagged), `text` its words as pasted (lines trimmed, the tag out).
#[derive(Debug, Clone, PartialEq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
    pub tag_name: String,
    pub tag: Option<Range<usize>>,
    pub text_start: usize,
    pub text: String,
    /// A tag in capitals the work has no style for.
    pub unknown: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Spans {
    pub entries: Vec<Span>,
    /// `##` notes' ranges.
    pub notes: Vec<Range<usize>>,
    /// Tags with no words yet (still drawn in their look).
    pub bare: Vec<Range<usize>>,
}

/// A page mark (`página 3`, `p12:`) ends an entry.
fn page_mark(line: &str) -> bool {
    let l = line.to_lowercase();
    ["página", "pagina", "pág.", "pag.", "pág", "pag", "page", "pg.", "pg", "p"].iter().filter_map(|w| l.strip_prefix(w)).any(|rest| {
        let rest = rest.trim_start().trim_end_matches([':', '.', '-']);
        !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit())
    })
}

/// A tag's name (script.rs tag_of): up to 40 characters, of letters, digits and spaces, at least one letter ("12: 30" is a
/// time). Its words are counted apart.
pub fn tag_name_ok(name: &str) -> bool {
    name.chars().count() <= 40 && name.chars().any(char::is_alphabetic) && name.chars().all(|c| c.is_alphabetic() || c.is_ascii_digit() || c == ' ')
}

/// A comment line (already trimmed): never an entry, never lettered.
fn is_comment(line: &str) -> bool {
    line.starts_with('#') || line.starts_with("//")
}

/// A line's words: `\\#` and `\\//` at its start are the literal characters.
fn unescaped(line: &str) -> String {
    match line.strip_prefix('\\') {
        Some(rest) if rest.starts_with('#') || rest.starts_with("//") => rest.to_string(),
        _ => line.to_string(),
    }
}

/// `TAG:` at the start of a line: the tag's name and its length in the line, and where the words start after it.
fn tag_at(line: &str) -> Option<(&str, usize, usize)> {
    let colon = line.find(':')?;
    let name = line[..colon].trim_end();
    if !tag_name_ok(name) {
        return None;
    }
    let after = colon + 1;
    let words = after + (line[after..].len() - line[after..].trim_start().len());
    Some((name, name.len(), words))
}

/// The guion's entries with where they sit (`tags`: the work's tag names). The server's entries are these in the same
/// order.
pub fn spans(text: &str, tags: &[String]) -> Spans {
    let known: Vec<String> = tags.iter().map(|t| norm_tag(t)).collect();
    let mut out = Spans::default();
    let mut cur: Option<(Span, Vec<String>)> = None;
    let end = |cur: &mut Option<(Span, Vec<String>)>, out: &mut Spans| {
        if let Some((mut s, lines)) = cur.take() {
            if lines.is_empty() {
                if let Some(t) = s.tag.clone() {
                    out.bare.push(t);
                }
            } else {
                s.text = lines.join("\n");
                out.entries.push(s);
            }
        }
    };
    let mut off = 0;
    for raw in text.split('\n') {
        let line = raw.trim();
        let lead = off + raw.len() - raw.trim_start().len();
        let last = off + raw.trim_end().len();
        if line.is_empty() || page_mark(line) {
            end(&mut cur, &mut out);
        } else if is_comment(line) {
            // (in the middle of an entry it is skipped: adding one never splits it)
            out.notes.push(lead..last);
        } else if let Some((s, lines)) = cur.as_mut() {
            lines.push(unescaped(line));
            s.end = last;
        } else {
            let mut s = Span { start: lead, end: last, tag_name: "TEXTO".into(), tag: None, text_start: lead, text: String::new(), unknown: false };
            let mut lines = vec![];
            let tagged = tag_at(line).filter(|(name, _, _)| {
                let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
                // (a name no tag has yet: only in capitals and with no digit; "Capítulo 3: el regreso" is a line of text)
                name.split(' ').count() <= 3 && (known.contains(&norm_tag(&name)) || (name == name.to_uppercase() && !name.chars().any(|c| c.is_ascii_digit())))
            });
            match tagged {
                Some((name, len, words)) => {
                    s.tag_name = name.split_whitespace().collect::<Vec<_>>().join(" ");
                    s.tag = Some(lead..lead + len);
                    s.text_start = lead + words;
                    s.unknown = !known.contains(&norm_tag(name));
                    if words < line.len() {
                        lines.push(unescaped(&line[words..]));
                    }
                }
                None => lines.push(unescaped(line)),
            }
            cur = Some((s, lines));
        }
        off += raw.len() + 1;
    }
    end(&mut cur, &mut out);
    out
}

/// The entry the caret at `pos` is on (from its first character to just after its last).
pub fn entry_at(s: &Spans, pos: usize) -> Option<usize> {
    s.entries.iter().position(|e| pos >= e.start && pos <= e.end)
}

/// Entries written back as a guion: each `TAG: words` (TEXTO too, so it reads the same to anyone), its lines kept,
/// a blank line between entries.
pub fn write(entries: &[(String, String)]) -> String {
    entries.iter().map(|(tag, text)| format!("{tag}: {text}")).collect::<Vec<_>>().join("\n\n")
}

/// Enlazar en orden: the unplaced entries (their places) take the free texts in the page's reading order, one by one;
/// -> the pairs, and how many of each stayed out.
pub fn in_order<'a>(unplaced: &[usize], free: &'a [String]) -> (Vec<(usize, &'a str)>, usize, usize) {
    let pairs: Vec<(usize, &str)> = unplaced.iter().copied().zip(free.iter().map(String::as_str)).collect();
    let n = pairs.len();
    (pairs, unplaced.len() - n, free.len() - n)
}

/// What Enter does in the guion: `insert` at the caret (over what is selected; empty and a selection: it goes), then the
/// caret at `caret` if it isn't right after them.
#[derive(Debug, Clone, PartialEq)]
pub struct EnterKey {
    pub insert: &'static str,
    pub caret: Option<usize>,
}

/// Enter or Shift+Enter with `sel` selected (byte offsets; the caret: empty). Enter starts the next entry: a blank line,
/// the caret on the first character after it; one is there already: the caret goes past it. Shift+Enter: one line break.
/// Never three newlines in a row.
pub fn enter_key(text: &str, sel: Range<usize>, shift: bool) -> EnterKey {
    let space = |c: char| c == ' ' || c == '\t' || c == '\n';
    let before = &text[..sel.start];
    let after = &text[sel.end..];
    let lead = before.len() - before.trim_end_matches(space).len();
    let trail = after.len() - after.trim_start_matches(space).len();
    let breaks = before[before.len() - lead..].matches('\n').count() + after[..trail].matches('\n').count();
    // (the start of the text is as good as a blank line above)
    let top = lead == before.len();
    let insert = match (shift, breaks) {
        (true, 0 | 1) if !top => "\n",
        (false, 0) if !top => "\n\n",
        (false, 1) if !top => "\n",
        _ => "",
    };
    // (where the caret is after the blank line, when text follows it)
    let caret = (!shift && trail > 0).then(|| sel.start + insert.len() + trail);
    EnterKey { insert, caret }
}

/// What a part of the editor's text looks like.
#[derive(Debug, Clone, PartialEq)]
pub enum Look {
    Plain,
    /// A tag word in its tag's look (the index in the work's tags).
    Tag(usize),
    /// A tag the work has no style for.
    Unknown,
    /// The words of an entry placed on the page.
    Placed,
    Note,
}

/// The text cut into its looks, in order and covering it whole (`placed`: the entries placed on the page).
pub fn looks(text: &str, s: &Spans, tags: &[Tag], placed: &[bool]) -> Vec<(Range<usize>, Look)> {
    let tag_look = |name: &str| tags.iter().position(|t| norm_tag(&t.name) == norm_tag(name)).map(Look::Tag).unwrap_or(Look::Unknown);
    let mut marks: Vec<(Range<usize>, Look)> = s.notes.iter().map(|r| (r.clone(), Look::Note)).collect();
    for (k, e) in s.entries.iter().enumerate() {
        if let Some(t) = &e.tag {
            marks.push((t.clone(), tag_look(&e.tag_name)));
        }
        if placed.get(k).copied().unwrap_or(false) {
            // (a comment between its lines keeps its own look)
            let mut at = e.text_start;
            for n in s.notes.iter().filter(|n| n.start >= e.text_start && n.end <= e.end) {
                marks.push((at..n.start, Look::Placed));
                at = n.end;
            }
            marks.push((at..e.end, Look::Placed));
        }
    }
    for t in &s.bare {
        marks.push((t.clone(), tag_look(&text[t.clone()])));
    }
    marks.sort_by_key(|(r, _)| r.start);
    let mut out = vec![];
    let mut pos = 0;
    for (r, l) in marks {
        if r.start < pos || r.end > text.len() {
            continue;
        }
        if r.start > pos {
            out.push((pos..r.start, Look::Plain));
        }
        pos = r.end;
        out.push((r, l));
    }
    if pos < text.len() {
        out.push((pos..text.len(), Look::Plain));
    }
    out
}

/// Where the caret goes when the text changes under it (someone else's edit): on the same character, the common start
/// and end of both texts telling what moved (byte offsets, kept on character boundaries).
pub fn keep_cursor(before: &str, after: &str, pos: usize) -> usize {
    if before == after {
        return pos;
    }
    let (b, a) = (before.as_bytes(), after.as_bytes());
    let n = b.len().min(a.len());
    let mut head = 0;
    while head < n && b[head] == a[head] {
        head += 1;
    }
    let mut tail = 0;
    while tail < n - head && b[b.len() - 1 - tail] == a[a.len() - 1 - tail] {
        tail += 1;
    }
    let at = if pos <= head {
        pos
    } else if pos >= b.len() - tail {
        pos + a.len() - b.len()
    } else {
        a.len() - tail
    };
    let mut at = at.min(after.len());
    while !after.is_char_boundary(at) {
        at -= 1;
    }
    at
}

/// How many cut entries' pins wait for their words to be pasted again.
const CUT_KEPT: usize = 20;

/// A pin where it sits in the text: the byte its entry's words started at when it was given, and the item. It moves with
/// the text around it, so it stays with its entry's first words while the entry is typed in, split or joined.
pub type Pin = (usize, u64);

/// The pins of the entries of `text` as the server says them (one per entry, in order, none for an unpinned one), each at
/// its entry's words.
pub fn pins_at(s: &Spans, pins: &[Option<u64>]) -> Vec<Pin> {
    s.entries.iter().zip(pins).filter_map(|(e, p)| p.map(|n| (e.text_start, n))).collect()
}

/// Each entry's pin (none for one with no pin in it; two in one entry, the first's).
pub fn entry_pins(s: &Spans, at: &[Pin]) -> Vec<Option<u64>> {
    let mut out = vec![None; s.entries.len()];
    for (p, n) in at {
        if let Some(j) = s.entries.iter().position(|x| *p >= x.start && *p <= x.end)
            && out[j].is_none()
        {
            out[j] = Some(*n);
        }
    }
    out
}

/// The pins of `before` once it is edited into `after`. Each moves with what is typed before it (a tag, a new entry ended
/// by Enter before it) and stays when its own entry's words change. An entry taken out whole takes its pin along, into
/// `cut` (its words and pin): the same words pasted again get it back; pasted words otherwise come with none.
pub fn repin(before: &str, after: &str, tags: &[String], at: &[Pin], cut: &mut Vec<(String, u64)>) -> Vec<Pin> {
    if before == after {
        return at.to_vec();
    }
    let (sb, sa) = (spans(before, tags), spans(after, tags));
    let (b, a) = (before.as_bytes(), after.as_bytes());
    let n = b.len().min(a.len());
    let mut head = 0;
    while head < n && b[head] == a[head] {
        head += 1;
    }
    let mut tail = 0;
    while tail < n - head && b[b.len() - 1 - tail] == a[a.len() - 1 - tail] {
        tail += 1;
    }
    // (what changed: before[head..gone_end] became after[head..new_end])
    let (gone_end, new_end) = (b.len() - tail, a.len() - tail);
    let mut out: Vec<Pin> = vec![];
    for (p, pin) in at {
        let p = *p;
        let own = sb.entries.iter().find(|x| p >= x.start && p <= x.end);
        let moved = if p < head {
            Some(p)
        } else if p >= gone_end && (p > head || gone_end == head) {
            // (after what changed, or right where something was only typed: it moves with it)
            Some(p + new_end - gone_end)
        } else if own.is_none_or(|x| x.start >= head && x.end <= gone_end) {
            // (its entry taken out or typed over whole)
            None
        } else {
            Some(new_end)
        };
        // (in an entry, or only spaces before one)
        let lands = moved.and_then(|q| {
            sa.entries
                .iter()
                .find(|x| q >= x.start && q <= x.end)
                .map(|_| q)
                .or_else(|| sa.entries.iter().find(|x| x.start >= q && after[q..x.start].trim().is_empty()).map(|x| x.text_start))
        });
        match lands {
            Some(q) => out.push((q, *pin)),
            None => {
                if let Some(x) = own {
                    cut.retain(|(w, _)| *w != x.text);
                    cut.push((x.text.clone(), *pin));
                }
            }
        }
    }
    // (an entry taken out and pasted again: its words bring its pin, once)
    let have = entry_pins(&sa, &out);
    for (j, x) in sa.entries.iter().enumerate() {
        if have[j].is_none()
            && !sb.entries.iter().any(|y| y.text == x.text)
            && let Some(k) = cut.iter().position(|(w, _)| *w == x.text)
        {
            out.push((x.text_start, cut.remove(k).1));
        }
    }
    if cut.len() > CUT_KEPT {
        cut.drain(..cut.len() - CUT_KEPT);
    }
    out
}

/// A colour of the work's (`#rgb`, `#rrggbb`) as RGB.
pub fn rgb(c: &str) -> Option<[u8; 3]> {
    let h = c.trim().trim_start_matches('#');
    let h: String = if h.len() == 3 { h.chars().flat_map(|c| [c, c]).collect() } else { h.to_string() };
    if h.len() != 6 {
        return None;
    }
    let v = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
    Some([v(0)?, v(2)?, v(4)?])
}

/// A colour's lightness, 0 (black) to 1 (white): sRGB luminance.
pub fn lightness(c: &str) -> f32 {
    let Some(rgb) = rgb(c) else { return 0.0 };
    let lin = |v: u8| {
        let v = v as f32 / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * lin(rgb[0]) + 0.7152 * lin(rgb[1]) + 0.0722 * lin(rgb[2])
}

/// A tag word needs the page's paper behind it to be read on the dark editor: dark ink without a light outline.
pub fn needs_paper(t: &Tag) -> bool {
    let c = if t.color.is_empty() { "#000" } else { t.color.as_str() };
    lightness(c) < 0.2 && !(t.stroke.width > 0.0 && lightness(if t.stroke.color.is_empty() { "#fff" } else { &t.stroke.color }) > 0.5)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_are_shown_with_their_accents() {
        for (stored, shown) in [
            ("NARRACION", "NARRACIÓN"),
            ("TITULO", "TÍTULO"),
            ("PENSAMIENTO", "PENSAMIENTO"),
            ("CANCION 2", "CANCIÓN 2"),
            ("TEXTO", "TEXTO"),
            ("NARRACIÓN", "NARRACIÓN"),
            ("Narracion", "Narracion"),
            ("TITULO_GRANDE", "TÍTULO_GRANDE"),
            ("SFX", "SFX"),
            ("", ""),
        ] {
            assert_eq!(tag_shown(stored), shown, "{stored}");
            assert_eq!(norm_tag(&tag_shown(stored)), norm_tag(stored), "the same tag");
        }
    }

    #[test]
    fn tags_with_digits_only_when_they_exist() {
        let read = |text: &str, tags: &[&str]| {
            let tags: Vec<String> = tags.iter().map(|t| t.to_string()).collect();
            let s = spans(text, &tags);
            let e = &s.entries[0];
            (e.tag_name.clone(), e.text.clone(), e.unknown)
        };
        assert_eq!(read("SFX1: bam", &["SFX1"]), ("SFX1".into(), "bam".into(), false));
        assert_eq!(read("SFX 1: bam", &["SFX 1"]), ("SFX 1".into(), "bam".into(), false));
        assert_eq!(read("sfx  1: bam", &["SFX 1"]).1, "bam", "as any tag, whatever its case and spaces");
        // (the same words with no such tag stay as today)
        for line in ["A las 12: nos vemos", "Capítulo 3: el regreso", "CAPÍTULO 3: EL REGRESO", "A LAS 12: NOS VEMOS", "SFX1: bam", "12: 30"] {
            assert_eq!(read(line, &["GRITO"]), ("TEXTO".into(), line.into(), false), "{line}");
        }
        assert_eq!(read("12: 30", &["12"]).0, "TEXTO", "a name of digits alone is no tag");
        assert_eq!(read("GRITO: ey", &["NARRACION"]), ("GRITO".into(), "ey".into(), true), "a new tag in capitals, as today");
    }

    fn names() -> Vec<String> {
        ["TEXTO", "GRITO", "NARRACION", "PENSAMIENTO"].map(String::from).to_vec()
    }

    #[test]
    fn entries_with_tags_untagged_and_line_breaks() {
        let t = "GRITO: ¡Oye!\n\nNARRACION: Entonces él se alejó...\n\ny así ocurrió\n\nNarración: Él nunca pensó...\nque todo terminaría así...\n## una nota\n\nSFX: ¡Bam!";
        let s = spans(t, &names());
        let got: Vec<(&str, &str, bool)> = s.entries.iter().map(|e| (e.tag_name.as_str(), e.text.as_str(), e.unknown)).collect();
        assert_eq!(
            got,
            [
                ("GRITO", "¡Oye!", false),
                ("NARRACION", "Entonces él se alejó...", false),
                ("TEXTO", "y así ocurrió", false),
                ("Narración", "Él nunca pensó...\nque todo terminaría así...", false),
                ("SFX", "¡Bam!", true),
            ]
        );
        assert_eq!(&t[s.notes[0].clone()], "## una nota");
        // (the tag's word and the words' start, in the text)
        let e = &s.entries[3];
        assert_eq!(&t[e.tag.clone().unwrap()], "Narración");
        assert_eq!(&t[e.text_start..e.end], "Él nunca pensó...\nque todo terminaría así...");
        // (a lowercase word before a colon is words, not a tag)
        let s = spans("dijo: hola", &names());
        assert_eq!((s.entries[0].tag_name.as_str(), s.entries[0].text.as_str()), ("TEXTO", "dijo: hola"));
        // (a page mark ends an entry; a tag alone is no entry yet)
        let s = spans("GRITO: uno\npágina 2\ndos\n\nTEXTO:", &names());
        assert_eq!(s.entries.iter().map(|e| e.text.as_str()).collect::<Vec<_>>(), ["uno", "dos"]);
        assert_eq!(s.bare.len(), 1);
    }

    #[test]
    fn written_and_read_back_the_same() {
        let entries: Vec<(String, String)> = [
            ("GRITO", "¡Oye!"),
            ("TEXTO", "y así ocurrió"),
            ("NARRACION", "Él nunca pensó...\nque todo terminaría así..."),
            ("PENSAMIENTO", "¿Y ahora:\nqué?"),
        ]
        .iter()
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect();
        let text = write(&entries);
        assert_eq!(text, "GRITO: ¡Oye!\n\nTEXTO: y así ocurrió\n\nNARRACION: Él nunca pensó...\nque todo terminaría así...\n\nPENSAMIENTO: ¿Y ahora:\nqué?");
        let back: Vec<(String, String)> = spans(&text, &names()).entries.into_iter().map(|e| (e.tag_name, e.text)).collect();
        assert_eq!(back, entries);
        // (untagged reads as TEXTO, and writes back tagged: the same entries)
        let back: Vec<(String, String)> = spans("hola\nmundo\n\n\n\nGRITO:   ¡ya!", &names()).entries.into_iter().map(|e| (e.tag_name, e.text)).collect();
        assert_eq!(write(&back), "TEXTO: hola\nmundo\n\nGRITO: ¡ya!");
    }

    #[test]
    fn looks_cover_the_text_in_order() {
        let tags: Vec<Tag> = names().into_iter().map(|name| Tag { name, ..Tag::default() }).collect();
        let t = "GRITO: ¡Oye!\n\nhola\n## nota\n\nOTRA: x";
        let s = spans(t, &names());
        let l = looks(t, &s, &tags, &[true, false, false]);
        let parts: Vec<(&str, &Look)> = l.iter().map(|(r, k)| (&t[r.clone()], k)).collect();
        assert_eq!(
            parts,
            [
                ("GRITO", &Look::Tag(1)),
                (": ", &Look::Plain),
                ("¡Oye!", &Look::Placed),
                ("\n\nhola\n", &Look::Plain),
                ("## nota", &Look::Note),
                ("\n\n", &Look::Plain),
                ("OTRA", &Look::Unknown),
                (": x", &Look::Plain),
            ]
        );
        assert_eq!(entry_at(&s, t.find("hola").unwrap() + 2), Some(1));
        assert_eq!(entry_at(&s, t.find("\n\nhola").unwrap() + 1), None);
    }

    #[test]
    fn the_cursor_stays_on_its_character() {
        let (a, b) = ("GRITO: hola\n\nTEXTO: adiós", "GRITO: hola, ¿qué tal?\n\nTEXTO: adiós");
        let at = a.find("adiós").unwrap();
        assert_eq!(keep_cursor(a, b, at), b.find("adiós").unwrap());
        assert_eq!(keep_cursor(a, b, 3), 3);
        assert_eq!(keep_cursor(a, a, 5), 5);
        assert!(b.is_char_boundary(keep_cursor("ñ", "ññ", 2)));
    }

    #[test]
    fn in_order_links_as_many_as_there_are() {
        let free: Vec<String> = ["a", "b"].map(String::from).to_vec();
        assert_eq!(in_order(&[1, 3], &free), (vec![(1, "a"), (3, "b")], 0, 0));
        assert_eq!(in_order(&[1, 3, 4], &free), (vec![(1, "a"), (3, "b")], 1, 0));
        assert_eq!(in_order(&[4], &free), (vec![(4, "a")], 0, 1));
    }

    fn entries_of(t: &str) -> Vec<String> {
        spans(t, &names()).entries.into_iter().map(|e| e.text).collect()
    }

    #[test]
    fn a_hash_or_two_slashes_start_a_comment() {
        for t in ["# ojo\n\nhola", "   // ojo\n\nhola", "## ojo\n\nhola"] {
            let s = spans(t, &names());
            assert_eq!(entries_of(t), ["hola"], "{t}");
            assert_eq!(&t[s.notes[0].clone()], t.lines().next().unwrap().trim());
        }
    }

    #[test]
    fn a_comment_inside_an_entry_doesnt_split_it_and_keeps_its_look() {
        let t = "uno\n# ojo\ndos";
        let s = spans(t, &names());
        assert_eq!(entries_of(t), ["uno\ndos"]);
        let tags: Vec<Tag> = names().into_iter().map(|name| Tag { name, ..Tag::default() }).collect();
        let l = looks(t, &s, &tags, &[true]);
        let parts: Vec<(&str, &Look)> = l.iter().map(|(r, k)| (&t[r.clone()], k)).collect();
        assert_eq!(parts, [("uno\n", &Look::Placed), ("# ojo", &Look::Note), ("\ndos", &Look::Placed)]);
    }

    #[test]
    fn a_tag_makes_it_words() {
        assert_eq!(entries_of("GRITO: #1 en ventas"), ["#1 en ventas"]);
    }

    #[test]
    fn symbols_are_a_comment_unless_escaped() {
        assert!(entries_of("#@$%!").is_empty());
        assert_eq!(entries_of("\\#@$%!"), ["#@$%!"]);
        assert_eq!(entries_of("\\// no\n\\#2"), ["// no\n#2"]);
        assert_eq!(entries_of("GRITO: \\#1"), ["#1"]);
    }

    /// The server's parser and this one on the shared cases.
    #[test]
    fn the_shared_cases() {
        let v: serde_json::Value = serde_json::from_str(include_str!("../testdata/script_cases.json")).unwrap();
        for c in v["cases"].as_array().unwrap() {
            let tags: Vec<String> = serde_json::from_value(c["tags"].clone()).unwrap();
            let got: Vec<serde_json::Value> =
                spans(c["text"].as_str().unwrap(), &tags).entries.into_iter().map(|e| serde_json::json!([norm_tag(&e.tag_name), e.text])).collect();
            let want: Vec<serde_json::Value> = c["entries"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|e| e[2] == false)
                .map(|e| serde_json::json!([norm_tag(e[0].as_str().unwrap()), e[1]]))
                .collect();
            assert_eq!(got, want, "{}", c["name"]);
        }
    }

    #[test]
    fn a_number_and_a_bar_are_words() {
        let t = "7| GRITO: ¡Oye!";
        let s = spans(t, &names());
        assert_eq!((s.entries[0].tag_name.as_str(), s.entries[0].text.as_str()), ("TEXTO", "7| GRITO: ¡Oye!"));
    }

    /// `before` edited into `after`, with `pins` for `before`'s entries: the pins `after`'s entries have (and what `cut` keeps).
    fn edit(before: &str, after: &str, pins: &[Option<u64>], cut: &mut Vec<(String, u64)>) -> Vec<Option<u64>> {
        let at = repin(before, after, &names(), &pins_at(&spans(before, &names()), pins), cut);
        entry_pins(&spans(after, &names()), &at)
    }

    #[test]
    fn typing_in_an_entry_keeps_its_pin() {
        let mut cut = vec![];
        let t = "GRITO: ¡Oye!\n\nhola\n\nadiós";
        // (inside, at its end, at its start, its tag changed, a line added)
        assert_eq!(edit(t, "GRITO: ¡Oye, tú!\n\nhola\n\nadiós", &[Some(3), None, Some(5)], &mut cut), [Some(3), None, Some(5)]);
        assert_eq!(edit(t, "GRITO: ¡Oye!\n\nhola\n\nadiós amigo", &[Some(3), None, Some(5)], &mut cut), [Some(3), None, Some(5)]);
        assert_eq!(edit(t, "GRITO: ¡Oye!\n\nhola\n\n¡adiós", &[Some(3), None, Some(5)], &mut cut), [Some(3), None, Some(5)]);
        assert_eq!(edit(t, "TEXTO: ¡Oye!\n\nhola\n\nadiós", &[Some(3), None, Some(5)], &mut cut), [Some(3), None, Some(5)]);
        assert_eq!(edit(t, "GRITO: ¡Oye!\notra línea\n\nhola\n\nadiós", &[Some(3), None, Some(5)], &mut cut), [Some(3), None, Some(5)]);
        // (its first word replaced by a selection typed over)
        assert_eq!(edit("hola amigo\n\nb", "chau amigo\n\nb", &[Some(1), Some(2)], &mut cut), [Some(1), Some(2)]);
        assert!(cut.is_empty());
    }

    #[test]
    fn a_new_entry_between_two_pinned_ones_has_none() {
        let mut cut = vec![];
        let pins = [Some(3), Some(4)];
        // (Enter at the first one's end makes the blank line; typed in it, then the blank line after it)
        assert_eq!(edit("uno\n\ndos", "uno\n\nnueva\n\ndos", &pins, &mut cut), [Some(3), None, Some(4)]);
        // (the way the editor does it: Enter at the end of "uno" puts the caret at the start of "dos", the words go
        // there, then Enter splits them off)
        let mut t = "uno\n\ndos".to_string();
        let mut at = pins_at(&spans(&t, &names()), &pins);
        for next in ["uno\n\nndos", "uno\n\nnudos", "uno\n\nnuevados", "uno\n\nnueva\n\ndos"] {
            at = repin(&t, next, &names(), &at, &mut cut);
            t = next.to_string();
            assert_eq!(entry_pins(&spans(&t, &names()), &at)[0], Some(3), "{t}");
        }
        assert_eq!(entry_pins(&spans(&t, &names()), &at), [Some(3), None, Some(4)]);
        // (in one paste of several)
        assert_eq!(edit("uno\n\ndos", "uno\n\na\n\nb\n\ndos", &pins, &mut cut), [Some(3), None, None, Some(4)]);
        assert!(cut.is_empty());
    }

    #[test]
    fn a_deleted_entry_takes_its_pin_along() {
        let mut cut = vec![];
        let pins = [Some(1), Some(2), Some(3)];
        assert_eq!(edit("a\n\nb\n\nc", "a\n\nc", &pins, &mut cut), [Some(1), Some(3)]);
        assert_eq!(cut, [("b".to_string(), 2)]);
        // (the first, the last, all of them)
        let mut cut = vec![];
        assert_eq!(edit("a\n\nb\n\nc", "b\n\nc", &pins, &mut cut), [Some(2), Some(3)]);
        assert_eq!(edit("a\n\nb\n\nc", "a\n\nb", &pins, &mut cut), [Some(1), Some(2)]);
        assert!(edit("a\n\nb\n\nc", "", &pins, &mut cut).is_empty());
        // (two joined by taking the blank line out: the first's pin)
        assert_eq!(edit("a\n\nb", "a\nb", &[Some(1), Some(2)], &mut cut), [Some(1)]);
    }

    #[test]
    fn pasted_entries_come_unpinned_and_moved_ones_keep_theirs() {
        let mut cut = vec![];
        // (pasted over everything: what was there goes)
        assert_eq!(edit("a\n\nb", "x\n\ny", &[Some(1), Some(2)], &mut cut), [None, None]);
        // (cut from one place and pasted in another: its pin goes with it)
        let mut cut = vec![];
        let p = edit("a\n\nb\n\nc", "b\n\nc", &[Some(1), Some(2), Some(3)], &mut cut);
        assert_eq!(p, [Some(2), Some(3)]);
        assert_eq!(edit("b\n\nc", "b\n\nc\n\na", &p, &mut cut), [Some(2), Some(3), Some(1)]);
        assert!(cut.is_empty());
        // (the same words pasted twice: once)
        let mut cut = vec![("a".to_string(), 1)];
        assert_eq!(edit("b", "a\n\nb", &[Some(2)], &mut cut), [Some(1), Some(2)]);
        assert_eq!(edit("a\n\nb", "a\n\nb\n\na", &[Some(1), Some(2)], &mut cut), [Some(1), Some(2), None]);
    }

    #[test]
    fn enter_starts_the_next_entry() {
        let e = |t: &str, a: usize, b: usize, shift: bool| {
            let k = enter_key(t, a..b, shift);
            (k.insert, k.caret)
        };
        // (at an entry's end, nothing after it)
        assert_eq!(e("uno", 3, 3, false), ("\n\n", None));
        // (a blank line next: the next entry's start, no third newline)
        assert_eq!(e("uno\n\ndos", 3, 3, false), ("", Some(5)));
        assert_eq!(e("uno\n\n", 3, 3, false), ("", Some(5)));
        // (one break next or before: it makes the blank line)
        assert_eq!(e("uno\ndos", 3, 3, false), ("\n", Some(5)));
        assert_eq!(e("uno\ndos", 4, 4, false), ("\n", None));
        // (in the middle: two)
        assert_eq!(e("uno dos", 3, 3, false), ("\n\n", Some(6)));
        // (the empty last line, the empty box, an entry's start: nothing more)
        assert_eq!(e("uno\n\n", 5, 5, false), ("", None));
        assert_eq!(e("", 0, 0, false), ("", None));
        assert_eq!(e("uno\n\ndos", 5, 5, false), ("", None));
        // (a selection is replaced)
        assert_eq!(e("uno dos tres", 3, 7, false), ("\n\n", Some(6)));
        // (Shift+Enter: one break, never a third)
        assert_eq!(e("uno", 3, 3, true), ("\n", None));
        assert_eq!(e("uno\ndos", 4, 4, true), ("\n", None));
        assert_eq!(e("uno\n\ndos", 3, 3, true), ("", None));
    }

    #[test]
    fn tags_and_colours() {
        assert_eq!(norm_tag(" narración  final "), "NARRACION FINAL");
        assert_eq!(rgb("#fff"), Some([255, 255, 255]));
        let black = Tag { name: "TEXTO".into(), color: "#000000".into(), ..Tag::default() };
        assert!(needs_paper(&black));
        let outlined = Tag { stroke: crate::api::TagStroke { color: "#ffffff".into(), width: 3.0 }, ..black.clone() };
        assert!(!needs_paper(&outlined));
        assert!(!needs_paper(&Tag { color: "#ffffff".into(), ..black }));
    }
}


/// A guion entry's words with its marks taken out: `**bold**`, `*italic*`, `***both***` around words, as the server's
/// script.split_marks (pipeline) reads them; an asterisk with no pair stays. -> (the words to letter, [(words, bold, italic)]).
pub fn split_marks(text: &str) -> (String, Vec<(String, bool, bool)>) {
    let c: Vec<char> = text.chars().collect();
    let word = |ch: char| ch.is_alphanumeric() || ch == '_';
    let (mut out, mut marks) = (String::with_capacity(text.len()), vec![]);
    let mut i = 0;
    while i < c.len() {
        if c[i] == '*' && (i == 0 || (!word(c[i - 1]) && c[i - 1] != '*')) {
            let mut k = 0;
            while i + k < c.len() && c[i + k] == '*' && k < 3 {
                k += 1;
            }
            if i + k < c.len() && !c[i + k].is_whitespace() && c[i + k] != '*' {
                let mut j = i + k + 1;
                let mut found = None;
                while j + k <= c.len() {
                    if c[j..j + k].iter().all(|x| *x == '*') && !c[j - 1].is_whitespace() && c[j - 1] != '*' && (j + k == c.len() || (!word(c[j + k]) && c[j + k] != '*')) {
                        found = Some(j);
                        break;
                    }
                    j += 1;
                }
                if let Some(j) = found {
                    let w: String = c[i + k..j].iter().collect();
                    marks.push((w.clone(), k >= 2, k == 1 || k == 3));
                    out.push_str(&w);
                    i = j + k;
                    continue;
                }
            }
        }
        out.push(c[i]);
        i += 1;
    }
    (out, marks)
}

/// Where `words` are in a laid-out text, in chars, any case and any spacing or line break between them (a layout
/// breaks lines where the guion had spaces). -> (start, end) or None.
pub fn find_words(text: &str, words: &str) -> Option<(usize, usize)> {
    let t: Vec<char> = text.chars().flat_map(char::to_uppercase).collect();
    let ws: Vec<Vec<char>> = words.split_whitespace().map(|w| w.chars().flat_map(char::to_uppercase).collect()).collect();
    if ws.is_empty() || t.len() != text.chars().count() {
        return None;
    }
    'start: for s in 0..t.len() {
        let mut i = s;
        for (n, w) in ws.iter().enumerate() {
            if n > 0 {
                let from = i;
                while i < t.len() && t[i].is_whitespace() {
                    i += 1;
                }
                if i == from {
                    continue 'start;
                }
            }
            if i + w.len() > t.len() || t[i..i + w.len()] != w[..] {
                continue 'start;
            }
            i += w.len();
        }
        return Some((s, i));
    }
    None
}

/// The library face a marked word takes (pipeline flow.marked_face): the family's own Bold / Italic / Bold Italic,
/// else the one of the family nearest by name (New Wild Words has no italic: CC Wild Words Italic). `families` and
/// `faces`: each library file's family and face. -> (file, family, face) or None.
pub fn marked_face(family: &str, bold: bool, italic: bool, families: &HashMap<String, String>, faces: &HashMap<String, String>) -> Option<(String, String, String)> {
    if family.is_empty() || !(bold || italic) {
        return None;
    }
    const SKIP: [&str; 9] = ["new", "cc", "int", "bb", "dk", "pro", "std", "regular", "roman"];
    let words = |f: &str| -> std::collections::BTreeSet<String> { f.to_lowercase().split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty() && !SKIP.contains(w)).map(str::to_string).collect() };
    let core = words(family);
    // (how well a face fits, then its file, family and style)
    type Pick = ((bool, usize, usize), (String, String, String));
    let mut best: Option<Pick> = None;
    for (file, fam) in families {
        let st = faces.get(file).cloned().unwrap_or_default();
        let full = format!("{fam} {st}").to_lowercase();
        if full.contains("bold") != bold || (full.contains("italic") || full.contains("oblique")) != italic {
            continue;
        }
        let have: std::collections::BTreeSet<String> = words(fam).union(&words(&st)).cloned().collect();
        if !core.is_subset(&have) {
            continue;
        }
        let rank = (fam != family, words(fam).difference(&core).count(), fam.len());
        if best.as_ref().is_none_or(|(r, _)| rank < *r) {
            best = Some((rank, (file.clone(), fam.clone(), st)));
        }
    }
    best.map(|(_, f)| f)
}

#[cfg(test)]
mod marks_tests {
    use super::*;

    #[test]
    fn marks_come_off_and_are_found_after_layout() {
        let (t, m) = split_marks("A LA *VERDADERA* NENETO, **MUY BIEN**");
        assert_eq!(t, "A LA VERDADERA NENETO, MUY BIEN");
        assert_eq!(m, vec![("VERDADERA".to_string(), false, true), ("MUY BIEN".to_string(), true, false)]);
        assert_eq!(split_marks("5 * 3").0, "5 * 3");
        assert_eq!(find_words("A LA\nverdadera NENETO,\nMUY\nBIEN", "MUY BIEN"), Some((23, 31)));
        assert_eq!(find_words("A LA\nVERDADERA", "VERDADERA"), Some((5, 14)));
        let fam: HashMap<String, String> = [("nww.ttf", "New Wild Words"), ("ccwi.ttf", "CC Wild Words"), ("ccw.ttf", "CC Wild Words"), ("ace.ttf", "Anime Ace")].iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
        let faces: HashMap<String, String> = [("nww.ttf", "Regular"), ("ccwi.ttf", "Italic"), ("ccw.ttf", "Roman"), ("ace.ttf", "Regular")].iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
        assert_eq!(marked_face("New Wild Words", false, true, &fam, &faces).map(|f| f.0), Some("ccwi.ttf".to_string()));
        assert_eq!(marked_face("Anime Ace", false, true, &fam, &faces), None);
    }
}
