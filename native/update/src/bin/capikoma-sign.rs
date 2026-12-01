//! Signs a release for the updaters (this crate's and Capikoma Desktop 2.0.x's Tauri one): writes <file>.sig, base64 of
//! a minisign signature whose trusted comment is `timestamp:<unix>\tfile:<name>\tversion:<version>`.
//!
//!   capikoma-sign <file> <version> <key file> <password file>
//!
//! The key file is Tauri's (base64 of minisign's encrypted secret key). Nothing secret is printed.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use std::time::{SystemTime, UNIX_EPOCH};

fn main() {
    if let Err(e) = run() {
        eprintln!("capikoma-sign: {e}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [file, version, key, pass] = args.as_slice() else {
        return Err("uso: capikoma-sign <archivo> <versión> <clave> <archivo con la contraseña>".into());
    };
    let name = std::path::Path::new(file).file_name().and_then(|n| n.to_str()).ok_or("nombre de archivo inválido")?;
    if name.contains(['\t', '\n', '\r']) || version.contains(['\t', '\n', '\r']) {
        return Err("el nombre o la versión llevan tabuladores o saltos de línea".into());
    }
    let key = std::fs::read_to_string(key).map_err(|e| format!("no pude leer la clave ({e})"))?;
    let key = STANDARD.decode(key.trim()).map_err(|_| "la clave no es base64")?;
    let key = String::from_utf8(key).map_err(|_| "la clave no es texto")?;
    let pass = std::fs::read_to_string(pass).map_err(|e| format!("no pude leer la contraseña ({e})"))?;
    let sk = minisign::SecretKeyBox::from_string(&key)
        .and_then(|b| b.into_secret_key(Some(pass.trim_end_matches(['\n', '\r']).to_string())))
        .map_err(|_| "la clave o su contraseña no valen")?;
    let data = std::fs::File::open(file).map_err(|e| format!("no pude abrir {file} ({e})"))?;
    let ts = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();
    let trusted = format!("timestamp:{ts}\tfile:{name}\tversion:{version}");
    let sb = minisign::sign(None, &sk, data, Some(&trusted), Some("signature from tauri secret key")).map_err(|e| format!("no pude firmar ({e})"))?;
    let out = format!("{file}.sig");
    std::fs::write(&out, STANDARD.encode(sb.to_string())).map_err(|e| format!("no pude escribir {out} ({e})"))?;
    println!("firmado: {out}");
    Ok(())
}
