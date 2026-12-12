//! Tsunagi patchbay: an audio patch bay for the terminal, on PipeWire.

pub mod changes;
pub mod engine;
pub mod graph;
pub mod record;
pub mod setup;
pub mod ui;

/// Ctrl+C and SIGTERM ask Tsunagi to stop, so it can clean up first.
pub mod stop_signal {
    use std::sync::atomic::{AtomicBool, Ordering};

    static ASKED: AtomicBool = AtomicBool::new(false);

    extern "C" fn on_signal(_: libc::c_int) {
        ASKED.store(true, Ordering::SeqCst);
    }

    pub fn install() {
        unsafe {
            libc::signal(libc::SIGINT, on_signal as *const () as libc::sighandler_t);
            libc::signal(libc::SIGTERM, on_signal as *const () as libc::sighandler_t);
            libc::signal(libc::SIGHUP, on_signal as *const () as libc::sighandler_t);
        }
    }

    pub fn asked() -> bool {
        ASKED.load(Ordering::SeqCst)
    }
}
