//! Thread-scoped operational interruption. Never part of scientific state.
#![forbid(unsafe_code)]
use std::{
    cell::RefCell,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};
thread_local! { static CANCEL: RefCell<Option<Arc<AtomicBool>>> = const { RefCell::new(None) }; }
pub fn cancelled() -> bool {
    CANCEL.with(|c| {
        c.borrow()
            .as_ref()
            .is_some_and(|c| c.load(Ordering::Acquire))
    })
}
pub fn scoped<T>(cancel: Arc<AtomicBool>, run: impl FnOnce() -> T) -> T {
    struct Restore(Option<Arc<AtomicBool>>);
    impl Drop for Restore {
        fn drop(&mut self) {
            CANCEL.with(|c| *c.borrow_mut() = self.0.take());
        }
    }
    let _restore = Restore(CANCEL.with(|c| c.replace(Some(cancel))));
    run()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scope_restores_after_unwind_and_is_thread_local() {
        let flag = Arc::new(AtomicBool::new(true));
        assert!(std::panic::catch_unwind(|| scoped(flag, || {
            assert!(cancelled());
            assert!(!std::thread::spawn(cancelled).join().unwrap());
            panic!("interrupted");
        }))
        .is_err());
        assert!(!cancelled());
    }
}
