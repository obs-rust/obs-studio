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

/// `mp_frame_pump_prepare()` (`mp_media_prepare_frames()`): reads and
/// decodes until every stream has its next frame or reached its end, drops
/// the frames before an exact seek's target and converts the next video
/// frame before the thread sleeps (#6564). `false` on a read or decoding
/// error.
pub fn prepare<H: FrameHost + ?Sized>(host: &mut H) -> bool {
    let facts = host.facts();
    let seeking_paused = host.seeking_paused();

    while !host.ready() {
        if !host.eof() {
            match host.next_packet() {
                Packet::Read => {}
                // The end of the file during a paused seek stops the reading
                // without ending the media.
                Packet::End if seeking_paused => break,
                Packet::End => host.set_eof(),
                Packet::Error => return false,
            }
        }

        // A preload request can come while the next frames are prepared
        // (a Stinger restarting playback): the frame built last is no
        // longer valid.
        host.clear_frame();

        if facts.has_video {
            if !host.video_ready() {
                host.clear_scaled();
            }
            if !host.decode_video() {
                return false;
            }
        }
        if facts.has_audio && !host.decode_audio() {
            return false;
        }

        if host.seek_exact() {
            if facts.has_video {
                host.drop_video();
            }
            if facts.has_audio {
                host.drop_audio();
            }
        }
    }

    if host.ready() {
        host.clear_seek_exact();
    }

    if facts.has_video && host.video_ready() {
        if !host.check_scaling() {
            return false;
        }
        // Convert before the sleep, so the frame is ready at its deadline
        // (#6564).
        if host.scale_pending() && facts.has_video_cb && (facts.is_local_file || host.keyed()) {
            host.scale();
        }
    }
    true
}

/// `mp_frame_pump_decoded_end()`: the end of what was decoded, in
/// microseconds; the later of the last video frame's and the last audio
/// segment's end, 0 without either.
#[must_use]
pub fn decoded_end(video: End, audio: End) -> i64 {
    let mut end_ns = 0;
    if video.present {
        end_ns = video.timestamp.wrapping_add(video.duration);
    }
    if audio.present {
        end_ns = end_ns.max(audio.timestamp.wrapping_add(audio.duration));
    }
    end_ns / 1000
}

/// `mp_frame_pump_decode_all()` (`mp_cache_decode()`): decodes the whole
/// media from its start, raises the cache's duration to the end of what was
/// decoded (a header's duration can be short or missing, and a Stinger
/// times its transition with it) and frees the media. `false` when a frame
/// failed.
pub fn decode_all<H: DecodeHost + ?Sized>(host: &mut H) -> bool {
    let facts = host.facts();
    host.begin();
    host.reset();

    let mut success = true;
    while !host.eof() {
        if facts.has_video {
            host.next_video();
        }
        if facts.has_audio {
            host.next_audio();
        }
        if !host.prepare() {
            success = false;
            break;
        }
    }

    if success {
        let video = host.last_video();
        let audio = host.last_audio();
        host.raise_duration(decoded_end(video, audio));
    }
    host.free();
    success
}
