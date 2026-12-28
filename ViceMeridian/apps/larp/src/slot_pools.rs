//! Adapted from Mandy's slot allocator fix (3926478e). Enable with LARP_SLOT_POOLS=1.
//! The 40 job events and 16 locks each use a 64-bit free mask. The original 32-bit clear can lose
//! or duplicate slots above bit 30. Exhaustion returns an invalid index and can let a job outlive
//! its owner. Wait for a real slot instead, keeping the title's existing 64-bit release path.

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use larp_game::hooks::SlotPool;

const POOLS: [SlotPool; 2] = larp_game::hooks::SLOT_POOLS;

/// Where the image is.
static BASE: AtomicUsize = AtomicUsize::new(0);
/// Slots asked for with none free.
static WAITED: AtomicU64 = AtomicU64::new(0);

/// Takes the lowest free slot of the `count` whose bits `free` has, and whether it was waited for.
fn take(free: &AtomicU64, count: u32) -> (usize, bool) {
    take_with_wait(free, count, || {})
}

fn take_with_wait(free: &AtomicU64, count: u32, mut on_empty: impl FnMut()) -> (usize, bool) {
    let all = (1u64 << count) - 1;
    let mut looks = 0u32;
    let mut word = free.load(Ordering::Acquire);
    loop {
        let there = word & all;
        if there == 0 {
            on_empty();
            looks = looks.saturating_add(1);
            if looks == 2048 {
                static WARN: std::sync::Once = std::sync::Once::new();
                WARN.call_once(|| tracing::warn!("slot pools: all {count} slots still busy, waiting for release"));
            }
            match looks {
                0..64 => std::hint::spin_loop(),
                64..1024 => std::thread::yield_now(),
                _ => std::thread::sleep(std::time::Duration::from_millis(1)),
            }
            word = free.load(Ordering::Acquire);
            continue;
        }
        let slot = there.trailing_zeros();
        match free.compare_exchange_weak(word, word & !(1 << slot), Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => return (slot as usize, looks != 0),
            Err(now) => word = now,
        }
    }
}

/// In place of the title's take from pool `POOL`: no arguments, the slot's address.
extern "system" fn slot<const POOL: usize>() -> usize {
    let (base, pool) = (BASE.load(Ordering::Relaxed), &POOLS[POOL]);
    // SAFETY: the pool's word in the mapped image, on its boundary, which the title changes with atomic instructions.
    let free = unsafe { AtomicU64::from_ptr((base + pool.free) as *mut u64) };
    let (slot, waited) = take(free, pool.count);
    if waited {
        let n = WAITED.fetch_add(1, Ordering::Relaxed) + 1;
        if n.is_power_of_two() {
            tracing::warn!(
                "slot pools: waited for an available slot in a pool of {} ({n} total waits, LARP_SLOT_POOLS)",
                pool.count
            );
        }
    }
    base + pool.slots + slot * pool.stride
}

// Mandy's FNV-1a signature covers the complete function, including its return.
fn matches(pool: &SlotPool, bytes: &[u8]) -> bool {
    bytes.len() == pool.length
        && bytes.starts_with(pool.take.entry)
        && bytes.iter().fold(0xcbf2_9ce4_8422_2325u64, |hash, &b| {
            (hash ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3)
        }) == pool.fnv
}

/// Install only on explicit opt-in and a verified build.
/// # Safety
/// The base must be a live mapped image matching the supplied hash, before
/// any title thread starts. It must remain mapped while the hooks are used.
pub unsafe fn install(blake3_hex: &str, base: usize) {
    if larp_core::switch::word("LARP_SLOT_POOLS", &["0", "1"]) != Some("1") {
        tracing::info!("slot pools: off (LARP_SLOT_POOLS)");
        return;
    }
    let Some(pools) = larp_game::hooks::hooks(blake3_hex).and_then(|h| h.slot_pools) else {
        return;
    };
    // SAFETY: mapped code of this image (the table is for its hash), read before anything is written.
    if pools.iter().any(|pool| {
        let bytes = unsafe { std::slice::from_raw_parts((base + pool.take.rva) as *const u8, pool.length) };
        !matches(pool, bytes)
    }) {
        tracing::warn!("slot pools: the title's code is not the one the table names; left as it is");
        return;
    }
    BASE.store(base, Ordering::Relaxed);
    for (pool, hook) in pools.iter().zip([slot::<0> as *const () as usize, slot::<1> as *const () as usize]) {
        // SAFETY: the start of a function of this exact image (compared whole) whose entry is one whole instruction; the
        // hook has its signature and does all it did; no title code runs yet.
        match unsafe { larp_loader::replace(base + pool.take.rva, pool.take.entry, hook) } {
            Ok(()) => tracing::info!(
                site = format_args!("{:#x}", pool.take.rva),
                slots = pool.count,
                "hook: a slot of the title's pool is taken by its own bit (LARP_SLOT_POOLS)"
            ),
            Err(e) => tracing::warn!("slot pools: title+{:#x} left as it is: {e}", pool.take.rva),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The 40 slots one after the other, each once, and then none but those given back. (With the title's mask of 32
    /// bits, the 32nd took the eight above it with it.)
    #[test]
    fn every_slot_is_taken_once() {
        let free = AtomicU64::new((1 << 40) - 1);
        for slot in 0..40 {
            assert_eq!(take(&free, 40), (slot, false));
            assert_eq!(free.load(Ordering::Relaxed), (1u64 << 40) - (2 << slot), "its own bit alone");
        }
        for slot in [37, 31, 5] {
            free.fetch_or(1 << slot, Ordering::Relaxed);
            assert_eq!(take(&free, 40), (slot, false));
        }
        assert_eq!(free.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn with_none_free_one_is_waited_for() {
        // A bit past the slots is none of them.
        let free = AtomicU64::new(1 << 40);
        let taken = take_with_wait(&free, 40, || {
            free.fetch_or(1 << 33, Ordering::Release);
        });
        assert_eq!(taken, (33, true));
        assert_eq!(free.load(Ordering::Relaxed), 1 << 40);
    }

    /// Eight threads contending for slots: no slot is anyone else's while it is held.
    #[test]
    fn no_slot_is_two_threads_at_once() {
        let free = AtomicU64::new((1 << 16) - 1);
        let held: [std::sync::atomic::AtomicBool; 16] = Default::default();
        std::thread::scope(|threads| {
            for _ in 0..8 {
                threads.spawn(|| {
                    for _ in 0..2000 {
                        let slot = take(&free, 16).0;
                        assert!(!held[slot].swap(true, Ordering::AcqRel));
                        held[slot].store(false, Ordering::Release);
                        free.fetch_or(1 << slot, Ordering::Release);
                    }
                });
            }
        });
        assert_eq!(free.load(Ordering::Relaxed), (1 << 16) - 1);
    }

    #[test]
    fn layout_matches_the_checked_entries() {
        for pool in POOLS {
            assert_eq!(pool.free % 8, 0);
            assert!((1..64).contains(&pool.count));
            let displacement = u32::from_le_bytes(pool.take.entry[3..].try_into().unwrap());
            assert_eq!(pool.take.rva + 7 + displacement as usize, pool.free);
            assert!(!matches(&pool, pool.take.entry));
            let mut changed = pool.take.entry.to_vec();
            changed.resize(pool.length, 0);
            assert!(!matches(&pool, &changed));
        }
    }
}
