//! Pictures of the real app without opening a window: runs `DiscApp`
//! headless on a throwaway library, feeds it fake clicks, and rasterizes
//! what egui drew into PNGs. For looking at UI changes:
//!
//!     DISC_LITE_DATA=<empty dir> cargo test shots -- --ignored --nocapture
//!
//! Pictures land in `<that dir>/shots`. Refuses to run without
//! DISC_LITE_DATA, so it can never touch the real settings.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use eframe::App as _;
use eframe::egui::{self, Color32, Event, Modifiers, PointerButton, Pos2, Rect, TextureId, pos2, vec2};

use crate::app::DiscApp;

/// A tiny software renderer for egui's output.
#[derive(Default, Clone)]
struct Raster {
    textures: HashMap<TextureId, (usize, usize, Vec<Color32>)>,
}

impl Raster {
    fn update(&mut self, delta: &egui::TexturesDelta) {
        for (id, d) in delta.set.iter().flat_map(|(id, ds)| ds.iter().map(move |d| (id, d))) {
            let egui::ImageData::Color(img) = &d.image;
            let [w, h] = img.size;
            match d.pos {
                None => {
                    self.textures.insert(*id, (w, h, img.pixels.clone()));
                }
                Some([x0, y0]) => {
                    let (tw, _, px) = self.textures.get_mut(id).unwrap();
                    for y in 0..h {
                        for x in 0..w {
                            px[(y0 + y) * *tw + x0 + x] = img.pixels[y * w + x];
                        }
                    }
                }
            }
        }
    }

    fn sample(&self, id: TextureId, u: f32, v: f32) -> [f32; 4] {
        let Some((w, h, px)) = self.textures.get(&id) else { return [255.0; 4] };
        let (x, y) = (u * *w as f32 - 0.5, v * *h as f32 - 0.5);
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = (x - x0, y - y0);
        let at = |x: f32, y: f32| {
            let c = px[(y.clamp(0.0, *h as f32 - 1.0) as usize) * w + x.clamp(0.0, *w as f32 - 1.0) as usize];
            c.to_array().map(|v| v as f32)
        };
        let (a, b, c, d) = (at(x0, y0), at(x0 + 1.0, y0), at(x0, y0 + 1.0), at(x0 + 1.0, y0 + 1.0));
        std::array::from_fn(|i| {
            (a[i] * (1.0 - fx) + b[i] * fx) * (1.0 - fy) + (c[i] * (1.0 - fx) + d[i] * fx) * fy
        })
    }

    fn render(&self, prims: &[egui::ClippedPrimitive], w: usize, h: usize, ppp: f32, clear: [f32; 4]) -> Vec<u8> {
        let mut buf: Vec<[f32; 3]> = vec![[clear[0] * 255.0, clear[1] * 255.0, clear[2] * 255.0]; w * h];
        for prim in prims {
            let egui::epaint::Primitive::Mesh(mesh) = &prim.primitive else { continue };
            let clip = prim.clip_rect;
            let (cx0, cy0) = ((clip.min.x as f64 * ppp as f64).round().max(0.0), (clip.min.y as f64 * ppp as f64).round().max(0.0));
            let (cx1, cy1) = ((clip.max.x as f64 * ppp as f64).round().min(w as f64), (clip.max.y as f64 * ppp as f64).round().min(h as f64));
            for tri in mesh.indices.chunks_exact(3) {
                let mut v = [0, 1, 2].map(|i| mesh.vertices[tri[i] as usize]);
                // Corners on a 1/256 pixel grid, like a GPU, so the sums below
                // are exact and neighboring triangles leave no gaps.
                let snap = |v: f32| (v as f64 * ppp as f64 * 256.0).round() / 256.0;
                let p = |v: &egui::epaint::Vertex| (snap(v.pos.x), snap(v.pos.y));
                let edge = |a: (f64, f64), b: (f64, f64), c: (f64, f64)| (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0);
                let mut area = edge(p(&v[0]), p(&v[1]), p(&v[2]));
                if area == 0.0 {
                    continue;
                }
                if area < 0.0 {
                    v.swap(1, 2);
                    area = -area;
                }
                let (a, b, c) = (p(&v[0]), p(&v[1]), p(&v[2]));
                let x0 = a.0.min(b.0).min(c.0).floor().max(cx0) as usize;
                let x1 = a.0.max(b.0).max(c.0).ceil().min(cx1).max(0.0) as usize;
                let y0 = a.1.min(b.1).min(c.1).floor().max(cy0) as usize;
                let y1 = a.1.max(b.1).max(c.1).ceil().min(cy1).max(0.0) as usize;
                // Pixels exactly on a shared edge belong to one triangle only.
                let owns = |a: (f64, f64), b: (f64, f64)| (a.1 == b.1 && b.0 > a.0) || b.1 < a.1;
                let inside = |e: f64, own: bool| e > 0.0 || (e == 0.0 && own);
                for y in y0..y1 {
                    for x in x0..x1 {
                        let q = (x as f64 + 0.5, y as f64 + 0.5);
                        let (ea, eb, ec) = (edge(b, c, q), edge(c, a, q), edge(a, b, q));
                        if !(inside(ea, owns(b, c)) && inside(eb, owns(c, a)) && inside(ec, owns(a, b))) {
                            continue;
                        }
                        let (wa, wb, wc) = ((ea / area) as f32, (eb / area) as f32, (ec / area) as f32);
                        let mix = |f: &dyn Fn(&egui::epaint::Vertex) -> f32| f(&v[0]) * wa + f(&v[1]) * wb + f(&v[2]) * wc;
                        let t = self.sample(mesh.texture_id, mix(&|v| v.uv.x), mix(&|v| v.uv.y));
                        let col: [f32; 4] = std::array::from_fn(|i| mix(&|v| v.color.to_array()[i] as f32) * t[i] / 255.0);
                        let d = &mut buf[y * w + x];
                        for i in 0..3 {
                            d[i] = (col[i] + d[i] * (1.0 - col[3] / 255.0)).min(255.0);
                        }
                    }
                }
            }
        }
        buf.iter().flat_map(|p| p.map(|v| v.round() as u8)).collect()
    }
}

/// The app, a fake mouse, and a camera.
struct Stage {
    app: DiscApp,
    ctx: egui::Context,
    frame: eframe::Frame,
    raster: Raster,
    size: egui::Vec2,
    ppp: f32,
    time: f64,
    out: PathBuf,
    last: Option<egui::FullOutput>,
    /// Pictures being drawn, each on its own thread.
    drawing: Vec<std::thread::JoinHandle<()>>,
}

impl Drop for Stage {
    fn drop(&mut self) {
        for t in self.drawing.drain(..) {
            t.join().unwrap();
        }
    }
}

impl Stage {
    fn new(dir: &Path, size: egui::Vec2) -> Self {
        let ctx = egui::Context::default();
        let app = DiscApp::new(&eframe::CreationContext::_new_kittest(ctx.clone()));
        let out = dir.join("shots");
        std::fs::create_dir_all(&out).unwrap();
        Self { app, ctx, frame: eframe::Frame::_new_kittest(), raster: Raster::default(), size, ppp: 1.25, time: 0.0, out, last: None, drawing: Vec::new() }
    }

    /// On the made-up library, with everything loaded.
    fn ready() -> Self {
        static LIBRARY: std::sync::Once = std::sync::Once::new();
        let dir = data_dir();
        LIBRARY.call_once(|| library(&dir));
        let mut s = Self::new(&dir, vec2(1280.0, 800.0));
        s.wait_for_waveforms();
        s
    }

    fn step(&mut self, mut events: Vec<Event>, modifiers: Modifiers) {
        events.insert(0, Event::ModifiersChanged(modifiers));
        self.time += 0.05;
        let mut input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            time: Some(self.time),
            events,
            focused: true,
            ..Default::default()
        };
        input.viewports.entry(egui::ViewportId::ROOT).or_default().native_pixels_per_point = Some(self.ppp);
        self.app.raw_input_hook(&self.ctx, &mut input);
        let (app, frame) = (&mut self.app, &mut self.frame);
        let mut out = self.ctx.run_ui(input, |ui| app.ui(ui, frame));
        self.raster.update(&out.textures_delta);
        out.textures_delta.clear();
        self.last = Some(out);
    }

    /// Lets animations finish and background work (scans, waveforms) land.
    fn settle(&mut self) {
        for _ in 0..14 {
            self.step(vec![], Modifiers::NONE);
            std::thread::sleep(Duration::from_millis(8));
        }
    }

    /// Until every song on screen has been scanned and decoded (30s at most).
    fn wait_for_waveforms(&mut self) {
        for _ in 0..300 {
            self.step(vec![], Modifiers::NONE);
            let v = &self.app.view;
            if v.len() == SONGS.len() && v.iter().take(11).all(|t| self.app.waves.duration(&t.id).is_some()) {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        self.settle();
    }

    fn hover(&mut self, p: Pos2) {
        self.step(vec![Event::PointerMoved(p)], Modifiers::NONE);
        self.settle();
    }

    fn press(&mut self, p: Pos2, button: PointerButton, modifiers: Modifiers) {
        self.step(vec![Event::PointerMoved(p)], modifiers);
        for pressed in [true, false] {
            self.step(vec![Event::PointerButton { pos: p, button, pressed, modifiers }], modifiers);
        }
        self.settle();
    }

    fn click(&mut self, p: Pos2) {
        self.press(p, PointerButton::Primary, Modifiers::NONE);
    }

    fn click_id(&mut self, id: impl std::hash::Hash + std::fmt::Debug) {
        let id = egui::Id::new(id);
        let r = self.ctx.read_response(id).expect("nothing on screen with that id").rect;
        self.click(r.center());
    }

    fn shot(&mut self, name: &str) {
        let out = self.last.as_ref().unwrap();
        let prims = self.ctx.tessellate(out.shapes.clone(), self.ppp);
        let (w, h) = ((self.size.x * self.ppp) as usize, (self.size.y * self.ppp) as usize);
        let clear = self.app.clear_color(&self.ctx.global_style().visuals);
        let path = self.out.join(format!("{name}.png"));
        let (raster, ppp) = (self.raster.clone(), self.ppp);
        self.drawing.push(std::thread::spawn(move || {
            let rgb = raster.render(&prims, w, h, ppp, clear);
            let mut enc = png::Encoder::new(std::fs::File::create(&path).unwrap(), w as u32, h as u32);
            enc.set_color(png::ColorType::Rgb);
            enc.write_header().unwrap().write_image_data(&rgb).unwrap();
            println!("{}", path.display());
        }));
    }
}

/// A made-up song: noise bursts under a slow envelope, drifting left/right.
fn write_song(path: &Path, secs: u32, seed: u32) {
    const RATE: u32 = 8000;
    let mut s = seed.wrapping_mul(2654435761).max(1);
    let mut data = Vec::new();
    for i in 0..secs * RATE {
        let t = i as f32 / RATE as f32;
        s ^= s << 13;
        s ^= s >> 17;
        s ^= s << 5;
        let noise = s as f32 / u32::MAX as f32 * 2.0 - 1.0;
        let k = seed as f32;
        let section = 0.55 + 0.45 * ((t * (0.11 + k * 0.013)).sin() * (t * 0.037 + k).cos());
        let beat = (1.0 - (t * (1.6 + k * 0.1)).fract()).powi(2) * 0.6 + 0.4;
        let edge = (t / 4.0).min((secs as f32 - t) / 6.0).clamp(0.0, 1.0);
        let level = noise * section * beat * edge * 0.8;
        let pan = (t * 0.21 + k).sin() * 0.35;
        for g in [1.0 - pan.max(0.0), 1.0 + pan.min(0.0)] {
            data.extend(((level * g * 32000.0) as i16).to_le_bytes());
        }
    }
    let mut out = Vec::with_capacity(44 + data.len());
    out.extend(b"RIFF");
    out.extend((36 + data.len() as u32).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(2u16.to_le_bytes());
    out.extend(RATE.to_le_bytes());
    out.extend((RATE * 4).to_le_bytes());
    out.extend(4u16.to_le_bytes());
    out.extend(16u16.to_le_bytes());
    out.extend(b"data");
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(data);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, out).unwrap();
}

const SONGS: [(&str, u32); 14] = [
    ("Score/Trailers/Rising Tide - Marlow Finch", 94),
    ("Score/Trailers/Iron Meridian", 71),
    ("Score/Trailers/Last Light Over Harrow", 128),
    ("Score/Ambient/Glasshouse", 146),
    ("Score/Ambient/Slow Weather (Instrumental)", 183),
    ("Score/Ambient/Field Notes No. 4", 88),
    ("Score/Main Theme", 112),
    ("Score/Main Theme (Alt Ending)", 64),
    ("Client Work/Podcast Intro v3", 22),
    ("Client Work/Podcast Outro v3", 31),
    ("Client Work/Spring Campaign - 60s Cut", 60),
    ("Sound Effects/Whoosh 01", 3),
    ("Sound Effects/Door, Heavy Wood", 5),
    ("Sound Effects/Riser Long", 14),
];

/// Writes the throwaway library and its settings.
fn library(dir: &Path) {
    let music = PathBuf::from(dir.to_string_lossy().replace('/', "\\")).join("Music");
    for (i, (name, secs)) in SONGS.iter().enumerate() {
        let p = music.join(format!("{name}.wav").replace('/', "\\"));
        if !p.exists() {
            write_song(&p, *secs, i as u32 + 1);
        }
    }
    let song = |n: &str| music.join(format!("{n}.wav").replace('/', "\\")).to_string_lossy().into_owned();
    let folder = |id: &str, n: &str| serde_json::json!({ "id": id, "name": n, "folderPath": music.join(n) });
    let settings = serde_json::json!({
        "folders": [folder("f1", "Score"), folder("f2", "Client Work"), folder("f3", "Sound Effects")],
        "favorites": [song("Score/Main Theme"), song("Score/Ambient/Glasshouse")],
        "volume": 0.0,
        "theme": "mono",
        "tags": {
            song("Score/Trailers/Iron Meridian"): ["epic", "trailer"],
            song("Score/Trailers/Rising Tide - Marlow Finch"): ["epic"],
            song("Score/Ambient/Glasshouse"): ["calm", "piano"],
            song("Client Work/Podcast Intro v3"): ["intro"],
        },
        "expanded": ["f1"],
    });
    std::fs::write(dir.join("disc-lite-settings.json"), serde_json::to_string_pretty(&settings).unwrap()).unwrap();
}

fn data_dir() -> PathBuf {
    PathBuf::from(std::env::var_os("DISC_LITE_DATA").expect("set DISC_LITE_DATA to a throwaway folder"))
}

/// Walks through the whole app, taking pictures and checking that what was
/// clicked really happened.
#[test]
#[ignore = "draws pictures; needs DISC_LITE_DATA"]
fn shots_tour() {
    let mut s = Stage::ready();
    let ctx = s.ctx.clone();
    let t = s.app.view[4].clone();
    s.app.play_all(false);
    s.app.seek_to(&t, 0.4);
    s.hover(pos2(500.0, 250.0));

    // Gallery: pick a theme by clicking its tile.
    s.click_id("theme-icon");
    s.click_id(("theme-tile", "velvet"));
    assert_eq!(s.app.settings.theme, "velvet");
    s.shot("gallery");

    // Make a new one. Nothing is kept until Save.
    s.click_id("theme-new");
    assert!(s.app.theme_editor.is_some());
    s.shot("editor-new");
    s.click_id("theme-add-color");
    let sv = ctx.read_response(egui::Id::new("theme-sv")).unwrap().rect;
    s.click(sv.lerp_inside(vec2(0.8, 0.3)));
    let hue = ctx.read_response(egui::Id::new("theme-hue")).unwrap().rect;
    s.click(hue.lerp_inside(vec2(0.55, 0.5)));
    s.shot("editor-color");
    let n = s.app.theme_editor.as_ref().unwrap().spec.colors.len();
    assert!(n >= 3);
    assert_eq!((s.app.settings.theme.as_str(), s.app.settings.custom_themes.len()), ("velvet", 0));
    // Clicking around in the app doesn't close it.
    s.click(pos2(900.0, 60.0));
    assert!(s.app.theme_editor.is_some());
    s.app.save_theme_edit(&ctx);
    assert_eq!(s.app.settings.custom_themes[0].colors.len(), n);
    assert_eq!(s.app.settings.theme, s.app.settings.custom_themes[0].id);
    s.settle();
    s.shot("gallery-mine");

    // Edit it, change your mind, then delete it.
    let mine = s.app.settings.custom_themes[0].clone();
    let saved = crate::theme::current();
    let tile = ctx.read_response(egui::Id::new(("theme-tile", &mine.id))).unwrap().rect;
    s.hover(tile.center());
    s.shot("gallery-hover");
    s.click_id(("theme-tile-edit", &mine.id));
    s.click_id(("theme-mode", true));
    assert_ne!(crate::theme::current(), saved);
    s.shot("editor-light");
    s.step(vec![key(egui::Key::Escape)], Modifiers::NONE);
    s.settle();
    assert_eq!(crate::theme::current(), saved);
    assert_eq!(s.app.settings.custom_themes, [mine.clone()]);
    let tile = ctx.read_response(egui::Id::new(("theme-tile", &mine.id))).unwrap().rect;
    s.hover(tile.center());
    s.click_id(("theme-tile-edit", &mine.id));
    s.click_id("theme-delete");
    s.shot("confirm");
    s.step(vec![key(egui::Key::Enter)], Modifiers::NONE);
    s.settle();
    assert!(s.app.settings.custom_themes.is_empty());
    assert_eq!(s.app.settings.theme, "mono");
    s.step(vec![key(egui::Key::Escape)], Modifiers::NONE);
    s.settle();
    assert!(!s.app.theme_menu_open);

    // Settings: stays open while trying things out, and the wheel obeys it.
    s.click_id("settings-row");
    s.shot("settings");
    s.click_id("dot-grid");
    assert!(!s.app.settings.dots);
    s.shot("no-dots");
    s.click_id("dot-grid");
    let wheel = |s: &mut Stage| {
        let top = |s: &Stage| s.ctx.read_response(egui::Id::new(("track", &s.app.view[4].id))).unwrap().rect.top();
        s.hover(pos2(800.0, 400.0));
        let before = top(s);
        let one = Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta: vec2(0.0, -1.0), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Unknown, modifiers: Modifiers::NONE };
        s.step(vec![one], Modifiers::NONE);
        for _ in 0..60 {
            s.step(vec![], Modifiers::NONE);
        }
        before - top(s)
    };
    s.size.y = 560.0;
    assert!((wheel(&mut s) - 40.0).abs() < 1.0);
    s.app.settings.scroll.tracks = 2.0;
    s.app.settings.scroll.drift = 0.8;
    assert!((wheel(&mut s) - 80.0).abs() < 1.0);
    s.shot("scrolled");
    s.app.settings.scroll = Default::default();
    s.size.y = 800.0;
    s.settle();
    assert!(s.app.settings_open);
    s.click_id("settings-close");
    assert!(!s.app.settings_open);

    // With plenty of themes, that part of the gallery scrolls.
    for spec in crate::theme::builtins().into_iter().take(10) {
        s.app.settings.save_theme(spec);
    }
    s.click_id("theme-icon");
    s.shot("gallery-full");
    s.click_id("theme-icon");
    assert!(!s.app.theme_menu_open);
    s.app.settings.custom_themes.clear();

    // The rest of the app, on a gradient.
    s.app.set_theme(&ctx, "tidepool");
    s.click_id("claude-icon");
    s.shot("claude");
    s.click_id("claude-icon");
    let row = |s: &Stage, i: usize| ctx.read_response(egui::Id::new(("track", &s.app.view[i].id))).unwrap().rect;
    let r = row(&s, 1);
    s.press(pos2(r.left() + 230.0, r.center().y), PointerButton::Secondary, Modifiers::NONE);
    s.shot("track-menu");
    s.step(vec![key(egui::Key::Escape)], Modifiers::NONE);
    s.settle();
    for (i, m) in [(5, Modifiers::NONE), (7, Modifiers::SHIFT)] {
        let r = row(&s, i);
        s.press(pos2(r.left() + 280.0, r.center().y), PointerButton::Primary, m);
    }
    assert_eq!(s.app.track_sel.len(), 3);
    s.shot("selection");
    let sel = s.app.selected_tracks();
    s.app.edit_tags(sel);
    s.settle();
    s.shot("tags");
    s.app.tag_editor = None;
    s.app.start_rename_tag("epic");
    s.settle();
    s.shot("tag-rename");
    s.app.tag_rename = None;
    s.app.track_sel.clear();
    s.app.search = "nothing like this".into();
    s.app.mark_view_dirty();
    s.app.show_toast("Copied file path");
    s.settle();
    s.shot("no-matches");
    s.app.search.clear();
    s.app.mark_view_dirty();
    s.app.toast = None;

    // As small as the window goes.
    s.size = vec2(760.0, 480.0);
    s.settle();
    s.shot("small");
    s.click_id("settings-row");
    s.shot("small-settings");
    s.click_id("theme-icon");
    s.shot("small-gallery");
    s.click_id("theme-new");
    s.shot("small-editor");
}

fn key(key: egui::Key) -> Event {
    Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }
}

/// The main window in every built-in theme.
#[test]
#[ignore = "draws pictures; needs DISC_LITE_DATA"]
fn shots_themes() {
    let mut s = Stage::ready();
    let ctx = s.ctx.clone();
    s.ppp = 1.0;
    s.settle();
    s.shot("idle");
    let t = s.app.view[4].clone();
    s.app.play_all(false);
    s.app.seek_to(&t, 0.4);
    s.hover(pos2(500.0, 250.0));
    for spec in crate::theme::builtins() {
        s.app.set_theme(&ctx, &spec.id);
        s.settle();
        s.shot(&format!("main-{}", spec.id));
    }
}
