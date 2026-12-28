//! `obs_source_create_internal_init()`, the hidden wrapper of the static
//! `obs_source_init()` that `obs_source_create_internal()` calls (no
//! `EXPORT`; hidden through `rust-hidden.d`). Every store, read, mutex
//! call, allocation and libobs call stays behind the adapters of
//! `obs-source-init-fields.c.h`.
use core::ffi::{c_int, c_void};
use core::ptr::NonNull;
use obs_core::ffi::source_audio_buffers::AudioBuffers;

use crate::source_init::{self, Mutex, SourceInit};

unsafe extern "C" {
    fn obs_source_init_set_user_volume(source: *mut c_void, volume: f32);
    fn obs_source_init_set_volume(source: *mut c_void, volume: f32);
    fn obs_source_init_set_balance(source: *mut c_void, balance: f32);
    fn obs_source_init_set_audio_active(source: *mut c_void, active: bool);
    fn obs_source_init_mutex_init_value(source: *mut c_void, mutex: c_int);
    fn obs_source_init_mutex_init(source: *mut c_void, mutex: c_int) -> bool;
    fn obs_source_init_mutex_init_recursive(source: *mut c_void, mutex: c_int) -> bool;
    fn obs_source_init_output_flags(source: *const c_void) -> u32;
    fn obs_source_init_has_audio_mix(source: *const c_void) -> bool;
    fn obs_source_init_type(source: *const c_void) -> c_int;
    fn obs_source_init_bzalloc(size: usize) -> *mut f32;
    fn obs_source_init_set_output_buf(source: *mut c_void, mix: usize, ch: usize, buf: *mut f32);
    fn obs_source_init_set_mix_buf(source: *mut c_void, ch: usize, buf: *mut f32);
    fn obs_source_init_transition_init(source: *mut c_void) -> bool;
    fn obs_source_init_control(source: *mut c_void);
    fn obs_source_init_set_deinterlace_top_first(source: *mut c_void, top_first: bool);
    fn obs_source_init_set_audio_mixers(source: *mut c_void, mixers: u32);
    fn obs_source_init_create_private_settings(source: *mut c_void);
}

/// A zeroed allocation `bzalloc()` returned.
#[derive(Clone, Copy)]
struct Buffer(*mut f32);

/// The live source, as the caller passed it.
struct Live(*mut c_void);

/// The adapter value of a mutex (`enum obs_source_init_mutex`).
fn mutex_value(mutex: Mutex) -> c_int {
    mutex.value()
}

// Every adapter call below takes `self.0`, the live source the ABI caller
// passed, as the original dereferenced it; each adapter is one access of
// it, or one call on it.
impl SourceInit for Live {
    type Buffer = Buffer;
    fn set_user_volume(&mut self, volume: f32) {
        // SAFETY: the live source, through its adapter.
        unsafe { obs_source_init_set_user_volume(self.0, volume) }
    }
    fn set_volume(&mut self, volume: f32) {
        // SAFETY: the live source, through its adapter.
        unsafe { obs_source_init_set_volume(self.0, volume) }
    }
    fn set_sync_offset(&mut self, offset: i64) {
        // SAFETY: the live source, which nothing else can reach yet.
        unsafe { AudioBuffers::held(NonNull::new_unchecked(self.0)) }.set_sync_offset(offset);
    }
    fn set_balance(&mut self, balance: f32) {
        // SAFETY: the live source, through its adapter.
        unsafe { obs_source_init_set_balance(self.0, balance) }
    }
    fn set_audio_active(&mut self, active: bool) {
        // SAFETY: the live source, through its adapter.
        unsafe { obs_source_init_set_audio_active(self.0, active) }
    }
    fn mutex_init_value(&mut self, mutex: Mutex) {
        // SAFETY: the live source, through its adapter.
        unsafe { obs_source_init_mutex_init_value(self.0, mutex_value(mutex)) }
    }
    fn mutex_init(&mut self, mutex: Mutex) -> bool {
        // SAFETY: the live source, through its adapter.
        unsafe { obs_source_init_mutex_init(self.0, mutex_value(mutex)) }
    }
    fn mutex_init_recursive(&mut self, mutex: Mutex) -> bool {
        // SAFETY: the live source, through its adapter.
        unsafe { obs_source_init_mutex_init_recursive(self.0, mutex_value(mutex)) }
    }
    fn output_flags(&mut self) -> u32 {
        // SAFETY: the live source, through its adapter.
        unsafe { obs_source_init_output_flags(self.0) }
    }
    fn has_audio_mix(&mut self) -> bool {
        // SAFETY: the live source, through its adapter.
        unsafe { obs_source_init_has_audio_mix(self.0) }
    }
    fn source_type(&mut self) -> i32 {
        // SAFETY: the live source, through its adapter.
        unsafe { obs_source_init_type(self.0) }
    }
    fn alloc_zeroed(&mut self, size: usize) -> Buffer {
        // SAFETY: bzalloc() of `size` bytes; it never returns NULL.
        Buffer(unsafe { obs_source_init_bzalloc(size) })
    }
    fn set_output_buf(&mut self, mix: usize, ch: usize, buffer: Buffer, offset: usize) {
        // The core keeps `offset` inside the allocation, as the C does.
        let buf = buffer.0.wrapping_add(offset);
        // SAFETY: the live source, through its adapter.
        unsafe { obs_source_init_set_output_buf(self.0, mix, ch, buf) }
    }
    fn set_mix_buf(&mut self, ch: usize, buffer: Buffer, offset: usize) {
        let buf = buffer.0.wrapping_add(offset);
        // SAFETY: the live source, through its adapter.
        unsafe { obs_source_init_set_mix_buf(self.0, ch, buf) }
    }
    fn transition_init(&mut self) -> bool {
        // SAFETY: the live source, through its adapter.
        unsafe { obs_source_init_transition_init(self.0) }
    }
    fn init_control(&mut self) {
        // SAFETY: the live source, through its adapter.
        unsafe { obs_source_init_control(self.0) }
    }
    fn set_deinterlace_top_first(&mut self, top_first: bool) {
        // SAFETY: the live source, through its adapter.
        unsafe { obs_source_init_set_deinterlace_top_first(self.0, top_first) }
    }
    fn set_audio_mixers(&mut self, mixers: u32) {
        // SAFETY: the live source, through its adapter.
        unsafe { obs_source_init_set_audio_mixers(self.0, mixers) }
    }
    fn create_private_settings(&mut self) {
        // SAFETY: the live source, through its adapter.
        unsafe { obs_source_init_create_private_settings(self.0) }
    }
}

/// `bool obs_source_create_internal_init(struct obs_source *source)`.
///
/// # Safety
/// As the original: `source` is a live source whose `info` is set.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_source_create_internal_init(source: *mut c_void) -> bool {
    source_init::init(&mut Live(source))
}
