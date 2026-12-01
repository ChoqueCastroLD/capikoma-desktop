//! The page's pictures and kit kept on this PC, so opening a page seen before needs no download: each file named after what
//! it answers for (a picture's URL carries the signature of its pixels or the page's stamp, so a file never goes stale),
//! with a check at its end, at most `LIMIT` bytes in all, the ones not read for longest going first. In the browser, its
//! HTTP cache does this.

/// What the pictures may take on disk: about 200 pages of 3450 x 4950.
pub const LIMIT: u64 = 3 << 30;

#[cfg(not(target_arch = "wasm32"))]
mod imp {
    use std::path::{Path, PathBuf};
    use std::time::SystemTime;

    /// What goes after a file's bytes: their length and their hash.
    const TAIL: usize = 16;

    /// A folder of kept files.
    pub struct Store {
        pub dir: PathBuf,
        pub limit: u64,
    }

    impl Store {
        fn file(&self, key: &str) -> PathBuf {
            self.dir.join(photocraft_text::sha256::sha256_hex(key.as_bytes()))
        }

        /// The bytes kept for `key`. A file that doesn't check out is gone and counts as never kept.
        pub fn get(&self, key: &str) -> Option<Vec<u8>> {
            let f = self.file(key);
            let mut b = std::fs::read(&f).ok()?;
            if !intact(&b) {
                log::warn!("a kept picture didn't check out: read again from the server");
                let _ = std::fs::remove_file(&f);
                return None;
            }
            b.truncate(b.len() - TAIL);
            // (read now: the last to go)
            if let Ok(h) = std::fs::File::options().write(true).open(&f) {
                let _ = h.set_modified(SystemTime::now());
            }
            Some(b)
        }

        /// `bytes` kept for `key`, written aside and renamed; the oldest go until the folder is within its limit.
        pub fn put(&self, key: &str, bytes: &[u8]) {
            let f = self.file(key);
            let tmp = f.with_extension(format!("{}.part", std::process::id()));
            let mut out = Vec::with_capacity(bytes.len() + TAIL);
            out.extend_from_slice(bytes);
            out.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
            out.extend_from_slice(&crate::platform::fnv_bytes(bytes).to_le_bytes());
            let r = std::fs::create_dir_all(&self.dir).and_then(|_| std::fs::write(&tmp, &out)).and_then(|_| std::fs::rename(&tmp, &f));
            if let Err(e) = r {
                log::warn!("a picture not kept: {e}");
                let _ = std::fs::remove_file(&tmp);
                return;
            }
            self.trim();
        }

        /// (files, bytes) on disk.
        pub fn size(&self) -> (usize, u64) {
            listed(&self.dir).iter().fold((0, 0), |(n, b), (_, len, _)| (n + 1, b + len))
        }

        pub fn clear(&self) -> Result<(), String> {
            match std::fs::remove_dir_all(&self.dir) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
                _ => Ok(()),
            }
        }

        fn trim(&self) {
            let mut all = listed(&self.dir);
            let mut total: u64 = all.iter().map(|(_, len, _)| len).sum();
            if total <= self.limit {
                return;
            }
            all.sort_by_key(|(_, _, at)| *at);
            for (f, len, _) in all {
                if total <= self.limit {
                    break;
                }
                if std::fs::remove_file(&f).is_ok() {
                    total -= len;
                }
            }
        }
    }

    fn intact(b: &[u8]) -> bool {
        let Some(n) = b.len().checked_sub(TAIL) else { return false };
        let word = |i: usize| u64::from_le_bytes(b[i..i + 8].try_into().unwrap_or_default());
        word(n) == n as u64 && word(n + 8) == crate::platform::fnv_bytes(&b[..n])
    }

    fn listed(dir: &Path) -> Vec<(PathBuf, u64, SystemTime)> {
        let Ok(rd) = std::fs::read_dir(dir) else { return vec![] };
        rd.flatten()
            .filter_map(|e| e.metadata().ok().filter(|m| m.is_file()).map(|m| (e.path(), m.len(), m.modified().unwrap_or(SystemTime::UNIX_EPOCH))))
            .collect()
    }

    fn store() -> Option<Store> {
        Some(Store { dir: crate::platform::cache_dir()?.join("pages"), limit: super::LIMIT })
    }

    pub fn get(key: &str) -> Option<Vec<u8>> {
        store()?.get(key)
    }

    pub fn put(key: &str, bytes: &[u8]) {
        if let Some(s) = store() {
            s.put(key, bytes);
        }
    }

    pub fn size() -> (usize, u64) {
        store().map_or((0, 0), |s| s.size())
    }

    pub fn clear() -> Result<(), String> {
        store().map_or(Ok(()), |s| s.clear())
    }
}

#[cfg(target_arch = "wasm32")]
mod imp {
    pub fn get(_key: &str) -> Option<Vec<u8>> {
        None
    }

    pub fn put(_key: &str, _bytes: &[u8]) {}

    pub fn size() -> (usize, u64) {
        (0, 0)
    }

    pub fn clear() -> Result<(), String> {
        Ok(())
    }
}

pub use imp::{clear, get, put, size};

/// A kept kit's key, and its version's: the kit is asked for again each time, with that version, and the server only
/// answers with bytes when the page's PSD is another.
pub fn kit_key(url: &str) -> String {
    format!("kit:{}", url.split("&v=").next().unwrap_or(url))
}

pub fn kit_tag_key(url: &str) -> String {
    format!("{}:tag", kit_key(url))
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::imp::Store;

    fn store(name: &str, limit: u64) -> Store {
        let dir = std::env::temp_dir().join(format!("capikoma-piccache-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        Store { dir, limit }
    }

    #[test]
    fn what_is_kept_comes_back_by_its_stamp() {
        let s = store("stamp", 1 << 20);
        s.put("img?layer=clean&v=1", b"the picture at 1");
        s.put("img?layer=clean&v=2", b"the picture at 2");
        assert_eq!(s.get("img?layer=clean&v=1").as_deref(), Some(&b"the picture at 1"[..]));
        assert_eq!(s.get("img?layer=clean&v=2").as_deref(), Some(&b"the picture at 2"[..]));
        assert_eq!(s.get("img?layer=clean&v=3"), None, "another stamp is another picture");
        assert_eq!(s.size().0, 2);
        s.clear().unwrap();
        assert_eq!(s.get("img?layer=clean&v=1"), None);
        assert_eq!(s.size(), (0, 0));
    }

    #[test]
    fn past_the_limit_the_ones_not_read_for_longest_go() {
        let s = store("limit", 2500);
        let kb = vec![7u8; 1000];
        s.put("a", &kb);
        std::thread::sleep(std::time::Duration::from_millis(20));
        s.put("b", &kb);
        std::thread::sleep(std::time::Duration::from_millis(20));
        // (a read: b is the oldest now)
        assert!(s.get("a").is_some());
        std::thread::sleep(std::time::Duration::from_millis(20));
        s.put("c", &kb);
        assert_eq!(s.get("b"), None);
        assert!(s.get("a").is_some() && s.get("c").is_some());
        assert!(s.size().1 <= 2500);
        s.clear().unwrap();
    }

    #[test]
    fn a_broken_file_counts_as_never_kept() {
        let s = store("broken", 1 << 20);
        s.put("cut", b"0123456789abcdef0123456789");
        s.put("flipped", b"0123456789abcdef0123456789");
        s.put("tiny", b"x");
        let file = |k: &str| s.dir.join(photocraft_text::sha256::sha256_hex(k.as_bytes()));
        // (cut short; one byte changed; shorter than its own check)
        let b = std::fs::read(file("cut")).unwrap();
        std::fs::write(file("cut"), &b[..b.len() - 5]).unwrap();
        let mut b = std::fs::read(file("flipped")).unwrap();
        b[3] ^= 1;
        std::fs::write(file("flipped"), &b).unwrap();
        std::fs::write(file("tiny"), b"xy").unwrap();
        for k in ["cut", "flipped", "tiny"] {
            assert_eq!(s.get(k), None, "{k}");
            assert!(!file(k).exists(), "{k} is gone");
        }
        s.clear().unwrap();
    }

    #[test]
    fn a_kit_keeps_one_copy_per_page_whatever_its_stamp() {
        assert_eq!(super::kit_key("http://s/api/kit?p=w&ch=c&pg=p&v=12"), super::kit_key("http://s/api/kit?p=w&ch=c&pg=p&v=13"));
        assert_ne!(super::kit_key("http://s/api/kit?p=w&ch=c&pg=p&v=12"), super::kit_key("http://s/api/kit?p=w&ch=c&pg=q&v=12"));
    }
}
