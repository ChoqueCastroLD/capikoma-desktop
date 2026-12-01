//! The raw's script translated on this PC: a small translation model (Marian, Helsinki-NLP's opus-mt, compressed, about
//! 110 MB a language pair) on ONNX Runtime, the one Capishot's AI already loads. No paid AI, nothing sent anywhere.
//! What it gets is prepared first ([`tidy`]): on the owner's approved Fire Punch pages that alone took it from 58.8 to
//! 66.6 chrF. A line takes about 0.2 s on a processor.

use std::collections::HashMap;

/// A pair the app can translate on the PC: its files' prefix in the models folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Pair {
    EnEs,
    /// Japanese to English (FuguMT, staka/fugumt-ja-en, CC BY-SA 4.0): the first half of Japanese to Spanish.
    JaEn,
}

impl Pair {
    /// From the raw's language to the work's, when there is a model for it.
    pub fn of(from: &str, to: &str) -> Option<Pair> {
        match (from.to_ascii_lowercase().get(..2)?, to.to_ascii_lowercase().get(..2)?) {
            ("en", "es") => Some(Pair::EnEs),
            ("ja", "en") => Some(Pair::JaEn),
            _ => None,
        }
    }

    /// The pairs that take a text from one language to another, one after the other: Japanese reaches Spanish
    /// through English (no small model translates it straight any better: 25.8 chrF direct, 35.8 this way, on the
    /// owner's approved Kaguya pages). None: no way on this PC.
    pub fn chain(from: &str, to: &str) -> Option<Vec<Pair>> {
        match (from.to_ascii_lowercase().get(..2)?, to.to_ascii_lowercase().get(..2)?) {
            ("ja", "es") => Some(vec![Pair::JaEn, Pair::EnEs]),
            (a, b) => Pair::of(a, b).map(|p| vec![p]),
        }
    }

    /// A draft more than a translation: Japanese through English loses names and who speaks to whom.
    pub fn rough(chain: &[Pair]) -> bool {
        chain.contains(&Pair::JaEn)
    }

    /// Its encoder, its decoder and its vocabulary, in the models folder.
    pub fn files(self) -> [&'static str; 3] {
        match self {
            Pair::EnEs => ["mt-en-es.encoder.onnx", "mt-en-es.decoder.onnx", "mt-en-es.vocab.json"],
            Pair::JaEn => ["mt-ja-en.encoder.onnx", "mt-ja-en.decoder.onnx", "mt-ja-en.vocab.json"],
        }
    }
}

/// The raw's line as a translator reads it best: a word cut by a line's hyphen whole again («REGENER- ATION» came out
/// «gobierno»), and in sentence case when it is all capitals (the models were taught on written text: capitals read
/// as names and acronyms).
pub fn tidy(text: &str) -> String {
    // a hyphen at a line's end, as the reader joins lines: «MAT-TER», «REGENER- ATION»
    let chars: Vec<char> = text.chars().collect();
    let mut joined = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '-' && i > 0 && chars[i - 1].is_alphabetic() && i + 2 < chars.len() && chars[i + 1] == ' ' && chars[i + 2].is_alphabetic() {
            i += 2;
            continue;
        }
        joined.push(c);
        i += 1;
    }
    let (up, letters) = (joined.chars().filter(|c| c.is_uppercase()).count(), joined.chars().filter(|c| c.is_alphabetic()).count());
    if letters == 0 || up * 10 <= letters * 7 {
        return joined;
    }
    let mut out = String::with_capacity(joined.len());
    let mut start = true;
    for c in joined.to_lowercase().chars() {
        if start && c.is_alphabetic() {
            out.extend(c.to_uppercase());
            start = false;
        } else {
            out.push(c);
        }
        if matches!(c, '.' | '!' | '?' | '…') {
            start = true;
        }
    }
    // (the English «I»)
    let words: Vec<String> = out
        .split(' ')
        .map(|w| {
            let bare = w.trim_matches(|c: char| !c.is_alphanumeric() && c != '\'');
            if bare == "i" || bare.starts_with("i'") { w.replacen('i', "I", 1) } else { w.to_string() }
        })
        .collect();
    words.join(" ")
}

/// The translation as the page letters it: in capitals when the raw's line was (comics are), as it came otherwise.
pub fn lettered(translated: &str, raw: &str) -> String {
    let (up, letters) = (raw.chars().filter(|c| c.is_uppercase()).count(), raw.chars().filter(|c| c.is_alphabetic()).count());
    if letters > 0 && up * 10 > letters * 7 { translated.to_uppercase() } else { translated.to_string() }
}

/// A SentencePiece unigram vocabulary: a text is the pieces whose scores add up to the most.
pub struct Vocab {
    pieces: Vec<String>,
    by: HashMap<String, (u32, f32)>,
    longest: usize,
    worst: f32,
    eos: u32,
    unk: u32,
    start: u32,
}

/// The ids the model's files fix: the sentence's end, an unknown piece, the padding the decoder starts from.
pub const EOS: u32 = 0;
pub const UNK: u32 = 1;

impl Vocab {
    /// From its JSON: `[[piece, score], …]`, a piece's id its place.
    pub fn parse(json: &str) -> Result<Vocab, String> {
        // (two vocabularies in one file: the pieces a text is cut into, each with its score and its id, and what each
        // id says; a Marian model with its own SentencePiece for each side)
        if json.trim_start().starts_with('{') {
            let v: serde_json::Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
            let pieces: Vec<String> = v["decode"].as_array().ok_or("no decode")?.iter().map(|p| p.as_str().unwrap_or_default().to_string()).collect();
            let mut by = HashMap::new();
            let (mut longest, mut worst) = (1, 0f32);
            for e in v["encode"].as_array().ok_or("no encode")? {
                let (p, s, id) = (e[0].as_str().unwrap_or_default(), e[1].as_f64().unwrap_or(0.0) as f32, e[2].as_u64().unwrap_or(0) as u32);
                longest = longest.max(p.chars().count());
                worst = worst.min(s);
                by.entry(p.to_string()).or_insert((id, s));
            }
            let n = |k: &str, d: u32| v[k].as_u64().map_or(d, |x| x as u32);
            let last = pieces.len().saturating_sub(1) as u32;
            return Ok(Vocab { pieces, by, longest, worst, eos: n("eos", 0), unk: n("unk", 1), start: n("start", last) });
        }
        let v: Vec<(String, f32)> = serde_json::from_str(json).map_err(|e| e.to_string())?;
        if v.len() < 3 {
            return Err("an empty vocabulary".into());
        }
        let mut by = HashMap::with_capacity(v.len());
        let (mut longest, mut worst) = (1, 0f32);
        for (i, (p, s)) in v.iter().enumerate() {
            if i as u32 > UNK {
                longest = longest.max(p.chars().count());
                worst = worst.min(*s);
                by.entry(p.clone()).or_insert((i as u32, *s));
            }
        }
        let start = v.len() as u32 - 1;
        Ok(Vocab { pieces: v.into_iter().map(|x| x.0).collect(), by, longest, worst, eos: EOS, unk: UNK, start })
    }

    pub fn len(&self) -> usize {
        self.pieces.len()
    }

    pub fn is_empty(&self) -> bool {
        self.pieces.is_empty()
    }

    /// The id a sentence ends with, and the one its translation starts from.
    pub fn eos(&self) -> i64 {
        self.eos as i64
    }

    pub fn start(&self) -> i64 {
        self.start as i64
    }

    /// The text's ids, its end after them.
    pub fn encode(&self, text: &str) -> Vec<i64> {
        let mut out = Vec::new();
        // (as SentencePiece reads a text first: full-width forms as their plain ones, an ellipsis as three dots)
        let plain: String = text
            .chars()
            .flat_map(|c| match c {
                '\u{ff01}'..='\u{ff5e}' => vec![char::from_u32(c as u32 - 0xfee0).unwrap_or(c)],
                '\u{3000}' => vec![' '],
                '…' => vec!['.', '.', '.'],
                c => vec![c],
            })
            .collect();
        for word in plain.split_whitespace() {
            let chars: Vec<char> = std::iter::once('▁').chain(word.chars()).collect();
            let n = chars.len();
            // best[i]: the best score of the first i letters, and the piece that ends there
            let mut best: Vec<(f32, usize, u32)> = vec![(f32::MIN, 0, self.unk); n + 1];
            best[0] = (0.0, 0, self.unk);
            for i in 0..n {
                if best[i].0 == f32::MIN {
                    continue;
                }
                let mut piece = String::new();
                for j in i..n.min(i + self.longest) {
                    piece.push(chars[j]);
                    if let Some(&(id, s)) = self.by.get(&piece) {
                        let score = best[i].0 + s;
                        if score > best[j + 1].0 {
                            best[j + 1] = (score, i, id);
                        }
                    }
                }
                // (a letter it has no piece for: unknown, at a cost no piece has)
                let score = best[i].0 + self.worst - 10.0;
                if score > best[i + 1].0 {
                    best[i + 1] = (score, i, self.unk);
                }
            }
            let mut ids = Vec::new();
            let mut at = n;
            while at > 0 {
                ids.push(best[at].2 as i64);
                at = best[at].1;
            }
            ids.reverse();
            // (unknown letters in a row are one unknown)
            ids.dedup_by(|a, b| *a == self.unk as i64 && *b == self.unk as i64);
            out.extend(ids);
        }
        out.push(self.eos as i64);
        out
    }

    /// The ids' text.
    pub fn decode(&self, ids: &[i64]) -> String {
        let mut s = String::new();
        for &i in ids {
            if i as u32 != self.eos && i as u32 != self.unk && i as u32 != self.start && (i as usize) < self.pieces.len() {
                s.push_str(&self.pieces[i as usize]);
            }
        }
        s.replace('▁', " ").trim().to_string()
    }
}

#[cfg(feature = "native")]
pub use native::Translator;

#[cfg(feature = "native")]
mod native {
    use std::path::Path;
    use std::sync::Mutex;

    use ort::session::Session;
    use ort::session::builder::GraphOptimizationLevel;
    use ort::value::Tensor;

    use super::{Pair, Vocab};

    /// The longest translation of a line, in pieces: a balloon is never longer.
    const MOST: usize = 128;

    pub struct Translator {
        pair: Pair,
        vocab: Vocab,
        enc: Mutex<Session>,
        dec: Mutex<Session>,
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

    impl Translator {
        pub fn open(dir: &Path, pair: Pair) -> Result<Translator, String> {
            let [enc, dec, vocab] = pair.files();
            let vocab = Vocab::parse(&std::fs::read_to_string(dir.join(vocab)).map_err(|e| format!("{vocab}: {e}"))?)?;
            Ok(Translator { pair, vocab, enc: Mutex::new(session(&dir.join(enc))?), dec: Mutex::new(session(&dir.join(dec))?) })
        }

        pub fn pair(&self) -> Pair {
            self.pair
        }

        /// A line of the raw in the work's language: prepared, translated piece by piece (the likeliest each time),
        /// lettered as the raw's was. A line of marks alone («...», «?!») is itself.
        pub fn line(&self, raw: &str) -> Result<String, String> {
            let raw = raw.trim();
            if !raw.chars().any(char::is_alphabetic) {
                return Ok(raw.to_string());
            }
            // (Japanese is written without spaces or capitals: as it is)
            let ids = self.vocab.encode(&if self.pair == Pair::JaEn { raw.to_string() } else { super::tidy(raw) });
            let n = ids.len();
            let mask = vec![1i64; n];
            let hidden: Vec<f32>;
            let width;
            {
                let mut enc = self.enc.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                let out = enc
                    .run(ort::inputs![
                        "input_ids" => Tensor::from_array(([1usize, n], ids)).map_err(|e| e.to_string())?,
                        "attention_mask" => Tensor::from_array(([1usize, n], mask.clone())).map_err(|e| e.to_string())?
                    ])
                    .map_err(|e| e.to_string())?;
                let (shape, data) = out[0].try_extract_tensor::<f32>().map_err(|e| e.to_string())?;
                width = shape[2] as usize;
                hidden = data.to_vec();
            }
            let start = self.vocab.start();
            let mut said = vec![start];
            let mut dec = self.dec.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            for _ in 0..MOST {
                let out = dec
                    .run(ort::inputs![
                        "encoder_attention_mask" => Tensor::from_array(([1usize, n], mask.clone())).map_err(|e| e.to_string())?,
                        "input_ids" => Tensor::from_array(([1usize, said.len()], said.clone())).map_err(|e| e.to_string())?,
                        "encoder_hidden_states" => Tensor::from_array(([1usize, n, width], hidden.clone())).map_err(|e| e.to_string())?
                    ])
                    .map_err(|e| e.to_string())?;
                let logits = out.get("logits").ok_or("the model gave no logits")?;
                let (shape, data) = logits.try_extract_tensor::<f32>().map_err(|e| e.to_string())?;
                let classes = shape[2] as usize;
                let last = &data[(said.len() - 1) * classes..said.len() * classes];
                // (never the padding it starts from)
                let next = last.iter().enumerate().filter(|(i, _)| *i as i64 != start).fold((0usize, f32::MIN), |b, (i, &v)| if v > b.1 { (i, v) } else { b }).0 as i64;
                if next == self.vocab.eos() {
                    break;
                }
                said.push(next);
            }
            let said = self.vocab.decode(&said[1..]);
            Ok(if self.pair == Pair::JaEn { said } else { super::lettered(&said, raw) })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_prepared_as_written_text() {
        assert_eq!(tidy("I'M BLESSED WITH THE SAME POWER OF REGENER- ATION AS YOU!"), "I'm blessed with the same power of regeneration as you!");
        assert_eq!(tidy("WHAT?! NO. I CAN'T..."), "What?! No. I can't...");
        assert_eq!(tidy("Already written. As it is."), "Already written. As it is.");
        assert_eq!(tidy("WELL-KNOWN"), "Well-known", "a word's own hyphen stays");
        assert_eq!(lettered("¡No hay problema!", "NO PROB!"), "¡NO HAY PROBLEMA!");
        assert_eq!(lettered("Hola.", "Hello."), "Hola.");
        assert_eq!(Pair::of("en", "es"), Some(Pair::EnEs));
        assert_eq!(Pair::of("ja", "es"), None);
        assert_eq!(Pair::chain("ja", "es"), Some(vec![Pair::JaEn, Pair::EnEs]));
        assert_eq!(Pair::chain("en", "es"), Some(vec![Pair::EnEs]));
        assert_eq!(Pair::chain("es", "ja"), None);
        assert!(Pair::rough(&[Pair::JaEn, Pair::EnEs]) && !Pair::rough(&[Pair::EnEs]));
    }

    #[test]
    fn a_text_is_its_best_pieces() {
        let v = Vocab::parse(r#"[["</s>",0],["<unk>",0],["▁no",-2.0],["▁",-3.0],["n",-4.0],["o",-4.0],["▁prob",-6.0],["!",-3.0],["<pad>",0]]"#).unwrap();
        assert_eq!(v.encode("no prob!"), vec![2, 6, 7, 0]);
        assert_eq!(v.encode("no x"), vec![2, 3, 1, 0], "a letter it has no piece for is unknown");
        assert_eq!(v.decode(&[2, 6, 7]), "no prob!");
        // (a model with a vocabulary for each side: its own ids)
        let two = Vocab::parse(r#"{"encode":[["▁愛",-2.0,7],["は",-3.0,9]],"decode":["</s>","<unk>","a","b","c","d","e","▁love","x","▁is","<pad>"],"eos":0,"unk":1,"start":10}"#).unwrap();
        assert_eq!(two.encode("愛は"), vec![7, 9, 0]);
        assert_eq!(two.decode(&[10, 7, 9, 0]), "love is");
        assert_eq!((two.start(), two.eos()), (10, 0));
    }
}

/// Sounds in English and how Spanish scanlations write them: a sound is no sentence for a translator (FuguMT and
/// Marian make words of it), it has its own words. Keys with their letters' runs as one («FSHH», «FSHHH» are FSH).
const SOUNDS_ES: &[(&str, &str)] = &[
    ("ACHO", "ACHÚ"), ("AH", "AH"), ("BADUMP", "BADUM"), ("BAM", "BAM"), ("BANG", "BANG"), ("BEP", "BIP"), ("BLINK", "PARPADEO"),
    ("BLUSH", "SONROJO"), ("BOM", "BUUM"), ("BUZ", "BZZ"), ("CHOMP", "ÑAM"), ("CHEW", "ÑAM"), ("CLACK", "CLAC"), ("CLANG", "CLANG"),
    ("CLAP", "CLAP"), ("CLICK", "CLIC"), ("CLINK", "CLINC"), ("COUGH", "COF"), ("CRACK", "CRAC"), ("CRASH", "CRASH"), ("CREAK", "CRIIC"),
    ("CRUNCH", "CRONCH"), ("DASH", "ZUUM"), ("DOKI", "BUM BUM"), ("DRIP", "PLIC"), ("FLAP", "FLAP"), ("FLUTER", "FLAP"), ("FSH", "FSSS"),
    ("FWIP", "FIUU"), ("FWOSH", "FUUSH"), ("GASP", "JADEO"), ("GIGLE", "JIJI"), ("GLARE", "MIRADA"), ("GLINT", "BRILLO"), ("GRAB", "AGARRA"),
    ("GRIN", "SONRISA"), ("GRIP", "APRIETA"), ("GROWL", "GRRR"), ("GR", "GRR"), ("GULP", "GLUP"), ("HA", "JA"), ("HAH", "JAH"), ("HAHA", "JAJA"), ("HYA", "JIA"), ("HYAHA", "JIAJA"), ("HYAHAH", "JIAJA"),
    ("HEH", "JE"), ("HEHE", "JEJE"), ("HISS", "SSS"), ("HIS", "SSS"), ("HM", "MMM"), ("HUF", "JADEO"), ("HUG", "ABRAZO"), ("HUH", "¿EH?"),
    ("KISS", "MUAC"), ("KIS", "MUAC"), ("KNOCK", "TOC"), ("MUNCH", "ÑAM"), ("NOD", "ASIENTE"), ("NOM", "ÑAM"), ("OH", "OH"), ("OW", "AY"), ("OUCH", "AY"), ("PANT", "JADEO"),
    ("POKE", "PIC"), ("POW", "POW"), ("RING", "RIIING"), ("RIP", "RAS"), ("ROAR", "GROAR"), ("RUMBLE", "RUUMB"), ("RUSTLE", "FRUS"),
    ("SHAKE", "TIEMBLA"), ("SH", "SHH"), ("SHINE", "BRILLO"), ("SHIVER", "ESCALOFRÍO"), ("SIGH", "SUSPIRO"), ("SILENCE", "SILENCIO"),
    ("SLAM", "PAM"), ("SLAP", "PLAF"), ("SLASH", "ZAS"), ("SLICE", "ZAS"), ("SLURP", "SORBE"), ("SMACK", "PAF"), ("SMILE", "SONRISA"),
    ("SMOCH", "MUAC"), ("SNAP", "CHAS"), ("SNIF", "SNIF"), ("SOB", "SNIF"), ("SPARKLE", "BRILLO"), ("SPLASH", "CHOF"), ("SPLAT", "PLAF"),
    ("SQUEAK", "ÑIIC"), ("SQUEZE", "APRIETA"), ("STAB", "ZAS"), ("STARE", "MIRADA FIJA"), ("STEP", "PASO"), ("SWEAT", "SUDOR"),
    ("SWISH", "ZAS"), ("SWOSH", "ZUUM"), ("TAP", "TAP"), ("TEAR", "RAS"), ("THROB", "PALPITA"), ("THUD", "PUM"), ("THUMP", "PUM"),
    ("TICK", "TIC"), ("TOCK", "TAC"), ("TREMBLE", "TIEMBLA"), ("TUG", "JALÓN"), ("TWITCH", "TIC"), ("UGH", "UF"), ("VROM", "BRRUM"),
    ("WHAM", "ZAS"), ("WHIP", "FIUU"), ("WHOSH", "FUUSH"), ("WOW", "GUAU"), ("YAWN", "BOSTEZO"), ("Z", "ZZZ"), ("ZOM", "ZUUM"),
];

/// A sound of the raw in `to` (only Spanish has its table): each word by the table, the raw's marks kept around it
/// («FSHH!» FSSS!, «THUMP THUMP» PUM PUM); None when a word of it isn't there (the person writes it).
pub fn sound(raw: &str, to: &str) -> Option<String> {
    if to != "es" {
        return None;
    }
    let runs_as_one = |w: &str| -> String {
        let mut out = String::new();
        for c in w.chars().filter(|c| c.is_alphabetic()).flat_map(char::to_uppercase) {
            if !out.ends_with(c) {
                out.push(c);
            }
        }
        out
    };
    let table: std::collections::HashMap<String, &str> = SOUNDS_ES.iter().map(|(k, v)| (runs_as_one(k), *v)).collect();
    let mut out = Vec::new();
    for word in raw.split_whitespace() {
        let key = runs_as_one(word);
        if key.is_empty() {
            out.push(word.to_string());
            continue;
        }
        let es = table.get(&key)?;
        // (its marks: what comes after the letters, «!», «?!», «...»)
        let tail: String = word.chars().rev().take_while(|c| !c.is_alphabetic()).collect::<Vec<_>>().into_iter().rev().collect();
        let tail = if es.ends_with('?') { tail.trim_start_matches('?').to_string() } else { tail };
        out.push(format!("{es}{tail}"));
    }
    (!out.is_empty()).then(|| out.join(" "))
}

/// A sound no table has, made Spanish by its letters as a letterer does («SWF» ZUF, «FWP» FUP, «WAAAH» UAAAH,
/// «THOK» TOC): only one that can't be a word (no vowel, a letter three times running, a short one ending in K);
/// None for the rest, which the translator takes («DAMN!»).
pub fn hispanize(raw: &str, to: &str, piece: bool) -> Option<String> {
    if to != "es" || raw.split_whitespace().count() > 3 {
        return None;
    }
    let letters: String = raw.chars().filter(|c| c.is_alphabetic()).flat_map(char::to_uppercase).collect();
    if letters.is_empty() {
        return None;
    }
    let vowel = letters.chars().any(|c| "AEIOUY".contains(c));
    let runs = letters.as_bytes().windows(3).any(|w| w[0] == w[1] && w[1] == w[2]);
    let k_end = letters.chars().count() <= 6 && (letters.ends_with('K'));
    // (`piece`: a sound's piece of three letters at most, «THO» of THOK across a panel: by its letters too)
    if vowel && !runs && !k_end && !(piece && letters.chars().count() <= 3) {
        return None;
    }
    let mut out = String::new();
    for word in raw.split_inclusive(char::is_whitespace) {
        let mut w = word.to_uppercase().replace("TH", "T").replace("SH", "CH").replace("PH", "F").replace("CK", "C");
        // (an S before a consonant at the start sounds Z to a Spanish reader: «SWF» ZUF)
        if w.starts_with('S') && w.chars().nth(1).is_some_and(|c| c.is_alphabetic() && !"AEIOU".contains(c)) {
            w.replace_range(0..1, "Z");
        }
        // (W sounds U in Spanish: «WAAH» UAAH; a K at the end is a C: «THOK» TOC)
        w = w.replace('W', "U");
        let end = w.trim_end_matches(|c: char| !c.is_alphabetic()).len();
        if w[..end].ends_with('K') {
            w.replace_range(end - 1..end, "C");
        }
        out.push_str(&w);
    }
    Some(out)
}

/// Spanish opening marks: «AH!» ¡AH!, «WHAT?» ¿WHAT?, as a sentence of it ends.
pub fn opening_marks(es: &str) -> String {
    let t = es.trim();
    let mut out = t.to_string();
    let ends = |c: char| t.trim_end_matches(['.', '…']).ends_with(c);
    if ends('?') && !t.contains('¿') {
        out = format!("¿{out}");
    }
    if ends('!') && !t.contains('¡') {
        out = format!("¡{out}");
    }
    out
}

#[cfg(test)]
mod sounds {
    #[test]
    fn a_sound_no_table_has_is_made_spanish_by_its_letters() {
        let h = |s: &str| super::hispanize(s, "es", false);
        assert_eq!(h("SWF").as_deref(), Some("ZUF"));
        assert_eq!(h("FWP").as_deref(), Some("FUP"));
        assert_eq!(h("WAAAAH!").as_deref(), Some("UAAAAH!"));
        assert_eq!(h("THOK").as_deref(), Some("TOC"));
        assert_eq!(h("DAMN!"), None);
        assert_eq!(h("HELLO"), None);
        assert_eq!(super::hispanize("THO", "es", true).as_deref(), Some("TO"));
        assert_eq!(super::hispanize("SHU", "es", true).as_deref(), Some("CHU"));
        assert_eq!(super::opening_marks("UAAAH!"), "¡UAAAH!");
        assert_eq!(super::opening_marks("WHAT?"), "¿WHAT?");
    }

    #[test]
    fn a_sound_has_its_spanish_words() {
        assert_eq!(super::sound("FSHH", "es").as_deref(), Some("FSSS"));
        assert_eq!(super::sound("THUMP THUMP!", "es").as_deref(), Some("PUM PUM!"));
        assert_eq!(super::sound("BA-DUMP", "es").as_deref(), Some("BADUM"));
        assert_eq!(super::sound("WHOOOSH...", "es").as_deref(), Some("FUUSH..."));
        assert_eq!(super::sound("?!", "es").as_deref(), Some("?!"));
        assert_eq!(super::sound("KRZZT", "es"), None);
        assert_eq!(super::sound("FSHH", "pt"), None);
        assert_eq!(super::sound("OWWWWW!", "es").as_deref(), Some("AY!"));
        assert_eq!(super::sound("HYA HAHA HAHA HAA!", "es").as_deref(), Some("JIA JAJA JAJA JA!"));
        assert_eq!(super::sound("IF I FELT LIKE IT", "es"), None);
    }
}
