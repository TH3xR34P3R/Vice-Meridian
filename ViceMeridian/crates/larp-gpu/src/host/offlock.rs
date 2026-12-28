//! Pre-lock preparation inspired by larp-more-better eb5ba056. Only the
//! detached recording is stable here. In-flight ranges, copy owners, shadow
//! contents and write-watch decisions are always sampled under the host lock.
use super::{HostList, IN_AIR_MIN, SubmitCopies};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Instant;

pub(super) fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    !cfg!(feature = "diagnostics")
        && *ON.get_or_init(|| std::env::var("LARP_HOST_OFFLOCK_PREP").is_ok_and(|v| v.trim() == "1"))
}

// Counts and timings are informational only. Never use them for ordering.
static STATS: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

pub(super) fn take() -> [u64; 4] {
    STATS.each_ref().map(|n| n.swap(0, Relaxed))
}

pub(super) struct Early {
    checking: bool,
    start: Instant,
    waiting: Instant,
}

impl Early {
    pub(super) fn locked(self, now: Instant) -> bool {
        STATS[0].fetch_add(1, Relaxed);
        STATS[2].fetch_add((self.waiting - self.start).as_nanos() as u64, Relaxed);
        STATS[3].fetch_add((now - self.waiting).as_nanos() as u64, Relaxed);
        self.checking
    }
}

pub(super) fn gather(runs: &[&HostList], copies: &mut SubmitCopies) -> Early {
    let start = Instant::now();
    // A hint only. The presence of any in-flight writes is the sole
    // submission-dependent input to gather. The actual ranges do not affect
    // the scan. Every deferred guard is released before taking submitted.
    let checking = IN_AIR_MIN.load(Relaxed) != usize::MAX;
    for (i, list) in runs.iter().enumerate() {
        copies.gather(i, &list.deferred().copies, checking);
    }
    Early { checking, start, waiting: Instant::now() }
}

/// Called only after snapshotting the line under the submission lock.
/// On a stale hint retain the authoritative ranges and rebuild the scan.
pub(super) fn accept(copies: &mut SubmitCopies, gathered: Option<bool>) -> bool {
    let Some(checking) = gathered else { return false };
    let actual = !copies.written.is_empty();
    if checking == actual {
        return true;
    }
    copies.clear_gathered();
    STATS[1].fetch_add(1, Relaxed);
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::{FastMap, Step, StepFrom, WHY_RUN, WHY_READ, blocked_by_steps};

    #[test]
    fn changing_flights_rebuild_only_the_scan_and_keep_the_locked_snapshot() {
        let steps = [Step::Fill(80, 12, 8, StepFrom::FillTable), Step::Run(Box::new(|| {}))];
        for hint in [true, false] {
            for written in [true, false] {
                let mut copies = SubmitCopies::default();
                copies.gather(0, &steps, hint);
                if written {
                    copies.written.push((16, 24));
                    copies.by_copy.push((1, 16, 24));
                }
                let ok = accept(&mut copies, Some(hint));
                assert_eq!(ok, hint == written);
                if !ok {
                    assert!(copies.items.is_empty() && !copies.has_run);
                    copies.gather(0, &steps, written);
                }
                assert_eq!(copies.has_run, written);
                assert_eq!(copies.written.len(), written as usize);
                assert_eq!(copies.by_copy.len(), written as usize);
                let check = |items: &[super::super::CardStep]| blocked_by_steps(&copies.written, &copies.by_copy, items, &FastMap::default());
                assert_eq!(check(&copies.items), written.then_some((WHY_RUN, None)));
                if written {
                    assert_eq!(check(&copies.items[..1]), Some((WHY_READ, Some(16))));
                }
            }
        }
    }
}
