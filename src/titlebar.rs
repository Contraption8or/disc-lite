//! Our own title bar. It has no fill of its own, so the theme's backdrop runs
//! through it and around the track list. The window
//! is undecorated, but moving still uses Windows' own move loop (so dragging
//! to a screen edge snaps), double-click maximizes, and the edges resize.

use eframe::egui::{self, Color32, CursorIcon, Id, Rect, ResizeDirection, Sense, Stroke, ViewportCommand, pos2, vec2};

use crate::theme::{self, Palette};

pub const HEIGHT: f32 = 32.0;
const BUTTON_W: f32 = 46.0;
/// How close to the window edge the pointer must be to resize.
const EDGE: f32 = 6.0;
/// Windows' own close-button red.
const CLOSE_RED: Color32 = Color32::from_rgb(0xc4, 0x2b, 0x1c);
const CLOSE_RED_PRESSED: Color32 = Color32::from_rgb(0x9b, 0x22, 0x16);

pub fn show(ui: &mut egui::Ui, ctx: &egui::Context) {
    let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
    let frame = egui::Frame::NONE;
    egui::Panel::top("titlebar").exact_size(HEIGHT).resizable(false).show_separator_line(false).frame(frame).show(ui, |ui| {
        let bar = ui.max_rect();
        let buttons_w = BUTTON_W * 3.0;
        let drag_rect = Rect::from_min_max(bar.min, pos2(bar.right() - buttons_w, bar.bottom()));

        // The empty part of the bar moves the window.
        let drag = ui.interact(drag_rect, Id::new("titlebar-drag"), Sense::click_and_drag());
        if drag.double_clicked() {
            ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
        } else if drag.drag_started_by(egui::PointerButton::Primary) {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }

        let mut x = bar.right() - buttons_w;
        let mut button = |kind: Button| {
            let r = Rect::from_min_size(pos2(x, bar.top()), vec2(BUTTON_W, HEIGHT));
            x += BUTTON_W;
            window_button(ui, ctx, r, kind, maximized)
        };
        if button(Button::Minimize).clicked() {
            ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
        }
        if button(Button::Maximize).clicked() {
            ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
        }
        if button(Button::Close).clicked() {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    });
    if !maximized {
        resize_edges(ctx);
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Button {
    Minimize,
    Maximize,
    Close,
}

fn window_button(ui: &mut egui::Ui, ctx: &egui::Context, r: Rect, kind: Button, maximized: bool) -> egui::Response {
    let id = Id::new(("window-button", kind as u8));
    let resp = ui.interact(r, id, Sense::click());
    let pressed = resp.is_pointer_button_down_on();
    // Short fades in and out, instead of the hover snapping on and off.
    let t = ctx.animate_bool_with_time(id.with("hover"), resp.hovered() || pressed, 0.12);
    let p = ui.painter();
    let (bg, fg) = if kind == Button::Close {
        let full = if pressed { CLOSE_RED_PRESSED } else { CLOSE_RED };
        (full.gamma_multiply(t), theme::mix(theme::TEXT2(), Color32::WHITE, t))
    } else {
        let full = if pressed { theme::ACTIVE() } else { theme::HOVER() };
        (full.gamma_multiply(t), theme::mix(theme::TEXT2(), theme::TEXT(), t))
    };
    if t > 0.0 {
        p.rect_filled(r, 0.0, bg);
    }
    // Icons drawn on whole pixels so the 1px lines stay crisp.
    let ppp = ctx.pixels_per_point();
    let snap = |v: f32| (v * ppp).round() / ppp + 0.5 / ppp;
    let c = pos2(snap(r.center().x), snap(r.center().y));
    let s = 5.0;
    let st = Stroke::new(1.0, fg);
    match kind {
        Button::Minimize => {
            p.line_segment([pos2(c.x - s, c.y), pos2(c.x + s, c.y)], st);
        }
        Button::Maximize if maximized => {
            // Restore: a square with another peeking out behind it.
            let front = Rect::from_min_max(pos2(c.x - s, c.y - s + 2.0), pos2(c.x + s - 2.0, c.y + s));
            p.rect_stroke(front, 1.0, st, egui::StrokeKind::Middle);
            p.line_segment([pos2(c.x - s + 2.0, c.y - s + 2.0), pos2(c.x - s + 2.0, c.y - s)], st);
            p.line_segment([pos2(c.x - s + 2.0, c.y - s), pos2(c.x + s, c.y - s)], st);
            p.line_segment([pos2(c.x + s, c.y - s), pos2(c.x + s, c.y + s - 2.0)], st);
            p.line_segment([pos2(c.x + s, c.y + s - 2.0), pos2(c.x + s - 2.0, c.y + s - 2.0)], st);
        }
        Button::Maximize => {
            let sq = Rect::from_min_max(pos2(c.x - s, c.y - s), pos2(c.x + s, c.y + s));
            p.rect_stroke(sq, 1.0, st, egui::StrokeKind::Middle);
        }
        Button::Close => {
            p.line_segment([pos2(c.x - s, c.y - s), pos2(c.x + s, c.y + s)], st);
            p.line_segment([pos2(c.x - s, c.y + s), pos2(c.x + s, c.y - s)], st);
        }
    }
    let tip = match kind {
        Button::Minimize => "Minimize",
        Button::Maximize if maximized => "Restore",
        Button::Maximize => "Maximize",
        Button::Close => "Close",
    };
    resp.on_hover_text(tip)
}

/// Without a native frame, the window's edges are ours to handle: show the
/// resize cursor near them and hand the drag to Windows on press.
fn resize_edges(ctx: &egui::Context) {
    let screen = ctx.content_rect();
    let Some(pos) = ctx.input(|i| i.pointer.latest_pos()) else { return };
    let (l, r) = (pos.x - screen.left() < EDGE, screen.right() - pos.x < EDGE);
    let (t, b) = (pos.y - screen.top() < EDGE, screen.bottom() - pos.y < EDGE);
    let dir = match (l, r, t, b) {
        (true, _, true, _) => Some((ResizeDirection::NorthWest, CursorIcon::ResizeNwSe)),
        (_, true, true, _) => Some((ResizeDirection::NorthEast, CursorIcon::ResizeNeSw)),
        (true, _, _, true) => Some((ResizeDirection::SouthWest, CursorIcon::ResizeNeSw)),
        (_, true, _, true) => Some((ResizeDirection::SouthEast, CursorIcon::ResizeNwSe)),
        (true, ..) => Some((ResizeDirection::West, CursorIcon::ResizeHorizontal)),
        (_, true, ..) => Some((ResizeDirection::East, CursorIcon::ResizeHorizontal)),
        (_, _, true, _) => Some((ResizeDirection::North, CursorIcon::ResizeVertical)),
        (_, _, _, true) => Some((ResizeDirection::South, CursorIcon::ResizeVertical)),
        _ => None,
    };
    let Some((dir, cursor)) = dir else { return };
    ctx.set_cursor_icon(cursor);
    if ctx.input(|i| i.pointer.primary_pressed()) {
        ctx.send_viewport_cmd(ViewportCommand::BeginResize(dir));
    }
}

/// Gives the window the exe's own icon (the taskbar and Alt+Tab show it),
/// picking the drawing made for this display's scaling.
#[cfg(windows)]
fn set_window_icon(hwnd: *mut std::ffi::c_void) {
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::{HiDpi::GetDpiForWindow, WindowsAndMessaging::*};
    static ONCE: std::sync::Once = std::sync::Once::new();
    // SAFETY: hwnd is our own live window; the icons are kept for good.
    ONCE.call_once(|| unsafe {
        let dpi = GetDpiForWindow(hwnd).max(96) as i32;
        // 24 is what the Windows 11 taskbar draws.
        for (kind, size) in [(ICON_BIG, 24), (ICON_SMALL, 16)] {
            let px = size * dpi / 96;
            // Resource 1 is the icon build.rs embeds.
            let icon = LoadImageW(GetModuleHandleW(std::ptr::null()), 1 as _, IMAGE_ICON, px, px, LR_DEFAULTCOLOR);
            if !icon.is_null() {
                SendMessageW(hwnd, WM_SETICON, kind as usize, icon as isize);
            }
        }
    });
}

/// Windows 11 touches: rounded corners and a subtle border that blends into
/// the title bar.
/// Returns false if the window handle wasn't ready yet (try next frame).
pub fn apply(frame: &eframe::Frame, p: &Palette) -> bool {
    #[cfg(windows)]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        use std::ffi::c_void;
        const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
        const DWMWA_BORDER_COLOR: u32 = 34;
        const DWMWA_CAPTION_COLOR: u32 = 35;
        const DWMWCP_ROUND: u32 = 2;
        #[link(name = "dwmapi")]
        unsafe extern "system" {
            fn DwmSetWindowAttribute(hwnd: *mut c_void, attr: u32, value: *const c_void, size: u32) -> i32;
        }
        let Ok(handle) = frame.window_handle() else { return false };
        let RawWindowHandle::Win32(w) = handle.as_raw() else { return false };
        let hwnd = w.hwnd.get() as *mut c_void;
        #[cfg(target_pointer_width = "64")]
        no_top_gap::install(hwnd);
        set_window_icon(hwnd);
        // Barely lighter than the title bar, so the top edge melts into the bar
        // (like Discord) instead of drawing a bright line around the window.
        let bar = p.top_edge();
        let c = theme::mix(bar, if p.light { Color32::BLACK } else { Color32::WHITE }, 0.05);
        // COLORREF is 0x00BBGGRR.
        let border = (c.r() as u32) | ((c.g() as u32) << 8) | ((c.b() as u32) << 16);
        // SAFETY: hwnd is our own live window; both values are 4-byte DWORDs.
        unsafe {
            DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &DWMWCP_ROUND as *const u32 as *const _, 4);
            DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR, &border as *const u32 as *const _, 4);
            // With the native frame hidden (but its shadow kept), Windows still
            // leaves a 1px strip of its title bar along the very top; paint it
            // in our bar color so it disappears.
            let bar = (bar.r() as u32) | ((bar.g() as u32) << 8) | ((bar.b() as u32) << 16);
            DwmSetWindowAttribute(hwnd, DWMWA_CAPTION_COLOR, &bar as *const u32 as *const _, 4);
        }
        true
    }
    #[cfg(not(windows))]
    {
        let _ = (frame, p);
        true
    }
}


/// Removes the 1px strip winit leaves along the top of a frameless window.
///
/// winit keeps the shadow on frameless windows by leaving 1px of non-client
/// frame at the top (its own comment calls it "a small black 1px border"),
/// which shows as a gap above our title bar. Instead we make the client area
/// cover the whole window and ask DWM for the shadow directly, by extending
/// its frame 1px into the *bottom* edge — the bottom so DWM never draws a
/// caption at the top. Maximized windows are left to winit, which already
/// sizes them to the monitor's work area exactly.
#[cfg(all(windows, target_pointer_width = "64"))]
mod no_top_gap {
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicIsize, Ordering};

    const GWLP_WNDPROC: i32 = -4;
    const WM_NCCALCSIZE: u32 = 0x0083;
    const SWP_FRAMECHANGED: u32 = 0x0020;
    const SWP_NOMOVE: u32 = 0x0002;
    const SWP_NOSIZE: u32 = 0x0001;
    const SWP_NOZORDER: u32 = 0x0004;
    const SWP_NOACTIVATE: u32 = 0x0010;

    #[repr(C)]
    struct Margins {
        left: i32,
        right: i32,
        top: i32,
        bottom: i32,
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetWindowLongPtrW(hwnd: *mut c_void, index: i32) -> isize;
        fn SetWindowLongPtrW(hwnd: *mut c_void, index: i32, value: isize) -> isize;
        fn CallWindowProcW(prev: isize, hwnd: *mut c_void, msg: u32, wparam: usize, lparam: isize) -> isize;
        fn IsZoomed(hwnd: *mut c_void) -> i32;
        fn SetWindowPos(hwnd: *mut c_void, after: *mut c_void, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> i32;
    }
    #[link(name = "dwmapi")]
    unsafe extern "system" {
        fn DwmExtendFrameIntoClientArea(hwnd: *mut c_void, margins: *const Margins) -> i32;
    }

    /// winit's window procedure, which ours forwards everything else to.
    static PREVIOUS: AtomicIsize = AtomicIsize::new(0);

    unsafe extern "system" fn proc(hwnd: *mut c_void, msg: u32, wparam: usize, lparam: isize) -> isize {
        // wparam != 0: Windows is asking where the client area goes. Answering
        // 0 without changing anything = the client area is the whole window.
        if msg == WM_NCCALCSIZE && wparam != 0 && unsafe { IsZoomed(hwnd) } == 0 {
            return 0;
        }
        unsafe { CallWindowProcW(PREVIOUS.load(Ordering::Relaxed), hwnd, msg, wparam, lparam) }
    }

    pub fn install(hwnd: *mut c_void) {
        if PREVIOUS.load(Ordering::Relaxed) != 0 {
            return; // already installed
        }
        // SAFETY: hwnd is our own live window, on the thread that owns it;
        // `proc` matches the WNDPROC signature and forwards to winit's.
        unsafe {
            let previous = GetWindowLongPtrW(hwnd, GWLP_WNDPROC);
            if previous == 0 {
                return;
            }
            PREVIOUS.store(previous, Ordering::Relaxed);
            SetWindowLongPtrW(hwnd, GWLP_WNDPROC, proc as *const () as usize as isize);
            let margins = Margins { left: 0, right: 0, top: 0, bottom: 1 };
            DwmExtendFrameIntoClientArea(hwnd, &margins);
            // Make Windows recompute the frame with the new rules right away.
            SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                0,
                0,
                0,
                0,
                SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }
}
