//! `maybe_set_up_gpu_rescale()` (`libobs/obs-encoder-gpu-rescale-setup.c.h`,
//! #7077): the GPU rescale setup the initializer runs before it creates the
//! plugin instance (`obs_encoder_initialize_entry_gpu_rescale()`).
//!
//! When the encoder asks for a rescale (#3142's decision, over its scale
//! type, scaled size and preferred format, colorspace and range), the target
//! output is worked out from the encoder's current video, and the mix that
//! renders that video is looked up; with none, nothing is done. The current
//! video is kept as the original to go back to, unless the current mix is
//! itself an encoder-only one. Under the mixes mutex the core's mixes are
//! searched, re-reading the list's length, for one that serves the target
//! (same view, same scale type, same output): the first one found gains an
//! encoder reference and becomes the encoder's video. With none, a new mix
//! is created from the current mix's video info with the target's format,
//! colorspace, range and size, the encoder's scale type and GPU conversion;
//! a failed creation ends the setup. The new mix is made encoder-only, with
//! one reference, on the current mix's view. Under the mixes mutex again the
//! search is repeated, because another encoder may have added a matching mix
//! meanwhile: a match gains the reference instead and the new mix is freed
//! (still under the mutex); otherwise the new mix is added to the core's
//! mixes and becomes the encoder's video.
//!
//! Every read and write goes through [`Encoder`], in the original's order,
//! so the private layout, the mutex, the mixes and the GPU rescale decisions
//! stay in C.

/// `struct obs_encoder_gpu_rescale_output` of `obs-encoder-gpu-rescale.h`:
/// the size, format, colorspace and range a mix must have.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Output {
    pub width: u32,
    pub height: u32,
    pub format: i32,
    pub colorspace: i32,
    pub range: i32,
}

/// One encoder being set up, as the setup sees it.
pub trait Encoder {
    /// A core video mix.
    type Mix: Copy;
    /// `obs_encoder_gpu_rescale_wanted()` over the encoder's media and
    /// request.
    fn wanted(&mut self) -> bool;
    /// `obs_encoder_gpu_rescale_target()` over the request and the output of
    /// `video_output_get_info(encoder->media)`.
    fn target(&mut self) -> Output;
    /// `get_mix_for_video(encoder->media)`.
    fn current_mix(&mut self) -> Option<Self::Mix>;
    /// `mix->encoder_only_mix`.
    fn encoder_only(&mut self, mix: Self::Mix) -> bool;
    /// `encoder->original_video = encoder->media`.
    fn store_original_video(&mut self);
    /// `pthread_mutex_lock(&obs->video.mixes_mutex)`.
    fn lock_mixes(&mut self);
    /// `obs->video.mixes.num`.
    fn mix_count(&mut self) -> usize;
    /// `obs_encoder_gpu_rescale_matches()` for mix `idx`: on `current`'s
    /// view, with the encoder's scale type, serving `target`.
    fn matches(&mut self, idx: usize, current: Self::Mix, target: &Output) -> bool;
    /// Mix `idx` gains an encoder reference and
    /// `obs_encoder_set_video(encoder, mix->video)`.
    fn use_mix(&mut self, idx: usize);
    /// `pthread_mutex_unlock(&obs->video.mixes_mutex)`.
    fn unlock_mixes(&mut self);
    /// `obs_create_video_mix()` over `current`'s video info with the
    /// target's format, colorspace, range and size, the encoder's scale type
    /// and GPU conversion.
    fn create_mix(&mut self, current: Self::Mix, target: &Output) -> Option<Self::Mix>;
    /// The new mix is encoder-only, with one encoder reference, on
    /// `current`'s view.
    fn claim_mix(&mut self, mix: Self::Mix, current: Self::Mix);
    /// `obs_free_video_mix(mix)`.
    fn free_mix(&mut self, mix: Self::Mix);
    /// `da_push_back(obs->video.mixes, &mix)`.
    fn add_mix(&mut self, mix: Self::Mix);
    /// `obs_encoder_set_video(encoder, mix->video)`.
    fn use_new_mix(&mut self, mix: Self::Mix);
}

/// The search of both passes: the first mix serving `target` gains the
/// encoder. The C loop re-reads the length before each mix.
fn find_mix<E: Encoder>(encoder: &mut E, current: E::Mix, target: &Output) -> bool {
    let mut idx = 0;
    while idx < encoder.mix_count() {
        if encoder.matches(idx, current, target) {
            encoder.use_mix(idx);
            return true;
        }
        idx += 1;
    }
    false
}

/// `maybe_set_up_gpu_rescale(encoder)`.
pub fn set_up<E: Encoder>(encoder: &mut E) {
    if !encoder.wanted() {
        return;
    }
    let target = encoder.target();
    let Some(current) = encoder.current_mix() else {
        return;
    };
    if !encoder.encoder_only(current) {
        encoder.store_original_video();
    }

    encoder.lock_mixes();
    let found = find_mix(encoder, current, &target);
    encoder.unlock_mixes();
    if found {
        return;
    }

    let Some(mix) = encoder.create_mix(current, &target) else {
        return;
    };
    encoder.claim_mix(mix, current);

    encoder.lock_mixes();
    if find_mix(encoder, current, &target) {
        encoder.free_mix(mix);
    } else {
        encoder.add_mix(mix);
        encoder.use_new_mix(mix);
    }
    encoder.unlock_mixes();
}
