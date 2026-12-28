//! The Settings row at the bottom of the folder column, and its panel:
//! scrolling and the track list's look. Changes apply right away, and the
//! panel stays open while you scroll the lists to try them.

use eframe::egui::{self, Align2, Id, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use crate::app::DiscApp;
use crate::scroll::{self, ScrollSettings};
use crate::widgets::{self, ButtonKind};
use crate::{icons, theme};

const W: f32 = 300.0;

pub fn show(app: &mut DiscApp, ui: &mut Ui, r: Rect) {
    let resp = ui.interact(r, Id::new("settings-row"), Sense::click());
    widgets::hand(&resp, true);
    let lit = ui.ctx().animate_bool_with_time(resp.id.with("lit"), resp.hovered() || app.settings_open, 0.10);
    let col = theme::mix(theme::TEXT2(), theme::TEXT(), lit);
    let p = ui.painter();
    p.rect_filled(r, theme::RADIUS, theme::HOVER().gamma_multiply(lit));
    icons::sliders(p, pos2(r.left() + 14.0, r.center().y), 16.0, col);
    p.text(pos2(r.left() + 28.0, r.center().y), Align2::LEFT_CENTER, "Settings", theme::font(12.5), col);
    if resp.clicked() {
        let open = !app.settings_open;
        app.close_popups(ui.ctx());
        app.settings_open = open;
    }
    if !app.settings_open {
        app.settings_rect = None;
        return;
    }
    let ctx = ui.ctx().clone();
    let area = egui::Area::new(Id::new("settings-panel"))
        .order(egui::Order::Foreground)
        .pivot(Align2::LEFT_BOTTOM)
        .fixed_pos(pos2(r.left(), r.top() - 8.0))
        .show(&ctx, |ui| {
            widgets::popup_frame(14).show(ui, |ui| {
                ui.set_width(W);
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                panel(app, ui);
            });
        });
    app.settings_rect = Some(area.response.rect);
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) && app.confirm.is_none() {
        app.settings_open = false;
    }
}

fn line(ui: &mut Ui, h: f32) -> Rect {
    ui.allocate_exact_size(vec2(W, h), Sense::hover()).0
}

fn heading(ui: &mut Ui, text: &str) {
    let r = line(ui, 24.0);
    ui.painter().text(pos2(r.left(), r.center().y), Align2::LEFT_CENTER, text, theme::font_semibold(12.5), theme::TEXT());
}

fn slider(ui: &mut Ui, id: &str, label: &str, tip: &str, value: f32, shown: String) -> Option<f32> {
    let r = line(ui, 26.0);
    let p = ui.painter();
    p.text(pos2(r.left(), r.center().y), Align2::LEFT_CENTER, label, theme::font(12.5), theme::TEXT2());
    p.text(pos2(r.right(), r.center().y), Align2::RIGHT_CENTER, shown, theme::font(12.0), theme::TEXT3());
    let s = Rect::from_min_max(pos2(r.left() + 112.0, r.top() + 3.0), pos2(r.right() - 48.0, r.bottom() - 3.0));
    ui.interact(Rect::from_min_max(r.min, pos2(s.left() - 8.0, r.bottom())), Id::new((id, "label")), Sense::hover()).on_hover_text(tip);
    widgets::slider(ui, s, Id::new(id), value, true).1
}

fn panel(app: &mut DiscApp, ui: &mut Ui) {
    let r = line(ui, 22.0);
    ui.painter().text(pos2(r.left(), r.center().y), Align2::LEFT_CENTER, "Settings", theme::font_semibold(13.5), theme::TEXT());
    let x = Rect::from_center_size(pos2(r.right() - 9.0, r.center().y), vec2(22.0, 22.0));
    if widgets::icon_button(ui, x, Id::new("settings-close"), true, |p, c, col| icons::cross(p, c, 8.0, col)).clicked() {
        app.settings_open = false;
    }
    ui.add_space(8.0);
    rule(ui);

    heading(ui, "Scrolling");
    let mut s = app.settings.scroll;
    let speed = |v: f32| format!("{v:.2}\u{d7}");
    let percent = |v: f32| if v <= 0.0 { "Off".to_string() } else { format!("{:.0}%", v * 100.0) };
    if let Some(v) = slider(ui, "scroll-tracks", "Track list speed", "How far each notch of the wheel moves the track list", scroll::slider_at(s.tracks), speed(s.tracks)) {
        s.tracks = scroll::speed_at(v);
    }
    if let Some(v) = slider(ui, "scroll-folders", "Folder list speed", "How far each notch of the wheel moves the folder list", scroll::slider_at(s.folders), speed(s.folders)) {
        s.folders = scroll::speed_at(v);
    }
    let whole = |v: f32| (v * 100.0).round() / 100.0;
    if let Some(v) = slider(ui, "scroll-drift", "Drift", "How long a list keeps gliding after you stop turning the wheel", s.drift, percent(s.drift)) {
        s.drift = whole(v);
    }
    if let Some(v) = slider(ui, "scroll-boost", "Fast-spin boost", "Spinning the wheel quickly covers extra distance", s.boost, percent(s.boost)) {
        s.boost = whole(v);
    }
    ui.add_space(4.0);
    let r = line(ui, 28.0);
    let mut row = ui.new_child(egui::UiBuilder::new().max_rect(r).layout(egui::Layout::left_to_right(egui::Align::Center)));
    let changed = s != ScrollSettings::default();
    if widgets::button(&mut row, "Reset scrolling", ButtonKind::Secondary, changed, None).clicked() {
        s = ScrollSettings::default();
    }
    if s != app.settings.scroll {
        app.settings.scroll = s;
        app.mark_settings_dirty();
    }
    ui.add_space(12.0);
    rule(ui);

    heading(ui, "Track list");
    if toggle(ui, "dot-grid", "Dot pattern", app.settings.dots) {
        app.settings.dots = !app.settings.dots;
        app.mark_settings_dirty();
    }
    ui.add_space(8.0);
    rule(ui);
    let r = line(ui, 16.0);
    ui.painter().text(pos2(r.left(), r.center().y), Align2::LEFT_CENTER, format!("Disc Lite {}", crate::update::VERSION), theme::font(11.5), theme::TEXT3());
}

fn rule(ui: &mut Ui) {
    let r = line(ui, 9.0);
    ui.painter().line_segment([r.left_top(), r.right_top()], Stroke::new(1.0, theme::BORDER()));
}

/// A labeled on/off switch; true when clicked.
fn toggle(ui: &mut Ui, id: &str, label: &str, on: bool) -> bool {
    let r = line(ui, 26.0);
    let resp = ui.interact(r, Id::new(id), Sense::click());
    widgets::hand(&resp, true);
    let t = ui.ctx().animate_bool_with_time(resp.id.with("on"), on, 0.12);
    let p = ui.painter();
    p.text(pos2(r.left(), r.center().y), Align2::LEFT_CENTER, label, theme::font(12.5), if resp.hovered() { theme::TEXT() } else { theme::TEXT2() });
    let sw = Rect::from_center_size(pos2(r.right() - 15.0, r.center().y), vec2(30.0, 16.0));
    p.rect_filled(sw, theme::RADIUS, theme::ACTIVE());
    p.rect_filled(sw, theme::RADIUS, theme::ACCENT().gamma_multiply(t));
    p.rect_stroke(sw, theme::RADIUS, Stroke::new(1.0, theme::BORDER()), StrokeKind::Inside);
    let knob = Rect::from_center_size(pos2(sw.left() + 8.0 + 14.0 * t, sw.center().y), vec2(10.0, 10.0));
    p.rect_filled(knob, 3.0, theme::mix(theme::TEXT2(), theme::ACCENT_TEXT(), t));
    resp.clicked()
}
