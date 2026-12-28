//! Local Windows policy for the 0.9.2 renderer. See LOCAL.md for provenance.
use std::sync::{
    LazyLock,
    atomic::{AtomicU64, Ordering::Relaxed},
};
use std::time::Instant;

#[derive(Default)]
struct Options {
    pace: bool,
    batch: bool,
    cooldown: bool,
    cap: u32,
    floor: u32,
}

static OPTIONS: LazyLock<Options> = LazyLock::new(|| {
    let file = std::env::current_exe()
        .ok()
        .map(|p| p.with_file_name("ViceMeridian.ini"))
        .and_then(|p| std::fs::read_to_string(p).ok())
        .unwrap_or_default();
    let opt = parse(&file);
    tracing::info!(
        pace = opt.pace,
        batch = opt.batch,
        cooldown = opt.cooldown,
        cap = opt.cap,
        floor = opt.floor,
        "local renderer r1"
    );
    opt
});

fn parse(file: &str) -> Options {
    let mut opt = Options::default();
    for line in file.lines() {
        let Some((key, value)) = line.trim_start_matches('\u{feff}').split_once('=') else {
            continue;
        };
        let value = value.trim().parse::<u32>().unwrap_or(0);
        match key.trim() {
            "pace" => opt.pace = value == 1,
            "batch" => opt.batch = value == 1,
            "cooldown" => opt.cooldown = value == 1,
            "shown_fps" if (12..=500).contains(&value) => opt.cap = value,
            "min_base" if (10..=120).contains(&value) => opt.floor = value,
            _ => {}
        }
    }
    opt
}

// One owner for an optional output target. Keep explicit Streamline limits
// and slower title requests. Never change the user's generator selection.
fn interval(cap: u32, floor: u32, generated: u32, title_us: u32) -> u32 {
    if cap == 0 || generated == 0 || generated > 3 {
        return 0;
    }
    let us = (1_000_000 * (generated + 1)).div_ceil(cap);
    if us <= title_us || us > 1_000_000 / floor.max(11) {
        0
    } else {
        us
    }
}

pub(crate) fn reflex(generated: u32, title_us: u32) -> u32 {
    interval(OPTIONS.cap, OPTIONS.floor, generated, title_us)
}

static START: LazyLock<Instant> = LazyLock::new(Instant::now);
static LAST: AtomicU64 = AtomicU64::new(0);
static TYPICAL: AtomicU64 = AtomicU64::new(0);
static UNTIL: AtomicU64 = AtomicU64::new(0);

fn sample(mean: u64, delta: u64) -> (u64, bool) {
    let slow = delta >= 100_000 || (mean != 0 && delta > mean * 3 / 2 + 2_000);
    let next = match delta {
        1_000..=150_000 if mean == 0 => delta,
        1_000..=150_000 => (mean * 31 + delta) / 32,
        _ => mean,
    };
    (next, slow)
}

pub(crate) fn present() {
    if !OPTIONS.cooldown {
        return;
    }
    let now = START.elapsed().as_micros() as u64 + 1;
    let last = LAST.fetch_max(now, Relaxed);
    if last == 0 || now <= last {
        return;
    }
    let (mean, slow) = sample(TYPICAL.load(Relaxed), now - last);
    TYPICAL.store(mean, Relaxed);
    if slow {
        UNTIL.fetch_max(now + 750_000, Relaxed);
    }
}

pub(crate) fn recovering() -> bool {
    OPTIONS.cooldown && START.elapsed().as_micros() < u128::from(UNTIL.load(Relaxed))
}

fn limit(stock: usize, explicit: bool, pace: bool, dlss: bool, recovering: bool) -> usize {
    if stock == 0 && !explicit && pace && dlss && !recovering {
        2
    } else {
        stock
    }
}

pub(crate) fn inflight(stock: usize, explicit: bool) -> usize {
    limit(
        stock,
        explicit,
        OPTIONS.pace,
        crate::dlssfg::running() == Some(crate::dlssfg::Generator::Dlss)
            && crate::dlssfg::generated_each() != 0
            && !crate::xefg::presents(),
        recovering(),
    )
}

// Only group a whole small sweep when it fits. A failed enqueue returns
// ownership to the caller for individual retries under the original rules.
pub(crate) fn group(n: usize) -> bool {
    (2..=16).contains(&n) && OPTIONS.batch
}

pub(crate) fn group_bytes<T>(items: &[T], size: &impl Fn(&T) -> u64) -> Option<u64> {
    items
        .iter()
        .try_fold(0u64, |sum, item| sum.checked_add(size(item)))
        .filter(|&n| n <= 16 << 20)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_defaults_and_limits() {
        let off = parse("pace=true\nshown_fps=600\nbatch=2");
        assert!(!off.pace && !off.batch && off.cap == 0);
        let on = parse("\u{feff}pace=1\r\nbatch=1\ncooldown=1\nshown_fps=42\nmin_base=12");
        assert!(on.pace && on.batch && on.cooldown);
        assert_eq!((on.cap, on.floor), (42, 12));
    }

    #[test]
    fn output_respects_floor_and_title() {
        assert_eq!(interval(40, 12, 2, 16667), 75000);
        assert_eq!(interval(40, 12, 1, 16667), 50000);
        assert_eq!(interval(30, 12, 2, 16667), 0);
        assert_eq!(interval(40, 12, 2, 80000), 0);
        assert_eq!(interval(0, 12, 2, 16667), 0);
        assert_eq!(interval(40, 12, 0, 16667), 0);
    }

    #[test]
    fn no_second_wait_or_override() {
        assert_eq!(limit(0, false, true, true, false), 2);
        assert_eq!(limit(0, true, true, true, false), 0);
        assert_eq!(limit(3, true, true, true, false), 3);
        assert_eq!(limit(0, false, true, true, true), 0);
        assert_eq!(limit(0, false, true, false, false), 0);
    }

    #[test]
    fn slow_frame_and_focus_gap() {
        assert_eq!(sample(0, 75000), (75000, false));
        assert!(sample(75000, 100000).1);
        assert!(sample(20000, 33000).1);
        assert_eq!(sample(75000, 3000000), (75000, true));
        assert!(!sample(75000, 77000).1);
    }

    #[test]
    fn bounded_groups() {
        assert_eq!(group_bytes(&[4, 8], &|x| *x), Some(12));
        assert_eq!(group_bytes(&[16 << 20, 1], &|x| *x), None);
        assert_eq!(group_bytes(&[u64::MAX, 1], &|x| *x), None);
    }
}
