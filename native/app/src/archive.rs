//! ZIP and CBZ read entry by entry, as web/zip.js reads them: the central directory says where each file is, only that
//! part is read and inflated. Stored and deflate entries, ZIP64 for archives over 4 GB, names in UTF-8 or the old DOS
//! code page. Enough for the page archives a chapter comes in; RAR, 7z and the rest are said not to be read (the web
//! reads none of them either).

/// Where an archive's bytes come from: a file on the desktop, the bytes the browser handed over.
pub trait At {
    fn size(&self) -> u64;
    fn read_at(&mut self, at: u64, n: usize) -> Result<Vec<u8>, String>;
}

impl At for &[u8] {
    fn size(&self) -> u64 {
        self.len() as u64
    }

    fn read_at(&mut self, at: u64, n: usize) -> Result<Vec<u8>, String> {
        let a = (at as usize).min(self.len());
        Ok(self[a..(a + n).min(self.len())].to_vec())
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl At for std::fs::File {
    fn size(&self) -> u64 {
        self.metadata().map(|m| m.len()).unwrap_or(0)
    }

    fn read_at(&mut self, at: u64, n: usize) -> Result<Vec<u8>, String> {
        use std::io::{Read, Seek, SeekFrom};
        self.seek(SeekFrom::Start(at)).map_err(|e| e.to_string())?;
        let mut out = Vec::with_capacity(n);
        self.take(n as u64).read_to_end(&mut out).map_err(|e| e.to_string())?;
        Ok(out)
    }
}

/// A file in an archive (folders are left out).
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub path: String,
    pub size: u64,
    csize: u64,
    method: u16,
    encrypted: bool,
    offset: u64,
}

fn u16_at(b: &[u8], i: usize) -> u16 {
    b.get(i..i + 2).map_or(0, |s| u16::from_le_bytes([s[0], s[1]]))
}

fn u32_at(b: &[u8], i: usize) -> u32 {
    b.get(i..i + 4).map_or(0, |s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn u64_at(b: &[u8], i: usize) -> u64 {
    b.get(i..i + 8).map_or(0, |s| u64::from_le_bytes(s.try_into().unwrap_or([0; 8])))
}

/// The files of the archive `name` (said in its errors).
pub fn list(src: &mut impl At, name: &str) -> Result<Vec<Entry>, String> {
    let bad = || format!("{name}: no es un ZIP válido");
    let size = src.size();
    let tail = size.min(65_557 + 20);
    let v = src.read_at(size - tail, tail as usize)?;
    let eocd = (0..v.len().saturating_sub(21)).rev().find(|&i| u32_at(&v, i) == 0x0605_4b50).ok_or_else(bad)?;
    let (mut count, mut cd_size, mut cd_off) = (u16_at(&v, eocd + 10) as u64, u32_at(&v, eocd + 12) as u64, u32_at(&v, eocd + 16) as u64);
    if cd_off == 0xffff_ffff || count == 0xffff {
        // ZIP64: the locator sits right before the end record
        if eocd >= 20 && u32_at(&v, eocd - 20) == 0x0706_4b50 {
            let r = src.read_at(u64_at(&v, eocd - 12), 56)?;
            (count, cd_size, cd_off) = (u64_at(&r, 32), u64_at(&r, 40), u64_at(&r, 48));
        }
    }
    if cd_off + cd_size > size {
        return Err(bad());
    }
    let cd = src.read_at(cd_off, cd_size as usize)?;
    let mut out = vec![];
    let mut p = 0;
    for _ in 0..count {
        if p + 46 > cd.len() || u32_at(&cd, p) != 0x0201_4b50 {
            break;
        }
        let (flags, method) = (u16_at(&cd, p + 8), u16_at(&cd, p + 10));
        let (mut csize, mut size) = (u32_at(&cd, p + 20) as u64, u32_at(&cd, p + 24) as u64);
        let (nl, xl, cl) = (u16_at(&cd, p + 28) as usize, u16_at(&cd, p + 30) as usize, u16_at(&cd, p + 32) as usize);
        let mut offset = u32_at(&cd, p + 42) as u64;
        let raw = cd.get(p + 46..p + 46 + nl).unwrap_or_default();
        let path = if flags & 0x800 != 0 { String::from_utf8_lossy(raw).into_owned() } else { utf8_or_dos(raw) };
        // the ZIP64 extra field: the sizes and offset that didn't fit in 32 bits, in this order
        let (mut x, end) = (p + 46 + nl, p + 46 + nl + xl);
        while x + 4 <= end {
            let (id, len) = (u16_at(&cd, x), u16_at(&cd, x + 2) as usize);
            if id == 1 {
                let mut q = x + 4;
                for v in [&mut size, &mut csize, &mut offset] {
                    if *v == 0xffff_ffff {
                        *v = u64_at(&cd, q);
                        q += 8;
                    }
                }
            }
            x += 4 + len;
        }
        p += 46 + nl + xl + cl;
        let path = path.replace('\\', "/");
        if path.ends_with('/') {
            continue;
        }
        out.push(Entry { path, size, csize, method, encrypted: flags & 1 != 0, offset });
    }
    Ok(out)
}

/// An entry's bytes, inflated.
pub fn read(src: &mut impl At, e: &Entry) -> Result<Vec<u8>, String> {
    if e.encrypted {
        return Err(format!("{}: el ZIP tiene contraseña", e.path));
    }
    let h = src.read_at(e.offset, 30)?;
    if u32_at(&h, 0) != 0x0403_4b50 {
        return Err(format!("{}: el ZIP está dañado", e.path));
    }
    let start = e.offset + 30 + u16_at(&h, 26) as u64 + u16_at(&h, 28) as u64;
    let data = src.read_at(start, e.csize as usize)?;
    match e.method {
        0 => Ok(data),
        8 => miniz_oxide::inflate::decompress_to_vec_with_limit(&data, e.size.max(1) as usize).map_err(|_| format!("{}: el ZIP está dañado", e.path)),
        m => Err(format!("{}: compresión {m} no soportada", e.path)),
    }
}

/// A name as UTF-8 when it is, else the old DOS code page's letters (437; the ones a Spanish name uses).
fn utf8_or_dos(b: &[u8]) -> String {
    if let Ok(s) = std::str::from_utf8(b) {
        return s.to_string();
    }
    const HI: &str = "ÇüéâäàåçêëèïîìÄÅÉæÆôöòûùÿÖÜ¢£¥₧ƒáíóúñÑªº¿⌐¬½¼¡«»";
    b.iter().map(|&c| if c < 0x80 { c as char } else { HI.chars().nth((c - 0x80) as usize).unwrap_or('_') }).collect()
}

/// A page archive the importer opens.
pub fn is_archive(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.ends_with(".zip") || n.ends_with(".cbz")
}

/// An archive the importer can't open (web/projects.js UNSUPPORTED).
pub fn unsupported(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    [".rar", ".cbr", ".7z", ".cb7", ".tar", ".gz"].iter().any(|e| n.ends_with(e))
}

/// Why a file picked is not uploaded, as the web says it.
pub fn ignored_why(path: &str) -> String {
    if unsupported(path) {
        format!("{path} (formato no soportado: usa ZIP o CBZ)")
    } else if other_image(path) {
        format!("{path} (formato no admitido: guárdala como JPG, PNG o WebP)")
    } else {
        format!("{path} (no es imagen)")
    }
}

/// An image, in a format a page can't be uploaded in.
pub fn other_image(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    [".gif", ".avif", ".tif", ".tiff", ".psd", ".psb", ".bmp", ".heic", ".jxl", ".tga", ".clip", ".kra"].iter().any(|e| n.ends_with(e))
}

/// Where an archive's file goes among the picked ones: under a folder named as the archive ("cap 1.cbz" holding
/// "01.jpg" is "cap 1/01.jpg"), once when the archive holds a folder of its own name already ("cap 1/01.jpg").
pub fn entry_path(archive: &str, entry: &str) -> String {
    let n = archive.len() - if is_archive(archive) { 4 } else { 0 };
    let root = &archive[..n];
    let leaf = crate::library::leaf(root);
    if entry.split('/').next() == Some(leaf) { format!("{}{entry}", &root[..root.len() - leaf.len()]) } else { format!("{root}/{entry}") }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A ZIP made here: (name, bytes, deflated), the general-purpose flags of each name (0x800: UTF-8).
    pub fn zip(files: &[(&[u8], &[u8], bool)]) -> Vec<u8> {
        let (mut out, mut cd) = (vec![], vec![]);
        for (name, data, deflate) in files {
            let body = if *deflate { miniz_oxide::deflate::compress_to_vec(data, 6) } else { data.to_vec() };
            let method: u16 = if *deflate { 8 } else { 0 };
            let utf8: u16 = if std::str::from_utf8(name).is_ok_and(|s| !s.is_ascii()) { 0x800 } else { 0 };
            let off = out.len() as u32;
            let head = |sig: u32, central: bool| {
                let mut h = vec![];
                h.extend(sig.to_le_bytes());
                if central {
                    h.extend(20u16.to_le_bytes());
                }
                h.extend(20u16.to_le_bytes());
                h.extend(utf8.to_le_bytes());
                h.extend(method.to_le_bytes());
                h.extend([0u8; 8]); // time, date, crc (not checked)
                h.extend((body.len() as u32).to_le_bytes());
                h.extend((data.len() as u32).to_le_bytes());
                h.extend((name.len() as u16).to_le_bytes());
                h.extend(0u16.to_le_bytes());
                if central {
                    h.extend([0u8; 6]); // comment, disk, internal attributes
                    h.extend(0u32.to_le_bytes());
                    h.extend(off.to_le_bytes());
                }
                h.extend(*name);
                h
            };
            out.extend(head(0x0403_4b50, false));
            out.extend(&body);
            cd.extend(head(0x0201_4b50, true));
        }
        let (cd_off, cd_len) = (out.len() as u32, cd.len() as u32);
        out.extend(cd);
        out.extend(0x0605_4b50u32.to_le_bytes());
        out.extend([0u8; 4]);
        out.extend((files.len() as u16).to_le_bytes());
        out.extend((files.len() as u16).to_le_bytes());
        out.extend(cd_len.to_le_bytes());
        out.extend(cd_off.to_le_bytes());
        out.extend(0u16.to_le_bytes());
        out
    }

    #[test]
    fn a_zip_lists_and_reads_its_files() {
        let page = vec![7u8; 5000];
        let z = zip(&[
            (b"cap 1/", b"", false),
            (b"cap 1/02.jpg", &page, true),
            (b"cap 1/01.jpg", b"stored", false),
            ("cap 1/créditos.png".as_bytes(), b"c", false),
            (b"cap 1\\03.jpg", b"x", false),
        ]);
        let mut src = z.as_slice();
        let es = list(&mut src, "cap 1.cbz").unwrap();
        let names: Vec<_> = es.iter().map(|e| e.path.as_str()).collect();
        assert_eq!(names, ["cap 1/02.jpg", "cap 1/01.jpg", "cap 1/créditos.png", "cap 1/03.jpg"], "folders out, backslashes as slashes");
        assert_eq!(read(&mut src, &es[0]).unwrap(), page, "deflate");
        assert_eq!(read(&mut src, &es[1]).unwrap(), b"stored");
        assert_eq!(es[0].size, 5000);
        let mut junk: &[u8] = b"no soy un zip";
        assert_eq!(list(&mut junk, "x.zip").unwrap_err(), "x.zip: no es un ZIP válido");
        let locked = Entry { encrypted: true, ..es[1].clone() };
        assert_eq!(read(&mut src, &locked).unwrap_err(), "cap 1/01.jpg: el ZIP tiene contraseña");
        assert_eq!(utf8_or_dos(&[b'a', 0xa4, b'o']), "año", "the DOS code page");
    }

    #[test]
    fn an_archives_files_go_under_its_name() {
        assert_eq!(entry_path("cap 1.cbz", "01.jpg"), "cap 1/01.jpg");
        assert_eq!(entry_path("cap 1.cbz", "cap 1/01.jpg"), "cap 1/01.jpg", "its own folder once");
        assert_eq!(entry_path("Vol 2/cap 3.ZIP", "cap 3/01.jpg"), "Vol 2/cap 3/01.jpg");
        assert_eq!(entry_path("Vol 2/cap 3.zip", "a/01.jpg"), "Vol 2/cap 3/a/01.jpg");
        assert!(is_archive("X.CBZ") && is_archive("y.zip") && !is_archive("z.cbr"));
        assert_eq!(ignored_why("c1/01.AVIF"), "c1/01.AVIF (formato no admitido: guárdala como JPG, PNG o WebP)");
        assert_eq!(ignored_why("c1/01.psd"), "c1/01.psd (formato no admitido: guárdala como JPG, PNG o WebP)");
        assert_eq!(ignored_why("c1/notas.txt"), "c1/notas.txt (no es imagen)");
        assert_eq!(ignored_why("c1.rar"), "c1.rar (formato no soportado: usa ZIP o CBZ)");
        assert_eq!(ignored_why("c.cbr"), "c.cbr (formato no soportado: usa ZIP o CBZ)");
        assert_eq!(ignored_why("notas.txt"), "notas.txt (no es imagen)");
    }
}
