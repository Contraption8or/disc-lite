//! Themes, and Segoe UI (Windows' own UI font) with egui's built-in fonts
//! kept as fallbacks.
//!
//! A theme is a small recipe ([`ThemeSpec`]): one to five background colors
//! (two or more make a gradient), a direction, a strength, an accent, and
//! dark or light. Every color in the app is worked out from that by
//! [`Palette::derive`], which also guarantees readable text whatever colors
//! were picked. The background is painted once behind the whole window;
//! everything on top (track list, hovers, borders) is a see-through layer,
//! which is what lets a gradient run through the entire app.
//!
//! Colors are looked up through the functions below (`theme::TEXT()` etc.)
//! rather than constants, so switching themes takes effect on the very next
//! frame without restarting.

#![allow(non_snake_case)]

use std::cell::Cell;
use std::sync::Arc;

use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Mesh, Painter, Pos2, Rect, Stroke, Vec2, pos2, vec2};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

pub const MAX_COLORS: usize = 5;

/// Corner radius of controls and rows; panels and popups get a little more.
pub const RADIUS: f32 = 4.0;
pub const PANEL_RADIUS: u8 = 7;

/// A color saved as "#rrggbb".
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hex(pub Color32);

impl Serialize for Hex {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&hex(self.0))
    }
}

impl<'de> Deserialize<'de> for Hex {
    /// Nonsense becomes gray instead of an error: an error here would make
    /// the whole settings file unreadable.
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let v = serde_json::Value::deserialize(d)?;
        Ok(Hex(v.as_str().and_then(parse_hex).unwrap_or(Color32::from_gray(0x40))))
    }
}

pub fn hex(c: Color32) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
}

/// "#1a2b3c", "1a2b3c" or "#abc".
pub fn parse_hex(s: &str) -> Option<Color32> {
    let s = s.trim().trim_start_matches('#');
    if !s.is_ascii() {
        return None;
    }
    let long = match s.len() {
        6 => s.to_string(),
        3 => s.chars().flat_map(|c| [c, c]).collect(),
        _ => return None,
    };
    u32::from_str_radix(&long, 16).ok().map(rgb)
}

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

/// The recipe for a theme: what the theme editor edits and settings store.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ThemeSpec {
    pub id: String,
    pub name: String,
    pub light: bool,
    /// Background colors in order; two or more make a gradient.
    pub colors: Vec<Hex>,
    /// Gradient direction in degrees, like CSS: 180 = top to bottom.
    pub angle: f32,
    /// 0..1: how much of the picked colors' brightness is let through.
    pub strength: f32,
    pub accent: Hex,
}

impl Default for ThemeSpec {
    fn default() -> Self {
        spec("", "My theme", false, &[0x101010], 135.0, 0.5, 0xffffff)
    }
}

fn spec(id: &str, name: &str, light: bool, colors: &[u32], angle: f32, strength: f32, accent: u32) -> ThemeSpec {
    ThemeSpec {
        id: id.into(),
        name: name.into(),
        light,
        colors: colors.iter().map(|c| Hex(rgb(*c))).collect(),
        angle,
        strength,
        accent: Hex(rgb(accent)),
    }
}

/// The themes that come with Disc: solid ones first, then gradients.
pub fn builtins() -> Vec<ThemeSpec> {
    vec![
        spec("mono", "Mono", false, &[0x111111], 135.0, 0.5, 0xffffff),
        // Dusky wine with a peach accent.
        // Near-black with a cool cast and a soft pink accent.
        spec("ink", "Ink", false, &[0x191822], 135.0, 0.5, 0xf0b9b9),
        spec("plum", "Plum", false, &[0x2a1a21], 135.0, 0.5, 0xf2cdb9),
        spec("slate", "Slate", false, &[0x1b212b], 135.0, 0.5, 0x93b9ff),
        spec("paper", "Paper", true, &[0xefece6], 135.0, 0.5, 0xb1502a),
        spec("ember", "Ember", false, &[0x4a1a33, 0x93372a, 0xd08a35], 150.0, 0.55, 0xffc48a),
        spec("tidepool", "Tidepool", false, &[0x155a86, 0x0f7480, 0x35a585], 135.0, 0.5, 0x8ff0d2),
        spec("northlight", "Northlight", false, &[0x12584d, 0x2d4f8f, 0x7a3fa8], 120.0, 0.55, 0xa9f0c8),
        spec("velvet", "Velvet", false, &[0x35206b, 0xa02f74], 140.0, 0.55, 0xffb3dc),
        spec("canopy", "Canopy", false, &[0x14392c, 0x66802c], 160.0, 0.5, 0xd8ee8f),
        spec("undertow", "Undertow", false, &[0x232b66, 0x2f4d96, 0x5c78c4], 180.0, 0.5, 0xa8c4ff),
        spec("apricot", "Apricot", true, &[0xffcfa6, 0xffb3c4, 0xd9bcff], 135.0, 0.5, 0xb93a66),
        spec("glacier", "Glacier", true, &[0xb5dcff, 0xbdf2df], 135.0, 0.5, 0x1f6f8b),
    ]
}

// --- Color math ------------------------------------------------------------

fn to_linear(c: Color32) -> [f32; 3] {
    [c.r(), c.g(), c.b()].map(|v| {
        let v = v as f32 / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    })
}

fn from_linear(c: [f32; 3]) -> Color32 {
    let [r, g, b] = c.map(|v| {
        let v = v.clamp(0.0, 1.0);
        let v = if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
        (v * 255.0).round() as u8
    });
    Color32::from_rgb(r, g, b)
}

fn luminance(c: Color32) -> f32 {
    let [r, g, b] = to_linear(c);
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// WCAG contrast ratio between two solid colors: 1 (same) to 21.
pub fn contrast(a: Color32, b: Color32) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// Plain blend of two solid colors.
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t.clamp(0.0, 1.0)).round() as u8;
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

/// Blend through OKLab, so a gradient between two hues stays colorful in
/// the middle instead of going gray.
fn mix_oklab(a: Color32, b: Color32, t: f32) -> Color32 {
    fn to(c: Color32) -> [f32; 3] {
        let [r, g, b] = to_linear(c);
        let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
        let m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
        let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();
        [
            0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s,
            1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s,
            0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s,
        ]
    }
    let (a, b) = (to(a), to(b));
    let [l, x, y] = std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t);
    let l_ = (l + 0.3963377774 * x + 0.2158037573 * y).powi(3);
    let m_ = (l - 0.1055613458 * x - 0.0638541728 * y).powi(3);
    let s_ = (l - 0.0894841775 * x - 1.2914855480 * y).powi(3);
    from_linear([
        4.0767416621 * l_ - 3.3077115913 * m_ + 0.2309699292 * s_,
        -1.2684380046 * l_ + 2.6097574011 * m_ - 0.3413193965 * s_,
        -0.0041960863 * l_ - 0.7034186147 * m_ + 1.7076147010 * s_,
    ])
}

/// `c` at the given opacity.
fn alpha(c: Color32, a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (a * 255.0).round() as u8)
}

/// A see-through color laid over a solid one.
fn over(top: Color32, under: Color32) -> Color32 {
    let k = 1.0 - top.a() as f32 / 255.0;
    let m = |t: u8, u: u8| (t as f32 + u as f32 * k).round().min(255.0) as u8;
    Color32::from_rgb(m(top.r(), under.r()), m(top.g(), under.g()), m(top.b(), under.b()))
}

/// Moves `c` toward `toward` until it stands out enough from every `bgs`.
fn readable(mut c: Color32, bgs: &[Color32], min: f32, toward: Color32) -> Color32 {
    for _ in 0..40 {
        if bgs.iter().all(|b| contrast(c, *b) >= min) {
            return c;
        }
        c = mix(c, toward, 0.08);
    }
    toward
}

/// Hue, saturation, value (each 0..1) of a color as people see it on
/// screen, for the color picker.
pub fn to_hsv(c: Color32) -> [f32; 3] {
    let [r, g, b] = [c.r(), c.g(), c.b()].map(|v| v as f32 / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let d = max - min;
    let h = if d == 0.0 {
        0.0
    } else if max == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    [h / 6.0, if max == 0.0 { 0.0 } else { d / max }, max]
}

pub fn from_hsv([h, s, v]: [f32; 3]) -> Color32 {
    let f = |n: f32| {
        let k = (n + h.rem_euclid(1.0) * 6.0) % 6.0;
        ((v - v * s * k.min(4.0 - k).clamp(0.0, 1.0)) * 255.0).round() as u8
    };
    Color32::from_rgb(f(5.0), f(3.0), f(1.0))
}

// --- Palette ---------------------------------------------------------------

/// Every color the app draws with. Surfaces (`card`, `field`, `hover`...)
/// are see-through layers over the backdrop; text and `popup` are solid.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub light: bool,
    /// The backdrop's colors, already toned down to sit behind text.
    stops: [Color32; MAX_COLORS],
    n: usize,
    angle: f32,
    pub card: Color32,
    pub popup: Color32,
    pub field: Color32,
    pub hover: Color32,
    pub active: Color32,
    pub border: Color32,
    pub guide: Color32,
    pub dots: Color32,
    pub text: Color32,
    pub text2: Color32,
    pub text3: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub accent_text: Color32,
    pub waveform: Color32,
    pub waveform_hover: Color32,
    pub waveform_preview: Color32,
    pub waveform_base: Color32,
    pub danger: Color32,
}

impl Palette {
    pub fn derive(s: &ThemeSpec) -> Self {
        let light = s.light;
        let strength = s.strength.clamp(0.0, 1.0);
        let mut picked: Vec<Color32> = s.colors.iter().take(MAX_COLORS).map(|c| c.0).collect();
        if picked.is_empty() {
            picked.push(rgb(0x111111));
        }
        // Tone the colors to a brightness text can sit on. All of them
        // move by the same amount, so the gradient keeps its light and dark
        // ends instead of flattening out.
        let lums: Vec<f32> = picked.iter().map(|c| luminance(*c)).collect();
        if light {
            let floor = 0.92 - 0.38 * strength;
            let min = lums.iter().copied().fold(1.0, f32::min);
            let t = if min < floor { (floor - min) / (1.0 - min) } else { 0.0 };
            for c in &mut picked {
                *c = from_linear(to_linear(*c).map(|v| v + (1.0 - v) * t));
            }
        } else {
            let cap = 0.006 + 0.068 * strength;
            let max = lums.iter().copied().fold(0.0, f32::max);
            let k = if max > cap { cap / max } else { 1.0 };
            for c in &mut picked {
                *c = from_linear(to_linear(*c).map(|v| v * k));
            }
        }
        let n = picked.len();
        let mut stops = [picked[n - 1]; MAX_COLORS];
        stops[..n].copy_from_slice(&picked);

        let accent0 = s.accent.0;
        // "Ink": what layers and text are made of — white or black with a
        // hint of the accent.
        let (pole, away) = if light { (Color32::BLACK, Color32::WHITE) } else { (Color32::WHITE, Color32::BLACK) };
        let ink = mix(pole, accent0, 0.12);
        let layer = |dark_a: f32, light_a: f32| alpha(ink, if light { light_a } else { dark_a });
        let hover = layer(0.07, 0.055);
        let active = layer(0.12, 0.095);

        let mut mean = [0.0; 3];
        for c in &picked {
            let l = to_linear(*c);
            for i in 0..3 {
                mean[i] += l[i] / n as f32;
            }
        }
        let mean = from_linear(mean);
        let popup = if light { mix(mean, Color32::WHITE, 0.72) } else { mix(mix(mean, Color32::BLACK, 0.25), ink, 0.07) };

        // The hardest places to read: a highlighted row on the backdrop's
        // most text-like end, and a highlighted menu item.
        let mut bgs: Vec<Color32> = picked.iter().map(|c| over(active, *c)).collect();
        bgs.push(over(active, popup));
        let text = readable(ink, &bgs, 7.0, pole);
        let text2 = readable(mix(ink, mean, 0.32), &bgs, 5.5, pole);
        let text3 = readable(mix(ink, mean, 0.52), &bgs, 4.0, pole);
        let accent = readable(accent0, &bgs, 3.0, pole);
        // A hint of the accent in dark button text, where there's room for it.
        let dark_ink = mix(Color32::BLACK, accent, 0.10);
        let accent_text = if contrast(dark_ink, accent) >= 5.0 {
            dark_ink
        } else if contrast(Color32::BLACK, accent) >= contrast(Color32::WHITE, accent) {
            Color32::BLACK
        } else {
            Color32::WHITE
        };
        let wave = mix(ink, accent, 0.5);
        let wave_a = |dark_a: f32, light_a: f32| alpha(wave, if light { light_a } else { dark_a });

        Self {
            light,
            stops,
            n,
            angle: if s.angle.is_finite() { s.angle } else { 135.0 },
            card: alpha(away, if light { 0.50 } else { 0.42 }),
            popup,
            field: layer(0.06, 0.05),
            hover,
            active,
            border: layer(0.12, 0.13),
            guide: layer(0.07, 0.08),
            dots: layer(0.17, 0.22),
            text,
            text2,
            text3,
            accent,
            accent_hover: mix(accent, mean, 0.14),
            accent_text,
            waveform: wave_a(0.24, 0.30),
            waveform_hover: wave_a(0.34, 0.42),
            waveform_preview: wave_a(0.60, 0.65),
            waveform_base: wave_a(0.14, 0.16),
            danger: readable(if light { rgb(0xb3261e) } else { rgb(0xf07171) }, &bgs, 4.5, pole),
        }
    }

    /// The backdrop's color at `t` (0..1) along the gradient.
    fn at(&self, t: f32) -> Color32 {
        if self.n < 2 {
            return self.stops[0];
        }
        let x = t.clamp(0.0, 1.0) * (self.n - 1) as f32;
        let i = (x.floor() as usize).min(self.n - 2);
        mix_oklab(self.stops[i], self.stops[i + 1], x - i as f32)
    }

    /// Which way the gradient runs across `r`, and how far (as CSS does it:
    /// the corners get the end colors).
    fn axis(&self, r: Rect) -> (Vec2, f32) {
        let a = self.angle.to_radians();
        let d = vec2(a.sin(), -a.cos());
        (d, (r.width() * d.x.abs() + r.height() * d.y.abs()).max(1.0))
    }

    fn at_pos(&self, r: Rect, pos: Pos2) -> Color32 {
        let (d, len) = self.axis(r);
        self.at((pos - r.center()).dot(d) / len + 0.5)
    }

    /// The backdrop's color where the window's own frame touches it.
    pub fn top_edge(&self) -> Color32 {
        self.at_pos(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 800.0)), pos2(640.0, 0.0))
    }

    /// Fills `r` with the backdrop.
    pub fn paint_backdrop(&self, p: &Painter, r: Rect) {
        if self.n < 2 {
            p.rect_filled(r, 0.0, self.stops[0]);
            return;
        }
        let (d, len) = self.axis(r);
        let across = d.rot90() * (r.width() + r.height());
        let steps = (self.n - 1) * 12;
        let mut m = Mesh::default();
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            // The outer bands reach past the corners, so rounding can't
            // leave an unpainted sliver.
            let reach = if i == 0 { -4.0 } else if i == steps { 4.0 } else { 0.0 };
            let c = r.center() + d * ((t - 0.5) * len + reach);
            let col = self.at(t);
            m.colored_vertex(c - across, col);
            m.colored_vertex(c + across, col);
            if i > 0 {
                let v = i as u32 * 2;
                m.add_triangle(v - 2, v - 1, v);
                m.add_triangle(v - 1, v + 1, v);
            }
        }
        p.with_clip_rect(r.intersect(p.clip_rect())).add(egui::Shape::mesh(m));
    }

    /// Fills `r`, with rounded corners, with a miniature of the backdrop.
    pub fn paint_swatch(&self, p: &Painter, r: Rect, radius: f32) {
        if self.n < 2 {
            p.rect_filled(r, radius, self.stops[0]);
            return;
        }
        const ROWS: u32 = 10;
        let mut xs: Vec<f32> = (0..=20).map(|i| r.left() + r.width() * i as f32 / 20.0).collect();
        // Extra columns through the rounded ends.
        for i in 0..8 {
            let x = radius * (1.0 - (i as f32 / 8.0 * std::f32::consts::FRAC_PI_2).cos());
            xs.push(r.left() + x);
            xs.push(r.right() - x);
        }
        xs.sort_by(f32::total_cmp);
        let mut m = Mesh::default();
        for (i, x) in xs.iter().enumerate() {
            let into = (radius - (x - r.left()).min(r.right() - x)).max(0.0);
            let cut = radius - (radius * radius - into * into).max(0.0).sqrt();
            for row in 0..=ROWS {
                let y = r.top() + cut + (r.height() - cut * 2.0) * row as f32 / ROWS as f32;
                m.colored_vertex(pos2(*x, y), self.at_pos(r, pos2(*x, y)));
                if i > 0 && row > 0 {
                    let (b, a) = (i as u32 * (ROWS + 1) + row, (i as u32 - 1) * (ROWS + 1) + row);
                    m.add_triangle(a - 1, b - 1, a);
                    m.add_triangle(b - 1, b, a);
                }
            }
        }
        p.add(egui::Shape::mesh(m));
    }
}

thread_local! {
    /// Drawing only ever happens on the main thread.
    static CURRENT: Cell<Palette> = Cell::new(Palette::derive(&ThemeSpec::default()));
}

pub fn current() -> Palette {
    CURRENT.get()
}

/// The see-through panel the track list sits on.
pub fn CARD() -> Color32 { current().card }
/// Solid: menus, dialogs, the theme editor.
pub fn POPUP() -> Color32 { current().popup }
/// Text boxes and slider tracks.
pub fn FIELD() -> Color32 { current().field }
pub fn HOVER() -> Color32 { current().hover }
pub fn ACTIVE() -> Color32 { current().active }
pub fn BORDER() -> Color32 { current().border }
pub fn GUIDE() -> Color32 { current().guide }
/// The dot pattern behind the track list.
pub fn DOTS() -> Color32 { current().dots }
pub fn TEXT() -> Color32 { current().text }
pub fn TEXT2() -> Color32 { current().text2 }
pub fn TEXT3() -> Color32 { current().text3 }
pub fn ACCENT() -> Color32 { current().accent }
pub fn ACCENT_HOVER() -> Color32 { current().accent_hover }
pub fn ACCENT_TEXT() -> Color32 { current().accent_text }
pub fn WAVEFORM() -> Color32 { current().waveform }
pub fn WAVEFORM_HOVER() -> Color32 { current().waveform_hover }
pub fn WAVEFORM_PREVIEW() -> Color32 { current().waveform_preview }
pub fn WAVEFORM_BASE() -> Color32 { current().waveform_base }
pub fn DANGER() -> Color32 { current().danger }

pub const SEMIBOLD: &str = "semibold";

pub fn font(size: f32) -> FontId {
    FontId::proportional(size)
}

pub fn font_semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(SEMIBOLD.into()))
}

fn load_system_font(name: &str) -> Option<Vec<u8>> {
    let dir = std::env::var_os("WINDIR").map(std::path::PathBuf::from)?.join("Fonts");
    std::fs::read(dir.join(name)).ok()
}

/// Loads the fonts. Called once at startup.
pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let fallbacks = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();

    if let Some(bytes) = load_system_font("segoeui.ttf") {
        fonts.font_data.insert("segoe".into(), Arc::new(FontData::from_owned(bytes)));
        fonts.families.entry(FontFamily::Proportional).or_default().insert(0, "segoe".into());
    }
    let mut semibold = fallbacks.clone();
    if let Some(bytes) = load_system_font("seguisb.ttf") {
        fonts.font_data.insert("segoe-sb".into(), Arc::new(FontData::from_owned(bytes)));
        semibold.insert(0, "segoe-sb".into());
    } else if fonts.font_data.contains_key("segoe") {
        semibold.insert(0, "segoe".into());
    }
    fonts.families.insert(FontFamily::Name(SEMIBOLD.into()), semibold);
    ctx.set_fonts(fonts);
}

/// Switches the palette and restyles egui's own widgets (menus, text
/// boxes, tooltips, scrollbars) to match.
pub fn apply(ctx: &egui::Context, spec: &ThemeSpec) {
    let t = Palette::derive(spec);
    CURRENT.set(t);
    ctx.all_styles_mut(|style| {
        let v = &mut style.visuals;
        v.dark_mode = !t.light;
        // Dark-on-light text is smoothed differently from light-on-dark.
        v.text_options = if t.light { egui::Visuals::light() } else { egui::Visuals::dark() }.text_options;
        v.panel_fill = t.top_edge();
        v.window_fill = t.popup;
        v.extreme_bg_color = over(t.field, t.popup);
        v.faint_bg_color = t.field;
        v.override_text_color = Some(t.text);
        v.window_stroke = Stroke::new(1.0, over(t.border, t.popup));
        v.menu_corner_radius = CornerRadius::same(PANEL_RADIUS);
        v.selection.bg_fill = t.accent.gamma_multiply(0.35);
        v.selection.stroke = Stroke::new(1.0, t.accent);
        v.text_cursor.stroke = Stroke::new(1.5, t.accent);
        for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
            w.corner_radius = CornerRadius::same(4);
            w.expansion = 0.0;
        }
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, t.border);
        v.widgets.inactive.bg_fill = t.field;
        v.widgets.inactive.weak_bg_fill = t.field;
        v.widgets.inactive.bg_stroke = Stroke::new(1.0, t.border);
        v.widgets.hovered.bg_fill = t.hover;
        v.widgets.hovered.weak_bg_fill = t.hover;
        v.widgets.hovered.bg_stroke = Stroke::new(1.0, t.border);
        v.widgets.active.bg_fill = t.active;
        v.widgets.active.weak_bg_fill = t.active;
        v.widgets.active.bg_stroke = Stroke::new(1.0, t.border);
        v.popup_shadow = shadow();
        // Thin scrollbars that float over content and only show up when needed.
        style.spacing.scroll = egui::style::ScrollStyle::thin();
        style.spacing.scroll.bar_width = 6.0;
        style.spacing.scroll.floating_allocated_width = 0.0;
        style.spacing.item_spacing = egui::vec2(6.0, 4.0);
        style.spacing.button_padding = egui::vec2(10.0, 4.0);
        style.interaction.tooltip_delay = 0.6;
    });
    ctx.request_repaint();
}

/// The soft shadow under menus and dialogs.
pub fn shadow() -> egui::Shadow {
    egui::Shadow { offset: [0, 4], blur: 16, spread: 0, color: Color32::from_black_alpha(if current().light { 50 } else { 130 }) }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Text on every surface it can land on, for a theme.
    fn check(s: &ThemeSpec) {
        let p = Palette::derive(s);
        for i in 0..=20 {
            let back = p.at(i as f32 / 20.0);
            for under in [back, over(p.card, back), p.popup] {
                for bg in [under, over(p.hover, under), over(p.active, under)] {
                    let c = |c| contrast(c, bg);
                    assert!(c(p.text) >= 6.0, "{} text {:.1} on {}", s.name, c(p.text), hex(bg));
                    assert!(c(p.text2) >= 5.0, "{} text2 {:.1} on {}", s.name, c(p.text2), hex(bg));
                    assert!(c(p.text3) >= 3.6, "{} text3 {:.1} on {}", s.name, c(p.text3), hex(bg));
                    assert!(c(p.accent) >= 2.8, "{} accent {:.1} on {}", s.name, c(p.accent), hex(bg));
                }
            }
        }
        assert!(contrast(p.accent_text, p.accent) >= 4.5, "{} button text", s.name);
    }

    #[test]
    fn built_in_themes_are_readable() {
        let all = builtins();
        for s in &all {
            check(s);
        }
        let ids: std::collections::HashSet<_> = all.iter().map(|s| &s.id).collect();
        assert_eq!(ids.len(), all.len());
    }

    /// Whatever someone picks in the editor, they can still read the app.
    #[test]
    fn any_custom_theme_is_readable() {
        let extremes = [0x000000, 0xffffff, 0xff0000, 0x00ff00, 0x0000ff, 0xffff00, 0xff00ff, 0x808080];
        for light in [false, true] {
            for strength in [0.0, 0.5, 1.0] {
                for a in extremes {
                    for b in extremes {
                        check(&spec("x", &format!("{a:06x}-{b:06x} {light} {strength}"), light, &[a, b], 90.0, strength, b));
                    }
                }
            }
        }
    }

    #[test]
    fn hex_and_hsv_round_trip() {
        for c in [0x000000, 0xffffff, 0x1a2b3c, 0xff8800, 0x00ff7f, 0x9f12fe] {
            assert_eq!(parse_hex(&hex(rgb(c))), Some(rgb(c)));
            assert_eq!(from_hsv(to_hsv(rgb(c))), rgb(c));
        }
        assert_eq!(parse_hex("abc"), Some(rgb(0xaabbcc)));
        assert_eq!(parse_hex("#12345"), None);
        assert_eq!(parse_hex("zzzzzz"), None);
        assert_eq!(parse_hex("éé"), None);
    }

    /// A theme survives saving, and a mangled one can't take the rest of
    /// the settings file down with it.
    #[test]
    fn saved_themes_load_back() {
        let s = builtins().pop().unwrap();
        let json = serde_json::to_string(&s).unwrap();
        assert_eq!(serde_json::from_str::<ThemeSpec>(&json).unwrap(), s);
        let bad: ThemeSpec = serde_json::from_str(r#"{"id":"x","colors":["nope",7],"extra":1}"#).unwrap();
        assert_eq!(bad.colors.len(), 2);
        check(&bad);
        check(&serde_json::from_str(r#"{"colors":[]}"#).unwrap());
    }
}
