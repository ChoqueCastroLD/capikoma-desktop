//! Facturación del scan (billing.rs): the balance with Recargar, the top-ups, the spending by day and tool, a day
//! unfolded into its calls. And Recargar itself, the one button wherever a balance stops something.

use eframe::egui::{self, RichText, Vec2};

use crate::api::Scan;
use crate::app::CapikomaApp;
use crate::billing::{self, View};
use crate::state::{Cmd, Dialog, Load};
use crate::theme::{self, Btn, Size};
use crate::translate::balance;

const W: f32 = 680.0;
/// The columns of a call: time, who, work and page, model, amount.
const COL_TIME: f32 = 52.0;
const COL_WHO: f32 = 110.0;
const COL_MODEL: f32 = 150.0;
const COL_USD: f32 = 74.0;

/// Why nothing paid can be used on `work` now, in the one place every paid tool asks (Revisar a fondo, Aplicar
/// correcciones, Traducir con IA, Relleno generativo, Usar Capibot...): the server without paid AI, no account or no scan
/// of the work, no permission to spend, the balance at zero or below. `topup`: Recargar goes beside the reason.
#[derive(Debug, Clone, PartialEq)]
pub struct PaidOff {
    pub why: String,
    pub topup: Option<Scan>,
}

pub fn paid_off(app: &CapikomaApp, work: &str) -> Option<PaidOff> {
    if app.state.pg.paid_ai == Some(false) {
        return Some(PaidOff { why: "La IA de pago de Capikoma no está disponible en este servidor: todo lo manual sigue funcionando".to_string(), topup: None });
    }
    match super::translate::payer(app, work) {
        Ok(s) => crate::translate::scan_blocked(&s).map(|why| PaidOff { why, topup: crate::translate::needs_topup(&s).then_some(s) }),
        Err(why) => Some(PaidOff { why, topup: None }),
    }
}

/// The same for what needs Claude (Hacer todo, reading, writing and reviewing with AI): also off while the server's key
/// is refused, said; everything else goes on.
pub fn claude_off(app: &CapikomaApp, work: &str) -> Option<PaidOff> {
    if let Some(why) = &app.state.pg.claude_down {
        return Some(PaidOff { why: why.clone(), topup: None });
    }
    paid_off(app, work)
}

/// The reason in sight under the tools it greys, with Recargar beside it when the balance is what's missing.
pub fn paid_off_line(state: &mut crate::state::State, ui: &mut egui::Ui, off: &PaidOff) {
    let h = theme::fs_sm() + 10.0;
    ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), h), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.set_min_height(h);
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.add_space(2.0);
        ui.add(egui::Label::new(RichText::new(&off.why).size(theme::fs_sm()).color(theme::stale())).truncate()).on_hover_text(&off.why);
        if let Some(s) = &off.topup {
            recargar(state, ui, s, Size::Sm);
        }
    });
}

/// Recargar: Capibara's finance page of the scan, in the browser; back in the app its balance is asked again. -> clicked.
pub fn recargar(state: &mut crate::state::State, ui: &mut egui::Ui, s: &Scan, size: Size) -> bool {
    let clicked = recargar_button(ui, s, size);
    if clicked {
        state.recargar();
    }
    clicked
}

/// Recargar's button alone (it opens the page): whoever shows it calls `State::recargar` when it's clicked.
pub fn recargar_button(ui: &mut egui::Ui, s: &Scan, size: Size) -> bool {
    let Some(url) = s.recarga_url.clone().filter(|u| !u.is_empty()) else { return false };
    let clicked = Btn::secondary("Recargar").icon("wallet").size(size).tip(billing::RECARGA_LINE).show(ui).clicked();
    if clicked {
        ui.ctx().open_url(egui::OpenUrl::new_tab(url));
    }
    clicked
}

/// The window. -> closed.
pub fn window(app: &mut CapikomaApp, ui: &mut egui::Ui, v: &View, cmds: &mut Vec<Cmd>) -> bool {
    ui.set_width(W);
    ui.label(RichText::new(if v.grupo { "Facturación del grupo" } else { "Facturación del scan" }).font(theme::semi(theme::fs_xl())));
    ui.add_space(2.0);
    ui.label(RichText::new(format!("El saldo de Capikoma de {}", v.name)).size(theme::fs_sm()).color(theme::muted()));
    ui.add_space(14.0);
    let scan = app.state.me.as_ref().and_then(|m| m.scans.iter().find(|s| s.id == v.scan).cloned());
    match &v.load {
        Load::Ready(b) => {
            head(app, ui, b, scan.as_ref());
            ui.add_space(16.0);
            egui::ScrollArea::vertical().max_height(560.0).auto_shrink([false, true]).show(ui, |ui| {
                topups(ui, b, v.grupo);
                ui.add_space(18.0);
                if let Some(open) = days(ui, b, v.open.as_deref())
                    && let Some(Dialog::Billing(x)) = &mut app.state.dialog
                {
                    x.open = if x.open.as_deref() == Some(open.as_str()) { None } else { Some(open) };
                }
            });
        }
        Load::Failed(e) => {
            ui.label(RichText::new(e).size(theme::fs_md()).color(theme::err()));
            ui.add_space(8.0);
            if Btn::secondary("Reintentar").icon("refresh-cw").size(Size::Sm).show(ui).clicked() {
                if let Some(Dialog::Billing(x)) = &mut app.state.dialog {
                    x.load = Load::Loading;
                }
                cmds.push(Cmd::Billing(v.scan));
            }
        }
        _ => {
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().size(14.0).color(theme::muted()));
                ui.label(RichText::new("Leyendo la facturación").size(theme::fs_md()).color(theme::muted()));
            });
        }
    }
    ui.add_space(14.0);
    let mut close = false;
    ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), theme::H), egui::Layout::right_to_left(egui::Align::Center), |ui| {
        close = Btn::secondary("Cerrar").tip("Esc").show(ui).clicked();
    });
    close
}

/// The balance, Recargar with its line, and the three totals that add up.
fn head(app: &mut CapikomaApp, ui: &mut egui::Ui, b: &crate::api::Billing, scan: Option<&Scan>) {
    ui.horizontal(|ui| {
        let colour = if b.left < 0.0 { theme::err() } else { theme::text() };
        ui.label(RichText::new(balance(b.left)).font(theme::semi(theme::fs_2xl())).color(colour));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if let Some(s) = scan {
                recargar(&mut app.state, ui, s, Size::Md);
            }
        });
    });
    ui.label(RichText::new(billing::RECARGA_LINE).size(theme::fs_sm()).color(theme::muted()));
    ui.add_space(12.0);
    ui.columns(3, |c| {
        for (ui, (label, usd)) in c.iter_mut().zip([("Recargado", b.added), ("Gastado", b.charged), ("Saldo", b.left)]) {
            ui.label(RichText::new(label).size(theme::fs_sm()).color(theme::muted()));
            ui.label(RichText::new(if label == "Saldo" { balance(usd) } else { format!("US${usd:.2}") }).font(theme::semi(theme::fs_md())));
        }
    });
}

fn section(ui: &mut egui::Ui, title: &str) {
    ui.label(RichText::new(title).font(theme::semi(theme::fs_md())));
    ui.add_space(4.0);
    let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), egui::Sense::hover());
    ui.painter().rect_filled(r, 0.0, theme::line2());
    ui.add_space(4.0);
}

/// A row of text at the left and an amount at the right, `h` high.
fn row(ui: &mut egui::Ui, h: f32, left: impl FnOnce(&mut egui::Ui), usd: &str, colour: egui::Color32) -> egui::Response {
    let (rect, r) = ui.allocate_exact_size(Vec2::new(ui.available_width(), h), egui::Sense::hover());
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect.shrink2(Vec2::new(8.0, 0.0)).with_max_x(rect.right() - COL_USD - 8.0))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    left(&mut child);
    ui.painter().text(egui::pos2(rect.right() - 8.0, rect.center().y), egui::Align2::RIGHT_CENTER, usd, egui::FontId::proportional(theme::fs_md()), colour);
    r
}

fn topups(ui: &mut egui::Ui, b: &crate::api::Billing, grupo: bool) {
    section(ui, "Recargas");
    if b.topups.is_empty() {
        ui.label(
            RichText::new(if grupo {
                "Todavía no hay recargas. Las hacen a mano los operadores de Capikoma."
            } else {
                "Todavía no hay recargas. Se hacen desde las ganancias del scan en Capibara Traductor con Recargar."
            })
                .size(theme::fs_sm())
                .color(theme::muted()),
        );
        return;
    }
    for t in &b.topups {
        let colour = if t.usd < 0.0 { theme::err() } else { theme::text() };
        row(
            ui,
            30.0,
            |ui| {
                ui.allocate_ui_with_layout(Vec2::new(96.0, 20.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.set_min_width(96.0);
                    ui.label(RichText::new(billing::date_said(t.at)).size(theme::fs_md()).color(theme::muted()));
                });
                ui.add(egui::Label::new(RichText::new(billing::topup_said(t)).size(theme::fs_md())).truncate());
            },
            &billing::signed(t.usd),
            colour,
        );
    }
}

/// Each day: its total, by tool; the one open, its calls. -> the day clicked.
fn days(ui: &mut egui::Ui, b: &crate::api::Billing, open: Option<&str>) -> Option<String> {
    section(ui, "Gasto por día");
    if b.days.is_empty() {
        ui.label(RichText::new("Todavía no se gastó nada.").size(theme::fs_sm()).color(theme::muted()));
        return None;
    }
    let mut clicked = None;
    for d in &b.days {
        let on = open == Some(d.day.as_str());
        let (rect, r) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 32.0), egui::Sense::click());
        if r.hovered() || on {
            ui.painter().rect_filled(rect, egui::CornerRadius::same(theme::radius().saturating_sub(2)), if on { theme::raise2() } else { theme::raise() });
        }
        theme::ring(ui, &r);
        theme::icon(if on { "chevron-down" } else { "chevron-right" }, 14.0, theme::muted())
            .paint_at(ui, egui::Rect::from_center_size(egui::pos2(rect.left() + 14.0, rect.center().y), Vec2::splat(14.0)));
        ui.painter().text(
            egui::pos2(rect.left() + 28.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            capital(&billing::day_said(&d.day)),
            theme::semi(theme::fs_md()),
            theme::text(),
        );
        ui.painter().text(
            egui::pos2(rect.right() - 8.0, rect.center().y),
            egui::Align2::RIGHT_CENTER,
            format!("US${:.2}", d.total),
            theme::semi(theme::fs_md()),
            theme::text(),
        );
        let r = r
            .on_hover_text(if on { "Plegar las llamadas de este día" } else { "Ver las llamadas de este día" })
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, billing::day_said(&d.day)));
        if r.clicked() {
            clicked = Some(d.day.clone());
        }
        for t in &d.tools {
            row(
                ui,
                24.0,
                |ui| {
                    ui.add_space(20.0);
                    ui.label(RichText::new(&t.tool).size(theme::fs_sm()).color(theme::muted()));
                },
                &format!("US${:.2}", t.total),
                theme::muted(),
            );
        }
        if on {
            ui.add_space(4.0);
            calls(ui, d);
        }
        ui.add_space(6.0);
    }
    clicked
}

/// A day's calls, a table: time, who, work and page, model, amount.
fn calls(ui: &mut egui::Ui, d: &crate::api::BillDay) {
    let f = egui::FontId::proportional(theme::fs_sm());
    let head = ["Hora", "Quién", "Obra y página", "Modelo"];
    let w = ui.available_width();
    let cols = |x0: f32| [x0 + 28.0, x0 + 28.0 + COL_TIME, x0 + 28.0 + COL_TIME + COL_WHO, x0 + w - COL_USD - 8.0 - COL_MODEL];
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 22.0), egui::Sense::hover());
    let xs = cols(rect.left());
    for (x, h) in xs.iter().zip(head) {
        ui.painter().text(egui::pos2(*x, rect.center().y), egui::Align2::LEFT_CENTER, h, f.clone(), theme::muted());
    }
    ui.painter().text(egui::pos2(rect.right() - 8.0, rect.center().y), egui::Align2::RIGHT_CENTER, "Monto", f.clone(), theme::muted());
    for c in &d.calls {
        let (rect, r) = ui.allocate_exact_size(Vec2::new(w, 24.0), egui::Sense::hover());
        let xs = cols(rect.left());
        let y = rect.center().y;
        let p = ui.painter();
        let who = if c.who.is_empty() { "Capikoma".to_string() } else { c.who.clone() };
        let place = if c.page.is_empty() { c.work.clone() } else { format!("{}, {}", c.work, c.page) };
        theme::text_fit(p, egui::pos2(xs[0], y), egui::Align2::LEFT_CENTER, &billing::time_said(c.at), f.clone(), theme::text(), COL_TIME - 6.0);
        theme::text_fit(p, egui::pos2(xs[1], y), egui::Align2::LEFT_CENTER, &who, f.clone(), theme::text(), COL_WHO - 8.0);
        theme::text_fit(p, egui::pos2(xs[2], y), egui::Align2::LEFT_CENTER, &place, f.clone(), theme::text(), xs[3] - xs[2] - 10.0);
        theme::text_fit(p, egui::pos2(xs[3], y), egui::Align2::LEFT_CENTER, &crate::wording::model_es(&c.model), f.clone(), theme::muted(), COL_MODEL - 8.0);
        p.text(egui::pos2(rect.right() - 8.0, y), egui::Align2::RIGHT_CENTER, format!("US${:.3}", c.usd), f.clone(), theme::text());
        r.on_hover_text(if c.model.is_empty() { format!("{}: {place}", c.tool) } else { format!("{}: {place}. Modelo {}", c.tool, c.model) });
    }
}

/// `martes 10 de noviembre` as a row starts it.
fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}
