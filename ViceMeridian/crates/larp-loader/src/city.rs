//! Series X 1.0.2.1 compatibility. See PROVENANCE.md for Clancy, Mandy and Tequila.
use crate::script_report::{read, TITLE_HASH};
use std::sync::atomic::{AtomicUsize, Ordering};
use windows_sys::Win32::System::Diagnostics::Debug::{CONTEXT, EXCEPTION_RECORD};

type Check = (usize, usize, u64);
struct Site {
    field: usize, resume: usize, faults: &'static [usize], checks: [Check; 2],
}
const SITES: &[Site] = &[
    Site { field: 0x58, faults: &[0xf4e711], resume: 0xf4e887,
        checks: [(0xf4e6ed,39,0x8082ea3b1b2bcc2f),(0xf4e887,11,0x807dae4b6e3063a6)] },
    Site { field: 0x8c, faults: &[0x4f4a401], resume: 0x4f4a419,
        checks: [(0x4f4a3e3,54,0xaf6fdd43f9a4feec),(0x4f4a419,5,0xa239e0213023331d)] },
    Site { field: 0x8c, faults: &[0x4f4a598,0x4f4a5bb], resume: 0x4f4a4a3,
        checks: [(0x4f4a593,56,0x2d84589a31a32e09),(0x4f4a4a3,4,0x2b8f63ee33d5a5df)] },
    Site { field: 0x8c, faults: &[0x4f4a603], resume: 0x4f4a742,
        checks: [(0x4f4a5ee,55,0xacb367ff494c009a),(0x4f4a742,7,0x52366b1c4c91b3f1)] },
];
static BASE: AtomicUsize = AtomicUsize::new(0);
static ORIGINAL: AtomicUsize = AtomicUsize::new(0);

fn matches(base: usize, (offset, len, expected): Check) -> bool {
    // Only the prefix participates. A failed read always leaves the title alone.
    let Some(bytes) = base.checked_add(offset).and_then(read::<56>) else { return false };
    bytes[..len].iter().fold(0xcbf29ce484222325u64,
        |v, &byte| (v ^ u64::from(byte)).wrapping_mul(0x100000001b3)) == expected
}

pub(crate) fn recover(fault: &EXCEPTION_RECORD, ctx: &mut CONTEXT) -> bool {
    let base = BASE.load(Ordering::Acquire);
    if base == 0 || fault.NumberParameters < 2 || fault.ExceptionInformation[0] != 0
        || ctx.Rax != 0 || ctx.Rip as usize != fault.ExceptionAddress as usize
        || fault.ExceptionFlags != 0 { return false; }
    let at = (ctx.Rip as usize).wrapping_sub(base);
    for site in SITES {
        if site.field == fault.ExceptionInformation[1] && site.faults.contains(&at)
            && site.checks.iter().all(|&check| matches(base, check)) {
            ctx.Rip = (base + site.resume) as u64;
            return true;
        }
    }
    false
}

// The physics and script threads may both relinquish the same wheel contact.
// Claim the pointer before invoking its destructor. Keep the original cleanup.
unsafe extern "system" fn release(wheels: usize) {
    // SAFETY: only installed on the checked x64 wheel routine. The field is
    // pointer-aligned and its second virtual slot is the deleting destructor.
    unsafe {
        let slot = AtomicUsize::from_ptr((wheels + 0xc0) as *mut usize);
        let contact = slot.swap(0, Ordering::AcqRel);
        if contact != 0 {
            type Destroy = unsafe extern "system" fn(usize, u32);
            let table = *(contact as *const *const Destroy);
            (*table.add(1))(contact, 1);
        }
        let cleanup: unsafe extern "system" fn(usize) =
            std::mem::transmute(ORIGINAL.load(Ordering::Acquire));
        cleanup(wheels);
    }
}

/// # Safety
/// The named, mapped title is idle and will remain mapped until exit.
pub unsafe fn install_city_fixes(hash: &str, base: usize) {
    if hash != TITLE_HASH || base == 0 || std::env::var("LARP_VM_CITY_FIXES").as_deref() == Ok("0") { return; }
    BASE.store(base, Ordering::Release);
    let wheel = matches(base, (0x518d310,30,0xda3c33ef9253ad7b))
        && matches(base, (0x518d378,18,0xa9c948466dfb6446));
    let shelf = matches(base, (0x8faa3,27,0x1c191caa04a271bf))
        && matches(base, (0x8fad5,6,0xf318f8fa790a0b42))
        && matches(base, (0x55bf750,16,0xf914c6d5a3b4105c));
    let mut wheels = false;
    let mut lighting = false;
    if wheel && let Some(entry) = read::<7>(base + 0x518d310) {
        // SAFETY: verified whole prologue with no relative instructions.
        wheels = unsafe { crate::detour::detour(base + 0x518d310, &entry, &[],
            release as *const () as usize, &ORIGINAL) }.is_ok();
    }
    if shelf && let Some(load) = read::<5>(base + 0x8faa3) {
        // Compare the previous-transform accessor. Use the drawable's current
        // transform only for that same class. RAX, RCX and flags are overwritten.
        let mut code = load.to_vec();
        code.extend([0x48,0x8b,0x07,0x48,0xb9]);
        code.extend((base + 0x55bf750).to_le_bytes());
        code.extend([0x48,0x39,0x88,0xb8,0,0,0,0x75,8,0xc5,0xf9,0x6f,0x87,0x90,1,0,0,0xc3]);
        // SAFETY: verified call site before title startup, returns to the following instruction.
        lighting = unsafe { crate::detour::call_stub(base + 0x8faa3, &load, &code) }.is_ok();
    }
    tracing::info!(wheels, lighting, "Meridian city compatibility");
}
