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

/// Uses the app like someone would, checking what each step does. Changes
/// settings and files, so give it a data folder of its own:
///
///     DISC_LITE_DATA=<empty dir> cargo test behaviour -- --ignored
#[test]
#[ignore = "needs DISC_LITE_DATA, separate from the other two"]
fn shots_behaviour() {
    use egui::Key;
    let mut s = Stage::ready();
    let ctx = s.ctx.clone();
    let press = |s: &mut Stage, k: Key, modifiers: Modifiers, repeat: bool| {
        s.step(vec![Event::Key { key: k, physical_key: None, pressed: true, repeat, modifiers }], modifiers);
        s.step(vec![Event::Key { key: k, physical_key: None, pressed: false, repeat: false, modifiers }], modifiers);
        s.settle();
    };
    let tap = |s: &mut Stage, k: Key| press(s, k, Modifiers::NONE, false);
    let type_in = |s: &mut Stage, t: &str| {
        s.app.search_focus_requested = true;
        s.settle();
        s.app.search.clear();
        s.step(vec![Event::Text(t.into())], Modifiers::NONE);
        s.settle();
    };
    let sel = |s: &Stage| s.app.selected_tracks().iter().map(|t| t.stem.clone()).collect::<Vec<_>>();
    let playing = |s: &Stage| s.app.current.as_ref().map(|t| t.stem.clone()).unwrap_or_default();
    let names = |s: &Stage| s.app.view.iter().map(|t| t.stem.clone()).collect::<Vec<_>>();
    let all = names(&s);

    // Arrows move the selection; nothing plays until asked to.
    tap(&mut s, Key::ArrowDown);
    tap(&mut s, Key::ArrowDown);
    assert_eq!(sel(&s), [all[1].clone()]);
    assert!(s.app.current.is_none());
    press(&mut s, Key::ArrowDown, Modifiers::SHIFT, false);
    press(&mut s, Key::ArrowDown, Modifiers::SHIFT, false);
    assert_eq!(sel(&s), all[1..4]);
    press(&mut s, Key::ArrowUp, Modifiers::SHIFT, false);
    assert_eq!(sel(&s), all[1..3], "shrinks again");
    // Enter plays; now the arrows play along.
    tap(&mut s, Key::Enter);
    assert_eq!(playing(&s), all[2]);
    tap(&mut s, Key::ArrowDown);
    assert_eq!((sel(&s), playing(&s)), (vec![all[3].clone()], all[3].clone()));
    // Held down: only the one it stops on plays.
    for _ in 0..6 {
        s.step(vec![Event::Key { key: Key::ArrowDown, physical_key: None, pressed: true, repeat: true, modifiers: Modifiers::NONE }], Modifiers::NONE);
    }
    assert_eq!(playing(&s), all[4], "the first press counts, the held ones wait");
    std::thread::sleep(Duration::from_millis(200));
    s.settle();
    assert_eq!(playing(&s), all[9]);
    // Space pauses, even with another song selected; then it plays that one.
    s.app.select_track(&s.app.view[2].id.clone(), false, false);
    tap(&mut s, Key::Space);
    assert!(!s.app.is_playing() && playing(&s) == all[9]);
    tap(&mut s, Key::Space);
    assert!(s.app.is_playing() && playing(&s) == all[2]);
    tap(&mut s, Key::Space);
    // Ctrl+Up is the volume, and doesn't move anything.
    press(&mut s, Key::ArrowUp, Modifiers::COMMAND | Modifiers::CTRL, false);
    assert!((s.app.settings.volume - 0.05).abs() < 0.001 && sel(&s) == [all[2].clone()]);
    s.app.set_volume(0.0);

    // The last row scrolls into view.
    s.size = vec2(1000.0, 480.0);
    s.settle();
    for _ in 0..all.len() {
        tap(&mut s, Key::ArrowDown);
    }
    assert_eq!(sel(&s), [all.last().unwrap().clone()]);
    assert!(s.app.track_scroll.0 > 100.0);
    s.shot("scrolled-to-end");
    // Opening another list starts at its top.
    s.click_id(("row", "f1"));
    assert_eq!(s.app.track_scroll.0, 0.0);
    s.size = vec2(1280.0, 800.0);
    s.settle();

    // Changing the sort while playing: the queue follows, on the same song.
    s.app.play_all(false);
    s.app.play_next();
    let now = playing(&s);
    s.app.set_sort("length");
    std::thread::sleep(Duration::from_millis(300));
    s.settle();
    let lengths: Vec<f64> = s.app.view.iter().map(|t| s.app.waves.duration(&t.id).unwrap()).collect();
    assert!(lengths.is_sorted(), "{lengths:?}");
    assert_eq!(s.app.queue, s.app.view.iter().map(|t| t.id.clone()).collect::<Vec<_>>());
    assert_eq!((playing(&s), s.app.queue[s.app.queue_index.unwrap()].contains(&now)), (now.clone(), true));
    s.app.set_sort("default");
    s.settle();
    // Shuffle on and off again: back in list order.
    s.app.toggle_shuffle();
    s.app.toggle_shuffle();
    assert_eq!(s.app.queue, s.app.view.iter().map(|t| t.id.clone()).collect::<Vec<_>>());

    // Searching from a folder: everywhere first, then just that folder.
    type_in(&mut s, "sound door");
    assert_eq!(names(&s), ["Door, Heavy Wood"], "a folder and a name, from anywhere");
    type_in(&mut s, "theme");
    s.shot("search-scope");
    type_in(&mut s, "v3");
    assert_eq!(s.app.view.len(), 2);
    s.click_id("scope-here");
    assert!(s.app.view.is_empty(), "nothing like it in Score");
    s.shot("no-match-in-folder");
    s.click_id("scope-all");
    assert_eq!(s.app.view.len(), 2);
    // Files can't be dropped while a search covers the folder.
    assert!(s.app.import_target().is_none());
    // Down goes to the results, and Esc back to the folder.
    s.app.search_focus_requested = true;
    s.settle();
    tap(&mut s, Key::ArrowDown);
    assert_eq!(sel(&s), [names(&s)[0].clone()]);
    tap(&mut s, Key::Escape);
    assert!(s.app.search.is_empty() && s.app.active == "f1" && s.app.import_target().is_some());
    // A tag chip finds just that tag; clicking a folder ends the search.
    s.app.search_tag("epic");
    s.settle();
    assert_eq!(names(&s), ["Iron Meridian", "Rising Tide - Marlow Finch"]);
    s.shot("tag-search");
    s.click_id(("row", "f1"));
    assert!(s.app.search.is_empty() && s.app.view.len() == 8);
    type_in(&mut s, "glass");
    s.click_id("search-clear");
    assert!(s.app.search.is_empty());

    // Keys stay behind a dialog.
    s.app.ask_delete_tag("epic");
    s.settle();
    s.shot("confirm-delete");
    let was = s.app.is_playing();
    tap(&mut s, Key::Space);
    assert_eq!(s.app.is_playing(), was);
    tap(&mut s, Key::Escape);
    assert!(s.app.confirm.is_none());

    // Remove three at once with Delete, and bring them back in one go.
    s.app.sb.focused = false;
    let ids: Vec<String> = s.app.view[1..4].iter().map(|t| t.id.clone()).collect();
    let next = s.app.view[4].stem.clone();
    s.app.select_track(&ids[0], false, false);
    s.app.select_track(&ids[2], false, true);
    tap(&mut s, Key::Delete);
    assert_eq!((s.app.view.len(), sel(&s)), (5, vec![next]));
    assert!(ids.iter().all(|i| Path::new(i).exists()), "never the files");
    s.click_id(("nav", "removed"));
    type_in(&mut s, "a");
    assert!(s.app.view.iter().all(|t| ids.contains(&t.id)), "a search here stays here");
    tap(&mut s, Key::Escape);
    press(&mut s, Key::Z, Modifiers::COMMAND | Modifiers::CTRL, false);
    assert!(s.app.hidden.is_empty());

    // Right-clicking the waveform opens the row's menu.
    s.click_id(("row", "f1"));
    let id = s.app.view[2].id.clone();
    let r = ctx.read_response(egui::Id::new(("track-wave", &id))).unwrap().rect;
    s.press(r.center(), PointerButton::Secondary, Modifiers::NONE);
    assert!(egui::Popup::is_any_open(&ctx));
    s.shot("wave-menu");
    tap(&mut s, Key::Escape);
    // Rows drag from anywhere but their buttons and tags. (There's no window
    // to drag out of here, so a drag that starts says it couldn't.)
    let id = s.app.view.iter().find(|t| t.stem == "Glasshouse").unwrap().id.clone();
    let rect = |k: &str| ctx.read_response(egui::Id::new((k, &id))).unwrap().rect;
    let row = rect("track");
    let chip = ctx.read_response(egui::Id::new(("tag-chip", id.as_str(), 0usize))).unwrap().rect;
    for (from, drags) in [
        (pos2(row.left() + 80.0, row.top() + 14.0), true),
        (rect("track-wave").center(), true),
        (rect("track-play").center(), false),
        (rect("track-fav").center(), false),
        (chip.center(), false),
    ] {
        s.app.toast = None;
        let button = |pressed| Event::PointerButton { pos: from, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        s.step(vec![Event::PointerMoved(from)], Modifiers::NONE);
        s.step(vec![button(true)], Modifiers::NONE);
        for i in 1..6 {
            s.step(vec![Event::PointerMoved(from + vec2(i as f32 * 6.0, 0.0))], Modifiers::NONE);
        }
        let said = s.app.toast.as_ref().is_some_and(|t| t.0.starts_with("Couldn't start the drag"));
        assert_eq!(said, drags, "dragging from {from:?}");
        s.step(vec![button(false)], Modifiers::NONE);
        s.settle();
    }
    s.app.toast = None;

    // Its menu for several.
    s.app.select_all_tracks();
    s.press(r.center(), PointerButton::Secondary, Modifiers::NONE);
    s.shot("multi-menu");
    tap(&mut s, Key::Escape);
    s.app.track_sel.clear();
    s.hover(pos2(r.right() - 10.0, r.center().y));
    s.shot("wave-hover");

    // Dropped into another program: paused, and listed as recently used.
    let t = s.app.view[2..4].to_vec();
    s.app.play_from_list(&t[0]);
    s.app.dragged_out(&t);
    assert!(!s.app.is_playing());
    s.settle();
    s.click_id(("nav", "recent"));
    assert_eq!(s.app.view.iter().map(|t| &t.id).collect::<Vec<_>>(), [&t[0].id, &t[1].id]);
    s.shot("recent");
    // Clicking the song in the player bar goes to it.
    s.click_id(("nav", "fav"));
    s.app.play_from_list(&t[0]);
    s.app.track_sel.clear();
    s.click_id("now-playing");
    assert_eq!((s.app.active.as_str(), sel(&s)), ("f1", vec![t[0].stem.clone()]));

    // F2 renames, with the whole name ready to be typed over.
    s.app.toggle_play(&t[0], false);
    tap(&mut s, Key::F2);
    s.step(vec![Event::Text("New Name".into())], Modifiers::NONE);
    tap(&mut s, Key::Enter);
    assert_eq!(sel(&s), ["New Name"]);
    assert!(s.app.settings.recent[0].id.ends_with("New Name.wav"));
    press(&mut s, Key::Z, Modifiers::COMMAND | Modifiers::CTRL, false);
    assert_eq!(sel(&s), [t[0].stem.clone()]);

    // A file that won't play is skipped, and says so.
    let music = data_dir().join("Music");
    let score = music.join("Score");
    std::fs::write(score.join("Aaa Broken.wav"), b"not audio").unwrap();
    std::fs::write(score.join("Ambient").join("Aab Broken.mp3"), b"").unwrap();
    std::thread::sleep(Duration::from_millis(900));
    s.settle();
    assert_eq!(s.app.view.len(), 10);
    s.app.set_sort("name");
    s.settle();
    s.app.play_all(false);
    s.settle();
    assert!(s.app.is_playing() && s.app.queue_index == Some(2), "went on to the first that plays");
    s.shot("broken");
    s.app.set_sort("default");
    // Fixed since: it plays, and has its own waveform.
    write_song(&score.join("Aaa Broken.wav"), 7, 40);
    std::thread::sleep(Duration::from_millis(1200));
    s.settle();
    std::thread::sleep(Duration::from_millis(300));
    s.settle();
    let fixed = s.app.view.iter().find(|t| t.stem == "Aaa Broken").unwrap().clone();
    assert!((s.app.waves.duration(&fixed.id).unwrap() - 7.0).abs() < 0.1);
    assert!(s.app.play_track(&fixed, 0.0));

    // Dropping folders adds them; files are copied into the open folder.
    let extra = data_dir().join("Extra");
    write_song(&extra.join("Bonus.wav"), 4, 50);
    let flac = data_dir().join("x.flac");
    std::fs::write(&flac, b"").unwrap();
    s.app.drop_in(vec![flac.clone()]);
    assert_eq!(s.app.toast.as_ref().unwrap().0, "Disc can't use .flac files");
    s.app.drop_in(vec![extra.clone(), extra.join("Bonus.wav")]);
    std::thread::sleep(Duration::from_millis(1200));
    s.settle();
    assert!(score.join("Bonus.wav").exists());
    assert_eq!((s.app.view.len(), s.app.settings.folders.len()), (1, 4), "the new folder is open");

    // A folder that moved: Disc says so, and hearts and tags come along.
    s.click_id(("row", "f2"));
    let intro = s.app.view.iter().find(|t| t.stem == "Podcast Intro v3").unwrap().id.clone();
    s.app.toggle_favorite(&intro);
    let moved = music.join("Clients");
    if moved.exists() {
        std::fs::remove_dir_all(&moved).unwrap();
    }
    if let Some(a) = &mut s.app.audio {
        a.pause();
    }
    std::fs::create_dir_all(&moved).unwrap();
    for t in s.app.view.clone() {
        std::fs::copy(&t.path, moved.join(&t.file_name)).unwrap();
    }
    s.app.link_to("f2", &data_dir().join("Gone").to_string_lossy());
    std::thread::sleep(Duration::from_millis(300));
    s.settle();
    s.shot("folder-missing");
    assert!(s.app.missing.contains("f2") && s.app.import_target().is_none());
    // The wrong folder first, by mistake.
    s.app.link_to("f2", &score.join("Ambient").to_string_lossy());
    std::thread::sleep(Duration::from_millis(300));
    s.settle();
    s.app.link_to("f2", &moved.to_string_lossy());
    std::thread::sleep(Duration::from_millis(500));
    s.settle();
    let new = s.app.view.iter().find(|t| t.stem == "Podcast Intro v3").unwrap().id.clone();
    assert!(new != intro && s.app.favorites.contains(&new) && !s.app.favorites.contains(&intro));
    assert_eq!(s.app.settings.tags[&new], ["intro"]);
}

/// Every icon, small and large, for a close look.
#[test]
#[ignore = "draws pictures; needs DISC_LITE_DATA"]
fn shots_icons() {
    use crate::icons::*;
    let mut s = Stage::new(&data_dir(), vec2(760.0, 480.0));
    for ppp in [1.0, 1.25, 1.5] {
        s.ppp = ppp;
        let mut input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(460.0, 150.0))), ..Default::default() };
        input.viewports.entry(egui::ViewportId::ROOT).or_default().native_pixels_per_point = Some(ppp);
        s.size = vec2(460.0, 150.0);
        let draw = |ui: &mut egui::Ui| {
            let p = ui.painter().clone();
            let col = Color32::from_gray(225);
            let set: Vec<Box<dyn Fn(Pos2, f32)>> = vec![
                Box::new(|c, z| music_note(&p, c, z, col)),
                Box::new(|c, z| heart(&p, c, z, col, false)),
                Box::new(|c, z| heart(&p, c, z, col, true)),
                Box::new(|c, z| clock(&p, c, z, col)),
                Box::new(|c, z| eye_off(&p, c, z, col)),
                Box::new(|c, z| folder(&p, c, z, col)),
                Box::new(|c, z| folder_plus(&p, c, z, col)),
                Box::new(|c, z| warning(&p, c, z, col)),
                Box::new(|c, z| search(&p, c, z, col)),
                Box::new(|c, z| sliders(&p, c, z, col)),
                Box::new(|c, z| palette(&p, c, z, col)),
                Box::new(|c, z| sparkle(&p, c, z, col)),
                Box::new(|c, z| shuffle(&p, c, z, col)),
                Box::new(|c, z| repeat(&p, c, z, col)),
                Box::new(|c, z| speaker(&p, c, z, col, 1.0)),
                Box::new(|c, z| speaker(&p, c, z, col, 0.0)),
                Box::new(|c, z| pin(&p, c, z, col, false)),
                Box::new(|c, z| pin(&p, c, z, col, true)),
                Box::new(|c, z| video(&p, c, z, col)),
                Box::new(|c, z| restore(&p, c, z, col)),
                Box::new(|c, z| pencil(&p, c, z, col)),
                Box::new(|c, z| trash(&p, c, z, col)),
                Box::new(|c, z| eyedropper(&p, c, z, col)),
                Box::new(|c, z| chevron(&p, c, z, col, true)),
            ];
            for (i, f) in set.iter().enumerate() {
                let (x, y) = ((i % 12) as f32 * 38.0 + 20.0, (i / 12) as f32 * 72.0);
                f(pos2(x, y + 16.0), 16.0);
                f(pos2(x, y + 46.0), 32.0);
            }
        };
        let mut out = s.ctx.run_ui(input, |ui| draw(ui));
        s.raster.update(&out.textures_delta);
        out.textures_delta.clear();
        s.last = Some(out);
        s.shot(&format!("icons-{}", (ppp * 100.0) as u32));
    }
}
