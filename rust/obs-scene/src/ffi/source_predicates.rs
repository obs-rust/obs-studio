//! The pure source predicates over the private adapter
//! `libobs/obs-scenes-source-predicates-fields.c.h`, which keeps the
//! transition's `transitioning_audio`/`transitioning_video` atomics and the
//! source's `info.output_flags` in C. No layout is mirrored: the sources stay
//! opaque. The NULL check is made here, before any read.
use core::ffi::c_void;
use core::ptr::NonNull;

use crate::source_predicates::{self, TransitionState};

unsafe extern "C" {
    fn obs_scene_source_predicates_transitioning_audio(transition: *mut c_void) -> bool;
    fn obs_scene_source_predicates_transitioning_video(transition: *mut c_void) -> bool;
    fn obs_scene_source_predicates_output_flags(source: *mut c_void) -> u32;
}

/// The adapter.
struct Live;

// SAFETY (both reads): the transition is the non-NULL source the caller
// passed, a live source of a started libobs, as in the original.
impl TransitionState for Live {
    type Transition = NonNull<c_void>;

    fn transitioning_audio(&mut self, transition: NonNull<c_void>) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_scene_source_predicates_transitioning_audio(transition.as_ptr()) }
    }

    fn transitioning_video(&mut self, transition: NonNull<c_void>) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_scene_source_predicates_transitioning_video(transition.as_ptr()) }
    }
}

/// `scene_transition_active(transition)`, the static of
/// `obs-scenes-source-predicates.c.h`. Hidden (`rust-hidden.d`), as the C is
/// static.
///
/// # Safety
/// As the original: `transition` is NULL or a live source of a started
/// libobs.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_scene_transition_active_run(transition: *mut c_void) -> bool {
    source_predicates::transition_active(&mut Live, NonNull::new(transition))
}

/// `source_has_audio(source)`. Hidden, as the C is static.
///
/// # Safety
/// As the original: `source` is a live source of a started libobs (the
/// original reads its flags without a NULL check, and so does the adapter).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_scene_source_has_audio_run(source: *mut c_void) -> bool {
    // SAFETY: as the function's contract.
    source_predicates::has_audio(unsafe { obs_scene_source_predicates_output_flags(source) })
}
