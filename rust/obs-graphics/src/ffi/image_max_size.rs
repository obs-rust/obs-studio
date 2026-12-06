//! Thin ABI shims over the safe image max-size state.
use crate::image_max_size;

/// The current maximum image texture size; zero means no known limit.
#[unsafe(no_mangle)]
pub extern "C" fn gs_image_max_texture_size() -> u32 {
    image_max_size::get()
}

/// Store the maximum image texture size.
#[unsafe(no_mangle)]
pub extern "C" fn gs_image_set_max_texture_size(size: u32) {
    image_max_size::set(size);
}
