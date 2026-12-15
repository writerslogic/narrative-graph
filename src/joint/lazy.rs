use std::ops::Deref;
use std::sync::OnceLock;

/// `std::sync::LazyLock` (Rust 1.80) for the crate's 1.77 MSRV.
pub(super) struct Lazy<T> {
    cell: OnceLock<T>,
    init: fn() -> T,
}

impl<T> Lazy<T> {
    pub(super) const fn new(init: fn() -> T) -> Self {
        Self {
            cell: OnceLock::new(),
            init,
        }
    }
}

impl<T> Deref for Lazy<T> {
    type Target = T;

    fn deref(&self) -> &T {
        self.cell.get_or_init(self.init)
    }
}
