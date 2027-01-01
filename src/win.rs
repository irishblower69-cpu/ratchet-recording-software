//! Windows-only helpers: area picker, movable area frame, global hotkeys, stream key protection.
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering::SeqCst};
use std::sync::Mutex;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::Security::Cryptography::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::SystemInformation::GetLocalTime;
use windows_sys::Win32::System::Threading::{GetCurrentThreadId, OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub type Area = [i32; 4]; // x, y, width, height on the desktop
pub fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain([0]).collect() }
const KEY: u32 = 0x00FF00FF; // painted parts in this color are see-through
const ORANGE: u32 = 0x002296FF;

/// Date and time for file names, e.g. 2026-12-31 18-05-09
pub fn stamp() -> String {
    let mut t: SYSTEMTIME = unsafe { std::mem::zeroed() };
    unsafe { GetLocalTime(&mut t) };
    format!("{:04}-{:02}-{:02} {:02}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}
/// Opens a file with its usual program, or shows it in its folder.
pub fn open(p: &std::path::Path, folder: bool) {
    use std::os::windows::process::CommandExt;
    let mut c = std::process::Command::new("explorer.exe");
    if folder { c.raw_arg(format!("/select,\"{}\"", p.display())); } else { c.raw_arg(format!("\"{}\"", p.display())); }
    let _ = c.spawn();
}
pub fn free_space(dir: &str) -> Option<u64> {
    let mut n = 0u64;
    let ok = unsafe { windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(wide(dir).as_ptr(), &mut n, null_mut(), null_mut()) };
    (ok != 0).then_some(n)
}
pub fn message(text: &str) { unsafe { MessageBoxW(null_mut(), wide(text).as_ptr(), wide("Ratchet Recording Software").as_ptr(), MB_ICONERROR) }; }

/// Encrypts text so only this Windows user on this PC can read it back.
pub fn protect(s: &str) -> String { crypt(s.as_bytes(), true).map(|b| b.iter().map(|x| format!("{x:02x}")).collect()).unwrap_or_default() }
pub fn unprotect(s: &str) -> String {
    let b: Vec<u8> = (0..s.len() / 2).filter_map(|i| s.get(i * 2..i * 2 + 2).and_then(|h| u8::from_str_radix(h, 16).ok())).collect();
    crypt(&b, false).and_then(|b| String::from_utf8(b).ok()).unwrap_or_default()
}
fn crypt(b: &[u8], lock: bool) -> Option<Vec<u8>> {
    if b.is_empty() { return None; }
    unsafe {
        let i = CRYPT_INTEGER_BLOB { cbData: b.len() as u32, pbData: b.as_ptr() as *mut u8 };
        let mut o: CRYPT_INTEGER_BLOB = std::mem::zeroed();
        let ok = if lock { CryptProtectData(&i, null(), null(), null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut o) } else { CryptUnprotectData(&i, null_mut(), null(), null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut o) };
        if ok == 0 { return None; }
        let r = std::slice::from_raw_parts(o.pbData, o.cbData as usize).to_vec();
        LocalFree(o.pbData as *mut c_void);
        Some(r)
    }
}

unsafe fn window(class: &str, f: WNDPROC, ex: u32, style: u32, r: Area, cursor: *const u16) -> HWND {
    let (h, name) = (GetModuleHandleW(null()), wide(class));
    let mut wc: WNDCLASSW = std::mem::zeroed();
    wc.lpfnWndProc = f; wc.hInstance = h; wc.lpszClassName = name.as_ptr(); wc.hCursor = LoadCursorW(null_mut(), cursor); wc.style = CS_HREDRAW | CS_VREDRAW;
    RegisterClassW(&wc);
    CreateWindowExW(ex, name.as_ptr(), wide("Ratchet recording area").as_ptr(), style, r[0], r[1], r[2], r[3], null_mut(), null_mut(), h, null())
}
unsafe fn pump() { let mut m: MSG = std::mem::zeroed(); while GetMessageW(&mut m, null_mut(), 0, 0) > 0 { TranslateMessage(&m); DispatchMessageW(&m); } }
unsafe fn fill(dc: HDC, r: RECT, color: u32) { let b = CreateSolidBrush(color); FillRect(dc, &r, b); DeleteObject(b); }
unsafe fn label(dc: HDC, r: RECT, text: &str, color: u32) {
    let f = CreateFontW(-15, 0, 0, 0, 600, 0, 0, 0, 1, 0, 0, 5, 0, wide("Segoe UI").as_ptr());
    let old = SelectObject(dc, f);
    SetBkMode(dc, 1); SetTextColor(dc, color);
    let mut r = r;
    DrawTextW(dc, wide(text).as_ptr(), -1, &mut r, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
    SelectObject(dc, old); DeleteObject(f);
}
/// Draws off screen first so nothing flickers.
unsafe fn paint(h: HWND, f: impl Fn(HDC, RECT)) {
    let mut ps: PAINTSTRUCT = std::mem::zeroed();
    let dc = BeginPaint(h, &mut ps);
    let mut r: RECT = std::mem::zeroed();
    GetClientRect(h, &mut r);
    let mem = CreateCompatibleDC(dc);
    let bmp = CreateCompatibleBitmap(dc, r.right, r.bottom);
    let old = SelectObject(mem, bmp);
    f(mem, r);
    BitBlt(dc, 0, 0, r.right, r.bottom, mem, 0, 0, SRCCOPY);
    SelectObject(mem, old); DeleteObject(bmp); DeleteDC(mem);
    EndPaint(h, &ps);
}
fn xy(l: LPARAM) -> (i32, i32) { ((l & 0xFFFF) as i16 as i32, ((l >> 16) & 0xFFFF) as i16 as i32) }

// ---- drag to choose an area ----
static DRAG: Mutex<(Option<(i32, i32)>, (i32, i32))> = Mutex::new((None, (0, 0)));
static PICKED: Mutex<Option<Area>> = Mutex::new(None);
fn drag_rect(a: (i32, i32), b: (i32, i32)) -> RECT { RECT { left: a.0.min(b.0), top: a.1.min(b.1), right: a.0.max(b.0), bottom: a.1.max(b.1) } }
unsafe extern "system" fn pick_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_LBUTTONDOWN => { *DRAG.lock().unwrap() = (Some(xy(l)), xy(l)); SetCapture(h); }
        WM_MOUSEMOVE => { let mut d = DRAG.lock().unwrap(); if d.0.is_some() { d.1 = xy(l); InvalidateRect(h, null(), 0); } }
        WM_LBUTTONUP => {
            let d = *DRAG.lock().unwrap();
            ReleaseCapture();
            if let Some(a) = d.0 {
                let r = drag_rect(a, xy(l));
                if r.right - r.left >= 32 && r.bottom - r.top >= 32 {
                    let mut o = POINT { x: r.left, y: r.top };
                    ClientToScreen(h, &mut o);
                    *PICKED.lock().unwrap() = Some([o.x, o.y, r.right - r.left, r.bottom - r.top]);
                }
            }
            DestroyWindow(h);
        }
        WM_KEYDOWN if w == VK_ESCAPE as usize => { DestroyWindow(h); }
        WM_RBUTTONDOWN => { DestroyWindow(h); }
        WM_ERASEBKGND => return 1,
        WM_PAINT => {
            let d = *DRAG.lock().unwrap();
            paint(h, |dc, r| {
                fill(dc, r, 0x000B0A0A);
                if let Some(a) = d.0 {
                    let s = drag_rect(a, d.1);
                    fill(dc, RECT { left: s.left - 3, top: s.top - 3, right: s.right + 3, bottom: s.bottom + 3 }, ORANGE);
                    fill(dc, s, KEY);
                    let y = if s.top > 34 { s.top - 32 } else { s.bottom + 6 };
                    let t = RECT { left: s.left - 3, top: y, right: s.left + 137, bottom: y + 26 };
                    fill(dc, t, ORANGE);
                    label(dc, t, &format!("{} x {}", s.right - s.left, s.bottom - s.top), 0x00000917);
                } else { label(dc, r, "Drag to choose the area to record. Press Esc to cancel.", 0x00FFFFFF); }
            });
        }
        WM_DESTROY => PostQuitMessage(0),
        _ => return DefWindowProcW(h, m, w, l),
    }
    0
}
/// Blocks until the user has dragged an area or cancelled. Call from its own thread.
pub fn pick_area() -> Option<Area> {
    unsafe {
        *DRAG.lock().unwrap() = (None, (0, 0));
        *PICKED.lock().unwrap() = None;
        let r = [GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN), GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN)];
        let h = window("RatchetPick", Some(pick_proc), WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW, WS_POPUP, r, IDC_CROSS);
        SetLayeredWindowAttributes(h, KEY, 150, LWA_COLORKEY | LWA_ALPHA);
        ShowWindow(h, SW_SHOW);
        SetForegroundWindow(h);
        pump();
        PICKED.lock().unwrap().take()
    }
}

// ---- frame that stays around the area and can be moved or resized ----
const B: i32 = 7;
const T: i32 = 28;
static FRAME: AtomicIsize = AtomicIsize::new(0);
static FRAME_LOCK: AtomicBool = AtomicBool::new(false);
static FRAME_AREA: Mutex<Option<Area>> = Mutex::new(None);
unsafe extern "system" fn frame_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_NCHITTEST => {
            let (x, y) = xy(l);
            let mut r: RECT = std::mem::zeroed();
            GetWindowRect(h, &mut r);
            if FRAME_LOCK.load(SeqCst) { return if y < r.top + T { HTCAPTION as isize } else { HTNOWHERE as isize }; }
            let (le, ri, to, bo) = (x < r.left + 14, x >= r.right - 14, y < r.top + 6, y >= r.bottom - 14);
            return (match (le, ri, to, bo) { (true, _, true, _) => HTTOPLEFT, (_, true, true, _) => HTTOPRIGHT, (true, _, _, true) => HTBOTTOMLEFT, (_, true, _, true) => HTBOTTOMRIGHT, (_, _, true, _) => HTTOP, (_, _, _, true) => HTBOTTOM, _ if y < r.top + T => HTCAPTION, (true, ..) => HTLEFT, (_, true, ..) => HTRIGHT, _ => HTNOWHERE }) as isize;
        }
        WM_WINDOWPOSCHANGED => {
            let mut r: RECT = std::mem::zeroed();
            GetWindowRect(h, &mut r);
            *FRAME_AREA.lock().unwrap() = Some([r.left + B, r.top + T, (r.right - r.left - 2 * B).max(16), (r.bottom - r.top - T - B).max(16)]);
            InvalidateRect(h, null(), 0);
        }
        WM_GETMINMAXINFO => { (*(l as *mut MINMAXINFO)).ptMinTrackSize = POINT { x: 180, y: 120 }; }
        WM_ERASEBKGND => return 1,
        WM_PAINT => paint(h, |dc, r| {
            let live = FRAME_LOCK.load(SeqCst);
            fill(dc, r, if live { 0x003652FF } else { ORANGE });
            let i = RECT { left: B, top: T, right: r.right - B, bottom: r.bottom - B };
            fill(dc, i, KEY);
            let s = format!("{} x {}   {}", i.right - i.left, i.bottom - i.top, if live { "in use, drag here to move" } else { "drag here to move, edges to resize" });
            label(dc, RECT { left: 4, top: 0, right: r.right - 4, bottom: T }, &s, 0x00000917);
        }),
        WM_CLOSE => { DestroyWindow(h); }
        WM_DESTROY => PostQuitMessage(0),
        _ => return DefWindowProcW(h, m, w, l),
    }
    0
}
fn outer(a: Area) -> Area { [a[0] - B, a[1] - T, a[2] + 2 * B, a[3] + T + B] }
pub fn frame_shown() -> bool { FRAME.load(SeqCst) != 0 }
pub fn frame_show(a: Area) {
    let h = FRAME.load(SeqCst);
    let o = outer(a);
    if h != 0 { unsafe { SetWindowPos(h as HWND, null_mut(), o[0], o[1], o[2], o[3], SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS) }; return; }
    std::thread::spawn(move || unsafe {
        let h = window("RatchetFrame", Some(frame_proc), WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, WS_POPUP, o, IDC_ARROW);
        SetLayeredWindowAttributes(h, KEY, 235, LWA_COLORKEY | LWA_ALPHA);
        FRAME.store(h as isize, SeqCst);
        ShowWindow(h, SW_SHOWNOACTIVATE);
        pump();
        FRAME.store(0, SeqCst);
    });
}
pub fn frame_hide() { let h = FRAME.load(SeqCst); if h != 0 { unsafe { PostMessageW(h as HWND, WM_CLOSE, 0, 0) }; } }
/// While recording the frame can be moved but not resized.
pub fn frame_lock(on: bool) { if FRAME_LOCK.swap(on, SeqCst) != on { let h = FRAME.load(SeqCst); if h != 0 { unsafe { InvalidateRect(h as HWND, null(), 0) }; } } }
pub fn frame_moved() -> Option<Area> { FRAME_AREA.lock().unwrap().take() }

// ---- hotkeys that work inside games ----
pub const MODS: [(&str, u32); 6] = [("None", 0), ("Ctrl", 2), ("Alt", 1), ("Shift", 4), ("Ctrl + Shift", 6), ("Ctrl + Alt", 3)];
static KEYS: Mutex<Vec<(u32, u32)>> = Mutex::new(vec![]);
static FAILED: Mutex<Vec<usize>> = Mutex::new(vec![]);
static KEY_THREAD: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
pub fn failed_keys() -> Vec<usize> { FAILED.lock().unwrap().clone() }
/// (modifiers, key) per action. Key 0 means off.
pub fn set_hotkeys(k: Vec<(u32, u32)>) {
    *KEYS.lock().unwrap() = k;
    let t = KEY_THREAD.load(SeqCst);
    if t != 0 { unsafe { PostThreadMessageW(t, WM_APP, 0, 0) }; }
}
pub fn run_hotkeys(f: impl Fn(usize) + Send + 'static) {
    std::thread::spawn(move || unsafe {
        let mut m: MSG = std::mem::zeroed();
        PeekMessageW(&mut m, null_mut(), 0, 0, PM_NOREMOVE);
        KEY_THREAD.store(GetCurrentThreadId(), SeqCst);
        let set = || {
            let mut bad = vec![];
            for (i, k) in KEYS.lock().unwrap().iter().enumerate() {
                UnregisterHotKey(null_mut(), i as i32);
                if k.1 != 0 && RegisterHotKey(null_mut(), i as i32, k.0 | MOD_NOREPEAT, k.1) == 0 { bad.push(i); }
            }
            *FAILED.lock().unwrap() = bad;
        };
        set();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 { match m.message { WM_APP => set(), WM_HOTKEY => f(m.wParam), _ => {} } }
    });
}

// ---- separate preview window that recordings cannot see ----
static FLOAT: AtomicIsize = AtomicIsize::new(0);
static FLOAT_AT: Mutex<Option<Area>> = Mutex::new(None);
thread_local! { static FLOAT_VIEW: std::cell::RefCell<Option<crate::engine::Preview>> = const { std::cell::RefCell::new(None) }; }
unsafe extern "system" fn float_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_SIZE => { let (x, y) = xy(l); FLOAT_VIEW.with_borrow(|v| if let Some(v) = v { v.on(x > 0 && y > 0); if x > 0 && y > 0 { v.size(x as u32, y as u32); } }); }
        WM_GETMINMAXINFO => { (*(l as *mut MINMAXINFO)).ptMinTrackSize = POINT { x: 260, y: 180 }; }
        WM_ERASEBKGND => return 1,
        WM_CLOSE => {
            let mut p: WINDOWPLACEMENT = std::mem::zeroed();
            p.length = std::mem::size_of::<WINDOWPLACEMENT>() as u32;
            if GetWindowPlacement(h, &mut p) != 0 { let r = p.rcNormalPosition; *FLOAT_AT.lock().unwrap() = Some([r.left, r.top, r.right - r.left, r.bottom - r.top]); }
            // The picture goes before the window it is drawn on.
            FLOAT_VIEW.with_borrow_mut(|v| *v = None);
            DestroyWindow(h);
        }
        WM_DESTROY => PostQuitMessage(0),
        _ => return DefWindowProcW(h, m, w, l),
    }
    0
}
pub fn preview_shown() -> bool { FLOAT.load(SeqCst) != 0 }
/// Where the preview window was when it closed.
pub fn preview_at() -> Option<Area> { *FLOAT_AT.lock().unwrap() }
/// Opens the preview in its own window. It has its own thread, so it keeps running while the app is minimised.
/// Returns false when this Windows cannot hide it; then nothing opens.
pub fn preview_open(last: Option<Area>) -> bool {
    if preview_shown() { return true; }
    let (tell, told) = std::sync::mpsc::channel();
    std::thread::spawn(move || unsafe {
        let mut r: RECT = std::mem::zeroed();
        SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut r as *mut RECT as *mut c_void, 0);
        let on_screen = |a: &Area| a[2] >= 260 && a[3] >= 180 && !MonitorFromRect(&RECT { left: a[0], top: a[1], right: a[0] + a[2], bottom: a[1] + 40 }, MONITOR_DEFAULTTONULL).is_null();
        let w = (r.right - r.left) / 3;
        let at = last.filter(on_screen).unwrap_or([r.right - w - 16, r.bottom - w * 9 / 16 - 56, w, w * 9 / 16 + 40]);
        let h = window("RatchetPreview", Some(float_proc), WS_EX_TOPMOST, WS_OVERLAPPEDWINDOW, at, IDC_ARROW);
        SetWindowTextW(h, wide("Preview (not in your recordings)").as_ptr());
        let icon = LoadIconW(GetModuleHandleW(null()), 1 as *const u16);
        for size in [0, 1] { SendMessageW(h, WM_SETICON, size, icon as isize); }
        let dark = 1i32;
        windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute(h, 20, &dark as *const i32 as *const c_void, 4);
        // Needs Windows 10 version 2004 or newer. Set before the window is ever shown.
        if SetWindowDisplayAffinity(h, WDA_EXCLUDEFROMCAPTURE) == 0 { DestroyWindow(h); let _ = tell.send(false); return; }
        let mut c: RECT = std::mem::zeroed();
        GetClientRect(h, &mut c);
        FLOAT_VIEW.with_borrow_mut(|v| *v = crate::engine::Preview::new(h, c.right.max(16) as u32, c.bottom.max(16) as u32, false));
        FLOAT.store(h as isize, SeqCst);
        ShowWindow(h, SW_SHOWNOACTIVATE);
        let _ = tell.send(true);
        pump();
        FLOAT.store(0, SeqCst);
    });
    told.recv().unwrap_or(false)
}
pub fn preview_close() {
    let h = FLOAT.load(SeqCst);
    if h == 0 { return; }
    unsafe { PostMessageW(h as HWND, WM_CLOSE, 0, 0) };
    for _ in 0..100 { if !preview_shown() { break; } std::thread::sleep(std::time::Duration::from_millis(20)); }
}
/// Test only: lets recordings see the window again, to prove that the test would notice it.
pub fn preview_hidden(on: bool) -> bool { unsafe { SetWindowDisplayAffinity(FLOAT.load(SeqCst) as HWND, if on { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE }) != 0 } }

// ---- the preview's own window inside the app window ----
pub struct Child(pub isize, [i32; 4], bool);
impl Child {
    pub fn new(parent: isize) -> Child {
        unsafe {
            let s = GetWindowLongPtrW(parent as HWND, GWL_STYLE);
            SetWindowLongPtrW(parent as HWND, GWL_STYLE, s | WS_CLIPCHILDREN as isize);
            let h = CreateWindowExW(0, wide("STATIC").as_ptr(), null(), WS_CHILD | WS_CLIPSIBLINGS, 0, 0, 16, 16, parent as HWND, null_mut(), GetModuleHandleW(null()), null());
            Child(h as isize, [0; 4], false)
        }
    }
    /// Returns true when the size changed.
    pub fn place(&mut self, r: [i32; 4], show: bool) -> bool {
        unsafe {
            let sized = r[2..] != self.1[2..];
            if r != self.1 { MoveWindow(self.0 as HWND, r[0], r[1], r[2], r[3], 1); self.1 = r; }
            if show != self.2 { ShowWindow(self.0 as HWND, if show { SW_SHOWNA } else { SW_HIDE }); self.2 = show; }
            sized
        }
    }
}

/// Usable size of the main screen without the taskbar, in points at the current display scaling.
pub fn work_area() -> (f32, f32) {
    unsafe {
        let mut r: RECT = std::mem::zeroed();
        SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut r as *mut RECT as *mut c_void, 0);
        let k = windows_sys::Win32::UI::HiDpi::GetDpiForSystem().max(96) as f32 / 96.0;
        ((r.right - r.left) as f32 / k, (r.bottom - r.top) as f32 / k)
    }
}

/// False when the app is already open; that window is brought forward instead.
pub fn only_copy() -> bool {
    unsafe {
        windows_sys::Win32::System::Threading::CreateMutexW(null(), 1, wide("RatchetRecordingSoftware").as_ptr());
        if GetLastError() != ERROR_ALREADY_EXISTS { return true; }
        let h = FindWindowW(null(), wide("Ratchet Recording Software").as_ptr());
        if !h.is_null() { ShowWindow(h, SW_RESTORE); SetForegroundWindow(h); }
        false
    }
}

// ---- point at a window to choose it ----
/// The engine's name for a window: title, class and program.
pub fn describe(h: isize) -> Option<String> {
    unsafe {
        let h = h as HWND;
        let (mut t, mut c, mut p) = ([0u16; 512], [0u16; 256], [0u16; 1024]);
        let tn = GetWindowTextW(h, t.as_mut_ptr(), 512) as usize;
        let cn = GetClassNameW(h, c.as_mut_ptr(), 256) as usize;
        let mut pid = 0;
        GetWindowThreadProcessId(h, &mut pid);
        let ph = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if ph.is_null() { return None; }
        let mut pn = 1024;
        let ok = QueryFullProcessImageNameW(ph, 0, p.as_mut_ptr(), &mut pn);
        CloseHandle(ph);
        if ok == 0 { return None; }
        let path = String::from_utf16_lossy(&p[..pn as usize]);
        let code = |s: &str| s.replace('#', "#22").replace(':', "#3A");
        Some(format!("{}:{}:{}", code(&String::from_utf16_lossy(&t[..tn])), code(&String::from_utf16_lossy(&c[..cn])), code(path.rsplit('\\').next()?)))
    }
}
/// (title, program) out of the engine's name for a window.
pub fn parts(s: &str) -> (String, String) {
    let v: Vec<String> = s.split(':').map(|x| x.replace("#3A", ":").replace("#22", "#")).collect();
    let exe = v.get(2).cloned().unwrap_or_default();
    (v.first().cloned().unwrap_or_default(), exe)
}
unsafe fn bounds(h: HWND) -> Option<RECT> {
    use windows_sys::Win32::Graphics::Dwm::*;
    let (mut r, mut hidden): (RECT, u32) = std::mem::zeroed();
    DwmGetWindowAttribute(h, DWMWA_CLOAKED as u32, &mut hidden as *mut u32 as *mut c_void, 4);
    if hidden != 0 || IsWindowVisible(h) == 0 || IsIconic(h) != 0 || GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW != 0 { return None; }
    if DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS as u32, &mut r as *mut RECT as *mut c_void, 16) != 0 { GetWindowRect(h, &mut r); }
    let mut pid = 0;
    GetWindowThreadProcessId(h, &mut pid);
    (pid != std::process::id() && GetWindowTextLengthW(h) > 0 && r.right - r.left >= 64 && r.bottom - r.top >= 48).then_some(r)
}
unsafe extern "system" fn under(h: HWND, l: LPARAM) -> i32 {
    let d = &mut *(l as *mut (POINT, isize, RECT));
    if let Some(r) = bounds(h) { if d.0.x >= r.left && d.0.x < r.right && d.0.y >= r.top && d.0.y < r.bottom { d.1 = h as isize; d.2 = r; return 0; } }
    1
}
static OVER: Mutex<Option<(isize, [i32; 4], String)>> = Mutex::new(None);
static CHOSEN: AtomicIsize = AtomicIsize::new(0);
unsafe extern "system" fn point_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_MOUSEMOVE | WM_LBUTTONDOWN => {
            let (x, y) = xy(l);
            let mut d: (POINT, isize, RECT) = (POINT { x, y }, 0, std::mem::zeroed());
            ClientToScreen(h, &mut d.0);
            EnumWindows(Some(under), &mut d as *mut _ as LPARAM);
            let mut o = OVER.lock().unwrap();
            if o.as_ref().map(|x| x.0).unwrap_or(0) != d.1 {
                let mut a = [POINT { x: d.2.left, y: d.2.top }, POINT { x: d.2.right, y: d.2.bottom }];
                for p in &mut a { ScreenToClient(h, p); }
                *o = (d.1 != 0).then(|| { let n = parts(&describe(d.1).unwrap_or_default()); (d.1, [a[0].x, a[0].y, a[1].x, a[1].y], format!("{}   ({})", n.0, n.1.trim_end_matches(".exe"))) });
                InvalidateRect(h, null(), 0);
            }
            drop(o);
            if m == WM_LBUTTONDOWN && d.1 != 0 { CHOSEN.store(d.1, SeqCst); DestroyWindow(h); }
        }
        WM_KEYDOWN if w == VK_ESCAPE as usize => { DestroyWindow(h); }
        WM_RBUTTONDOWN => { DestroyWindow(h); }
        WM_ERASEBKGND => return 1,
        WM_PAINT => {
            let o = OVER.lock().unwrap().clone();
            paint(h, |dc, r| {
                fill(dc, r, 0x000B0A0A);
                let Some((_, q, name)) = &o else { return label(dc, r, "Click the window to record. Press Esc to cancel.", 0x00FFFFFF) };
                fill(dc, RECT { left: q[0], top: q[1], right: q[2], bottom: q[3] }, ORANGE);
                fill(dc, RECT { left: q[0] + 4, top: q[1] + 4, right: q[2] - 4, bottom: q[3] - 4 }, 0x00402A18);
                let t = RECT { left: q[0], top: q[1].max(0), right: q[2], bottom: q[1].max(0) + 32 };
                fill(dc, t, ORANGE);
                label(dc, t, name, 0x00000917);
            });
        }
        WM_DESTROY => PostQuitMessage(0),
        _ => return DefWindowProcW(h, m, w, l),
    }
    0
}
/// Blocks until the user clicked a window or cancelled. Call from its own thread.
pub fn pick_window() -> Option<String> {
    unsafe {
        *OVER.lock().unwrap() = None;
        CHOSEN.store(0, SeqCst);
        let r = [GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN), GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN)];
        let h = window("RatchetPoint", Some(point_proc), WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW, WS_POPUP, r, IDC_HAND);
        SetLayeredWindowAttributes(h, 0, 120, LWA_ALPHA);
        ShowWindow(h, SW_SHOW);
        SetForegroundWindow(h);
        pump();
        let c = CHOSEN.load(SeqCst);
        if c == 0 { None } else { describe(c) }
    }
}
/// The window in use right now, if it is a normal, reasonably big one.
pub fn front_window() -> Option<(isize, String)> {
    unsafe {
        let h = GetForegroundWindow();
        let r = bounds(h)?;
        if r.right - r.left < 240 || r.bottom - r.top < 160 { return None; }
        Some((h as isize, describe(h as isize)?))
    }
}
