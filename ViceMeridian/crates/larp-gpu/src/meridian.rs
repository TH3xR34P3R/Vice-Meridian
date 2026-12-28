//! Vice Meridian R1.6. Windows adaptations of PengVIn 789ee140 (draw waits)
//! and Hyperport 112e3167 (promotion reserve and idle slab reclamation).
use std::time::Duration;
const MIB: u64 = 1 << 20;

fn bounded(value: Option<&str>, max: u32) -> u32 {
    value.and_then(|s| s.trim().parse::<u32>().ok()).filter(|&n| n <= max).unwrap_or(0)
}

pub(crate) fn table_spins() -> u32 {
    static N: std::sync::LazyLock<u32> = std::sync::LazyLock::new(||
        bounded(std::env::var("LARP_GLOBAL_TABLE_SPIN").ok().as_deref(), 512));
    *N
}

fn extra_reserve(budget: u64, mib: u32) -> u64 {
    (u64::from(mib) * MIB).min(budget / 8)
}

pub(crate) fn vram_reserve(budget: u64) -> u64 {
    static EXTRA: std::sync::LazyLock<u32> = std::sync::LazyLock::new(||
        bounded(std::env::var("LARP_VM_VRAM_RESERVE_MB").ok().as_deref(), 2048));
    extra_reserve(budget, *EXTRA)
}

pub(crate) fn pipeline_budget(default: Duration, optional: bool) -> Duration {
    static CAP: std::sync::LazyLock<u32> = std::sync::LazyLock::new(||
        bounded(std::env::var("LARP_PIPELINE_FREEZE_MS").ok().as_deref(), 500));
    limited_wait(default, optional, *CAP)
}

fn limited_wait(default: Duration, optional: bool, ms: u32) -> Duration {
    if optional && ms != 0 { default.min(Duration::from_millis(ms.into())) } else { default }
}

pub(crate) fn recovery_frames(normal: u32, clear: bool, pool_milli: u64, bounces: u32) -> u32 {
    static FAST: std::sync::LazyLock<bool> = std::sync::LazyLock::new(||
        std::env::var("LARP_TEXTURE_RECOVERY").as_deref() == Ok("1"));
    recovery(normal, clear, pool_milli, bounces, *FAST)
}

fn recovery(normal: u32, clear: bool, pool_milli: u64, bounces: u32, fast: bool) -> u32 {
    if fast && clear && pool_milli < 800 && bounces == 0 { normal.div_ceil(2) } else { normal }
}

#[test]
fn r16_limits_respect_explicit_work_and_memory_pressure() {
    let ms = Duration::from_millis;
    assert_eq!(bounded(Some("513"),512),0);
    assert_eq!(bounded(Some("32"),512),32);
    assert_eq!(bounded(Some("-1"),512),0);
    assert_eq!(limited_wait(ms(500), false, 100), ms(500));
    assert_eq!(limited_wait(ms(500), true, 0), ms(500));
    assert_eq!(limited_wait(ms(500), true, 100), ms(100));
    assert_eq!(limited_wait(ms(1), true, 100), ms(1));
    assert_eq!(extra_reserve(4096*MIB,2048),512*MIB);
    assert_eq!(extra_reserve(0,256),0);
    assert_eq!(recovery(150,true,799,0,true),75);
    assert_eq!(recovery(150,true,800,0,true),150);
    assert_eq!(recovery(150,false,200,0,true),150);
    assert_eq!(recovery(150,true,200,1,true),150);
}


// Only apply to already budgeted, disposable geometry. The caller never
// routes mandatory work or an explicit synchronous request through this path.
pub(crate) fn draw_slice(remaining: Duration, spent: Duration) -> Duration {
    remaining.min(Duration::from_millis(2).saturating_sub(spent)).min(Duration::from_millis(1))
}

// Leave spare capacity for texture streaming during recovery. This is
// applied only to optional copies that are already backed by host RAM.
pub(crate) fn promotion_room(room: u64, recovering: bool) -> u64 {
    if recovering { room.saturating_sub(384 * MIB) } else { room }
}

pub(crate) fn slab_age(over_target: bool, low_ram: bool, tight: bool) -> Option<(u64,u64)> {
    if over_target { Some((2_000,60)) }
    else if low_ram { Some((6_000,180)) }
    else if tight { Some((10_000,300)) }
    else { None }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn draw_limits() {
        let ms = Duration::from_millis;
        assert_eq!(draw_slice(ms(500),ms(0)),ms(1));
        assert_eq!(draw_slice(ms(500),ms(2)),ms(0));
        assert_eq!(draw_slice(ms(500),ms(300)),ms(0));
        assert_eq!(draw_slice(Duration::from_micros(200),ms(0)),Duration::from_micros(200));
        assert_eq!(draw_slice(ms(500),Duration::from_micros(1700)),Duration::from_micros(300));
    }
    #[test]
    fn reserve_is_only_for_recovery() {
        assert_eq!(promotion_room(12,true),0);
        assert_eq!(promotion_room(384*MIB,true),0);
        assert_eq!(promotion_room(512*MIB,true),128*MIB);
        assert_eq!(promotion_room(512*MIB,false),512*MIB);
    }
    #[test]
    fn emergency_precedes_low_ram() {
        assert_eq!(slab_age(true,true,true),Some((2000,60)));
        assert_eq!(slab_age(false,true,true),Some((6000,180)));
        assert_eq!(slab_age(false,false,true),Some((10000,300)));
        assert_eq!(slab_age(false,false,false),None);
    }
}

pub(crate) fn preload_workers(cap: usize, bulk: bool, low_ram: bool, pressure: u32) -> usize {
    if !bulk && (low_ram || pressure >= 2) { cap.min(1) } else { cap }
}

#[test]
fn preload_pressure_preserves_loading_and_a_worker() {
    assert_eq!(preload_workers(3,true,true,4),3);
    assert_eq!(preload_workers(3,false,true,0),1);
    assert_eq!(preload_workers(3,false,false,2),1);
    assert_eq!(preload_workers(3,false,false,1),3);
}

/// DarlingLucia a0d9cba3 inspired this short loan. Only accelerate the
/// existing pager's growth, never override its arena or memory constraints.
pub(crate) fn burst_step(base: u64, current: u64, normal: u64, ceiling: u64, spare: u64, refusals: u64) -> u64 {
    if normal <= current || refusals < 2 { return normal }
    let room = spare.saturating_sub(384 * MIB) / (32 * MIB) * (32 * MIB);
    let cap = ceiling.min(base.saturating_add(512 * MIB));
    normal.max(current.saturating_add(room.min(128 * MIB)).min(cap))
}

pub(crate) fn enabled(name: &str) -> bool {
    !matches!(std::env::var(name).as_deref(), Ok("0" | "off" | "false"))
}

#[test]
fn transition_budget_stays_inside_limits() {
    let base = 4096 * MIB;
    let step = |used: u64, limit: u64, room: u64, count| burst_step(base, base+used*MIB, base+(used+32)*MIB, base+limit*MIB, room*MIB, count)-base;
    assert_eq!(step(0,1024,512,2),128*MIB);
    assert_eq!(step(0,1024,512,1),32*MIB);
    assert_eq!(step(0,1024,399,3),32*MIB);
    assert_eq!(step(0,64,1024,2),64*MIB);
    assert_eq!(step(448,1024,1024,3),512*MIB);
    assert_eq!(burst_step(base,base,base,base,1024*MIB,5),base);
    assert_eq!(burst_step(base,base+32*MIB,base,base+512*MIB,1024*MIB,5),base);
}
