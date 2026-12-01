//! Datos de uso: the section of Preferencias with its switch, the welcome's one-line notice, and the owners' Telemetría in
//! Configuración: tables first, sorted as the server sends them, with one plain trend of people per day.

use eframe::egui::{self, Align2, Color32, RichText, Sense, Vec2};
use serde_json::Value;

use super::config::{head, loading, muted};
use crate::CapikomaApp;
use crate::state::{Cmd, Screen};
use crate::theme::{self, Seg};
use crate::wording;

/// The link of the notice asked Preferencias to bring its section into view.
static SCROLL_TO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The first time after this update, one quiet line under the welcome.
pub fn notice(app: &mut CapikomaApp, ui: &mut egui::Ui) -> Vec<Cmd> {
    let mut cmds = vec![];
    if app.state.screen != Screen::Welcome || !crate::telemetry::notice_due() {
        return cmds;
    }
    crate::telemetry::notice_told();
    ui.vertical_centered(|ui| {
        ui.horizontal(|ui| {
            let words = "Capikoma ahora envía datos de uso, nunca tus páginas ni tus textos.";
            let link = "Ver Datos de uso";
            let w = text_w(ui, words) + text_w(ui, link) + 8.0;
            ui.add_space(((ui.available_width() - w) / 2.0).max(0.0));
            ui.label(RichText::new(words).size(theme::fs_sm()).color(theme::muted()));
            if ui
                .link(RichText::new(link).size(theme::fs_sm()).color(theme::accent()))
                .on_hover_text("Abrir Preferencias, donde se explica y se apaga")
                .clicked()
            {
                SCROLL_TO.store(true, std::sync::atomic::Ordering::Relaxed);
                cmds.extend(app.state.open_config(app.client.base(), Some(crate::config::Section::Prefs)));
            }
        });
    });
    cmds
}

fn text_w(ui: &egui::Ui, s: &str) -> f32 {
    ui.fonts_mut(|f| f.layout_no_wrap(s.to_string(), egui::FontId::proportional(theme::fs_sm()), Color32::WHITE).size().x)
}

/// Preferencias › Datos de uso.
pub fn prefs(ui: &mut egui::Ui) {
    if !crate::telemetry::available() {
        return;
    }
    let at = ui.cursor().top();
    head(ui, "activity", "Datos de uso", None);
    muted(
        ui,
        "Capikoma envía cómo se usa la app: cuándo se abre y con qué cuenta, el equipo, la versión y su canal, cuánto tardan las herramientas y los errores.",
    );
    muted(ui, "Nunca envía tus páginas, textos, guiones, nombres de archivo, títulos de obras ni contraseñas.");
    ui.add_space(4.0);
    let mut on = crate::telemetry::enabled();
    if ui
        .checkbox(&mut on, RichText::new("Enviar datos de uso").size(theme::fs_md()))
        .on_hover_text("Apagado, no se registra ni se envía nada desde este momento, y lo que esperaba para enviarse se borra")
        .changed()
    {
        crate::telemetry::set_enabled(on);
    }
    if SCROLL_TO.swap(false, std::sync::atomic::Ordering::Relaxed) {
        let r = egui::Rect::from_min_size(egui::pos2(ui.max_rect().left(), at), Vec2::new(10.0, 120.0));
        ui.scroll_to_rect(r, Some(egui::Align::TOP));
    }
}

// ---- Telemetría (owners)

const DAYS: [u32; 3] = [7, 30, 90];

pub fn telemetry(app: &mut CapikomaApp, ui: &mut egui::Ui) -> Vec<Cmd> {
    let mut cmds = vec![];
    let Some(c) = &mut app.state.config else { return cmds };
    let now = crate::library::now_ms();
    ui.horizontal(|ui| {
        let items: Vec<_> = DAYS
            .iter()
            .map(|d| {
                (
                    Seg::Text(match d {
                        7 => "7 días",
                        30 => "30 días",
                        _ => "90 días",
                    }),
                    "",
                    *d == c.telemetry_days,
                )
            })
            .collect();
        if let Some(i) = theme::group(ui, &items) {
            cmds.extend(c.set_telemetry_days(DAYS[i]).into_iter().map(Cmd::Cfg));
        }
        if theme::Btn::secondary("Actualizar").icon("refresh-cw").tip("Volver a pedir los números al servidor").show(ui).clicked() {
            cmds.extend(c.set_telemetry_days(c.telemetry_days).into_iter().map(Cmd::Cfg));
        }
    });
    ui.add_space(6.0);
    if loading(ui, &c.telemetry) {
        return cmds;
    }
    let Some(v) = c.telemetry.ready() else { return cmds };
    if v["session_count"].as_u64().unwrap_or(0) == 0 {
        head(ui, "users", "Personas activas", None);
        muted(
            ui,
            "Todavía no llegó ningún dato en estos días. Aparecen unos minutos después de que alguien abra Capikoma con esta versión y Datos de uso encendido.",
        );
        return cmds;
    }
    people(ui, v);
    sessions(ui, v, now);
    pcs(ui, v, now);
    tools(ui, v);
    pages(ui, v);
    errors(ui, v, now);
    updates(ui, v);
    cmds
}

// ---- Estado del servidor (operators)

/// The column of what each fact is.
const FACT_W: f32 = 230.0;

/// One fact of the report: what it is, and how it stands.
fn fact(ui: &mut egui::Ui, label: &str, value: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.allocate_ui_with_layout(Vec2::new(FACT_W, theme::fs_md() + 8.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.set_min_width(FACT_W);
            ui.add(egui::Label::new(RichText::new(label).size(theme::fs_md()).color(theme::muted())).truncate());
        });
        ui.add(egui::Label::new(RichText::new(value).size(theme::fs_md())).wrap());
    });
}

/// A sentence with its mark: a problem or a warning.
fn said(ui: &mut egui::Ui, icon: &str, color: Color32, text: &str) {
    ui.horizontal_top(|ui| {
        ui.add(theme::icon(icon, 15.0, color));
        ui.add(egui::Label::new(RichText::new(text).size(theme::fs_md())).wrap());
    });
    ui.add_space(2.0);
}

fn plural(n: u64, one: &str, many: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{n} {many}") }
}

/// Whether the server is healthy, as `api/health` says it: what's wrong first, then each part.
pub fn health(app: &mut CapikomaApp, ui: &mut egui::Ui) -> Vec<Cmd> {
    let mut cmds = vec![];
    let Some(c) = &mut app.state.config else { return cmds };
    let now = crate::library::now_ms();
    if theme::Btn::secondary("Actualizar").icon("refresh-cw").tip("Volver a pedir el estado al servidor").show(ui).clicked() {
        cmds.extend(c.ask_health().into_iter().map(Cmd::Cfg));
    }
    ui.add_space(8.0);
    if loading(ui, &c.health) {
        return cmds;
    }
    let Some(v) = c.health.ready() else { return cmds };
    let list = |k: &str| -> Vec<String> { v[k].as_array().into_iter().flatten().filter_map(|s| s.as_str().map(str::to_string)).collect() };
    let (problems, warnings) = (list("problems"), list("warnings"));
    if problems.is_empty() && warnings.is_empty() {
        said(ui, "circle-check", theme::ok(), "Todo en orden.");
    }
    for p in &problems {
        said(ui, "circle-x", theme::err(), p);
    }
    for w in &warnings {
        said(ui, "triangle-alert", theme::stale(), w);
    }

    head(ui, "folder", "Disco", None);
    let d = &v["disk"];
    match d["free_gb"].as_u64() {
        Some(free) => fact(ui, "Espacio libre", &format!("{free} GB de {} GB", n(&d["total_gb"]))),
        None => fact(ui, "Espacio libre", "No se pudo medir"),
    }
    muted(ui, "Con menos de 40 GB libres sale un aviso. Con menos de 15 GB se detienen las subidas y los trabajos de pago; lo ya guardado se sigue guardando.");

    head(ui, "cloud", "Bucket de las obras", None);
    store(ui, &v["bucket"]);

    head(ui, "list", "Cola de trabajos", None);
    let q = &v["queue"];
    fact(ui, "Corriendo", &n(&q["running"]).to_string());
    let waiting = n(&q["queued"]);
    fact(ui, "En espera", &if waiting == 0 { "0".to_string() } else { format!("{waiting}, el más antiguo hace {} min", n(&q["oldest_queued_minutes"])) });
    fact(ui, "Fallaron en la última hora", &n(&q["failed_recent"]).to_string());
    for s in q["stuck"].as_array().into_iter().flatten() {
        fact(ui, "Sin terminar", &format!("{} lleva {} min", st(&s["page"]), n(&s["minutes"])));
    }

    head(ui, "cpu", "PCs con GPU", None);
    let g = &v["gpu"];
    let connected = n(&g["pcs"]) + n(&g["browsers"]);
    fact(ui, "Conectadas", &if connected == 0 { "Ninguna".to_string() } else { format!("{connected}, {} trabajando", n(&g["busy"])) });
    fact(ui, "Esperan Manga LaMa", &plural(n(&g["pages_waiting"]), "página", "páginas"));
    fact(ui, "Esperan escalado", &plural(n(&g["upscales_waiting"]), "página", "páginas"));

    head(ui, "wallet", "Recargas desde Capibara Traductor", None);
    let r = &v["recargas"];
    if r["configured"] == true {
        let ok = n(&r["ok_at"]);
        fact(ui, "Última lectura buena", &if ok == 0 { "Ninguna desde que arrancó el servidor".to_string() } else { crate::library::ago_es(ok, now) });
        let e = st(&r["error"]);
        if !e.is_empty() {
            fact(ui, "Último intento", &format!("{}: {e}", crate::library::ago_es(n(&r["tried_at"]), now)));
        }
    } else {
        fact(ui, "Conexión", "Sin configurar en este servidor");
    }

    head(ui, "key-round", "Claves de los modelos", None);
    let m = &v["models"];
    for k in m["keys"].as_array().into_iter().flatten() {
        fact(ui, &st(&k["name"]), if k["present"] == true { "Presente" } else { "Falta" });
    }
    let last = n(&m["last_call_at"]);
    fact(
        ui,
        "Última llamada que respondió",
        &if last == 0 { "Ninguna todavía".to_string() } else { format!("{} ({})", crate::library::ago_es(last, now), st(&m["last_call"])) },
    );
    muted(
        ui,
        if m["paid_ai"] == true {
            "No se hacen llamadas de prueba a los modelos: aquí solo se ve si la clave está y cuándo respondió la última llamada cobrada."
        } else {
            "La IA de pago está apagada en este servidor: las claves no hacen falta."
        },
    );

    head(ui, "download", "Versión", None);
    let commit = st(&v["commit"]);
    fact(ui, "Capikoma", &if commit.is_empty() { st(&v["version"]) } else { format!("{}, commit {commit}", st(&v["version"])) });
    fact(
        ui,
        "En marcha",
        &match crate::library::ago_es(n(&v["started"]), now).as_str() {
            "ahora" => "Desde hace menos de 1 min".to_string(),
            ago => format!("Desde {ago}"),
        },
    );
    cmds
}

/// The works' bucket (bucket.rs): what it holds, what of it is on this disk, what waits to go up.
fn store(ui: &mut egui::Ui, b: &Value) {
    if b.is_null() {
        fact(ui, "Bucket", "Sin configurar");
        muted(ui, "Las obras están solo en el disco de este servidor.");
        return;
    }
    if b["moved"] != true {
        fact(ui, "Paso inicial", "Sin hacer");
        muted(ui, "El servidor no sube ni saca nada del disco hasta que las obras de hoy pasen al bucket, una sola vez, con capikoma --store-move. Primero con --dry-run, que dice cuánto hay que subir.");
        return;
    }
    let (bytes, off) = (n(&b["bytes"]), n(&b["evicted_bytes"]));
    fact(ui, "En el bucket", &format!("{}, {}", plural(n(&b["files"]), "archivo", "archivos"), size(bytes)));
    fact(ui, "Caché en el disco", &size(bytes.saturating_sub(off)));
    fact(ui, "Solo en el bucket", &if n(&b["evicted"]) == 0 { "Nada".to_string() } else { format!("{}, {}", plural(n(&b["evicted"]), "archivo", "archivos"), size(off)) });
    let waiting = n(&b["waiting"]);
    fact(ui, "Por subir", &if waiting == 0 { "Nada".to_string() } else { format!("{}, {}", plural(waiting, "archivo", "archivos"), size(n(&b["waiting_bytes"]))) });
    muted(ui, "Un capítulo que nadie abre en 14 días deja el disco cuando ya está en el bucket, y vuelve solo cuando alguien lo abre.");
}

/// "850 KB", "12,4 MB", "3,1 GB".
fn size(b: u64) -> String {
    let x = b as f64;
    if x >= 1e9 {
        format!("{:.1} GB", x / 1e9).replace('.', ",")
    } else if x >= 1e6 {
        format!("{:.1} MB", x / 1e6).replace('.', ",")
    } else {
        format!("{} KB", b.div_ceil(1000))
    }
}

fn n(v: &Value) -> u64 {
    v.as_f64().unwrap_or(0.0).round() as u64
}

fn st(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_string()
}

/// "45 s", "12 min", "2 h 5 min".
fn dur(secs: f64) -> String {
    let s = secs.round() as u64;
    match s {
        0..60 => format!("{s} s"),
        60..3600 => format!("{} min", s / 60),
        _ if s % 3600 / 60 == 0 => format!("{} h", s / 3600),
        _ => format!("{} h {} min", s / 3600, s % 3600 / 60),
    }
}

/// A short time: "850 ms", "1,2 s", "3 min".
fn ms(x: f64) -> String {
    if x < 1000.0 {
        format!("{} ms", x.round())
    } else if x < 60_000.0 {
        format!("{:.1} s", x / 1000.0).replace('.', ",")
    } else {
        dur(x / 1000.0)
    }
}

fn gb(mb: &Value) -> String {
    match mb.as_f64() {
        Some(m) if m > 0.0 => format!("{} GB", (m / 1024.0).round()),
        _ => String::new(),
    }
}

fn fails(row: &Value) -> String {
    let f = n(&row["failed"]);
    if f == 0 { "0".into() } else { format!("{f} ({} %)", (row["fail_share"].as_f64().unwrap_or(0.0) * 100.0).round()) }
}

fn device(v: &Value) -> String {
    match v.as_str().unwrap_or_default() {
        "directml" => "DirectML".into(),
        "gpu" => "GPU".into(),
        "cpu" => "CPU".into(),
        "desconocido" | "" => "Sin dato".into(),
        o => o.to_string(),
    }
}

fn how(v: &Value) -> String {
    match v.as_str().unwrap_or_default() {
        "autostart" => "Con Windows".into(),
        "enlace" => "Enlace".into(),
        "" => String::new(),
        _ => "Normal".into(),
    }
}

/// `2026-11-05` as "5 nov".
fn day_es(d: &str) -> String {
    const M: [&str; 12] = ["ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sep", "oct", "nov", "dic"];
    let mut p = d.split('-').skip(1);
    let (Some(m), Some(day)) = (p.next().and_then(|m| m.parse::<usize>().ok()), p.next().and_then(|x| x.parse::<u32>().ok())) else { return d.into() };
    format!("{day} {}", M.get(m.wrapping_sub(1)).copied().unwrap_or(""))
}

/// A column: its title, numbers to the right, and whether it gives way when the table doesn't fit.
#[derive(Clone, Copy)]
struct Col(&'static str, bool, bool);

const TEXT: fn(&'static str) -> Col = |t| Col(t, false, false);
const WIDE: fn(&'static str) -> Col = |t| Col(t, false, true);
const NUM: fn(&'static str) -> Col = |t| Col(t, true, false);

/// A plain table: one line a row, numbers aligned to the right; what doesn't fit gives way in the wide columns (the whole
/// row said on hover), and past that the table scrolls inside.
fn table(ui: &mut egui::Ui, id: &str, cols: &[Col], rows: &[Vec<String>], empty: &str) {
    if rows.is_empty() {
        muted(ui, empty);
        return;
    }
    let size = theme::fs_sm();
    let font = egui::FontId::proportional(size);
    let width = |ui: &egui::Ui, s: &str| ui.fonts_mut(|f| f.layout_no_wrap(s.to_string(), font.clone(), Color32::WHITE).size().x);
    const GAP: f32 = 14.0;
    let mut w: Vec<f32> = cols.iter().map(|c| width(ui, c.0)).collect();
    for r in rows {
        for (i, c) in r.iter().enumerate().take(w.len()) {
            w[i] = w[i].max(width(ui, c));
        }
    }
    // (the scroll bar's room on the right)
    let avail = ui.available_width() - 14.0;
    let total = fit_columns(&mut w, &cols.iter().map(|c| c.2).collect::<Vec<_>>(), avail, GAP);
    let row_h = size + 10.0;
    let draw = |ui: &mut egui::Ui, cells: Vec<&str>, color: Color32, sense: Sense| {
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(total.max(avail), row_h), sense);
        if resp.hovered() {
            ui.painter().rect_filled(rect, 2.0, theme::panel2());
        }
        let mut x = rect.left();
        for ((c, cw), text) in cols.iter().zip(&w).zip(cells) {
            let cell = egui::Rect::from_min_size(egui::pos2(x, rect.top()), Vec2::new(*cw, row_h));
            let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), font.clone(), color);
            job.wrap = egui::text::TextWrapping::truncate_at_width(*cw);
            let g = ui.fonts_mut(|f| f.layout_job(job));
            let at = if c.1 {
                egui::pos2(cell.right() - g.size().x, cell.center().y - g.size().y / 2.0)
            } else {
                egui::pos2(cell.left(), cell.center().y - g.size().y / 2.0)
            };
            ui.painter().galley(at, g, color);
            x += cw + GAP;
        }
        ui.painter().hline(rect.x_range(), rect.bottom(), egui::Stroke::new(1.0, theme::line()));
        resp
    };
    // (wider than the section: it scrolls inside, by the bar or by dragging; the section stays where it is)
    let all = |ui: &mut egui::Ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        draw(ui, cols.iter().map(|c| c.0).collect(), theme::muted(), Sense::hover());
        for r in rows {
            let resp = draw(ui, r.iter().map(String::as_str).collect(), theme::text(), Sense::hover());
            resp.on_hover_ui(|ui| {
                for (c, t) in cols.iter().zip(r) {
                    if !t.is_empty() {
                        ui.label(RichText::new(format!("{}: {t}", c.0)).size(size));
                    }
                }
            });
        }
    };
    ui.push_id(id, |ui| {
        if total > avail {
            egui::ScrollArea::horizontal().scroll_source(egui::scroll_area::ScrollSource::ALL).auto_shrink([false, true]).max_width(avail).show(ui, all);
        } else {
            all(ui);
        }
    });
}

/// The columns' widths (their longest cell) made to fit `avail`, the wide ones giving way down to a width that still reads
/// (`MIN_WIDE`), never a short one. -> the table's whole width; past `avail`, it scrolls.
fn fit_columns(w: &mut [f32], wide: &[bool], avail: f32, gap: f32) -> f32 {
    const MIN_WIDE: f32 = 150.0;
    let sum = |w: &[f32]| w.iter().sum::<f32>() + gap * (w.len() as f32 - 1.0);
    let over = sum(w) - avail;
    if over > 0.0 {
        let room: f32 = w.iter().zip(wide).filter(|(_, is)| **is).map(|(x, _)| (x - MIN_WIDE).max(0.0)).sum();
        if room > 0.0 {
            let k = (over / room).min(1.0);
            for (x, is) in w.iter_mut().zip(wide) {
                if *is && *x > MIN_WIDE {
                    *x -= (*x - MIN_WIDE) * k;
                }
            }
        }
    }
    sum(w)
}

fn line(ui: &mut egui::Ui, text: impl Into<String>) {
    ui.add_space(4.0);
    muted(ui, text);
}

fn sub(ui: &mut egui::Ui, text: &str) {
    ui.add_space(10.0);
    ui.label(RichText::new(text).size(theme::fs_md()));
    ui.add_space(2.0);
}

fn people(ui: &mut egui::Ui, v: &Value) {
    head(ui, "users", "Personas activas", None);
    let p = &v["people"];
    ui.horizontal(|ui| {
        for (label, x) in [("24 horas", &p["day"]), ("7 días", &p["week"]), ("30 días", &p["month"])] {
            ui.vertical(|ui| {
                ui.label(RichText::new(n(x).to_string()).font(theme::semi(theme::fs_xl())));
                ui.label(RichText::new(label).size(theme::fs_sm()).color(theme::muted()));
            });
            ui.add_space(24.0);
        }
    });
    sub(ui, "Personas por día");
    let days = p["per_day"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    trend(ui, days);
    egui::CollapsingHeader::new(RichText::new("Ver como tabla").size(theme::fs_sm())).id_salt("telemetria-dias").show(ui, |ui| {
        let rows: Vec<Vec<String>> = days
            .iter()
            .rev()
            .map(|d| vec![day_es(d["day"].as_str().unwrap_or_default()), n(&d["people"]).to_string(), n(&d["sessions"]).to_string()])
            .collect();
        table(ui, "dias", &[TEXT("Día"), NUM("Personas"), NUM("Sesiones")], &rows, "Sin días.");
    });
    sub(ui, "Versiones en uso");
    let rows: Vec<Vec<String>> = v["versions"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|r| vec![st(&r["version"]), channel_es(&r["channel"]).to_string(), n(&r["installs"]).to_string(), n(&r["sessions"]).to_string()])
        .collect();
    table(ui, "versiones", &[TEXT("Versión"), TEXT("Canal"), NUM("Equipos"), NUM("Sesiones")], &rows, "Sin datos todavía.");
}

/// People per day as thin bars on one scale: its top and zero marked, the first and last day named, each day told on hover
/// (the whole column reacts, not only its bar).
fn trend(ui: &mut egui::Ui, days: &[Value]) {
    const H: f32 = 96.0;
    const AXIS: f32 = 26.0;
    let w = ui.available_width().min(760.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, H + 20.0), Sense::hover());
    let p = ui.painter();
    let top = days.iter().map(|d| n(&d["people"])).max().unwrap_or(0).max(1);
    let plot = egui::Rect::from_min_max(egui::pos2(rect.left() + AXIS, rect.top() + 6.0), egui::pos2(rect.right(), rect.top() + H));
    let font = egui::FontId::proportional(theme::fs_xs());
    for (y, label) in [(plot.top(), top.to_string()), (plot.bottom(), "0".to_string())] {
        p.hline(plot.x_range(), y, egui::Stroke::new(1.0, theme::line()));
        p.text(egui::pos2(rect.left() + AXIS - 6.0, y), Align2::RIGHT_CENTER, label, font.clone(), theme::muted());
    }
    let count = days.len().max(1) as f32;
    let step = plot.width() / count;
    let bar = (step - 2.0).clamp(1.0, 14.0);
    for (i, d) in days.iter().enumerate() {
        let col =
            egui::Rect::from_min_max(egui::pos2(plot.left() + i as f32 * step, plot.top()), egui::pos2(plot.left() + (i + 1) as f32 * step, plot.bottom()));
        let people = n(&d["people"]);
        let resp = ui.interact(col, ui.scope_id().with(("dia", i)), Sense::hover());
        if resp.hovered() {
            ui.painter().rect_filled(col, 2.0, theme::panel2());
        }
        if people > 0 {
            let h = (people as f32 / top as f32 * plot.height()).max(3.0);
            let r = egui::Rect::from_center_size(egui::pos2(col.center().x, plot.bottom() - h / 2.0), Vec2::new(bar, h));
            let round = (bar / 2.0).min(4.0) as u8;
            ui.painter().rect_filled(r, egui::CornerRadius { nw: round, ne: round, sw: 0, se: 0 }, theme::accent());
        }
        let day = day_es(d["day"].as_str().unwrap_or_default());
        let sessions = n(&d["sessions"]);
        resp.on_hover_text(format!(
            "{day}: {}, {}",
            crate::library::plural(people as usize, "persona", "personas"),
            crate::library::plural(sessions as usize, "sesión", "sesiones")
        ));
    }
    let (first, last) = (days.first(), days.last());
    let y = plot.bottom() + 11.0;
    if let Some(d) = first {
        ui.painter().text(egui::pos2(plot.left(), y), Align2::LEFT_CENTER, day_es(d["day"].as_str().unwrap_or_default()), font.clone(), theme::muted());
    }
    if let Some(d) = last {
        ui.painter().text(egui::pos2(plot.right(), y), Align2::RIGHT_CENTER, day_es(d["day"].as_str().unwrap_or_default()), font, theme::muted());
    }
}

fn sessions(ui: &mut egui::Ui, v: &Value, now: u64) {
    let total = v["session_count"].as_u64().unwrap_or(0);
    head(ui, "clock", "Sesiones recientes", Some(total as usize));
    let rows: Vec<Vec<String>> = v["sessions"]
        .as_array()
        .into_iter()
        .flatten()
        .take(30)
        .map(|r| {
            vec![
                st(&r["who"]),
                crate::library::ago_es(n(&r["opened"]), now),
                if n(&r["secs"]) == 0 { "Recién".into() } else { dur(r["secs"].as_f64().unwrap_or(0.0)) },
                dur(r["focus"].as_f64().unwrap_or(0.0)),
                dur(r["active"].as_f64().unwrap_or(0.0)),
                st(&r["version"]),
                how(&r["how"]),
                st(&r["equipo"]),
            ]
        })
        .collect();
    table(
        ui,
        "sesiones",
        &[TEXT("Quién"), TEXT("Abierta"), NUM("Duración"), NUM("En foco"), NUM("En uso"), TEXT("Versión"), TEXT("Inicio"), WIDE("Equipo")],
        &rows,
        "Sin sesiones en estos días.",
    );
}

fn pcs(ui: &mut egui::Ui, v: &Value, now: u64) {
    let list = v["pcs"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    head(ui, "cpu", "Equipos", Some(list.len()));
    let rows: Vec<Vec<String>> = list
        .iter()
        .map(|p| {
            vec![
                st(&p["who"]),
                st(&p["os"]),
                st(&p["cpu"]),
                if n(&p["cores"]) > 0 { n(&p["cores"]).to_string() } else { String::new() },
                gb(&p["ram_mb"]),
                st(&p["gpu"]),
                st(&p["backend"]),
                st(&p["driver"]),
                gb(&p["vram_mb"]),
                if p["directml"].as_bool().unwrap_or(false) { "Sí".into() } else { "No".into() },
                st(&p["monitors"]),
                st(&p["window"]),
                gb(&p["disk_mb"]),
                match p["battery"].as_bool() {
                    Some(true) => "Sí".into(),
                    Some(false) => "No".into(),
                    None => String::new(),
                },
                st(&p["lang"]),
                crate::library::ago_es(n(&p["last"]), now),
            ]
        })
        .collect();
    table(
        ui,
        "equipos",
        &[
            TEXT("Quién"),
            WIDE("Sistema"),
            WIDE("Procesador"),
            NUM("Núcleos"),
            NUM("RAM"),
            WIDE("GPU"),
            TEXT("Backend"),
            WIDE("Driver"),
            NUM("VRAM"),
            TEXT("DirectML"),
            WIDE("Pantallas"),
            TEXT("Ventana"),
            NUM("Disco libre"),
            TEXT("Con batería"),
            TEXT("Idioma"),
            TEXT("Visto"),
        ],
        &rows,
        "Ningún equipo dijo sus datos en estos días.",
    );
}

fn runs(ui: &mut egui::Ui, id: &str, first: &'static str, key: &str, name: fn(&str) -> String, list: &Value, empty: &str) {
    let rows: Vec<Vec<String>> = list
        .as_array()
        .into_iter()
        .flatten()
        .map(|r| {
            vec![
                name(r[key].as_str().unwrap_or_default()),
                device(&r["device"]),
                n(&r["count"]).to_string(),
                ms(r["p50"].as_f64().unwrap_or(0.0) * 1000.0),
                ms(r["p95"].as_f64().unwrap_or(0.0) * 1000.0),
                fails(r),
                n(&r["cancelled"]).to_string(),
            ]
        })
        .collect();
    table(ui, id, &[WIDE(first), TEXT("Dispositivo"), NUM("Veces"), NUM("p50"), NUM("p95"), NUM("Fallos"), NUM("Canceladas")], &rows, empty);
}

fn tools(ui: &mut egui::Ui, v: &Value) {
    head(ui, "cpu", "Herramientas", None);
    sub(ui, "IA en esta PC");
    runs(ui, "ia", "Herramienta", "tool", wording::command_es, &v["tools"], "Nadie usó Quitar con IA ni otra herramienta de IA en estos días.");
    sub(ui, "Trabajos del worker");
    runs(ui, "worker", "Tipo", "kind", wording::worker_kind_es, &v["worker"]["tasks"], "Ningún worker terminó trabajos en estos días.");
    let w = &v["worker"];
    line(ui, format!("Workers: {} encendidos, {} en pausa, {} apagados.", n(&w["on"]), n(&w["paused"]), n(&w["off"])));
    sub(ui, "Herramientas en la mano");
    let rows: Vec<Vec<String>> = v["picked"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|r| vec![wording::hand_tool_es(r["tool"].as_str().unwrap_or_default()), n(&r["count"]).to_string(), dur(r["secs"].as_f64().unwrap_or(0.0))])
        .collect();
    table(ui, "mano", &[WIDE("Herramienta"), NUM("Veces"), NUM("Tiempo")], &rows, "Nadie eligió una herramienta en estos días.");
    let (c, a) = (&v["capishot"], &v["activity"]);
    line(
        ui,
        format!(
            "Capishot completo: abierto {}, {} en total. Textos enviados: {}. Cambios en vivo recibidos: {}.",
            crate::library::plural(n(&c["opened"]) as usize, "vez", "veces"),
            dur(c["secs"].as_f64().unwrap_or(0.0)),
            n(&a["texts"]),
            n(&a["ops_in"])
        ),
    );
    let cmds: Vec<Vec<String>> = v["commands"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|r| vec![wording::command_es(r["cmd"].as_str().unwrap_or_default()), n(&r["count"]).to_string()])
        .collect();
    if !cmds.is_empty() {
        sub(ui, "Trabajos de Capishot");
        table(ui, "cmds", &[WIDE("Comando"), NUM("Veces")], &cmds, "");
    }
}

fn pages(ui: &mut egui::Ui, v: &Value) {
    head(ui, "file-code", "Páginas", None);
    let both = |r: &Value, f: &str| format!("{} / {}", ms(r[format!("{f}_p50")].as_f64().unwrap_or(0.0)), ms(r[format!("{f}_p95")].as_f64().unwrap_or(0.0)));
    let rows: Vec<Vec<String>> = v["pages"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|r| {
            vec![
                st(&r["version"]),
                n(&r["count"]).to_string(),
                n(&r["failed"]).to_string(),
                both(r, "download"),
                both(r, "decode"),
                both(r, "build"),
                both(r, "first"),
                both(r, "final"),
            ]
        })
        .collect();
    sub(ui, "Abrir una página (p50 / p95)");
    table(
        ui,
        "paginas",
        &[TEXT("Versión"), NUM("Abiertas"), NUM("Fallos"), NUM("Descarga"), NUM("Decodificar"), NUM("Armar"), NUM("Primer cuadro"), NUM("Cuadro final")],
        &rows,
        "Nadie abrió una página en estos días.",
    );
    sub(ui, "Tiempo por paso");
    let rows: Vec<Vec<String>> = v["steps"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|r| vec![wording::step_es(r["step"].as_str().unwrap_or_default()), n(&r["count"]).to_string(), dur(r["secs"].as_f64().unwrap_or(0.0))])
        .collect();
    table(ui, "pasos", &[WIDE("Paso"), NUM("Veces"), NUM("Tiempo")], &rows, "Sin pasos en estos días.");
    let panes: Vec<String> = v["panes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|p| p["on"].as_bool().unwrap_or(false))
        .map(|p| format!("{} {}", wording::pane_es(p["pane"].as_str().unwrap_or_default()), crate::library::plural(n(&p["count"]) as usize, "vez", "veces")))
        .collect();
    if !panes.is_empty() {
        line(ui, format!("Paneles abiertos: {}.", panes.join(", ")));
    }
    sub(ui, "Guardados");
    let rows: Vec<Vec<String>> = v["saves"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|r| {
            vec![
                wording::saved_es(r["what"].as_str().unwrap_or_default()),
                n(&r["count"]).to_string(),
                ms(r["p50"].as_f64().unwrap_or(0.0) * 1000.0),
                ms(r["p95"].as_f64().unwrap_or(0.0) * 1000.0),
                fails(r),
            ]
        })
        .collect();
    table(ui, "guardados", &[WIDE("Qué"), NUM("Veces"), NUM("p50"), NUM("p95"), NUM("Fallos")], &rows, "Nadie guardó en estos días.");
    sub(ui, "Tiempo de cada cuadro");
    let rows: Vec<Vec<String>> = v["frames"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|r| {
            vec![
                wording::screen_es(r["screen"].as_str().unwrap_or_default()),
                st(&r["version"]),
                n(&r["frames"]).to_string(),
                ms(r["p50"].as_f64().unwrap_or(0.0)),
                ms(r["p95"].as_f64().unwrap_or(0.0)),
                ms(r["p99"].as_f64().unwrap_or(0.0)),
            ]
        })
        .collect();
    table(
        ui,
        "cuadros",
        &[WIDE("Pantalla"), TEXT("Versión"), NUM("Cuadros"), NUM("p50"), NUM("p95"), NUM("p99")],
        &rows,
        "Los cuadros se envían cada 5 minutos y al cerrar.",
    );
    let start: Vec<String> =
        v["startup"].as_array().into_iter().flatten().map(|r| format!("{}: {}", st(&r["version"]), ms(r["p50"].as_f64().unwrap_or(0.0)))).collect();
    if !start.is_empty() {
        line(ui, format!("Hasta el primer cuadro, p50 por versión: {}.", start.join(", ")));
    }
    let mem: Vec<String> =
        v["memory"].as_array().into_iter().flatten().map(|r| format!("{}: {} MB, hasta {} MB", st(&r["version"]), n(&r["p50"]), n(&r["max"]))).collect();
    if !mem.is_empty() {
        line(ui, format!("Memoria, p50 por versión: {}.", mem.join("; ")));
    }
}

/// A row's channel in words: a server or a version from before the channels says none, and those are all Estable.
fn channel_es(c: &Value) -> &'static str {
    if c.as_str() == Some("experimental") { "Experimental" } else { "Estable" }
}

fn errors(ui: &mut egui::Ui, v: &Value, now: u64) {
    head(ui, "triangle-alert", "Errores", None);
    let kind = |k: &Value| match k.as_str().unwrap_or_default() {
        "shown" => "Mostrado a la persona".to_string(),
        "capishot" => "Capishot".into(),
        "page" => "Abrir una página".into(),
        "panic" => "Cierre inesperado".into(),
        o => o.to_string(),
    };
    let rows: Vec<Vec<String>> = v["errors"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|r| {
            vec![
                kind(&r["kind"]),
                wording::category_es(r["category"].as_str().unwrap_or_default()),
                n(&r["count"]).to_string(),
                crate::library::ago_es(n(&r["last"]), now),
            ]
        })
        .collect();
    table(ui, "errores", &[TEXT("Tipo"), WIDE("Categoría"), NUM("Veces"), TEXT("Último")], &rows, "Ningún error en estos días.");
    let rows: Vec<Vec<String>> = v["panics"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|r| vec![st(&r["where"]), st(&r["version"]), n(&r["count"]).to_string(), n(&r["experimental"]).to_string(), st(&r["msg"])])
        .collect();
    if !rows.is_empty() {
        sub(ui, "Cierres inesperados");
        table(ui, "panics", &[TEXT("Dónde"), TEXT("Versión"), NUM("Veces"), NUM("En Experimental"), WIDE("Mensaje")], &rows, "");
    }
    let (o, s) = (&v["offline"], &v["server"]);
    line(
        ui,
        format!("Sin conexión: {}, {} en total.", crate::library::plural(n(&o["count"]) as usize, "vez", "veces"), dur(o["secs"].as_f64().unwrap_or(0.0))),
    );
    line(
        ui,
        format!(
            "Respuestas del servidor: {}, p50 {}, p95 {}, {} fallidas.",
            n(&s["count"]),
            ms(s["p50"].as_f64().unwrap_or(0.0)),
            ms(s["p95"].as_f64().unwrap_or(0.0)),
            n(&s["failed"])
        ),
    );
    if n(&v["dropped"]) > 0 {
        line(ui, format!("Eventos descartados por cola llena: {}.", n(&v["dropped"])));
    }
}

fn updates(ui: &mut egui::Ui, v: &Value) {
    head(ui, "refresh-cw", "Actualizaciones", None);
    let u = &v["updates"];
    let row = vec![
        n(&u["checks"]).to_string(),
        n(&u["found"]).to_string(),
        n(&u["downloads"]).to_string(),
        n(&u["downloaded"]).to_string(),
        n(&u["installs"]).to_string(),
        n(&u["failed"]).to_string(),
        dur(u["download_p50"].as_f64().unwrap_or(0.0)),
    ];
    table(
        ui,
        "updates",
        &[NUM("Búsquedas"), NUM("Encontradas"), NUM("Descargas"), NUM("Descargadas"), NUM("Instaladas"), NUM("Fallos"), NUM("Descarga p50")],
        &[row],
        "",
    );
    if let Some(by) = u["failed_by"].as_object().filter(|b| !b.is_empty()) {
        let s: Vec<String> = by.iter().map(|(k, c)| format!("{k}: {}", n(c))).collect();
        line(ui, format!("Fallos por categoría: {}.", s.join(", ")));
    }
    let m = &v["models"];
    line(
        ui,
        format!(
            "Modelos de IA: {} descargas, {} fallos, {} MB/s de mediana.",
            n(&m["downloads"]),
            n(&m["failed"]),
            format!("{:.1}", m["mbps_p50"].as_f64().unwrap_or(0.0)).replace('.', ",")
        ),
    );
}

#[cfg(test)]
mod tests {
    use super::fit_columns;

    #[test]
    fn a_table_fits_or_scrolls_and_never_cuts_a_short_column() {
        // (it fits: as they are)
        let mut w = [100.0, 300.0];
        assert_eq!(fit_columns(&mut w, &[false, true], 1000.0, 10.0), 410.0);
        assert_eq!(w, [100.0, 300.0]);
        // (a little over: the wide one gives way)
        let mut w = [100.0, 400.0];
        assert_eq!(fit_columns(&mut w, &[false, true], 350.0, 10.0), 350.0);
        assert_eq!(w, [100.0, 240.0]);
        // (far over: the wide ones stop where they still read, short ones whole, and the table scrolls)
        let mut w = [100.0, 400.0, 80.0];
        let total = fit_columns(&mut w, &[false, true, false], 200.0, 10.0);
        assert_eq!(w, [100.0, 150.0, 80.0]);
        assert_eq!(total, 350.0);
        // (a short wide one isn't touched)
        let mut w = [120.0, 90.0];
        assert_eq!(fit_columns(&mut w, &[true, true], 100.0, 10.0), 220.0);
    }
}
