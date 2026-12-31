//! The frame pump of the media (`media-playback/frame-pump.h`, step 5d of
//! #7691): the order in which the media thread reads packets and decodes
//! until both streams have their next frame or reached their end
//! (`mp_media_prepare_frames()`), and in which the preload cache decodes the
//! whole media and measures what it decoded (`mp_cache_decode()`).
//!
//! The pump calls the media only through [`FrameHost`] and [`DecodeHost`]:
//! reading a packet, decoding a frame, dropping the frames before an exact
//! seek's target, the scaler and the cache's mutex stay in `media.c.h` and
//! `cache.c.h`, which implement them for the hybrid build through C tables
//! (see [`crate::ffi::frame_pump`]).

/// `enum mp_frame_packet`: what reading the next packet gave.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Packet {
    /// A packet was read (and queued, or dropped when no stream wants it).
    #[default]
    Read,
    /// The end of the file, or the read was aborted.
    End,
    /// The read failed.
    Error,
}

/// `struct mp_frame_facts`: what the pump's choices read of the media, fixed
/// once it is open.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Facts {
    pub has_video: bool,
    pub has_audio: bool,
    pub is_local_file: bool,
    /// A video, preload or seek callback takes the frames.
    pub has_video_cb: bool,
}

/// `struct mp_frame_end`: the last frame of a stream the preload cache
/// decoded.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct End {
    pub present: bool,
    /// In nanoseconds.
    pub timestamp: i64,
    pub duration: i64,
}

/// The steps of the media [`prepare`] calls (`struct mp_frame_host`).
pub trait FrameHost {
    fn facts(&mut self) -> Facts;
    /// A seek while paused is in progress.
    fn seeking_paused(&mut self) -> bool;
    /// Every stream has its next frame or reached its end.
    fn ready(&mut self) -> bool;
    /// The end of the file was read.
    fn eof(&mut self) -> bool;
    fn set_eof(&mut self);
    fn next_packet(&mut self) -> Packet;
    /// The frame built last is no longer valid.
    fn clear_frame(&mut self);
    /// The video stream has its next frame.
    fn video_ready(&mut self) -> bool;
    /// The video frame is not converted yet.
    fn clear_scaled(&mut self);
    /// Decodes the stream's next frame unless it has one; `false` on a
    /// decoding error.
    fn decode_video(&mut self) -> bool;
    fn decode_audio(&mut self) -> bool;
    /// The seek plays from its target, not from the keyframe before it.
    fn seek_exact(&mut self) -> bool;
    /// Drops the stream's next frame when it is before the seek's target.
    fn drop_video(&mut self);
    fn drop_audio(&mut self);
    fn clear_seek_exact(&mut self);
    /// Checks the next video frame against the scaler; `false` when it
    /// could not be built.
    fn check_scaling(&mut self) -> bool;
    /// A scaler exists and the next video frame is not converted yet.
    fn scale_pending(&mut self) -> bool;
    /// The video stream had its first keyframe, or the next frame is one.
    fn keyed(&mut self) -> bool;
    /// Converts the next video frame.
    fn scale(&mut self);
}

/// The steps of the media and the preload cache [`decode_all`] calls
/// (`struct mp_frame_decode_host`).
pub trait DecodeHost {
    fn facts(&mut self) -> Facts;
    /// The media decodes everything, without waiting for the clock.
    fn begin(&mut self);
    /// `mp_media_reset()`.
    fn reset(&mut self);
    /// `mp_media_eof()`.
    fn eof(&mut self) -> bool;
    fn next_video(&mut self);
    fn next_audio(&mut self);
    /// `mp_media_prepare_frames()`.
    fn prepare(&mut self) -> bool;
    fn last_video(&mut self) -> End;
    fn last_audio(&mut self) -> End;
    /// Raises the cache's duration to `decoded` (microseconds) when that is
    /// longer.
    fn raise_duration(&mut self, decoded: i64);
    /// `mp_media_free()`.
    fn free(&mut self);
}

/// `mp_frame_pump_prepare()`; not ported yet (RED).
pub fn prepare<H: FrameHost + ?Sized>(host: &mut H) -> bool {
    let _ = host;
    false
}

/// `mp_frame_pump_decoded_end()`; not ported yet (RED).
#[must_use]
pub fn decoded_end(video: End, audio: End) -> i64 {
    let _ = (video, audio);
    0
}

/// `mp_frame_pump_decode_all()`; not ported yet (RED).
pub fn decode_all<H: DecodeHost + ?Sized>(host: &mut H) -> bool {
    let _ = host;
    false
}
