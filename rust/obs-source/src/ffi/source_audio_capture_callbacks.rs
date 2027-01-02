//! Converts the private C audio-capture list to the safe ordered-registry
//! interface. The source mutex, darray and bmem storage stay in C.
//!
//! Intentional difference from C (#7708): a capture callback can call both
//! entries for its own source. The thread of the walk holds the mutex already,
//! so the entry does not lock, and the walk follows what leaves the list
//! ([`super::source_signal_audio_data`]). Any other thread waits for the walk,
//! as in the C.
use super::callback_list::{self, Adapters, Locked};
use super::source_signal_audio_data::{erased, held};
use crate::audio_capture_callbacks::{self, Registry};
use core::ffi::c_void;
use obs_util::ffi::darray::darray;

/// `obs_source_audio_capture_t`: (param, source, audio_data, muted).
pub type Callback = Option<unsafe extern "C" fn(*mut c_void, *mut c_void, *const c_void, bool)>;
/// `struct audio_cb_info`, with its native pointer alignment.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Pair {
    pub callback: Callback,
    pub param: *mut c_void,
}
impl PartialEq for Pair {
    fn eq(&self, other: &Self) -> bool {
        self.callback.map(|f| f as usize) == other.callback.map(|f| f as usize)
            && self.param == other.param
    }
}
impl Eq for Pair {}
unsafe extern "C" {
    fn obs_source_audio_capture_callback_fields(source: *mut c_void) -> *mut darray;
    fn obs_source_audio_capture_callback_lock(source: *mut c_void);
    fn obs_source_audio_capture_callback_unlock(source: *mut c_void);
}
const ADAPTERS: Adapters = Adapters {
    fields: obs_source_audio_capture_callback_fields,
    lock: obs_source_audio_capture_callback_lock,
    unlock: obs_source_audio_capture_callback_unlock,
};
/// The source's list, with its mutex held.
struct List {
    source: *mut c_void,
    locked: Locked<Pair>,
}
impl Registry for List {
    type Pair = Pair;
    fn count(&self) -> usize {
        self.locked.count()
    }
    fn pair(&self, index: usize) -> Pair {
        self.locked.pair(index)
    }
    fn append(&mut self, pair: Pair) {
        self.locked.append(pair);
    }
    fn erase(&mut self, index: usize) {
        self.locked.erase(index);
        erased(self.source, index);
    }
}
unsafe fn update(source: *mut c_void, pair: Pair, add: bool) {
    let locked = if held(source) {
        // SAFETY: a walk of this thread over the live source holds the mutex
        // until after this call.
        Some(unsafe { callback_list::held(source, &ADAPTERS) })
    } else {
        // SAFETY: caller supplies a live source or NULL; NULL takes no adapter.
        unsafe { callback_list::lock(source, &ADAPTERS) }
    };
    let mut list = locked.map(|locked| List { source, locked });
    audio_capture_callbacks::update(list.as_mut(), pair, add, callback_list::log);
}
/// # Safety
/// A non-null source must be live; callback and param follow the C API contract.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_source_add_audio_capture_callback(
    source: *mut c_void,
    callback: Callback,
    param: *mut c_void,
) {
    // SAFETY: the private entry has the same contract as this API.
    unsafe { obs_source_add_audio_capture_callback_rust(source, callback, param) };
}
/// # Safety
/// A non-null source must be live; callback and param follow the C API contract.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_source_remove_audio_capture_callback(
    source: *mut c_void,
    callback: Callback,
    param: *mut c_void,
) {
    // SAFETY: the private entry has the same contract as this API.
    unsafe { obs_source_remove_audio_capture_callback_rust(source, callback, param) };
}
/// Private static-link entry: shared libobs must never satisfy a fixture's
/// Rust registration before its archive member is selected.
///
/// # Safety
/// As obs_source_add_audio_capture_callback.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_source_add_audio_capture_callback_rust(
    source: *mut c_void,
    callback: Callback,
    param: *mut c_void,
) {
    // SAFETY: forward the caller's source lifetime contract; NULL is accepted.
    unsafe { update(source, Pair { callback, param }, true) };
}
/// Private static-link entry, as the add entry.
///
/// # Safety
/// As obs_source_remove_audio_capture_callback.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_source_remove_audio_capture_callback_rust(
    source: *mut c_void,
    callback: Callback,
    param: *mut c_void,
) {
    // SAFETY: forward the caller's source lifetime contract; NULL is accepted.
    unsafe { update(source, Pair { callback, param }, false) };
}
