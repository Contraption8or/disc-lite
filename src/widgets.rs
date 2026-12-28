//! Shared bits of UI: one-line text that ends in "…" when it doesn't fit,
//! the toolbar buttons, and the confirmation dialog.

use std::sync::Arc;

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Galley, Id, Painter, Pos2, Rect, Response, Sense,
    Stroke, StrokeKind, Ui, Vec2, pos2, text::LayoutJob,
};

use crate::theme;

pub fn elided(painter: &Painter, text: &str, font: FontId, color: Color32, max_width: f32) -> Arc<Galley> {
    let mut job = LayoutJob::simple_singleline(text.to_string(), font, color);
    job.wrap.max_width = max_width.max(1.0);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    job.wrap.overflow_character = Some('…');
    painter.layout_job(job)
}

/// Draws `galley` vertically centered on `y`, starting at `x`.
pub fn draw_left(painter: &Painter, x: f32, y: f32, galley: Arc<Galley>) {
    let pos = pos2(x, y - galley.size().y / 2.0);
    painter.galley(pos, galley, theme::TEXT());
}

#[derive(Clone, Copy, PartialEq)]
pub enum ButtonKind {
    /// Filled with the accent — the one primary action.
    Primary,
    /// Filled red, for deleting.
    Danger,
    /// A soft filled button with an outline.
    Secondary,
    /// Text only, highlight on hover.
    Ghost,
}

/// A toolbar button. `icon` paints into a square at the left, if given.
pub fn button(
    ui: &mut Ui,
    label: &str,
    kind: ButtonKind,
    enabled: bool,
    icon: Option<&dyn Fn(&Painter, Pos2, Color32)>,
) -> Response {
    let font = theme::font_semibold(12.0);
    let galley = ui.painter().layout_no_wrap(label.to_string(), font, theme::TEXT());
    let icon_w = if icon.is_some() { 17.0 } else { 0.0 };
    let size = egui::vec2(galley.size().x + icon_w + 22.0, 28.0);
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(size, sense);
    if !ui.is_rect_visible(rect) {
        return resp;
    }
    let p = ui.painter();
    // A short fade instead of the hover snapping on and off.
    let t = ui.ctx().animate_bool_with_time(resp.id.with("hover"), enabled && resp.hovered(), 0.10);
    let alpha = if enabled { 1.0 } else { 0.4 };
    let fg = match kind {
        ButtonKind::Primary => {
            p.rect_filled(rect, theme::RADIUS, theme::mix(theme::ACCENT(), theme::ACCENT_HOVER(), t).gamma_multiply(alpha));
            theme::ACCENT_TEXT()
        }
        ButtonKind::Danger => {
            let red = theme::DANGER();
            p.rect_filled(rect, theme::RADIUS, theme::mix(red, theme::TEXT(), 0.15 * t).gamma_multiply(alpha));
            if theme::contrast(red, Color32::BLACK) > theme::contrast(red, Color32::WHITE) { Color32::BLACK } else { Color32::WHITE }
        }
        ButtonKind::Secondary => {
            p.rect_filled(rect, theme::RADIUS, theme::FIELD().gamma_multiply(alpha));
            p.rect_filled(rect, theme::RADIUS, theme::HOVER().gamma_multiply(t));
            p.rect_stroke(rect, theme::RADIUS, Stroke::new(1.0, theme::BORDER().gamma_multiply(alpha)), StrokeKind::Inside);
            theme::TEXT()
        }
        ButtonKind::Ghost => {
            p.rect_filled(rect, theme::RADIUS, theme::HOVER().gamma_multiply(t));
            theme::mix(theme::TEXT2(), theme::TEXT(), t)
        }
    };
    let fg = fg.gamma_multiply(alpha);
    let mut x = rect.left() + 11.0;
    if let Some(icon) = icon {
        icon(p, pos2(x + 6.0, rect.center().y), fg);
        x += icon_w;
    }
    p.galley_with_override_text_color(pos2(x, rect.center().y - galley.size().y / 2.0), galley, fg);
    if enabled {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    }
}

pub struct Confirm {
    pub title: String,
    pub message: String,
    pub confirm_label: String,
    /// It destroys something: the button is red.
    pub danger: bool,
}

pub enum ConfirmResult {
    Open,
    Confirmed,
    Cancelled,
}

pub fn confirm_modal(ctx: &egui::Context, c: &Confirm) -> ConfirmResult {
    let mut result = ConfirmResult::Open;
    let resp = egui::Modal::new(egui::Id::new("confirm-modal"))
        .frame(dialog_frame())
        .backdrop_color(Color32::from_black_alpha(150))
        .show(ctx, |ui| {
            ui.set_width(380.0);
            ui.label(egui::RichText::new(&c.title).font(theme::font_semibold(14.0)).color(theme::TEXT()));
            ui.add_space(8.0);
            ui.label(egui::RichText::new(&c.message).font(theme::font(13.0)).color(theme::TEXT2()));
            ui.add_space(16.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if button(ui, &c.confirm_label, if c.danger { ButtonKind::Danger } else { ButtonKind::Primary }, true, None).clicked() {
                    result = ConfirmResult::Confirmed;
                }
                if button(ui, "Cancel", ButtonKind::Ghost, true, None).clicked() {
                    result = ConfirmResult::Cancelled;
                }
            });
            if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                result = ConfirmResult::Confirmed;
            }
        });
    if resp.should_close() && matches!(result, ConfirmResult::Open) {
        result = ConfirmResult::Cancelled;
    }
    result
}

/// A centered "nothing here" message with an optional action button.
pub fn empty_state(
    ui: &mut Ui,
    icon: impl FnOnce(&Painter, Pos2, Color32),
    title: &str,
    text: &str,
    action: Option<&str>,
) -> bool {
    let mut clicked = false;
    let avail = ui.available_rect_before_wrap();
    let center = avail.center();
    let p = ui.painter();
    let icon_rect = Rect::from_center_size(pos2(center.x, center.y - 52.0), Vec2::splat(44.0));
    p.rect_filled(icon_rect, 6.0, theme::FIELD());
    p.rect_stroke(icon_rect, 6.0, egui::Stroke::new(1.0, theme::BORDER()), StrokeKind::Inside);
    icon(p, icon_rect.center(), theme::TEXT2());
    p.text(pos2(center.x, center.y - 14.0), Align2::CENTER_CENTER, title, theme::font_semibold(14.0), theme::TEXT());
    let mut job = LayoutJob::simple(text.to_string(), theme::font(13.0), theme::TEXT2(), 340.0);
    job.halign = egui::Align::Center;
    let galley = p.layout_job(job);
    let text_h = galley.size().y;
    p.galley(pos2(center.x, center.y + 2.0), galley, theme::TEXT2());
    if let Some(label) = action {
        let font = theme::font_semibold(13.0);
        let w = p.layout_no_wrap(label.to_string(), font.clone(), theme::ACCENT_TEXT()).size().x + 28.0;
        let r = Rect::from_center_size(pos2(center.x, center.y + text_h + 30.0), egui::vec2(w, 28.0));
        let resp = ui.interact(r, ui.id().with("empty-action"), Sense::click());
        ui.painter().rect_filled(r, theme::RADIUS, if resp.hovered() { theme::ACCENT_HOVER() } else { theme::ACCENT() });
        ui.painter().text(r.center(), Align2::CENTER_CENTER, label, font, theme::ACCENT_TEXT());
        clicked = resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked();
    }
    clicked
}

/// Shows the pointing-hand cursor while `resp` is hovered (and `enabled`).
/// One place for it, so every clickable icon gets the same cursor.
pub fn hand(resp: &Response, enabled: bool) {
    if enabled && resp.hovered() {
        resp.ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
    }
}

const SUPPRESS_MENU: &str = "suppress-context-menu";

/// Call once at the start of each frame (clears the note left by
/// [`context_menu`] once the right button is up again).
pub fn track_context_menu_clicks(ctx: &egui::Context) {
    let busy = ctx.input(|i| i.pointer.secondary_down() || i.pointer.button_released(egui::PointerButton::Secondary));
    if !busy {
        ctx.data_mut(|d| d.remove::<egui::Id>(egui::Id::new(SUPPRESS_MENU)));
    }
}

/// `resp.context_menu(...)`, except right-clicking a row whose menu is
/// already open just closes it. (Plain egui closes the menu on the press
/// and reopens it on the release, so it flickers.) Right-clicking a
/// different row still opens that row's menu.
pub fn context_menu(resp: &Response, add_contents: impl FnOnce(&mut Ui)) {
    let id = egui::Id::new(SUPPRESS_MENU);
    let pressed_here = resp.hovered()
        && resp.ctx.input(|i| i.pointer.button_pressed(egui::PointerButton::Secondary));
    if pressed_here && resp.context_menu_opened() {
        resp.ctx.data_mut(|d| d.insert_temp(id, resp.id));
    }
    let suppressed = resp.secondary_clicked() && resp.ctx.data(|d| d.get_temp::<egui::Id>(id)) == Some(resp.id);
    if !suppressed {
        resp.context_menu(|ui| {
            roomy_menu(ui);
            add_contents(ui);
        });
    }
}

/// Comfortable row height and padding for a menu's items.
pub fn roomy_menu(ui: &mut Ui) {
    ui.spacing_mut().button_padding = egui::vec2(9.0, 4.0);
    ui.spacing_mut().item_spacing.y = 1.0;
}

/// The look of a dialog in the middle of the window.
pub fn dialog_frame() -> egui::Frame {
    popup_frame(18)
}

/// The look of a panel that pops up next to a button.
pub fn popup_frame(margin: i8) -> egui::Frame {
    egui::Frame::new()
        .fill(theme::POPUP())
        .stroke(Stroke::new(1.0, theme::BORDER()))
        .corner_radius(CornerRadius::same(theme::PANEL_RADIUS))
        .inner_margin(egui::Margin::same(margin))
        .shadow(theme::shadow())
}

/// A small heading, at `left` centered on `y`.
pub fn section_label(p: &Painter, left: f32, y: f32, text: &str) {
    p.text(pos2(left, y), Align2::LEFT_CENTER, text, theme::font(11.5), theme::TEXT3());
}

/// A one-line text box filling `rect`, with room for an icon at the left.
pub fn text_field(ui: &mut Ui, rect: Rect, id: Id, text: &mut String, hint: &str, icon_w: f32) -> Response {
    let focused = ui.ctx().memory(|m| m.has_focus(id));
    let p = ui.painter();
    p.rect_filled(rect, theme::RADIUS, theme::FIELD());
    let line = if focused { theme::ACCENT().gamma_multiply(0.8) } else { theme::BORDER() };
    p.rect_stroke(rect, theme::RADIUS, Stroke::new(1.0, line), StrokeKind::Inside);
    let inner = Rect::from_min_max(pos2(rect.left() + 11.0 + icon_w, rect.top() + 3.0), pos2(rect.right() - 9.0, rect.bottom() - 3.0));
    ui.put(
        inner,
        egui::TextEdit::singleline(text)
            .id(id)
            .frame(egui::Frame::NONE)
            .font(theme::font(12.5))
            .hint_text(egui::RichText::new(hint).color(theme::TEXT3()))
            .vertical_align(egui::Align::Center),
    )
}

/// A thin 0..1 slider with a slim handle. Returns the response, and the new
/// value while it's being clicked or dragged.
pub fn slider(ui: &mut Ui, rect: Rect, id: Id, value: f32, enabled: bool) -> (Response, Option<f32>) {
    let resp = ui.interact(rect, id, if enabled { Sense::click_and_drag() } else { Sense::hover() });
    hand(&resp, enabled);
    let mut value = value.clamp(0.0, 1.0);
    let mut changed = None;
    if enabled && (resp.clicked() || resp.dragged()) {
        if let Some(ptr) = resp.interact_pointer_pos() {
            value = ((ptr.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
            changed = Some(value);
        }
    }
    let t = ui.ctx().animate_bool_with_time(id.with("lit"), enabled && (resp.hovered() || resp.dragged()), 0.10);
    let p = ui.painter();
    let track = Rect::from_center_size(rect.center(), egui::vec2(rect.width(), 3.0));
    p.rect_filled(track, 1.5, theme::ACTIVE());
    if enabled {
        let x = track.left() + track.width() * value;
        p.rect_filled(Rect::from_min_max(track.min, pos2(x, track.max.y)), 1.5, theme::mix(theme::TEXT2(), theme::ACCENT(), t));
        // A slim upright handle.
        let h = Rect::from_center_size(pos2(x, track.center().y), egui::vec2(4.0, 11.0 + 2.0 * t));
        p.rect_filled(h, 1.5, theme::TEXT());
    }
    (resp, changed)
}

/// A bare icon that lights up when hovered.
pub fn icon_button(ui: &mut Ui, r: Rect, id: Id, enabled: bool, draw: impl FnOnce(&Painter, Pos2, Color32)) -> Response {
    let resp = ui.interact(r, id, if enabled { Sense::click() } else { Sense::hover() });
    hand(&resp, enabled);
    let t = ui.ctx().animate_bool_with_time(id.with("lit"), enabled && resp.hovered(), 0.10);
    let p = ui.painter();
    p.rect_filled(r, theme::RADIUS, theme::HOVER().gamma_multiply(t));
    let col = if enabled { theme::mix(theme::TEXT2(), theme::TEXT(), t) } else { theme::TEXT3().gamma_multiply(0.5) };
    draw(p, r.center(), col);
    resp
}

/// A small outlined shortcut label, with its right edge at `right_center`.
pub fn key_badge(p: &Painter, right_center: Pos2, text: &str) {
    let g = p.layout_no_wrap(text.to_string(), theme::font(10.5), theme::TEXT3());
    let size = egui::vec2(g.size().x + 10.0, 17.0);
    let r = Rect::from_min_size(pos2(right_center.x - size.x, right_center.y - size.y / 2.0), size);
    p.rect_stroke(r, 3.0, Stroke::new(1.0, theme::BORDER()), StrokeKind::Inside);
    draw_left(p, r.left() + 5.0, r.center().y, g);
}
