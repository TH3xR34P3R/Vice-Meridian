// Inspired by MandyFR/Leonida's AtomicChangeRing (GPL-3.0).
// Writers serialize under CHANGES. All accesses are sequentially consistent:
// a concurrent overwrite invalidates the stamp before either coordinate changes.
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};

const N: usize = 64;
pub(super) struct Recent([[AtomicU64; 3]; N]);

impl Recent {
    pub(super) const fn new() -> Self {
        Self([const { [const { AtomicU64::new(0) }; 3] }; N])
    }

    pub(super) fn publish(&self, id: u64, start: u64, end: u64) {
        let [tag, lo, hi] = &self.0[id as usize % N];
        tag.store(0, SeqCst);
        lo.store(start, SeqCst);
        hi.store(end, SeqCst);
        tag.store(id, SeqCst);
    }

    pub(super) fn get(&self, id: u64) -> Option<(u64, u64)> {
        let [tag, lo, hi] = &self.0[id as usize % N];
        if id == 0 || tag.load(SeqCst) != id { return None; }
        let range = (lo.load(SeqCst), hi.load(SeqCst));
        (tag.load(SeqCst) == id).then_some(range)
    }

    // Match the authoritative log's reverse order. Delay allocation until
    // every stamp has been verified, including gaps from multi-range writes.
    pub(super) fn changes(&self, after: u64, upto: u64) -> Option<Vec<(u64, u64)>> {
        if upto <= after || upto - after > 4 { return None; }
        let mut ranges = [(0, 0); 4];
        let n = (upto - after) as usize;
        for (i, range) in ranges[..n].iter_mut().enumerate() {
            *range = self.get(upto - i as u64)?;
        }
        Some(ranges[..n].to_vec())
    }

    pub(super) fn overlaps(&self, after: u64, upto: u64, start: u64, end: u64) -> Option<bool> {
        // Longer histories were faster to scan under the existing lock.
        if upto <= after || upto - after > 4 { return None; }
        for id in (after + 1..=upto).rev() {
            let (lo, hi) = self.get(id)?;
            if lo < end && start < hi { return Some(true); }
        }
        Some(false)
    }
}

#[test]
fn gaps_wrap_and_boundaries() {
    let r = Recent::new();
    r.publish(1, 10, 20);
    assert_eq!(r.overlaps(0, 1, 20, 22), Some(false));
    assert_eq!(r.overlaps(0, 1, 19, 22), Some(true));
    r.publish(3, 30, 40);
    assert_eq!(r.changes(0, 3), None);
    assert_eq!(r.overlaps(0, 3, 10, 20), None);
    r.publish(65, 50, 60);
    assert_eq!(r.get(1), None);
    assert_eq!(r.changes(0, 1), None);
    assert_eq!(r.get(65), Some((50, 60)));
    for id in 66..=69 { r.publish(id, id, id+1); }
    assert_eq!(r.changes(65, 69), Some(vec![(69,70),(68,69),(67,68),(66,67)]));
    assert_eq!(r.changes(64, 69), None);
    assert_eq!(r.overlaps(65, 69, 25, 30), Some(false));
    assert_eq!(r.overlaps(64, 69, 25, 30), None);
}

#[test]
fn concurrent_wrap_never_returns_mixed_coordinates() {
    let r = Recent::new();
    std::thread::scope(|scope| {
        scope.spawn(|| for id in 1..100_000 { r.publish(id, id, !id); });
        for id in 1..100_000 {
            if let Some(range) = r.get(id) { assert_eq!(range, (id, !id)); }
        }
    });
}
