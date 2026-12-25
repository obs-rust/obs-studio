//! Tier 3: the Rust `mp_decode_*` against the original C, both over the same
//! FFmpeg stand-in (`obs_c_oracle::media_decode`). After every call the FFmpeg
//! calls made, the decoder's state and the objects still alive must be equal.
//!
//! Where the port differs on purpose, and what the tests do about it:
//! - `mp_decode_clear_packets` with a packet half used: the C releases one of
//!   its two references and the next packet overwrites the other, which leaks
//!   it. Rust releases both. Counted exactly below.
//! - No memory for the two packets: the C returns true and crashes on the
//!   first packet; Rust warns and returns false. Tier 1 only.
//! - A pushed NULL is ignored, and a flush without an open codec does nothing;
//!   the C crashes. Tested on the Rust side only.
//! - A negative, infinite or huge mastering luminance and an overflowing time
//!   stamp are undefined in the C; Rust saturates and wraps. Not generated.
//! - #7779: a hardware frame whose download to memory fails ends the stream in
//!   the C; Rust skips it and goes on. Excluded below only when a hardware
//!   open succeeds and the script reaches a download that fails.
//! - #7779: an `avcodec_open2` that fails with a device attached fails the
//!   open in the C; Rust tries once more without the device and plays in
//!   software. Excluded below only when a device opens and `open_hw_ret` is
//!   negative.

use core::ffi::{c_int, c_void};
use core::ptr;
use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard, PoisonError};

use obs_c_oracle::media_decode::{
    ERROR_AGAIN, ERROR_EOF, ERROR_INVALID_DATA, MAX_SIDE_DATA, OracleDecodePacket,
    OracleDecodeRational, OracleDecodeScript, OracleDecodeSideData, OracleDecodeState,
    SIDE_DATA_LIGHT_LEVEL, SIDE_DATA_MASTERING, obs_media_decode_of, oracle_decode_frame,
    oracle_decode_live, oracle_decode_log, oracle_decode_log_clear, oracle_decode_media_free,
    oracle_decode_media_new, oracle_decode_media_set_eof, oracle_decode_packet_new,
    oracle_decode_state, oracle_mp_decode_clear_packets, oracle_mp_decode_flush,
    oracle_mp_decode_free, oracle_mp_decode_init, oracle_mp_decode_is_keyframe,
    oracle_mp_decode_next, oracle_mp_decode_push_packet,
};
use obs_media_playback::decode::Status;
use obs_media_playback::ffi::decode as rust;
use proptest::prelude::*;

/// The stand-in's log and counters are global.
fn stand_in() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(PoisonError::into_inner)
}

/// One implementation of `decode.h`.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Side {
    C,
    Rust,
}

#[derive(Debug, Clone)]
enum Op {
    Push(OracleDecodePacket),
    Next,
    Flush,
    Clear,
    AtEnd(bool),
}

/// What one call did.
#[derive(Debug, PartialEq)]
struct Trace {
    returned: bool,
    keyframe: bool,
    log: String,
    state: OracleDecodeState,
}

fn log() -> String {
    let mut log = vec![0u8; 1 << 15];
    // SAFETY: the buffer is as long as told; the caller holds the lock.
    let len = unsafe { oracle_decode_log(log.as_mut_ptr().cast(), log.len()) };
    // SAFETY: the caller holds the lock.
    unsafe { oracle_decode_log_clear() };
    log.truncate(len);
    String::from_utf8(log).unwrap()
}

/// A media and its decoder. The caller holds the [`stand_in`] lock.
struct Player {
    side: Side,
    media: *mut c_void,
    decode: *mut c_void,
}

impl Player {
    fn open(side: Side, script: &OracleDecodeScript, audio: bool, hw: bool) -> (Self, Trace) {
        // SAFETY: a valid script; the caller holds the lock.
        let media = unsafe { oracle_decode_media_new(script) };
        // SAFETY: a valid media.
        let decode = unsafe { obs_media_decode_of(media, audio) };
        let player = Self {
            side,
            media,
            decode,
        };
        // SAFETY: a valid media with a format context; this is the only
        // thread that uses it.
        let returned = unsafe {
            match side {
                Side::C => oracle_mp_decode_init(media, c_int::from(audio), hw),
                Side::Rust => rust::mp_decode_init(media, c_int::from(audio), hw),
            }
        };
        let trace = player.trace(returned);
        (player, trace)
    }

    fn state(&self) -> OracleDecodeState {
        let mut state = OracleDecodeState::default();
        // SAFETY: a valid decoder and out-pointer.
        unsafe { oracle_decode_state(self.decode, &mut state) };
        state
    }

    fn trace(&self, returned: bool) -> Trace {
        let state = self.state();
        // SAFETY: a valid decoder whose frame is valid while `frame_ready`.
        let keyframe = state.frame_ready
            && unsafe {
                let frame = oracle_decode_frame(self.decode);
                match self.side {
                    Side::C => oracle_mp_decode_is_keyframe(self.decode, frame),
                    Side::Rust => rust::mp_decode_is_keyframe(self.decode.cast(), frame),
                }
            };
        Trace {
            returned,
            keyframe,
            log: log(),
            state,
        }
    }

    fn run(&self, op: &Op) -> Trace {
        let (d, r) = (self.decode, self.decode.cast());
        let mut returned = true;
        // SAFETY: `open` succeeded, this is the only thread, and each packet
        // is new.
        unsafe {
            match (op, self.side) {
                (Op::Push(packet), Side::C) => {
                    oracle_mp_decode_push_packet(d, oracle_decode_packet_new(packet))
                }
                (Op::Push(packet), Side::Rust) => {
                    rust::mp_decode_push_packet(r, oracle_decode_packet_new(packet))
                }
                (Op::Next, Side::C) => returned = oracle_mp_decode_next(d),
                (Op::Next, Side::Rust) => returned = rust::mp_decode_next(r),
                (Op::Flush, Side::C) => oracle_mp_decode_flush(d),
                (Op::Flush, Side::Rust) => rust::mp_decode_flush(r),
                (Op::Clear, Side::C) => oracle_mp_decode_clear_packets(d),
                (Op::Clear, Side::Rust) => rust::mp_decode_clear_packets(r),
                (Op::AtEnd(end), _) => oracle_decode_media_set_eof(self.media, *end),
            }
        }
        self.trace(returned)
    }

    /// Close twice, which must be harmless. Returns the objects left alive.
    fn close(self) -> (Vec<Trace>, i64) {
        let traces = (0..2)
            .map(|_| {
                // SAFETY: a decoder from init, or cleared by the first round.
                unsafe {
                    match self.side {
                        Side::C => oracle_mp_decode_free(self.decode),
                        Side::Rust => rust::mp_decode_free(self.decode.cast()),
                    }
                }
                self.trace(true)
            })
            .collect();
        // SAFETY: nothing uses the media any more.
        unsafe { oracle_decode_media_free(self.media) };
        // SAFETY: the caller holds the lock.
        (traces, unsafe { oracle_decode_live() })
    }
}

/// Everything a scenario did, and what it left alive.
fn play(
    side: Side,
    script: &OracleDecodeScript,
    audio: bool,
    hw: bool,
    ops: &[Op],
) -> (Vec<Trace>, i64) {
    let _guard = stand_in();
    let (player, opened) = Player::open(side, script, audio, hw);
    let ok = opened.returned;
    let mut traces = vec![opened];
    if ok {
        traces.extend(ops.iter().map(|op| player.run(op)));
    }
    let (closed, live) = player.close();
    traces.extend(closed);
    (traces, live)
}

/// References the C leaks in a scenario: a packet dropped while half used
/// keeps its second one until the next packet overwrites it.
fn c_leaks(ops: &[Op], traces: &[Trace]) -> i64 {
    let (mut leaks, mut kept) = (0, false);
    // `traces[i]` is the state before `ops[i]`.
    for (op, pair) in ops.iter().zip(traces.windows(2)) {
        if matches!(op, Op::Flush | Op::Clear) {
            kept |= pair[0].state.packet_pending;
        } else if kept && pair[1].log.contains("av_packet_ref") {
            leaks += 1;
            kept = false;
        }
    }
    leaks
}

fn compare(script: &OracleDecodeScript, audio: bool, hw: bool, ops: &[Op]) {
    let (c, c_live) = play(Side::C, script, audio, hw, ops);
    let (rust, rust_live) = play(Side::Rust, script, audio, hw, ops);
    for (i, (c, rust)) in c.iter().zip(&rust).enumerate() {
        assert_eq!(c, rust, "step {i} of {ops:?}");
    }
    assert_eq!(c.len(), rust.len());
    assert_eq!(rust_live, 0, "Rust left objects alive");
    let expected = if c[0].returned { c_leaks(ops, &c) } else { 0 };
    assert_eq!(c_live, expected, "objects the C left alive");
}

fn rational() -> impl Strategy<Value = OracleDecodeRational> {
    prop_oneof![
        Just((1, 1000)),
        Just((1, 90_000)),
        Just((1, 48_000)),
        Just((1001, 30_000)),
        (1..2000i32, 1..200_000i32),
    ]
    .prop_map(|(num, den)| OracleDecodeRational { num, den })
}

/// Mostly 0, or else one of `errors`.
fn result(errors: &'static [i32]) -> impl Strategy<Value = i32> {
    prop_oneof![9 => Just(0), 1 => prop::sample::select(errors)]
}

fn side_data() -> impl Strategy<Value = OracleDecodeSideData> {
    (
        prop::sample::select(&[1, SIDE_DATA_MASTERING, SIDE_DATA_LIGHT_LEVEL][..]),
        any::<bool>(),
        (0..100_000_000i32, 1..20_000i32),
        any::<u32>(),
    )
        .prop_map(
            |(kind, has_luminance, (num, den), max_cll)| OracleDecodeSideData {
                kind,
                has_luminance,
                max_luminance: OracleDecodeRational { num, den },
                max_cll,
            },
        )
}

fn script() -> impl Strategy<Value = OracleDecodeScript> {
    let stream = (
        prop::sample::select(&[12, 27, 61, 88, 96, 139, 167, 171, 173][..]),
        prop::bool::weighted(0.97),
        any::<bool>(),
        prop::bool::weighted(0.97),
        any::<bool>(),
        prop::bool::weighted(0.97),
        rational(),
        rational(),
        (0..=MAX_SIDE_DATA as u32, prop::array::uniform3(side_data())),
    );
    // Any mix of the devices FFmpeg has a type for (bits 1 to 8).
    let hardware = (0..512u32, 0..512u32, 0..512u32);
    let rest = (
        result(&[-22]),
        result(&[-13]),
        result(&[-13]),
        0..3i32,
        0..3u32,
        prop_oneof![9 => Just(0), 1 => 1..=2u32],
        prop_oneof![Just(0), 0..200i32],
        prop_oneof![Just(100), 1..=200i32],
        any::<bool>(),
    );
    (stream, hardware, rest).prop_map(|(s, hw, r)| OracleDecodeScript {
        codec_id: s.0,
        has_stream: s.1,
        alpha: s.2,
        has_codec: s.3,
        has_libvpx: s.4,
        has_context: s.5,
        time_base: s.6,
        context_time_base: s.7,
        nb_side_data: s.8.0,
        side_data: s.8.1,
        hw_configs: hw.0,
        hw_device_ctx: hw.1,
        hw_opens: hw.2,
        parameters_ret: r.0,
        open_ret: r.1,
        open_hw_ret: r.2,
        threads: r.3,
        delay: r.4,
        frame_fails: r.5,
        packet_fails: 0,
        buffering: r.6,
        speed: r.7,
        local_file: r.8,
    })
}

fn packet() -> impl Strategy<Value = OracleDecodePacket> {
    const ERRORS: &[i32] = &[ERROR_AGAIN, ERROR_EOF, ERROR_INVALID_DATA];
    (
        (
            prop_oneof![1 => Just(0), 19 => 1..100_000i32],
            any::<bool>(),
            result(ERRORS),
            0..4u32,
            result(ERRORS),
        ),
        (
            prop_oneof![1 => Just(i64::MIN), 9 => -1000..1_000_000i64],
            0..5000i64,
            prop_oneof![Just(0), 0..5000i64],
            0..4096i32,
            1..200_000i32,
        ),
        (any::<bool>(), any::<bool>(), result(&[-5]), result(&[-12])),
    )
        .prop_map(|(p, f, g)| OracleDecodePacket {
            size: p.0,
            key: p.1,
            send_ret: p.2,
            frames: p.3,
            receive_ret: p.4,
            pts: f.0,
            step: f.1,
            duration: f.2,
            nb_samples: f.3,
            sample_rate: f.4,
            frame_key: g.0,
            software: g.1,
            transfer_ret: g.2,
            props_ret: g.3,
        })
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        8 => packet().prop_map(Op::Push),
        12 => Just(Op::Next),
        1 => Just(Op::Flush),
        1 => Just(Op::Clear),
        1 => any::<bool>().prop_map(Op::AtEnd),
    ]
}

/// Bits 1 to 7 of `AVHWDeviceType`: the devices `HW_PRIORITY` tries (not DRM).
const HW_TRIED: u32 = 0xfe;
const VP8: i32 = 139;
const VP9: i32 = 167;

fn codec_found(script: &OracleDecodeScript) -> bool {
    script.has_codec || (matches!(script.codec_id, VP8 | VP9) && script.alpha && script.has_libvpx)
}

fn device_opens(script: &OracleDecodeScript) -> bool {
    script.has_stream
        && codec_found(script)
        && script.has_context
        && script.parameters_ret >= 0
        && (script.hw_configs & script.hw_device_ctx & script.hw_opens & HW_TRIED) != 0
}

fn hardware_open_succeeds(script: &OracleDecodeScript, hw: bool) -> bool {
    hw && device_opens(script)
        && script.open_hw_ret >= 0
        && !matches!(script.frame_fails, 1 | 2)
        && !matches!(script.packet_fails, 1 | 2)
}

#[derive(Clone, Copy)]
enum Round {
    Frame(i32),
    Taken(i32),
    Skipped,
    End,
    Failed,
}

#[derive(Clone, Copy)]
struct QueuedFrame {
    ret: i32,
    software: bool,
    transfer_ret: i32,
    props_ret: i32,
}

enum Received {
    Frame(QueuedFrame),
    Again,
    End,
    Failed,
}

/// What the fixed decoder does to the FFmpeg stand-in until the first
/// download that fails.
struct FixedDecoder {
    script: OracleDecodeScript,
    media_end: bool,
    packets: VecDeque<OracleDecodePacket>,
    pending: bool,
    current: Option<OracleDecodePacket>,
    rest_size: i32,
    ready: VecDeque<QueuedFrame>,
    draining: bool,
}

impl FixedDecoder {
    fn new(script: &OracleDecodeScript) -> Self {
        Self {
            script: *script,
            media_end: false,
            packets: VecDeque::new(),
            pending: false,
            current: None,
            rest_size: 0,
            ready: VecDeque::new(),
            draining: false,
        }
    }

    fn next_packet(&mut self, at_end: bool) -> bool {
        let Some(packet) = self.packets.pop_front() else {
            if at_end {
                self.current = None;
                self.rest_size = 0;
            }
            return at_end;
        };
        self.current = Some(packet);
        self.rest_size = packet.size;
        self.pending = true;
        true
    }

    fn drop_packet(&mut self) {
        self.current = None;
        self.rest_size = 0;
        self.pending = false;
    }

    fn take(&mut self, taken: i32) {
        if !self.pending {
            return;
        }
        if self.rest_size != 0 {
            self.rest_size -= taken;
        }
        if self.rest_size <= 0 {
            self.drop_packet();
        }
    }

    fn queue(&mut self, frame: QueuedFrame) {
        if self.ready.len() < 256 {
            self.ready.push_back(frame);
        }
    }

    fn reply(result: i32) -> Status {
        match result {
            0 => Status::Done,
            1 => Status::Again,
            2 | ERROR_EOF => Status::End,
            _ => Status::Failed,
        }
    }

    fn receive(&mut self) -> Received {
        let held = if self.draining { 0 } else { self.script.delay };
        if self.ready.len() as u32 <= held {
            return if self.draining {
                Received::End
            } else {
                Received::Again
            };
        }
        let frame = self.ready.pop_front().unwrap();
        if frame.ret == 0 {
            return Received::Frame(frame);
        }
        match Self::reply(frame.ret) {
            Status::Again => Received::Again,
            Status::End => Received::End,
            Status::Failed => Received::Failed,
            Status::Done => unreachable!("a queued error is not zero"),
        }
    }

    fn send(&mut self) -> Status {
        if self.draining {
            return Status::End;
        }
        let Some(spec) = self.current else {
            self.draining = true;
            return Status::Done;
        };
        if self.rest_size == 0 {
            self.draining = true;
            return Status::Done;
        }
        if spec.send_ret != 0 {
            return Self::reply(spec.send_ret);
        }
        let frame = QueuedFrame {
            ret: 0,
            software: spec.software,
            transfer_ret: spec.transfer_ret,
            props_ret: spec.props_ret,
        };
        for _ in 0..spec.frames {
            self.queue(frame);
        }
        if spec.receive_ret != 0 {
            self.queue(QueuedFrame {
                ret: spec.receive_ret,
                ..frame
            });
        }
        Status::Done
    }

    fn round(&mut self) -> Round {
        match self.receive() {
            Received::Frame(frame) => return self.after_frame(0, frame),
            Received::End => return Round::End,
            Received::Failed => return Round::Failed,
            Received::Again => {}
        }
        match self.send() {
            Status::End => return Round::End,
            Status::Failed => return Round::Failed,
            Status::Done | Status::Again => {}
        }
        match self.receive() {
            Received::Frame(frame) => self.after_frame(self.rest_size, frame),
            Received::End => Round::End,
            Received::Failed => Round::Failed,
            Received::Again => Round::Taken(self.rest_size),
        }
    }

    fn after_frame(&self, taken: i32, frame: QueuedFrame) -> Round {
        if !frame.software && (frame.transfer_ret != 0 || frame.props_ret != 0) {
            Round::Skipped
        } else {
            Round::Frame(taken)
        }
    }

    /// True if the call reaches a hardware download that fails.
    fn decode_next(&mut self) -> bool {
        let at_end = self.media_end;
        if !at_end && self.packets.is_empty() {
            return false;
        }
        loop {
            if !self.pending && !self.next_packet(at_end) {
                return false;
            }
            match self.round() {
                Round::End | Round::Taken(0) => return false,
                Round::Failed => {
                    if self.pending {
                        self.drop_packet();
                    }
                    return false;
                }
                Round::Frame(taken) => {
                    self.take(taken);
                    return false;
                }
                Round::Taken(taken) => self.take(taken),
                Round::Skipped => return true,
            }
        }
    }

    fn flush(&mut self) {
        self.ready.clear();
        self.draining = false;
        if self.pending {
            self.drop_packet();
        }
        self.packets.clear();
    }

    fn clear_packets(&mut self) {
        if self.pending {
            self.drop_packet();
        }
        self.packets.clear();
    }
}

/// Whether #7779's intentional differences cover this input.
fn intentional_difference(script: &OracleDecodeScript, hw: bool, ops: &[Op]) -> bool {
    if !hw {
        return false;
    }
    if device_opens(script) && script.open_hw_ret < 0 {
        return true;
    }
    if !hardware_open_succeeds(script, hw) {
        return false;
    }
    let mut decoder = FixedDecoder::new(script);
    for op in ops {
        match op {
            Op::Push(packet) => decoder.packets.push_back(*packet),
            Op::Next => {
                if decoder.decode_next() {
                    return true;
                }
            }
            Op::Flush => decoder.flush(),
            Op::Clear => decoder.clear_packets(),
            Op::AtEnd(end) => decoder.media_end = *end,
        }
    }
    false
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(obs_c_oracle::parity::cases(1500)))]

    #[test]
    fn any_stream_decodes_like_the_c(
        script in script(),
        audio in any::<bool>(),
        hw in any::<bool>(),
        ops in prop::collection::vec(op(), 0..40),
    ) {
        prop_assume!(!intentional_difference(&script, hw, &ops));
        compare(&script, audio, hw, &ops);
    }
}

fn one(pts: i64) -> OracleDecodePacket {
    OracleDecodePacket {
        pts,
        ..OracleDecodePacket::default()
    }
}

/// The generator must reach the cases that matter; these always run.
#[test]
fn whole_files_decode_like_the_c() {
    let push = |i: i64| Op::Push(one(i * 40));
    let mut file: Vec<Op> = (0..8).map(push).collect();
    file.push(Op::AtEnd(true));
    file.extend((0..12).map(|_| Op::Next));
    let mut looped = file.clone();
    looped.extend([Op::Flush, Op::AtEnd(false)]);
    looped.extend(file.clone());
    // VAAPI is type 3; the first device in the order, CUDA (2), fails.
    let vaapi = OracleDecodeScript {
        hw_configs: 0b1100,
        hw_device_ctx: 0b1100,
        hw_opens: 0b1000,
        ..OracleDecodeScript::default()
    };
    for script in [OracleDecodeScript::default(), vaapi] {
        for delay in [0, 3] {
            let script = OracleDecodeScript { delay, ..script };
            compare(&script, false, true, &looped);
            compare(&script, true, false, &looped);
        }
    }

    let (traces, _) = play(Side::Rust, &vaapi, false, true, &file);
    assert!(traces[0].state.has_device && traces[0].state.hw_format == 103);
    let shown = traces.iter().filter(|trace| trace.state.frame_ready);
    assert_eq!(shown.count(), 8);
    assert!(traces[traces.len() - 3].state.eof);
}

/// CUDA is type 2, the first hardware device tried.
fn cuda() -> OracleDecodeScript {
    let device = 1 << 2;
    OracleDecodeScript {
        hw_configs: device,
        hw_device_ctx: device,
        hw_opens: device,
        ..OracleDecodeScript::default()
    }
}

/// #7779: the C ends the stream when a hardware frame cannot be copied to
/// memory; Rust skips that frame and shows the next.
#[test]
fn a_failed_download_is_skipped_only_by_rust() {
    let script = cuda();
    for failed in [
        OracleDecodePacket {
            transfer_ret: -5,
            ..one(40)
        },
        OracleDecodePacket {
            props_ret: -12,
            ..one(40)
        },
    ] {
        let ops = [
            Op::Push(one(0)),
            Op::Next,
            Op::Push(failed),
            Op::Next,
            Op::Push(one(80)),
            Op::Next,
        ];
        let (c, c_live) = play(Side::C, &script, false, true, &ops);
        let (rust, rust_live) = play(Side::Rust, &script, false, true, &ops);
        assert_eq!(c_live, 0);
        assert_eq!(rust_live, 0);
        assert!(c[0].returned && rust[0].returned);
        assert!(c[0].state.hw && rust[0].state.hw);
        for trace in [&c[2], &rust[2]] {
            assert!(trace.state.frame_ready);
            assert_eq!(trace.state.timestamp, 0);
        }
        assert!(c[4].state.eof, "the C ends at the failed download");
        assert!(!c[4].state.frame_ready);
        assert!(!rust[4].state.eof, "Rust does not end at a failed download");
        assert!(!rust[4].state.frame_ready);
        assert_eq!(rust[4].state.frame, 0, "no frame is shown for it");
        assert!(c[6].state.eof, "the C is still at the failed packet");
        assert!(rust[6].state.frame_ready);
        assert_eq!(rust[6].state.timestamp, 80);
        assert_eq!(rust[6].state.frame, 1);
        assert!(!rust[6].state.eof);
    }
}

/// #7779: the C fails when `avcodec_open2` fails with a device attached;
/// Rust tries again without the device and plays in software.
#[test]
fn a_failed_open_with_a_device_falls_back_only_in_rust() {
    let script = OracleDecodeScript {
        open_hw_ret: -13,
        ..cuda()
    };
    let ops = [Op::Push(one(40)), Op::Next, Op::AtEnd(true), Op::Next];
    let (c, c_live) = play(Side::C, &script, false, true, &ops);
    let (rust, rust_live) = play(Side::Rust, &script, false, true, &ops);
    assert_eq!(c_live, 0);
    assert_eq!(rust_live, 0);
    assert!(!c[0].returned);
    assert_eq!(c.len(), 3);
    assert!(rust[0].returned);
    assert_eq!(rust.len(), 7);
    assert!(!rust[0].state.hw);
    assert!(!rust[0].state.has_device);
    assert_eq!(rust[0].state.hw_format, 0);
    assert!(rust[2].state.frame_ready);
    assert_eq!(rust[2].state.timestamp, 40);
    assert_eq!(rust[2].state.format, 0);
    assert_eq!(rust[2].state.frame, 1);
    assert!(!rust[2].state.hw);
    assert!(!rust[2].state.eof);
    assert!(rust[4].state.eof);
    assert!(!rust[4].state.frame_ready);
}

/// Pins the C's leak that the port fixes: one buffer per seek that meets a
/// packet half used.
#[test]
fn a_flush_with_a_packet_half_used_leaks_in_the_c_only() {
    let round = [
        Op::Push(OracleDecodePacket {
            frames: 2,
            ..one(0)
        }),
        Op::Push(one(80)),
        Op::Next,
        Op::Next,
        Op::Flush,
    ];
    let ops: Vec<Op> = round.iter().cycle().take(5 * 5).cloned().collect();
    let script = OracleDecodeScript::default();
    // The last round's reference is still in the packet that close frees.
    assert_eq!(play(Side::C, &script, false, false, &ops).1, 4);
    assert_eq!(play(Side::Rust, &script, false, false, &ops).1, 0);
    compare(&script, false, false, &ops);
}

#[test]
fn a_null_packet_and_a_flush_without_a_codec_are_harmless() {
    let _guard = stand_in();
    let script = OracleDecodeScript {
        open_ret: -13,
        ..OracleDecodeScript::default()
    };
    let (player, opened) = Player::open(Side::Rust, &script, false, false);
    assert!(!opened.returned);
    // SAFETY: a decoder that failed to open is still valid to flush and free.
    unsafe {
        rust::mp_decode_push_packet(player.decode.cast(), ptr::null_mut());
        rust::mp_decode_flush(player.decode.cast());
    }
    assert_eq!(player.close().1, 0);
}

#[test]
fn no_memory_for_a_packet_fails_the_open() {
    for packet_fails in [1, 2] {
        let script = OracleDecodeScript {
            packet_fails,
            ..OracleDecodeScript::default()
        };
        let (traces, live) = play(Side::Rust, &script, false, false, &[]);
        assert!(!traces[0].returned);
        assert!(
            traces[0]
                .log
                .contains("MP: Failed to allocate video packet")
        );
        assert_eq!(live, 0);
    }
}
