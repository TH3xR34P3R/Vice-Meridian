//! Adapt stalled decode submissions without changing native clocks, skips or frame order.
mod background;
pub(super) use background::shutdown;
mod cadence;
mod realtime;
use larp_loader::{ImportResolver, Provenance, Resolution};
use larp_pe::ImportSymbol;
use std::sync::atomic::{AtomicUsize, Ordering};

pub(super) struct Playback<'a>(pub(super) &'a dyn ImportResolver);
use std::sync::Mutex;
use std::time::Instant;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

// A slow wait must be visible while it is blocking, even when it is the
// first wait on a new stream. Avoid locking or walking the movie registry
// on renderer threads. Exhaustion leaves that wait on the native path.
struct WaitSlot<'a>(&'a AtomicU64);
impl Drop for WaitSlot<'_> {
    fn drop(&mut self) { self.0.store(0, Relaxed); }
}
static WAITING: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];
static CATCH_UP: AtomicU64 = AtomicU64::new(0);
static RELIEF: AtomicU64 = AtomicU64::new(0);
fn tick() -> u64 {
    static BASE: OnceLock<Instant> = OnceLock::new();
    BASE.get_or_init(Instant::now).elapsed().as_millis() as u64 + 1
}

fn mark_wait(slots: &[AtomicU64], start: u64) -> Option<WaitSlot<'_>> {
    slots.iter().find(|s| s.compare_exchange(0, start, Relaxed, Relaxed).is_ok()).map(WaitSlot)
}

fn pressured(slots: &[AtomicU64], until: u64, now: u64) -> bool {
    now < until || slots.iter().any(|s| {
        let start = s.load(Relaxed);
        start != 0 && (33..=1500).contains(&now.saturating_sub(start))
    })
}

// Only skip an optional priority increase. Never block or discard a draw.
// Leave an already active wave's restore path and explicit priority overrides alone.
pub(crate) fn defer_render_boost() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    if !*ENABLED.get_or_init(|| std::env::var_os("LARP_SUBRENDER_BOOST_PRIORITY").is_none()
        && std::env::var("MERIDIAN_VIDEO_RELIEF").as_deref() != Ok("0")) { return false; }
    let until = CATCH_UP.load(Relaxed);
    if until == 0 && WAITING.iter().all(|s| s.load(Relaxed) == 0) { return false; }
    let now = tick();
    if until != 0 && now >= until { let _ = CATCH_UP.compare_exchange(until, 0, Relaxed, Relaxed); }
    if !pressured(&WAITING, until, now) { return false; }
    RELIEF.fetch_add(1, Relaxed);
    true
}

#[test]
fn video_timing_overlapping_waits_release_independently() {
    let slots = [AtomicU64::new(0), AtomicU64::new(0)];
    let slow = mark_wait(&slots, 10).unwrap();
    let quick = mark_wait(&slots, 40).unwrap();
    assert!(mark_wait(&slots, 41).is_none());
    assert!(!pressured(&slots, 0, 42));
    assert!(pressured(&slots, 0, 43));
    drop(quick);
    assert!(pressured(&slots, 0, 44));
    assert!(!pressured(&slots, 0, 1511));
    drop(slow);
    assert!(!pressured(&slots, 0, 45));
    assert!(pressured(&slots, 101, 100));
    assert!(!pressured(&slots, 101, 101));
}

// A handle is only a private lookup key. Report a local sequence number.
// Avoid blocking a decode on diagnostics or logging individual frames.
#[derive(Default, Clone, Copy)]
struct Counts {
    bg_decoded:u32,
    bg_presented:u32,
    worst:background::HandoffPhases,
    consumer_attempts:u32, consumer_held:u32,
    poll_hits:u32, dispatch_peak_us:u64, resume_peak_us:u64,
    buffered:u32, early_claims:u32, deferred_native:u32,
    native_preferred:u32, native_recoveries:u32, worker_returns:u32,
    assisted:u32, assist_peak_us:u64, lock_peak_us:u64,
    handoffs:u32, handoff_misses:u32, handoff_peak_us:u64,
    bg_peak_us:u64,
    bg_failed:u32,
    corrections: u32,
    extra_frames: u32,
    correction_us: u64,
    clock_off: bool,
    polls: u32,
    early: u32,
    position: cadence::Position,
    due_to_submit_us: u64,
    submit_us: u64,
    wait_us: u64,
    single_jobs: u32,
    max_workers: i32,
    infinite: u32,
    direct: u32,
    direct_max_us: u64,
    direct_nonzero: u32,
    submitted: u32,
    advances: u32,
    waits: u32,
    max_us: u64,
    not_ready: u32,
    checks: u32,
    requested: u32,
    streak: u32,
    longest: u32,
}

impl Counts {
    fn decision(&mut self, skip: bool) {
        self.checks += 1;
        self.requested += u32::from(skip);
        self.streak = if skip { self.streak.saturating_add(1) } else { 0 };
        self.longest = self.longest.max(self.streak);
    }
}

struct Movie {
    handle: usize,
    id: usize,
    since: Instant,
    last: Instant,
    counts: Counts,
}

static MOVIES: Mutex<Vec<Movie>> = Mutex::new(Vec::new());
static IDS: AtomicUsize = AtomicUsize::new(1);

fn record(movie: usize, update: impl FnOnce(&mut Counts)) {
    if movie == 0 { return; }
    let Ok(mut movies) = MOVIES.try_lock() else { return };
    let now = Instant::now();
    let index = match movies.iter().position(|m| m.handle == movie) {
        Some(i) => i,
        None => {
            if movies.len() == 32 {
                let Some((i, _)) = movies.iter().enumerate().min_by_key(|(_, m)| m.last) else { return };
                movies.swap_remove(i);
            }
            movies.push(Movie { handle: movie, id: IDS.fetch_add(1, Ordering::Relaxed),
                since: now, last: now, counts: Counts::default() });
            movies.len() - 1
        }
    };
    let m = &mut movies[index];
    if now.duration_since(m.last).as_secs() >= 3 {
        m.id = IDS.fetch_add(1, Ordering::Relaxed);
        m.since = now;
        m.counts = Counts::default();
    }
    m.last = now;
    update(&mut m.counts);
    if now.duration_since(m.since).as_secs() == 0 { return; }
    let elapsed_ms = now.duration_since(m.since).as_millis() as u64;
    m.since = now;
    let id = m.id;
    let c = std::mem::take(&mut m.counts);
    m.counts.streak = c.streak;
    drop(movies);
    let relief_total = RELIEF.load(Relaxed);
    tracing::info!(id, elapsed_ms, advances=c.advances,
        worst_lock_us=c.worst.lock, worst_transfer_us=c.worst.transfer,
        worst_unlock_us=c.worst.unlock, worst_exit_us=c.worst.exit,
        priority_scope=u32::from(c.worst.priority), worst_requested=u32::from(c.worst.requested),
        consumer_attempts=c.consumer_attempts, consumer_held=c.consumer_held,
        poll_hits=c.poll_hits, dispatch_peak_us=c.dispatch_peak_us, resume_peak_us=c.resume_peak_us,
        buffered=c.buffered, early_claims=c.early_claims, deferred_native=c.deferred_native,
        native_preferred=c.native_preferred, native_recoveries=c.native_recoveries, worker_returns=c.worker_returns,
        assisted=c.assisted, assist_peak_us=c.assist_peak_us, lock_peak_us=c.lock_peak_us,
        handoffs=c.handoffs, handoff_misses=c.handoff_misses, handoff_peak_us=c.handoff_peak_us,
        bg_decoded=c.bg_decoded, bg_presented=c.bg_presented,
        bg_peak_us=c.bg_peak_us, bg_failed=c.bg_failed, corrections=c.corrections, extra_frames=c.extra_frames, correction_us=c.correction_us,
        clock_off=u32::from(c.clock_off), polls=c.polls, early=c.early, frame=c.position.frame, rate=c.position.rate,
        divisor=c.position.divisor, due_to_submit_us=c.due_to_submit_us, submit_us=c.submit_us,
        wait_us=c.wait_us, single_jobs=c.single_jobs, max_workers=c.max_workers, infinite=c.infinite, submitted=c.submitted, direct=c.direct,
        direct_max_us=c.direct_max_us, direct_nonzero=c.direct_nonzero, relief_total, waits=c.waits, max_us=c.max_us, not_ready=c.not_ready,
        checks=c.checks, requested=c.requested, longest=c.longest, "Meridian movie timing");
}

#[test]
fn video_timing_skip_pressure_is_per_movie() {
    let (mut a, mut b) = (Counts::default(), Counts::default());
    a.decision(true);
    b.decision(true);
    assert!(a.streak < 2 && b.streak < 2);
    a.decision(true);
    assert_eq!(a.streak, 2);
    b.decision(false);
    assert_eq!(b.streak, 0);
    assert_eq!(a.streak, 2);
}

#[test]
fn video_timing_consecutive_decisions() {
    let mut c = Counts::default();
    for skip in [true, true, false, true, true, true, false] { c.decision(skip); }
    assert_eq!((c.checks, c.requested, c.longest, c.streak), (7, 5, 3, 0));
}

static WAIT: AtomicUsize = AtomicUsize::new(0);
static SUBMIT: AtomicUsize = AtomicUsize::new(0);
static DECODE: AtomicUsize = AtomicUsize::new(0);
static CLOSE: AtomicUsize = AtomicUsize::new(0);

// A completed native wait, followed by a title-owned advance, is the
// only boundary at which we switch paths. Never re-decode an in-flight job.
#[derive(Default)]
struct Stream {
    last_advance: Option<Instant>,
    overlapping: bool,
    worker:Option<std::sync::Arc<background::Worker>>,
    detector:background::Detector,
    route:background::Route,
    timeline: realtime::Timeline,
    schedule: cadence::Schedule,
    due: Option<Instant>,
    position: cadence::Position,
    workers: i32,
    slow: u8,
    remaining: u16,
    async_pending: bool,
    completed: bool,
    advanced: bool,
    direct_ready: bool,
    cooldown: u8,
}

impl Stream {
    fn begin(&mut self) -> bool {
        let direct = self.advanced && !self.async_pending && self.remaining > 0;
        self.advanced = false;
        self.completed = false;
        self.direct_ready = false;
        if direct { self.remaining -= 1; }
        direct
    }

    fn waited(&mut self, us: u64) {
        if !self.async_pending { return; }
        self.async_pending = false;
        self.completed = true;
        if self.cooldown > 0 {
            self.cooldown -= 1;
        } else {
            self.slow = if us >= 50_000 { self.slow + 1 } else { 0 };
            if self.slow >= 2 {
                self.remaining = 180;
                self.slow = 0;
            }
        }
    }

    fn decoded(&mut self, us: u64, result: i32) {
        self.direct_ready = true;
        self.completed = true;
        // Don't trade decoder stalls for sustained stalls on the submitter.
        if us >= 16_000 || result != 0 {
            self.remaining = 0;
            self.cooldown = 30;
        }
    }

    fn advance(&mut self) {
        self.advanced = self.completed;
        self.completed = false;
        self.direct_ready = false;
    }
}

// Only count recent completed advances. A loaded or paused movie is
// not evidence that another stream is competing for playback time.
fn advance_movie(all: &mut [(usize, Stream)], movie: usize, now: Instant) {
    let peer = all.iter().any(|(key, s)| *key != movie && !s.timeline.paused &&
        s.last_advance.is_some_and(|t| now.saturating_duration_since(t).as_millis() < 750));
    if let Some((_, s)) = all.iter_mut().find(|(key, _)| *key == movie) {
        s.advance();
        s.overlapping = peer && s.advanced && !s.timeline.paused;
        s.last_advance = (s.advanced && !s.timeline.paused).then_some(now);
    }
}

#[test]
fn video_timing_overlap_requires_a_recent_other_movie() {
    let mut m = [(1, Stream::default()), (2, Stream::default())];
    let now = Instant::now();
    m[0].1.completed = true;
    advance_movie(&mut m, 1, now);
    assert!(!m[0].1.overlapping);
    m[1].1.completed = true;
    advance_movie(&mut m, 2, now);
    assert!(m[1].1.overlapping);
    m[0].1.timeline.paused = true;
    m[1].1.completed = true;
    advance_movie(&mut m, 2, now);
    assert!(!m[1].1.overlapping);
    m[0].1.timeline.paused = false;
    m[1].1.completed = true;
    advance_movie(&mut m, 2, now + std::time::Duration::from_millis(750));
    assert!(!m[1].1.overlapping);
}

static STREAMS: Mutex<Vec<(usize, Stream)>> = Mutex::new(Vec::new());

fn stream(movie: usize, create: bool, action: impl FnOnce(&mut Stream)) {
    if movie == 0 { return; }
    let mut all = STREAMS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, state)) = all.iter_mut().find(|(key, _)| *key == movie) {
        action(state);
    } else if create && all.len() < 64 {
        let mut state = Stream::default();
        action(&mut state);
        all.push((movie, state));
    }
}

extern "system" fn close_movie(movie: usize) {
    background::detach(movie,false);
    STREAMS.lock().unwrap_or_else(|e| e.into_inner()).retain(|(key, _)| *key != movie);
    MOVIES.lock().unwrap_or_else(|e| e.into_inner()).retain(|m| m.handle != movie);
    // SAFETY: bound only to the title's BinkClose.
    let close: extern "system" fn(usize) = unsafe { std::mem::transmute(CLOSE.load(Ordering::Acquire)) };
    close(movie);
}

fn adaptive() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var("MERIDIAN_VIDEO_ADAPTIVE").as_deref() != Ok("0"))
}

extern "system" fn submit(movie: usize, workers: *const u32, count: i32) -> i32 {
    // SAFETY: each slot is populated by the matching title export only.
    let original: extern "system" fn(usize, *const u32, i32) -> i32 =
        unsafe { std::mem::transmute(SUBMIT.load(Ordering::Acquire)) };
    static ENABLED: OnceLock<bool> = OnceLock::new();
    let decode = DECODE.load(Ordering::Acquire);
    let enabled = decode != 0 && [CLOSE.load(Ordering::Acquire), NEXT.load(Ordering::Acquire),
        WAIT.load(Ordering::Acquire)].iter().all(|v| *v != 0)
        && *ENABLED.get_or_init(|| cfg!(test) || std::env::var("MERIDIAN_VIDEO_DIRECT_DECODE").as_deref() == Ok("1"));
    let mut direct = false;
    let mut single = false;
    let mut preferred = false;
    let mut due_to_submit = 0;
    if let Some(p) = background::take(movie) {
        // The synchronous worker returned and ownership is now with the
        // title. Repeated polls see success only until the next advance.
        stream(movie,false,|s| {
            s.begin();
            s.position=p;
            s.due=None;
            s.direct_ready=true;
            s.completed=true;
            s.timeline.reset();
        });
        record(movie,|c| { c.position=p; c.submitted+=1; });
        return 1;
    }
    let position = realtime::align(movie, cadence::position(movie).unwrap_or_default(),
        count > 0 && !workers.is_null() && !enabled);
    let mut relief = false;
    stream(movie, true, |s| {
        let boundary = s.advanced && !s.async_pending && count > 0 && !workers.is_null();
        preferred = boundary && s.route.native();
        single = adaptive() && boundary && !preferred && count > 1 && s.schedule.single;
        relief = adaptive() && boundary && s.schedule.boost;
        due_to_submit = s.due.take().map_or(0, |t| t.elapsed().as_micros() as u64);
        s.position = position;
        direct = s.begin() && enabled && boundary;
    });
    if relief { CATCH_UP.fetch_max(tick() + (position.budget() / 1000).clamp(8, 50), Relaxed); }
    if !direct {
        let start = Instant::now();
        let jobs = if single { 1 } else { count };
        let result = original(movie, workers, jobs);
        let us = start.elapsed().as_micros() as u64;
        stream(movie, false, |s| {
            if result != 0 {
                s.async_pending = true;
                s.workers = jobs;
            } else if single { s.schedule.reset(); }
        });
        record(movie, |c| {
            c.submitted += 1;
            c.position = position;
            c.max_workers = c.max_workers.max(count);
            c.native_preferred += u32::from(preferred);
            c.single_jobs += u32::from(single);
            c.submit_us = c.submit_us.max(us);
            c.due_to_submit_us = c.due_to_submit_us.max(due_to_submit);
        });
        return result;
    }
    // SAFETY: BinkDoFrame is synchronous. Do not hold any registry lock
    // across native code, which can call back into the game for I/O.
    let frame: extern "system" fn(usize) -> i32 = unsafe { std::mem::transmute(decode) };
    let start = Instant::now();
    let result = frame(movie);
    let us = start.elapsed().as_micros() as u64;
    stream(movie, false, |s| s.decoded(us, result));
    record(movie, |c| {
        c.submitted += 1;
        c.direct += 1;
        c.direct_max_us = c.direct_max_us.max(us);
        c.direct_nonzero += u32::from(result != 0);
    });
    // AsyncMulti reports acceptance. Only this frame has finished, not the movie.
    1
}

static NEXT: AtomicUsize = AtomicUsize::new(0);
extern "system" fn next_frame(movie: usize) {
    // SAFETY: only bound to the matching native BinkNextFrame export.
    let original: extern "system" fn(usize) = unsafe { std::mem::transmute(NEXT.load(Ordering::Acquire)) };
    background::serialize(movie,|| original(movie));
    {
        let mut all = STREAMS.lock().unwrap_or_else(|e| e.into_inner());
        advance_movie(&mut all, movie, Instant::now());
    }
    background::release(movie);
    record(movie, |c| c.advances += 1);
}

static SKIP: AtomicUsize = AtomicUsize::new(0);

fn binding(dll: &str, name: &str) -> Option<(&'static AtomicUsize, usize)> {
    if !dll.eq_ignore_ascii_case("Bink2Scarlett.dll") { return None; }
    match name {
        "BinkPause" => Some((&realtime::PAUSE, realtime::pause as *const () as usize)),
        "BinkGoto" => Some((&realtime::GOTO, realtime::seek as *const () as usize)),
        "BinkWait" => Some((&cadence::CLOCK, cadence::clock as *const () as usize)),
        "BinkDoFrameAsyncWait" => Some((&WAIT, wait as *const () as usize)),
        "BinkClose" => Some((&CLOSE, close_movie as *const () as usize)),
        "BinkDoFrameAsyncMulti" => Some((&SUBMIT, submit as *const () as usize)),
        "BinkNextFrame" => Some((&NEXT, next_frame as *const () as usize)),
        "BinkShouldSkip" => Some((&SKIP, skip as *const () as usize)),
        _ => background::binding(name),
    }
}

impl ImportResolver for Playback<'_> {
    fn resolve(&self, dll: &str, symbol: &ImportSymbol) -> Resolution {
        let result = self.0.resolve(dll, symbol);
        let Resolution::Found { address, provenance: Provenance::Title } = result else { return result };
        let ImportSymbol::Name { name, .. } = symbol else { return result };
        let Some((slot, wrapper)) = binding(dll, name) else { return result };
        if address == 0 || address == wrapper { return result; }
        if let Err(old) = slot.compare_exchange(0, address, Ordering::AcqRel, Ordering::Acquire) {
            if old != address { return result; }
        }
        Resolution::Found { address: wrapper, provenance: Provenance::Title }
    }
}

extern "system" fn wait(movie: usize, timeout: i32) -> i32 {
    let mut ready = false;
    let mut budget = None;
    stream(movie, false, |s| {
        ready = s.direct_ready;
        if s.async_pending && adaptive() && s.schedule.boost { budget = Some(s.position.budget()); }
    });
    if ready { return 1; }
    // SAFETY: only the matching title DLL export is installed before binding.
    let original: extern "system" fn(usize, i32) -> i32 =
        unsafe { std::mem::transmute(WAIT.load(Ordering::Acquire)) };
    let active = if timeout != 0 { mark_wait(&WAITING, tick()) } else { None };
    let start = std::time::Instant::now();
    let result = match budget {
        Some(us) => cadence::synchronized(timeout, us, |t| original(movie, t)),
        None => original(movie, timeout),
    };
    drop(active);
    let us = start.elapsed().as_micros() as u64;
    let mut returned=false;
    if result != 0 {
        stream(movie, false, |s| {
            if s.async_pending && s.route.native() && timeout != 0 {
                returned=s.route.observe_native(us,s.position.budget());
                if returned {s.schedule.reset();}
            } else if s.async_pending && adaptive() && timeout != 0 {
                s.schedule.observe(us, s.position, s.workers);
            }
            s.waited(us);
        });
    }
    larp_hle::texevents::video_decode_wait(us, result != 0);
    record(movie, |c| {
        c.worker_returns+=u32::from(returned);
        c.waits += 1;
        c.infinite += u32::from(timeout == -1);
        c.wait_us += us;
        c.max_us = c.max_us.max(us);
        c.not_ready += u32::from(result == 0);
    });
    result
}

extern "system" fn skip(movie: usize) -> i32 {
    // SAFETY: as above, for BinkShouldSkip.
    let original: extern "system" fn(usize) -> i32 =
        unsafe { std::mem::transmute(SKIP.load(Ordering::Acquire)) };
    let result = background::serialize(movie,|| original(movie));
    record(movie, |c| {
        c.decision(result != 0);
        // Consecutive requests on this handle only. Give the next few
        // decode opportunities headroom without changing audio sync.
        if c.streak >= 2 { CATCH_UP.fetch_max(tick() + 120, Relaxed); }
    });
    if result != 0 { larp_hle::texevents::video_skip_requested(); }
    result
}

#[test]
fn video_timing_only_known_exports() {
    assert!(binding("bink2scarlett.dll", "BinkDoFrameAsyncWait").is_some());
    assert!(binding("other.dll", "BinkShouldSkip").is_none());
    assert!(binding("Bink2Scarlett.dll", "BinkWait").is_some());
}

#[cfg(test)]
static TEST_EXPORTS: Mutex<()> = Mutex::new(());

#[test]
fn video_timing_preserves_native_results() {
    let _guard = TEST_EXPORTS.lock().unwrap();
    extern "system" fn ready(movie: usize, timeout: i32) -> i32 {
        if movie == 23 { timeout } else { 0 }
    }
    extern "system" fn decision(movie: usize) -> i32 { movie as i32 }
    WAIT.store(ready as *const () as usize, Ordering::Release);
    SKIP.store(decision as *const () as usize, Ordering::Release);
    assert_eq!(wait(23, -1), -1);
    assert_eq!(wait(12, 10), 0);
    assert_eq!(skip(0), 0);
    assert_eq!(skip(1), 1);
    extern "system" fn unused(_: usize, _: *const u32, _: i32) -> i32 { 0 }
    extern "system" fn noop(_: usize) {}
    extern "system" fn decode(_: usize) -> i32 { 0 }
    SUBMIT.store(unused as *const () as usize, Ordering::Release);
    DECODE.store(decode as *const () as usize, Ordering::Release);
    NEXT.store(noop as *const () as usize, Ordering::Release);
    CLOSE.store(noop as *const () as usize, Ordering::Release);
    stream(456, true, |s| { s.advanced = true; s.remaining = 2; });
    assert_eq!(submit(456, &0, 1), 1);
    assert_eq!(wait(456, 0), 1);
    assert_eq!(wait(457, 0), 0);
    next_frame(456);
    assert_eq!(wait(456, 0), 0);
    close_movie(456);
    assert_eq!(submit(456, &0, 1), 0);
    close_movie(456);
    for slot in [&SUBMIT, &DECODE, &NEXT, &CLOSE] { slot.store(0, Ordering::Release); }
    WAIT.store(0, Ordering::Release);
    SKIP.store(0, Ordering::Release);
}

#[test]
fn video_timing_waits_for_completed_frames_and_backs_off() {
    let mut s = Stream::default();
    for _ in 0..2 {
        assert!(!s.begin());
        s.async_pending = true;
        s.waited(70_000);
        s.waited(70_000);
        assert!(!s.advanced);
        s.advance();
    }
    assert!(s.begin());
    assert!(!s.direct_ready);
    s.decoded(800, 0);
    assert!(s.direct_ready);
    s.advance();
    assert!(!s.direct_ready);
    assert!(s.begin());
    s.decoded(16_000, 0);
    s.advance();
    assert!(!s.begin());
    assert_eq!(s.cooldown, 30);
}

#[test]
fn video_timing_quick_wait_resets_streak_and_pending_is_never_replaced() {
    let mut s = Stream::default();
    for us in [60_000, 120, 80_000] {
        s.async_pending = true;
        s.waited(us);
        s.advance();
        assert!(!s.begin());
    }
    s.remaining = 1;
    s.async_pending = true;
    s.advanced = true;
    assert!(!s.begin());
}

#[cfg(test)]
mod timing_tests;
