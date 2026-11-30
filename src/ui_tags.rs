//! The Edit Tags dialog (right-click a song, or several selected ones →
//! Edit Tags…), and the small
//! tag chips drawn on track rows.

use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Id, Rect, Sense, Stroke, StrokeKind, pos2, vec2};

use crate::app::DiscApp;
use crate::model::TrackRef;
use crate::theme;
use crate::widgets::{self, ButtonKind};

/// The dialog's state: which songs it edits (one or many) and what's typed.
pub struct TagEditor {
    pub tracks: Vec<TrackRef>,
    pub input: String,
    pub focus_requested: bool,
}

impl TagEditor {
    pub fn new(tracks: Vec<TrackRef>) -> Self {
        Self { tracks, input: String::new(), focus_requested: false }
    }
}

fn draw_x(p: &egui::Painter, c: egui::Pos2, col: Color32) {
    let st = Stroke::new(1.3, col);
    p.line_segment([c + vec2(-3.0, -3.0), c + vec2(3.0, 3.0)], st);
    p.line_segment([c + vec2(-3.0, 3.0), c + vec2(3.0, -3.0)], st);
}

const CHIP_H: f32 = 22.0;

/// A rounded tag chip. Returns the rect it took.
fn chip_rect(ui: &egui::Ui, text: &str, font: &FontId, extra_w: f32) -> egui::Vec2 {
    let w = ui.painter().layout_no_wrap(text.to_string(), font.clone(), Color32::WHITE).size().x;
    vec2(w + 18.0 + extra_w, CHIP_H)
}

/// Shows the dialog while `app.tag_editor` is set.
pub fn show(app: &mut DiscApp, ctx: &egui::Context) {
    let Some(ed) = &app.tag_editor else { return };
    let tracks = ed.tracks.clone();
    let ids: Vec<String> = tracks.iter().map(|t| t.id.clone()).collect();
    let total = ids.len();
    // Tags on any of the songs, and on how many of them.
    let current = crate::tags::summary(&app.settings.tags, &ids);
    let typed = ed.input.trim().trim_start_matches('#').to_lowercase();
    // Tags used elsewhere in the library, filtered by what's being typed.
    let suggestions: Vec<String> = crate::tags::all(&app.settings.tags)
        .into_iter()
        .map(|(t, _)| t)
        .filter(|t| !current.iter().any(|(c, _)| c.to_lowercase() == t.to_lowercase()))
        .filter(|t| typed.is_empty() || t.to_lowercase().contains(&typed))
        .take(16)
        .collect();
    let subtitle = if total == 1 { tracks[0].stem.clone() } else { format!("{total} songs") };

    let mut remove: Option<String> = None;
    let mut add: Option<String> = None;
    let mut close = false;
    let mut picked: Option<TagPick> = None;

    let frame = egui::Frame::new()
        .fill(theme::BG_PANEL_ALT())
        .stroke(Stroke::new(1.0, theme::BORDER()))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(egui::Margin::same(20));
    let resp = egui::Modal::new(Id::new("tag-editor"))
        .frame(frame)
        .backdrop_color(Color32::from_black_alpha(150))
        .show(ctx, |ui| {
            ui.set_width(400.0);
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            ui.label(egui::RichText::new("Tags").font(theme::font_semibold(16.0)).color(theme::TEXT()));
            ui.add(egui::Label::new(egui::RichText::new(&subtitle).font(theme::font(12.5)).color(theme::TEXT3())).truncate());
            ui.add_space(8.0);

            // The tags these songs have. On all of them: a filled chip, click
            // to remove from all. On only some: an outlined chip with a count;
            // click it to add to the rest, × to remove from all.
            let font = theme::font(12.5);
            if current.is_empty() {
                let none = if total == 1 { "No tags yet." } else { "None of these songs have tags yet." };
                ui.label(egui::RichText::new(none).font(theme::font(12.5)).color(theme::TEXT3()));
            } else {
                ui.horizontal_wrapped(|ui| {
                    for (i, (t, n)) in current.iter().enumerate() {
                        let on_all = *n == total;
                        let count = if on_all { String::new() } else { format!("  {n}/{total}") };
                        let label = format!("{t}{count}");
                        let size = chip_rect(ui, &label, &font, 16.0);
                        let (r, body) = ui.allocate_exact_size(size, Sense::click());
                        let xc = pos2(r.right() - 12.0, r.center().y);
                        let xr = Rect::from_center_size(xc, vec2(18.0, CHIP_H));
                        let xresp = if on_all { None } else { Some(ui.interact(xr, Id::new(("tag-x", i)), Sense::click())) };
                        let x_hovered = xresp.as_ref().is_some_and(|x| x.hovered());
                        let body_hovered = body.hovered() && !x_hovered;
                        widgets::hand(&body, true);
                        if let Some(x) = &xresp {
                            widgets::hand(x, true);
                        }
                        let p = ui.painter();
                        if on_all {
                            p.rect_filled(r, CHIP_H / 2.0, if body_hovered { theme::BG_ACTIVE() } else { theme::BG_HOVER() });
                        } else {
                            if body_hovered {
                                p.rect_filled(r, CHIP_H / 2.0, theme::BG_HOVER());
                            }
                            p.rect_stroke(r, CHIP_H / 2.0, Stroke::new(1.0, theme::BORDER()), StrokeKind::Inside);
                        }
                        let g = p.text(pos2(r.left() + 9.0, r.center().y), Align2::LEFT_CENTER, t, font.clone(), theme::TEXT());
                        if !on_all {
                            p.text(pos2(g.right(), r.center().y), Align2::LEFT_CENTER, &count, theme::font(11.5), theme::TEXT3());
                        }
                        let x_lit = if on_all { body_hovered } else { x_hovered };
                        draw_x(p, xc, if x_lit { theme::TEXT() } else { theme::TEXT3() });
                        tag_menu(&body, t, &mut picked);
                        if on_all {
                            let tip = if total == 1 { "Remove this tag".to_string() } else { format!("Remove from all {total} songs") };
                            if body.on_hover_text(tip).clicked() {
                                remove = Some(t.clone());
                            }
                        } else {
                            if xresp.is_some_and(|x| x.on_hover_text(format!("Remove from all {total} songs")).clicked()) {
                                remove = Some(t.clone());
                            } else if body.on_hover_text(format!("On {n} of {total} songs — click to add it to all")).clicked() {
                                add = Some(t.clone());
                            }
                        }
                    }
                });
            }
            ui.add_space(10.0);

            // Text box: Enter adds (commas add several at once).
            let ed = app.tag_editor.as_mut().unwrap();
            let (br, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover());
            let edit_id = Id::new("tag-input");
            let focused = ctx.memory(|m| m.has_focus(edit_id));
            ui.painter().rect_filled(br, 7.0, theme::BG_PANEL());
            ui.painter().rect_stroke(br, 7.0, Stroke::new(1.0, if focused { theme::TEXT3() } else { theme::BORDER() }), StrokeKind::Inside);
            let r = ui.put(
                br.shrink2(vec2(10.0, 4.0)),
                egui::TextEdit::singleline(&mut ed.input)
                    .id(edit_id)
                    .frame(egui::Frame::NONE)
                    .font(theme::font(13.0))
                    .hint_text(egui::RichText::new("Add a tag, then Enter (e.g. epic, intro)").color(theme::TEXT3()))
                    .vertical_align(egui::Align::Center),
            );
            if !ed.focus_requested {
                ed.focus_requested = true;
                r.request_focus();
            }
            let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
            if enter && (r.has_focus() || r.lost_focus()) {
                if ed.input.trim().is_empty() {
                    close = true;
                } else {
                    add = Some(std::mem::take(&mut ed.input));
                    r.request_focus();
                }
            }

            // Tags from the rest of the library, one click to add.
            if !suggestions.is_empty() {
                ui.add_space(10.0);
                ui.label(egui::RichText::new("YOUR TAGS").font(theme::font_semibold(10.5)).color(theme::TEXT3()));
                ui.horizontal_wrapped(|ui| {
                    for t in &suggestions {
                        let size = chip_rect(ui, t, &font, 10.0);
                        let (r, resp) = ui.allocate_exact_size(size, Sense::click());
                        widgets::hand(&resp, true);
                        let p = ui.painter();
                        if resp.hovered() {
                            p.rect_filled(r, CHIP_H / 2.0, theme::BG_HOVER());
                        }
                        p.rect_stroke(r, CHIP_H / 2.0, Stroke::new(1.0, theme::BORDER()), StrokeKind::Inside);
                        p.text(pos2(r.left() + 9.0, r.center().y), Align2::LEFT_CENTER, format!("+ {t}"), font.clone(), theme::TEXT2());
                        tag_menu(&resp, t, &mut picked);
                        if resp.clicked() {
                            add = Some(t.clone());
                        }
                    }
                });
            }

            ui.add_space(16.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if widgets::button(ui, "Done", ButtonKind::Primary, true, None).clicked() {
                    close = true;
                }
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.label(
                        egui::RichText::new("Right-click a tag to rename or delete it everywhere.").font(theme::font(11.5)).color(theme::TEXT3()),
                    );
                });
            });
        });

    if let Some(p) = picked {
        p.apply(app);
    }
    if let Some(t) = remove {
        app.remove_tag(&ids, &t);
    }
    if let Some(raw) = add {
        app.add_tags(&ids, &raw);
    }
    if close {
        // Done: anything still typed counts too.
        if let Some(ed) = app.tag_editor.take() {
            if !ed.input.trim().is_empty() {
                app.add_tags(&ids, &ed.input);
            }
        }
    } else if resp.should_close() {
        // Escape / click outside: keep what was added, drop the half-typed text.
        app.tag_editor = None;
    }
}

/// Draws a track's tags as small chips from `x` along the baseline row
/// `y_center`, stopping before `max_x` ("+N" for the rest). Returns the tag
/// that was clicked (or right-clicked → delete), and where the chips ended.
pub fn row_chips(ui: &mut egui::Ui, tags: &[String], x: f32, y_center: f32, max_x: f32, salt: &str) -> ChipEvents {
    let font = theme::font(11.0);
    let h = 17.0;
    let mut x = x;
    let mut ev = ChipEvents::default();
    for (i, t) in tags.iter().enumerate() {
        let w = ui.painter().layout_no_wrap(t.clone(), font.clone(), Color32::WHITE).size().x + 12.0;
        let rest = tags.len() - i;
        // Leave room for a "+N" chip if this one isn't the last.
        let reserve = if rest > 1 { 28.0 } else { 0.0 };
        if x + w + reserve > max_x {
            if x + 24.0 <= max_x {
                let r = ui.painter().text(pos2(x + 2.0, y_center), Align2::LEFT_CENTER, format!("+{rest}"), font.clone(), theme::TEXT3());
                x = r.right() + 4.0;
            }
            break;
        }
        let r = Rect::from_min_size(pos2(x, y_center - h / 2.0), vec2(w, h));
        let resp = ui.interact(r, Id::new(("tag-chip", salt, i)), Sense::click());
        widgets::hand(&resp, true);
        let p = ui.painter();
        p.rect_filled(r, h / 2.0, if resp.hovered() { theme::BG_ACTIVE() } else { theme::BG_HOVER() });
        p.text(r.center(), Align2::CENTER_CENTER, t, font.clone(), if resp.hovered() { theme::TEXT() } else { theme::TEXT2() });
        let resp = resp.on_hover_text(format!("Show everything tagged \"{t}\"  ·  right-click for more"));
        tag_menu(&resp, t, &mut ev.pick);
        if resp.clicked() {
            ev.search = Some(t.clone());
        }
        x += w + 4.0;
    }
    ev.end_x = x - 4.0;
    ev
}

/// What happened to a row's tag chips this frame.
#[derive(Default)]
pub struct ChipEvents {
    /// Clicked: search for this tag.
    pub search: Option<String>,
    /// Something picked from a chip's right-click menu.
    pub pick: Option<TagPick>,
    /// Where the chips ended (x).
    pub end_x: f32,
}

/// The right-click menu on a tag chip.
pub enum TagPick {
    Rename(String),
    Delete(String),
}

impl TagPick {
    pub fn apply(self, app: &mut DiscApp) {
        match self {
            TagPick::Rename(t) => app.start_rename_tag(&t),
            TagPick::Delete(t) => app.ask_delete_tag(&t),
        }
    }
}

/// Right-click menu on any tag chip: rename it or delete it, everywhere.
fn tag_menu(resp: &egui::Response, tag: &str, pick: &mut Option<TagPick>) {
    widgets::context_menu(resp, |ui| {
        ui.set_min_width(200.0);
        if ui.button(format!("Rename \u{201c}{tag}\u{201d}\u{2026}")).clicked() {
            *pick = Some(TagPick::Rename(tag.to_string()));
            ui.close();
        }
        if ui.button(egui::RichText::new(format!("Delete \u{201c}{tag}\u{201d} from All Songs\u{2026}")).color(theme::DANGER())).clicked() {
            *pick = Some(TagPick::Delete(tag.to_string()));
            ui.close();
        }
    });
}

/// The Rename Tag dialog's state.
pub struct TagRename {
    pub old: String,
    pub input: String,
    pub focus_requested: bool,
}

impl TagRename {
    pub fn new(old: &str) -> Self {
        Self { old: old.to_string(), input: old.to_string(), focus_requested: false }
    }
}

/// Shows the Rename Tag dialog while `app.tag_rename` is set.
pub fn show_rename(app: &mut DiscApp, ctx: &egui::Context) {
    let Some(st) = &app.tag_rename else { return };
    let old = st.old.clone();
    let n = crate::tags::count(&app.settings.tags, &old);
    let target = crate::tags::rename_target(&app.settings.tags, &old, &st.input);
    let mut submit = false;
    let mut cancel = false;

    let frame = egui::Frame::new()
        .fill(theme::BG_PANEL_ALT())
        .stroke(Stroke::new(1.0, theme::BORDER()))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(egui::Margin::same(20));
    let resp = egui::Modal::new(Id::new("tag-rename"))
        .frame(frame)
        .backdrop_color(Color32::from_black_alpha(150))
        .show(ctx, |ui| {
            ui.set_width(360.0);
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            ui.label(egui::RichText::new(format!("Rename \u{201c}{old}\u{201d}")).font(theme::font_semibold(16.0)).color(theme::TEXT()));
            let songs = if n == 1 { "1 song".to_string() } else { format!("{n} songs") };
            ui.label(egui::RichText::new(format!("On {songs}. The new name applies to all of them.")).font(theme::font(12.5)).color(theme::TEXT3()));
            ui.add_space(8.0);

            let st = app.tag_rename.as_mut().unwrap();
            let (br, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover());
            let edit_id = Id::new("tag-rename-input");
            let focused = ctx.memory(|m| m.has_focus(edit_id));
            ui.painter().rect_filled(br, 7.0, theme::BG_PANEL());
            ui.painter().rect_stroke(br, 7.0, Stroke::new(1.0, if focused { theme::TEXT3() } else { theme::BORDER() }), StrokeKind::Inside);
            let r = ui.put(
                br.shrink2(vec2(10.0, 4.0)),
                egui::TextEdit::singleline(&mut st.input)
                    .id(edit_id)
                    .frame(egui::Frame::NONE)
                    .font(theme::font(13.0))
                    .vertical_align(egui::Align::Center),
            );
            if !st.focus_requested {
                st.focus_requested = true;
                r.request_focus();
                // Start with the whole name selected, ready to type over.
                if let Some(mut s) = egui::TextEdit::load_state(ctx, edit_id) {
                    let all = egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(st.input.chars().count()));
                    s.cursor.set_char_range(Some(all));
                    s.store(ctx, edit_id);
                }
            }
            if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                submit = true;
            }

            // Say when this will merge two tags.
            if let Some((name, true)) = &target {
                let theirs = crate::tags::count(&app.settings.tags, name);
                let s = if theirs == 1 { "1 song".to_string() } else { format!("{theirs} songs") };
                ui.add_space(2.0);
                ui.label(
                    egui::RichText::new(format!("\u{201c}{name}\u{201d} already exists ({s}), so the two tags will be merged."))
                        .font(theme::font(12.0))
                        .color(theme::TEXT2()),
                );
            }

            ui.add_space(14.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let label = if matches!(target, Some((_, true))) { "Merge" } else { "Rename" };
                if widgets::button(ui, label, ButtonKind::Primary, target.is_some(), None).clicked() {
                    submit = true;
                }
                if widgets::button(ui, "Cancel", ButtonKind::Ghost, true, None).clicked() {
                    cancel = true;
                }
            });
        });

    if submit && target.is_some() {
        if let Some(st) = app.tag_rename.take() {
            app.rename_tag_everywhere(&st.old, &st.input);
        }
    } else if submit && target.is_none() {
        // Enter with nothing changed: just close.
        app.tag_rename = None;
    } else if cancel || resp.should_close() {
        app.tag_rename = None;
    }
}
