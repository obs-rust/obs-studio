//! Tier 1: the frame pump (`obs_media_playback::frame_pump`) against a
//! scripted media that records every step the pump calls. Each case gives
//! the answers of the steps in order; a step whose answers ran out gives its
//! default (every stream ready, so the pump stops reading).

use std::collections::VecDeque;

use core::ffi::c_void;

use obs_media_playback::ffi::frame_pump::{MpFrameDecodeHost, MpFrameHost};
use obs_media_playback::frame_pump::{
    DecodeHost, End, Facts, FrameHost, Packet, decode_all, decoded_end, prepare,
};

/// One step the pump called, with its arguments.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Call {
    Facts,
    SeekingPaused,
    Ready,
    Eof,
    SetEof,
    NextPacket,
    ClearFrame,
    VideoReady,
    ClearScaled,
    DecodeVideo,
    DecodeAudio,
    SeekExact,
    DropVideo,
    DropAudio,
    ClearSeekExact,
    CheckScaling,
    ScalePending,
    Keyed,
    Scale,
    Begin,
    Reset,
    NextVideo,
    NextAudio,
    Prepare,
    LastVideo,
    LastAudio,
    RaiseDuration(i64),
    Free,
}

/// A media that answers from its script and records the calls.
#[derive(Clone, Debug, Default)]
pub(crate) struct Script {
    pub facts: Facts,
    pub seeking_paused: bool,
    /// The default is `true`: the pump stops reading.
    pub readies: VecDeque<bool>,
    /// `prepare`'s `eof`; the default is `false`.
    pub eofs: VecDeque<bool>,
    pub packets: VecDeque<Packet>,
    /// The default is `true`.
    pub video_readies: VecDeque<bool>,
    /// The default is `true`.
    pub decodes: VecDeque<bool>,
    pub seek_exacts: VecDeque<bool>,
    /// The default is `true`.
    pub check_scalings: VecDeque<bool>,
    pub scale_pendings: VecDeque<bool>,
    pub keyeds: VecDeque<bool>,
    /// `decode_all`'s `eof`; the default is `true`.
    pub ends: VecDeque<bool>,
    /// The default is `true`.
    pub prepares: VecDeque<bool>,
    pub last_video: End,
    pub last_audio: End,
    pub log: Vec<Call>,
}

fn next(q: &mut VecDeque<bool>, default: bool) -> bool {
    q.pop_front().unwrap_or(default)
}

impl FrameHost for Script {
    fn facts(&mut self) -> Facts {
        self.log.push(Call::Facts);
        self.facts
    }
    fn seeking_paused(&mut self) -> bool {
        self.log.push(Call::SeekingPaused);
        self.seeking_paused
    }
    fn ready(&mut self) -> bool {
        self.log.push(Call::Ready);
        next(&mut self.readies, true)
    }
    fn eof(&mut self) -> bool {
        self.log.push(Call::Eof);
        next(&mut self.eofs, false)
    }
    fn set_eof(&mut self) {
        self.log.push(Call::SetEof);
    }
    fn next_packet(&mut self) -> Packet {
        self.log.push(Call::NextPacket);
        self.packets.pop_front().unwrap_or_default()
    }
    fn clear_frame(&mut self) {
        self.log.push(Call::ClearFrame);
    }
    fn video_ready(&mut self) -> bool {
        self.log.push(Call::VideoReady);
        next(&mut self.video_readies, true)
    }
    fn clear_scaled(&mut self) {
        self.log.push(Call::ClearScaled);
    }
    fn decode_video(&mut self) -> bool {
        self.log.push(Call::DecodeVideo);
        next(&mut self.decodes, true)
    }
    fn decode_audio(&mut self) -> bool {
        self.log.push(Call::DecodeAudio);
        next(&mut self.decodes, true)
    }
    fn seek_exact(&mut self) -> bool {
        self.log.push(Call::SeekExact);
        next(&mut self.seek_exacts, false)
    }
    fn drop_video(&mut self) {
        self.log.push(Call::DropVideo);
    }
    fn drop_audio(&mut self) {
        self.log.push(Call::DropAudio);
    }
    fn clear_seek_exact(&mut self) {
        self.log.push(Call::ClearSeekExact);
    }
    fn check_scaling(&mut self) -> bool {
        self.log.push(Call::CheckScaling);
        next(&mut self.check_scalings, true)
    }
    fn scale_pending(&mut self) -> bool {
        self.log.push(Call::ScalePending);
        next(&mut self.scale_pendings, false)
    }
    fn keyed(&mut self) -> bool {
        self.log.push(Call::Keyed);
        next(&mut self.keyeds, false)
    }
    fn scale(&mut self) {
        self.log.push(Call::Scale);
    }
}

impl DecodeHost for Script {
    fn facts(&mut self) -> Facts {
        self.log.push(Call::Facts);
        self.facts
    }
    fn begin(&mut self) {
        self.log.push(Call::Begin);
    }
    fn reset(&mut self) {
        self.log.push(Call::Reset);
    }
    fn eof(&mut self) -> bool {
        self.log.push(Call::Eof);
        next(&mut self.ends, true)
    }
    fn next_video(&mut self) {
        self.log.push(Call::NextVideo);
    }
    fn next_audio(&mut self) {
        self.log.push(Call::NextAudio);
    }
    fn prepare(&mut self) -> bool {
        self.log.push(Call::Prepare);
        next(&mut self.prepares, true)
    }
    fn last_video(&mut self) -> End {
        self.log.push(Call::LastVideo);
        self.last_video
    }
    fn last_audio(&mut self) -> End {
        self.log.push(Call::LastAudio);
        self.last_audio
    }
    fn raise_duration(&mut self, decoded: i64) {
        self.log.push(Call::RaiseDuration(decoded));
    }
    fn free(&mut self) {
        self.log.push(Call::Free);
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

trampolines! { FrameHost:
    f_facts => facts() -> Facts;
    f_seeking_paused => seeking_paused() -> bool;
    f_ready => ready() -> bool;
    f_eof => eof() -> bool;
    f_set_eof => set_eof();
    f_next_packet => next_packet() -> Packet;
    f_clear_frame => clear_frame();
    f_video_ready => video_ready() -> bool;
    f_clear_scaled => clear_scaled();
    f_decode_video => decode_video() -> bool;
    f_decode_audio => decode_audio() -> bool;
    f_seek_exact => seek_exact() -> bool;
    f_drop_video => drop_video();
    f_drop_audio => drop_audio();
    f_clear_seek_exact => clear_seek_exact();
    f_check_scaling => check_scaling() -> bool;
    f_scale_pending => scale_pending() -> bool;
    f_keyed => keyed() -> bool;
    f_scale => scale();
}

trampolines! { DecodeHost:
    d_facts => facts() -> Facts;
    d_begin => begin();
    d_reset => reset();
    d_eof => eof() -> bool;
    d_next_video => next_video();
    d_next_audio => next_audio();
    d_prepare => prepare() -> bool;
    d_last_video => last_video() -> End;
    d_last_audio => last_audio() -> End;
    d_raise_duration => raise_duration(decoded: i64);
    d_free => free();
}

/// `script` as the C table `media.c.h` builds; valid while `script` is.
pub(crate) fn frame_table(script: &mut Script) -> MpFrameHost {
    MpFrameHost {
        opaque: core::ptr::from_mut(script).cast(),
        facts: f_facts,
        seeking_paused: f_seeking_paused,
        ready: f_ready,
        eof: f_eof,
        set_eof: f_set_eof,
        next_packet: f_next_packet,
        clear_frame: f_clear_frame,
        video_ready: f_video_ready,
        clear_scaled: f_clear_scaled,
        decode_video: f_decode_video,
        decode_audio: f_decode_audio,
        seek_exact: f_seek_exact,
        drop_video: f_drop_video,
        drop_audio: f_drop_audio,
        clear_seek_exact: f_clear_seek_exact,
        check_scaling: f_check_scaling,
        scale_pending: f_scale_pending,
        keyed: f_keyed,
        scale: f_scale,
    }
}

/// `script` as the C table `cache.c.h` builds; valid while `script` is.
pub(crate) fn decode_table(script: &mut Script) -> MpFrameDecodeHost {
    MpFrameDecodeHost {
        opaque: core::ptr::from_mut(script).cast(),
        facts: d_facts,
        begin: d_begin,
        reset: d_reset,
        eof: d_eof,
        next_video: d_next_video,
        next_audio: d_next_audio,
        prepare: d_prepare,
        last_video: d_last_video,
        last_audio: d_last_audio,
        raise_duration: d_raise_duration,
        free: d_free,
    }
}

/// A local file with video and audio and a video callback.
const LOCAL: Facts = Facts {
    has_video: true,
    has_audio: true,
    is_local_file: true,
    has_video_cb: true,
};

/// A network stream with video only and a video callback.
const STREAM: Facts = Facts {
    has_video: true,
    has_audio: false,
    is_local_file: false,
    has_video_cb: true,
};

fn prepared(mut s: Script) -> (bool, Vec<Call>) {
    let ok = prepare(&mut s);
    (ok, s.log)
}

fn decoded(mut s: Script) -> (bool, Vec<Call>) {
    let ok = decode_all(&mut s);
    (ok, s.log)
}

/// One round of reading and decoding both streams of a local file, whose
/// video frame was not ready.
fn round() -> Vec<Call> {
    vec![
        Call::Ready,
        Call::Eof,
        Call::NextPacket,
        Call::ClearFrame,
        Call::VideoReady,
        Call::ClearScaled,
        Call::DecodeVideo,
        Call::DecodeAudio,
        Call::SeekExact,
    ]
}

#[test]
fn ready_frames_need_no_reading() {
    let (ok, log) = prepared(Script {
        facts: Facts {
            has_audio: true,
            ..Facts::default()
        },
        ..Script::default()
    });
    assert!(ok);
    assert_eq!(
        log,
        [
            Call::Facts,
            Call::SeekingPaused,
            Call::Ready,
            Call::Ready,
            Call::ClearSeekExact
        ]
    );
}

#[test]
fn the_pump_reads_and_decodes_until_both_streams_are_ready() {
    let (ok, log) = prepared(Script {
        facts: LOCAL,
        readies: [false, false].into(),
        video_readies: [false, false].into(),
        ..Script::default()
    });
    assert!(ok);
    let mut want = vec![Call::Facts, Call::SeekingPaused];
    want.extend(round());
    want.extend(round());
    want.extend([
        Call::Ready,
        Call::Ready,
        Call::ClearSeekExact,
        Call::VideoReady,
        Call::CheckScaling,
        Call::ScalePending,
    ]);
    assert_eq!(log, want);
}

#[test]
fn a_ready_video_frame_keeps_its_conversion() {
    let (_, log) = prepared(Script {
        facts: LOCAL,
        readies: [false].into(),
        ..Script::default()
    });
    assert!(!log.contains(&Call::ClearScaled));
}

#[test]
fn the_end_of_the_file_ends_the_media() {
    let (ok, log) = prepared(Script {
        facts: LOCAL,
        readies: [false].into(),
        packets: [Packet::End].into(),
        ..Script::default()
    });
    assert!(ok);
    assert_eq!(log[2..5], [Call::Ready, Call::Eof, Call::NextPacket]);
    assert_eq!(log[5], Call::SetEof);
    assert_eq!(log[6], Call::ClearFrame);
}

#[test]
fn after_the_end_the_pump_reads_no_more() {
    let (ok, log) = prepared(Script {
        facts: LOCAL,
        readies: [false].into(),
        eofs: [true].into(),
        ..Script::default()
    });
    assert!(ok);
    assert!(!log.contains(&Call::NextPacket));
    assert!(log.contains(&Call::DecodeVideo));
}

#[test]
fn the_end_of_the_file_during_a_paused_seek_only_stops_the_reading() {
    let (ok, log) = prepared(Script {
        facts: LOCAL,
        seeking_paused: true,
        readies: [false, false].into(),
        packets: [Packet::End].into(),
        ..Script::default()
    });
    assert!(ok);
    assert!(!log.contains(&Call::SetEof));
    assert!(!log.contains(&Call::ClearFrame));
    // the streams are not ready, so the exact seek goes on
    assert_eq!(
        log,
        [
            Call::Facts,
            Call::SeekingPaused,
            Call::Ready,
            Call::Eof,
            Call::NextPacket,
            Call::Ready,
            Call::VideoReady,
            Call::CheckScaling,
            Call::ScalePending,
        ]
    );
}

#[test]
fn a_failed_read_fails_the_frames() {
    let (ok, log) = prepared(Script {
        facts: LOCAL,
        readies: [false].into(),
        packets: [Packet::Error].into(),
        ..Script::default()
    });
    assert!(!ok);
    assert_eq!(log.last(), Some(&Call::NextPacket));
}

#[test]
fn a_failed_decode_fails_the_frames() {
    let (ok, log) = prepared(Script {
        facts: LOCAL,
        readies: [false].into(),
        decodes: [false].into(),
        ..Script::default()
    });
    assert!(!ok);
    assert_eq!(log.last(), Some(&Call::DecodeVideo));

    let (ok, log) = prepared(Script {
        facts: LOCAL,
        readies: [false].into(),
        decodes: [true, false].into(),
        ..Script::default()
    });
    assert!(!ok);
    assert_eq!(log.last(), Some(&Call::DecodeAudio));
}

#[test]
fn an_exact_seek_drops_the_frames_before_its_target() {
    let (ok, log) = prepared(Script {
        facts: LOCAL,
        readies: [false].into(),
        seek_exacts: [true].into(),
        ..Script::default()
    });
    assert!(ok);
    let at = log.iter().position(|c| *c == Call::SeekExact).unwrap();
    assert_eq!(log[at + 1..at + 3], [Call::DropVideo, Call::DropAudio]);

    let (_, log) = prepared(Script {
        facts: Facts {
            has_video: false,
            ..LOCAL
        },
        readies: [false].into(),
        seek_exacts: [true].into(),
        ..Script::default()
    });
    assert!(!log.contains(&Call::DropVideo));
    assert!(log.contains(&Call::DropAudio));
}

#[test]
fn a_local_frame_is_converted_before_the_sleep() {
    let (ok, log) = prepared(Script {
        facts: LOCAL,
        scale_pendings: [true].into(),
        ..Script::default()
    });
    assert!(ok);
    assert_eq!(log[log.len() - 2..], [Call::ScalePending, Call::Scale]);
    assert!(!log.contains(&Call::Keyed));
}

#[test]
fn a_stream_frame_is_converted_only_after_a_keyframe() {
    let (_, log) = prepared(Script {
        facts: STREAM,
        scale_pendings: [true].into(),
        ..Script::default()
    });
    assert_eq!(log[log.len() - 2..], [Call::ScalePending, Call::Keyed]);

    let (_, log) = prepared(Script {
        facts: STREAM,
        scale_pendings: [true].into(),
        keyeds: [true].into(),
        ..Script::default()
    });
    assert_eq!(log[log.len() - 2..], [Call::Keyed, Call::Scale]);
}

#[test]
fn without_a_video_callback_nothing_is_converted() {
    let (_, log) = prepared(Script {
        facts: Facts {
            has_video_cb: false,
            ..LOCAL
        },
        scale_pendings: [true].into(),
        ..Script::default()
    });
    assert_eq!(log.last(), Some(&Call::ScalePending));
}

#[test]
fn a_failed_scaler_fails_the_frames() {
    let (ok, log) = prepared(Script {
        facts: LOCAL,
        check_scalings: [false].into(),
        ..Script::default()
    });
    assert!(!ok);
    assert_eq!(log.last(), Some(&Call::CheckScaling));
}

#[test]
fn a_missing_video_frame_skips_the_scaler() {
    let (ok, log) = prepared(Script {
        facts: LOCAL,
        video_readies: [false].into(),
        ..Script::default()
    });
    assert!(ok);
    assert_eq!(log.last(), Some(&Call::VideoReady));
}

#[test]
fn the_full_decode_measures_what_it_decoded() {
    let (ok, log) = decoded(Script {
        facts: LOCAL,
        ends: [false, false, true].into(),
        last_video: End {
            present: true,
            timestamp: 2_000_000_000,
            duration: 16_666_667,
        },
        last_audio: End {
            present: true,
            timestamp: 2_000_000_000,
            duration: 21_333_333,
        },
        ..Script::default()
    });
    assert!(ok);
    let mut want = vec![Call::Facts, Call::Begin, Call::Reset];
    for _ in 0..2 {
        want.extend([Call::Eof, Call::NextVideo, Call::NextAudio, Call::Prepare]);
    }
    want.extend([
        Call::Eof,
        Call::LastVideo,
        Call::LastAudio,
        Call::RaiseDuration(2_021_333),
        Call::Free,
    ]);
    assert_eq!(log, want);
}

#[test]
fn the_full_decode_skips_a_missing_stream() {
    let (ok, log) = decoded(Script {
        facts: Facts {
            has_audio: false,
            ..LOCAL
        },
        ends: [false, true].into(),
        ..Script::default()
    });
    assert!(ok);
    assert!(!log.contains(&Call::NextAudio));
    assert!(log.contains(&Call::RaiseDuration(0)));
}

#[test]
fn a_failed_frame_ends_the_full_decode_unmeasured() {
    let (ok, log) = decoded(Script {
        facts: LOCAL,
        ends: [false, false].into(),
        prepares: [true, false].into(),
        ..Script::default()
    });
    assert!(!ok);
    assert_eq!(log[log.len() - 2..], [Call::Prepare, Call::Free]);
    assert!(!log.contains(&Call::LastVideo));
}

#[test]
fn the_decoded_end_is_the_later_stream_end() {
    let none = End::default();
    let v = End {
        present: true,
        timestamp: 1_000_000,
        duration: 500_000,
    };
    let a = End {
        present: true,
        timestamp: 1_200_000,
        duration: 100_000,
    };
    assert_eq!(decoded_end(none, none), 0);
    assert_eq!(decoded_end(v, none), 1_500);
    assert_eq!(decoded_end(none, a), 1_300);
    assert_eq!(decoded_end(v, a), 1_500);
    assert_eq!(decoded_end(a, v), 1_500);
    // an end before 0 counts for video only; audio must pass it
    let early = End {
        present: true,
        timestamp: -5_000,
        duration: 1_999,
    };
    assert_eq!(decoded_end(early, none), -3);
    assert_eq!(decoded_end(none, early), 0);
}
