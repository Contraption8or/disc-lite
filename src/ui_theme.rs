//! The palette icon in the folder column: a gallery of themes, and the
//! editor for making your own. While the editor is open the whole app
//! previews the theme live; nothing is kept until Save.

use eframe::egui::{self, Align2, Color32, Id, Mesh, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use crate::app::{DiscApp, PendingConfirm};
use crate::theme::{self, Hex, MAX_COLORS, Palette, ThemeSpec};
use crate::widgets::{self, ButtonKind, Confirm};
use crate::icons;

const TILE: egui::Vec2 = vec2(66.0, 44.0);
const GAP: f32 = 7.0;
const COLUMNS: usize = 5;
const EDITOR_W: f32 = 292.0;

/// Which color the picker is changing.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Target {
    Background(usize),
    Accent,
}

pub struct ThemeEditor {
    pub spec: ThemeSpec,
    /// Editing a theme that's already saved (rather than making one).
    existing: bool,
    target: Target,
    /// The picked color as hue/saturation/value. Kept separately so the hue
    /// isn't forgotten when the color passes through gray or black.
    hsv: [f32; 3],
    hex: String,
    /// The colors from the other side of the Dark/Light switch, so flipping
    /// it back and forth loses nothing.
    other: Option<(Vec<Hex>, Hex)>,
    /// Set while a color is being picked off the screen.
    picking: Option<crossbeam_channel::Receiver<Option<Color32>>>,
}

impl ThemeEditor {
    pub fn new(spec: ThemeSpec, existing: bool) -> Self {
        let mut ed = Self { spec, existing, target: Target::Background(0), hsv: [0.0; 3], hex: String::new(), other: None, picking: None };
        ed.pick(Target::Background(0));
        ed
    }

    fn color(&self) -> Color32 {
        match self.target {
            Target::Background(i) => self.spec.colors[i].0,
            Target::Accent => self.spec.accent.0,
        }
    }

    fn set_color(&mut self, c: Color32) {
        match self.target {
            Target::Background(i) => self.spec.colors[i] = Hex(c),
            Target::Accent => self.spec.accent = Hex(c),
        }
    }

    /// Takes the color the eyedropper came back with, if it has.
    fn take_picked(&mut self) {
        let Some(result) = self.picking.as_ref().map(|rx| rx.try_recv()) else { return };
        if let Ok(Some(c)) = result {
            self.set_color(c);
            self.pick(self.target);
        }
        if !matches!(result, Err(crossbeam_channel::TryRecvError::Empty)) {
            self.picking = None;
        }
    }

    fn pick(&mut self, t: Target) {
        self.target = t;
        self.hsv = theme::to_hsv(self.color());
        self.hex = theme::hex(self.color());
    }

    /// Dark <-> light. The first time over, the colors are adapted: the same
    /// hues as pastels for light, deepened for dark.
    fn set_light(&mut self, light: bool) {
        if self.spec.light == light {
            return;
        }
        let adapt = |c: Hex, s: f32, v: f32| {
            let [h, s0, v0] = theme::to_hsv(c.0);
            Hex(theme::from_hsv([h, (s0 * s).min(1.0), if light { v0.max(v) } else { v0.min(v) }]))
        };
        let adapted = if light {
            let accent = theme::to_hsv(self.spec.accent.0);
            let accent = Hex(theme::from_hsv([accent[0], (accent[1] * 2.2).min(0.8), accent[2].min(0.6)]));
            (self.spec.colors.iter().map(|c| adapt(*c, 0.38, 1.0)).collect(), accent)
        } else {
            let accent = theme::to_hsv(self.spec.accent.0);
            let accent = Hex(theme::from_hsv([accent[0], accent[1] * 0.45, 1.0]));
            (self.spec.colors.iter().map(|c| adapt(*c, 2.6, 0.5)).collect(), accent)
        };
        let next = self.other.take().unwrap_or(adapted);
        self.other = Some((std::mem::replace(&mut self.spec.colors, next.0), self.spec.accent));
        self.spec.accent = next.1;
        self.spec.light = light;
        let last = self.spec.colors.len() - 1;
        self.pick(match self.target {
            Target::Background(i) => Target::Background(i.min(last)),
            t => t,
        });
    }

    /// Adds a color next to the last one, a step around the color wheel.
    fn add_color(&mut self) {
        let last = self.spec.colors.last().map_or(Color32::GRAY, |c| c.0);
        let [h, s, v] = theme::to_hsv(last);
        self.spec.colors.push(Hex(theme::from_hsv([h + 0.12, s.max(0.45), v.max(0.45)])));
        self.pick(Target::Background(self.spec.colors.len() - 1));
    }

    fn remove_color(&mut self) {
        if let Target::Background(i) = self.target {
            if self.spec.colors.len() > 1 {
                self.spec.colors.remove(i);
                self.pick(Target::Background(i.min(self.spec.colors.len() - 1)));
            }
        }
    }
}

/// New random colors that go together: neighboring hues for the gradient
/// and a light accent from across the wheel. `r` returns 0..1.
pub fn surprise(spec: &mut ThemeSpec, mut r: impl FnMut() -> f32) {
    let n = if r() < 0.45 { 2 } else { 3 };
    let start = r();
    let step = (0.08 + 0.12 * r()) * if r() < 0.5 { -1.0 } else { 1.0 };
    let (s, v) = if spec.light { (0.18 + 0.20 * r(), 1.0) } else { (0.60 + 0.30 * r(), 0.35 + 0.15 * r()) };
    // Dark themes run from a deep end to a brighter one.
    let rise = if spec.light { 0.0 } else { 0.14 };
    spec.colors = (0..n).map(|i| Hex(theme::from_hsv([start + step * i as f32, s, v + rise * i as f32]))).collect();
    let across = start + step + 0.38 + 0.24 * r();
    spec.accent = Hex(theme::from_hsv(if spec.light { [across, 0.75, 0.60] } else { [across, 0.25 + 0.25 * r(), 1.0] }));
    spec.angle = [120.0, 135.0, 150.0, 180.0, 215.0][(r() * 5.0) as usize % 5];
    spec.strength = 0.5;
}

/// The icon, and whichever popup it has open.
pub fn show(app: &mut DiscApp, ui: &mut Ui, center: egui::Pos2) {
    let r = Rect::from_center_size(center, vec2(26.0, 26.0));
    let resp = widgets::icon_button(ui, r, Id::new("theme-icon"), true, |p, c, col| {
        icons::palette(p, c, 16.0, if app.theme_menu_open { theme::ACCENT() } else { col })
    })
    .on_hover_text("Themes");
    if resp.clicked() {
        let open = !app.theme_menu_open;
        app.close_popups(ui.ctx());
        app.theme_menu_open = open;
    }
    if !app.theme_menu_open {
        app.theme_menu_rect = None;
        return;
    }

    let ctx = ui.ctx().clone();
    // Escape in a text box only leaves the text box.
    let typing = ctx.memory(|m| m.focused().is_some());
    let editing = app.theme_editor.is_some();
    let area = egui::Area::new(Id::new(("theme-menu", editing)))
        .order(egui::Order::Foreground)
        .pivot(Align2::LEFT_BOTTOM)
        .fixed_pos(pos2(8.0, r.top() - 8.0))
        .show(&ctx, |ui| {
            widgets::popup_frame(14).show(ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                if editing { editor(app, ui) } else { gallery(app, ui) }
            });
        });
    app.theme_menu_rect = Some(area.response.rect);
    if app.confirm.is_some() {
        return; // Clicks and Escape belong to the dialog on top.
    }

    let escape = ctx.input(|i| i.key_pressed(egui::Key::Escape)) && !typing;
    if editing {
        // Stays open on outside clicks, so the app can be tried out in the
        // new colors while editing.
        if escape {
            app.cancel_theme_edit(&ctx);
        }
        return;
    }
    let clicked_outside = ctx.input(|i| i.pointer.any_click())
        && ctx.input(|i| i.pointer.interact_pos()).is_some_and(|pos| !area.response.rect.contains(pos) && !r.contains(pos));
    if clicked_outside || escape {
        app.theme_menu_open = false;
    }
}

// --- Gallery -----------------------------------------------------------------

enum Pick {
    Use(String),
    Edit(ThemeSpec, bool),
    Create,
}

fn gallery(app: &mut DiscApp, ui: &mut Ui) {
    let width = TILE.x * COLUMNS as f32 + GAP * (COLUMNS - 1) as f32;
    ui.set_width(width);
    let mut pick = None;
    let builtins = theme::builtins();
    let (solid, gradient): (Vec<_>, Vec<_>) = builtins.into_iter().partition(|s| s.colors.len() < 2);
    let mine = app.settings.custom_themes.clone();

    heading(ui, "Solid");
    tiles(app, ui, &solid, false, &mut pick);
    ui.add_space(10.0);
    heading(ui, "Gradient");
    tiles(app, ui, &gradient, false, &mut pick);
    ui.add_space(10.0);
    heading(ui, "Your themes");
    // Two rows of your own, then it scrolls.
    let two_rows = (TILE.y + 22.0) * 2.0;
    if mine.len() < COLUMNS * 2 {
        tiles(app, ui, &mine, true, &mut pick);
    } else {
        // The scrollbar goes in the popup's margin, clear of the tiles.
        let mut area = ui.available_rect_before_wrap();
        area.max.x += 10.0;
        let mut wide = ui.new_child(egui::UiBuilder::new().max_rect(area));
        let shown = egui::ScrollArea::vertical().id_salt("my-themes").auto_shrink([false, true]).min_scrolled_height(two_rows).max_height(two_rows).show(&mut wide, |ui| {
            ui.set_width(width);
            ui.add_space(3.0); // room for the ring around the first row
            tiles(app, ui, &mine, true, &mut pick);
        });
        ui.allocate_space(vec2(width, shown.inner_rect.height()));
    }

    match pick {
        Some(Pick::Use(id)) => app.set_theme(ui.ctx(), &id),
        Some(Pick::Edit(spec, existing)) => app.edit_theme(ui.ctx(), spec, existing),
        Some(Pick::Create) => {
            let mut spec = ThemeSpec::default();
            surprise(&mut spec, || app.random());
            app.edit_theme(ui.ctx(), spec, false);
        }
        None => {}
    }
}

fn heading(ui: &mut Ui, text: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::hover());
    widgets::section_label(ui.painter(), r.left() + 1.0, r.top() + 7.0, text);
}

/// A grid of theme tiles. `mine` puts a "New theme" tile first, where it
/// stays in view however many themes there are.
fn tiles(app: &DiscApp, ui: &mut Ui, specs: &[ThemeSpec], mine: bool, pick: &mut Option<Pick>) {
    let count = specs.len() + mine as usize;
    let rows = count.div_ceil(COLUMNS);
    let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), rows as f32 * (TILE.y + 22.0)), Sense::hover());
    let slot = |i: usize| {
        let (row, col) = (i / COLUMNS, i % COLUMNS);
        Rect::from_min_size(area.min + vec2(col as f32 * (TILE.x + GAP), row as f32 * (TILE.y + 22.0)), TILE)
    };
    for (i, s) in specs.iter().enumerate() {
        let r = slot(i + mine as usize);
        let resp = ui.interact(r, Id::new(("theme-tile", &s.id)), Sense::click());
        widgets::hand(&resp, true);
        let current = app.settings.theme == s.id;
        let over = ui.rect_contains_pointer(r);
        preview(ui.painter(), r, &Palette::derive(s));
        // Solid lines, wide enough to cover the preview's rough corners.
        let line = if current {
            Stroke::new(2.0, theme::ACCENT())
        } else {
            Stroke::new(1.5, theme::mix(theme::POPUP(), theme::TEXT(), if over { 0.45 } else { 0.16 }))
        };
        ui.painter().rect_stroke(r.expand(0.5), 5.5, line, StrokeKind::Middle);
        name_under(ui.painter(), r, &s.name, current);
        // Hovering offers to edit it — or, for a built-in, a copy of it.
        let mut edit = false;
        if over {
            let er = Rect::from_min_size(pos2(r.right() - 23.0, r.top() + 3.0), vec2(20.0, 20.0));
            let e = ui.interact(er, Id::new(("theme-tile-edit", &s.id)), Sense::click());
            widgets::hand(&e, true);
            let p = ui.painter();
            p.rect_filled(er, 3.0, Color32::from_black_alpha(if e.hovered() { 220 } else { 150 }));
            icons::pencil(p, er.center(), 13.0, Color32::WHITE);
            edit = e.on_hover_text(if mine { "Edit" } else { "Make your own version" }).clicked();
        }
        if edit {
            let mut copy = s.clone();
            if !mine {
                copy.name = format!("My {}", s.name);
            }
            *pick = Some(Pick::Edit(copy, mine));
        } else if resp.clicked() {
            *pick = Some(Pick::Use(s.id.clone()));
        }
    }
    if mine {
        let r = slot(0);
        let resp = ui.interact(r, Id::new("theme-new"), Sense::click());
        widgets::hand(&resp, true);
        let lit = resp.hovered();
        let p = ui.painter();
        p.rect_filled(r, 5.0, if lit { theme::ACTIVE() } else { theme::FIELD() });
        p.rect_stroke(r, 5.0, Stroke::new(1.0, if lit { theme::TEXT3() } else { theme::BORDER() }), StrokeKind::Outside);
        icons::plus(p, r.center(), 14.0, if lit { theme::TEXT() } else { theme::TEXT2() });
        name_under(p, r, "New theme", false);
        if resp.clicked() {
            *pick = Some(Pick::Create);
        }
    }
}

fn name_under(p: &egui::Painter, r: Rect, name: &str, current: bool) {
    let (font, col) = if current { (theme::font_semibold(11.0), theme::TEXT()) } else { (theme::font(11.0), theme::TEXT2()) };
    let g = widgets::elided(p, name, font, col, r.width());
    p.galley(pos2(r.center().x - g.size().x / 2.0, r.bottom() + 3.0), g, col);
}

/// A tiny picture of the app in a theme.
fn preview(p: &egui::Painter, r: Rect, t: &Palette) {
    t.paint_swatch(p, r, 5.0);
    let card = Rect::from_min_max(r.min + vec2(22.0, 8.0), r.max - vec2(5.0, 12.0));
    p.rect_filled(card, 2.0, t.card);
    for i in 0..3 {
        let y = r.top() + 11.0 + i as f32 * 7.0;
        p.rect_filled(Rect::from_min_size(pos2(r.left() + 6.0, y), vec2(11.0, 2.5)), 1.0, if i == 0 { t.text } else { t.text3 });
    }
    for i in 0..2 {
        let y = card.top() + 8.0 + i as f32 * 10.0;
        p.circle_filled(pos2(card.left() + 8.0, y), 2.5, if i == 0 { t.accent } else { t.text3 });
        p.rect_filled(Rect::from_min_size(pos2(card.left() + 14.0, y - 1.5), vec2(18.0, 2.5)), 1.5, if i == 0 { t.accent } else { t.waveform_preview });
    }
    p.rect_filled(Rect::from_min_size(pos2(r.left() + 6.0, r.bottom() - 7.5), vec2(r.width() - 12.0, 2.5)), 1.0, t.active);
    p.rect_filled(Rect::from_min_size(pos2(r.left() + 6.0, r.bottom() - 7.5), vec2(20.0, 2.5)), 1.0, t.accent);
}

// --- Editor ------------------------------------------------------------------

fn editor(app: &mut DiscApp, ui: &mut Ui) {
    ui.set_width(EDITOR_W);
    let Some(ed) = app.theme_editor.as_mut() else { return };
    let before = ed.spec.clone();
    ed.take_picked();
    let mut reroll = false;
    let line = |ui: &mut Ui, h: f32| ui.allocate_exact_size(vec2(EDITOR_W, h), Sense::hover()).0;

    // Name, and dark or light.
    let r = line(ui, 32.0);
    let seg = Rect::from_min_max(pos2(r.right() - 104.0, r.top()), r.max);
    let name_r = Rect::from_min_max(r.min, pos2(seg.left() - 8.0, r.bottom()));
    widgets::text_field(ui, name_r, Id::new("theme-name"), &mut ed.spec.name, "Theme name", 0.0);
    ui.painter().rect_filled(seg, theme::RADIUS, theme::FIELD());
    for (i, (label, light)) in [("Dark", false), ("Light", true)].into_iter().enumerate() {
        let b = Rect::from_min_size(seg.min + vec2(i as f32 * 52.0, 0.0), vec2(52.0, 32.0)).shrink(3.0);
        let resp = ui.interact(b, Id::new(("theme-mode", light)), Sense::click());
        widgets::hand(&resp, true);
        let on = ed.spec.light == light;
        if on || resp.hovered() {
            ui.painter().rect_filled(b, 3.0, if on { theme::ACTIVE() } else { theme::HOVER() });
        }
        ui.painter().text(b.center(), Align2::CENTER_CENTER, label, theme::font_semibold(12.0), if on { theme::TEXT() } else { theme::TEXT3() });
        if resp.clicked() {
            ed.set_light(light);
        }
    }
    ui.add_space(12.0);

    // The colors: background on the left, accent on the right.
    let r = line(ui, 16.0);
    widgets::section_label(ui.painter(), r.left() + 1.0, r.top() + 6.0, "Background");
    ui.painter().text(pos2(r.right() - 1.0, r.top() + 6.0), Align2::RIGHT_CENTER, "Accent", theme::font(11.5), theme::TEXT3());
    let r = line(ui, 30.0);
    let mut x = r.left() + 2.0;
    let mut choose = None;
    for i in 0..ed.spec.colors.len() {
        let c = Rect::from_min_size(pos2(x, r.top() + 2.0), vec2(26.0, 26.0));
        if swatch(ui, c, ed.spec.colors[i].0, ed.target == Target::Background(i), ("theme-color", i)) {
            choose = Some(Target::Background(i));
        }
        x += 34.0;
    }
    if ed.spec.colors.len() < MAX_COLORS {
        let c = Rect::from_min_size(pos2(x, r.top() + 2.0), vec2(26.0, 26.0));
        let resp = widgets::icon_button(ui, c, Id::new("theme-add-color"), true, |p, c, col| icons::plus(p, c, 11.0, col));
        ui.painter().rect_stroke(c, theme::RADIUS, Stroke::new(1.0, theme::BORDER()), StrokeKind::Inside);
        if resp.on_hover_text("Add a color to make a gradient").clicked() {
            ed.add_color();
        }
    }
    let c = Rect::from_min_size(pos2(r.right() - 28.0, r.top() + 2.0), vec2(26.0, 26.0));
    if swatch(ui, c, ed.spec.accent.0, ed.target == Target::Accent, ("theme-color", usize::MAX)) {
        choose = Some(Target::Accent);
    }
    if let Some(t) = choose {
        ed.pick(t);
    }
    ui.add_space(10.0);

    // Picker: a saturation/brightness square over a hue bar.
    let sq = line(ui, 112.0);
    let mut hsv = ed.hsv;
    let drag = ui.interact(sq, Id::new("theme-sv"), Sense::click_and_drag());
    if let Some(pos) = drag.interact_pointer_pos().filter(|_| drag.dragged() || drag.clicked()) {
        hsv[1] = ((pos.x - sq.left()) / sq.width()).clamp(0.0, 1.0);
        hsv[2] = 1.0 - ((pos.y - sq.top()) / sq.height()).clamp(0.0, 1.0);
    }
    ui.add_space(8.0);
    let bar = line(ui, 14.0);
    let drag = ui.interact(bar, Id::new("theme-hue"), Sense::click_and_drag());
    if let Some(pos) = drag.interact_pointer_pos().filter(|_| drag.dragged() || drag.clicked()) {
        hsv[0] = ((pos.x - bar.left()) / bar.width()).clamp(0.0, 0.999);
    }
    if hsv != ed.hsv {
        ed.hsv = hsv;
        ed.set_color(theme::from_hsv(hsv));
        ed.hex = theme::hex(ed.color());
    }
    paint_picker(ui.painter(), sq, bar, ed.hsv);
    ui.add_space(10.0);

    let r = line(ui, 30.0);
    let hex_r = Rect::from_min_size(r.min, vec2(96.0, 30.0));
    let resp = widgets::text_field(ui, hex_r, Id::new("theme-hex"), &mut ed.hex, "#000000", 0.0);
    if resp.changed() {
        if let Some(c) = theme::parse_hex(&ed.hex) {
            ed.set_color(c);
            ed.hsv = theme::to_hsv(c);
        }
    } else if resp.lost_focus() {
        ed.hex = theme::hex(ed.color());
    }
    let dr = Rect::from_min_size(pos2(hex_r.right() + 6.0, r.top()), vec2(30.0, 30.0));
    let busy = ed.picking.is_some();
    let resp = widgets::icon_button(ui, dr, Id::new("theme-eyedropper"), !busy, |p, c, col| icons::eyedropper(p, c, 16.0, col));
    ui.painter().rect_stroke(dr, theme::RADIUS, Stroke::new(1.0, theme::BORDER()), StrokeKind::Inside);
    if resp.on_hover_text("Pick a color from anywhere on your screen").clicked() {
        ed.picking = Some(crate::eyedropper::start(ui.ctx()));
    }
    let mut right = ui.new_child(egui::UiBuilder::new().max_rect(r).layout(egui::Layout::right_to_left(egui::Align::Center)));
    if matches!(ed.target, Target::Background(_)) && ed.spec.colors.len() > 1 && widgets::button(&mut right, "Remove color", ButtonKind::Ghost, true, None).clicked() {
        ed.remove_color();
    }
    ui.add_space(8.0);

    // Direction (gradients only) and strength.
    let labeled = |ui: &mut Ui, id: &str, label: &str, value: f32, shown: String, enabled: bool| {
        let r = line(ui, 24.0);
        let p = ui.painter();
        p.text(pos2(r.left() + 1.0, r.center().y), Align2::LEFT_CENTER, label, theme::font(12.5), if enabled { theme::TEXT2() } else { theme::TEXT3() });
        p.text(pos2(r.right() - 1.0, r.center().y), Align2::RIGHT_CENTER, shown, theme::font(12.0), theme::TEXT3());
        let s = Rect::from_min_max(pos2(r.left() + 96.0, r.top() + 3.0), pos2(r.right() - 46.0, r.bottom() - 3.0));
        widgets::slider(ui, s, Id::new(id), value, enabled).1
    };
    let gradient = ed.spec.colors.len() > 1;
    let shown = if gradient { format!("{:.0}\u{b0}", ed.spec.angle) } else { "\u{2013}".into() };
    if let Some(v) = labeled(ui, "theme-angle", "Direction", ed.spec.angle / 360.0, shown, gradient) {
        // Snaps to every 5 degrees.
        ed.spec.angle = (v * 72.0).round() * 5.0;
    }
    let shown = format!("{:.0}%", ed.spec.strength * 100.0);
    if let Some(v) = labeled(ui, "theme-strength", "Color strength", ed.spec.strength, shown, true) {
        ed.spec.strength = (v * 100.0).round() / 100.0;
    }
    ui.add_space(12.0);

    let r = line(ui, 32.0);
    let mut left = ui.new_child(egui::UiBuilder::new().max_rect(r).layout(egui::Layout::left_to_right(egui::Align::Center)));
    left.spacing_mut().item_spacing.x = 2.0;
    if widgets::button(&mut left, "Surprise me", ButtonKind::Secondary, true, Some(&|p, c, col| icons::sparkle(p, c, 14.0, col)))
        .on_hover_text("Random colors that go together")
        .clicked()
    {
        reroll = true;
    }
    let mut delete = false;
    if ed.existing {
        let (tr, _) = left.allocate_exact_size(vec2(32.0, 32.0), Sense::hover());
        delete = widgets::icon_button(&mut left, tr, Id::new("theme-delete"), true, |p, c, col| icons::trash(p, c, 16.0, col))
            .on_hover_text("Delete this theme")
            .clicked();
    }
    let mut right = ui.new_child(egui::UiBuilder::new().max_rect(r).layout(egui::Layout::right_to_left(egui::Align::Center)));
    right.spacing_mut().item_spacing.x = 2.0;
    let save = widgets::button(&mut right, "Save", ButtonKind::Primary, true, None).clicked();
    let cancel = widgets::button(&mut right, "Cancel", ButtonKind::Ghost, true, None).clicked();

    // --- Apply ---
    let ctx = ui.ctx().clone();
    if save {
        app.save_theme_edit(&ctx);
    } else if cancel {
        app.cancel_theme_edit(&ctx);
    } else if delete {
        let spec = &app.theme_editor.as_ref().unwrap().spec;
        app.confirm = Some((
            Confirm {
                title: format!("Delete \"{}\"?", spec.name),
                message: "This theme will be gone for good.".into(),
                confirm_label: "Delete".into(),
                danger: true,
            },
            PendingConfirm::DeleteTheme(spec.id.clone()),
        ));
    } else {
        if reroll {
            let mut spec = app.theme_editor.as_ref().unwrap().spec.clone();
            surprise(&mut spec, || app.random());
            let ed = app.theme_editor.as_mut().unwrap();
            ed.spec = spec;
            ed.other = None;
            ed.pick(Target::Background(0));
        }
        let ed = app.theme_editor.as_ref().unwrap();
        if ed.spec != before {
            theme::apply(&ctx, &ed.spec);
        }
    }
}

/// A color to click; ringed while it's the one being edited.
fn swatch(ui: &mut Ui, r: Rect, c: Color32, on: bool, id: (&str, usize)) -> bool {
    let resp = ui.interact(r, Id::new(id), Sense::click());
    widgets::hand(&resp, true);
    let p = ui.painter();
    p.rect_filled(r, theme::RADIUS, c);
    p.rect_stroke(r, theme::RADIUS, Stroke::new(1.0, theme::BORDER()), StrokeKind::Inside);
    if on {
        p.rect_stroke(r.expand(2.0), 6.0, Stroke::new(1.5, theme::TEXT()), StrokeKind::Middle);
    }
    resp.clicked()
}

fn paint_picker(p: &egui::Painter, sq: Rect, bar: Rect, hsv: [f32; 3]) {
    const N: u32 = 16;
    let mut m = Mesh::default();
    for y in 0..=N {
        for x in 0..=N {
            let (s, v) = (x as f32 / N as f32, 1.0 - y as f32 / N as f32);
            m.colored_vertex(sq.lerp_inside(vec2(s, 1.0 - v)), theme::from_hsv([hsv[0], s, v]));
            if x > 0 && y > 0 {
                let i = y * (N + 1) + x;
                m.add_triangle(i - N - 2, i - N - 1, i - 1);
                m.add_triangle(i - N - 1, i, i - 1);
            }
        }
    }
    const HUES: u32 = 36;
    let first = m.vertices.len() as u32;
    for x in 0..=HUES {
        let t = x as f32 / HUES as f32;
        let c = theme::from_hsv([t, 1.0, 1.0]);
        m.colored_vertex(bar.lerp_inside(vec2(t, 0.0)), c);
        m.colored_vertex(bar.lerp_inside(vec2(t, 1.0)), c);
        if x > 0 {
            let i = first + x * 2;
            m.add_triangle(i - 2, i, i - 1);
            m.add_triangle(i, i + 1, i - 1);
        }
    }
    p.add(egui::Shape::mesh(m));
    for r in [sq, bar] {
        // Round the mesh's square corners off with the popup's own color.
        p.rect_stroke(r, 4.0, Stroke::new(3.0, theme::POPUP()), StrokeKind::Outside);
        p.rect_stroke(r, 4.0, Stroke::new(1.0, theme::BORDER()), StrokeKind::Inside);
    }
    let knob = |c: egui::Pos2, col: Color32| {
        p.circle(c, 6.5, col, Stroke::new(2.0, Color32::WHITE));
        p.circle_stroke(c, 7.8, Stroke::new(1.0, Color32::from_black_alpha(110)));
    };
    knob(sq.lerp_inside(vec2(hsv[1], 1.0 - hsv[2])), theme::from_hsv(hsv));
    knob(bar.lerp_inside(vec2(hsv[0], 0.5)), theme::from_hsv([hsv[0], 1.0, 1.0]));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editor_colors() {
        let mut ed = ThemeEditor::new(ThemeSpec::default(), false);
        ed.remove_color(); // the only one: stays
        assert_eq!(ed.spec.colors.len(), 1);
        ed.add_color();
        ed.add_color();
        assert_eq!(ed.target, Target::Background(2));
        ed.set_color(Color32::RED);
        assert_eq!(ed.spec.colors[2].0, Color32::RED);
        ed.remove_color();
        assert_eq!((ed.spec.colors.len(), ed.target), (2, Target::Background(1)));
        ed.pick(Target::Accent);
        ed.remove_color(); // not a background color: nothing happens
        assert_eq!(ed.spec.colors.len(), 2);

        // The eyedropper fills in whichever color is being edited.
        let (tx, rx) = crossbeam_channel::bounded(1);
        ed.picking = Some(rx);
        ed.take_picked();
        assert!(ed.picking.is_some());
        tx.send(Some(Color32::from_rgb(1, 2, 3))).unwrap();
        ed.take_picked();
        assert_eq!((ed.spec.accent.0, ed.hex.as_str(), ed.picking.is_none()), (Color32::from_rgb(1, 2, 3), "#010203", true));

        // Dark to light and back: exactly what it was.
        let dark = ed.spec.clone();
        ed.set_light(true);
        assert!(ed.spec.light && ed.spec.colors != dark.colors);
        ed.set_light(false);
        assert_eq!(ed.spec, dark);
    }

    #[test]
    fn surprise_makes_a_gradient() {
        let mut x = 7u32;
        let mut r = || {
            x = x.wrapping_mul(1664525).wrapping_add(1013904223);
            x as f32 / (u32::MAX as f32 + 1.0)
        };
        for light in [false, true] {
            for _ in 0..50 {
                let mut s = ThemeSpec { light, ..Default::default() };
                surprise(&mut s, &mut r);
                assert!((2..=3).contains(&s.colors.len()));
                assert_ne!(s.colors[0], s.colors[1]);
                assert_eq!(s.light, light);
            }
        }
    }
}
