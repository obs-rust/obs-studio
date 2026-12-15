//! `receive_audio()` (hidden, #6696) of
//! `libobs/obs-encoder-receive-audio.c.h` over the private adapters of
//! `libobs/obs-encoder-receive-audio-fields.c.h`, which keep the encoder,
//! its deques and output buffers, the paired reference, the pause check,
//! `do_encode()` and the profiler in C. The call's copy of the packet, the
//! buffered audio `start_from_buffer()` takes out of the deques and the
//! encode frame live in this frame as their `#[repr(C)]` mirrors; the
//! adapters fill them. The decisions are the safe core's
//! ([`crate::encoder_receive_audio::receive_audio`]).
use crate::encoder_receive_audio::{
    MAX_AV_PLANES, Paired, ReceiveAudio, Source, receive_audio as core_receive_audio,
};
use core::ffi::c_void;
use core::ptr;
use core::sync::atomic::{AtomicU64, Ordering};

/// `struct obs_encoder`, opaque here.
type Encoder = c_void;

/// `struct audio_data` of `media-io/audio-io.h`.
#[repr(C)]
#[derive(Debug)]
pub struct AudioData {
    /// `data`.
    pub data: [*mut u8; MAX_AV_PLANES],
    /// `frames`.
    pub frames: u32,
    /// `timestamp`.
    pub timestamp: u64,
}

impl Default for AudioData {
    fn default() -> Self {
        Self {
            data: [ptr::null_mut(); MAX_AV_PLANES],
            frames: 0,
            timestamp: 0,
        }
    }
}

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
    fn obs_encoder_receive_audio_profile_start();
    fn obs_encoder_receive_audio_profile_end();
    fn obs_encoder_receive_audio_buffer_profile_start();
    fn obs_encoder_receive_audio_buffer_profile_end();
    fn obs_encoder_receive_audio_copy_packet(audio: *mut AudioData, input: *const AudioData);
    fn obs_encoder_receive_audio_timestamp(audio: *const AudioData) -> u64;
    fn obs_encoder_receive_audio_frames(audio: *const AudioData) -> u32;
    fn obs_encoder_receive_audio_first_received(encoder: *mut Encoder) -> bool;
    fn obs_encoder_receive_audio_set_first_raw_ts(encoder: *mut Encoder, timestamp: u64);
    fn obs_encoder_receive_audio_mark_first_received(encoder: *mut Encoder);
    fn obs_encoder_receive_audio_planes(encoder: *const Encoder) -> usize;
    fn obs_encoder_receive_audio_input_free(encoder: *mut Encoder, plane: usize);
    fn obs_encoder_receive_audio_samplerate(encoder: *const Encoder) -> u32;
    fn obs_encoder_receive_audio_pause_check(
        encoder: *mut Encoder,
        audio: *mut AudioData,
        samplerate: u32,
    ) -> bool;
    fn obs_encoder_receive_audio_blocksize(encoder: *const Encoder) -> usize;
    fn obs_encoder_receive_audio_paired_count(encoder: *const Encoder) -> usize;
    fn obs_encoder_receive_audio_paired_get(encoder: *mut Encoder) -> *mut Encoder;
    fn obs_encoder_receive_audio_paired_start_ts_set(paired: *mut Encoder) -> bool;
    fn obs_encoder_receive_audio_paired_start_ts(paired: *const Encoder) -> *const u64;
    fn obs_encoder_receive_audio_paired_release(paired: *mut Encoder);
    fn obs_encoder_receive_audio_start_ts(encoder: *const Encoder) -> u64;
    fn obs_encoder_receive_audio_set_start_ts(encoder: *mut Encoder, start_ts: u64);
    fn obs_encoder_receive_audio_first_raw_ts(encoder: *const Encoder) -> u64;
    fn obs_encoder_receive_audio_input_size(encoder: *const Encoder) -> usize;
    fn obs_encoder_receive_audio_take_input(
        encoder: *mut Encoder,
        taken: *mut AudioData,
        plane: usize,
    );
    fn obs_encoder_receive_audio_push_back(
        encoder: *mut Encoder,
        data: *const AudioData,
        plane: usize,
        offset_size: usize,
        size: usize,
    );
    fn obs_encoder_receive_audio_free_taken(taken: *mut AudioData, plane: usize);
    fn obs_encoder_receive_audio_framesize_bytes(encoder: *const Encoder) -> usize;
    fn obs_encoder_receive_audio_frame_zero(enc_frame: *mut EncoderFrame);
    fn obs_encoder_receive_audio_pop_front(encoder: *mut Encoder, plane: usize);
    fn obs_encoder_receive_audio_frame_plane(
        enc_frame: *mut EncoderFrame,
        encoder: *const Encoder,
        plane: usize,
    );
    fn obs_encoder_receive_audio_framesize(encoder: *const Encoder) -> usize;
    fn obs_encoder_receive_audio_cur_pts(encoder: *const Encoder) -> i64;
    fn obs_encoder_receive_audio_frame_set(enc_frame: *mut EncoderFrame, frames: u32, pts: i64);
    fn obs_encoder_receive_audio_encode(
        encoder: *mut Encoder,
        enc_frame: *mut EncoderFrame,
    ) -> bool;
    fn obs_encoder_receive_audio_set_cur_pts(encoder: *mut Encoder, pts: i64);
}

struct Live {
    encoder: *mut Encoder,
    input: *const AudioData,
    /// The call's copy of the packet.
    audio: AudioData,
    /// The buffered audio `start_from_buffer()` took out of the deques.
    taken: AudioData,
    enc_frame: EncoderFrame,
    /// The paired encoder `paired_get` took a strong reference to, or NULL.
    paired: *mut Encoder,
}

// SAFETY (every method below): the export's contract: `encoder` is a live,
// connected audio encoder on its audio output's thread and `input` a valid
// packet of that output, for the whole call. Every plane index the core
// passes is below `planes` (or `MAX_AV_PLANES` for the take and free), and
// every push and pop stays within the sizes the C computed.
impl ReceiveAudio for Live {
    fn profile_start(&mut self) {
        // SAFETY: a profiler scope, paired with `profile_end`.
        unsafe { obs_encoder_receive_audio_profile_start() }
    }
    fn copy_packet(&mut self) {
        // SAFETY: see the impl; the copy is this frame's.
        unsafe { obs_encoder_receive_audio_copy_packet(&raw mut self.audio, self.input) }
    }
    fn timestamp(&mut self) -> u64 {
        // SAFETY: the copy is this frame's.
        unsafe { obs_encoder_receive_audio_timestamp(&raw const self.audio) }
    }
    fn frames(&mut self) -> u32 {
        // SAFETY: the copy is this frame's.
        unsafe { obs_encoder_receive_audio_frames(&raw const self.audio) }
    }
    fn first_received(&mut self) -> bool {
        // SAFETY: see the impl; an atomic load.
        unsafe { obs_encoder_receive_audio_first_received(self.encoder) }
    }
    fn set_first_raw_ts(&mut self, timestamp: u64) {
        // SAFETY: see the impl; the audio thread owns first_raw_ts.
        unsafe { obs_encoder_receive_audio_set_first_raw_ts(self.encoder, timestamp) }
    }
    fn mark_first_received(&mut self) {
        // SAFETY: see the impl; an atomic store.
        unsafe { obs_encoder_receive_audio_mark_first_received(self.encoder) }
    }
    fn planes(&mut self) -> usize {
        // SAFETY: see the impl.
        unsafe { obs_encoder_receive_audio_planes(self.encoder) }
    }
    fn input_free(&mut self, plane: usize) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_receive_audio_input_free(self.encoder, plane) }
    }
    fn samplerate(&mut self) -> u32 {
        // SAFETY: see the impl.
        unsafe { obs_encoder_receive_audio_samplerate(self.encoder) }
    }
    fn pause_check(&mut self, samplerate: u32) -> bool {
        // SAFETY: see the impl; the copy is this frame's.
        unsafe {
            obs_encoder_receive_audio_pause_check(self.encoder, &raw mut self.audio, samplerate)
        }
    }
    fn buffer_profile_start(&mut self) {
        // SAFETY: a profiler scope, paired with `buffer_profile_end`.
        unsafe { obs_encoder_receive_audio_buffer_profile_start() }
    }
    fn blocksize(&mut self) -> usize {
        // SAFETY: see the impl.
        unsafe { obs_encoder_receive_audio_blocksize(self.encoder) }
    }
    fn paired_count(&mut self) -> usize {
        // SAFETY: see the impl.
        unsafe { obs_encoder_receive_audio_paired_count(self.encoder) }
    }
    fn paired_get(&mut self) -> Paired {
        // SAFETY: see the impl; the core asks only with a paired encoder.
        self.paired = unsafe { obs_encoder_receive_audio_paired_get(self.encoder) };
        if self.paired.is_null() {
            Paired::None
        } else {
            Paired::Alive
        }
    }
    fn paired_start_ts_set(&mut self) -> bool {
        // SAFETY: the strong reference `paired_get` took.
        unsafe { obs_encoder_receive_audio_paired_start_ts_set(self.paired) }
    }
    fn paired_start_ts(&mut self) -> u64 {
        // Atomic: the paired encoder's shutdown can be storing 0 (#7094).
        // SAFETY: the strong reference `paired_get` took keeps the encoder
        // and its aligned `uint64_t` field alive; the racing store is
        // atomic too.
        unsafe {
            AtomicU64::from_ptr(obs_encoder_receive_audio_paired_start_ts(self.paired).cast_mut())
        }
        .load(Ordering::SeqCst)
    }
    fn paired_release(&mut self) {
        // SAFETY: releases the strong reference `paired_get` took, once;
        // obs_encoder_release(NULL) does nothing.
        unsafe { obs_encoder_receive_audio_paired_release(self.paired) };
        self.paired = ptr::null_mut();
    }
    fn start_ts(&mut self) -> u64 {
        // SAFETY: see the impl.
        unsafe { obs_encoder_receive_audio_start_ts(self.encoder) }
    }
    fn set_start_ts(&mut self, start_ts: u64) {
        // SAFETY: see the impl; the audio thread owns start_ts.
        unsafe { obs_encoder_receive_audio_set_start_ts(self.encoder, start_ts) }
    }
    fn first_raw_ts(&mut self) -> u64 {
        // SAFETY: see the impl.
        unsafe { obs_encoder_receive_audio_first_raw_ts(self.encoder) }
    }
    fn input_size(&mut self) -> usize {
        // SAFETY: see the impl.
        unsafe { obs_encoder_receive_audio_input_size(self.encoder) }
    }
    fn take_input(&mut self, plane: usize) {
        // SAFETY: see the impl; the buffered audio is this frame's.
        unsafe { obs_encoder_receive_audio_take_input(self.encoder, &raw mut self.taken, plane) }
    }
    fn push_back(&mut self, source: Source, plane: usize, offset: usize, size: usize) {
        let data = match source {
            Source::Packet => &raw const self.audio,
            Source::Buffer => &raw const self.taken,
        };
        // SAFETY: see the impl; the plane holds `offset + size` bytes, as
        // the C's sizes say.
        unsafe { obs_encoder_receive_audio_push_back(self.encoder, data, plane, offset, size) }
    }
    fn free_taken(&mut self, plane: usize) {
        // SAFETY: frees what `take_input` took, once (NULL for a plane the
        // deque never allocated).
        unsafe { obs_encoder_receive_audio_free_taken(&raw mut self.taken, plane) }
    }
    fn buffer_profile_end(&mut self) {
        // SAFETY: closes the scope `buffer_profile_start` opened.
        unsafe { obs_encoder_receive_audio_buffer_profile_end() }
    }
    fn framesize_bytes(&mut self) -> usize {
        // SAFETY: see the impl.
        unsafe { obs_encoder_receive_audio_framesize_bytes(self.encoder) }
    }
    fn frame_zero(&mut self) {
        // SAFETY: the encode frame is this frame's.
        unsafe { obs_encoder_receive_audio_frame_zero(&raw mut self.enc_frame) }
    }
    fn pop_front(&mut self, plane: usize) {
        // SAFETY: see the impl; the deque holds a whole frame.
        unsafe { obs_encoder_receive_audio_pop_front(self.encoder, plane) }
    }
    fn frame_plane(&mut self, plane: usize) {
        // SAFETY: see the impl; the encode frame is this frame's.
        unsafe {
            obs_encoder_receive_audio_frame_plane(&raw mut self.enc_frame, self.encoder, plane);
        }
    }
    fn framesize(&mut self) -> usize {
        // SAFETY: see the impl.
        unsafe { obs_encoder_receive_audio_framesize(self.encoder) }
    }
    fn cur_pts(&mut self) -> i64 {
        // SAFETY: see the impl.
        unsafe { obs_encoder_receive_audio_cur_pts(self.encoder) }
    }
    fn frame_set(&mut self, frames: u32, pts: i64) {
        // SAFETY: the encode frame is this frame's.
        unsafe { obs_encoder_receive_audio_frame_set(&raw mut self.enc_frame, frames, pts) }
    }
    fn encode(&mut self) -> bool {
        // SAFETY: see the impl; the encode frame is this frame's for the
        // call. The plugin must not unwind.
        unsafe { obs_encoder_receive_audio_encode(self.encoder, &raw mut self.enc_frame) }
    }
    fn set_cur_pts(&mut self, pts: i64) {
        // SAFETY: see the impl; the audio thread owns cur_pts.
        unsafe { obs_encoder_receive_audio_set_cur_pts(self.encoder, pts) }
    }
    fn profile_end(&mut self) {
        // SAFETY: closes the scope `profile_start` opened.
        unsafe { obs_encoder_receive_audio_profile_end() }
    }
}

/// Runs the synchronous `receive_audio()` core directly on the caller's thread.
///
/// Called both by the dedicated async audio encoder worker thread and as the
/// direct synchronous fallback when no async worker is attached (such as in
/// Tier 3 oracle probes).
///
/// # Safety
/// Same as [`receive_audio`].
pub(crate) unsafe fn receive_audio_sync(encoder: *mut c_void, input: *const AudioData) {
    core_receive_audio(&mut Live {
        encoder,
        input,
        audio: AudioData::default(),
        taken: AudioData::default(),
        enc_frame: EncoderFrame::default(),
        paired: ptr::null_mut(),
    });
}

/// `receive_audio()`: the raw-audio callback of an audio encoder, `param`
/// the encoder; `mix_idx` is not used.
///
/// When an async worker is attached via `add_connection()`, copies the planar
/// audio chunk into the encoder's lock-free SPSC ring and returns immediately
/// on the RT `audio-io` thread. Otherwise falls back to synchronous
/// [`receive_audio_sync`].
///
/// # Safety
/// As for the C function: `param` is a live, connected audio encoder,
/// called on its audio output's thread, and `input` a valid packet of that
/// output (planar float, one plane for each of the encoder's), for the whole
/// call; no plugin unwinds.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn receive_audio(param: *mut c_void, mix_idx: usize, input: *mut AudioData) {
    let _ = mix_idx;
    // SAFETY: `input` is a valid packet for the duration of this callback.
    if unsafe { crate::ffi::audio_encoder_worker::try_enqueue(param, input) } {
        return;
    }
    // SAFETY: fallback synchronous execution under the same safety contract.
    unsafe { receive_audio_sync(param, input) };
}
