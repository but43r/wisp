use crate::ui::{height, View, M, W};
use std::{
    fs,
    mem::{size_of, zeroed},
    path::PathBuf,
    ptr::null_mut,
};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Gdi::*,
    UI::{HiDpi::*, WindowsAndMessaging::*},
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Anchor {
    x: i32,
    y: i32,
}

fn path() -> Option<PathBuf> {
    Some(
        PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
            .join("Wisp")
            .join("position.txt"),
    )
}

impl Anchor {
    pub fn load() -> Option<Self> {
        let text = fs::read_to_string(path()?).ok()?;
        let (x, y) = text.trim().split_once(' ')?;
        Some(Self {
            x: x.parse().ok()?,
            y: y.parse().ok()?,
        })
    }
    pub fn store(self) -> std::io::Result<()> {
        let file = path().ok_or(std::io::ErrorKind::NotFound)?;
        if let Some(dir) = file.parent() {
            fs::create_dir_all(dir)?
        }
        fs::write(file, format!("{} {}", self.x, self.y))
    }
    fn fit(self, area: RECT, w: i32, h: i32) -> Self {
        let clamp = |p: i32, lo: i32, hi: i32, half: i32| {
            if hi - lo < half * 2 {
                lo + (hi - lo) / 2
            } else {
                p.clamp(lo + half, hi - half)
            }
        };
        Self {
            x: clamp(self.x, area.left, area.right, w / 2),
            y: clamp(self.y, area.top, area.bottom, h / 2),
        }
    }
}

// Persist a screen point, not a window corner. Panels of different sizes
// share the same preferred location and move inward only to fit the monitor.
pub unsafe fn place(hwnd: HWND, anchor: Option<Anchor>, view: &View) -> (Anchor, f32) {
    let mut cursor = zeroed();
    GetCursorPos(&mut cursor);
    let screen = anchor.map(|p| POINT { x: p.x, y: p.y }).unwrap_or(cursor);
    let monitor = MonitorFromPoint(screen, MONITOR_DEFAULTTONULL);
    let monitor = if monitor.is_null() {
        MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST)
    } else {
        monitor
    };
    let mut info: MONITORINFO = zeroed();
    info.cbSize = size_of::<MONITORINFO>() as u32;
    GetMonitorInfoW(monitor, &mut info);
    let area = info.rcWork;
    let (mut dx, mut dy) = (96, 96);
    GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
    let h = height(view);
    let scale = (dx as f32 / 96.)
        .min((area.right - area.left) as f32 / (W + 2 * M) as f32)
        .min((area.bottom - area.top) as f32 / (h + 2 * M) as f32)
        .clamp(0.75, 4.);
    let pixels = |v: i32| (v as f32 * scale).round() as i32;
    let default = Anchor {
        x: (area.left + area.right) / 2,
        y: area.top + (area.bottom - area.top) / 3 + pixels(h + 2 * M) / 6,
    };
    let preferred = anchor
        .filter(|_| MonitorFromPoint(screen, MONITOR_DEFAULTTONULL) == monitor)
        .unwrap_or(default);
    let size = if matches!(view, View::Idle | View::Busy) {
        (266, 70)
    } else {
        (W, h)
    };
    let pos = preferred.fit(area, pixels(size.0 + 4), pixels(size.1 + 4));
    let (width, height) = (pixels(W + 2 * M), pixels(h + 2 * M));
    SetWindowPos(
        hwnd,
        HWND_TOPMOST,
        pos.x - width / 2,
        pos.y - height / 2,
        width,
        height,
        SWP_NOACTIVATE,
    );
    (pos, scale)
}

pub struct Press {
    x: i32,
    y: i32,
    moving: bool,
    pub browse: bool,
}
impl Press {
    pub fn new(x: i32, y: i32, browse: bool) -> Self {
        Self {
            x,
            y,
            browse,
            moving: false,
        }
    }
    pub unsafe fn update(&mut self, hwnd: HWND, x: i32, y: i32) {
        let (dx, dy) = (x - self.x, y - self.y);
        if !self.moving {
            let dpi = GetDpiForWindow(hwnd);
            if dx.abs() < GetSystemMetricsForDpi(SM_CXDRAG, dpi)
                && dy.abs() < GetSystemMetricsForDpi(SM_CYDRAG, dpi)
            {
                return;
            }
            self.moving = true;
        }
        let mut rect = zeroed();
        GetWindowRect(hwnd, &mut rect);
        SetWindowPos(
            hwnd,
            null_mut(),
            rect.left + dx,
            rect.top + dy,
            0,
            0,
            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
    pub unsafe fn destination(&self, hwnd: HWND) -> Option<Anchor> {
        if !self.moving {
            return None;
        }
        let mut rect = zeroed();
        GetWindowRect(hwnd, &mut rect);
        Some(Anchor {
            x: rect.left + (rect.right - rect.left) / 2,
            y: rect.top + (rect.bottom - rect.top) / 2,
        })
    }
}
#[test]
fn negative_coordinates_and_repositioning() {
    let area = RECT {
        left: -1920,
        top: 0,
        right: 0,
        bottom: 1040,
    };
    let p = Anchor { x: -411, y: 237 };
    assert_eq!(p.fit(area, 372, 178), p);
    assert_eq!(
        Anchor { x: 50, y: 1012 }.fit(area, 372, 178),
        Anchor { x: -186, y: 951 }
    );
}
