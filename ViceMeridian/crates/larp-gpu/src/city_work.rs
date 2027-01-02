//! R1.53. Use measured base frames, never the generated frame rate.
use std::sync::{OnceLock,atomic::{AtomicU8,Ordering::Relaxed}};

static TRANSLATE_US: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static BACKOFF: AtomicU8 = AtomicU8::new(0);

pub(crate) fn translated(us: u64) {
    TRANSLATE_US.fetch_add(us, Relaxed);
}

fn backoff(old: u8, us: f64) -> u8 {
    if !us.is_finite() || us >= 5_000.0 { 3 }
    else if us <= 2_500.0 { old.saturating_sub(1) }
    else { old }
}

pub(crate) fn contended() -> bool {
    active() && BACKOFF.load(Relaxed) != 0
}

pub(crate) fn observe_interval(ms: f64, busy: f64, frames: f64) {
    let us = TRANSLATE_US.swap(0, Relaxed) as f64 / frames;
    BACKOFF.store(backoff(BACKOFF.load(Relaxed), us), Relaxed);
    observe(ms, busy);
}

pub(crate) fn startup_rate(ms: u64, completed: u64, stalled: bool) -> u64 {
    if stalled || ms < 1000 || completed < 2 || (ms < 3000 && completed < 8) {
        return 0;
    }
    completed.saturating_mul(10000) / ms
}

pub(crate) fn valid_budget(bytes: u64) -> bool {
    bytes != 0 && bytes != u64::MAX
}

pub(crate) fn texture_limit(active: bool, congested: bool) -> u64 {
    if !active { 512 } else if congested { 96 } else { 192 }
}

static LEVEL: AtomicU8 = AtomicU8::new(0);
fn transition(old:u8, ms:f64, busy:f64)->u8 {
    if !ms.is_finite() || !(0.0..=100.0).contains(&busy) || !(1.0..250.0).contains(&ms) || busy>=85.0 { return 0; }
    if ms>=74.0 && busy<70.0 { return if old==0 {1} else {3}; }
    if old<2 {0} else if ms<66.0 || busy>=78.0 {old-1} else {old}
}
pub(crate) fn observe(ms:f64,busy:f64) {
    static ENABLED:OnceLock<bool>=OnceLock::new();
    if !*ENABLED.get_or_init(||std::env::var("MERIDIAN_CITY_SCHEDULING").as_deref()!=Ok("0")) {return;}
    LEVEL.store(transition(LEVEL.load(Relaxed),ms,busy),Relaxed);
}
pub fn active()->bool { LEVEL.load(Relaxed)>=2 }

// This balance contains only a small part of an unusually fast recovery
// step. Never repay accumulated wall-clock time after a long stall.
#[derive(Default)]
pub struct Recovery { pending:f64, slow:u8, remaining:f64 }
impl Recovery {
    pub fn update(&mut self,step:f32,wall:f64,enabled:bool)->f32 {
        let dt=f64::from(step);
        if !(0.008..=0.150).contains(&wall) || !(0.001..=0.067).contains(&dt) || dt<wall*0.40 {
            *self=Self::default();
            return step;
        }
        // Only correct sustained, near-ceiling script steps. Keep deliberate
        // slow time and pauses intact. Never exceed elapsed time or 15 Hz.
        let sustained = self.slow >= 4;
        if enabled && wall>0.070 {self.slow=5; self.remaining=12.0;}
        else {self.slow=self.slow.saturating_sub(1);}
        self.remaining = (self.remaining - wall).max(0.0);
        // A stream stall can be followed by a fast stretch several seconds later.
        // Carry at most one 30 Hz tick; never accumulate the full wall-clock gap.
        if enabled && sustained && wall > 0.070 && (0.060..1.0/15.0).contains(&dt) {
            return (dt + (wall-dt).min(0.002)).min(1.0/15.0) as f32;
        }
        let margin = (wall * 0.05).min(0.003);
        if (self.slow>0 || self.remaining>0.0) && dt>wall+margin {
            let hold=(dt-wall-margin).min(0.008).min((1.0/30.0-self.pending).max(0.0));
            self.pending+=hold;
            return (dt-hold) as f32;
        }
        // Never accelerate an already fast update. Spread small repayments
        // across stable frames, capped at 2% or 0.5 ms, whichever is less.
        let allowance = (wall * 0.02).min(0.0005);
        let repay = if dt > wall + 0.00005 || wall >= 1.0 / 15.0 { 0.0 } else {
            self.pending.min(allowance).min((1.0/15.0-dt).max(0.0))
        };
        self.pending-=repay;
        (dt+repay) as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn queue_pressure_must_clear() {
        assert_eq!(backoff(0, 6000.0), 3);
        assert_eq!(backoff(3, 3100.0), 3);
        assert_eq!(backoff(3, 2100.0), 2);
        assert_eq!(backoff(0, 0.0), 0);
        assert_eq!(transition(0, 68., 44.), 0);
        assert_eq!(texture_limit(true, true), 96);
        assert_eq!(texture_limit(true, false), 192);
    }
    #[test] fn first_start_and_stalls() {
        assert_eq!(startup_rate(750, 50, false), 0);
        assert_eq!(startup_rate(1000, 8, false), 80);
        assert_eq!(startup_rate(1500, 2, false), 0);
        assert_eq!(startup_rate(4000, 2, false), 5);
        assert_eq!(startup_rate(8000, 900, true), 0);
    }
    #[test] fn missing_budgets() {
        assert!(!valid_budget(0));
        assert!(!valid_budget(u64::MAX));
        assert!(valid_budget(4 << 30));
    }
    #[test] fn route_policy() {
        observe(85., 48.);
        assert!(!active());
        observe(92., 50.);
        assert!(active());
        observe(50., 95.);
        assert!(!active());
    }
    #[test] fn hysteresis() {
        assert_eq!(transition(0,90.,44.),1);
        assert_eq!(transition(1,80.,55.),3);
        assert_eq!(transition(3,54.,45.),2);
        assert_eq!(transition(2,54.,45.),1);
        assert_eq!(transition(3,90.,92.),0);
        assert_eq!(transition(3,90.,f64::NAN),0);
    }
    #[test] fn sustained_deficit_is_limited() {
        let mut r=Recovery::default();
        assert_eq!(r.update(0.061,0.08,true),0.061);
        assert!((r.update(0.061,0.08,true)-0.063).abs()<0.00001);
        assert!(r.update(0.066,0.08,true)<=1.0/15.0);
        assert_eq!(r.update(0.05,0.08,true),0.05);
        assert_eq!(r.update(0.061,0.08,false),0.061);
    }
    #[test] fn no_pause_debt() {
        let mut r=Recovery::default();
        assert_eq!(r.update(0.066,0.09,true),0.066);
        assert!(r.update(0.060,0.04,true)<0.060);
        assert_eq!(r.update(0.033,2.,true),0.033);
        assert_eq!(r.update(0.033,0.033,true),0.033);
    }
    #[test] fn delayed_recovery_is_bounded() {
        let mut r=Recovery::default();
        r.update(0.066, 0.10, true);
        for _ in 0..160 {r.update(0.05, 0.05, false);}
        for _ in 0..4 {assert!(r.update(0.06,0.05,false) < 0.053);}
        assert!(r.pending <= 1.0/30.0);
        r.update(0.03, 1.4, false);
        assert_eq!(r.pending,0.);
    }
    #[test] fn bounded_recovery_preserves_time() {
        let mut r=Recovery::default();
        r.update(0.066,0.08,true);
        let mut total=r.update(0.055,0.04,true);
        assert!((total-0.047).abs()<0.00001);
        for _ in 0..20 {
            let dt=r.update(0.040,0.04,false);
            assert!(dt<=0.04051);
            total+=dt;
        }
        assert!((total-0.855).abs()<0.00001);
    }
}

// Bounded, best-effort correlation by exact destination. No addresses go
// into logs. Eviction, remapping and reused allocations can obscure matches.
use std::sync::atomic::AtomicU64;
static RECENT: [AtomicU64; 4096] = [const { AtomicU64::new(0) }; 4096];
fn read_tick() -> u64 {
    static START: OnceLock<std::time::Instant> = OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed().as_millis() as u64
}
fn read_key(address:u64)->(usize,u64) {
    let hash = address.wrapping_mul(0x9e3779b97f4a7c15);
    ((hash>>52) as usize, (hash>>36) & 0xffff)
}
pub fn mark_read(address:u64)->u64 {
    if address==0 {return 0;}
    static NEXT: AtomicU64=AtomicU64::new(0);
    let (slot,key)=read_key(address);
    let id=NEXT.fetch_add(1,Relaxed)%65535+1;
    RECENT[slot].store((key<<48)|((read_tick()&0xffff_ffff)<<16)|id,Relaxed);
    id
}
pub(crate) fn match_read(address:u64)->Option<(u64,u64)> {
    let (slot,key)=read_key(address);
    let value=RECENT[slot].load(Relaxed);
    if value==0 || value>>48!=key {return None;}
    let age=read_tick().wrapping_sub(value>>16)&0xffff_ffff;
    RECENT[slot].compare_exchange(value,0,Relaxed,Relaxed).ok()?;
    (age<=2000).then_some((value&65535,age))
}
#[test] fn match_only_once() {
    let id=mark_read(0x10000);
    assert!(match_read(0x20000).is_none());
    assert_eq!(match_read(0x10000).unwrap().0,id);
    assert!(match_read(0x10000).is_none());
}
