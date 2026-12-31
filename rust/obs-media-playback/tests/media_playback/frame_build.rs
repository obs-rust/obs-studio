//! Tier 1: the frame build (`obs_media_playback::frame_build`) against a
//! scripted media that records every step the build calls, with what it
//! passed.

use core::ffi::c_void;
use core::ptr;

use obs_media_playback::ffi::frame_build::{MpBuildAudioHost, MpBuildVideoHost};
use obs_media_playback::frame_build::{
    Audio, AudioFacts, AudioFrame, AudioHost, Clock, Fields, MAX_PLANES, Planes, SrcPlanes, Target,
    VideoFacts, VideoFrame, VideoHost, build_audio, build_video, planes,
};
use obs_media_playback::frame_format::{self, av, obs};

/// One step the build called, with its arguments.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Call {
    Facts,
    ClearReady,
    Frame,
    SendAudio(Audio),
    SetOutput(i64, i64),
    ClearScaled,
    LogZeroSize(i32, i32),
    Scale,
    Scaled,
    SetPlanes(Planes, usize),
    SetColor(u32, u32, u32),
    ClearFormat,
    SetFields(Fields),
    IsKeyframe,
    SetKeyed,
    Send(Target),
}

/// What a case gives the audio build: its facts and its frame in one.
#[derive(Clone, Copy, Debug)]
pub(crate) struct AudioInput {
    pub clock: Clock,
    pub frame_ready: bool,
    pub frame_pts: i64,
    pub has_cb: bool,
    pub speed: i32,
    pub data: [*mut u8; MAX_PLANES],
    pub sample_rate: i32,
    pub channels: i32,
    pub format: i32,
    pub nb_samples: i32,
}

impl Default for AudioInput {
    fn default() -> Self {
        let f = AudioFacts::default();
        let fr = AudioFrame::default();
        Self {
            clock: f.clock,
            frame_ready: f.frame_ready,
            frame_pts: f.frame_pts,
            has_cb: f.has_cb,
            speed: f.speed,
            data: fr.data,
            sample_rate: fr.sample_rate,
            channels: fr.channels,
            format: fr.format,
            nb_samples: fr.nb_samples,
        }
    }
}

impl AudioInput {
    fn facts(&self) -> AudioFacts {
        AudioFacts {
            clock: self.clock,
            frame_ready: self.frame_ready,
            frame_pts: self.frame_pts,
            has_cb: self.has_cb,
            speed: self.speed,
        }
    }

    fn frame(&self) -> AudioFrame {
        AudioFrame {
            data: self.data,
            sample_rate: self.sample_rate,
            channels: self.channels,
            format: self.format,
            nb_samples: self.nb_samples,
        }
    }
}

/// What a case gives the video build: its facts and its frame in one.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct VideoInput {
    pub clock: Clock,
    pub frame_ready: bool,
    pub frame_pts: i64,
    pub output_pts: i64,
    pub has_cb: bool,
    pub has_seek_cb: bool,
    pub request_preload: bool,
    pub seek_next_ts: bool,
    pub has_scaler: bool,
    pub is_local_file: bool,
    pub is_linear_alpha: bool,
    pub got_first_keyframe: bool,
    pub force_range: u32,
    pub scale_format: i32,
    pub cur_format: u32,
    pub cur_space: u32,
    pub cur_range: u32,
    pub max_luminance: u16,
    pub planes: SrcPlanes,
    pub width: i32,
    pub height: i32,
    pub colorspace: i32,
    pub color_trc: i32,
    pub color_primaries: i32,
    pub color_range: i32,
}

impl VideoInput {
    fn facts(&self) -> VideoFacts {
        VideoFacts {
            clock: self.clock,
            frame_ready: self.frame_ready,
            frame_pts: self.frame_pts,
            output_pts: self.output_pts,
            has_cb: self.has_cb,
            has_seek_cb: self.has_seek_cb,
            request_preload: self.request_preload,
            seek_next_ts: self.seek_next_ts,
            has_scaler: self.has_scaler,
            is_local_file: self.is_local_file,
            is_linear_alpha: self.is_linear_alpha,
            got_first_keyframe: self.got_first_keyframe,
            force_range: self.force_range,
            scale_format: self.scale_format,
            cur_format: self.cur_format,
            cur_space: self.cur_space,
            cur_range: self.cur_range,
            max_luminance: self.max_luminance,
        }
    }

    fn frame(&self) -> VideoFrame {
        VideoFrame {
            planes: self.planes,
            width: self.width,
            height: self.height,
            colorspace: self.colorspace,
            color_trc: self.color_trc,
            color_primaries: self.color_primaries,
            color_range: self.color_range,
        }
    }
}

/// A media that answers from its script and records the calls.
#[derive(Clone, Debug, Default)]
pub(crate) struct Media {
    pub audio: AudioInput,
    pub video: VideoInput,
    /// What converting the frame gives.
    pub scale_ok: bool,
    pub scaled: SrcPlanes,
    /// What the colour lookup gives.
    pub color_ok: bool,
    pub keyframe: bool,
    pub log: Vec<Call>,
}

impl AudioHost for Media {
    fn facts(&mut self) -> AudioFacts {
        self.log.push(Call::Facts);
        self.audio.facts()
    }
    fn clear_ready(&mut self) {
        self.log.push(Call::ClearReady);
    }
    fn frame(&mut self) -> AudioFrame {
        self.log.push(Call::Frame);
        self.audio.frame()
    }
    fn send(&mut self, audio: &Audio) {
        self.log.push(Call::SendAudio(*audio));
    }
}

impl VideoHost for Media {
    fn facts(&mut self) -> VideoFacts {
        self.log.push(Call::Facts);
        self.video.facts()
    }
    fn clear_ready(&mut self) {
        self.log.push(Call::ClearReady);
    }
    fn frame(&mut self) -> VideoFrame {
        self.log.push(Call::Frame);
        self.video.frame()
    }
    fn set_output(&mut self, interval: i64, pts: i64) {
        self.log.push(Call::SetOutput(interval, pts));
    }
    fn clear_scaled(&mut self) {
        self.log.push(Call::ClearScaled);
    }
    fn log_zero_size(&mut self, width: i32, height: i32) {
        self.log.push(Call::LogZeroSize(width, height));
    }
    fn scale(&mut self) -> bool {
        self.log.push(Call::Scale);
        self.scale_ok
    }
    fn scaled(&mut self) -> SrcPlanes {
        self.log.push(Call::Scaled);
        self.scaled
    }
    fn set_planes(&mut self, planes: &Planes, count: usize) {
        // Only the planes the frame takes count.
        let mut p = *planes;
        for i in count..MAX_PLANES {
            p.data[i] = ptr::null_mut();
            p.linesize[i] = 0;
        }
        self.log.push(Call::SetPlanes(p, count));
    }
    fn set_color(&mut self, format: u32, space: u32, range: u32) -> bool {
        self.log.push(Call::SetColor(format, space, range));
        self.color_ok
    }
    fn clear_format(&mut self) {
        self.log.push(Call::ClearFormat);
    }
    fn set_fields(&mut self, fields: &Fields) {
        self.log.push(Call::SetFields(*fields));
    }
    fn is_keyframe(&mut self) -> bool {
        self.log.push(Call::IsKeyframe);
        self.keyframe
    }
    fn set_keyed(&mut self) {
        self.log.push(Call::SetKeyed);
    }
    fn send(&mut self, target: Target) {
        self.log.push(Call::Send(target));
    }
}

/// The media behind `opaque`.
///
/// # Safety
///
/// `o` is the `&mut Media` the table was given, alive and used by no one
/// else during the call.
unsafe fn media<'a>(o: *mut c_void) -> &'a mut Media {
    // SAFETY: the caller's contract.
    unsafe { &mut *o.cast::<Media>() }
}

// SAFETY (every trampoline): the table's opaque is the media; pointer
// arguments point to a value alive for the call.
unsafe extern "C" fn a_facts(o: *mut c_void) -> AudioFacts {
    AudioHost::facts(unsafe { media(o) })
}
unsafe extern "C" fn a_clear_ready(o: *mut c_void) {
    AudioHost::clear_ready(unsafe { media(o) });
}
unsafe extern "C" fn a_frame(o: *mut c_void) -> AudioFrame {
    AudioHost::frame(unsafe { media(o) })
}
unsafe extern "C" fn a_send(o: *mut c_void, audio: *const Audio) {
    AudioHost::send(unsafe { media(o) }, unsafe { &*audio });
}
unsafe extern "C" fn v_facts(o: *mut c_void) -> VideoFacts {
    VideoHost::facts(unsafe { media(o) })
}
unsafe extern "C" fn v_clear_ready(o: *mut c_void) {
    VideoHost::clear_ready(unsafe { media(o) });
}
unsafe extern "C" fn v_frame(o: *mut c_void) -> VideoFrame {
    VideoHost::frame(unsafe { media(o) })
}
unsafe extern "C" fn v_set_output(o: *mut c_void, interval: i64, pts: i64) {
    unsafe { media(o) }.set_output(interval, pts);
}
unsafe extern "C" fn v_clear_scaled(o: *mut c_void) {
    unsafe { media(o) }.clear_scaled();
}
unsafe extern "C" fn v_log_zero_size(o: *mut c_void, width: i32, height: i32) {
    unsafe { media(o) }.log_zero_size(width, height);
}
unsafe extern "C" fn v_scale(o: *mut c_void) -> bool {
    unsafe { media(o) }.scale()
}
unsafe extern "C" fn v_scaled(o: *mut c_void) -> SrcPlanes {
    unsafe { media(o) }.scaled()
}
unsafe extern "C" fn v_set_planes(o: *mut c_void, planes: *const Planes, count: usize) {
    unsafe { media(o) }.set_planes(unsafe { &*planes }, count);
}
unsafe extern "C" fn v_set_color(o: *mut c_void, format: u32, space: u32, range: u32) -> bool {
    unsafe { media(o) }.set_color(format, space, range)
}
unsafe extern "C" fn v_clear_format(o: *mut c_void) {
    unsafe { media(o) }.clear_format();
}
unsafe extern "C" fn v_set_fields(o: *mut c_void, fields: *const Fields) {
    unsafe { media(o) }.set_fields(unsafe { &*fields });
}
unsafe extern "C" fn v_is_keyframe(o: *mut c_void) -> bool {
    unsafe { media(o) }.is_keyframe()
}
unsafe extern "C" fn v_set_keyed(o: *mut c_void) {
    unsafe { media(o) }.set_keyed();
}
unsafe extern "C" fn v_send(o: *mut c_void, target: Target) {
    VideoHost::send(unsafe { media(o) }, target);
}

/// `media` as the audio table `media.c.h` builds; valid while `media` is.
pub(crate) fn audio_table(media: &mut Media) -> MpBuildAudioHost {
    MpBuildAudioHost {
        opaque: ptr::from_mut(media).cast(),
        facts: a_facts,
        clear_ready: a_clear_ready,
        frame: a_frame,
        send: a_send,
    }
}

/// `media` as the video table `media.c.h` builds; valid while `media` is.
pub(crate) fn video_table(media: &mut Media) -> MpBuildVideoHost {
    MpBuildVideoHost {
        opaque: ptr::from_mut(media).cast(),
        facts: v_facts,
        clear_ready: v_clear_ready,
        frame: v_frame,
        set_output: v_set_output,
        clear_scaled: v_clear_scaled,
        log_zero_size: v_log_zero_size,
        scale: v_scale,
        scaled: v_scaled,
        set_planes: v_set_planes,
        set_color: v_set_color,
        clear_format: v_clear_format,
        set_fields: v_set_fields,
        is_keyframe: v_is_keyframe,
        set_keyed: v_set_keyed,
        send: v_send,
    }
}

/// A fake plane address: the build only moves it, never reads it.
pub(crate) fn addr(n: usize) -> *mut u8 {
    ptr::without_provenance_mut(n)
}

/// A clock that plays the frame at pts 1000.
const CLOCK: Clock = Clock {
    full_decode: false,
    next_pts_ns: 1000,
    base_ts: 50,
    start_ts: 10,
    play_sys_ts: 7,
    base_sys_ts: 2,
};

/// The timestamp the frame at pts 1000 is sent with (CLOCK).
const TS: u64 = 50 + 1000 - 10 + 7 - 2;

fn stereo() -> AudioInput {
    let mut data = [ptr::null_mut(); MAX_PLANES];
    data[0] = addr(0x1000);
    data[1] = addr(0x2000);
    AudioInput {
        clock: CLOCK,
        frame_ready: true,
        frame_pts: 1000,
        has_cb: true,
        speed: 100,
        data,
        sample_rate: 48_000,
        channels: 2,
        format: av::SAMPLE_FMT_FLTP,
        nb_samples: 1024,
    }
}

/// A local 1280x720 I420 frame, ready and due, with a video callback.
fn i420() -> VideoInput {
    let mut planes = SrcPlanes::default();
    planes.data[..3].copy_from_slice(&[addr(0x10_0000), addr(0x20_0000), addr(0x30_0000)]);
    planes.linesize[..3].copy_from_slice(&[1280, 640, 640]);
    VideoInput {
        clock: CLOCK,
        frame_ready: true,
        frame_pts: 1000,
        output_pts: 960,
        has_cb: true,
        is_local_file: true,
        scale_format: av::PIX_FMT_YUV420P,
        cur_format: obs::VIDEO_FORMAT_I420,
        cur_space: obs::VIDEO_CS_709,
        cur_range: obs::VIDEO_RANGE_DEFAULT,
        max_luminance: 0,
        planes,
        width: 1280,
        height: 720,
        colorspace: av::COL_SPC_BT709,
        color_trc: 1,
        color_primaries: 1,
        color_range: 1,
        ..VideoInput::default()
    }
}

fn audio(media: Media) -> Vec<Call> {
    let mut m = media;
    build_audio(&mut m);
    m.log
}

fn video(media: Media, preload: bool) -> Vec<Call> {
    let mut m = media;
    build_video(&mut m, preload);
    m.log
}

fn sent_planes(f: &VideoInput) -> Planes {
    let mut p = Planes::default();
    for i in 0..MAX_PLANES {
        p.data[i] = f.planes.data[i];
        p.linesize[i] = f.planes.linesize[i].unsigned_abs();
    }
    p
}

fn fields(f: &VideoInput) -> Fields {
    Fields {
        timestamp: TS,
        width: 1280,
        height: 720,
        max_luminance: f.max_luminance,
        flip: false,
        linear_alpha: f.is_linear_alpha,
        trc: frame_format::trc(f.color_trc),
    }
}

#[test]
fn a_due_audio_frame_is_sent_in_the_obs_format() {
    let log = audio(Media {
        audio: stereo(),
        ..Media::default()
    });
    let f = stereo();
    assert_eq!(
        log,
        [
            Call::Facts,
            Call::ClearReady,
            Call::Frame,
            Call::SendAudio(Audio {
                data: f.data,
                frames: 1024,
                speakers: obs::SPEAKERS_STEREO,
                format: obs::AUDIO_FORMAT_FLOAT_PLANAR,
                samples_per_sec: 48_000,
                timestamp: TS,
            }),
        ]
    );
}

#[test]
fn audio_at_half_speed_plays_at_half_the_rate() {
    let mut a = stereo();
    a.speed = 50;
    let log = audio(Media {
        audio: a,
        ..Media::default()
    });
    let Some(Call::SendAudio(sent)) = log.last() else {
        panic!("nothing sent: {log:?}");
    };
    assert_eq!(sent.samples_per_sec, 24_000);
}

#[test]
fn audio_not_due_yet_is_kept() {
    let mut a = stereo();
    a.frame_pts = 2000;
    assert_eq!(
        audio(Media {
            audio: a,
            ..Media::default()
        }),
        [Call::Facts]
    );
}

#[test]
fn audio_without_a_callback_is_taken_and_dropped() {
    let mut a = stereo();
    a.has_cb = false;
    assert_eq!(
        audio(Media {
            audio: a,
            ..Media::default()
        }),
        [Call::Facts, Call::ClearReady]
    );
}

#[test]
fn audio_of_an_unknown_sample_format_is_taken_and_not_sent() {
    let mut a = stereo();
    a.format = 99;
    assert_eq!(
        audio(Media {
            audio: a,
            ..Media::default()
        }),
        [Call::Facts, Call::ClearReady, Call::Frame]
    );
}

#[test]
fn a_full_decode_sends_audio_at_its_decoded_time() {
    let mut a = stereo();
    a.clock.full_decode = true;
    a.frame_pts = 123_456;
    let log = audio(Media {
        audio: a,
        ..Media::default()
    });
    let Some(Call::SendAudio(sent)) = log.last() else {
        panic!("nothing sent: {log:?}");
    };
    assert_eq!(sent.timestamp, 123_456);
}

#[test]
fn a_due_video_frame_is_sent_to_the_video_callback() {
    let f = i420();
    let log = video(
        Media {
            video: f,
            ..Media::default()
        },
        false,
    );
    assert_eq!(
        log,
        [
            Call::Facts,
            Call::ClearReady,
            Call::SetOutput(40, 1000),
            Call::Frame,
            Call::ClearScaled,
            Call::SetPlanes(sent_planes(&f), MAX_PLANES),
            Call::SetFields(fields(&f)),
            Call::Send(Target::Play),
        ]
    );
}

#[test]
fn a_video_frame_not_due_yet_is_kept() {
    let mut f = i420();
    f.frame_ready = false;
    assert_eq!(
        video(
            Media {
                video: f,
                ..Media::default()
            },
            false
        ),
        [Call::Facts]
    );
}

#[test]
fn video_without_a_callback_is_taken_and_its_conversion_dropped() {
    let mut f = i420();
    f.has_cb = false;
    assert_eq!(
        video(
            Media {
                video: f,
                ..Media::default()
            },
            false
        ),
        [
            Call::Facts,
            Call::ClearReady,
            Call::SetOutput(40, 1000),
            Call::ClearScaled
        ]
    );
}

#[test]
fn a_zero_size_frame_is_logged_and_not_sent() {
    let mut f = i420();
    f.height = 0;
    assert_eq!(
        video(
            Media {
                video: f,
                ..Media::default()
            },
            false
        ),
        [
            Call::Facts,
            Call::ClearReady,
            Call::SetOutput(40, 1000),
            Call::Frame,
            Call::ClearScaled,
            Call::LogZeroSize(1280, 0),
        ]
    );
    // A preload keeps the conversion.
    assert_eq!(
        video(
            Media {
                video: f,
                ..Media::default()
            },
            true
        ),
        [Call::Facts, Call::Frame, Call::LogZeroSize(1280, 0)]
    );
}

#[test]
fn a_converted_frame_sends_the_four_scaled_planes() {
    let mut f = i420();
    f.has_scaler = true;
    let mut scaled = SrcPlanes::default();
    scaled.data[0] = addr(0x50_0000);
    scaled.linesize[0] = 5120;
    let log = video(
        Media {
            video: f,
            scale_ok: true,
            scaled,
            ..Media::default()
        },
        false,
    );
    let mut sent = Planes::default();
    sent.data[0] = addr(0x50_0000);
    sent.linesize[0] = 5120;
    assert_eq!(
        log[..8],
        [
            Call::Facts,
            Call::ClearReady,
            Call::SetOutput(40, 1000),
            Call::Frame,
            Call::Scale,
            Call::ClearScaled,
            Call::Scaled,
            Call::SetPlanes(sent, 4),
        ]
    );
    assert_eq!(log.last(), Some(&Call::Send(Target::Play)));
}

#[test]
fn a_failed_conversion_sends_nothing() {
    let mut f = i420();
    f.has_scaler = true;
    assert_eq!(
        video(
            Media {
                video: f,
                ..Media::default()
            },
            false
        ),
        [
            Call::Facts,
            Call::ClearReady,
            Call::SetOutput(40, 1000),
            Call::Frame,
            Call::Scale,
            Call::ClearScaled,
        ]
    );
    // A preload keeps whatever was converted.
    assert_eq!(
        video(
            Media {
                video: f,
                ..Media::default()
            },
            true
        ),
        [Call::Facts, Call::Frame, Call::Scale]
    );
}

#[test]
fn a_bottom_up_frame_is_flipped_and_starts_at_its_top_line() {
    let mut f = i420();
    f.scale_format = av::PIX_FMT_BGRA;
    f.cur_format = obs::VIDEO_FORMAT_BGRA;
    f.planes = SrcPlanes::default();
    f.planes.data[0] = addr(0x100_0000);
    f.planes.linesize[0] = -5120;
    let log = video(
        Media {
            video: f,
            ..Media::default()
        },
        false,
    );
    let mut sent = Planes::default();
    sent.data[0] = addr(0x100_0000 - 5120 * 719);
    sent.linesize[0] = 5120;
    sent.flip = true;
    assert!(log.contains(&Call::SetPlanes(sent, MAX_PLANES)), "{log:?}");
    let Some(Call::SetFields(sent)) = log.iter().find(|c| matches!(c, Call::SetFields(_))) else {
        panic!("no fields: {log:?}");
    };
    assert!(sent.flip);
}

#[test]
fn the_planes_of_a_top_down_frame_are_copied() {
    let f = i420();
    let p = planes(&f.planes, 4, 720);
    assert!(!p.flip);
    assert_eq!(p.data[..4], f.planes.data[..4]);
    assert_eq!(p.linesize[..3], [1280, 640, 640]);
    assert_eq!(p.data[4..], [ptr::null_mut(); 4]);
}

#[test]
fn a_new_format_looks_up_its_colours() {
    let mut f = i420();
    f.cur_format = obs::VIDEO_FORMAT_NONE;
    let log = video(
        Media {
            video: f,
            color_ok: true,
            ..Media::default()
        },
        false,
    );
    assert!(
        log.contains(&Call::SetColor(
            obs::VIDEO_FORMAT_I420,
            obs::VIDEO_CS_709,
            obs::VIDEO_RANGE_DEFAULT
        )),
        "{log:?}"
    );
    assert_eq!(log.last(), Some(&Call::Send(Target::Play)));
}

#[test]
fn a_failed_colour_lookup_sends_nothing_until_the_next_change() {
    let mut f = i420();
    f.color_range = av::COL_RANGE_JPEG;
    let log = video(
        Media {
            video: f,
            color_ok: false,
            ..Media::default()
        },
        false,
    );
    assert_eq!(
        log[log.len() - 2..],
        [
            Call::SetColor(
                obs::VIDEO_FORMAT_I420,
                obs::VIDEO_CS_709,
                obs::VIDEO_RANGE_FULL
            ),
            Call::ClearFormat,
        ]
    );

    // The next frame: the media now has no format, the same colours.
    f.cur_format = obs::VIDEO_FORMAT_NONE;
    f.cur_range = obs::VIDEO_RANGE_FULL;
    let log = video(
        Media {
            video: f,
            color_ok: true,
            ..Media::default()
        },
        false,
    );
    assert_eq!(log.last(), Some(&Call::Send(Target::Play)));
}

#[test]
fn a_format_obs_does_not_take_is_not_sent() {
    let mut f = i420();
    f.scale_format = av::PIX_FMT_NONE;
    f.cur_format = obs::VIDEO_FORMAT_NONE;
    let log = video(
        Media {
            video: f,
            ..Media::default()
        },
        false,
    );
    assert!(matches!(log.last(), Some(Call::SetPlanes(..))), "{log:?}");
}

#[test]
fn network_media_starts_at_its_first_keyframe() {
    let mut f = i420();
    f.is_local_file = false;
    let log = video(
        Media {
            video: f,
            keyframe: false,
            ..Media::default()
        },
        false,
    );
    assert_eq!(log.last(), Some(&Call::IsKeyframe));
    assert!(log.iter().any(|c| matches!(c, Call::SetFields(_))));

    let log = video(
        Media {
            video: f,
            keyframe: true,
            ..Media::default()
        },
        false,
    );
    assert_eq!(
        log[log.len() - 3..],
        [Call::IsKeyframe, Call::SetKeyed, Call::Send(Target::Play)]
    );

    f.got_first_keyframe = true;
    let log = video(
        Media {
            video: f,
            ..Media::default()
        },
        false,
    );
    assert!(!log.contains(&Call::IsKeyframe));
}

#[test]
fn a_preload_goes_to_the_seek_or_the_preload_callback() {
    let mut f = i420();
    // A preload does not wait for the clock.
    f.frame_pts = 1_000_000_000_000;
    let preload = |f: VideoInput| {
        video(
            Media {
                video: f,
                ..Media::default()
            },
            true,
        )
    };

    let log = preload(f);
    assert_eq!(log[0], Call::Facts);
    assert!(!log.contains(&Call::ClearReady));
    assert!(!log.contains(&Call::ClearScaled));
    assert_eq!(log.last(), Some(&Call::Send(Target::Preload)));

    f.seek_next_ts = true;
    f.has_seek_cb = true;
    assert_eq!(preload(f).last(), Some(&Call::Send(Target::Seek)));

    f.has_seek_cb = false;
    f.request_preload = true;
    assert!(matches!(preload(f).last(), Some(Call::SetFields(_))));

    f.frame_ready = false;
    assert_eq!(preload(f), [Call::Facts]);
}

#[test]
fn the_frame_fields_carry_the_frame() {
    let mut f = i420();
    f.max_luminance = 1000;
    f.is_linear_alpha = true;
    f.color_trc = av::COL_TRC_SMPTE2084;
    f.cur_space = obs::VIDEO_CS_2100_PQ;
    let log = video(
        Media {
            video: f,
            color_ok: true,
            ..Media::default()
        },
        false,
    );
    let Some(Call::SetFields(sent)) = log.iter().find(|c| matches!(c, Call::SetFields(_))) else {
        panic!("no fields: {log:?}");
    };
    assert_eq!(
        *sent,
        Fields {
            max_luminance: 1000,
            linear_alpha: true,
            trc: obs::VIDEO_TRC_PQ,
            ..fields(&f)
        }
    );
}

/// Before a frame is due, or with no callback to take it, the decoder may
/// have no frame at all: the build must not read it (the preload cache's
/// full decode crashed in `test_media_cached_empty_stream` when it did).
#[test]
fn the_decoded_frame_is_read_only_once_it_is_taken() {
    let mut late = stereo();
    late.frame_pts = 2000;
    let mut no_cb = stereo();
    no_cb.has_cb = false;
    for a in [late, no_cb] {
        let log = audio(Media {
            audio: a,
            ..Media::default()
        });
        assert!(!log.contains(&Call::Frame), "{log:?}");
    }

    let mut late = i420();
    late.frame_pts = 2000;
    let mut no_cb = i420();
    no_cb.has_cb = false;
    let mut none = i420();
    none.frame_ready = false;
    for (f, preload) in [(late, false), (no_cb, false), (none, true)] {
        let log = video(
            Media {
                video: f,
                ..Media::default()
            },
            preload,
        );
        assert!(!log.contains(&Call::Frame), "{log:?}");
    }
}
