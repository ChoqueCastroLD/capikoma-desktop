//! The translator from the command line, for the bench: `translate <models dir> <pairs.json>` reads
//! `[{"entries":[{"src":…}]}]` and prints a JSON line `{"src","hyp"}` for each entry.
use capikoma_ocr::translate::{Pair, Translator};

fn main() -> Result<(), String> {
    let a: Vec<String> = std::env::args().collect();
    // (JA=1: Japanese lines from stdin, through English)
    if std::env::var_os("JA").is_some() {
        let (ja, en) = (Translator::open(std::path::Path::new(&a[1]), Pair::JaEn)?, Translator::open(std::path::Path::new(&a[1]), Pair::EnEs)?);
        for l in std::io::stdin().lines().map_while(Result::ok) {
            let mid = ja.line(&l)?;
            println!("{}\t{}", mid, en.line(&mid)?);
        }
        return Ok(());
    }
    let t = Translator::open(std::path::Path::new(&a[1]), Pair::EnEs)?;
    if a.len() < 3 {
        for l in std::io::stdin().lines().map_while(Result::ok) {
            println!("{}", t.line(&l)?);
        }
        return Ok(());
    }
    let pages: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&a[2]).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let started = std::time::Instant::now();
    let mut n = 0;
    for p in pages.as_array().into_iter().flatten() {
        for e in p["entries"].as_array().into_iter().flatten() {
            let src = e["src"].as_str().unwrap_or_default();
            println!("{}", serde_json::json!({"src": src, "ref": e["ref"], "hyp": t.line(src)?}));
            n += 1;
        }
    }
    eprintln!("{n} lines in {:.1?}", started.elapsed());
    Ok(())
}
