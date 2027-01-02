//! Tier 1: the FFmpeg glue's order (`obs_media_playback::media_glue`)
//! against a scripted media that records every step it calls. Each case
//! gives the answers of the steps.

use core::ffi::c_void;

use obs_media_playback::ffi::media_glue::{
    MpInterruptHost, MpMeasureHost, MpPacketHost, MpScaleHost,
};
use obs_media_playback::frame_format::ScaleSrc;
use obs_media_playback::media_glue::{
    AVERROR_EOF, AVERROR_EXIT, InterruptHost, MAX_MEASURE_BYTES, MeasureFacts, MeasureHost,
    MeasurePacket, PacketHost, PacketRead, PacketStreams, ScaleFacts, ScaleHost, check_scaling,
    interrupt, measure_duration, next_packet,
};

/// `AV_NOPTS_VALUE`.
const NO_PTS: i64 = i64::MIN;

/// One step the glue called, with its arguments.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Call {
    PoolTake,
    Alloc,
    Read,
    LogReadFailed(i32),
    PoolPut,
    Streams,
    Packet,
    PushAudio,
    PushVideo,
    ScaleFacts,
    FreeScaler,
    SetDetails(i32, i32),
    KeepColor(i32, i32),
    GetScaler,
    LogNoScaler,
    AllocPicture,
    LogNoPicture,
    KeepSource(ScaleSrc),
    MeasureFacts,
    Open,
    AllocPacket,
    MeasureRead,
    MeasurePacket,
    FrameTicks(i32),
    ToUs(i32, i64),
    Unref,
    Position,
    Close,
    LockMeasured,
    StoreUnlock(i64, i64),
    Now,
    LastPoll,
    Interrupted,
    SetLastPoll(u64),
}

/// A media that answers from its script and records the calls.
#[derive(Clone, Debug)]
pub(crate) struct Script {
    pub pooled: bool,
    pub read_ret: i32,
    pub streams: PacketStreams,
    pub packet: PacketRead,
    pub scale: ScaleFacts,
    pub scaler_built: bool,
    pub picture_allocated: bool,
    pub measure: MeasureFacts,
    pub opened: bool,
    pub packet_allocated: bool,
    /// The packets the measurement reads, in order; the read fails after.
    pub packets: Vec<MeasurePacket>,
    /// The bytes each packet adds to the read position.
    pub packet_bytes: i64,
    pub frame_ticks: i64,
    pub measured: i64,
    pub now: u64,
    pub last_poll: u64,
    pub interrupted: bool,
    pub read_count: usize,
    pub log: Vec<Call>,
}

impl Default for Script {
    fn default() -> Self {
        Self {
            pooled: true,
            read_ret: 0,
            streams: PacketStreams {
                has_audio: true,
                audio_index: 1,
                has_video: true,
                video_index: 0,
            },
            packet: PacketRead {
                stream_index: 0,
                size: 100,
            },
            scale: ScaleFacts::default(),
            scaler_built: true,
            picture_allocated: true,
            measure: MeasureFacts {
                video_index: 0,
                audio_index: 1,
                rate_num: 30,
                rate_den: 1,
                start_time: 0,
            },
            opened: true,
            packet_allocated: true,
            packets: Vec::new(),
            packet_bytes: 1000,
            frame_ticks: 3000,
            measured: 0,
            now: 0,
            last_poll: 0,
            interrupted: false,
            read_count: 0,
            log: Vec::new(),
        }
    }
}

impl PacketHost for Script {
    fn pool_take(&mut self) -> bool {
        self.log.push(Call::PoolTake);
        self.pooled
    }
    fn alloc(&mut self) {
        self.log.push(Call::Alloc);
    }
    fn read(&mut self) -> i32 {
        self.log.push(Call::Read);
        self.read_ret
    }
    fn log_read_failed(&mut self, err: i32) {
        self.log.push(Call::LogReadFailed(err));
    }
    fn pool_put(&mut self) {
        self.log.push(Call::PoolPut);
    }
    fn streams(&mut self) -> PacketStreams {
        self.log.push(Call::Streams);
        self.streams
    }
    fn packet(&mut self) -> PacketRead {
        self.log.push(Call::Packet);
        self.packet
    }
    fn push_audio(&mut self) {
        self.log.push(Call::PushAudio);
    }
    fn push_video(&mut self) {
        self.log.push(Call::PushVideo);
    }
}

impl ScaleHost for Script {
    fn facts(&mut self) -> ScaleFacts {
        self.log.push(Call::ScaleFacts);
        self.scale
    }
    fn free_scaler(&mut self) {
        self.log.push(Call::FreeScaler);
    }
    fn set_details(&mut self, space: i32, range: i32) {
        self.log.push(Call::SetDetails(space, range));
    }
    fn keep_color(&mut self, space: i32, range: i32) {
        self.log.push(Call::KeepColor(space, range));
    }
    fn get_scaler(&mut self) -> bool {
        self.log.push(Call::GetScaler);
        self.scaler_built
    }
    fn log_no_scaler(&mut self) {
        self.log.push(Call::LogNoScaler);
    }
    fn alloc_picture(&mut self) -> bool {
        self.log.push(Call::AllocPicture);
        self.picture_allocated
    }
    fn log_no_picture(&mut self) {
        self.log.push(Call::LogNoPicture);
    }
    fn keep_source(&mut self, src: &ScaleSrc) {
        self.log.push(Call::KeepSource(*src));
    }
}

impl MeasureHost for Script {
    fn facts(&mut self) -> MeasureFacts {
        self.log.push(Call::MeasureFacts);
        self.measure
    }
    fn open(&mut self) -> bool {
        self.log.push(Call::Open);
        self.opened
    }
    fn alloc_packet(&mut self) -> bool {
        self.log.push(Call::AllocPacket);
        self.packet_allocated
    }
    fn read(&mut self) -> bool {
        self.log.push(Call::MeasureRead);
        if self.read_count < self.packets.len() {
            self.read_count += 1;
            true
        } else {
            false
        }
    }
    fn packet(&mut self) -> MeasurePacket {
        self.log.push(Call::MeasurePacket);
        self.packets[self.read_count - 1]
    }
    fn frame_ticks(&mut self, index: i32) -> i64 {
        self.log.push(Call::FrameTicks(index));
        self.frame_ticks
    }
    fn to_us(&mut self, index: i32, ts: i64) -> i64 {
        self.log.push(Call::ToUs(index, ts));
        // A time base of 1/10 s for stream 0, 1/1000 s for the others.
        ts.wrapping_mul(if index == 0 { 100_000 } else { 1000 })
    }
    fn unref(&mut self) {
        self.log.push(Call::Unref);
    }
    fn position(&mut self) -> i64 {
        self.log.push(Call::Position);
        i64::try_from(self.read_count)
            .unwrap_or(i64::MAX)
            .wrapping_mul(self.packet_bytes)
    }
    fn close(&mut self) {
        self.log.push(Call::Close);
    }
    fn lock_measured(&mut self) -> i64 {
        self.log.push(Call::LockMeasured);
        self.measured
    }
    fn store_unlock(&mut self, duration: i64, frames: i64) {
        self.log.push(Call::StoreUnlock(duration, frames));
    }
}

impl InterruptHost for Script {
    fn now(&mut self) -> u64 {
        self.log.push(Call::Now);
        self.now
    }
    fn last_poll(&mut self) -> u64 {
        self.log.push(Call::LastPoll);
        self.last_poll
    }
    fn interrupted(&mut self) -> bool {
        self.log.push(Call::Interrupted);
        self.interrupted
    }
    fn set_last_poll(&mut self, ts: u64) {
        self.log.push(Call::SetLastPoll(ts));
    }
}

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

trampolines! { PacketHost:
    p_pool_take => pool_take() -> bool;
    p_alloc => alloc();
    p_read => read() -> i32;
    p_log_read_failed => log_read_failed(err: i32);
    p_pool_put => pool_put();
    p_streams => streams() -> PacketStreams;
    p_packet => packet() -> PacketRead;
    p_push_audio => push_audio();
    p_push_video => push_video();
}

trampolines! { ScaleHost:
    s_facts => facts() -> ScaleFacts;
    s_free_scaler => free_scaler();
    s_set_details => set_details(space: i32, range: i32);
    s_keep_color => keep_color(space: i32, range: i32);
    s_get_scaler => get_scaler() -> bool;
    s_log_no_scaler => log_no_scaler();
    s_alloc_picture => alloc_picture() -> bool;
    s_log_no_picture => log_no_picture();
}

unsafe extern "C" fn s_keep_source(o: *mut c_void, src: *const ScaleSrc) {
    // SAFETY: the table's opaque is the script; src points to the frame the
    // glue keeps, alive during the call.
    unsafe { script(o).keep_source(&*src) };
}

trampolines! { MeasureHost:
    m_facts => facts() -> MeasureFacts;
    m_open => open() -> bool;
    m_alloc_packet => alloc_packet() -> bool;
    m_read => read() -> bool;
    m_packet => packet() -> MeasurePacket;
    m_frame_ticks => frame_ticks(index: i32) -> i64;
    m_to_us => to_us(index: i32, ts: i64) -> i64;
    m_unref => unref();
    m_position => position() -> i64;
    m_close => close();
    m_lock_measured => lock_measured() -> i64;
    m_store_unlock => store_unlock(duration: i64, frames: i64);
}

trampolines! { InterruptHost:
    i_now => now() -> u64;
    i_last_poll => last_poll() -> u64;
    i_interrupted => interrupted() -> bool;
    i_set_last_poll => set_last_poll(ts: u64);
}

/// The C table of `script`, as `media.c.h` builds it.
pub(crate) fn packet_table(script: &mut Script) -> MpPacketHost {
    MpPacketHost {
        opaque: (&raw mut *script).cast(),
        pool_take: p_pool_take,
        alloc: p_alloc,
        read: p_read,
        log_read_failed: p_log_read_failed,
        pool_put: p_pool_put,
        streams: p_streams,
        packet: p_packet,
        push_audio: p_push_audio,
        push_video: p_push_video,
    }
}

/// The C table of `script`, as `media.c.h` builds it.
pub(crate) fn scale_table(script: &mut Script) -> MpScaleHost {
    MpScaleHost {
        opaque: (&raw mut *script).cast(),
        facts: s_facts,
        free_scaler: s_free_scaler,
        set_details: s_set_details,
        keep_color: s_keep_color,
        get_scaler: s_get_scaler,
        log_no_scaler: s_log_no_scaler,
        alloc_picture: s_alloc_picture,
        log_no_picture: s_log_no_picture,
        keep_source: s_keep_source,
    }
}

/// The C table of `script`, as `media.c.h` builds it.
pub(crate) fn measure_table(script: &mut Script) -> MpMeasureHost {
    MpMeasureHost {
        opaque: (&raw mut *script).cast(),
        facts: m_facts,
        open: m_open,
        alloc_packet: m_alloc_packet,
        read: m_read,
        packet: m_packet,
        frame_ticks: m_frame_ticks,
        to_us: m_to_us,
        unref: m_unref,
        position: m_position,
        close: m_close,
        lock_measured: m_lock_measured,
        store_unlock: m_store_unlock,
    }
}

/// The C table of `script`, as `media.c.h` builds it.
pub(crate) fn interrupt_table(script: &mut Script) -> MpInterruptHost {
    MpInterruptHost {
        opaque: (&raw mut *script).cast(),
        now: i_now,
        last_poll: i_last_poll,
        interrupted: i_interrupted,
        set_last_poll: i_set_last_poll,
    }
}

fn read_packet(script: Script) -> (i32, Vec<Call>) {
    let mut script = script;
    let ret = next_packet(&mut script);
    (ret, script.log)
}

#[test]
fn a_pooled_packet_is_reused_and_a_video_packet_goes_to_the_video_decoder() {
    let (ret, log) = read_packet(Script::default());
    assert_eq!(ret, 0);
    assert_eq!(
        log,
        [
            Call::PoolTake,
            Call::Read,
            Call::Streams,
            Call::Packet,
            Call::PushVideo
        ]
    );
}

#[test]
fn an_empty_pool_allocates_and_an_audio_packet_goes_to_the_audio_decoder() {
    let mut script = Script {
        pooled: false,
        read_ret: 7,
        ..Script::default()
    };
    script.packet.stream_index = 1;
    let (ret, log) = read_packet(script);
    assert_eq!(ret, 7);
    assert_eq!(
        log,
        [
            Call::PoolTake,
            Call::Alloc,
            Call::Read,
            Call::Streams,
            Call::Packet,
            Call::PushAudio
        ]
    );
}

#[test]
fn the_end_of_the_file_and_a_stop_go_back_to_the_pool_quietly() {
    for err in [AVERROR_EOF, AVERROR_EXIT] {
        let (ret, log) = read_packet(Script {
            read_ret: err,
            ..Script::default()
        });
        assert_eq!(ret, err);
        assert_eq!(log, [Call::PoolTake, Call::Read, Call::PoolPut]);
    }
}

#[test]
fn another_read_failure_logs_and_goes_back_to_the_pool() {
    let (ret, log) = read_packet(Script {
        read_ret: -110,
        ..Script::default()
    });
    assert_eq!(ret, -110);
    assert_eq!(
        log,
        [
            Call::PoolTake,
            Call::Read,
            Call::LogReadFailed(-110),
            Call::PoolPut
        ]
    );
}

#[test]
fn an_unknown_stream_or_an_empty_packet_goes_back_to_the_pool() {
    let mut unknown = Script::default();
    unknown.packet.stream_index = 5;
    let mut empty = Script::default();
    empty.packet.size = 0;
    let mut no_video = Script::default();
    no_video.streams.has_video = false;
    for script in [unknown, empty, no_video] {
        let (_, log) = read_packet(script);
        assert_eq!(log.last(), Some(&Call::PoolPut));
        assert!(!log.contains(&Call::PushVideo));
        assert!(!log.contains(&Call::PushAudio));
    }
}

#[test]
fn a_packet_of_both_streams_goes_to_the_audio_decoder() {
    let mut script = Script::default();
    script.streams.audio_index = 0;
    let (_, log) = read_packet(script);
    assert_eq!(log.last(), Some(&Call::PushAudio));
}

fn frame(format: i32, space: i32, range: i32) -> ScaleSrc {
    ScaleSrc {
        format,
        width: 1920,
        height: 1080,
        space,
        range,
    }
}

fn scaling(scale: ScaleFacts, built: bool, allocated: bool) -> (bool, Vec<Call>) {
    let mut script = Script {
        scale,
        scaler_built: built,
        picture_allocated: allocated,
        ..Script::default()
    };
    let ok = check_scaling(&mut script);
    (ok, script.log)
}

#[test]
fn a_frame_in_the_scale_format_drops_the_scaler() {
    let facts = ScaleFacts {
        scale_format: 0,
        frame: frame(0, 1, 0),
        has_scaler: true,
        scaler: frame(12, 1, 0),
    };
    assert_eq!(
        scaling(facts, true, true),
        (true, vec![Call::ScaleFacts, Call::FreeScaler])
    );
    let none = ScaleFacts {
        has_scaler: false,
        ..facts
    };
    assert_eq!(scaling(none, true, true), (true, vec![Call::ScaleFacts]));
}

#[test]
fn the_same_frame_keeps_the_scaler() {
    let facts = ScaleFacts {
        scale_format: 0,
        frame: frame(12, 1, 0),
        has_scaler: true,
        scaler: frame(12, 1, 0),
    };
    assert_eq!(scaling(facts, true, true), (true, vec![Call::ScaleFacts]));
}

#[test]
fn new_colour_details_go_to_the_scaler() {
    let facts = ScaleFacts {
        scale_format: 0,
        frame: frame(12, 5, 1),
        has_scaler: true,
        scaler: frame(12, 1, 0),
    };
    assert_eq!(
        scaling(facts, true, true),
        (
            true,
            vec![
                Call::ScaleFacts,
                Call::SetDetails(5, 1),
                Call::KeepColor(5, 1)
            ]
        )
    );
}

#[test]
fn a_new_size_rebuilds_the_scaler() {
    let mut scaler = frame(12, 1, 0);
    scaler.width = 1280;
    let facts = ScaleFacts {
        scale_format: 0,
        frame: frame(12, 1, 0),
        has_scaler: true,
        scaler,
    };
    assert_eq!(
        scaling(facts, true, true),
        (
            true,
            vec![
                Call::ScaleFacts,
                Call::FreeScaler,
                Call::GetScaler,
                Call::SetDetails(1, 0),
                Call::AllocPicture,
                Call::KeepSource(frame(12, 1, 0)),
            ]
        )
    );
}

#[test]
fn a_scaler_that_cannot_be_built_fails_with_a_warning() {
    let facts = ScaleFacts {
        scale_format: 0,
        frame: frame(12, 1, 0),
        has_scaler: false,
        scaler: ScaleSrc::default(),
    };
    assert_eq!(
        scaling(facts, false, true),
        (
            false,
            vec![
                Call::ScaleFacts,
                Call::FreeScaler,
                Call::GetScaler,
                Call::LogNoScaler
            ]
        )
    );
    assert_eq!(
        scaling(facts, true, false),
        (
            false,
            vec![
                Call::ScaleFacts,
                Call::FreeScaler,
                Call::GetScaler,
                Call::SetDetails(1, 0),
                Call::AllocPicture,
                Call::LogNoPicture,
                Call::FreeScaler,
            ]
        )
    );
}

fn packet(stream_index: i32, pts: i64, dts: i64, duration: i64) -> MeasurePacket {
    MeasurePacket {
        stream_index,
        nb_streams: 2,
        pts,
        dts,
        duration,
    }
}

fn measure(script: Script) -> Vec<Call> {
    let mut script = script;
    measure_duration(&mut script);
    script.log
}

fn stored(log: &[Call]) -> Option<(i64, i64)> {
    log.iter().find_map(|c| match c {
        Call::StoreUnlock(d, f) => Some((*d, *f)),
        _ => None,
    })
}

#[test]
fn a_file_that_cannot_be_opened_again_keeps_nothing() {
    let log = measure(Script {
        opened: false,
        ..Script::default()
    });
    assert_eq!(log, [Call::MeasureFacts, Call::Open]);
}

#[test]
fn no_packet_closes_and_keeps_the_duration_it_had() {
    let log = measure(Script {
        packet_allocated: false,
        measured: 42,
        ..Script::default()
    });
    assert_eq!(
        log,
        [
            Call::MeasureFacts,
            Call::Open,
            Call::AllocPacket,
            Call::Close,
            Call::LockMeasured,
            Call::StoreUnlock(42, 0)
        ]
    );
}

#[test]
fn the_last_packet_ends_the_duration_and_video_packets_count() {
    let log = measure(Script {
        packets: vec![
            packet(0, 0, 0, 1),
            packet(1, 900, 900, 50),
            // No duration: one frame at the frame rate.
            packet(0, 10, 10, 0),
            // No pts: the dts.
            packet(1, NO_PTS, 1000, 20),
        ],
        ..Script::default()
    });
    assert!(log.contains(&Call::FrameTicks(0)));
    // Stream 0 ends at (10 + 3000) * 100 000 us, past stream 1's 1 020 000.
    assert_eq!(stored(&log), Some((301_000_000, 2)));
}

#[test]
fn without_a_frame_rate_a_video_packet_lasts_its_duration() {
    let mut script = Script {
        packets: vec![packet(0, 10, 10, 0)],
        ..Script::default()
    };
    script.measure.rate_num = 0;
    let log = measure(script);
    assert!(!log.iter().any(|c| matches!(c, Call::FrameTicks(_))));
    assert_eq!(stored(&log), Some((1_000_000, 1)));
}

#[test]
fn packets_without_a_time_another_stream_or_a_stream_past_the_file_do_not_count() {
    let mut past = packet(1, 5, 5, 1);
    past.nb_streams = 1;
    let log = measure(Script {
        packets: vec![packet(1, NO_PTS, NO_PTS, 10), packet(3, 5, 5, 1), past],
        measured: 7,
        ..Script::default()
    });
    assert!(!log.iter().any(|c| matches!(c, Call::ToUs(..))));
    assert_eq!(stored(&log), Some((7, 0)));
    assert_eq!(log.iter().filter(|c| **c == Call::Unref).count(), 3);
}

#[test]
fn the_measurement_stops_past_the_byte_cap() {
    let log = measure(Script {
        packets: vec![packet(0, 0, 0, 1); 5],
        packet_bytes: MAX_MEASURE_BYTES / 2,
        ..Script::default()
    });
    // At 1 and 2 packets the position is at most the cap; 3 is past it.
    assert_eq!(log.iter().filter(|c| **c == Call::MeasureRead).count(), 3);
    assert_eq!(stored(&log).map(|s| s.1), Some(3));
}

#[test]
fn the_start_time_comes_off_the_measured_end() {
    let mut script = Script {
        packets: vec![packet(1, 2000, 2000, 0)],
        ..Script::default()
    };
    script.measure.start_time = 500_000;
    assert_eq!(stored(&measure(script)), Some((1_500_000, 0)));
}

fn poll(now: u64, last_poll: u64, interrupted: bool) -> (bool, Vec<Call>) {
    let mut script = Script {
        now,
        last_poll,
        interrupted,
        ..Script::default()
    };
    let stop = interrupt(&mut script);
    (stop, script.log)
}

#[test]
fn the_stop_is_checked_at_most_every_20_ms() {
    assert_eq!(
        poll(119_000_000, 100_000_000, true),
        (false, vec![Call::Now, Call::LastPoll])
    );
    assert_eq!(
        poll(120_000_000, 100_000_000, true),
        (false, vec![Call::Now, Call::LastPoll])
    );
    assert_eq!(
        poll(121_000_000, 100_000_000, true),
        (
            true,
            vec![
                Call::Now,
                Call::LastPoll,
                Call::Interrupted,
                Call::SetLastPoll(121_000_000)
            ]
        )
    );
    assert!(!poll(121_000_000, 100_000_000, false).0);
}

#[test]
fn a_poll_time_ahead_of_the_clock_wraps_and_checks() {
    // The C subtracts unsigned: a last poll after now wraps to a huge gap.
    let (stop, log) = poll(5, 10, true);
    assert!(stop);
    assert!(log.contains(&Call::Interrupted));
}
