//! Safe-ish wrapper around the engine: capture, encoders, recording, streaming, replay.
use crate::ffi::*;
use std::ffi::{c_int, CStr, CString};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::Mutex;

pub fn c(s: &str) -> CString {
    CString::new(s.replace('\0', "")).unwrap()
}
pub unsafe fn rs(p: S) -> String {
    if p.is_null() { String::new() } else { CStr::from_ptr(p).to_string_lossy().into_owned() }
}

static LOG: Mutex<Option<std::fs::File>> = Mutex::new(None);
extern "C" fn on_log(level: c_int, fmt: S, args: P, _: P) {
    let mut buf = [0i8; 4096];
    unsafe { __stdio_common_vsprintf(2, buf.as_mut_ptr(), buf.len(), fmt, null_mut(), args) };
    buf[4095] = 0;
    if let Ok(mut g) = LOG.lock() {
        if let Some(f) = g.as_mut() {
            let _ = writeln!(f, "[{level}] {}", unsafe { rs(buf.as_ptr()) });
        }
    }
}

/// Settings object for the engine, freed when dropped.
pub struct Data(pub P);
impl Data {
    pub fn new() -> Self { Data(unsafe { obs_data_create() }) }
    pub fn s(self, k: &str, v: &str) -> Self { unsafe { obs_data_set_string(self.0, c(k).as_ptr(), c(v).as_ptr()) }; self }
    pub fn i(self, k: &str, v: i64) -> Self { unsafe { obs_data_set_int(self.0, c(k).as_ptr(), v) }; self }
    pub fn b(self, k: &str, v: bool) -> Self { unsafe { obs_data_set_bool(self.0, c(k).as_ptr(), v) }; self }
}
impl Drop for Data {
    fn drop(&mut self) { unsafe { obs_data_release(self.0) } }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Encoder {
    pub id: String,
    pub name: String,
    pub codec: String,
}
impl Encoder {
    pub fn family(&self) -> &'static str {
        if self.id.contains("nvenc") { "nvenc" } else if self.id.contains("amf") { "amf" } else if self.id.contains("qsv") { "qsv" } else { "x264" }
    }
}

/// Best first. Only encoders the engine found working on this PC are offered.
const ORDER: [(&str, &str); 10] = [
    ("obs_nvenc_h264_tex", "NVIDIA H.264"), ("obs_nvenc_hevc_tex", "NVIDIA HEVC"), ("obs_nvenc_av1_tex", "NVIDIA AV1"),
    ("h264_texture_amf", "AMD H.264"), ("h265_texture_amf", "AMD HEVC"), ("av1_texture_amf", "AMD AV1"),
    ("obs_qsv11_v2", "Intel H.264"), ("obs_qsv11_hevc", "Intel HEVC"), ("obs_qsv11_av1", "Intel AV1"),
    ("obs_x264", "Processor H.264 (slower)"),
];

#[derive(Clone, Debug, PartialEq)]
pub enum Rate { Quality(i64), Cbr(i64), Vbr(i64) }

/// speed: 0 = lightest on the PC, 1 = balanced, 2 = best quality
pub fn encoder_settings(e: &Encoder, rate: &Rate, speed: usize, keyint: i64) -> Data {
    let (mode, kbps, q) = match rate { Rate::Quality(q) => ("q", 0, *q), Rate::Cbr(k) => ("CBR", *k, 0), Rate::Vbr(k) => ("VBR", *k, 0) };
    let mut d = Data::new().i("keyint_sec", keyint);
    if kbps > 0 { d = d.i("bitrate", kbps).i("max_bitrate", kbps * 3 / 2); }
    match e.family() {
        "nvenc" => d.s("rate_control", if mode == "q" { "CQP" } else { mode }).i("cqp", q).s("preset", ["p1", "p4", "p5"][speed])
            .s("multipass", "disabled").s("tune", "hq").b("lookahead", false)
            .b("adaptive_quantization", true).i("bf", if speed == 2 { 2 } else { 0 }),
        "amf" => d.s("rate_control", if mode == "q" { "CQP" } else { mode }).i("cqp", q).s("preset", ["speed", "balanced", "quality"][speed]),
        "qsv" => d.s("rate_control", if mode == "q" { "CQP" } else { mode }).i("cqp", q).i("qpi", q).i("qpp", q).i("qpb", q).s("target_usage", ["TU7", "TU4", "TU2"][speed]),
        _ => d.s("rate_control", if mode == "q" { "CRF" } else { mode }).i("crf", q).s("preset", ["ultrafast", "veryfast", "faster"][speed]),
    }
}

#[derive(Clone)]
pub struct Engine {
    pub encoders: Vec<Encoder>,
    pub version: String,
    pub missing: Vec<String>,
}

fn slash(p: &Path) -> String { p.to_string_lossy().replace('\\', "/") }

impl Engine {
    pub fn start(app: &Path, log: &Path) -> Result<Engine, String> {
        let _ = std::fs::create_dir_all(log.parent().unwrap());
        *LOG.lock().unwrap() = std::fs::File::create(log).ok();
        unsafe {
            base_set_log_handler(Some(on_log), null_mut());
            if !obs_startup(c("en-US").as_ptr(), c(&slash(&log.with_file_name("engine-config"))).as_ptr(), null_mut()) {
                return Err("The recording engine could not start.".into());
            }
            obs_add_data_path(c(&(slash(&app.join("data/libobs")) + "/")).as_ptr());
            let e = Engine { encoders: vec![], version: rs(obs_get_version_string()), missing: vec![] };
            if !obs_reset_audio2(&AudioInfo2 { samples_per_sec: 48000, speakers: 2, max_buffering_ms: 0, fixed_buffering: false }) {
                return Err("Windows sound could not be opened.".into());
            }
            e.video(1920, 1080, 60)?;
            Ok(e)
        }
    }

    pub fn load_modules(&mut self, app: &Path) {
        unsafe {
            for m in ["win-capture", "win-wasapi", "win-dshow", "image-source", "obs-text", "obs-filters", "obs-ffmpeg", "obs-nvenc", "obs-qsv11", "obs-x264", "obs-outputs", "rtmp-services"] {
                let dir = app.join("core").join(m);
                let mut h = null_mut();
                let r = obs_open_module(&mut h, c(&slash(&dir.join(format!("{m}.dll")))).as_ptr(), c(&slash(&dir.join("data"))).as_ptr());
                if r != 0 || !obs_init_module(h) { self.missing.push(m.into()); }
            }
            obs_post_load_modules();
            let (mut i, mut id) = (0, std::ptr::null());
            let mut found = vec![];
            while obs_enum_encoder_types(i, &mut id) { found.push(rs(id)); i += 1; }
            self.encoders = ORDER.iter().filter(|(id, _)| found.iter().any(|f| f == id))
                .map(|(id, name)| Encoder { id: id.to_string(), name: name.to_string(), codec: rs(obs_get_encoder_codec(c(id).as_ptr())) }).collect();
        }
    }

    /// Sets canvas size and frame rate. Only works while nothing is recording or live.
    pub fn video(&self, w: u32, h: u32, fps: u32) -> Result<(), String> {
        let module = c("libobs-d3d11");
        let v = VideoInfo { graphics_module: module.as_ptr(), fps_num: fps, fps_den: 1, base_width: w, base_height: h, output_width: w, output_height: h,
            output_format: 2, adapter: 0, gpu_conversion: true, colorspace: 2, range: 1, scale_type: 2 };
        match unsafe { obs_reset_video(&v) } {
            0 => Ok(()),
            -2 => Err("This graphics card is too old. It needs DirectX 11.".into()),
            -4 => Err("Stop recording and streaming before changing size or frame rate.".into()),
            n => Err(format!("The graphics card could not be set to {w}x{h} at {fps} fps (error {n}).")),
        }
    }

    /// (name, value) choices for one setting of a source type, such as the list of screens.
    pub fn choices(&self, source: &str, key: &str) -> Vec<(String, String)> {
        unsafe {
            let p = obs_get_source_properties(c(source).as_ptr());
            if p.is_null() { return vec![]; }
            let l = obs_properties_get(p, c(key).as_ptr());
            let r = if l.is_null() { vec![] } else {
                (0..obs_property_list_item_count(l)).filter(|&i| !obs_property_list_item_disabled(l, i))
                    .map(|i| (rs(obs_property_list_item_name(l, i)), rs(obs_property_list_item_string(l, i)))).filter(|x| !x.1.is_empty()).collect()
            };
            obs_properties_destroy(p);
            r
        }
    }
}

pub struct Source(pub P);
impl Source {
    pub fn new(id: &str, name: &str, d: Data) -> Option<Source> {
        let p = unsafe { obs_source_create(c(id).as_ptr(), c(name).as_ptr(), d.0, null_mut()) };
        (!p.is_null()).then_some(Source(p))
    }
    /// Sound that comes with the picture: volume, and the tracks it goes to.
    pub fn sound(&self, volume: f32, muted: bool, tracks: u32) { unsafe { obs_source_set_audio_mixers(self.0, tracks); obs_source_set_volume(self.0, volume.powi(3)); obs_source_set_muted(self.0, muted) } }
    pub fn update(&self, d: Data) { unsafe { obs_source_update(self.0, d.0) } }
    pub fn size(&self) -> (u32, u32) { unsafe { (obs_source_get_width(self.0), obs_source_get_height(self.0)) } }
}
impl Drop for Source {
    fn drop(&mut self) { unsafe { obs_source_release(self.0) } }
}

pub struct Item(P);
impl Item {
    pub fn place(&self, x: f32, y: f32, w: f32, h: f32, bounds: c_int) {
        unsafe {
            obs_sceneitem_set_pos(self.0, &Vec2 { x, y });
            obs_sceneitem_set_bounds_type(self.0, bounds);
            obs_sceneitem_set_bounds(self.0, &Vec2 { x: w, y: h });
            obs_sceneitem_set_scale_filter(self.0, 2);
        }
    }
    pub fn crop(&self, left: i32, top: i32, right: i32, bottom: i32) { unsafe { obs_sceneitem_set_crop(self.0, &Crop { left, top, right, bottom }) } }
    pub fn pos(&self, x: f32, y: f32) { unsafe { obs_sceneitem_set_pos(self.0, &Vec2 { x, y }) } }
}
unsafe impl Send for Item {}
unsafe impl Sync for Item {}

pub struct Scene(P);
impl Scene {
    pub fn new() -> Scene {
        unsafe {
            let s = obs_scene_create(c("main").as_ptr());
            Scene(s)
        }
    }
    pub fn show(&self) { unsafe { obs_set_output_source(0, obs_scene_get_source(self.0)) } }
    pub fn add(&self, s: &Source) -> Item { Item(unsafe { obs_scene_add(self.0, s.0) }) }
}
impl Drop for Scene {
    fn drop(&mut self) { unsafe { obs_scene_release(self.0) } }
}

/// One sound input with volume and a level meter. Level is stored as f32 bits, in decibels.
pub struct Audio { pub src: Source, meter: P, level: Box<AtomicU32>, channel: u32, clean: Option<Source> }
extern "C" fn on_level(p: P, _mag: *const f32, peak: *const f32, _in: *const f32) {
    unsafe { (*(p as *const AtomicU32)).store((*peak).max(*peak.add(1)).to_bits(), Relaxed) }
}
impl Audio {
    pub fn new(id: &str, name: &str, device: &str, channel: u32, tracks: u32) -> Option<Audio> {
        let src = Source::new(id, name, Data::new().s("device_id", device))?;
        let level = Box::new(AtomicU32::new((-100f32).to_bits()));
        unsafe {
            obs_source_set_audio_mixers(src.0, tracks);
            obs_set_output_source(channel, src.0);
            let meter = obs_volmeter_create(2);
            obs_volmeter_add_callback(meter, on_level, &*level as *const AtomicU32 as P);
            obs_volmeter_attach_source(meter, src.0);
            Some(Audio { src, meter, level, channel, clean: None })
        }
    }
    pub fn set(&self, volume: f32, muted: bool) { unsafe { obs_source_set_volume(self.src.0, volume.powi(3)); obs_source_set_muted(self.src.0, muted) } }
    /// Background noise removal on this input.
    pub fn clean(&mut self, on: bool) {
        if on == self.clean.is_some() { return; }
        unsafe {
            if let Some(f) = self.clean.take() { obs_source_filter_remove(self.src.0, f.0); return; }
            if let Some(f) = Source::new("noise_suppress_filter_v2", "clean", Data::new().s("method", "rnnoise")) { obs_source_filter_add(self.src.0, f.0); self.clean = Some(f); }
        }
    }
    pub fn db(&self) -> f32 { let v = f32::from_bits(self.level.load(Relaxed)); if v.is_finite() { v } else { -100.0 } }
}
impl Drop for Audio {
    fn drop(&mut self) { unsafe { obs_volmeter_destroy(self.meter); obs_set_output_source(self.channel, null_mut()) } }
}

pub struct VideoEnc(pub P);
impl VideoEnc {
    pub fn new(e: &Encoder, d: Data, scale: Option<(u32, u32)>, divisor: u32) -> Result<VideoEnc, String> {
        unsafe {
            let p = obs_video_encoder_create(c(&e.id).as_ptr(), c("video").as_ptr(), d.0, null_mut());
            if p.is_null() { return Err(format!("{} could not be opened.", e.name)); }
            if let Some((w, h)) = scale { obs_encoder_set_gpu_scale_type(p, 2); obs_encoder_set_scaled_size(p, w, h); }
            obs_encoder_set_video(p, obs_get_video());
            if divisor > 1 { obs_encoder_set_frame_rate_divisor(p, divisor); }
            Ok(VideoEnc(p))
        }
    }
}
impl Drop for VideoEnc { fn drop(&mut self) { unsafe { obs_encoder_release(self.0) } } }

pub struct AudioEnc(pub P);
impl AudioEnc {
    pub fn new(track: usize, kbps: i64) -> AudioEnc {
        unsafe {
            let p = obs_audio_encoder_create(c("ffmpeg_aac").as_ptr(), c(&format!("audio{track}")).as_ptr(), Data::new().i("bitrate", kbps).0, track, null_mut());
            obs_encoder_set_audio(p, obs_get_audio());
            AudioEnc(p)
        }
    }
}
impl Drop for AudioEnc { fn drop(&mut self) { unsafe { obs_encoder_release(self.0) } } }

pub struct Output { p: P, service: P }
impl Output {
    pub fn new(id: &str, d: Data, v: &VideoEnc, a: &[&AudioEnc]) -> Result<Output, String> {
        unsafe {
            let p = obs_output_create(c(id).as_ptr(), c(id).as_ptr(), d.0, null_mut());
            if p.is_null() { return Err(format!("The {id} part of the engine is missing.")); }
            obs_output_set_video_encoder(p, v.0);
            for (i, a) in a.iter().enumerate() { obs_output_set_audio_encoder(p, a.0, i); }
            Ok(Output { p, service: null_mut() })
        }
    }
    pub fn live_to(&mut self, server: &str, key: &str) {
        unsafe {
            self.service = obs_service_create(c("rtmp_custom").as_ptr(), c("live").as_ptr(), Data::new().s("server", server).s("key", key).0, null_mut());
            obs_output_set_service(self.p, self.service);
            obs_output_set_reconnect_settings(self.p, 20, 2);
        }
    }
    pub fn start(&self) -> Result<(), String> { if unsafe { obs_output_start(self.p) } { Ok(()) } else { Err(self.error().unwrap_or("It could not start. The graphics card may not support this size and frame rate.".into())) } }
    pub fn stop(&self) { unsafe { obs_output_stop(self.p) } }
    pub fn active(&self) -> bool { unsafe { obs_output_active(self.p) } }
    pub fn reconnecting(&self) -> bool { unsafe { obs_output_reconnecting(self.p) } }
    pub fn pause(&self, on: bool) -> bool { unsafe { obs_output_pause(self.p, on) } }
    pub fn error(&self) -> Option<String> { let s = unsafe { rs(obs_output_get_last_error(self.p)) }; (!s.is_empty()).then_some(s) }
    pub fn frames(&self) -> (i32, i32) { unsafe { (obs_output_get_total_frames(self.p), obs_output_get_frames_dropped(self.p)) } }
    pub fn bytes(&self) -> u64 { unsafe { obs_output_get_total_bytes(self.p) } }
    pub fn call(&self, name: &str) -> bool {
        let mut d = CallData { stack: null_mut(), size: 0, capacity: 0, fixed: false };
        unsafe { let ok = proc_handler_call(obs_output_get_proc_handler(self.p), c(name).as_ptr(), &mut d); if !d.stack.is_null() { bfree(d.stack as P) } ok }
    }
    pub fn last_replay(&self) -> Option<PathBuf> {
        let mut d = CallData { stack: null_mut(), size: 0, capacity: 0, fixed: false };
        unsafe {
            let mut s: S = std::ptr::null();
            proc_handler_call(obs_output_get_proc_handler(self.p), c("get_last_replay").as_ptr(), &mut d);
            let r = calldata_get_string(&d, c("path").as_ptr(), &mut s).then(|| PathBuf::from(rs(s))).filter(|p| !p.as_os_str().is_empty());
            if !d.stack.is_null() { bfree(d.stack as P) }
            r
        }
    }
    /// Waits for the file to be finished. Returns false if it had to be forced.
    pub fn finish(&self, secs: u64) -> bool {
        self.stop();
        let t = std::time::Instant::now();
        while self.active() { if t.elapsed().as_secs() >= secs { unsafe { obs_output_force_stop(self.p) } return false; } std::thread::sleep(std::time::Duration::from_millis(20)); }
        true
    }
}
impl Drop for Output { fn drop(&mut self) { unsafe { obs_output_release(self.p); if !self.service.is_null() { obs_service_release(self.service) } } } }

/// (rendered late, encoder too slow, total) since the engine's video was last set up
pub fn frame_stats() -> (u32, u32, u32) {
    unsafe { let v = obs_get_video(); (obs_get_lagged_frames(), if v.is_null() { 0 } else { video_output_get_skipped_frames(v) }, obs_get_total_frames()) }
}
unsafe impl Send for Source {}
unsafe impl Send for Scene {}
unsafe impl Send for Audio {}
unsafe impl Send for VideoEnc {}
unsafe impl Send for AudioEnc {}
unsafe impl Send for Output {}

/// The live picture shown inside the app window.
pub struct Preview(P);
pub static CANVAS: [AtomicU32; 2] = [AtomicU32::new(1920), AtomicU32::new(1080)];
/// Selected source outline as f32 bits, in canvas pixels. Width 0 hides it.
pub static OUTLINE: [AtomicU32; 4] = [AtomicU32::new(0), AtomicU32::new(0), AtomicU32::new(0), AtomicU32::new(0)];
/// Where the canvas sits inside a view of cx by cy: x, y, width, height.
pub fn fit(cx: f32, cy: f32) -> [f32; 4] {
    let (w, h) = (CANVAS[0].load(Relaxed) as f32, CANVAS[1].load(Relaxed) as f32);
    let k = (cx / w).min(cy / h);
    [(cx - w * k) / 2.0, (cy - h * k) / 2.0, w * k, h * k]
}
extern "C" fn draw(plain: P, cx: u32, cy: u32) {
    let (w, h) = (CANVAS[0].load(Relaxed) as f32, CANVAS[1].load(Relaxed) as f32);
    let v = fit(cx as f32, cy as f32);
    unsafe {
        gs_ortho(0.0, w, 0.0, h, -100.0, 100.0);
        gs_set_viewport(v[0] as i32, v[1] as i32, v[2] as i32, v[3] as i32);
        obs_render_main_texture();
        if !plain.is_null() { return; } // the separate preview has no outline
        let o: Vec<f32> = OUTLINE.iter().map(|a| f32::from_bits(a.load(Relaxed))).collect();
        if o[2] < 1.0 { return; }
        let t = (w / v[2] * 2.0).max(1.0);
        let fx = obs_get_base_effect(3);
        gs_effect_set_vec4(gs_effect_get_param_by_name(fx, c"color".as_ptr()), &Vec4([1.0, 0.31, 0.016, 1.0]));
        let g = t * 5.0;
        while gs_effect_loop(fx, c"Solid".as_ptr()) {
            for (x, y, bw, bh) in [(o[0], o[1], o[2], t), (o[0], o[1] + o[3] - t, o[2], t), (o[0], o[1], t, o[3]), (o[0] + o[2] - t, o[1], t, o[3]), (o[0] + o[2] - g, o[1] + o[3] - g, g, g)] {
                gs_matrix_push();
                gs_matrix_translate3f(x, y, 0.0);
                gs_draw_sprite(null_mut(), 0, bw.max(1.0) as u32, bh.max(1.0) as u32);
                gs_matrix_pop();
            }
        }
    }
}
impl Preview {
    pub fn new(hwnd: P, w: u32, h: u32, outline: bool) -> Option<Preview> {
        unsafe {
            let d = obs_display_create(&InitData { hwnd, cx: w, cy: h, num_backbuffers: 0, format: 5, zsformat: 0, adapter: 0 }, 0xFF070606);
            if d.is_null() { return None; }
            obs_display_add_draw_callback(d, draw, if outline { null_mut() } else { 1 as P });
            Some(Preview(d))
        }
    }
    pub fn size(&self, w: u32, h: u32) { unsafe { obs_display_resize(self.0, w, h) } }
    pub fn on(&self, on: bool) { unsafe { obs_display_set_enabled(self.0, on) } }
}
impl Drop for Preview { fn drop(&mut self) { unsafe { obs_display_destroy(self.0) } } }
unsafe impl Sync for VideoEnc {}
unsafe impl Sync for AudioEnc {}
