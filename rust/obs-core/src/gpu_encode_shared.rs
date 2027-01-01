//! Safe core of `libobs/obs-video-gpu-encode-shared.c.h` (#7707): which
//! outputs more than one of a mix's GPU encode thread's parallel jobs
//! delivers to.
//!
//! The thread lists every output of every job's encoder, one [`OutputRef`]
//! each. [`mark_shared`] sets `shares` on each ref whose output a ref of
//! another job also names, and `shares_non_interleaved` on both refs of such
//! a pair when the earlier one is marked `non_interleaved` (an output without
//! audio). The thread then defers a job's failed send-off when the job shares
//! an output, and every send-off of a job that shares one without audio, to
//! after the jobs have joined. Two refs of the same job never make it share.
//!
//! The same pairwise walk as the C, over a slice instead of a pointer and a
//! count; no difference.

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

use std::ffi::c_void;

/// `struct gpu_encode_output_ref` (`libobs/obs-internal.h`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OutputRef {
    /// The `obs_output_t *`, compared only, never read.
    pub output: *mut c_void,
    /// The job whose encoder delivers to it.
    pub job_index: usize,
    /// The output has no audio (`OBS_OUTPUT_AUDIO` unset).
    pub non_interleaved: bool,
    /// Another job delivers to the same output.
    pub shares: bool,
    /// ... and the output has no audio.
    pub shares_non_interleaved: bool,
}

impl OutputRef {
    /// A ref with neither flag set.
    #[must_use]
    pub const fn new(output: *mut c_void, job_index: usize, non_interleaved: bool) -> Self {
        Self {
            output,
            job_index,
            non_interleaved,
            shares: false,
            shares_non_interleaved: false,
        }
    }
}

/// Marks every pair of refs of different jobs that name the same output.
/// Flags already set stay set.
pub fn mark_shared(refs: &mut [OutputRef]) {
    let mut rest = refs;
    while let Some((a, later)) = std::mem::take(&mut rest).split_first_mut() {
        for b in later.iter_mut() {
            if a.output == b.output && a.job_index != b.job_index {
                a.shares = true;
                b.shares = true;
                if a.non_interleaved {
                    a.shares_non_interleaved = true;
                    b.shares_non_interleaved = true;
                }
            }
        }
        rest = later;
    }
}
