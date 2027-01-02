//! `obs_gpu_encode_run_job()` and `obs_gpu_encode_send_off()` (hidden, #7706) of
//! `libobs/obs-gpu-encode-job.c.h` over the private adapters of
//! `libobs/obs-gpu-encode-job-fields.c.h`, which keep the clock, the plugin's encode, the
//! keyed mutex, the sync and `send_off_encoder_packet()` in C. The pts and the packet
//! times, and the timebase and divisor go through their owners ([`EncoderFrames`] and
//! [`EncoderTimebase`]). The steps are the safe core's ([`crate::gpu_encode_job`]).
use super::output_delay::encoder_packet;
use crate::gpu_encode_job::{Encoded, GpuEncodeJob, run_job, send_off};
use core::ffi::c_void;
use core::ptr::NonNull;
use obs_core::ffi::encoder_frames::{EncoderFrames, PacketTime};
use obs_core::ffi::encoder_timebase::EncoderTimebase;
use obs_core::gpu_encode_dispatch::JobState;

unsafe extern "C" {
    fn obs_gpu_encode_job_now() -> u64;
    fn obs_gpu_encode_job_timestamp(tf: *const c_void) -> u64;
    fn obs_gpu_encode_job_encode(
        encoder: *mut c_void,
        tf: *const c_void,
        pts: i64,
        lock_key: u64,
        next_key: *mut u64,
        pkt: *mut encoder_packet,
        received: *mut bool,
    ) -> bool;
    fn obs_gpu_encode_job_advance(tf: *const c_void, lock_key: u64);
    fn obs_gpu_encode_job_wait_predecessor(sync: *mut c_void, job_index: usize);
    fn obs_gpu_encode_job_done(sync: *mut c_void, job_index: usize);
    fn obs_gpu_encode_job_send_packet(
        encoder: *mut c_void,
        success: bool,
        received: bool,
        pkt: *mut encoder_packet,
    );
}

struct Live {
    encoder: NonNull<c_void>,
    /// `struct obs_tex_frame`; NULL for a send off, which does not use it.
    tf: *const c_void,
    pkt: *mut encoder_packet,
    /// `struct gpu_encode_sync`, NULL for none.
    sync: *mut c_void,
    index: usize,
}

impl Live {
    /// The encoder's pts and packet times.
    #[inline]
    fn frames(&self) -> EncoderFrames {
        // SAFETY: the live encoder of the impl below, which only its job uses.
        unsafe { EncoderFrames::of(self.encoder) }
    }

    /// The encoder's timebase and frame rate divisor.
    #[inline]
    fn timebase(&self) -> EncoderTimebase {
        // SAFETY: as in `frames`.
        unsafe { EncoderTimebase::of(self.encoder) }
    }
}

// SAFETY (every method below): the exports' contract: a live, started texture encoder
// whose job this is, with the job's packet, for the whole call. Only `run_job` uses the
// frame, which is valid then, and the sync, which is NULL or the frame's.
impl GpuEncodeJob for Live {
    fn now(&mut self) -> u64 {
        // SAFETY: the clock.
        unsafe { obs_gpu_encode_job_now() }
    }
    fn pts(&mut self) -> i64 {
        self.frames().pts()
    }
    fn set_pts(&mut self, pts: i64) {
        self.frames().set_pts(pts);
    }
    fn timebase_num(&mut self) -> u32 {
        self.timebase().num()
    }
    fn frame_rate_divisor(&mut self) -> u32 {
        self.timebase().divisor()
    }
    fn timestamp(&mut self) -> u64 {
        // SAFETY: see the impl.
        unsafe { obs_gpu_encode_job_timestamp(self.tf) }
    }
    fn encode(&mut self, pts: i64, lock_key: u64, expected_next_key: u64) -> Encoded {
        let mut next_key = expected_next_key;
        let mut received = false;
        // SAFETY: see the impl; both results are this frame's. The plugin must not
        // unwind.
        let success = unsafe {
            obs_gpu_encode_job_encode(
                self.encoder.as_ptr(),
                self.tf,
                pts,
                lock_key,
                &raw mut next_key,
                self.pkt,
                &raw mut received,
            )
        };
        Encoded {
            success,
            received,
            next_key,
        }
    }
    fn synced(&mut self) -> bool {
        !self.sync.is_null()
    }
    fn wait_predecessor(&mut self) {
        // SAFETY: see the impl; the core waits only with a sync.
        unsafe { obs_gpu_encode_job_wait_predecessor(self.sync, self.index) }
    }
    fn advance_key(&mut self, lock_key: u64) {
        // SAFETY: see the impl; the jobs before this one are done with the texture.
        unsafe { obs_gpu_encode_job_advance(self.tf, lock_key) }
    }
    fn done(&mut self) {
        // SAFETY: as in `wait_predecessor`.
        unsafe { obs_gpu_encode_job_done(self.sync, self.index) }
    }
    fn push_time(&mut self, pts: i64, cts: u64, fer: u64, ferc: u64) {
        self.frames().push_packet_time(PacketTime {
            pts,
            cts,
            fer,
            ferc,
            // An output fills it in, when it interleaves the packet.
            pir: 0,
        });
    }
    fn send_packet(&mut self, success: bool, received: bool) {
        // SAFETY: see the impl; no callback unwinds.
        unsafe {
            obs_gpu_encode_job_send_packet(self.encoder.as_ptr(), success, received, self.pkt);
        }
    }
}

/// Encodes `tf` with `encoder` and writes the outcome to `state`. Sends off the packet
/// too, unless the thread has to do that after the join.
///
/// # Safety
/// `encoder` is a live, started texture encoder, and no other job uses it. `tf`, `pkt`
/// and `state` are valid for the call and belong to this job; `sync` is NULL or the sync
/// of the frame, in which this is job `job_index`. No plugin or callback unwinds.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_gpu_encode_run_job(
    encoder: *mut c_void,
    tf: *const c_void,
    pkt: *mut encoder_packet,
    state: *mut JobState,
    sync: *mut c_void,
    job_index: usize,
) {
    // SAFETY: the job's state, which nobody else uses until the job returns.
    let (Some(encoder), Some(state)) = (NonNull::new(encoder), unsafe { state.as_mut() }) else {
        return;
    };
    let mut live = Live {
        encoder,
        tf,
        pkt,
        sync,
        index: job_index,
    };
    run_job(&mut live, state);
}

/// Hands on the packet of a job that has run, and steps the encoder's pts.
///
/// # Safety
/// As for [`obs_gpu_encode_run_job`], on the GPU encode thread after the join.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_gpu_encode_send_off(
    encoder: *mut c_void,
    pkt: *mut encoder_packet,
    state: *const JobState,
) {
    // SAFETY: the job's state, which its job has written.
    let (Some(encoder), Some(state)) = (NonNull::new(encoder), unsafe { state.as_ref() }) else {
        return;
    };
    let mut live = Live {
        encoder,
        tf: core::ptr::null(),
        pkt,
        sync: core::ptr::null_mut(),
        index: 0,
    };
    send_off(&mut live, state);
}
