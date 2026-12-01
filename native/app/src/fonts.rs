//! The work's fonts in Capishot's text engine, so the page's type layers draw in their real faces on any PC (no
//! system fonts needed): the same list the web loads on entering a work (work-fonts.js: `api/project/work-fonts`, the
//! rules' fonts by role then the pages' families, most used first), the files the server's font manifest gives each
//! family (`fonts/manifest.txt`, craft-fonts' format), kept in a disk cache by their SHA-256 and given to the page
//! document (`Host::add_document_fonts`: registered while a page of the work is open, the texts that waited for them
//! drawn again, a family spelled loosely matched).
//!
//! A font that couldn't be had is not drawn in a fallback silently: every type layer whose font Capishot still can't
//! supply is listed (which layer, which font) for the page's panel.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use photocraft_text::served::{ServedFont, parse_manifest, url_path};
use serde_json::Value;

/// A family's name loosely (page-fonts.js fontKey): no accents, no case, letters and digits only.
pub fn key(name: &str) -> String {
    name.chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ä' | 'ã' | 'Á' | 'À' | 'Â' | 'Ä' | 'Ã' => 'a',
            'é' | 'è' | 'ê' | 'ë' | 'É' | 'È' | 'Ê' | 'Ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' | 'Í' | 'Ì' | 'Î' | 'Ï' => 'i',
            'ó' | 'ò' | 'ô' | 'ö' | 'õ' | 'Ó' | 'Ò' | 'Ô' | 'Ö' | 'Õ' => 'o',
            'ú' | 'ù' | 'û' | 'ü' | 'Ú' | 'Ù' | 'Û' | 'Ü' => 'u',
            'ñ' | 'Ñ' => 'n',
            'ç' | 'Ç' => 'c',
            c => c.to_ascii_lowercase(),
        })
        .filter(char::is_ascii_alphanumeric)
        .collect()
}

/// The families to load for a work, each once (work-fonts.js workFamilies): the rules' fonts first (`roles`, each
/// naming a file of the manifest), then the pages' families, most used first.
pub fn work_families(resp: &Value, served: &[ServedFont]) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    let mut seen = HashSet::new();
    let mut add = |f: &str| {
        let k = key(f);
        if !k.is_empty() && seen.insert(k) {
            out.push(f.trim().to_string());
        }
    };
    for r in resp["roles"].as_array().into_iter().flatten() {
        let Some(file) = r["fuente"].as_str().filter(|f| !f.is_empty()) else { continue };
        let want = format!("fonts/{}", file.trim_start_matches("fonts/"));
        if let Some(e) = served.iter().find(|e| e.file == want) {
            add(&e.family);
        }
    }
    for f in resp["families"].as_array().into_iter().flatten() {
        if let Some(f) = f.as_str().or_else(|| f["family"].as_str()) {
            add(f);
        }
    }
    out
}

/// What a family's file couldn't take: the names another font of the page already holds. Those names draw in the other font.
pub fn say_refused<E>(got: &[Result<capishot_host::fonts::RegisteredFont, E>]) {
    for f in got.iter().flatten().filter(|f| !f.refused_aliases.is_empty()) {
        log::warn!("the font {} doesn't answer to {:?}: another font holds them", f.name, f.refused_aliases);
    }
}

/// What to download for `families`: each file of the manifest one of them names (loosely), once, with every name
/// the manifest gives that file (a font with two names is registered under both); and the families the manifest
/// doesn't serve (the engine's bundled fonts, or a font the library doesn't have).
pub fn plan(families: &[String], served: &[ServedFont]) -> (Vec<(ServedFont, Vec<String>)>, Vec<String>) {
    let mut names: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
    for e in served {
        names.entry(e.file.as_str()).or_default().insert(e.family.clone());
    }
    let mut files: Vec<(ServedFont, Vec<String>)> = vec![];
    let mut unserved = vec![];
    for f in families {
        let k = key(f);
        let mine: Vec<&ServedFont> = served.iter().filter(|e| key(&e.family) == k).collect();
        if mine.is_empty() {
            unserved.push(f.clone());
        }
        for e in mine {
            if !files.iter().any(|(x, _)| x.file == e.file) {
                let mut n: Vec<String> = names.get(e.file.as_str()).map(|s| s.iter().cloned().collect()).unwrap_or_default();
                // (the name the page asks for too, as it writes it)
                if !n.iter().any(|x| x == f) {
                    n.push(f.clone());
                }
                files.push((e.clone(), n));
            }
        }
    }
    (files, unserved)
}

/// The manifest's SHA-256 of a file (its Subresource Integrity, `sha256-<base64>`) checked against `bytes`; a line
/// without one passes.
pub fn intact(e: &ServedFont, bytes: &[u8]) -> bool {
    use base64::Engine as _;
    let Some(want) = &e.integrity else { return true };
    let hex = photocraft_text::sha256::sha256_hex(bytes);
    let raw: Vec<u8> = (0..hex.len() / 2).filter_map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).ok()).collect();
    *want == format!("sha256-{}", base64::engine::general_purpose::STANDARD.encode(raw))
}

/// A font file's name in the disk cache: its manifest path's hash and its own name (readable when looked at).
pub fn cache_name(file: &str) -> String {
    let base: String =
        file.rsplit('/').next().unwrap_or(file).chars().map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' { c } else { '_' }).collect();
    format!("{:016x}-{base}", crate::platform::fnv(file))
}

/// A font file of the work: its name, its bytes and every name the manifest gives it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct File {
    pub name: String,
    pub bytes: Vec<u8>,
    pub names: Vec<String>,
}

/// What loading a work's fonts did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Loaded {
    /// The font files, downloaded or from the cache.
    pub files: Vec<File>,
    /// Each file's family by its name under the fonts folder (`komika.ttf`: a tag's font is a file).
    pub families: HashMap<String, String>,
    /// Of them, read from the disk cache.
    pub cached: usize,
    /// Files that couldn't be had: (family, why).
    pub failed: Vec<(String, String)>,
    pub ms: f64,
}

/// What's known of the fonts while the app runs: the server's manifest, what's been read of each file. A font is read and
/// checked once; a page of a work already seen waits for nothing here.
#[derive(Default)]
pub struct Known {
    manifest: Option<String>,
    /// The manifest asked for again this run.
    fresh: bool,
    /// Files read and checked, by the manifest's path.
    files: HashMap<String, File>,
}

pub type Shared = std::sync::Arc<std::sync::Mutex<Known>>;

/// How many font files come down at once.
const AT_ONCE: usize = 4;

fn manifest_name(c: &crate::api::Client) -> String {
    format!("manifest-{:016x}.txt", crate::platform::fnv(c.base()))
}

/// The server's manifest as it is now: the copy kept on this PC while its version is the same (nothing comes down).
pub async fn manifest_text(c: &crate::api::Client) -> Result<String, String> {
    let (name, tag_name) = (manifest_name(c), format!("{}.tag", manifest_name(c)));
    let kept = crate::platform::font_get(&name).map(|b| String::from_utf8_lossy(&b).into_owned());
    let tag = kept.as_ref().and_then(|_| crate::platform::font_get(&tag_name)).map(|t| String::from_utf8_lossy(&t).into_owned());
    match (c.bytes_unless(&c.url("fonts/manifest.txt", &[]), tag.as_deref()).await.map_err(|e| e.to_string())?, kept) {
        (None, Some(m)) => Ok(m),
        (None, None) => Err("el servidor no mandó la lista de fuentes".into()),
        (Some((b, tag)), _) => {
            let m = String::from_utf8_lossy(&b).into_owned();
            crate::platform::font_put(&name, m.as_bytes());
            if let Some(t) = tag {
                crate::platform::font_put(&tag_name, t.as_bytes());
            }
            Ok(m)
        }
    }
}

async fn ask_manifest(c: &crate::api::Client, known: &Shared) -> Result<String, String> {
    let m = manifest_text(c).await?;
    let mut k = known.lock().unwrap_or_else(|e| e.into_inner());
    k.manifest = Some(m.clone());
    k.fresh = true;
    Ok(m)
}

/// The manifest: the one this run knows or the last one kept here, right away, asked for again once a run; with nothing
/// kept, or a family it doesn't name (a font uploaded since, here or by someone else), the server's is waited for.
async fn manifest(c: &crate::api::Client, known: &Shared, want: &[String]) -> Result<Vec<ServedFont>, String> {
    let name = manifest_name(c);
    let (kept, fresh) = {
        let k = known.lock().unwrap_or_else(|e| e.into_inner());
        (k.manifest.clone(), k.fresh)
    };
    let kept = kept.or_else(|| crate::platform::font_get(&name).map(|b| String::from_utf8_lossy(&b).into_owned()));
    let parsed = kept.as_deref().map(|m| parse_manifest(m).0);
    let names_all = parsed.as_ref().is_some_and(|s| want.iter().all(|f| s.iter().any(|e| key(&e.family) == key(f))));
    match parsed {
        Some(s) if names_all => {
            known.lock().unwrap_or_else(|e| e.into_inner()).manifest = kept;
            if !fresh {
                // (in its own time: what comes of it serves the next page)
                let (c, known) = (c.clone(), known.clone());
                crate::platform::spawn(async move {
                    let _ = ask_manifest(&c, &known).await;
                });
            }
            Ok(s)
        }
        // (the kept one is still better than none when the server can't be reached)
        Some(s) => Ok(ask_manifest(c, known).await.map_or(s, |m| parse_manifest(&m).0)),
        None => ask_manifest(c, known).await.map(|m| parse_manifest(&m).0),
    }
}

/// A file of the manifest: known already, from the disk cache or downloaded (and kept there), checked against its SHA-256.
async fn one_file(c: &crate::api::Client, e: &ServedFont, names: Vec<String>, known: &Shared) -> (Result<File, (String, String)>, bool) {
    let short = e.file.rsplit('/').next().unwrap_or(&e.file).to_string();
    if let Some(f) = known.lock().unwrap_or_else(|x| x.into_inner()).files.get(&e.file) {
        return (Ok(File { names, ..f.clone() }), true);
    }
    let name = cache_name(&e.file);
    let kept = crate::editor::off_frame(|| crate::platform::font_get(&name).filter(|b| intact(e, b)));
    let from_cache = kept.is_some();
    let bytes = match kept {
        Some(b) => b,
        None => match c.bytes(&c.url(&url_path(&e.file), &[])).await {
            Ok(b) if intact(e, &b) => {
                crate::platform::font_put(&name, &b);
                b
            }
            Ok(_) => return (Err((e.family.clone(), "el archivo no coincide con el de la biblioteca".into())), false),
            Err(err) => return (Err((e.family.clone(), err.to_string())), false),
        },
    };
    let f = File { name: short, bytes, names };
    known.lock().unwrap_or_else(|x| x.into_inner()).files.insert(e.file.clone(), f.clone());
    (Ok(f), from_cache)
}

async fn files_of(c: &crate::api::Client, plan: Vec<(ServedFont, Vec<String>)>, known: &Shared, out: &mut Loaded) {
    use futures_util::StreamExt as _;
    let mut got = futures_util::stream::iter(plan.into_iter().map(|(e, names)| async move { one_file(c, &e, names, known).await })).buffered(AT_ONCE);
    while let Some((f, cached)) = got.next().await {
        match f {
            Ok(f) => {
                out.files.push(f);
                out.cached += cached as usize;
            }
            Err(why) => out.failed.push(why),
        }
    }
}

/// The fonts page texts use (`families`): all the page's documents wait for. Each file's family comes with them, for a tag's
/// font file.
pub async fn load_page(c: &crate::api::Client, families: &[String], known: &Shared) -> Result<Loaded, String> {
    let t = web_time::Instant::now();
    let served = manifest(c, known, families).await?;
    let (files, _) = plan(families, &served);
    let mut out =
        Loaded { families: served.iter().map(|e| (e.file.trim_start_matches("fonts/").to_string(), e.family.clone())).collect(), ..Loaded::default() };
    files_of(c, files, known, &mut out).await;
    out.ms = t.elapsed().as_secs_f64() * 1000.0;
    Ok(out)
}

/// All of a work's fonts at once (a job over a whole chapter).
pub async fn load_work(c: &crate::api::Client, work: &str) -> Result<Loaded, String> {
    let t = web_time::Instant::now();
    let known = Shared::default();
    let resp = c.work_fonts(work).await.map_err(|e| e.to_string())?;
    let served = manifest(c, &known, &[]).await?;
    let (files, _) = plan(&work_families(&resp, &served), &served);
    let mut out =
        Loaded { families: served.iter().map(|e| (e.file.trim_start_matches("fonts/").to_string(), e.family.clone())).collect(), ..Loaded::default() };
    files_of(c, files, &known, &mut out).await;
    out.ms = t.elapsed().as_secs_f64() * 1000.0;
    Ok(out)
}

/// The rest of the work's fonts (the tags', the other pages'), after the page is open: what a new text may take. Without
/// `had`: those a page already got.
pub async fn load_rest(c: &crate::api::Client, work: &str, had: &[String], known: &Shared) -> Result<Loaded, String> {
    let resp = c.work_fonts(work).await.map_err(|e| e.to_string())?;
    let served = manifest(c, known, &[]).await?;
    let (files, _) = plan(&work_families(&resp, &served), &served);
    let files = files.into_iter().filter(|(e, _)| !had.iter().any(|h| e.file.rsplit('/').next() == Some(h.as_str()))).collect();
    let mut out = Loaded::default();
    files_of(c, files, known, &mut out).await;
    Ok(out)
}

/// A type layer whose font the engine can't supply: its address (`lang_es/fragment_4_1`) and the fonts it asks for.
#[derive(Clone, Debug, PartialEq)]
pub struct Missing {
    pub layer: String,
    pub fonts: Vec<String>,
}

/// The type layers of a document.inspect tree that use one of `families` (Capishot's missing ones: drawn in a
/// fallback face), by their address.
pub fn missing(tree: &Value, families: &[String]) -> Vec<Missing> {
    fn walk(layers: &[Value], prefix: &str, families: &[String], out: &mut Vec<Missing>) {
        for l in layers {
            let name = l["name"].as_str().unwrap_or_default();
            let path = if prefix.is_empty() { name.to_string() } else { format!("{prefix}/{name}") };
            if let Some(f) = l["text"]["font"].as_str().filter(|f| families.iter().any(|m| m == f)) {
                out.push(Missing { layer: path.clone(), fonts: vec![f.to_string()] });
            }
            walk(l["children"].as_array().map_or(&[], Vec::as_slice), &path, families, out);
        }
    }
    let mut out = vec![];
    walk(tree.as_array().map_or(&[], Vec::as_slice), "", families, &mut out);
    out
}

/// What the page's panel says of them, in one line: the fonts, and how many texts each leaves in a fallback face.
pub fn missing_line(m: &[Missing]) -> Option<String> {
    if m.is_empty() {
        return None;
    }
    let mut by: BTreeMap<&str, usize> = BTreeMap::new();
    for x in m {
        for f in &x.fonts {
            *by.entry(f.as_str()).or_default() += 1;
        }
    }
    let list: Vec<String> = by.iter().map(|(f, n)| if *n == 1 { format!("{f} (1 texto)") } else { format!("{f} ({n} textos)") }).collect();
    Some(format!("Sin su fuente, con otra en su lugar: {}", list.join(", ")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const MANIFEST: &str = "# comment\n\
        Tally Text Bold | 1 | fonts/Tally Text Bold 1.ttf | Latn | - | - | - | fuentes\n\
        Tally Text Bold1 | 1 | fonts/Tally Text Bold 1.ttf | Latn | - | - | - | fuentes\n\
        CC Wild Words | Roman | fonts/CCWildWords-Roman.ttf | Latn | - | - | - | fuentes\n\
        CC Wild Words | Bold | fonts/CCWildWords-Bold.ttf | Latn | - | - | - | fuentes\n\
        Komika | Regular | fonts/komika.ttf | Latn | - | - | - | fuentes\n";

    #[test]
    fn the_works_families_and_their_files() {
        let (served, _) = parse_manifest(MANIFEST);
        assert_eq!(key("Ánima Sans-Bold 2"), "animasansbold2");
        let resp = json!({"roles": [{"role": "dialogo", "fuente": "komika.ttf"}, {"role": "x", "fuente": ""}],
            "families": [{"family": "cc wild words", "pages": 4}, {"family": "Komika", "pages": 1}, {"family": "Tally Text Bold", "pages": 1}, {"family": "Arial", "pages": 1}]});
        let fams = work_families(&resp, &served);
        // (the role's font first, then by use; Komika once, loosely)
        assert_eq!(fams, ["Komika", "cc wild words", "Tally Text Bold", "Arial"]);
        let (files, unserved) = plan(&fams, &served);
        let got: Vec<(&str, Vec<String>)> = files.iter().map(|(e, n)| (e.file.as_str(), n.clone())).collect();
        assert_eq!(
            got,
            [
                ("fonts/komika.ttf", vec!["Komika".to_string()]),
                ("fonts/CCWildWords-Roman.ttf", vec!["CC Wild Words".to_string(), "cc wild words".into()]),
                ("fonts/CCWildWords-Bold.ttf", vec!["CC Wild Words".to_string(), "cc wild words".into()]),
                // one file, both of its manifest names
                ("fonts/Tally Text Bold 1.ttf", vec!["Tally Text Bold".to_string(), "Tally Text Bold1".into()]),
            ]
        );
        assert_eq!(unserved, ["Arial"]);
    }

    #[test]
    fn a_cached_file_is_checked_against_the_manifest() {
        let bytes = b"not really a font".to_vec();
        let hex = photocraft_text::sha256::sha256_hex(&bytes);
        let (served, _) = parse_manifest(&format!("F | R | fonts/f.ttf | Latn | - | - | {hex} | x\nG | R | fonts/g.ttf | Latn | - | - | - | x\n"));
        assert!(intact(&served[0], &bytes));
        assert!(!intact(&served[0], b"another file"));
        // (no SHA-256 in the line: nothing to check)
        assert!(intact(&served[1], b"anything"));
        assert_eq!(cache_name("fonts/Tally Text Bold 1.ttf"), format!("{:016x}-Tally_Text_Bold_1.ttf", crate::platform::fnv("fonts/Tally Text Bold 1.ttf")));
        assert_ne!(cache_name("fonts/a/x.ttf"), cache_name("fonts/b/x.ttf"));
    }

    #[test]
    fn a_font_given_to_the_page_draws_its_layer_and_one_missing_is_told() {
        // a real font file (the app's own), no system fonts
        capishot_host::fonts::use_system_fonts(false);
        let bricolage = include_bytes!("../assets/fonts/BricolageGrotesque-Regular.ttf").to_vec();
        let mut h = capishot_host::Host::new();
        h.execute("file.new", json!({"width": 200, "height": 100})).unwrap();
        let doc = h.active_document().unwrap();
        let r = h.execute("type.create", json!({"text": "Hola", "x": 10, "y": 50, "font": "Bricolage Grotesque", "size": 20})).unwrap();
        h.execute("layer.setProps", json!({"layer": r["layer"], "name": "fragment_1_0"})).unwrap();
        let missing_now = |h: &capishot_host::Host| {
            let fams: Vec<String> = h.fonts_ready(doc).unwrap().missing.into_iter().map(|m| m.family).collect();
            missing(&h.inspect(doc, Default::default()).unwrap()["layers"], &fams)
        };
        let m = missing_now(&h);
        assert_eq!(m, [Missing { layer: "fragment_1_0".into(), fonts: vec!["Bricolage Grotesque".into()] }]);
        assert_eq!(missing_line(&m).unwrap(), "Sin su fuente, con otra en su lugar: Bricolage Grotesque (1 texto)");
        // the file's own family is "Bricolage Grotesque 96pt ExtraBold": the manifest's name for it goes in too
        let file = capishot_host::fonts::FontFile::new("BricolageGrotesque-Regular.ttf", bricolage).with_aliases(vec!["Bricolage Grotesque".into()]);
        let (got, _) = h.add_document_fonts(doc, vec![file]).unwrap();
        assert_eq!(got[0].as_ref().unwrap().aliases, ["Bricolage Grotesque"]);
        assert_eq!(missing_now(&h), []);
        assert_eq!(missing_line(&[]), None);
    }
}
