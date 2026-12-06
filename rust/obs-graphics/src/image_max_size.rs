//! Maximum image texture size, held in one atomic shared with image loading.
//!
//! The original unit kept one file-local `static volatile long image_max_texture_size`
//! and only loaded or exchanged it with `os_atomic_load_long` /
//! `os_atomic_set_long` (sequential consistency on every host). This is that
//! state in Rust; neither entry point needs a graphics context or runtime.

use std::sync::atomic::{AtomicI64, Ordering};

/// The original file-local `static volatile long`, zero until a graphics
/// device publishes its limit.
///
/// `long` is 64-bit on the ELF and macOS hosts and 32-bit on Windows. A
/// `uint32_t` round-trips through either width because the C getter truncates
/// the stored value back to `uint32_t`, so an `i64` reproduces every
/// observable result on every host.
static IMAGE_MAX_TEXTURE_SIZE: AtomicI64 = AtomicI64::new(0);

/// The current maximum image texture size; zero means no known limit.
pub fn get() -> u32 {
    IMAGE_MAX_TEXTURE_SIZE.load(Ordering::SeqCst) as u32
}

/// Store the maximum image texture size, as the C `(long)size`.
pub fn set(size: u32) {
    IMAGE_MAX_TEXTURE_SIZE.store(i64::from(size), Ordering::SeqCst);
}
