//! What the media thread asks of FFmpeg when it opens its input and when it
//! seeks (`media-playback/open-options.h`, step 3d of #7691): which options
//! and flags `init_avformat()` sets for a path, whether a path is an RTSP
//! input (`mp_media_set_network_timeouts()`), and how `seek_to()` seeks.
//!
//! Plain values: the `av_dict_set*()` calls, the format context,
//! `av_seek_frame()`, the rescales and the logging stay in `media.c.h`.

/// `struct mp_open_options`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OpenOptions {
    /// Set `buffer_size` to the buffering: a buffered network input that is
    /// not RIST.
    pub buffer_size: bool,
    /// `AVFMT_FLAG_NOBUFFER`: no buffering.
    pub no_buffer: bool,
    /// Cap FFmpeg's probe window: an unbuffered network input.
    pub live_probe: bool,
    /// The network timeouts and FFmpeg's interrupt callback: any input that
    /// is not a local file.
    pub network: bool,
}

/// `struct mp_seek_plan`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SeekPlan {
    /// `AVSEEK_FLAG_BACKWARD` to the keyframe at or before the target, in
    /// the stream's time base; else `AVSEEK_FLAG_FRAME`.
    pub backward: bool,
    /// Drop the frames before the target once the seek succeeded.
    pub exact: bool,
}

/// `mp_open_options()`: the options for the input at `path` (`None` for a
/// NULL path).
#[must_use]
pub fn open_options(path: Option<&[u8]>, is_local_file: bool, buffering: i32) -> OpenOptions {
    // The C compares the prefix case-sensitively.
    let is_rist = path.is_some_and(|p| p.starts_with(b"rist"));
    OpenOptions {
        buffer_size: buffering != 0 && !is_local_file && !is_rist,
        no_buffer: buffering == 0,
        live_probe: !is_local_file && buffering == 0,
        network: !is_local_file,
    }
}

/// `mp_open_is_rtsp()`: `rtsp://` or `rtsps://`, in any case.
#[must_use]
pub fn is_rtsp(path: Option<&[u8]>) -> bool {
    let prefixed = |p: &[u8], prefix: &[u8]| {
        p.get(..prefix.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
    };
    path.is_some_and(|p| prefixed(p, b"rtsp://") || prefixed(p, b"rtsps://"))
}

/// `mp_seek_plan()`: `has_duration` is the file's duration being known,
/// `exact` a seek the user asked for, not a restart.
#[must_use]
pub const fn seek_plan(has_duration: bool, exact: bool) -> SeekPlan {
    SeekPlan {
        backward: has_duration,
        exact: exact && has_duration,
    }
}
