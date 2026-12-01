//! The raw's script, read on this PC: Capishot's text mask finds the letters, [`layout`] makes them balloons and lines
//! in reading order, [`reader`] reads each line with a small model.

pub mod ctc;
pub mod layout;
#[cfg(feature = "native")]
pub mod reader;
pub mod translate;

/// The scripts read, each with its model: Japanese (manga lettering, columns too), and Latin (English, Spanish,
/// Portuguese and French in one, Capikoma's own reader).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Script {
    Japanese,
    Latin,
}

impl Script {
    /// By a language's code (`ja`, `en`, `es`...).
    pub fn of(lang: &str) -> Script {
        if lang.to_ascii_lowercase().starts_with("ja") { Script::Japanese } else { Script::Latin }
    }

    /// The line model's file: where the lines of a text are, whatever is under them (any script).
    pub const LINES: &'static str = "ocr-lines-v5-mobile.onnx";

    /// The sounds' reader (Latin): the same dictionary as the script's.
    pub const SOUNDS: &'static str = "ocr-latin-sfx-2.onnx";

    /// The model's file and its dictionary's, in the models folder.
    pub fn files(self) -> (&'static str, &'static str) {
        match self {
            Script::Japanese => ("ocr-ja-manga-v6-small.onnx", "ocr-ja-v6.dict.txt"),
            Script::Latin => ("ocr-latin-capikoma-1.onnx", "ocr-latin-capikoma-1.dict.txt"),
        }
    }
}

/// A balloon read.
/// What stands for a text that is there and couldn't be read (a drawn sound, mostly): the person writes it.
pub const UNREAD: &str = "[?]";

#[derive(Debug, Clone, PartialEq)]
pub struct Read {
    pub rect: layout::Rect,
    pub in_balloon: bool,
    /// A sound or a shout: on the art, or far bigger than the page's letters.
    pub sound: bool,
    /// Said loud: letters far bigger than the page's, and more than a sound's few.
    pub shout: bool,
    pub text: String,
    /// How tall its letters are, in pixels (a line's thickness, the middle one of its lines); 0 when unknown.
    pub letter: u32,
    /// Its letters' colour: the ink under its lines, their darkest part's mean (a red sound's red, a balloon's black).
    pub color: [u8; 3],
    /// Its slant, in radians (a sound drawn at an angle; 0 for a balloon's lines).
    pub tilt: f32,
    /// Its letters have a light halo around them on the art (black letters ringed in white over the screentone).
    pub halo: bool,
    /// The balloon it is in, its white's box: the room a translation may take.
    pub balloon: Option<layout::Rect>,
    /// How sure the model was, 0 to 1 (1 for dots, which it never reads).
    pub sure: f32,
    /// A sound drawn in pieces across the art («SHU … NK» is SHUNK): each piece's box and how many letters it has, in
    /// reading order; empty for a text in one piece. Its translation is lettered in the same pieces.
    pub pieces: Vec<(layout::Rect, usize)>,
}

/// A balloon's lines as one text: Japanese joined as it is, a Latin script with spaces (a word cut at a line's end by
/// a hyphen is whole again... no: its hyphen stays, joined, for the person to judge: «WELL-» is also how someone stops).
pub fn joined(lines: &[String], script: Script) -> String {
    // (a word written down the page, a letter a line: «S / T / O / P» is STOP, «A / A / A / H / !» a scream)
    let said: Vec<&str> = lines.iter().map(|l| l.trim()).filter(|l| !l.is_empty()).collect();
    if script == Script::Latin && said.len() >= 3 && said.iter().all(|l| l.chars().filter(|c| c.is_alphanumeric()).count() <= 1 && l.chars().count() <= 3 && !l.contains(' '))
        && said.iter().filter(|l| l.chars().any(char::is_alphabetic)).count() >= 2 {
        return said.concat();
    }
    let mut out = String::new();
    for l in lines.iter().map(|l| l.trim()).filter(|l| !l.is_empty()) {
        if !out.is_empty() && script == Script::Latin && !out.ends_with('-') {
            out.push(' ');
        }
        out.push_str(l);
    }
    out
}

/// A Latin line as comics write it: an ellipsis in dots (three, however many the model saw), and all in capitals when
/// most of it is (the models read a slanted «P» as «p» now and then).
pub fn tidy_latin(s: &str) -> String {
    let mut out = String::new();
    let mut dots = 0;
    for c in s.replace('…', "...").chars() {
        if c == '.' {
            dots += 1;
            if dots <= 3 {
                out.push(c);
            }
        } else {
            dots = 0;
            out.push(c);
        }
    }
    let (up, low) = (out.chars().filter(|c| c.is_uppercase()).count(), out.chars().filter(|c| c.is_lowercase()).count());
    let out = if up > 0 && up * 10 >= (up + low) * 7 { out.to_uppercase() } else { out };
    // (a nought or a five among a word's letters is its O or its S: «TO0», «5O»; a number stays a number)
    out.split(' ')
        .map(|w| {
            let letters = w.chars().filter(|c| c.is_alphabetic()).count();
            let odd = w.chars().filter(|c| c.is_ascii_digit() && !matches!(c, '0' | '5')).count();
            if letters > 0 && odd == 0 { w.replace('0', "O").replace('5', "S") } else { w.to_string() }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Dots as a script writes them: `...` one a dot, or `…` for every three in Japanese.
pub fn dots(n: u32, script: Script) -> String {
    match script {
        Script::Latin => ".".repeat(n.clamp(1, 12) as usize),
        Script::Japanese => "…".repeat((n as usize).div_ceil(3).clamp(1, 4)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_join_by_their_script() {
        let l = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(joined(&l(&["SO JUST", "LISTEN ", "", "TO ME."]), Script::Latin), "SO JUST LISTEN TO ME.");
        assert_eq!(joined(&l(&["IT DOESN'T MAT-", "TER."]), Script::Latin), "IT DOESN'T MAT-TER.");
        assert_eq!(joined(&l(&["全てを", "守るには"]), Script::Japanese), "全てを守るには");
        assert_eq!(dots(3, Script::Latin), "...");
        assert_eq!(tidy_latin("…….") , "...");
        assert_eq!(tidy_latin("BOMp"), "BOMP");
        assert_eq!(tidy_latin("TO0!"), "TOO!");
        assert_eq!(tidy_latin("BOTH 5O COLD"), "BOTH SO COLD");
        assert_eq!(tidy_latin("PAGE 50 OF 3RD"), "PAGE 50 OF 3RD", "numbers stay");
        assert_eq!(joined(&l(&["S", "T", "O", "P"]), Script::Latin), "STOP");
        assert_eq!(joined(&l(&["A", "A", "H", "!"]), Script::Latin), "AAH!");
        assert_eq!(joined(&l(&["A", "A", "H", "?!"]), Script::Latin), "AAH?!");
        assert_eq!(joined(&l(&["I", "AM", "OK"]), Script::Latin), "I AM OK", "words of a short balloon stay words");
        assert_eq!(tidy_latin("Well... ok"), "Well... ok");
        assert_eq!(dots(6, Script::Japanese), "……");
        assert_eq!(Script::of("ja"), Script::Japanese);
        assert_eq!(Script::of("es"), Script::Latin);
    }
}
