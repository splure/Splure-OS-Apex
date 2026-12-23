//! The setup screen for PCs without a working graphics driver. Plain Windows drawing (GDI)
//! works everywhere, including a VM that has no guest tools yet.
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::time::Duration;

use crate::playbook_run::Progress;
use crate::setup_screen::status_line;

type Handle = *mut c_void;

#[repr(C)]
struct WndClass {
    style: u32,
    proc: unsafe extern "system" fn(Handle, u32, usize, isize) -> isize,
    cls_extra: i32,
    wnd_extra: i32,
    instance: Handle,
    icon: Handle,
    cursor: Handle,
    background: Handle,
    menu: *const u16,
    name: *const u16,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[repr(C)]
struct Msg {
    hwnd: Handle,
    message: u32,
    wparam: usize,
    lparam: isize,
    time: u32,
    x: i32,
    y: i32,
    private: u32,
}

#[link(name = "user32")]
extern "system" {
    fn RegisterClassW(c: *const WndClass) -> u16;
    fn CreateWindowExW(ex: u32, class: *const u16, title: *const u16, style: u32, x: i32, y: i32, w: i32, h: i32, parent: Handle, menu: Handle, instance: Handle, param: *const c_void) -> Handle;
    fn DefWindowProcW(h: Handle, m: u32, w: usize, l: isize) -> isize;
    fn PeekMessageW(m: *mut Msg, h: Handle, min: u32, max: u32, remove: u32) -> i32;
    fn TranslateMessage(m: *const Msg) -> i32;
    fn DispatchMessageW(m: *const Msg) -> isize;
    fn IsWindow(h: Handle) -> i32;
    fn GetClientRect(h: Handle, r: *mut Rect) -> i32;
    fn GetDC(h: Handle) -> Handle;
    fn ReleaseDC(h: Handle, dc: Handle) -> i32;
    fn FillRect(dc: Handle, r: *const Rect, brush: Handle) -> i32;
    fn DrawTextW(dc: Handle, text: *const u16, len: i32, r: *mut Rect, format: u32) -> i32;
    fn GetSystemMetrics(i: i32) -> i32;
    fn LoadCursorW(instance: Handle, name: *const u16) -> Handle;
    fn SetForegroundWindow(h: Handle) -> i32;
}

#[link(name = "gdi32")]
extern "system" {
    fn CreateSolidBrush(color: u32) -> Handle;
    fn CreateFontW(h: i32, w: i32, esc: i32, orient: i32, weight: i32, italic: u32, underline: u32, strike: u32, charset: u32, out: u32, clip: u32, quality: u32, pitch: u32, face: *const u16) -> Handle;
    fn CreateCompatibleDC(dc: Handle) -> Handle;
    fn CreateCompatibleBitmap(dc: Handle, w: i32, h: i32) -> Handle;
    fn SelectObject(dc: Handle, obj: Handle) -> Handle;
    fn DeleteObject(obj: Handle) -> i32;
    fn DeleteDC(dc: Handle) -> i32;
    fn BitBlt(dc: Handle, x: i32, y: i32, w: i32, h: i32, src: Handle, sx: i32, sy: i32, op: u32) -> i32;
    fn SetTextColor(dc: Handle, color: u32) -> u32;
    fn SetBkMode(dc: Handle, mode: i32) -> i32;
}

const WS_POPUP: u32 = 0x8000_0000;
const WS_VISIBLE: u32 = 0x1000_0000;
const DT_CENTER: u32 = 0x1;
const DT_WORDBREAK: u32 = 0x10;
const DT_NOPREFIX: u32 = 0x800;
const SRCCOPY: u32 = 0x00CC_0020;
const IDC_ARROW: usize = 32512;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

const fn gray(v: u32) -> u32 {
    v << 16 | v << 8 | v
}

unsafe fn fill(dc: Handle, r: Rect, color: u32) {
    let b = CreateSolidBrush(color);
    FillRect(dc, &r, b);
    DeleteObject(b);
}

/// Centred text whose top is at `y`, in a column `w` wide.
unsafe fn text(dc: Handle, s: &str, mid: i32, y: i32, w: i32, size: i32, weight: i32, color: u32) {
    let face = wide("Segoe UI");
    let font = CreateFontW(-size, 0, 0, 0, weight, 0, 0, 0, 1, 0, 0, 5, 0, face.as_ptr());
    let old = SelectObject(dc, font);
    SetTextColor(dc, color);
    let mut r = Rect { left: mid - w / 2, top: y, right: mid + w / 2, bottom: y + 400 };
    DrawTextW(dc, wide(s).as_ptr(), -1, &mut r, DT_CENTER | DT_WORDBREAK | DT_NOPREFIX);
    SelectObject(dc, old);
    DeleteObject(font);
}

unsafe fn draw(hwnd: Handle, p: &Progress) {
    let mut r = Rect::default();
    GetClientRect(hwnd, &mut r);
    let (w, h) = (r.right, r.bottom);
    let screen = GetDC(hwnd);
    let dc = CreateCompatibleDC(screen);
    let bmp = CreateCompatibleBitmap(screen, w, h);
    let old = SelectObject(dc, bmp);
    SetBkMode(dc, 1);
    fill(dc, r, gray(9));
    let (mx, my) = (w / 2, h / 2);
    text(dc, "Splure OS", mx, my - 105, w, 46, 700, gray(240));
    let red = 0x0060_60F0;
    text(dc, status_line(p), mx, my - 30, w, 18, 400, if p.error.is_some() { red } else { gray(240) });
    if let Some(why) = &p.error {
        text(dc, why, mx, my + 14, (w * 6 / 10).min(620), 14, 400, gray(150));
        text(dc, "Details: C:\\ProgramData\\SplureOSApex\\install.log\nPress Alt+F4 to close.", mx, my + 90, w, 13, 400, gray(150));
    } else {
        let bw = (w * 28 / 100).clamp(260, 520);
        let bar = Rect { left: mx - bw / 2, top: my + 38, right: mx + bw / 2, bottom: my + 42 };
        fill(dc, bar, gray(58));
        let f = p.fraction.clamp(0.0, 1.0);
        fill(dc, Rect { right: bar.left + (bw as f32 * f) as i32, ..bar }, gray(240));
        text(dc, &format!("{}%", (f * 100.0).round() as u32), mx, my + 58, w, 14, 400, gray(150));
        text(dc, "Please don't turn off the PC. This can take a while.", mx, h - 54, w, 14, 400, gray(150));
    }
    BitBlt(screen, 0, 0, w, h, dc, 0, 0, SRCCOPY);
    SelectObject(dc, old);
    DeleteObject(bmp);
    DeleteDC(dc);
    ReleaseDC(hwnd, screen);
}

/// Shows progress until the window is closed. After a successful install it stays up, like
/// the normal screen, until Windows restarts.
pub fn run(mut poll: impl FnMut() -> Progress) {
    unsafe {
        let class = wide("SplureSetupBasic");
        RegisterClassW(&WndClass {
            style: 0,
            proc: DefWindowProcW,
            cls_extra: 0,
            wnd_extra: 0,
            instance: null_mut(),
            icon: null_mut(),
            cursor: LoadCursorW(null_mut(), IDC_ARROW as *const u16),
            background: null_mut(),
            menu: null(),
            name: class.as_ptr(),
        });
        let title = wide("Splure OS setup");
        let hwnd = CreateWindowExW(0, class.as_ptr(), title.as_ptr(), WS_POPUP | WS_VISIBLE, 0, 0, GetSystemMetrics(0), GetSystemMetrics(1), null_mut(), null_mut(), null_mut(), null());
        if hwnd.is_null() {
            // No window at all: still wait, so the task that started us stays alive.
            while !poll().ended {
                std::thread::sleep(Duration::from_secs(1));
            }
            return;
        }
        SetForegroundWindow(hwnd);
        while IsWindow(hwnd) != 0 {
            let mut m: Msg = std::mem::zeroed();
            while PeekMessageW(&mut m, null_mut(), 0, 0, 1) != 0 {
                TranslateMessage(&m);
                DispatchMessageW(&m);
            }
            if IsWindow(hwnd) != 0 {
                draw(hwnd, &poll());
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    }
}
