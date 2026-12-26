//! Draws the app icon, a disc made of waveform bars: `cargo run --example
//! icon` rewrites the files in assets/. Every size is drawn on its own with
//! its bars on whole pixels, rather than shrunk from a big one, so the small
//! ones stay crisp. `cargo run --example icon -- sheet.png` saves a sheet of
//! all sizes to look at instead.

/// What Windows asks for at 100% to 400% scaling.
const SIZES: [usize; 12] = [16, 20, 24, 30, 32, 36, 40, 48, 60, 64, 128, 256];

const TILE: [f32; 3] = [28.0, 27.0, 33.0];
/// Keeps an edge around the tile on a dark taskbar.
const RIM: [f32; 3] = [59.0, 58.0, 67.0];
const BARS: [f32; 3] = [242.0, 239.0, 236.0];

/// Signed distance to a rounded square of half-size `h` around the origin.
fn rounded(p: [f32; 2], h: f32, r: f32) -> f32 {
    let q = [p[0].abs() - h + r, p[1].abs() - h + r];
    q[0].max(0.0).hypot(q[1].max(0.0)) + q[0].max(q[1]).min(0.0) - r
}

/// Bar and gap width.
fn bars(n: usize) -> (f32, f32) {
    match n {
        16 | 20 => (2.0, 1.0),
        24 => (3.0, 1.0),
        30 | 32 => (4.0, 1.0),
        36 => (4.0, 2.0),
        _ => ((n as f32 * 0.108).round(), (n as f32 * 0.04).round()),
    }
}

/// The color at `p` in an `n`-pixel icon; None outside the tile.
fn shade(p: [f32; 2], n: usize) -> Option<[f32; 3]> {
    let (size, half) = (n as f32, n as f32 / 2.0);
    // The small ones need the room, so no margin around the tile.
    let margin = if n < 40 { 0.0 } else { (size * 0.03).round() };
    let edge = rounded([p[0] - half, p[1] - half], half - margin, size * 0.18);
    if edge > 0.0 {
        return None;
    }
    let (w, gap) = bars(n);
    let width = w * 5.0 + gap * 4.0;
    let left = ((size - width) / 2.0).round();
    let radius = if n == 16 { 6.5 } else { width / 2.0 };
    let x = p[0] - left;
    let in_bar = x >= 0.0 && x < width && x % (w + gap) < w;
    if in_bar && (x - width / 2.0).hypot(p[1] - half) < radius {
        Some(BARS)
    } else if n >= 24 && edge > -(size / 128.0).max(1.0) {
        Some(RIM)
    } else {
        Some(TILE)
    }
}

/// RGBA pixels.
fn draw(n: usize) -> Vec<u8> {
    const S: usize = 8;
    let mut out = Vec::with_capacity(n * n * 4);
    for i in 0..n * n {
        let (mut sum, mut hits) = ([0.0; 3], 0.0f32);
        for k in 0..S * S {
            let at = |v: usize, k: usize| v as f32 + (k as f32 + 0.5) / S as f32;
            if let Some(c) = shade([at(i % n, k % S), at(i / n, k / S)], n) {
                (0..3).for_each(|j| sum[j] += c[j]);
                hits += 1.0;
            }
        }
        out.extend(sum.map(|v| (v / hits.max(1.0)).round() as u8));
        out.push((hits / (S * S) as f32 * 255.0).round() as u8);
    }
    out
}

fn png(w: usize, h: usize, rgba: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut e = png::Encoder::new(&mut out, w as u32, h as u32);
    e.set_color(png::ColorType::Rgba);
    e.write_header().unwrap().write_image_data(rgba).unwrap();
    out
}

/// The old uncompressed format, which everything reads at small sizes.
fn bmp(n: usize, rgba: &[u8]) -> Vec<u8> {
    let mask = n.div_ceil(32) * 4 * n;
    let mut out = Vec::new();
    for v in [40, n as u32, 2 * n as u32, 1 | 32 << 16, 0, (n * n * 4 + mask) as u32, 0, 0, 0, 0] {
        out.extend(v.to_le_bytes());
    }
    for row in rgba.chunks(n * 4).rev() {
        out.extend(row.chunks(4).flat_map(|p| [p[2], p[1], p[0], p[3]]));
    }
    out.resize(out.len() + mask, 0); // unused: the pixels have alpha
    out
}

fn ico() -> Vec<u8> {
    let images = SIZES.map(|n| if n >= 128 { png(n, n, &draw(n)) } else { bmp(n, &draw(n)) });
    let mut out = vec![0, 0, 1, 0, SIZES.len() as u8, 0];
    let mut offset = 6 + 16 * SIZES.len();
    for (n, img) in SIZES.iter().zip(&images) {
        out.extend([*n as u8, *n as u8, 0, 0, 1, 0, 32, 0]); // 256 is written as 0
        out.extend((img.len() as u32).to_le_bytes());
        out.extend((offset as u32).to_le_bytes());
        offset += img.len();
    }
    out.extend(images.concat());
    out
}

fn sheet() -> Vec<u8> {
    let (w, h) = (1200, 700);
    let mut img = vec![255; w * h * 4];
    for (i, p) in img.chunks_mut(4).enumerate() {
        p[..3].copy_from_slice(if i / w < h / 2 { &[32, 32, 34] } else { &[236, 238, 242] });
    }
    for half in 0..2 {
        let mut x0 = 10;
        let mut place = |n: usize, zoom: usize, y0: usize| {
            let icon = draw(n);
            for y in 0..n * zoom {
                for x in 0..n * zoom {
                    let s = &icon[(y / zoom * n + x / zoom) * 4..][..4];
                    let d = &mut img[((half * h / 2 + y0 + y) * w + x0 + x) * 4..][..3];
                    let a = s[3] as u32;
                    (0..3).for_each(|k| d[k] = ((s[k] as u32 * a + d[k] as u32 * (255 - a)) / 255) as u8);
                }
            }
            x0 += n * zoom + 10;
        };
        SIZES.iter().rev().for_each(|n| place(*n, 1, 60));
        // The smallest ones enlarged, to check their pixels.
        [(16, 6), (24, 6)].iter().for_each(|&(n, z)| place(n, z, 60));
    }
    png(w, h, &img)
}

fn main() {
    if let Some(path) = std::env::args().nth(1) {
        std::fs::write(path, sheet()).unwrap();
        return;
    }
    std::fs::write("assets/disc-icon.ico", ico()).unwrap();
    // Shown next to the pointer while dragging a song out.
    std::fs::write("assets/drag-icon.png", png(32, 32, &draw(32))).unwrap();
}
