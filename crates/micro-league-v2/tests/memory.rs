//! Test-only allocator accounting; production library forbids unsafe code.
mod common;
use common::*;
use serde_json::json;
use std::{
    alloc::{GlobalAlloc, Layout, System},
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    time::Instant,
};
use tournamentai_micro_league_v2::*;
struct Counting;
static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
fn add(n: usize) {
    let now = LIVE.fetch_add(n, Ordering::Relaxed) + n;
    PEAK.fetch_max(now, Ordering::Relaxed);
}
// Safety: delegate each exact allocation/layout/pointer to the system allocator;
// accounting only reads sizes and never accesses allocated memory.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(l) };
        if !p.is_null() {
            add(l.size());
        }
        p
    }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        let p = unsafe { System.alloc_zeroed(l) };
        if !p.is_null() {
            add(l.size());
        }
        p
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        LIVE.fetch_sub(l.size(), Ordering::Relaxed);
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        let q = unsafe { System.realloc(p, l, n) };
        if !q.is_null() {
            if n >= l.size() {
                add(n - l.size());
            } else {
                LIVE.fetch_sub(l.size() - n, Ordering::Relaxed);
            }
        }
        q
    }
}
#[global_allocator]
static ALLOCATOR: Counting = Counting;
#[cfg(windows)]
fn process_memory() -> (usize, usize) {
    // Layout and signatures checked against the locally installed windows-sys
    // 0.61.2 ProcessStatus/Threading definitions. No production FFI dependency.
    #[repr(C)]
    #[derive(Default)]
    struct Counters {
        cb: u32,
        faults: u32,
        peak_working: usize,
        working: usize,
        peak_paged: usize,
        paged: usize,
        peak_nonpaged: usize,
        nonpaged: usize,
        pagefile: usize,
        peak_pagefile: usize,
        private: usize,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> *mut std::ffi::c_void;
        fn K32GetProcessMemoryInfo(
            process: *mut std::ffi::c_void,
            counters: *mut Counters,
            bytes: u32,
        ) -> i32;
    }
    let mut c = Counters {
        cb: std::mem::size_of::<Counters>() as u32,
        ..Default::default()
    };
    // Safety: initialized writable EX-layout structure and valid pseudo-handle;
    // the requested buffer size is exactly the backing structure size.
    let ok = unsafe {
        K32GetProcessMemoryInfo(
            GetCurrentProcess(),
            &mut c,
            std::mem::size_of::<Counters>() as u32,
        )
    };
    assert_ne!(ok, 0);
    (c.working, c.private)
}
#[cfg(not(windows))]
fn process_memory() -> (usize, usize) {
    (0, 0)
}
#[test]
fn retained_heap_and_process_memory_are_bounded_as_cycles_increase() {
    let seed = "0123456789abcdef0123456789abcdef";
    let input = Arc::new(MicroInput::from_value(synthetic(1_000_000, seed, 8, 4, 4, 7)).unwrap());
    let base = LIVE.load(Ordering::Relaxed);
    let mut engine = MicroEngine::new(Arc::clone(&input)).unwrap();
    let practice_ptr = engine.input().practice().balls[0].values.as_ptr();
    let champ_ptr = engine.input().championship().balls[0].values.as_ptr();
    let mut samples = [(0u64, 0usize, 0usize, 0usize, 0usize, 0f64); 4];
    let started = Instant::now();
    for (slot, target) in [0, 10, 100, 1000].into_iter().enumerate() {
        PEAK.store(LIVE.load(Ordering::Relaxed), Ordering::Relaxed);
        while engine.completed() < target {
            engine.cycle().unwrap();
        }
        let live = LIVE.load(Ordering::Relaxed);
        let peak = PEAK.load(Ordering::Relaxed);
        let (rss, private) = process_memory();
        samples[slot] = (
            target,
            live - base,
            peak - base,
            rss,
            private,
            started.elapsed().as_secs_f64() * 1000.,
        );
        assert!(Arc::ptr_eq(engine.input(), &input));
        assert_eq!(
            practice_ptr,
            engine.input().practice().balls[0].values.as_ptr()
        );
        assert_eq!(
            champ_ptr,
            engine.input().championship().balls[0].values.as_ptr()
        );
        let b = engine.bounded_state();
        assert_eq!(b["activePlayers"], 2);
        assert_eq!(b["retainedMatches"], 0);
        assert_eq!(b["retainedCycles"], 0);
    }
    let retained_min = samples[1..].iter().map(|s| s.1).min().unwrap();
    let retained_max = samples[1..].iter().map(|s| s.1).max().unwrap();
    assert!(
        retained_max - retained_min <= 1024,
        "Unexpected retained growth: {samples:?}"
    );
    let peak_max = samples.iter().map(|s| s.2).max().unwrap();
    assert!(
        peak_max < 2 * 1024 * 1024,
        "Unexpected unbounded scratch: {samples:?}"
    );
    let totals = engine.totals();
    let report = json!({"profile":if cfg!(debug_assertions){"debug"}else{"release"},"configuredCycles":1_000_000,"executedCycles":1000,"completedMatches":totals.matches,"completedPoints":totals.points,"retainedHeapRangeAfterWarmup":retained_max-retained_min,"maxAdditionalPeakLiveBytes":peak_max,"samples":samples.map(|(cycles,live,peak,working,private,elapsed)|json!({"cycles":cycles,"additionalLiveHeapBytes":live,"additionalPeakLiveBytes":peak,"workingSetBytes":working,"privateCommitBytes":private,"elapsedMs":elapsed}))});
    let target = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target");
    std::fs::create_dir_all(&target).unwrap();
    std::fs::write(
        target.join(if cfg!(debug_assertions) {
            "memory-debug.json"
        } else {
            "memory-release.json"
        }),
        serde_json::to_vec_pretty(&report).unwrap(),
    )
    .unwrap();
    println!("Micro memory observations: {report}");
    drop(engine);
    assert_eq!(Arc::strong_count(&input), 1);
}
