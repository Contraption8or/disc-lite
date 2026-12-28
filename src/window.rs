//! Remembering where the window was. Everything is in physical pixels, so
//! it comes back right on monitors with different scaling.

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use serde::{Deserialize, Serialize};
use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTONULL, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint, MonitorFromRect,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GA_ROOT, GetAncestor, GetWindowRect, IsIconic, IsZoomed, SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos, WindowFromPoint,
};

/// The window's place when it isn't maximized, and whether it was.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Place {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    #[serde(default)]
    pub maximized: bool,
}

fn hwnd(h: &impl HasWindowHandle) -> Option<HWND> {
    match h.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(w) => Some(w.hwnd.get() as HWND),
        _ => None,
    }
}

/// Is the window at this screen position Disc's own?
pub fn is_ours_at(h: &impl HasWindowHandle, x: i32, y: i32) -> bool {
    // SAFETY: plain queries; null windows are fine for both.
    hwnd(h).is_some_and(|ours| unsafe { GetAncestor(WindowFromPoint(POINT { x, y }), GA_ROOT) } == ours)
}

/// Where the window is now. While it's maximized or minimized, `last`'s
/// position is kept.
pub fn current(h: &impl HasWindowHandle, last: Option<Place>) -> Option<Place> {
    let hwnd = hwnd(h)?;
    // SAFETY: hwnd is our own live window; `r` outlives the call.
    unsafe {
        if IsIconic(hwnd) != 0 {
            return last;
        }
        if IsZoomed(hwnd) != 0 {
            return last.map(|p| Place { maximized: true, ..p });
        }
        let mut r = RECT::default();
        if GetWindowRect(hwnd, &mut r) == 0 {
            return last;
        }
        Some(Place { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top, maximized: false })
    }
}

/// Puts the window back (before it's first shown). If the monitor it was on
/// is gone, it goes in the middle of the main one.
pub fn restore(h: &impl HasWindowHandle, place: Place) {
    let Some(hwnd) = hwnd(h) else { return };
    if place.w <= 0 || place.h <= 0 {
        return;
    }
    // SAFETY: hwnd is our own live window; the structs outlive the calls.
    unsafe {
        // The strip you'd grab to move it has to be on a screen.
        let bar = RECT { left: place.x + 60, top: place.y + 4, right: place.x + place.w - 60, bottom: place.y + 30 };
        let there = !MonitorFromRect(&bar, MONITOR_DEFAULTTONULL).is_null();
        let monitor = if there { MonitorFromRect(&bar, MONITOR_DEFAULTTONEAREST) } else { MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY) };
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return;
        }
        let p = fit(place, (info.rcWork.left, info.rcWork.top, info.rcWork.right, info.rcWork.bottom), !there);
        // Twice: moving to a monitor with other scaling resizes the window.
        for _ in 0..2 {
            SetWindowPos(hwnd, std::ptr::null_mut(), p.x, p.y, p.w, p.h, SWP_NOZORDER | SWP_NOACTIVATE);
        }
    }
}

/// No bigger than the screen (left, top, right, bottom), and centered on it
/// if asked.
fn fit(p: Place, work: (i32, i32, i32, i32), center: bool) -> Place {
    let (l, t, r, b) = work;
    let (w, h) = (p.w.min(r - l), p.h.min(b - t));
    if center {
        return Place { x: l + (r - l - w) / 2, y: t + (b - t - h) / 2, w, h, ..p };
    }
    Place { w, h, ..p }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fits_the_screen() {
        let screen = (0, 0, 1920, 1040);
        let p = Place { x: -1500, y: 40, w: 1280, h: 800, maximized: true };
        assert_eq!(fit(p, screen, true), Place { x: 320, y: 120, w: 1280, h: 800, maximized: true });
        assert_eq!(fit(p, screen, false), p, "left alone when it's on a screen");
        assert_eq!(fit(Place { w: 3000, h: 2000, ..p }, screen, true), Place { x: 0, y: 0, w: 1920, h: 1040, maximized: true });
    }
}
