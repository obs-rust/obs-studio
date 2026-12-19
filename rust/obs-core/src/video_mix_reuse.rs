//! Safe core of `libobs/obs-video-mix-reuse.c.h`: the texture-reuse decision
//! of `render_main_texture()` in `obs-video.c.h`.
//!
//! [`can_reuse_mix_texture`] (`can_reuse_mix_texture()`) first builds the
//! target mix's [`crate::video_copy_plan::MixReuseKey`]: its `view` pointer,
//! `render_space`, base `ovi.base_width` and `ovi.base_height`, and an atomic
//! load of its `texture_rendered` flag. It then reads the mix count once and
//! walks the listed mixes from index 0:
//!
//! 1. reads `obs->video.mixes.array[index]`; if it is the target mix itself,
//!    stops the walk with no match, so only earlier mixes are considered;
//! 2. builds that earlier mix's [`crate::video_copy_plan::MixReuseKey`]
//!    (including its atomic `texture_rendered` load);
//! 3. asks [`crate::video_copy_plan::mix_reuse_match`] whether the earlier
//!    mix can be reused: same `view`, `render_space`, `base_width` and
//!    `base_height`, with the earlier mix's `rendered` true. The target mix's
//!    own `rendered` flag is loaded into its key but ignored by the match
//!    rule;
//! 4. on the first match, writes the listed index to `*idx` and returns
//!    true; otherwise it continues with the next entry.
//!
//! An empty list or a target mix absent from the list walks the entries and
//! returns false. `*idx` is written only on a match; it stays untouched when
//! the answer is false. The list, each mix's fields and the atomics stay with
//! the caller through [`Host`]; the C reference and the Rust shim reach the
//! same reads through `libobs/obs-video-mix-reuse-fields.c.h`.

#![deny(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::unreachable
)]
// RED (#7283): the port skeleton is `todo!()` until GREEN supplies the walk.
#![allow(clippy::todo)]

/// The core state `can_reuse_mix_texture()` touches: the mix list and each
/// mix's key fields.
pub trait Host {
    /// A `struct obs_core_video_mix *`, compared for identity (the self
    /// pointer that stops the walk) and forwarded back unchanged.
    type Mix: Copy + PartialEq;

    /// One read of `obs->video.mixes.num`.
    fn mix_count(&mut self) -> usize;

    /// One read of `obs->video.mixes.array[index]`, for `index < mix_count()`.
    fn mix_at(&mut self, index: usize) -> Self::Mix;

    /// `(uintptr_t)mix->view`.
    fn view(&mut self, mix: Self::Mix) -> usize;

    /// `(int)mix->render_space`.
    fn render_space(&mut self, mix: Self::Mix) -> i32;

    /// `mix->ovi.base_width`.
    fn base_width(&mut self, mix: Self::Mix) -> u32;

    /// `mix->ovi.base_height`.
    fn base_height(&mut self, mix: Self::Mix) -> u32;

    /// `os_atomic_load_bool(&mix->texture_rendered)`.
    fn rendered(&mut self, mix: Self::Mix) -> bool;
}

/// `can_reuse_mix_texture()`: find the first earlier listed mix whose key
/// matches `mix` and can be reused, writing its listed index to `idx`.
pub fn can_reuse_mix_texture<H: Host>(_host: &mut H, _mix: H::Mix, _idx: &mut usize) -> bool {
    todo!()
}
