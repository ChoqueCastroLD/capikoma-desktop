//! latest.json: the same static manifest Capikoma Desktop 2.0.x's Tauri updater reads, so one file can move both
//! (the webview 2.0.x and the native app) to the next version:
//!
//! ```json
//! {"version": "3.0.0", "notes": "…", "pub_date": "2026-11-04T18:00:00Z",
//!  "platforms": {"windows-x86_64": {"url": "https://…/Capikoma_3.0.0_x64-setup.exe", "signature": "<base64 .sig>"}}}
//! ```

use semver::Version;
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Deserialize)]
pub struct Manifest {
    pub version: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub pub_date: Option<String>,
    pub platforms: BTreeMap<String, Platform>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Platform {
    /// The installer (everything: the app, Capishot's command line, the DirectML DLLs). Empty when the release is the
    /// app alone and its installer isn't built yet.
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub signature: String,
    /// The app alone: its capikoma.exe (zstd), for an install whose other files are `bundle`'s, the fast way (seconds,
    /// not an installer). Older apps ignore it.
    #[serde(default)]
    pub app: Option<AppOnly>,
}

/// A release's capikoma.exe alone, compressed with zstd, signed like an installer.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct AppOnly {
    pub url: String,
    pub signature: String,
    /// The files beside the app it needs (Capishot's command line and the DLLs), as `bundle.txt` beside an installed
    /// capikoma.exe says them; only an install with the same takes the app alone.
    pub bundle: String,
}

/// A version newer than the running one, for this platform.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    pub notes: String,
    pub url: String,
    pub signature: String,
    pub app: Option<AppOnly>,
}

/// Which versions this PC takes: Stable reads `latest.json`; Experimental also `experimental.json`, never behind stable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Channel {
    #[default]
    Stable,
    Experimental,
}

/// This build's key in `platforms` (Tauri's names: os-arch).
pub fn platform_key() -> String {
    let os = match std::env::consts::OS {
        "macos" => "darwin",
        os => os,
    };
    format!("{os}-{}", std::env::consts::ARCH)
}

/// "3.0.0" or "v3.0.0".
pub fn parse_version(v: &str) -> Result<Version, String> {
    Version::parse(v.trim().trim_start_matches('v')).map_err(|e| format!("la versión «{v}» no se entiende ({e})"))
}

/// Whether `candidate` comes after `current` (semver: 3.0.0 > 2.10.1 > 2.9.9, 3.0.0-beta.1 < 3.0.0).
pub fn is_newer(candidate: &str, current: &str) -> Result<bool, String> {
    Ok(parse_version(candidate)? > parse_version(current)?)
}

impl Manifest {
    pub fn parse(json: &str) -> Result<Self, String> {
        let m: Manifest = serde_json::from_str(json).map_err(|e| format!("el manifiesto de actualizaciones no se entiende ({e})"))?;
        parse_version(&m.version)?;
        Ok(m)
    }

    /// The release to offer a build at `current` on `platform`, if newer and built for it.
    pub fn release_for(&self, current: &str, platform: &str) -> Result<Option<Release>, String> {
        if !is_newer(&self.version, current)? {
            return Ok(None);
        }
        let Some(p) = self.platforms.get(platform) else { return Ok(None) };
        let app = p.app.clone().filter(|a| !a.url.is_empty() && !a.signature.is_empty() && !a.bundle.is_empty());
        if (p.url.is_empty() || p.signature.is_empty()) && app.is_none() {
            return Err(format!("la versión {} no trae dirección o firma para {platform}", self.version));
        }
        Ok(Some(Release { version: self.version.clone(), notes: self.notes.clone(), url: p.url.clone(), signature: p.signature.clone(), app }))
    }
}

/// The release for a PC on `channel`, from what each manifest answered. On Experimental the newer of the two (the same
/// version: stable's), one that can't be read or isn't built for this platform leaving the other; only when neither
/// answers is it an error, stable's. A version older than `current` is never a release: nobody goes back by a channel.
pub fn pick(
    channel: Channel,
    stable: &Result<Manifest, String>,
    experimental: Option<&Result<Manifest, String>>,
    current: &str,
    platform: &str,
) -> Result<Option<Release>, String> {
    let other = match (channel, experimental) {
        (Channel::Experimental, Some(Ok(m))) => m,
        _ => return stable.as_ref().map_err(Clone::clone)?.release_for(current, platform),
    };
    let Ok(st) = stable else { return other.release_for(current, platform) };
    let (first, second) = if is_newer(&other.version, &st.version)? { (other, st) } else { (st, other) };
    match first.release_for(current, platform) {
        Ok(Some(r)) => Ok(Some(r)),
        Ok(None) => second.release_for(current, platform).or(Ok(None)),
        Err(why) => second.release_for(current, platform).ok().flatten().map(Some).ok_or(why),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_as_semver() {
        assert!(is_newer("3.0.0", "2.0.2").unwrap());
        assert!(is_newer("2.10.0", "2.9.9").unwrap());
        assert!(is_newer("v3.0.1", "3.0.0").unwrap());
        assert!(is_newer("3.0.0", "3.0.0-beta.2").unwrap());
        assert!(!is_newer("3.0.0", "3.0.0").unwrap());
        assert!(!is_newer("2.0.2", "3.0.0").unwrap());
        assert!(!is_newer("3.0.0-beta.1", "3.0.0").unwrap());
        assert!(is_newer("3", "2.0.0").is_err());
        assert!(is_newer("3.0.0", "").is_err());
    }

    // Capikoma Desktop 2.0.2's manifest as its release script wrote it.
    const DESKTOP: &str = r#"{
      "version": "2.0.2", "notes": "", "pub_date": "2026-11-04T12:00:00Z",
      "platforms": {"windows-x86_64": {"signature": "c2ln", "url": "https://r2.capichan.com/capikoma/desktop/2.0.2/Capikoma_2.0.2_x64-setup.exe"}}
    }"#;

    #[test]
    fn reads_the_desktop_manifest() {
        let m = Manifest::parse(DESKTOP).unwrap();
        assert_eq!(m.version, "2.0.2");
        let r = m.release_for("2.0.1", "windows-x86_64").unwrap().unwrap();
        assert_eq!(r.url, "https://r2.capichan.com/capikoma/desktop/2.0.2/Capikoma_2.0.2_x64-setup.exe");
        assert_eq!(r.signature, "c2ln");
        assert_eq!(m.release_for("2.0.2", "windows-x86_64").unwrap(), None, "same version");
        assert_eq!(m.release_for("3.0.0", "windows-x86_64").unwrap(), None, "older");
        assert_eq!(m.release_for("2.0.1", "linux-x86_64").unwrap(), None, "not built for it");
    }

    #[test]
    fn notes_and_date_are_optional_and_bad_ones_say_why() {
        let m = Manifest::parse(r#"{"version":"3.0.0","platforms":{}}"#).unwrap();
        assert_eq!(m.notes, "");
        assert!(Manifest::parse("<html>").unwrap_err().contains("no se entiende"));
        assert!(Manifest::parse(r#"{"version":"tres","platforms":{}}"#).unwrap_err().contains("tres"));
        assert!(Manifest::parse(r#"{"version":"3.0.0"}"#).is_err());
        let m = Manifest::parse(r#"{"version":"3.0.0","platforms":{"windows-x86_64":{"url":"","signature":"x"}}}"#).unwrap();
        assert!(m.release_for("2.0.2", "windows-x86_64").is_err());
    }

    #[test]
    fn platform_key_is_tauris() {
        let k = platform_key();
        assert!(["linux-x86_64", "windows-x86_64", "darwin-aarch64", "darwin-x86_64", "linux-aarch64"].contains(&k.as_str()), "{k}");
    }

    fn m(version: &str) -> Result<Manifest, String> {
        Manifest::parse(&format!(r#"{{"version":"{version}","platforms":{{"windows-x86_64":{{"url":"https://x/{version}.exe","signature":"s{version}"}}}}}}"#))
    }

    fn got(
        channel: Channel,
        stable: Result<Manifest, String>,
        experimental: Option<Result<Manifest, String>>,
        current: &str,
    ) -> Result<Option<String>, String> {
        pick(channel, &stable, experimental.as_ref(), current, "windows-x86_64").map(|r| r.map(|r| r.version))
    }

    #[test]
    fn stable_never_sees_the_experimental_manifest() {
        assert_eq!(got(Channel::Stable, m("3.26.0"), Some(m("3.27.0")), "3.25.0").unwrap().as_deref(), Some("3.26.0"));
        assert_eq!(got(Channel::Stable, m("3.26.0"), Some(m("3.27.0")), "3.26.0").unwrap(), None);
        assert!(got(Channel::Stable, Err("sin conexión".into()), Some(m("3.27.0")), "3.26.0").is_err());
    }

    #[test]
    fn experimental_takes_the_newer_of_the_two() {
        assert_eq!(got(Channel::Experimental, m("3.26.0"), Some(m("3.27.0")), "3.25.0").unwrap().as_deref(), Some("3.27.0"), "experimental newer");
        assert_eq!(got(Channel::Experimental, m("3.28.0"), Some(m("3.27.0")), "3.25.0").unwrap().as_deref(), Some("3.28.0"), "stable newer: never behind it");
        let same = pick(Channel::Experimental, &m("3.27.0"), Some(&m("3.27.0")), "3.25.0", "windows-x86_64").unwrap().unwrap();
        assert_eq!((same.version.as_str(), same.signature.as_str()), ("3.27.0", "s3.27.0"), "equal");
        assert_eq!(got(Channel::Experimental, m("3.27.0"), Some(m("3.27.0")), "3.27.0").unwrap(), None, "already there");
    }

    #[test]
    fn experimental_with_one_manifest_missing_or_bad_reads_the_other() {
        assert_eq!(got(Channel::Experimental, m("3.26.0"), Some(Err("respondió 404".into())), "3.25.0").unwrap().as_deref(), Some("3.26.0"), "none yet");
        assert_eq!(got(Channel::Experimental, m("3.26.0"), None, "3.25.0").unwrap().as_deref(), Some("3.26.0"));
        assert_eq!(got(Channel::Experimental, Err("sin conexión".into()), Some(m("3.27.0")), "3.25.0").unwrap().as_deref(), Some("3.27.0"));
        assert_eq!(
            got(Channel::Experimental, Err("sin conexión".into()), Some(Err("404".into())), "3.25.0").unwrap_err(),
            "sin conexión",
            "neither: stable's words"
        );
        // one with no address for this version: the other still goes
        let empty = Manifest::parse(r#"{"version":"3.27.0","platforms":{"windows-x86_64":{"url":"","signature":""}}}"#);
        assert_eq!(got(Channel::Experimental, m("3.26.0"), Some(empty.clone()), "3.25.0").unwrap().as_deref(), Some("3.26.0"));
        assert!(got(Channel::Experimental, m("3.25.0"), Some(empty), "3.25.0").is_err());
        // not built for this platform: the other
        let other = Manifest::parse(r#"{"version":"3.27.0","platforms":{"linux-x86_64":{"url":"u","signature":"s"}}}"#);
        assert_eq!(got(Channel::Experimental, m("3.26.0"), Some(other), "3.25.0").unwrap().as_deref(), Some("3.26.0"));
    }

    #[test]
    fn back_on_stable_nobody_goes_down() {
        // on 3.27.0 from Experimental, stable still 3.26.0: nothing until stable passes it
        assert_eq!(got(Channel::Stable, m("3.26.0"), None, "3.27.0").unwrap(), None);
        assert_eq!(got(Channel::Stable, m("3.28.0"), None, "3.27.0").unwrap().as_deref(), Some("3.28.0"));
        // an experimental rolled back: neither down
        assert_eq!(got(Channel::Experimental, m("3.26.0"), Some(m("3.26.0")), "3.27.0").unwrap(), None);
    }
}
