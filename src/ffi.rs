//! The parts of the OBS engine (libobs 33) this app uses. obs.dll sits next to the program.
#![allow(non_camel_case_types, dead_code)]
use std::ffi::{c_char, c_int, c_void};
pub type P = *mut c_void;
pub type S = *const c_char;

#[repr(C)]
pub struct VideoInfo {
    pub graphics_module: S,
    pub fps_num: u32,
    pub fps_den: u32,
    pub base_width: u32,
    pub base_height: u32,
    pub output_width: u32,
    pub output_height: u32,
    pub output_format: c_int,
    pub adapter: u32,
    pub gpu_conversion: bool,
    pub colorspace: c_int,
    pub range: c_int,
    pub scale_type: c_int,
}
#[repr(C)]
pub struct AudioInfo2 {
    pub samples_per_sec: u32,
    pub speakers: c_int,
    pub max_buffering_ms: u32,
    pub fixed_buffering: bool,
}
#[repr(C)]
pub struct InitData {
    pub hwnd: P,
    pub cx: u32,
    pub cy: u32,
    pub num_backbuffers: u32,
    pub format: c_int,
    pub zsformat: c_int,
    pub adapter: u32,
}
#[repr(C)]
pub struct Vec2 {
    pub x: f32,
    pub y: f32,
}
#[repr(C, align(16))]
pub struct Vec4(pub [f32; 4]);
#[repr(C)]
pub struct Crop {
    pub left: c_int,
    pub top: c_int,
    pub right: c_int,
    pub bottom: c_int,
}
#[repr(C)]
pub struct CallData {
    pub stack: *mut u8,
    pub size: usize,
    pub capacity: usize,
    pub fixed: bool,
}
pub type LogFn = extern "C" fn(c_int, S, P, P);
pub type DrawFn = extern "C" fn(P, u32, u32);
pub type MeterFn = extern "C" fn(P, *const f32, *const f32, *const f32);

#[link(name = "obs", kind = "raw-dylib")]
extern "C" {
    pub fn base_set_log_handler(f: Option<LogFn>, param: P);
    pub fn bfree(p: P);
    pub fn obs_startup(locale: S, config: S, store: P) -> bool;
    pub fn obs_shutdown();
    pub fn obs_get_version_string() -> S;
    pub fn obs_add_data_path(path: S);
    pub fn obs_open_module(m: *mut P, path: S, data: S) -> c_int;
    pub fn obs_init_module(m: P) -> bool;
    pub fn obs_post_load_modules();
    pub fn obs_reset_video(v: *const VideoInfo) -> c_int;
    pub fn obs_reset_audio2(a: *const AudioInfo2) -> bool;
    pub fn obs_get_video() -> P;
    pub fn obs_get_audio() -> P;
    pub fn obs_get_total_frames() -> u32;
    pub fn obs_get_lagged_frames() -> u32;
    pub fn obs_get_active_fps() -> f64;
    pub fn obs_get_average_frame_time_ns() -> u64;
    pub fn video_output_get_skipped_frames(v: P) -> u32;
    pub fn video_output_get_total_frames(v: P) -> u32;
    pub fn obs_enum_encoder_types(i: usize, id: *mut S) -> bool;
    pub fn obs_encoder_get_display_name(id: S) -> S;
    pub fn obs_get_encoder_codec(id: S) -> S;
    pub fn obs_get_encoder_caps(id: S) -> u32;

    pub fn obs_data_create() -> P;
    pub fn obs_data_release(d: P);
    pub fn obs_data_set_string(d: P, k: S, v: S);
    pub fn obs_data_set_int(d: P, k: S, v: i64);
    pub fn obs_data_set_bool(d: P, k: S, v: bool);

    pub fn obs_get_source_properties(id: S) -> P;
    pub fn obs_properties_destroy(p: P);
    pub fn obs_properties_get(p: P, k: S) -> P;
    pub fn obs_property_list_item_count(p: P) -> usize;
    pub fn obs_property_list_item_name(p: P, i: usize) -> S;
    pub fn obs_property_list_item_string(p: P, i: usize) -> S;
    pub fn obs_property_list_item_disabled(p: P, i: usize) -> bool;

    pub fn obs_source_create(id: S, name: S, settings: P, hotkeys: P) -> P;
    pub fn obs_source_release(s: P);
    pub fn obs_source_update(s: P, d: P);
    pub fn obs_source_get_width(s: P) -> u32;
    pub fn obs_source_get_height(s: P) -> u32;
    pub fn obs_source_set_volume(s: P, v: f32);
    pub fn obs_source_set_muted(s: P, m: bool);
    pub fn obs_source_set_audio_mixers(s: P, m: u32);
    pub fn obs_set_output_source(ch: u32, s: P);
    pub fn obs_scene_create(name: S) -> P;
    pub fn obs_scene_release(s: P);
    pub fn obs_scene_get_source(s: P) -> P;
    pub fn obs_scene_add(s: P, src: P) -> P;
    pub fn obs_sceneitem_remove(i: P);
    pub fn obs_sceneitem_set_pos(i: P, v: *const Vec2);
    pub fn obs_sceneitem_set_crop(i: P, c: *const Crop);
    pub fn obs_sceneitem_set_bounds_type(i: P, t: c_int);
    pub fn obs_sceneitem_set_bounds(i: P, v: *const Vec2);
    pub fn obs_sceneitem_set_scale_filter(i: P, t: c_int);

    pub fn obs_video_encoder_create(id: S, name: S, d: P, h: P) -> P;
    pub fn obs_audio_encoder_create(id: S, name: S, d: P, mix: usize, h: P) -> P;
    pub fn obs_encoder_set_video(e: P, v: P);
    pub fn obs_encoder_set_audio(e: P, a: P);
    pub fn obs_encoder_set_scaled_size(e: P, w: u32, h: u32);
    pub fn obs_encoder_set_gpu_scale_type(e: P, t: c_int);
    pub fn obs_encoder_set_frame_rate_divisor(e: P, d: u32) -> bool;
    pub fn obs_encoder_release(e: P);
    pub fn obs_encoder_get_last_error(e: P) -> S;

    pub fn obs_output_create(id: S, name: S, d: P, h: P) -> P;
    pub fn obs_output_release(o: P);
    pub fn obs_output_start(o: P) -> bool;
    pub fn obs_output_stop(o: P);
    pub fn obs_output_force_stop(o: P);
    pub fn obs_output_active(o: P) -> bool;
    pub fn obs_output_reconnecting(o: P) -> bool;
    pub fn obs_output_pause(o: P, pause: bool) -> bool;
    pub fn obs_output_set_video_encoder(o: P, e: P);
    pub fn obs_output_set_audio_encoder(o: P, e: P, i: usize);
    pub fn obs_output_set_service(o: P, s: P);
    pub fn obs_output_set_reconnect_settings(o: P, n: c_int, sec: c_int);
    pub fn obs_output_get_last_error(o: P) -> S;
    pub fn obs_output_get_frames_dropped(o: P) -> c_int;
    pub fn obs_output_get_total_frames(o: P) -> c_int;
    pub fn obs_output_get_total_bytes(o: P) -> u64;
    pub fn obs_output_get_proc_handler(o: P) -> P;
    pub fn proc_handler_call(h: P, name: S, d: *mut CallData) -> bool;
    pub fn calldata_get_string(d: *const CallData, name: S, out: *mut S) -> bool;
    pub fn obs_service_create(id: S, name: S, d: P, h: P) -> P;
    pub fn obs_service_release(s: P);

    pub fn obs_volmeter_create(t: c_int) -> P;
    pub fn obs_volmeter_destroy(v: P);
    pub fn obs_volmeter_attach_source(v: P, s: P) -> bool;
    pub fn obs_volmeter_add_callback(v: P, f: MeterFn, param: P);

    pub fn obs_display_create(i: *const InitData, bg: u32) -> P;
    pub fn obs_display_destroy(d: P);
    pub fn obs_display_resize(d: P, w: u32, h: u32);
    pub fn obs_display_add_draw_callback(d: P, f: DrawFn, param: P);
    pub fn obs_render_main_texture();
    pub fn gs_ortho(l: f32, r: f32, t: f32, b: f32, n: f32, f: f32);
    pub fn obs_display_set_enabled(d: P, on: bool);
    pub fn obs_get_base_effect(e: c_int) -> P;
    pub fn gs_effect_get_param_by_name(e: P, n: S) -> P;
    pub fn gs_effect_set_vec4(p: P, v: *const Vec4);
    pub fn gs_effect_loop(e: P, n: S) -> bool;
    pub fn gs_draw_sprite(t: P, flip: u32, w: u32, h: u32);
    pub fn gs_matrix_push();
    pub fn gs_matrix_pop();
    pub fn gs_matrix_translate3f(x: f32, y: f32, z: f32);
    pub fn obs_source_filter_add(s: P, f: P);
    pub fn obs_source_filter_remove(s: P, f: P);
    pub fn gs_set_viewport(x: c_int, y: c_int, w: c_int, h: c_int);
}
#[link(name = "ucrtbase", kind = "raw-dylib")]
extern "C" {
    pub fn __stdio_common_vsprintf(opt: u64, buf: *mut c_char, n: usize, fmt: S, loc: P, args: P) -> c_int;
}
