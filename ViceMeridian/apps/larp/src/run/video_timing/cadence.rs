//! Observe native playback deadlines without replacing the movie clock.
use super::*;

#[derive(Clone, Copy, Default)]
pub(super) struct Position {
    pub total: u32,
    pub frame: u32,
    pub rate: u32,
    pub divisor: u32,
}

impl Position {
    fn checked([w,h,total,frame,_,rate,divisor]: [u32; 7]) -> Option<Self> {
        if !(1..=16384).contains(&w) || !(1..=16384).contains(&h)
            || !(1..=total).contains(&frame) || divisor == 0 || rate < divisor
            || u64::from(rate) > 240 * u64::from(divisor) { return None; }
        Some(Self { total, frame, rate, divisor })
    }

    pub fn budget(self) -> u64 {
        (1_000_000 * u64::from(self.divisor)).checked_div(u64::from(self.rate))
            .unwrap_or(33_333).clamp(4_000, 100_000)
    }
}

// Sample only the public BINK prefix during a title call. Invalid or
// unfamiliar layouts leave the cadence unknown. Never write to the handle.
#[cfg(windows)]
pub(super) fn position(movie: usize) -> Option<Position> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> *mut std::ffi::c_void;
        fn ReadProcessMemory(process: *mut std::ffi::c_void, address: *const std::ffi::c_void,
            buffer: *mut std::ffi::c_void, size: usize, read: *mut usize) -> i32;
    }
    if movie < 65536 { return None; }
    let mut fields = [0u32; 7];
    let size = std::mem::size_of_val(&fields);
    let mut read = 0;
    // SAFETY: kernel validates the input range. The output is exactly size bytes.
    let ok = unsafe { ReadProcessMemory(GetCurrentProcess(), movie as *const _,
        fields.as_mut_ptr().cast(), size, &mut read) };
    if ok == 0 || read != size { return None; }
    Position::checked(fields)
}

#[cfg(not(windows))]
pub(super) fn position(_: usize) -> Option<Position> { None }

pub(super) static CLOCK: AtomicUsize = AtomicUsize::new(0);
pub(super) extern "system" fn clock(movie: usize) -> i32 {
    // SAFETY: resolved only for the title's BinkWait export.
    let check: extern "system" fn(usize) -> i32 =
        unsafe { std::mem::transmute(CLOCK.load(Ordering::Acquire)) };
    let result = background::check(movie,|| check(movie));
    let now = Instant::now();
    stream(movie, true, |s| {
        if result == 0 { s.due.get_or_insert(now); } else { s.due = None; }
    });
    record(movie, |c| {
        c.polls += 1;
        c.early += u32::from(result != 0);
    });
    result
}

#[derive(Default)]
pub(super) struct Schedule {
    baseline: u64,
    samples: u8,
    trial: u8,
    total: u64,
    cooldown: u8,
    pub single: bool,
    pub boost: bool,
}

impl Schedule {
    pub fn observe(&mut self, us: u64, position: Position, workers: i32) {
        self.boost = us >= position.budget();
        if self.cooldown != 0 {
            self.cooldown -= 1;
            return;
        }
        if self.single {
            self.trial += 1;
            self.total += us;
            // End a harmful trial early. Recheck after at most 32 frames.
            if us > self.baseline.saturating_mul(2).max(100_000)
                || (self.trial >= 6 && self.total * 10 >= self.baseline * 9 * u64::from(self.trial))
                || self.trial >= 32 {
                self.reset();
            }
        } else if workers > 1 && self.boost {
            self.samples += 1;
            self.total += us;
            if self.samples == 4 {
                self.baseline = self.total / 4;
                self.total = 0;
                self.single = true;
            }
        } else {
            self.total = 0;
            self.samples = 0;
        }
    }

    pub fn reset(&mut self) { *self = Self { cooldown: 30, ..Self::default() }; }
}

// The caller still owns the deadline. For an indefinite wait only, give
// the decoder a bounded chance to finish before entering its long wait.
// A timeout is never a completion. Finite waits and polls pass through.
pub(super) fn synchronized(timeout: i32, budget: u64, mut native: impl FnMut(i32) -> i32) -> i32 {
    if timeout == -1 {
        let slice = (budget / 4).clamp(1000, 8000) as i32;
        let result = native(slice);
        if result != 0 { return result; }
        CATCH_UP.fetch_max(tick() + 40, Relaxed);
    }
    native(timeout)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fractional_clock_preserves_native_units_and_rejects_invalid_headers() {
        let p = Position::checked([1280,720,400,3,2,30000,1001]).unwrap();
        assert_eq!(p.budget(),33366);
        assert!(Position::checked([1280,720,400,401,2,30,1]).is_none());
        assert!(Position::checked([1280,720,400,3,2,30,0]).is_none());
    }
    #[test]
    fn slow_multi_worker_trial_is_bounded_and_recovers() {
        let mut s = Schedule::default();
        for _ in 0..4 { s.observe(60_000, Position::default(), 2); }
        assert!(s.single);
        for _ in 0..6 { s.observe(10_000, Position::default(), 1); }
        assert!(s.single);
        s.observe(150_000, Position::default(), 1);
        assert!(!s.single);
        assert_eq!(s.cooldown, 30);
        for _ in 0..40 { s.observe(60_000, Position::default(), 1); }
        assert!(!s.single);
    }
    #[test]
    fn timeout_is_never_reported_as_completion() {
        let mut calls = Vec::new();
        assert_eq!(synchronized(-1,33333,|us| {calls.push(us); i32::from(us == -1)}),1);
        assert_eq!(calls,[8000,-1]);
        for t in [0,1,4000] {
            assert_eq!(synchronized(t,33333,|us| {assert_eq!(us,t); 0}),0);
        }
        assert_eq!(synchronized(-1,33333,|us| {assert_eq!(us,8000); 7}),7);
    }
}
