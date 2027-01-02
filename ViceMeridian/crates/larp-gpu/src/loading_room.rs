//! Startup commit reserve and paired DXGI samples. No allocations on memory queries.
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::OnceLock;
use std::time::Instant;

const GIB: u64 = 1 << 30;
static START: OnceLock<Instant> = OnceLock::new();
static HOLD: AtomicBool = AtomicBool::new(false);
static SHARED_PEAK: AtomicU64 = AtomicU64::new(0);
static LOCAL_PEAK: AtomicU64 = AtomicU64::new(0);
static OVER: AtomicU64 = AtomicU64::new(0);

pub(crate) fn begin() { START.get_or_init(Instant::now); }

// Keep room for the title's large loading allocation. Hysteresis prevents
// cycles of refilling and dropping spares as Windows extends the page file.
fn reserve(previous: bool, elapsed: u64, free: Option<u64>) -> bool {
    elapsed < 600 && free.map_or(previous, |bytes| bytes < if previous { 9 * GIB } else { 8 * GIB })
}

pub(crate) fn tick(sample: Option<(u64, u64)>) -> bool {
    let previous = HOLD.load(Relaxed);
    let next = START.get().is_some_and(|t| reserve(previous, t.elapsed().as_secs(), sample.map(|s| s.0)));
    if next != previous {
        HOLD.store(next, Relaxed);
        tracing::info!(reserve = next, commit_free_mib = sample.map(|s| s.0 >> 20), "Meridian loading headroom");
    }
    next
}

pub(crate) fn holding() -> bool { HOLD.load(Relaxed) }

fn peak(cell: &AtomicU64, value: u64) {
    if value > cell.load(Relaxed) { cell.fetch_max(value, Relaxed); }
}

pub(crate) fn note(budget: u64, used: u64, shared: u64) {
    peak(&SHARED_PEAK, shared);
    peak(&LOCAL_PEAK, used);
    if budget != 0 { peak(&OVER, used.saturating_sub(budget)); }
}

fn advice(excess: u64, shared: u64) -> &'static str {
    if excess > 0 { "local VRAM exceeded the Windows budget" }
    else if shared > 1536 << 20 { "high shared GPU memory; check competing applications" }
    else { "no recorded VRAM overrun; inspect device and driver diagnostics" }
}

pub(crate) fn loss() {
    let shared = SHARED_PEAK.load(Relaxed);
    let excess = OVER.load(Relaxed);
    tracing::error!(local_peak_mib = LOCAL_PEAK.load(Relaxed) >> 20,
        shared_peak_mib = shared >> 20, peak_excess_mib = excess >> 20,
        hint = advice(excess, shared), "Meridian device loss history");
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reserve_releases_and_times_out() {
        assert!(reserve(false, 1, Some(7 * GIB)));
        assert!(!reserve(false, 1, Some(8 * GIB)));
        assert!(reserve(true, 9, Some(8 * GIB)));
        assert!(!reserve(true, 10, Some(9 * GIB)));
        assert!(reserve(true, 599, None));
        assert!(!reserve(true, 600, Some(GIB)));
    }
    #[test]
    fn compare_only_simultaneous_samples() {
        note(12*GIB, 11*GIB, 0);
        note(8*GIB, 7*GIB, 2*GIB);
        note(0, 9*GIB, 0);
        assert_eq!(OVER.load(Relaxed), 0);
        assert!(advice(0, 2*GIB).starts_with("high shared"));
        note(8*GIB, 9*GIB, 0);
        assert_eq!(OVER.load(Relaxed), GIB);
        assert!(advice(GIB, 2*GIB).starts_with("local"));
    }
}
