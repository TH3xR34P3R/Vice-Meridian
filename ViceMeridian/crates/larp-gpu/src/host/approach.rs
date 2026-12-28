//! Fixed-size history of all intervals, including frames below the warning threshold.
//! CSV fields per row: sequence, game frame, interval us, pre-entry us, inside us,
//! draws, preparation us, thin wait us. Worker totals may overlap wall time.
use std::{sync::OnceLock, time::Instant, fmt::Write};

pub(super) fn enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var("VM_I404_TRACE").as_deref() == Ok("1"))
}

#[derive(Default)]
pub(super) struct Trace {
    seq: u64,
    rows: String,
    pub(super) workload: Workload,
}

// One additional report per trace block. These are accumulated worker
// times, not exclusive slices of wall time.
#[derive(Default)]
pub(super) struct Workload {
    end: u64,
    totals: [u64; 6],
}

impl Workload {
    pub(super) fn sample(&mut self, values: [u64; 6]) -> Option<(u64, [u64; 6])> {
        self.end += 1;
        for (sum, value) in self.totals.iter_mut().zip(values) {
            *sum = sum.saturating_add(value);
        }
        (self.end % 16 == 0).then(|| (self.end, std::mem::take(&mut self.totals)))
    }
}

#[cfg(windows)]
pub(super) fn process_us() -> Option<u64> {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    let zero = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
    let (mut created, mut exited, mut kernel, mut user) = (zero, zero, zero, zero);
    // SAFETY: current process and four writable FILETIMEs.
    let ok = unsafe { GetProcessTimes(GetCurrentProcess(), &mut created, &mut exited, &mut kernel, &mut user) };
    let ticks = |t: FILETIME| (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime);
    (ok != 0).then(|| ticks(kernel).saturating_add(ticks(user)) / 10)
}

#[cfg(not(windows))]
pub(super) fn process_us() -> Option<u64> { None }

impl Trace {
    pub(super) fn configured() -> Option<Box<Self>> {
        enabled().then(|| Box::new(Self { rows: String::with_capacity(1536), ..Self::default() }))
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn push(&mut self, before:Instant, start:Instant, now:Instant, id:u64, draws:u64, prep:u64, thin:u64) -> Option<&str> {
        if self.seq % 16 == 0 { self.rows.clear(); }
        self.seq += 1;
        let dt = now.saturating_duration_since(before).as_micros();
        // Concurrent calls may enter before the previous meter timestamp.
        // Keep a signed offset so their overlap is visible in the report.
        let pre = start.saturating_duration_since(before).as_micros() as i128
            - before.saturating_duration_since(start).as_micros() as i128;
        let inside = now.saturating_duration_since(start).as_micros();
        let _ = write!(self.rows, "{},{id},{dt},{pre},{inside},{draws},{prep},{thin};", self.seq);
        (self.seq % 16 == 0).then_some(self.rows.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    #[test]
    fn batches_preserve_fast_slow_and_cross_boundary_frames() {
        let mut t = Trace::default();
        let a=Instant::now();
        for n in 1..=32 {
            let ms=if (15..=17).contains(&n) {101} else {30};
            let row=t.push(a,a+Duration::from_millis(21),a+Duration::from_millis(ms),n,6000,11,12);
            if n%16!=0 { assert!(row.is_none());continue; }
            let row=row.unwrap();
            assert_eq!(row.matches(';').count(),16);
            assert_eq!(row.matches(",101000,21000,80000,").count(), if n==16 {2} else {1});
            assert!(row.starts_with(&format!("{},",n-15)));
        }
    }
    #[test]
    fn workload_totals_align_with_trace_and_reset() {
        let mut workload = Workload::default();
        for i in 1..=32 {
            let sample = workload.sample([i, 1, 0, 2, u64::MAX, 3]);
            if i % 16 == 0 {
                assert_eq!(sample, Some((i, [if i == 16 { 136 } else { 392 }, 16, 0, 32, u64::MAX, 48])));
            } else {
                assert!(sample.is_none());
            }
        }
    }

    #[test]
    fn overlapping_calls_keep_signed_start() {
        let mut t=Trace::default();
        let a=Instant::now();
        t.push(a+Duration::from_millis(1),a,a+Duration::from_millis(3),1,0,0,0);
        assert_eq!(t.rows,"1,1,2000,-1000,3000,0,0,0;");
    }
}
