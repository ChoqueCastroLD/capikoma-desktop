//! A page read from the command line, for the bench: `read <models dir> <page> <ja|en|es> [ltr]`.
//! The mask model (`manga-text-mask-shin3.onnx`) and the script's model and dictionary in the models dir.
use capikoma_ocr::layout::{Reading, blocks};
use capikoma_ocr::{Script, reader::Reader};
use photocraft_ai_textmask::native::{FILE, NativeTextMasker};
use photocraft_ai_textmask::{Page, TextMasker};

fn main() -> Result<(), String> {
    let a: Vec<String> = std::env::args().collect();
    if a.len() < 4 {
        return Err("read <models dir> <ja|en|es> <rtl|ltr> <page>...".into());
    }
    let (dir, lang) = (std::path::Path::new(&a[1]), &a[2]);
    let script = Script::of(lang);
    let masker = NativeTextMasker::new(dir.join(FILE)).cpu_only(std::env::var_os("GPU").is_none());
    let reader = Reader::open(dir, script)?;
    let json = std::env::var_os("JSON").is_some();
    for page in &a[4..] {
        let img = image::open(page).map_err(|e| e.to_string())?.to_rgb8();
        let (w, h) = (img.width() as usize, img.height() as usize);
        let t = std::time::Instant::now();
        let det = masker.detect(Page { rgb: img.as_raw(), width: w, height: h }, &|| false).map_err(|e| format!("{e:?}"))?;
        let t_mask = t.elapsed();
        let t = std::time::Instant::now();
        let bl = blocks(&det, img.as_raw(), Reading { rtl: a[3] != "ltr", columns: script == Script::Japanese });
        let reads = reader.page(img.as_raw(), w, h, &bl, &mut |_, _| true)?;
        if json {
            let items: Vec<String> = reads
                .iter()
                .map(|r| format!("{{\"rect\":{:?},\"sound\":{},\"sure\":{:.3},\"text\":{:?}}}", r.rect, r.sound, r.sure, r.text))
                .collect();
            println!("{{\"page\":{page:?},\"mask_ms\":{},\"read_ms\":{},\"reads\":[{}]}}", t_mask.as_millis(), t.elapsed().as_millis(), items.join(","));
        } else {
            for (n, r) in reads.iter().enumerate() {
                println!("{:2} [{:.2}] {} {:?} {}", n + 1, r.sure, if r.sound { "SFX  " } else if r.shout { "GRITO" } else { "TEXTO" }, r.rect, r.text);
            }
            if std::env::var_os("LINES").is_some() {
                for b in &bl {
                    for l in &b.lines {
                        let (t, s) = reader.line(img.as_raw(), w, h, l)?;
                        println!("      {:?} v={} dots={} [{s:.2}] {t}", l.rect, l.vertical, l.dots);
                    }
                }
            }
            eprintln!("{page}: mask {t_mask:?} layout+read {:?} ({} balloons)", t.elapsed(), reads.len());
        }
    }
    Ok(())
}
