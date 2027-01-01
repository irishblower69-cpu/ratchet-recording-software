//! The window: OBS-style layout, drawn like the DeadRAC in-game menu.
use crate::engine::{fit, Preview, OUTLINE};
use crate::studio::*;
use crate::smooth::{self, Smooth, State};
use crate::win;
use eframe::egui::*;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};

const fn rgb(r: u8, g: u8, b: u8) -> Color32 { Color32::from_rgb(r, g, b) }
const INK: Color32 = rgb(0x06, 0x06, 0x07);
const PANEL: Color32 = rgb(0x0f, 0x0e, 0x0f);
const PANEL_HI: Color32 = rgb(0x1a, 0x18, 0x19);
const BRAND: Color32 = rgb(0xff, 0x6a, 0x12);
const AMBER: Color32 = rgb(0xff, 0x96, 0x22);
const GOLD: Color32 = rgb(0xff, 0xcf, 0x8a);
const TEXT: Color32 = rgb(0xf3, 0xed, 0xe7);
const SOFT: Color32 = rgb(0xbd, 0xb3, 0xaa);
const DIM: Color32 = rgb(0x9a, 0x90, 0x88);
const ERR: Color32 = rgb(0xff, 0x52, 0x36);
const CARD: Color32 = rgb(0x27, 0x22, 0x22);
const CARD_HI: Color32 = rgb(0x38, 0x2f, 0x2b);
const ON_GOLD: Color32 = rgb(0x17, 0x09, 0x00);
const LINE: Color32 = rgb(0x3a, 0x26, 0x14);
const PICKED: Color32 = rgb(0x48, 0x2e, 0x13);

fn mix(a: Color32, b: Color32, t: f32) -> Color32 { a.lerp_to_gamma(b, t) }
fn title(px: f32) -> FontId { FontId::new(px, FontFamily::Name("title".into())) }
fn strong(px: f32) -> FontId { FontId::new(px, FontFamily::Name("strong".into())) }

/// The menu's shape: a box with its top left and bottom right corners cut off.
fn cut(p: &Painter, r: Rect, fill: Color32, line: Stroke, c: f32) {
    let c = c.min(r.height() / 2.0).min(r.width() / 2.0);
    let v = vec![pos2(r.left() + c, r.top()), r.right_top(), pos2(r.right(), r.bottom() - c), pos2(r.right() - c, r.bottom()), r.left_bottom(), pos2(r.left(), r.top() + c)];
    p.add(Shape::convex_polygon(v, fill, line));
}
fn hazard(p: &Painter, r: Rect) {
    let (h, band) = (r.height(), r.height() * 1.1);
    let mut x = r.left();
    while x + band + h <= r.right() {
        let c = BRAND.gamma_multiply(1.0 - (x - r.left()) / r.width());
        p.add(Shape::convex_polygon(vec![pos2(x + h, r.top()), pos2(x + h + band, r.top()), pos2(x + band, r.bottom()), pos2(x, r.bottom())], c, Stroke::NONE));
        x += band * 2.0;
    }
}
#[derive(Clone, Copy, PartialEq)]
enum Look { Main, Plain, Picked, Danger }
fn button(ui: &mut Ui, text: &str, look: Look, size: Vec2) -> Response {
    let font = strong(14.0);
    let g = ui.painter().layout_no_wrap(text.to_string(), font, Color32::PLACEHOLDER);
    let want = vec2(if size.x > 0.0 { size.x } else { g.size().x + 26.0 }, if size.y > 0.0 { size.y } else { 30.0 });
    let (r, resp) = ui.allocate_exact_size(want, Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), text));
    let hot = ui.ctx().animate_bool(resp.id, resp.hovered() && ui.is_enabled());
    let (mut fill, mut ink) = match look { Look::Main => (mix(AMBER, GOLD, hot * 0.35), ON_GOLD), Look::Plain => (mix(CARD, CARD_HI, hot), TEXT), Look::Picked => (PICKED, GOLD), Look::Danger => (mix(ERR, GOLD, hot * 0.2), ON_GOLD) };
    if resp.is_pointer_button_down_on() { fill = mix(fill, INK, 0.18); }
    if !ui.is_enabled() { fill = CARD; ink = DIM; }
    cut(ui.painter(), r, fill, if resp.has_focus() { Stroke::new(1.5_f32, GOLD) } else { Stroke::NONE }, 9.0);
    if look == Look::Picked { ui.painter().rect_filled(Rect::from_min_max(pos2(r.left(), r.bottom() - 3.0), pos2(r.right() - 9.0, r.bottom())), 0.0, AMBER); }
    ui.painter().with_clip_rect(r.shrink2(vec2(6.0, 0.0))).galley(pos2((r.center().x - g.size().x / 2.0).max(r.left() + 8.0), r.center().y - g.size().y / 2.0), g, ink);
    resp.on_hover_cursor(CursorIcon::PointingHand)
}
fn heading(ui: &mut Ui, text: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
    let p = ui.painter();
    for i in 0..2 {
        let (x, y) = (r.left() + 2.0 + 8.0 * i as f32, r.top() + 5.0);
        p.add(Shape::convex_polygon(vec![pos2(x + 5.0, y), pos2(x + 9.0, y), pos2(x + 4.0, y + 11.0), pos2(x, y + 11.0)], if i == 0 { BRAND } else { AMBER }, Stroke::NONE));
    }
    let t = p.text(pos2(r.left() + 24.0, r.center().y), Align2::LEFT_CENTER, text.to_uppercase(), title(13.0), GOLD);
    if t.right() + 12.0 < r.right() { p.hline(t.right() + 12.0..=r.right(), r.center().y, Stroke::new(1.0_f32, LINE)); }
}
fn say(ui: &mut Ui, t: &str) { ui.label(RichText::new(t).color(SOFT).size(13.0)); }
fn card(ui: &mut Ui, name: &str, add: impl FnOnce(&mut Ui)) {
    let bg = ui.painter().add(Shape::Noop);
    let r = Frame::new().inner_margin(Margin::symmetric(14, 10)).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        if !name.is_empty() { heading(ui, name); ui.add_space(2.0); }
        add(ui);
    }).response.rect;
    let c = 14.0;
    let v = vec![pos2(r.left() + c, r.top()), r.right_top(), pos2(r.right(), r.bottom() - c), pos2(r.right() - c, r.bottom()), r.left_bottom(), pos2(r.left(), r.top() + c)];
    ui.painter().set(bg, Shape::convex_polygon(v, PANEL_HI, Stroke::new(1.0_f32, LINE)));
    ui.painter().line_segment([pos2(r.left(), r.top() + c), pos2(r.left() + c, r.top())], Stroke::new(2.0_f32, AMBER));
    ui.add_space(4.0);
}
fn row(ui: &mut Ui, name: &str, about: &str, add: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(vec2(170.0, 28.0), Layout::left_to_right(Align::Center), |ui| { ui.set_min_width(170.0); ui.label(name); });
        add(ui);
    });
    if !about.is_empty() { ui.horizontal(|ui| { ui.add_space(178.0); ui.vertical(|ui| say(ui, about)); }); }
    ui.add_space(5.0);
}
fn pick<T: PartialEq + Clone>(ui: &mut Ui, v: &mut T, all: &[(T, &str)]) -> bool {
    let mut hit = false;
    for (x, n) in all { if button(ui, n, if v == x { Look::Picked } else { Look::Plain }, vec2(0.0, 28.0)).clicked() { *v = x.clone(); hit = true; } }
    hit
}
fn combo(ui: &mut Ui, id: &str, v: &mut String, all: &[(String, String)], width: f32) -> bool {
    let now = all.iter().find(|x| x.1 == *v).map(|x| x.0.clone()).unwrap_or(if v.is_empty() { "Choose...".into() } else { "Not connected".into() });
    let old = v.clone();
    ComboBox::from_id_salt(id).width(width).selected_text(now).truncate().show_ui(ui, |ui| for (n, x) in all { ui.selectable_value(v, x.clone(), n); });
    *v != old
}
pub fn clock(s: f64) -> String { let s = s as u64; format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) }
fn size(b: u64) -> String { if b > 1 << 40 { format!("{:.1} TB", b as f64 / 1e12) } else if b >= 1_000_000_000 { format!("{:.1} GB", b as f64 / 1e9) } else { format!("{:.0} MB", b as f64 / 1e6) } }
fn key_name(k: u32) -> String { match k { 0 => "Off".into(), 0x70..=0x7B => format!("F{}", k - 0x6F), 0x2D => "Insert".into(), 0x24 => "Home".into(), 0x23 => "End".into(), 0x21 => "Page Up".into(), 0x22 => "Page Down".into(), 0x13 => "Pause".into(), k => char::from_u32(k).unwrap_or('?').to_string() } }
pub fn hotkeys(c: &Config) -> Vec<(u32, u32)> { c.keys.iter().map(|k| (win::MODS[k.0.min(5)].1, k.1)).collect() }

enum Msg { Window(Option<String>), Area(Option<win::Area>), Folder(String), Image(String), Videos(Vec<std::path::PathBuf>), SmoothFolder(String) }
#[derive(Clone)]
struct Draft { src: Src, targets: Vec<(String, String)>, new: bool }

struct App {
    smooth: Arc<Smooth>, s: Arc<Mutex<Studio>>, page: usize, child: Option<win::Child>, view: Option<Preview>, sel: Option<u64>, draft: Option<Draft>, key: Option<String>, show_key: bool,
    tx: Sender<Msg>, rx: Receiver<Msg>, drag: Option<bool>, sounds: Vec<Vec<(String, String)>>, rename: Option<(usize, String)>, dirty: bool, closing: bool, looked: bool, ask_close: bool, sure: Option<(u8, u64)>, seen: std::time::Instant,
    #[cfg(feature = "drive")]
    drive: Option<crate::drive::Drive>,
}

pub fn run(s: Arc<Mutex<Studio>>, page: usize) -> eframe::Result {
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png")).ok();
    // Small or strongly scaled screens get a slightly smaller layout, so everything still fits.
    let (sw, sh) = win::work_area();
    let zoom = (sh / 820.0).clamp(0.78, 1.0);
    let mut vp = ViewportBuilder::default().with_title("Ratchet Recording Software").with_inner_size([1240f32.min(sw - 24.0), 860f32.min(sh - 48.0)]).with_min_inner_size([980.0 * zoom, 620.0 * zoom]).with_position([((sw - 1240.0) / 2.0).max(8.0), ((sh - 900.0) / 2.0).max(4.0)]);
    #[cfg(feature = "drive")]
    if std::env::args().any(|a| a.starts_with("--drive=")) { vp = vp.with_position([-6000.0, 50.0]).with_active(false).with_taskbar(false); }
    if let Some(i) = icon { vp = vp.with_icon(i); }
    eframe::run_native("Ratchet Recording Software", eframe::NativeOptions { viewport: vp, ..Default::default() }, Box::new(move |cc| {
        look(&cc.egui_ctx);
        cc.egui_ctx.set_zoom_factor(zoom);
        let child = match cc.window_handle().map(|h| h.as_raw()) { Ok(RawWindowHandle::Win32(h)) => Some(win::Child::new(h.hwnd.get())), _ => None };
        let view = child.as_ref().and_then(|c| Preview::new(c.0 as *mut _, 16, 16, true));
        let (tx, rx) = channel();
        Ok(Box::new(App { smooth: Default::default(), s, page, child, view, sel: None, draft: None, key: None, show_key: false, tx, rx, drag: None, sounds: vec![], rename: None, dirty: true, closing: false, looked: false, ask_close: false, sure: None, seen: std::time::Instant::now(),
            #[cfg(feature = "drive")]
            drive: crate::drive::Drive::new() }))
    }))
}
fn look(ctx: &Context) {
    let mut f = FontDefinitions::empty();
    for (n, b) in [("inter", &include_bytes!("../assets/Inter-Regular.ttf")[..]), ("semi", &include_bytes!("../assets/Inter-SemiBold.ttf")[..]), ("orbitron", &include_bytes!("../assets/Orbitron.ttf")[..])] { f.font_data.insert(n.into(), Arc::new(FontData::from_static(b))); }
    // File and window names can hold letters our fonts lack. Windows' own fonts fill in.
    let win = std::env::var("WINDIR").unwrap_or("C:\\Windows".into());
    let extra: Vec<String> = ["msyh.ttc", "malgun.ttf", "seguisym.ttf"].iter().filter_map(|n| { let b = std::fs::read(format!("{win}\\Fonts\\{n}")).ok()?; f.font_data.insert(n.to_string(), Arc::new(FontData::from_owned(b))); Some(n.to_string()) }).collect();
    for (fam, n) in [(FontFamily::Proportional, "inter"), (FontFamily::Monospace, "inter"), (FontFamily::Name("strong".into()), "semi"), (FontFamily::Name("title".into()), "orbitron")] { f.families.insert(fam, [n.into(), "inter".into()].into_iter().chain(extra.iter().cloned()).collect()); }
    ctx.set_fonts(f);
    ctx.set_theme(Theme::Dark);
    ctx.all_styles_mut(|s| {
        for (k, v) in s.text_styles.iter_mut() { v.size = match k { TextStyle::Small => 12.0, TextStyle::Heading => 17.0, _ => 14.5 }; }
        s.spacing.item_spacing = vec2(8.0, 6.0);
        s.spacing.button_padding = vec2(9.0, 5.0);
        s.spacing.interact_size.y = 28.0;
        s.spacing.slider_width = 240.0;
        let v = &mut s.visuals;
        v.override_text_color = Some(TEXT);
        v.panel_fill = PANEL; v.window_fill = PANEL_HI; v.extreme_bg_color = INK; v.faint_bg_color = CARD;
        v.window_stroke = Stroke::new(1.0_f32, LINE); v.selection.bg_fill = PICKED; v.selection.stroke = Stroke::new(1.0_f32, AMBER); v.slider_trailing_fill = true;
        for (w, c) in [(&mut v.widgets.inactive, CARD), (&mut v.widgets.hovered, CARD_HI), (&mut v.widgets.active, PICKED), (&mut v.widgets.open, CARD_HI), (&mut v.widgets.noninteractive, PANEL_HI)] {
            w.bg_fill = c; w.weak_bg_fill = c; w.bg_stroke = Stroke::new(1.0_f32, LINE); w.corner_radius = CornerRadius::same(4); w.fg_stroke = Stroke::new(1.5_f32, AMBER); w.expansion = 0.0;
        }
    });
}

const TABS: [(&str, &str); 7] = [
    ("Studio", "Arrange what gets recorded, then record or go live."),
    ("Video", "Size, frame rate, quality and where recordings are saved."),
    ("Stream", "Where you go live and how much upload speed it uses."),
    ("Audio", "Which speakers and microphone are recorded."),
    ("Hotkeys", "Keys that work even while a game is in front."),
    ("Smooth video", "Turn your videos into smooth 60 fps."),
    ("Speed test", "Find out what this PC can record smoothly."),
];

impl eframe::App for App {
    #[cfg(feature = "drive")]
    fn raw_input_hook(&mut self, ctx: &Context, raw: &mut RawInput) { if let Some(d) = &mut self.drive { d.input(ctx, raw); } }
    fn update(&mut self, ctx: &Context, frame: &mut eframe::Frame) {
        let arc = self.s.clone();
        let mut guard = arc.lock().unwrap();
        let s = &mut *guard;
        let st = s.status();
        while let Ok(m) = self.rx.try_recv() {
            match m {
                Msg::Area(a) => { ctx.send_viewport_cmd(ViewportCommand::Minimized(false)); ctx.send_viewport_cmd(ViewportCommand::Focus); if let (Some(a), Some(d)) = (a, &mut self.draft) { d.src.area = a; } }
                Msg::Window(w) => { ctx.send_viewport_cmd(ViewportCommand::Minimized(false)); ctx.send_viewport_cmd(ViewportCommand::Focus); if let (Some(w), Some(d)) = (w, &mut self.draft) {
                    d.targets = s.targets(d.src.kind);
                    let p = win::parts(&w);
                    // An app is chosen by its program, a window by its exact name.
                    let same = d.targets.iter().find(|t| if d.src.kind == Kind::App { win::parts(&t.1).1.eq_ignore_ascii_case(&p.1) } else { t.1 == w }).map(|t| t.1.clone());
                    d.src.target = same.unwrap_or_else(|| { d.targets.insert(0, (format!("{}  ({})", p.0, p.1.trim_end_matches(".exe")), w.clone())); w });
                } }
                Msg::Folder(f) => { s.cfg.folder = f; self.dirty = true; }
                Msg::Videos(f) => self.smooth.add(&s.app(), f),
                Msg::SmoothFolder(f) => { s.cfg.smooth.folder = f; s.save(); }
                Msg::Image(f) => if let Some(d) = &mut self.draft { d.src.target = f; },
            }
        }
        if ctx.input(|i| i.viewport().close_requested()) && !self.closing && (s.busy() || self.smooth.running.load(Relaxed)) { ctx.send_viewport_cmd(ViewportCommand::CancelClose); self.ask_close = true; }

        TopBottomPanel::top("top").frame(Frame::new().fill(INK).inner_margin(Margin { left: 16, right: 16, top: 10, bottom: 8 })).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("RATCHET").font(title(24.0)).color(AMBER));
                ui.label(RichText::new("RECORDING SOFTWARE").font(title(13.0)).color(GOLD));
                let r = ui.available_rect_before_wrap();
                hazard(ui.painter(), Rect::from_min_max(pos2(r.left() + 10.0, r.center().y - 5.0), pos2(r.right(), r.center().y + 5.0)));
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                for (i, t) in TABS.iter().enumerate() { if button(ui, t.0, if self.page == i { Look::Picked } else { Look::Plain }, vec2(0.0, 32.0)).on_hover_text(t.1).clicked() { self.page = i; self.draft = None; self.sure = None; } }
                ui.add_space(6.0);
                ui.label(RichText::new(TABS[self.page].1).color(SOFT).size(13.0));
            });
        });
        TopBottomPanel::bottom("status").frame(Frame::new().fill(INK).inner_margin(Margin::symmetric(16, 7))).show(ctx, |ui| self.status(ui, s, &st));
        if self.page == 0 && self.draft.is_none() {
            TopBottomPanel::bottom("docks").exact_height(266.0).frame(Frame::new().fill(PANEL).inner_margin(Margin { left: 12, right: 12, top: 8, bottom: 6 })).show(ctx, |ui| self.docks(ui, s, &st));
        }
        let mut hole = None;
        CentralPanel::default().frame(Frame::new().fill(PANEL).inner_margin(Margin::symmetric(12, 8))).show(ctx, |ui| {
            if self.page == 0 && self.draft.is_none() { hole = Some(self.preview(ui, s)); return; }
            ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                ui.set_max_width(ui.available_width().min(1100.0));
                if self.draft.is_some() { self.source_page(ui, s, ctx); return; }
                match self.page { 1 => self.video_page(ui, s), 2 => self.stream_page(ui, s), 3 => self.audio_page(ui, s, &st), 4 => self.keys_page(ui, s), 5 => self.smooth_page(ui, s), _ => self.test_page(ui, s, &arc) }
            });
        });
        if self.ask_close {
            Modal::new(Id::new("close")).show(ctx, |ui| {
                ui.set_width(380.0);
                heading(ui, "Close the app?");
                let busy = s.busy();
                if busy { ui.label("A recording, replay or stream is still running. Closing ends it. The recording is finished and saved first."); }
                if self.smooth.running.load(Relaxed) { ui.label("A video is still being made smooth. Closing stops it, and that video starts over next time. Your original file is not touched."); }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if button(ui, "Keep running", Look::Main, Vec2::ZERO).clicked() { self.ask_close = false; }
                    if button(ui, "End and close", Look::Danger, Vec2::ZERO).clicked() { self.closing = true; self.smooth.stop_and_wait(); ctx.send_viewport_cmd(ViewportCommand::Close); }
                });
            });
        }
        // The live picture is a real Windows surface on top of the window, so it steps aside for menus.
        if let (Some(c), Some(v)) = (&mut self.child, &self.view) {
            let show = hole.is_some() && !Popup::is_any_open(ctx) && !self.ask_close;
            let r = hole.unwrap_or(Rect::from_min_size(pos2(0.0, 0.0), vec2(16.0, 16.0)));
            let k = ctx.pixels_per_point();
            let q = [(r.left() * k).round() as i32, (r.top() * k).round() as i32, (r.width() * k).round().max(16.0) as i32, (r.height() * k).round().max(16.0) as i32];
            v.on(show);
            if show { if c.place(q, true) { v.size(q[2] as u32, q[3] as u32); } } else { let old = [0, 0, 16, 16]; c.place(if hole.is_some() { q } else { old }, false); if hole.is_some() { v.size(q[2] as u32, q[3] as u32); } }
        }
        if self.dirty { self.dirty = false; s.apply(); s.save(); self.follow(s); }
        let _ = frame;
        #[cfg(feature = "drive")]
        if let Some(d) = &mut self.drive { d.after(ctx); }
        ctx.request_repaint_after(std::time::Duration::from_millis(50));
    }
}

impl App {
    /// Shows the movable frame while the current scene uses part of the screen.
    fn follow(&self, s: &mut Studio) {
        match s.sources().iter().find(|x| x.kind == Kind::Area && x.visible).map(|x| x.area) { Some(a) if !win::frame_shown() => win::frame_show(a), Some(_) => {} None => win::frame_hide() }
    }
    fn status(&mut self, ui: &mut Ui, s: &mut Studio, st: &Status) {
        ui.horizontal(|ui| {
            let (t, c) = if st.recording { (format!("{} {}", if st.paused { "PAUSED" } else { "REC" }, clock(st.rec_secs)), if st.paused { AMBER } else { ERR }) } else { ("Not recording".into(), DIM) };
            let (r, _) = ui.allocate_exact_size(vec2(12.0, 14.0), Sense::hover());
            ui.painter().circle_filled(r.center(), 5.0, c);
            ui.label(RichText::new(t).font(strong(13.0)).color(if st.recording { TEXT } else { SOFT }));
            if st.recording { ui.label(RichText::new(size(st.rec_bytes)).color(SOFT)); }
            if st.live { ui.label(RichText::new(if st.reconnecting { "RECONNECTING".into() } else { format!("LIVE {}  {:.0} kbps", clock(st.live_secs), st.live_kbps) }).font(strong(13.0)).color(ERR)); if st.live_dropped > 0 { ui.label(RichText::new(format!("{} frames lost to a slow connection", st.live_dropped)).color(ERR)); } }
            if st.replay { ui.label(RichText::new("REPLAY ON").font(strong(13.0)).color(AMBER)); }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(RichText::new(format!("{} free", size(st.free))).color(if st.free < 5_000_000_000 { ERR } else { SOFT }));
                if s.busy() { let bad = st.late + st.skipped; ui.label(RichText::new(if bad == 0 { "Smooth".into() } else { format!("{bad} of {} frames missed", st.frames) }).color(if bad * 200 > st.frames { ERR } else { GOLD })).on_hover_text(format!("{} drawn late by the graphics card, {} skipped because the encoder was too slow.", st.late, st.skipped)); }
                ui.label(RichText::new(format!("{} x {}  {} fps", st.canvas.0, st.canvas.1, s.cfg.fps)).color(SOFT));
                if let Some((n, bad)) = s.note.clone() {
                    if ui.small_button("x").on_hover_text("Clear this message").clicked() { s.note = None; }
                    ui.add(Label::new(RichText::new(&n).color(if bad { ERR } else { GOLD })).truncate()).on_hover_text(n);
                }
            });
        });
    }
    fn preview(&mut self, ui: &mut Ui, s: &mut Studio) -> Rect {
        let (r, resp) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        ui.painter().rect_filled(r, 0.0, INK);
        let f = fit(r.width(), r.height());
        let at = |p: Pos2| ((p.x - r.left() - f[0]) / f[2], (p.y - r.top() - f[1]) / f[3]);
        let inside = |p: [f32; 4], q: (f32, f32)| q.0 >= p[0] && q.1 >= p[1] && q.0 <= p[0] + p[2] && q.1 <= p[1] + p[3];
        let corner = |p: [f32; 4], q: (f32, f32)| (q.0 - p[0] - p[2]).abs() * f[2] < 14.0 && (q.1 - p[1] - p[3]).abs() * f[3] < 14.0;
        if resp.clicked() || resp.drag_started() {
            if let Some(q) = ui.input(|i| i.pointer.press_origin()).or(resp.interact_pointer_pos()).map(at) {
                let grip = self.sel.and_then(|id| s.sources().iter().find(|x| x.id == id)).is_some_and(|x| corner(x.place, q));
                if !grip { self.sel = s.sources().iter().find(|x| x.visible && inside(x.place, q)).map(|x| x.id); }
                self.drag = Some(grip);
            }
        }
        if let (true, Some(id), Some(grip)) = (resp.dragged(), self.sel, self.drag) {
            let d = resp.drag_delta();
            if let Some(x) = s.sources().iter_mut().find(|x| x.id == id) {
                if grip { x.place[2] = (x.place[2] + d.x / f[2]).clamp(0.03, 2.0); x.place[3] = (x.place[3] + d.y / f[3]).clamp(0.03, 2.0); }
                else if x.place[2] < 0.999 || x.place[3] < 0.999 { x.place[0] = (x.place[0] + d.x / f[2]).clamp(-0.9, 0.97); x.place[1] = (x.place[1] + d.y / f[3]).clamp(-0.9, 0.97); }
            }
            s.place();
        }
        if resp.drag_stopped() { self.drag = None; s.save(); }
        let o = self.sel.and_then(|id| s.sources().iter().find(|x| x.id == id && x.visible)).map(|x| x.place).unwrap_or([0.0; 4]);
        let c = s.status().canvas;
        for (i, k) in [c.0, c.1, c.0, c.1].iter().enumerate() { OUTLINE[i].store((o[i] * *k as f32).to_bits(), Relaxed); }
        r
    }
    fn docks(&mut self, ui: &mut Ui, s: &mut Studio, st: &Status) {
        let w = ui.available_width() - 24.0;
        let h = ui.available_height();
        ui.horizontal_top(|ui| {
            for (i, f) in [0.17, 0.30, 0.30, 0.23].iter().enumerate() {
                ui.allocate_ui_with_layout(vec2(w * f, h), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(w * f);
                    card(ui, ["Scenes", "Sources", "Audio mixer", "Controls"][i], |ui| { ui.set_min_height(h - 50.0); match i { 0 => self.scenes(ui, s), 1 => self.list(ui, s), 2 => self.mixer(ui, s, st), _ => self.controls(ui, s, st) } });
                });
            }
        });
    }
    fn scenes(&mut self, ui: &mut Ui, s: &mut Studio) {
        let mut go = None;
        ScrollArea::vertical().id_salt("sc").max_height(ui.available_height() - 36.0).min_scrolled_height(130.0).show(ui, |ui| {
            for i in 0..s.cfg.scenes.len() {
                if let Some((k, t)) = &mut self.rename {
                    if *k == i {
                        let r = ui.add(TextEdit::singleline(t).desired_width(f32::INFINITY));
                        if r.lost_focus() { if !t.trim().is_empty() { s.cfg.scenes[i].name = t.trim().into(); } self.rename = None; self.dirty = true; } else { r.request_focus(); }
                        continue;
                    }
                }
                let r = button(ui, &s.cfg.scenes[i].name.clone(), if s.cfg.scene == i { Look::Picked } else { Look::Plain }, vec2(ui.available_width(), 28.0)).on_hover_text("Click to switch. Double-click to rename.");
                if r.double_clicked() { self.rename = Some((i, s.cfg.scenes[i].name.clone())); } else if r.clicked() { go = Some(i); }
            }
        });
        if let Some(i) = go { s.cfg.scene = i; self.sel = None; self.dirty = true; self.sure = None; }
        ui.horizontal(|ui| {
            if button(ui, "Add", Look::Plain, vec2(0.0, 26.0)).clicked() { let n = s.cfg.scenes.len() + 1; s.cfg.scenes.push(SceneCfg { name: format!("Scene {n}"), sources: vec![] }); s.cfg.scene = n - 1; self.sel = None; self.dirty = true; }
            let i = s.cfg.scene;
            let ask = self.sure == Some((0, i as u64));
            if s.cfg.scenes.len() > 1 && button(ui, if ask { "Sure?" } else { "Remove" }, if ask { Look::Danger } else { Look::Plain }, vec2(0.0, 26.0)).clicked() {
                if ask { s.cfg.scenes.remove(i); s.cfg.scene = i.saturating_sub(1); self.sel = None; self.dirty = true; self.sure = None; } else { self.sure = Some((0, i as u64)); }
            }
        });
    }
    fn list(&mut self, ui: &mut Ui, s: &mut Studio) {
        ScrollArea::vertical().id_salt("so").max_height(ui.available_height() - 70.0).min_scrolled_height(96.0).show(ui, |ui| {
            if s.sources().is_empty() { say(ui, "Nothing here yet. Add your screen, a game or a window."); }
            for i in 0..s.sources().len() {
                let x = s.sources()[i].clone();
                ui.horizontal(|ui| {
                    let mut v = x.visible;
                    if ui.checkbox(&mut v, "").on_hover_text("Show or hide").changed() { s.sources()[i].visible = v; self.dirty = true; }
                    let r = button(ui, &x.name, if self.sel == Some(x.id) { Look::Picked } else { Look::Plain }, vec2(ui.available_width(), 26.0)).on_hover_text(x.kind.info().0);
                    if r.clicked() { self.sel = Some(x.id); self.sure = None; }
                    if r.double_clicked() { self.edit(s, x.clone()); }
                });
            }
        });
        let at = self.sel.and_then(|id| s.sources().iter().position(|x| x.id == id));
        ui.horizontal(|ui| {
            if button(ui, "Add", Look::Main, vec2(0.0, 26.0)).clicked() { self.draft = Some(Draft { src: Src { name: String::new(), ..Default::default() }, targets: s.targets(Kind::Screen), new: true }); s.find_monitors(); }
            ui.add_enabled_ui(at.is_some(), |ui| {
                if button(ui, "Edit", Look::Plain, vec2(0.0, 26.0)).clicked() { let x = s.sources()[at.unwrap()].clone(); self.edit(s, x); }
                if button(ui, "Up", Look::Plain, vec2(0.0, 26.0)).on_hover_text("Bring in front").clicked() { let i = at.unwrap(); if i > 0 { s.sources().swap(i, i - 1); self.dirty = true; } }
                if button(ui, "Down", Look::Plain, vec2(0.0, 26.0)).on_hover_text("Send behind").clicked() { let i = at.unwrap(); if i + 1 < s.sources().len() { s.sources().swap(i, i + 1); self.dirty = true; } }
                let ask = self.sel.is_some() && self.sure == self.sel.map(|x| (1, x));
                if button(ui, if ask { "Sure?" } else { "Remove" }, if ask { Look::Danger } else { Look::Plain }, vec2(0.0, 26.0)).clicked() { if ask { s.sources().remove(at.unwrap()); self.sel = None; self.sure = None; self.dirty = true; } else { self.sure = self.sel.map(|x| (1, x)); } }
            });
        });
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.add_enabled_ui(at.is_some(), |ui| for (n, p) in [("Fill", [0.0, 0.0, 1.0, 1.0]), ("Top left", [0.02, 0.03, 0.26, 0.28]), ("Top right", [0.72, 0.03, 0.26, 0.28]), ("Low left", [0.02, 0.69, 0.26, 0.28]), ("Low right", [0.72, 0.69, 0.26, 0.28])] {
                if ui.add(Button::new(RichText::new(n).size(12.0))).on_hover_text("Move the picked source here. You can also drag it in the picture.").clicked() { s.sources()[at.unwrap()].place = p; self.dirty = true; }
            });
        });
    }
    fn edit(&mut self, s: &mut Studio, x: Src) { s.find_monitors(); self.draft = Some(Draft { targets: s.targets(x.kind), src: x, new: false }); }
    fn mixer(&mut self, ui: &mut Ui, s: &mut Studio, st: &Status) {
        let own = s.own_sound().map(|n| format!("Only {n}"));
        for (i, name) in ["Desktop sound", "Microphone"].iter().enumerate() {
            let db = if i == 0 { st.desktop_db } else { st.mic_db };
            let a = if i == 0 { &mut s.cfg.desktop } else { &mut s.cfg.mic };
            ui.horizontal(|ui| {
                ui.label(RichText::new(*name).font(strong(13.5)));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if !a.on { ui.label(RichText::new("Off (turn on in Audio)").color(DIM)); return; }
                    if button(ui, if a.muted { "Muted" } else { "Mute" }, if a.muted { Look::Danger } else { Look::Plain }, vec2(72.0, 24.0)).clicked() { a.muted = !a.muted; self.dirty = true; }
                    ui.label(RichText::new(if let (0, Some(o)) = (i, &own) { o.clone() } else if a.muted || db < -60.0 { "quiet".into() } else { format!("{db:.0} dB") }).color(SOFT).size(12.5));
                });
            });
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 9.0), Sense::hover());
            cut(ui.painter(), r, INK, Stroke::NONE, 4.0);
            let k = if a.on && !a.muted { ((db + 60.0) / 60.0).clamp(0.0, 1.0) } else { 0.0 };
            for (x0, x1, c) in [(0.0, 0.66, BRAND), (0.66, 0.85, AMBER), (0.85, 1.0, ERR)] { if k > x0 { ui.painter().rect_filled(Rect::from_min_max(pos2(r.left() + r.width() * x0, r.top() + 1.5), pos2(r.left() + r.width() * k.min(x1), r.bottom() - 1.5)), 1.0, c); } }
            ui.spacing_mut().slider_width = ui.available_width() - 62.0;
            let mut v = a.volume * 100.0;
            if ui.add_enabled(a.on, Slider::new(&mut v, 0.0..=150.0).suffix("%").fixed_decimals(0)).changed() { a.volume = v / 100.0; s.apply(); }
            ui.add_space(8.0);
        }
        if ui.input(|i| i.pointer.any_released()) { s.save(); }
    }
    fn controls(&mut self, ui: &mut Ui, s: &mut Studio, st: &Status) {
        let w = ui.available_width();
        let half = vec2((w - 8.0) / 2.0, 30.0);
        ui.add_enabled_ui(!TESTING.load(Relaxed), |ui| {
            if button(ui, if st.stopping { "Saving..." } else if st.recording { "Stop recording" } else { "Start recording" }, if st.recording { Look::Danger } else { Look::Main }, vec2(w, 40.0)).clicked() { s.toggle_record(); }
            ui.horizontal(|ui| {
                ui.add_enabled_ui(st.recording && !st.stopping, |ui| if button(ui, if st.paused { "Resume" } else { "Pause" }, if st.paused { Look::Main } else { Look::Plain }, half).clicked() { s.toggle_pause(); });
                if button(ui, if st.live { "End stream" } else { "Go live" }, if st.live { Look::Danger } else { Look::Plain }, half).on_hover_text(format!("Streams to {}", SERVICES[s.cfg.service.min(3)].0)).clicked() { s.toggle_live(); }
            });
            ui.horizontal(|ui| {
                if button(ui, if st.replay { "Replay on" } else { "Replay off" }, if st.replay { Look::Picked } else { Look::Plain }, half).on_hover_text(format!("Keeps the last {} seconds ready, so you can save a moment after it happened.", s.cfg.replay_secs)).clicked() { s.toggle_replay(); }
                ui.add_enabled_ui(st.replay, |ui| if button(ui, "Save replay", Look::Plain, half).clicked() { s.save_replay(); });
            });
            ui.horizontal(|ui| {
                if button(ui, "Recordings", Look::Plain, half).on_hover_text("Open the folder with your recordings").clicked() { let _ = std::fs::create_dir_all(&s.cfg.folder); let _ = std::process::Command::new("explorer").arg(&s.cfg.folder).spawn(); }
                if button(ui, "Quality", Look::Plain, half).on_hover_text("Size, frame rate and bitrate").clicked() { self.page = 1; }
            });
            let open = win::preview_shown();
            if button(ui, if open { "Close preview window" } else { "Preview window" }, if open { Look::Picked } else { Look::Plain }, vec2(w, 30.0)).on_hover_text("Shows the live picture in its own window on top of everything. Recordings and streams cannot see that window.").clicked() {
                if open { win::preview_close(); } else if !win::preview_open(win::preview_at().or(s.cfg.preview)) { s.note = Some(("The preview window needs Windows 10 version 2004 or newer. On this PC it would show up in your recordings.".into(), true)); }
            }
        });
    }
    fn source_page(&mut self, ui: &mut Ui, s: &mut Studio, ctx: &Context) {
        let mut d = self.draft.take().unwrap();
        let (mut done, mut cancel) = (false, false);
        card(ui, if d.new { "Add a source" } else { "Edit source" }, |ui| {
            if d.new {
                ui.horizontal_wrapped(|ui| for k in Kind::ALL {
                    if button(ui, k.info().0, if d.src.kind == k { Look::Picked } else { Look::Plain }, vec2(0.0, 34.0)).clicked() && d.src.kind != k { d.src.kind = k; d.src.own_sound = k == Kind::App; d.src.target = String::new(); d.targets = s.targets(k); }
                });
            }
            say(ui, d.src.kind.info().1);
            ui.add_space(8.0);
            match d.src.kind {
                Kind::Area => {
                    row(ui, "Area", "Edges can also be fine-tuned here, in pixels on your desktop.", |ui| {
                        if button(ui, "Drag on the screen", Look::Main, Vec2::ZERO).clicked() {
                            ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
                            let (tx, c) = (self.tx.clone(), ctx.clone());
                            std::thread::spawn(move || { std::thread::sleep(std::time::Duration::from_millis(350)); let a = win::pick_area(); let _ = tx.send(Msg::Area(a)); c.request_repaint(); });
                        }
                        for (i, n) in ["x", "y", "width", "height"].iter().enumerate() { ui.label(RichText::new(*n).color(SOFT)); ui.add(DragValue::new(&mut d.src.area[i]).range(if i < 2 { -16000..=16000 } else { 32..=16000 })); }
                    });
                }
                Kind::Image => row(ui, "File", "PNG, JPG, GIF or BMP. PNG keeps see-through parts.", |ui| {
                    if button(ui, "Choose a picture", Look::Main, Vec2::ZERO).clicked() { let (tx, c) = (self.tx.clone(), ctx.clone()); std::thread::spawn(move || { if let Some(f) = rfd::FileDialog::new().add_filter("Pictures", &["png", "jpg", "jpeg", "gif", "bmp"]).pick_file() { let _ = tx.send(Msg::Image(f.to_string_lossy().into_owned())); c.request_repaint(); } }); }
                    ui.add(Label::new(&d.src.target).truncate());
                }),
                Kind::Text => row(ui, "Words", "", |ui| { ui.add(TextEdit::singleline(&mut d.src.target).desired_width(420.0)); }),
                k => row(ui, "Which one", if k == Kind::Game { "If a game stays black, start it first and pick it from the list, or use Whole screen instead." } else { "" }, |ui| {
                    if d.targets.is_empty() { ui.label(RichText::new(if k == Kind::Camera { "No camera is connected." } else { "Nothing found." }).color(AMBER)); }
                    else { if d.src.target.is_empty() { d.src.target = d.targets[0].1.clone(); } combo(ui, "target", &mut d.src.target, &d.targets, 420.0); }
                    if matches!(k, Kind::Window | Kind::App) && button(ui, "Click it on the screen", Look::Main, Vec2::ZERO).clicked() {
                        ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
                        let (tx, c) = (self.tx.clone(), ctx.clone());
                        std::thread::spawn(move || { std::thread::sleep(std::time::Duration::from_millis(350)); let w = win::pick_window(); let _ = tx.send(Msg::Window(w)); c.request_repaint(); });
                    }
                    if button(ui, "Refresh", Look::Plain, Vec2::ZERO).clicked() { s.find_monitors(); d.targets = s.targets(k); }
                }),
            }
            if matches!(d.src.kind, Kind::Screen | Kind::Area | Kind::Window | Kind::App | Kind::Game) { row(ui, "Mouse pointer", "", |ui| { ui.checkbox(&mut d.src.cursor, "Show it in the recording"); }); }
            if matches!(d.src.kind, Kind::Window | Kind::App) || d.src.kind == Kind::Game && d.src.target != "any" { row(ui, "Sound", "Leaves out music, chat and other programs. Your microphone is still recorded.", |ui| { ui.checkbox(&mut d.src.own_sound, "Only record this program's sound"); }); } else { d.src.own_sound = false; }
            row(ui, "Name", "", |ui| { ui.add(TextEdit::singleline(&mut d.src.name).hint_text(d.src.kind.info().0).desired_width(300.0)); });
            ui.horizontal(|ui| {
                let ok = d.src.kind == Kind::Area || !d.src.target.trim().is_empty();
                ui.add_enabled_ui(ok, |ui| done = button(ui, if d.new { "Add it" } else { "Save" }, Look::Main, vec2(110.0, 34.0)).clicked());
                cancel = button(ui, "Cancel", Look::Plain, vec2(90.0, 34.0)).clicked();
            });
            say(ui, "Films and shows from services such as Netflix record as a black picture. Their copy protection does that, not this app.");
        });
        if done {
            if d.src.name.trim().is_empty() { d.src.name = match d.src.kind { Kind::App => win::parts(&d.src.target).1.trim_end_matches(".exe").into(), Kind::Window => win::parts(&d.src.target).0.chars().take(40).collect(), k => k.info().0.into() }; }
            if d.src.kind == Kind::Area { win::frame_show(d.src.area); }
            if d.new { s.add(d.src.kind, &d.src.name, &d.src.target, d.src.area); let x = &mut s.sources()[0]; x.cursor = d.src.cursor; x.own_sound = d.src.own_sound; self.sel = Some(x.id); }
            else if let Some(x) = s.sources().iter_mut().find(|x| x.id == d.src.id) { *x = d.src.clone(); }
            self.dirty = true;
        }
        if !done && !cancel { self.draft = Some(d); }
    }
    fn video_page(&mut self, ui: &mut Ui, s: &mut Studio) {
        let busy = s.busy();
        if busy { ui.label(RichText::new("Stop recording, replay and streaming to change these.").color(AMBER)); }
        ui.add_enabled_ui(!busy, |ui| {
            let c = &mut s.cfg;
            let mut hit = false;
            card(ui, "Quick choices", |ui| {
                ui.horizontal_wrapped(|ui| for (n, w, h, f) in [("1080p 60", 1920, 1080, 60), ("1440p 60", 2560, 1440, 60), ("1440p 120", 2560, 1440, 120), ("1440p 165", 2560, 1440, 165), ("4K 60", 3840, 2160, 60)] {
                    let on = !c.match_source && (c.width, c.height, c.fps) == (w, h, f);
                    if button(ui, n, if on { Look::Picked } else { Look::Plain }, vec2(110.0, 34.0)).clicked() { c.match_source = false; c.width = w; c.height = h; c.fps = f; hit = true; }
                });
                say(ui, "Recording above your screen's own refresh rate repeats pictures. For real 165 fps, use a 165 Hz screen or a Game source running that fast.");
            });
            card(ui, "Size and speed", |ui| {
                row(ui, "Size", "", |ui| {
                    hit |= ui.checkbox(&mut c.match_source, "Same as the source").on_hover_text("Uses the exact size of your screen, window or area.").changed();
                    ui.add_enabled_ui(!c.match_source, |ui| { for (v, n) in [(&mut c.width, "wide"), (&mut c.height, "high")] { let r = ui.add(DragValue::new(v).range(128..=7680).update_while_editing(false)); hit |= r.lost_focus() || r.drag_stopped(); ui.label(RichText::new(n).color(SOFT)); } });
                });
                row(ui, "Frames per second", "", |ui| { hit |= pick(ui, &mut c.fps, &[(30, "30"), (60, "60"), (120, "120"), (144, "144"), (165, "165"), (240, "240")]); let r = ui.add(DragValue::new(&mut c.fps).range(1..=480).update_while_editing(false)); hit |= r.lost_focus() || r.drag_stopped(); });
            });
            let mut enc: Vec<(String, String)> = vec![(format!("Automatic ({})", s.e.encoders.first().map(|e| e.name.as_str()).unwrap_or("none")), "auto".into())];
            enc.extend(s.e.encoders.iter().map(|e| (e.name.clone(), e.id.clone())));
            card(ui, "Quality", |ui| {
                row(ui, "Encoder", "The part of your PC that makes the video. Only the ones that work here are listed.", |ui| { hit |= combo(ui, "enc", &mut c.encoder, &enc, 300.0); });
                row(ui, "Bitrate style", ["Every moment looks equally good. File size changes with the action.", "The same amount of data every second. Predictable file size.", "Aims for your bitrate and uses more in busy moments."][c.rate.min(2)], |ui| { hit |= pick(ui, &mut c.rate, &[(0, "Same quality"), (1, "Fixed bitrate"), (2, "Flexible bitrate")]); });
                if c.rate == 0 { row(ui, "Quality", "Lower number: sharper and bigger. 20 suits most games.", |ui| { let r = ui.add(Slider::new(&mut c.quality, 12..=34)); hit |= r.drag_stopped() || r.lost_focus(); ui.label(RichText::new(match c.quality { ..=16 => "Near perfect", 17..=21 => "Very sharp", 22..=26 => "Good", _ => "Small files" }).color(GOLD)); }); }
                else { row(ui, "Bitrate", &format!("About {} per hour. Try 50 to 80 for 1440p at 120 fps and up, or 4K at 60.", size(c.mbps as u64 * 450_000_000)), |ui| { let r = ui.add(Slider::new(&mut c.mbps, 2..=300).logarithmic(true).suffix(" Mbps")); hit |= r.drag_stopped() || r.lost_focus(); }); }
                row(ui, "Effort", "Best uses more of the encoder. Pick Balanced for high frame rates.", |ui| { hit |= pick(ui, &mut c.effort, &[(0, "Lightest"), (1, "Balanced"), (2, "Best")]); });
            });
            card(ui, "Files", |ui| {
                row(ui, "Folder", "", |ui| {
                    if button(ui, "Change", Look::Plain, Vec2::ZERO).clicked() { let (tx, x) = (self.tx.clone(), ui.ctx().clone()); std::thread::spawn(move || { if let Some(f) = rfd::FileDialog::new().pick_folder() { let _ = tx.send(Msg::Folder(f.to_string_lossy().into_owned())); x.request_repaint(); } }); }
                    ui.add(Label::new(&c.folder).truncate());
                });
                row(ui, "File type", "MP4 plays everywhere. MKV and MP4 both survive a crash or power cut.", |ui| { hit |= pick(ui, &mut c.format, &[("mp4".to_string(), "MP4"), ("mkv".to_string(), "MKV"), ("mov".to_string(), "MOV")]); });
                row(ui, "New file every", "There is no time limit. Splitting only makes long recordings easier to handle.", |ui| { hit |= pick(ui, &mut c.split_min, &[(0, "Never"), (15, "15 min"), (30, "30 min"), (60, "1 hour")]); });
                row(ui, "Replay length", "How far back Save replay reaches.", |ui| { hit |= pick(ui, &mut c.replay_secs, &[(15, "15 s"), (30, "30 s"), (60, "1 min"), (120, "2 min"), (300, "5 min")]); });
            });
            self.dirty |= hit;
        });
    }
    fn stream_page(&mut self, ui: &mut Ui, s: &mut Studio) {
        let busy = s.busy();
        if busy { ui.label(RichText::new("Stop recording, replay and streaming to change these.").color(AMBER)); }
        let shape = s.stream_shape();
        ui.add_enabled_ui(!busy, |ui| {
            let mut hit = false;
            card(ui, "Where to stream", |ui| {
                let c = &mut s.cfg;
                row(ui, "Service", SERVICES[c.service.min(3)].2, |ui| { hit |= pick(ui, &mut c.service, &[(0, "Twitch"), (1, "YouTube"), (2, "Kick"), (3, "Other server")]); });
                if SERVICES[c.service.min(3)].1.is_empty() { row(ui, "Stream address", "", |ui| { hit |= ui.add(TextEdit::singleline(&mut c.server).hint_text("rtmps://...").desired_width(460.0)).lost_focus(); }); }
                row(ui, "Stream key", "Keep this private: anyone with it can stream as you. It is stored scrambled so only your Windows account on this PC can read it.", |ui| {
                    let k = self.key.get_or_insert_with(|| win::unprotect(&c.key));
                    if ui.add(TextEdit::singleline(k).password(!self.show_key).desired_width(380.0)).lost_focus() { c.key = win::protect(k.trim()); hit = true; }
                    ui.checkbox(&mut self.show_key, "Show");
                });
            });
            let mut enc: Vec<(String, String)> = vec![("Automatic".into(), "auto".into())];
            enc.extend(s.e.encoders.iter().filter(|e| e.codec == "h264").map(|e| (e.name.clone(), e.id.clone())));
            card(ui, "Stream quality", |ui| {
                let c = &mut s.cfg;
                row(ui, "Bitrate", "Use at most three quarters of your upload speed.", |ui| { let r = ui.add(Slider::new(&mut c.stream_kbps, 1000..=51000).logarithmic(true).suffix(" kbps")); hit |= r.drag_stopped() || r.lost_focus(); });
                row(ui, "Size", &format!("Viewers get {} x {} at {} fps. Your recording keeps its own size and speed.", shape.0, shape.1, c.fps / shape.2), |ui| { hit |= pick(ui, &mut c.stream_height, &[(720, "720p"), (1080, "1080p"), (1440, "1440p"), (0, "Same as recording")]); });
                row(ui, "Encoder", "", |ui| { hit |= combo(ui, "senc", &mut c.stream_encoder, &enc, 300.0); });
            });
            self.dirty |= hit;
        });
    }
    fn audio_page(&mut self, ui: &mut Ui, s: &mut Studio, st: &Status) {
        if self.sounds.is_empty() || self.seen.elapsed().as_secs() > 5 { self.sounds = ["wasapi_output_capture", "wasapi_input_capture"].iter().map(|id| s.e.choices(id, "device_id")).collect(); self.seen = std::time::Instant::now(); }
        let mut hit = false;
        for (i, (n, about)) in [("Desktop sound", "Games, music and everything else you hear."), ("Microphone", "Your voice.")].iter().enumerate() {
            card(ui, n, |ui| {
                say(ui, about);
                let a = if i == 0 { &mut s.cfg.desktop } else { &mut s.cfg.mic };
                row(ui, "Record it", "", |ui| { let t = if a.on { "On" } else { "Off" }; hit |= ui.checkbox(&mut a.on, t).changed(); });
                ui.add_enabled_ui(a.on, |ui| {
                    row(ui, "Device", "", |ui| { hit |= combo(ui, n, &mut a.device, &self.sounds[i], 420.0); });
                    if i == 1 { row(ui, "Clean up", "Removes fans, keyboard and room noise.", |ui| { hit |= ui.checkbox(&mut a.clean, "Remove background noise").changed(); }); }
                });
                let db = if i == 0 { st.desktop_db } else { st.mic_db };
                row(ui, "Level now", "", |ui| { let (r, _) = ui.allocate_exact_size(vec2(420.0, 10.0), Sense::hover()); cut(ui.painter(), r, INK, Stroke::NONE, 4.0); ui.painter().rect_filled(Rect::from_min_size(r.min, vec2(r.width() * ((db + 60.0) / 60.0).clamp(0.0, 1.0), r.height())), 1.0, if db > -9.0 { ERR } else { AMBER }); });
            });
        }
        ui.add_enabled_ui(!s.busy(), |ui| card(ui, "In the file", |ui| {
            row(ui, "Sound quality", "", |ui| { hit |= pick(ui, &mut s.cfg.audio_kbps, &[(128, "128"), (192, "192"), (320, "320 kbps")]); });
            row(ui, "Separate tracks", "Adds desktop sound and microphone as their own tracks, for editing. Track 1 always has both.", |ui| { hit |= ui.checkbox(&mut s.cfg.separate_tracks, "Keep them separate too").changed(); });
        }));
        self.dirty |= hit;
    }
    fn keys_page(&mut self, ui: &mut Ui, s: &mut Studio) {
        let mut hit = false;
        let bad = win::failed_keys();
        card(ui, "Hotkeys", |ui| {
            say(ui, "These work everywhere, also inside games.");
            ui.add_space(4.0);
            for i in 0..4 {
                let k = &mut s.cfg.keys[i];
                row(ui, ACTIONS[i], if bad.contains(&i) { "Another program already uses this key. Pick a different one." } else { "" }, |ui| {
                    ComboBox::from_id_salt(("m", i)).width(130.0).selected_text(win::MODS[k.0.min(5)].0).show_ui(ui, |ui| for (j, m) in win::MODS.iter().enumerate() { hit |= ui.selectable_value(&mut k.0, j, m.0).changed(); });
                    ComboBox::from_id_salt(("k", i)).width(110.0).selected_text(key_name(k.1)).show_ui(ui, |ui| for v in [0].into_iter().chain(0x70..=0x7A).chain([0x2D, 0x24, 0x23, 0x21, 0x22, 0x13]).chain(0x41..=0x5A).chain(0x30..=0x39) { hit |= ui.selectable_value(&mut k.1, v, key_name(v)).changed(); });
                    if k.0 == 0 && matches!(k.1, 0x30..=0x5A) { ui.label(RichText::new("Add Ctrl or Alt, or this letter stops working for typing.").color(AMBER)); }
                });
            }
        });
        if hit { win::set_hotkeys(hotkeys(&s.cfg)); self.dirty = true; }
    }
    fn smooth_page(&mut self, ui: &mut Ui, s: &mut Studio) {
        let (app, on) = (s.app(), self.smooth.running.load(Relaxed));
        let dropped: Vec<_> = ui.ctx().input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
        if !dropped.is_empty() { self.smooth.add(&app, dropped); }
        let cards = self.smooth.cards.try_lock().ok().and_then(|c| c.clone());
        if cards.is_none() && !self.looked { self.looked = true; let (m, a) = (self.smooth.clone(), app.clone()); std::thread::spawn(move || { m.find_cards(&a); }); }
        let items = self.smooth.items.lock().unwrap().clone();
        let folder = if s.cfg.smooth.folder.is_empty() { std::path::Path::new(&s.cfg.folder).join("Smooth 60 fps") } else { s.cfg.smooth.folder.clone().into() };
        let waiting = items.iter().filter(|x| x.state == State::Waiting).count();
        let mut hit = false;
        card(ui, "Your videos", |ui| {
            ui.horizontal(|ui| {
                if button(ui, "Add videos", if items.is_empty() { Look::Main } else { Look::Plain }, vec2(130.0, 36.0)).clicked() {
                    let (tx, x) = (self.tx.clone(), ui.ctx().clone());
                    std::thread::spawn(move || if let Some(f) = rfd::FileDialog::new().set_title("Choose one or more videos").add_filter("Videos", &["mp4", "mkv", "mov", "avi", "webm", "m4v", "wmv", "flv", "ts", "m2ts", "mts", "mpg", "mpeg", "3gp", "vob", "ogv"]).add_filter("All files", &["*"]).pick_files() { let _ = tx.send(Msg::Videos(f)); x.request_repaint(); });
                }
                if on { if button(ui, "Stop", Look::Danger, vec2(150.0, 36.0)).clicked() { self.smooth.stop(); } }
                else if waiting > 0 && ui.add_enabled_ui(cards.is_some(), |ui| button(ui, if waiting > 1 { "Make them smooth" } else { "Make it smooth" }, Look::Main, vec2(150.0, 36.0))).inner.clicked() { self.smooth.start(&app, s.cfg.smooth.clone(), folder.clone()); }
                if items.is_empty() { say(ui, "Or drag them onto this window. Your original files are never changed."); }
                else if !on && button(ui, "Clear the list", Look::Plain, vec2(0.0, 36.0)).clicked() { self.smooth.items.lock().unwrap().clear(); }
            });
            if on { say(ui, "You can keep using the app. Games and recordings may run slower meanwhile."); }
            else if waiting > 0 && s.busy() { ui.label(RichText::new("You are recording or live. Making videos smooth now can cause missed frames there.").color(AMBER).size(13.0)); }
            for x in &items {
                ui.separator();
                ui.horizontal(|ui| {
                    ui.allocate_ui_with_layout(vec2((ui.available_width() - 190.0).max(200.0), 40.0), Layout::top_down(Align::Min), |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.add(Label::new(RichText::new(x.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()).font(strong(14.5))).truncate());
                        let (t, c) = match &x.state { State::Waiting => (x.about.clone(), SOFT), State::Working => (format!("{:.0}%  {}", x.part * 100.0, x.line), GOLD), State::Done(_) => (x.line.clone(), GOLD), State::Failed(e) => (e.clone(), ERR) };
                        ui.label(RichText::new(t).color(c).size(13.0));
                        if x.state == State::Working { let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 8.0), Sense::hover()); cut(ui.painter(), r, INK, Stroke::NONE, 4.0); ui.painter().rect_filled(Rect::from_min_size(r.min, vec2(r.width() * x.part, r.height())), 1.0, AMBER); }
                    });
                    match &x.state {
                        State::Done(p) => { if button(ui, "Play", Look::Plain, Vec2::ZERO).clicked() { win::open(p, false); } if button(ui, "Show file", Look::Plain, Vec2::ZERO).clicked() { win::open(p, true); } }
                        State::Working => {}
                        _ => if button(ui, "Remove", Look::Plain, Vec2::ZERO).clicked() { self.smooth.items.lock().unwrap().retain(|i| i.id != x.id); }
                    }
                });
            }
        });
        ui.add_enabled_ui(!on, |ui| {
            card(ui, "New video", |ui| {
                let c = &mut s.cfg.smooth;
                row(ui, "Size", "The picture keeps its shape. A bigger size is enlarged carefully, but it cannot add detail the video never had.", |ui| { hit |= pick(ui, &mut c.height, &[(0, "Same as the video"), (720, "720p"), (1080, "1080p"), (1440, "1440p"), (2160, "4K")]); });
                row(ui, "Save in", "", |ui| {
                    if button(ui, "Change", Look::Plain, Vec2::ZERO).clicked() { let (tx, x) = (self.tx.clone(), ui.ctx().clone()); std::thread::spawn(move || if let Some(f) = rfd::FileDialog::new().pick_folder() { let _ = tx.send(Msg::SmoothFolder(f.to_string_lossy().into_owned())); x.request_repaint(); }); }
                    ui.add(Label::new(folder.to_string_lossy()).truncate());
                });
            });
            card(ui, "Graphics cards", |ui| {
                let c = &mut s.cfg.smooth;
                match &cards {
                    None => { ui.horizontal(|ui| { ui.spinner(); ui.label("Looking for graphics cards..."); }); }
                    Some(v) if v.is_empty() => { ui.label(RichText::new("No graphics card that can do this was found. Update the graphics driver, then open the app again.").color(ERR)); }
                    Some(v) => {
                        let now = smooth::chosen(c, v);
                        if v.len() > 1 { row(ui, "Use", if c.several { "The cards share the work, and a faster card does more of it." } else { "The other cards stay free for games and recording." }, |ui| { hit |= pick(ui, &mut c.several, &[(false, "One card"), (true, "Several together")]); }); }
                        row(ui, if c.several && v.len() > 1 { "Cards" } else { "Card" }, "", |ui| { ui.vertical(|ui| for x in v {
                            let mut yes = now.contains(x);
                            let name = if x.built_in { format!("{}  (built in, slower)", x.name) } else { x.name.clone() };
                            if c.several && v.len() > 1 {
                                // The last one stays ticked: something has to do the work.
                                if ui.add_enabled(!(yes && now.len() == 1), Checkbox::new(&mut yes, name)).changed() { c.skip = v.iter().filter(|y| if *y == x { !yes } else { !now.contains(y) }).map(|y| y.name.clone()).collect(); hit = true; }
                            } else if ui.radio(yes, name).clicked() { c.card = x.name.clone(); hit = true; }
                        }); });
                    }
                }
            });
        });
        if hit { s.save(); }
    }
    fn test_page(&mut self, ui: &mut Ui, s: &mut Studio, arc: &Arc<Mutex<Studio>>) {
        let on = TESTING.load(Relaxed);
        card(ui, "What can this PC record?", |ui| {
            say(ui, "Records short moving clips at each size with your chosen encoder and effort, counts missed frames, then deletes the clips. Takes about half a minute. Leave the PC alone meanwhile.");
            ui.label(format!("Encoder: {}", s.encoder(&s.cfg.encoder, false).map(|e| e.name).unwrap_or("none".into())));
            ui.add_enabled_ui(!on && !s.busy(), |ui| if button(ui, if on { "Testing..." } else { "Start the test" }, Look::Main, vec2(160.0, 36.0)).clicked() {
                let a = arc.clone();
                std::thread::spawn(move || Studio::speed_test(&a, vec![(1920, 1080, 60), (1920, 1080, 120), (2560, 1440, 120), (2560, 1440, 165), (3840, 2160, 60)], 4));
            });
            for (t, k) in TEST_LINES.lock().unwrap().iter() { ui.label(RichText::new(t).font(strong(15.0)).color([GOLD, AMBER, ERR][*k as usize])); }
            if on { ui.horizontal(|ui| { ui.spinner(); ui.label("Working on the next one..."); }); }
            say(ui, "Too heavy? Set Effort to Lightest, or pick a lower size or frame rate on the Video tab. A running game also needs some of the graphics card.");
        });
        card(ui, "About", |ui| say(ui, &format!("Ratchet Recording Software {} by the DeadRAC project. Capture and streaming use the OBS engine {} (GPL v2). Smooth video uses RIFE and FFmpeg. Not made or endorsed by the OBS Project.", env!("CARGO_PKG_VERSION"), s.e.version)));
    }
}
