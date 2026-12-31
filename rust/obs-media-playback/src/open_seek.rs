//! The open and the seek of the media (`media-playback/open-seek.h`, step 5f
//! of #7691): the order in which `mp_media_init2()` opens the input, reads
//! its header and opens its decoders, and in which `seek_to()` seeks a local
//! file and flushes the decoders.
//!
//! Both call the media only through [`OpenHost`] and [`SeekHost`]: the
//! FFmpeg calls and their options, the interrupt callback, the decoders'
//! init and flush, the frame build, the log and the mutex stay in
//! `media.c.h`, which implements them for the hybrid build through C tables
//! (see [`crate::ffi::open_seek`]).

use crate::open_options::{OpenOptions, seek_plan};

/// `struct mp_open_facts`: what [`open`] reads of the media first.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OpenFacts {
    /// The media names its input format.
    pub has_format_name: bool,
    /// The media has an FFmpeg option string.
    pub has_ffmpeg_options: bool,
    /// Measure the duration once the header is read.
    pub measure_duration: bool,
    /// `mp_open_options()` of the media's input.
    pub options: OpenOptions,
}

/// The steps of the media [`open`] calls (`struct mp_open_host`).
pub trait OpenHost {
    fn facts(&mut self) -> OpenFacts;
    /// Looks up the named input format; `false` when FFmpeg has none.
    fn find_format(&mut self) -> bool;
    fn log_no_format(&mut self);
    /// Sets `buffer_size` to the buffering in the open options.
    fn set_buffer_size(&mut self);
    /// Parses the FFmpeg option string into the open options: 0, or
    /// FFmpeg's error.
    fn parse_options(&mut self) -> i32;
    fn log_bad_options(&mut self, err: i32);
    /// Allocates the format context the input opens in.
    fn alloc_context(&mut self);
    /// `AVFMT_FLAG_NOBUFFER`.
    fn set_no_buffer(&mut self);
    /// Caps FFmpeg's probe window, keeping explicit options (#6564).
    fn set_live_probe(&mut self);
    /// The network timeouts and the interrupt callback.
    fn set_network(&mut self);
    /// Opens the input with the open options, then frees them: FFmpeg's
    /// result, negative on a failure.
    fn open_input(&mut self) -> i32;
    /// The media is reconnecting (read under the mutex, #2101).
    fn reconnecting(&mut self) -> bool;
    fn log_open_failed(&mut self);
    /// Reads the stream info; `false` when it failed.
    fn find_stream_info(&mut self) -> bool;
    fn log_no_stream_info(&mut self);
    fn close_input(&mut self);
    /// Gives the context and its header facts to the media under the mutex
    /// in one step, and ends the reconnecting (#6496, #6702).
    fn publish(&mut self);
    /// Opens the stream's decoder and keeps whether it has the stream.
    fn init_video(&mut self) -> bool;
    fn init_audio(&mut self) -> bool;
    fn log_no_streams(&mut self);
    /// `mp_media_measure_duration()`.
    fn measure_duration(&mut self);
}

/// `struct mp_seek_facts`: what [`seek`] reads of the media first.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SeekFacts {
    /// The file's duration is known.
    pub has_duration: bool,
    pub is_local_file: bool,
    pub has_video: bool,
    pub has_audio: bool,
    /// The next frame times restart after the seek.
    pub seek_next_ts: bool,
    pub paused: bool,
    /// A preload callback takes the first frame.
    pub has_preload_cb: bool,
}

/// The steps of the media [`seek`] calls (`struct mp_seek_host`).
pub trait SeekHost {
    fn facts(&mut self) -> SeekFacts;
    /// Seeks the demuxer to `pos` (microseconds): `backward` to the keyframe
    /// at or before it, else to the frame. FFmpeg's result, negative on a
    /// failure.
    fn seek_frame(&mut self, pos: i64, backward: bool) -> i32;
    fn log_seek_failed(&mut self, err: i32);
    /// The end of the file read before the seek no longer applies.
    fn clear_eof(&mut self);
    /// Drops the frames before `pos` (microseconds, at the playback speed)
    /// when `exact`.
    fn set_target(&mut self, exact: bool, pos: i64);
    fn flush_video(&mut self);
    /// The video frame is not converted yet.
    fn clear_scaled(&mut self);
    /// `mp_media_prepare_frames()`.
    fn prepare(&mut self) -> bool;
    /// `mp_media_next_video(m, true)`.
    fn preload(&mut self);
    fn flush_audio(&mut self);
}

/// `mp_open_seek_open()` (`mp_media_init2()`): opens the input, reads its
/// header and opens its decoders, then measures the duration when asked
/// for. `false` when the media could not be opened.
pub fn open<H: OpenHost + ?Sized>(host: &mut H) -> bool {
    let facts = host.facts();

    // An unknown format name logs and opens without one.
    if facts.has_format_name && !host.find_format() {
        host.log_no_format();
    }
    if facts.options.buffer_size {
        host.set_buffer_size();
    }
    // A bad option string logs and opens with what parsed.
    if facts.has_ffmpeg_options {
        let err = host.parse_options();
        if err != 0 {
            host.log_bad_options(err);
        }
    }

    // A context of its own: it goes to the media only once the stream info
    // is in (#6496).
    host.alloc_context();
    if facts.options.no_buffer {
        host.set_no_buffer();
    }
    if facts.options.network {
        if facts.options.live_probe {
            host.set_live_probe();
        }
        host.set_network();
    }

    let ret = host.open_input();
    // Read after the open, whatever it gave (#2101).
    let reconnecting = host.reconnecting();
    if ret < 0 {
        // A reconnect retries quietly.
        if !reconnecting {
            host.log_open_failed();
        }
        return false;
    }

    if !host.find_stream_info() {
        host.log_no_stream_info();
        host.close_input();
        return false;
    }

    host.publish();
    let has_video = host.init_video();
    let has_audio = host.init_audio();
    if !has_video && !has_audio {
        host.log_no_streams();
        return false;
    }

    if facts.measure_duration {
        host.measure_duration();
    }
    true
}

/// `mp_open_seek_seek()` (`seek_to()`): seeks a local file to `pos`
/// (microseconds), `exact` (a seek the user asked for, not a restart) from
/// `pos` itself rather than the keyframe before it, flushes the decoders
/// and, after a paused seek, preloads the first frame. A network input is
/// not seeked.
pub fn seek<H: SeekHost + ?Sized>(host: &mut H, pos: i64, exact: bool) {
    let facts = host.facts();
    let plan = seek_plan(facts.has_duration, exact);
    if !facts.is_local_file {
        return;
    }

    let ret = host.seek_frame(pos, plan.backward);
    if ret < 0 {
        host.log_seek_failed(ret);
    }
    // The demuxer reads from the new position: the end of the file reached
    // before (early, by an album cover's single frame) no longer applies.
    host.clear_eof();
    // Only a seek that worked lands where the frames before pos can be
    // dropped.
    host.set_target(plan.exact && ret >= 0, pos);

    if facts.has_video {
        host.flush_video();
        host.clear_scaled();
        if facts.seek_next_ts && facts.paused && facts.has_preload_cb && host.prepare() {
            host.preload();
        }
    }
    if facts.has_audio {
        host.flush_audio();
    }
}
