//! The Windows DXGI walk behind `device_enum_adapters`: the C backend's
//! `EnumD3DAdapters` (`libobs-d3d11/d3d11-subsystem.cpp.hpp:939-971`),
//! `CreateDXGIFactory1` + `IDXGIFactory1::EnumAdapters1` +
//! `IDXGIAdapter::GetDesc` called through their COM vtables. The FFI
//! conventions follow `rust/obs-gpu-status/src/platform/windows.rs`; the
//! vtable slots and the `DXGI_ADAPTER_DESC` layout are verified against
//! dxgi.h 10.0.26100.0. Unlike that crate this walks `GetDesc` /
//! `DXGI_ADAPTER_DESC` - the description C reads here - not `GetDesc1` /
//! `DXGI_ADAPTER_DESC1`.

use std::ffi::{CStr, c_char, c_int, c_void};
use std::sync::OnceLock;

#[repr(C)]
pub(crate) struct Guid {
    pub(crate) data1: u32,
    pub(crate) data2: u16,
    pub(crate) data3: u16,
    pub(crate) data4: [u8; 8],
}

/// `IID_IDXGIFactory1`: 770aae78-f26f-4dba-a829-253c83d1b387.
pub(crate) const IID_IDXGI_FACTORY1: Guid = Guid {
    data1: 0x770a_ae78,
    data2: 0xf26f,
    data3: 0x4dba,
    data4: [0xa8, 0x29, 0x25, 0x3c, 0x83, 0xd1, 0xb3, 0x87],
};

/// `IID_IDXGIDevice`: 54ec77fa-1377-44e6-8c32-88fd5f44c84c (`dxgi.h`).
pub(crate) const IID_IDXGI_DEVICE: Guid = Guid {
    data1: 0x54ec_77fa,
    data2: 0x1377,
    data3: 0x44e6,
    data4: [0x8c, 0x32, 0x88, 0xfd, 0x5f, 0x44, 0xc8, 0x4c],
};

/// `DXGI_ADAPTER_DESC` (dxgi.h): what `IDXGIAdapter::GetDesc` writes.
#[repr(C)]
pub(crate) struct AdapterDesc {
    pub(crate) description: [u16; 128],
    pub(crate) vendor_id: u32,
    pub(crate) device_id: u32,
    pub(crate) sub_sys_id: u32,
    pub(crate) revision: u32,
    pub(crate) dedicated_video_memory: usize,
    pub(crate) dedicated_system_memory: usize,
    pub(crate) shared_system_memory: usize,
    pub(crate) adapter_luid_low: u32,
    pub(crate) adapter_luid_high: i32,
}

// `sizeof(DXGI_ADAPTER_DESC)` from dxgi.h: 256 + 4 * 4 + 3 * SIZE_T + 8.
#[cfg(target_pointer_width = "64")]
const _: () = assert!(std::mem::size_of::<AdapterDesc>() == 304);
#[cfg(target_pointer_width = "32")]
const _: () = assert!(std::mem::size_of::<AdapterDesc>() == 292);

// Vtable slots: IUnknown 0-2, IDXGIObject 3-6, IDXGIFactory 7-11,
// IDXGIFactory1 12-13; IDXGIAdapter 7-9 (`EnumOutputs` 7, `GetDesc` 8).
const SLOT_RELEASE: usize = 2;
pub(crate) const SLOT_ENUM_ADAPTERS1: usize = 12;
pub(crate) const SLOT_GET_DESC: usize = 8;

/// `S_OK`: C's loop condition is strict equality, so anything else -
/// `DXGI_ERROR_NOT_FOUND` past the last adapter included - ends the walk.
const S_OK: i32 = 0;

/// Microsoft's basic renderer, which C ignores: `desc.VendorId == 0x1414 &&
/// desc.DeviceId == 0x8c` (d3d11-subsystem.cpp.hpp:961).
const MS_BASIC_VENDOR_ID: u32 = 0x1414;
const MS_BASIC_DEVICE_ID: u32 = 0x8c;

/// C's `char name[512]` for the adapter description.
const NAME_BUF: usize = 512;

/// `CP_UTF8`: the code page C's `wchar_to_utf8` converts with
/// (`libobs/util/utf8.c`).
const CP_UTF8: u32 = 65001;

/// `LOG_WARNING` (`libobs/util/base.h:57`).
pub(crate) const LOG_WARNING: c_int = 200;

#[link(name = "dxgi")]
unsafe extern "system" {
    pub(crate) fn CreateDXGIFactory1(riid: *const Guid, factory: *mut *mut c_void) -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleW(module_name: *const u16) -> *mut c_void;
    fn GetProcAddress(module: *mut c_void, proc_name: *const u8) -> *const c_void;
    fn WideCharToMultiByte(
        code_page: u32,
        flags: u32,
        wide: *const u16,
        wide_len: i32,
        multi_byte: *mut u8,
        multi_byte_len: i32,
        default_char: *const u8,
        used_default_char: *mut i32,
    ) -> i32;
}

/// "obs.dll\0" in UTF-16: the production core's name
/// (`cmake/cross/CMakeLists.txt:279`, `OUTPUT_NAME obs`).
const OBS_DLL: [u16; 8] = [
    b'o' as u16,
    b'b' as u16,
    b's' as u16,
    b'.' as u16,
    b'd' as u16,
    b'l' as u16,
    b'l' as u16,
    0,
];

/// `blog`'s type, as obs-core declares it (`rust/obs-core/src/ffi/
/// module_load_core.rs:79`). cdecl: `EXPORT` is `__declspec(dllexport)` with
/// no calling convention (`libobs/util/c99defs.h:49`).
type Blog = unsafe extern "C" fn(c_int, *const c_char, ...);

/// libobs's `blog`, resolved once: the core that loads this module exports it
/// (`libobs/util/base.h:91`), but the module also loads standalone in the
/// tests, where the warning is skipped.
static BLOG: OnceLock<Option<Blog>> = OnceLock::new();

pub(crate) fn blog() -> Option<Blog> {
    *BLOG.get_or_init(resolve_blog)
}

fn resolve_blog() -> Option<Blog> {
    let proc = core_symbol(c"blog")?;
    // SAFETY: `blog` is `void blog(int, const char *, ...)` as exported
    // (libobs/util/base.h:91), and a function pointer and this raw pointer
    // have the same representation.
    Some(unsafe { std::mem::transmute::<*const c_void, Blog>(proc) })
}

/// Resolves an export of the core: `obs.dll` when it is loaded (production),
/// otherwise the main executable (`GetModuleHandleW(NULL)`), which is where
/// the test binary exports `bfree` (`/EXPORT:bfree` on `obs-tests-graphics`).
/// `None` when neither module exports `name`.
pub(crate) fn core_symbol(name: &CStr) -> Option<*const c_void> {
    // SAFETY: NUL-terminated UTF-16 module name; NULL when the core is not
    // loaded, the standalone-test case.
    let core = unsafe { GetModuleHandleW(OBS_DLL.as_ptr()) };
    let module = if core.is_null() {
        // SAFETY: NULL asks for the main executable's module handle.
        unsafe { GetModuleHandleW(std::ptr::null()) }
    } else {
        core
    };
    if module.is_null() {
        return None;
    }
    // SAFETY: `module` is a live module handle; `name` is NUL-terminated.
    let proc = unsafe { GetProcAddress(module, name.as_ptr().cast()) };
    if proc.is_null() { None } else { Some(proc) }
}

/// The vtable entry at `slot` of COM object `object`.
///
/// # Safety
/// `object` is a live COM interface pointer whose vtable has `slot`.
pub(crate) unsafe fn vtable_slot(object: *mut c_void, slot: usize) -> *const c_void {
    // SAFETY: a COM object starts with a pointer to its vtable of function
    // pointers; the caller guarantees the slot exists.
    unsafe { *(*(object as *const *const *const c_void)).add(slot) }
}

/// # Safety
/// `object` is a live COM interface pointer the caller owns one reference to.
pub(crate) unsafe fn release(object: *mut c_void) {
    // SAFETY: slot 2 of every COM interface is IUnknown::Release.
    unsafe {
        let f: unsafe extern "system" fn(*mut c_void) -> u32 =
            std::mem::transmute(vtable_slot(object, SLOT_RELEASE));
        f(object);
    }
}

/// `device_enum_adapters`'s body: C's `EnumD3DAdapters` walk with its
/// `HRError` catch (`d3d11-subsystem.cpp.hpp:939-986`), as `true` unless the
/// factory cannot be created. C ignores its `device` parameter
/// (`UNUSED_PARAMETER`).
///
/// # Safety
/// `param` is valid for as long as `callback` uses it, and `callback` -
/// when `Some` - is a valid function pointer. C calls through both
/// unchecked; the loader validates the callback before reaching the
/// export.
pub unsafe fn enum_adapters(
    callback: Option<unsafe extern "C" fn(*mut c_void, *const c_char, u32) -> bool>,
    param: *mut c_void,
) -> bool {
    // C calls through the callback unchecked; the loader validates it first
    // (`gs_valid_p`), and a missing one reports failure so the dispatcher
    // falls back to "Default".
    let Some(callback) = callback else {
        return false;
    };

    let mut factory: *mut c_void = std::ptr::null_mut();
    // SAFETY: a valid IID and an out-pointer; on success we own `factory`.
    let hr = unsafe { CreateDXGIFactory1(&IID_IDXGI_FACTORY1, &mut factory) };
    if hr < 0 || factory.is_null() {
        // C throws `HRError("Failed to create DXGIFactory", hr)` and the
        // catch logs it (d3d11-subsystem.cpp.hpp:948, 983).
        if let Some(blog) = blog() {
            // SAFETY: a static format, the C's message text and the HRESULT.
            unsafe {
                blog(
                    LOG_WARNING,
                    c"Failed enumerating devices: %s (%08lX)".as_ptr(),
                    c"Failed to create DXGIFactory".as_ptr(),
                    hr as u32,
                );
            }
        }
        return false;
    }

    // SAFETY: `factory` is a live IDXGIFactory1; its vtable has slot 12.
    let enum_adapters1: unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> i32 =
        unsafe { std::mem::transmute(vtable_slot(factory, SLOT_ENUM_ADAPTERS1)) };
    for index in 0u32.. {
        let mut adapter: *mut c_void = std::ptr::null_mut();
        // SAFETY: a live factory and an out-pointer; on success we own
        // `adapter`.
        let hr = unsafe { enum_adapters1(factory, index, &mut adapter) };
        if hr != S_OK {
            break;
        }
        // SAFETY: `adapter` is a live IDXGIAdapter; its vtable has slot 8,
        // and `desc` is writable and fully initialised by a successful
        // GetDesc.
        let mut desc: AdapterDesc = unsafe { std::mem::zeroed() };
        // SAFETY: as above.
        let hr = unsafe {
            let get_desc: unsafe extern "system" fn(*mut c_void, *mut AdapterDesc) -> i32 =
                std::mem::transmute(vtable_slot(adapter, SLOT_GET_DESC));
            get_desc(adapter, &mut desc)
        };
        if hr < 0 {
            // C `continue`s; its ComPtr releases the adapter on the next
            // Assign or at scope end.
            // SAFETY: we own one reference to `adapter`.
            unsafe { release(adapter) };
            continue;
        }
        if desc.vendor_id == MS_BASIC_VENDOR_ID && desc.device_id == MS_BASIC_DEVICE_ID {
            // SAFETY: as above.
            unsafe { release(adapter) };
            continue;
        }
        // C: `char name[512] = ""` and
        // `os_wcs_to_utf8(desc.Description, 0, name, sizeof(name))`
        // (`libobs/util/platform-conversions.c.h:105`): len 0 converts up to
        // the description's first NUL, the capacity is `dst_size - 1`, and
        // the result is NUL-terminated at the converted length. Inlined
        // rather than taken from obs-util's port because this module ships
        // as a standalone DLL: obs-util's rlib references libobs symbols
        // (`blog`, `bcrash`, ...) that exist only in obs.dll, and a cdylib
        // must resolve every symbol at link time. The conversion itself is
        // the Win32 call C makes - `WideCharToMultiByte` with `CP_UTF8` and
        // no flags (`libobs/util/utf8.c`).
        let text = &desc.description[..desc
            .description
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(desc.description.len())];
        let mut name = [0u8; NAME_BUF];
        // SAFETY: `text` covers `text.len()` units; `name` covers
        // `NAME_BUF - 1` bytes; no default character, as in C.
        let written = unsafe {
            WideCharToMultiByte(
                CP_UTF8,
                0,
                text.as_ptr(),
                text.len() as i32,
                name.as_mut_ptr(),
                (NAME_BUF - 1) as i32,
                std::ptr::null(),
                std::ptr::null_mut(),
            )
        };
        // The API returns 0 on failure - which C also NUL-terminates at
        // index 0 - and at most `NAME_BUF - 1` bytes otherwise; 128 UTF-16
        // units convert to at most 384 UTF-8 bytes, so the buffer always
        // fits.
        name[usize::try_from(written).unwrap_or(0)] = 0;
        // SAFETY: `name` is NUL-terminated and outlives the call; the
        // callback gets C's raw DXGI index.
        let stop = !unsafe { callback(param, name.as_ptr().cast(), index) };
        // SAFETY: we own one reference to `adapter`.
        unsafe { release(adapter) };
        if stop {
            break;
        }
    }
    // SAFETY: we own one reference to `factory`.
    unsafe { release(factory) };
    true
}
