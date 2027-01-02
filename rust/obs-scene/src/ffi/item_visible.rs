//! `obs_sceneitem_visible()` over the item's Rust-owned state
//! ([`super::item_state`], #7704).
use core::ffi::c_void;
use core::ptr::NonNull;

/// # Safety
/// A non-null item must remain live and readable for this call, as in C.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_sceneitem_visible(item: *const c_void) -> bool {
    let value = NonNull::new(item.cast_mut()).map(|item| {
        // SAFETY: the caller keeps the complete item live.
        unsafe { super::item_state::user_visible(item.as_ptr()) }
    });
    crate::item_visible::visible(value)
}
