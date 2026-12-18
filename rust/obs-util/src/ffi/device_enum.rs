//! C ABI for `libobs/util/windows/device-enum.c.h` (#7145): the graphics
//! device enumeration.
//!
//! `enum_graphics_device_luids()` is declared `EXPORT` in
//! `util/windows/device-enum.h`, so
//! `libobs/cmake/rust-exports.d/obs-util-device_enum.txt` lists it and
//! Windows exports it. Every DXGI call is a `device_enum_*` step of
//! `util/windows/device-enum-adapter.c.h`, compiled in the
//! `libobs.rust-device-enum` group the hybrid keeps. The safe core in
//! [`crate::device_enum`] makes the decisions; this file keeps the caller's
//! callback behind the ABI. The module is `#[cfg(windows)]`: elsewhere the
//! C definition stays and this file has no code.
//!
//! `uint32_t` and `uint64_t` are the C types of the callback's index and
//! LUID; its return is C `bool`.
//!
//! Intentional differences from C, only where C has undefined behavior: a
//! null `device_luid` does nothing (C calls it).

#[cfg(windows)]
mod shims {
    use core::ffi::c_void;

    use crate::platform::windows::device_enum::Dxgi;

    /// `device_luid_cb`: the caller's `(void *param, uint32_t idx, uint64_t luid)`.
    pub type DeviceLuidCb = unsafe extern "C" fn(param: *mut c_void, idx: u32, luid: u64) -> bool;

    /// Same contract as the C `enum_graphics_device_luids()`.
    ///
    /// # Safety
    ///
    /// `device_luid` is null or a callback valid for the call, and `param` is
    /// whatever it expects.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn enum_graphics_device_luids(
        device_luid: Option<DeviceLuidCb>,
        param: *mut c_void,
    ) {
        let Some(device_luid) = device_luid else {
            return;
        };
        let mut host = Dxgi::default();
        // SAFETY: `device_luid` and `param` are the caller's for the call,
        // forwarded as the C forwards them.
        crate::device_enum::enum_graphics_device_luids(&mut host, |index, luid| unsafe {
            device_luid(param, index, luid)
        });
    }
}

#[cfg(windows)]
pub use shims::*;
