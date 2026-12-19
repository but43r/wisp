use crate::ui::{H, M, W};
use std::{
    ffi::{OsStr, OsString},
    mem::{size_of, zeroed},
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    UI::{
        Controls::Dialogs::*, HiDpi::*, Input::KeyboardAndMouse::*, Shell::*,
        WindowsAndMessaging::*,
    },
};

pub fn wide(t: impl AsRef<OsStr>) -> Vec<u16> {
    t.as_ref().encode_wide().chain(Some(0)).collect()
}
pub unsafe fn message(h: HWND, t: &str, flags: u32) -> i32 {
    MessageBoxW(
        h,
        wide(t).as_ptr(),
        wide("Wisp").as_ptr(),
        flags | MB_TOPMOST,
    )
}
pub unsafe fn pick(h: HWND, p: Option<&Path>) -> Option<PathBuf> {
    let mut buf = vec![0u16; 32768];
    let mut dir = vec![0u16];
    let mut o: OPENFILENAMEW = zeroed();
    let filter = wide("Word document (*.docx)\0*.docx\0\0");
    let ext = wide("docx");
    let title = wide(if p.is_some() {
        "Save cleaned copy"
    } else {
        "Choose a Word document"
    });
    o.lStructSize = size_of::<OPENFILENAMEW>() as u32;
    o.hwndOwner = h;
    o.lpstrFilter = filter.as_ptr();
    o.lpstrDefExt = ext.as_ptr();
    o.lpstrTitle = title.as_ptr();
    o.Flags =
        OFN_EXPLORER | OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST | OFN_DONTADDTORECENT | OFN_HIDEREADONLY;
    if let Some(path) = p {
        dir = wide(path.parent()?);
        let mut name = path.file_stem()?.to_os_string();
        name.push(" - Wisp.docx");
        let name = wide(name);
        if name.len() < buf.len() {
            buf[..name.len()].copy_from_slice(&name)
        }
        o.Flags |= OFN_NOTESTFILECREATE;
    } else {
        o.Flags |= OFN_FILEMUSTEXIST
    }
    o.lpstrInitialDir = dir.as_ptr();
    o.lpstrFile = buf.as_mut_ptr();
    o.nMaxFile = buf.len() as u32;
    let ok = if p.is_some() {
        GetSaveFileNameW(&mut o)
    } else {
        GetOpenFileNameW(&mut o)
    };
    if ok == 0 {
        if CommDlgExtendedError() != 0 {
            message(h, "Could not open the file picker.", MB_ICONERROR);
        }
        return None;
    }
    Some(OsString::from_wide(&buf[..buf.iter().position(|&x| x == 0)?]).into())
}
pub unsafe fn tray(h: HWND, cmd: u32, keys: &str) -> bool {
    let mut n: NOTIFYICONDATAW = zeroed();
    n.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    n.hWnd = h;
    n.uID = 1;
    n.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    n.uCallbackMessage = WM_APP + 1;
    n.hIcon = LoadImageW(
        windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(null()),
        1usize as _,
        IMAGE_ICON,
        GetSystemMetrics(SM_CXSMICON),
        GetSystemMetrics(SM_CYSMICON),
        LR_SHARED,
    );
    let tip = wide(format!("Wisp  •  {keys}\nRemove DOCX metadata"));
    n.szTip[..tip.len()].copy_from_slice(&tip);
    Shell_NotifyIconW(cmd, &n) != 0
}
pub unsafe fn menu(h: HWND, visible: bool) -> i32 {
    let m = CreatePopupMenu();
    AppendMenuW(
        m,
        MF_STRING,
        1,
        wide(if visible { "Hide Wisp" } else { "Show Wisp" }).as_ptr(),
    );
    AppendMenuW(m, MF_STRING, 2, wide("Keyboard shortcut…").as_ptr());
    AppendMenuW(m, MF_SEPARATOR, 0, null());
    AppendMenuW(m, MF_STRING, 3, wide("Quit Wisp").as_ptr());
    let mut pt = zeroed();
    GetCursorPos(&mut pt);
    SetForegroundWindow(h);
    let id = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.x, pt.y, 0, h, null());
    PostMessageW(h, WM_NULL, 0, 0);
    DestroyMenu(m);
    id
}
pub unsafe fn center(h: HWND) -> f32 {
    let mut pt = zeroed();
    GetCursorPos(&mut pt);
    let mon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
    let mut info: MONITORINFO = zeroed();
    info.cbSize = size_of::<MONITORINFO>() as u32;
    GetMonitorInfoW(mon, &mut info);
    let a = info.rcWork;
    let (mut x, mut y) = (96, 96);
    GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut x, &mut y);
    let s = (x as f32 / 96.)
        .min((a.right - a.left) as f32 / (W + 2 * M) as f32)
        .min((a.bottom - a.top) as f32 / (H + 2 * M) as f32)
        .clamp(0.75, 4.);
    let w = ((W + 2 * M) as f32 * s).round() as i32;
    let ht = ((H + 2 * M) as f32 * s).round() as i32;
    SetWindowPos(
        h,
        HWND_TOPMOST,
        (a.left + a.right - w) / 2,
        a.top + (a.bottom - a.top - ht) / 3,
        w,
        ht,
        SWP_NOACTIVATE,
    );
    s
}
pub unsafe fn display(h: HWND, map: &tiny_skia::Pixmap, alpha: u8) {
    let (w, ht) = (map.width() as i32, map.height() as i32);
    let dc = CreateCompatibleDC(null_mut());
    let mut bi: BITMAPINFO = zeroed();
    bi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
    bi.bmiHeader.biWidth = w;
    bi.bmiHeader.biHeight = -ht;
    bi.bmiHeader.biPlanes = 1;
    bi.bmiHeader.biBitCount = 32;
    let mut data = null_mut();
    let bmp = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut data, null_mut(), 0);
    if !bmp.is_null() {
        let old = SelectObject(dc, bmp);
        let dest = std::slice::from_raw_parts_mut(data as *mut u8, map.data().len());
        for (d, p) in dest.chunks_exact_mut(4).zip(map.data().chunks_exact(4)) {
            d.copy_from_slice(&[p[2], p[1], p[0], p[3]])
        }
        UpdateLayeredWindow(
            h,
            null_mut(),
            null(),
            &SIZE { cx: w, cy: ht },
            dc,
            &POINT { x: 0, y: 0 },
            0,
            &BLENDFUNCTION {
                BlendOp: 0,
                BlendFlags: 0,
                SourceConstantAlpha: alpha,
                AlphaFormat: 1,
            },
            ULW_ALPHA,
        );
        SelectObject(dc, old);
        DeleteObject(bmp);
    }
    DeleteDC(dc);
}
#[derive(Clone, Copy, PartialEq)]
pub struct Keys(pub u32, pub u32);
impl Keys {
    pub fn label(self) -> String {
        let mut s = String::new();
        for (m, n) in [
            (MOD_CONTROL, "Ctrl"),
            (MOD_ALT, "Alt"),
            (MOD_SHIFT, "Shift"),
        ] {
            if self.0 & m != 0 {
                s.push_str(n);
                s.push_str(" + ")
            }
        }
        s.push(self.1 as u8 as char);
        s
    }
    fn path() -> Option<PathBuf> {
        Some(
            PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
                .join("Wisp")
                .join("hotkey.txt"),
        )
    }
    pub fn load() -> Self {
        let default = Self(MOD_CONTROL | MOD_ALT, 77);
        let Some(t) = Self::path().and_then(|p| std::fs::read_to_string(p).ok()) else {
            return default;
        };
        let a: Vec<u32> = t
            .split_whitespace()
            .filter_map(|x| x.parse().ok())
            .collect();
        if a.len() == 2 && matches!(a[0],1..=3|5..=7) && (65..=90).contains(&a[1]) {
            Self(a[0], a[1])
        } else {
            default
        }
    }
    pub fn store(self) -> Option<()> {
        let p = Self::path()?;
        std::fs::create_dir_all(p.parent()?).ok()?;
        std::fs::write(p, format!("{} {}", self.0, self.1)).ok()
    }
    pub unsafe fn register(self, h: HWND, id: i32) -> bool {
        RegisterHotKey(h, id, self.0 | MOD_NOREPEAT, self.1) != 0
    }
    pub unsafe fn current(k: u32) -> Self {
        let mut m = 0;
        for (key, bit) in [
            (VK_CONTROL, MOD_CONTROL),
            (VK_MENU, MOD_ALT),
            (VK_SHIFT, MOD_SHIFT),
        ] {
            if GetKeyState(key as i32) < 0 {
                m |= bit
            }
        }
        Self(m, k)
    }
}
