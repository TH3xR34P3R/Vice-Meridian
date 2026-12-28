//! Optional parallel CPU preparation. Adapted for the local enhanced
//! barrier model from Bebrik229/VIctory-NVIDIA-Hybrid c6aa4cca. No worker
//! receives a borrowed title list, a recording lease, or a mutable layout.
use super::{CardFill, Declared, Host, ID3D12CommandList, PreludeWork, SubmissionTail};
use std::sync::{Arc, OnceLock};

fn enabled(key: &str) -> bool {
    std::env::var(key).is_ok_and(|s| s.trim() == "1")
}

pub(super) fn lean_submit() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| enabled("LARP_LEAN_SUBMIT"))
}

pub(super) fn sort_ranges<T: Ord>(ranges: &mut [T]) {
    if !lean_submit() || !ranges.is_sorted() {
        ranges.sort_unstable();
    }
}

type Ranges = Vec<(usize, usize)>;
type Work = (Arc<crate::shadow::Shadow>, usize, usize);

fn pack(mut ranges: Ranges) -> Ranges {
    sort_ranges(&mut ranges);
    ranges.dedup_by(|next, prev| {
        if next.0 > prev.1 {
            return false;
        }
        prev.1 = prev.1.max(next.1);
        true
    });
    ranges
}

// The worker pool can complete in any order. Retain the original shadow
// order, including empty entries, for the serial copy-back and completion.
fn pack_many(inputs: Vec<Ranges>) -> Vec<Ranges> {
    let out: Arc<Vec<OnceLock<Ranges>>> =
        Arc::new((0..inputs.len()).map(|_| OnceLock::new()).collect());
    let slots = out.clone();
    crate::shadow::wide_for_each(
        inputs.into_iter().enumerate().collect(),
        move |(index, ranges): (usize, Ranges)| {
            slots[index]
                .set(pack(ranges))
                .expect("a range set was packed twice");
        },
    );
    // A worker may still hold the completed task after the join.
    match Arc::try_unwrap(out) {
        Ok(slots) => slots
            .into_iter()
            .map(|v| v.into_inner().expect("unpacked range set"))
            .collect(),
        Err(slots) => slots
            .iter()
            .map(|v| v.get().expect("unpacked range set").clone())
            .collect(),
    }
}

pub(super) fn pack_back(back: &[Declared]) -> Vec<Work> {
    static PACK: OnceLock<bool> = OnceLock::new();
    let mut work = Vec::new();
    let mut add = |(shadow, _): &Declared, spans: Ranges| {
        work.extend(
            spans
                .into_iter()
                .map(|(from, to)| (shadow.clone(), from, to)),
        );
    };
    if back.len() >= 4 && *PACK.get_or_init(|| enabled("LARP_MT_PACK")) {
        let pending: Vec<_> = back.iter().filter(|(s, _)| !s.carded()).collect();
        if pending.len() >= 4 && pending.iter().map(|v| v.1.len()).sum::<usize>() >= 512 {
            static FIRST: std::sync::Once = std::sync::Once::new();
            FIRST.call_once(|| tracing::info!("LARP_MT_PACK: first pooled copy-back range batch"));
            let inputs = pending.iter().map(|v| v.1.clone()).collect();
            for (owner, ranges) in pending.into_iter().zip(pack_many(inputs)) {
                add(owner, ranges);
            }
            return work;
        }
        for owner in pending {
            add(owner, pack(owner.1.clone()));
        }
    } else {
        // Keep R1.5's serial path and allocation strategy when packing is off.
        for (shadow, declared) in back {
            if shadow.carded() {
                continue;
            }
            let mut sorted = declared.clone();
            sort_ranges(&mut sorted);
            let mut spans: Ranges = Vec::new();
            for (from, to) in sorted {
                match spans.last_mut() {
                    Some(last) if from <= last.1 => last.1 = last.1.max(to),
                    _ => spans.push((from, to)),
                }
            }
            work.extend(
                spans
                    .into_iter()
                    .map(|(from, to)| (shadow.clone(), from, to)),
            );
        }
    }
    work
}

type Barriers = Vec<crate::barriers::Batch>;

pub(super) struct Preludes {
    enabled: bool,
    pending: Vec<(usize, Barriers)>,
}

impl Preludes {
    pub(super) fn new(independent: bool, runs: usize) -> Self {
        static ON: OnceLock<bool> = OnceLock::new();
        let enabled = independent
            && runs >= 4
            && *ON.get_or_init(|| enabled("LARP_PARALLEL_PRELUDES"))
            && !cfg!(feature = "diagnostics")
            && !larp_tracy::ON
            && !crate::cardzones::times();
        Self {
            enabled,
            pending: Vec::new(),
        }
    }

    // Only an entire standalone, pure barrier recording can be deferred.
    // The submitter still publishes all layout changes in title order.
    pub(super) fn defer(
        &mut self,
        work: &mut Vec<PreludeWork<CardFill>>,
        lists: &mut Vec<Option<ID3D12CommandList>>,
    ) -> bool {
        if !self.enabled || !matches!(work.as_slice(), [PreludeWork::TitleBarriers(_)]) {
            return false;
        }
        let Some(PreludeWork::TitleBarriers(batches)) = work.pop() else {
            unreachable!()
        };
        self.pending.push((lists.len(), batches));
        lists.push(None);
        true
    }

    pub(super) fn finish(
        self,
        host: &Host,
        queue: usize,
        number: u64,
        lists: &mut [Option<ID3D12CommandList>],
    ) {
        if self.pending.is_empty() {
            return;
        }
        let compute = queue == crate::queues::COMPUTE && crate::queues::async_compute();
        let mut done = Vec::with_capacity(1);
        let mut pending = self.pending.into_iter();
        // Bound simultaneously open command allocators even in huge submissions.
        while !pending.as_slice().is_empty() {
            let mut jobs = Vec::new();
            let mut leases = Vec::new();
            for (at, batches) in pending.by_ref().take(8) {
                let Some(small) = host.small_list_for(compute) else {
                    super::fail(format_args!("no host list for standalone barriers"));
                };
                jobs.push((small.1.clone(), batches));
                leases.push((at, small));
            }
            // Each worker has sole use of a distinct native list until joined.
            // The submitter holds its allocator lease and closes it afterwards.
            let record = |(list, batches)| {
                Host::record_prelude(&list, &mut vec![PreludeWork::TitleBarriers(batches)], None);
            };
            if jobs.len() >= 4 && jobs.iter().map(|(_, b)| b.len()).sum::<usize>() >= 16 {
                static FIRST: std::sync::Once = std::sync::Once::new();
                FIRST.call_once(|| {
                    tracing::info!("LARP_PARALLEL_PRELUDES: first pooled barrier batch")
                });
                crate::shadow::wide_for_each(jobs, record);
            } else {
                jobs.into_iter().for_each(record);
            }
            for (at, small) in leases {
                SubmissionTail::Prelude(compute, small).close(number, &mut done);
                lists[at] = done.pop().expect("standalone barrier list");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packed_ranges_keep_gaps_and_shadow_order() {
        let cases = vec![
            vec![(8, 13), (3, 5), (1, 3), (2, 4)],
            vec![],
            vec![(7, 8)],
            vec![(9, 10), (1, 8)],
        ];
        let expected = vec![
            vec![(1, 5), (8, 13)],
            vec![],
            vec![(7, 8)],
            vec![(1, 8), (9, 10)],
        ];
        assert_eq!(pack_many(cases), expected);
    }

    #[test]
    fn standalone_barriers_reserve_their_slots_without_moving_syncs() {
        let mut plan = Preludes {
            enabled: true,
            pending: Vec::new(),
        };
        let mut lists = vec![None];
        let mut work = vec![PreludeWork::Sync, PreludeWork::TitleBarriers(Vec::new())];
        assert!(!plan.defer(&mut work, &mut lists));
        assert_eq!(work.len(), 2);
        work.remove(0);
        assert!(plan.defer(&mut work, &mut lists));
        assert_eq!(plan.pending[0].0, 1);
        assert!(work.is_empty());
        assert_eq!(lists.len(), 2);
    }
}
