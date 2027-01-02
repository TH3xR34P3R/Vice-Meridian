//! Protect confirmed texture demand from speculative creation. The caller
//! supplies usable headroom AFTER frame generation and other safety margins.
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
const MIB:u64=1<<20;
static ROOM:AtomicU64=AtomicU64::new(u64::MAX);
static ARRIVING:AtomicU64=AtomicU64::new(0);
static STATS:[AtomicU64;10]=[const { AtomicU64::new(0) };10];

pub(crate) fn refresh(usable:Option<(u64,u64,u64)>) {
    ROOM.store(usable.map_or(u64::MAX, |(target, used, reserve)|
        target.saturating_sub(used).saturating_sub((reserve/4).clamp(32*MIB,192*MIB))),Relaxed);
}
pub(crate) struct Ticket(u64);
impl Drop for Ticket {
    fn drop(&mut self){ ARRIVING.fetch_sub(self.0,Relaxed); }
}
pub(crate) fn admit(width:u64,height:u32,layers:u16)->Option<Ticket>{
    // Conservative scheduling estimate for common streamed color textures
    // with mip levels. This is not an allocation size or a residency limit.
    let bytes=width.saturating_mul(height as u64).saturating_mul(layers.max(1) as u64)
        .saturating_mul(6).max(65536);
    let room=ROOM.load(Relaxed);
    if ARRIVING.fetch_update(Relaxed,Relaxed,|n|n.checked_add(bytes).filter(|&v|v<=room)).is_err(){
        STATS[0].fetch_add(1,Relaxed);
        return None
    }
    Some(Ticket(bytes))
}
pub(crate) fn slot(us:u64){
    STATS[1].fetch_max(us,Relaxed);
    STATS[2].fetch_add(u64::from(us>=1000),Relaxed);
}
pub(crate) fn landing(frames:u64,bytes:u64){
    STATS[3].fetch_max(frames,Relaxed);
    STATS[4].fetch_add(bytes,Relaxed);
}
pub(crate) fn pending_read(){ STATS[5].fetch_add(1,Relaxed); }
pub(crate) fn pipeline(queue:bool,us:u64){
    let i=if queue {6} else {8};
    STATS[i].fetch_max(us,Relaxed);
    STATS[i+1].fetch_add(u64::from(us>=5000),Relaxed);
}
pub(crate) fn take()->[u64;10]{ std::array::from_fn(|i| STATS[i].swap(0,Relaxed)) }
#[test]
fn reservation_scope(){
    refresh(Some((256*MIB,200*MIB,128*MIB)));
    let first=admit(2048,2048,1).unwrap();
    assert!(admit(1,1,1).is_none());
    drop(first);
    assert!(admit(2048,2048,1).is_some());
    refresh(Some((100,200,0)));
    assert!(admit(1,1,1).is_none());
    refresh(None);
    assert!(admit(4096,4096,1).is_some());
    assert_eq!(ARRIVING.load(Relaxed),0);
}
#[test]
fn separated_metrics(){
    slot(1100); landing(3,500); pending_read(); pipeline(true,6600); pipeline(false,3400);
    let s=take();
    assert_eq!(&s[1..], &[1100,1,3,500,1,6600,1,3400,0]);
    assert_eq!(&take()[1..], &[0;9]);
}
