//! The Windows side of [`crate::device_enum`]: the adapter
//! `libobs/util/windows/device-enum-adapter.c.h` is the only code that makes
//! the DXGI calls, so the safe core asks this host for its three steps.
//!
//! The factory handle is the host's own field: each `enum_graphics_device_luids()`
//! shim creates a [`Dxgi`], so nothing is kept in a global and a failed
//! creation leaves no handle behind.

use core::ffi::c_int;
use core::ffi::c_void;
use core::ptr;

use crate::device_enum::{Adapter, Host};

/// `DEVICE_ENUM_ADAPTER_NONE` of `util/windows/device-enum-adapter.h`.
const ADAPTER_NONE: c_int = 0;
/// `DEVICE_ENUM_ADAPTER_UNDESCRIBED` of `util/windows/device-enum-adapter.h`.
const ADAPTER_UNDESCRIBED: c_int = 1;
/// `DEVICE_ENUM_ADAPTER_DESCRIBED` of `util/windows/device-enum-adapter.h`.
const ADAPTER_DESCRIBED: c_int = 2;

unsafe extern "C" {
    /// `CreateDXGIFactory1(&IID_IDXGIFactory1, &factory)`: the factory, or
    /// NULL when it failed.
    fn device_enum_factory_create() -> *mut c_void;
    /// `EnumAdapters1(factory, index)`, then `GetDesc()` and `Release()`:
    /// returns the `device_enum_adapter` found and writes the LUID when it is
    /// `DEVICE_ENUM_ADAPTER_DESCRIBED`.
    fn device_enum_adapter_at(factory: *mut c_void, index: u32, luid: *mut u64) -> c_int;
    /// The factory's `Release()`.
    fn device_enum_factory_release(factory: *mut c_void);
}

/// The adapter host: each [`Host`] step is one `device_enum_*` function of
/// `util/windows/device-enum-adapter.c.h`.
#[derive(Debug)]
pub struct Dxgi {
    /// The factory `device_enum_factory_create()` returned, or NULL before
    /// creation and after the release.
    factory: *mut c_void,
}

impl Default for Dxgi {
    /// A host with no factory yet.
    fn default() -> Dxgi {
        Dxgi {
            factory: ptr::null_mut(),
        }
    }
}

impl Host for Dxgi {
    fn create_factory(&mut self) -> bool {
        // SAFETY: no arguments; the result is either NULL or a factory this
        // host releases once.
        self.factory = unsafe { device_enum_factory_create() };
        !self.factory.is_null()
    }

    fn adapter_at(&mut self, index: u32) -> Adapter {
        let mut luid: u64 = 0;
        // SAFETY: `self.factory` is the live factory `create_factory()`
        // stored; `luid` is writable for the call and only read when the
        // adapter reports it wrote the LUID.
        let found = unsafe { device_enum_adapter_at(self.factory, index, &raw mut luid) };
        match found {
            ADAPTER_NONE => Adapter::None,
            ADAPTER_UNDESCRIBED => Adapter::Undescribed,
            ADAPTER_DESCRIBED => Adapter::Described(luid),
            // The adapter's enum holds only the three values above.
            _ => Adapter::None,
        }
    }

    fn release_factory(&mut self) {
        if self.factory.is_null() {
            return;
        }
        // SAFETY: the factory was returned by `create_factory()` and is
        // released once; the field is cleared so a second call is a no-op.
        unsafe { device_enum_factory_release(self.factory) };
        self.factory = ptr::null_mut();
    }
}
