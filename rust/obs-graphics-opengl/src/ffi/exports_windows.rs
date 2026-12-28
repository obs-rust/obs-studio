//! The exports the C module has only on Windows: the two required imports of
//! `libobs/graphics/graphics-imports-windows.h`. Its optional ones are for
//! Direct3D, and the C module does not have them. Placeholders, as in
//! [`super::exports`].

#[unsafe(no_mangle)]
pub extern "C" fn device_gdi_texture_available() -> bool {
    false
}

#[unsafe(no_mangle)]
pub extern "C" fn device_shared_texture_available() -> bool {
    false
}
