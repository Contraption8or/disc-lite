//! The track list: toolbar (title, search, Import / Play / Shuffle) and one
//! row per track with its waveform. Click a waveform to seek; drag it out of
//! the window to drop the file into Premiere, Explorer, a DAW, ...

use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, Id, Rect, Sense, Stroke, StrokeKind, pos2, vec2};

use crate::app::{DiscApp, PendingConfirm};
use crate::model::{TrackRef, format_duration, format_size};
use crate::waveform::Wave;
use crate::widgets::{self, ButtonKind, Confirm};
use crate::{icons, theme};

const ROW_H: f32 = 46.0;
/// The track list's side margins, inside its panel.
const PAD: f32 = 14.0;

enum Action {
    Toggle(TrackRef),
    PlayFromStart(TrackRef),
    Seek(TrackRef, f64),
    DragOut(TrackRef),
    Favorite(String),
    StartRename(TrackRef),
    CopyPath(TrackRef),
    Reveal(TrackRef),
    RemoveFromDisc(TrackRef),
    Restore(String),
    AskDelete(TrackRef),
    EditTags(TrackRef),
    EditSelectedTags,
    Select { id: String, ctrl: bool, shift: bool },
    SelectNone,
    SearchTag(String),
    TagMenu(crate::ui_tags::TagPick),
}

fn view_title(app: &DiscApp) -> String {
    if !app.search.trim().is_empty() {
        return "Search".into();
    }
    match app.active.as_str() {
        "all" => "All Music".into(),
        "favorites" => "Favorites".into(),
        "removed" => "Removed from Disc".into(),
        k => app.model.nodes.get(k).map(|n| n.name.clone()).unwrap_or_else(|| "Folder".into()),
    }
}

pub fn show(app: &mut DiscApp, ui: &mut egui::Ui, ctx: &egui::Context, frame: &eframe::Frame) {
    // The track list is a card floating on the backdrop, which shows all
    // the way around it.
    let card = egui::Frame::new()
        .fill(theme::CARD())
        .stroke(Stroke::new(1.0, theme::BORDER()))
        .corner_radius(egui::CornerRadius::same(theme::PANEL_RADIUS))
        .outer_margin(egui::Margin { left: 0, right: 8, top: 0, bottom: 0 })
        .inner_margin(egui::Margin::same(1));
    egui::CentralPanel::default().frame(card).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        toolbar(app, ui);
        rule(ui, theme::BORDER());
        if !app.view.is_empty() {
            column_titles(ui);
            rule(ui, theme::GUIDE());
        } else if app.settings.dots {
            let r = ui.available_rect_before_wrap();
            let message = Rect::from_center_size(r.center(), vec2(370.0, 170.0));
            let dots = dot_grid(ui.painter(), r, r.top(), &[message]);
            ui.painter().add(dots);
        }
        list(app, ui, ctx, frame);
        drop_overlay(app, ui, ctx);
    });
}

/// A hairline across the panel.
fn rule(ui: &mut egui::Ui, col: egui::Color32) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(r, 0.0, col);
}

/// Small dots on a grid, filling `r`. `origin` is the y the grid is fixed to,
/// so it moves along with the list when that scrolls. Dots that would touch
/// something in `keep_clear` are left out: next to text they read as periods.
fn dot_grid(p: &egui::Painter, r: Rect, origin: f32, keep_clear: &[Rect]) -> egui::Shape {
    // Two dots per row, a quarter in from its edges: clear of the lines
    // between rows and of the middle of the waveforms.
    const STEP: f32 = ROW_H / 2.0;
    let ppp = p.ctx().pixels_per_point();
    let snap = |v: f32| (v * ppp).round() / ppp;
    let size = (1.5 * ppp).round().max(1.0) / ppp;
    let col = theme::DOTS();
    let mut mesh = egui::Mesh::default();
    let first = origin + STEP / 2.0;
    let mut y = first + ((r.top() - first) / STEP).ceil() * STEP;
    while y < r.bottom() {
        let mut x = r.left() + STEP / 2.0;
        while x < r.right() {
            let dot = Rect::from_min_size(pos2(snap(x), snap(y)), vec2(size, size));
            if !keep_clear.iter().any(|k| k.expand2(vec2(5.0, 1.0)).intersects(dot)) {
                mesh.add_colored_rect(dot, col);
            }
            x += STEP;
        }
        y += STEP;
    }
    egui::Shape::mesh(mesh)
}

/// Where a row's parts go, shared by the rows and the titles above them:
/// [play] [name / meta] [waveform] [duration] [heart]
struct Columns {
    info_left: f32,
    info_w: f32,
    wave_left: f32,
    wave_right: f32,
    dur_right: f32,
    heart_x: f32,
}

fn columns(row: Rect) -> Columns {
    let info_left = row.left() + 46.0;
    let info_w = (row.width() * 0.30).clamp(180.0, 420.0);
    let heart_x = row.right() - PAD - 12.0;
    let dur_right = heart_x - 24.0;
    Columns { info_left, info_w, wave_left: info_left + info_w + 20.0, wave_right: dur_right - 58.0, dur_right, heart_x }
}

fn column_titles(ui: &mut egui::Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
    let c = columns(r);
    let y = r.center().y;
    let p = ui.painter();
    widgets::section_label(p, c.info_left, y, "Title");
    if c.wave_right - c.wave_left > 70.0 {
        widgets::section_label(p, c.wave_left, y, "Waveform");
    }
    p.text(pos2(c.dur_right, y), Align2::RIGHT_CENTER, "Time", theme::font(11.5), theme::TEXT3());
}

fn toolbar(app: &mut DiscApp, ui: &mut egui::Ui) {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 42.0), Sense::hover());
    let row = row.shrink2(vec2(PAD, 0.0));
    let title = view_title(app);
    let playable = app.view.iter().filter(|t| !t.is_video).count();
    let summary = {
        let n = app.view.len();
        let s = if n == 1 { "1 track".to_string() } else { format!("{n} tracks") };
        if app.search.trim().is_empty() { s } else { format!("{s} match \"{}\"", app.search.trim()) }
    };

    // Right side: buttons, then the search box to their left.
    let mut right = ui.new_child(
        egui::UiBuilder::new().max_rect(row).layout(egui::Layout::right_to_left(egui::Align::Center)),
    );
    right.spacing_mut().item_spacing = vec2(6.0, 0.0);
    let can_import = app.active_dir().is_some();
    if widgets::button(&mut right, "Play", ButtonKind::Primary, playable > 0, Some(&|p, c, col| icons::play(p, c, 10.0, col)))
        .on_hover_text(if app.settings.shuffle { "Play this list, shuffled (Shuffle is on)" } else { "Play this list in order" })
        .clicked()
    {
        let shuffle = app.settings.shuffle;
        app.play_all(shuffle);
    }
    if app.active == "removed" {
        // No importing into "Removed"; offer to bring everything back instead.
        if widgets::button(&mut right, "Restore all", ButtonKind::Secondary, true, Some(&|p, c, col| icons::restore(p, c, 14.0, col)))
            .on_hover_text("Put every removed track back in Disc (Ctrl+Z to undo)")
            .clicked()
        {
            let ids = app.removed_tracks.iter().map(|t| t.id.clone()).collect();
            app.restore_tracks(ids);
        }
    } else {
        let import = widgets::button(&mut right, "Import", ButtonKind::Secondary, can_import, None);
        let import = if can_import { import.on_hover_text("Copy audio files into this folder") } else { import.on_hover_text("Pick a folder on the left to import into it") };
        if import.clicked() {
            app.pick_and_import();
        }
    }
    sort_menu(app, &mut right);
    // With several songs selected, tagging them is one click away.
    let n_sel = app.track_sel.len();
    if n_sel > 1
        && widgets::button(&mut right, &format!("Tag {n_sel} Songs"), ButtonKind::Secondary, true, None)
            .on_hover_text("Add or remove tags on all the selected songs (Esc clears the selection)")
            .clicked()
    {
        let sel = app.selected_tracks();
        app.edit_tags(sel);
    }
    right.add_space(2.0);

    let search_w = 260.0f32.min((right.available_width() - 160.0).max(120.0));
    let (srect, _) = right.allocate_exact_size(vec2(search_w, 28.0), Sense::hover());
    let resp = widgets::text_field(&mut right, srect, Id::new("search"), &mut app.search, "Search music and tags", 16.0);
    icons::search(right.painter(), pos2(srect.left() + 15.0, srect.center().y), 14.0, theme::TEXT3());
    if app.search.is_empty() && !resp.has_focus() && srect.width() > 200.0 {
        widgets::key_badge(right.painter(), pos2(srect.right() - 6.0, srect.center().y), "Ctrl+F");
    }
    if app.search_focus_requested {
        app.search_focus_requested = false;
        resp.request_focus();
    }
    if resp.changed() {
        app.mark_view_dirty();
    }
    // TextEdit drops focus on Escape itself, so check lost_focus too.
    if (resp.has_focus() || resp.lost_focus()) && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        app.search.clear();
        app.mark_view_dirty();
        resp.surrender_focus();
    }

    // Left side: the title and the count, in whatever room is left.
    let left_w = (srect.left() - row.left() - 16.0).max(0.0);
    let p = ui.painter();
    let g = widgets::elided(p, &title, theme::font_semibold(14.0), theme::TEXT(), left_w);
    let tw = g.size().x + 10.0;
    widgets::draw_left(p, row.left(), row.center().y, g);
    if left_w - tw > 40.0 {
        let g = widgets::elided(p, &summary, theme::font(12.0), theme::TEXT3(), left_w - tw);
        widgets::draw_left(p, row.left() + tw, row.center().y + 1.0, g);
    }
}

fn list(app: &mut DiscApp, ui: &mut egui::Ui, ctx: &egui::Context, frame: &eframe::Frame) {
    if app.view.is_empty() {
        empty(app, ui);
        return;
    }
    let mut actions: Vec<Action> = Vec::new();
    let n = app.view.len();
    let current_id = app.current.as_ref().map(|t| t.id.clone());
    let playing = app.is_playing();
    let progress = {
        let d = app.current_duration();
        if d > 0.0 { (app.position() / d).clamp(0.0, 1.0) as f32 } else { 0.0 }
    };

    let dots = app.settings.dots;
    egui::ScrollArea::vertical().id_salt("tracks").auto_shrink([false, false]).show_rows(ui, ROW_H, n, |ui, range| {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        let w = ui.available_width();
        // The dots go behind the rows, but are placed last, once it's known
        // where the text is.
        let origin = ui.cursor().top() - range.start as f32 * ROW_H;
        let behind = ui.painter().add(egui::Shape::Noop);
        let mut keep_clear: Vec<Rect> = Vec::new();
        let rows: Vec<TrackRef> = app.view[range].to_vec();
        for t in rows {
            let (rect, _) = ui.allocate_exact_size(vec2(w, ROW_H), Sense::hover());
            let row_resp = ui.interact(rect, Id::new(("track", &t.id)), Sense::click());
            let is_current = current_id.as_deref() == Some(t.id.as_str());
            let missing = app.is_missing(&t);
            // The row counts as hovered even when the pointer is over one of
            // its own buttons or its waveform.
            let hovered = ui.rect_contains_pointer(rect);
            let renaming = app.renaming.as_ref().is_some_and(|(id, _)| *id == t.id);
            let inner = rect;

            let selected = app.track_sel.contains(&t.id);
            {
                let p = ui.painter();
                // Like a table: full-width rows with a hairline between.
                if is_current {
                    p.rect_filled(inner, 0.0, theme::ACTIVE());
                    p.rect_filled(Rect::from_min_size(inner.min, vec2(2.0, inner.height())), 0.0, theme::ACCENT());
                } else if hovered {
                    p.rect_filled(inner, 0.0, theme::FIELD());
                }
                // On top of that, so a selected current track reads as both.
                if selected {
                    p.rect_filled(inner, 0.0, theme::ACCENT().gamma_multiply(0.13));
                }
                p.rect_filled(Rect::from_min_size(pos2(inner.left(), inner.bottom() - 1.0), vec2(inner.width(), 1.0)), 0.0, theme::GUIDE());
            }

            // Play button.
            let pc = pos2(inner.left() + 25.0, inner.center().y);
            let prect = Rect::from_center_size(pc, vec2(26.0, 26.0));
            keep_clear.push(prect);
            let can_play = !t.is_video && !missing;
            let presp = ui.interact(prect, Id::new(("track-play", &t.id)), if can_play { Sense::click() } else { Sense::hover() });
            crate::widgets::hand(&presp, can_play);
            {
                let p = ui.painter();
                if t.is_video {
                    icons::video(p, pc, 18.0, theme::TEXT3());
                } else {
                    // A plain icon until the row is pointed at, so a long
                    // list isn't a column of buttons.
                    if hovered && !missing {
                        p.rect_filled(prect, theme::RADIUS, if presp.hovered() { theme::BORDER() } else { theme::HOVER() });
                    }
                    let col = if is_current { theme::ACCENT() } else if hovered && !missing { theme::TEXT() } else { theme::TEXT3() };
                    if is_current && playing {
                        icons::pause(p, pc, 10.0, col);
                    } else {
                        icons::play(p, pc + vec2(0.5, 0.0), 10.0, col);
                    }
                }
            }
            if can_play && presp.clicked() {
                // Shift+click: always start from the beginning.
                if ui.input(|i| i.modifiers.shift) {
                    actions.push(Action::PlayFromStart(t.clone()));
                } else {
                    actions.push(Action::Toggle(t.clone()));
                }
            }

            let Columns { info_left, info_w, wave_left, wave_right, dur_right, heart_x } = columns(inner);
            let heart_c = pos2(heart_x, inner.center().y);
            if hovered || app.active == "removed" || app.favorites.contains(&t.id) {
                keep_clear.push(Rect::from_center_size(heart_c, vec2(16.0, 16.0)));
            }
            let wave = Rect::from_min_max(pos2(wave_left, inner.top() + 8.0), pos2(wave_right, inner.bottom() - 8.0));

            if renaming {
                let er = Rect::from_min_size(pos2(info_left - 4.0, inner.top() + 2.0), vec2(info_w, 22.0));
                let (_, text) = app.renaming.as_mut().unwrap();
                let r = ui.put(
                    er,
                    egui::TextEdit::singleline(text).id(Id::new("track-rename")).font(theme::font(12.5)).margin(egui::Margin::symmetric(4, 2)),
                );
                if !app.renaming_focus_requested {
                    app.renaming_focus_requested = true;
                    r.request_focus();
                }
                let (enter, esc) = ui.input(|i| (i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Escape)));
                if esc {
                    app.renaming = None;
                } else if enter || r.lost_focus() {
                    if let Some((_, name)) = app.renaming.take() {
                        if name.trim() != t.stem {
                            app.rename_track(&t, &name);
                        }
                    }
                }
            } else {
                let p = ui.painter();
                let col = if missing { theme::TEXT3() } else if is_current { theme::ACCENT() } else { theme::TEXT() };
                let g = widgets::elided(p, &t.stem, if is_current { theme::font_semibold(12.5) } else { theme::font(12.5) }, col, info_w);
                keep_clear.push(Rect::from_min_size(pos2(info_left, inner.center().y - 1.0 - g.size().y), g.size()));
                p.galley(pos2(info_left, inner.center().y - 1.0 - g.size().y), g, col);
            }
            {
                let mut meta: Vec<String> = Vec::new();
                if missing {
                    meta.push("Folder not found".into());
                }
                if let Some(loc) = location(app, &t) {
                    meta.push(loc);
                }
                meta.push(format_size(t.size));
                // Tags first (click one to search it), then the rest.
                let mut x = info_left;
                if let Some(tags) = app.settings.tags.get(&t.id).cloned() {
                    let y = inner.center().y + 2.0 + 8.0;
                    let max_x = info_left + info_w * 0.7;
                    let ev = crate::ui_tags::row_chips(ui, &tags, x, y, max_x, &t.id);
                    if let Some(tag) = ev.search {
                        actions.push(Action::SearchTag(tag));
                    }
                    if let Some(p) = ev.pick {
                        actions.push(Action::TagMenu(p));
                    }
                    x = ev.end_x + 6.0;
                }
                let p = ui.painter();
                let col = if missing { theme::DANGER() } else { theme::TEXT3() };
                let g = widgets::elided(p, &meta.join("  ·  "), theme::font(11.5), col, (info_left + info_w - x).max(0.0));
                keep_clear.push(Rect::from_min_max(pos2(info_left, inner.center().y + 2.0), pos2(x + g.size().x, inner.bottom())));
                p.galley(pos2(x, inner.center().y + 2.0), g, col);
            }
            // Duration, right-aligned in its own column.
            if let Some(d) = app.waves.duration(&t.id) {
                let r = ui.painter().text(
                    pos2(dur_right, inner.center().y),
                    Align2::RIGHT_CENTER,
                    format_duration(if is_current { (d * progress as f64).max(0.0) } else { d }),
                    theme::font(12.0),
                    if is_current { theme::TEXT() } else { theme::TEXT3() },
                );
                keep_clear.push(r);
            }

            // Waveform: click to seek, drag out to export.
            if wave.width() > 20.0 {
                let wresp = ui.interact(wave, Id::new(("track-wave", &t.id)), Sense::click_and_drag());
                crate::widgets::hand(&wresp, can_play || t.is_video);
                let hover_x = wresp.hover_pos().map(|p| p.x);
                let p = ui.painter();
                let played_x = if is_current { wave.left() + wave.width() * progress } else { wave.left() };
                let base = if hovered || is_current { theme::WAVEFORM_HOVER() } else { theme::WAVEFORM() };
                if t.is_video {
                    p.text(wave.left_center(), Align2::LEFT_CENTER, "Video — drag to export", theme::font(12.0), theme::TEXT3());
                } else {
                    if let Wave::Ready(peaks) = app.waves.get(&t.id, &t.path) {
                        draw_wave(p, wave, &peaks, played_x, base, hover_x.filter(|_| can_play));
                    } else {
                        // Still decoding: just the center line.
                        let y = wave.center().y;
                        p.line_segment([pos2(wave.left(), y), pos2(wave.right(), y)], Stroke::new(1.0, theme::WAVEFORM_BASE()));
                        if is_current {
                            p.line_segment([pos2(wave.left(), y), pos2(played_x, y)], Stroke::new(1.0, theme::ACCENT()));
                        }
                    }
                }
                if let Some(x) = hover_x.filter(|_| can_play) {
                    p.line_segment([pos2(x, wave.top() - 2.0), pos2(x, wave.bottom() + 2.0)], Stroke::new(1.0, theme::TEXT()));
                }
                if wresp.drag_started() {
                    actions.push(Action::DragOut(t.clone()));
                } else if wresp.clicked() && can_play {
                    if let Some(x) = wresp.interact_pointer_pos().map(|p| p.x) {
                        actions.push(Action::Seek(t.clone(), ((x - wave.left()) / wave.width()).clamp(0.0, 1.0) as f64));
                    }
                }
                let _ = wresp;
            }

            // In the Removed view the heart becomes a Restore button.
            if app.active == "removed" {
                let rrect = Rect::from_center_size(heart_c, vec2(24.0, 24.0));
                let rresp = ui.interact(rrect, Id::new(("track-restore", &t.id)), Sense::click());
                crate::widgets::hand(&rresp, true);
                if rresp.hovered() {
                    ui.painter().rect_filled(rrect, theme::RADIUS, theme::HOVER());
                }
                icons::restore(ui.painter(), heart_c, 14.0, if rresp.hovered() { theme::TEXT() } else { theme::TEXT2() });
                if rresp.on_hover_text("Restore to Disc").clicked() {
                    actions.push(Action::Restore(t.id.clone()));
                }
            } else {
            // Favorite.
            let fav = app.favorites.contains(&t.id);
            let hrect = Rect::from_center_size(heart_c, vec2(24.0, 24.0));
            let hresp = ui.interact(hrect, Id::new(("track-fav", &t.id)), Sense::click());
            crate::widgets::hand(&hresp, true);
            if fav || hovered || hresp.hovered() {
                let col = if fav { theme::ACCENT() } else if hresp.hovered() { theme::TEXT2() } else { theme::TEXT3() };
                icons::heart(ui.painter(), heart_c, 13.0, col, fav);
            }
            if hresp.on_hover_text(if fav { "Remove from Favorites" } else { "Add to Favorites" }).clicked() {
                actions.push(Action::Favorite(t.id.clone()));
            }
            }

            if row_resp.double_clicked() && can_play {
                actions.push(Action::PlayFromStart(t.clone()));
            }
            // Click selects (Ctrl toggles, Shift selects a range).
            if row_resp.clicked() {
                let m = ui.input(|i| i.modifiers);
                actions.push(Action::Select { id: t.id.clone(), ctrl: m.command, shift: m.shift });
            }
            // Right-clicking a song outside the selection selects just it,
            // like Explorer; right-clicking inside acts on all of them.
            if row_resp.secondary_clicked() && !selected {
                actions.push(Action::Select { id: t.id.clone(), ctrl: false, shift: false });
            }
            let multi = selected && app.track_sel.len() > 1;
            let sel_count = app.track_sel.len();
            let tc = t.clone();
            let removed_view = app.active == "removed";
            crate::widgets::context_menu(&row_resp, |ui| {
                ui.set_min_width(180.0);
                if multi {
                    if ui.button(format!("Edit Tags for {sel_count} Songs…")).clicked() {
                        actions.push(Action::EditSelectedTags);
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("Select None").clicked() {
                        actions.push(Action::SelectNone);
                        ui.close();
                    }
                    return;
                }
                if ui.button("Rename").clicked() {
                    actions.push(Action::StartRename(tc.clone()));
                    ui.close();
                }
                if ui.button("Edit Tags…").clicked() {
                    actions.push(Action::EditTags(tc.clone()));
                    ui.close();
                }
                if ui.button("Copy File Path").clicked() {
                    actions.push(Action::CopyPath(tc.clone()));
                    ui.close();
                }
                if ui.button("Reveal in Explorer").clicked() {
                    actions.push(Action::Reveal(tc.clone()));
                    ui.close();
                }
                ui.separator();
                if removed_view {
                    if ui.button("Restore to Disc").clicked() {
                        actions.push(Action::Restore(tc.id.clone()));
                        ui.close();
                    }
                } else if ui.button("Remove from Disc").on_hover_text("Hide it from Disc. The file stays on disk. Ctrl+Z to undo.").clicked() {
                    actions.push(Action::RemoveFromDisc(tc.clone()));
                    ui.close();
                }
                if ui.button(egui::RichText::new("Delete Song…").color(theme::DANGER())).clicked() {
                    actions.push(Action::AskDelete(tc.clone()));
                    ui.close();
                }
            });
        }
        if dots {
            let shape = dot_grid(ui.painter(), ui.clip_rect(), origin, &keep_clear);
            ui.painter().set(behind, shape);
        }
    });

    for a in actions {
        match a {
            Action::Toggle(t) => {
                // Clicking play in a list starts a queue from that point.
                start_queue_at(app, &t);
                app.toggle_play(&t, false);
            }
            Action::PlayFromStart(t) => {
                start_queue_at(app, &t);
                app.play_track(&t, 0.0);
            }
            Action::Seek(t, f) => {
                if app.current.as_ref().is_none_or(|c| c.id != t.id) {
                    start_queue_at(app, &t);
                }
                app.seek_to(&t, f);
            }
            Action::DragOut(t) => {
                if let Err(e) = crate::dragout::start_file_drag(frame, &t.path) {
                    app.show_toast(format!("Couldn't start the drag: {e}"));
                }
                // Windows ran its own drag loop; egui never saw the release.
                app.inject_release = true;
                app.ignore_drops_until = Instant::now() + Duration::from_millis(1500);
            }
            Action::Favorite(id) => app.toggle_favorite(&id),
            Action::StartRename(t) => {
                app.renaming = Some((t.id.clone(), t.stem.clone()));
                app.renaming_focus_requested = false;
            }
            Action::CopyPath(t) => {
                ctx.copy_text(t.path.to_string_lossy().into_owned());
                app.show_toast("Copied file path");
            }
            Action::Reveal(t) => crate::library::reveal_in_explorer(&t.path),
            Action::EditTags(t) => app.edit_tags(vec![t]),
            Action::EditSelectedTags => {
                let sel = app.selected_tracks();
                app.edit_tags(sel);
            }
            Action::Select { id, ctrl, shift } => app.select_track(&id, ctrl, shift),
            Action::SelectNone => app.track_sel.clear(),
            Action::SearchTag(tag) => app.search_tag(&tag),
            Action::TagMenu(p) => p.apply(app),
            Action::RemoveFromDisc(t) => app.remove_track_from_disc(&t),
            Action::Restore(id) => app.restore_tracks(vec![id]),
            Action::AskDelete(t) => {
                app.confirm = Some((
                    Confirm {
                        title: format!("Delete \"{}\"?", t.stem),
                        message: "The file will be moved to the Recycle Bin.".into(),
                        confirm_label: "Delete".into(),
                    },
                    PendingConfirm::DeleteTrack(t),
                ));
            }
        }
    }
}

/// Makes the visible list the queue, positioned at `t` (keeps the current
/// queue if `t` is already in it and it was built from this same list).
fn start_queue_at(app: &mut DiscApp, t: &TrackRef) {
    let ids: Vec<String> = app.view.iter().filter(|x| !x.is_video).map(|x| x.id.clone()).collect();
    let same_list = app.queue.len() == ids.len() && {
        let mut a = app.queue.clone();
        let mut b = ids.clone();
        a.sort();
        b.sort();
        a == b
    };
    if same_list {
        if let Some(i) = app.queue.iter().position(|id| *id == t.id) {
            app.queue_index = Some(i);
            return;
        }
    }
    if app.settings.shuffle {
        let rest: Vec<String> = ids.into_iter().filter(|id| *id != t.id).collect();
        let mut q = vec![t.id.clone()];
        q.extend(app.shuffled_ids(&rest));
        app.queue = q;
        app.queue_index = Some(0);
    } else {
        app.queue_index = ids.iter().position(|id| *id == t.id);
        app.queue = ids;
    }
}

/// Where a track lives, relative to the folder being viewed. None when it
/// sits directly in that folder (so every row doesn't repeat the same path).
fn location(app: &DiscApp, t: &TrackRef) -> Option<String> {
    let folder_name = app.settings.folders.iter().find(|f| f.id == t.folder_id).map(|f| f.name.as_str()).unwrap_or("");
    let full = if t.rel_dir.is_empty() { folder_name.to_string() } else { format!("{folder_name} / {}", t.rel_dir.replace('/', " / ")) };
    if !app.search.trim().is_empty() || matches!(app.active.as_str(), "all" | "favorites" | "removed") {
        return Some(full);
    }
    let (fid, rel) = crate::tree::parse_selection(&app.active);
    if fid != t.folder_id {
        return Some(full);
    }
    if t.rel_dir == rel {
        return None;
    }
    let prefix = if rel.is_empty() { String::new() } else { format!("{rel}/") };
    match t.rel_dir.strip_prefix(&prefix) {
        Some(rest) if !rest.is_empty() => Some(rest.replace('/', " / ")),
        _ => Some(full),
    }
}

/// Level of `data` over the fraction range [a, b): the loudest bucket when
/// the range spans several, a linear blend when it's narrower than one.
fn sample(data: &[f32], a: f32, b: f32) -> f32 {
    let n = data.len();
    let (fa, fb) = (a * n as f32, b * n as f32);
    if fb - fa < 1.0 {
        let x = ((fa + fb) / 2.0 - 0.5).clamp(0.0, (n - 1) as f32);
        let i = x.floor() as usize;
        let j = (i + 1).min(n - 1);
        let t = x - i as f32;
        return data[i] * (1.0 - t) + data[j] * t;
    }
    let i = (fa.floor() as usize).min(n - 1);
    let j = (fb.ceil() as usize).clamp(i + 1, n);
    data[i..j].iter().copied().fold(0.0, f32::max)
}

/// A continuous filled waveform, one column per screen pixel: the left
/// channel rises above the center line, the right channel hangs below it,
/// so a track panned to one side looks lopsided.
fn draw_wave(p: &egui::Painter, r: Rect, peaks: &crate::waveform::Peaks, played_x: f32, base: egui::Color32, hover_x: Option<f32>) {
    let ppp = p.ctx().pixels_per_point();
    let n = ((r.width() * ppp).floor() as usize).max(1);
    let col_w = r.width() / n as f32;
    let mid = r.center().y;
    let half = r.height() / 2.0;
    // Normalize so quiet tracks still read, without blowing up near-silence.
    let max = peaks.left.iter().chain(&peaks.right).copied().fold(0.0f32, f32::max);
    let gain = if max > 0.0 { (1.0 / max).min(3.0) } else { 1.0 };
    // Silence still shows as a hairline, like an editor's timeline.
    let min_h = 0.5 / ppp;

    let mut mesh = egui::Mesh::default();
    mesh.reserve_vertices(n * 4);
    mesh.reserve_triangles(n * 2);
    for c in 0..n {
        let (a, b) = (c as f32 / n as f32, (c + 1) as f32 / n as f32);
        let up = (sample(&peaks.left, a, b) * gain).min(1.0) * half;
        let down = (sample(&peaks.right, a, b) * gain).min(1.0) * half;
        let x0 = r.left() + c as f32 * col_w;
        let x1 = x0 + col_w;
        let col = if x1 <= played_x {
            theme::ACCENT()
        } else if hover_x.is_some_and(|hx| x1 <= hx) {
            theme::WAVEFORM_PREVIEW()
        } else {
            base
        };
        mesh.add_colored_rect(Rect::from_min_max(pos2(x0, mid - up.max(min_h)), pos2(x1, mid + down.max(min_h))), col);
    }
    p.add(egui::Shape::mesh(mesh));
}

fn empty(app: &mut DiscApp, ui: &mut egui::Ui) {
    if app.settings.folders.is_empty() {
        if widgets::empty_state(
            ui,
            |p, c, col| icons::folder(p, c, 26.0, col),
            "Add your music",
            "Point Disc at the folders where your music lives. It reads them in place — nothing is copied or moved.",
            Some("Add Folder"),
        ) {
            app.add_folders();
        }
    } else if !app.search.trim().is_empty() {
        widgets::empty_state(ui, |p, c, col| icons::search(p, c, 26.0, col), "No matches", "Nothing in your library matches that search.", None);
    } else if app.active == "favorites" {
        widgets::empty_state(
            ui,
            |p, c, col| icons::heart(p, c, 24.0, col, false),
            "No favorites yet",
            "Hover a track and click its heart to keep it here.",
            None,
        );
    } else if app.active == "all" {
        widgets::empty_state(ui, |p, c, col| icons::music_note(p, c, 26.0, col), "No tracks found", "Your folders don't have any mp3, wav, ogg, or mov files yet.", None);
    } else if widgets::empty_state(
        ui,
        |p, c, col| icons::music_note(p, c, 26.0, col),
        "Nothing here yet",
        "Drop audio files onto this window to add them to this folder.",
        Some("Import Files"),
    ) {
        app.pick_and_import();
    }
}

fn drop_overlay(app: &DiscApp, ui: &mut egui::Ui, ctx: &egui::Context) {
    let hovering = ctx.input(|i| !i.raw.hovered_files.is_empty());
    if !hovering || Instant::now() < app.ignore_drops_until {
        return;
    }
    let r = ui.max_rect().shrink(10.0);
    let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, Id::new("drop-overlay")));
    p.rect_filled(r, theme::PANEL_RADIUS as f32, theme::POPUP().gamma_multiply(0.92));
    p.rect_stroke(r, theme::PANEL_RADIUS as f32, Stroke::new(2.0, theme::ACCENT()), StrokeKind::Inside);
    let text = match app.active_dir() {
        Some((_, name)) => format!("Drop to add to {name}"),
        None => "Pick a folder on the left first".into(),
    };
    p.text(r.center(), Align2::CENTER_CENTER, text, theme::font_semibold(14.0), theme::TEXT());
}

const SORTS: [(&str, &str); 5] = [
    ("default", "Folder order"),
    ("name", "Name"),
    ("modified", "Date modified"),
    ("size", "Size"),
    ("type", "Type"),
];

/// The toolbar's Sort button: shows the current order ("Name ↑"), and opens
/// a menu of orders. Picking the current one again flips its direction.
fn sort_menu(app: &mut DiscApp, ui: &mut egui::Ui) {
    let key = app.settings.sort.clone();
    let desc = app.settings.sort_desc;
    let arrow = if desc { "\u{2193}" } else { "\u{2191}" };
    let label = match SORTS.iter().find(|(k, _)| *k == key) {
        Some((k, name)) if *k != "default" => format!("{name} {arrow}"),
        _ => "Sort".to_string(),
    };
    let resp = widgets::button(ui, &label, ButtonKind::Secondary, !app.view.is_empty(), None)
        .on_hover_text("Sort this list");
    let mut picked: Option<&'static str> = None;
    egui::Popup::menu(&resp).show(|ui| {
        widgets::roomy_menu(ui);
        ui.set_min_width(190.0);
        for (k, name) in SORTS {
            let current = k == key;
            let mut b = egui::Button::new(name);
            if current {
                b = b.right_text(if k == "default" { "\u{2713}".to_string() } else { format!("\u{2713} {arrow}") });
            }
            let r = ui.add(b);
            let r = if current && k != "default" { r.on_hover_text("Click again to reverse") } else { r };
            if r.clicked() {
                picked = Some(k);
                ui.close();
            }
        }
    });
    if let Some(k) = picked {
        app.set_sort(k);
    }
}
