use super::*;
use std::time::Instant as StdInstant;

/// What one call may cost at most, in release (a debug build is about ten times slower).
const CALL_LIMIT_NS: u128 = if cfg!(debug_assertions) { 50_000 } else { 5_000 };

#[test]
fn recording_costs_microseconds_and_a_full_queue_drops_without_waiting() {
    let (r, rx) = Recorder::new(QUEUE, true);
    // with room: emptied as a thread would, every so often
    let n = 200_000u128;
    let t = StdInstant::now();
    for i in 0..n {
        r.record(Ev::new("tool").s("tool", "brush").n("secs", 1.5));
        if i % 512 == 511 {
            while rx.try_recv().is_ok() {}
        }
    }
    let per = t.elapsed().as_nanos() / n;
    eprintln!("a call with room: {per} ns");
    assert!(per < CALL_LIMIT_NS, "a call took {per} ns");
    while rx.try_recv().is_ok() {}
    // full and nobody reading: it drops, at the same cost
    for _ in 0..QUEUE {
        assert!(r.record(Ev::new("tool")));
    }
    let t = StdInstant::now();
    for _ in 0..n {
        assert!(!r.record(Ev::new("tool")));
    }
    let per = t.elapsed().as_nanos() / n;
    eprintln!("a call on a full queue: {per} ns");
    assert!(per < CALL_LIMIT_NS, "dropping took {per} ns");
    assert_eq!(r.dropped(), n as u64);
    assert_eq!(rx.try_iter().count(), QUEUE, "what was queued is still there");
}

#[test]
fn several_threads_record_at_once_without_blocking() {
    let (r, rx) = Recorder::new(64, true);
    let r = std::sync::Arc::new(r);
    let hs: Vec<_> = (0..4)
        .map(|_| {
            let r = r.clone();
            std::thread::spawn(move || {
                for _ in 0..50_000 {
                    r.record(Ev::new("task"));
                }
            })
        })
        .collect();
    for h in hs {
        h.join().unwrap();
    }
    assert_eq!(rx.try_iter().count() as u64 + r.dropped(), 200_000);
}

#[test]
fn switched_off_nothing_is_recorded() {
    let (r, rx) = Recorder::new(8, false);
    assert!(!r.record(Ev::new("tool")));
    assert_eq!(rx.try_iter().count(), 0);
    assert_eq!(r.dropped(), 0, "off isn't a drop");
    r.on.store(true, Relaxed);
    assert!(r.record(Ev::new("tool")));
    r.on.store(false, Relaxed);
    assert!(!r.record(Ev::new("tool")), "off works at once");
    assert_eq!(rx.try_iter().count(), 1);
}

#[test]
fn an_event_keeps_what_fits_and_says_it_as_json() {
    let (r, rx) = Recorder::new(8, true);
    r.account.store(7, Relaxed);
    r.record(Ev::new("ai").s("tool", "removeAi").s("device", "cpu").s("result", "ok").s("sobra", "x").n("secs", 1.23456).b("fell_back", true));
    let j = rx.recv().unwrap().json();
    assert_eq!(j["k"], "ai");
    assert_eq!(j["a"], 7);
    assert_eq!(j["secs"], 1.235);
    assert_eq!(j["fell_back"], true);
    assert!(j.get("sobra").is_none(), "more words than an event holds are left out");
    assert!(j["t"].as_u64().unwrap() > 1_700_000_000_000);
    r.account.store(0, Relaxed);
    r.record(Ev::new("start"));
    assert!(rx.recv().unwrap().json().get("a").is_none(), "signed out: no account");
}

#[test]
fn the_histogram_has_fixed_buckets_and_empties_when_read() {
    assert_eq!(bucket(0), 0);
    assert_eq!(bucket(64), 0);
    assert_eq!(bucket(80), 1);
    assert_eq!(bucket(128), 4);
    assert_eq!(bucket(16_000), 31);
    assert_eq!(bucket(u64::MAX), BUCKETS - 1);
    // always going up, and each bucket's middle (the server's bucket_ms) inside it
    let mut was = 0;
    for us in 64..3_000_000u64 {
        let b = bucket(us);
        assert!(b == was || b == was + 1, "{us}");
        was = b;
    }
    let h = Hist([const { [const { AtomicU32::new(0) }; BUCKETS] }; SLOTS]);
    assert!(h.take(1).is_none());
    for _ in 0..3 {
        h.add(1, 16_000);
    }
    h.add(1, 64);
    assert_eq!(h.take(1), Some((vec![[0, 1], [31, 3]], 4)));
    assert!(h.take(1).is_none(), "read once");
    assert_eq!(std::mem::size_of::<Hist>(), BUCKETS * SLOTS * 4, "one fixed block, whatever is counted");
}

#[test]
fn counting_a_frame_is_nanoseconds() {
    let h = Hist([const { [const { AtomicU32::new(0) }; BUCKETS] }; SLOTS]);
    let t = StdInstant::now();
    for i in 0..1_000_000u64 {
        h.add(2, i);
    }
    let per = t.elapsed().as_nanos() / 1_000_000;
    eprintln!("a frame counted: {per} ns");
    assert!(per < CALL_LIMIT_NS / 10, "{per} ns");
}

#[test]
fn ids_only_pass_as_ids() {
    assert_eq!(id("edit.removeAi"), "edit.removeAi");
    assert_eq!(id("tr:en"), "tr:en");
    for bad in ["C:\\Users\\rei\\a.psd", "/home/rei/x", "rei@x.com", "Hola, mundo", "", "página", &"x".repeat(61)] {
        assert_eq!(id(bad), "otro", "{bad}");
    }
}

#[test]
fn errors_are_only_their_category() {
    assert_eq!(category("sin conexión con el servidor"), "red");
    assert_eq!(category("error sending request: connection refused"), "red");
    assert_eq!(category("No se pudo guardar C:\\Users\\rei\\pagina secreta.psd: Access is denied. (os error 5)"), "disco");
    assert_eq!(category("wgpu device lost"), "gpu");
    assert_eq!(category("No se pudo descargar Manga LaMa: x"), "modelo");
    assert_eq!(category("el servidor respondió 502"), "servidor");
    assert_eq!(category("no se puede decodificar la imagen"), "imagen");
    assert_eq!(category("Cancelled by user"), "cancelado");
    assert_eq!(category("algo raro con las palabras del guion"), "otro");
}

#[test]
fn panics_lose_what_could_be_a_persons() {
    let m = scrub("failed to open C:\\Users\\rei\\raw.psd for rei@x.com: \"Hola mundo secreto\" `otro secreto` and /home/rei/a\nline 2");
    for gone in ["rei", "raw.psd", "x.com", "Hola", "secreto", "home"] {
        assert!(!m.contains(gone), "{gone} in {m}");
    }
    assert!(m.contains("failed to open") && m.contains("line 2"));
    #[cfg(not(target_arch = "wasm32"))]
    {
        let bt = "   0: capikoma_app::editor::Editor::ui\n             at /home/rei/.cargo/x/editor.rs:12:5\n   1: \"C:\\Users\\rei\\a.psd\"\n             at C:\\Users\\rei\\src\\main.rs:3";
        let s = thread::strip_backtrace(bt);
        assert_eq!(s, "0: capikoma_app::editor::Editor::ui\n  at editor.rs:12:5\n  at main.rs:3");
        let p = thread::panic_record("C:\\Users\\rei\\src\\editor.rs", 12, "boom C:\\Users\\rei\\a.psd", bt);
        assert_eq!(p["where"], "editor.rs:12");
        assert!(!p.to_string().contains("rei"), "{p}");
    }
}

/// Every word that must never be in what goes, sent through each door the app has.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn nothing_forbidden_goes_in_an_event() {
    const FORBIDDEN: [&str; 9] = ["Hiyoku", "rei@x.com", "C:\\Users", "/home/rei", "Hola mundo", "secreto", "token-abc", "pagina1.psd", "192.168.1.9"];
    let nasty = "Hiyoku rei@x.com C:\\Users\\rei\\pagina1.psd /home/rei/secreto Hola mundo token-abc 192.168.1.9";
    let (r, rx) = Recorder::new(64, true);
    for e in [
        Ev::new("tool").id("tool", nasty),
        Ev::new("step").id("step", nasty),
        Ev::new("job").id("cmd", nasty).s("cat", category(nasty)),
        Ev::new("ai").id("tool", nasty).s("device", device(nasty, false)).s("cat", category(nasty)),
        Ev::new("page_open").id("work", &work_hash(nasty)),
        Ev::new("error").s("cat", category(nasty)),
        Ev::new("save").s("what", "limpieza").s("cat", category(nasty)),
        Ev::new("update").s("stage", "failed").s("cat", category(nasty)),
        Ev::new("update").id("to", nasty),
    ] {
        r.record(e);
    }
    let mut events: Vec<serde_json::Value> = rx.try_iter().map(|e| e.json()).collect();
    events.push(thread::panic_record(nasty, 1, nasty, nasty));
    let text = serde_json::to_string(&events).unwrap();
    for f in FORBIDDEN {
        assert!(!text.contains(f), "{f} in {text}");
    }
    // the PC's facts: no hostname, no user name, whichever system this runs on
    let facts = hw::read(None);
    let said = format!("{facts:?}");
    for var in ["USER", "USERNAME", "HOSTNAME", "COMPUTERNAME", "HOME"] {
        if let Ok(v) = std::env::var(var).map(|v| v.trim().to_string()).map_err(|_| ())
            && v.len() > 4
        {
            assert!(!said.contains(&v), "{var} in {said}");
        }
    }
    assert_eq!(hw::text("NVIDIA/C:\\x@y"), "NVIDIAC:xy");
}

#[cfg(not(target_arch = "wasm32"))]
mod spool {
    use super::super::thread::{Outcome, Spool, drain, envelope};
    use std::io::Read;

    fn tmp(tag: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("capikoma-spool-{tag}-{}-{:?}", std::process::id(), std::time::SystemTime::now()))
    }

    #[test]
    fn it_never_holds_more_than_its_limit_and_the_oldest_go() {
        let s = Spool::new(tmp("limit"), 1000);
        for i in 0..30u8 {
            s.put(&[i; 100]);
        }
        assert!(s.bytes() <= 1000, "{}", s.bytes());
        let kept: Vec<u8> = s.files().iter().map(|(p, _)| std::fs::read(p).unwrap()[0]).collect();
        assert_eq!(kept, (20..30).collect::<Vec<u8>>(), "the newest stay, in order");
        // a batch bigger than the whole spool isn't kept
        s.put(&[1; 2000]);
        assert_eq!(s.files().len(), 10);
    }

    #[test]
    fn what_cant_go_stays_for_later_in_order() {
        let s = Spool::new(tmp("drain"), 10_000);
        for i in 0..3u8 {
            s.put(&[i; 10]);
        }
        // the server down: nothing lost, the first tried only
        let mut tried = vec![];
        assert!(!drain(&s, |b| {
            tried.push(b[0]);
            Outcome::Keep
        }));
        assert_eq!(tried, [0]);
        assert_eq!(s.files().len(), 3);
        // back: all go, oldest first
        tried.clear();
        assert!(drain(&s, |b| {
            tried.push(b[0]);
            Outcome::Gone
        }));
        assert_eq!(tried, [0, 1, 2]);
        assert!(s.files().is_empty());
        assert_eq!(s.bytes(), 0);
    }

    #[test]
    fn the_panics_of_past_runs_are_read_once() {
        let d = tmp("panics");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("1.json"), super::thread::panic_record("a.rs", 3, "boom", "").to_string()).unwrap();
        std::fs::write(d.join("2.json"), "not json").unwrap();
        let got = super::thread::read_panics(&d);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0]["where"], "a.rs:3");
        assert!(super::thread::read_panics(&d).is_empty(), "their files are gone");
    }

    #[test]
    fn a_batch_is_compressed_json_with_who_and_which_version() {
        let gz = envelope("ab12cd34", "00ff00ff", &[serde_json::json!({"k": "start", "t": 1})]).unwrap();
        let mut text = String::new();
        flate2::read::GzDecoder::new(&gz[..]).read_to_string(&mut text).unwrap();
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v["install"], "ab12cd34");
        assert_eq!(v["app"], crate::version());
        assert_eq!(v["events"][0]["k"], "start");
    }
}

mod funnel {
    use super::super::watch::Funnel;
    use crate::update::UpdateState as U;
    use web_time::{Duration, Instant};

    #[test]
    fn the_updaters_way_event_by_event() {
        let mut f = Funnel::default();
        let t0 = Instant::now();
        let stages = |v: Vec<super::Ev>| v.iter().map(|e| e.json()["stage"].as_str().unwrap().to_string()).collect::<Vec<_>>();
        assert!(f.see(&U::None, None, t0).is_empty());
        assert_eq!(stages(f.see(&U::None, Some(5), t0)), ["check"]);
        assert!(f.see(&U::None, Some(5), t0).is_empty(), "the same look once");
        let notes = String::new();
        assert_eq!(stages(f.see(&U::Available { version: "4.0.0".into(), notes: notes.clone() }, Some(5), t0)), ["found"]);
        assert_eq!(stages(f.see(&U::Downloading { version: "4.0.0".into(), notes: notes.clone(), pct: 10 }, Some(5), t0)), ["download"]);
        assert!(f.see(&U::Downloading { version: "4.0.0".into(), notes: notes.clone(), pct: 50 }, Some(5), t0).is_empty(), "its progress is no event");
        let ready = f.see(&U::Ready { version: "4.0.0".into(), notes: notes.clone() }, Some(5), t0 + Duration::from_secs(9));
        assert_eq!(ready[0].json()["stage"], "downloaded");
        assert_eq!(ready[0].json()["secs"], 9.0);
        assert_eq!(ready[0].json()["to"], "4.0.0");
        assert_eq!(stages(f.see(&U::Installing { version: "4.0.0".into() }, Some(5), t0)), ["install"]);
        let failed = f.see(&U::Failed { why: "sin conexión a C:\\Users\\rei".into() }, Some(5), t0);
        assert_eq!(failed[0].json()["cat"], "red");
        assert!(!failed[0].json().to_string().contains("rei"));
    }
}


#[test]
fn a_pcs_code_is_its_install_ids_start() {
    assert_eq!(super::code_of("3f91c2aa0b7d4e15").as_deref(), Some("3F91C2"));
    assert_eq!(super::code_of(""), None, "no id yet: no code");
    assert_eq!(super::code_of("ab1"), None);
}
