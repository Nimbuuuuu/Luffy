use std::sync::atomic::{AtomicBool, Ordering};

pub mod bench;
pub mod correctness;
pub mod d3d;
pub mod dxr;

static QUIET: AtomicBool = AtomicBool::new(false);

pub fn set_quiet(q: bool) {
    QUIET.store(q, Ordering::Relaxed);
}

#[inline]
pub(crate) fn is_quiet() -> bool {
    QUIET.load(Ordering::Relaxed)
}

#[macro_export]
macro_rules! outln {
    ($($arg:tt)*) => {
        if !$crate::is_quiet() {
            println!($($arg)*);
        }
    };
}
