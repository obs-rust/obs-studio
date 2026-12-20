//! C ABI for `libobs/obs-hotkey-pair.c.h`, the hotkey pair press latch, and
//! `libobs/obs-hotkey-pair-call.c.h`, the pair call wrapper, declared in
//! `libobs/obs-internal.h` without `EXPORT`.
//!
//! `register_hotkey_pair_internal()` in `obs-hotkey.c.h` registers
//! `obs_hotkey_pair_first_func` and `obs_hotkey_pair_second_func` as the
//! callbacks of a pair's two hotkeys, with the pair as their data, so they
//! keep the C signature (`obs_hotkey_func`) and stay hidden
//! (`rust-hidden.d`). The pair itself, its hash, the funcs and their
//! callback ABI stay C.
//!
//! The callbacks run with the hotkey mutex held: on the hotkey thread, in
//! `obs_hotkey_inject_event()`, or in `obs_hotkey_trigger_routed_callback()`
//! (the frontend's router and obs-websocket's `TriggerHotkeyByName`). So
//! they keep no state and take no lock, and they reach C only through
//! libobs's hidden seams (`obs-internal.h`):
//! - `obs_hotkey_pair_fields()`, once per call: pointers to the pair's two
//!   latches (`pressed0`, `pressed1`), so `struct obs_hotkey_pair` is never
//!   mirrored. The latches are read and written through those pointers at
//!   the C's points, never through a copy: the func may trigger either half
//!   of this pair from inside its call, which writes them;
//! - `obs_hotkey_pair_call_fields()`, once per call wrapper call: the
//!   pair's id, funcs and data copied out of the pair before a func runs,
//!   because the func may unregister and free the pair (#6517);
//! - `obs_hotkey_seam_find_pair()`, only when the func returns true, to
//!   report whether the captured pair id is still in the pair hash. A false
//!   result returns false without looking the pair up.
//!
//! `obs_hotkey_pair_call_func()` wraps the safe [`crate::pair::call_func()`]
//! decision: it snapshots the pair, calls `func[half]` with `data[half]`,
//! the captured pair id, the hotkey and the pressed value, and returns the
//! live result. A half writes its own latch only after it returns.
//!
//! The `id` the callbacks get is the hotkey's, which the C ignores too (the
//! func gets the pair id from the wrapper).
//!
//! Intentional differences from C, where C has undefined behavior: a null
//! `data`, or a latch pointer the accessor returned as null, does nothing
//! (C dereferences it). The call wrapper returns false for a null pair, a
//! half past 1 or a null func, and forwards a null data pointer to the func
//! (C dereferences the pair, indexes `func` out of range or calls the null
//! func). libobs never passes a null pair or latch pointer: the callback
//! data is the pair it registered.

use std::ffi::c_void;

use crate::pair::{self as core, CallFields, Half, Latches, Liveness};

/// `obs_hotkey_pair_t` (`struct obs_hotkey_pair`, `obs-internal.h`): opaque
/// here, reached only through [`obs_hotkey_pair_fields`].
#[repr(C)]
#[allow(non_camel_case_types)]
pub struct obs_hotkey_pair {
    _private: [u8; 0],
}

/// `obs_hotkey_t` (`struct obs_hotkey`): opaque, passed on to the func.
#[repr(C)]
#[allow(non_camel_case_types)]
pub struct obs_hotkey_t {
    _private: [u8; 0],
}

/// `struct obs_hotkey_pair_fields` (`obs-internal.h`): pointers to the
/// latch of the first and of the second half.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
#[allow(non_camel_case_types)]
pub struct obs_hotkey_pair_fields {
    pub pressed0: *mut bool,
    pub pressed1: *mut bool,
}

/// `obs_hotkey_active_func`: the callback of one half of a pair.
pub type ActiveFunc = Option<
    unsafe extern "C" fn(
        data: *mut c_void,
        pair_id: usize,
        hotkey: *mut obs_hotkey_t,
        pressed: bool,
    ) -> bool,
>;

/// `struct obs_hotkey_pair_call_fields` (`obs-internal.h`): the pair's id,
/// funcs and data, copied out before a func runs because the func may
/// unregister and free the pair (#6517).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
#[allow(non_camel_case_types)]
pub struct obs_hotkey_pair_call_fields {
    pub pair_id: usize,
    pub func: [ActiveFunc; 2],
    pub data: [*mut c_void; 2],
}

unsafe extern "C" {
    fn obs_hotkey_pair_fields(pair: *mut obs_hotkey_pair) -> obs_hotkey_pair_fields;
    fn obs_hotkey_pair_call_fields(pair: *mut obs_hotkey_pair) -> obs_hotkey_pair_call_fields;
    fn obs_hotkey_seam_find_pair(id: usize) -> *mut obs_hotkey_pair;
}

/// The pair's latches, through the accessor's pointers. Every read and
/// write goes to the pair itself, so a write the func made while it ran is
/// what the next read sees, and nothing is written back from a copy.
struct PairLatches {
    fields: obs_hotkey_pair_fields,
}

impl PairLatches {
    fn ptr(&self, half: Half) -> *mut bool {
        match half {
            Half::First => self.fields.pressed0,
            Half::Second => self.fields.pressed1,
        }
    }
}

impl Latches for PairLatches {
    fn latched(&self, half: Half) -> bool {
        // SAFETY: non-null pointers into the live pair (checked when the
        // fields were taken); the hotkey mutex is held, and no Rust
        // reference to the latch exists, so a write by the func through
        // the same pointer does not alias one.
        unsafe { self.ptr(half).read() }
    }

    fn set_latched(&mut self, half: Half, latched: bool) {
        // SAFETY: as in `latched`.
        unsafe { self.ptr(half).write(latched) }
    }
}

/// The snapshot accessor's struct as the safe core's [`CallFields`].
struct PairCallFields {
    fields: obs_hotkey_pair_call_fields,
}

impl CallFields<*mut obs_hotkey_t> for PairCallFields {
    fn pair_id(&self) -> usize {
        self.fields.pair_id
    }

    fn call(&self, half: Half, pair_id: usize, hotkey: *mut obs_hotkey_t, pressed: bool) -> bool {
        let (func, data) = match half {
            Half::First => (self.fields.func[0], self.fields.data[0]),
            Half::Second => (self.fields.func[1], self.fields.data[1]),
        };
        let Some(func) = func else {
            return false;
        };
        // SAFETY: the snapshot's func and data, per the caller; the func may
        // trigger either half of this pair again, which is why the pair's
        // hash and funcs stay C.
        unsafe { func(data, pair_id, hotkey, pressed) }
    }
}

/// The pair hash as the safe core's [`Liveness`].
struct PairLiveness;

impl Liveness for PairLiveness {
    fn is_live(&self, pair_id: usize) -> bool {
        // SAFETY: a plain pair-hash lookup by id; pair ids are never reused,
        // so the captured id is the one the func may have unregistered
        // (#6517).
        unsafe { !obs_hotkey_seam_find_pair(pair_id).is_null() }
    }
}

/// `obs_hotkey_pair_call_func()`: calls one half's func from a snapshot of
/// the pair taken before the call, then reports whether the captured pair
/// id is still live when the func acted.
///
/// # Safety
///
/// `pair` is null or a live pair of libobs's pair hash; `hotkey` is passed
/// on to the func as it is; the caller holds the hotkey mutex.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_hotkey_pair_call_func(
    pair: *mut obs_hotkey_pair,
    half: usize,
    hotkey: *mut obs_hotkey_t,
    pressed: bool,
) -> bool {
    if pair.is_null() {
        return false;
    }
    // SAFETY: a live pair, per the caller; the fields are copied out so the
    // func may unregister and free the pair without invalidating them.
    let fields = PairCallFields {
        fields: unsafe { obs_hotkey_pair_call_fields(pair) },
    };
    let Some(half) = Half::from_index(half) else {
        return false;
    };
    core::call_func(&fields, &PairLiveness, half, hotkey, pressed)
}

/// One event of one half of the pair `data`.
///
/// # Safety
///
/// `data` is null or a live pair of libobs's pair hash; `hotkey` is passed
/// on to the func as it is; the caller holds the hotkey mutex.
unsafe fn pair_event(data: *mut c_void, hotkey: *mut obs_hotkey_t, pressed: bool, half: Half) {
    let pair = data.cast::<obs_hotkey_pair>();
    if pair.is_null() {
        return;
    }
    // SAFETY: a live pair, per the caller.
    let fields = unsafe { obs_hotkey_pair_fields(pair) };
    if fields.pressed0.is_null() || fields.pressed1.is_null() {
        return;
    }
    let mut latches = PairLatches { fields };
    core::event(&mut latches, half, pressed, |_| {
        // SAFETY: a live pair, per the caller; the wrapper calls the
        // half's func, which may trigger either half of this pair again.
        unsafe { obs_hotkey_pair_call_func(pair, half.index(), hotkey, pressed) }
    });
}

/// The callback of a pair's first hotkey (`func[0]`, `pressed0`).
///
/// # Safety
///
/// As a libobs hotkey callback: `data` is null or the pair it was
/// registered with, and the caller holds the hotkey mutex.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_hotkey_pair_first_func(
    data: *mut c_void,
    _id: usize,
    hotkey: *mut obs_hotkey_t,
    pressed: bool,
) {
    // SAFETY: per the caller.
    unsafe { pair_event(data, hotkey, pressed, Half::First) }
}

/// The callback of a pair's second hotkey (`func[1]`, `pressed1`).
///
/// # Safety
///
/// As [`obs_hotkey_pair_first_func`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_hotkey_pair_second_func(
    data: *mut c_void,
    _id: usize,
    hotkey: *mut obs_hotkey_t,
    pressed: bool,
) {
    // SAFETY: per the caller.
    unsafe { pair_event(data, hotkey, pressed, Half::Second) }
}
