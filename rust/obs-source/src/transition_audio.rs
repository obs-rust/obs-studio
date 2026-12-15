//! Safe core of the rest of `libobs/obs-source-transition.c.h`: the audio
//! render, init and free of a transition.
//!
//! - [`init`]: `obs_transition_init()`, the transition part of a source's
//!   create: both mutexes, the alignment, the two texrenders and slot A
//!   counted as active;
//! - [`free`]: `obs_transition_free()`, the transition part of its destroy:
//!   both mutexes, then the texrenders inside the graphics context;
//! - [`audio_render`]: `obs_transition_audio_render()`, with the C's
//!   `transition_live_sources()`, `transition_calc_min_ts()`,
//!   `transition_process_audio()` and `mix_child()`: the transition's audio
//!   for one tick, mixed from its children with the type's two mix
//!   callbacks while its audio transitions, else slot A's copied.
//!
//! Each is generic over a [`Transition`], which extends
//! [`crate::transition_stop::Transition`] (the slots, clock fields, lock,
//! stop callback, signals and release) with one method per further field
//! read or write, mutex call, child read, buffer access and call into the
//! rest of libobs, so a function makes the C's calls in the C's order and
//! under the C's locks. The rules are the Rust ones the C calls:
//! [`crate::transition_render`] (the audio stop, mix, valid and place
//! plans), [`crate::transition_sample_time`] (each sample's time) and
//! [`crate::transition_clock::min_ts`], and the stop helpers of
//! [`crate::transition_stop`] (`transition_calc_time()`,
//! `transition_stop()` and `transition_handle_stop()`), called here
//! directly.
//!
//! The C shims live in the `obs-source-seam` crate, which implements
//! [`Transition`] over `libobs/obs-source-transition-seam.h`, the caller's
//! and the children's audio buffers and the libobs calls; only libobs-rust
//! links it, so this crate calls nothing in libobs.
//!
//! Kept from the C:
//! - the mix reads only the clock copied under `transition_mutex` (#3499):
//!   [`audio_render`] copies the flags and clock with the children's
//!   references while it holds the lock, and every sample's time comes from
//!   that copy;
//! - the children's `audio_pending` and `audio_is_duplicated` are read with
//!   `transition_mutex` held and none of the child's locks;
//! - after an audio stop, the children are read again before the copy: the
//!   stop can move a removed child into slot A (#2185);
//! - slot A's audio is copied as one block of `TOTAL_AUDIO_SIZE` bytes from
//!   its `audio_output_buf[0][0]`, every mix and channel;
//! - [`init`] returns on a failed mutex init before the texrenders are made;
//!   [`free`] destroys the mutexes before it enters the graphics context.
//!
//! No intentional differences from the C.

#![deny(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::as_conversions,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::unreachable,
    clippy::todo
)]
use std::ffi::CStr;
use std::num::NonZeroU64;

use crate::transition_clock::{self, Clock, MODE_MANUAL};
use crate::transition_render::{self, AUDIO_FRAMES, AudioStep, Place};
use crate::transition_sample_time;
use crate::transition_stop::{self, SOURCE_A, SOURCE_B};

/// Mask of all valid audio mixer bits (`0..MAX_AUDIO_MIXES`).
const ALL_MIXERS_MASK: u32 = (1u32 << MAX_AUDIO_MIXES) - 1;

/// Nanoseconds per second, matching `transition_sample_time::offset`.
const NSEC_PER_SEC: u64 = 1_000_000_000;

/// Upper bound on `sample_rate` for the division-free incremental offset loop
/// so `rem + r_step < 2 * sr <= 2^63` never overflows `u64`.
const MAX_INCREMENTAL_RATE: u64 = 1u64 << 62;

/// The name [`audio_render`] hands `transition_valid()`, which logs it for a
/// NULL source.
pub const AUDIO_RENDER_LOG_NAME: &CStr = c"obs_transition_audio_render";

/// `MAX_AUDIO_MIXES` (`media-io/audio-io.h`): the mixes [`audio_render`]
/// may write, one bit of the mixer mask each.
pub const MAX_AUDIO_MIXES: usize = 6;

/// `OBS_ALIGN_LEFT | OBS_ALIGN_TOP`: the alignment [`init`] sets.
pub const INIT_ALIGNMENT: u32 = (1 << 0) | (1 << 2);

/// The slots of a transition, as [`transition_stop`] numbers them.
pub const SLOTS: [usize; 2] = [transition_stop::SOURCE_A, transition_stop::SOURCE_B];

/// The fields, mutexes, buffers and libobs calls of a transition that its
/// audio render, init and free use beyond those of
/// [`transition_stop::Transition`]: in libobs, the transition seam
/// (`obs-source-transition-seam.h`), the audio buffers and the libobs
/// functions, one call per method. Every method takes `&self`, as the C
/// writes through its `obs_source_t *`.
pub trait Transition: transition_stop::Transition {
    /// A texrender, as `transition_texrender[idx]` holds it.
    type Texrender: Copy + PartialEq;
    /// The graphics context, `obs->video.graphics`.
    type Graphics: Copy;
    /// The transition's `context.data`, which the mix callbacks get.
    type Data: Copy;
    /// One of the type's mix callbacks
    /// (`obs_transition_audio_mix_callback_t`).
    type MixCallback: Copy;
    /// The caller's mix, the `struct obs_source_audio_mix *` the render
    /// writes.
    type Mix: Copy;
    /// A child's audio, as `obs_source_get_audio_mix()` fills a
    /// `struct obs_source_audio_mix`.
    type ChildAudio;
    /// The samples of one channel: a `float *`.
    type Samples: Copy;

    /// `pthread_mutex_init_value()` on `transition_mutex`, then on
    /// `transition_tex_mutex`.
    fn init_mutex_values(&self);
    /// `pthread_mutex_init(&transition_mutex, NULL)`, its result.
    fn mutex_init(&self) -> i32;
    /// `pthread_mutex_init(&transition_tex_mutex, NULL)`, its result.
    fn tex_mutex_init(&self) -> i32;
    /// `pthread_mutex_destroy(&transition_mutex)`.
    fn mutex_destroy(&self);
    /// `pthread_mutex_destroy(&transition_tex_mutex)`.
    fn tex_mutex_destroy(&self);
    /// Writes `transition_alignment`.
    fn set_alignment(&self, value: u32);
    /// `transition_texrender[idx]`.
    fn texrender(&self, idx: usize) -> Option<Self::Texrender>;
    /// Writes `transition_texrender[idx]`.
    fn set_texrender(&self, idx: usize, value: Option<Self::Texrender>);
    /// `transitioning_video`, an atomic load.
    fn transitioning_video(&self) -> bool;
    /// `transitioning_audio`, an atomic load.
    fn transitioning_audio(&self) -> bool;
    /// Stores `transitioning_audio`, atomically.
    fn set_transitioning_audio(&self, value: bool);
    /// `context.data`.
    fn context_data(&self) -> Self::Data;

    /// `obs->video.graphics`.
    fn graphics(&self) -> Option<Self::Graphics>;
    /// `gs_texrender_create(GS_RGBA, GS_ZS_NONE)`.
    fn texrender_create(&self) -> Option<Self::Texrender>;
    /// `gs_texrender_destroy(texrender)`, which does nothing for `None`.
    fn texrender_destroy(&self, texrender: Option<Self::Texrender>);
    /// `gs_enter_context(graphics)`.
    fn enter_context(&self, graphics: Option<Self::Graphics>);
    /// `gs_leave_context()`.
    fn leave_context(&self);

    /// `obs_source_removed(child)`.
    fn removed(&self, child: Self::Child) -> bool;
    /// The child's `audio_pending`, read with no lock of the child's.
    fn child_audio_pending(&self, child: Self::Child) -> bool;
    /// The child's `audio_is_duplicated`, read with no lock of the child's.
    fn child_audio_is_duplicated(&self, child: Self::Child) -> bool;
    /// `obs_source_get_audio_timestamp(child)`.
    fn audio_timestamp(&self, child: Self::Child) -> u64;
    /// `obs_source_get_ref(child)`, `None` for `None` or a source being
    /// destroyed.
    fn get_ref(&self, child: Option<Self::Child>) -> Option<Self::Child>;
    /// `obs_source_get_audio_mix(child, &child_audio)`.
    fn audio_mix(&self, child: Self::Child) -> Self::ChildAudio;
    /// The child's `audio_output_buf[0][0]`, the start of the block all its
    /// mixes and channels share.
    fn child_audio_output_buf(&self, child: Self::Child) -> Self::Samples;

    /// `mix(data, t)`: the type's callback.
    fn call_mix(&self, mix: Self::MixCallback, data: Self::Data, t: f32) -> f32;
    /// `audio->output[mix_idx].data[ch]` of the caller's mix.
    fn output_samples(&self, audio: Self::Mix, mix_idx: usize, ch: usize) -> Self::Samples;
    /// `child_audio.output[mix_idx].data[ch]` of a child's audio.
    fn input_samples(&self, audio: &Self::ChildAudio, mix_idx: usize, ch: usize) -> Self::Samples;
    /// `samples[frame]`.
    fn sample(&self, samples: Self::Samples, frame: usize) -> f32;
    /// Writes `samples[frame]`.
    fn set_sample(&self, samples: Self::Samples, frame: usize, value: f32);
    /// `memcpy(audio->output[0].data[0], from, TOTAL_AUDIO_SIZE)`.
    fn copy_audio(&self, audio: Self::Mix, from: Self::Samples);
    /// Adds `input[i] * gains[i]` into `output[pos + i]` for each gain.
    /// Defaults to per-sample [`Transition::sample`] / [`Transition::set_sample`];
    /// slice-backed implementations override with [`mix_add_slice`].
    fn mix_add_samples(
        &self,
        output: Self::Samples,
        pos: usize,
        input: Self::Samples,
        gains: &[f32],
    ) {
        for (i, &value) in gains.iter().enumerate() {
            // pos + i < AUDIO_FRAMES: the place rule caps pos, count is the rest.
            let frame = pos.wrapping_add(i);
            let sum = self.sample(output, frame) + self.sample(input, i) * value;
            self.set_sample(output, frame, sum);
        }
    }
}

/// Returns `Some(constant_t)` when every frame in `0..count` evaluates to the
/// exact same bit-for-bit transition time `t`, avoiding per-frame computation.
fn constant_sample_time(clock: Clock, ts: u64, sample_rate: usize, count: usize) -> Option<f32> {
    if clock.mode == MODE_MANUAL {
        return Some(clock.manual_val);
    }
    if sample_rate == 0 {
        return Some(transition_clock::time(clock, ts));
    }
    let sr = u64::try_from(sample_rate).unwrap_or(u64::MAX);
    let count_u64 = u64::try_from(count).unwrap_or(u64::MAX);
    if count_u64 == 0 || sr < count_u64 || sr > MAX_INCREMENTAL_RATE {
        return None;
    }
    let sr_nz = NonZeroU64::new(sr)?;
    let last_num = count_u64.saturating_sub(1).checked_mul(NSEC_PER_SEC)?;
    let last_off = last_num / sr_nz;
    let end_ts = ts.checked_add(last_off)?;
    if end_ts <= clock.start_time {
        return Some(0.0);
    }
    if ts > clock.start_time
        && (clock.duration == 0 || ts.wrapping_sub(clock.start_time) >= clock.duration)
    {
        return Some(1.0);
    }
    None
}

/// Fills `dst` with `transition_sample_time::sample_time(clock, ts, sample_rate, i)`
/// for `i in 0..dst.len()`, bit-for-bit identical to the per-sample helper.
///
/// For normal sample rates (`sample_rate >= dst.len()`), replaces the per-sample
/// 64-bit divisions with a single division before the loop and exact incremental
/// quotient/remainder stepping (`off * sr + rem == i * 1_000_000_000`).
pub fn fill_sample_times(clock: Clock, ts: u64, sample_rate: usize, dst: &mut [f32]) {
    if dst.is_empty() {
        return;
    }
    if let Some(constant) = constant_sample_time(clock, ts, sample_rate, dst.len()) {
        dst.fill(constant);
        return;
    }

    let sr = u64::try_from(sample_rate).unwrap_or(u64::MAX);
    let count_u64 = u64::try_from(dst.len()).unwrap_or(u64::MAX);
    if sr >= count_u64
        && sr <= MAX_INCREMENTAL_RATE
        && let Some(sr_nz) = NonZeroU64::new(sr)
    {
        let q_step = NSEC_PER_SEC / sr_nz;
        let r_step = NSEC_PER_SEC % sr_nz;
        let mut off = 0u64;
        let mut rem = 0u64;
        for slot in dst.iter_mut() {
            *slot = transition_clock::time(clock, ts.wrapping_add(off));
            off = off.wrapping_add(q_step);
            rem = rem.wrapping_add(r_step);
            if rem >= sr {
                rem = rem.wrapping_sub(sr);
                off = off.wrapping_add(1);
            }
        }
        return;
    }

    for (i, slot) in dst.iter_mut().enumerate() {
        *slot = transition_sample_time::sample_time(clock, ts, sample_rate, i);
    }
}

/// Adds `input[i] * gains[i]` into `out[i]` for `i in 0..min(len)`, using
/// strictly non-FMA IEEE-754 arithmetic (`out[i] + (input[i] * gains[i])`).
pub fn mix_add_slice(out: &mut [f32], input: &[f32], gains: &[f32]) {
    crate::platform::mix_add_slice(out, input, gains);
}

/// Scalar baseline of [`mix_add_slice`]. Public only for differential tests
/// checking that SIMD paths agree bit for bit.
#[doc(hidden)]
#[inline(always)]
pub fn mix_add_slice_scalar(out: &mut [f32], input: &[f32], gains: &[f32]) {
    for ((o, &i), &g) in out.iter_mut().zip(input).zip(gains) {
        *o += i * g;
    }
}

/// What the caller of [`audio_render`] asks for: its mix, the mixes and
/// channels to write, the output's sample rate and the type's two mix
/// callbacks.
pub struct Request<T: Transition> {
    /// The caller's mix.
    pub audio: T::Mix,
    /// The mixer mask: bit `i` selects mix `i`.
    pub mixers: u32,
    /// The channels of each mix to write.
    pub channels: usize,
    /// The output's sample rate.
    pub sample_rate: usize,
    /// The callback slot A's child mixes with.
    pub mix_a: T::MixCallback,
    /// The callback slot B's child mixes with.
    pub mix_b: T::MixCallback,
}

impl<T: Transition> Clone for Request<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T: Transition> Copy for Request<T> {}

/// `obs_transition_init()`: true when both mutexes and both texrenders
/// were made.
pub fn init<T: Transition>(transition: &T) -> bool {
    transition.init_mutex_values();
    if transition.mutex_init() != 0 {
        return false;
    }
    if transition.tex_mutex_init() != 0 {
        return false;
    }

    transition.set_alignment(INIT_ALIGNMENT);
    transition.set_texrender(SOURCE_A, transition.texrender_create());
    transition.set_texrender(SOURCE_B, transition.texrender_create());
    transition.set_source_active(SOURCE_A, true);

    transition.texrender(SOURCE_A).is_some() && transition.texrender(SOURCE_B).is_some()
}

/// `obs_transition_free()`.
pub fn free<T: Transition>(transition: &T) {
    transition.mutex_destroy();
    transition.tex_mutex_destroy();

    transition.enter_context(transition.graphics());
    transition.texrender_destroy(transition.texrender(SOURCE_A));
    transition.texrender_destroy(transition.texrender(SOURCE_B));
    transition.leave_context();
}

/// `struct transition_state` as the audio render fills it under the lock:
/// the children's references, the audio flag and the clock. The C copies
/// `transitioning_video` too, and nothing reads it; the read is kept.
struct Copied<C> {
    sources: [Option<C>; 2],
    transitioning_audio: bool,
    clock: Clock,
}

/// Precomputed sample times for one child block: either a single constant
/// across all frames (manual mode, zero sample rate, or clamped pre-start /
/// post-end auto window) or a per-frame slice in `times_buf`.
#[derive(Clone, Copy)]
enum SampleTimes<'a> {
    Constant(f32),
    PerFrame(&'a [f32]),
}

fn prepare_sample_times<'a>(
    clock: Clock,
    ts: u64,
    sample_rate: usize,
    count: usize,
    buf: &'a mut [f32; AUDIO_FRAMES],
) -> SampleTimes<'a> {
    if let Some(constant) = constant_sample_time(clock, ts, sample_rate, count) {
        return SampleTimes::Constant(constant);
    }
    let Some(dst) = buf.get_mut(..count) else {
        return SampleTimes::PerFrame(&[]);
    };
    fill_sample_times(clock, ts, sample_rate, dst);
    SampleTimes::PerFrame(dst)
}

/// `mix_child()`: `count` samples of one channel of the child's audio
/// `input`, from its first, times the callback's value at each sample's
/// precomputed time, added into `output` from frame `pos` via
/// [`Transition::mix_add_samples`]. The context data is read once, before
/// the first sample, and `call_mix` runs in exact frame order `0..count`.
#[allow(clippy::too_many_arguments)]
fn mix_child<T: Transition>(
    transition: &T,
    times: SampleTimes<'_>,
    output: T::Samples,
    pos: usize,
    input: T::Samples,
    count: usize,
    mix: T::MixCallback,
    gains_buf: &mut [f32; AUDIO_FRAMES],
) {
    let context_data = transition.context_data();
    let Some(gains) = gains_buf.get_mut(..count) else {
        return;
    };

    match times {
        SampleTimes::Constant(t) => {
            for slot in gains.iter_mut() {
                *slot = transition.call_mix(mix, context_data, t);
            }
        }
        SampleTimes::PerFrame(ts) => {
            for (slot, &t) in gains.iter_mut().zip(ts) {
                *slot = transition.call_mix(mix, context_data, t);
            }
        }
    }

    transition.mix_add_samples(output, pos, input, gains);
}

/// `transition_process_audio()`: one child's audio mixed into the caller's
/// mix with `mix`, for each mix the mask selects and each channel asked
/// for, when the child is there, its audio neither pending nor duplicated,
/// and it starts within the tick.
fn process_audio<T: Transition>(
    transition: &T,
    clock: Clock,
    child: Option<T::Child>,
    request: &Request<T>,
    min_ts: u64,
    mix: T::MixCallback,
) {
    let pending = child.is_some_and(|c| transition.child_audio_pending(c));
    let duplicated = child.is_some_and(|c| transition.child_audio_is_duplicated(c));
    let valid = transition_render::audio_valid(child.is_some(), pending, duplicated);
    let Some(child) = child.filter(|_| valid) else {
        return;
    };

    let ts = transition.audio_timestamp(child);
    let place = transition_render::audio_place(ts, min_ts, request.sample_rate);
    if place == Place::None {
        return;
    }
    let child_audio = transition.audio_mix(child);

    let Place::Mix(pos) = place else {
        // PLACE_LATE
        return;
    };

    let count = AUDIO_FRAMES.saturating_sub(pos);
    if request.mixers & ALL_MIXERS_MASK == 0 || request.channels == 0 || count == 0 {
        return;
    }

    let mut times_buf = [0.0f32; AUDIO_FRAMES];
    let times = prepare_sample_times(clock, ts, request.sample_rate, count, &mut times_buf);
    let mut gains_buf = [0.0f32; AUDIO_FRAMES];

    let mut bit = 1u32;
    for mix_idx in 0..MAX_AUDIO_MIXES {
        let selected = request.mixers & bit != 0;
        bit = bit.wrapping_shl(1);
        if !selected {
            continue;
        }

        for ch in 0..request.channels {
            let output = transition.output_samples(request.audio, mix_idx, ch);
            let input = transition.input_samples(&child_audio, mix_idx, ch);

            mix_child(
                transition,
                times,
                output,
                pos,
                input,
                count,
                mix,
                &mut gains_buf,
            );
        }
    }
}

/// `transition_live_sources()`: the children in the slots, leaving out any
/// that was removed.
fn live_sources<T: Transition>(transition: &T) -> [Option<T::Child>; 2] {
    SLOTS.map(|idx| {
        transition
            .source(idx)
            .filter(|&child| !transition.removed(child))
    })
}

/// `transition_calc_min_ts()`: the earliest audio timestamp of the
/// children whose audio is not pending, 0 for none.
fn calc_min_ts<T: Transition>(transition: &T, sources: [Option<T::Child>; 2]) -> u64 {
    let timestamps = sources.map(|source| match source {
        Some(child) if !transition.child_audio_pending(child) => transition.audio_timestamp(child),
        _ => 0,
    });

    transition_clock::min_ts(timestamps)
}

/// `obs_transition_audio_render()`: `None` for no transition or a source
/// that is not one (nothing is read or written, and the C returns false
/// with `*ts_out` unwritten); else the earliest audio timestamp of the
/// children, which the C writes to `*ts_out` and returns as `ts != 0`.
pub fn audio_render<T: Transition>(transition: Option<&T>, request: Request<T>) -> Option<u64> {
    if !T::valid(transition, AUDIO_RENDER_LOG_NAME) {
        return None;
    }
    let transition = transition?;
    let mut stopped = false;
    let mut t = 0.0f32;
    let mut state = None;

    transition.lock();

    let mut sources = live_sources(transition);
    let mut min_ts = calc_min_ts(transition, sources);

    if min_ts != 0 {
        t = transition_stop::calc_time(transition, min_ts);
    }

    let step = transition_render::audio_stop(
        (min_ts != 0).then_some(t),
        transition.transitioning_video(),
        transition.transitioning_audio(),
    );
    if step != AudioStep::Keep {
        transition.set_transitioning_audio(false);
        if step == AudioStep::Stop {
            transition_stop::stop(transition);
            stopped = true;
        }
    }

    if min_ts != 0 {
        // The audio stop can make a removed child source A (#2185).
        sources = live_sources(transition);
        min_ts = calc_min_ts(transition, sources);
        if min_ts != 0 {
            let [a, b] = sources;
            let sources = [transition.get_ref(a), transition.get_ref(b)];
            let _transitioning_video = transition.transitioning_video();
            let transitioning_audio = transition.transitioning_audio();
            let clock = Clock {
                mode: transition.mode(),
                manual_val: transition.manual_val(),
                start_time: transition.start_time(),
                duration: transition.duration(),
            };
            state = Some(Copied {
                sources,
                transitioning_audio,
                clock,
            });
        }
    }

    transition.unlock();

    if let Some(state) = state {
        let [a, b] = state.sources;
        let mix = transition_render::audio_mix(state.transitioning_audio, a.is_some(), b.is_some());
        if mix.mix_a {
            process_audio(transition, state.clock, a, &request, min_ts, request.mix_a);
        }
        if mix.mix_b {
            process_audio(transition, state.clock, b, &request, min_ts, request.mix_b);
        }
        if mix.copy_a
            && let Some(a) = a
        {
            transition.copy_audio(request.audio, transition.child_audio_output_buf(a));
        }

        transition.release(a);
        transition.release(b);
    }

    if stopped {
        transition_stop::handle_stop(transition);
    }

    Some(min_ts)
}
