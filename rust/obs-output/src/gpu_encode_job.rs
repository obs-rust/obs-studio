//! One job of the GPU encode thread (`libobs/obs-gpu-encode-job.c.h`, #7706): one
//! encoder's encode of one frame. The thread's dispatch
//! (`obs_core::gpu_encode_dispatch`) gives each job its keys and runs it on the thread
//! or, with others, on the pool.
//!
//! [`run_job`]:
//! - reads the request time just before the plugin's texture encode, which gets the
//!   encoder's pts, the key to lock and the key it is expected to hand on;
//! - an encode that succeeds but hands on the key it locked has discarded its input. A
//!   packet that comes with it is an older frame's;
//! - with a sync (several jobs on a texture with a shared handle), a job whose encoder
//!   did not hand on the expected key, and that a later job waits for, waits for the
//!   jobs before it and advances the keyed mutex itself, so that nobody deadlocks. Then
//!   it marks itself done;
//! - appends the frame's timing entry, which the packet's pts finds later. A discarded
//!   input never gets a packet, so it gets no entry. The complete time is 0 after an
//!   error;
//! - sends off the packet, unless the thread has to do it after the join: on a shared
//!   output without audio, whose callback takes no mutex, and after an error on any
//!   shared output, because `full_stop()` writes the output's stop code.
//!
//! [`send_off`] hands the result on and steps the pts ([`audio_start::video_pts`]).
//! Every read, write and call goes through [`GpuEncodeJob`].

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

use crate::encoder_audio_start as audio_start;
use crate::encoder_gpu_gates as gates;
use obs_core::gpu_encode_dispatch::JobState;

/// What the plugin's texture encode returned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Encoded {
    /// Its return value.
    pub success: bool,
    /// The `received` it wrote (false when it wrote none).
    pub received: bool,
    /// The key it handed on (the expected one when it wrote none).
    pub next_key: u64,
}

/// One encoder's job, as [`run_job`] and [`send_off`] see it.
pub trait GpuEncodeJob {
    /// `os_gettime_ns()`.
    fn now(&mut self) -> u64;
    /// The encoder's `cur_pts`.
    fn pts(&mut self) -> i64;
    /// Sets the encoder's `cur_pts`.
    fn set_pts(&mut self, pts: i64);
    /// The encoder's `timebase_num`.
    fn timebase_num(&mut self) -> u32;
    /// The encoder's `frame_rate_divisor`.
    fn frame_rate_divisor(&mut self) -> u32;
    /// The frame's `timestamp`.
    fn timestamp(&mut self) -> u64;
    /// `info.encode_texture2()`, else `info.encode_texture()`, in its profiler scopes.
    fn encode(&mut self, pts: i64, lock_key: u64, expected_next_key: u64) -> Encoded;
    /// Whether the frame's jobs hand on the keyed mutex through a sync.
    fn synced(&mut self) -> bool;
    /// Waits until every job before this one is done.
    fn wait_predecessor(&mut self);
    /// Locks the frame's texture with `lock_key` and releases it again, which advances
    /// its keyed mutex.
    fn advance_key(&mut self, lock_key: u64);
    /// Marks this job done for the jobs that wait.
    fn done(&mut self);
    /// Appends a timing entry to the encoder's `encoder_packet_times`: the pts, the
    /// frame's timestamp, and the times of the request and its completion.
    fn push_time(&mut self, pts: i64, cts: u64, fer: u64, ferc: u64);
    /// `send_off_encoder_packet()` with the job's packet.
    fn send_packet(&mut self, success: bool, received: bool);
}

/// Encodes the frame and, when this job may, sends off its packet.
pub fn run_job<J: GpuEncodeJob>(job: &mut J, state: &mut JobState) {
    let fer = job.now();
    let pts = job.pts();
    let encoded = job.encode(pts, state.lock_key, state.expected_next_key);
    let discarded = encoded.success && encoded.next_key == state.lock_key;

    let mut next_key = encoded.next_key;
    if job.synced() {
        if next_key != state.expected_next_key && state.has_successor {
            job.wait_predecessor();
            job.advance_key(state.lock_key);
            next_key = state.expected_next_key;
        }
        job.done();
    }

    state.actual_next_key = next_key;
    state.success = encoded.success;
    state.received = encoded.received;

    let cts = job.timestamp();
    if !discarded && gates::record_timing(cts) {
        let ferc = if encoded.success { job.now() } else { 0 };
        job.push_time(pts, cts, fer, ferc);
    }

    let after_join =
        state.shares_non_interleaved_output || (!encoded.success && state.shares_output);
    if !after_join {
        send_off(job, state);
        state.send_off_done = true;
    }
}

/// Hands on the result of the job's encode and steps the encoder's pts.
pub fn send_off<J: GpuEncodeJob>(job: &mut J, state: &JobState) {
    job.send_packet(state.success, state.received);
    let pts = job.pts();
    let next = audio_start::video_pts(pts, job.timebase_num(), job.frame_rate_divisor());
    job.set_pts(next);
}
