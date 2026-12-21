//! The Windows D3D11 GPU timer exports: C's `gs_timer` / `gs_timer_range`
//! (`libobs-d3d11/d3d11-subsystem.hpp:440-463`), their `Rebuild` and
//! `Release` (`libobs-d3d11/d3d11-rebuild.cpp.hpp:287-311`), the
//! `device_timer_create` / `device_timer_range_create` device methods
//! (`d3d11-subsystem.cpp.hpp:1903-1927`) and the readback exports
//! (`:3198-3252`, `libobs-d3d11/d3d11-timer-readback.hpp:17-50`).
//!
//! The device-free bookkeeping (query descriptors, the non-blocking
//! `GetData` protocol and the `TIMESTAMP_DISJOINT` decoding) lives in
//! `timers_pure.rs`; this file holds the heap objects, the COM calls and
//! the `pub(crate)` entry points `exports.rs` calls. The vtable slots are
//! verified against d3d11.h 10.0.26100.0.
#![allow(
    unsafe_code,
    reason = "the D3D11 COM vtables and the gs_exports C ABI surface are \
              all unsafe"
)]

use std::ffi::c_void;
use std::ptr;

use super::d3d11;
use super::exports::{gs_device_t, gs_timer_range_t, gs_timer_t};
use super::rebuild_pure::ObjKind;
use super::swapchain::{com_method, log_catch_error};
use super::swapchain_pure::HRError;
use super::textures::{check_create_hr, d3d_device};
use super::textures_pure as tp;
use super::timers_pure::{self as pure, D3d11QueryDesc};

/// `ID3D11Device::CreateQuery`.
const SLOT_CREATE_QUERY: usize = 24;
/// `ID3D11DeviceContext::Begin`.
const SLOT_BEGIN: usize = 27;
/// `ID3D11DeviceContext::End`.
const SLOT_END: usize = 28;
/// `ID3D11DeviceContext::GetData`.
const SLOT_GET_DATA: usize = 29;

/// `sizeof(uint64_t)`: the size `gs_timer_get_data` reads back.
const TIMESTAMP_SIZE: u32 = 8;
/// `sizeof(D3D11_QUERY_DATA_TIMESTAMP_DISJOINT)`: the size
/// `gs_timer_range_get_data` reads back.
const TIMESTAMP_DISJOINT_SIZE: u32 = 16;

// --- COM wrappers -----------------------------------------------------------

/// `ID3D11Device::CreateQuery` (slot 24).
///
/// # Safety
/// `device` is a live `ID3D11Device`, `desc` a live descriptor and `out` a
/// live out pointer.
unsafe fn create_query(device: *mut c_void, desc: &D3d11QueryDesc, out: *mut *mut c_void) -> i32 {
    type CreateQuery =
        unsafe extern "system" fn(*mut c_void, *const D3d11QueryDesc, *mut *mut c_void) -> i32;
    // SAFETY: `device` is a live ID3D11Device.
    let create: CreateQuery = unsafe { com_method(device, SLOT_CREATE_QUERY) };
    // SAFETY: the caller's guarantees.
    unsafe { create(device, desc, out) }
}

/// `ID3D11DeviceContext::Begin` (slot 27).
///
/// # Safety
/// `context` is a live `ID3D11DeviceContext` and `query` a live
/// `ID3D11Query`.
unsafe fn begin(context: *mut c_void, query: *mut c_void) {
    type Begin = unsafe extern "system" fn(*mut c_void, *mut c_void);
    // SAFETY: `context` is a live ID3D11DeviceContext.
    let begin: Begin = unsafe { com_method(context, SLOT_BEGIN) };
    // SAFETY: the caller's guarantees.
    unsafe { begin(context, query) };
}

/// `ID3D11DeviceContext::End` (slot 28).
///
/// # Safety
/// `context` is a live `ID3D11DeviceContext` and `query` a live
/// `ID3D11Query`.
unsafe fn end(context: *mut c_void, query: *mut c_void) {
    type End = unsafe extern "system" fn(*mut c_void, *mut c_void);
    // SAFETY: `context` is a live ID3D11DeviceContext.
    let end: End = unsafe { com_method(context, SLOT_END) };
    // SAFETY: the caller's guarantees.
    unsafe { end(context, query) };
}

/// `ID3D11DeviceContext::GetData` (slot 29).
///
/// # Safety
/// `context` is a live `ID3D11DeviceContext`, `query` a live
/// `ID3D11Query` and `data` valid for `data_size` writable bytes.
unsafe fn get_data(
    context: *mut c_void,
    query: *mut c_void,
    data: *mut c_void,
    data_size: u32,
    flags: u32,
) -> i32 {
    type GetData =
        unsafe extern "system" fn(*mut c_void, *mut c_void, *mut c_void, u32, u32) -> i32;
    // SAFETY: `context` is a live ID3D11DeviceContext.
    let get: GetData = unsafe { com_method(context, SLOT_GET_DATA) };
    // SAFETY: the caller's guarantees.
    unsafe { get(context, query, data, data_size, flags) }
}

// --- Heap objects -----------------------------------------------------------

/// The heap object behind a `gs_timer_t` handle: C's `gs_timer`
/// (`d3d11-subsystem.hpp:440-452`).
pub(crate) struct Timer {
    device: *mut gs_device_t,
    query_begin: *mut c_void,
    query_end: *mut c_void,
}

/// The heap object behind a `gs_timer_range_t` handle: C's
/// `gs_timer_range` (`d3d11-subsystem.hpp:454-463`).
pub(crate) struct TimerRange {
    device: *mut gs_device_t,
    query_disjoint: *mut c_void,
}

impl Drop for Timer {
    fn drop(&mut self) {
        // C's `Release` (`hpp:449-452`): one reference per query.
        for query in [self.query_end, self.query_begin] {
            if !query.is_null() {
                // SAFETY: the field owns one COM reference.
                unsafe { super::dxgi::release(query) };
            }
        }
    }
}

impl Drop for TimerRange {
    fn drop(&mut self) {
        // C's `Release` (`hpp:459`).
        if !self.query_disjoint.is_null() {
            // SAFETY: the field owns one COM reference.
            unsafe { super::dxgi::release(self.query_disjoint) };
        }
    }
}

impl Timer {
    /// `gs_timer::Rebuild` (`d3d11-rebuild.cpp.hpp:287-300`): two
    /// `D3D11_QUERY_TIMESTAMP` queries; either failure is
    /// `"Failed to create timer"`.
    ///
    /// # Safety
    /// `d3d_device` is a live `ID3D11Device`.
    pub(crate) unsafe fn rebuild(&mut self, d3d_device: *mut c_void) -> Result<(), HRError> {
        if d3d_device.is_null() {
            // A failed rebuild leaves the device torn down; report the
            // creation failure instead of calling CreateQuery on NULL.
            return Err(HRError::new(tp::ERR_CREATE_TIMER, 0));
        }
        let desc = pure::query_desc(pure::D3D11_QUERY_TIMESTAMP);
        let mut query_begin: *mut c_void = ptr::null_mut();
        // SAFETY: d3d_device is live and `query_begin` is a valid out
        // pointer.
        let hr = unsafe { create_query(d3d_device, &desc, &mut query_begin) };
        self.query_begin = unsafe { check_create_hr(hr, query_begin, tp::ERR_CREATE_TIMER)? };
        let mut query_end: *mut c_void = ptr::null_mut();
        // SAFETY: as above.
        let hr = unsafe { create_query(d3d_device, &desc, &mut query_end) };
        self.query_end = unsafe { check_create_hr(hr, query_end, tp::ERR_CREATE_TIMER)? };
        Ok(())
    }

    /// C's `Release` (`hpp:449-452`): release the queries, keep the box.
    ///
    /// # Safety
    /// Every non-NULL field owns one COM reference.
    pub(crate) unsafe fn release(&mut self) {
        for query in [self.query_end, self.query_begin] {
            if !query.is_null() {
                // SAFETY: the field owns one COM reference.
                unsafe { super::dxgi::release(query) };
            }
        }
        self.query_begin = ptr::null_mut();
        self.query_end = ptr::null_mut();
    }
}

impl TimerRange {
    /// `gs_timer_range::Rebuild` (`d3d11-rebuild.cpp.hpp:302-311`): one
    /// `D3D11_QUERY_TIMESTAMP_DISJOINT` query.
    ///
    /// # Safety
    /// `d3d_device` is a live `ID3D11Device`.
    pub(crate) unsafe fn rebuild(&mut self, d3d_device: *mut c_void) -> Result<(), HRError> {
        if d3d_device.is_null() {
            // A failed rebuild leaves the device torn down; report the
            // creation failure instead of calling CreateQuery on NULL.
            return Err(HRError::new(tp::ERR_CREATE_TIMER, 0));
        }
        let desc = pure::query_desc(pure::D3D11_QUERY_TIMESTAMP_DISJOINT);
        let mut query_disjoint: *mut c_void = ptr::null_mut();
        // SAFETY: d3d_device is live and `query_disjoint` is a valid out
        // pointer.
        let hr = unsafe { create_query(d3d_device, &desc, &mut query_disjoint) };
        self.query_disjoint = unsafe { check_create_hr(hr, query_disjoint, tp::ERR_CREATE_TIMER)? };
        Ok(())
    }

    /// C's `Release` (`hpp:459`).
    ///
    /// # Safety
    /// A non-NULL field owns one COM reference.
    pub(crate) unsafe fn release(&mut self) {
        if !self.query_disjoint.is_null() {
            // SAFETY: the field owns one COM reference.
            unsafe { super::dxgi::release(self.query_disjoint) };
        }
        self.query_disjoint = ptr::null_mut();
    }
}

// --- Device creates ---------------------------------------------------------

/// C's `device_timer_create` (`d3d11-subsystem.cpp.hpp:1903-1914`): NULL
/// device returns NULL silently; a creation failure logs the catch string
/// and details and returns NULL.
///
/// # Safety
/// `device` is NULL or a live `device_create` handle.
pub(crate) unsafe fn device_timer_create(device: *mut gs_device_t) -> *mut gs_timer_t {
    if device.is_null() {
        return ptr::null_mut();
    }
    // SAFETY: device is live per the contract above.
    let d3d_device = unsafe { d3d_device(device) };
    let mut timer = Box::new(Timer {
        device,
        query_begin: ptr::null_mut(),
        query_end: ptr::null_mut(),
    });
    // SAFETY: d3d_device is live.
    if let Err(error) = unsafe { timer.rebuild(d3d_device) } {
        // SAFETY: device is live.
        unsafe { log_catch_error(tp::LOG_TIMER_CREATE_FAILED, &error, device) };
        return ptr::null_mut();
    }
    let token = Box::into_raw(timer).cast::<gs_timer_t>();
    // SAFETY: device is live; scope the state borrow.
    unsafe {
        d3d11::state(device)
            .objects
            .register(ObjKind::Timer, token.cast::<c_void>())
    };
    token
}

/// C's `device_timer_range_create` (`d3d11-subsystem.cpp.hpp:1916-1927`).
///
/// # Safety
/// `device` is NULL or a live `device_create` handle.
pub(crate) unsafe fn device_timer_range_create(device: *mut gs_device_t) -> *mut gs_timer_range_t {
    if device.is_null() {
        return ptr::null_mut();
    }
    // SAFETY: device is live per the contract above.
    let d3d_device = unsafe { d3d_device(device) };
    let mut range = Box::new(TimerRange {
        device,
        query_disjoint: ptr::null_mut(),
    });
    // SAFETY: d3d_device is live.
    if let Err(error) = unsafe { range.rebuild(d3d_device) } {
        // SAFETY: device is live.
        unsafe { log_catch_error(tp::LOG_TIMER_RANGE_CREATE_FAILED, &error, device) };
        return ptr::null_mut();
    }
    let token = Box::into_raw(range).cast::<gs_timer_range_t>();
    // SAFETY: device is live; scope the state borrow.
    unsafe {
        d3d11::state(device)
            .objects
            .register(ObjKind::TimerRange, token.cast::<c_void>())
    };
    token
}

// --- Destroy ----------------------------------------------------------------

/// C's `gs_timer_destroy` (`d3d11-subsystem.cpp.hpp:3198-3202`): unregister,
/// release the queries and free the box. NULL is a no-op.
///
/// # Safety
/// `timer` is NULL or a live handle from `device_timer_create` that has not
/// been destroyed.
pub(crate) unsafe fn gs_timer_destroy(timer: *mut gs_timer_t) {
    if timer.is_null() {
        return;
    }
    // SAFETY: non-NULL live handles are heap `Timer`s.
    let pointer = timer.cast::<Timer>();
    // SAFETY: the handle is live.
    let device = unsafe { (*pointer).device };
    if !device.is_null() {
        // SAFETY: device is live; scope the state borrow.
        unsafe {
            d3d11::state(device)
                .objects
                .unregister(timer.cast::<c_void>())
        };
    }
    // SAFETY: the boxed Timer is unregistered; Drop releases its queries.
    drop(unsafe { Box::from_raw(pointer) });
}

/// C's `gs_timer_range_destroy` (`d3d11-subsystem.cpp.hpp:3229-3232`).
///
/// # Safety
/// `range` is NULL or a live handle from `device_timer_range_create` that
/// has not been destroyed.
pub(crate) unsafe fn gs_timer_range_destroy(range: *mut gs_timer_range_t) {
    if range.is_null() {
        return;
    }
    // SAFETY: non-NULL live handles are heap `TimerRange`s.
    let pointer = range.cast::<TimerRange>();
    // SAFETY: the handle is live.
    let device = unsafe { (*pointer).device };
    if !device.is_null() {
        // SAFETY: device is live; scope the state borrow.
        unsafe {
            d3d11::state(device)
                .objects
                .unregister(range.cast::<c_void>())
        };
    }
    // SAFETY: the boxed TimerRange is unregistered; Drop releases its query.
    drop(unsafe { Box::from_raw(pointer) });
}

// --- Timer exports ----------------------------------------------------------

/// The live `ID3D11DeviceContext` behind a timer's device; NULL when the
/// handle has no device.
///
/// # Safety
/// `device` is NULL or a live `device_create` handle.
unsafe fn context(device: *mut gs_device_t) -> *mut c_void {
    if device.is_null() {
        return ptr::null_mut();
    }
    // SAFETY: per the contract above.
    unsafe { d3d11::state(device).context }
}

/// C's `gs_timer_begin` (`d3d11-subsystem.cpp.hpp:3204-3207`):
/// `context->End(queryBegin)`. The HRESULT is ignored.
///
/// # Safety
/// `timer` is NULL or a live handle from `device_timer_create`.
pub(crate) unsafe fn gs_timer_begin(timer: *mut gs_timer_t) {
    if timer.is_null() {
        return;
    }
    // SAFETY: non-NULL live handles are heap `Timer`s.
    let timer = unsafe { &*timer.cast::<Timer>() };
    // SAFETY: the timer's device is live.
    let context = unsafe { context(timer.device) };
    if context.is_null() || timer.query_begin.is_null() {
        return;
    }
    // SAFETY: context and the query are live.
    unsafe { end(context, timer.query_begin) };
}

/// C's `gs_timer_end` (`d3d11-subsystem.cpp.hpp:3209-3212`):
/// `context->End(queryEnd)`.
///
/// # Safety
/// `timer` is NULL or a live handle from `device_timer_create`.
pub(crate) unsafe fn gs_timer_end(timer: *mut gs_timer_t) {
    if timer.is_null() {
        return;
    }
    // SAFETY: non-NULL live handles are heap `Timer`s.
    let timer = unsafe { &*timer.cast::<Timer>() };
    // SAFETY: the timer's device is live.
    let context = unsafe { context(timer.device) };
    if context.is_null() || timer.query_end.is_null() {
        return;
    }
    // SAFETY: context and the query are live.
    unsafe { end(context, timer.query_end) };
}

/// C's `gs_timer_get_data` (`d3d11-subsystem.cpp.hpp:3214-3227`): two
/// non-blocking `GetData` calls; `false` without touching `ticks` when
/// either query is not ready.
///
/// # Safety
/// `timer` is NULL or a live handle from `device_timer_create`; `ticks` is
/// NULL or a valid out pointer.
pub(crate) unsafe fn gs_timer_get_data(timer: *mut gs_timer_t, ticks: *mut u64) -> bool {
    if timer.is_null() || ticks.is_null() {
        return false;
    }
    // SAFETY: non-NULL live handles are heap `Timer`s.
    let timer = unsafe { &*timer.cast::<Timer>() };
    // SAFETY: the timer's device is live.
    let context = unsafe { context(timer.device) };
    if context.is_null() || timer.query_begin.is_null() || timer.query_end.is_null() {
        return false;
    }
    let query_begin = timer.query_begin;
    let query_end = timer.query_end;
    let ticks_value = pure::read_timer_nonblocking(
        |begin| {
            // SAFETY: context and the begin query are live; `begin` is a
            // valid `u64` out pointer.
            unsafe {
                get_data(
                    context,
                    query_begin,
                    ptr::from_mut(begin).cast::<c_void>(),
                    TIMESTAMP_SIZE,
                    pure::D3D11_ASYNC_GETDATA_DONOTFLUSH,
                )
            }
        },
        |end| {
            // SAFETY: context and the end query are live; `end` is a
            // valid `u64` out pointer.
            unsafe {
                get_data(
                    context,
                    query_end,
                    ptr::from_mut(end).cast::<c_void>(),
                    TIMESTAMP_SIZE,
                    pure::D3D11_ASYNC_GETDATA_DONOTFLUSH,
                )
            }
        },
    );
    let Some(value) = ticks_value else {
        return false;
    };
    // SAFETY: the out pointer is non-NULL per the check above.
    unsafe { *ticks = value };
    true
}

/// C's `gs_timer_range_begin` (`d3d11-subsystem.cpp.hpp:3234-3237`):
/// `context->Begin(queryDisjoint)`, returning `true` (the C++ method is
/// `void`; the slot type is `bool`). NULL is `false`.
///
/// # Safety
/// `range` is NULL or a live handle from `device_timer_range_create`.
pub(crate) unsafe fn gs_timer_range_begin(range: *mut gs_timer_range_t) -> bool {
    if range.is_null() {
        return false;
    }
    // SAFETY: non-NULL live handles are heap `TimerRange`s.
    let range = unsafe { &*range.cast::<TimerRange>() };
    // SAFETY: the range's device is live.
    let context = unsafe { context(range.device) };
    if context.is_null() || range.query_disjoint.is_null() {
        return true;
    }
    // SAFETY: context and the query are live.
    unsafe { begin(context, range.query_disjoint) };
    true
}

/// C's `gs_timer_range_end` (`d3d11-subsystem.cpp.hpp:3239-3242`).
///
/// # Safety
/// `range` is NULL or a live handle from `device_timer_range_create`.
pub(crate) unsafe fn gs_timer_range_end(range: *mut gs_timer_range_t) -> bool {
    if range.is_null() {
        return false;
    }
    // SAFETY: non-NULL live handles are heap `TimerRange`s.
    let range = unsafe { &*range.cast::<TimerRange>() };
    // SAFETY: the range's device is live.
    let context = unsafe { context(range.device) };
    if context.is_null() || range.query_disjoint.is_null() {
        return true;
    }
    // SAFETY: context and the query are live.
    unsafe { end(context, range.query_disjoint) };
    true
}

/// C's `gs_timer_range_get_data` (`d3d11-subsystem.cpp.hpp:3244-3252`): one
/// non-blocking `GetData` of the 16-byte `TIMESTAMP_DISJOINT` struct;
/// `false` without touching the outputs when the query is not ready.
///
/// # Safety
/// `range` is NULL or a live handle from `device_timer_range_create`;
/// `disjoint` and `frequency` are NULL or valid out pointers.
pub(crate) unsafe fn gs_timer_range_get_data(
    range: *mut gs_timer_range_t,
    disjoint: *mut bool,
    frequency: *mut u64,
) -> bool {
    if range.is_null() || disjoint.is_null() || frequency.is_null() {
        return false;
    }
    // SAFETY: non-NULL live handles are heap `TimerRange`s.
    let range = unsafe { &*range.cast::<TimerRange>() };
    // SAFETY: the range's device is live.
    let context = unsafe { context(range.device) };
    if context.is_null() || range.query_disjoint.is_null() {
        return false;
    }
    let query_disjoint = range.query_disjoint;
    let decoded = pure::read_timer_range_nonblocking(|bytes| {
        // SAFETY: context and the query are live; `bytes` is a valid
        // 16-byte out buffer.
        unsafe {
            get_data(
                context,
                query_disjoint,
                bytes.as_mut_ptr().cast::<c_void>(),
                TIMESTAMP_DISJOINT_SIZE,
                pure::D3D11_ASYNC_GETDATA_DONOTFLUSH,
            )
        }
    });
    let Some(decoded) = decoded else {
        return false;
    };
    // SAFETY: both out pointers are non-NULL per the check above.
    unsafe {
        *disjoint = decoded.is_disjoint();
        *frequency = decoded.frequency;
    }
    true
}
