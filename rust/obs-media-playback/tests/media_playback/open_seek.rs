//! Tier 1: the open and the seek (`obs_media_playback::open_seek`) against a
//! scripted media that records every step they call. Each case gives the
//! answers of the steps; a step without an answer succeeds.

use core::ffi::c_void;

use obs_media_playback::ffi::open_seek::{MpOpenHost, MpSeekHost};
use obs_media_playback::open_options::OpenOptions;
use obs_media_playback::open_seek::{OpenFacts, OpenHost, SeekFacts, SeekHost, open, seek};

/// One step the open or the seek called, with its arguments.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Call {
    Facts,
    FindFormat,
    LogNoFormat,
    SetBufferSize,
    ParseOptions,
    LogBadOptions(i32),
    AllocContext,
    SetNoBuffer,
    SetLiveProbe,
    SetNetwork,
    OpenInput,
    Reconnecting,
    LogOpenFailed,
    FindStreamInfo,
    LogNoStreamInfo,
    CloseInput,
    Publish,
    InitVideo,
    InitAudio,
    LogNoStreams,
    MeasureDuration,
    SeekFrame(i64, bool),
    LogSeekFailed(i32),
    ClearEof,
    SetTarget(bool, i64),
    FlushVideo,
    ClearScaled,
    Prepare,
    Preload,
    FlushAudio,
}

/// A media that answers from its script and records the calls.
#[derive(Clone, Debug)]
pub(crate) struct Script {
    pub open: OpenFacts,
    pub seek: SeekFacts,
    pub format_found: bool,
    pub parse_err: i32,
    pub open_ret: i32,
    pub reconnecting: bool,
    pub stream_info: bool,
    pub has_video: bool,
    pub has_audio: bool,
    pub seek_ret: i32,
    pub prepared: bool,
    pub log: Vec<Call>,
}

impl Default for Script {
    fn default() -> Self {
        Self {
            open: OpenFacts::default(),
            seek: SeekFacts::default(),
            format_found: true,
            parse_err: 0,
            open_ret: 0,
            reconnecting: false,
            stream_info: true,
            has_video: true,
            has_audio: true,
            seek_ret: 0,
            prepared: true,
            log: Vec::new(),
        }
    }
}

impl OpenHost for Script {
    fn facts(&mut self) -> OpenFacts {
        self.log.push(Call::Facts);
        self.open
    }
    fn find_format(&mut self) -> bool {
        self.log.push(Call::FindFormat);
        self.format_found
    }
    fn log_no_format(&mut self) {
        self.log.push(Call::LogNoFormat);
    }
    fn set_buffer_size(&mut self) {
        self.log.push(Call::SetBufferSize);
    }
    fn parse_options(&mut self) -> i32 {
        self.log.push(Call::ParseOptions);
        self.parse_err
    }
    fn log_bad_options(&mut self, err: i32) {
        self.log.push(Call::LogBadOptions(err));
    }
    fn alloc_context(&mut self) {
        self.log.push(Call::AllocContext);
    }
    fn set_no_buffer(&mut self) {
        self.log.push(Call::SetNoBuffer);
    }
    fn set_live_probe(&mut self) {
        self.log.push(Call::SetLiveProbe);
    }
    fn set_network(&mut self) {
        self.log.push(Call::SetNetwork);
    }
    fn open_input(&mut self) -> i32 {
        self.log.push(Call::OpenInput);
        self.open_ret
    }
    fn reconnecting(&mut self) -> bool {
        self.log.push(Call::Reconnecting);
        self.reconnecting
    }
    fn log_open_failed(&mut self) {
        self.log.push(Call::LogOpenFailed);
    }
    fn find_stream_info(&mut self) -> bool {
        self.log.push(Call::FindStreamInfo);
        self.stream_info
    }
    fn log_no_stream_info(&mut self) {
        self.log.push(Call::LogNoStreamInfo);
    }
    fn close_input(&mut self) {
        self.log.push(Call::CloseInput);
    }
    fn publish(&mut self) {
        self.log.push(Call::Publish);
    }
    fn init_video(&mut self) -> bool {
        self.log.push(Call::InitVideo);
        self.has_video
    }
    fn init_audio(&mut self) -> bool {
        self.log.push(Call::InitAudio);
        self.has_audio
    }
    fn log_no_streams(&mut self) {
        self.log.push(Call::LogNoStreams);
    }
    fn measure_duration(&mut self) {
        self.log.push(Call::MeasureDuration);
    }
}

impl SeekHost for Script {
    fn facts(&mut self) -> SeekFacts {
        self.log.push(Call::Facts);
        self.seek
    }
    fn seek_frame(&mut self, pos: i64, backward: bool) -> i32 {
        self.log.push(Call::SeekFrame(pos, backward));
        self.seek_ret
    }
    fn log_seek_failed(&mut self, err: i32) {
        self.log.push(Call::LogSeekFailed(err));
    }
    fn clear_eof(&mut self) {
        self.log.push(Call::ClearEof);
    }
    fn set_target(&mut self, exact: bool, pos: i64) {
        self.log.push(Call::SetTarget(exact, pos));
    }
    fn flush_video(&mut self) {
        self.log.push(Call::FlushVideo);
    }
    fn clear_scaled(&mut self) {
        self.log.push(Call::ClearScaled);
    }
    fn prepare(&mut self) -> bool {
        self.log.push(Call::Prepare);
        self.prepared
    }
    fn preload(&mut self) {
        self.log.push(Call::Preload);
    }
    fn flush_audio(&mut self) {
        self.log.push(Call::FlushAudio);
    }
}

/// The script behind `opaque`.
///
/// # Safety
///
/// `o` is the `&mut Script` the table was given, alive and used by no one
/// else during the call.
unsafe fn script<'a>(o: *mut c_void) -> &'a mut Script {
    // SAFETY: the caller's contract.
    unsafe { &mut *o.cast::<Script>() }
}

macro_rules! trampolines {
    ($tr:ident: $($name:ident => $method:ident($($arg:ident: $ty:ty),*) $(-> $ret:ty)?;)*) => {
        $(
            unsafe extern "C" fn $name(o: *mut c_void $(, $arg: $ty)*) $(-> $ret)? {
                // SAFETY: the table's opaque is the script.
                <Script as $tr>::$method(unsafe { script(o) } $(, $arg)*)
            }
        )*
    };
}

trampolines! { OpenHost:
    o_facts => facts() -> OpenFacts;
    o_find_format => find_format() -> bool;
    o_log_no_format => log_no_format();
    o_set_buffer_size => set_buffer_size();
    o_parse_options => parse_options() -> i32;
    o_log_bad_options => log_bad_options(err: i32);
    o_alloc_context => alloc_context();
    o_set_no_buffer => set_no_buffer();
    o_set_live_probe => set_live_probe();
    o_set_network => set_network();
    o_open_input => open_input() -> i32;
    o_reconnecting => reconnecting() -> bool;
    o_log_open_failed => log_open_failed();
    o_find_stream_info => find_stream_info() -> bool;
    o_log_no_stream_info => log_no_stream_info();
    o_close_input => close_input();
    o_publish => publish();
    o_init_video => init_video() -> bool;
    o_init_audio => init_audio() -> bool;
    o_log_no_streams => log_no_streams();
    o_measure_duration => measure_duration();
}

trampolines! { SeekHost:
    s_facts => facts() -> SeekFacts;
    s_seek_frame => seek_frame(pos: i64, backward: bool) -> i32;
    s_log_seek_failed => log_seek_failed(err: i32);
    s_clear_eof => clear_eof();
    s_set_target => set_target(exact: bool, pos: i64);
    s_flush_video => flush_video();
    s_clear_scaled => clear_scaled();
    s_prepare => prepare() -> bool;
    s_preload => preload();
    s_flush_audio => flush_audio();
}

/// The C table of `script`, as `media.c.h` builds it.
pub(crate) fn open_table(script: &mut Script) -> MpOpenHost {
    MpOpenHost {
        opaque: (&raw mut *script).cast(),
        facts: o_facts,
        find_format: o_find_format,
        log_no_format: o_log_no_format,
        set_buffer_size: o_set_buffer_size,
        parse_options: o_parse_options,
        log_bad_options: o_log_bad_options,
        alloc_context: o_alloc_context,
        set_no_buffer: o_set_no_buffer,
        set_live_probe: o_set_live_probe,
        set_network: o_set_network,
        open_input: o_open_input,
        reconnecting: o_reconnecting,
        log_open_failed: o_log_open_failed,
        find_stream_info: o_find_stream_info,
        log_no_stream_info: o_log_no_stream_info,
        close_input: o_close_input,
        publish: o_publish,
        init_video: o_init_video,
        init_audio: o_init_audio,
        log_no_streams: o_log_no_streams,
        measure_duration: o_measure_duration,
    }
}

/// The C table of `script`, as `media.c.h` builds it.
pub(crate) fn seek_table(script: &mut Script) -> MpSeekHost {
    MpSeekHost {
        opaque: (&raw mut *script).cast(),
        facts: s_facts,
        seek_frame: s_seek_frame,
        log_seek_failed: s_log_seek_failed,
        clear_eof: s_clear_eof,
        set_target: s_set_target,
        flush_video: s_flush_video,
        clear_scaled: s_clear_scaled,
        prepare: s_prepare,
        preload: s_preload,
        flush_audio: s_flush_audio,
    }
}

fn opened(script: &mut Script) -> (bool, Vec<Call>) {
    let ok = open(script);
    (ok, core::mem::take(&mut script.log))
}

fn seeked(script: &mut Script, pos: i64, exact: bool) -> Vec<Call> {
    seek(script, pos, exact);
    core::mem::take(&mut script.log)
}

const LOCAL: OpenOptions = OpenOptions {
    buffer_size: false,
    no_buffer: false,
    live_probe: false,
    network: false,
};

#[test]
fn a_local_file_opens_both_streams() {
    let mut s = Script::default();
    s.open.options = LOCAL;
    let (ok, log) = opened(&mut s);
    assert!(ok);
    assert_eq!(
        log,
        [
            Call::Facts,
            Call::AllocContext,
            Call::OpenInput,
            Call::Reconnecting,
            Call::FindStreamInfo,
            Call::Publish,
            Call::InitVideo,
            Call::InitAudio,
        ]
    );
}

#[test]
fn an_unknown_format_name_logs_and_opens_without_one() {
    let mut s = Script {
        format_found: false,
        ..Script::default()
    };
    s.open.has_format_name = true;
    let (ok, log) = opened(&mut s);
    assert!(ok);
    assert_eq!(
        log[..4],
        [
            Call::Facts,
            Call::FindFormat,
            Call::LogNoFormat,
            Call::AllocContext
        ]
    );
}

#[test]
fn a_found_format_name_logs_nothing() {
    let mut s = Script::default();
    s.open.has_format_name = true;
    let (_, log) = opened(&mut s);
    assert_eq!(
        log[..3],
        [Call::Facts, Call::FindFormat, Call::AllocContext]
    );
}

#[test]
fn bad_ffmpeg_options_log_their_error_and_the_open_goes_on() {
    let mut s = Script {
        parse_err: -22,
        ..Script::default()
    };
    s.open.has_ffmpeg_options = true;
    let (ok, log) = opened(&mut s);
    assert!(ok);
    assert_eq!(
        log[..4],
        [
            Call::Facts,
            Call::ParseOptions,
            Call::LogBadOptions(-22),
            Call::AllocContext
        ]
    );
}

#[test]
fn options_that_parse_log_nothing() {
    let mut s = Script::default();
    s.open.has_ffmpeg_options = true;
    let (_, log) = opened(&mut s);
    assert_eq!(
        log[..3],
        [Call::Facts, Call::ParseOptions, Call::AllocContext]
    );
}

#[test]
fn a_buffered_network_input_sets_its_buffer_before_the_options_parse() {
    let mut s = Script::default();
    s.open.has_ffmpeg_options = true;
    s.open.options = OpenOptions {
        buffer_size: true,
        network: true,
        ..LOCAL
    };
    let (_, log) = opened(&mut s);
    assert_eq!(
        log[..6],
        [
            Call::Facts,
            Call::SetBufferSize,
            Call::ParseOptions,
            Call::AllocContext,
            Call::SetNetwork,
            Call::OpenInput,
        ]
    );
}

#[test]
fn an_unbuffered_live_input_caps_the_probe_before_the_network_setup() {
    let mut s = Script::default();
    s.open.options = OpenOptions {
        no_buffer: true,
        live_probe: true,
        network: true,
        ..LOCAL
    };
    let (_, log) = opened(&mut s);
    assert_eq!(
        log[..6],
        [
            Call::Facts,
            Call::AllocContext,
            Call::SetNoBuffer,
            Call::SetLiveProbe,
            Call::SetNetwork,
            Call::OpenInput,
        ]
    );
}

#[test]
fn the_probe_cap_needs_a_network_input() {
    let mut s = Script::default();
    s.open.options = OpenOptions {
        live_probe: true,
        ..LOCAL
    };
    let (_, log) = opened(&mut s);
    assert!(!log.contains(&Call::SetLiveProbe));
    assert!(!log.contains(&Call::SetNetwork));
}

#[test]
fn a_failed_open_logs_and_fails() {
    let mut s = Script {
        open_ret: -2,
        ..Script::default()
    };
    let (ok, log) = opened(&mut s);
    assert!(!ok);
    assert_eq!(
        log,
        [
            Call::Facts,
            Call::AllocContext,
            Call::OpenInput,
            Call::Reconnecting,
            Call::LogOpenFailed
        ]
    );
}

#[test]
fn a_failed_open_while_reconnecting_stays_quiet() {
    let mut s = Script {
        open_ret: -2,
        reconnecting: true,
        ..Script::default()
    };
    let (ok, log) = opened(&mut s);
    assert!(!ok);
    assert_eq!(
        log,
        [
            Call::Facts,
            Call::AllocContext,
            Call::OpenInput,
            Call::Reconnecting
        ]
    );
}

#[test]
fn the_reconnecting_flag_is_read_after_a_successful_open_too() {
    let mut s = Script {
        reconnecting: true,
        ..Script::default()
    };
    let (ok, log) = opened(&mut s);
    assert!(ok);
    assert_eq!(log[2..4], [Call::OpenInput, Call::Reconnecting]);
}

#[test]
fn missing_stream_info_logs_closes_the_input_and_fails() {
    let mut s = Script {
        stream_info: false,
        ..Script::default()
    };
    s.open.measure_duration = true;
    let (ok, log) = opened(&mut s);
    assert!(!ok);
    assert_eq!(
        log[3..],
        [
            Call::Reconnecting,
            Call::FindStreamInfo,
            Call::LogNoStreamInfo,
            Call::CloseInput
        ]
    );
}

#[test]
fn a_media_without_a_stream_logs_and_fails_after_both_inits() {
    let mut s = Script {
        has_video: false,
        has_audio: false,
        ..Script::default()
    };
    s.open.measure_duration = true;
    let (ok, log) = opened(&mut s);
    assert!(!ok);
    assert_eq!(
        log[4..],
        [
            Call::FindStreamInfo,
            Call::Publish,
            Call::InitVideo,
            Call::InitAudio,
            Call::LogNoStreams
        ]
    );
}

#[test]
fn one_stream_is_enough() {
    for (has_video, has_audio) in [(true, false), (false, true)] {
        let mut s = Script {
            has_video,
            has_audio,
            ..Script::default()
        };
        let (ok, log) = opened(&mut s);
        assert!(ok);
        assert!(!log.contains(&Call::LogNoStreams));
    }
}

#[test]
fn the_duration_is_measured_last_only_when_asked_for() {
    let mut s = Script::default();
    s.open.measure_duration = true;
    let (ok, log) = opened(&mut s);
    assert!(ok);
    assert_eq!(log.last(), Some(&Call::MeasureDuration));

    let mut s = Script::default();
    let (_, log) = opened(&mut s);
    assert!(!log.contains(&Call::MeasureDuration));
}

fn local_seek() -> SeekFacts {
    SeekFacts {
        has_duration: true,
        is_local_file: true,
        has_video: true,
        has_audio: true,
        ..SeekFacts::default()
    }
}

#[test]
fn an_exact_seek_of_a_local_file_goes_back_to_the_keyframe_and_drops_up_to_pos() {
    let mut s = Script {
        seek: local_seek(),
        ..Script::default()
    };
    let log = seeked(&mut s, 1_500_000, true);
    assert_eq!(
        log,
        [
            Call::Facts,
            Call::SeekFrame(1_500_000, true),
            Call::ClearEof,
            Call::SetTarget(true, 1_500_000),
            Call::FlushVideo,
            Call::ClearScaled,
            Call::FlushAudio,
        ]
    );
}

#[test]
fn a_restart_seeks_back_without_dropping() {
    let mut s = Script {
        seek: local_seek(),
        ..Script::default()
    };
    let log = seeked(&mut s, 0, false);
    assert_eq!(
        log[1..4],
        [
            Call::SeekFrame(0, true),
            Call::ClearEof,
            Call::SetTarget(false, 0)
        ]
    );
}

#[test]
fn without_a_duration_the_seek_goes_to_the_frame() {
    let mut s = Script {
        seek: SeekFacts {
            has_duration: false,
            ..local_seek()
        },
        ..Script::default()
    };
    let log = seeked(&mut s, 42, true);
    assert_eq!(log[1], Call::SeekFrame(42, false));
    // The frame seek is not a backward one: nothing to drop.
    assert_eq!(log[3], Call::SetTarget(false, 42));
}

#[test]
fn a_failed_seek_logs_still_clears_the_end_and_drops_nothing() {
    let mut s = Script {
        seek: local_seek(),
        seek_ret: -1,
        ..Script::default()
    };
    let log = seeked(&mut s, 7, true);
    assert_eq!(
        log[1..5],
        [
            Call::SeekFrame(7, true),
            Call::LogSeekFailed(-1),
            Call::ClearEof,
            Call::SetTarget(false, 7),
        ]
    );
    assert!(log.contains(&Call::FlushVideo));
}

#[test]
fn a_network_input_is_not_seeked() {
    let mut s = Script {
        seek: SeekFacts {
            is_local_file: false,
            seek_next_ts: true,
            paused: true,
            has_preload_cb: true,
            ..local_seek()
        },
        ..Script::default()
    };
    assert_eq!(seeked(&mut s, 7, true), [Call::Facts]);
}

#[test]
fn only_the_streams_the_media_has_are_flushed() {
    let mut s = Script {
        seek: SeekFacts {
            has_video: false,
            ..local_seek()
        },
        ..Script::default()
    };
    let log = seeked(&mut s, 0, false);
    assert!(!log.contains(&Call::FlushVideo));
    assert!(!log.contains(&Call::ClearScaled));
    assert_eq!(log.last(), Some(&Call::FlushAudio));

    let mut s = Script {
        seek: SeekFacts {
            has_audio: false,
            ..local_seek()
        },
        ..Script::default()
    };
    let log = seeked(&mut s, 0, false);
    assert!(!log.contains(&Call::FlushAudio));
    assert_eq!(log.last(), Some(&Call::ClearScaled));
}

fn paused_seek() -> SeekFacts {
    SeekFacts {
        seek_next_ts: true,
        paused: true,
        has_preload_cb: true,
        ..local_seek()
    }
}

#[test]
fn a_paused_seek_preloads_the_first_frame_before_the_audio_flush() {
    let mut s = Script {
        seek: paused_seek(),
        ..Script::default()
    };
    let log = seeked(&mut s, 5, true);
    assert_eq!(
        log[4..],
        [
            Call::FlushVideo,
            Call::ClearScaled,
            Call::Prepare,
            Call::Preload,
            Call::FlushAudio,
        ]
    );
}

#[test]
fn no_preload_when_the_frames_could_not_be_prepared() {
    let mut s = Script {
        seek: paused_seek(),
        prepared: false,
        ..Script::default()
    };
    let log = seeked(&mut s, 5, true);
    assert!(log.contains(&Call::Prepare));
    assert!(!log.contains(&Call::Preload));
}

#[test]
fn the_preload_needs_a_restarting_clock_a_pause_and_a_callback() {
    for facts in [
        SeekFacts {
            seek_next_ts: false,
            ..paused_seek()
        },
        SeekFacts {
            paused: false,
            ..paused_seek()
        },
        SeekFacts {
            has_preload_cb: false,
            ..paused_seek()
        },
    ] {
        let mut s = Script {
            seek: facts,
            ..Script::default()
        };
        let log = seeked(&mut s, 5, true);
        assert!(!log.contains(&Call::Prepare), "{facts:?}");
        assert!(!log.contains(&Call::Preload), "{facts:?}");
    }
}

#[test]
fn the_c_tables_call_the_same_steps() {
    let mut s = Script::default();
    s.open.measure_duration = true;
    let table = open_table(&mut s);
    // SAFETY: every pointer is set and `s` outlives the call.
    let ok = unsafe { obs_media_playback::ffi::open_seek::mp_open_seek_open(&raw const table) };
    assert!(ok);
    assert_eq!(s.log.last(), Some(&Call::MeasureDuration));

    let mut s = Script {
        seek: paused_seek(),
        ..Script::default()
    };
    let table = seek_table(&mut s);
    // SAFETY: as above.
    unsafe { obs_media_playback::ffi::open_seek::mp_open_seek_seek(&raw const table, 9, true) };
    assert!(s.log.contains(&Call::Preload));
}
