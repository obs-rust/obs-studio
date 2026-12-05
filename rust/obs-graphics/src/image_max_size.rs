//! Maximum image texture size, held in one atomic shared with image loading.
//!
//! The original unit kept one file-local `static volatile long`; this is that
//! state in Rust, so neither entry point needs a graphics context or runtime.

/// The current maximum image texture size; zero means no known limit.
pub fn get() -> u32 {
    todo!()
}

/// Store the maximum image texture size.
pub fn set(_size: u32) {
    todo!()
}
