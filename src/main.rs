#![windows_subsystem = "windows"]
#[cfg(feature = "drive")]
mod drive;
mod engine;
mod ffi;
mod selftest;
mod smooth;
mod studio;
mod ui;
mod win;
use std::sync::{Arc, Mutex};
use std::time::Duration;

fn main() {
    unsafe { windows_sys::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(windows_sys::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let app = std::env::current_exe().unwrap().parent().unwrap().to_path_buf();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "--smooth") && args.len() > 5 { return smooth::command(&app, &args[1..]); }
    let testing = args.iter().any(|a| a.starts_with("--self-test") || a.starts_with("--drive="));
    if !testing && !win::only_copy() { return; }
    let s = match studio::Studio::new(&app) {
        Ok(s) => Arc::new(Mutex::new(s)),
        Err(m) => return win::message(&m),
    };
    if args.first().is_some_and(|a| a.starts_with("--self-test")) { selftest::run(s, &args[1..], args[0] == "--self-test"); std::process::exit(0); }
    let t = s.clone();
    std::thread::spawn(move || loop { std::thread::sleep(Duration::from_millis(80)); t.lock().unwrap().tick(); });
    let k = s.clone();
    win::set_hotkeys(ui::hotkeys(&s.lock().unwrap().cfg));
    win::run_hotkeys(move |i| k.lock().unwrap().action(i));
    let page = args.iter().find_map(|a| a.strip_prefix("--page=")).and_then(|x| x.parse().ok()).unwrap_or(0);
    if let Err(e) = ui::run(s.clone(), page) { win::message(&format!("The window could not open: {e}")); }
    win::preview_close();
    let mut s = s.lock().unwrap();
    if let Some(a) = win::preview_at() { s.cfg.preview = Some(a); s.save(); }
    s.close();
    std::process::exit(0);
}
