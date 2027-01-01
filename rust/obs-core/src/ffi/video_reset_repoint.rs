//! Thin bridge: `obs-video-reset-repoint.c.h` owns the core's lists, their
//! mutexes and the two records. The decisions are
//! [`crate::video_reset_repoint`]; this module is the `void *` plumbing, the
//! locking order, and the arrays the C callers keep and free.
//!
//! The field adapters (`libobs/obs-video-reset-repoint-fields.c.h`) hand out
//! the mix list, the canvases' mutex, the output and encoder lists and the record
//! fields, so Rust never mirrors `struct obs_core`, `struct obs_canvas`,
//! `struct obs_output` or `struct obs_encoder`. The canvas references are the
//! `obs-core` shims; the encoder references and the output query belong to
//! `obs-encoder` and `obs-output`, and are reached as C here, as `obs.c.h` did.

use core::ffi::c_void;
use core::ptr;

use crate::context_registry::Place;
use crate::ffi::canvas_ref::obs_canvas_get_ref;
use crate::ffi::canvas_release::obs_canvas_release;
use crate::ffi::canvas_video_getter::obs_canvas_get_video;
use crate::ffi::context_registry::{Held, Kind};
use crate::video_reset_repoint::{self as decisions, FreedVideo, UnboundEncoder, Videos};

unsafe extern "C" {
    fn obs_video_reset_repoint_mixes_lock();
    fn obs_video_reset_repoint_mixes_unlock();
    fn obs_video_reset_repoint_mixes_count() -> usize;
    fn obs_video_reset_repoint_mix_video(index: usize) -> *mut c_void;

    fn obs_video_reset_repoint_canvases_lock();
    fn obs_video_reset_repoint_canvases_unlock();
    fn obs_video_reset_repoint_canvas_mix_video(canvas: *mut c_void) -> *mut c_void;

    fn obs_video_reset_repoint_outputs_lock();
    fn obs_video_reset_repoint_outputs_unlock();
    fn obs_video_reset_repoint_output_first() -> *mut c_void;
    fn obs_video_reset_repoint_output_next(output: *mut c_void) -> *mut c_void;
    fn obs_video_reset_repoint_output_video(output: *mut c_void) -> *mut c_void;
    fn obs_video_reset_repoint_output_set_video(output: *mut c_void, video: *mut c_void);

    fn obs_video_reset_repoint_encoders_lock();
    fn obs_video_reset_repoint_encoders_unlock();
    fn obs_video_reset_repoint_encoder_first() -> *mut c_void;
    fn obs_video_reset_repoint_encoder_next(encoder: *mut c_void) -> *mut c_void;
    fn obs_video_reset_repoint_encoder_is_video(encoder: *mut c_void) -> bool;

    fn obs_video_reset_repoint_freed_alloc(num: usize) -> *mut c_void;
    fn obs_video_reset_repoint_freed_set(
        freed: *mut c_void,
        index: usize,
        video: *mut c_void,
        canvas: *mut c_void,
    );
    fn obs_video_reset_repoint_freed_video(freed: *const c_void, index: usize) -> *mut c_void;
    fn obs_video_reset_repoint_freed_canvas(freed: *const c_void, index: usize) -> *mut c_void;
    fn obs_video_reset_repoint_freed_free(freed: *mut c_void);

    fn obs_video_reset_repoint_unbound_alloc(num: usize) -> *mut c_void;
    fn obs_video_reset_repoint_unbound_set(
        unbound: *mut c_void,
        index: usize,
        encoder: *mut c_void,
        canvas: *mut c_void,
    );
    fn obs_video_reset_repoint_unbound_encoder(unbound: *const c_void, index: usize)
    -> *mut c_void;
    fn obs_video_reset_repoint_unbound_canvas(unbound: *const c_void, index: usize) -> *mut c_void;
    fn obs_video_reset_repoint_unbound_free(unbound: *mut c_void);

    fn obs_output_starting(output: *const c_void) -> bool;
    fn obs_encoder_get_ref(encoder: *mut c_void) -> *mut c_void;
    fn obs_encoder_unbind_video(
        encoder: *mut c_void,
        videos: *const *mut c_void,
        num: usize,
    ) -> *mut c_void;
    fn obs_encoder_release(encoder: *mut c_void);
    fn obs_encoder_rebind_video(encoder: *mut c_void, video: *mut c_void);
}

/// One C pointer, however it was typed: a mix's video, a canvas, an output or
/// an encoder. Equality is the original's pointer comparison.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Handle(*mut c_void);

fn present(pointer: *mut c_void) -> Option<Handle> {
    (!pointer.is_null()).then_some(Handle(pointer))
}

fn pointer(handle: Option<Handle>) -> *mut c_void {
    handle.map_or(ptr::null_mut(), |handle| handle.0)
}

/// The live core, and where its walk over the canvases is.
#[derive(Default)]
struct Core {
    canvas: Place,
}

impl Core {
    /// The canvas at the walk's place or after it. The walk holds the canvases'
    /// lock.
    fn next_canvas(&mut self) -> Option<Handle> {
        // SAFETY: the initialized core, under the canvases' lock.
        let (at, canvas) = unsafe { Held::new(Kind::Canvas) }.at(self.canvas)?;
        self.canvas = at.past();
        Some(Handle(canvas.as_ptr()))
    }
}

impl Videos for Core {
    type Handle = Handle;

    fn mixes_lock(&mut self) {
        // SAFETY: the mix list's own lock, taken in the original's order.
        unsafe { obs_video_reset_repoint_mixes_lock() };
    }

    fn mixes_unlock(&mut self) {
        // SAFETY: releases the lock mixes_lock() took.
        unsafe { obs_video_reset_repoint_mixes_unlock() };
    }

    fn mix_count(&mut self) -> usize {
        // SAFETY: read under the mix list's lock.
        unsafe { obs_video_reset_repoint_mixes_count() }
    }

    fn mix_video(&mut self, index: usize) -> Option<Handle> {
        // SAFETY: the index is below the count read under the same lock.
        Some(Handle(unsafe { obs_video_reset_repoint_mix_video(index) }))
            .filter(|handle| !handle.0.is_null())
    }

    fn canvases_lock(&mut self) {
        // SAFETY: the canvases' own lock, taken in the original's order.
        unsafe { obs_video_reset_repoint_canvases_lock() };
    }

    fn canvases_unlock(&mut self) {
        // SAFETY: releases the lock canvases_lock() took.
        unsafe { obs_video_reset_repoint_canvases_unlock() };
    }

    fn canvas_first(&mut self) -> Option<Handle> {
        self.canvas = Place::default();
        self.next_canvas()
    }

    fn canvas_next(&mut self, _canvas: Handle) -> Option<Handle> {
        self.next_canvas()
    }

    fn canvas_mix_video(&mut self, canvas: Handle) -> Option<Handle> {
        // SAFETY: a live canvas, read under the canvases' lock.
        present(unsafe { obs_video_reset_repoint_canvas_mix_video(canvas.0) })
    }

    fn canvas_ref(&mut self, canvas: Handle) -> Handle {
        // SAFETY: a live canvas; the reference is the caller's to release.
        Handle(unsafe { obs_canvas_get_ref(canvas.0) })
    }

    fn canvas_video(&mut self, canvas: Handle) -> Option<Handle> {
        // SAFETY: a live, retained canvas.
        present(unsafe { obs_canvas_get_video(canvas.0) })
    }

    fn canvas_release(&mut self, canvas: Option<Handle>) {
        // SAFETY: a reference this module took, or NULL, which is a no-op.
        unsafe { obs_canvas_release(pointer(canvas)) };
    }

    fn outputs_lock(&mut self) {
        // SAFETY: the output list's own lock, taken in the original's order.
        unsafe { obs_video_reset_repoint_outputs_lock() };
    }

    fn outputs_unlock(&mut self) {
        // SAFETY: releases the lock outputs_lock() took.
        unsafe { obs_video_reset_repoint_outputs_unlock() };
    }

    fn output_first(&mut self) -> Option<Handle> {
        // SAFETY: the head, read under the output list's lock.
        present(unsafe { obs_video_reset_repoint_output_first() })
    }

    fn output_next(&mut self, output: Handle) -> Option<Handle> {
        // SAFETY: an output the iteration reached, still live under the lock.
        present(unsafe { obs_video_reset_repoint_output_next(output.0) })
    }

    fn output_video(&mut self, output: Handle) -> Option<Handle> {
        // SAFETY: a live output, read under the output list's lock.
        present(unsafe { obs_video_reset_repoint_output_video(output.0) })
    }

    fn set_output_video(&mut self, output: Handle, video: Option<Handle>) {
        // SAFETY: a live output, written under the output list's lock.
        unsafe { obs_video_reset_repoint_output_set_video(output.0, pointer(video)) };
    }

    fn output_starting(&mut self, output: Handle) -> bool {
        // SAFETY: a live output, read under the output list's lock.
        unsafe { obs_output_starting(output.0) }
    }

    fn encoders_lock(&mut self) {
        // SAFETY: the encoder list's own lock, taken in the original's order.
        unsafe { obs_video_reset_repoint_encoders_lock() };
    }

    fn encoders_unlock(&mut self) {
        // SAFETY: releases the lock encoders_lock() took.
        unsafe { obs_video_reset_repoint_encoders_unlock() };
    }

    fn encoder_first(&mut self) -> Option<Handle> {
        // SAFETY: the head, read under the encoder list's lock.
        present(unsafe { obs_video_reset_repoint_encoder_first() })
    }

    fn encoder_next(&mut self, encoder: Handle) -> Option<Handle> {
        // SAFETY: an encoder the iteration reached, still live under the lock.
        present(unsafe { obs_video_reset_repoint_encoder_next(encoder.0) })
    }

    fn encoder_is_video(&mut self, encoder: Handle) -> bool {
        // SAFETY: a live encoder, read under the encoder list's lock.
        unsafe { obs_video_reset_repoint_encoder_is_video(encoder.0) }
    }

    fn encoder_ref(&mut self, encoder: Handle) -> Option<Handle> {
        // SAFETY: a live encoder, read under the encoder list's lock.
        present(unsafe { obs_encoder_get_ref(encoder.0) })
    }

    fn encoder_unbind(&mut self, encoder: Handle, videos: &[Handle]) -> Option<Handle> {
        let videos: Vec<*mut c_void> = videos.iter().map(|video| video.0).collect();
        // SAFETY: a retained encoder, shut down outside every list lock.
        present(unsafe { obs_encoder_unbind_video(encoder.0, videos.as_ptr(), videos.len()) })
    }

    fn encoder_release(&mut self, encoder: Handle) {
        // SAFETY: a reference this module took.
        unsafe { obs_encoder_release(encoder.0) };
    }

    fn encoder_rebind(&mut self, encoder: Handle, video: Option<Handle>) {
        // SAFETY: a retained encoder, bound outside every list lock.
        unsafe { obs_encoder_rebind_video(encoder.0, pointer(video)) };
    }
}

/// [`decisions::reset_canvas`] over the live core: `reset` is the canvas's
/// internal video reset.
///
/// # Safety
/// `canvas` is a live canvas the caller holds; the core is initialized, its
/// video is inactive, and the caller holds no lock the reset's locks are
/// ordered behind.
pub(crate) unsafe fn reset_canvas(canvas: *mut c_void, reset: impl FnOnce() -> bool) -> bool {
    decisions::reset_canvas(&mut Core::default(), Handle(canvas), |_| reset())
}

/// Reads the C's `struct freed_video` array into the records.
///
/// # Safety
/// `freed` is the array `collect_mix_videos()` handed out, or NULL with
/// `num == 0`, and it outlives the call.
unsafe fn read_freed(freed: *const c_void, num: usize) -> Vec<FreedVideo<Handle>> {
    (0..num)
        .map(|index| FreedVideo {
            // SAFETY: the index is below the array's count.
            video: Handle(unsafe { obs_video_reset_repoint_freed_video(freed, index) }),
            // SAFETY: the index is below the array's count.
            canvas: present(unsafe { obs_video_reset_repoint_freed_canvas(freed, index) }),
        })
        .collect()
}

/// Writes the records into the C's `struct freed_video` array.
///
/// # Safety
/// `freed` is `entries.len()` records of freshly allocated, writable C
/// memory.
unsafe fn write_freed(freed: *mut c_void, entries: &[FreedVideo<Handle>]) {
    for (index, entry) in entries.iter().enumerate() {
        // SAFETY: the index is below the array's count.
        unsafe {
            obs_video_reset_repoint_freed_set(freed, index, entry.video.0, pointer(entry.canvas))
        };
    }
}

/// `collect_mix_videos()`: every mix's video with the canvas that owns it.
///
/// # Safety
/// `out` and `out_num` are writable; the records are the caller's to free
/// with `release_freed_videos()`. The core is initialized and the caller holds
/// no lock the reset's locks are ordered behind.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn collect_mix_videos(out: *mut *mut c_void, out_num: *mut usize) {
    let freed = decisions::collect_mix_videos(&mut Core::default());
    // SAFETY: the caller's two out-parameters; the array is bmalloc'd for it.
    unsafe {
        let array = obs_video_reset_repoint_freed_alloc(freed.len());
        write_freed(array, &freed);
        *out = array;
        *out_num = freed.len();
    }
}

/// `repoint_outputs()`: raw outputs moved to their canvas's new mix.
///
/// # Safety
/// `freed` is the array `collect_mix_videos()` handed out, live until
/// `release_freed_videos()`; the core is initialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn repoint_outputs(freed: *mut c_void, num: usize) {
    // SAFETY: the caller's array, live for the call.
    let entries = unsafe { read_freed(freed, num) };
    decisions::repoint_outputs(&mut Core::default(), &entries);
}

/// `unbind_encoders()`: video encoders unbound from the freed mixes.
///
/// # Safety
/// As `repoint_outputs()`, and `out` and `out_num` are writable; the records
/// belong to `rebind_encoders()`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn unbind_encoders(
    freed: *const c_void,
    num: usize,
    out: *mut *mut c_void,
    out_num: *mut usize,
) {
    // SAFETY: the caller's array, live for the call.
    let entries = unsafe { read_freed(freed, num) };
    let unbound = decisions::unbind_encoders(&mut Core::default(), &entries);
    // SAFETY: the caller's two out-parameters; the array is bmalloc'd for it.
    unsafe {
        let array = obs_video_reset_repoint_unbound_alloc(unbound.len());
        for (index, entry) in unbound.iter().enumerate() {
            obs_video_reset_repoint_unbound_set(
                array,
                index,
                entry.encoder.0,
                pointer(entry.canvas),
            );
        }
        *out = array;
        *out_num = unbound.len();
    }
}

/// `rebind_encoders()`: the encoders bound back, their references released,
/// the array freed.
///
/// # Safety
/// `unbound` is the array `unbind_encoders()` handed out, or NULL with
/// `num == 0`; it is not used again after the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rebind_encoders(unbound: *mut c_void, num: usize) {
    let entries: Vec<UnboundEncoder<Handle>> = (0..num)
        .map(|index| UnboundEncoder {
            // SAFETY: the index is below the array's count.
            encoder: Handle(unsafe { obs_video_reset_repoint_unbound_encoder(unbound, index) }),
            // SAFETY: the index is below the array's count.
            canvas: present(unsafe { obs_video_reset_repoint_unbound_canvas(unbound, index) }),
        })
        .collect();
    decisions::rebind_encoders(&mut Core::default(), &entries);
    // SAFETY: the caller's array, freed here as the original did.
    unsafe { obs_video_reset_repoint_unbound_free(unbound) };
}

/// `outputs_starting()`: whether any output is starting, reconnecting or
/// delaying.
///
/// # Safety
/// The core is initialized; the walk takes the output list's lock itself.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn outputs_starting() -> bool {
    decisions::outputs_starting(&mut Core::default())
}

/// `release_freed_videos()`: every canvas reference dropped, the array freed.
///
/// # Safety
/// As `repoint_outputs()`; the array is not used again after the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn release_freed_videos(freed: *mut c_void, num: usize) {
    // SAFETY: the caller's array, live for the call.
    let entries = unsafe { read_freed(freed, num) };
    decisions::release_freed_videos(&mut Core::default(), &entries);
    // SAFETY: the caller's array, freed here as the original did.
    unsafe { obs_video_reset_repoint_freed_free(freed) };
}
