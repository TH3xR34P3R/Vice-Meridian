//! Optional input-assembler work reduction. All slot numbers are absolute.

#[inline]
pub(super) fn enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("LARP_MERIDIAN_VERTEX_SLOTS").is_ok_and(|s| s.trim() == "1");
        if on {
            tracing::info!("Meridian: active vertex layout tracking enabled");
        }
        on
    })
}

#[inline]
pub(super) fn invalidate(recorded: u32, changed: u32, enabled: bool) -> bool {
    changed != 0 && (!enabled || recorded & changed != 0)
}

#[inline]
pub(super) fn limit(slots: u32, enabled: bool) -> usize {
    // Keep internal holes: the IA receives the original zero-based prefix.
    if enabled { (u32::BITS - slots.leading_zeros()) as usize } else { 32 }
}

pub(super) const SHORT: usize = 4;

#[inline]
pub(super) fn compact(limit: usize) -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    limit <= SHORT && *ON.get_or_init(|| {
        let on = std::env::var("LARP_VM_COMPACT_IA").is_ok_and(|v| v.trim() == "1");
        if on {
            tracing::info!("Meridian: compact vertex view staging enabled");
        }
        on
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_prefix_matches_the_full_bind_with_holes_and_missing_buffers() {
        fn bind<const N: usize>(layout: u32, ready: u32) -> Vec<u32> {
            let mut views = [0; N];
            let mut count = 0;
            for (i, view) in views.iter_mut().enumerate() {
                if layout & (1 << i) != 0 {
                    count = i + 1;
                    if ready & (1 << i) != 0 {
                        *view = count as u32;
                    }
                }
            }
            views[..count].to_vec()
        }
        for mask in 0..(1 << SHORT) {
            assert!(limit(mask, true) <= SHORT);
            assert!(!compact(limit(mask, false)));
            for ready in 0..(1 << SHORT) {
                assert_eq!(bind::<SHORT>(mask, ready), bind::<32>(mask, ready));
            }
        }
        for high in SHORT..32 {
            assert!(!compact(limit((1 << high) | 1, true)));
        }
    }

    #[test]
    fn unused_slot_writes_preserve_only_the_matching_layout() {
        let layout = 0x8000_0005;
        for change in [0, 2, 8, 0x7fff_fffa] {
            assert!(!invalidate(layout, change, true));
            assert_eq!(invalidate(layout, change, false), change != 0);
        }
        for change in [1, 4, 6, 0x8000_0000, u32::MAX] {
            assert!(invalidate(layout, change, true));
            assert!(invalidate(layout, change, false));
        }
    }

    #[test]
    fn bounded_walk_keeps_sparse_slots_and_zero_based_order() {
        for mask in [0, 1, 4, 0b100101, 0x8000_0000, 0xaaaa_5555, u32::MAX] {
            let walk = |on| (0..limit(mask, on)).filter(|i| mask & (1u32 << i) != 0).collect::<Vec<_>>();
            let full = walk(false);
            assert_eq!(walk(true), full);
            assert_eq!(limit(mask, true), full.last().map_or(0, |last| last + 1));
            assert_eq!(limit(mask, false), 32);
        }
    }
}
