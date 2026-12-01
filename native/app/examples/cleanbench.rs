//! Limpiar en tu PC off the app, for a bench: each raw read by the text model and cleaned as `Editor::clean_local`
//! does (a plain balloon's letters by the Bubble Text Remover, the rest by Manga LaMa), the clean written beside it.
//!   cleanbench <models dir> <out dir> <page>...      (CAPISHOT_AI_DEVICE=cpu on a machine without a card)
use capishot_host::render::RenderOptions;
use capishot_host::{ExecOptions, Host, OpenOptions, RgbaImage};
use serde_json::json;

fn main() -> Result<(), String> {
    let a: Vec<String> = std::env::args().collect();
    if a.len() < 4 {
        return Err("cleanbench <models dir> <out dir> <page>...".into());
    }
    let (models, out) = (std::path::PathBuf::from(&a[1]), std::path::PathBuf::from(&a[2]));
    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    let mut h = Host::new();
    let ai = h.install_ai(&capishot_host::ai::AiConfig { models_dir: Some(models), ..Default::default() });
    if let Some(why) = ai.reason {
        eprintln!("AI: {why}");
    }
    for page in &a[3..] {
        let img = image::open(page).map_err(|e| format!("{page}: {e}"))?.to_rgba8();
        let (w, hh) = (img.width(), img.height());
        let pic = RgbaImage { width: w, height: hh, stride: w as usize * 4, data: img.as_raw() };
        let doc = h.open_rgba(&pic, OpenOptions { name: Some("raw.png".into()), hidden: true }).map_err(|e| e.to_string())?.document;
        let t = std::time::Instant::now();
        let found = h.execute_with("select.detectText", json!({}), ExecOptions::on(doc)).map_err(|e| format!("detect: {e}"))?;
        let pieces = found["pieces"].as_array().map_or(0, Vec::len);
        let t_find = t.elapsed();
        let t = std::time::Instant::now();
        let steps = json!({"steps": [{"pieces": "suggested", "method": "auto", "sampleAllLayers": true, "allowDownload": false}]});
        let done = if pieces > 0 { h.execute_with("select.cleanPieces", steps, ExecOptions::on(doc)).map_err(|e| format!("clean: {e}")) } else { Ok(json!({})) };
        let left = done.as_ref().ok().and_then(|d| d["pieces"].as_array().map(Vec::len)).unwrap_or(0);
        let r = h.render(doc, &RenderOptions::default()).map_err(|e| e.to_string())?;
        let name = std::path::Path::new(page).file_stem().and_then(|s| s.to_str()).unwrap_or("page");
        image::RgbaImage::from_raw(r.width, r.height, r.pixels).ok_or("render")?.save(out.join(format!("{name}.png"))).map_err(|e| e.to_string())?;
        println!("{name}: {pieces} pieces, find {t_find:.1?}, clean {:.1?}, {left} left{}", t.elapsed(), done.err().map(|e| format!(" ({e})")).unwrap_or_default());
        let _ = h.execute_with("doc.close", json!({"save": false}), ExecOptions::on(doc));
    }
    Ok(())
}
