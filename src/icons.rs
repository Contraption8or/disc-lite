//! Small vector icons drawn with the painter — crisp at any DPI, and no
//! icon font or image assets to ship.
//!
//! Outline icons share a 16×16 grid with everything drawn between 2 and 14,
//! and one line weight. `s` is the size of the whole grid; 16 is normal.

use std::f32::consts::{PI, TAU};

use eframe::egui::{Color32, Mesh, Painter, Pos2, Rect, Shape, Stroke, Vec2, pos2, vec2};

/// Places grid points on the screen, on whole pixels so lines stay sharp.
struct Grid<'a> {
    p: &'a Painter,
    /// Screen position of grid point (8, 8).
    c: Pos2,
    /// Points per grid unit.
    k: f32,
    ppp: f32,
    st: Stroke,
}

impl<'a> Grid<'a> {
    fn new(p: &'a Painter, c: Pos2, s: f32, col: Color32) -> Self {
        let ppp = p.ctx().pixels_per_point();
        let px = (1.2 * ppp).round().max(1.0);
        // A line an odd number of pixels wide is sharp when it runs through
        // pixel centers; an even one, along pixel edges.
        let half = if px as u32 % 2 == 1 { 0.5 } else { 0.0 };
        let snap = |v: f32| ((v * ppp - half).round() + half) / ppp;
        Self { p, c: pos2(snap(c.x), snap(c.y)), k: s / 16.0, ppp, st: Stroke::new(px / ppp, col) }
    }

    fn at(&self, x: f32, y: f32) -> Pos2 {
        let d = |v: f32| ((v - 8.0) * self.k * self.ppp).round() / self.ppp;
        pos2(self.c.x + d(x), self.c.y + d(y))
    }

    /// Off the pixel grid, for curves.
    fn free(&self, x: f32, y: f32) -> Pos2 {
        self.c + vec2(x - 8.0, y - 8.0) * self.k
    }

    fn line(&self, pts: &[(f32, f32)]) {
        self.p.add(Shape::line(pts.iter().map(|(x, y)| self.at(*x, *y)).collect(), self.st));
    }

    fn closed(&self, pts: &[(f32, f32)]) {
        self.p.add(Shape::closed_line(pts.iter().map(|(x, y)| self.at(*x, *y)).collect(), self.st));
    }

    fn fill(&self, pts: &[(f32, f32)]) {
        self.p.add(Shape::convex_polygon(pts.iter().map(|(x, y)| self.at(*x, *y)).collect(), self.st.color, Stroke::NONE));
    }

    /// Part of a circle, angles in radians (0 = right, clockwise).
    fn arc(&self, x: f32, y: f32, r: f32, from: f32, to: f32) {
        let n = 24;
        let c = self.free(x, y);
        let pts = (0..=n).map(|i| c + Vec2::angled(from + (to - from) * i as f32 / n as f32) * r * self.k).collect();
        self.p.add(Shape::line(pts, self.st));
    }

    fn circle(&self, x: f32, y: f32, r: f32) {
        self.p.circle_stroke(self.at(x, y), r * self.k, self.st);
    }

    fn dot(&self, x: f32, y: f32, r: f32) {
        self.p.circle_filled(self.at(x, y), r * self.k, self.st.color);
    }
}

// --- Solid playback shapes. `s` is the height of the shape itself. ----------

pub fn play(p: &Painter, c: Pos2, s: f32, col: Color32) {
    let h = s * 0.5;
    p.add(Shape::convex_polygon(
        vec![pos2(c.x - h * 0.7, c.y - h), pos2(c.x + h * 0.95, c.y), pos2(c.x - h * 0.7, c.y + h)],
        col,
        Stroke::NONE,
    ));
}

pub fn pause(p: &Painter, c: Pos2, s: f32, col: Color32) {
    let ppp = p.ctx().pixels_per_point();
    let snap = |v: f32| (v * ppp).round() / ppp;
    let (w, h) = (snap(s * 0.28).max(1.0 / ppp), snap(s * 0.5));
    let (gap, x, y) = (snap(s * 0.16), snap(c.x), snap(c.y));
    p.rect_filled(Rect::from_min_max(pos2(x - gap - w, y - h), pos2(x - gap, y + h)), 0.5, col);
    p.rect_filled(Rect::from_min_max(pos2(x + gap, y - h), pos2(x + gap + w, y + h)), 0.5, col);
}

/// dir = -1 for previous, +1 for next.
pub fn skip(p: &Painter, c: Pos2, s: f32, col: Color32, dir: f32) {
    let h = s * 0.42;
    let tip = c.x + dir * h * 0.55;
    let back = c.x - dir * h * 0.75;
    p.add(Shape::convex_polygon(
        vec![pos2(back, c.y - h), pos2(tip, c.y), pos2(back, c.y + h)],
        col,
        Stroke::NONE,
    ));
    let bar_x = tip + dir * s * 0.1;
    p.line_segment([pos2(bar_x, c.y - h), pos2(bar_x, c.y + h)], Stroke::new(s * 0.13, col));
}

// --- Outline icons on the grid ----------------------------------------------

pub fn chevron(p: &Painter, c: Pos2, s: f32, col: Color32, open: bool) {
    let g = Grid::new(p, c, s, col);
    if open {
        g.line(&[(5.0, 6.5), (8.0, 9.5), (11.0, 6.5)]);
    } else {
        g.line(&[(6.5, 5.0), (9.5, 8.0), (6.5, 11.0)]);
    }
}

pub fn heart(p: &Painter, c: Pos2, s: f32, col: Color32, filled: bool) {
    let g = Grid::new(p, c, s, col);
    // Classic parametric heart, scaled to the grid's live area.
    let n = 48;
    let k = s * 0.75 / 32.0;
    let pts: Vec<Pos2> = (0..n)
        .map(|i| {
            let t = i as f32 / n as f32 * TAU;
            let x = 16.0 * t.sin().powi(3);
            let y = 13.0 * t.cos() - 5.0 * (2.0 * t).cos() - 2.0 * (3.0 * t).cos() - (4.0 * t).cos();
            pos2(g.c.x + x * k, g.c.y - y * k - s * 0.01)
        })
        .collect();
    if filled {
        // Not convex, so fill as a fan of triangles from an interior point.
        let mut mesh = Mesh::default();
        mesh.colored_vertex(g.c, col);
        for pt in &pts {
            mesh.colored_vertex(*pt, col);
        }
        for i in 0..n as u32 {
            mesh.add_triangle(0, 1 + i, 1 + (i + 1) % n as u32);
        }
        p.add(Shape::mesh(mesh));
    }
    // As two halves: a single closed line grows spikes at the heart's two
    // sharp points.
    let right = pts[..=n / 2].to_vec();
    let mut left = pts[n / 2..].to_vec();
    left.push(pts[0]);
    for half in [right, left] {
        p.add(Shape::line(half, g.st));
    }
}

pub fn shuffle(p: &Painter, c: Pos2, s: f32, col: Color32) {
    let g = Grid::new(p, c, s, col);
    // Two crossing paths with arrowheads on the right.
    g.line(&[(2.0, 4.5), (5.0, 4.5), (10.5, 11.5), (14.0, 11.5)]);
    g.line(&[(2.0, 11.5), (5.0, 11.5), (10.5, 4.5), (14.0, 4.5)]);
    for y in [4.5, 11.5] {
        g.line(&[(12.0, y - 2.0), (14.0, y), (12.0, y + 2.0)]);
    }
}

/// Two arrows chasing each other.
pub fn repeat(p: &Painter, c: Pos2, s: f32, col: Color32) {
    let g = Grid::new(p, c, s, col);
    for flip in [false, true] {
        let f = |pts: &[(f32, f32)]| {
            let pts: Vec<(f32, f32)> = pts.iter().map(|(x, y)| if flip { (16.0 - x, 16.0 - y) } else { (*x, *y) }).collect();
            g.line(&pts);
        };
        f(&[(2.5, 8.0), (2.5, 5.5), (4.5, 3.5), (13.0, 3.5)]);
        f(&[(11.0, 1.5), (13.0, 3.5), (11.0, 5.5)]);
    }
}

/// A pushpin; solid while pinned.
pub fn pin(p: &Painter, c: Pos2, s: f32, col: Color32, pinned: bool) {
    let g = Grid::new(p, c, s, col);
    if pinned {
        g.fill(&[(6.0, 2.0), (10.0, 2.0), (10.0, 6.0), (6.0, 6.0)]);
        g.fill(&[(6.0, 6.0), (10.0, 6.0), (12.0, 9.0), (4.0, 9.0)]);
    }
    g.closed(&[(6.0, 2.0), (10.0, 2.0), (10.0, 6.0), (12.0, 9.0), (4.0, 9.0), (6.0, 6.0)]);
    g.line(&[(8.0, 9.0), (8.0, 14.0)]);
}

pub fn speaker(p: &Painter, c: Pos2, s: f32, col: Color32, level: f32) {
    let g = Grid::new(p, c, s, col);
    g.closed(&[(2.0, 6.0), (5.0, 6.0), (8.5, 3.0), (8.5, 13.0), (5.0, 10.0), (2.0, 10.0)]);
    if level <= 0.0 {
        g.line(&[(10.5, 6.25), (14.0, 9.75)]);
        g.line(&[(10.5, 9.75), (14.0, 6.25)]);
        return;
    }
    g.arc(8.5, 8.0, 2.5, -PI * 0.3, PI * 0.3);
    if level >= 0.5 {
        g.arc(8.5, 8.0, 5.0, -PI * 0.3, PI * 0.3);
    }
}

pub fn search(p: &Painter, c: Pos2, s: f32, col: Color32) {
    let g = Grid::new(p, c, s, col);
    g.circle(7.0, 7.0, 4.25);
    p.line_segment([g.free(10.1, 10.1), g.free(13.6, 13.6)], g.st);
}

const FOLDER: [(f32, f32); 6] = [(2.0, 4.0), (6.0, 4.0), (7.5, 5.5), (14.0, 5.5), (14.0, 13.0), (2.0, 13.0)];

pub fn folder(p: &Painter, c: Pos2, s: f32, col: Color32) {
    Grid::new(p, c, s, col).closed(&FOLDER);
}

pub fn folder_plus(p: &Painter, c: Pos2, s: f32, col: Color32) {
    let g = Grid::new(p, c, s, col);
    g.closed(&FOLDER);
    let m = g.at(8.0, 9.25);
    let d = (2.0 * g.k * g.ppp).round() / g.ppp;
    p.line_segment([m - vec2(d, 0.0), m + vec2(d, 0.0)], g.st);
    p.line_segment([m - vec2(0.0, d), m + vec2(0.0, d)], g.st);
}

pub fn warning(p: &Painter, c: Pos2, s: f32, col: Color32) {
    let g = Grid::new(p, c, s, col);
    g.closed(&[(8.0, 2.5), (14.0, 13.0), (2.0, 13.0)]);
    g.line(&[(8.0, 6.5), (8.0, 9.5)]);
    g.dot(8.0, 11.2, 0.8);
}

pub fn music_note(p: &Painter, c: Pos2, s: f32, col: Color32) {
    let g = Grid::new(p, c, s, col);
    g.line(&[(6.0, 11.5), (6.0, 4.0), (13.0, 2.5), (13.0, 10.0)]);
    g.line(&[(6.0, 6.5), (13.0, 5.0)]);
    g.circle(4.25, 11.75, 1.75);
    g.circle(11.25, 10.25, 1.75);
}

pub fn video(p: &Painter, c: Pos2, s: f32, col: Color32) {
    let g = Grid::new(p, c, s, col);
    g.closed(&[(2.0, 4.5), (10.0, 4.5), (10.0, 11.5), (2.0, 11.5)]);
    g.line(&[(10.0, 7.0), (14.0, 5.0), (14.0, 11.0), (10.0, 9.0)]);
}

/// Recently used.
pub fn clock(p: &Painter, c: Pos2, s: f32, col: Color32) {
    let g = Grid::new(p, c, s, col);
    g.circle(8.0, 8.0, 6.0);
    g.line(&[(8.0, 4.5), (8.0, 8.0), (10.5, 9.5)]);
}

/// An artist's palette with four dots of paint.
pub fn palette(p: &Painter, c: Pos2, s: f32, col: Color32) {
    let g = Grid::new(p, c, s, col);
    // A round outline that dents in at the lower right, where the thumb goes.
    let r = 6.0;
    let pts: Vec<Pos2> = (0..40)
        .map(|i| {
            let a = i as f32 / 40.0 * TAU;
            let off = (a - PI * 0.25).sin().atan2((a - PI * 0.25).cos()).abs();
            let d = r * (1.0 - 0.42 * (-(off / 0.42).powi(2)).exp());
            g.free(8.0 + d * a.cos(), 8.0 + d * a.sin())
        })
        .collect();
    p.add(Shape::closed_line(pts, g.st));
    for (dx, dy) in [(-0.48, -0.10), (-0.16, -0.50), (0.38, -0.38), (-0.26, 0.42)] {
        p.circle_filled(g.free(8.0 + r * dx, 8.0 + r * dy), 1.0 * g.k, col);
    }
}

/// A four-point sparkle with a small one beside it: "AI".
pub fn sparkle(p: &Painter, c: Pos2, s: f32, col: Color32) {
    let g = Grid::new(p, c, s, col);
    for (center, r) in [(g.free(6.75, 9.0), 5.0 * g.k), (g.free(12.5, 3.75), 2.25 * g.k)] {
        // Points at the four tips, pinched in between; the shape is
        // concave, so fill it as a fan of triangles from the center.
        let pts: Vec<Pos2> = (0..8)
            .map(|i| {
                let a = -PI * 0.5 + PI * 0.25 * i as f32;
                center + Vec2::angled(a) * if i % 2 == 0 { r } else { r * 0.38 }
            })
            .collect();
        let mut mesh = Mesh::default();
        mesh.colored_vertex(center, col);
        for pt in &pts {
            mesh.colored_vertex(*pt, col);
        }
        for i in 0..8 {
            mesh.add_triangle(0, 1 + i, 1 + (i + 1) % 8);
        }
        p.add(Shape::mesh(mesh));
        // A hairline around it smooths the edges.
        let mut ring = pts;
        ring.push(ring[0]);
        p.add(Shape::line(ring, Stroke::new(0.5 / g.ppp, col)));
    }
}

/// An eye with a slash through it: "hidden".
pub fn eye_off(p: &Painter, c: Pos2, s: f32, col: Color32) {
    let g = Grid::new(p, c, s, col);
    let lid = |dir: f32| -> Vec<Pos2> {
        (0..=16).map(|i| i as f32 / 16.0).map(|t| g.free(2.0 + 12.0 * t, 8.0 + dir * 4.0 * (PI * t).sin())).collect()
    };
    p.add(Shape::line(lid(-1.0), g.st));
    p.add(Shape::line(lid(1.0), g.st));
    g.circle(8.0, 8.0, 1.75);
    p.line_segment([g.free(3.0, 13.0), g.free(13.0, 3.0)], g.st);
}

/// A counter-clockwise arrow: "bring back".
pub fn restore(p: &Painter, c: Pos2, s: f32, col: Color32) {
    let g = Grid::new(p, c, s, col);
    g.arc(8.0, 8.5, 5.0, -PI * 0.8, PI * 0.8);
    // The arrowhead, at the arc's upper-left end.
    g.line(&[(3.5, 2.0), (3.5, 5.5), (7.0, 5.5)]);
}

pub fn plus(p: &Painter, c: Pos2, s: f32, col: Color32) {
    let g = Grid::new(p, c, 16.0, col);
    let d = (s * 0.5 * g.ppp).round() / g.ppp;
    p.line_segment([g.c - vec2(d, 0.0), g.c + vec2(d, 0.0)], g.st);
    p.line_segment([g.c - vec2(0.0, d), g.c + vec2(0.0, d)], g.st);
}

/// An ×, `s` across.
pub fn cross(p: &Painter, c: Pos2, s: f32, col: Color32) {
    let g = Grid::new(p, c, 16.0, col);
    let d = s * 0.5;
    p.line_segment([g.c + vec2(-d, -d), g.c + vec2(d, d)], g.st);
    p.line_segment([g.c + vec2(-d, d), g.c + vec2(d, -d)], g.st);
}

pub fn pencil(p: &Painter, c: Pos2, s: f32, col: Color32) {
    let g = Grid::new(p, c, s, col);
    // Pointing at the lower left.
    let f = |pts: &[(f32, f32)]| pts.iter().map(|(x, y)| g.free(*x, *y)).collect::<Vec<_>>();
    p.add(Shape::closed_line(f(&[(11.0, 2.5), (13.5, 5.0), (5.5, 13.0), (2.5, 13.5), (3.0, 10.5)]), g.st));
    p.add(Shape::line(f(&[(9.0, 4.5), (11.5, 7.0)]), g.st));
}

pub fn trash(p: &Painter, c: Pos2, s: f32, col: Color32) {
    let g = Grid::new(p, c, s, col);
    g.line(&[(2.5, 4.5), (13.5, 4.5)]);
    g.line(&[(6.0, 4.5), (6.0, 2.5), (10.0, 2.5), (10.0, 4.5)]);
    g.line(&[(4.0, 4.5), (4.5, 13.5), (11.5, 13.5), (12.0, 4.5)]);
    g.line(&[(8.0, 7.0), (8.0, 11.0)]);
}

/// Settings: two sliders.
pub fn sliders(p: &Painter, c: Pos2, s: f32, col: Color32) {
    let g = Grid::new(p, c, s, col);
    for (y, knob) in [(5.0, 10.0), (11.0, 6.0)] {
        g.line(&[(2.0, y), (knob - 2.0, y)]);
        g.line(&[(knob + 2.0, y), (14.0, y)]);
        g.circle(knob, y, 2.0);
    }
}

pub fn eyedropper(p: &Painter, c: Pos2, s: f32, col: Color32) {
    let g = Grid::new(p, c, s, col);
    // Tip at the lower left, bulb at the upper right.
    let at = |along: f32, side: f32| g.c + vec2(along + side, -along + side) * s * 0.36;
    p.add(Shape::line(vec![at(0.35, -0.3), at(-0.85, -0.3), at(-1.2, 0.0), at(-0.85, 0.3), at(0.35, 0.3)], g.st));
    p.line_segment([at(0.35, -0.62), at(0.35, 0.62)], g.st);
    p.line_segment([at(0.5, 0.0), at(1.05, 0.0)], Stroke::new(s * 0.26, col));
    p.circle_filled(at(1.05, 0.0), s * 0.13, col);
}
