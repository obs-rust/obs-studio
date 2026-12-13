//! `obs_encoded_output_pause()` and `obs_raw_output_pause()`
//! (`libobs/obs-output-pause-bodies.c.h`, #6710): the two pause bodies that
//! `obs_output_pause()` runs, with the helpers only they use
//! (`end_pause()`, `get_closest_v_ts()`, `pause_can_start()`,
//! `pause_can_stop()`).
//!
//! Encoded: the output's video and audio encoder slots are copied, the
//! records to lock are asked of [`lock_set`] and locked (video slots first,
//! each in slot order). With no video encoder
//! (`get_first_video_encoder_index()`) the pause fails. Otherwise the pause
//! time is taken from the first video encoder's record
//! ([`closest_ts`] over the core frame interval, the clock and the record's
//! `last_video_ts`); every locked record must be able to start (pause) or
//! stop (unpause) its pause, or nothing changes; then each encoder's
//! `paused` is set and its record's `ts_start` written, or `paused` is
//! cleared and the pause ended (`ts_end`, then `ts_offset` by [`offset`]).
//! The records are unlocked in the reverse order, on every path.
//!
//! Raw: the same on the output's own record, under its mutex.
//!
//! Every read, write, lock and clock read goes through [`PauseBodies`], so
//! the output, the encoders, their records and mutexes stay in C.
//!
//! Intentional difference: the C indexes its copy of the video slots with
//! the index `get_first_video_encoder_index()` reads from the live slots,
//! and dereferences it unchecked; when another thread emptied that slot in
//! between, the copy holds NULL and the C crashes. Here the pause fails, as
//! with no video encoder. The decisions' own differences (one encoder in two
//! slots, a frame interval of 0) are those of [`crate::output_pause`].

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

use crate::output_pause::{
    LockSet, MAX_AUDIO_ENCODERS, MAX_VIDEO_ENCODERS, closest_ts, ended, lock_set, offset, started,
};

/// One pause record (`struct pause_data`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Record<E> {
    /// `encoder->pause`.
    Encoder(E),
    /// `output->pause`.
    Output,
}

/// One output, its encoders and their pause records, as the pause bodies
/// see them.
pub trait PauseBodies {
    /// An encoder of the output (never NULL).
    type Encoder: Copy;
    /// `output->video_encoders[slot]`; `None` for NULL.
    fn video_encoder(&mut self, slot: usize) -> Option<Self::Encoder>;
    /// `output->audio_encoders[slot]`; `None` for NULL.
    fn audio_encoder(&mut self, slot: usize) -> Option<Self::Encoder>;
    /// The encoder's address, which [`lock_set`] compares.
    fn encoder_id(&self, encoder: Self::Encoder) -> usize;
    /// `pthread_mutex_lock(&record->mutex)`.
    fn lock(&mut self, record: Record<Self::Encoder>);
    /// `pthread_mutex_unlock(&record->mutex)`.
    fn unlock(&mut self, record: Record<Self::Encoder>);
    /// `get_first_video_encoder_index(output, &index)`: the index, or `None`
    /// when it returns false.
    fn first_video_encoder_index(&mut self) -> Option<usize>;
    /// `obs->video.video_frame_interval_ns`.
    fn frame_interval(&mut self) -> u64;
    /// `os_gettime_ns()`.
    fn now(&mut self) -> u64;
    /// `record->last_video_ts`.
    fn last_video_ts(&mut self, record: Record<Self::Encoder>) -> u64;
    /// `record->ts_start`.
    fn ts_start(&mut self, record: Record<Self::Encoder>) -> u64;
    /// `record->ts_end`.
    fn ts_end(&mut self, record: Record<Self::Encoder>) -> u64;
    /// `record->ts_offset`.
    fn ts_offset(&mut self, record: Record<Self::Encoder>) -> u64;
    /// `record->ts_start = ts`.
    fn set_ts_start(&mut self, record: Record<Self::Encoder>, ts: u64);
    /// `record->ts_end = ts`.
    fn set_ts_end(&mut self, record: Record<Self::Encoder>, ts: u64);
    /// `record->ts_offset = ts`.
    fn set_ts_offset(&mut self, record: Record<Self::Encoder>, ts: u64);
    /// `os_atomic_set_bool(&encoder->paused, paused)`.
    fn set_encoder_paused(&mut self, encoder: Self::Encoder, paused: bool);
}

/// Whether bit `slot` of `mask` is set.
fn marked(mask: u32, slot: usize) -> bool {
    u32::try_from(slot)
        .ok()
        .and_then(|slot| mask.checked_shr(slot))
        .is_some_and(|bits| bits & 1 != 0)
}

/// The output's encoder slots as `obs_encoded_output_pause()` copies them,
/// and the slots whose records it locked.
struct Locked<E> {
    video: [Option<E>; MAX_VIDEO_ENCODERS],
    audio: [Option<E>; MAX_AUDIO_ENCODERS],
    set: LockSet,
}

impl<E: Copy> Locked<E> {
    /// The encoders of the locked slots, video slots first, each in slot
    /// order.
    fn encoders(&self) -> impl DoubleEndedIterator<Item = E> + '_ {
        let video = self
            .video
            .iter()
            .enumerate()
            .filter(|&(slot, _)| marked(self.set.video, slot));
        let audio = self
            .audio
            .iter()
            .enumerate()
            .filter(|&(slot, _)| marked(self.set.audio, slot));
        video.chain(audio).filter_map(|(_, encoder)| *encoder)
    }
}

/// `get_closest_v_ts(record)`.
fn closest<B: PauseBodies>(bodies: &mut B, record: Record<B::Encoder>) -> u64 {
    let interval = bodies.frame_interval();
    let now = bodies.now();
    let last_video_ts = bodies.last_video_ts(record);
    closest_ts(last_video_ts, interval, now)
}

/// `pause_can_start(record)`: the end is read only once the start passed.
fn can_start<B: PauseBodies>(bodies: &mut B, record: Record<B::Encoder>) -> bool {
    !started(bodies.ts_start(record)) && !ended(bodies.ts_end(record))
}

/// `pause_can_stop(record)`: the end is read only once the start passed.
fn can_stop<B: PauseBodies>(bodies: &mut B, record: Record<B::Encoder>) -> bool {
    started(bodies.ts_start(record)) && !ended(bodies.ts_end(record))
}

/// `end_pause(record, ts)`.
fn end_pause<B: PauseBodies>(bodies: &mut B, record: Record<B::Encoder>, ts: u64) {
    if !ended(bodies.ts_end(record)) {
        bodies.set_ts_end(record, ts);
        let ts_offset = bodies.ts_offset(record);
        let ts_start = bodies.ts_start(record);
        bodies.set_ts_offset(record, offset(ts_offset, ts_start, ts));
    }
}

/// The body of `obs_encoded_output_pause()` between the locks: false on
/// the C's `goto fail`.
fn encoded_locked<B: PauseBodies>(
    bodies: &mut B,
    locked: &Locked<B::Encoder>,
    pause: bool,
) -> bool {
    let Some(first) = bodies.first_video_encoder_index() else {
        return false;
    };
    // The C reads its copy at that index unchecked (see the module docs).
    let Some(first) = locked.video.get(first).copied().flatten() else {
        return false;
    };
    let closest_v_ts = closest(bodies, Record::Encoder(first));

    let can = if pause { can_start::<B> } else { can_stop::<B> };
    for encoder in locked.encoders() {
        if !can(bodies, Record::Encoder(encoder)) {
            return false;
        }
    }

    for encoder in locked.encoders() {
        bodies.set_encoder_paused(encoder, pause);
        if pause {
            bodies.set_ts_start(Record::Encoder(encoder), closest_v_ts);
        } else {
            end_pause(bodies, Record::Encoder(encoder), closest_v_ts);
        }
    }
    true
}

/// `obs_encoded_output_pause(output, pause)`.
pub fn encoded_pause<B: PauseBodies>(bodies: &mut B, pause: bool) -> bool {
    let video: [Option<B::Encoder>; MAX_VIDEO_ENCODERS] =
        core::array::from_fn(|slot| bodies.video_encoder(slot));
    let audio: [Option<B::Encoder>; MAX_AUDIO_ENCODERS] =
        core::array::from_fn(|slot| bodies.audio_encoder(slot));
    let video_id = video.map(|encoder| encoder.map_or(0, |encoder| bodies.encoder_id(encoder)));
    let audio_id = audio.map(|encoder| encoder.map_or(0, |encoder| bodies.encoder_id(encoder)));
    let locked = Locked {
        video,
        audio,
        set: lock_set(&video_id, &audio_id),
    };

    for encoder in locked.encoders() {
        bodies.lock(Record::Encoder(encoder));
    }

    let success = encoded_locked(bodies, &locked, pause);

    for encoder in locked.encoders().rev() {
        bodies.unlock(Record::Encoder(encoder));
    }
    success
}

/// `obs_raw_output_pause(output, pause)`.
pub fn raw_pause<B: PauseBodies>(bodies: &mut B, pause: bool) -> bool {
    bodies.lock(Record::Output);
    let closest_v_ts = closest(bodies, Record::Output);
    let success = if pause {
        let success = can_start(bodies, Record::Output);
        if success {
            bodies.set_ts_start(Record::Output, closest_v_ts);
        }
        success
    } else {
        let success = can_stop(bodies, Record::Output);
        if success {
            end_pause(bodies, Record::Output, closest_v_ts);
        }
        success
    };
    bodies.unlock(Record::Output);
    success
}
