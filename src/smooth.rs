//! Turns videos into smooth 60 fps: FFmpeg reads and saves them, smooth-worker draws the in-between frames, one worker per graphics card.
//! Nothing is written to disk but the finished video. The original file is only read.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::mpsc::channel;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// What the user chose on the Smooth video tab.
#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Choice { pub height: u32, pub several: bool, pub card: String, pub skip: Vec<String>, pub folder: String }
impl Default for Choice { fn default() -> Self { Choice { height: 0, several: false, card: String::new(), skip: vec![], folder: String::new() } } }

#[derive(Clone, PartialEq)]
pub struct Card { pub n: usize, pub built_in: bool, pub name: String }
#[derive(Clone, PartialEq)]
pub enum State { Waiting, Working, Done(PathBuf), Failed(String) }
#[derive(Clone)]
pub struct Item { pub id: u64, pub path: PathBuf, pub about: String, pub state: State, pub part: f32, pub line: String }

#[derive(Default)]
pub struct Smooth { pub items: Mutex<Vec<Item>>, pub cards: Mutex<Option<Vec<Card>>>, pub running: AtomicBool, stop: AtomicBool, next: AtomicU64, now: Mutex<Option<Arc<Run>>> }

fn tools(app: &Path) -> PathBuf { app.join("smooth") }
fn quiet(exe: PathBuf) -> Command {
    let mut c = Command::new(&exe);
    c.current_dir(exe.parent().unwrap()).creation_flags(0x0800_0000 | 0x4000); // no window, below normal priority
    c
}
/// The chosen cards that are in this PC. Falls back to the first one, so a settings file from another PC still works.
pub fn chosen(c: &Choice, cards: &[Card]) -> Vec<Card> {
    let v: Vec<Card> = if c.several { cards.iter().filter(|x| !c.skip.contains(&x.name)).cloned().collect() } else { cards.iter().filter(|x| x.name == c.card).take(1).cloned().collect() };
    if v.is_empty() { cards.iter().take(1).cloned().collect() } else { v }
}

impl Smooth {
    /// Separate graphics cards first, then those built into the processor.
    pub fn find_cards(&self, app: &Path) -> Vec<Card> {
        if let Some(c) = &*self.cards.lock().unwrap() { return c.clone(); }
        let out = quiet(tools(app).join("smooth-worker.exe")).arg("--list").stdin(Stdio::null()).stderr(Stdio::null()).output();
        let text = out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
        let mut v: Vec<Card> = vec![];
        for l in text.lines() {
            let p: Vec<&str> = l.splitn(3, '\t').collect();
            let (Some(n), Some(kind), Some(name)) = (p.first().and_then(|x| x.parse().ok()), p.get(1), p.get(2)) else { continue };
            if !matches!(*kind, "0" | "1") { continue; } // software stand-ins are far too slow
            let same = v.iter().filter(|c| c.name.split(" #").next() == Some(name.trim())).count();
            v.push(Card { n, built_in: *kind == "1", name: if same == 0 { name.trim().into() } else { format!("{} #{}", name.trim(), same + 1) } });
        }
        v.sort_by_key(|c| (c.built_in, c.n));
        *self.cards.lock().unwrap() = Some(v.clone());
        v
    }
    pub fn add(self: &Arc<Self>, app: &Path, files: Vec<PathBuf>) {
        for path in files.into_iter().filter(|p| p.is_file()) {
            let id = self.next.fetch_add(1, SeqCst);
            self.items.lock().unwrap().push(Item { id, path: path.clone(), about: "Reading...".into(), state: State::Waiting, part: 0.0, line: String::new() });
            let (me, app) = (self.clone(), app.to_path_buf());
            std::thread::spawn(move || {
                let about = probe(&app, &path).map(|i| i.about());
                me.edit(id, |x| match about { Ok(t) => x.about = t, Err(e) => { x.about = String::new(); x.state = State::Failed(e); } });
            });
        }
    }
    fn edit(&self, id: u64, f: impl FnOnce(&mut Item)) { if let Some(x) = self.items.lock().unwrap().iter_mut().find(|x| x.id == id) { f(x); } }
    pub fn stop(&self) { self.stop.store(true, SeqCst); if let Some(r) = &*self.now.lock().unwrap() { r.end(None); } }
    /// Stops and waits until the unfinished file is gone.
    pub fn stop_and_wait(&self) { self.stop(); let t = Instant::now(); while self.running.load(SeqCst) && t.elapsed().as_secs() < 8 { std::thread::sleep(Duration::from_millis(30)); } }
    pub fn start(self: &Arc<Self>, app: &Path, c: Choice, folder: PathBuf) {
        if self.running.swap(true, SeqCst) { return; }
        self.stop.store(false, SeqCst);
        let (me, app) = (self.clone(), app.to_path_buf());
        std::thread::spawn(move || {
            let cards = chosen(&c, &me.find_cards(&app));
            // What a crash or power cut left behind. Only one copy of the app runs, so nobody else is using these.
            for f in std::fs::read_dir(&folder).into_iter().flatten().flatten() { if f.file_name().to_string_lossy().ends_with(".mp4.unfinished") { let _ = std::fs::remove_file(f.path()); } }
            while !me.stop.load(SeqCst) {
                let Some(x) = me.items.lock().unwrap().iter().find(|x| x.state == State::Waiting).cloned() else { break };
                me.edit(x.id, |i| { i.state = State::Working; i.part = 0.0; i.line = "Starting...".into(); });
                let run = Arc::new(Run::default());
                *me.now.lock().unwrap() = Some(run.clone());
                if me.stop.load(SeqCst) { run.end(None); }
                let r = convert(&app, &x.path, &folder, c.height, &cards, &run, |part, line| me.edit(x.id, |i| { i.part = part; i.line = line; }));
                *me.now.lock().unwrap() = None;
                let stopped = me.stop.load(SeqCst);
                me.edit(x.id, |i| { i.part = 0.0; match r { Ok((p, line)) => { i.state = State::Done(p); i.line = line; } Err(_) if stopped => { i.state = State::Waiting; i.line = String::new(); } Err(e) => i.state = State::Failed(e) } });
            }
            me.running.store(false, SeqCst);
        });
    }
}

// ---- What is in the file

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Rate { pub n: u64, pub d: u64 }
impl Rate {
    fn read(s: &str) -> Option<Rate> { let (n, d) = s.split_once('/')?; let r = Rate { n: n.parse().ok()?, d: d.parse().ok()? }; (r.n > 0 && r.d > 0).then_some(r) }
    fn f(self) -> f64 { self.n as f64 / self.d as f64 }
}
const RATES: [(u64, u64); 20] = [(5, 1), (8, 1), (10, 1), (12, 1), (25, 2), (15, 1), (16, 1), (18, 1), (20, 1), (24000, 1001), (24, 1), (25, 1), (30000, 1001), (30, 1), (40, 1), (48000, 1001), (48, 1), (50, 1), (60000, 1001), (60, 1)];
/// A steady rate for the file. Phones and screen recorders wobble around one; those get the nearest usual rate that keeps every frame.
fn steady(avg: Option<Rate>, top: Option<Rate>) -> Rate {
    let avg = avg.or(top).unwrap_or(Rate { n: 30, d: 1 });
    if let Some(t) = top { if (t.f() / avg.f() - 1.0).abs() < 0.0004 && t.f() <= 480.0 { return t; } }
    let near = RATES.iter().map(|&(n, d)| Rate { n, d }).min_by(|a, b| (a.f() - avg.f()).abs().total_cmp(&(b.f() - avg.f()).abs())).unwrap();
    if (near.f() / avg.f() - 1.0).abs() < 0.004 { return near; }
    RATES.iter().map(|&(n, d)| Rate { n, d }).filter(|r| r.d == 1).find(|r| r.f() > avg.f()).unwrap_or(Rate { n: avg.f().round() as u64, d: 1 })
}
fn target(src: Rate) -> Rate { if src.d % 1001 == 0 { Rate { n: 60000, d: 1001 } } else { Rate { n: 60, d: 1 } } }

pub struct Info { index: u64, w: u32, h: u32, rate: Rate, secs: f64, interlaced: bool, hdr: Option<&'static str>, matrix: Option<&'static str>, sound: Vec<String>, subs: Vec<u64> }
impl Info { fn about(&self) -> String { format!("{} x {}, {} fps, {}", self.w, self.h, (self.rate.f() * 100.0).round() / 100.0, crate::ui::clock(self.secs)) } }
fn probe(app: &Path, file: &Path) -> Result<Info, String> {
    let o = quiet(tools(app).join("ffprobe.exe")).args(["-v", "error", "-of", "json", "-show_streams", "-show_format"]).arg(file).stdin(Stdio::null()).output().map_err(|_| "The smooth folder is missing from the app. Unpack the download again.".to_string())?;
    let bad = || "This file could not be read as a video.".to_string();
    let j: serde_json::Value = serde_json::from_slice(&o.stdout).map_err(|_| bad())?;
    let streams = j["streams"].as_array().ok_or_else(bad)?;
    let t = |v: &serde_json::Value, k: &str| v[k].as_str().unwrap_or("").to_string();
    let v = streams.iter().find(|s| s["codec_type"] == "video" && s["disposition"]["attached_pic"] != 1).ok_or_else(bad)?;
    let (mut w, mut h) = (v["width"].as_u64().unwrap_or(0) as f64, v["height"].as_u64().unwrap_or(0) as f64);
    if w < 2.0 || h < 2.0 { return Err(bad()); }
    if let Some((a, b)) = t(v, "sample_aspect_ratio").split_once(':').and_then(|(a, b)| Some((a.parse::<f64>().ok()?, b.parse::<f64>().ok()?))) { if a > 0.0 && b > 0.0 { w *= a / b; } }
    let turn = v["side_data_list"].as_array().and_then(|l| l.iter().find_map(|s| s["rotation"].as_f64())).unwrap_or(0.0);
    if (turn.abs() as i64 + 45) / 90 % 2 == 1 { std::mem::swap(&mut w, &mut h); }
    let secs = t(v, "duration").parse().ok().or_else(|| t(&j["format"], "duration").parse().ok()).unwrap_or(0.0);
    let space = t(v, "color_space");
    Ok(Info {
        index: v["index"].as_u64().unwrap_or(0), w: even(w), h: even(h), rate: steady(Rate::read(&t(v, "avg_frame_rate")), Rate::read(&t(v, "r_frame_rate"))), secs,
        interlaced: matches!(t(v, "field_order").as_str(), "tt" | "bb" | "tb" | "bt"), hdr: ["smpte2084", "arib-std-b67"].into_iter().find(|x| *x == t(v, "color_transfer")),
        matrix: (space.is_empty() || space == "unknown").then_some(if h >= 720.0 { "bt709" } else { "smpte170m" }),
        sound: streams.iter().filter(|s| s["codec_type"] == "audio").map(|s| t(s, "codec_name")).collect(),
        subs: streams.iter().filter(|s| matches!(t(s, "codec_name").as_str(), "subrip" | "ass" | "mov_text" | "webvtt")).filter_map(|s| s["index"].as_u64()).collect(),
    })
}
fn even(x: f64) -> u32 { ((x / 2.0).round() as u32 * 2).max(2) }
/// Fits the picture into the chosen size (a 16:9 frame, or 9:16 for upright videos) and keeps its shape. 0 keeps the size.
pub fn fit(w: u32, h: u32, height: u32) -> (u32, u32) {
    if height == 0 { return (w, h); }
    let (long, short) = (even(height as f64 * 16.0 / 9.0) as f64, height as f64);
    let (bw, bh) = if w >= h { (long, short) } else { (short, long) };
    let k = (bw / w as f64).min(bh / h as f64);
    (even(w as f64 * k), even(h as f64 * k))
}

// ---- One conversion

/// Everything running for one file. `end` stops all of it, whichever part notices a problem first.
#[derive(Default)]
pub struct Run { over: AtomicBool, why: Mutex<Option<String>>, kids: Mutex<Vec<Arc<Mutex<Child>>>>, bell: Condvar, state: Mutex<Work> }
#[derive(Default)]
struct Work { pairs: VecDeque<Pair>, read_all: bool, ready: BTreeMap<u64, Pic>, written: u64, total: Option<u64> }
type Pic = Arc<Vec<u8>>;
struct Pair { a: Pic, b: Pic, steps: Vec<(u64, f32)> }
impl Run {
    fn end(&self, why: Option<String>) {
        { let mut w = self.why.lock().unwrap(); if w.is_none() { *w = why; } }
        self.over.store(true, SeqCst);
        for k in self.kids.lock().unwrap().iter() { let _ = k.lock().unwrap().kill(); }
        self.bell.notify_all();
    }
    fn is_over(&self) -> bool { self.over.load(SeqCst) }
    fn start(&self, c: &mut Command) -> Result<(Arc<Mutex<Child>>, Option<ChildStdin>, Option<ChildStdout>, std::process::ChildStderr), String> {
        let mut k = c.stderr(Stdio::piped()).spawn().map_err(|e| format!("A part of the app could not start: {e}"))?;
        let (i, o, e) = (k.stdin.take(), k.stdout.take(), k.stderr.take().unwrap());
        let k = Arc::new(Mutex::new(k));
        self.kids.lock().unwrap().push(k.clone());
        if self.is_over() { let _ = k.lock().unwrap().kill(); }
        Ok((k, i, o, e))
    }
    /// Waits until `f` gives something. None once everything was stopped.
    fn wait<T>(&self, mut f: impl FnMut(&mut Work) -> Option<T>) -> Option<T> {
        let mut g = self.state.lock().unwrap();
        loop {
            if self.is_over() { return None; }
            if let Some(x) = f(&mut g) { self.bell.notify_all(); return Some(x); }
            g = self.bell.wait_timeout(g, Duration::from_millis(200)).unwrap().0;
        }
    }
}
fn exit_ok(k: &Arc<Mutex<Child>>) -> bool {
    loop { match k.lock().unwrap().try_wait() { Ok(Some(s)) => return s.success(), Ok(None) => {} Err(_) => return false } std::thread::sleep(Duration::from_millis(15)); }
}

/// A coarse grey picture and its brightness spread, to notice where the film cuts to another shot.
struct Glance { spots: Vec<u8>, bars: [u32; 32], cols: usize, rows: usize }
fn glance(p: &[u8], w: usize, h: usize) -> Glance {
    let (cols, rows) = (160.min(w), 90.min(h));
    let mut g = Glance { spots: Vec::with_capacity(cols * rows), bars: [0; 32], cols, rows };
    for y in 0..rows { for x in 0..cols {
        // The average of 16 points in each cell: single points would flicker with fine detail.
        let mut l = 0u32;
        for v in 0..4 { for u in 0..4 {
            let i = ((y * 8 + v * 2 + 1) * h / (rows * 8) * w + (x * 8 + u * 2 + 1) * w / (cols * 8)) * 3;
            l += p[i] as u32 * 29 + p[i + 1] as u32 * 150 + p[i + 2] as u32 * 77;
        } }
        let l = (l >> 12) as u8;
        g.spots.push(l); g.bars[(l >> 3) as usize] += 1;
    } }
    g
}
/// Average change 0-255, change of the brightness spread 0-2, and the change that is left after following every part's movement.
fn change(a: &Glance, b: &Glance) -> (f32, f32, f32) {
    let n = a.spots.len() as f32;
    let moved = a.spots.iter().zip(&b.spots).map(|(x, y)| x.abs_diff(*y) as u32).sum::<u32>() as f32 / n;
    let spread = a.bars.iter().zip(&b.bars).map(|(x, y)| x.abs_diff(*y)).sum::<u32>() as f32 / n;
    const SIDE: usize = 10;
    const FAR: isize = 12;
    if moved < 6.0 || a.cols < SIDE * 3 || a.rows < SIDE * 3 { return (moved, spread, 0.0); }
    let (mut left, mut parts) = (0u32, 0u32);
    for by in (0..=a.rows - SIDE).step_by(SIDE) { for bx in (0..=a.cols - SIDE).step_by(SIDE) {
        let mut best = u32::MAX;
        for dy in -FAR..=FAR { for dx in -FAR..=FAR {
            let (x, y) = (bx as isize + dx, by as isize + dy);
            if x < 0 || y < 0 || x as usize + SIDE > a.cols || y as usize + SIDE > a.rows { continue; }
            let mut d = 0u32;
            for r in 0..SIDE {
                let (p, q) = ((by + r) * a.cols + bx, (y as usize + r) * a.cols + x as usize);
                d += a.spots[p..p + SIDE].iter().zip(&b.spots[q..q + SIDE]).map(|(x, y)| x.abs_diff(*y) as u32).sum::<u32>();
                if d >= best { break; }
            }
            best = best.min(d);
        } }
        left += best; parts += (SIDE * SIDE) as u32;
    } }
    (moved, spread, left as f32 / parts as f32)
}
/// A new shot: what is on screen cannot be explained by movement, and much less so than a moment before.
fn is_cut((moved, spread, left): (f32, f32, f32), before: f32) -> bool { moved > 9.0 && left > 5.0 && (left > before.max(1.0) * 2.5 || (spread > 0.7 && left > 9.0)) }

/// The best encoder that really works at this size, graphics cards first.
fn saver(app: &Path, w: u32, h: u32) -> Vec<&'static str> {
    let all: [&[&str]; 4] = if w > 4096 || h > 4096 { [
        &["hevc_nvenc", "-preset", "p6", "-tune", "hq", "-rc", "vbr", "-cq", "18", "-b:v", "0", "-tag:v", "hvc1"], &["hevc_amf", "-quality", "quality", "-rc", "cqp", "-qp_i", "18", "-qp_p", "19", "-tag:v", "hvc1"],
        &["hevc_qsv", "-preset", "slower", "-global_quality", "18", "-tag:v", "hvc1"], &["libx265", "-preset", "medium", "-crf", "17", "-tag:v", "hvc1"]]
    } else { [
        &["h264_nvenc", "-preset", "p6", "-tune", "hq", "-rc", "vbr", "-cq", "17", "-b:v", "0", "-spatial-aq", "1", "-profile:v", "high"], &["h264_amf", "-quality", "quality", "-rc", "cqp", "-qp_i", "17", "-qp_p", "18", "-profile:v", "high"],
        &["h264_qsv", "-preset", "slower", "-global_quality", "17", "-profile:v", "high"], &["libx264", "-preset", "medium", "-crf", "16", "-profile:v", "high"]]
    };
    for e in &all[..3] {
        let ok = quiet(tools(app).join("ffmpeg.exe")).args(["-v", "quiet", "-f", "lavfi", "-i", &format!("color=s={w}x{h}:r=60"), "-frames:v", "3", "-pix_fmt", "yuv420p", "-c:v"]).args(*e).args(["-f", "null", "-"]).stdin(Stdio::null()).status().is_ok_and(|s| s.success());
        if ok { return e.to_vec(); }
    }
    all[3].to_vec()
}

pub fn convert(app: &Path, file: &Path, folder: &Path, height: u32, cards: &[Card], run: &Arc<Run>, tell: impl Fn(f32, String)) -> Result<(PathBuf, String), String> {
    let began = Instant::now();
    let i = probe(app, file)?;
    let (s, t) = (i.rate, target(i.rate));
    let (ow, oh) = fit(i.w, i.h, height);
    let draw = s.f() < t.f() * 0.999;
    if !draw && (ow, oh) == (i.w, i.h) && s.f() < t.f() * 1.01 { return Err("This video is already 60 fps in this size, so there is nothing to do. Pick another size to change that.".into()); }
    if draw && cards.is_empty() { return Err("No graphics card that can do this was found. Update the graphics driver and try again.".into()); }
    // Frames are drawn at the smaller of the two sizes: shrinking first loses nothing, enlarging comes last.
    let (w, h) = if (ow as u64 * oh as u64) < i.w as u64 * i.h as u64 { (ow, oh) } else { (i.w, i.h) };
    let size = w as usize * h as usize * 3;
    std::fs::create_dir_all(folder).map_err(|e| format!("The folder for finished videos could not be made: {e}"))?;
    let stem = format!("{} 60fps {}", file.file_stem().map(|x| x.to_string_lossy().into_owned()).unwrap_or("Video".into()), if height == 0 { format!("{}x{}", ow, oh) } else if height == 2160 { "4K".into() } else { format!("{height}p") });
    let done = (1..).map(|n| folder.join(if n == 1 { format!("{stem}.mp4") } else { format!("{stem} ({n}).mp4") })).find(|p| !p.exists()).unwrap();
    let part = folder.join(format!("{}.unfinished", done.file_name().unwrap().to_string_lossy()));
    let enc = saver(app, ow, oh);

    let mut vf = vec![];
    if i.interlaced { vf.push("bwdif=mode=send_frame".to_string()); }
    // Some HDR files leave out part of their labels. HDR video always uses these.
    if let Some(trc) = i.hdr { vf.push(format!("setparams=color_primaries=bt2020:colorspace=bt2020nc:color_trc={trc}")); vf.push("zscale=t=linear:npl=203,format=gbrpf32le,zscale=p=bt709,tonemap=mobius:param=0.6:desat=0,zscale=t=bt709:m=bt709:r=tv,format=yuv444p".into()); }
    let r = if draw { s } else { t };
    vf.push(format!("fps={}/{}:start_time=0", r.n, r.d));
    vf.push(format!("scale={w}:{h}:flags=lanczos+accurate_rnd+full_chroma_int{}", i.matrix.filter(|_| i.hdr.is_none()).map(|m| format!(":in_color_matrix={m}")).unwrap_or_default()));
    let (dec, _, dout, derr) = run.start(quiet(tools(app).join("ffmpeg.exe")).args(["-v", "error", "-nostdin", "-i"]).arg(file).args(["-map", &format!("0:{}", i.index), "-an", "-sn", "-vf", &vf.join(","), "-pix_fmt", "bgr24", "-f", "rawvideo", "-"]).stdin(Stdio::null()).stdout(Stdio::piped()))?;
    let mut c = quiet(tools(app).join("ffmpeg.exe"));
    c.args(["-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "bgr24", "-s", &format!("{w}x{h}"), "-r", &format!("{}/{}", t.n, t.d), "-thread_queue_size", "4", "-i", "-", "-i"]).arg(file);
    c.args(["-map", "0:v", "-map", "1:a?", "-map_metadata", "1", "-map_chapters", "1"]);
    for x in &i.subs { c.args(["-map", &format!("1:{x}")]); }
    c.args(["-vf", &format!("scale={ow}:{oh}:flags=lanczos+accurate_rnd+full_chroma_int:out_color_matrix=bt709:out_range=tv,setsar=1,format=yuv420p"), "-color_primaries", "bt709", "-color_trc", "bt709", "-colorspace", "bt709", "-color_range", "tv", "-c:v"]).args(&enc);
    for (n, a) in i.sound.iter().enumerate() { if matches!(a.as_str(), "aac" | "mp3" | "ac3" | "eac3") { c.args([&format!("-c:a:{n}"), "copy"]); } else { c.args([&format!("-c:a:{n}"), "aac", &format!("-b:a:{n}"), "320k"]); } }
    c.args(["-c:s", "mov_text", "-metadata:s:v:0", "rotate=0", "-movflags", "+faststart", "-f", "mp4"]).arg(&part).stdin(Stdio::piped()).stdout(Stdio::null());
    let (enc_kid, ein, _, eerr) = run.start(&mut c).inspect_err(|_| run.end(None))?;

    let mut threads = vec![];
    let notes: Arc<Mutex<[String; 2]>> = Default::default();
    for (n, e) in [(0, derr), (1, eerr)] { let notes = notes.clone(); threads.push(std::thread::spawn(move || for l in BufReader::new(e).lines().map_while(Result::ok) { if !l.trim().is_empty() { notes.lock().unwrap()[n] = l; } })); }
    let window = (1_200_000_000 / size as u64).clamp(16, 120);
    // Reads the original frames and decides how each new frame is made.
    { let (run, mut from) = (run.clone(), BufReader::with_capacity(1 << 20, dout.unwrap())); threads.push(std::thread::spawn(move || {
        let show = std::env::var_os("SMOOTH_SHOW").is_some();
        let mut next = || -> Option<Pic> { let mut b = vec![0u8; size]; from.read_exact(&mut b).ok()?; Some(Arc::new(b)) };
        // New frame k sits at original frame k * up / down.
        let (up, down) = if draw { (s.n * t.d, s.d * t.n) } else { (1, 1) };
        let (mut k, mut n, mut last) = (0u64, 0u64, 0f32);
        let mut a = next();
        let mut ga = a.as_ref().map(|a| glance(a, w as usize, h as usize));
        while let Some(x) = a {
            let b = next();
            let gb = b.as_ref().map(|b| glance(b, w as usize, h as usize));
            let c = match (&ga, &gb) { (Some(a), Some(b)) => change(a, b), _ => (0.0, 0.0, 0.0) };
            let (moved, cut) = (c.0, is_cut(c, last));
            if show { eprintln!("{n} {:.1} {:.2} {:.1}{}", c.0, c.1, c.2, if cut { " CUT" } else { "" }); }
            last = if cut { 0.0 } else { c.2 };
            let mut steps = vec![];
            while k * up / down == n {
                let at = (k * up % down) as f32 / down as f32;
                // At a cut, and when nothing moves, the nearest original is right. Blending two shots would not be.
                let keep = match &b { None => Some(&x), Some(_) if at == 0.0 => Some(&x), Some(b) if cut => Some(if at < 0.5 { &x } else { b }), Some(b) if moved == 0.0 && **b == *x => Some(&x), _ => None };
                let keep = keep.cloned();
                if run.wait(|g| (k < g.written + window).then(|| if let Some(p) = &keep { g.ready.insert(k, p.clone()); })).is_none() { return; }
                if keep.is_none() { steps.push((k, at)); }
                k += 1;
            }
            if let (false, Some(b)) = (steps.is_empty(), &b) { let mut p = Some(Pair { a: x.clone(), b: b.clone(), steps }); if run.wait(|g| (g.pairs.len() < 4).then(|| g.pairs.push_back(p.take().unwrap()))).is_none() { return; } }
            n += 1; a = b; ga = gb;
        }
        let mut g = run.state.lock().unwrap();
        g.read_all = true; g.total = Some(k);
        drop(g); run.bell.notify_all();
    })); }
    // One worker per card. Each takes the next pair when it has room, so a faster card does more.
    let made: Arc<Vec<AtomicU64>> = Arc::new(cards.iter().map(|_| AtomicU64::new(0)).collect());
    if draw { for (at, card) in cards.iter().enumerate() {
        let (_, win, wout, werr) = run.start(quiet(tools(app).join("smooth-worker.exe")).args([card.n.to_string(), w.to_string(), h.to_string()]).stdin(Stdio::piped()).stdout(Stdio::piped())).inspect_err(|_| run.end(None))?;
        let (mut win, mut wout) = (win.unwrap(), BufReader::with_capacity(1 << 20, wout.unwrap()));
        let (tx, rx) = channel::<u64>();
        let busy = Arc::new(AtomicU64::new(0));
        let (r1, b1) = (run.clone(), busy.clone());
        threads.push(std::thread::spawn(move || {
            let mut sent: Option<Pic> = None;
            while let Some(Some(p)) = r1.wait(|g| if b1.load(SeqCst) >= 6 { None } else { match g.pairs.pop_front() { Some(p) => Some(Some(p)), None if g.read_all => Some(None), None => None } }) {
                let mut go = || -> std::io::Result<()> {
                    if !sent.as_ref().is_some_and(|s| Arc::ptr_eq(s, &p.a)) { win.write_all(b"F")?; win.write_all(&p.a)?; }
                    win.write_all(b"F")?; win.write_all(&p.b)?;
                    for (k, t) in &p.steps { b1.fetch_add(1, SeqCst); let _ = tx.send(*k); win.write_all(b"T")?; win.write_all(&t.to_le_bytes())?; }
                    win.flush()
                };
                if go().is_err() { break; }
                sent = Some(p.b);
            }
        }));
        let (r2, name, made) = (run.clone(), card.name.clone(), made.clone());
        threads.push(std::thread::spawn(move || for k in rx {
            let mut b = vec![0u8; size];
            if wout.read_exact(&mut b).is_err() { r2.end(Some(format!("{name} stopped while drawing frames. Try one card, a smaller size, or a newer graphics driver."))); return; }
            busy.fetch_sub(1, SeqCst); made[at].fetch_add(1, SeqCst);
            r2.state.lock().unwrap().ready.insert(k, Arc::new(b));
            r2.bell.notify_all();
        }));
        let (r3, name) = (run.clone(), card.name.clone());
        threads.push(std::thread::spawn(move || for l in BufReader::new(werr).lines().map_while(Result::ok) { if l.contains("fail") { r3.end(Some(format!("{name} ran into a problem, often too little graphics memory. Try another card or a smaller size. ({})", l.trim()))); } }));
    } }
    // Saves the frames in order.
    { let (run, mut to) = (run.clone(), ein.unwrap()); threads.push(std::thread::spawn(move || loop {
        match run.wait(|g| { let n = g.written; match g.ready.remove(&n) { Some(p) => Some(Some(p)), None if g.total == Some(n) => Some(None), None => None } }) {
            Some(Some(p)) => { if to.write_all(&p).is_err() { return; } run.state.lock().unwrap().written += 1; run.bell.notify_all(); }
            _ => return,
        }
    })); }

    let guess = (i.secs * t.f()).max(1.0);
    let (mut marks, mut closed) = (VecDeque::from([(Instant::now(), 0u64)]), None);
    while closed.is_none() && !run.is_over() {
        std::thread::sleep(Duration::from_millis(100));
        if let Ok(Some(st)) = enc_kid.lock().unwrap().try_wait() { closed = Some(st.success()); }
        let (n, total) = { let g = run.state.lock().unwrap(); (g.written, g.total.map(|x| x as f64).unwrap_or(guess)) };
        marks.push_back((Instant::now(), n));
        while marks.len() > 100 { marks.pop_front(); }
        let speed = (n - marks[0].1) as f64 / marks[0].0.elapsed().as_secs_f64().max(0.1);
        let left = if speed > 0.1 { crate::ui::clock(((total - n as f64) / speed).max(0.0)) } else { "working it out".into() };
        tell((n as f64 / total).min(0.999) as f32, if n as f64 >= total { "Finishing the file...".into() } else { format!("{speed:.0} frames a second, time left {left}") });
    }
    let whole = { let g = run.state.lock().unwrap(); g.total.is_some_and(|t| t > 0 && g.written == t) };
    let ok = closed == Some(true) && whole && !run.is_over() && exit_ok(&dec);
    if !ok { run.end(None); for k in run.kids.lock().unwrap().iter() { let _ = k.lock().unwrap().wait(); } }
    for t in threads { let _ = t.join(); }
    if !ok {
        let _ = std::fs::remove_file(&part);
        let n = notes.lock().unwrap();
        let note = if !n[1].is_empty() { &n[1] } else { &n[0] };
        return Err(run.why.lock().unwrap().clone().unwrap_or_else(|| if note.contains("No space") { "The drive for finished videos is full.".into() } else if note.is_empty() { "This video could not be finished.".into() } else { format!("This video could not be finished: {note}") }));
    }
    std::fs::rename(&part, &done).map_err(|e| format!("The finished video could not be named: {e}"))?;
    let each = if cards.len() > 1 && draw { let all: u64 = made.iter().map(|x| x.load(SeqCst)).sum(); format!(" {}.", cards.iter().zip(made.iter()).map(|(c, m)| format!("{} drew {}%", c.name.replace("NVIDIA GeForce ", ""), (m.load(SeqCst) * 200 + all) / (all * 2).max(1))).collect::<Vec<_>>().join(", ")) } else { String::new() };
    Ok((done, format!("{ow} x {oh} at {} fps, done in {}.{each}", (t.f() * 100.0).round() / 100.0, crate::ui::clock(began.elapsed().as_secs_f64()))))
}

/// `--smooth FILE FOLDER HEIGHT CARDS OUT.txt [stop after seconds]` for tests. CARDS: 0 or 0,1
pub fn command(app: &Path, a: &[String]) {
    let all = Smooth::default().find_cards(app);
    let want: Vec<usize> = a[3].split(',').filter_map(|x| x.parse().ok()).collect();
    let cards: Vec<Card> = all.iter().filter(|c| want.contains(&c.n)).cloned().collect();
    let run = Arc::new(Run::default());
    if let Some(s) = a.get(5).and_then(|x| x.parse::<f32>().ok()) { let r = run.clone(); std::thread::spawn(move || { std::thread::sleep(Duration::from_secs_f32(s)); r.end(Some("stopped".into())); }); }
    let t = Instant::now();
    let r = convert(app, Path::new(&a[0]), Path::new(&a[1]), a[2].parse().unwrap_or(0), &cards, &run, |_, _| {});
    let _ = std::fs::write(&a[4], format!("cards {:?}\n{:.1} s\n{r:?}\n", all.iter().map(|c| format!("{} {}", c.n, c.name)).collect::<Vec<_>>(), t.elapsed().as_secs_f32()));
}
