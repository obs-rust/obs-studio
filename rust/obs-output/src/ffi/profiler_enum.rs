//! `obs_encoder_profiler_enum()` and `obs_output_profiler_enum()` (hidden,
//! `obs-internal.h`, #6655) over the private adapters of
//! `libobs/obs-profiler-enum-fields.c.h`, which keep the list mutexes, the
//! list heads and `context.next` links, the owners and their `mod_name`, and
//! the profiler atomics in C. The walk and the info fill are the safe core's
//! ([`crate::profiler_enum::profiler_enum`]); the caller's callback is
//! called here, with its `param` and the info.
use crate::profiler_enum::{Info, List, ProfilerList, profiler_enum};
use core::ffi::{c_char, c_void};
use core::ptr::{self, NonNull};

/// `struct obs_encoder_profiler_info` and `struct obs_output_profiler_info`
/// (`obs-internal.h`), which have the same layout: `kind` is `video` in the
/// first and `encoded` in the second.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ProfilerInfo {
    /// `serial`.
    pub serial: u64,
    /// `name`.
    pub name: *const c_char,
    /// `plugin`.
    pub plugin: *const c_char,
    /// `video` / `encoded`.
    pub kind: bool,
    /// `ns`.
    pub ns: u32,
    /// `calls`.
    pub calls: u32,
    /// `max_ns`.
    pub max_ns: u32,
}

/// The caller's callback: `void (*)(void *param, const struct
/// obs_*_profiler_info *info)`.
pub type ProfilerCb = Option<unsafe extern "C" fn(*mut c_void, *const ProfilerInfo)>;

/// `struct obs_context_data`, opaque here.
type Context = c_void;
/// `obs_module_t`, opaque here.
type Module = c_void;

/// The adapters' list argument.
const ENCODERS: u32 = 0;
const OUTPUTS: u32 = 1;

unsafe extern "C" {
    fn obs_profiler_enum_lock(list: u32);
    fn obs_profiler_enum_unlock(list: u32);
    fn obs_profiler_enum_first(list: u32) -> *mut Context;
    fn obs_profiler_enum_next(context: *const Context) -> *mut Context;
    fn obs_profiler_enum_owner(context: *const Context) -> *const Module;
    fn obs_profiler_enum_mod_name(owner: *const Module) -> *const c_char;
    fn obs_profiler_enum_name(context: *const Context) -> *const c_char;
    fn obs_profiler_enum_serial(list: u32, context: *const Context) -> u64;
    fn obs_profiler_enum_kind_word(list: u32, context: *const Context) -> u32;
    fn obs_profiler_enum_ns(list: u32, context: *mut Context) -> u32;
    fn obs_profiler_enum_calls(list: u32, context: *mut Context) -> u32;
    fn obs_profiler_enum_take_max_ns(list: u32, context: *mut Context) -> u32;
}

struct Live {
    list: u32,
    cb: unsafe extern "C" fn(*mut c_void, *const ProfilerInfo),
    param: *mut c_void,
}

// SAFETY (every method below): the core reads the head and every next under
// the list's mutex, which `lock` holds from the head to the last next, so
// every entry is a listed encoder or output of this list and live (it leaves
// the list under that mutex before it is freed). An owner is a loaded
// module, live while its objects are.
impl ProfilerList for Live {
    type Entry = NonNull<Context>;
    type Owner = NonNull<Module>;
    type Text = *const c_char;
    fn lock(&mut self) {
        // SAFETY: the initialized core's list mutex.
        unsafe { obs_profiler_enum_lock(self.list) }
    }
    fn unlock(&mut self) {
        // SAFETY: paired with this walk's own `lock`.
        unsafe { obs_profiler_enum_unlock(self.list) }
    }
    fn first(&mut self) -> Option<NonNull<Context>> {
        // SAFETY: see the impl.
        NonNull::new(unsafe { obs_profiler_enum_first(self.list) })
    }
    fn next(&mut self, entry: NonNull<Context>) -> Option<NonNull<Context>> {
        // SAFETY: see the impl.
        NonNull::new(unsafe { obs_profiler_enum_next(entry.as_ptr()) })
    }
    fn owner(&mut self, entry: NonNull<Context>) -> Option<NonNull<Module>> {
        // SAFETY: see the impl.
        NonNull::new(unsafe { obs_profiler_enum_owner(entry.as_ptr()) }.cast_mut())
    }
    fn serial(&mut self, entry: NonNull<Context>) -> u64 {
        // SAFETY: see the impl.
        unsafe { obs_profiler_enum_serial(self.list, entry.as_ptr()) }
    }
    fn name(&mut self, entry: NonNull<Context>) -> *const c_char {
        // SAFETY: see the impl.
        unsafe { obs_profiler_enum_name(entry.as_ptr()) }
    }
    fn mod_name(&mut self, owner: NonNull<Module>) -> *const c_char {
        // SAFETY: see the impl; a non-NULL owner.
        unsafe { obs_profiler_enum_mod_name(owner.as_ptr()) }
    }
    fn kind_word(&mut self, entry: NonNull<Context>) -> u32 {
        // SAFETY: see the impl.
        unsafe { obs_profiler_enum_kind_word(self.list, entry.as_ptr()) }
    }
    fn ns(&mut self, entry: NonNull<Context>) -> u32 {
        // SAFETY: see the impl; an atomic load.
        unsafe { obs_profiler_enum_ns(self.list, entry.as_ptr()) }
    }
    fn calls(&mut self, entry: NonNull<Context>) -> u32 {
        // SAFETY: see the impl; an atomic load.
        unsafe { obs_profiler_enum_calls(self.list, entry.as_ptr()) }
    }
    fn take_max_ns(&mut self, entry: NonNull<Context>) -> u32 {
        // SAFETY: see the impl; an atomic exchange.
        unsafe { obs_profiler_enum_take_max_ns(self.list, entry.as_ptr()) }
    }
    fn report(&mut self, info: &Info<*const c_char>) {
        let info = ProfilerInfo {
            serial: info.serial,
            name: info.name,
            plugin: info.plugin.unwrap_or(ptr::null()),
            kind: info.kind,
            ns: info.ns,
            calls: info.calls,
            max_ns: info.max_ns,
        };
        // SAFETY: the caller's callback and param, as passed; the info and
        // its strings are valid for the call. It must not unwind.
        unsafe { (self.cb)(self.param, &raw const info) }
    }
}

fn walk(list: List, adapter_list: u32, cb: ProfilerCb, param: *mut c_void) {
    // The C calls cb unchecked; its one caller always passes one.
    let Some(cb) = cb else {
        return;
    };
    profiler_enum(
        &mut Live {
            list: adapter_list,
            cb,
            param,
        },
        list,
    );
}

/// Calls `cb(param, info)` for every encoder in the encoder list, under
/// `encoders_mutex` and without a reference; each read puts the encoder's
/// slowest call back to 0.
///
/// # Safety
/// As for the C function: the core is initialized, the caller holds no
/// profiler lock and is outside the graphics context, and `cb` is a valid,
/// non-unwinding callback for `param`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_encoder_profiler_enum(cb: ProfilerCb, param: *mut c_void) {
    walk(List::Encoders, ENCODERS, cb, param);
}

/// As [`obs_encoder_profiler_enum`], for the outputs under `outputs_mutex`.
///
/// # Safety
/// As for [`obs_encoder_profiler_enum`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_profiler_enum(cb: ProfilerCb, param: *mut c_void) {
    walk(List::Outputs, OUTPUTS, cb, param);
}
