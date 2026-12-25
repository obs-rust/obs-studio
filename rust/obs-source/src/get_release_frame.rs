//! Safe core of `libobs/obs-source-get-release-frame.c.h`: the exported
//! async-frame consumer pair `obs_source_get_frame()` and
//! `obs_source_release_frame()`.
//!
//! `get_frame` rejects a missing source with its `obs_source_valid()`
//! diagnostic; otherwise, under `async_mutex`, it takes `cur_async_frame`
//! (leaving the slot empty) and adds one reference to it. `release_frame`
//! ignores a missing frame and destroys the frame of a missing source
//! without locking anything; otherwise, under `async_mutex`, it drops one
//! reference and destroys the frame at zero, or else gives it back to the
//! async cache (`remove_async_frame()`).
//!
//! No intentional differences from C.

#![deny(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::as_conversions,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::unreachable
)]

use core::ffi::CStr;

/// The source and frame operations the pair performs, in the C's terms.
pub trait Host {
    /// A live, non-null source.
    type Source: Copy;
    /// A live, non-null frame.
    type Frame: Copy;
    /// `async_mutex`, held: the fields it guards are read and written
    /// through it, and dropping it is
    /// `pthread_mutex_unlock(&source->async_mutex)`.
    type Guard<'a>
    where
        Self: 'a;
    /// `obs_source_valid(NULL, func)`: the `LOG_DEBUG` line.
    fn null_source(&self, func: &'static CStr);
    /// `pthread_mutex_lock(&source->async_mutex)`.
    fn lock(&self, source: Self::Source) -> Self::Guard<'_>;
    /// Takes `cur_async_frame`, leaving NULL behind.
    fn take_current(&self, guard: &Self::Guard<'_>) -> Option<Self::Frame>;
    /// `os_atomic_inc_long(&frame->refs)`.
    fn addref(&self, frame: Self::Frame);
    /// `os_atomic_dec_long(&frame->refs) == 0`. The caller gives up a
    /// reference it has; if true, it only destroys the frame.
    fn release_ref(&self, frame: Self::Frame) -> bool;
    /// `obs_source_frame_destroy(frame)`. Nothing else refers to the frame,
    /// and the caller does not use it afterwards.
    fn destroy(&self, frame: Self::Frame);
    /// `remove_async_frame(source, frame)`.
    fn return_to_cache(&self, guard: &Self::Guard<'_>, frame: Self::Frame);
}

/// `obs_source_get_frame(source)`.
pub fn get_frame<H: Host>(host: &H, source: Option<H::Source>) -> Option<H::Frame> {
    let Some(source) = source else {
        host.null_source(c"obs_source_get_frame");
        return None;
    };
    let guard = host.lock(source);
    let frame = host.take_current(&guard);
    if let Some(frame) = frame {
        host.addref(frame);
    }
    drop(guard);
    frame
}

/// `obs_source_release_frame(source, frame)`.
pub fn release_frame<H: Host>(host: &H, source: Option<H::Source>, frame: Option<H::Frame>) {
    let Some(frame) = frame else {
        return;
    };
    let Some(source) = source else {
        host.destroy(frame);
        return;
    };
    let guard = host.lock(source);
    if host.release_ref(frame) {
        host.destroy(frame);
    } else {
        host.return_to_cache(&guard, frame);
    }
    drop(guard);
}
