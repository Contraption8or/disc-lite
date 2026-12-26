//! Mouse wheel feel: how far each notch goes (separately for the track list
//! and the folder list), how long the list keeps drifting afterwards, and an
//! optional boost for fast spins.
//!
//! egui's own wheel smoothing is fixed, so [`Glide`] takes the wheel events
//! out of the input before egui sees them and feeds the movement back in,
//! one frame's worth at a time.

use eframe::egui::{self, Event, MouseWheelUnit, TouchPhase, Vec2};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScrollSettings {
    /// Multipliers; 1 = normal.
    pub tracks: f32,
    pub folders: f32,
    /// 0 = stops dead, 1 = glides for more than a second.
    pub drift: f32,
    /// 0..1: how much extra distance fast spinning adds.
    pub boost: f32,
}

impl Default for ScrollSettings {
    fn default() -> Self {
        Self { tracks: 1.0, folders: 1.0, drift: 0.25, boost: 0.0 }
    }
}

pub const MIN_SPEED: f32 = 0.25;
pub const MAX_SPEED: f32 = 4.0;

/// Slider position (0..1) <-> speed; the middle is normal speed.
pub fn speed_at(t: f32) -> f32 {
    let s = MIN_SPEED * (MAX_SPEED / MIN_SPEED).powf(t.clamp(0.0, 1.0));
    (s * 20.0).round() / 20.0
}

pub fn slider_at(speed: f32) -> f32 {
    ((speed.clamp(MIN_SPEED, MAX_SPEED) / MIN_SPEED).ln() / (MAX_SPEED / MIN_SPEED).ln()).clamp(0.0, 1.0)
}

/// What the pointer is over.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Area {
    Tracks,
    Folders,
    Other,
}

/// Points per wheel notch at normal speed.
const NOTCH: f32 = 40.0;

#[derive(Default)]
pub struct Glide {
    /// Distance still to go.
    left: Vec2,
    area: Option<Area>,
    last_notch: f64,
    last_frame: f64,
    /// Fast notches in a row, for the boost.
    streak: f32,
}

impl Glide {
    /// Replaces this frame's wheel events with the glide's movement.
    /// Returns true while there's more to come (keep repainting).
    pub fn filter(&mut self, raw: &mut egui::RawInput, s: &ScrollSettings, area: Area, page: f32) -> bool {
        let now = raw.time.unwrap_or(self.last_frame + 1.0 / 60.0);
        // Moving to another list, or pressing anything, stops the glide.
        let pressed = raw.events.iter().any(|e| matches!(e, Event::PointerButton { pressed: true, .. }));
        if pressed || self.area != Some(area) {
            self.left = Vec2::ZERO;
            self.streak = 0.0;
            self.area = Some(area);
        }
        let was_moving = self.left != Vec2::ZERO;
        let mut modifiers = egui::Modifiers::NONE;
        raw.events.retain(|e| {
            let Event::MouseWheel { unit, delta, modifiers: m, .. } = e else { return true };
            // Ctrl+wheel is zoom: not ours.
            if m.command || m.ctrl {
                return true;
            }
            modifiers = *m;
            let (speed, boost) = match area {
                Area::Tracks => (s.tracks, s.boost),
                Area::Folders => (s.folders, s.boost),
                Area::Other => (1.0, 0.0),
            };
            let speed = if speed.is_finite() { speed.clamp(MIN_SPEED, MAX_SPEED) } else { 1.0 };
            let step = match unit {
                MouseWheelUnit::Point => *delta,
                MouseWheelUnit::Line => *delta * NOTCH,
                MouseWheelUnit::Page => *delta * page,
            };
            self.streak = if now - self.last_notch < 0.12 { (self.streak + 1.0).min(8.0) } else { 0.0 };
            self.last_notch = now;
            let step = step * speed * (1.0 + boost.clamp(0.0, 1.0) * self.streak * 0.35);
            // Turning the wheel back takes effect right away.
            if self.left.dot(step) < 0.0 {
                self.left = Vec2::ZERO;
            }
            self.left += step;
            false
        });
        // After a quiet spell the first frame counts as a normal one.
        let dt = if was_moving { (now - self.last_frame).clamp(0.0, 0.1) as f32 } else { 1.0 / 60.0 };
        self.last_frame = now;
        if self.left == Vec2::ZERO {
            return false;
        }
        let drift = s.drift.clamp(0.0, 1.0);
        let step = if drift == 0.0 || self.left.length() < 0.5 {
            self.left
        } else {
            self.left * (1.0 - (-dt / (0.01 + 0.34 * drift.powf(1.5))).exp())
        };
        self.left -= step;
        // "Start" marks it as already smooth, so egui passes it on as is.
        for (phase, delta) in [(TouchPhase::Start, Vec2::ZERO), (TouchPhase::Move, step)] {
            raw.events.push(Event::MouseWheel { unit: MouseWheelUnit::Point, delta, phase, source: egui::MouseWheelSource::Unknown, modifiers });
        }
        self.left != Vec2::ZERO
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notch(y: f32) -> Event {
        Event::MouseWheel {
            unit: MouseWheelUnit::Line,
            delta: egui::vec2(0.0, y),
            phase: TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: egui::Modifiers::NONE,
        }
    }

    /// Spins the wheel once; returns (distance, frames it took).
    fn spin(g: &mut Glide, s: &ScrollSettings, area: Area) -> (f32, usize) {
        let mut total = 0.0;
        for i in 0..1000 {
            let mut raw = egui::RawInput { time: Some(g.last_frame + 1.0 / 60.0), ..Default::default() };
            if i == 0 {
                raw.time = Some(g.last_frame + 5.0);
                raw.events.push(notch(-1.0));
            }
            let more = g.filter(&mut raw, s, area, 800.0);
            total += raw.events.iter().map(|e| if let Event::MouseWheel { delta, .. } = e { delta.y } else { 0.0 }).sum::<f32>();
            if !more {
                return (total, i + 1);
            }
        }
        panic!("never stopped");
    }

    #[test]
    fn speed_is_per_list_and_drift_only_changes_time() {
        let mut g = Glide::default();
        let s = ScrollSettings { tracks: 2.0, folders: 0.5, drift: 0.0, boost: 0.0 };
        assert_eq!(spin(&mut g, &s, Area::Tracks), (-80.0, 1));
        assert_eq!(spin(&mut g, &s, Area::Folders), (-20.0, 1));
        let mut frames = 1;
        for drift in [0.25, 0.6, 1.0] {
            let (d, n) = spin(&mut g, &ScrollSettings { drift, ..s }, Area::Tracks);
            assert!((d + 80.0).abs() < 0.01, "{d}");
            assert!(n > frames, "drift {drift} took {n} frames");
            frames = n;
        }
    }

    #[test]
    fn boost_needs_fast_spinning() {
        let run = |gap: f64| {
            let mut g = Glide::default();
            let s = ScrollSettings { drift: 0.0, boost: 1.0, ..Default::default() };
            let mut total = 0.0;
            for i in 0..5 {
                let mut raw = egui::RawInput { time: Some(10.0 + i as f64 * gap), events: vec![notch(1.0)], ..Default::default() };
                g.filter(&mut raw, &s, Area::Tracks, 800.0);
                total += raw.events.iter().map(|e| if let Event::MouseWheel { delta, .. } = e { delta.y } else { 0.0 }).sum::<f32>();
            }
            total
        };
        assert_eq!(run(0.5), 200.0);
        assert!(run(0.03) > 300.0);
    }

    #[test]
    fn clicking_or_leaving_stops_the_glide() {
        let s = ScrollSettings { drift: 1.0, ..Default::default() };
        for click in [true, false] {
            let mut g = Glide::default();
            let mut raw = egui::RawInput { time: Some(1.0), events: vec![notch(1.0)], ..Default::default() };
            assert!(g.filter(&mut raw, &s, Area::Tracks, 800.0));
            let mut raw = egui::RawInput { time: Some(1.02), ..Default::default() };
            if click {
                raw.events.push(Event::PointerButton { pos: egui::Pos2::ZERO, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE });
            }
            assert!(!g.filter(&mut raw, &s, if click { Area::Tracks } else { Area::Folders }, 800.0));
        }
    }

    #[test]
    fn slider_middle_is_normal() {
        assert_eq!(speed_at(0.5), 1.0);
        assert_eq!((speed_at(0.0), speed_at(1.0)), (MIN_SPEED, MAX_SPEED));
        assert!((slider_at(1.0) - 0.5).abs() < 1e-6);
    }
}
