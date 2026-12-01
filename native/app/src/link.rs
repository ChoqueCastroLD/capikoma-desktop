//! Links to a place: `capikoma://<work>/<chapter>/<page>/<step>` opens the app there (the installer registers the
//! scheme; a second copy hands the link to the open one through `desk::hand_link`). A chapter's folders travel encoded
//! in its one part.

use crate::api::encode;

/// The scheme the installer registers for the app.
pub const SCHEME: &str = "capikoma";

/// A place: a work, or one of its chapters, or a page of it and its step.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Place {
    pub work: String,
    pub chapter: String,
    pub page: String,
    /// `clean`, `texts`, `review`, `tr:en`; empty: the step the app is on.
    pub step: String,
}

impl Place {
    /// The link that opens the app here: each part encoded, the empty ones at the end left out.
    pub fn link(&self) -> String {
        let step = self.step.replace("tr:", "tr-");
        let parts = [&self.work, &self.chapter, &self.page, &step];
        format!("{SCHEME}://{}", parts.into_iter().take_while(|s| !s.is_empty()).map(|s| encode(s)).collect::<Vec<_>>().join("/"))
    }
}

/// The place in what opened the app.
pub fn parse(s: &str) -> Option<Place> {
    let s = s.trim().trim_matches(|c| c == '"' || c == '\'' || c == '<' || c == '>');
    let rest = s.strip_prefix(SCHEME)?.strip_prefix("://")?;
    let mut parts = rest.split(['?', '#']).next().unwrap_or("").trim_end_matches('/').split('/').map(decode);
    let work = parts.next().filter(|w| !w.is_empty())?;
    let chapter = parts.next().unwrap_or_default();
    let page = parts.next().unwrap_or_default();
    let step = parts.next().unwrap_or_default();
    let step = match step.strip_prefix("tr-") {
        Some(l) => format!("tr:{l}"),
        None => step,
    };
    Some(Place { work, chapter, page, step })
}

/// `%xx` read back (what `api::encode` writes).
fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = b.get(i + 1..i + 3).filter(|_| b[i] == b'%').and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok());
        match hex {
            Some(v) => {
                out.push(v);
                i += 3;
            }
            None => {
                out.push(b[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(w: &str, ch: &str, pg: &str, st: &str) -> Place {
        Place { work: w.into(), chapter: ch.into(), page: pg.into(), step: st.into() }
    }

    #[test]
    fn a_link_goes_and_comes_back() {
        for p in [
            place("sbr", "", "", ""),
            place("sbr", "Tomo 1/c 001", "", ""),
            place("sbr", "Tomo 1/c 001", "p001", ""),
            place("sbr", "c001", "p001", "clean"),
            place("sbr", "c001", "p001", "tr:en"),
            place("año ñ", "capítulo ñ/2", "pág 1", "texts"),
        ] {
            assert_eq!(parse(&p.link()), Some(p.clone()), "{}", p.link());
        }
    }

    #[test]
    fn the_chapters_folders_stay_in_one_part() {
        assert_eq!(place("w", "Tomo 1/c1", "p1", "").link(), "capikoma://w/Tomo%201%2Fc1/p1");
        assert_eq!(place("w", "c1", "p1", "tr:pt").link(), "capikoma://w/c1/p1/tr-pt");
    }

    #[test]
    fn what_isnt_a_place() {
        for s in ["", "hola", "capikoma://", "https://capichan.com/capikoma/"] {
            assert_eq!(parse(s), None, "{s}");
        }
    }

    #[test]
    fn what_a_system_adds_to_a_link() {
        assert_eq!(parse(" <capikoma://w/c1/> "), Some(place("w", "c1", "", "")));
        assert_eq!(parse("capikoma://w/c1/p1?x=1#y"), Some(place("w", "c1", "p1", "")));
    }

    #[test]
    fn a_broken_escape_is_read_as_it_is() {
        assert_eq!(decode("a%2"), "a%2");
        assert_eq!(decode("a%zz"), "a%zz");
        assert_eq!(decode("%C3%B1"), "ñ");
    }
}
