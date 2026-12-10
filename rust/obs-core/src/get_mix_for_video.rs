//! Safe core of `libobs/obs-encoder-video-tex-active-mix.c.h`:
//! `get_mix_for_video()` (#6416), which finds the core's video mix that
//! drives a given video output.
//!
//! Under the core's `mixes_mutex`, the mix count is read once and the mixes
//! are walked in order; the first mix whose `video` is the given output is
//! the answer and no later mix is read. No match answers none. The mutex is
//! released on every path. Nothing is written and no reference is taken.
//! The list, its mutex and the mixes stay with the caller.

#![deny(
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented,
    clippy::unreachable
)]

/// The core's mix list as the lookup sees it: `obs->video.mixes_mutex`,
/// `mixes.num`, `mixes.array[i]` and each mix's `video`.
pub trait MixList {
    /// A `struct obs_core_video_mix *`.
    type Mix;
    /// A `video_t *`, compared by identity.
    type Video: PartialEq;
    fn lock(&mut self);
    fn unlock(&mut self);
    /// One read of `mixes.num`.
    fn count(&mut self) -> usize;
    /// One read of `mixes.array[index]`, for `index < count()`.
    fn at(&mut self, index: usize) -> Self::Mix;
    /// One read of the mix's `video`.
    fn video(&mut self, mix: &Self::Mix) -> Self::Video;
}

/// The first listed mix whose video is `video`, if any.
pub fn mix_for_video<M: MixList>(mixes: &mut M, video: &M::Video) -> Option<M::Mix> {
    mixes.lock();
    let num = mixes.count();
    let mut result = None;
    for index in 0..num {
        let mix = mixes.at(index);
        if mixes.video(&mix) == *video {
            result = Some(mix);
            break;
        }
    }
    mixes.unlock();
    result
}
