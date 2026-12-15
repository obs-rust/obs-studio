//! Tier 1 (#6917): `hook_data_capture()` on a recording model of its steps.
//! An encoded output resets its packet data under the interleave mutex,
//! picks `interleave_packets` with video and audio (else
//! `default_encoded_callback`), and with a delay arms the delay fields with
//! that callback, logs the delay line and passes `process_delay` instead;
//! then starts its audio encoders, then its video encoders. A raw output
//! starts its raw video (with `default_raw_video_callback`), then its raw
//! audio. A proptest runs any flags and delay over a model of the C.
use obs_output::output_hook_data_capture::{HookDataCaptureFields, hook_data_capture};
use proptest::prelude::*;

const VIDEO: u32 = 1 << 0;
const AUDIO: u32 = 1 << 1;
const ENCODED: u32 = 1 << 2;
const SERVICE: u32 = 1 << 3;

/// An encoded callback, by the function the adapter named.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cb {
    ProcessDelay,
    Interleave,
    Default,
}

/// The raw video callback the adapter named.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct RawCb;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op {
    Lock,
    Reset,
    Unlock,
    ArmDelay(u64, Cb),
    LogDelay(u32),
    StartAudio(Cb),
    StartVideo(Cb),
    StartRawVideo,
    StartRawAudio,
}

#[derive(Debug)]
struct Model {
    flags: u32,
    delay_sec: u32,
    locked: bool,
    ops: Vec<Op>,
    flag_reads: usize,
    delay_reads: usize,
}

impl Model {
    fn new(flags: u32, delay_sec: u32) -> Self {
        Self {
            flags,
            delay_sec,
            locked: false,
            ops: Vec::new(),
            flag_reads: 0,
            delay_reads: 0,
        }
    }
    fn push(&mut self, op: Op) {
        assert!(!self.locked, "{op:?} with the interleave mutex held");
        self.ops.push(op);
    }
}

impl HookDataCaptureFields for Model {
    type EncodedCallback = Cb;
    type RawVideoCallback = RawCb;
    fn flags(&mut self) -> u32 {
        self.flag_reads += 1;
        self.flags
    }
    fn lock_interleaved(&mut self) {
        assert!(!self.locked, "the interleave mutex locked twice");
        self.ops.push(Op::Lock);
        self.locked = true;
    }
    fn reset_packet_data(&mut self) {
        assert!(self.locked, "packet data reset without the mutex");
        self.ops.push(Op::Reset);
    }
    fn unlock_interleaved(&mut self) {
        assert!(self.locked, "the interleave mutex unlocked unheld");
        self.locked = false;
        self.ops.push(Op::Unlock);
    }
    fn interleave_packets(&mut self) -> Cb {
        Cb::Interleave
    }
    fn default_encoded_callback(&mut self) -> Cb {
        Cb::Default
    }
    fn process_delay(&mut self) -> Cb {
        Cb::ProcessDelay
    }
    fn delay_sec(&mut self) -> u32 {
        self.delay_reads += 1;
        self.delay_sec
    }
    fn arm_delay(&mut self, active_delay_ns: u64, delay_callback: Cb) {
        self.push(Op::ArmDelay(active_delay_ns, delay_callback));
    }
    fn log_delay(&mut self, delay_sec: u32) {
        self.push(Op::LogDelay(delay_sec));
    }
    fn start_audio_encoders(&mut self, encoded_callback: Cb) {
        self.push(Op::StartAudio(encoded_callback));
    }
    fn start_video_encoders(&mut self, encoded_callback: Cb) {
        self.push(Op::StartVideo(encoded_callback));
    }
    fn default_raw_video_callback(&mut self) -> RawCb {
        RawCb
    }
    fn start_raw_video(&mut self, callback: RawCb) {
        let RawCb = callback;
        self.push(Op::StartRawVideo);
    }
    fn start_raw_audio(&mut self) {
        self.push(Op::StartRawAudio);
    }
}

fn run(flags: u32, delay_sec: u32) -> Model {
    let mut m = Model::new(flags, delay_sec);
    hook_data_capture(&mut m);
    assert!(!m.locked, "the interleave mutex left held");
    m
}

const RESET: [Op; 3] = [Op::Lock, Op::Reset, Op::Unlock];

#[test]
fn encoded_with_video_and_audio_interleaves_audio_first() {
    let m = run(VIDEO | AUDIO | ENCODED, 0);
    assert_eq!(
        m.ops,
        [
            RESET.as_slice(),
            &[
                Op::StartAudio(Cb::Interleave),
                Op::StartVideo(Cb::Interleave)
            ]
        ]
        .concat()
    );
    assert_eq!(m.flag_reads, 1);
}

#[test]
fn encoded_with_one_track_uses_the_default_callback() {
    let m = run(AUDIO | ENCODED | SERVICE, 0);
    assert_eq!(
        m.ops,
        [RESET.as_slice(), &[Op::StartAudio(Cb::Default)]].concat()
    );
    let m = run(VIDEO | ENCODED, 0);
    assert_eq!(
        m.ops,
        [RESET.as_slice(), &[Op::StartVideo(Cb::Default)]].concat()
    );
    let m = run(ENCODED, 0);
    assert_eq!(m.ops, RESET);
}

#[test]
fn a_delay_arms_with_the_callback_and_passes_process_delay() {
    let m = run(VIDEO | AUDIO | ENCODED, 20);
    assert_eq!(
        m.ops,
        [
            RESET.as_slice(),
            &[
                Op::ArmDelay(20_000_000_000, Cb::Interleave),
                Op::LogDelay(20),
                Op::StartAudio(Cb::ProcessDelay),
                Op::StartVideo(Cb::ProcessDelay),
            ]
        ]
        .concat()
    );
    let m = run(AUDIO | ENCODED, u32::MAX);
    assert_eq!(
        m.ops[3..],
        [
            Op::ArmDelay(u64::from(u32::MAX) * 1_000_000_000, Cb::Default),
            Op::LogDelay(u32::MAX),
            Op::StartAudio(Cb::ProcessDelay),
        ]
    );
    assert_eq!(m.delay_reads, 1);
}

#[test]
fn raw_starts_video_then_audio_and_never_locks_or_reads_the_delay() {
    let m = run(VIDEO | AUDIO, 5);
    assert_eq!(m.ops, [Op::StartRawVideo, Op::StartRawAudio]);
    assert_eq!(m.delay_reads, 0);
    assert_eq!(run(AUDIO, 5).ops, [Op::StartRawAudio]);
    assert_eq!(run(VIDEO | SERVICE, 0).ops, [Op::StartRawVideo]);
    assert!(run(0, 1).ops.is_empty());
}

/// The C's steps, written out.
fn model(flags: u32, delay_sec: u32) -> Vec<Op> {
    let video = flags & VIDEO != 0;
    let audio = flags & AUDIO != 0;
    let mut ops = Vec::new();
    if flags & ENCODED != 0 {
        ops.extend(RESET);
        let mut cb = if video && audio {
            Cb::Interleave
        } else {
            Cb::Default
        };
        if delay_sec != 0 {
            ops.push(Op::ArmDelay(u64::from(delay_sec) * 1_000_000_000, cb));
            ops.push(Op::LogDelay(delay_sec));
            cb = Cb::ProcessDelay;
        }
        if audio {
            ops.push(Op::StartAudio(cb));
        }
        if video {
            ops.push(Op::StartVideo(cb));
        }
    } else {
        if video {
            ops.push(Op::StartRawVideo);
        }
        if audio {
            ops.push(Op::StartRawAudio);
        }
    }
    ops
}

proptest! {
    #[test]
    fn matches_a_model_of_the_c(
        flags in any::<u32>(),
        delay_sec in prop_oneof![Just(0u32), any::<u32>()],
    ) {
        let m = run(flags, delay_sec);
        prop_assert_eq!(m.ops, model(flags, delay_sec));
        prop_assert_eq!(m.flag_reads, 1);
    }
}
