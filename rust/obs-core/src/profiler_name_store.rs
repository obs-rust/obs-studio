//! Borrow the core's profiler name store; ownership and lifetime stay with C.

/// Return the store the host reports, or `None` when the field holds null.
///
/// The store is borrowed: this copies its token, never the store or its names,
/// and takes no reference on it.
pub fn store<T: Copy>(reported: Option<T>) -> Option<T> {
    reported
}
