//! Processes added up into apps, and their icons (found on one worker thread, never in a frame).

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

use egui::{Align2, ColorImage, Context, Painter, Rect, TextureHandle, TextureOptions};
use lum_perf::{Proc, ProcMeta};
use lum_platform::apps::IconSource;

use crate::fonts::Weight;
use crate::theme::Tokens;

/// One app: every process with the same name, added up.
#[derive(Debug, Clone)]
pub struct App {
    pub meta: Arc<ProcMeta>,
    pub pid: u32,
    pub pids: Vec<u32>,
    pub cpu: f64,
    pub mem: u64,
    pub gpu: f64,
    pub vram: u64,
    pub disk: f64,
    pub threads: u64,
}

impl App {
    pub fn name(&self) -> &str {
        &self.meta.name
    }

    pub fn value(&self, key: &str) -> f64 {
        match key {
            "mem" => self.mem as f64,
            "gpu" => self.gpu,
            "vram" => self.vram as f64,
            "disk" => self.disk,
            _ => self.cpu,
        }
    }
}

/// A process's CPU the way Options → CPU % of an app says: of the whole CPU, or of one core.
pub fn proc_cpu(p: &Proc, per_core: bool, logical: usize) -> f64 {
    if per_core { p.cpu } else { p.cpu / logical.max(1) as f64 }
}

/// Processes with the same name added up into one app, in the order they first appear.
pub fn group_apps(procs: &[Proc], per_core: bool, logical: usize) -> Vec<App> {
    let mut order: Vec<App> = Vec::new();
    let mut index: HashMap<&str, usize> = HashMap::new();
    for p in procs {
        let i = *index.entry(p.meta.name.as_str()).or_insert_with(|| {
            order.push(App {
                meta: p.meta.clone(),
                pid: p.pid,
                pids: Vec::new(),
                cpu: 0.0,
                mem: 0,
                gpu: 0.0,
                vram: 0,
                disk: 0.0,
                threads: 0,
            });
            order.len() - 1
        });
        let a = &mut order[i];
        a.pids.push(p.pid);
        a.cpu += proc_cpu(p, per_core, logical);
        a.mem += p.mem;
        a.gpu = (a.gpu + p.gpu).min(100.0);
        a.vram += p.vram;
        a.disk += p.disk.unwrap_or(0.0);
        a.threads += u64::from(p.threads);
    }
    order
}

const ICON_PX: u16 = 36;

struct Ask {
    key: String,
    meta: Arc<ProcMeta>,
    pid: u32,
}

/// Program icons by program, looked up on one worker thread.
#[derive(Default)]
pub struct Icons {
    slots: HashMap<String, Option<TextureHandle>>,
    asks: Option<Sender<Ask>>,
    done: Option<Receiver<(String, Option<ColorImage>)>>,
}

impl std::fmt::Debug for Icons {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Icons").field("known", &self.slots.len()).finish()
    }
}

fn decode(source: IconSource) -> Option<ColorImage> {
    match source {
        IconSource::File(path) => {
            let image = image::open(path).ok()?;
            let px = u32::from(ICON_PX);
            let rgba = image.resize(px, px, image::imageops::FilterType::Triangle).to_rgba8();
            Some(ColorImage::from_rgba_unmultiplied(
                [rgba.width() as usize, rgba.height() as usize],
                rgba.as_raw(),
            ))
        }
        IconSource::Pixels { size, rgba } => {
            let size = size as usize;
            (rgba.len() == size * size * 4).then(|| ColorImage::from_rgba_unmultiplied([size, size], &rgba))
        }
    }
}

impl Icons {
    fn worker(&mut self, ctx: &Context) -> Option<&Sender<Ask>> {
        if self.asks.is_none() {
            let (ask_tx, ask_rx) = channel::<Ask>();
            let (done_tx, done_rx) = channel();
            let ctx = ctx.clone();
            let started = std::thread::Builder::new().name("process-icons".into()).spawn(move || {
                // ends when the module drops its sender
                while let Ok(ask) = ask_rx.recv() {
                    let m = &ask.meta;
                    let cmd0 = m.cmd.first().map_or("", String::as_str);
                    let image =
                        lum_platform::apps::process_icon(&m.name, &m.proc, &m.exe, cmd0, ask.pid, ICON_PX)
                            .and_then(decode);
                    if done_tx.send((ask.key, image)).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                }
            });
            if started.is_ok() {
                self.asks = Some(ask_tx);
                self.done = Some(done_rx);
            }
        }
        self.asks.as_ref()
    }

    /// The icon for a process, once found; `None` while looking and when it has none.
    pub fn get(&mut self, ctx: &Context, meta: &Arc<ProcMeta>, pid: u32) -> Option<TextureHandle> {
        if let Some(done) = &self.done {
            while let Ok((key, image)) = done.try_recv() {
                let texture =
                    image.map(|i| ctx.load_texture(format!("proc-icon:{key}"), i, TextureOptions::LINEAR));
                self.slots.insert(key, texture);
            }
        }
        let key = if meta.exe.is_empty() { meta.name.clone() } else { meta.exe.clone() };
        if let Some(slot) = self.slots.get(&key) {
            return slot.clone();
        }
        self.slots.insert(key.clone(), None);
        if let Some(asks) = self.worker(ctx) {
            let _ = asks.send(Ask { key, meta: meta.clone(), pid });
        }
        None
    }

    /// Stops the worker (the module stopped).
    pub fn clear(&mut self) {
        self.asks = None;
        self.done = None;
        self.slots.clear();
    }
}

/// An app's icon, or the first letter of its name in a circle while there is none.
pub fn draw_icon(
    painter: &Painter,
    rect: Rect,
    texture: Option<&TextureHandle>,
    name: &str,
    tokens: &Tokens,
) {
    match texture {
        Some(t) => {
            let uv = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
            painter.image(t.id(), rect, uv, egui::Color32::WHITE);
        }
        None => {
            painter.circle_filled(rect.center(), rect.width() / 2.0 - 0.5, tokens.p.primary_muted);
            let letter: String = name.chars().next().map_or("?".into(), |c| c.to_uppercase().collect());
            let font = tokens.font(rect.height() * 0.47, Weight::SemiBold, false);
            painter.text(rect.center(), Align2::CENTER_CENTER, letter, font, tokens.p.text_primary);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lum_perf::Priority;

    fn proc(pid: u32, name: &str, cpu: f64, mem: u64) -> Proc {
        Proc {
            pid,
            ppid: 1,
            meta: Arc::new(ProcMeta { name: name.into(), ..ProcMeta::default() }),
            cpu,
            mem,
            threads: 2,
            priority: Some(Priority::Normal),
            nice: Some(0),
            status: "sleeping",
            disk: Some(10.0),
            gpu: 60.0,
            vram: 5,
        }
    }

    #[test]
    fn groups_by_name() {
        let procs =
            vec![proc(1, "firefox", 80.0, 100), proc(2, "bash", 4.0, 5), proc(3, "firefox", 40.0, 50)];
        let apps = group_apps(&procs, false, 4);
        assert_eq!(apps.len(), 2);
        assert_eq!(apps[0].name(), "firefox");
        assert_eq!(apps[0].pids, [1, 3]);
        assert_eq!(apps[0].cpu, 30.0, "of the whole CPU: 120 % of one core over 4 cores");
        assert_eq!(apps[0].mem, 150);
        assert_eq!(apps[0].gpu, 100.0, "GPU is capped at 100 %");
        assert_eq!(group_apps(&procs, true, 4)[0].cpu, 120.0);
    }
}
