//! The bar along the bottom: what's playing on the left; transport and the
//! seek bar in the middle; volume and pin on the right.

use eframe::egui::{self, Align2, Id, Rect, Sense, pos2, vec2};

use crate::app::DiscApp;
use crate::model::format_duration;
use crate::{icons, theme, widgets};

pub const HEIGHT: f32 = 66.0;

pub fn show(app: &mut DiscApp, ui: &mut egui::Ui, ctx: &egui::Context) {
    egui::Panel::bottom("player").exact_size(HEIGHT).resizable(false).show_separator_line(false).frame(egui::Frame::NONE).show(ui, |ui| {
        let full = ui.max_rect().shrink2(vec2(16.0, 0.0));
        let mid_w = (full.width() * 0.44).clamp(300.0, 620.0);
        let mid = Rect::from_center_size(full.center(), vec2(mid_w, HEIGHT));
        now_playing(app, ui, Rect::from_min_max(full.min, pos2(mid.left() - 24.0, full.bottom())));
        transport(app, ui, mid);
        right_side(app, ui, ctx, Rect::from_min_max(pos2(mid.right() + 16.0, full.top()), full.max));
    });
}

fn now_playing(app: &mut DiscApp, ui: &mut egui::Ui, r: Rect) {
    let Some(resp) = app.current.is_some().then(|| ui.interact(r.shrink2(vec2(0.0, 14.0)), Id::new("now-playing"), Sense::click())) else {
        ui.painter().text(pos2(r.left(), r.center().y), Align2::LEFT_CENTER, "Nothing playing", theme::font(12.5), theme::TEXT3());
        return;
    };
    widgets::hand(&resp, true);
    let resp = resp.on_hover_text("Show in the list");
    let p = ui.painter();
    let cy = r.center().y;
    let x = r.left();
    let w = (r.right() - x).max(0.0);
    let Some(t) = &app.current else { return };
    let title = widgets::elided(p, &t.stem, theme::font_semibold(12.5), theme::TEXT(), w);
    widgets::draw_left(p, x, cy - 8.0, title);
    let sub = match app.queue_index {
        Some(i) => format!("{} of {}", i + 1, app.queue.len()),
        None => app.settings.folders.iter().find(|f| f.id == t.folder_id).map(|f| f.name.clone()).unwrap_or_default(),
    };
    let sub = widgets::elided(p, &sub, theme::font(11.5), theme::TEXT3(), w);
    widgets::draw_left(p, x, cy + 9.0, sub);
    if resp.clicked() {
        app.show_current();
    }
}

fn transport(app: &mut DiscApp, ui: &mut egui::Ui, r: Rect) {
    let p = ui.painter().clone();
    let c = pos2(r.center().x, r.top() + 24.0);
    let at = |dx: f32, size: f32| Rect::from_center_size(pos2(c.x + dx, c.y), vec2(size, size));

    let shuffle_on = app.settings.shuffle;
    let tip = if shuffle_on { "Shuffle: ON — click to turn off (S)" } else { "Shuffle: OFF — click to turn on (S)" };
    if toggle_button(ui, at(-76.0, 26.0), "shuffle", shuffle_on, |p, c, col| icons::shuffle(p, c, 16.0, col))
        .on_hover_text(tip)
        .clicked()
    {
        app.toggle_shuffle();
    }
    let can_prev = app.queue_index.is_some_and(|i| i > 0);
    if widgets::icon_button(ui, at(-39.0, 28.0), Id::new("prev"), can_prev, |p, c, col| icons::skip(p, c, 13.0, col, -1.0)).clicked() {
        app.play_prev();
    }

    let enabled = app.current.is_some();
    let play = ui.interact(at(0.0, 30.0), Id::new("play"), Sense::click());
    widgets::hand(&play, enabled);
    let t = ui.ctx().animate_bool_with_time(play.id.with("lit"), enabled && play.hovered(), 0.10);
    let fill = if enabled { theme::mix(theme::ACCENT(), theme::ACCENT_HOVER(), t) } else { theme::ACTIVE() };
    p.rect_filled(play.rect, theme::RADIUS + 1.0, fill);
    let icon_col = if enabled { theme::ACCENT_TEXT() } else { theme::TEXT3() };
    if app.is_playing() {
        icons::pause(&p, c, 13.0, icon_col);
    } else {
        icons::play(&p, c + vec2(0.5, 0.0), 13.0, icon_col);
    }
    if enabled && play.clicked() {
        if let Some(t) = app.current.clone() {
            // Shift+click restarts the track from the beginning.
            let restart = ui.input(|i| i.modifiers.shift);
            app.toggle_play(&t, restart);
        }
    }

    let can_next = app.queue_index.is_some();
    if widgets::icon_button(ui, at(39.0, 28.0), Id::new("next"), can_next, |p, c, col| icons::skip(p, c, 13.0, col, 1.0)).clicked() {
        app.play_next();
    }
    let loop_on = app.settings.loop_one;
    let tip = if loop_on { "Loop: ON — repeating this track (L)" } else { "Loop: OFF — click to repeat this track (L)" };
    if toggle_button(ui, at(76.0, 26.0), "loop", loop_on, |p, c, col| icons::repeat(p, c, 16.0, col)).on_hover_text(tip).clicked() {
        app.toggle_loop();
    }

    // Seek bar, with the time on either side.
    let duration = app.current_duration();
    let pos = app.position();
    let loaded = app.current.is_some() && app.audio.as_ref().is_some_and(|a| a.is_active());
    let known = loaded && duration > 0.0;
    let y = r.top() + 51.0;
    let frac = if known { (pos / duration).clamp(0.0, 1.0) as f32 } else { 0.0 };
    let bar = Rect::from_min_max(pos2(r.left() + 46.0, y - 8.0), pos2(r.right() - 46.0, y + 8.0));
    let shown = if known { pos.min(duration) } else { pos };
    let at = if loaded && shown < 0.5 { "0:00".to_string() } else { format_duration(shown) };
    p.text(pos2(bar.left() - 10.0, y), Align2::RIGHT_CENTER, at, theme::font(11.0), theme::TEXT2());
    p.text(pos2(bar.right() + 10.0, y), Align2::LEFT_CENTER, format_duration(duration), theme::font(11.5), theme::TEXT3());
    if let (_, Some(f)) = widgets::slider(ui, bar, Id::new("progress"), frac, loaded) {
        if let Some(t) = app.current.clone() {
            app.seek_to(&t, f as f64);
        }
    }
}

fn right_side(app: &mut DiscApp, ui: &mut egui::Ui, ctx: &egui::Context, r: Rect) {
    let cy = r.center().y;
    let mut x = r.right();
    let pinned = app.pinned;
    let pin_r = Rect::from_center_size(pos2(x - 15.0, cy), vec2(26.0, 26.0));
    if toggle_button(ui, pin_r, "pin", pinned, |p, c, col| icons::pin(p, c, 16.0, col, pinned))
        .on_hover_text(if pinned { "Unpin (stop staying on top)" } else { "Pin on top of other windows" })
        .clicked()
    {
        app.toggle_pin(ctx);
    }
    x -= 48.0;

    let w = (x - r.left() - 36.0).clamp(40.0, 104.0);
    let bar = Rect::from_min_max(pos2(x - w, cy - 9.0), pos2(x, cy + 9.0));
    let vol = app.settings.volume;
    let (resp, changed) = widgets::slider(ui, bar, Id::new("volume"), vol, true);
    if let Some(v) = changed {
        app.set_volume(v);
    }
    if resp.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll != 0.0 {
            app.set_volume(app.settings.volume + scroll / 1000.0);
        }
    }
    resp.on_hover_text(format!("Volume {}% (Ctrl+Up / Ctrl+Down)", (vol * 100.0).round()));
    let spk = Rect::from_center_size(pos2(bar.left() - 24.0, cy), vec2(26.0, 26.0));
    if widgets::icon_button(ui, spk, Id::new("mute"), true, |p, c, col| icons::speaker(p, c, 16.0, col, vol)).clicked() {
        app.toggle_mute();
    }
}

/// An on/off button. On: a filled, outlined box and an accent icon.
/// Off: no fill and a dimmed icon, so the two states can't be confused.
fn toggle_button(
    ui: &mut egui::Ui,
    r: Rect,
    id: &str,
    on: bool,
    draw: impl FnOnce(&egui::Painter, egui::Pos2, egui::Color32),
) -> egui::Response {
    let resp = ui.interact(r, Id::new(id), Sense::click());
    widgets::hand(&resp, true);
    let p = ui.painter();
    let t = ui.ctx().animate_bool_with_time(resp.id.with("lit"), resp.hovered(), 0.10);
    if on {
        p.rect_filled(r, theme::RADIUS, theme::ACTIVE());
        p.rect_stroke(r, theme::RADIUS, egui::Stroke::new(1.0, theme::BORDER()), egui::StrokeKind::Inside);
    }
    p.rect_filled(r, theme::RADIUS, theme::HOVER().gamma_multiply(t));
    draw(p, r.center(), if on { theme::ACCENT() } else { theme::mix(theme::TEXT3(), theme::TEXT(), t) });
    resp
}
