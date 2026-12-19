#![windows_subsystem = "windows"]
mod clean;
mod drop_target;
mod mark;
mod native;
mod position;
mod startup;
#[cfg(test)]
mod tests;
mod ui;

use clean::Job;
use native::*;
use std::{
    cell::RefCell,
    collections::VecDeque,
    mem::zeroed,
    path::PathBuf,
    ptr::{null, null_mut},
    sync::{mpsc, Arc},
};
use ui::{Hit, View};
use windows::Win32::System::Ole::{
    IDropTarget, OleInitialize, OleUninitialize, RegisterDragDrop, RevokeDragDrop,
};
use windows_sys::Win32::{
    Foundation::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{HiDpi::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
};

enum Event {
    Drag(bool),
    File(PathBuf),
    Multiple,
    Leave,
    Toggle,
    Menu,
    Hide,
    Mouse(i32, i32, u32),
    CaptureLost,
    Key(Keys),
    Tick,
    RestoreTray,
}
thread_local! {
 static EVENTS:RefCell<VecDeque<Event>>=const { RefCell::new(VecDeque::new()) };
 static EXPLORER:u32=unsafe{RegisterWindowMessageW(wide("TaskbarCreated").as_ptr())};
}
fn send(e: Event) {
    let wake = matches!(e, Event::Drag(_) | Event::File(_) | Event::Multiple);
    EVENTS.with(|q| q.borrow_mut().push_back(e));
    // OLE can call us inside GetMessage without posting a window message.
    if wake {
        unsafe {
            PostThreadMessageW(
                windows_sys::Win32::System::Threading::GetCurrentThreadId(),
                WM_NULL,
                0,
                0,
            );
        }
    }
}
unsafe extern "system" fn proc(h: HWND, m: u32, w: usize, l: isize) -> isize {
    match m {
        windows_sys::Win32::UI::Controls::WM_MOUSELEAVE => send(Event::Leave),
        WM_CLOSE => send(Event::Hide),
        WM_HOTKEY => send(Event::Toggle),
        WM_KEYDOWN | WM_SYSKEYDOWN if w == 27 || w == 13 || (65..=90).contains(&w) => {
            if l & (1 << 30) == 0 {
                send(Event::Key(Keys::current(w as u32)))
            }
        }
        WM_CAPTURECHANGED => send(Event::CaptureLost),
        WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP => {
            send(Event::Mouse(l as i16 as i32, (l >> 16) as i16 as i32, m))
        }
        WM_TIMER => send(Event::Tick),
        x if x == WM_APP + 1 => match l as u32 {
            WM_LBUTTONUP => send(Event::Toggle),
            WM_RBUTTONUP => send(Event::Menu),
            _ => {}
        },
        x if x == WM_APP + 2 => send(Event::Toggle),
        x if x != 0 && x == EXPLORER.with(|v| *v) => send(Event::RestoreTray),
        _ => return DefWindowProcW(h, m, w, l),
    }
    0
}
enum Done {
    Ready(clean::Result<Job>),
    Saved(clean::Result<PathBuf>, bool),
}
struct App {
    h: HWND,
    fonts: ui::Fonts,
    view: View,
    prior: Option<View>,
    job: Option<Arc<Job>>,
    file: PathBuf,
    keys: Keys,
    id: i32,
    visible: bool,
    alpha: u8,
    hover: Hit,
    scale: f32,
    drag: bool,
    press: Option<position::Press>,
    anchor: Option<position::Anchor>,
    expansion: f32,
    tx: mpsc::Sender<Done>,
    rx: mpsc::Receiver<Done>,
    pix: Option<tiny_skia::Pixmap>,
}
impl App {
    fn label(&self) -> String {
        if self.id == 0 {
            "Set shortcut".into()
        } else {
            self.keys.label()
        }
    }
    fn paint(&mut self) {
        if !self.visible && self.alpha == 0 {
            return;
        }
        self.pix = Some(ui::render(
            &self.fonts,
            self.scale,
            &self.view,
            &self.label(),
            self.hover,
            self.expansion,
            self.drag,
        ));
        unsafe { display(self.h, self.pix.as_ref().unwrap(), self.alpha) }
    }
    fn cancel_press(&mut self) {
        if self.press.take().is_some() {
            unsafe {
                ReleaseCapture();
            }
        }
    }
    fn set(&mut self, v: View) {
        self.cancel_press();
        if self.visible {
            self.scale = unsafe { position::place(self.h, self.anchor, &v).1 };
        }
        self.view = v;
        self.drag = false;
        self.expansion = 0.;
        self.hover = Hit::None;
        self.paint()
    }
    unsafe fn show(&mut self, yes: bool) {
        self.cancel_press();
        self.visible = yes;
        self.drag = false;
        self.expansion = 0.;
        self.hover = Hit::None;
        SetTimer(self.h, 1, 16, None);
        if yes {
            let (pos, scale) = position::place(self.h, self.anchor, &self.view);
            self.scale = scale;
            self.anchor = Some(pos);
            self.alpha = 36;
            self.paint();
            ShowWindow(self.h, SW_SHOW);
            SetForegroundWindow(self.h);
        } else if self.view != View::Busy {
            self.prior = None;
            self.job = None;
            self.view = View::Idle;
            self.file.clear()
        }
    }
    unsafe fn keys(&mut self) {
        if !self.visible {
            self.show(true)
        }
        if !matches!(self.view, View::Busy | View::Keys(_) | View::About) {
            self.prior = Some(self.view.clone());
            self.set(View::Keys(String::new()))
        }
    }
    fn back(&mut self) {
        if matches!(
            self.view,
            View::Confirm(_) | View::Report(..) | View::SaveError(_)
        ) {
            self.ready();
            return;
        }
        let old = self.prior.take().unwrap_or_default();
        self.set(old)
    }
    unsafe fn assign(&mut self, k: Keys) {
        if k.0 & 3 == 0 || !(65..=90).contains(&k.1) {
            return;
        }
        if k == self.keys && self.id != 0 {
            self.back();
            return;
        }
        let id = if self.id == 1 { 2 } else { 1 };
        if !k.register(self.h, id) {
            self.set(View::Keys("Shortcut in use. Try another one.".into()));
            return;
        }
        if self.id != 0 {
            UnregisterHotKey(self.h, self.id);
        }
        self.id = id;
        self.keys = k;
        if k.store().is_none() {
            message(
                self.h,
                "Could not save this shortcut. It will work until Wisp exits.",
                MB_ICONWARNING,
            );
        }
        tray(self.h, NIM_MODIFY, &self.label());
        self.back()
    }
    fn start(&mut self, path: PathBuf) {
        if self.view == View::Busy {
            return;
        }
        self.job = None;
        self.prior = None;
        self.set(View::Busy);
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let r = std::panic::catch_unwind(|| Job::load(path))
                .unwrap_or_else(|_| Err("Could not read the file structure.".into()));
            let _ = tx.send(Done::Ready(r));
        });
    }
    fn ready(&mut self) {
        let Some(j) = self.job.as_ref() else { return };
        let risks = &j.report.risks;
        let comments = risks.contains("Comments or comment data");
        let edits = risks.contains("Tracked changes");
        let note = match (comments, edits) {
            (true, true) => "Comments and tracked changes remain",
            (true, false) => "Comment data remains",
            (false, true) => "Tracked changes remain",
            _ if risks.contains("Review comments, revisions and author data") => {
                "Review comments and revisions in Word"
            }
            _ if risks.contains("Hidden sheets") => "Hidden sheets remain",
            _ if risks.len() == 1 => risks.first().copied().unwrap_or_default(),
            _ if !risks.is_empty() => "Other data remains in the file",
            _ => "",
        };
        self.set(View::Ready(name(&j.path), j.report.total(), note.into()))
    }
    unsafe fn tick(&mut self) {
        if self.view == View::Busy {
            if let Ok(done) = self.rx.try_recv() {
                match done {
                    Done::Ready(Ok(job)) => {
                        self.job = Some(Arc::new(job));
                        self.ready()
                    }
                    Done::Ready(Err(e)) => self.set(View::Error(e)),
                    Done::Saved(Ok(path), replace) => {
                        self.job = None;
                        self.set(View::Saved(name(&path), replace));
                        self.file = path
                    }
                    Done::Saved(Err(e), _) => {
                        self.set(View::SaveError(e));
                    }
                }
                if !self.visible {
                    self.job = None;
                    self.view = View::Idle;
                }
            }
        }
        let a = if self.visible {
            self.alpha.saturating_add(38)
        } else {
            self.alpha.saturating_sub(54)
        };
        let expand = self.drag || (self.view == View::Idle && self.hover == Hit::Open);
        let d = if expand {
            (self.expansion + 0.1).min(1.)
        } else {
            (self.expansion - 0.125).max(0.)
        };
        if d != self.expansion {
            self.expansion = d;
            self.paint()
        }
        if self.alpha != a {
            self.alpha = a;
            if let Some(map) = &self.pix {
                display(self.h, map, a)
            }
        }
        if !self.visible && a == 0 {
            ShowWindow(self.h, SW_HIDE);
            self.pix = None;
            if self.view != View::Busy {
                KillTimer(self.h, 1);
            }
        } else if a == 255 && d == if expand { 1. } else { 0. } && self.view != View::Busy {
            KillTimer(self.h, 1);
        }
    }
    unsafe fn act(&mut self, hit: Hit) {
        let h = self.h;
        match hit {
            Hit::Hide => self.show(false),
            Hit::Project => {
                ShellExecuteW(
                    h,
                    wide("open").as_ptr(),
                    wide("https://github.com/but43r/wisp").as_ptr(),
                    null(),
                    null(),
                    SW_SHOWNORMAL,
                );
                self.show(false);
            }
            Hit::Back => self.back(),
            Hit::Open => {
                self.hover = Hit::None;
                SetTimer(h, 1, 16, None);
                if let Some(p) = pick(h, None) {
                    self.start(p)
                }
            }
            Hit::Again => {
                self.job = None;
                self.set(View::Idle)
            }
            Hit::Folder => {
                if let Some(folder) = self.file.parent() {
                    ShellExecuteW(
                        h,
                        wide("open").as_ptr(),
                        wide(folder).as_ptr(),
                        null(),
                        null(),
                        SW_SHOWNORMAL,
                    );
                    self.show(false)
                }
            }
            Hit::Info | Hit::Prev | Hit::Next => {
                if let Some(j) = &self.job {
                    let page = match (&self.view, hit) {
                        (View::Report(_, p), Hit::Next) => p + 1,
                        (View::Report(_, p), Hit::Prev) => p.saturating_sub(1),
                        _ => 0,
                    };
                    self.set(View::Report(j.report.clone(), page));
                }
            }
            Hit::Replace => {
                if let Some(j) = &self.job {
                    self.set(View::Confirm(name(&j.path)));
                }
            }
            Hit::Copy | Hit::Commit => {
                let Some(job) = self.job.clone() else { return };
                let copy = if hit == Hit::Copy {
                    let Some(p) = pick(h, Some(&job.path)) else {
                        return;
                    };
                    Some(p)
                } else {
                    if !matches!(self.view, View::Confirm(_)) {
                        return;
                    }
                    None
                };
                self.set(View::Busy);
                SetTimer(h, 1, 16, None);
                let tx = self.tx.clone();
                std::thread::spawn(move || {
                    let r = job.save(copy.as_deref());
                    let _ = tx.send(Done::Saved(r, copy.is_none()));
                });
            }
            _ => {}
        }
        if self.view == View::Busy {
            SetTimer(self.h, 1, 16, None);
        }
    }
    unsafe fn event(&mut self, e: Event) -> bool {
        match e {
            Event::Toggle => self.show(!self.visible),
            Event::Hide => self.show(false),
            Event::Menu => match menu(self.h, self.visible) {
                1 => self.show(!self.visible),
                2 => self.keys(),
                4 => {
                    if startup::toggle().is_err() {
                        message(
                            self.h,
                            "Could not change Windows startup for this account.",
                            MB_ICONWARNING,
                        );
                    }
                }
                5 => {
                    if self.view != View::Busy {
                        if !self.visible {
                            self.show(true)
                        }
                        if !matches!(self.view, View::About | View::Keys(_)) {
                            self.prior = Some(self.view.clone());
                            self.set(View::About);
                        }
                    }
                }
                3 => {
                    if self.view != View::Busy {
                        return false;
                    } else {
                        message(self.h, "Wait for processing to finish.", MB_ICONINFORMATION);
                    }
                }
                _ => {}
            },
            Event::RestoreTray => {
                tray(self.h, NIM_ADD, &self.label());
            }
            Event::Tick => self.tick(),
            _ if !self.visible => {}
            Event::Key(Keys(_, 27)) => {
                if matches!(
                    self.view,
                    View::About
                        | View::Keys(_)
                        | View::Confirm(_)
                        | View::Report(..)
                        | View::SaveError(_)
                ) {
                    self.back()
                } else {
                    self.show(false)
                }
            }
            Event::Key(k) if matches!(self.view, View::Keys(_)) => self.assign(k),
            Event::Key(Keys(_, 13)) => self.act(match self.view {
                View::Idle | View::Error(_) => Hit::Open,
                View::Ready(..) => Hit::Copy,
                View::Confirm(_) | View::Report(..) | View::SaveError(_) => Hit::Back,
                View::Saved(..) => Hit::Again,
                View::About => Hit::Back,
                _ => Hit::None,
            }),
            Event::Key(_) => {}
            Event::Drag(on) => {
                if self.view != View::Busy {
                    self.drag = on;
                    self.hover = Hit::None;
                    self.paint();
                    SetTimer(self.h, 1, 16, None);
                }
            }
            Event::File(p) => {
                self.start(p);
                SetTimer(self.h, 1, 16, None);
            }
            Event::Multiple => {
                if self.view != View::Busy {
                    self.job = None;
                    self.set(View::Error("Drop one file at a time.".into()))
                }
            }
            Event::Leave => {
                self.hover = Hit::None;
                self.paint();
                SetTimer(self.h, 1, 16, None);
            }
            Event::CaptureLost => self.press = None,
            Event::Mouse(x, y, kind) => {
                if kind == WM_LBUTTONUP {
                    if let Some(press) = self.press.take() {
                        ReleaseCapture();
                        if let Some(destination) = press.destination(self.h) {
                            let (point, scale) =
                                position::place(self.h, Some(destination), &self.view);
                            self.anchor = Some(point);
                            self.scale = scale;
                            self.paint();
                            if point.store().is_err() {
                                message(
                                    self.h,
                                    "The position will be kept until you quit Wisp.",
                                    MB_ICONWARNING,
                                );
                            }
                        } else if press.browse {
                            self.act(Hit::Open);
                        }
                    }
                    return true;
                }
                if let Some(press) = &mut self.press {
                    press.update(self.h, x, y);
                    SetCursor(LoadCursorW(null_mut(), IDC_SIZEALL));
                    return true;
                }
                let mut track = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: self.h,
                    dwHoverTime: 0,
                };
                TrackMouseEvent(&mut track);
                let pos = |v: i32| (v as f32 / self.scale) as i32 - ui::M;
                let hit = ui::hit(&self.view, pos(x), pos(y));
                SetCursor(LoadCursorW(
                    null_mut(),
                    if matches!(hit, Hit::None | Hit::Move) {
                        IDC_ARROW
                    } else {
                        IDC_HAND
                    },
                ));
                if hit != self.hover {
                    self.hover = hit;
                    SetTimer(self.h, 1, 16, None);
                    self.paint()
                }
                if kind == WM_LBUTTONDOWN {
                    if self.view == View::Idle || hit == Hit::Move {
                        SetCapture(self.h);
                        self.press = Some(position::Press::new(x, y, self.view == View::Idle));
                    } else {
                        self.act(hit)
                    }
                }
            }
        }
        true
    }
}
fn name(p: &std::path::Path) -> String {
    p.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}
fn main() {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let class = wide("Wisp.Docx.Local.1");
        let prev = FindWindowW(class.as_ptr(), null());
        if !prev.is_null() {
            if !std::env::args_os().any(|a| a == "--startup") {
                PostMessageW(prev, WM_APP + 2, 0, 0);
            }
            return;
        }
        let Some(fonts) = ui::Fonts::load() else {
            message(
                null_mut(),
                "The Segoe UI system fonts are missing.",
                MB_ICONERROR,
            );
            return;
        };
        if OleInitialize(None).is_err() {
            message(null_mut(), "Could not start OLE.", MB_ICONERROR);
            return;
        }
        let instance = GetModuleHandleW(null());
        let mut wc: WNDCLASSW = zeroed();
        wc.hInstance = instance;
        wc.lpfnWndProc = Some(proc);
        wc.lpszClassName = class.as_ptr();
        wc.hIcon = LoadIconW(instance, 1usize as _);
        RegisterClassW(&wc);
        let h = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_LAYERED,
            class.as_ptr(),
            wide("Wisp").as_ptr(),
            WS_POPUP,
            0,
            0,
            1,
            1,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if h.is_null() {
            message(null_mut(), "Could not create the Wisp panel.", MB_ICONERROR);
            return;
        }
        let target: IDropTarget = drop_target::Target.into();
        let wh = windows::Win32::Foundation::HWND(h);
        if RegisterDragDrop(wh, &target).is_err() {
            message(
                h,
                "Drag and drop is unavailable. Click the capsule to choose a file.",
                MB_ICONWARNING,
            );
        }
        let keys = Keys::load();
        let id = if keys.register(h, 1) { 1 } else { 0 };
        let (tx, rx) = mpsc::channel();
        let mut app = App {
            h,
            keys,
            id,
            fonts,
            view: View::Idle,
            prior: None,
            job: None,
            file: PathBuf::new(),
            scale: 1.,
            visible: false,
            hover: Hit::None,
            alpha: 0,
            drag: false,
            press: None,
            anchor: position::Anchor::load(),
            expansion: 0.,
            tx,
            rx,
            pix: None,
        };
        if !tray(h, NIM_ADD, &app.label()) {
            message(
                h,
                "Could not add Wisp to the notification area.",
                MB_ICONERROR,
            );
            return;
        }
        if id == 0 {
            app.keys();
            app.set(View::Keys(
                "Shortcut in use. Choose another one.".to_string(),
            ))
        }
        let mut msg = zeroed();
        'main: while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
            while let Some(e) = EVENTS.with(|q| q.borrow_mut().pop_front()) {
                if !app.event(e) {
                    break 'main;
                }
            }
        }
        tray(h, NIM_DELETE, "");
        UnregisterHotKey(h, app.id);
        let _ = RevokeDragDrop(wh);
        drop(target);
        DestroyWindow(h);
        OleUninitialize();
    }
}
