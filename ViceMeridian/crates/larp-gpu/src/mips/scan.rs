//! Background texture heap scan pacing adapted from recompdev/tequila
//! dc9231d5, crates/larp-gpu/src/texheap.rs. Preserve the allocator's
//! existing page size so the refusal cursor stays valid across transitions.
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

pub(super) fn allowed(
    last: &AtomicU64,
    frame: u64,
    level: u32,
    budget: u64,
    headroom: u64,
    reserve: u64,
) -> bool {
    if level != 0 || budget <= 12 << 30 || headroom < reserve.saturating_mul(2) {
        return true;
    }
    // Count from an actual scan. A worker waking only on odd frames
    // must still progress. A new frame sequence resets the interval.
    last.fetch_update(Relaxed, Relaxed, |previous| {
        (previous == u64::MAX || frame < previous || frame - previous >= 2).then_some(frame)
    }).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skips_adjacent_frames_without_starving_coalesced_wakes() {
        let last = AtomicU64::new(u64::MAX);
        let scan = |frame| allowed(&last, frame, 0, 16 << 30, 200, 100);
        assert!(scan(1));
        assert!(!scan(1));
        assert!(!scan(2));
        assert!(scan(3));
        assert!(scan(7));
        assert!(scan(0));
    }

    #[test]
    fn pressure_and_small_budgets_bypass_the_interval() {
        let last = AtomicU64::new(10);
        assert!(allowed(&last, 11, 1, 16 << 30, 200, 100));
        assert!(allowed(&last, 11, 0, 16 << 30, 199, 100));
        assert!(allowed(&last, 11, 0, 12 << 30, 200, 100));
        assert!(allowed(&last, 11, 0, 0, 200, 100));
        assert_eq!(last.load(Relaxed), 10);
    }
}
