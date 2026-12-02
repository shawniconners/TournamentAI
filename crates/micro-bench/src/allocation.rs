#[cfg(feature = "alloc-count")]
mod counted {
    use std::{
        alloc::{GlobalAlloc, Layout, System},
        sync::atomic::{AtomicUsize, Ordering},
    };
    pub static LIVE: AtomicUsize = AtomicUsize::new(0);
    pub static PEAK: AtomicUsize = AtomicUsize::new(0);
    pub static ALLOCS: AtomicUsize = AtomicUsize::new(0);
    pub static BYTES: AtomicUsize = AtomicUsize::new(0);
    pub struct Counting;
    fn added(n: usize) {
        let live = LIVE.fetch_add(n, Ordering::Relaxed) + n;
        PEAK.fetch_max(live, Ordering::Relaxed);
        ALLOCS.fetch_add(1, Ordering::Relaxed);
        BYTES.fetch_add(n, Ordering::Relaxed);
    }
    // Safety: exact System allocator delegation; counters never access allocation contents.
    unsafe impl GlobalAlloc for Counting {
        unsafe fn alloc(&self, l: Layout) -> *mut u8 {
            let p = unsafe { System.alloc(l) };
            if !p.is_null() {
                added(l.size());
            }
            p
        }
        unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
            let p = unsafe { System.alloc_zeroed(l) };
            if !p.is_null() {
                added(l.size());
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
                LIVE.fetch_sub(l.size(), Ordering::Relaxed);
                added(n);
            }
            q
        }
    }
}
#[cfg(feature = "alloc-count")]
#[global_allocator]
static ALLOCATOR: counted::Counting = counted::Counting;
#[derive(Clone, Copy, Default)]
pub struct Snapshot {
    pub live: usize,
    pub peak: usize,
    pub allocations: usize,
    pub bytes: usize,
}
pub fn snapshot() -> Snapshot {
    #[cfg(feature = "alloc-count")]
    {
        use std::sync::atomic::Ordering;
        Snapshot {
            live: counted::LIVE.load(Ordering::Relaxed),
            peak: counted::PEAK.load(Ordering::Relaxed),
            allocations: counted::ALLOCS.load(Ordering::Relaxed),
            bytes: counted::BYTES.load(Ordering::Relaxed),
        }
    }
    #[cfg(not(feature = "alloc-count"))]
    {
        Snapshot::default()
    }
}
pub fn reset_peak() {
    #[cfg(feature = "alloc-count")]
    counted::PEAK.store(
        counted::LIVE.load(std::sync::atomic::Ordering::Relaxed),
        std::sync::atomic::Ordering::Relaxed,
    );
}
