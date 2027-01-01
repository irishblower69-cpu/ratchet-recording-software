//! Test builds only (`--features drive`): `--drive=STEPS` works the window with a simulated mouse and saves pictures of it.
//! Steps, split by spaces: `X,Y` click, `drag:X,Y,X2,Y2`, `type:TEXT`, `wait:MS`, `shot:FILE`, `close`. Pixels as in the pictures.
use eframe::egui::*;
use std::time::{Duration, Instant};

pub struct Drive { steps: std::collections::VecDeque<String>, next: Instant, queue: std::collections::VecDeque<Event>, shot: Option<String>, k: f32 }
impl Drive {
    pub fn new() -> Option<Drive> {
        let a = std::env::args().find_map(|a| a.strip_prefix("--drive=").map(String::from))?;
        Some(Drive { steps: a.split(' ').map(String::from).collect(), next: Instant::now() + Duration::from_millis(1200), queue: Default::default(), shot: None, k: 1.0 })
    }
    pub fn input(&mut self, ctx: &Context, raw: &mut RawInput) {
        self.k = ctx.pixels_per_point();
        raw.events.retain(|e| !matches!(e, Event::PointerMoved(_) | Event::PointerGone | Event::PointerButton { .. } | Event::MouseMoved(_)));
        raw.focused = true;
        if let Some(e) = self.queue.pop_front() { raw.events.push(e); return; }
        if Instant::now() < self.next || self.shot.is_some() { return; }
        let Some(s) = self.steps.pop_front() else { return };
        self.next = Instant::now() + Duration::from_millis(250);
        let (kind, v) = s.split_once(':').unwrap_or(("click", &s));
        let n: Vec<f32> = v.split(',').filter_map(|x| x.parse::<f32>().ok()).map(|x| x / self.k).collect();
        let press = |p: Pos2, pressed| Event::PointerButton { pos: p, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        match kind {
            "wait" => self.next = Instant::now() + Duration::from_millis(v.parse().unwrap_or(500)),
            "drop" => raw.dropped_files.push(DroppedFile { path: Some(v.replace('|', " ").into()), ..Default::default() }),
            "type" => raw.events.push(Event::Text(v.replace('_', " "))),
            "shot" => { self.shot = Some(v.into()); ctx.send_viewport_cmd(ViewportCommand::Screenshot(Default::default())); }
            "drag" => { let (a, b) = (pos2(n[0], n[1]), pos2(n[2], n[3])); self.queue.extend([Event::PointerMoved(a), press(a, true)]); self.queue.extend((1..=8).map(|i| Event::PointerMoved(a + (b - a) * i as f32 / 8.0))); self.queue.push_back(press(b, false)); }
            _ if v == "close" => ctx.send_viewport_cmd(ViewportCommand::Close),
            _ => { let p = pos2(n[0], n[1]); self.queue.extend([Event::PointerMoved(p), press(p, true), press(p, false)]); }
        }
    }
    pub fn after(&mut self, ctx: &Context) {
        let img = ctx.input(|i| i.events.iter().find_map(|e| if let Event::Screenshot { image, .. } = e { Some(image.clone()) } else { None }));
        if let (Some(m), Some(f)) = (img, self.shot.clone()) { self.shot = None; let mut b = format!("P6 {} {} 255\n", m.size[0], m.size[1]).into_bytes(); for p in &m.pixels { b.extend([p.r(), p.g(), p.b()]); } let _ = std::fs::write(f, b); } 
        ctx.request_repaint();
    }
}
