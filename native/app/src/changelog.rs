//! What each version brings: native/CHANGELOG.md, embedded at build time, read into its entries; and the notes of a
//! version the updater found (the same bullets, as plain text).

/// One version's entry: `## 0.2.0 (2026-11-04)` and its bullets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub version: String,
    /// `2026-11-04` as written (empty when the heading has none).
    pub date: String,
    pub items: Vec<String>,
}

pub const CHANGELOG: &str = include_str!("../../CHANGELOG.md");

/// The running version's entry.
pub fn current() -> Option<Entry> {
    of(CHANGELOG, crate::version())
}

/// What every version after `from` up to `to` brought, the newest first (versions in this file only).
pub fn since(from: &str, to: &str) -> Vec<String> {
    since_in(CHANGELOG, from, to)
}

fn since_in(md: &str, from: &str, to: &str) -> Vec<String> {
    let num = |v: &str| v.split('.').map(|n| n.trim().parse::<u32>()).collect::<Result<Vec<_>, _>>().ok();
    let (Some(from), Some(to)) = (num(from), num(to)) else { return of(md, to).map(|e| e.items).unwrap_or_default() };
    parse(md).into_iter().filter(|e| num(&e.version).is_some_and(|v| v > from && v <= to)).flat_map(|e| e.items).collect()
}

pub fn of(md: &str, version: &str) -> Option<Entry> {
    parse(md).into_iter().find(|e| e.version == version)
}

/// Every `## <version>` heading with the items under it; the text before the first heading is the file's own.
pub fn parse(md: &str) -> Vec<Entry> {
    let mut out: Vec<(Entry, String)> = vec![];
    for line in md.lines() {
        if let Some(h) = line.strip_prefix("## ") {
            let h = h.trim();
            let (version, date) = match h.split_once(' ') {
                Some((v, rest)) => (v, rest.trim().trim_start_matches('(').trim_end_matches(')').trim()),
                None => (h, ""),
            };
            out.push((Entry { version: version.trim_start_matches('v').to_string(), date: date.to_string(), items: vec![] }, String::new()));
        } else if let Some((_, body)) = out.last_mut() {
            body.push_str(line);
            body.push('\n');
        }
    }
    out.into_iter().map(|(e, body)| Entry { items: items(&body), ..e }).collect()
}

/// Bullets or plain lines in items: a bullet starts one, a line after it goes on it, a blank line ends it.
pub fn items(text: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    let mut open = false;
    for line in text.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            open = false;
            continue;
        }
        match (t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")), out.last_mut()) {
            (Some(b), _) => out.push(plain(b)),
            (None, Some(last)) if open => {
                last.push(' ');
                last.push_str(&plain(t));
            }
            (None, _) => out.push(plain(t)),
        }
        open = true;
    }
    out
}

/// Markdown's code marks off; `**` stays for [`spans`] (the words they mark are drawn heavier).
fn plain(s: &str) -> String {
    s.replace('`', "")
}

/// An item as it is drawn: (words, heavier). The words between `**` are; without any, the lead before a colon
/// ("Cuenta: cambias el nombre…" draws "Cuenta" heavier), when it is a short name and not a sentence.
pub fn spans(item: &str) -> Vec<(String, bool)> {
    if item.contains("**") {
        return item.split("**").enumerate().filter(|(_, t)| !t.is_empty()).map(|(i, t)| (t.to_string(), i % 2 == 1)).collect();
    }
    match item.split_once(": ") {
        Some((lead, rest)) if lead.chars().count() <= 32 && !lead.contains(['.', ',']) => vec![(format!("{lead}:"), true), (format!(" {rest}"), false)],
        _ => vec![(item.to_string(), false)],
    }
}

/// The words alone.
pub fn words(item: &str) -> String {
    item.replace("**", "")
}

/// The first `n` items, each to its first sentence: what a notice has room for.
pub fn highlights(items: &[String], n: usize) -> Vec<String> {
    items
        .iter()
        .take(n)
        .map(|i| match i.find(". ") {
            Some(at) => i[..=at].to_string(),
            None => i.clone(),
        })
        .collect()
}

/// `2026-11-04` as "4 de noviembre de 2026"; anything else as written.
pub fn date_es(iso: &str) -> String {
    const MONTHS: [&str; 12] = ["enero", "febrero", "marzo", "abril", "mayo", "junio", "julio", "agosto", "septiembre", "octubre", "noviembre", "diciembre"];
    let p: Vec<&str> = iso.split('-').collect();
    match (p.first().and_then(|y| y.parse::<u32>().ok()), p.get(1).and_then(|m| m.parse::<usize>().ok()), p.get(2).and_then(|d| d.parse::<u32>().ok())) {
        (Some(y), Some(m @ 1..=12), Some(d)) if p.len() == 3 => format!("{d} de {} de {y}", MONTHS[m - 1]),
        _ => iso.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MD: &str = "# Novedades\n\nIntro que no es de ninguna versión.\n\n## 0.3.0 (2026-12-01)\n\n- Uno **nuevo**\n  que sigue aquí\n- Dos con `código`\n\n## v0.2.0\nTexto suelto.\n\n## 0.1.0 (2026-11-04)\n- Primero\n";

    #[test]
    fn entries_with_their_items() {
        let e = parse(MD);
        assert_eq!(e.len(), 3);
        assert_eq!(
            e[0],
            Entry { version: "0.3.0".into(), date: "2026-12-01".into(), items: vec!["Uno **nuevo** que sigue aquí".into(), "Dos con código".into()] }
        );
        assert_eq!(e[1], Entry { version: "0.2.0".into(), date: String::new(), items: vec!["Texto suelto.".into()] });
        assert_eq!(of(MD, "0.1.0").unwrap().items, ["Primero"]);
        assert_eq!(of(MD, "9.9.9"), None);
    }

    #[test]
    fn the_running_version_has_its_entry() {
        let e = current().expect("native/CHANGELOG.md has no entry for this version");
        assert!(!e.items.is_empty() && !e.date.is_empty());
        // (the app's copy rules: no dashes standing in for punctuation)
        assert!(parse(CHANGELOG).iter().flat_map(|e| &e.items).all(|i| !i.contains(" - ") && !i.contains('—') && !i.contains('–')));
    }

    #[test]
    fn since_joins_the_versions_a_stable_app_jumped_over() {
        let md = "# N\n\n## (siguiente)\n\n- Otra\n\n## 3.28.0 (2026-11-07)\n\n- C\n\n## 3.27.0 (2026-11-06)\n\n- B\n\n## 3.26.0 (2026-11-05)\n\n- A\n";
        assert_eq!(since_in(md, "3.26.0", "3.28.0"), ["C", "B"]);
        assert_eq!(since_in(md, "3.27.0", "3.28.0"), ["C"]);
        assert!(since_in(md, "3.28.0", "3.28.0").is_empty());
    }

    #[test]
    fn items_drawn_with_their_emphasis() {
        assert_eq!(spans("Uno **nuevo** y ya"), [("Uno ".to_string(), false), ("nuevo".into(), true), (" y ya".into(), false)]);
        assert_eq!(spans("Cuenta: cambias el nombre."), [("Cuenta:".to_string(), true), (" cambias el nombre.".into(), false)]);
        assert_eq!(spans("Al subir, eliges: esto"), [("Al subir, eliges: esto".to_string(), false)], "a sentence before the colon is not a name");
        assert_eq!(words("Uno **nuevo**"), "Uno nuevo");
        let h = highlights(&["Primera frase. Segunda.".into(), "Sola".into(), "Otra".into()], 2);
        assert_eq!(h, ["Primera frase.", "Sola"]);
    }

    #[test]
    fn updater_notes_and_dates() {
        assert_eq!(items("- Más rápido\n- Arregla el zoom\n"), ["Más rápido", "Arregla el zoom"]);
        assert_eq!(items("Una línea.\nY otra que sigue.\n\nOtro párrafo."), ["Una línea. Y otra que sigue.", "Otro párrafo."]);
        assert!(items("").is_empty());
        assert_eq!(date_es("2026-11-04"), "4 de noviembre de 2026");
        assert_eq!(date_es("pronto"), "pronto");
    }
}
