//! En línea: who is working now, anywhere this person may see (the server filters by their works): the agents, the people,
//! the PCs, and one click to go where they are. Its row is in the sidebar's foot; the bar's line opens it too, for a sidebar
//! closed or a page open.

use crate::CapikomaApp;
use crate::api::{Activity, AgentAt};
use crate::state::Cmd;
use crate::theme::{self, Btn, Size};
use eframe::egui::{self, RichText, Vec2};

/// An agent with no call for this long may have stopped: it says so, so it doesn't look like it works.
const QUIET_MS: u64 = 3 * 60_000;
/// Past this it isn't listed any more (its token still shows it in the work's Agente tab).
const GONE_MS: u64 = 60 * 60_000;
const WIDTH: f32 = 380.0;

fn open_id() -> egui::Id {
    egui::Id::unique("online-list")
}

/// Open or close the list, its corner at `at` (`right`: the list goes to its left).
pub fn toggle(ctx: &egui::Context, at: egui::Pos2, right: bool) {
    let was = ctx.data(|d| d.get_temp::<(egui::Pos2, bool)>(open_id()));
    ctx.data_mut(|d| {
        if was.is_some() {
            d.remove::<(egui::Pos2, bool)>(open_id());
        } else {
            d.insert_temp(open_id(), (at, right));
        }
    });
}

/// The agents listed: at work, or gone quiet not long ago, the latest first.
pub fn agents_listed(a: &Activity, now: u64) -> Vec<&AgentAt> {
    let mut l: Vec<&AgentAt> = a.agents.iter().filter(|x| !x.stopped && now.saturating_sub(x.last) < GONE_MS).collect();
    l.sort_by_key(|x| std::cmp::Reverse(x.last));
    l
}

/// The row's words: how many work; an agent gone quiet isn't one of them.
pub fn line(a: &Activity, now: u64) -> String {
    match agents_listed(a, now).iter().filter(|x| !x.paused && now.saturating_sub(x.last) < QUIET_MS).count() {
        0 => "Ningún agente trabajando".to_string(),
        1 => "1 agente trabajando".to_string(),
        n => format!("{n} agentes trabajando"),
    }
}

/// What an agent is at, in a line.
pub fn state_es(x: &AgentAt, now: u64) -> String {
    if x.paused {
        return "En pausa".to_string();
    }
    if now.saturating_sub(x.last) >= QUIET_MS {
        return format!("Sin actividad {}", crate::library::ago_es(x.last, now));
    }
    if x.what.is_empty() { "Trabajando".to_string() } else { x.what.clone() }
}

/// Where someone is, in words: its chapter and page first, a long title is what gets cut.
pub fn place_es(title: &str, chapter: &str, page: &str) -> String {
    match (chapter.is_empty(), page.is_empty()) {
        (false, false) => format!("{chapter}, {page}, {title}"),
        (false, true) => format!("{chapter}, {title}"),
        _ => title.to_string(),
    }
}

/// The sidebar's row.
pub fn row(app: &mut CapikomaApp, ui: &mut egui::Ui, height: f32) {
    let now = crate::library::now_ms();
    let Some(a) = app.state.online.clone() else { return };
    let (rect, r) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), egui::Sense::click());
    theme::ring(ui, &r);
    if r.hovered() {
        ui.painter().rect_filled(rect, egui::CornerRadius::same(theme::radius().saturating_sub(2)), theme::raise());
    }
    let words = line(&a, now);
    let working = !words.starts_with("Ningún");
    theme::icon("bot", 15.0, if working { theme::accent() } else { theme::muted() })
        .paint_at(ui, egui::Rect::from_center_size(egui::pos2(rect.left() + 16.0, rect.center().y), Vec2::splat(15.0)));
    theme::text_fit(
        ui.painter(),
        egui::pos2(rect.left() + 32.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        &words,
        egui::FontId::proportional(theme::fs_sm()),
        if working { theme::text() } else { theme::muted() },
        rect.width() - 40.0,
    );
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Quién está en línea"));
    let r = r.on_hover_text("Quién trabaja ahora, en las obras que puedes ver").on_hover_cursor(egui::CursorIcon::PointingHand);
    if r.clicked() {
        toggle(ui.ctx(), egui::pos2(rect.left(), rect.top() - 6.0), false);
    }
}

/// The list, when it's open. -> the calls it asks for.
pub fn list(app: &mut CapikomaApp, ctx: &egui::Context) -> Vec<Cmd> {
    let Some((at, right)) = ctx.data(|d| d.get_temp::<(egui::Pos2, bool)>(open_id())) else { return vec![] };
    let now = crate::library::now_ms();
    let a = app.state.online.clone().unwrap_or_default();
    let mut cmds = vec![];
    let mut go: Option<String> = None;
    let mut follow: Option<String> = None;
    let mut to_pcs = false;
    let mut to_agents = false;
    let frame = egui::Frame::new()
        .fill(theme::raise())
        .stroke(egui::Stroke::new(1.0, theme::line2()))
        .corner_radius(egui::CornerRadius::same(theme::radius()))
        .inner_margin(egui::Margin::same(12));
    let pivot = if right { egui::Align2::RIGHT_BOTTOM } else { egui::Align2::LEFT_BOTTOM };
    let shown = egui::Area::new(egui::Id::unique("online-area")).order(egui::Order::Foreground).pivot(pivot).fixed_pos(at).show(ctx, |ui| {
        frame.show(ui, |ui| {
            ui.set_width(WIDTH);
            // (a pivot at its bottom: what's above the row is its room, not what's left under that point)
            let room = (at.y - 110.0).clamp(160.0, 520.0);
            ui.set_max_height(room + 44.0);
            ui.label(RichText::new("En línea").font(theme::semi(theme::fs_lg())));
            ui.add_space(6.0);
            egui::ScrollArea::vertical().id_salt("online-scroll").max_height(room).auto_shrink([false, true]).show(ui, |ui| {
                let agents = agents_listed(&a, now);
                head(ui, "Agentes");
                if agents.is_empty() {
                    let last = app.state.watch.agents.iter().filter(|w| w.ended || w.stopped).map(|w| w.last).max();
                    let said = last.map_or("Ningún agente trabajando.".to_string(), |t| {
                        format!("Ningún agente trabajando. El último terminó {}.", crate::library::ago_es(t, now))
                    });
                    quiet(ui, &said);
                    ui.add_space(4.0);
                    if Btn::secondary("Conectar un agente").size(Size::Sm).icon("bot").tip("Configuración, API para agentes").show(ui).clicked() {
                        to_agents = true;
                    }
                }
                for x in agents {
                    let title = app.state.title(&x.project);
                    let place = place_es(&title, &x.chapter, &x.page);
                    person_row(
                        ui,
                        |ui| {
                            crate::ui::follow::face(ui, &x.id, 26.0);
                        },
                        &x.name,
                        &place,
                        &state_es(x, now),
                        |ui| {
                            if Btn::secondary("Seguir").size(Size::Sm).tip("La vista va a donde trabaja y se queda con él").show(ui).clicked() {
                                follow = Some(x.id.clone());
                            }
                            if Btn::secondary("Ir").size(Size::Sm).tip(&format!("Abrir {place}")).show(ui).clicked() {
                                go = Some(format!("{}/{}/{}", x.project, x.chapter, x.page));
                            }
                        },
                    );
                }
                let people: Vec<_> = a.people.iter().filter(|p| !p.me).collect();
                if !people.is_empty() {
                    ui.add_space(8.0);
                    head(ui, "Personas");
                }
                for p in people {
                    let title = if p.project.is_empty() { "Obras".to_string() } else { app.state.title(&p.project) };
                    let place = place_es(&title, &p.chapter, &p.page);
                    let pic = p.image_url.as_deref().and_then(|u| crate::ui::faces::pic(&mut app.images, &app.client, ctx, u));
                    person_row(
                        ui,
                        |ui| crate::ui::faces::listed(ui, &p.name, pic.as_ref(), 26.0),
                        &p.name,
                        &place,
                        "",
                        |ui| {
                            if !p.page.is_empty() && Btn::secondary("Ir").size(Size::Sm).tip(&format!("Abrir {place}")).show(ui).clicked() {
                                go = Some(format!("{}/{}/{}", p.project, p.chapter, p.page));
                            }
                        },
                    );
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    head(ui, "PCs con GPU");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if Btn::quiet("Ver todas").size(Size::Sm).tip("Configuración, PCs con GPU").show(ui).clicked() {
                            to_pcs = true;
                        }
                    });
                });
                if a.workers.is_empty() {
                    quiet(ui, "Ninguna conectada.");
                }
                for w in &a.workers {
                    let name = if w.label.is_empty() { w.person.clone() } else { w.label.clone() };
                    let what =
                        if w.free() { "Libre".to_string() } else { w.page.as_deref().map_or("Trabajando".to_string(), |k| format!("Trabajando en {k}")) };
                    ui.horizontal(|ui| {
                        let (spot, _) = ui.allocate_exact_size(Vec2::splat(15.0), egui::Sense::hover());
                        theme::icon("cpu", 15.0, if w.free() { theme::ok() } else { theme::muted() }).paint_at(ui, spot);
                        ui.add(egui::Label::new(RichText::new(name).size(theme::fs_sm())).truncate());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.add(egui::Label::new(RichText::new(what).size(theme::fs_sm()).color(theme::muted())).truncate());
                        });
                    });
                }
            });
        });
    });
    // (Esc, or a press outside it, closes it; the row's own press does through its toggle)
    let outside = ctx.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !shown.response.rect.contains(p)));
    let on_opener = at.y.is_finite()
        && ctx.input(|i| {
            i.pointer
                .interact_pos()
                .is_some_and(|p| (p.y - at.y).abs() < 40.0 && (if right { p.x < at.x && p.x > at.x - 300.0 } else { p.x >= at.x && p.x < at.x + 240.0 }))
        });
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) || (outside && !on_opener) {
        ctx.data_mut(|d| d.remove::<(egui::Pos2, bool)>(open_id()));
    }
    let leave = go.is_some() || follow.is_some() || to_pcs || to_agents;
    if let Some(key) = go {
        app.state.config = None;
        cmds.extend(app.state.follow_to(&key));
    }
    if let Some(id) = follow {
        cmds.extend(app.state.follow(&id));
    }
    if to_pcs {
        cmds.extend(app.state.open_config_at_pcs(app.client.base()));
    }
    if to_agents {
        cmds.extend(app.state.open_config(app.client.base(), Some(crate::config::Section::Agents)));
    }
    if leave {
        ctx.data_mut(|d| d.remove::<(egui::Pos2, bool)>(open_id()));
    }
    cmds
}

fn head(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).size(theme::fs_sm()).color(theme::muted()));
}

fn quiet(ui: &mut egui::Ui, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).size(theme::fs_sm()).color(theme::muted())).wrap());
}

/// A row: its face, name, where and how, its buttons at the right. A long name is cut, with the whole on hover.
fn person_row(ui: &mut egui::Ui, face: impl FnOnce(&mut egui::Ui), name: &str, place: &str, how: &str, end: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal_top(|ui| {
        face(ui);
        // (the buttons first, from the right: the words take what's left)
        ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
            end(ui);
            ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.add(egui::Label::new(RichText::new(name).font(theme::semi(theme::fs_md()))).truncate()).on_hover_text(name);
                ui.add(egui::Label::new(RichText::new(place).size(theme::fs_sm()).color(theme::muted())).truncate()).on_hover_text(place);
                if !how.is_empty() {
                    ui.add(egui::Label::new(RichText::new(how).size(theme::fs_sm()).color(theme::muted())).truncate()).on_hover_text(how);
                }
            });
        });
    });
    ui.add_space(6.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn agent(last: u64) -> AgentAt {
        AgentAt { name: "A".into(), id: "a".into(), project: "w".into(), chapter: "c".into(), page: "p".into(), last, ..Default::default() }
    }

    #[test]
    fn who_works_and_who_went_quiet() {
        let now = 1000 * 60_000;
        let a = Activity {
            agents: vec![agent(now - 1000), agent(now - 12 * 60_000), AgentAt { stopped: true, ..agent(now) }, agent(now - 2 * GONE_MS)],
            ..Default::default()
        };
        assert_eq!(line(&a, now), "1 agente trabajando", "the quiet one isn't working, the stopped and the long gone aren't either");
        assert_eq!(agents_listed(&a, now).len(), 2);
        assert_eq!(state_es(&a.agents[1], now), "Sin actividad hace 12 min");
        assert_eq!(state_es(&AgentAt { what: "Tipeando".into(), ..agent(now) }, now), "Tipeando");
        assert_eq!(state_es(&AgentAt { paused: true, ..agent(now) }, now), "En pausa");
        assert_eq!(line(&Activity::default(), now), "Ningún agente trabajando");
    }

    #[test]
    fn a_place_in_words() {
        assert_eq!(place_es("Obra", "t01", "p001"), "t01, p001, Obra");
        assert_eq!(place_es("Obra", "t01", ""), "t01, Obra");
        assert_eq!(place_es("Obras", "", ""), "Obras");
    }
}
