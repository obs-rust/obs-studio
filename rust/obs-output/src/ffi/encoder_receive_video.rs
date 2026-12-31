//! `receive_video()` (hidden, #6693) of
//! `libobs/obs-encoder-receive-video.c.h` over the private adapters of
//! `libobs/obs-encoder-receive-video-fields.c.h`, which keep the encoder,
//! its group and mutex, the paired references, the pause check, the group
//! reconfigure, `do_encode()` and the profiler in C. The encode frame lives
//! in this frame as its `#[repr(C)]` mirror; the adapters zero it and fill
//! it. The decisions are the safe core's
//! ([`crate::encoder_receive_video::receive_video`]).
use crate::encoder_receive_video::{Paired, ReceiveVideo, receive_video as core_receive_video};
use core::ffi::c_void;
use core::ptr;
use core::ptr::NonNull;
use obs_core::ffi::encoder_group::{EncoderGroup, group_of};

/// `struct obs_encoder`, opaque here.
type Encoder = c_void;
/// `struct video_data`, opaque here.
type VideoData = c_void;

/// `MAX_AV_PLANES`.
const MAX_AV_PLANES: usize = 8;

/// `struct encoder_frame` of `obs-encoder.h`.
#[repr(C)]
#[derive(Debug)]
pub struct EncoderFrame {
    /// `data`.
    pub data: [*mut u8; MAX_AV_PLANES],
    /// `linesize`.
    pub linesize: [u32; MAX_AV_PLANES],
    /// `frames`.
    pub frames: u32,
    /// `pts`.
    pub pts: i64,
}

impl Default for EncoderFrame {
    fn default() -> Self {
        Self {
            data: [ptr::null_mut(); MAX_AV_PLANES],
            linesize: [0; MAX_AV_PLANES],
            frames: 0,
            pts: 0,
        }
    }
}

unsafe extern "C" {
    fn obs_encoder_receive_video_profile_start();
    fn obs_encoder_receive_video_profile_end();
    fn obs_encoder_receive_video_timestamp(frame: *const VideoData) -> u64;
    fn obs_encoder_receive_video_start_ts(encoder: *const Encoder) -> u64;
    fn obs_encoder_receive_video_group_start(encoder: *const Encoder) -> u64;
    fn obs_encoder_receive_video_first_received(encoder: *mut Encoder) -> bool;
    fn obs_encoder_receive_video_paired_count(encoder: *const Encoder) -> usize;
    fn obs_encoder_receive_video_paired_get(encoder: *mut Encoder, index: usize) -> *mut Encoder;
    fn obs_encoder_receive_video_paired_first_received(paired: *mut Encoder) -> bool;
    fn obs_encoder_receive_video_paired_first_raw_ts(paired: *const Encoder) -> u64;
    fn obs_encoder_receive_video_paired_release(paired: *mut Encoder);
    fn obs_encoder_receive_video_pause_check(encoder: *mut Encoder, timestamp: u64) -> bool;
    fn obs_encoder_receive_video_group_reconfigure(encoder: *mut Encoder);
    fn obs_encoder_receive_video_frame_planes(
        enc_frame: *mut EncoderFrame,
        frame: *const VideoData,
    );
    fn obs_encoder_receive_video_set_start_ts(encoder: *mut Encoder, start_ts: u64);
    fn obs_encoder_receive_video_mark_start_ts_set(encoder: *mut Encoder);
    fn obs_encoder_receive_video_cur_pts(encoder: *const Encoder) -> i64;
    fn obs_encoder_receive_video_frame_pts(enc_frame: *mut EncoderFrame, pts: i64);
    fn obs_encoder_receive_video_encode(
        encoder: *mut Encoder,
        enc_frame: *mut EncoderFrame,
        frame: *mut VideoData,
    ) -> bool;
    fn obs_encoder_receive_video_timebase_num(encoder: *const Encoder) -> u32;
    fn obs_encoder_receive_video_frame_rate_divisor(encoder: *const Encoder) -> u32;
    fn obs_encoder_receive_video_set_cur_pts(encoder: *mut Encoder, pts: i64);
}

struct Live {
    encoder: *mut Encoder,
    frame: *mut VideoData,
    enc_frame: EncoderFrame,
    /// The paired encoder `paired_get` took a strong reference to.
    paired: *mut Encoder,
    /// The group's members, while the core holds its mutex.
    members: Option<EncoderGroup>,
}

impl Live {
    fn group(&self) -> Option<NonNull<c_void>> {
        // SAFETY: the live encoder of the impl below.
        NonNull::new(self.encoder).and_then(|encoder| unsafe { group_of(encoder.cast()) })
    }
}

// SAFETY (every method below): the export's contract: `encoder` is a live,
// connected, non-texture encoder on its video thread and `frame` a valid
// frame of its video output, for the whole call.
impl ReceiveVideo for Live {
    fn profile_start(&mut self) {
        // SAFETY: a profiler scope, paired with `profile_end`.
        unsafe { obs_encoder_receive_video_profile_start() }
    }
    fn timestamp(&mut self) -> u64 {
        // SAFETY: see the impl.
        unsafe { obs_encoder_receive_video_timestamp(self.frame) }
    }
    fn has_group(&mut self) -> bool {
        self.group().is_some()
    }
    fn start_ts(&mut self) -> u64 {
        // SAFETY: see the impl.
        unsafe { obs_encoder_receive_video_start_ts(self.encoder) }
    }
    fn group_lock(&mut self) {
        // SAFETY: see the impl; the core locks only with a group set, which
        // outlives the value, and unlocks it before anything else.
        self.members = self
            .group()
            .map(|group| unsafe { EncoderGroup::lock(group) });
    }
    fn group_start_timestamp(&mut self) -> u64 {
        // SAFETY: see the impl; under the group mutex.
        unsafe { obs_encoder_receive_video_group_start(self.encoder) }
    }
    fn group_unlock(&mut self) {
        self.members = None;
    }
    fn first_received(&mut self) -> bool {
        // SAFETY: see the impl; an atomic load.
        unsafe { obs_encoder_receive_video_first_received(self.encoder) }
    }
    fn paired_count(&mut self) -> usize {
        // SAFETY: see the impl.
        unsafe { obs_encoder_receive_video_paired_count(self.encoder) }
    }
    fn paired_get(&mut self, index: usize) -> Paired {
        // SAFETY: see the impl; the core asks only below the count it just
        // read.
        self.paired = unsafe { obs_encoder_receive_video_paired_get(self.encoder, index) };
        if self.paired.is_null() {
            Paired::Gone
        } else {
            Paired::Alive
        }
    }
    fn paired_first_received(&mut self) -> bool {
        // SAFETY: the strong reference `paired_get` took.
        unsafe { obs_encoder_receive_video_paired_first_received(self.paired) }
    }
    fn paired_first_raw_ts(&mut self) -> u64 {
        // SAFETY: the strong reference `paired_get` took.
        unsafe { obs_encoder_receive_video_paired_first_raw_ts(self.paired) }
    }
    fn paired_release(&mut self) {
        // SAFETY: releases the strong reference `paired_get` took, once.
        unsafe { obs_encoder_receive_video_paired_release(self.paired) };
        self.paired = ptr::null_mut();
    }
    fn pause_check(&mut self, timestamp: u64) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_encoder_receive_video_pause_check(self.encoder, timestamp) }
    }
    fn group_reconfigure(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_receive_video_group_reconfigure(self.encoder) }
    }
    fn frame_planes(&mut self) {
        // SAFETY: see the impl; the encode frame is this frame's.
        unsafe { obs_encoder_receive_video_frame_planes(&raw mut self.enc_frame, self.frame) }
    }
    fn set_start_ts(&mut self, start_ts: u64) {
        // SAFETY: see the impl; the video thread owns start_ts.
        unsafe { obs_encoder_receive_video_set_start_ts(self.encoder, start_ts) }
    }
    fn mark_start_ts_set(&mut self) {
        // SAFETY: see the impl; an atomic store.
        unsafe { obs_encoder_receive_video_mark_start_ts_set(self.encoder) }
    }
    fn cur_pts(&mut self) -> i64 {
        // SAFETY: see the impl.
        unsafe { obs_encoder_receive_video_cur_pts(self.encoder) }
    }
    fn frame_pts(&mut self, pts: i64) {
        // SAFETY: the encode frame is this frame's.
        unsafe { obs_encoder_receive_video_frame_pts(&raw mut self.enc_frame, pts) }
    }
    fn encode(&mut self) -> bool {
        // SAFETY: see the impl; the encode frame is this frame's for the
        // call. The plugin must not unwind.
        unsafe {
            obs_encoder_receive_video_encode(self.encoder, &raw mut self.enc_frame, self.frame)
        }
    }
    fn timebase_num(&mut self) -> u32 {
        // SAFETY: see the impl.
        unsafe { obs_encoder_receive_video_timebase_num(self.encoder) }
    }
    fn frame_rate_divisor(&mut self) -> u32 {
        // SAFETY: see the impl.
        unsafe { obs_encoder_receive_video_frame_rate_divisor(self.encoder) }
    }
    fn set_cur_pts(&mut self, pts: i64) {
        // SAFETY: see the impl; the video thread owns cur_pts.
        unsafe { obs_encoder_receive_video_set_cur_pts(self.encoder, pts) }
    }
    fn profile_end(&mut self) {
        // SAFETY: closes the scope `profile_start` opened.
        unsafe { obs_encoder_receive_video_profile_end() }
    }
}

/// `receive_video()`: the raw-video callback of a non-texture encoder,
/// `param` the encoder.
///
/// # Safety
/// As for the C function: `param` is a live, connected, non-texture encoder,
/// called on its video output's thread, and `frame` a valid frame of that
/// output, for the whole call; no plugin or callback unwinds.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn receive_video(param: *mut c_void, frame: *mut VideoData) {
    core_receive_video(&mut Live {
        encoder: param,
        frame,
        enc_frame: EncoderFrame::default(),
        paired: ptr::null_mut(),
        members: None,
    });
}
