//! The fonts installed on this PC, for the picker's En esta PC. Capishot runs with system fonts off (app.rs), so nothing here is
//! ever drawn from the PC's copy: a font chosen goes to the studio's library first (what Subir fuente does) and from then on it's
//! the library's file, the same for the server's picture and for everyone. The list is read in a thread, once, and kept by
//! each file's size and date, so the next run reads only what changed. Names as `pipeline/psd/fonts.py` reads them, or a font
//! here wouldn't be recognised in the manifest once uploaded.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// The most the server takes (`src/projectcfg.rs` FONT_MAX).
pub const MOST_BYTES: usize = 25 << 20;

/// A face of a font file on this PC.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PcFont {
    pub path: String,
    /// Its place in a collection (`.ttc`), 0 in a plain file.
    pub index: u32,
    pub family: String,
    pub face: String,
    /// The font's own flags let it be embedded.
    pub allowed: bool,
}

impl PcFont {
    /// As the picker says a font: the face when it isn't the plain one.
    pub fn name(&self) -> String {
        if face_key(&self.face).is_empty() { self.family.clone() } else { format!("{} {}", self.family, self.face) }
    }

    /// The name its picture goes by in the previews (`fontpreview`).
    pub fn preview_file(&self) -> String {
        format!("{PREVIEW_MARK}{}:{}", self.index, self.path)
    }
}

const PREVIEW_MARK: &str = "pc:";

/// A preview's file on this PC, when it is one: (path, index).
pub fn preview_source(file: &str) -> Option<(&str, u32)> {
    let (index, path) = file.strip_prefix(PREVIEW_MARK)?.split_once(':')?;
    Some((path, index.parse().ok()?))
}

fn face_key(face: &str) -> String {
    let k = crate::fonts::key(face);
    if k == "regular" || k == "normal" { String::new() } else { k }
}

/// A family and face for comparing, however they're spelled.
pub fn have_key(family: &str, face: &str) -> String {
    format!("{}|{}", crate::fonts::key(family), face_key(face))
}

/// What the library has, by every name the manifest gives its files, whatever those files are called.
pub fn manifest_keys(manifest: &str) -> HashSet<String> {
    manifest
        .lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .filter_map(|l| {
            let mut f = l.split('|').map(str::trim);
            Some(have_key(f.next()?, f.next()?))
        })
        .collect()
}

/// The library's file of that family and face, when the manifest has it.
pub fn manifest_file(manifest: &str, family: &str, face: &str) -> Option<String> {
    let want = have_key(family, face);
    manifest.lines().filter(|l| !l.trim_start().starts_with('#')).find_map(|l| {
        let mut f = l.split('|').map(str::trim);
        let (fam, sty, file) = (f.next()?, f.next()?, f.next()?);
        (have_key(fam, sty) == want).then(|| file.trim_start_matches("fonts/").to_string())
    })
}

/// The fonts to offer: what the library doesn't have, by index in `all`, with the name it's searched by.
pub fn offered(all: &[PcFont], have: &HashSet<String>) -> Vec<(usize, String)> {
    all.iter().enumerate().filter(|(_, f)| !have.contains(&have_key(&f.family, &f.face))).map(|(i, f)| (i, f.name())).collect()
}

/// A `name` table's string as fontTools gives it to fonts.py: the first of `ids` in Windows' English, else in Mac's Roman.
fn name_of(face: &ttf_parser::Face<'_>, ids: &[u16]) -> String {
    use ttf_parser::PlatformId::{Macintosh, Windows};
    for id in ids {
        for win in [true, false] {
            let hit = face.names().into_iter().find(|n| {
                n.name_id == *id
                    && if win {
                        n.platform_id == Windows && n.encoding_id == 1 && n.language_id == 0x409
                    } else {
                        n.platform_id == Macintosh && n.encoding_id == 0 && n.language_id == 0
                    }
            });
            if let Some(n) = hit {
                let text = if win {
                    String::from_utf16_lossy(&n.name.as_chunks::<2>().0.iter().map(|c| u16::from_be_bytes(*c)).collect::<Vec<_>>())
                } else {
                    n.name.iter().map(|&c| c as char).collect()
                };
                return text.trim().to_string();
            }
        }
    }
    String::new()
}

/// Whether the font's own flags let it travel inside a document (OS/2 fsType): Restricted doesn't; bitmaps only, neither, its
/// letters are outlines here.
fn embeddable(face: &ttf_parser::Face<'_>) -> bool {
    !matches!(face.permissions(), Some(ttf_parser::Permissions::Restricted)) && face.is_outline_embedding_allowed()
}

/// Each face in a font file (several in a collection), those with a name the manifest would list and that are for people to
/// choose (Windows' `@` faces are the vertical copies, a leading dot is hidden on purpose).
pub fn faces_of(path: &str, bytes: &[u8]) -> Vec<PcFont> {
    let n = ttf_parser::fonts_in_collection(bytes).unwrap_or(1);
    (0..n)
        .filter_map(|index| {
            let face = ttf_parser::Face::parse(bytes, index).ok()?;
            let family = name_of(&face, &[16, 1]);
            if family.is_empty() || family.starts_with(['.', '@']) {
                return None;
            }
            let shown = name_of(&face, &[17, 2]);
            Some(PcFont { path: path.to_string(), index, family, face: if shown.is_empty() { "Regular".into() } else { shown }, allowed: embeddable(&face) })
        })
        .collect()
}

/// One face of a collection as a file of its own: the library takes `.ttf` and `.otf`, and a collection's file may hold fonts
/// nobody chose. None: not a sound collection.
pub fn collection_face(bytes: &[u8], index: u32) -> Option<Vec<u8>> {
    let u16_at = |o: usize| -> Option<u16> { Some(u16::from_be_bytes(bytes.get(o..o + 2)?.try_into().ok()?)) };
    let u32_at = |o: usize| -> Option<u32> { Some(u32::from_be_bytes(bytes.get(o..o + 4)?.try_into().ok()?)) };
    let at = u32_at(12 + 4 * index as usize)? as usize;
    let tables = u16_at(at + 4)? as usize;
    let mut out = bytes.get(at..at + 12 + 16 * tables)?.to_vec();
    let mut head = None;
    for t in 0..tables {
        let rec = at + 12 + 16 * t;
        let (off, len) = (u32_at(rec + 8)? as usize, u32_at(rec + 12)? as usize);
        let new_off = out.len();
        out.extend_from_slice(bytes.get(off..off.checked_add(len)?)?);
        out.resize(out.len().div_ceil(4) * 4, 0);
        out[12 + 16 * t + 8..12 + 16 * t + 12].copy_from_slice(&(new_off as u32).to_be_bytes());
        if bytes.get(rec..rec + 4)? == b"head" && len >= 12 {
            head = Some(new_off);
        }
    }
    // (the whole file's checksum, in `head`: it changes with the file's layout)
    if let Some(h) = head {
        out[h + 8..h + 12].fill(0);
        let sum = out.chunks(4).fold(0u32, |s, c| {
            let mut w = [0u8; 4];
            w[..c.len()].copy_from_slice(c);
            s.wrapping_add(u32::from_be_bytes(w))
        });
        out[h + 8..h + 12].copy_from_slice(&0xB1B0_AFBAu32.wrapping_sub(sum).to_be_bytes());
    }
    ttf_parser::Face::parse(&out, 0).ok()?;
    Some(out)
}

/// What goes up for `font`: (file name, bytes): the file as it is, a collection's face on its own. None: it can't be read as a font.
pub fn upload_form(font: &PcFont, bytes: Vec<u8>) -> Option<(String, Vec<u8>)> {
    if ttf_parser::fonts_in_collection(&bytes).is_none() {
        ttf_parser::Face::parse(&bytes, 0).ok()?;
        let name = Path::new(&font.path).file_name()?.to_str()?.to_string();
        return Some((name, bytes));
    }
    let out = collection_face(&bytes, font.index)?;
    let ext = if out.starts_with(b"OTTO") { "otf" } else { "ttf" };
    let safe: String = font.name().chars().filter(|c| c.is_alphanumeric() || *c == ' ' || *c == '-').collect::<String>().replace(' ', "-");
    Some((format!("{safe}.{ext}"), out))
}

/// Another name for a file whose name the library already uses for another font.
pub fn other_name(name: &str, bytes: &[u8]) -> String {
    let (stem, ext) = name.rsplit_once('.').unwrap_or((name, "ttf"));
    format!("{stem}-{:08x}.{ext}", crate::platform::fnv_bytes(bytes) as u32)
}

/// Where this PC keeps its fonts (`CAPIKOMA_PC_FONTS`, a list of folders, for trying it where there are none).
pub fn folders() -> Vec<PathBuf> {
    if let Some(list) = std::env::var_os("CAPIKOMA_PC_FONTS") {
        return std::env::split_paths(&list).collect();
    }
    let at = |var: &str, rest: &[&str]| std::env::var_os(var).map(|v| rest.iter().fold(PathBuf::from(v), |p, r| p.join(r)));
    if cfg!(windows) { [at("WINDIR", &["Fonts"]), at("LOCALAPPDATA", &["Microsoft", "Windows", "Fonts"])].into_iter().flatten().collect() } else { vec![] }
}

/// What's known of a file read before: (size, date, its faces).
pub type Kept = HashMap<String, (u64, u64, Vec<PcFont>)>;

fn is_font_file(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| ["ttf", "otf", "ttc", "otc"].contains(&e.to_ascii_lowercase().as_str()))
}

/// The folders' fonts, each once, by name; only a file not in `kept` as it is now is read. -> (the list, what to keep).
pub fn read_folders(folders: &[PathBuf], kept: &Kept) -> (Vec<PcFont>, Kept) {
    let mut now = Kept::new();
    for dir in folders {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            let (Some(path), Ok(meta)) = (p.to_str().map(str::to_string), e.metadata()) else { continue };
            if !is_font_file(&p) || !meta.is_file() || now.contains_key(&path) {
                continue;
            }
            let date = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
            let faces = match kept.get(&path) {
                Some((size, at, faces)) if *size == meta.len() && *at == date => faces.clone(),
                _ => std::fs::read(&p).map(|b| faces_of(&path, &b)).unwrap_or_default(),
            };
            now.insert(path, (meta.len(), date, faces));
        }
    }
    let mut all: Vec<PcFont> = now.values().flat_map(|(_, _, f)| f.iter().cloned()).collect();
    all.sort_by_cached_key(|f| (f.family.to_lowercase(), !face_key(&f.face).is_empty(), f.face.to_lowercase(), f.path.clone(), f.index));
    let mut seen = HashSet::new();
    all.retain(|f| seen.insert(have_key(&f.family, &f.face)));
    (all, now)
}

/// This PC's list, off the frame: what was kept from the last run, the rest read.
#[cfg(not(target_arch = "wasm32"))]
pub fn scan() -> Vec<PcFont> {
    let kept: Kept = crate::platform::load_kept("pc-fonts", "capikoma").and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default();
    let (all, now) = read_folders(&folders(), &kept);
    if now != kept
        && let Ok(j) = serde_json::to_string(&now)
    {
        crate::platform::save_kept("pc-fonts", "capikoma", &j);
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    const FONT: &[u8] = include_bytes!("../assets/fonts/BricolageGrotesque-Regular.ttf");
    const FAMILY: &str = "Bricolage Grotesque 96pt ExtraBold";

    fn table(bytes: &[u8], tag: &[u8; 4]) -> Option<(usize, usize)> {
        let n = u16::from_be_bytes([bytes[4], bytes[5]]) as usize;
        (0..n).map(|t| 12 + 16 * t).find(|r| &bytes[*r..*r + 4] == tag).map(|r| {
            let at = |o: usize| u32::from_be_bytes(bytes[o..o + 4].try_into().unwrap()) as usize;
            (at(r + 8), at(r + 12))
        })
    }

    /// `FONT` with OS/2's fsType set.
    fn with_flags(flags: u16) -> Vec<u8> {
        let mut b = FONT.to_vec();
        let (os2, _) = table(&b, b"OS/2").unwrap();
        b[os2 + 8..os2 + 10].copy_from_slice(&flags.to_be_bytes());
        b
    }

    /// Two copies of `FONT` as a collection.
    fn collection() -> Vec<u8> {
        let n = u16::from_be_bytes([FONT[4], FONT[5]]) as usize;
        let dir = 12 + 16 * n;
        let mut out = b"ttcf\0\x01\0\0\0\0\0\x02".to_vec();
        let (one, two) = (20u32, 20 + dir as u32);
        out.extend_from_slice(&one.to_be_bytes());
        out.extend_from_slice(&two.to_be_bytes());
        // (both directories name the same tables, as a real collection shares them)
        let tables_at = 20 + 2 * dir;
        let mut heads = FONT[..dir].to_vec();
        for t in 0..n {
            let r = 12 + 16 * t;
            let off = u32::from_be_bytes(heads[r + 8..r + 12].try_into().unwrap()) as usize;
            heads[r + 8..r + 12].copy_from_slice(&((off - dir + tables_at) as u32).to_be_bytes());
        }
        out.extend_from_slice(&heads);
        out.extend_from_slice(&heads);
        out.extend_from_slice(&FONT[dir..]);
        out
    }

    #[test]
    fn a_files_family_and_face_are_read_as_the_server_reads_them() {
        let got = faces_of("x.ttf", FONT);
        assert_eq!((got.len(), got[0].family.as_str(), got[0].face.as_str(), got[0].allowed), (1, FAMILY, "Regular", true));
        assert_eq!(got[0].name(), FAMILY);
        assert!(faces_of("x.ttf", b"not a font").is_empty());
    }

    #[test]
    fn a_fonts_own_flags_say_whether_it_goes() {
        for (flags, allowed) in [(0, true), (4, true), (8, true), (2, false), (0x200 | 8, false)] {
            assert_eq!(faces_of("x.ttf", &with_flags(flags))[0].allowed, allowed, "fsType {flags:#x}");
        }
    }

    #[test]
    fn a_collections_faces_are_listed_and_go_up_one_by_one() {
        let c = collection();
        let faces = faces_of("c.ttc", &c);
        assert_eq!(faces.iter().map(|f| f.index).collect::<Vec<_>>(), [0, 1]);
        let (name, bytes) = upload_form(&faces[1], c).unwrap();
        assert_eq!(name, "Bricolage-Grotesque-96pt-ExtraBold.ttf");
        // (a plain file, the same font, one the server takes)
        assert!(bytes.starts_with(&[0, 1, 0, 0]));
        assert!(ttf_parser::fonts_in_collection(&bytes).is_none());
        assert_eq!(faces_of("o.ttf", &bytes)[0].family, FAMILY);
        assert!(crate::fontpreview::draw(&bytes, "Hola", 40.0).is_some());
        // (its whole-file checksum is right)
        let sum = bytes.chunks(4).fold(0u32, |s, c| {
            let mut w = [0u8; 4];
            w[..c.len()].copy_from_slice(c);
            s.wrapping_add(u32::from_be_bytes(w))
        });
        assert_eq!(sum, 0xB1B0_AFBA);
        assert!(collection_face(b"ttcf\0\x01\0\0\0\0\0\x02\xff\xff\xff\xff", 0).is_none(), "a broken one is no panic");
    }

    #[test]
    fn a_plain_file_goes_as_it_is() {
        let f = &faces_of("C:/Windows/Fonts/arial.ttf", FONT)[0];
        let path = std::env::temp_dir().join("capikoma-pcfonts-plain").join("arial.ttf");
        let f = PcFont { path: path.to_str().unwrap().into(), ..f.clone() };
        assert_eq!(upload_form(&f, FONT.to_vec()), Some(("arial.ttf".to_string(), FONT.to_vec())));
        assert_eq!(upload_form(&f, b"nada".to_vec()), None);
    }

    #[test]
    fn what_the_library_has_under_any_file_name_isnt_offered() {
        let f = |family: &str, face: &str| PcFont { path: format!("{family}{face}.ttf"), index: 0, family: family.into(), face: face.into(), allowed: true };
        let all = [f("Arial", "Regular"), f("Arial", "Bold"), f("Times New Roman", "Regular"), f("Comic Sans MS", "Regular")];
        let m = "# note\narial | Regular | fonts/Otra carpeta/copia7.ttf | Latn\nTimes New Roman PS | Bold | fonts/t.ttf\nTIMES NEW ROMAN | Normal | fonts/t2.ttf\n";
        let names: Vec<String> = offered(&all, &manifest_keys(m)).into_iter().map(|(_, n)| n).collect();
        assert_eq!(names, ["Arial Bold", "Comic Sans MS"]);
        assert_eq!(manifest_file(m, "Arial", "Regular").as_deref(), Some("Otra carpeta/copia7.ttf"));
        assert_eq!(manifest_file(m, "Arial", "Bold"), None);
    }

    #[test]
    fn a_folder_is_read_once_and_the_kept_list_answers_after() {
        let dir = std::env::temp_dir().join(format!("capikoma-pcfonts-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.ttf"), FONT).unwrap();
        std::fs::write(dir.join("b copy.TTF"), FONT).unwrap();
        std::fs::write(dir.join("c.ttc"), collection()).unwrap();
        std::fs::write(dir.join("notes.txt"), "nada").unwrap();
        std::fs::write(dir.join("broken.ttf"), "nada").unwrap();
        let folders = [dir.clone(), dir.join("isnt-there")];
        let (all, kept) = read_folders(&folders, &Kept::new());
        assert_eq!(all.len(), 1, "one name, however many copies: {all:?}");
        assert_eq!(kept.len(), 4);
        // (what's kept isn't read again: a different family under the same size and date says so)
        let mut known = kept.clone();
        known.values_mut().for_each(|(_, _, faces)| faces.iter_mut().for_each(|f| f.family = "Kept".into()));
        let (again, _) = read_folders(&folders, &known);
        assert_eq!(again[0].family, "Kept");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_previews_file_says_where_it_is() {
        let f = PcFont { path: "C:\\Windows\\Fonts\\a.ttc".into(), index: 2, family: "A".into(), face: "Bold".into(), allowed: true };
        assert_eq!(preview_source(&f.preview_file()), Some(("C:\\Windows\\Fonts\\a.ttc", 2)));
        assert_eq!(preview_source("Otra/a.ttf"), None);
    }
}
