//! `--self-test OUT_FILE [rtmp-address]`: records, pauses, saves a replay and streams to a local server.
use crate::studio::*;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub fn run(s: Arc<Mutex<Studio>>, a: &[String], all: bool) {
    let out = std::path::PathBuf::from(a.first().map(String::as_str).unwrap_or("self-test.txt"));
    let dir = out.parent().unwrap().to_path_buf();
    let log = std::cell::RefCell::new(String::new());
    let say = |t: String| { log.borrow_mut().push_str(&(t + "\n")); let _ = std::fs::write(&out, &*log.borrow()); };
    let mut s = s.lock().unwrap();
    say(format!("recordings folder {}", s.cfg.folder));
    s.cfg.folder = dir.to_string_lossy().into_owned();
    say(format!("encoders {:?} missing {:?}", s.e.encoders.iter().map(|e| &e.name).collect::<Vec<_>>(), s.e.missing));
    fn wait(s: &mut Studio, ms: u64) { let t = Instant::now(); while t.elapsed() < Duration::from_millis(ms) { s.tick(); std::thread::sleep(Duration::from_millis(30)); } }
    fn stop(s: &mut Studio) { s.toggle_record(); let t = Instant::now(); while s.status().recording && t.elapsed().as_secs() < 15 { wait(s, 50); } }
    if all {
    for (fmt, w, h, fps, enc, rate, split, tracks) in [("mp4", 2560, 1440, 165, "auto", 0, 0, false), ("mkv", 3840, 2160, 60, "obs_nvenc_hevc_tex", 1, 0, true), ("mov", 2560, 1440, 120, "auto", 2, 0, false), ("mp4", 1280, 720, 30, "obs_x264", 0, 0, false)] {
        s.cfg.format = fmt.into(); s.cfg.width = w; s.cfg.height = h; s.cfg.fps = fps; s.cfg.encoder = enc.into(); s.cfg.rate = rate; s.cfg.mbps = 50; s.cfg.split_min = split; s.cfg.separate_tracks = tracks;
        s.apply();
        wait(&mut s, 700);
        s.toggle_record();
        let line: Vec<u32> = (0..10).map(|_| { wait(&mut s, 200); s.status().skipped }).collect();
        say(format!("skipped so far, every 0.2 s: {line:?}"));
        s.toggle_pause();
        let p = s.status().rec_secs;
        wait(&mut s, 1500);
        let q = s.status().rec_secs;
        s.toggle_pause();
        wait(&mut s, 2000);
        let st = s.status();
        stop(&mut s);
        say(format!("record {fmt} {w}x{h}@{fps} {enc}: {:.2}s, moved while paused {:.2}s, late {}, skipped {}, note {:?}, file {:?}", st.rec_secs, q - p, st.late, st.skipped, s.note, s.last_file));
    }
    s.cfg.format = "mp4".into(); s.cfg.width = 2560; s.cfg.height = 1440; s.cfg.fps = 120; s.cfg.encoder = "auto".into(); s.cfg.rate = 0; s.cfg.replay_secs = 3; s.cfg.separate_tracks = false;
    s.apply();
    if let Some(addr) = a.get(1) { s.cfg.service = 3; s.cfg.server = addr.clone(); s.cfg.key = crate::win::protect("local-test"); s.cfg.stream_height = 1080; s.toggle_live(); }
    s.toggle_replay();
    wait(&mut s, 1000);
    s.toggle_record();
    wait(&mut s, 6000);
    s.save_replay();
    wait(&mut s, 2500);
    let st = s.status();
    say(format!("all at once: rec {} replay {} live {} {:.0} kbps dropped {} late {} skipped {} note {:?} replay file {:?}", st.recording, st.replay, st.live, st.live_kbps, st.live_dropped, st.late, st.skipped, s.note, s.last_file));
    s.toggle_live();
    wait(&mut s, 1500);
    say(format!("stream off: live {} note {:?}", s.status().live, s.note));
    stop(&mut s);
    s.toggle_replay();
    wait(&mut s, 800);
    say(format!("end: busy {} note {:?}", s.busy(), s.note));
    let mon = s.monitors[0].rect;
    s.cfg.match_source = true; s.cfg.scenes[0].sources.clear();
    s.add(Kind::Area, "Area", "", [mon[0] + 200, mon[1] + 150, 1002, 601]);
    s.add(Kind::Text, "Title", "DeadRAC", [0; 4]);
    s.apply();
    wait(&mut s, 600);
    s.toggle_record();
    wait(&mut s, 1500);
    stop(&mut s);
    say(format!("area: canvas {:?} note {:?} file {:?}", s.status().canvas, s.note, s.last_file));
    }
    if a.get(1).is_some_and(|x| x == "follow") {
        let Some(t) = s.targets(Kind::App).into_iter().find(|x| crate::win::parts(&x.1).1.eq_ignore_ascii_case(&a[2])) else { return say("app not found".into()) };
        s.cfg.width = 1280; s.cfg.height = 720; s.cfg.fps = 60; s.cfg.mic.on = false;
        s.sources().clear();
        s.add(Kind::App, "Picked", &t.1, [0; 4]);
        s.apply();
        s.toggle_record();
        let began = Instant::now();
        let mut seen = String::new();
        while began.elapsed().as_secs() < 13 {
            wait(&mut s, 50);
            let now = crate::win::front_window().map(|w| crate::win::parts(&w.1)).filter(|p| p.1.eq_ignore_ascii_case(&a[2])).map(|p| p.0).unwrap_or("another program".into());
            if now != seen { say(format!("{:5.2}s in front: {now}", began.elapsed().as_secs_f32())); seen = now; }
        }
        let st = s.status();
        stop(&mut s);
        return say(format!("late {}, skipped {}, {:?}\ndone", st.late, st.skipped, s.note));
    }
    if a.get(1).is_some_and(|x| x == "preview") {
        // Records the spot where the preview window is: without it, with it, and with its hiding switched off.
        let m = s.monitors[0].rect;
        let at = [m[0] + 60, m[1] + 60, 640, 400];
        s.cfg.match_source = true; s.cfg.fps = 60; s.cfg.mic.on = false; s.cfg.desktop.on = false;
        s.sources().clear();
        s.add(Kind::Area, "Area", "", at);
        s.add(Kind::Text, "Title", "PREVIEW", [0; 4]);
        s.apply();
        for step in ["closed", "hidden", "seen"] {
            if step == "hidden" { say(format!("opened {}", crate::win::preview_open(Some(at)))); }
            if step == "seen" { s.cfg.fps = 30; s.apply(); say(format!("hiding off {}", crate::win::preview_hidden(false))); }
            wait(&mut s, 700);
            s.toggle_record();
            wait(&mut s, 1500);
            let st = s.status();
            stop(&mut s);
            say(format!("{step}: late {}, skipped {}, note {:?}, file {:?}", st.late, st.skipped, s.note, s.last_file));
        }
        crate::win::preview_close();
        return say(format!("still open {}, was at {:?}\ndone", crate::win::preview_shown(), crate::win::preview_at()));
    }
    if a.get(1).is_some_and(|x| x == "long") {
        s.cfg.width = 2560; s.cfg.height = 1440; s.cfg.fps = 165;
        for effort in [1, 0] {
            s.cfg.effort = effort;
            s.apply();
            wait(&mut s, 700);
            s.toggle_record();
            let run: Vec<u32> = (0..14).map(|_| { wait(&mut s, 1000); s.status().skipped }).collect();
            s.toggle_pause();
            wait(&mut s, 2000);
            let paused = s.status().skipped;
            s.toggle_pause();
            let after: Vec<u32> = (0..8).map(|_| { wait(&mut s, 250); s.status().skipped }).collect();
            stop(&mut s);
            say(format!("effort {effort}: each second {run:?}, end of pause {paused}, after resume {after:?}"));
        }
        return say("done".into());
    }
    let apps = s.targets(Kind::App);
    say(format!("windows {} apps {:?}", s.targets(Kind::Window).len(), apps.iter().map(|x| crate::win::parts(&x.1).1).collect::<Vec<_>>()));
    if let Some(t) = a.get(2).and_then(|n| apps.iter().find(|x| crate::win::parts(&x.1).1.eq_ignore_ascii_case(n))) {
        s.cfg.mic.on = false;
        for kind in [Kind::App, Kind::Window] {
            s.cfg.match_source = false; s.cfg.width = 1280; s.cfg.height = 720; s.cfg.fps = 60;
            s.sources().clear();
            s.add(kind, "Picked", &t.1, [0; 4]);
            s.sources()[0].own_sound = kind == Kind::App;
            s.apply();
            wait(&mut s, 1200);
            s.toggle_record();
            wait(&mut s, 2500);
            stop(&mut s);
            say(format!("{kind:?}: only its sound {:?}, note {:?}, file {:?}", s.own_sound(), s.note, s.last_file));
        }
    }
    say("done".into());
}
