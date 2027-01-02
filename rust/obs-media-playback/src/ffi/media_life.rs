//! `mp_life_normalize()`, `mp_life_init()`, `mp_life_free()`,
//! `mp_life_command()`, `mp_life_preload_frame()`, `mp_life_current_time()`,
//! `mp_life_duration()` and `mp_life_frames()` of
//! `media-playback/media-life.h`, which `media.c.h` calls in the hybrid
//! build; see [`crate::media_life`].
//!
//! # Safety
//!
//! `host` points to a `struct mp_life_host` whose function pointers are all
//! set, valid for the whole call, and each is safe to call with its `opaque`
//! on the calling thread for as long as the call runs: `media.c.h` builds the
//! table on the stack of the thread that calls.

use core::ffi::c_void;

use crate::media_life::{
    LifeCommand, LifeFacts, LifeHost, LifeOptions, LifePosition, LifePreload, LifeSettings,
    command, current_time, duration, frames, free, init, normalize, preload_frame,
};

/// `struct mp_life_host`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct MpLifeHost {
    pub opaque: *mut c_void,
    pub options: unsafe extern "C" fn(*mut c_void) -> LifeOptions,
    pub prepare: unsafe extern "C" fn(*mut c_void, LifeSettings),
    pub register_ffmpeg: unsafe extern "C" fn(*mut c_void),
    pub start_clock: unsafe extern "C" fn(*mut c_void),
    pub init_mutex: unsafe extern "C" fn(*mut c_void) -> bool,
    pub init_sem: unsafe extern "C" fn(*mut c_void) -> bool,
    pub init_wake: unsafe extern "C" fn(*mut c_void) -> bool,
    pub log_failed: unsafe extern "C" fn(*mut c_void, i32),
    pub copy_source: unsafe extern "C" fn(*mut c_void),
    pub create_thread: unsafe extern "C" fn(*mut c_void) -> bool,
    pub set_thread_valid: unsafe extern "C" fn(*mut c_void),
    pub lock: unsafe extern "C" fn(*mut c_void),
    pub unlock: unsafe extern "C" fn(*mut c_void),
    pub wake: unsafe extern "C" fn(*mut c_void),
    pub control: unsafe extern "C" fn(*mut c_void, LifeCommand),
    pub preload: unsafe extern "C" fn(*mut c_void) -> LifePreload,
    pub thread_valid: unsafe extern "C" fn(*mut c_void) -> bool,
    pub join: unsafe extern "C" fn(*mut c_void),
    pub free_decoders: unsafe extern "C" fn(*mut c_void),
    pub free_packets: unsafe extern "C" fn(*mut c_void),
    pub close_input: unsafe extern "C" fn(*mut c_void),
    pub destroy_mutex: unsafe extern "C" fn(*mut c_void),
    pub destroy_sem: unsafe extern "C" fn(*mut c_void),
    pub has_wake: unsafe extern "C" fn(*mut c_void) -> bool,
    pub destroy_wake: unsafe extern "C" fn(*mut c_void),
    pub free_scaler: unsafe extern "C" fn(*mut c_void),
    pub free_strings: unsafe extern "C" fn(*mut c_void),
    pub clear: unsafe extern "C" fn(*mut c_void),
    pub position: unsafe extern "C" fn(*mut c_void) -> LifePosition,
    pub facts: unsafe extern "C" fn(*mut c_void) -> LifeFacts,
    pub log_no_video: unsafe extern "C" fn(*mut c_void),
    pub log_estimate: unsafe extern "C" fn(*mut c_void),
}

/// The C table as a [`LifeHost`].
struct CLifeHost(MpLifeHost);

/// Each method calls the table entry of its name with the table's opaque.
macro_rules! entries {
    ($($name:ident($($arg:ident: $ty:ty),*) $(-> $ret:ty)?;)*) => {
        $(
            fn $name(&mut self $(, $arg: $ty)*) $(-> $ret)? {
                // SAFETY: the module's contract; each call passes the
                // table's own opaque on the thread that called the entry.
                unsafe { (self.0.$name)(self.0.opaque $(, $arg)*) }
            }
        )*
    };
}

impl LifeHost for CLifeHost {
    entries! {
        options() -> LifeOptions;
        prepare(settings: LifeSettings);
        register_ffmpeg();
        start_clock();
        init_mutex() -> bool;
        init_sem() -> bool;
        init_wake() -> bool;
        log_failed(failure: i32);
        copy_source();
        create_thread() -> bool;
        set_thread_valid();
        lock();
        unlock();
        wake();
        control(command: LifeCommand);
        preload() -> LifePreload;
        thread_valid() -> bool;
        join();
        free_decoders();
        free_packets();
        close_input();
        destroy_mutex();
        destroy_sem();
        has_wake() -> bool;
        destroy_wake();
        free_scaler();
        free_strings();
        clear();
        position() -> LifePosition;
        facts() -> LifeFacts;
        log_no_video();
        log_estimate();
    }
}

/// `mp_life_normalize()`; reads nothing but its argument.
#[unsafe(no_mangle)]
pub extern "C" fn mp_life_normalize(options: LifeOptions) -> LifeSettings {
    normalize(options)
}

/// # Safety
///
/// See the [module](self).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mp_life_init(host: *const MpLifeHost) -> bool {
    // SAFETY: the module's contract.
    let mut host = CLifeHost(unsafe { *host });
    init(&mut host)
}

/// # Safety
///
/// See the [module](self).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mp_life_free(host: *const MpLifeHost) {
    // SAFETY: the module's contract.
    let mut host = CLifeHost(unsafe { *host });
    free(&mut host);
}

/// # Safety
///
/// See the [module](self).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mp_life_command(host: *const MpLifeHost, cmd: LifeCommand) {
    // SAFETY: the module's contract.
    let mut host = CLifeHost(unsafe { *host });
    command(&mut host, cmd);
}

/// # Safety
///
/// See the [module](self).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mp_life_preload_frame(host: *const MpLifeHost) {
    // SAFETY: the module's contract.
    let mut host = CLifeHost(unsafe { *host });
    preload_frame(&mut host);
}

/// # Safety
///
/// See the [module](self).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mp_life_current_time(host: *const MpLifeHost) -> i64 {
    // SAFETY: the module's contract.
    let mut host = CLifeHost(unsafe { *host });
    current_time(&mut host)
}

/// # Safety
///
/// See the [module](self).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mp_life_duration(host: *const MpLifeHost) -> i64 {
    // SAFETY: the module's contract.
    let mut host = CLifeHost(unsafe { *host });
    duration(&mut host)
}

/// # Safety
///
/// See the [module](self).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mp_life_frames(host: *const MpLifeHost) -> i64 {
    // SAFETY: the module's contract.
    let mut host = CLifeHost(unsafe { *host });
    frames(&mut host)
}
