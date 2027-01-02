//! Bounded scratch for the frame heap pass and the speculative buffer worker.
use std::time::{Duration, Instant};

/// The first prefix is already unique and sorted. Avoid comparison sorting
/// after many release/watch events, without allocating by arbitrary slot ID.
pub(crate) fn order(slots: &mut Vec<u32>, bits: &mut Vec<u64>, prefix: usize) {
    if slots.len() == prefix { return; }
    // Most passes already have an ordered bitset prefix. Merge small
    // release/watch tails in place instead of sorting that prefix again.
    if prefix >= 128 && slots.len() - prefix <= 128 {
        let mut scratch = [0u32; 128];
        let suffix = &mut scratch[..slots.len() - prefix];
        suffix.copy_from_slice(&slots[prefix..]);
        suffix.sort_unstable();
        let (mut left, mut right) = (prefix, suffix.len());
        while right > 0 {
            let dest = left + right - 1;
            if left > 0 && slots[left - 1] > suffix[right - 1] {
                left -= 1;
                slots[dest] = slots[left];
            } else {
                right -= 1;
                slots[dest] = suffix[right];
            }
        }
        slots.dedup();
        return;
    }
    if slots.len() >= 512 && slots.len() - prefix >= 64 {
        let (mut lo, mut hi) = (u32::MAX, 0);
        for &i in slots.iter() {
            lo = lo.min(i);
            hi = hi.max(i);
        }
        let words = ((hi - lo) / 64) as usize + 1;
        if words <= 16384 && words <= slots.len() {
            bits.resize(words, 0);
            for i in slots.drain(..) {
                let offset = i - lo;
                bits[(offset / 64) as usize] |= 1u64 << (offset % 64);
            }
            for (j, word) in bits.iter_mut().enumerate() {
                let mut mask = std::mem::take(word);
                while mask != 0 {
                    slots.push(lo + j as u32 * 64 + mask.trailing_zeros());
                    mask &= mask - 1;
                }
            }
            return;
        }
    }
    slots.sort_unstable();
    slots.dedup();
}

/// Workers only. No title data, descriptors or live resources are retained.
#[derive(Default)]
pub(crate) struct Backoff {
    entries: std::collections::HashMap<((u64, usize), u64), Instant>,
    sweep_after: Option<Instant>,
    pub skipped: u64,
}

impl Backoff {
    pub fn expire(&mut self, key: (u64, usize), bytes: u64, now: Instant) {
        if self.entries.len() >= 1024 && self.sweep_after.is_none_or(|t| now >= t) {
            self.sweep_after = Some(now + Duration::from_millis(250));
            self.entries.retain(|_, until| *until > now);
        }
        if self.entries.len() < 1024 {
            self.entries.insert((key, bytes), now + Duration::from_millis(750));
        }
    }

    pub fn cooling(&mut self, key: (u64, usize), bytes: u64, now: Instant) -> bool {
        if self.entries.get(&(key, bytes)).is_some_and(|until| *until > now) {
            self.skipped += 1;
            return true;
        }
        false
    }
}

/// LarpCity 64c1b7de, Olivia / SousaTrashBin. Primary_GatherVBuffer_WithFar
/// can loop forever on an empty TLAS. Preserve strict mode for unknown IDs.
pub(crate) fn skip_direct(hash: &str, force_all: bool) -> bool {
    force_all || hash.len() != 16 || !hash.bytes().all(|b| b.is_ascii_hexdigit())
        || hash.eq_ignore_ascii_case("3592426e3e9142d8")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ordered_prefix_and_small_tail() {
        for len in 1..=129 {
            let mut slots: Vec<u32> = (0..512).map(|n| n * 2).collect();
            slots.extend((0..len).map(|n| (n * 399) % 1189));
            let mut expected = slots.clone();
            expected.sort_unstable();
            expected.dedup();
            order(&mut slots, &mut Vec::new(), 512);
            assert_eq!(slots, expected);
        }
    }
    #[test]
    fn missing_direct_structure() {
        assert!(skip_direct("3592426e3e9142d8", false));
        assert!(skip_direct("3592426E3E9142D8", false));
        assert!(!skip_direct("0123456789abcdef", false));
        assert!(skip_direct("0123456789abcdef", true));
        assert!(skip_direct("unknown", false));
    }
    #[test]
    fn identical_to_sort_and_dedup_across_reused_passes() {
        let mut bits = Vec::new();
        for n in [0, 1, 511, 512, 65536, 1024, 8192] {
            for range in [1, 127, 16384, u32::MAX] {
                let mut slots: Vec<_> = (0..n as u32).map(|i| u32::MAX - i.wrapping_mul(7919) % range).collect();
                let mut expected = slots.clone();
                expected.sort_unstable();
                expected.dedup();
                order(&mut slots, &mut bits, 0);
                assert_eq!(slots, expected);
                assert!(bits.len() <= 16384 && bits.iter().all(|&v| v == 0));
            }
        }
    }
    #[test]
    fn admission_is_scoped_and_recovers() {
        let mut b = Backoff::default();
        let now = Instant::now();
        b.expire((1, 2), 32, now);
        assert!(b.cooling((1, 2), 32, now));
        assert!(!b.cooling((1, 3), 32, now));
        assert!(!b.cooling((1, 2), 64, now));
        assert!(!b.cooling((1, 2), 32, now + Duration::from_millis(750)));
        for i in 0..2048 { b.expire((i, 2), 32, now); }
        assert_eq!(b.entries.len(), 1024);
        b.expire((2048, 2), 32, now + Duration::from_secs(1));
        assert_eq!(b.entries.len(), 1);
    }
}
