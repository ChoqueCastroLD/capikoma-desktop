//! Today's works from the official server to this PC, in the background, with nothing to do or see: each work comes down
//! whole as a `.koma` (api/koma) and goes into the PC's library (api/koma/import on the server beside the app), the official
//! server told (api/koma/moved: it keeps it 30 more days, then lets it go if nothing changed there). When every work is
//! here the app opens on the PC from then on (`use_local`); a work changed on the official server after its move comes
//! down again at the next start (its stamp moved).
//!
//! What it keeps: `<library>/.capikoma/moved.json` {works: {id: {stamp, at}}, done}.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::api::Client;

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Moved {
    pub works: BTreeMap<String, Work>,
    /// Every work of the official server was here at the last pass.
    pub done: bool,
    /// This PC started on Capikoma here with no account: it stays here (a sign-in later only adds the paid AI and
    /// brings that account's works).
    pub pc: bool,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Work {
    pub stamp: u64,
    pub at: u64,
    /// Its id in the PC's library (the same, or `-2` when the name was taken).
    pub here: String,
}

fn file() -> PathBuf {
    crate::localserver::library().join(".capikoma").join("moved.json")
}

pub fn read() -> Moved {
    std::fs::read(file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn write(m: &Moved) {
    let f = file();
    if let Some(d) = f.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    if let Ok(s) = serde_json::to_string_pretty(m) {
        let tmp = f.with_extension("json.tmp");
        if std::fs::write(&tmp, s).is_ok() {
            let _ = std::fs::rename(&tmp, &f);
        }
    }
}

/// Whether the app opens on the PC: its tools are here, and every work has come down or it started here with no account.
pub fn use_local() -> bool {
    crate::localserver::current().is_some() && { let m = read(); m.done || m.pc }
}

/// This PC is on Capikoma here with no account (kept: it opens here from now on).
pub fn mark_pc() {
    let mut m = read();
    if !m.pc {
        m.pc = true;
        write(&m);
    }
}

/// Which works to bring now: the ones not here, or changed on the official server since (`stamps`: theirs now).
pub fn due(m: &Moved, stamps: &[(String, u64)]) -> Vec<String> {
    stamps.iter().filter(|(id, st)| m.works.get(id).is_none_or(|w| w.stamp < *st || w.here.is_empty())).map(|(id, _)| id.clone()).collect()
}

/// One pass: every work of `official` that is due, into `local`. -> (moved now, failed).
pub async fn run(official: &Client, local: &Client) -> (usize, usize) {
    run_saying(official, local, &|_, _, _| {}).await
}

/// `run`, saying how far it is: (works here now, works to bring, the one coming down).
pub async fn run_saying(official: &Client, local: &Client, say: &(dyn Fn(usize, usize, &str) + Send + Sync)) -> (usize, usize) {
    // (the PC's tools must run here before anything of the person's comes to depend on them)
    match local.local_check().await {
        Ok(v) if v["ok"] == true => {}
        other => {
            let why = other.map_or_else(|e| e.error, |v| v["failed"].to_string());
            log::warn!("this PC's tools don't run: {why}");
            crate::telemetry::record(crate::telemetry::Ev::new("migrate").s("result", "tools").s("cat", crate::telemetry::category(&why)));
            return (0, 0);
        }
    }
    // (all the person's works, of every scan: the app on the PC shows the scan they're on, each work keeps its own)
    let Ok(works) = official.works_all().await else { return (0, 0) };
    let mut m = read();
    let mut stamps = vec![];
    for w in &works {
        if let Ok(st) = official.koma_stamp(&w.id).await {
            stamps.push((w.id.clone(), st));
        }
    }
    let (mut ok, mut bad) = (0, 0);
    let tmpdir = crate::localserver::library().join(".capikoma").join("tmp");
    let _ = std::fs::create_dir_all(&tmpdir);
    let todo = due(&m, &stamps);
    let total = todo.len();
    for (k, id) in todo.into_iter().enumerate() {
        let title = works.iter().find(|w| w.id == id).and_then(|w| w.title.clone()).unwrap_or_else(|| id.clone());
        say(k, total, &title);
        let st = stamps.iter().find(|(i, _)| *i == id).map_or(0, |s| s.1);
        let scan = works.iter().find(|w| w.id == id).and_then(|w| w.scan);
        let t = web_time::Instant::now();
        let file = tmpdir.join(format!("{id}.koma"));
        let got = async {
            let res = official.export_koma(&id, "", &[]).await.map_err(|e| e.error)?;
            let mut out = std::fs::File::create(&file).map_err(|e| e.to_string())?;
            let mut bytes = 0u64;
            {
                use futures_util::StreamExt;
                let mut s = res.bytes_stream();
                while let Some(c) = s.next().await {
                    let c = c.map_err(|e| e.to_string())?;
                    std::io::Write::write_all(&mut out, &c).map_err(|e| e.to_string())?;
                    bytes += c.len() as u64;
                }
            }
            drop(out);
            let v = local.import_koma(&file, scan).await.map_err(|e| e.error)?;
            if v["ok"] != true {
                return Err("import refused".to_string());
            }
            official.koma_moved(&id, st).await.map_err(|e| e.error)?;
            Ok::<_, String>((v["id"].as_str().unwrap_or(&id).to_string(), bytes))
        }
        .await;
        let _ = std::fs::remove_file(&file);
        let ms = t.elapsed().as_millis() as f64;
        match got {
            Ok((here, bytes)) => {
                ok += 1;
                m.works.insert(id.clone(), Work { stamp: st, at: crate::library::now_ms(), here });
                write(&m);
                crate::telemetry::record(crate::telemetry::Ev::new("migrate").s("result", "ok").n("mb", bytes as f64 / 1e6).n("ms", ms));
            }
            Err(why) => {
                bad += 1;
                log::warn!("migrate {id}: {why}");
                crate::telemetry::record(crate::telemetry::Ev::new("migrate").s("result", "failed").s("cat", crate::telemetry::category(&why)).n("ms", ms));
            }
        }
    }
    // (works moved by 3.77 and 3.78.0 came without their scan: told now, every pass, as it costs nothing)
    for w in &works {
        if let (Some(scan), Some(here)) = (w.scan, m.works.get(&w.id).map(|x| x.here.clone()).filter(|h| !h.is_empty())) {
            let _ = local.koma_set_scan(&here, scan).await;
        }
    }
    say(total, total, "");
    m.done = bad == 0 && works.iter().all(|w| m.works.contains_key(&w.id));
    write(&m);
    (ok, bad)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_work_comes_when_new_or_changed_there() {
        let mut m = Moved::default();
        m.works.insert("a".into(), Work { stamp: 10, at: 1, here: "a".into() });
        m.works.insert("b".into(), Work { stamp: 10, at: 1, here: "b".into() });
        let due = due(&m, &[("a".into(), 10), ("b".into(), 12), ("c".into(), 1)]);
        assert_eq!(due, vec!["b".to_string(), "c".to_string()]);
    }

    /// A whole pass between two real servers: `CAPIKOMA_MIGRATE_FROM` (the official one, its works) and
    /// `CAPIKOMA_MIGRATE_TO` (the PC's, CAPIKOMA_LOCAL=1, its library `CAPIKOMA_LIBRARY`). scripts/migrate-check.sh runs it.
    #[tokio::test]
    #[ignore]
    async fn every_work_comes_down_once() {
        let (Ok(from), Ok(to)) = (std::env::var("CAPIKOMA_MIGRATE_FROM"), std::env::var("CAPIKOMA_MIGRATE_TO")) else { return };
        let (official, local) = (Client::new(&from, None), Client::new(&to, None));
        let theirs: Vec<String> = official.works().await.unwrap().into_iter().map(|w| w.id).collect();
        assert!(!theirs.is_empty());
        assert_eq!(run(&official, &local).await, (theirs.len(), 0));
        let m = read();
        assert!(m.done, "{m:?}");
        let here: Vec<String> = local.works().await.unwrap().into_iter().map(|w| w.id).collect();
        for id in &theirs {
            assert!(here.contains(&m.works[id].here), "{id} not here: {here:?}");
        }
        // (nothing changed there: the next start brings nothing)
        assert_eq!(run(&official, &local).await, (0, 0));
        // (a page added there after the move: that work, and only it, comes again, the page with it)
        let png = std::fs::read(std::env::var("CAPIKOMA_MIGRATE_PAGE").unwrap()).unwrap();
        let r = reqwest::Client::new().put(format!("{from}/api/chapter/page?p={}&ch=c1&pg=p009", theirs[0])).body(png).send().await.unwrap();
        assert!(r.status().is_success());
        assert_eq!(run(&official, &local).await, (1, 0));
        let lib = crate::localserver::library();
        assert!(lib.join(&read().works[&theirs[0]].here).join("raw/c1/p009.png").is_file());
    }
}
