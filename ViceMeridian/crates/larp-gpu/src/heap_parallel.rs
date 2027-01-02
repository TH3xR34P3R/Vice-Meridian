//! Parallel descriptor pass inspired by DarlingLucia. Only the per-slot
//! mirror work may run concurrently. Publish Picks and spans in original order.
use crate::descriptor::{
    Heap,
    host::{HostHeap, Mirrored},
};
use std::sync::{
    Arc, OnceLock,
    atomic::{AtomicU64, Ordering::Relaxed},
    mpsc,
};

type Entry = (Mirrored, Option<u32>, bool);
// The thread-local Found::Kept holds an Rc. Convert it to an owning Arc
// before returning the exact buffer seen by the worker, never look it up again.
enum Transfer {
    Held,
    Resolved(Option<crate::descriptor::View>),
    Buffer(
        crate::descriptor::View,
        Arc<crate::shadow::Shadow>,
        u64,
        u64,
    ),
}

impl Transfer {
    fn pack((m, index, remade): Entry) -> (Self, Option<u32>, bool) {
        let value = match m {
            Mirrored::Held => Self::Held,
            Mirrored::Resolved(v) => Self::Resolved(v),
            Mirrored::Buffer(v, (copy, at, len)) => Self::Buffer(v, copy.shared(), at, len),
        };
        (value, index, remade)
    }
    fn unpack((m, index, remade): (Self, Option<u32>, bool)) -> Entry {
        let value = match m {
            Self::Held => Mirrored::Held,
            Self::Resolved(v) => Mirrored::Resolved(v),
            Self::Buffer(v, copy, at, len) => {
                Mirrored::Buffer(v, (crate::shadow::Found::Shared(copy), at, len))
            }
        };
        (value, index, remade)
    }
}

type Job = Box<dyn FnOnce() + Send>;
static RUNS: AtomicU64 = AtomicU64::new(0);
static SLOTS: AtomicU64 = AtomicU64::new(0);
static ELAPSED: AtomicU64 = AtomicU64::new(0);

pub(crate) fn take() -> [u64; 3] {
    [&RUNS, &SLOTS, &ELAPSED].map(|a| a.swap(0, Relaxed))
}

// Avoid entering the shared copy worker queue under HEAP_PICKS. Its
// cooperative wait can execute unrelated work on the submitting thread.
fn worker() -> Option<&'static mpsc::SyncSender<Job>> {
    static WORKER: OnceLock<Option<mpsc::SyncSender<Job>>> = OnceLock::new();
    WORKER
        .get_or_init(|| {
            if larp_core::processors().map_or(true, |n| n.get() < 4) {
                return None;
            }
            let (tx, rx) = mpsc::sync_channel::<Job>(1);
            std::thread::Builder::new()
                .name("descriptor-pass".into())
                .spawn(move || {
                    for job in rx {
                        job();
                    }
                })
                .ok()?;
            Some(tx)
        })
        .as_ref()
}

fn eligible(slots: &[u32]) -> bool {
    // Bound retained views during initial full heaps. Diagnostic sweeps
    // can append unsorted duplicates and must keep serial observation.
    (192..=8192).contains(&slots.len()) && slots.windows(2).all(|p| p[0] < p[1])
}

fn pair<T: Send + 'static>(
    tx: &mpsc::SyncSender<Job>,
    first: impl FnOnce() -> Vec<T>,
    second: impl FnOnce() -> Vec<T> + Send + 'static,
) -> Option<Vec<T>> {
    let (out, result) = mpsc::sync_channel(1);
    tx.try_send(Box::new(move || {
        let _ = out.send(std::panic::catch_unwind(std::panic::AssertUnwindSafe(
            second,
        )));
    }))
    .ok()?;
    // Do not return ownership of the pass or its title memory before join,
    // even if one side unwinds. Never retry a partially published pass.
    let left = std::panic::catch_unwind(std::panic::AssertUnwindSafe(first));
    let right = result.recv().expect("descriptor helper stopped");
    let mut values = left.unwrap_or_else(|e| std::panic::resume_unwind(e));
    values.extend(right.unwrap_or_else(|e| std::panic::resume_unwind(e)));
    Some(values)
}

// Dynamic distribution only for substantial passes. Helpers own no slot
// indices after the join. Consecutive slots in a chunk preserve locality.
const CHUNK: usize = 64;
static DYNAMIC: AtomicU64 = AtomicU64::new(0);
static LANES: AtomicU64 = AtomicU64::new(0);
static JOIN_US: AtomicU64 = AtomicU64::new(0);
pub(crate) fn distribution() -> [u64; 3] {
    [&DYNAMIC, &LANES, &JOIN_US].map(|a| a.swap(0, Relaxed))
}

fn extra_worker() -> Option<&'static mpsc::SyncSender<Job>> {
    static EXTRA: OnceLock<Option<mpsc::SyncSender<Job>>> = OnceLock::new();
    EXTRA
        .get_or_init(|| {
            if larp_core::processors().map_or(true, |n| n.get() < 12) {
                return None;
            }
            let (tx, rx) = mpsc::sync_channel::<Job>(1);
            std::thread::Builder::new()
                .name("descriptor-pass-2".into())
                .spawn(move || {
                    for job in rx {
                        job();
                    }
                })
                .ok()?;
            Some(tx)
        })
        .as_ref()
}

fn distribute<T, F>(len: usize, workers: &[&mpsc::SyncSender<Job>], compute: F) -> Vec<Vec<T>>
where
    T: Send + 'static,
    F: Fn(usize) -> T + Send + Sync + 'static,
{
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::sync::atomic::AtomicUsize;
    let next = AtomicUsize::new(0);
    let mut ordered: Vec<Vec<T>> = (0..len.div_ceil(CHUNK)).map(|_| Vec::new()).collect();
    let work = Arc::new(move || {
        catch_unwind(AssertUnwindSafe(|| {
            let mut blocks = Vec::new();
            loop {
                let from = next.fetch_add(CHUNK, Relaxed);
                if from >= len {
                    break;
                }
                let to = (from + CHUNK).min(len);
                blocks.push((from / CHUNK, (from..to).map(&compute).collect::<Vec<T>>()));
            }
            blocks
        }))
    });
    let (tx, rx) = mpsc::sync_channel(workers.len());
    let mut launched = 0;
    for worker in workers {
        let run = Arc::clone(&work);
        let result = tx.clone();
        // Failure queues no work. Other lanes take the unclaimed chunks.
        if worker
            .try_send(Box::new(move || {
                let blocks = run();
                drop(run);
                let _ = result.send(blocks);
            }))
            .is_ok()
        {
            launched += 1;
        }
    }
    drop(tx);
    let local = work();
    let join = std::time::Instant::now();
    // Collect all helper results before propagating a panic or releasing
    // the title memory. Never retry a pass that may have published slots.
    let results: Vec<_> = rx.into_iter().collect();
    JOIN_US.fetch_add(join.elapsed().as_micros() as u64, Relaxed);
    assert_eq!(results.len(), launched);
    let mut active = 0;
    for result in std::iter::once(local).chain(results) {
        let blocks = result.unwrap_or_else(|e| std::panic::resume_unwind(e));
        if !blocks.is_empty() {
            active += 1;
        }
        for (index, block) in blocks {
            ordered[index] = block;
        }
    }
    LANES.fetch_add(active, Relaxed);
    DYNAMIC.fetch_add(1, Relaxed);
    ordered
}

// A second half of a fixed split can be consumed lazily. The caller
// mirrors and publishes its slots in order, avoiding an intermediate copy
// for the first half. Only the caller ever updates Picks.
struct Tail<T> {
    pending: Option<mpsc::Receiver<std::thread::Result<Vec<T>>>>,
    values: std::vec::IntoIter<T>,
}

impl<T: Send + 'static> Tail<T> {
    fn start(
        tx: &mpsc::SyncSender<Job>,
        run: impl FnOnce() -> Vec<T> + Send + 'static,
    ) -> Option<Self> {
        let (send, pending) = mpsc::sync_channel(1);
        tx.try_send(Box::new(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(run));
            let _ = send.send(result);
        }))
        .ok()?;
        Some(Self {
            pending: Some(pending),
            values: Vec::new().into_iter(),
        })
    }
}

impl<T> Iterator for Tail<T> {
    type Item = T;
    fn next(&mut self) -> Option<T> {
        if let Some(rx) = self.pending.take() {
            let start = std::time::Instant::now();
            let values = rx.recv().expect("descriptor helper stopped");
            TAIL_WAIT.fetch_add(start.elapsed().as_micros() as u64, Relaxed);
            self.values = values
                .unwrap_or_else(|e| std::panic::resume_unwind(e))
                .into_iter();
        }
        self.values.next()
    }
}

impl<T> Drop for Tail<T> {
    fn drop(&mut self) {
        // Never release the pass, title memory or slot ownership mid-job,
        // including on early return or panic on the recording thread.
        if let Some(rx) = self.pending.take() {
            let result = rx.recv();
            if !std::thread::panicking() {
                result
                    .expect("descriptor helper stopped")
                    .unwrap_or_else(|e| std::panic::resume_unwind(e));
            }
        }
    }
}

static OVERLAPPED: AtomicU64 = AtomicU64::new(0);
static TAIL_WAIT: AtomicU64 = AtomicU64::new(0);
static TAIL_WORK: AtomicU64 = AtomicU64::new(0);

pub(crate) fn take_overlap() -> [u64; 3] {
    [&OVERLAPPED, &TAIL_WAIT, &TAIL_WORK].map(|v| v.swap(0, Relaxed))
}

fn enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    !cfg!(feature = "diagnostics")
        && *ENABLED.get_or_init(|| std::env::var("LARP_PARALLEL_HEAP_PASS").as_deref() == Ok("1"))
}

fn balanced() -> bool {
    static BALANCE: OnceLock<bool> = OnceLock::new();
    *BALANCE.get_or_init(|| std::env::var("LARP_VM_HEAP_BALANCE").as_deref() == Ok("1"))
}

fn adaptive() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("LARP_VM_ADAPTIVE_WORKERS").as_deref() == Ok("1"))
}

// Keep the small-pass split. For a busy heap the recording thread has
// publication work as well, so leave it one share and distribute the
// remaining two among the existing persistent workers. Never submit to
// the primary worker from inside its own job.
fn tail_helper(len: usize, enabled: bool) -> Option<&'static mpsc::SyncSender<Job>> {
    if enabled && len >= 8 * CHUNK {
        extra_worker()
    } else {
        None
    }
}

fn resolve_tail<T, F>(len: usize, extra: Option<&mpsc::SyncSender<Job>>, compute: F) -> Vec<T>
where
    T: Send + 'static,
    F: Fn(usize) -> T + Send + Sync + 'static,
{
    if let Some(helper) = extra {
        let blocks = distribute(len, &[helper], compute);
        let mut result = Vec::with_capacity(len);
        for block in blocks {
            result.extend(block);
        }
        result
    } else {
        (0..len).map(compute).collect()
    }
}

// Workers can finish out of order. Only the recording thread publishes,
// and it must own every completed mirror exactly once. One pass is bounded
// by eligible() to 8192 slots. Sends never wait for the recording thread,
// including while an early return is joining workers under HEAP_PICKS.
type Claim<T> = Arc<dyn Fn() -> Option<(usize, Vec<T>)> + Send + Sync>;
static ASSISTED: AtomicU64 = AtomicU64::new(0);
pub(crate) fn take_assisted() -> u64 { ASSISTED.swap(0, Relaxed) }

struct OrderedTail<T> {
    assist: Option<Claim<T>>,
    join: Tail<()>,
    rx: mpsc::Receiver<(usize, Vec<T>)>,
    pending: Vec<Option<Vec<T>>>,
    next_block: usize,
    current: std::vec::IntoIter<T>,
}

impl<T> Iterator for OrderedTail<T> {
    type Item = T;

    fn next(&mut self) -> Option<T> {
        if let Some(value) = self.current.next() {
            return Some(value);
        }
        let i = self.next_block;
        if i == self.pending.len() {
            return None;
        }
        // A chunk already received while waiting for an earlier slot needs
        // neither another receive nor another timing sample.
        if self.pending[i].is_none() {
            // Drain ready work first. Only borrow one unclaimed block per stall.
            // The recording thread never holds a sender, even on worker failure.
            if self.assist.is_some() {
                while let Ok((block, values)) = self.rx.try_recv() {
                    self.pending[block] = Some(values);
                    if block == i { break; }
                }
                if self.pending[i].is_none() {
                    if let Some((block, values)) = self.assist.as_ref().and_then(|claim| claim()) {
                        self.pending[block] = Some(values);
                        ASSISTED.fetch_add(1, Relaxed);
                    } else {
                        self.assist = None;
                    }
                }
            }
        }
        if self.pending[i].is_none() {
            let begin = std::time::Instant::now();
            loop {
                let Ok((block, values)) = self.rx.recv() else {
                    // Join and propagate the worker error. Never replay a partial pass.
                    self.join.next();
                    panic!("descriptor chunk missing");
                };
                self.pending[block] = Some(values);
                if block == i { break; }
            }
            TAIL_WAIT.fetch_add(begin.elapsed().as_micros() as u64, Relaxed);
        }
        self.next_block += 1;
        self.current = self.pending[i].take().unwrap().into_iter();
        self.current.next()
    }
}

// Leave the leading block small so the recording thread can start early.
// Large sweeps amortize channel traffic and allocations over pairs of blocks.
fn ordered_blocks(len: usize) -> (usize, usize) {
    let stride = if len >= 16 * CHUNK { 2 * CHUNK } else { CHUNK };
    (stride, usize::from(len != 0) + len.saturating_sub(CHUNK).div_ceil(stride))
}

#[test]
fn city_chunks_cover_partial_and_full_tails() {
    for len in 0..=8192 {
        let (stride, blocks) = ordered_blocks(len);
        let mut end = 0;
        for i in 0..blocks {
            let (from, to) = block_bounds(i, stride, len);
            assert_eq!(from, end);
            assert!(to > from);
            end = to;
        }
        assert_eq!(end, len);
    }
}

#[inline]
fn block_bounds(i: usize, stride: usize, len: usize) -> (usize, usize) {
    if i == 0 { (0, CHUNK.min(len)) }
    else {
        let from = CHUNK + (i - 1) * stride;
        (from, (from + stride).min(len))
    }
}

fn ordered_tail<T, F>(
    assist_enabled: bool,
    worker: &mpsc::SyncSender<Job>, extra: Option<mpsc::SyncSender<Job>>, len: usize, compute: F,
) -> Option<OrderedTail<T>>
where
    T: Send + 'static,
    F: Fn(usize) -> T + Send + Sync + 'static,
{
    use std::sync::atomic::AtomicUsize;
    let (tx, rx) = mpsc::channel();
    let next = AtomicUsize::new(0);
    let (stride, blocks) = ordered_blocks(len);
    let claim = Arc::new(move || {
        let i = next.fetch_add(1, Relaxed);
        (i < blocks).then(|| {
            let (from, to) = block_bounds(i, stride, len);
            let values = (from..to).map(&compute).collect::<Vec<T>>();
            (i, values)
        })
    });
    let assist = (assist_enabled && len >= 4 * CHUNK).then(|| claim.clone() as Claim<T>);
    let join = Tail::start(worker, move || {
        let begin = std::time::Instant::now();
        let work = Arc::new(move || {
            while let Some(block) = claim() {
                if tx.send(block).is_err() { break; }
            }
        });
        let helper = extra.and_then(|other| {
            let run = work.clone();
            Tail::<()>::start(&other, move || {
                run();
                Vec::new()
            })
        });
        work();
        // Join the second lane even on unwind, then release the job inputs.
        drop(helper);
        drop(work);
        TAIL_WORK.fetch_add(begin.elapsed().as_micros() as u64, Relaxed);
        Vec::new()
    })?;
    Some(OrderedTail {
        assist, join, rx, pending: (0..blocks).map(|_| None).collect(),
        next_block: 0, current: Vec::new().into_iter(),
    })
}

// Large passes: let the publishing thread start consuming chunks earlier.
// Only change the split when both persistent workers are available.
static LARGE_PASSES: AtomicU64 = AtomicU64::new(0);

pub(crate) fn take_large_passes() -> u64 {
    LARGE_PASSES.swap(0, Relaxed)
}

fn publish_split(len: usize, helper: bool, early: bool) -> usize {
    if !helper {
        len / 2
    } else if early && len >= 16 * CHUNK {
        len / 4
    } else {
        len / 3
    }
}

pub(crate) fn overlap(
    heap: &Heap,
    host: &HostHeap,
    slots: &[u32],
) -> Option<(usize, impl Iterator<Item = Entry> + use<>)> {
    static ON: OnceLock<bool> = OnceLock::new();
    if !*ON.get_or_init(|| std::env::var("LARP_VM_HEAP_OVERLAP").as_deref() == Ok("1"))
        || !enabled()
        || balanced()
        || !eligible(slots)
    {
        return None;
    }
    let tx = worker()?;
    let other = heap.published_host(host)?;
    let extra = tail_helper(slots.len(), adaptive());
    static EARLY: OnceLock<bool> = OnceLock::new();
    let early = *EARLY.get_or_init(|| std::env::var("LARP_VM_EARLY_PUBLISH").as_deref() != Ok("0"));
    // Keep the R1.52 split, including its early publication on very large heaps.
    let mid = publish_split(slots.len(), extra.is_some(), early);
    // Reserve once while the pass owns the gate. Missing handles still
    // abandon the overlap before any work is dispatched.
    let mut tail = Vec::with_capacity(slots.len() - mid);
    for &i in &slots[mid..] {
        tail.push((i, heap.handle(i)?));
    }
    static STREAM: OnceLock<bool> = OnceLock::new();
    let stream = tail.len() >= CHUNK * 2
        && *STREAM.get_or_init(|| std::env::var("LARP_VM_ORDERED_CHUNKS").as_deref() == Ok("1"));
    let task: Box<dyn Iterator<Item = _>> = if stream {
        static LOG: std::sync::Once = std::sync::Once::new();
        static HELP: OnceLock<bool> = OnceLock::new();
        let help = *HELP.get_or_init(|| std::env::var("LARP_VM_TAIL_ASSIST").as_deref() == Ok("1"));
        let result = ordered_tail(help, tx, extra.cloned(), tail.len(), move |pos| {
            let (i, h) = tail[pos];
            Transfer::pack(other.mirror_for_heap_pass_entry(i, h))
        })?;
        LOG.call_once(|| tracing::info!("Meridian ordered descriptor chunks active"));
        Box::new(result)
    } else {
        Box::new(Tail::start(tx, move || {
        let start = std::time::Instant::now();
        let out = resolve_tail(tail.len(), extra, move |pos| {
            let (i, h) = tail[pos];
            Transfer::pack(other.mirror_for_heap_pass_entry(i, h))
        });
        TAIL_WORK.fetch_add(start.elapsed().as_micros() as u64, Relaxed);
        out
        })?)
    };
    if mid < slots.len() / 3 {
        LARGE_PASSES.fetch_add(1, Relaxed);
    }
    OVERLAPPED.fetch_add(1, Relaxed);
    RUNS.fetch_add(1, Relaxed);
    SLOTS.fetch_add(slots.len() as u64, Relaxed);
    Some((mid, task.map(Transfer::unpack)))
}

pub(crate) fn resolve(
    heap: &Heap,
    host: &HostHeap,
    slots: &[u32],
) -> Option<impl Iterator<Item = Entry> + use<>> {
    if !enabled() || !eligible(slots) {
        return None;
    }
    let tx = worker()?;
    let other: Arc<HostHeap> = heap.published_host(host)?;
    let started = std::time::Instant::now();
    let blocks = if slots.len() >= 512 && balanced() {
        let jobs: Vec<_> = slots
            .iter()
            .map(|&i| Some((i, heap.handle(i)?)))
            .collect::<Option<_>>()?;
        let extra = if slots.len() >= 1024 {
            extra_worker()
        } else {
            None
        };
        let workers = [tx, extra.unwrap_or(tx)];
        distribute(
            jobs.len(),
            &workers[..1 + usize::from(extra.is_some())],
            move |pos| {
                let (i, h) = jobs[pos];
                Transfer::pack(other.mirror_for_heap_pass_entry(i, h))
            },
        )
    } else {
        let (left, right) = slots.split_at(slots.len() / 2);
        let tail: Vec<_> = right
            .iter()
            .map(|&i| Some((i, heap.handle(i)?)))
            .collect::<Option<_>>()?;
        heap.handle(*left.last()?)?;
        let values = pair(
            tx,
            || {
                left.iter()
                    .map(|&i| host.mirror_for_heap_pass_entry(i, heap.handle(i).unwrap()))
                    .map(Transfer::pack)
                    .collect()
            },
            move || {
                tail.into_iter()
                    .map(|(i, h)| other.mirror_for_heap_pass_entry(i, h))
                    .map(Transfer::pack)
                    .collect()
            },
        )?;
        vec![values]
    };
    RUNS.fetch_add(1, Relaxed);
    SLOTS.fetch_add(slots.len() as u64, Relaxed);
    ELAPSED.fetch_add(started.elapsed().as_micros() as u64, Relaxed);
    Some(blocks.into_iter().flatten().map(Transfer::unpack))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn publish_split_preserves_small_passes_and_fallback() {
        for n in 192..=8192 {
            assert_eq!(publish_split(n, false, true), n / 2);
            assert_eq!(publish_split(n, true, false), n / 3);
            assert_eq!(publish_split(n, true, true), if n < 1024 { n / 3 } else { n / 4 });
        }
    }

    #[test]
    fn early_publish_keeps_order_across_partial_blocks() {
        let (tx, rx) = mpsc::sync_channel::<Job>(1);
        let thread = std::thread::spawn(move || { for f in rx { f(); } });
        for len in [1024, 1025, 1101, 4095, 8192] {
            let mid = publish_split(len, true, true);
            let tail = ordered_tail(true, &tx, None, len - mid, move |i| mid + i).unwrap();
            assert!((0..mid).chain(tail).eq(0..len));
        }
        drop(tx);
        thread.join().unwrap();
    }

    #[test]
    fn ordered_assist_claims_once_before_worker_starts() {
        let (tx, rx) = mpsc::sync_channel::<Job>(1);
        let calls = Arc::new(AtomicU64::new(0));
        let count = calls.clone();
        let len = CHUNK * 4 + 7;
        let mut work = ordered_tail(true, &tx, None, len, move |i| {
            count.fetch_add(1, Relaxed);
            i
        }).unwrap();
        let job = rx.recv().unwrap();
        let first = work.next();
        let before = calls.load(Relaxed);
        job();
        assert_eq!(first, Some(0));
        assert_eq!(before, CHUNK as u64);
        assert!(work.eq(1..len));
        assert_eq!(calls.load(Relaxed), len as u64);
    }

    #[test]
    fn ordered_chunks_do_not_wait_for_the_last_block() {
        let (tx, rx) = mpsc::sync_channel::<Job>(1);
        let handle = std::thread::spawn(move || { for f in rx { f(); } });
        let (go, gate) = mpsc::channel();
        let gate = std::sync::Mutex::new(gate);
        let mut work = ordered_tail(false, &tx, None, CHUNK * 3 + 7, move |i| {
            if i == CHUNK {
                gate.lock().unwrap().recv_timeout(std::time::Duration::from_secs(5)).unwrap();
            }
            i
        }).unwrap();
        assert_eq!(work.next(), Some(0));
        go.send(()).unwrap();
        assert!(work.eq(1..CHUNK * 3 + 7));
        drop(tx);
        handle.join().unwrap();
    }

    #[test]
    fn ordered_chunks_join_on_drop_and_preserve_order() {
        use std::sync::atomic::AtomicUsize;
        let (tx, rx) = mpsc::sync_channel::<Job>(1);
        let (tx2, rx2) = mpsc::sync_channel::<Job>(1);
        let h = std::thread::spawn(move || { for f in rx { f(); } });
        let h2 = std::thread::spawn(move || { for f in rx2 { f(); } });
        let count = Arc::new(AtomicUsize::new(0));
        let seen = count.clone();
        let work = ordered_tail(false, &tx, Some(tx2.clone()), 8192, move |i| {
            seen.fetch_add(1, Relaxed);
            i
        }).unwrap();
        drop(work);
        assert_eq!(count.load(Relaxed), 8192);
        let work = ordered_tail(false, &tx, Some(tx2.clone()), 1997, |i| {
            if i == 0 { std::thread::sleep(std::time::Duration::from_millis(2)); }
            i
        }).unwrap();
        assert!(work.eq(0..1997));
        drop(tx2);
        h2.join().unwrap();
        let (unavailable, receiver) = mpsc::sync_channel::<Job>(1);
        drop(receiver);
        assert!(ordered_tail(false, &tx, Some(unavailable), 1025, |i| i).unwrap().eq(0..1025));
        drop(tx);
        h.join().unwrap();
    }

    #[test]
    fn adaptive_tail_keeps_order_and_handles_unavailable_helper() {
        assert!(tail_helper(511, true).is_none());
        assert!(tail_helper(8192, false).is_none());
        let (tx, rx) = mpsc::sync_channel::<Job>(1);
        let helper = std::thread::spawn(move || {
            for job in rx {
                job();
            }
        });
        for count in [512usize, 513, 1023, 1024, 1887, 8192] {
            let mid = count / 3;
            let tail = resolve_tail(count - mid, Some(&tx), move |pos| pos + mid);
            assert!((0..mid).chain(tail).eq(0..count));
        }
        drop(tx);
        helper.join().unwrap();
        let (tx, rx) = mpsc::sync_channel::<Job>(1);
        drop(rx);
        assert_eq!(resolve_tail(1200, Some(&tx), |i| i), resolve_tail(1200, None, |i| i));
    }

    #[test]
    fn adaptive_overlap_joins_both_helpers_on_drop() {
        let (tx, rx) = mpsc::sync_channel::<Job>(1);
        let (tx2, rx2) = mpsc::sync_channel::<Job>(1);
        let primary = std::thread::spawn(move || rx.recv().unwrap()());
        let extra = std::thread::spawn(move || rx2.recv().unwrap()());
        let finished = Arc::new(AtomicU64::new(0));
        let seen = Arc::clone(&finished);
        let task = Tail::start(&tx, move || {
            resolve_tail(1200, Some(&tx2), move |i| {
                seen.fetch_add(1, Relaxed);
                i
            })
        }).unwrap();
        drop(task);
        assert_eq!(finished.load(Relaxed), 1200);
        primary.join().unwrap();
        extra.join().unwrap();
    }

    #[test]
    fn overlap_joins_on_drop_and_returns_in_order() {
        let (tx, rx) = mpsc::sync_channel::<Job>(1);
        let worker = std::thread::spawn(move || {
            for job in rx {
                job();
            }
        });
        let tail = Tail::start(&tx, || (96..193).collect()).unwrap();
        assert!((0..96).chain(tail).eq(0..193));
        let (sent, seen) = mpsc::channel();
        let task = Tail::start(&tx, move || {
            sent.send(4).unwrap();
            vec![1]
        })
        .unwrap();
        drop(task);
        assert_eq!(seen.try_recv().unwrap(), 4);
        let mut task = Tail::<u32>::start(&tx, || panic!("test")).unwrap();
        assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| task.next())).is_err());
        drop(tx);
        worker.join().unwrap();
    }

    #[test]
    fn dynamic_chunks_preserve_exact_order_and_tail() {
        let (tx, rx) = mpsc::sync_channel::<Job>(2);
        let helper = std::thread::spawn(move || {
            for f in rx {
                f();
            }
        });
        for n in [0, 1, 63, 64, 65, 512, 1023, 1024, 1739, 8192] {
            let result = distribute(n, &[&tx], |i| i * 3);
            assert!(result.into_iter().flatten().eq((0..n).map(|i| i * 3)));
        }
        drop(tx);
        helper.join().unwrap();
        let (tx, rx) = mpsc::sync_channel::<Job>(1);
        drop(rx);
        assert!(
            distribute(517, &[&tx], |i| i)
                .into_iter()
                .flatten()
                .eq(0..517)
        );
    }

    #[test]
    fn dynamic_chunks_join_before_unwinding() {
        let (tx, rx) = mpsc::sync_channel::<Job>(1);
        let helper = std::thread::spawn(move || {
            for f in rx {
                f();
            }
        });
        let failed = std::panic::catch_unwind(|| {
            distribute(1280, &[&tx], |i| {
                assert_ne!(i, 129);
                i
            })
        });
        assert!(failed.is_err());
        assert!(
            distribute(512, &[&tx], |i| i)
                .into_iter()
                .flatten()
                .eq(0..512)
        );
        drop(tx);
        helper.join().unwrap();
    }

    #[test]
    fn heap_parallel_transfer_keeps_slot_state() {
        let sent = Transfer::pack((Mirrored::Held, Some(42), true));
        assert!(matches!(
            Transfer::unpack(sent),
            (Mirrored::Held, Some(42), true)
        ));
        let sent = Transfer::pack((Mirrored::Resolved(None), None, false));
        assert!(matches!(
            Transfer::unpack(sent),
            (Mirrored::Resolved(None), None, false)
        ));
    }

    #[test]
    fn heap_parallel_limits_and_order() {
        for len in [0, 191, 192, 193, 8192, 8193] {
            let mut slots: Vec<u32> = (0..len).collect();
            assert_eq!(eligible(&slots), (192..=8192).contains(&len));
            if len >= 192 {
                slots[5] = slots[4];
                assert!(!eligible(&slots));
            }
        }
        let (tx, rx) = mpsc::sync_channel::<Job>(1);
        let handle = std::thread::spawn(move || rx.recv().unwrap()());
        let out = pair(&tx, || (0..96).collect(), || (96..193).collect()).unwrap();
        handle.join().unwrap();
        assert_eq!(out, (0..193).collect::<Vec<_>>());
        assert!(pair(&tx, || panic!("unexpected work"), || vec![1]).is_none());
    }
    #[test]
    fn heap_parallel_joins_on_failure() {
        let (tx, rx) = mpsc::sync_channel::<Job>(1);
        let handle = std::thread::spawn(move || rx.recv().unwrap()());
        let (signal, done) = mpsc::channel();
        let failure = std::panic::catch_unwind(|| {
            pair(
                &tx,
                || panic!("test"),
                move || {
                    signal.send(()).unwrap();
                    vec![1]
                },
            )
        });
        assert!(failure.is_err());
        assert!(done.try_recv().is_ok());
        handle.join().unwrap();
    }
}
