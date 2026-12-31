use super::*;
use std::time::Duration;

#[test]
fn pressure_uses_elapsed_milliseconds_across_long_sessions() {
    let start = u32::MAX as u64 - 12;
    let slots = [AtomicU64::new(0)];
    let active = mark_wait(&slots, start).unwrap();
    for (ms, expected) in [(0,false), (32,false), (33,true), (1500,true), (1501,false)] {
        assert_eq!(pressured(&slots, 0, start + ms), expected);
    }
    drop(active);
    assert!(!pressured(&slots, 0, start + 40));
    assert!(pressured(&slots, start + 120, start + 119));
    assert!(!pressured(&slots, start + 120, start + 120));
}

#[test]
fn decoder_thresholds_use_microseconds() {
    for (delay, direct) in [(49_999,false), (50_000,true), (1_020_546,true)] {
        let mut s = Stream::default();
        for _ in 0..2 {
            s.async_pending = true;
            s.waited(delay);
            s.advance();
        }
        assert_eq!(s.begin(), direct);
    }
    for (delay, backoff) in [(15_999,false), (16_000,true)] {
        let mut s = Stream { remaining: 5, ..Default::default() };
        s.decoded(delay, 0);
        assert_eq!(s.cooldown > 0, backoff);
    }
}

#[test]
fn polling_never_completes_a_pending_decode_or_advances_the_movie() {
    let _guard = TEST_EXPORTS.lock().unwrap();
    extern "system" fn poll(_: usize, timeout: i32) -> i32 {
        i32::from(timeout == -1)
    }
    let old = WAIT.swap(poll as *const () as usize, Ordering::AcqRel);
    let movie = 901;
    stream(movie, true, |s| s.async_pending = true);
    for timeout in [0, 1, 33333, 0] {
        assert_eq!(wait(movie, timeout), 0);
    }
    let mut pending = false;
    stream(movie, false, |s| pending = s.async_pending && !s.completed && !s.advanced);
    assert!(pending);
    assert_eq!(wait(movie, -1), 1);
    let mut complete = false;
    stream(movie, false, |s| complete = !s.async_pending && s.completed && !s.advanced);
    assert!(complete);
    WAIT.store(old, Ordering::Release);
    STREAMS.lock().unwrap().retain(|(id,_)| *id != movie);
    MOVIES.lock().unwrap().retain(|m| m.handle != movie);
}

#[test]
fn blocked_native_wait_leaves_other_streams_free() {
    let _guard = TEST_EXPORTS.lock().unwrap();
    static ENTERED: AtomicUsize = AtomicUsize::new(0);
    static RELEASE: AtomicUsize = AtomicUsize::new(0);
    extern "system" fn native(movie: usize, _: i32) -> i32 {
        if movie == 902 {
            ENTERED.store(1, Ordering::Release);
            let since = Instant::now();
            while RELEASE.load(Ordering::Acquire) == 0 {
                if since.elapsed() > Duration::from_secs(3) { return 0; }
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        1
    }
    ENTERED.store(0, Relaxed);
    RELEASE.store(0, Relaxed);
    let old = WAIT.swap(native as *const () as usize, Ordering::AcqRel);
    for id in [902,903] { stream(id, true, |s| s.async_pending = true); }
    let worker = std::thread::spawn(|| wait(902, -1));
    let start = Instant::now();
    while ENTERED.load(Ordering::Acquire) == 0 && start.elapsed() < Duration::from_secs(2) {
        std::thread::yield_now();
    }
    let entered = ENTERED.load(Ordering::Acquire);
    let second = wait(903, 0);
    let mut independent = false;
    stream(902, false, |s| independent = s.async_pending && !s.completed);
    stream(903, false, |s| independent &= !s.async_pending && s.completed);
    RELEASE.store(1, Ordering::Release);
    let first = worker.join().unwrap();
    WAIT.store(old, Ordering::Release);
    STREAMS.lock().unwrap().retain(|(id,_)| ![902,903].contains(id));
    MOVIES.lock().unwrap().retain(|m| ![902,903].contains(&m.handle));
    assert_eq!((entered, first, second, independent), (1,1,1,true));
}

#[cfg(windows)]
#[test]
fn monotonic_ticks_follow_windows_uptime_without_render_callbacks() {
    #[link(name = "kernel32")]
    unsafe extern "system" { fn GetTickCount64() -> u64; }
    // SAFETY: GetTickCount64 takes no arguments and reads Windows uptime.
    let uptime = || unsafe { GetTickCount64() };
    let before = uptime();
    let start = tick();
    let after = uptime();
    for _ in 0..20 {
        std::thread::sleep(Duration::from_millis(50));
        let lo = uptime();
        let elapsed = tick() - start;
        let hi = uptime();
        // System uptime has coarser resolution. Bracket scheduling delays.
        assert!(elapsed + 35 >= lo.saturating_sub(after));
        assert!(elapsed <= hi.saturating_sub(before) + 35);
    }
}

#[cfg(windows)]
#[test]
fn video_timing_native_position_and_due_results_are_read_only() {
    let _guard = TEST_EXPORTS.lock().unwrap();
    let fields = [1280u32, 720, 240, 101, 100, 24_000, 1_001];
    let movie = fields.as_ptr() as usize;
    let p = cadence::position(movie).unwrap();
    assert_eq!((p.frame,p.rate,p.divisor),(101,24_000,1_001));
    assert!(cadence::position(0).is_none());
    extern "system" fn due(_:usize)->i32 { 0 }
    extern "system" fn early(_:usize)->i32 { 1 }
    let old = cadence::CLOCK.swap(due as *const () as usize,Ordering::AcqRel);
    let due_result = cadence::clock(movie);
    let mut seen = false;
    stream(movie,false,|s| seen = s.due.is_some());
    cadence::CLOCK.store(early as *const () as usize,Ordering::Release);
    let early_result = cadence::clock(movie);
    stream(movie,false,|s| seen &= s.due.is_none());
    cadence::CLOCK.store(old,Ordering::Release);
    STREAMS.lock().unwrap().retain(|(id,_)| *id != movie);
    MOVIES.lock().unwrap().retain(|m| m.handle != movie);
    assert_eq!((due_result, early_result, seen), (0,1,true));
    assert_eq!(fields[3],101);
}

#[test]
fn video_timing_reduces_only_the_next_eligible_async_submission() {
    let _guard = TEST_EXPORTS.lock().unwrap();
    extern "system" fn dispatch(_:usize,_:*const u32,n:i32)->i32 { n }
    let old = SUBMIT.swap(dispatch as *const () as usize,Ordering::AcqRel);
    let movie = 940;
    let workers = [1u32,2];
    stream(movie,true,|s| {
        for _ in 0..4 { s.schedule.observe(70_000, cadence::Position::default(),2); }
        s.advanced = true;
    });
    let reduced = submit(movie,workers.as_ptr(),2);
    let pending = submit(movie,workers.as_ptr(),2);
    let independent = submit(movie+1,workers.as_ptr(),2);
    SUBMIT.store(old,Ordering::Release);
    STREAMS.lock().unwrap().retain(|(id,_)| ![movie,movie+1].contains(id));
    MOVIES.lock().unwrap().retain(|m| ![movie,movie+1].contains(&m.handle));
    assert_eq!((reduced,pending,independent),(1,2,2));
}
