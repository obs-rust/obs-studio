//! Tier 1 (#6757): `default_raw_audio_callback()` on a recording model of
//! its steps. An inactive output, a packet `prepare_audio()` drops and one
//! the pause check swallows each stop there; the first kept packet sets the
//! audio start and a later one keeps it; each plane is pushed onto the
//! packet's mix with `frames * audio_size` bytes; blocks are popped only
//! while plane 0 holds strictly more than one, each one delivered with
//! `AUDIO_OUTPUT_FRAMES` frames, the scratch planes, the timestamp of the
//! audio start plus the frames so far plus `ts_offset` (read under the
//! pause lock), the frame count advanced before the call, inside the
//! profiler bracket, to `raw_audio2` with the mix when the plugin has one
//! and to `raw_audio` otherwise; plane loops stop at `MAX_AV_PLANES`. A
//! proptest checks the block count, the timestamps and the frame count over
//! any sizes against a model of the C.
use obs_output::output_raw_audio_callback::{
    AUDIO_OUTPUT_FRAMES, AudioData, MAX_AV_PLANES, RawAudioCallbackFields, raw_audio_callback,
};
use proptest::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op {
    DataActive,
    Prepare,
    PauseCheck {
        timestamp: u64,
        frames: u32,
    },
    SetStart(u64),
    Push {
        mix: usize,
        plane: usize,
        data: usize,
        size: usize,
    },
    Pop {
        mix: usize,
        plane: usize,
        size: usize,
    },
    Lock,
    TsOffset {
        locked: bool,
    },
    Unlock,
    SetTotal(usize),
    ProfilerBegin,
    Deliver(Delivery),
    ProfilerEnd(u64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Delivery {
    raw2: bool,
    mix: usize,
    frames: u32,
    timestamp: u64,
    plane0: usize,
    plane1: usize,
    total: usize,
    in_bracket: bool,
}

/// The scratch address of plane `p`, as the model's pop gives it.
fn scratch(p: usize) -> usize {
    0x1000_0000 + p * 0x1_0000
}

/// The packet's address of plane `p`, as the model's prepare writes it.
fn packet(p: usize) -> usize {
    0x2000_0000 + p * 0x1_0000
}

#[derive(Clone, Debug)]
struct Model {
    active: bool,
    prepare_ok: bool,
    paused: bool,
    packet_ts: u64,
    packet_frames: u32,
    audio_start_ts: u64,
    audio_size: usize,
    planes: usize,
    buffered: Vec<usize>,
    sample_rate: usize,
    total: usize,
    ts_offset: u64,
    raw2: bool,
    start: u64,
    locked: bool,
    in_bracket: bool,
    ops: Vec<Op>,
}

impl Default for Model {
    fn default() -> Self {
        Self {
            active: true,
            prepare_ok: true,
            paused: false,
            packet_ts: 5_000,
            packet_frames: 480,
            audio_start_ts: 0,
            audio_size: 4,
            planes: 2,
            buffered: vec![0; MAX_AV_PLANES + 4],
            sample_rate: 48_000,
            total: 0,
            ts_offset: 0,
            raw2: false,
            start: 77,
            locked: false,
            in_bracket: false,
            ops: Vec::new(),
        }
    }
}

fn frames_ns(rate: usize, frames: u64) -> u64 {
    u64::try_from(u128::from(frames) * 1_000_000_000 / u128::try_from(rate).unwrap()).unwrap()
}

impl RawAudioCallbackFields for Model {
    fn data_active(&mut self) -> bool {
        self.ops.push(Op::DataActive);
        self.active
    }
    fn prepare_audio(&mut self, out: &mut AudioData) -> bool {
        self.ops.push(Op::Prepare);
        for (p, d) in out.data.iter_mut().enumerate() {
            *d = core::ptr::without_provenance_mut(packet(p));
        }
        out.frames = self.packet_frames;
        out.timestamp = self.packet_ts;
        self.prepare_ok
    }
    fn pause_check(&mut self, out: &mut AudioData) -> bool {
        self.ops.push(Op::PauseCheck {
            timestamp: out.timestamp,
            frames: out.frames,
        });
        self.paused
    }
    fn audio_start_ts(&mut self) -> u64 {
        self.audio_start_ts
    }
    fn set_audio_start_ts(&mut self, ts: u64) {
        self.ops.push(Op::SetStart(ts));
        self.audio_start_ts = ts;
    }
    fn audio_size(&mut self) -> usize {
        self.audio_size
    }
    fn planes(&mut self) -> usize {
        self.planes
    }
    fn push(&mut self, mix_idx: usize, plane: usize, data: *const u8, size: usize) {
        self.ops.push(Op::Push {
            mix: mix_idx,
            plane,
            data: data.addr(),
            size,
        });
        self.buffered[plane] += size;
    }
    fn buffered(&mut self, _mix_idx: usize) -> usize {
        self.buffered[0]
    }
    fn pop(&mut self, mix_idx: usize, plane: usize, size: usize) -> *mut u8 {
        self.ops.push(Op::Pop {
            mix: mix_idx,
            plane,
            size,
        });
        self.buffered[plane] -= size;
        core::ptr::without_provenance_mut(scratch(plane))
    }
    fn sample_rate(&mut self) -> usize {
        self.sample_rate
    }
    fn total_audio_frames(&mut self) -> usize {
        self.total
    }
    fn set_total_audio_frames(&mut self, frames: usize) {
        self.ops.push(Op::SetTotal(frames));
        self.total = frames;
    }
    fn frames_to_ns(&mut self, sample_rate: usize, frames: u64) -> u64 {
        frames_ns(sample_rate, frames)
    }
    fn lock_pause(&mut self) {
        assert!(!self.locked, "locked twice");
        self.ops.push(Op::Lock);
        self.locked = true;
    }
    fn ts_offset(&mut self) -> u64 {
        self.ops.push(Op::TsOffset {
            locked: self.locked,
        });
        self.ts_offset
    }
    fn unlock_pause(&mut self) {
        assert!(self.locked, "unlocked without a lock");
        self.ops.push(Op::Unlock);
        self.locked = false;
    }
    fn profiler_begin(&mut self) -> u64 {
        assert!(!self.in_bracket, "profiler begun twice");
        self.ops.push(Op::ProfilerBegin);
        self.in_bracket = true;
        self.start
    }
    fn profiler_end(&mut self, start: u64) {
        assert!(self.in_bracket, "profiler ended without a begin");
        self.ops.push(Op::ProfilerEnd(start));
        self.in_bracket = false;
    }
    fn has_raw_audio2(&mut self) -> bool {
        self.raw2
    }
    fn raw_audio2(&mut self, mix_idx: usize, out: &mut AudioData) {
        assert!(self.raw2);
        self.deliver(true, mix_idx, out);
    }
    fn raw_audio(&mut self, out: &mut AudioData) {
        assert!(!self.raw2);
        self.deliver(false, usize::MAX, out);
    }
}

impl Model {
    fn deliver(&mut self, raw2: bool, mix: usize, out: &AudioData) {
        self.ops.push(Op::Deliver(Delivery {
            raw2,
            mix,
            frames: out.frames,
            timestamp: out.timestamp,
            plane0: out.data[0].addr(),
            plane1: out.data[1].addr(),
            total: self.total,
            in_bracket: self.in_bracket,
        }));
    }

    fn deliveries(&self) -> Vec<Delivery> {
        self.ops
            .iter()
            .filter_map(|op| match op {
                Op::Deliver(d) => Some(*d),
                _ => None,
            })
            .collect()
    }

    fn run(mut self, mix: usize) -> Self {
        raw_audio_callback(&mut self, mix);
        assert!(!self.locked && !self.in_bracket);
        self
    }
}

const BLOCK: usize = AUDIO_OUTPUT_FRAMES as usize;

#[test]
fn an_inactive_output_does_nothing_else() {
    let m = Model {
        active: false,
        ..Model::default()
    }
    .run(0);
    assert_eq!(m.ops, [Op::DataActive]);
    assert_eq!(m.audio_start_ts, 0);
}

#[test]
fn a_dropped_packet_stops_after_prepare() {
    let m = Model {
        prepare_ok: false,
        ..Model::default()
    }
    .run(0);
    assert_eq!(m.ops, [Op::DataActive, Op::Prepare]);
}

#[test]
fn a_paused_packet_stops_after_the_check_without_a_start() {
    let m = Model {
        paused: true,
        ..Model::default()
    }
    .run(0);
    assert_eq!(
        m.ops,
        [
            Op::DataActive,
            Op::Prepare,
            Op::PauseCheck {
                timestamp: 5_000,
                frames: 480
            }
        ]
    );
    assert_eq!(m.audio_start_ts, 0);
}

#[test]
fn the_first_packet_sets_the_start_and_each_plane_is_pushed() {
    let m = Model::default().run(3);
    assert_eq!(m.audio_start_ts, 5_000);
    assert_eq!(
        m.ops[3..],
        [
            Op::SetStart(5_000),
            Op::Push {
                mix: 3,
                plane: 0,
                data: packet(0),
                size: 480 * 4
            },
            Op::Push {
                mix: 3,
                plane: 1,
                data: packet(1),
                size: 480 * 4
            },
        ]
    );
    assert!(m.deliveries().is_empty());
}

#[test]
fn a_set_start_is_kept() {
    let m = Model {
        audio_start_ts: 9,
        ..Model::default()
    }
    .run(0);
    assert_eq!(m.audio_start_ts, 9);
    assert!(!m.ops.iter().any(|op| matches!(op, Op::SetStart(_))));
}

#[test]
fn exactly_one_buffered_block_stays() {
    let mut m = Model {
        packet_frames: 1024,
        ..Model::default()
    };
    m.buffered[0] = 0;
    let m = m.run(0);
    assert_eq!(m.buffered[0], BLOCK * 4);
    assert!(m.deliveries().is_empty());
}

#[test]
fn each_block_is_delivered_in_order_with_its_timestamp() {
    let mut m = Model {
        packet_frames: 1000,
        audio_start_ts: 1_000_000,
        total: 2048,
        ts_offset: 7,
        ..Model::default()
    };
    // Plane 0 already holds 1.5 blocks; with 1000 more frames, two blocks
    // are popped and 0.48 of one stays.
    m.buffered[0] = BLOCK * 4 * 3 / 2;
    m.buffered[1] = BLOCK * 4 * 3 / 2;
    let m = m.run(2);
    let d = m.deliveries();
    assert_eq!(d.len(), 2);
    for (k, d) in d.iter().enumerate() {
        let before = 2048 + k * BLOCK;
        assert_eq!(
            *d,
            Delivery {
                raw2: false,
                mix: usize::MAX,
                frames: AUDIO_OUTPUT_FRAMES,
                timestamp: 1_000_000 + frames_ns(48_000, before as u64) + 7,
                plane0: scratch(0),
                plane1: scratch(1),
                total: before + BLOCK,
                in_bracket: true,
            }
        );
    }
    assert_eq!(m.total, 2048 + 2 * BLOCK);
    assert_eq!(m.buffered[0], BLOCK * 4 * 3 / 2 + 1000 * 4 - 2 * BLOCK * 4);
}

#[test]
fn a_block_runs_its_steps_in_the_c_order() {
    let mut m = Model {
        raw2: true,
        packet_frames: 1024,
        audio_start_ts: 1,
        ..Model::default()
    };
    m.buffered[0] = 4;
    let m = m.run(5);
    let tail: Vec<Op> = m
        .ops
        .iter()
        .copied()
        .skip_while(|op| !matches!(op, Op::Pop { .. }))
        .collect();
    assert_eq!(
        tail,
        [
            Op::Pop {
                mix: 5,
                plane: 0,
                size: BLOCK * 4
            },
            Op::Pop {
                mix: 5,
                plane: 1,
                size: BLOCK * 4
            },
            Op::Lock,
            Op::TsOffset { locked: true },
            Op::Unlock,
            Op::SetTotal(BLOCK),
            Op::ProfilerBegin,
            Op::Deliver(Delivery {
                raw2: true,
                mix: 5,
                frames: AUDIO_OUTPUT_FRAMES,
                timestamp: 1,
                plane0: scratch(0),
                plane1: scratch(1),
                total: BLOCK,
                in_bracket: true,
            }),
            Op::ProfilerEnd(77),
        ]
    );
}

#[test]
fn plane_loops_stop_at_max_av_planes() {
    let mut m = Model {
        planes: MAX_AV_PLANES + 3,
        packet_frames: 1024,
        ..Model::default()
    };
    m.buffered[0] = 4;
    let m = m.run(0);
    let pushes = m
        .ops
        .iter()
        .filter(|op| matches!(op, Op::Push { .. }))
        .count();
    let pops = m
        .ops
        .iter()
        .filter(|op| matches!(op, Op::Pop { .. }))
        .count();
    assert_eq!(pushes, MAX_AV_PLANES);
    assert_eq!(pops, MAX_AV_PLANES);
}

proptest! {
    #[test]
    fn blocks_timestamps_and_count_follow_the_c(
        buffered in 0..(8 * BLOCK),
        frames in 0u32..4096,
        audio_size in 1usize..9,
        planes in 1usize..=MAX_AV_PLANES,
        start in 0u64..(1 << 40),
        total in 0usize..(1 << 30),
        ts_offset in 0u64..(1 << 40),
        rate in prop::sample::select(vec![8_000usize, 44_100, 48_000, 96_000]),
        raw2 in any::<bool>(),
    ) {
        let mut m = Model {
            packet_frames: frames,
            packet_ts: 123,
            audio_size,
            planes,
            audio_start_ts: start,
            total,
            ts_offset,
            sample_rate: rate,
            raw2,
            ..Model::default()
        };
        m.buffered.fill(buffered);
        let m = m.run(1);
        let block = BLOCK * audio_size;
        let mut held = buffered + frames as usize * audio_size;
        let mut expect_total = total;
        let start = if start == 0 { 123 } else { start };
        let mut expected = Vec::new();
        while held > block {
            held -= block;
            expected.push(start + frames_ns(rate, expect_total as u64) + ts_offset);
            expect_total += BLOCK;
        }
        let got: Vec<u64> = m.deliveries().iter().map(|d| d.timestamp).collect();
        prop_assert_eq!(got, expected);
        prop_assert_eq!(m.total, expect_total);
        prop_assert_eq!(m.buffered[0], held);
        prop_assert!(m.deliveries().iter().all(|d| d.raw2 == raw2 && d.in_bracket));
    }
}
