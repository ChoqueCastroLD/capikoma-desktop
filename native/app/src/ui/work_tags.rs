//! Configuración, Fuentes: the work's tags, each a row with its sample in its real look, one open at a time with the controls
//! of Textos (`type_panel`, on `Edits::Tag`). New, rename, delete, order; Exportar, Importar and Copiar de otra obra with the
//! sheet that says what each would do before it does (`fontpack`). The state is `worktags`.

use eframe::egui::{self, Color32, CornerRadius, RichText, Stroke, Vec2};

use super::config::{head, muted};
use super::type_panel::{self, Edits};
use crate::api::Tag;
use crate::app::CapikomaApp;
use crate::fontpack::{self, Choice};
use crate::fontpreview;
use crate::guion;
use crate::library::{bytes_es, plural};
use crate::state::{Cmd, Load};
use crate::textstyle::{self, ALIGNS, Look, Names};
use crate::theme::{self, Btn, Seg, Size};
use crate::ui::library::ellipsize;

/// The sample every tag is shown with.
const SAMPLE: &str = "¿Crees que es justo?";
const ROW_H: f32 = 54.0;
const PLATE_W: f32 = 300.0;
const PLATE_H: f32 = 44.0;
/// A tag's sizes and widths are the page's: the sample stands for letters this tall.
const SAMPLE_PT: f32 = 26.0;

fn role_words(role: &str) -> &'static str {
    crate::config::FONT_ROLES.iter().find(|(r, _)| *r == role).map_or("Diálogos", |(_, w)| w)
}

/// What a tag letters, in plain words.
fn letters(t: &Tag) -> String {
    t.usage.clone().filter(|u| !u.is_empty()).unwrap_or_else(|| role_words(&t.role).to_string())
}

/// The names the font files go by, as the panel has them.
fn names_now(app: &CapikomaApp) -> (std::collections::HashMap<String, String>, std::collections::HashMap<String, String>) {
    // (here no page may be open: the library's)
    app.editor.panel.lib.ready().map_or_else(|| type_panel::names_owned(app), |l| (l.families.clone(), l.faces.clone()))
}

/// The font a tag letters with here.
fn file_of(t: &Tag, tags: &[Tag]) -> Option<String> {
    let f = if t.font.is_empty() { tags.iter().find(|x| x.role == "dialogue" && !x.font.is_empty()).map_or("", |x| x.font.as_str()) } else { t.font.as_str() };
    (!f.is_empty()).then(|| f.trim_start_matches("fonts/").to_string())
}

/// The control of Textos changed `name`'s look: the tag takes it, and saves.
pub fn look_changed(app: &mut CapikomaApp, name: &str, tool: &'static str, f: impl FnOnce(&mut Look)) {
    let Some(t) = app.worktags.tag(name).cloned() else { return };
    let (families, faces) = names_now(app);
    let mut look = Look::of_tag(&t, &families, 0.0);
    f(&mut look);
    let new = textstyle::tag_with_look(&t, &look, Names { families: &families, faces: &faces });
    let what = format!("cambiar {name}");
    app.worktags.edit(name, tool, &what, |x| *x = new);
}

/// The sample painted in its real look, at any size: shadow under outline under the fill or gradient, as the page has them.
pub fn paint_sample(ui: &egui::Ui, rect: egui::Rect, tex: Option<&egui::TextureHandle>, t: &Tag) {
    let color = if t.color.is_empty() { "#000000" } else { t.color.as_str() };
    let solid = t.gradient.as_ref().and_then(|g| g.stops.first()).map_or(color, |(_, c)| c.as_str());
    // (the same plate as the chips': a tag's colour reads the same on any theme)
    let plate = if guion::lightness(solid) < 0.55 { Color32::from_rgb(0xf4, 0xf1, 0xe8) } else { Color32::from_rgb(0x22, 0x22, 0x26) };
    let p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    p.rect_filled(rect, CornerRadius::same(theme::radius().saturating_sub(2)), plate);
    let c32 = |h: &str, a: f32| {
        let [r, g, b] = guion::rgb(h).unwrap_or([0, 0, 0]);
        Color32::from_rgba_unmultiplied(r, g, b, (a.clamp(0.0, 1.0) * 255.0) as u8)
    };
    let Some(tx) = tex else {
        p.text(rect.center(), egui::Align2::CENTER_CENTER, SAMPLE, egui::FontId::proportional(theme::fs_md()), c32(solid, 1.0));
        return;
    };
    // (the whole sample, never cut: a wide font smaller)
    let [tw, th] = tx.size();
    let (tw, th) = (tw as f32, th.max(1) as f32);
    let h = (rect.height() - 14.0).min((rect.width() - 20.0) * th / tw.max(1.0));
    let size = Vec2::new(tw * h / th, h);
    let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
    let at = egui::Rect::from_center_size(rect.center(), size);
    let scale = h / SAMPLE_PT;
    let copy = |d: Vec2, c: Color32| {
        p.image(tx.id(), at.translate(d), uv, c);
    };
    if let Some(s) = &t.shadow {
        let rad = s.angle.to_radians();
        let off = Vec2::new(-rad.cos(), rad.sin()) * s.distance * scale;
        let a = s.opacity / 100.0;
        if s.blur > 0.0 {
            const N: usize = 12;
            let r = s.blur * scale;
            for i in 0..N {
                let th = i as f32 / N as f32 * std::f32::consts::TAU;
                copy(off + Vec2::new(th.cos(), th.sin()) * r * 0.7, c32(&s.color, a / 5.0));
            }
        } else {
            // (it's cast by the outline too)
            let w = t.stroke.width * scale;
            for i in 0..12 {
                let th = i as f32 / 12.0 * std::f32::consts::TAU;
                copy(off + Vec2::new(th.cos(), th.sin()) * w, c32(&s.color, a));
            }
            copy(off, c32(&s.color, a));
        }
    }
    if t.stroke.width > 0.0 {
        let w = (t.stroke.width * scale).max(0.6);
        let c = c32(if t.stroke.color.is_empty() { "#ffffff" } else { &t.stroke.color }, 1.0);
        for ring in [w, w * 0.5] {
            for i in 0..16 {
                let th = i as f32 / 16.0 * std::f32::consts::TAU;
                copy(Vec2::new(th.cos(), th.sin()) * ring, c);
            }
        }
    }
    match t.gradient.as_ref().filter(|g| g.stops.len() >= 2) {
        None => copy(Vec2::ZERO, c32(color, 1.0)),
        Some(g) => {
            // (the picture's letters through a mesh whose corners take the gradient's colours)
            const X: usize = 16;
            const Y: usize = 6;
            let rad = g.angle.to_radians();
            let dir = Vec2::new(rad.cos(), -rad.sin());
            let reach = dir.x.abs() * at.width() / 2.0 + dir.y.abs() * at.height() / 2.0;
            let mut m = egui::Mesh::with_texture(tx.id());
            for j in 0..=Y {
                for i in 0..=X {
                    let (u, v) = (i as f32 / X as f32, j as f32 / Y as f32);
                    let pos = egui::pos2(at.left() + at.width() * u, at.top() + at.height() * v);
                    let from_c = pos - at.center();
                    let k = if g.radial() {
                        (from_c.length() / (at.size() / 2.0).length().max(1.0)).min(1.0)
                    } else {
                        ((from_c.dot(dir) / reach.max(1.0)) + 1.0) / 2.0
                    };
                    let [r, gg, b] = super::color::stops_at(&g.stops, k);
                    m.vertices.push(egui::epaint::Vertex {
                        pos,
                        uv: egui::pos2(egui::lerp(uv.min.x..=uv.max.x, u), egui::lerp(uv.min.y..=uv.max.y, v)),
                        color: Color32::from_rgb(r, gg, b),
                    });
                }
            }
            let at_ = |i: usize, j: usize| (j * (X + 1) + i) as u32;
            for j in 0..Y {
                for i in 0..X {
                    m.add_triangle(at_(i, j), at_(i + 1, j), at_(i, j + 1));
                    m.add_triangle(at_(i + 1, j), at_(i + 1, j + 1), at_(i, j + 1));
                }
            }
            p.add(egui::Shape::mesh(m));
        }
    }
}

/// One tag's row. -> it was clicked.
fn tag_row(app: &mut CapikomaApp, ui: &mut egui::Ui, t: &Tag, tags: &[Tag], open: bool) -> bool {
    let w = ui.available_width();
    let (rect, r) = ui.allocate_exact_size(Vec2::new(w, ROW_H), egui::Sense::click());
    type_panel::in_sight(&r);
    if r.hovered() || open {
        ui.painter().rect_filled(rect, CornerRadius::same(theme::radius().saturating_sub(2)), theme::raise());
    }
    theme::ring(ui, &r);
    let sample = if t.case == textstyle::CAPS { SAMPLE.to_uppercase() } else { SAMPLE.to_string() };
    let file = file_of(t, tags);
    let tex = file.as_deref().and_then(|f| app.editor.panel.previews.get(f, &sample));
    let plate = egui::Rect::from_min_size(egui::pos2(rect.left() + 4.0, rect.center().y - PLATE_H / 2.0), Vec2::new(PLATE_W, PLATE_H));
    paint_sample(ui, plate, tex.as_ref(), t);
    let x = plate.right() + 12.0;
    let (count, pages) = app.worktags.uses.get(&t.name).copied().unwrap_or((0, 0));
    let count_said = if count == 0 { "Sin textos".to_string() } else { plural(count, "texto", "textos") };
    let right = rect.right() - 28.0;
    let g = ui.painter().layout_no_wrap(count_said.clone(), egui::FontId::proportional(theme::fs_sm()), theme::muted());
    ui.painter().galley(egui::pos2(right - g.size().x, rect.center().y - g.size().y / 2.0), g.clone(), theme::muted());
    let room = (right - g.size().x - 12.0 - x).max(40.0);
    let chars = (room / 7.0) as usize;
    // (cut with the whole of it on hover)
    let font_said = if t.font.is_empty() { "La de TEXTO".to_string() } else { crate::config::font_name(&t.font).to_string() };
    let top = rect.center().y - 24.0;
    let name_g = ui.painter().layout_no_wrap(ellipsize(&crate::guion::tag_shown(&t.name), chars.max(6)), theme::semi(theme::fs_md()), theme::text());
    ui.painter().galley(egui::pos2(x, top), name_g, theme::text());
    let line2 = ui.painter().layout_no_wrap(ellipsize(&letters(t), chars.max(6)), egui::FontId::proportional(theme::fs_sm()), theme::muted());
    ui.painter().galley(egui::pos2(x, top + 19.0), line2, theme::muted());
    let line3 = ui.painter().layout_no_wrap(ellipsize(&font_said, chars.max(6)), egui::FontId::proportional(theme::fs_xs()), theme::muted());
    ui.painter().galley(egui::pos2(x, top + 34.0), line3, theme::muted());
    let chev = egui::Rect::from_center_size(egui::pos2(rect.right() - 14.0, rect.center().y), Vec2::splat(14.0));
    theme::icon(if open { "chevron-up" } else { "chevron-down" }, 14.0, theme::muted()).paint_at(ui, chev);
    let label = format!("Etiqueta {}", crate::guion::tag_shown(&t.name));
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
    let tip = format!(
        "{}\n{}\nFuente: {font_said}\n{}\n\n{}",
        crate::guion::tag_shown(&t.name),
        letters(t),
        if count == 0 {
            "Ningún texto la sigue".to_string()
        } else {
            format!("{} en {}", plural(count, "texto", "textos"), plural(pages, "página", "páginas"))
        },
        if open { "Clic: cerrar" } else { "Clic: abrir y editar" }
    );
    r.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// The open tag: the controls of Textos in place, its name, what it letters as, its order, its delete.
fn editor(app: &mut CapikomaApp, ui: &mut egui::Ui, t: &Tag, tags: &[Tag], locked: bool, cmds: &mut Vec<Cmd>) {
    let _ = cmds;
    let ctx = ui.ctx().clone();
    let client = app.client.clone();
    let name = t.name.clone();
    let on = Edits::Tag(&name);
    let (count, pages) = app.worktags.uses.get(&name).copied().unwrap_or((0, 0));
    ui.add_space(4.0);
    let frame = egui::Frame::new().inner_margin(egui::Margin { left: 16, right: 8, top: 4, bottom: 8 });
    frame.show(ui, |ui| {
        ui.add_enabled_ui(!locked, |ui| {
            ui.spacing_mut().item_spacing.y = 3.0;
            let keep = std::mem::replace(&mut ui.spacing_mut().interact_size.y, 24.0);
            // ---- what changing it does, before it does
            let what = if count == 0 {
                "Todavía no la sigue ningún texto: un cambio vale para los textos nuevos.".to_string()
            } else {
                format!(
                    "Un cambio llega a {} en {} de la obra, también en páginas cerradas. Lo que alguien ajustó a mano en un texto se queda como está.",
                    plural(count, "texto", "textos"),
                    plural(pages, "página", "páginas")
                )
            };
            muted(ui, what);
            ui.add_space(4.0);
            // ---- its name
            type_panel::block_row(false, ui, 26.0, "Nombre", |ui| {
                let mut typed = app.worktags.renaming.as_ref().filter(|(o, _)| *o == name).map_or_else(|| name.clone(), |(_, x)| x.clone());
                let r = theme::edit(ui, egui::TextEdit::singleline(&mut typed).desired_width(220.0).id(egui::Id::unique(("tag-name", &name))));
                let problem = textstyle::tag_name_problem(&typed, tags, Some(&name));
                let r = r.on_hover_text(problem.unwrap_or("Enter o salir del campo la renombra. El guion de toda la obra dice el nombre nuevo"));
                if r.changed() {
                    app.worktags.renaming = Some((name.clone(), typed.clone()));
                }
                if r.lost_focus() {
                    let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
                    if !esc && problem.is_none() && typed.trim() != name {
                        app.worktags.rename(&name, &typed, &client, &ctx);
                    }
                    app.worktags.renaming = None;
                }
                if let Some(p) = problem.filter(|_| r.has_focus()) {
                    ui.label(RichText::new(p).size(theme::fs_xs()).color(theme::err()));
                }
            });
            // ---- the font: the picker of Textos, with En esta PC and its previews
            let (families, _) = names_now(app);
            let file = file_of(t, tags).unwrap_or_default();
            let family = families.get(&file).cloned().unwrap_or_else(|| crate::config::font_name(&file).to_string());
            let face = app.editor.panel.lib.ready().and_then(|l| l.faces.get(&file)).cloned().unwrap_or_default();
            type_panel::block_row(false, ui, 32.0, "Fuente", |ui| {
                let w = if name == textstyle::DEFAULT_TAG || t.font.is_empty() { 320.0 } else { 290.0 };
                if let Some(f) = type_panel::font_button(app, ui, &family, &face, w, "font-tag") {
                    type_panel::pick_font(app, &on, &f, &ctx);
                }
                if t.font.is_empty() {
                    ui.label(RichText::new("La de TEXTO").size(theme::fs_sm()).color(theme::muted()))
                        .on_hover_text("Sin fuente propia: sigue a TEXTO. Elige una para que tenga la suya");
                } else if name != textstyle::DEFAULT_TAG && Btn::icon_only("x", "Sin fuente propia: usar la de TEXTO").size(Size::Sm).show(ui).clicked() {
                    app.worktags.edit(&name, "font", &format!("cambiar la fuente de {name}"), |x| {
                        x.font.clear();
                        x.soft_font = None;
                    });
                }
            });
            type_panel::font_wheel_tick(app, &on, &ctx);
            // ---- size, automatic or fixed; what the letters are
            let look = Look::of_tag(t, &families, 0.0);
            type_panel::block_row(false, ui, 28.0, "Tamaño", |ui| {
                let mut size = look.size;
                let tip = "El de sus textos nuevos, en pt. Auto: como las letras de la raw. Un texto ya puesto conserva el suyo";
                if type_panel::number(ui, &mut size, 0.0..=1296.0, 0.25, 56.0, (tip, "Tamaño"), Some("Auto")).changed() {
                    type_panel::edit_look(app, &on, "size", |l| l.size = size);
                }
                match type_panel::icons_group(
                    ui,
                    &[("bold", "Negrita", look.bold), ("italic", "Cursiva", look.italic), ("case-upper", "Mayúsculas", look.caps)],
                ) {
                    Some(0) => type_panel::edit_look(app, &on, "bold", |l| l.bold = !l.bold),
                    Some(1) => type_panel::edit_look(app, &on, "italic", |l| l.italic = !l.italic),
                    Some(2) => type_panel::edit_look(app, &on, "caps", |l| l.caps = !l.caps),
                    _ => {}
                }
            });
            // ---- fill, outline, shadow: the same rows as Textos
            type_panel::colors_row(app, ui, &on, &look, false);
            type_panel::shadow_rows(app, ui, &on, &look, false);
            type_panel::block_row(false, ui, 28.0, "Alineación", |ui| {
                let aligns: Vec<(&str, &str, bool)> = ALIGNS.iter().map(|(a, icon, tip)| (*icon, *tip, look.align == *a)).collect();
                if let Some(i) = type_panel::icons_group(ui, &aligns) {
                    let a = ALIGNS[i].0.to_string();
                    type_panel::edit_look(app, &on, "align", |l| l.align = a);
                }
            });
            // ---- what kind of text it letters
            type_panel::block_row(false, ui, 28.0, "Letrea", |ui| {
                let mut role = t.role.clone();
                let r = theme::combo(ui, egui::ComboBox::from_id_salt(("tag-role", &name)).selected_text(role_words(&role)).width(180.0), |ui| {
                    for (k, w) in crate::config::FONT_ROLES {
                        ui.selectable_value(&mut role, k.to_string(), w);
                    }
                });
                let keys: Vec<String> = crate::config::FONT_ROLES.iter().map(|(k, _)| k.to_string()).collect();
                let r = r
                    .response
                    .on_hover_text("El tipo de texto que letrea: lo que la IA y el letrado de páginas nuevas buscan. El primero de cada tipo es el que usan");
                if let Some(x) = theme::wheel_pick(ui, &r, &keys, &role) {
                    role = x;
                }
                if role != t.role {
                    app.worktags.edit(&name, "role", &format!("cambiar lo que letrea {name}"), |x| x.role = role);
                }
            });
            // ---- order and delete
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.add_space(type_panel::LABEL_W);
                match type_panel::icons_group(ui, &[("chevron-up", "Subirla en la lista", false), ("chevron-down", "Bajarla en la lista", false)]) {
                    Some(0) => app.worktags.shift(&name, -1),
                    Some(1) => app.worktags.shift(&name, 1),
                    _ => {}
                }
                let d = Btn::danger("Eliminar")
                    .icon("trash-2")
                    .size(Size::Sm)
                    .disabled((name == textstyle::DEFAULT_TAG).then_some("TEXTO es de lo que no dice otra etiqueta: no se elimina"))
                    .show(ui);
                if d.clicked() {
                    app.worktags.asked_delete = Some(name.clone());
                    app.worktags.reveal = true;
                }
            });
            if app.worktags.asked_delete.as_deref() == Some(&name) {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.add_space(type_panel::LABEL_W);
                    ui.vertical(|ui| {
                        let words = if count == 0 {
                            format!("Ningún texto sigue a {name}.")
                        } else {
                            format!("{} siguen a {name}: conservan su aspecto y se quedan donde están.", plural(count, "texto", "textos"))
                        };
                        ui.label(RichText::new(words).size(theme::fs_sm()));
                        muted(ui, "Las entradas del guion que la nombran se letrean como TEXTO. Deshacer la trae de vuelta.");
                        ui.add_space(3.0);
                        ui.horizontal(|ui| {
                            if Btn::danger(&format!("Eliminar {name}")).size(Size::Sm).show(ui).clicked() {
                                app.worktags.asked_delete = None;
                                app.worktags.delete(&name);
                            }
                            if Btn::secondary("Cancelar").size(Size::Sm).show(ui).clicked() {
                                app.worktags.asked_delete = None;
                            }
                        });
                    });
                });
            }
            ui.spacing_mut().interact_size.y = keep;
        });
    });
}

/// New: its name in place, and a look to start from.
fn naming(app: &mut CapikomaApp, ui: &mut egui::Ui, tags: &[Tag]) {
    let Some((mut typed, mut like)) = app.worktags.naming.clone() else { return };
    let mut create = false;
    let mut leave = false;
    let problem = textstyle::tag_name_problem(&typed, tags, None);
    ui.horizontal(|ui| {
        let r = theme::edit(
            ui,
            egui::TextEdit::singleline(&mut typed).hint_text("Nombre de la etiqueta").desired_width(220.0).id(egui::Id::unique("new-tag-name")),
        );
        if !r.has_focus() && typed.is_empty() && !ui.ctx().memory(|m| m.focused().is_some()) {
            r.request_focus();
        }
        if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && problem.is_none() {
            create = true;
        }
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            leave = true;
        }
        let shown = like.as_deref().map_or_else(|| "Empezar con el aspecto de TEXTO".to_string(), |l| format!("Con el aspecto de {}", ellipsize(l, 22)));
        let keys: Vec<Option<String>> = std::iter::once(None).chain(tags.iter().map(|t| Some(t.name.clone()))).collect();
        let c = theme::combo(ui, egui::ComboBox::from_id_salt("new-tag-like").selected_text(shown).width(250.0), |ui| {
            ui.selectable_value(&mut like, None, "Empezar con el aspecto de TEXTO");
            for t in tags {
                ui.selectable_value(&mut like, Some(t.name.clone()), format!("Con el aspecto de {}", t.name));
            }
        });
        if let Some(x) = theme::wheel_pick(ui, &c.response, &keys, &like) {
            like = x;
        }
        if Btn::primary("Crear").size(Size::Sm).disabled(problem).show(ui).clicked() {
            create = true;
        }
        if Btn::icon_only("x", "Dejarlo").size(Size::Sm).show(ui).clicked() {
            leave = true;
        }
    });
    // (its error's place, kept)
    let err = if typed.is_empty() { "" } else { problem.unwrap_or("") };
    ui.label(RichText::new(if err.is_empty() { " " } else { err }).size(theme::fs_xs()).color(theme::err()));
    if create {
        let from = like.clone().or_else(|| tags.iter().find(|t| t.name == textstyle::DEFAULT_TAG).map(|t| t.name.clone()));
        app.worktags.add(&typed, from.as_deref());
        app.worktags.naming = None;
    } else if leave {
        app.worktags.naming = None;
    } else {
        app.worktags.naming = Some((typed, like));
    }
}

/// A font of a package in its own letters, before it's in the library.
fn sheet_texture(ui: &egui::Ui, sha: &str, bytes: &[u8], text: &str) -> Option<egui::TextureHandle> {
    let id = egui::Id::unique(("sheet-font", sha, text));
    if let Some(t) = ui.ctx().data(|d| d.get_temp::<Option<egui::TextureHandle>>(id)) {
        return t;
    }
    let tex =
        fontpreview::draw(bytes, text, fontpreview::PREVIEW_PX).map(|img| ui.ctx().load_texture(format!("sheet-{sha}"), img, egui::TextureOptions::LINEAR));
    ui.ctx().data_mut(|d| d.insert_temp(id, tex.clone()));
    tex
}

/// Nothing changes until the person agrees: each tag in its own font, what happens to each, what happens to the fonts.
fn sheet(app: &mut CapikomaApp, ui: &mut egui::Ui, tags: &[Tag], owner: bool) {
    let Some(mut s) = app.worktags.sheet.clone() else { return };
    let ctx = ui.ctx().clone();
    let client = app.client.clone();
    let (joins, here, out) = fontpack::counts(&s);
    ui.label(RichText::new(format!("Traer etiquetas de {}", s.source)).font(theme::semi(theme::fs_md())));
    let said = fonts_summary(joins, here, out);
    if !said.is_empty() {
        muted(ui, said);
    }
    if !owner && (joins > 0 || s.fonts.iter().any(|f| f.fate == fontpack::Fate::OwnersOnly)) {
        muted(
            ui,
            "Sumar fuentes a la biblioteca es de los operadores: las etiquetas entran, y las que pedían una fuente que no está quedan con la de TEXTO hasta que un operador la suba.",
        );
    }
    ui.add_space(6.0);
    for i in 0..s.rows.len() {
        let r = s.rows[i].clone();
        let problem = s.problem(tags, i);
        ui.horizontal(|ui| {
            let sample = if r.tag.case == textstyle::CAPS { SAMPLE.to_uppercase() } else { SAMPLE.to_string() };
            let in_pack = r.sha.as_ref().and_then(|x| s.fonts.iter().find(|f| f.sha == *x));
            let tex = match in_pack.and_then(|f| Some((f.sha.clone(), f.bytes.clone()?))) {
                Some((sha, b)) => sheet_texture(ui, &sha, &b, &sample),
                None => file_of(&r.tag, tags).and_then(|f| app.editor.panel.previews.get(&f, &sample)),
            };
            let (rect, _) = ui.allocate_exact_size(Vec2::new(PLATE_W - 110.0, 38.0), egui::Sense::hover());
            paint_sample(ui, rect, tex.as_ref(), &r.tag);
            ui.vertical(|ui| {
                ui.set_width(196.0);
                ui.set_max_width(196.0);
                let (font_said, bad) = s.font_said(&r);
                ui.add(egui::Label::new(RichText::new(&r.tag.name).font(theme::semi(theme::fs_sm()))).truncate()).on_hover_text(&r.tag.name);
                ui.add(egui::Label::new(RichText::new(&font_said).size(theme::fs_xs()).color(if bad { theme::stale() } else { theme::muted() })).truncate())
                    .on_hover_text(&font_said);
            });
            if r.choice == Choice::New {
                ui.label(RichText::new("Nueva").size(theme::fs_sm()).color(theme::muted()));
                return;
            }
            let on = |c: fn(&Choice) -> bool| c(&r.choice);
            let items = [
                (Seg::Text("Conservar"), "Se queda la de esta obra, tal como está", on(|c| *c == Choice::Keep)),
                (
                    Seg::Text("Reemplazar"),
                    "Toma el aspecto y la fuente del archivo. Sus textos lo siguen, salvo lo que tienen propio",
                    on(|c| *c == Choice::Replace),
                ),
                (Seg::Text("Otro nombre"), "Entra como una etiqueta aparte, con el nombre que le pongas", on(|c| matches!(c, Choice::Other(_)))),
            ];
            match theme::group_of(ui, &items, 24.0) {
                Some(0) => s.rows[i].choice = Choice::Keep,
                Some(1) => s.rows[i].choice = Choice::Replace,
                Some(2) if !matches!(r.choice, Choice::Other(_)) => s.rows[i].choice = Choice::Other(crate::worktags::free_name(&r.tag.name, tags)),
                _ => {}
            }
            if let Choice::Other(n) = &r.choice {
                let mut typed = n.clone();
                let f = theme::edit(ui, egui::TextEdit::singleline(&mut typed).desired_width(120.0).id(egui::Id::unique(("sheet-name", i))));
                let f = if let Some(p) = problem { f.on_hover_text(p) } else { f };
                if f.changed() {
                    s.rows[i].choice = Choice::Other(typed);
                }
            }
        });
        // (its error's place, kept)
        ui.label(RichText::new(problem.unwrap_or(" ")).size(theme::fs_xs()).color(theme::err()));
    }
    let bad: Vec<String> = s
        .fonts
        .iter()
        .filter_map(|f| if let fontpack::Fate::Refused(why) = &f.fate { Some(format!("{}: {why}", f.name)) } else { None })
        .chain(s.absent.iter().map(|a| format!("{a}: el archivo solo la nombra")))
        .collect();
    if !bad.is_empty() {
        ui.add_space(4.0);
        ui.label(RichText::new(format!("No pueden entrar: {}.", bad.join("; "))).size(theme::fs_sm()).color(theme::stale()));
    }
    ui.add_space(8.0);
    let mut apply = false;
    let mut leave = false;
    ui.horizontal(|ui| {
        let any = s.rows.iter().any(|r| r.choice != Choice::Keep);
        let why = if !s.ready(tags) {
            Some("Falta arreglar un nombre")
        } else if !any {
            Some("Todas se conservan: no cambiaría nada")
        } else {
            None
        };
        if Btn::primary("Traerlas")
            .icon("download")
            .tip("Lo hace y se puede deshacer de una vez")
            .disabled(why)
            .loading(app.worktags.applying)
            .show(ui)
            .clicked()
        {
            apply = true;
        }
        if Btn::secondary("Cancelar").tip("No cambia nada").show(ui).clicked() {
            leave = true;
        }
    });
    if leave {
        app.worktags.sheet = None;
        return;
    }
    app.worktags.sheet = Some(s);
    if apply {
        app.worktags.apply_sheet(&client, &ctx);
    }
}

fn fonts_summary(joins: usize, here: usize, out: usize) -> String {
    let mut parts = vec![];
    if joins > 0 {
        parts.push(format!("{} se suman a la biblioteca", plural(joins, "fuente", "fuentes")));
    }
    if here > 0 {
        parts.push(format!("{} ya {}", plural(here, "fuente", "fuentes"), if here == 1 { "está, no se copia" } else { "están, no se copian" }));
    }
    if out > 0 {
        parts.push(format!("{} no {}", plural(out, "fuente", "fuentes"), if out == 1 { "puede entrar" } else { "pueden entrar" }));
    }
    if parts.is_empty() { String::new() } else { format!("{}.", parts.join(", ")) }
}

/// Exportar: which tags, their fonts with their sizes, what's left out.
fn export_sheet(app: &mut CapikomaApp, ui: &mut egui::Ui, work_title: &str) {
    let ctx = ui.ctx().clone();
    let (families, _) = names_now(app);
    let Some(x) = &app.worktags.exporting else { return };
    let mut ticks = x.ticks.clone();
    let busy = x.busy;
    let waiting = {
        let wanted: Vec<String> = app
            .worktags
            .tags()
            .iter()
            .filter(|t| ticks.iter().any(|(n, on)| *on && *n == t.name))
            .flat_map(|t| [t.font.clone(), t.fallback.clone().unwrap_or_default()])
            .filter(|f| !f.is_empty())
            .collect();
        wanted.iter().any(|f| {
            let k = f.trim_start_matches("fonts/");
            !x.fonts.contains_key(k) && !x.failed.iter().any(|y| y == k)
        })
    };
    let failed = x.failed.clone();
    ui.label(RichText::new(format!("Exportar {}", fontpack::file_of(work_title))).font(theme::semi(theme::fs_md())));
    muted(ui, "El archivo se arma en esta PC con las fuentes de la biblioteca. Capishot también lo abre, como un proyecto de fuentes.");
    ui.add_space(4.0);
    let mut leave = false;
    ui.horizontal(|ui| {
        if Btn::secondary("Todas").size(Size::Sm).show(ui).clicked() {
            ticks.iter_mut().for_each(|(_, on)| *on = true);
        }
        if Btn::secondary("Ninguna").size(Size::Sm).show(ui).clicked() {
            ticks.iter_mut().for_each(|(_, on)| *on = false);
        }
    });
    let tags = app.worktags.tags().to_vec();
    for (n, on) in &mut ticks {
        let Some(t) = tags.iter().find(|t| t.name == *n) else { continue };
        let size = app.worktags.exporting.as_ref().and_then(|x| x.fonts.get(t.font.trim_start_matches("fonts/"))).map(|b| b.len() as u64);
        ui.horizontal(|ui| {
            let words = format!("{}: {}", n, if t.font.is_empty() { "la de TEXTO".to_string() } else { crate::config::font_name(&t.font).to_string() });
            theme::check(ui, on, &ellipsize(&words, 56), true).on_hover_text(words);
            if let Some(b) = size {
                muted(ui, bytes_es(b));
            }
        });
    }
    if let Some(x) = app.worktags.exporting.as_mut() {
        x.ticks = ticks;
    }
    let (chosen, fonts, total) = app.worktags.export_set(&families);
    let restricted: Vec<String> = fonts.iter().filter(|f| photocraft_engine::font_projects::restricted(&f.bytes)).map(|f| f.family.clone()).collect();
    ui.add_space(4.0);
    let total_said = format!("{}, {}", plural(fonts.len(), "fuente", "fuentes"), bytes_es(total));
    muted(ui, total_said);
    // (their place kept, under what they're about)
    let warn = if total > fontpack::LARGE { "Pesa más de 50 MB: tardará en compartirse." } else { " " };
    ui.label(RichText::new(warn).size(theme::fs_sm()).color(theme::stale()));
    let left = if restricted.is_empty() {
        " ".to_string()
    } else {
        format!("Quedan fuera, su licencia no deja compartirlas: {}. La etiqueta las nombra y quien importe usa la suya.", restricted.join(", "))
    };
    ui.label(RichText::new(left).size(theme::fs_sm()).color(theme::stale()));
    if !failed.is_empty() {
        ui.label(RichText::new(format!("No se pudieron leer de la biblioteca: {}.", failed.join(", "))).size(theme::fs_sm()).color(theme::err()));
    }
    ui.add_space(4.0);
    let mut go = false;
    ui.horizontal(|ui| {
        let why = if chosen.is_empty() {
            Some("Marca al menos una etiqueta")
        } else if waiting {
            Some("Bajando las fuentes de la biblioteca")
        } else {
            None
        };
        if Btn::primary("Exportar").icon("upload").disabled(why).loading(busy || waiting).show(ui).clicked() {
            go = true;
        }
        if Btn::secondary("Cancelar").show(ui).clicked() {
            leave = true;
        }
    });
    if leave {
        app.worktags.exporting = None;
    } else if go {
        app.worktags.export_now(&ctx, work_title, &families);
    }
}

/// A file dropped on Fuentes: read off the frame into the sheet.
pub fn dropped(app: &mut CapikomaApp, ctx: &egui::Context, d: &crate::platform::Dropped) {
    let (families, _) = names_now(app);
    let owner = app.state.operator();
    let client = app.client.clone();
    app.worktags.take_dropped(&client, ctx, d.clone(), owner, families);
}

/// The block.
pub fn block(app: &mut CapikomaApp, ui: &mut egui::Ui, work: &str, owner: bool) -> Vec<Cmd> {
    let mut cmds = vec![];
    let ctx = ui.ctx().clone();
    let client = app.client.clone();
    app.worktags.show(&client, &ctx, work);
    // (the fonts' lists and the panel's mail, on this screen too)
    app.editor.panel.compact = false;
    type_panel::take_in(app, ui, work);
    for p in std::mem::take(&mut app.state.tags_told) {
        app.worktags.told(&p, &client, &ctx);
    }
    {
        let (families, faces) = names_now(app);
        app.worktags.tick(&client, &ctx, Names { families: &families, faces: &faces });
    }
    // (a font uploaded from the picker goes to the open tag)
    if let Some(file) = app.editor.panel.uploaded.take() {
        app.editor.panel.up_for = None;
        if let Some(name) = app.worktags.open.clone() {
            type_panel::pick_font(app, &Edits::Tag(&name), &file, &ctx);
        }
    }
    let tags: Vec<Tag> = app.worktags.tags().to_vec();
    let locked = app.state.offline.is_some();
    head(ui, "type", "Etiquetas de la obra", Some(tags.len()));
    muted(ui, "Cómo se ve cada tipo de texto en esta obra. Son las mismas etiquetas de Textos: lo que cambies aquí se guarda solo y todos lo ven al momento.");
    ui.add_space(4.0);
    let (families, _) = names_now(app);
    // ---- what can be done
    let undo_tip = app.worktags.undo_said().map_or_else(|| "Nada que deshacer".to_string(), |w| format!("Deshacer: {w} (Ctrl+Z)"));
    let can_undo = app.worktags.undo_said().is_some();
    ui.add_enabled_ui(!locked, |ui| {
        ui.horizontal(|ui| {
            let items = [
                (Seg::IconText("plus", theme::muted(), "Nueva"), "Una etiqueta nueva: escribe su nombre aquí mismo", false),
                (if can_undo { Seg::IconText("undo-2", theme::muted(), "Deshacer") } else { Seg::Faint("Deshacer") }, undo_tip.as_str(), false),
            ];
            match theme::group(ui, &items) {
                Some(0) => app.worktags.naming = Some((String::new(), None)),
                Some(1) => {
                    if let Some(w) = app.worktags.undo(&client, &ctx) {
                        app.state.toast(format!("Deshecho: {w}"), false);
                    }
                }
                _ => {}
            }
            let items = [
                (Seg::IconText("copy", theme::muted(), "Copiar de otra obra"), "Traer etiquetas de otra obra de este servidor: antes ves qué haría", false),
                (
                    Seg::IconText("download", theme::muted(), "Importar"),
                    "Traer un .fontpack.capishot o .proj.capishot. También puedes soltarlo aquí: antes ves qué haría",
                    false,
                ),
                (
                    Seg::IconText("upload", theme::muted(), "Exportar"),
                    "Guardar etiquetas y fuentes en un .fontpack.capishot para otra obra, o para Capishot",
                    false,
                ),
            ];
            match theme::group(ui, &items) {
                Some(0) => app.worktags.picking = !app.worktags.picking,
                Some(1) => {
                    app.worktags.said = None;
                    app.worktags.pick_file(&client, &ctx, owner, families.clone());
                }
                Some(2) => {
                    app.worktags.said = None;
                    app.worktags.open_export(&client, &ctx);
                }
                _ => {}
            }
        });
    });
    // (the line that says what can't be, or what went wrong: always its place)
    let said = if locked {
        "Sin conexión: se pueden mirar, no cambiar. Vuelve solo al reconectar.".to_string()
    } else {
        app.worktags.said.clone().unwrap_or_default()
    };
    let bad = locked || app.worktags.said.as_deref().is_some_and(|s| s.starts_with("No "));
    ui.label(RichText::new(if said.is_empty() { " ".to_string() } else { said }).size(theme::fs_sm()).color(if bad { theme::stale() } else { theme::muted() }));
    if app.worktags.picking {
        let works: Vec<(String, String)> = app
            .state
            .home_works()
            .iter()
            .filter(|w| w.id != work)
            .map(|w| (w.id.clone(), w.title.clone().filter(|t| !t.is_empty()).unwrap_or_else(|| w.id.clone())))
            .collect();
        ui.horizontal(|ui| {
            muted(ui, "Copiar de");
            let mut to = None;
            theme::combo(ui, egui::ComboBox::from_id_salt("tags-from-work").selected_text("Elige la obra").width(260.0), |ui| {
                for (id, title) in &works {
                    if ui.selectable_label(false, title).clicked() {
                        to = Some((id.clone(), title.clone()));
                    }
                }
            });
            if let Some((id, title)) = to {
                app.worktags.picking = false;
                app.worktags.copy_from(&client, &ctx, &id, &title);
            }
            if Btn::icon_only("x", "Dejarlo").size(Size::Sm).show(ui).clicked() {
                app.worktags.picking = false;
            }
        });
    }
    if matches!(app.worktags.list, Load::Loading | Load::Idle) {
        ui.add(egui::Spinner::new().size(18.0).color(theme::muted()));
        return cmds;
    }
    if let Load::Failed(e) = &app.worktags.list {
        ui.label(RichText::new(e).size(theme::fs_md()).color(theme::err()));
        return cmds;
    }
    if app.worktags.naming.is_some() {
        naming(app, ui, &tags);
    }
    if app.worktags.sheet.is_some() {
        ui.add_space(4.0);
        sheet(app, ui, &tags, owner);
    } else if app.worktags.exporting.is_some() {
        ui.add_space(4.0);
        let title =
            app.state.home_works().iter().find(|w| w.id == work).and_then(|w| w.title.clone()).filter(|t| !t.is_empty()).unwrap_or_else(|| work.to_string());
        export_sheet(app, ui, &title);
    } else {
        for t in &tags {
            let open = app.worktags.open.as_deref() == Some(t.name.as_str());
            if tag_row(app, ui, t, &tags, open) {
                app.worktags.open = if open { None } else { Some(t.name.clone()) };
                app.worktags.asked_delete = None;
                app.worktags.renaming = None;
                app.worktags.reveal = true;
            }
            if open {
                let top = ui.cursor().top();
                editor(app, ui, t, &tags, locked, &mut cmds);
                // (opened, or asked about: all of it in sight, with what's above it kept when it fits)
                if std::mem::take(&mut app.worktags.reveal) {
                    let r = egui::Rect::from_min_max(egui::pos2(ui.max_rect().left(), top - ROW_H), egui::pos2(ui.max_rect().right(), ui.cursor().top()));
                    ui.scroll_to_rect(r, None);
                }
            }
            let y = ui.cursor().top();
            ui.painter().hline(ui.max_rect().x_range(), y, Stroke::new(1.0, theme::line()));
        }
    }
    // ---- Ctrl+Z, when it isn't a field's
    if !locked
        && !ui.ctx().memory(|m| m.focused().is_some())
        && !super::color::picker_is_open(ui.ctx())
        && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Z))
        && let Some(w) = app.worktags.undo(&client, &ctx)
    {
        app.state.toast(format!("Deshecho: {w}"), false);
    }
    cmds
}
