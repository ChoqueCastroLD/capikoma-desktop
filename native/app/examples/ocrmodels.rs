//! The reading models fetched as the app fetches them (`models::ocr_store`), into `CAPIKOMA_MODELS`: a check of
//! their place in the bucket, their sizes and hashes.   CAPIKOMA_MODELS=<empty folder> ocrmodels
fn main() -> Result<(), String> {
    let store = capikoma_core::models::ocr_store();
    let all: Vec<usize> = (0..capikoma_core::models::OCR.len()).collect();
    let t = std::time::Instant::now();
    store.wait(&all, |s| eprintln!("  {} of {} bytes", all.iter().map(|&i| s.have[i].bytes(s.sizes[i])).sum::<u64>(), s.sizes.iter().sum::<u64>()))?;
    for m in &capikoma_core::models::OCR {
        let p = store.dir.join(m.file);
        println!("{} {} bytes", m.file, std::fs::metadata(&p).map_err(|e| e.to_string())?.len());
    }
    println!("all here in {:.1?}", t.elapsed());
    Ok(())
}
