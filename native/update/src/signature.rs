//! The release's minisign signature, as Tauri writes and checks it: the manifest's `signature` and the public key are
//! base64 of minisign's text files; the trusted comment carries `version:<v>`, which must be the announced one (the
//! manifest itself is not signed: without it an old signed setup could be served as a new version).

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use minisign_verify::{PublicKey, Signature};

use crate::manifest::parse_version;

/// The updater's public key: Capikoma Desktop 2.0.x's (the Tauri updater's `pubkey`), the same key pair signs every release.
pub const PUBLIC_KEY: &str =
    "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDcxRkJDMkEwN0JFQUIzOEMKUldTTXMrcDdvTUw3Y1owTjhYUmYway9RSncvQURuSFhnWWV5Mm9LK0pkNXNXbUhuT2pVSjhCVzMK";

fn unbase64(what: &str, b64: &str) -> Result<String, String> {
    let raw = STANDARD.decode(b64.trim()).map_err(|_| format!("{what} no es base64"))?;
    String::from_utf8(raw).map_err(|_| format!("{what} no es texto"))
}

/// Ok when `data` was signed by `public_key_b64`'s secret half for `version`.
pub fn verify(data: &[u8], signature_b64: &str, public_key_b64: &str, version: &str) -> Result<(), String> {
    let pk = PublicKey::decode(&unbase64("la clave pública", public_key_b64)?).map_err(|e| format!("la clave pública no vale ({e})"))?;
    let sig = Signature::decode(&unbase64("la firma", signature_b64)?).map_err(|e| format!("la firma no se entiende ({e})"))?;
    pk.verify(data, &sig, false).map_err(|_| "la firma no corresponde al archivo descargado".to_string())?;
    // only now is the trusted comment ours: the global signature covers it
    let signed = sig.trusted_comment().split('\t').find_map(|f| f.strip_prefix("version:"));
    let same = |v: &str| matches!((parse_version(v), parse_version(version)), (Ok(a), Ok(b)) if a == b);
    match signed {
        Some(v) if same(v) => Ok(()),
        Some(v) => Err(format!("el archivo está firmado para la versión {v}, no para la {version}")),
        None => Err("la firma no dice para qué versión es".to_string()),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use minisign::KeyPair;
    use std::io::Cursor;

    /// A throwaway key pair: (public key b64, a signer for (data, version) -> signature b64), Tauri's encodings.
    pub fn keys() -> (String, impl Fn(&[u8], &str) -> String) {
        let kp = KeyPair::generate_unencrypted_keypair().unwrap();
        let pk = STANDARD.encode(kp.pk.to_box().unwrap().to_string());
        let sk = kp.sk;
        let sign = move |data: &[u8], version: &str| {
            let trusted = format!("timestamp:1762272000\tfile:Capikoma_{version}_x64-setup.exe\tversion:{version}");
            let sb = minisign::sign(None, &sk, Cursor::new(data), Some(&trusted), Some("signature from tauri secret key")).unwrap();
            STANDARD.encode(sb.to_string())
        };
        (pk, sign)
    }

    #[test]
    fn good_signature_passes() {
        let (pk, sign) = keys();
        let data = b"MZ setup";
        assert_eq!(verify(data, &sign(data, "3.0.0"), &pk, "3.0.0"), Ok(()));
        assert_eq!(verify(data, &sign(data, "3.0.0"), &pk, "v3.0.0"), Ok(()));
    }

    #[test]
    fn tampered_file_or_other_key_fails() {
        let (pk, sign) = keys();
        let sig = sign(b"MZ setup", "3.0.0");
        assert!(verify(b"MZ setuq", &sig, &pk, "3.0.0").unwrap_err().contains("no corresponde"));
        let (other, _) = keys();
        assert!(verify(b"MZ setup", &sig, &other, "3.0.0").is_err());
        assert!(verify(b"MZ setup", "bm9wZQ==", &pk, "3.0.0").unwrap_err().contains("no se entiende"));
        assert!(verify(b"MZ setup", "%%", &pk, "3.0.0").unwrap_err().contains("base64"));
    }

    #[test]
    fn signed_version_must_be_the_announced_one() {
        let (pk, sign) = keys();
        let data = b"MZ old setup";
        assert!(verify(data, &sign(data, "2.0.2"), &pk, "3.0.0").unwrap_err().contains("2.0.2"));
    }

    #[test]
    fn public_key_is_capikoma_desktops() {
        // worker/app goes away when the native app replaces it (native-plan P5); checked while it is there
        let conf = concat!(env!("CARGO_MANIFEST_DIR"), "/../../worker/app/tauri.conf.json");
        let Ok(text) = std::fs::read_to_string(conf) else { return };
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v["plugins"]["updater"]["pubkey"].as_str(), Some(PUBLIC_KEY));
        assert!(PublicKey::decode(&unbase64("", PUBLIC_KEY).unwrap()).is_ok());
    }
}
