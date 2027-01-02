//! Background buffer allocation, adapted from LarpMoreBetter eb5ba056 (bufahead.rs).
//! Only prepare empty backing. The draw owns first upload, class checks, publication
//! and retirement. No descriptor, title data pointer or table guard crosses threads.
use super::{Plan, Shadow, BUFFERS, holding_entry, mirrored};
use std::sync::{Arc, Mutex, OnceLock, atomic::{AtomicU64, Ordering::Relaxed}, mpsc};
use std::time::{Duration, Instant};

type Key = (u64, usize);
const COUNT: usize = 32;
const FRAME_BYTES: u64 = 16 << 20;
const IDLE_BYTES: u64 = 64 << 20;
const MAX_BUFFER: u64 = 8 << 20;
const TTL: Duration = Duration::from_millis(750);

pub(crate) fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("LARP_BUFFER_AHEAD").as_deref() == Ok("1"))
}

#[derive(Default)]
struct Admission {
    frame: u64,
    addresses: [u64; COUNT],
    n: usize,
}

impl Admission {
    fn admit(&mut self, frame: u64, address: u64) -> bool {
        if frame != self.frame {
            self.frame = frame;
            self.n = 0;
        }
        if self.n == COUNT || self.addresses[..self.n].contains(&address) { return false; }
        self.addresses[self.n] = address;
        self.n += 1;
        true
    }
}

struct Hint { address: u64, len: u64, frame: u64, at: Instant }
struct Ready { key: Key, copy: Arc<Shadow>, at: Instant, charge: u64 }
static READY: Mutex<Vec<Ready>> = Mutex::new(Vec::new());
static HITS: AtomicU64 = AtomicU64::new(0);
static BUILT: AtomicU64 = AtomicU64::new(0);
static EXPIRED: AtomicU64 = AtomicU64::new(0);
static TX: OnceLock<Option<mpsc::SyncSender<Hint>>> = OnceLock::new();
static FULL_FRAME: AtomicU64 = AtomicU64::new(0);

#[inline]
pub(crate) fn accepting() -> bool {
    enabled() && FULL_FRAME.load(Relaxed) != crate::frame::current()
}

fn valid(address: u64, len: u64) -> bool {
    address >= super::NULL_PAGE && (1..=MAX_BUFFER).contains(&len) && address.checked_add(len).is_some()
}

pub(crate) fn written(address: u64, len: u64) {
    if !valid(address, len) || crate::heapfeed::holds(address, len) { return; }
    let frame = crate::frame::current();
    if frame == 0 { return; }
    static GATE: Mutex<Admission> = Mutex::new(Admission { frame: 0, addresses: [0; COUNT], n: 0 });
    {
        let Ok(mut gate) = GATE.try_lock() else { return };
        if !gate.admit(frame, address) { return; }
        if gate.n == COUNT { FULL_FRAME.store(frame, Relaxed); }
    }
    let Some(tx) = TX.get_or_init(|| {
        let (tx, rx) = mpsc::sync_channel(COUNT);
        std::thread::Builder::new().name("meridian-buffer-ahead".into())
            .spawn(move || worker(rx)).map_err(|e| tracing::warn!(%e, "buffer ahead unavailable")).ok()?;
        Some(tx)
    }) else { return };
    let _ = tx.try_send(Hint { address, len, frame, at: Instant::now() });
}

fn matching(copy: &Shadow, bytes: u64, plan: &Plan) -> bool {
    copy.len == bytes && match (&copy.uploaded, plan) {
        (None, Plan::Mirrored) => true,
        (Some(a), Plan::Uploaded(b)) => Arc::ptr_eq(a, b),
        _ => false,
    }
}

pub(super) fn take(key: Key, bytes: u64, plan: &Plan) -> Option<Arc<Shadow>> {
    if !enabled() || bytes > MAX_BUFFER || !matches!(plan, Plan::Uploaded(_) | Plan::Mirrored) { return None; }
    let mut ready = READY.try_lock().ok()?;
    let i = ready.iter().position(|r| r.key == key && matching(&r.copy, bytes, plan) && r.at.elapsed() < TTL)?;
    let r = ready.swap_remove(i);
    drop(ready);
    HITS.fetch_add(1, Relaxed);
    Some(r.copy)
}

fn room() -> bool {
    !crate::loading_room::holding() && crate::host::shadow_ram_ok() && crate::cardmem::pressure_level() == 0
        && crate::ram::memory().is_some_and(|m| m.free.min(m.commit_free) >= 3 << 30)
        && crate::cardmem::figures().is_some_and(|f| f.target().saturating_sub(f.used) >= 512 << 20)
}

fn trim(all: bool, backoff: &mut crate::frame_work::Backoff) {
    let mut dropped = Vec::new();
    {
        let mut ready = READY.lock().unwrap_or_else(|e| e.into_inner());
        for i in (0..ready.len()).rev() {
            if all || ready[i].at.elapsed() >= TTL { dropped.push(ready.swap_remove(i)); }
        }
    }
    if !all {
        let now = Instant::now();
        for r in &dropped { backoff.expire(r.key, r.copy.len, now); }
    }
    EXPIRED.fetch_add(dropped.len() as u64, Relaxed);
    drop(dropped);
}

fn charge(bytes: u64, used: u64, idle: u64) -> Option<u64> {
    if !(1..=MAX_BUFFER).contains(&bytes) { return None; }
    // Allow both a host mapping and a card allocation, rounded to placement alignment.
    let cost = bytes.next_multiple_of(65536) * 2;
    (cost <= FRAME_BYTES.saturating_sub(used) && cost <= IDLE_BYTES.saturating_sub(idle)).then_some(cost)
}

fn prepare(h: Hint, used: &mut u64, backoff: &mut crate::frame_work::Backoff) -> Option<()> {
    let addr = h.address;
    let (key, bytes, object) = {
        let map = BUFFERS.try_read().ok()?;
        let (key, entry, _) = holding_entry(&map, addr, addr.checked_add(h.len)?)?;
        if entry.taken || entry.shadow.is_some() { return None; }
        (key, entry.end.checked_sub(key.0)?, entry.object.clone())
    };
    if backoff.cooling(key, bytes, Instant::now()) { return None; }
    if !valid(key.0, bytes) || crate::heapfeed::holds(key.0, bytes)
        || crate::pieces::holds(key.0, bytes)
        || crate::regions::owned(key.0 as usize, bytes as usize)
        || crate::regions::in_graphics_heap(key.0 as usize, (key.0 + bytes) as usize)
    { return None; }
    let cost = {
        let ready = READY.lock().ok()?;
        if ready.len() >= 128 || ready.iter().any(|r| r.key == key) { return None; }
        charge(bytes, *used, ready.iter().map(|r| r.charge).sum())?
    };
    *used += cost;
    let copy = match object {
        Some(o) if o.in_class() && o.start as u64 == key.0 && o.len as u64 == bytes => Shadow::uploaded_copy(o)?,
        Some(_) => return None,
        None => mirrored(key.0, bytes, false)?,
    };
    let copy = Arc::new(copy);
    // Discard races with on-demand creation, destruction or reclassification.
    {
        let map = BUFFERS.try_read().ok()?;
        let e = map.get(&key)?;
        if e.shadow.is_some() || e.taken || e.end != key.0 + bytes { return None; }
        match (&e.object, &copy.uploaded) {
            (None, None) => {}
            (Some(a), Some(b)) if Arc::ptr_eq(a, b) && a.in_class() => {}
            _ => return None,
        }
    }
    READY.lock().ok()?.push(Ready { key, copy, at: Instant::now(), charge: cost });
    BUILT.fetch_add(1, Relaxed);
    Some(())
}

fn worker(rx: mpsc::Receiver<Hint>) {
    use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};
    // SAFETY: the pseudo handle refers only to this worker.
    if unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) }.is_err() { return; }
    tracing::info!("Meridian background buffer preparation active");
    let (mut frame, mut used, mut allowed) = (u64::MAX, 0, false);
    let mut backoff = crate::frame_work::Backoff::default();
    let mut report = Instant::now();
    loop {
        let h = match rx.recv_timeout(Duration::from_millis(250)) {
            Ok(h) => h,
            Err(mpsc::RecvTimeoutError::Timeout) => { trim(false, &mut backoff); continue; }
            Err(_) => { trim(true, &mut backoff); return; }
        };
        let now = crate::frame::current();
        if now != frame {
            frame = now;
            used = 0;
            allowed = room();
            trim(!allowed, &mut backoff);
        }
        if allowed && used < FRAME_BYTES && now.saturating_sub(h.frame) <= 1 && h.at.elapsed() < Duration::from_millis(100) {
            let _ = prepare(h, &mut used, &mut backoff);
        }
        if report.elapsed() >= Duration::from_secs(10) {
            tracing::info!(prepared=BUILT.swap(0, Relaxed), hits=HITS.swap(0, Relaxed),
                expired=EXPIRED.swap(0, Relaxed), cooled=std::mem::take(&mut backoff.skipped), allowed, "Meridian buffer ahead");
            report = Instant::now();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires isolated D3D12 process with available memory"]
    fn worker_releases_unused_candidates_and_falls_back() {
        assert!(enabled());
        crate::host::host().expect("D3D12 host");
        assert!(room(), "no headroom for speculative copies");
        super::super::first_upload_tests::with_object(|bytes| {
            let address = bytes.as_ptr() as u64;
            let len = bytes.len() as u64;
            let (tx, rx) = mpsc::sync_channel(COUNT);
            let job = || Hint { address, len, frame: crate::frame::current(), at: Instant::now() };
            for _ in 0..COUNT { assert!(tx.try_send(job()).is_ok()); }
            assert!(matches!(tx.try_send(job()), Err(mpsc::TrySendError::Full(_))));
            let handle = std::thread::spawn(move || worker(rx));
            let start = Instant::now();
            while BUILT.load(Relaxed) == 0 && start.elapsed() < Duration::from_secs(3) {
                std::thread::sleep(Duration::from_millis(5));
            }
            assert_eq!(BUILT.load(Relaxed), 1);
            drop(tx);
            handle.join().unwrap();
            assert!(READY.lock().unwrap().is_empty());
            assert_eq!(EXPIRED.load(Relaxed), 1);
            assert!(super::super::find(address, len).is_some());
            assert_eq!(HITS.load(Relaxed), 0);
        });
    }
    #[test]
    #[ignore = "requires isolated D3D12 process with LARP_BUFFER_AHEAD=1"]
    fn background_preparation_leaves_first_upload_to_draw() {
        assert!(enabled());
        crate::host::host().expect("D3D12 host");
        super::super::first_upload_tests::with_object(|bytes| {
            let address = bytes.as_ptr() as u64;
            let len = bytes.len() as u64;
            let hint = Hint { address, len, frame: 1, at: Instant::now() };
            std::thread::spawn(move || prepare(hint, &mut 0)).join().unwrap().expect("prepared");
            let candidate = READY.lock().unwrap()[0].copy.clone();
            assert!(!super::super::owned_sends_waiting());
            assert!(BUFFERS.read().unwrap()[&(address, 0)].shadow.is_none());
            assert!(take((address, 0), len, &Plan::Mirrored).is_none());
            assert!(take((address, 0), len, &Plan::Owned).is_none());
            bytes.fill(0x71);
            let copy = super::super::find(address, len).expect("draw");
            assert!(Arc::ptr_eq(&candidate, &copy));
            let sends = super::super::owned_sends(0);
            assert_eq!(sends.len(), 1);
            super::super::first_upload_tests::check_bytes(&sends[0], bytes);
            assert!(READY.lock().unwrap().is_empty());
        });
    }
    #[test]
    fn duplicate_and_frame_limits() {
        let mut gate = Admission::default();
        for i in 0..COUNT as u64 {
            assert!(gate.admit(1, i));
            assert!(!gate.admit(1, i));
        }
        assert!(!gate.admit(1, 100));
        assert!(gate.admit(2, 100));
    }
    #[test]
    fn memory_bounds() {
        assert!(!valid(0, 1));
        assert!(!valid(u64::MAX, 1));
        assert!(!valid(65536, MAX_BUFFER + 1));
        assert_eq!(charge(0, 0, 0), None);
        assert_eq!(charge(1, 0, 0), Some(131072));
        assert_eq!(charge(MAX_BUFFER, 0, IDLE_BYTES - FRAME_BYTES), Some(FRAME_BYTES));
        assert_eq!(charge(MAX_BUFFER, 1, 0), None);
        assert_eq!(charge(1, 0, IDLE_BYTES - 1), None);
    }
}
