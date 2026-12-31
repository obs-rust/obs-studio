//! The FFmpeg glue's order (`media-playback/media-glue.h`, step 6a of
//! #7691): how `mp_media_next_packet()` reads a packet and routes it to a
//! decoder, how `mp_media_check_scaling()` keeps, adjusts, rebuilds or drops
//! the scaler of the video frames, how `mp_media_measure_duration()` reads a
//! whole file to measure its duration, and the throttle of
//! `interrupt_callback()`.
//!
//! Each calls the media only through a host trait ([`PacketHost`],
//! [`ScaleHost`], [`MeasureHost`], [`InterruptHost`]): the FFmpeg and libobs
//! calls, the packet pool, the decoders, the log and the mutex stay in
//! `media.c.h`, which implements them for the hybrid build through C tables
//! (see [`crate::ffi::media_glue`]).

use crate::frame_format::ScaleSrc;

/// `AVERROR_EOF` (`MP_AVERROR_EOF`): the end of the file, not logged.
pub const AVERROR_EOF: i32 = -0x2046_4F45;
/// `AVERROR_EXIT` (`MP_AVERROR_EXIT`): the interrupt callback stopped the
/// read, not logged.
pub const AVERROR_EXIT: i32 = -0x5449_5845;
/// `MP_MAX_MEASURE_BYTES`: above this many bytes read, the measurement
/// stops.
pub const MAX_MEASURE_BYTES: i64 = 1024 * 1024 * 1024;
/// How often the interrupt callback checks for a stop, in nanoseconds.
pub const INTERRUPT_POLL_NS: u64 = 20_000_000;

/// `struct mp_packet_streams`: the media's streams, as [`next_packet`]
/// routes a packet.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PacketStreams {
    pub has_audio: bool,
    /// The audio stream's index, -1 without audio.
    pub audio_index: i32,
    pub has_video: bool,
    /// The video stream's index, -1 without video.
    pub video_index: i32,
}

/// `struct mp_packet_read`: the packet just read.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PacketRead {
    pub stream_index: i32,
    pub size: i32,
}

/// The steps of the media [`next_packet`] calls (`struct mp_packet_host`).
pub trait PacketHost {
    /// Takes the packet to read into from the packet pool; `false` when the
    /// pool is empty.
    fn pool_take(&mut self) -> bool;
    /// `av_packet_alloc()`.
    fn alloc(&mut self);
    /// `av_read_frame()` into the packet: FFmpeg's result, negative on a
    /// failure.
    fn read(&mut self) -> i32;
    fn log_read_failed(&mut self, err: i32);
    /// Unreferences the packet and puts it back in the pool.
    fn pool_put(&mut self);
    fn streams(&mut self) -> PacketStreams;
    fn packet(&mut self) -> PacketRead;
    /// `mp_decode_push_packet()` to the audio decoder.
    fn push_audio(&mut self);
    /// `mp_decode_push_packet()` to the video decoder.
    fn push_video(&mut self);
}

/// `struct mp_scale_facts`: what [`check_scaling`] reads of the media and
/// its video frame.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ScaleFacts {
    /// `closest_format()` of the frame, which the media keeps as its scale
    /// format.
    pub scale_format: i32,
    pub frame: ScaleSrc,
    pub has_scaler: bool,
    /// The frame the scaler was built for, read only when `has_scaler`.
    pub scaler: ScaleSrc,
}

/// The steps of the media [`check_scaling`] calls (`struct mp_scale_host`).
pub trait ScaleHost {
    fn facts(&mut self) -> ScaleFacts;
    /// Frees the scaler and its picture.
    fn free_scaler(&mut self);
    /// `sws_setColorspaceDetails()` with the coefficients of `space`.
    fn set_details(&mut self, space: i32, range: i32);
    /// The scaler now converts with these colour details; the frame is not
    /// converted yet.
    fn keep_color(&mut self, space: i32, range: i32);
    /// `sws_getCachedContext()` for the frame; `false` when there is none.
    fn get_scaler(&mut self) -> bool;
    fn log_no_scaler(&mut self);
    /// `av_image_alloc()` of the scaled picture; `false` when it failed.
    fn alloc_picture(&mut self) -> bool;
    fn log_no_picture(&mut self);
    /// The scaler was built for `src`; the frame is not converted yet.
    fn keep_source(&mut self, src: &ScaleSrc);
}

/// `struct mp_measure_facts`: what [`measure_duration`] reads of the media
/// first.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MeasureFacts {
    /// The video stream's index, -1 without video.
    pub video_index: i32,
    /// The audio stream's index, -1 without audio.
    pub audio_index: i32,
    /// The video stream's average frame rate, 0/1 without video.
    pub rate_num: i32,
    pub rate_den: i32,
    /// The file's start time (microseconds).
    pub start_time: i64,
}

/// `struct mp_measure_packet`: the packet the measurement just read.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MeasurePacket {
    pub stream_index: i32,
    /// The streams of the file opened for the measurement.
    pub nb_streams: i32,
    pub pts: i64,
    pub dts: i64,
    pub duration: i64,
}

/// The steps of the media [`measure_duration`] calls
/// (`struct mp_measure_host`).
pub trait MeasureHost {
    fn facts(&mut self) -> MeasureFacts;
    /// Opens the file again in a context of its own, with the interrupt
    /// callback; `false` when it could not (nothing to close then).
    fn open(&mut self) -> bool;
    /// `av_packet_alloc()`; `false` when it failed.
    fn alloc_packet(&mut self) -> bool;
    /// `av_read_frame()`; `false` at the end or on a failure.
    fn read(&mut self) -> bool;
    fn packet(&mut self) -> MeasurePacket;
    /// One frame at the frame rate, in the time base of stream `index`.
    fn frame_ticks(&mut self, index: i32) -> i64;
    /// `ts` in the time base of stream `index`, in microseconds.
    fn to_us(&mut self, index: i32, ts: i64) -> i64;
    fn unref(&mut self);
    /// `avio_tell()`: the bytes read so far.
    fn position(&mut self) -> i64;
    /// Frees the packet and closes the file.
    fn close(&mut self);
    /// Locks the mutex and gives the measured duration so far.
    fn lock_measured(&mut self) -> i64;
    /// Keeps the measured duration and frame count, then unlocks.
    fn store_unlock(&mut self, duration: i64, frames: i64);
}

/// The steps of the media [`interrupt`] calls (`struct mp_interrupt_host`).
pub trait InterruptHost {
    /// `os_gettime_ns()`.
    fn now(&mut self) -> u64;
    /// When the stop was last checked.
    fn last_poll(&mut self) -> u64;
    /// `mp_control_interrupted()` under the mutex.
    fn interrupted(&mut self) -> bool;
    fn set_last_poll(&mut self, ts: u64);
}

/// `mp_glue_next_packet()` (`mp_media_next_packet()`). Not ported yet.
pub fn next_packet<H: PacketHost + ?Sized>(host: &mut H) -> i32 {
    let _ = host;
    0
}

/// `mp_glue_check_scaling()` (`mp_media_check_scaling()`). Not ported yet.
pub fn check_scaling<H: ScaleHost + ?Sized>(host: &mut H) -> bool {
    let _ = host;
    false
}

/// `mp_glue_measure_duration()` (`mp_media_measure_duration()`). Not
/// ported yet.
pub fn measure_duration<H: MeasureHost + ?Sized>(host: &mut H) {
    let _ = host;
}

/// `mp_glue_interrupt()` (`interrupt_callback()`). Not ported yet.
pub fn interrupt<H: InterruptHost + ?Sized>(host: &mut H) -> bool {
    let _ = host;
    false
}
