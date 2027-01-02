//! One latest frame per movie. Producer ownership begins only after the
//! title releases the previous frame with NextFrame. Submission transfers
//! ownership back until the next release, including the entire GPU upload.
use super::*;
use cadence::Position;
use std::sync::{Arc, Condvar};
use std::time::Duration;

static LIVE: AtomicUsize = AtomicUsize::new(0);
static SHUTTING_DOWN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static FREE: AtomicUsize = AtomicUsize::new(0);
static REGISTER: AtomicUsize = AtomicUsize::new(0);
static VOLUME: AtomicUsize = AtomicUsize::new(0);
static LOOPING: AtomicUsize = AtomicUsize::new(0);
static INFO: AtomicUsize = AtomicUsize::new(0);
static KEY: AtomicUsize = AtomicUsize::new(0);

fn enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    !cfg!(test) && !SHUTTING_DOWN.load(Relaxed) && *ENABLED.get_or_init(||
        std::env::var("MERIDIAN_VIDEO_BACKGROUND").as_deref()!=Ok("0") &&
        std::env::var("MERIDIAN_VIDEO_DIRECT_DECODE").as_deref()!=Ok("1"))
        && [&DECODE,&NEXT,&WAIT,&CLOSE,&SUBMIT,&realtime::PAUSE,&realtime::GOTO,
            &cadence::CLOCK,&FREE,&REGISTER].iter().all(|v|v.load(Ordering::Acquire)!=0)
}

// Per movie. Only switch after a completed picture, at the next release.
// Keep the producer parked during native playback; no second decoder owns
// the registered buffers. Native polls, failed waits and pauses are not samples.
#[derive(Default)]
pub(super) struct Route {
    native:bool,
    late:u8,
    delivered:u8,
    retry_after:u8,
    slow_worker:u8,
    fast:u8,
}

impl Route {
    pub(super) fn native(&self)->bool { self.native }

    // Only sustained decoder cost is evidence that parallel native decoding
    // might win. A parked submitter or a delayed wakeup is not such evidence.
    fn observe_decode(&mut self,decode_us:u64,assisted:bool)->bool {
        if self.native {return false;}
        if assisted || decode_us<=33_334 {
            self.slow_worker=0;
        } else {
            self.slow_worker=self.slow_worker.saturating_add(1);
        }
        if self.slow_worker<3 {
            self.delivered=self.delivered.saturating_add(1);
            return false;
        }
        self.slow_worker=0;
        self.observe_worker(decode_us)
    }

    fn observe_worker(&mut self,us:u64)->bool {
        if self.native {return false;}
        self.delivered=self.delivered.saturating_add(1);
        // Try the title's own parallel decoder again periodically or
        // immediately after a costly handoff. Back off after a failed trial.
        // A single slow handoff must not defeat backoff after a failed trial.
        if self.delivered<self.retry_after || (us<66_667 && self.delivered<12) {return false;}
        self.native=true;
        self.delivered=0;
        self.fast=0;
        self.late=0;
        true
    }

    pub(super) fn observe_native(&mut self,us:u64,budget:u64)->bool {
        if !self.native {return false;}
        if us<=budget {
            self.late=self.late.saturating_sub(1);
            self.fast=self.fast.saturating_add(1);
            if self.fast>=16 {self.retry_after=0;}
            return false;
        }
        let stable=self.fast>=16;
        self.fast=0;
        self.late=self.late.saturating_add(1);
        // A previously healthy stream gets one isolated hitch, never a
        // second consecutive miss or a half-second freeze.
        if stable && us<500_000 {return false;}
        if us<budget.saturating_mul(3) && self.late<2 {return false;}
        self.native=false;
        self.retry_after=self.retry_after.max(12).saturating_mul(2).min(96);
        true
    }
}

#[derive(Default)]
pub(super) struct Detector {
    last: Option<Instant>,
    late: u8,
    failed: bool,
}

// R1.46 showed costly synchronous catch-up seeks in the first
// second of overlapping 30 Hz clips. Prefer sequential preparation.
pub(super) fn transition(overlapping: bool, p: Position) -> bool {
    overlapping && (1..=30).contains(&p.frame) && p.frame < p.total.saturating_sub(2)
        && p.divisor != 0 && u64::from(p.rate) == 30 * u64::from(p.divisor)
}

impl Detector {
    fn sample(&mut self, now:Instant, p:Position) -> bool {
        if self.failed || p.frame==0 || p.frame>=p.total.saturating_sub(2) ||
            p.divisor==0 || u64::from(p.rate)!=30*u64::from(p.divisor) {
            self.last=None;
            self.late=0;
            return false;
        }
        if let Some(t)=self.last {
            let ms=now.saturating_duration_since(t).as_millis();
            self.late=if (50..750).contains(&ms) {self.late.saturating_add(1)} else {0};
        }
        self.last=Some(now);
        self.late>=2
    }
}

const CONSUMER_IDLE:Duration=Duration::from_millis(750);
#[derive(Default)]
struct Consumer {
    guard:Option<larp_hle::modules::placement::VideoConsumer>,
    deadline:Option<Instant>,
    slow:Option<Instant>,
}

impl Consumer {
    fn observe(&mut self,now:Instant,resume_us:u64) {
        if resume_us>=33_334 {self.slow=Some(now);}
    }

    fn due(&self,now:Instant)->bool {
        self.deadline.is_none() && self.slow.is_some_and(|t|now.saturating_duration_since(t)<CONSUMER_IDLE)
    }

    fn enter(&mut self,now:Instant)->(bool,bool) {
        // One consumer per movie. Do not raise unrelated pool threads or
        // retry every frame when the caller is already at the title cap.
        let attempt=self.due(now);
        if attempt {
            self.slow=None;
            self.guard=larp_hle::modules::placement::VideoConsumer::start();
            self.deadline=Some(now+CONSUMER_IDLE);
        }
        let held=self.guard.as_ref().is_some_and(|g|g.current());
        if held {self.deadline=Some(now+CONSUMER_IDLE);}
        (attempt,held)
    }

    fn expire(&mut self,now:Instant) {
        if self.deadline.is_some_and(|t|now>=t) {*self=Self::default();}
    }
}

#[derive(Default)]
struct Slot {
    consumer:Consumer,
    position: Position,
    active: bool,
    requested: bool,
    prefetch: bool,
    fast_run: u8,
    last_cost: u64,
    requested_at: Option<Instant>,
    started_at: Option<Instant>,
    finished_at: Option<Instant>,
    slow_decodes: u8,
    assist_cooldown: u8,
    ready: bool,
    ended: bool,
    failed: bool,
    produced: u32,
    peak_us: u64,
    generation: Option<(Instant,u32)>,
    deadline: Option<Instant>,
}

impl Slot {
    fn release(&mut self, now:Instant, p:Position) {
        if self.failed || self.ended || self.active || p.frame==0 || p.frame>=p.total.saturating_sub(1)
            || p.divisor==0 || u64::from(p.rate)!=30*u64::from(p.divisor) {return;}
        if self.position.frame.checked_add(1)!=Some(p.frame) || self.position.total!=p.total ||
            self.deadline.is_none_or(|t|now>=t) {
            self.fast_run=0;
            self.generation=None;
        }
        self.generation.get_or_insert((now,p.frame));
        self.deadline=Some(now+Duration::from_millis(250));
        self.position=p;
        // Do not replay an unbounded backlog after a stall. Keep at most
        // three extra frame intervals of debt, preserving consecutive decode.
        if let Some((origin,base)) = self.generation {
            let due = now.saturating_duration_since(origin).as_nanos()*30/1_000_000_000;
            if due > u128::from(p.frame.saturating_sub(base))+3 {
                // Retain two due intervals instead of resetting playback to zero debt.
                self.generation=Some((now.checked_sub(Duration::from_nanos(66_666_667)).unwrap_or(now),p.frame));
            }
        }
        self.assist_cooldown=self.assist_cooldown.saturating_sub(1);
        self.requested_at=None;
        self.started_at=None;
        self.finished_at=None;
        self.requested=false;
        self.active=true;
        self.ready=false;
        self.produced=0;
        self.peak_us=0;
    }

    // NextFrame has relinquished this buffer. Prepare only that frame early.
    // A second decode still needs the following presentation deadline.
    fn producer_delay(&mut self, now:Instant)->Option<Duration> {
        let delay=self.delay(now)?;
        Some(if self.prefetch && !self.ready { Duration::ZERO } else { delay })
    }

    fn clock_ready(&self, now:Instant)->bool {
        if !self.ready {return false;}
        if !self.prefetch {return true;}
        let Some((origin,base))=self.generation else {return false};
        let n=self.position.frame.saturating_sub(base);
        now.saturating_duration_since(origin).as_nanos()*30 >= u128::from(n)*1_000_000_000
    }

    fn delay(&mut self, now:Instant)->Option<Duration> {
        if !self.active || self.failed {return None;}
        let (start,base)=self.generation?;
        let p=self.position;
        if now>=self.deadline? || (self.ready && p.frame>=p.total.saturating_sub(1)) {
            self.active=false;
            return None;
        }
        // Only the game can request preparation of this current frame.
        // Never advance the next frame before its original deadline.
        if self.requested && !self.ready {return Some(Duration::ZERO);}
        let n=p.frame.saturating_sub(base)+u32::from(self.ready);
        let due=Duration::from_nanos((u64::from(n)*1_000_000_000).div_ceil(30));
        Some(due.saturating_sub(now.saturating_duration_since(start)))
    }
}

#[derive(Default)]
struct Shared {
    // Wake hint only. The mutex still decides ownership and validity.
    completions: AtomicUsize,
    submitting: std::sync::atomic::AtomicBool,
    slot: Mutex<Slot>,
    wake: Condvar,
}

pub(super) struct Worker {
    shared: Arc<Shared>,
    thread: Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl Worker {
    fn start(movie:usize)->Option<Arc<Self>> {
        if LIVE.fetch_update(Ordering::AcqRel,Relaxed,|n|(n<2).then_some(n+1)).is_err(){return None;}
        let shared=Arc::new(Shared::default());
        let worker=shared.clone();
        let thread=std::thread::Builder::new().name("meridian-video".into()).spawn(move||{
            struct Permit;
            impl Drop for Permit {fn drop(&mut self){LIVE.fetch_sub(1,Ordering::Release);}}
            let _permit=Permit;
            larp_hle::modules::placement::with_video_producer(|| {
                // SAFETY: the resolver populated the original ABI slots before
                // activation. Close and teardown join us before releasing the DLL.
                let decode:extern "system" fn(usize)->i32=unsafe{std::mem::transmute(DECODE.load(Ordering::Acquire))};
                let next:extern "system" fn(usize)=unsafe{std::mem::transmute(NEXT.load(Ordering::Acquire))};
                run(&worker,||next(movie),||decode(movie),||cadence::position(movie));
            });
        });
        match thread {
            Ok(t)=>Some(Arc::new(Self{shared,thread:Mutex::new(Some(t))})),
            Err(_)=>{LIVE.fetch_sub(1,Ordering::Release);None}
        }
    }

    fn stop(&self) {
        let mut thread=self.thread.lock().unwrap_or_else(|e|e.into_inner());
        if let Some(t)=thread.take(){
            self.shared.slot.lock().unwrap_or_else(|e|e.into_inner()).ended=true;
            self.shared.wake.notify_all();
            let _=t.join();
        }
    }
}

impl Drop for Worker { fn drop(&mut self){self.stop();} }

// Only called under the per-movie slot lock. Native frame transitions
// stay sequential, including the reference frames used by the audio track.
fn decode_one(s:&mut Slot,next:&impl Fn(),decode:&impl Fn()->i32,position:&impl Fn()->Option<Position>) {
        let expected=s.position.frame+u32::from(s.ready);
        let began=Instant::now();
        if s.requested {s.started_at=Some(began);}
        if s.ready {next();}
        let result=decode();
        let us=began.elapsed().as_micros() as u64;
        s.last_cost=us;
        s.fast_run=if us<4_000 {s.fast_run.saturating_add(1)} else {0};
        if s.fast_run>=3 && s.prefetch && streamlined() {s.assist_cooldown=0;}
        s.peak_us=s.peak_us.max(us);
        s.ready=false;
        if let Some(p)=position().filter(|p|p.frame==expected && p.total==s.position.total &&
            p.rate==s.position.rate && p.divisor==s.position.divisor) {
            s.position=p;
            if result==0 {s.ready=true;s.produced+=1;}
        }
        // One long decode (e.g. disk I/O) must not disable the worker
        // until the movie closes. Invalid output still fails immediately.
        s.slow_decodes=if us>=150_000 {s.slow_decodes.saturating_add(1)} else {0};
        if !s.ready || s.slow_decodes>=2 {s.active=false;s.failed=true;}
}

// A due frame is exclusively ours while the slot lock is held. Do not
// schedule another thread just to block on its wakeup. Stop adding work
// after 6 ms, even if more frames are overdue. Native calls cannot be
// preempted, so leave expensive streams to the worker on subsequent frames.
fn assist(s:&mut Slot,next:impl Fn(),decode:impl Fn()->i32,position:impl Fn()->Option<Position>) -> u32 {
    if s.ended || s.assist_cooldown!=0 || s.requested {return 0;}
    let start=Instant::now();
    let mut count=0;
    let limit=if s.ready {2} else {3};
    while count<limit && start.elapsed()<Duration::from_millis(6) &&
        s.delay(Instant::now())==Some(Duration::ZERO) {
        decode_one(s,&next,&decode,&position);
        count+=1;
        if s.peak_us>=8000 || s.failed {
            s.assist_cooldown=31;
            break;
        }
    }
    count
}

// The submitter owns the exclusive slot. If the worker has not begun
// and recent frames were cheap, service precisely the requested frame.
// No NextFrame, clock change, or catch-up loop on this path.
fn finish_current(s:&mut Slot,decode:impl Fn()->i32,position:impl Fn()->Option<Position>)->u32 {
    if !s.prefetch || s.ended || s.ready || s.assist_cooldown!=0 || s.fast_run<2 ||
        s.delay(Instant::now())!=Some(Duration::ZERO) {return 0;}
    decode_one(s,&||unreachable!(),&decode,&position);
    if s.last_cost>=8_000 || s.failed {s.assist_cooldown=31;}
    1
}

fn worker_only()->bool {
    static ON:OnceLock<bool>=OnceLock::new();
    *ON.get_or_init(||std::env::var("MERIDIAN_VIDEO_WORKER_ONLY").as_deref()!=Ok("0"))
}

fn assist_native(movie:usize,slot:&mut Slot)->u32 {
    static ON:OnceLock<bool>=OnceLock::new();
    if cfg!(test) || !*ON.get_or_init(||std::env::var("MERIDIAN_VIDEO_ASSIST").as_deref()!=Ok("0")) {
        return 0;
    }
    let (next,decode)=(NEXT.load(Ordering::Acquire),DECODE.load(Ordering::Acquire));
    if next==0 || decode==0 {return 0;}
    // SAFETY: same validated exports as the worker. The slot guard keeps
    // the worker, close, seek and buffer registration out until this returns.
    let next:extern "system" fn(usize)=unsafe{std::mem::transmute(next)};
    let decode:extern "system" fn(usize)->i32=unsafe{std::mem::transmute(decode)};
    if slot.prefetch && streamlined() {
        return finish_current(slot,||decode(movie),||cadence::position(movie));
    }
    assist(slot,||next(movie),||decode(movie),||cadence::position(movie))
}

// The per-movie lock serializes the original calls. Never hold the global
// stream registry while waiting on a decoder or the driver.
fn park(shared:&Shared,s:std::sync::MutexGuard<'_,Slot>) {
    if let Some(deadline)=s.consumer.deadline {
        let idle=deadline.saturating_duration_since(Instant::now());
        drop(shared.wake.wait_timeout(s,idle).unwrap_or_else(|e|e.into_inner()));
    } else {
        drop(shared.wake.wait(s).unwrap_or_else(|e|e.into_inner()));
    }
}

fn run(shared:&Shared, next:impl Fn(), decode:impl Fn()->i32, position:impl Fn()->Option<Position>) {
    loop {
        let mut s=shared.slot.lock().unwrap_or_else(|e|e.into_inner());
        if s.ended {s.consumer=Consumer::default();return;}
        s.consumer.expire(Instant::now());
        if s.ready && shared.submitting.load(Ordering::Acquire) {
            // Submit is waiting for this very buffer. Do not reacquire
            // it for another frame before the consumer takes ownership.
            s.active=false;
        }
        match s.producer_delay(Instant::now()) {
            None=>{park(shared,s);continue;}
            Some(d) if !d.is_zero()=>{
                drop(shared.wake.wait_timeout(s,d).unwrap_or_else(|e|e.into_inner()));continue;
            }
            _=>{}
        }
        decode_one(&mut s,&next,&decode,&position);
        if s.requested {
            s.finished_at=Some(Instant::now());
            s.active=false;
            shared.completions.fetch_add(1,Ordering::Release);
            shared.wake.notify_all();
            // Relinquish the slot atomically with parking. The consumer now
            // has no producer racing it to reacquire the completed buffer.
            park(shared,s);
            continue;
        }
        drop(s);
        // Allow title calls to take the lock even when catching up.
        std::thread::yield_now();
    }
}

fn worker(movie:usize)->Option<Arc<Worker>> {
    let mut w=None;
    stream(movie,false,|s|w=s.worker.clone());
    w
}

// Once a completed frame is due, do not ask Bink about the following
// frame. The worker has already decoded the current one on its deadline.
pub(super) fn check(movie:usize, native:impl FnOnce()->i32)->i32 {
    let Some(w)=worker(movie) else {return native()};
    let s=w.shared.slot.lock().unwrap_or_else(|e|e.into_inner());
    if !s.ready { native() } else { i32::from(!s.clock_ready(Instant::now())) }
}

pub(super) fn serialize<T>(movie:usize, call:impl FnOnce()->T)->T {
    let w=worker(movie);
    let _guard=w.as_ref().map(|w|w.shared.slot.lock().unwrap_or_else(|e|e.into_inner()));
    call()
}

pub(super) fn release(movie:usize) {
    if !enabled(){return;}
    let Some(p)=cadence::position(movie) else{return};
    let mut start=false;
    let mut available=false;
    stream(movie,false,|s|{
        available=s.advanced && !s.async_pending && !s.timeline.paused && !s.route.native();
        if available && s.worker.is_none() {
            start=s.detector.sample(Instant::now(),p)
                || (transition(s.overlapping,p) && s.detector.late == 1 && !s.detector.failed);
        }
    });
    if !available{return;}
    if start {
        let fresh=Worker::start(movie);
        stream(movie,false,|s|if s.worker.is_none() && !SHUTTING_DOWN.load(Ordering::Acquire){s.worker=fresh.clone();});
    }
    if let Some(w)=worker(movie) {
        static PREFETCH: OnceLock<bool> = OnceLock::new();
        let mut slot=w.shared.slot.lock().unwrap_or_else(|e|e.into_inner());
        slot.prefetch=*PREFETCH.get_or_init(||std::env::var("MERIDIAN_VIDEO_PREFETCH").as_deref()!=Ok("0"));
        slot.release(Instant::now(),p);
        drop(slot);
        w.shared.wake.notify_one();
    }
}

fn claim_current(slot:&mut Slot,now:Instant)->bool {
    if slot.ready || slot.ended || slot.requested {return false;}
    let Some(wait)=slot.delay(now) else {return false};
    if wait.is_zero() || (!slot.prefetch && wait>Duration::from_nanos(33_333_334)) {return false;}
    // This is preparation on explicit submit, not permission to advance
    // or present early. The title continues to own the playback clock.
    slot.requested=true;
    true
}

fn configured_poll_us(raw:Option<&str>)->u64 {
    raw.and_then(|v|v.parse::<u64>().ok()).unwrap_or(0).min(3500)
}

fn poll_window()->Duration {
    static WINDOW:OnceLock<Duration>=OnceLock::new();
    *WINDOW.get_or_init(|| {
        Duration::from_micros(configured_poll_us(std::env::var("MERIDIAN_VIDEO_POLL_US").ok().as_deref()))
    })
}

fn relax() {
    for _ in 0..32 {std::hint::spin_loop();}
}

// Do not park on a frame that is about to finish. Never hold the slot
// during polling, and never read a native buffer without its guard.
fn acquire(shared:&Shared,until:Instant)->std::sync::MutexGuard<'_,Slot> {
    loop {
        match shared.slot.try_lock() {
            Ok(slot)=>return slot,
            Err(std::sync::TryLockError::Poisoned(e))=>return e.into_inner(),
            Err(std::sync::TryLockError::WouldBlock)=>{}
        }
        if Instant::now()>=until {
            return shared.slot.lock().unwrap_or_else(|e|e.into_inner());
        }
        relax();
    }
}

#[cfg(test)]
fn handoff<'a>(shared:&'a Shared, slot:std::sync::MutexGuard<'a,Slot>, budget:Duration)
    -> (std::sync::MutexGuard<'a,Slot>,bool) {
    let (slot,asked,_)=transfer(shared,slot,budget,Instant::now()+poll_window());
    (slot,asked)
}

fn transfer<'a>(shared:&'a Shared, mut slot:std::sync::MutexGuard<'a,Slot>, budget:Duration, until:Instant)
    -> (std::sync::MutexGuard<'a,Slot>,bool,bool) {
    if budget.is_zero() || slot.ready || slot.ended ||
        slot.delay(Instant::now())!=Some(Duration::ZERO) {
        return (slot,false,false);
    }
    let wait=move || {
        let start=Instant::now();
        let deadline=until.min(start+budget);
        slot.requested=true;
        slot.requested_at=Some(start);
        let sequence=shared.completions.load(Ordering::Acquire);
        let poll=slot.prefetch && deadline>start;
        shared.wake.notify_all();
        if poll {
            drop(slot);
            while shared.completions.load(Ordering::Acquire)==sequence && Instant::now()<deadline {
                relax();
            }
            slot=acquire(shared,deadline);
        }
        let hit=poll && slot.ready && !slot.failed && !slot.ended && Instant::now()<=deadline;
        let remaining=budget.saturating_sub(start.elapsed());
        if !remaining.is_zero() && slot.active && !slot.ready && !slot.failed && !slot.ended {
            (slot,_)=shared.wake.wait_timeout_while(slot,remaining,|s|
                s.active && !s.ready && !s.failed && !s.ended
            ).unwrap_or_else(|e|e.into_inner());
        }
        slot.requested=false;
        slot.active=false;
        (slot,true,hit)
    };
    wait()
}

// The producer retains its own video scheduling policy. Changing the
// consumer priority every frame risks preemption on the way back down.
// Keep the previous scope available for controlled comparisons only.
fn priority_requested(value:Option<&str>)->bool {
    value==Some("1")
}

fn scheduled<T>(priority:bool,wait:impl FnOnce()->T)->T {
    if priority {larp_hle::modules::placement::with_video_handoff(wait)}
    else {wait()}
}

// These are consecutive intervals of ONE transfer, unlike the independent
// maxima. Exit includes priority restoration only in comparison mode.
#[derive(Default,Clone,Copy)]
pub(super) struct HandoffPhases {
    pub(super) lock:u64,
    pub(super) transfer:u64,
    pub(super) unlock:u64,
    pub(super) exit:u64,
    pub(super) priority:bool,
    pub(super) requested:bool,
}

impl HandoffPhases {
    fn record(self,c:&mut Counts) {
        let total=self.lock+self.transfer+self.unlock+self.exit;
        if total>c.handoff_peak_us {
            c.handoff_peak_us=total;
            c.worst=self;
        }
    }
}

fn streamlined()->bool {
    static ON:OnceLock<bool>=OnceLock::new();
    *ON.get_or_init(||std::env::var("MERIDIAN_VIDEO_FAST_HANDOFF").as_deref()!=Ok("0"))
}

fn recovery_enabled()->bool {
    static ON:OnceLock<bool>=OnceLock::new();
    *ON.get_or_init(||std::env::var("MERIDIAN_VIDEO_RECOVERY").as_deref()!=Ok("0"))
}

pub(super) fn take(movie:usize)->Option<Position> {
    let w=worker(movie)?;
    static WINDOW: OnceLock<Duration> = OnceLock::new();
    let budget=*WINDOW.get_or_init(|| if std::env::var("MERIDIAN_VIDEO_HANDOFF").as_deref()==Ok("0"){
        Duration::ZERO
    } else {Duration::from_millis(6)});
    // Include lock acquisition and wake-up in the existing renderer relief
    // window. Short handoffs never reach the pressure threshold.
    static PRIORITY:OnceLock<bool>=OnceLock::new();
    let priority=*PRIORITY.get_or_init(||priority_requested(
        std::env::var("MERIDIAN_VIDEO_HANDOFF_PRIORITY").ok().as_deref()));
    static CONTINUOUS:OnceLock<bool>=OnceLock::new();
    let continuous=!cfg!(test) && !priority && *CONTINUOUS.get_or_init(||
        std::env::var_os("MERIDIAN_VIDEO_HANDOFF_PRIORITY").is_none() &&
        std::env::var("MERIDIAN_VIDEO_CONSUMER").as_deref()!=Ok("0"));
    let mut admission=(false,false);
    let _waiting=mark_wait(&WAITING,tick());
    let started=Instant::now();
    let until=started+budget.min(poll_window());
    let (ready,p,n,peak,failed,requested,poll_hit,lock_us,assisted,assist_us,early,
        active,buffered,dispatch_us,resume_us,last_cost,transfer_end,unlock_end)=scheduled(priority,||{
        let (poll_hit,lock_us,assisted,assist_us,early,active,buffered,dispatch_us,resume_us,last_cost);
        w.shared.submitting.store(true,Ordering::Release);
        let mut guard=acquire(&w.shared,until);
        w.shared.submitting.store(false,Ordering::Release);
        lock_us=started.elapsed().as_micros() as u64;
        active=guard.active;
        buffered=guard.prefetch && guard.ready;
        if continuous && guard.prefetch && guard.active && !guard.ready && !guard.ended && !budget.is_zero() {
            admission=guard.consumer.enter(Instant::now());
            if admission.0 {w.shared.wake.notify_all();}
        }
        static CLAIM:OnceLock<bool>=OnceLock::new();
        early=!budget.is_zero() && *CLAIM.get_or_init(||std::env::var("MERIDIAN_VIDEO_CLAIM").as_deref()!=Ok("0"))
            && claim_current(&mut guard,Instant::now());
        let begin=Instant::now();
        assisted=if buffered || budget.is_zero() || (guard.prefetch && worker_only()){0}else{assist_native(movie,&mut guard)};
        assist_us=if assisted==0 {0} else {begin.elapsed().as_micros() as u64};
        // During sustained pressure, count lock and assistance time against
        // the handoff. Preserve the original native fallback and frame order.
        let remaining = if larp_gpu::city_work::active() {
            budget.saturating_sub(started.elapsed())
        } else {
            budget
        };
        let (mut slot,requested,hit)=transfer(&w.shared,guard,remaining,until);
        poll_hit=hit;
        dispatch_us=slot.started_at.zip(slot.requested_at)
            .map_or(0,|(start,request)|start.saturating_duration_since(request).as_micros() as u64);
        resume_us=slot.finished_at.map_or(0,|t|t.elapsed().as_micros() as u64);
        if continuous && requested && slot.ready && !slot.failed {
            slot.consumer.observe(Instant::now(),resume_us);
        }
        last_cost=slot.last_cost;
        slot.requested_at=None;
        slot.started_at=None;
        slot.finished_at=None;
        slot.active=false;
        slot.requested=false;
        let ready=std::mem::take(&mut slot.ready);
        let result=(slot.position,std::mem::take(&mut slot.produced),slot.peak_us,slot.failed);
        let transfer_end=started.elapsed().as_micros() as u64;
        drop(slot);
        let unlock_end=started.elapsed().as_micros() as u64;
        (ready,result.0,result.1,result.2,result.3,requested,
            poll_hit,lock_us,assisted,assist_us,early,active,buffered,dispatch_us,resume_us,last_cost,transfer_end,unlock_end)
    });
    let elapsed=started.elapsed().as_micros() as u64;
    let mut recovered=false;
    if failed {detach(movie,true);}
    else if ready && adaptive() && recovery_enabled() {
        stream(movie,false,|s|{
            recovered=if streamlined() {
                s.route.observe_decode(last_cost,assisted!=0)
            } else {s.route.observe_worker(elapsed)};
            if recovered {s.schedule.reset();}
        });
    }
    record(movie,|c|{
        c.consumer_attempts+=u32::from(admission.0);
        c.consumer_held+=u32::from(admission.1);
        c.poll_hits+=u32::from(poll_hit);
        c.dispatch_peak_us=c.dispatch_peak_us.max(dispatch_us);
        c.resume_peak_us=c.resume_peak_us.max(resume_us);
        c.buffered+=u32::from(buffered);
        c.early_claims+=u32::from(early);
        c.deferred_native+=u32::from(active && !ready);
        c.handoffs+=u32::from(requested);
        c.handoff_misses+=u32::from(requested && !ready);
        HandoffPhases {
            lock:lock_us,transfer:transfer_end-lock_us,unlock:unlock_end-transfer_end,
            exit:elapsed-unlock_end,priority,requested,
        }.record(c);
        c.native_recoveries+=u32::from(recovered);
        c.assisted+=assisted;
        c.assist_peak_us=c.assist_peak_us.max(assist_us);
        c.lock_peak_us=c.lock_peak_us.max(lock_us);
        c.bg_decoded+=n;
        c.bg_peak_us=c.bg_peak_us.max(peak);
        c.bg_failed+=u32::from(failed);
        c.bg_presented+=u32::from(ready);
        if ready {c.extra_frames+=n.saturating_sub(1);}
    });
    ready.then_some(p)
}

pub(super) fn detach(movie:usize,failed:bool) {
    let mut old=None;
    stream(movie,false,|s|{
        old=s.worker.take();
        s.route=Route::default();
        s.detector=Detector{failed,..Detector::default()};
    });
    if let Some(w)=old {w.stop();}
}

pub(crate) fn shutdown() {
    SHUTTING_DOWN.store(true,Ordering::Release);
    let workers:Vec<_>=STREAMS.lock().unwrap_or_else(|e|e.into_inner()).iter_mut()
        .filter_map(|(_,s)|s.worker.take()).collect();
    for w in workers {w.stop();}
}

extern "system" fn free(){
    shutdown();
    let f:extern "system" fn()=unsafe{std::mem::transmute(FREE.load(Ordering::Acquire))};
    f();
}

extern "system" fn frame(movie:usize)->i32 {
    if take(movie).is_some(){return 0;}
    let f:extern "system" fn(usize)->i32=unsafe{std::mem::transmute(DECODE.load(Ordering::Acquire))};
    f(movie)
}

extern "system" fn register(movie:usize,buffers:*mut std::ffi::c_void) {
    detach(movie,false);
    let f:extern "system" fn(usize,*mut std::ffi::c_void)=unsafe{std::mem::transmute(REGISTER.load(Ordering::Acquire))};
    f(movie,buffers)
}

macro_rules! serialized {
    ($name:ident,$slot:ident,($($arg:ident:$ty:ty),*) -> $ret:ty) => {
        extern "system" fn $name(movie:usize,$($arg:$ty),*) -> $ret {
            // SAFETY: the resolver pairs each wrapper with its matching native export.
            let f:extern "system" fn(usize,$($ty),*)->$ret=unsafe{std::mem::transmute($slot.load(Ordering::Acquire))};
            serialize(movie,||f(movie,$($arg),*))
        }
    };
}
serialized!(volume,VOLUME,(track:u32,value:i32)->());
serialized!(looping,LOOPING,(value:i32)->());
serialized!(info,INFO,(buffers:*mut std::ffi::c_void)->());
serialized!(key,KEY,(frame:u32,flags:i32)->u32);

pub(super) fn binding(name:&str)->Option<(&'static AtomicUsize,usize)> {
    let pair=match name {
        "BinkFreeGlobals"=>(&FREE,free as *const ()),
        "BinkDoFrame"=>(&DECODE,frame as *const ()),
        "BinkRegisterFrameBuffers"=>(&REGISTER,register as *const ()),
        "BinkSetVolume"=>(&VOLUME,volume as *const ()),
        "BinkSetWillLoop"=>(&LOOPING,looping as *const ()),
        "BinkGetFrameBuffersInfo"=>(&INFO,info as *const ()),
        "BinkGetKeyFrame"=>(&KEY,key as *const ()),
        _=>return None,
    };
    Some((pair.0,pair.1 as usize))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn prefetch_decodes_current_once_without_advancing_clock() {
        let mut s=Slot{prefetch:true,..Slot::default()};
        let start=Instant::now();
        s.release(start,pos(10));
        s.active=false;
        s.release(start,pos(11));
        assert_eq!(s.producer_delay(start),Some(Duration::ZERO));
        decode_one(&mut s,&||panic!("unexpected advance"),&||0,&||Some(pos(11)));
        assert_eq!(s.produced,1);
        assert!(!s.clock_ready(start+Duration::from_millis(33)));
        assert!(s.clock_ready(start+Duration::from_millis(34)));
        assert_eq!(s.producer_delay(start),Some(Duration::from_nanos(66_666_667)));
        assert_eq!(s.producer_delay(start+Duration::from_millis(250)),None);
    }

    #[test]
    fn prefetch_submit_claims_current_even_when_clock_is_multiple_frames_ahead() {
        let now=Instant::now();
        let mut slot=Slot{prefetch:true,..Slot::default()};
        slot.release(now,pos(13));
        slot.generation=Some((now,10));
        assert!(claim_current(&mut slot,now));
        assert!(!claim_current(&mut slot,now));
        assert_eq!(slot.delay(now),Some(Duration::ZERO));
        slot.active=false;
        assert_eq!(slot.producer_delay(now),None);
    }

    #[test]
    fn submission_before_worker_runs_claims_one_finished_frame() {
        let shared=Arc::new(Shared::default());
        let mut slot=shared.slot.lock().unwrap();
        slot.release(Instant::now(),pos(10));
        slot.generation=Some((Instant::now()-Duration::from_millis(90),10));
        drop(slot);
        let worker=shared.clone();
        let t=std::thread::spawn(move||{
            let guard=worker.slot.lock().unwrap();
            let (guard,_)=worker.wake.wait_timeout_while(guard,Duration::from_secs(1),|s|!s.requested && !s.ended).unwrap();
            drop(guard);
            run(&worker,||panic!("advanced past requested frame"),||0,||Some(pos(10)));
        });
        let (mut slot,requested)=handoff(&shared,shared.slot.lock().unwrap(),Duration::from_secs(1));
        let result=(requested,slot.ready,slot.active,slot.produced);
        slot.ended=true;
        drop(slot);
        shared.wake.notify_all();
        t.join().unwrap();
        assert_eq!(result,(true,true,false,1));
    }

    #[test]
    fn missing_worker_and_early_deadlines_never_fake_completion(){
        let shared=Shared::default();
        shared.slot.lock().unwrap().release(Instant::now(),pos(10));
        let (mut s,asked)=handoff(&shared,shared.slot.lock().unwrap(),Duration::from_millis(1));
        assert!(asked && !s.active && !s.ready && !s.requested);
        let now=Instant::now();
        s.release(now,pos(11));
        s.generation=Some((now,1));
        drop(s);
        let (s,asked)=handoff(&shared,shared.slot.lock().unwrap(),Duration::from_millis(1));
        assert!(!asked && !s.ready);
    }

    #[test]
    fn long_hitch_rebases_without_skipping_native_frames(){
        let mut s=Slot::default();
        let now=Instant::now();
        s.release(now,pos(10));
        s.active=false;
        let later=now+Duration::from_millis(200);
        s.release(later,pos(11));
        assert_eq!(s.generation,Some((later-Duration::from_nanos(66_666_667),11)));
        assert_eq!(s.delay(later),Some(Duration::ZERO));
    }

    #[test]
    fn assist_consumes_only_due_frames_in_sequence() {
        let mut s=Slot::default();
        let now=Instant::now();
        s.release(now,pos(10));
        s.generation=Some((now-Duration::from_millis(140),10));
        let frame=std::cell::Cell::new(10);
        let n=assist(&mut s,||frame.set(frame.get()+1),||0,||Some(pos(frame.get())));
        assert_eq!((n,s.produced,s.position.frame,s.ready),(3,3,12,true));
    }

    #[test]
    fn assist_honours_early_cooldown_ownership_and_end() {
        let mut s=Slot::default();
        let now=Instant::now();
        s.release(now,pos(10));
        let check=|s:&mut Slot|assert_eq!(assist(s,||panic!(),||panic!(),||None),0);
        s.generation=Some((now,1));
        check(&mut s);
        s.generation=Some((now,10));
        s.assist_cooldown=1;
        check(&mut s);
        s.assist_cooldown=0;
        s.active=false;
        check(&mut s);
        s.active=true;
        s.ready=true;
        s.position=pos(499);
        s.generation=Some((now-Duration::from_millis(100),499));
        check(&mut s);
    }

    #[test]
    fn assist_bad_output_does_not_claim_completion() {
        let mut s=Slot::default();
        s.release(Instant::now(),pos(12));
        assert_eq!(assist(&mut s,||panic!(),||0,||Some(pos(42))),1);
        assert!(s.failed && !s.ready && !s.active);
    }

    #[test]
    fn consumer_needs_recent_slow_resume_and_expires_on_idle() {
        let mut c=Consumer::default();
        let now=Instant::now();
        c.observe(now,33_333);
        assert!(!c.due(now));
        c.observe(now,33_334);
        assert!(c.due(now));
        assert!(!c.due(now+CONSUMER_IDLE));
        c.deadline=Some(now+CONSUMER_IDLE);
        assert!(!c.due(now));
        c.expire(now+CONSUMER_IDLE);
        assert!(c.deadline.is_none() && c.slow.is_none());
    }

    #[test]
    fn consumer_does_not_reapply_priority_each_frame() {
        let mut c=Consumer::default();
        let now=Instant::now();
        c.observe(now,100_000);
        assert!(c.enter(now).0);
        for i in 1..20 {
            let t=now+Duration::from_millis(i*33);
            c.observe(t,100_000);
            assert!(!c.enter(t).0);
        }
        c.expire(now+Duration::from_secs(2));
        assert!(c.guard.is_none() && c.deadline.is_none());
    }

    #[test]
    fn consumer_priority_changes_require_explicit_opt_in() {
        for v in [None,Some("0"),Some(""),Some("invalid")] {
            assert!(!priority_requested(v));
        }
        assert!(priority_requested(Some("1")));
        let mut calls=0;
        for mode in [false,true] {
            let result=scheduled(mode,||{calls+=1;42});
            assert_eq!(result,42);
        }
        assert_eq!(calls,2);
    }

    #[test]
    fn handoff_peak_keeps_the_same_frames_phases() {
        let mut c=Counts::default();
        HandoffPhases{lock:2,transfer:3,unlock:4,exit:900,priority:true,requested:true}.record(&mut c);
        HandoffPhases{lock:500,..Default::default()}.record(&mut c);
        assert_eq!((c.handoff_peak_us,c.worst.lock,c.worst.exit),(909,2,900));
        assert!(c.worst.priority && c.worst.requested);
        HandoffPhases{transfer:1000,..Default::default()}.record(&mut c);
        assert_eq!((c.handoff_peak_us,c.worst.lock,c.worst.exit),(1000,0,0));
        assert!(!c.worst.priority && !c.worst.requested);
    }

    #[test]
    fn polling_defaults_to_sleep_and_allows_bounded_comparisons() {
        assert_eq!(configured_poll_us(None),0);
        assert_eq!(configured_poll_us(Some("invalid")),0);
        assert_eq!(configured_poll_us(Some("3000")),3000);
        assert_eq!(configured_poll_us(Some("9999")),3500);
    }

    #[test]
    fn parked_producer_resumes_on_next_release() {
        let shared=Shared::default();
        let frame=AtomicUsize::new(10);
        std::thread::scope(|scope|{
            let mut s=shared.slot.lock().unwrap();
            s.prefetch=true;
            let current=&frame;
            let state=&shared;
            // Frame counter lives outside the worker via a scoped join.
            let worker=scope.spawn(move||run(state,||panic!("unexpected advance"),||0,
                ||Some(pos(current.load(Relaxed) as u32))));
            for f in 10..=12 {
                current.store(f,Relaxed);
                s.release(Instant::now(),pos(f as u32));
                s.requested=true;
                let (mut result,asked,_)=transfer(&shared,s,Duration::from_secs(2),Instant::now());
                let valid=asked && result.ready && result.produced==1 && result.position.frame==f as u32;
                if !valid {result.ended=true;shared.wake.notify_all();}
                assert!(valid);
                result.ready=false;
                s=result;
            }
            s.ended=true;
            drop(s);
            shared.wake.notify_all();
            worker.join().unwrap();
        });
    }

    #[test]
    fn stale_completion_hint_cannot_publish_a_frame() {
        let shared=Shared::default();
        shared.completions.store(99,Ordering::Release);
        let mut slot=shared.slot.lock().unwrap();
        slot.prefetch=true;
        slot.release(Instant::now(),pos(10));
        let (s,asked,hit)=transfer(&shared,slot,Duration::from_micros(100),Instant::now()+Duration::from_millis(5));
        assert!(asked && !hit && !s.ready && !s.requested && !s.active);
    }

    #[test]
    fn expired_poll_budget_still_accepts_buffered_frame() {
        let shared=Shared::default();
        let mut slot=shared.slot.lock().unwrap();
        slot.prefetch=true;
        slot.release(Instant::now(),pos(10));
        slot.ready=true;
        drop(slot);
        let now=Instant::now();
        let (s,asked,hit)=transfer(&shared,acquire(&shared,now),Duration::from_millis(6),now);
        assert!(!asked && !hit && s.ready);
    }

    #[test]
    fn prefetch_handoff_returns_one_frame_and_measures_wakeup() {
        let shared=Shared::default();
        let mut slot=shared.slot.lock().unwrap();
        slot.prefetch=true;
        slot.release(Instant::now(),pos(10));
        slot.fast_run=5;
        std::thread::scope(|scope|{
            scope.spawn(||run(&shared,||panic!("unexpected advance"),||0,||Some(pos(10))));
            let (mut slot,asked)=handoff(&shared,slot,Duration::from_secs(2));
            slot.ended=true;
            shared.wake.notify_all();
            assert!(asked && slot.ready && !slot.active);
            assert_eq!(slot.produced,1);
            assert!(slot.requested_at.is_some() && slot.started_at>=slot.requested_at && slot.finished_at>=slot.started_at);
        });
    }

    #[test]
    fn healthy_workers_do_not_trigger_periodic_native_retries() {
        let mut route=Route::default();
        for _ in 0..1000 {assert!(!route.observe_decode(2200,false));}
        for _ in 0..5 {assert!(!route.observe_decode(100_000,true));}
        assert!(!route.observe_decode(90_000,false));
        assert!(!route.observe_decode(2_000,false));
        assert!(!route.observe_decode(50_000,false));
        assert!(!route.observe_decode(50_000,false));
        assert!(route.observe_decode(50_000,false));
        assert!(route.observe_native(200_000,33_333));
        for _ in 0..23 {assert!(!route.observe_decode(80_000,false));}
        assert!(route.observe_decode(80_000,false));
    }

    #[test]
    fn submit_completes_only_unstarted_fast_current_frame() {
        let mut s=Slot{prefetch:true,..Slot::default()};
        let now=Instant::now();
        s.release(now,pos(11));
        s.generation=Some((now,10));
        s.requested=true;
        assert_eq!(finish_current(&mut s,||panic!(),||None),0);
        s.fast_run=3;
        s.assist_cooldown=4;
        assert_eq!(finish_current(&mut s,||panic!(),||None),0);
        s.assist_cooldown=0;
        assert_eq!(finish_current(&mut s,||0,||Some(pos(11))),1);
        assert_eq!(finish_current(&mut s,||panic!(),||None),0);
        assert_eq!(s.produced,1);
        assert!(s.ready);
        assert!(!s.clock_ready(now));
    }

    #[test]
    fn native_recovery_stays_native_across_a_smooth_loop() {
        let mut r=Route::default();
        for _ in 0..11 {assert!(!r.observe_worker(2000));}
        assert!(r.observe_worker(2000));
        for _ in 0..935 {assert!(!r.observe_native(12073,33333));}
        assert!(r.native());
        assert!(!r.observe_native(52000,33333));
        assert!(!r.observe_native(11000,33333));
        assert!(!r.observe_native(55000,33333));
        assert!(r.observe_native(56000,33333));
        assert!(!r.native());
    }

    #[test]
    fn failed_trials_back_off_and_remain_per_movie(){
        let mut r=Route::default();
        let other=Route::default();
        assert!(r.observe_worker(778000));
        assert!(!other.native());
        assert!(r.observe_native(150000,33333));
        for n in [24,48,96] {
            for _ in 1..n {assert!(!r.observe_worker(5000));}
            assert!(r.observe_worker(5000));
            assert!(r.observe_native(120000,33333));
        }
    }

    #[test]
    fn paused_or_rebound_stream_forgets_probe(){
        let id=0x1837138;
        stream(id,true,|s|assert!(s.route.observe_worker(80000)));
        detach(id,false);
        stream(id,false,|s|assert!(!s.route.native()));
        STREAMS.lock().unwrap().retain(|(m,_)|*m!=id);
    }

    #[test]
    fn early_submit_only_prepares_the_current_frame(){
        let now=Instant::now();
        let mut s=Slot::default();
        s.release(now,pos(2));
        s.generation=Some((now,1));
        assert!(claim_current(&mut s,now));
        assert_eq!(s.delay(now),Some(Duration::ZERO));
        decode_one(&mut s,&||panic!("advanced early"),&||0,&||Some(pos(2)));
        assert!(s.ready);
        assert!(!claim_current(&mut s,now));
        assert_eq!(s.delay(now),Some(Duration::from_nanos(66_666_667)));
    }

    #[test]
    fn early_claim_respects_idle_deadline_and_limits(){
        let now=Instant::now();
        let mut s=Slot::default();
        s.release(now,pos(4));
        s.generation=Some((now,1));
        assert!(!claim_current(&mut s,now));
        assert!(!claim_current(&mut s,now+Duration::from_millis(260)));
        assert!(!s.requested);
    }

    #[test]
    fn costly_handoffs_cannot_bypass_backoff(){
        let mut r=Route::default();
        assert!(r.observe_worker(100000));
        assert!(r.observe_native(750000,33333));
        for _ in 1..24 {assert!(!r.observe_worker(200000));}
        assert!(r.observe_worker(200000));
        for _ in 0..20 {assert!(!r.observe_native(12000,33333));}
        assert!(!r.observe_native(375000,33333));
        assert!(r.observe_native(50000,33333));
    }

    fn pos(frame:u32)->Position {Position{frame,total:500,rate:30,divisor:1}}

    #[test]
    fn video_timing_transition_is_limited_to_overlapping_clip_start() {
        assert!(transition(true,pos(1)));
        assert!(transition(true,pos(30)));
        assert!(!transition(true,pos(31)));
        assert!(!transition(false,pos(1)));
        assert!(!transition(true,Position{total:12,..pos(10)}));
        assert!(!transition(true,Position{rate:24,..pos(1)}));
    }

    #[test]
    fn video_timing_background_only_persistent_slow_streams() {
        let mut d=Detector::default();
        let start=Instant::now();
        assert!(!d.sample(start,pos(1)));
        assert!(!d.sample(start+Duration::from_millis(100),pos(2)));
        assert!(d.sample(start+Duration::from_millis(200),pos(3)));
        assert!(!d.sample(start+Duration::from_millis(240),pos(4)));
        assert!(!d.sample(start+Duration::from_secs(2),pos(5)));
        assert!(!d.sample(start+Duration::from_secs(3),Position{rate:24,..pos(6)}));
    }

    #[test]
    fn video_timing_background_stop_before_loop_and_after_idle() {
        let now=Instant::now();
        let mut s=Slot::default();
        s.release(now,pos(498));
        assert_eq!(s.delay(now),Some(Duration::ZERO));
        s.ready=true;
        assert_eq!(s.delay(now),Some(Duration::from_nanos(33_333_334)));
        s.position=pos(499);
        assert_eq!(s.delay(now+Duration::from_millis(50)),None);
        s.release(now,pos(1));
        assert_eq!(s.delay(now+Duration::from_millis(250)),None);
        assert!(!s.active);
    }

    #[test]
    fn video_timing_background_latest_frame_frozen_until_next_release() {
        let shared=Arc::new(Shared::default());
        let s=shared.clone();
        let count=Arc::new(AtomicUsize::new(0));
        let calls=count.clone();
        let thread=std::thread::spawn(move||{
            let frame=AtomicUsize::new(10);
            run(&s,||{frame.fetch_add(1,Relaxed);},||{calls.fetch_add(1,Relaxed);0},
                ||Some(pos(frame.load(Relaxed) as u32)));
        });
        let w=Arc::new(Worker{shared,thread:Mutex::new(Some(thread))});
        let m=992;
        stream(m,true,|s|s.worker=Some(w.clone()));
        let mut slot=w.shared.slot.lock().unwrap();
        slot.release(Instant::now(),pos(10));
        slot.generation=Some((Instant::now()-Duration::from_millis(110),10));
        drop(slot);
        w.shared.wake.notify_one();
        let start=Instant::now();
        while count.load(Relaxed)<4 && start.elapsed()<Duration::from_secs(2) {
            std::thread::sleep(Duration::from_millis(1));
        }
        let due=check(m,||1);
        let p=take(m).unwrap();
        let before=count.load(Relaxed);
        std::thread::sleep(Duration::from_millis(75));
        assert_eq!(before,count.load(Relaxed));
        assert_eq!(p.frame as usize,before+9);
        assert!(p.frame>=13);
        assert_eq!(due,0);
        assert!(take(m).is_none());
        assert_eq!(check(m,||1),1);
        detach(m,false);
        assert!(w.thread.lock().unwrap().is_none());
        STREAMS.lock().unwrap().retain(|(id,_)|*id!=m);
        MOVIES.lock().unwrap().retain(|v|v.handle!=m);
    }

    #[test]
    fn video_timing_background_rejects_invalid_output() {
        let s=Arc::new(Shared::default());
        s.slot.lock().unwrap().release(Instant::now(),pos(12));
        let job=s.clone();
        let t=std::thread::spawn(move||run(&job,||{},||0,||Some(pos(44))));
        let start=Instant::now();
        while !s.slot.lock().unwrap().failed && start.elapsed()<Duration::from_secs(1) {
            std::thread::sleep(Duration::from_millis(1));
        }
        let mut slot=s.slot.lock().unwrap();
        slot.ended=true;
        let failed=slot.failed && !slot.ready;
        drop(slot);
        s.wake.notify_one();
        t.join().unwrap();
        assert!(failed);
    }
}
