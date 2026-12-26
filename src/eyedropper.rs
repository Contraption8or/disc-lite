//! Picking a color from anywhere on the screen, for the theme editor.
//!
//! A window covering every monitor shows a still picture of the screen, so
//! clicks land there and not in whatever is underneath. A magnifier follows
//! the pointer. Click picks; Esc, right-click or switching away cancels.
//! It's a plain Win32 window on its own thread; egui never sees it.

use std::cell::Cell;
use std::ptr::{null, null_mut};

use crossbeam_channel::Receiver;
use eframe::egui::Color32;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::w;

/// Starts picking. The receiver gets the color, or None if cancelled.
pub fn start(ctx: &eframe::egui::Context) -> Receiver<Option<Color32>> {
    let (tx, rx) = crossbeam_channel::bounded(1);
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let picked = Snapshot::of_screen().and_then(|s| run(&s));
        let _ = tx.send(picked);
        ctx.request_repaint();
    });
    rx
}

/// A picture in memory, and where on the desktop it belongs.
struct Snapshot {
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

impl Snapshot {
    fn new(x: i32, y: i32, w: i32, h: i32, draw: impl FnOnce(HDC, HDC)) -> Option<Self> {
        // SAFETY: every handle is checked, and released here or in Drop.
        unsafe {
            let screen = GetDC(null_mut());
            if screen.is_null() {
                return None;
            }
            let dc = CreateCompatibleDC(screen);
            let bitmap = CreateCompatibleBitmap(screen, w, h);
            if dc.is_null() || bitmap.is_null() {
                DeleteObject(bitmap);
                DeleteDC(dc);
                ReleaseDC(null_mut(), screen);
                return None;
            }
            let old = SelectObject(dc, bitmap);
            draw(dc, screen);
            ReleaseDC(null_mut(), screen);
            Some(Self { dc, bitmap, old, x, y, w, h })
        }
    }

    /// All monitors.
    fn of_screen() -> Option<Self> {
        // SAFETY: plain queries and a copy between two valid DCs.
        unsafe {
            let (x, y) = (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN));
            let (w, h) = (GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN));
            let mut ok = false;
            let s = Self::new(x, y, w, h, |dc, screen| ok = BitBlt(dc, 0, 0, w, h, screen, x, y, SRCCOPY | CAPTUREBLT) != 0)?;
            ok.then_some(s)
        }
    }
}

impl Drop for Snapshot {
    fn drop(&mut self) {
        // SAFETY: created in `new`, released once.
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}

/// What the window procedure works with; one picker per thread.
#[derive(Clone, Copy)]
struct State {
    pic: HDC,
    size: (i32, i32),
    origin: (i32, i32),
    at: (i32, i32),
    /// The button went down here, so its release is a click on this window.
    pressed: bool,
    done: bool,
    picked: Option<Color32>,
    back_to: HWND,
}

thread_local!(static STATE: Cell<Option<State>> = const { Cell::new(None) });

const CLASS: windows_sys::core::PCWSTR = w!("DiscLiteEyedropper");

fn run(s: &Snapshot) -> Option<Color32> {
    // SAFETY: the window lives and dies inside this call, on this thread,
    // and `s` outlives it.
    unsafe {
        let module = GetModuleHandleW(null());
        // Fails when it's already registered from last time: fine.
        RegisterClassW(&WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: module,
            hIcon: null_mut(),
            hCursor: LoadCursorW(null_mut(), IDC_CROSS),
            hbrBackground: null_mut(),
            lpszMenuName: null(),
            lpszClassName: CLASS,
        });
        let mut p = POINT { x: 0, y: 0 };
        GetCursorPos(&mut p);
        STATE.set(Some(State {
            pic: s.dc,
            size: (s.w, s.h),
            origin: (s.x, s.y),
            at: ((p.x - s.x).clamp(0, s.w - 1), (p.y - s.y).clamp(0, s.h - 1)),
            pressed: false,
            done: false,
            picked: None,
            back_to: GetForegroundWindow(),
        }));
        let hwnd = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW, CLASS, w!("Pick a color"), WS_POPUP, s.x, s.y, s.w, s.h, null_mut(), null_mut(), module, null());
        if hwnd.is_null() {
            STATE.set(None);
            return None;
        }
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            DispatchMessageW(&msg);
        }
        STATE.take().and_then(|s| s.picked)
    }
}

/// The color at a point of the picture.
fn color_at(s: &State, (x, y): (i32, i32)) -> Color32 {
    // SAFETY: the picture's DC is valid while the window is.
    let c = unsafe { GetPixel(s.pic, x.clamp(0, s.size.0 - 1), y.clamp(0, s.size.1 - 1)) };
    Color32::from_rgb(c as u8, (c >> 8) as u8, (c >> 16) as u8)
}

fn finish(hwnd: HWND, mut s: State, picked: Option<Color32>) {
    s.done = true;
    s.picked = picked;
    STATE.set(Some(s));
    // SAFETY: our own window; handing focus back to where it was.
    unsafe {
        if !s.back_to.is_null() {
            SetForegroundWindow(s.back_to);
        }
        DestroyWindow(hwnd);
    }
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let Some(mut s) = STATE.get() else { return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) } };
    let point = (lparam as i16 as i32, (lparam >> 16) as i16 as i32);
    // SAFETY: standard message handling on our own window.
    unsafe {
        match msg {
            WM_DESTROY => PostQuitMessage(0),
            WM_PAINT => {
                let mut ps: PAINTSTRUCT = std::mem::zeroed();
                let dc = BeginPaint(hwnd, &mut ps);
                paint(dc, &s, ps.rcPaint, lens_rect(hwnd, &s), unit(hwnd));
                EndPaint(hwnd, &ps);
            }
            WM_ERASEBKGND => return 1,
            WM_DPICHANGED => {}
            _ if s.done => return DefWindowProcW(hwnd, msg, wparam, lparam),
            WM_MOUSEMOVE => {
                let before = lens_rect(hwnd, &s);
                s.at = (point.0.clamp(0, s.size.0 - 1), point.1.clamp(0, s.size.1 - 1));
                STATE.set(Some(s));
                InvalidateRect(hwnd, &before, 0);
                InvalidateRect(hwnd, &lens_rect(hwnd, &s), 0);
            }
            WM_LBUTTONDOWN => {
                s.pressed = true;
                STATE.set(Some(s));
            }
            // Everything ends on a release, so that no half of a click or
            // key press is left over for the window underneath.
            WM_LBUTTONUP if s.pressed => finish(hwnd, s, Some(color_at(&s, point))),
            WM_RBUTTONUP => finish(hwnd, s, None),
            WM_KEYUP if wparam == VK_ESCAPE as usize => finish(hwnd, s, None),
            WM_ACTIVATE if wparam & 0xffff == WA_INACTIVE as usize => finish(hwnd, s, None),
            _ => return DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
    0
}

/// Pixels magnified each way (odd, so there's a middle one).
const CELLS: i32 = 13;

/// Size of a magnified pixel, by the display's scaling.
fn unit(hwnd: HWND) -> i32 {
    // SAFETY: a query on our own window.
    let dpi = unsafe { GetDpiForWindow(hwnd) }.max(96) as i32;
    9 * dpi / 96
}

/// Next to the pointer, flipped to stay on the same monitor.
fn lens_rect(hwnd: HWND, s: &State) -> RECT {
    let u = unit(hwnd);
    let (w, h, gap) = (CELLS * u + 2, CELLS * u + 2 + 3 * u, 2 * u);
    let mut m = RECT { left: 0, top: 0, right: s.size.0, bottom: s.size.1 };
    // SAFETY: plain queries.
    unsafe {
        let mon = MonitorFromPoint(POINT { x: s.at.0 + s.origin.0, y: s.at.1 + s.origin.1 }, MONITOR_DEFAULTTONEAREST);
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(mon, &mut info) != 0 {
            m.right = info.rcMonitor.right - s.origin.0;
            m.bottom = info.rcMonitor.bottom - s.origin.1;
        }
    }
    let x = if s.at.0 + gap + w > m.right { s.at.0 - gap - w } else { s.at.0 + gap };
    let y = if s.at.1 + gap + h > m.bottom { s.at.1 - gap - h } else { s.at.1 + gap };
    RECT { left: x, top: y, right: x + w, bottom: y + h }
}

fn paint(dc: HDC, s: &State, area: RECT, lens: RECT, u: i32) {
    let (w, h) = (area.right - area.left, area.bottom - area.top);
    if w <= 0 || h <= 0 {
        return;
    }
    // Drawn off screen first, so the magnifier doesn't flicker.
    // SAFETY: all objects are created, deselected and deleted right here.
    unsafe {
        let back = CreateCompatibleDC(dc);
        let bitmap = CreateCompatibleBitmap(dc, w, h);
        let old = SelectObject(back, bitmap);
        SetViewportOrgEx(back, -area.left, -area.top, null_mut());
        BitBlt(back, area.left, area.top, w, h, s.pic, area.left, area.top, SRCCOPY);

        let fill = |r: RECT, c: u32| {
            let b = CreateSolidBrush(c);
            FillRect(back, &r, b);
            DeleteObject(b);
        };
        let frame = |r: RECT, c: u32| {
            let b = CreateSolidBrush(c);
            FrameRect(back, &r, b);
            DeleteObject(b);
        };
        let grow = |r: RECT, d: i32| RECT { left: r.left - d, top: r.top - d, right: r.right + d, bottom: r.bottom + d };
        let (x, y, side, half) = (lens.left + 1, lens.top + 1, CELLS * u, CELLS / 2);
        fill(lens, 0x1c1a1a);
        SetStretchBltMode(back, COLORONCOLOR);
        // Past the edge of the screen there's nothing to copy: stays dark.
        StretchBlt(back, x, y, side, side, s.pic, s.at.0 - half, s.at.1 - half, CELLS, CELLS, SRCCOPY);
        // The pixel a click would pick.
        let mid = RECT { left: x + half * u, top: y + half * u, right: x + (half + 1) * u, bottom: y + (half + 1) * u };
        frame(grow(mid, 1), 0xffffff);
        frame(grow(mid, 2), 0x000000);

        // Its color, and the code for it.
        let c = color_at(s, s.at);
        let row = y + side;
        let sw = RECT { left: x + u, top: row + u * 3 / 4, right: x + u * 5 / 2, bottom: row + u * 9 / 4 };
        fill(sw, u32::from_le_bytes([c.r(), c.g(), c.b(), 0]));
        frame(sw, 0x808080);
        let font = CreateFontW(-u * 3 / 2, 0, 0, 0, FW_SEMIBOLD as i32, 0, 0, 0, DEFAULT_CHARSET as u32, 0, 0, CLEARTYPE_QUALITY as u32, 0, w!("Segoe UI"));
        let old_font = SelectObject(back, font);
        SetBkMode(back, TRANSPARENT as i32);
        SetTextColor(back, 0xf0f0f0);
        let text: Vec<u16> = crate::theme::hex(c).encode_utf16().collect();
        let mut tr = RECT { left: x + u * 13 / 4, top: row, right: lens.right, bottom: lens.bottom };
        DrawTextW(back, text.as_ptr(), text.len() as i32, &mut tr, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
        SelectObject(back, old_font);
        DeleteObject(font);
        frame(lens, 0x606060);

        BitBlt(dc, area.left, area.top, w, h, back, area.left, area.top, SRCCOPY);
        SelectObject(back, old);
        DeleteObject(bitmap);
        DeleteDC(back);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    use windows_sys::Win32::System::StationsAndDesktops::{CloseDesktop, CreateDesktopW, SetThreadDesktop};

    /// Blue-ish, with a different color for every pixel.
    fn test_color(x: i32, y: i32) -> u32 {
        (x as u32 & 0xff) | ((y as u32 & 0xff) << 8) | 0x800000
    }

    fn picture() -> Snapshot {
        Snapshot::new(0, 0, 400, 300, |dc, _| {
            for y in 0..300 {
                for x in 0..400 {
                    unsafe { SetPixel(dc, x, y, test_color(x, y)) };
                }
            }
        })
        .unwrap()
    }

    /// Runs the real window on a desktop of its own that's never shown, and
    /// sends it `messages`.
    fn drive(messages: &'static [(u32, usize, i32, i32)]) -> Option<Color32> {
        static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _guard = ONE_AT_A_TIME.lock().unwrap();
        let desk = unsafe { CreateDesktopW(w!("disc-lite-test"), null(), null(), 0, 0x1000_0000, null()) } as usize;
        assert_ne!(desk, 0);
        let window = std::thread::spawn(move || {
            assert_ne!(unsafe { SetThreadDesktop(desk as _) }, 0);
            run(&picture())
        });
        let sender = std::thread::spawn(move || unsafe {
            assert_ne!(SetThreadDesktop(desk as _), 0);
            let mut hwnd = null_mut();
            for _ in 0..200 {
                hwnd = FindWindowW(CLASS, null());
                if !hwnd.is_null() && IsWindowVisible(hwnd) != 0 {
                    break;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            assert!(!hwnd.is_null(), "the window never opened");
            for &(msg, wp, x, y) in messages {
                PostMessageW(hwnd, msg, wp, ((y << 16) | (x & 0xffff)) as isize);
            }
        });
        sender.join().unwrap();
        let picked = window.join().unwrap();
        unsafe { CloseDesktop(desk as _) };
        picked
    }

    /// Colors read from the snapshot are the ones on the screen.
    #[test]
    fn snapshot_matches_the_screen() {
        let s = Snapshot::of_screen().expect("no snapshot");
        assert!(s.w > 0 && s.h > 0);
        let screen = unsafe { GetDC(null_mut()) };
        // Most points, not all: things on the screen may be moving.
        let same = (0..100)
            .filter(|i| {
                let (x, y) = (s.w * (i % 10) / 10 + 3, s.h * (i / 10) / 10 + 3);
                unsafe { GetPixel(s.dc, x, y) == GetPixel(screen, x + s.x, y + s.y) }
            })
            .count();
        unsafe { ReleaseDC(null_mut(), screen) };
        assert!(same > 50, "{same} of 100");
    }

    #[test]
    fn click_picks_and_escape_cancels() {
        let want = Color32::from_rgb(120, 77, 0x80);
        assert_eq!(drive(&[(WM_MOUSEMOVE, 0, 50, 60), (WM_LBUTTONDOWN, 0, 120, 77), (WM_LBUTTONUP, 0, 120, 77)]), Some(want));
        // A release alone belongs to a click that began elsewhere.
        assert_eq!(drive(&[(WM_LBUTTONUP, 0, 5, 5), (WM_KEYUP, VK_ESCAPE as usize, 0, 0)]), None);
        assert_eq!(drive(&[(WM_RBUTTONUP, 0, 5, 5)]), None);
    }

    /// Set EYEDROPPER_PNG to a path to also save what was drawn.
    #[test]
    fn magnifier_shows_the_pixel_under_the_pointer() {
        let pic = picture();
        let s = State { pic: pic.dc, size: (400, 300), origin: (0, 0), at: (40, 50), pressed: false, done: false, picked: None, back_to: null_mut() };
        let u = 9;
        let lens = RECT { left: 60, top: 70, right: 60 + CELLS * u + 2, bottom: 70 + (CELLS + 3) * u + 2 };
        let all = RECT { left: 0, top: 0, right: 400, bottom: 300 };
        let out = Snapshot::new(0, 0, 400, 300, |dc, _| paint(dc, &s, all, lens, u)).unwrap();
        let at = |x, y| unsafe { GetPixel(out.dc, x, y) };
        assert_eq!(at(10, 10), test_color(10, 10)); // outside: untouched
        assert_eq!(at(61 + CELLS / 2 * u + u / 2, 71 + CELLS / 2 * u + u / 2), test_color(40, 50));
        assert_eq!(at(61 + u / 2, 71 + u / 2), test_color(40 - CELLS / 2, 50 - CELLS / 2));
        if let Ok(path) = std::env::var("EYEDROPPER_PNG") {
            let mut rgb = Vec::new();
            for y in 0..300 {
                for x in 0..400 {
                    rgb.extend_from_slice(&at(x, y).to_le_bytes()[..3]);
                }
            }
            let mut e = png::Encoder::new(std::fs::File::create(path).unwrap(), 400, 300);
            e.set_color(png::ColorType::Rgb);
            e.write_header().unwrap().write_image_data(&rgb).unwrap();
        }
    }
}
