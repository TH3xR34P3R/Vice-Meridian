//! Map elapsed time to a native movie position on the title's own thread.
//! Never touch frame buffers or start another worker on a title-owned movie.
use super::*;
use cadence::Position;

pub(super) static GOTO: AtomicUsize = AtomicUsize::new(0);
pub(super) static PAUSE: AtomicUsize = AtomicUsize::new(0);

#[derive(Default)]
pub(super) struct Timeline {
    anchor: Option<(Instant, Position)>,
    last: Option<(Instant, u32)>,
    pub(super) paused: bool,
    disabled: bool,
    costly: u8,
    late: u8,
}

impl Timeline {
    pub(super) fn reset(&mut self) {
        self.anchor = None;
        self.last = None;
        self.late = 0;
    }

    fn target(&mut self, now: Instant, p: Position, boundary: bool) -> Option<u32> {
        if self.paused || self.disabled || p.rate == 0 || p.divisor == 0 || p.frame == 0 || p.frame > p.total {
            self.reset();
            return None;
        }
        let continuous = boundary && self.last.is_some_and(|(t, f)|
            now.saturating_duration_since(t).as_millis() < 750 && f.checked_add(1) == Some(p.frame));
        if !continuous || self.anchor.is_some_and(|(_,a)|
            (a.total,a.rate,a.divisor) != (p.total,p.rate,p.divisor)) {
            self.reset();
        }
        self.last = Some((now,p.frame));
        let (base,first) = *self.anchor.get_or_insert((now,p));
        // Derive each target from the origin. Absolute rational arithmetic
        // avoids losing fractional frames at every update (including 29.97).
        let elapsed = now.saturating_duration_since(base).as_nanos();
        let frames = elapsed * u128::from(p.rate) / (1_000_000_000 * u128::from(p.divisor));
        let due = u128::from(first.frame) + frames;
        if due <= u128::from(p.frame) {
            self.late = 0;
            return None;
        }
        self.late = self.late.saturating_add(1);
        // Ignore isolated jitter. Keep the last two frames and all end/loop
        // transitions under native control. Bound work after stalls.
        if self.late < 2 { return None; }
        let target = due.min(u128::from(p.frame.saturating_add(8)))
            .min(u128::from(p.total.saturating_sub(2))) as u32;
        (target > p.frame).then_some(target)
    }

    fn applied(&mut self, target: u32, actual: Option<u32>, us: u64) {
        if actual != Some(target) || us >= 100_000 {
            self.disabled = true;
        }
        self.costly = if us >= 33_333 { self.costly.saturating_add(1) } else { 0 };
        if self.costly >= 3 { self.disabled = true; }
        if let Some((_,f)) = &mut self.last { *f = target; }
    }
}

pub(super) extern "system" fn pause(movie: usize, pause: i32) -> i32 {
    // SAFETY: only bound to BinkPause, with its original ABI.
    let native: extern "system" fn(usize,i32)->i32 =
        unsafe { std::mem::transmute(PAUSE.load(Ordering::Acquire)) };
    background::detach(movie,false);
    let result = native(movie,pause);
    stream(movie,true,|s| {
        if s.timeline.paused != (pause != 0) {
            s.timeline.reset();
            s.timeline.paused = pause != 0;
            s.due = None;
        }
    });
    result
}

pub(super) extern "system" fn seek(movie: usize, frame: u32, flags: i32) {
    background::detach(movie,false);
    stream(movie,false,|s| { s.timeline.reset(); s.due = None; });
    // SAFETY: only bound to BinkGoto, with its original ABI.
    let native: extern "system" fn(usize,u32,i32) =
        unsafe { std::mem::transmute(GOTO.load(Ordering::Acquire)) };
    native(movie,frame,flags);
}

pub(super) fn align(movie: usize, mut p: Position, valid: bool) -> Position {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    let address = GOTO.load(Ordering::Acquire);
    if !valid || address == 0 || p.frame == 0 ||
        [&NEXT,&WAIT,&PAUSE,&CLOSE,&cadence::CLOCK].iter().any(|slot| slot.load(Ordering::Acquire)==0) ||
        !*ENABLED.get_or_init(|| std::env::var("MERIDIAN_VIDEO_REALTIME").as_deref()!=Ok("0")) {
        return p;
    }
    let mut target = None;
    stream(movie,false,|s| {
        if s.async_pending || s.direct_ready || s.due.is_none() { s.timeline.reset(); return; }
        // Drop startup debt instead of issuing a blocking BinkGoto
        // or carrying the debt into the first post-transition submit.
        // Explicit title seeks and native skip decisions are untouched.
        if background::transition(s.overlapping,p) {
            s.timeline.reset();
            return;
        }
        target = s.timeline.target(Instant::now(),p,s.advanced);
    });
    let Some(frame) = target else { return p; };
    // SAFETY: the original title BinkGoto. Only on the submitting thread,
    // after native wait/advance and a due clock check, before the next
    // async job. Let Bink handle inter-frame references and sound.
    let native: extern "system" fn(usize,u32,i32) = unsafe { std::mem::transmute(address) };
    let start = Instant::now();
    native(movie,frame,0);
    let us = start.elapsed().as_micros() as u64;
    let actual = cadence::position(movie);
    let mut disabled = false;
    stream(movie,false,|s| {
        s.timeline.applied(frame,actual.map(|q|q.frame),us);
        disabled = s.timeline.disabled;
    });
    record(movie,|c| {
        c.corrections += 1;
        c.correction_us = c.correction_us.max(us);
        c.clock_off |= disabled;
        if let Some(q) = actual { c.extra_frames += q.frame.saturating_sub(p.frame); }
    });
    if let Some(q) = actual { p = q; }
    p
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    fn pos(frame:u32)->Position { Position { frame, rate:30, divisor:1, total:3000 } }

    fn simulate(rate:u32,divisor:u32, updates:&[u64]) -> u32 {
        let start=Instant::now();
        let mut clock=Timeline::default();
        let mut p=Position {rate, divisor, frame:1, total:100_000};
        clock.target(start,p,false);
        for &us in updates {
            p.frame+=1;
            if let Some(f)=clock.target(start+Duration::from_micros(us),p,true) {
                assert!(f>p.frame && f-p.frame<=8);
                clock.applied(f,Some(f),10);
                p.frame=f;
            }
        }
        p.frame-1
    }

    #[test]
    fn video_timing_wall_time_independent_of_request_frequency() {
        for fps in [6,8,9,15,18,24,30] {
            let updates:Vec<_>=(1..=30*fps).map(|i|i*1_000_000/fps).collect();
            assert!(simulate(30,1,&updates).abs_diff(900)<=1,"{fps}");
        }
        let updates:Vec<_>=(1..=8000).map(|i|i*125_000).collect();
        assert!(simulate(30000,1001,&updates).abs_diff(29970)<=1);
    }

    #[test]
    fn video_timing_jitter_does_not_accumulate_drift() {
        let updates:Vec<_>=(1..=240).map(|i|i*125_000 + (i%4)*16_000).collect();
        assert!(simulate(30,1,&updates).abs_diff(900)<=1);
    }

    #[test]
    fn video_timing_pause_gap_loop_seek_and_end_guard() {
        let mut t=Timeline::default();
        let start=Instant::now();
        let at=|ms|start+Duration::from_millis(ms);
        assert_eq!(t.target(start,pos(1),false),None);
        assert_eq!(t.target(at(120),pos(2),true),None);
        t.paused=true;
        assert_eq!(t.target(at(240),pos(3),true),None);
        t.paused=false;
        assert_eq!(t.target(at(360),pos(4),true),None);
        assert_eq!(t.target(at(480),pos(5),true),None);
        assert_eq!(t.target(at(600),pos(6),true),Some(11));
        t.applied(11,Some(11),500);
        assert_eq!(t.target(at(1800),pos(12),true),None);
        assert_eq!(t.target(at(1900),pos(2994),true),None);
        assert_eq!(t.target(at(2020),pos(2995),true),None);
        assert_eq!(t.target(at(2140),pos(2996),true),Some(2998));
        t.applied(2998,Some(2998),1);
        assert_eq!(t.target(at(2260),pos(2999),true),None);
        assert_eq!(t.target(at(2380),pos(3000),true),None);
        assert_eq!(t.target(at(2500),pos(1),true),None);
    }

    #[test]
    fn video_timing_expensive_or_inexact_seek_disables_only_that_stream() {
        for (actual,cost) in [(Some(3),1),(None,1),(Some(8),100_000)] {
            let mut t=Timeline::default();
            t.applied(8,actual,cost);
            assert!(t.disabled);
        }
        let mut t=Timeline::default();
        for _ in 0..3 { t.applied(8,Some(8),40_000); }
        assert!(t.disabled && !Timeline::default().disabled);
    }

    #[cfg(windows)]
    #[test]
    fn video_timing_native_seek_only_after_completion_and_due_check() {
        let _lock=TEST_EXPORTS.lock().unwrap();
        extern "system" fn fake(movie:usize,frame:u32,_:i32) {
            // SAFETY: the test owns this seven-word mock movie until cleanup.
            unsafe { (movie as *mut u32).add(3).write(frame); }
        }
        let mut fields=[1280u32,720,3000,3,2,30,1];
        let m=fields.as_mut_ptr() as usize;
        let slots=[&GOTO,&NEXT,&WAIT,&PAUSE,&CLOSE,&cadence::CLOCK];
        let old=slots.map(|slot|slot.swap(fake as *const () as usize,Ordering::AcqRel));
        let now=Instant::now();
        let prime=|s:&mut Stream| {
            s.timeline.reset();
            s.timeline.target(now-Duration::from_millis(250),pos(1),false);
            s.timeline.target(now-Duration::from_millis(125),pos(2),true);
            s.advanced=true;
            s.due=Some(now);
        };
        stream(m,true,|s|{prime(s);s.async_pending=true;});
        let pending=align(m,pos(3),true);
        stream(m,false,|s|{prime(s);s.async_pending=false;s.due=None;});
        let early=align(m,pos(3),true);
        stream(m,false,prime);
        let changed=align(m,pos(3),true);
        for (slot,value) in slots.into_iter().zip(old) {slot.store(value,Ordering::Release);}
        STREAMS.lock().unwrap().retain(|(id,_)|*id!=m);
        MOVIES.lock().unwrap().retain(|v|v.handle!=m);
        assert_eq!((pending.frame,early.frame),(3,3));
        assert!(changed.frame>=8 && changed.frame<=11);
        assert_eq!(changed.frame,fields[3]);
    }
}
