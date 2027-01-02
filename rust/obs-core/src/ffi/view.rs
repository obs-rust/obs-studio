//! C ABI for `libobs/obs-view-api.c.h` (#1933).
//!
//! The nine `EXPORT` functions of `obs.h` are exported
//! (`libobs/cmake/rust-exports.d/obs-core-view.txt`); `obs_view_init` and
//! `obs_view_free`, which `obs-canvas.c` calls on the view embedded in each
//! canvas, are declared in `obs-internal.h` without `EXPORT`, so their shims
//! stay hidden (`libobs/cmake/rust-hidden.d`).
//!
//! `struct obs_view` stays C, but its channel table and type are now the
//! Rust-owned [`State`] behind the appended `void *state` (#6149). The hybrid
//! allocates it in `obs_view_init`, frees it in `obs_view_free`, and exports
//! `obs_view_get_type`, `obs_view_set_type`, `obs_view_channel`,
//! `obs_view_set_channel` and `obs_view_clear_channels` over it; these are
//! hidden, so only libobs's C files call them. The struct's legacy `channels`
//! and `type` fields stay as a compatibility mirror: every setter writes both
//! stores, and a view with no state (a stack or foreign view built by a test,
//! or a view after `obs_view_free`) reads the legacy fields, through the
//! shared one-field helpers in `obs-view-mirror.c` (also exported here as
//! `obs_view_state_free`, which `obs_main_view_free()` calls before a main
//! view is freed). [`LibobsHost`] reaches the struct, a source's removed flag
//! and the video mixes list through the shared C helpers in `obs-view.c`
//! (`obs_view_lock()`, `obs_view_state_ref()`, `obs_view_mix_*()`, ...), and
//! the sources through the `obs_source_*` calls the C makes. Cargo tests link
//! stand-ins for those (`obs-c-oracle/oracle/view.c`).

use core::ffi::{c_char, c_int, c_void};
use core::ptr::{self, NonNull};

use obs_util::ffi::bmem::{bfree, bmalloc};

use crate::ffi::encoder_fps_override::EncoderFpsOverride;
use crate::ffi::encoder_media::EncoderMedia;
use crate::view::{self, Handle, Host, State};

/// `LOG_ERROR` in `util/base.h`.
const LOG_ERROR: c_int = 100;

/// `bool (*enum_proc)(void *, struct obs_video_info *)`.
pub type EnumVideoInfoProc =
    Option<unsafe extern "C" fn(param: *mut c_void, ovi: *mut c_void) -> bool>;

unsafe extern "C" {
    fn blog(level: c_int, format: *const c_char, ...);

    fn obs_view_struct_size() -> usize;
    fn obs_view_mutex_init(view: *mut c_void) -> bool;
    fn obs_view_mutex_destroy(view: *mut c_void);
    fn obs_view_lock(view: *mut c_void);
    fn obs_view_unlock(view: *mut c_void);
    fn obs_view_state_ref(view: *mut c_void) -> *mut *mut c_void;
    fn obs_view_mirror_type(view: *const c_void) -> u32;
    fn obs_view_mirror_set_type(view: *mut c_void, view_type: u32);
    fn obs_view_mirror_channel(view: *const c_void, channel: usize) -> *mut c_void;
    fn obs_view_mirror_set_channel(view: *mut c_void, channel: usize, source: *mut c_void);
    fn obs_view_mirror_clear_channels(view: *mut c_void);
    fn obs_view_source_removed(source: *const c_void) -> bool;
    fn obs_view_main_mix_info() -> *mut c_void;
    fn obs_view_mix_add(view: *mut c_void, ovi: *mut c_void) -> *mut c_void;
    fn obs_view_mixes_lock();
    fn obs_view_mixes_unlock();
    fn obs_view_mix_count() -> usize;
    fn obs_view_mix_view(i: usize) -> *mut c_void;
    fn obs_view_mix_clear_view(i: usize);
    fn obs_view_mix_info(i: usize) -> *mut c_void;
    fn obs_view_detach_outputs_mix_video(index: usize) -> *mut c_void;
    fn obs_view_detach_outputs_outputs_lock();
    fn obs_view_detach_outputs_outputs_unlock();
    fn obs_view_detach_outputs_output_first() -> *mut c_void;
    fn obs_view_detach_outputs_output_next(output: *mut c_void) -> *mut c_void;
    fn obs_view_detach_outputs_output_video(output: *const c_void) -> *mut c_void;
    fn obs_view_detach_outputs_output_set_video(output: *mut c_void, video: *mut c_void);
    fn obs_view_detach_outputs_encoders_lock();
    fn obs_view_detach_outputs_encoders_unlock();
    fn obs_view_detach_outputs_encoder_first() -> *mut c_void;
    fn obs_view_detach_outputs_encoder_next(encoder: *mut c_void) -> *mut c_void;

    fn obs_source_get_ref(source: *mut c_void) -> *mut c_void;
    fn obs_source_release(source: *mut c_void);
    fn obs_source_activate(source: *mut c_void, view_type: u32);
    fn obs_source_deactivate(source: *mut c_void, view_type: u32);
    fn obs_source_video_render(source: *mut c_void);
}

fn p(h: Handle) -> *mut c_void {
    ptr::with_exposed_provenance_mut(h)
}

fn h(p: *const c_void) -> Handle {
    p.expose_provenance()
}

/// The [`State`] behind `struct obs_view.state`, or NULL for a view that has
/// none (a NULL view, or one whose mutex initialisation failed).
unsafe fn state(view: *const c_void) -> *mut State {
    if view.is_null() {
        return ptr::null_mut();
    }
    // SAFETY: `view` is a `struct obs_view`; `obs_view_state_ref()` returns
    // the address of its appended state slot, which this module owns.
    let slot = unsafe { obs_view_state_ref(view.cast_mut()) };
    unsafe { *slot }.cast()
}

/// `obs_view_get_type` over [`State`] (hybrid; hidden).
///
/// A view with no [`State`] (a stack or foreign view built by a test, or a
/// view after `obs_view_free`) answers from the legacy field, which the
/// accessors below keep in step with the state.
///
/// # Safety
/// `view` is NULL or a live `struct obs_view`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_view_get_type(view: *const c_void) -> u32 {
    let state = unsafe { state(view) };
    if !state.is_null() {
        // SAFETY: a live state allocation from `obs_view_init`.
        return unsafe { (*state).view_type() };
    }
    if view.is_null() {
        return 0;
    }
    // SAFETY: `view` is a live `struct obs_view`; the mirror reads its
    // legacy `type` field.
    unsafe { obs_view_mirror_type(view) }
}

/// `obs_view_set_type` over [`State`] (hybrid; hidden).
///
/// Writes the legacy field too, the compatibility mirror (#6149) the
/// state-less views above read.
///
/// # Safety
/// `view` is NULL or a live `struct obs_view`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_view_set_type(view: *mut c_void, view_type: u32) {
    if view.is_null() {
        return;
    }
    // SAFETY: `view` is a live `struct obs_view`; the mirror writes its
    // legacy `type` field. Doing it first keeps the two stores in step even
    // when the view has no state to write.
    unsafe { obs_view_mirror_set_type(view, view_type) };
    let state = unsafe { state(view) };
    if !state.is_null() {
        // SAFETY: as above; the channel lock is the caller's.
        unsafe { (*state).set_view_type(view_type) };
    }
}

/// `obs_view_channel` over [`State`] (hybrid; hidden).
///
/// A view with no [`State`] answers from the legacy channel table, as above.
///
/// # Safety
/// `view` is NULL or a live `struct obs_view`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_view_channel(view: *const c_void, channel: usize) -> *mut c_void {
    if view.is_null() || channel >= view::MAX_CHANNELS {
        return ptr::null_mut();
    }
    let state = unsafe { state(view) };
    if state.is_null() {
        // SAFETY: `view` is a live `struct obs_view`, and the mirror indexes
        // its legacy table only with the channel checked above.
        unsafe { obs_view_mirror_channel(view, channel) }
    } else {
        // SAFETY: as above; the channel lock is the caller's.
        p(unsafe { (*state).channel(channel) })
    }
}

/// `obs_view_set_channel` over [`State`] (hybrid; hidden).
///
/// Writes the legacy channel too, the compatibility mirror (#6149). Out of
/// range is the C's release-build no-op, as for [`State`].
///
/// # Safety
/// `view` is NULL or a live `struct obs_view`; `source` is NULL or a live
/// source.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_view_set_channel(
    view: *mut c_void,
    channel: usize,
    source: *mut c_void,
) {
    if view.is_null() || channel >= view::MAX_CHANNELS {
        return;
    }
    // SAFETY: a live `struct obs_view`, indexed with the channel checked
    // above; the mirror writes its legacy table.
    unsafe { obs_view_mirror_set_channel(view, channel, source) };
    let state = unsafe { state(view) };
    if !state.is_null() {
        // SAFETY: as above; the channel lock is the caller's.
        unsafe { (*state).set_channel(channel, h(source)) };
    }
}

/// `obs_view_clear_channels` over [`State`] (hybrid; hidden).
///
/// Clears the legacy channel table too, the compatibility mirror (#6149), so
/// a `obs_view_free`d view does not answer from channels it left behind.
///
/// # Safety
/// `view` is NULL or a live `struct obs_view`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_view_clear_channels(view: *mut c_void) {
    if view.is_null() {
        return;
    }
    // SAFETY: a live `struct obs_view`; the mirror clears its legacy table.
    unsafe { obs_view_mirror_clear_channels(view) };
    let state = unsafe { state(view) };
    if !state.is_null() {
        // SAFETY: as above; the channel lock is the caller's.
        unsafe { (*state).clear_channels() };
    }
}

/// `obs_view_state_free` (hybrid; hidden).
///
/// Frees the [`State`] `obs_view_init` allocated and leaves the slot NULL.
/// `obs_main_view_free()` calls it before the caller frees a main view, so
/// that teardown cannot leak or dangle the Rust state. A view with no state
/// (a NULL view, or the C reference) has nothing to free.
///
/// # Safety
/// `view` is NULL or a live `struct obs_view` whose state slot holds `NULL`
/// or the allocation `obs_view_init` made.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_view_state_free(view: *mut c_void) {
    if !view.is_null() {
        LibobsHost.state_free(h(view));
    }
}

/// libobs, for the view core: each method is one C call.
struct LibobsHost;

// SAFETY (every method): each passes the C's own pointers back to the C
// call that the original made at the same point, with the same arguments.
#[allow(clippy::undocumented_unsafe_blocks)]
impl Host for LibobsHost {
    fn alloc_view(&self) -> Handle {
        unsafe {
            let size = obs_view_struct_size();
            let view = bmalloc(size);
            ptr::write_bytes(view.cast::<u8>(), 0, size);
            h(view)
        }
    }
    fn free_view(&self, view: Handle) {
        unsafe { bfree(p(view)) }
    }
    fn mutex_init(&self, view: Handle) -> bool {
        unsafe { obs_view_mutex_init(p(view)) }
    }
    fn mutex_destroy(&self, view: Handle) {
        unsafe { obs_view_mutex_destroy(p(view)) }
    }
    fn state_init(&self, view: Handle) {
        if view == 0 {
            return;
        }
        // SAFETY: a live `struct obs_view`; its slot is the appended state
        // field. `Box` aborts on OOM, where the C reference's bzalloc would
        // have no view to initialise.
        unsafe {
            let slot = obs_view_state_ref(p(view));
            *slot = Box::into_raw(Box::new(State::default())).cast();
        }
    }
    fn state_free(&self, view: Handle) {
        if view == 0 {
            return;
        }
        // SAFETY: the slot holds the allocation `state_init` made, or NULL.
        unsafe {
            let slot = obs_view_state_ref(p(view));
            let state = *slot;
            if !state.is_null() {
                drop(Box::from_raw(state.cast::<State>()));
                *slot = ptr::null_mut();
            }
        }
    }
    fn lock(&self, view: Handle) {
        unsafe { obs_view_lock(p(view)) }
    }
    fn unlock(&self, view: Handle) {
        unsafe { obs_view_unlock(p(view)) }
    }
    fn view_type(&self, view: Handle) -> u32 {
        unsafe { obs_view_get_type(p(view).cast_const()) }
    }
    fn set_view_type(&self, view: Handle, view_type: u32) {
        unsafe { obs_view_set_type(p(view), view_type) }
    }
    fn channel(&self, view: Handle, channel: usize) -> Handle {
        unsafe { h(obs_view_channel(p(view).cast_const(), channel)) }
    }
    fn set_channel(&self, view: Handle, channel: usize, source: Handle) {
        unsafe { obs_view_set_channel(p(view), channel, p(source)) }
    }
    fn clear_channels(&self, view: Handle) {
        unsafe { obs_view_clear_channels(p(view)) }
    }
    fn occupied_channels(&self, view: Handle) -> u64 {
        // One state lookup for the whole table (#6576); a view with no
        // state reads its legacy mirror, as `obs_view_channel` does.
        let state = unsafe { state(p(view)) };
        if state.is_null() {
            if view == 0 {
                return 0;
            }
            view::occupied_mask(|i| unsafe { h(obs_view_mirror_channel(p(view), i)) })
        } else {
            unsafe { (*state).occupied_channels() }
        }
    }
    fn log_mutex_failed(&self) {
        unsafe { blog(LOG_ERROR, c"obs_view_init: Failed to create mutex".as_ptr()) }
    }
    fn source_get_ref(&self, source: Handle) -> Handle {
        unsafe { h(obs_source_get_ref(p(source))) }
    }
    fn source_release(&self, source: Handle) {
        unsafe { obs_source_release(p(source)) }
    }
    fn source_activate(&self, source: Handle, view_type: u32) {
        unsafe { obs_source_activate(p(source), view_type) }
    }
    fn source_deactivate(&self, source: Handle, view_type: u32) {
        unsafe { obs_source_deactivate(p(source), view_type) }
    }
    fn source_video_render(&self, source: Handle) {
        unsafe { obs_source_video_render(p(source)) }
    }
    fn source_removed(&self, source: Handle) -> bool {
        unsafe { obs_view_source_removed(p(source)) }
    }
    fn main_mix_info(&self) -> Handle {
        unsafe { h(obs_view_main_mix_info()) }
    }
    fn mix_add(&self, view: Handle, ovi: Handle) -> Handle {
        unsafe { h(obs_view_mix_add(p(view), p(ovi))) }
    }
    fn mixes_lock(&self) {
        unsafe { obs_view_mixes_lock() }
    }
    fn mixes_unlock(&self) {
        unsafe { obs_view_mixes_unlock() }
    }
    fn mix_count(&self) -> usize {
        unsafe { obs_view_mix_count() }
    }
    fn mix_view(&self, index: usize) -> Handle {
        unsafe { h(obs_view_mix_view(index)) }
    }
    fn mix_clear_view(&self, index: usize) {
        unsafe { obs_view_mix_clear_view(index) }
    }
    fn mix_video(&self, index: usize) -> Handle {
        unsafe { h(obs_view_detach_outputs_mix_video(index)) }
    }
    fn outputs_lock(&self) {
        unsafe { obs_view_detach_outputs_outputs_lock() }
    }
    fn outputs_unlock(&self) {
        unsafe { obs_view_detach_outputs_outputs_unlock() }
    }
    fn output_first(&self) -> Handle {
        unsafe { h(obs_view_detach_outputs_output_first()) }
    }
    fn output_next(&self, output: Handle) -> Handle {
        unsafe { h(obs_view_detach_outputs_output_next(p(output))) }
    }
    fn output_video(&self, output: Handle) -> Handle {
        unsafe { h(obs_view_detach_outputs_output_video(p(output))) }
    }
    fn output_set_video(&self, output: Handle, video: Handle) {
        unsafe { obs_view_detach_outputs_output_set_video(p(output), p(video)) }
    }
    fn encoders_lock(&self) {
        unsafe { obs_view_detach_outputs_encoders_lock() }
    }
    fn encoders_unlock(&self) {
        unsafe { obs_view_detach_outputs_encoders_unlock() }
    }
    fn encoder_first(&self) -> Handle {
        unsafe { h(obs_view_detach_outputs_encoder_first()) }
    }
    fn encoder_next(&self, encoder: Handle) -> Handle {
        unsafe { h(obs_view_detach_outputs_encoder_next(p(encoder))) }
    }
    fn encoder_media(&self, encoder: Handle) -> Handle {
        // SAFETY: a live encoder of the walk.
        unsafe { EncoderMedia::of_ptr(p(encoder)) }.map_or(h(ptr::null_mut()), |own| h(own.media()))
    }
    fn encoder_set_media(&self, encoder: Handle, media: Handle) {
        // SAFETY: a live encoder of the walk.
        if let Some(own) = unsafe { EncoderMedia::of_ptr(p(encoder)) } {
            own.set_media(p(media));
        }
    }
    fn encoder_drop_fps_override(&self, encoder: Handle) {
        // SAFETY: a live encoder of the walk, which is not active: its output was
        // stopped before the view let go of its video.
        if let Some(encoder) = NonNull::new(p(encoder)) {
            unsafe { EncoderFpsOverride::of(encoder) }.free();
        }
    }
    fn mix_info(&self, index: usize) -> Handle {
        unsafe { h(obs_view_mix_info(index)) }
    }
}

/// `obs_view_init` (hidden).
///
/// # Safety
/// `view` is NULL or a `struct obs_view` the caller owns.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_view_init(view: *mut c_void, view_type: u32) -> bool {
    view::init(&LibobsHost, h(view), view_type)
}

/// `obs_view_create`.
///
/// # Safety
/// libobs is started.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_view_create() -> *mut c_void {
    p(view::create(&LibobsHost))
}

/// `obs_view_free` (hidden).
///
/// # Safety
/// `view` is NULL or an initialised view.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_view_free(view: *mut c_void) {
    view::free(&LibobsHost, h(view));
}

/// `obs_view_destroy`.
///
/// # Safety
/// `view` is NULL or a view from `obs_view_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_view_destroy(view: *mut c_void) {
    view::destroy(&LibobsHost, h(view));
}

/// `obs_view_get_source`.
///
/// # Safety
/// `view` is NULL or a live view.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_view_get_source(view: *mut c_void, channel: u32) -> *mut c_void {
    p(view::get_source(&LibobsHost, h(view), channel))
}

/// `obs_view_set_source`.
///
/// # Safety
/// `view` is NULL or a live view; `source` is NULL or a live source.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_view_set_source(view: *mut c_void, channel: u32, source: *mut c_void) {
    view::set_source(&LibobsHost, h(view), channel, h(source));
}

/// `obs_view_render`.
///
/// # Safety
/// `view` is NULL or a live view; called on the graphics thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_view_render(view: *mut c_void) {
    view::render(&LibobsHost, h(view));
}

/// `obs_view_add`.
///
/// # Safety
/// libobs is started; `view` is NULL or a live view.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_view_add(view: *mut c_void) -> *mut c_void {
    p(view::add(&LibobsHost, h(view)))
}

/// `obs_view_add2`.
///
/// # Safety
/// `view` and `ovi` are NULL or live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_view_add2(view: *mut c_void, ovi: *mut c_void) -> *mut c_void {
    p(view::add2(&LibobsHost, h(view), h(ovi)))
}

/// `obs_view_remove`.
///
/// # Safety
/// libobs is started.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_view_remove(view: *mut c_void) {
    view::remove(&LibobsHost, h(view));
}

/// `obs_view_detach_outputs` (hidden): detaches every output that holds one
/// of the view's `video_t`s.
///
/// # Safety
/// libobs is started; `view` is NULL or a live view.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_view_detach_outputs(view: *mut c_void) {
    view::detach_outputs(&LibobsHost, h(view));
}

/// `obs_view_enum_video_info`. `enum_proc` is called for each of the view's
/// mixes; as in the C, it must not be NULL when the view has a mix.
///
/// # Safety
/// libobs is started; `enum_proc` is callable with `param`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_view_enum_video_info(
    view: *mut c_void,
    enum_proc: EnumVideoInfoProc,
    param: *mut c_void,
) {
    view::enum_video_info(&LibobsHost, h(view), |ovi| {
        let f = enum_proc.expect("obs_view_enum_video_info: NULL enum_proc");
        // SAFETY: the caller's callback with its own param, as the C calls it.
        unsafe { f(param, p(ovi)) }
    });
}
