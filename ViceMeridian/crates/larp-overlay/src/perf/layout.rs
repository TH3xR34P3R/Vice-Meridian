use super::{Cpu, FrameGeneration, FrameWarp, Full, Lows, PerfView, Pipelines, Vram};
use crate::text::{self, Face, TextStyle};
use crate::{Pool, Rect, Size, count};

pub(super) const PAD: f32 = 16.0;
pub(super) const ROW: f32 = 19.0;
pub(super) const CAPTION: f32 = 6.0 + ROW;
pub(super) const LABEL: TextStyle = TextStyle::new(Face::Regular, 13.5);
pub(super) const VALUE: TextStyle = TextStyle::new(Face::SemiBold, 13.5);
pub(super) const TITLE: TextStyle = TextStyle::new(Face::Bold, 15.0);
pub(super) const COLUMN_GAP: f32 = 18.0;
pub(super) const POOL_LABEL_X: f32 = 15.0;
pub(super) const POOL_GAP: f32 = 4.0;

// Prefer two columns, but give long names such as "Ray Reconstruction"
// their own row. Reserve three digits so changing usage won't move rows.
pub(super) fn pool_rows(mut pools: &[Pool], width: f32) -> impl Iterator<Item = &[Pool]> {
    let column = (width - COLUMN_GAP) / 2.0;
    let available = column - POOL_LABEL_X - POOL_GAP - text::measure("100.0", VALUE);
    std::iter::from_fn(move || {
        if pools.is_empty() {
            return None;
        }
        let pair = pools.len() >= 2 && pools[..2].iter().all(|p| text::measure(&p.name, LABEL) <= available);
        let (row, rest) = pools.split_at(if pair { 2 } else { 1 });
        pools = rest;
        Some(row)
    })
}

pub(super) struct Layout<'a> {
    pub size: Size,
    pub blocks: Vec<(Rect, Block<'a>)>,
}

pub(super) enum Block<'a> {
    Header,
    Section(&'static str),
    Rate { displayed: f32, real: Option<f32> },
    Resolution(Option<([u32; 2], [u32; 2])>, Option<&'a FrameGeneration>),
    Graph(&'a PerfView),
    Lows(Lows),
    Limiter { heading: Vec<String>, tip: Vec<String>, urgent: bool },
    Meter { label: &'static str, value: String, fraction: Option<f32>, warn: bool },
    Line { label: &'static str, value: String, warn: bool },
    Memory(&'a Vram),
    Divider,
}

impl<'a> Layout<'a> {
    pub fn new(view: &'a PerfView) -> Self {
        let full = view.full.as_deref();
        let width = if full.is_some() { 316.0 } else { 280.0 };
        let mut layout = Self { size: Size::new(width, 0.0), blocks: Vec::with_capacity(20) };
        layout.push(12.0, ROW, Block::Header);
        let fg = view.frame_generation.as_ref();
        if let Some(displayed) = fg.map(|f| f.fps).or(view.fps) {
            layout.push(8.0, 40.0, Block::Rate { displayed, real: fg.and(view.fps) });
        }
        if view.render.is_some() || fg.is_some() {
            layout.push(9.0, ROW, Block::Resolution(view.render, fg));
        }
        if full.is_some() {
            if !view.frames_ms.is_empty() {
                layout.push(10.0, CAPTION + 80.0, Block::Graph(view));
            }
            if let Some(lows) = view.lows {
                layout.push(9.0, ROW * 2.0, Block::Lows(lows));
            }
        }
        if let Some(limit) = &view.limiter {
            let width = width - 2.0 * PAD;
            // The compact panel has no memory meters to explain a warning.
            let headline = limit.figure.as_ref().filter(|_| full.is_none())
                .map(|figure| format!("{}, {figure}", limit.headline));
            let heading = text::wrap(headline.as_deref().unwrap_or(&limit.headline), TITLE, width, 2);
            let tip = limit.tip.as_deref().filter(|s| !s.is_empty())
                .map(|s| wrap_tip(s, width)).unwrap_or_default();
            let height = 9.0 + ROW * (heading.len() + tip.len()) as f32 + 10.0;
            layout.push(10.0, height, Block::Limiter { heading, tip, urgent: limit.urgent });
        }
        if let Some(full) = full {
            layout.resources(full);
            if let Some(warp) = &full.frame_warp {
                layout.warp(warp);
            }
            layout.pipelines(full.pipelines);
            layout.hardware();
            layout.size.height += 14.0;
            if let Some(sample) = &full.renderer {
                layout.renderer(sample);
            }
        } else if view.frames_ms.is_empty() {
            layout.size.height += 12.0;
        } else {
            let gap = if view.limiter.is_some() { 0.0 } else { 10.0 };
            layout.push(gap, CAPTION + 38.0, Block::Graph(view));
        }
        layout
    }

    fn renderer(&mut self, s: &super::Renderer) {
        let mut side = Self { size: Size::new(294.0, 0.0), blocks: Vec::with_capacity(22) };
        let ms = |n: f64| format!("{n:.2} ms");
        side.push(12.0, ROW, Block::Section("Base frame averages"));
        side.line(7.0, "Frame time", ms(s.avg_ms), false);
        side.line(2.0, "Submit prep", ms(s.submit_ms), false);
        side.line(2.0, "CPU waiting for GPU", ms(s.wait_ms), false);
        side.line(2.0, "Draws", count(s.draws.round() as u64), false);
        side.line(2.0, "GPU copies", count(s.copies.round() as u64), false);
        side.line(2.0, "Barriers", count(s.barriers.round() as u64), false);
        side.line(2.0, "Prepared copies", format!("{:.2} MB", s.upload_mb), false);
        side.line(2.0, "Copied back", format!("{:.2} MB", s.readback_mb), false);
        side.push(13.0, ROW, Block::Section("Descriptors per frame"));
        side.line(7.0, "Selection", ms(s.selection_ms), false);
        side.line(2.0, "Publication", ms(s.publication_ms), false);
        side.line(2.0, "Worker wait", ms(s.tail_wait_ms), false);
        side.line(2.0, "Lock wait", ms(s.lock_ms), false);
        side.push(13.0, ROW, Block::Section("Memory"));
        side.line(7.0, "Mapped windows", format!("{} MiB", count(s.mapped_mib)), false);
        side.line(2.0, "Retained mips", format!("{} MiB", count(s.kept_mib)), false);
        side.line(2.0, "Mip read pool", s.pool_mib.map_or_else(|| "Busy".into(), |n| format!("{} MiB", count(n))), false);
        side.push(13.0, ROW, Block::Section("Last interval"));
        side.line(7.0, "Base frames", count(s.frames.into()), false);
        side.line(2.0, "Skipped draws", count(s.skipped), s.skipped > 0);
        let replay = s.replay.map_or_else(|| "Off".into(), |(hits, misses)| format!("{} / {}", count(hits), count(misses)));
        side.line(2.0, "Replay hits / misses", replay, false);
        let x = self.size.width;
        self.size.height = self.size.height.max(side.size.height + 14.0);
        self.size.width += side.size.width;
        self.blocks.push((Rect::new(x, 12.0, 1.0, self.size.height - 24.0), Block::Divider));
        self.blocks.extend(side.blocks.into_iter().map(|(mut r, block)| {
            r.x += x;
            (r, block)
        }));
    }

    fn push(&mut self, gap: f32, height: f32, block: Block<'a>) {
        let inset = match block {
            Block::Graph(_) | Block::Limiter { .. } => 0.0,
            _ => PAD,
        };
        let rect = Rect::new(inset, self.size.height + gap, self.size.width - 2.0 * inset, height);
        self.blocks.push((rect, block));
        self.size.height = rect.bottom();
    }

    fn line(&mut self, gap: f32, label: &'static str, value: String, warn: bool) {
        self.push(gap, ROW, Block::Line { label, value, warn });
    }

    fn meter(&mut self, label: &'static str, value: String, fraction: Option<f32>, warn: bool) {
        let gap = if matches!(self.blocks.last(), Some((_, Block::Meter { .. }))) { 3.0 } else { 11.0 };
        self.push(gap, ROW, Block::Meter { label, value, fraction, warn });
    }

    fn hardware(&mut self) {
        let mut gap=8.0;
        for (label,value) in hardware_rows() {
            let width=self.size.width-2.0*PAD-text::measure(label,LABEL)-12.0;
            for (index,line) in text::wrap(&value,VALUE,width,2).into_iter().enumerate() {
                self.line(gap,if index==0 {label} else {""},line,false);
                gap=1.0;
            }
        }
    }

    fn resources(&mut self, full: &'a Full) {
        if let Some(gpu) = full.gpu_percent {
            self.meter("GPU", percent(gpu), Some(gpu / 100.0), false);
        }
        if let Some(Cpu { own, pc, busiest_thread }) = full.cpu {
            self.meter("CPU", percent(own), Some(own / 100.0), own >= 90.0);
            self.meter("Whole PC", percent(pc), Some(pc / 100.0), pc >= 90.0);
            if let Some(thread) = busiest_thread {
                self.meter("Busiest thread", percent(thread), Some(thread / 100.0), thread >= 90.0);
            }
        }
        let ram = (full.ram_total > 0).then(|| full.ram as f32 / full.ram_total as f32);
        self.meter("RAM", format!("{:.1} GB", gb(full.ram)), ram, ram.is_some_and(|f| f >= 1.0));
        if let Some(mb) = full.copied_mb {
            self.line(3.0, "Copied per frame", format!("{mb:.1} MB"), false);
        }
        if let Some(vram) = &full.vram {
            let rows = pool_rows(&vram.pools, self.size.width - 2.0 * PAD).count() as f32;
            let legend = if rows > 0.0 { 8.0 + rows * (ROW + 1.0) - 1.0 } else { 0.0 };
            self.push(12.0, ROW + 6.0 + 8.0 + legend, Block::Memory(vram));
            if vram.budget > 0 && vram.target.is_some_and(|target| target > 0 && target != vram.budget) {
                self.line(4.0, "Windows budget", format!("{:.1} GB", gb(vram.budget)), vram.used > vram.budget);
            }
        }
        if let Some((used, budget)) = full.shared.filter(|&(used, _)| used > 0) {
            let value = if budget > 0 {
                format!("{:.1} of {:.1} GB", gb(used), gb(budget))
            } else {
                format!("{:.1} GB", gb(used))
            };
            self.line(4.0, "Shared memory", value, budget > 0 && used >= budget);
        }
    }

    fn warp(&mut self, warp: &FrameWarp) {
        match warp {
            FrameWarp::Note { text, problem } => {
                let width = self.size.width - 2.0 * PAD;
                if text::measure(text, VALUE) + text::measure("Reflex Frame Warp", LABEL) + 10.0 <= width {
                    self.line(9.0, "Reflex Frame Warp", text.clone(), *problem);
                } else {
                    self.line(9.0, "Reflex Frame Warp", String::new(), false);
                    for line in text::wrap(text, VALUE, width, 2) {
                        self.line(0.0, "", line, *problem);
                    }
                }
            }
            FrameWarp::Active { input_age_ms, gpu_ms, degrees } => {
                self.line(9.0, "Reflex Frame Warp", format!("{degrees:.1}°"), false);
                self.line(1.0, "Input age", format!("{input_age_ms:.1} ms"), false);
                self.line(1.0, "Warp GPU time", format!("{gpu_ms:.2} ms"), false);
            }
        }
    }

    fn pipelines(&mut self, p: Pipelines) {
        self.push(9.0, 1.0, Block::Divider);
        self.line(9.0, "Pipelines", format!("{} ready", count(p.ready)), false);
        if p.making > 0 || p.queued > 0 {
            self.line(1.0, "ETA", super::pipeline_eta(p.making.saturating_add(p.queued)), false);
            self.line(1.0, "In progress", format!("{} building, {} queued", count(p.making), count(p.queued)), false);
        }
    }
}

// Balance short, two-line advice like the launcher does.
fn wrap_tip(tip: &str, width: f32) -> Vec<String> {
    let lines = text::wrap(tip, LABEL, width, 3);
    if lines.len() != 2 {
        return lines;
    }
    let mut best = width;
    let mut split = None;
    for (i, _) in tip.match_indices(' ') {
        let left = text::measure(&tip[..i], LABEL);
        if left > width {
            break;
        }
        let longest = left.max(text::measure(&tip[i + 1..], LABEL));
        if longest < best {
            best = longest;
            split = Some(i);
        }
    }
    match split {
        Some(i) => vec![tip[..i].to_owned(), tip[i + 1..].to_owned()],
        None => lines,
    }
}

pub(super) fn gb(bytes: u64) -> f64 {
    bytes as f64 / (1u64 << 30) as f64
}

fn percent(value: f32) -> String {
    format!("{:.0}%", value.clamp(0.0, 100.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_legend_keeps_long_names_and_bar_order() {
        let pools = ["Streamed", "Textures", "Ray Reconstruction", "Frame generation", "Ray tracing", "Other"]
            .map(|name| Pool { name: name.into(), bytes: 1 << 30 });
        let width = 316.0 - 2.0 * PAD;
        let rows: Vec<_> = pool_rows(&pools, width).collect();
        assert_eq!(rows, [&pools[..2], &pools[2..3], &pools[3..4], &pools[4..]]);
        for row in rows {
            let column = if row.len() == 1 { width } else { (width - COLUMN_GAP) / 2.0 };
            for pool in row {
                let used = POOL_LABEL_X + text::measure(&pool.name, LABEL) + POOL_GAP + text::measure("100.0", VALUE);
                assert!(used <= column);
            }
        }
    }
}

type HardwareRows = Vec<(&'static str,String)>;

// Never query Windows volume information on the rendering thread.
fn hardware_rows() -> HardwareRows {
    use std::sync::{OnceLock,RwLock};
    static ROWS: OnceLock<RwLock<HardwareRows>>=OnceLock::new();
    let rows=ROWS.get_or_init(|| {
        let initial:HardwareRows=[("CPU","CPU"),("GPU","GPU"),("Driver","DRIVER"),("OS","OS"),
            ("System RAM","RAM"),("Memory","DIMMS"),("Core disk","CORE_DISK"),("Game disk","GAME_DISK")]
            .into_iter().filter_map(|(label,key)|{
                let v=std::env::var(format!("MERIDIAN_HW_{key}")).ok()?;
                (!v.is_empty() && !v.contains(['\\','/','\n','\r'])).then_some((label,v))
            }).collect();
        #[cfg(windows)]
        if !initial.is_empty() {
            let mut values=initial.clone();
            let _=std::thread::Builder::new().name("meridian-hardware".into()).spawn(move||loop{
                std::thread::sleep(std::time::Duration::from_secs(5));
                for (label,value) in &mut values { refresh_usage(label,value); }
                if let Some(lock)=ROWS.get() {
                    if let Ok(mut current)=lock.write() {*current=values.clone();}
                }
            });
        }
        RwLock::new(initial)
    });
    rows.try_read().map(|v|v.clone()).unwrap_or_default()
}

#[cfg(windows)]
fn refresh_usage(label:&str,value:&mut String) {
    #[repr(C)]
    #[derive(Default)]
    struct Memory {length:u32,load:u32,total:u64,available:u64,remaining:[u64;5]}
    #[link(name="kernel32")]
    unsafe extern "system" {
        fn GlobalMemoryStatusEx(m:*mut Memory)->i32;
        fn GetDiskFreeSpaceExW(root:*const u16,free:*mut u64,total:*mut u64,all:*mut u64)->i32;
    }
    if label=="System RAM" {
        let mut m=Memory{length:std::mem::size_of::<Memory>() as u32,..Memory::default()};
        // SAFETY: initialized MEMORYSTATUSEX of the required size.
        if unsafe{GlobalMemoryStatusEx(&mut m)}!=0 {
            *value=format!("{:.1} of {:.1} GiB",gb(m.total.saturating_sub(m.available)),gb(m.total));
        }
    } else if matches!(label,"Core disk"|"Game disk") {
        let Some((prefix,_))=value.split_once(" | ") else{return};
        let Some(letter)=prefix.as_bytes().first().filter(|b|b.is_ascii_alphabetic()) else{return};
        let root=[*letter as u16,58,92,0];
        let (mut free,mut total)=(0u64,0u64);
        // SAFETY: terminated local drive root and valid output pointers.
        if unsafe{GetDiskFreeSpaceExW(root.as_ptr(),&mut free,&mut total,std::ptr::null_mut())}!=0 {
            *value=format!("{prefix} | {:.0} of {:.0} GiB free",gb(free),gb(total));
        }
    }
}
