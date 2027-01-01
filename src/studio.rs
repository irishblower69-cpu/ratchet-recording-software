//! Everything the app does, without the window: settings, scenes, recording, streaming, replay, speed test.
use crate::engine::*;
use crate::win;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize, Debug)]
pub enum Kind { Screen, Area, Window, App, Game, Camera, Image, Text }
impl Kind {
    pub const ALL: [Kind; 8] = [Kind::Screen, Kind::Area, Kind::Window, Kind::App, Kind::Game, Kind::Camera, Kind::Image, Kind::Text];
    pub fn info(self) -> (&'static str, &'static str) {
        match self {
            Kind::Screen => ("Whole screen", "Everything on one monitor."),
            Kind::Area => ("Part of the screen", "Drag a frame around what you want. You can move it while recording."),
            Kind::Window => ("One window", "Just that one window, even if others cover it. Keep it open, not minimized."),
            Kind::App => ("App", "A whole program: follows whichever of its windows you use, and comes back when you reopen it."),
            Kind::Game => ("Game", "Hooks straight into a game for the smoothest picture at high frame rates."),
            Kind::Camera => ("Camera", "A webcam or capture card."),
            Kind::Image => ("Picture", "A logo, frame or overlay from a file."),
            Kind::Text => ("Text", "A title or label on top of the video."),
        }
    }
    /// Engine source type, and the setting that lists its choices.
    fn engine(self) -> (&'static str, &'static str) {
        match self {
            Kind::Screen | Kind::Area => ("monitor_capture", "monitor_id"),
            Kind::Window | Kind::App => ("window_capture", "window"),
            Kind::Game => ("game_capture", "window"),
            Kind::Camera => ("dshow_input", "video_device_id"),
            Kind::Image => ("image_source", ""),
            Kind::Text => ("text_gdiplus", ""),
        }
    }
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
#[serde(default)]
pub struct Src { pub id: u64, pub name: String, pub kind: Kind, pub target: String, pub visible: bool, pub cursor: bool, pub own_sound: bool, pub area: win::Area, pub place: [f32; 4] }
impl Default for Src {
    fn default() -> Self { Src { id: 0, name: String::new(), kind: Kind::Screen, target: String::new(), visible: true, cursor: true, own_sound: false, area: [100, 100, 1280, 720], place: [0.0, 0.0, 1.0, 1.0] } }
}
#[derive(Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SceneCfg { pub name: String, pub sources: Vec<Src> }

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Sound { pub device: String, pub volume: f32, pub muted: bool, pub on: bool, pub clean: bool }
impl Default for Sound { fn default() -> Self { Sound { device: "default".into(), volume: 1.0, muted: false, on: true, clean: false } } }

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub scenes: Vec<SceneCfg>, pub scene: usize, pub next_id: u64,
    pub match_source: bool, pub width: u32, pub height: u32, pub fps: u32,
    pub encoder: String, pub rate: usize, pub quality: i64, pub mbps: i64, pub effort: usize,
    pub folder: String, pub format: String, pub split_min: i64, pub audio_kbps: i64, pub separate_tracks: bool,
    pub service: usize, pub server: String, pub key: String, pub stream_encoder: String, pub stream_kbps: i64, pub stream_height: u32,
    pub desktop: Sound, pub mic: Sound,
    pub replay_secs: i64,
    pub keys: [(usize, u32); 4],
    pub smooth: crate::smooth::Choice, pub preview: Option<win::Area>,
}
impl Default for Config {
    fn default() -> Self {
        Config { scenes: vec![], scene: 0, next_id: 1, match_source: false, width: 1920, height: 1080, fps: 60, encoder: "auto".into(), rate: 0, quality: 20, mbps: 60, effort: 1,
            folder: String::new(), format: "mp4".into(), split_min: 0, audio_kbps: 192, separate_tracks: false,
            service: 0, server: String::new(), key: String::new(), stream_encoder: "auto".into(), stream_kbps: 6000, stream_height: 1080,
            desktop: Sound::default(), mic: Sound::default(), replay_secs: 30, keys: [(4, 0x78), (4, 0x79), (4, 0x7A), (0, 0)], smooth: Default::default(), preview: None }
    }
}
/// name, server, note
pub const SERVICES: [(&str, &str, &str); 4] = [
    ("Twitch", "rtmp://live.twitch.tv/app", "Key: Twitch Creator Dashboard > Settings > Stream. Twitch allows up to 6000 kbps for most channels."),
    ("YouTube", "rtmps://a.rtmps.youtube.com:443/live2", "Key: YouTube Studio > Create > Go live. For 1440p use 15000 to 24000 kbps."),
    ("Kick", "", "Copy both the stream address and the key from Kick's Creator Dashboard > Settings > Stream key."),
    ("Other server", "", "Any rtmp:// or rtmps:// address, such as Facebook or your own server."),
];
pub const ACTIONS: [&str; 4] = ["Start or stop recording", "Pause or resume", "Save replay", "Go live or end stream"];

#[derive(Clone)]
pub struct Monitor { pub name: String, pub id: String, pub rect: win::Area }

struct Rec { out: Output, _enc: Arc<VideoEnc>, _audio: Vec<Arc<AudioEnc>> }
struct Shared { enc: Arc<VideoEnc>, audio: Vec<Arc<AudioEnc>> }

#[derive(Clone, Default)]
pub struct Status {
    pub recording: bool, pub paused: bool, pub live: bool, pub reconnecting: bool, pub replay: bool, pub stopping: bool,
    pub rec_secs: f64, pub rec_bytes: u64, pub live_secs: f64, pub live_kbps: f64, pub live_dropped: i32,
    pub late: u32, pub skipped: u32, pub frames: u32, pub desktop_db: f32, pub mic_db: f32, pub canvas: (u32, u32), pub free: u64,
}

pub struct Studio {
    pub e: Engine, pub cfg: Config, pub dir: PathBuf, pub monitors: Vec<Monitor>,
    pub note: Option<(String, bool)>, pub last_file: Option<PathBuf>,
    sources: HashMap<u64, (Src, Source)>, follow: HashMap<u64, (isize, String)>, looked: Instant, items: Vec<(u64, Item)>, scene: Option<Scene>,
    desktop: Option<Audio>, mic: Option<Audio>, sound: Option<(Sound, Sound)>,
    shared: Option<Shared>, rec: Option<Rec>, replay: Option<Rec>, live: Option<Rec>, paused: bool,
    canvas: (u32, u32), video: (u32, u32, u32), base: (u32, u32, u32), live_at: Instant, live_rate: (Instant, u64, f64), stopping: bool, live_stopping: bool, replay_stopping: bool, saved: Option<Instant>, went_live: bool,
}

pub static TESTING: AtomicBool = AtomicBool::new(false);
pub static TEST_LINES: Mutex<Vec<(String, u8)>> = Mutex::new(vec![]);

pub fn free_name(p: PathBuf) -> PathBuf {
    let (stem, ext) = (p.file_stem().unwrap().to_string_lossy().into_owned(), p.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default());
    let mut n = 2;
    let mut q = p.clone();
    while q.exists() { q = p.with_file_name(format!("{stem} ({n}).{ext}")); n += 1; }
    q
}

impl Studio {
    pub fn new(app: &Path) -> Result<Studio, String> {
        let dir = app.to_path_buf();
        let mut e = Engine::start(app, &app.join("logs/engine.log"))?;
        e.load_modules(app);
        let path = dir.join("settings.json");
        let text = std::fs::read_to_string(&path).ok();
        let read = text.as_ref().and_then(|t| serde_json::from_str::<Config>(t.trim_start_matches('\u{feff}')).ok());
        let mut note = None;
        if text.is_some() && read.is_none() {
            let _ = std::fs::copy(&path, dir.join("settings-unreadable.json"));
            note = Some(("Your settings file could not be read, so the defaults are used. The old one is kept as settings-unreadable.json.".to_string(), true));
        }
        let mut cfg = read.unwrap_or_default();
        // A folder next to the app is stored without its drive, so the app can be moved or copied to another PC.
        let home = app.parent().unwrap_or(app);
        let full = home.join(if cfg.folder.is_empty() { "Recordings" } else { &cfg.folder });
        let known = Path::new(&cfg.folder).is_relative() || full.is_dir();
        cfg.folder = if known { full } else { home.join("Recordings") }.to_string_lossy().into_owned();
        let mut s = Studio { e, cfg, dir, monitors: vec![], note, last_file: None, sources: HashMap::new(), follow: HashMap::new(), looked: Instant::now(), items: vec![], scene: None, desktop: None, mic: None, sound: None,
            shared: None, rec: None, replay: None, live: None, paused: false, canvas: (0, 0), video: (0, 0, 0), base: (0, 0, 0), live_at: Instant::now(), live_rate: (Instant::now(), 0, 0.0),
            stopping: false, live_stopping: false, replay_stopping: false, saved: None, went_live: false };
        let _ = std::fs::remove_file(Path::new(&s.cfg.folder).join("speed-test-temporary.mp4")); // left behind if the app was closed during a speed test
        s.find_monitors();
        if s.cfg.scenes.is_empty() {
            s.cfg.scenes.push(SceneCfg { name: "Main".into(), sources: vec![] });
            let id = s.monitors.first().map(|m| m.id.clone()).unwrap_or_default();
            s.add(Kind::Screen, "Screen", &id, [0; 4]);
        }
        s.cfg.scene = s.cfg.scene.min(s.cfg.scenes.len() - 1);
        s.apply();
        if s.e.encoders.is_empty() { s.note = Some(("No video encoder works on this PC. Update the graphics driver, then open this app again.".into(), true)); }
        Ok(s)
    }

    pub fn save(&self) {
        let p = self.dir.join("settings.json");
        let t = p.with_extension("tmp");
        let mut c = self.cfg.clone();
        if let Ok(near) = Path::new(&c.folder).strip_prefix(self.dir.parent().unwrap_or(&self.dir)) { c.folder = near.to_string_lossy().into_owned(); }
        if let Ok(j) = serde_json::to_string_pretty(&c) { if std::fs::write(&t, j).is_ok() { let _ = std::fs::rename(&t, &p); } }
    }
    pub fn say(&mut self, s: impl Into<String>, bad: bool) { self.note = Some((s.into(), bad)); }

    pub fn find_monitors(&mut self) {
        self.monitors = self.e.choices("monitor_capture", "monitor_id").into_iter().filter(|c| c.1 != "DUMMY").map(|(name, id)| {
            // "Name: 1920x1080 @ 0,0 (Primary Monitor)"
            let nums: Vec<i32> = name.rsplit_once(": ").map(|x| x.1).unwrap_or("").split(|c: char| !(c.is_ascii_digit() || c == '-')).filter_map(|x| x.parse().ok()).collect();
            let rect = if nums.len() >= 4 { [nums[2], nums[3], nums[0], nums[1]] } else { [0, 0, 1920, 1080] };
            Monitor { name, id, rect }
        }).collect();
    }
    /// Things a source type can point at: (label, value).
    pub fn targets(&self, k: Kind) -> Vec<(String, String)> {
        let (id, key) = k.engine();
        match k {
            Kind::Screen => self.monitors.iter().map(|m| (m.name.clone(), m.id.clone())).collect(),
            Kind::Area | Kind::Image | Kind::Text => vec![],
            Kind::Game => [("Any full screen game (automatic)".to_string(), "any".to_string())].into_iter().chain(self.e.choices(id, key)).collect(),
            Kind::App => {
                let mut v: Vec<(String, String)> = vec![];
                for (_, w) in self.e.choices(id, key) {
                    let (title, exe) = win::parts(&w);
                    if exe.is_empty() || v.iter().any(|x| win::parts(&x.1).1 == exe) { continue; }
                    v.push((format!("{}  ({title})", exe.trim_end_matches(".exe")), w));
                }
                v.sort_by_key(|x| x.0.to_lowercase());
                v
            }
            _ => self.e.choices(id, key),
        }
    }
    fn monitor_of(&self, a: win::Area) -> Option<&Monitor> {
        let (x, y) = (a[0] + a[2] / 2, a[1] + a[3] / 2);
        self.monitors.iter().find(|m| x >= m.rect[0] && y >= m.rect[1] && x < m.rect[0] + m.rect[2] && y < m.rect[1] + m.rect[3]).or(self.monitors.first())
    }
    fn data(&self, s: &Src) -> Data {
        let d = Data::new();
        match s.kind {
            Kind::Screen => {
                let id = if self.monitors.iter().any(|m| m.id == s.target) { s.target.clone() } else { self.monitors.first().map(|m| m.id.clone()).unwrap_or_default() };
                d.s("monitor_id", &id).b("capture_cursor", s.cursor)
            }
            Kind::Area => d.s("monitor_id", self.monitor_of(s.area).map(|m| m.id.as_str()).unwrap_or("")).b("capture_cursor", s.cursor),
            // Method 2 is Windows' own window capture. The older one freezes when a window hangs off the screen edge.
            Kind::Window => d.i("method", 2).s("window", &s.target).b("cursor", s.cursor).b("capture_audio", s.own_sound),
            Kind::App => d.i("method", 2).s("window", self.follow.get(&s.id).map(|f| f.1.as_str()).unwrap_or(&s.target)).i("priority", 2).b("cursor", s.cursor).b("capture_audio", s.own_sound),
            Kind::Game if s.target == "any" => d.s("capture_mode", "any_fullscreen").b("capture_cursor", s.cursor),
            Kind::Game => d.s("capture_mode", "window").s("window", &s.target).b("capture_cursor", s.cursor).b("capture_audio", s.own_sound),
            Kind::Camera => d.s("video_device_id", &s.target),
            Kind::Image => d.s("file", &s.target),
            Kind::Text => d.s("text", &s.target),
        }
    }
    pub fn add(&mut self, kind: Kind, name: &str, target: &str, area: win::Area) {
        let id = self.cfg.next_id;
        self.cfg.next_id += 1;
        let place = match kind { Kind::Camera => [0.72, 0.70, 0.26, 0.28], Kind::Image => [0.02, 0.03, 0.2, 0.2], Kind::Text => [0.05, 0.85, 0.5, 0.1], _ => [0.0, 0.0, 1.0, 1.0] };
        let mut s = Src { id, name: name.into(), kind, target: target.into(), place, ..Default::default() };
        if kind == Kind::Area { s.area = area; }
        self.cfg.scenes[self.cfg.scene].sources.insert(0, s);
    }
    pub fn sources(&mut self) -> &mut Vec<Src> { let i = self.cfg.scene; &mut self.cfg.scenes[i].sources }
    /// The app whose sound replaces the desktop sound in this scene.
    pub fn own_sound(&self) -> Option<&str> { self.cfg.scenes[self.cfg.scene].sources.iter().find(|s| s.visible && s.own_sound).map(|s| s.name.as_str()) }
    pub fn app(&self) -> std::path::PathBuf { self.dir.clone() }
    pub fn busy(&self) -> bool { self.rec.is_some() || self.live.is_some() || self.replay.is_some() || TESTING.load(Relaxed) }

    fn wanted_canvas(&self) -> (u32, u32) {
        let mut c = (self.cfg.width, self.cfg.height);
        if self.cfg.match_source {
            if let Some(s) = self.cfg.scenes[self.cfg.scene].sources.iter().rev().find(|s| s.visible) {
                c = match s.kind {
                    Kind::Area => (s.area[2] as u32, s.area[3] as u32),
                    Kind::Screen => self.monitors.iter().find(|m| m.id == s.target).or(self.monitors.first()).map(|m| (m.rect[2] as u32, m.rect[3] as u32)).unwrap_or(c),
                    _ => match self.sources.get(&s.id).map(|x| x.1.size()) { Some((w, h)) if w > 63 && h > 63 => (w, h), _ => c },
                };
            }
        }
        (c.0.clamp(128, 7680) & !3, c.1.clamp(128, 4320) & !1)
    }

    /// Makes the engine match the settings. Cheap to call after any change.
    pub fn apply(&mut self) {
        if TESTING.load(Relaxed) { return; }
        let want = self.wanted_canvas();
        let v = (want.0, want.1, self.cfg.fps.clamp(1, 480));
        if !self.busy() && v != self.video {
            match self.e.video(v.0, v.1, v.2) {
                Ok(()) => { self.video = v; self.canvas = want; CANVAS[0].store(v.0, Relaxed); CANVAS[1].store(v.1, Relaxed); }
                Err(m) => { self.say(m, true); self.cfg.width = self.canvas.0.max(1280); self.cfg.height = self.canvas.1.max(720); self.cfg.fps = self.video.2.max(30); let _ = self.e.video(self.cfg.width, self.cfg.height, self.cfg.fps); self.video = (0, 0, 0); }
            }
        }
        // Sources used by any scene stay loaded, so switching scenes is instant.
        let list = self.cfg.scenes[self.cfg.scene].sources.clone();
        let ids: Vec<u64> = self.cfg.scenes.iter().flat_map(|s| s.sources.iter().map(|x| x.id)).collect();
        self.sources.retain(|k, _| ids.contains(k));
        for s in &list {
            let same = self.sources.get(&s.id).map(|(o, _)| o.target == s.target && o.cursor == s.cursor && o.own_sound == s.own_sound && (s.kind != Kind::Area || self.monitor_of(o.area).map(|m| &m.id) == self.monitor_of(s.area).map(|m| &m.id)));
            match same {
                None => match Source::new(s.kind.engine().0, &format!("{}-{}", s.name, s.id), self.data(s)) {
                    Some(x) => { self.sources.insert(s.id, (s.clone(), x)); }
                    None => self.say(format!("\"{}\" could not be opened.", s.name), true),
                },
                Some(false) => { if self.sources.get(&s.id).is_some_and(|x| x.0.target != s.target) { self.follow.remove(&s.id); } let d = self.data(s); if let Some(x) = self.sources.get_mut(&s.id) { x.1.update(d); x.0 = s.clone(); } }
                Some(true) => { if let Some(x) = self.sources.get_mut(&s.id) { x.0 = s.clone(); } }
            }
        }
        let shown: Vec<u64> = list.iter().rev().filter(|s| s.visible && self.sources.contains_key(&s.id)).map(|s| s.id).collect();
        if self.scene.is_none() || shown != self.items.iter().map(|x| x.0).collect::<Vec<_>>() {
            let scene = Scene::new();
            self.items = shown.iter().map(|id| (*id, scene.add(&self.sources[id].1))).collect();
            self.place();
            scene.show();
            self.scene = Some(scene);
        } else { self.place(); }
        let mut now = (self.cfg.desktop.clone(), self.cfg.mic.clone());
        // With an app's own sound, the rest of the desktop stays out of the recording.
        for s in list.iter().filter(|s| s.own_sound) { if let Some(x) = self.sources.get(&s.id) { x.1.sound(now.0.volume, now.0.muted || !now.0.on, 3); } }
        if self.own_sound().is_some() { now.0.muted = true; }
        if self.sound.as_ref() != Some(&now) {
            let old = self.sound.clone();
            for (i, (s, slot, id)) in [(&now.0, &mut self.desktop, "wasapi_output_capture"), (&now.1, &mut self.mic, "wasapi_input_capture")].into_iter().enumerate() {
                let was = old.as_ref().map(|o| if i == 0 { &o.0 } else { &o.1 });
                if slot.is_none() == s.on || was.map(|w| w.device != s.device).unwrap_or(true) {
                    *slot = None;
                    if s.on { *slot = Audio::new(id, if i == 0 { "Desktop" } else { "Mic" }, &s.device, i as u32 + 1, 1 | 2 << i); }
                }
                if let Some(a) = slot { a.set(s.volume, s.muted); a.clean(s.clean); }
            }
            self.sound = Some(now);
        }
    }

    /// Moves and crops the pictures on the canvas.
    pub fn place(&mut self) {
        let (cw, ch) = (self.canvas.0 as f32, self.canvas.1 as f32);
        for (id, item) in &self.items {
            let Some(s) = self.cfg.scenes[self.cfg.scene].sources.iter().find(|s| s.id == *id) else { continue };
            item.place(s.place[0] * cw, s.place[1] * ch, (s.place[2] * cw).max(8.0), (s.place[3] * ch).max(8.0), 2);
            if s.kind == Kind::Area {
                if let Some(m) = self.monitor_of(s.area) {
                    let (l, t) = ((s.area[0] - m.rect[0]).max(0), (s.area[1] - m.rect[1]).max(0));
                    let (r, b) = ((m.rect[2] - (s.area[0] - m.rect[0] + s.area[2])).max(0), (m.rect[3] - (s.area[1] - m.rect[1] + s.area[3])).max(0));
                    item.crop(l.min(m.rect[2] - 16), t.min(m.rect[3] - 16), r, b);
                }
            }
        }
    }

    pub fn encoder(&self, id: &str, stream: bool) -> Option<Encoder> {
        let ok = |x: &&Encoder| !stream || x.codec == "h264";
        self.e.encoders.iter().filter(ok).find(|x| x.id == id).or(self.e.encoders.iter().find(ok)).cloned()
    }
    fn rate(&self) -> Rate { match self.cfg.rate { 0 => Rate::Quality(self.cfg.quality), 1 => Rate::Cbr(self.cfg.mbps * 1000), _ => Rate::Vbr(self.cfg.mbps * 1000) } }
    /// Video and sound encoders used by both the recording and the replay buffer.
    fn shared(&mut self) -> Result<(), String> {
        if self.shared.is_some() { return Ok(()); }
        let e = self.encoder(&self.cfg.encoder, false).ok_or("No video encoder works on this PC.")?;
        let enc = VideoEnc::new(&e, encoder_settings(&e, &self.rate(), self.cfg.effort.min(2), 2), None, 1)?;
        let audio = (0..if self.cfg.separate_tracks { 3 } else { 1 }).map(|t| Arc::new(AudioEnc::new(t, self.cfg.audio_kbps))).collect();
        self.shared = Some(Shared { enc: Arc::new(enc), audio });
        Ok(())
    }
    fn start_shared(&mut self, id: &str, d: Data) -> Result<Rec, String> {
        std::fs::create_dir_all(&self.cfg.folder).map_err(|e| format!("The recordings folder can't be used: {e}"))?;
        if !self.busy() { self.apply(); let f = frame_stats(); self.base = f; }
        self.shared()?;
        let s = self.shared.as_ref().unwrap();
        let a: Vec<&AudioEnc> = s.audio.iter().map(|x| &**x).collect();
        let out = Output::new(id, d, &s.enc, &a)?;
        let r = Rec { out, _enc: s.enc.clone(), _audio: s.audio.clone() };
        r.out.start().map_err(|m| { format!("{m} (Try a lower size or frame rate, or another encoder.)") })?;
        Ok(r)
    }

    pub fn toggle_record(&mut self) {
        if TESTING.load(Relaxed) { return; }
        if let Some(r) = &self.rec {
            if !self.stopping { if self.paused { r.out.pause(false); self.paused = false; } r.out.stop(); self.stopping = true; }
            return;
        }
        let ext = self.cfg.format.clone();
        let file = free_name(Path::new(&self.cfg.folder).join(format!("{}.{ext}", win::stamp())));
        let id = match ext.as_str() { "mkv" => "ffmpeg_muxer", "mov" => "mov_output", _ => "mp4_output" };
        let mut d = Data::new().s("path", &file.to_string_lossy());
        if self.cfg.split_min > 0 {
            d = d.b("split_file", true).i("max_time_sec", self.cfg.split_min * 60).i("max_size_mb", 0).s("directory", &self.cfg.folder.replace('\\', "/")).s("format", "%CCYY-%MM-%DD %hh-%mm-%ss").s("extension", &ext).b("allow_spaces", true);
        }
        match self.start_shared(id, d) {
            Ok(r) => { self.rec = Some(r); self.paused = false; self.stopping = false; self.last_file = Some(file); self.note = None; }
            Err(m) => { self.tidy(); self.say(m, true) }
        }
    }
    pub fn toggle_pause(&mut self) {
        if let Some(r) = &self.rec {
            if !self.stopping { if r.out.pause(!self.paused) { self.paused = !self.paused; } else { self.say("This recording can't be paused right now.", true); } }
        }
    }
    pub fn toggle_replay(&mut self) {
        if TESTING.load(Relaxed) { return; }
        if let Some(r) = &self.replay { r.out.stop(); self.replay_stopping = true; return; }
        let d = Data::new().i("max_time_sec", self.cfg.replay_secs).i("max_size_mb", 4096).s("directory", &self.cfg.folder.replace('\\', "/")).s("format", "Replay %CCYY-%MM-%DD %hh-%mm-%ss")
            .s("extension", if self.cfg.format == "mkv" { "mkv" } else { "mp4" }).b("allow_spaces", true);
        match self.start_shared("replay_buffer", d) { Ok(r) => { self.replay = Some(r); self.replay_stopping = false; self.say(format!("Replay is on. Save the last {} seconds whenever something good happens.", self.cfg.replay_secs), false) } Err(m) => { self.tidy(); self.say(m, true) } }
    }
    pub fn save_replay(&mut self) {
        match &self.replay { Some(r) => { r.out.call("save"); self.saved = Some(Instant::now()); } None => self.say("Turn the replay buffer on first.", true) }
    }
    pub fn server(&self) -> String { let s = SERVICES[self.cfg.service.min(3)].1; if s.is_empty() { self.cfg.server.trim().into() } else { s.into() } }
    /// Size and frame rate viewers get. Streams are kept at 60 fps or less, as the services require.
    pub fn stream_shape(&self) -> (u32, u32, u32) {
        let (w, h) = self.wanted_canvas();
        let sh = if self.cfg.stream_height == 0 { h } else { self.cfg.stream_height.min(h) };
        ((w as u64 * sh as u64 / h as u64) as u32 & !3, sh & !1, self.cfg.fps.div_ceil(60).max(1))
    }
    pub fn toggle_live(&mut self) {
        if TESTING.load(Relaxed) { return; }
        if let Some(r) = &self.live { r.out.stop(); self.live_stopping = true; return; }
        let (server, key) = (self.server(), win::unprotect(&self.cfg.key));
        if !server.starts_with("rtmp://") && !server.starts_with("rtmps://") { return self.say("Enter the stream address on the Stream tab. It starts with rtmp:// or rtmps://.", true); }
        if key.is_empty() && self.cfg.service != 3 { return self.say("Paste your stream key on the Stream tab first.", true); }
        let r = (|| -> Result<Rec, String> {
            if !self.busy() { self.apply(); self.base = frame_stats(); }
            let e = self.encoder(&self.cfg.stream_encoder, true).ok_or("No H.264 encoder works on this PC, and streaming needs one.")?;
            let (w, h, div) = self.stream_shape();
            let enc = VideoEnc::new(&e, encoder_settings(&e, &Rate::Cbr(self.cfg.stream_kbps), self.cfg.effort.min(1), 2), ((w, h) != self.canvas).then_some((w, h)), div)?;
            let a = AudioEnc::new(0, 160);
            let mut out = Output::new("rtmp_output", Data::new(), &enc, &[&a])?;
            out.live_to(&server, &key);
            out.start()?;
            Ok(Rec { out, _enc: Arc::new(enc), _audio: vec![Arc::new(a)] })
        })();
        match r {
            Ok(r) => { self.live = Some(r); self.live_stopping = false; self.went_live = false; self.live_at = Instant::now(); self.live_rate = (Instant::now(), 0, 0.0); self.say("Connecting to the stream...", false) }
            Err(m) => self.say(m, true),
        }
    }
    fn tidy(&mut self) { if self.rec.is_none() && self.replay.is_none() { self.shared = None; } }
    pub fn action(&mut self, i: usize) { match i { 0 => self.toggle_record(), 1 => self.toggle_pause(), 2 => self.save_replay(), _ => self.toggle_live() } }

    /// Called several times a second, also while a game covers the app.
    pub fn tick(&mut self) {
        if let Some(a) = win::frame_moved() {
            let locked = self.busy();
            let i = self.cfg.scene;
            if let Some(s) = self.cfg.scenes[i].sources.iter_mut().find(|s| s.kind == Kind::Area) { if locked { s.area[0] = a[0]; s.area[1] = a[1]; } else { s.area = a; } }
            self.apply();
        }
        win::frame_lock(self.busy());
        if self.looked.elapsed() > Duration::from_millis(400) && !TESTING.load(Relaxed) {
            self.looked = Instant::now();
            let apps: Vec<Src> = self.cfg.scenes[self.cfg.scene].sources.iter().filter(|s| s.kind == Kind::App && s.visible).cloned().collect();
            if let (false, Some((h, w))) = (apps.is_empty(), win::front_window()) {
                for s in apps.iter().filter(|s| win::parts(&s.target).1.eq_ignore_ascii_case(&win::parts(&w).1)) {
                    if self.follow.get(&s.id).map(|f| f.0) == Some(h) { continue; }
                    self.follow.insert(s.id, (h, w.clone()));
                    let d = self.data(s);
                    if let Some(x) = self.sources.get(&s.id) { x.1.update(d); }
                }
            }
        }
        if self.rec.as_ref().is_some_and(|r| !r.out.active()) {
            let r = self.rec.take().unwrap();
            let e = r.out.error();
            let name = self.last_file.as_ref().and_then(|f| f.file_name()).map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
            if self.stopping && e.is_none() { self.say(format!("Saved {name}"), false) } else { self.say(format!("Recording stopped by itself. {} What was recorded so far is in {name}.", e.unwrap_or("The disk may be full, or the encoder failed.".into())), true) }
            self.stopping = false; self.paused = false;
            drop(r);
            self.tidy();
        }
        if self.replay.as_ref().is_some_and(|r| !r.out.active()) {
            let e = self.replay.take().and_then(|r| r.out.error());
            if !self.replay_stopping { self.say(format!("Replay turned off by itself. {}", e.unwrap_or_default()), true); }
            self.replay_stopping = false;
            self.tidy();
        }
        if let (Some(t), Some(r)) = (self.saved, &self.replay) {
            if t.elapsed() > Duration::from_millis(400) {
                let f = r.out.last_replay().filter(|f| f.metadata().is_ok_and(|m| m.modified().is_ok_and(|x| x.elapsed().is_ok_and(|e| e < t.elapsed() + Duration::from_secs(1)))));
                if let Some(f) = f { self.say(format!("Saved {}", f.file_name().unwrap().to_string_lossy()), false); self.last_file = Some(f); self.saved = None; }
                else if t.elapsed() > Duration::from_secs(8) { self.saved = None; self.say("The replay could not be saved. Check free space in the recordings folder.", true); }
            }
        }
        if let Some(r) = &self.live {
            if r.out.active() || r.out.reconnecting() {
                let b = r.out.bytes();
                if b > 0 && !self.went_live { self.went_live = true; self.live_at = Instant::now(); self.note = Some(("You are live.".into(), false)); }
                let dt = self.live_rate.0.elapsed().as_secs_f64();
                if dt >= 1.0 { self.live_rate = (Instant::now(), b, b.saturating_sub(self.live_rate.1) as f64 * 8.0 / 1000.0 / dt); }
            } else if self.live_stopping || self.went_live || self.live_at.elapsed() > Duration::from_secs(12) || r.out.error().is_some() {
                let e = r.out.error();
                self.live = None;
                if self.live_stopping { self.say("Stream ended.", false) } else { self.say(format!("The stream stopped. {}", e.unwrap_or("The server did not accept it. Check the stream key and address.".into())), true) }
                self.live_stopping = false;
            }
        }
    }
    pub fn status(&self) -> Status {
        // The speed test keeps rebuilding the engine's video, so its counters must not be read meanwhile.
        let b = self.busy() && !TESTING.load(Relaxed);
        let f = if b { frame_stats() } else { (0, 0, 0) };
        let mut s = Status { recording: self.rec.is_some(), paused: self.paused, live: self.live.is_some(), replay: self.replay.is_some(), stopping: self.stopping, canvas: self.canvas,
            late: if b { f.0.saturating_sub(self.base.0) } else { 0 }, skipped: if b { f.1.saturating_sub(self.base.1) } else { 0 }, frames: if b { f.2.saturating_sub(self.base.2) } else { 0 },
            desktop_db: self.desktop.as_ref().map(|a| a.db()).unwrap_or(-100.0), mic_db: self.mic.as_ref().map(|a| a.db()).unwrap_or(-100.0), ..Default::default() };
        if let Some(r) = &self.rec { s.rec_secs = r.out.frames().0 as f64 / self.video.2.max(1) as f64; s.rec_bytes = r.out.bytes(); }
        if let Some(r) = &self.live { s.reconnecting = r.out.reconnecting(); s.live_secs = if self.went_live { self.live_at.elapsed().as_secs_f64() } else { 0.0 }; s.live_kbps = self.live_rate.2; s.live_dropped = r.out.frames().1; }
        s.free = win::free_space(&self.cfg.folder).or_else(|| Path::new(&self.cfg.folder).parent().and_then(|p| win::free_space(&p.to_string_lossy()))).unwrap_or(0);
        s
    }
    /// Finishes every file before the app closes.
    pub fn close(&mut self) {
        if self.paused { self.toggle_pause(); }
        for r in [self.live.take(), self.replay.take(), self.rec.take()].into_iter().flatten() { r.out.finish(15); }
        self.save();
    }

    /// Records short moving clips at each speed and reports what this PC keeps up with.
    pub fn speed_test(me: &Arc<Mutex<Studio>>, modes: Vec<(u32, u32, u32)>, secs: u64) {
        let (e, enc, effort, folder, screen);
        {
            let mut s = me.lock().unwrap();
            if s.busy() { return s.say("Stop recording and streaming before the speed test.", true); }
            TESTING.store(true, Relaxed);
            TEST_LINES.lock().unwrap().clear();
            e = s.e.clone(); enc = s.encoder(&s.cfg.encoder, false); effort = s.cfg.effort.min(2);
            folder = PathBuf::from(&s.cfg.folder); screen = s.monitors.first().map(|m| m.id.clone()).unwrap_or_default();
        }
        let me = me.clone();
        std::thread::spawn(move || {
            let _ = std::fs::create_dir_all(&folder);
            let file = folder.join("speed-test-temporary.mp4");
            for (w, h, fps) in modes {
                let label = format!("{w} x {h} at {fps} fps");
                let r = enc.as_ref().ok_or("No encoder works on this PC.".to_string()).and_then(|enc| test_one(&e, enc, effort, &screen, &file, (w, h, fps), secs));
                let _ = std::fs::remove_file(&file);
                TEST_LINES.lock().unwrap().push(match r {
                    Ok((0..=2, _)) => (format!("{label}: smooth"), 0),
                    Ok((bad, all)) if bad * 100 <= all => (format!("{label}: almost smooth, {bad} of {all} frames missed"), 1),
                    Ok((bad, all)) => (format!("{label}: too heavy, {bad} of {all} frames missed"), 2),
                    Err(m) => (format!("{label}: does not work. {m}"), 2),
                });
            }
            let mut s = me.lock().unwrap();
            TESTING.store(false, Relaxed);
            s.video = (0, 0, 0);
            s.scene = None;
            s.apply();
        });
    }
}

fn test_one(e: &Engine, enc: &Encoder, effort: usize, screen: &str, file: &Path, (w, h, fps): (u32, u32, u32), secs: u64) -> Result<(u32, u32), String> {
    e.video(w, h, fps)?;
    CANVAS[0].store(w, Relaxed); CANVAS[1].store(h, Relaxed);
    let scene = Scene::new();
    let src = Source::new("monitor_capture", "speed test", Data::new().s("monitor_id", screen)).ok_or("The screen could not be captured.")?;
    let (wf, hf) = (w as f32, h as f32);
    scene.add(&src).place(0.0, 0.0, wf, hf, 2);
    let boxes: Vec<Item> = (0..12).map(|_| { let i = scene.add(&src); i.place(0.0, 0.0, wf / 5.0, hf / 5.0, 2); i }).collect();
    scene.show();
    let t = Instant::now();
    let run = |until: Duration| while t.elapsed() < until {
        let s = t.elapsed().as_secs_f32();
        for (i, b) in boxes.iter().enumerate() { let k = i as f32; b.pos((s * (300.0 + 90.0 * k)) % wf, hf * (0.4 + 0.4 * (s * (1.0 + k / 6.0)).sin())); }
        std::thread::sleep(Duration::from_millis(2));
    };
    run(Duration::from_millis(900));
    let v = VideoEnc::new(enc, encoder_settings(enc, &Rate::Quality(20), effort, 2), None, 1)?;
    let a = AudioEnc::new(0, 192);
    let o = Output::new("mp4_output", Data::new().s("path", &file.to_string_lossy()).b("allow_overwrite", true), &v, &[&a])?;
    o.start()?;
    run(t.elapsed() + Duration::from_millis(600)); // let the encoder settle
    let b = frame_stats();
    run(t.elapsed() + Duration::from_secs(secs));
    let f = frame_stats();
    let ok = o.active();
    o.finish(10);
    if !ok { return Err(o.error().unwrap_or("The encoder stopped.".into())); }
    Ok((f.0 - b.0 + (f.1 - b.1), f.2 - b.2))
}
