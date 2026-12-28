//! Tier 3: whole sequences of output, tick, get, release and stop on one
//! source, by the original C (`cache_video()`, `free_async_cache()`,
//! `obs_source_get_frame()`, `obs_source_release_frame()` and
//! `remove_async_frame()`, compiled renamed on the real frame calls) and by
//! the Rust exports over their owner (#7690). The per-function parity tests
//! compare one call on a made-up state; this one compares the states that a
//! source can reach, with frames held over any number of size and format
//! changes. After each step the queue, the cache with each entry's `used`
//! and age, both slots, the cache's key and every frame's references, size,
//! format, `prev_frame` and pixels must match. No intentional differences.
use core::ffi::{c_int, c_long, c_void};
use obs_source::conversion_plan::{video_format as vf, video_trc};
use obs_source::ffi::async_frames::{AsyncFrames, Frame, Slot, Source};
use obs_source::ffi::source_async_cache as rust_cache;
use obs_source::ffi::source_frame_copy_data::obs_source_frame;
use obs_source::ffi::source_get_release_frame as rust_frame;
use proptest::prelude::*;

type Cache = unsafe extern "C" fn(*mut c_void, *const c_void) -> *mut c_void;
type Free = unsafe extern "C" fn(*mut c_void);
type Get = unsafe extern "C" fn(*mut c_void) -> *mut c_void;
type Release = unsafe extern "C" fn(*mut c_void, *mut c_void);

unsafe extern "C" {
    fn oracle_afr_source_new() -> *mut c_void;
    fn oracle_afr_source_free(source: *mut c_void);
    fn oracle_afr_queue(source: *mut c_void, made: *mut c_void);
    fn oracle_afr_tick(source: *mut c_void);
    fn oracle_afr_cache_video(source: *mut c_void, frame: *const c_void) -> *mut c_void;
    fn oracle_afr_free_async_cache(source: *mut c_void);
    fn oracle_afr_get_frame(source: *mut c_void) -> *mut c_void;
    fn oracle_afr_release_frame(source: *mut c_void, frame: *mut c_void);
}

/// One implementation's four functions.
#[derive(Clone, Copy)]
struct Side {
    cache: Cache,
    free: Free,
    get: Get,
    release: Release,
}

const C: Side = Side {
    cache: oracle_afr_cache_video,
    free: oracle_afr_free_async_cache,
    get: oracle_afr_get_frame,
    release: oracle_afr_release_frame,
};

const RUST: Side = Side {
    cache: rust_cache::cache_video,
    free: rust_cache::free_async_cache,
    get: rust_frame::obs_source_get_frame,
    release: rust_frame::obs_source_release_frame,
};

/// Packed 4-byte formats of two convert types, so one keeps the cache.
const FORMATS: [c_int; 3] = [vf::BGRA, vf::BGRX, vf::AYUV];

#[derive(Debug, Clone, Copy)]
enum Op {
    /// `obs_source_output_video(source, frame)`.
    Output { format: usize, size: u32 },
    /// `obs_source_output_video(source, NULL)`.
    Stop,
    /// `async_tick(source)`.
    Tick,
    /// `obs_source_get_frame(source)`, kept.
    Get,
    /// `obs_source_release_frame()` of a kept frame.
    Release(usize),
}

/// What a frame holds: refs, width, height, format, `prev_frame`, first byte.
type FrameState = (c_long, u32, u32, c_int, bool, u8);

/// The queue, the cache, the slots, the kept frames and the cache's key.
#[derive(Debug, PartialEq, Eq)]
struct State {
    queue: Vec<FrameState>,
    cache: Vec<(FrameState, bool, c_long)>,
    slots: [Option<FrameState>; 2],
    kept: Vec<FrameState>,
    key: (u32, u32, c_int, bool, u8),
    refused: usize,
}

struct World {
    side: Side,
    source: *mut c_void,
    kept: Vec<*mut c_void>,
    refused: usize,
    outputs: u8,
}

fn state(frame: Frame) -> FrameState {
    // SAFETY: a frame the source or the test holds, on this thread only.
    let frame = unsafe { &*frame.as_ptr().cast::<obs_source_frame>() };
    // SAFETY: every frame here has at least one pixel.
    let byte = unsafe { *frame.data[0] };
    (
        frame.refs,
        frame.width,
        frame.height,
        frame.format,
        frame.prev_frame,
        byte,
    )
}

impl World {
    fn new(side: Side) -> Self {
        // SAFETY: the oracle allocates a source.
        let source = unsafe { oracle_afr_source_new() };
        assert!(!source.is_null());
        Self {
            side,
            source,
            kept: Vec::new(),
            refused: 0,
            outputs: 0,
        }
    }

    fn step(&mut self, op: Op) {
        // SAFETY: the live source, complete input frames, and kept frames
        // that are released once.
        unsafe {
            match op {
                Op::Output { format, size } => {
                    self.outputs = self.outputs.wrapping_add(1);
                    let bytes = usize::try_from(size * size * 4).unwrap();
                    let mut data = vec![self.outputs; bytes];
                    let mut frame: obs_source_frame = core::mem::zeroed();
                    frame.data[0] = data.as_mut_ptr();
                    frame.linesize[0] = size * 4;
                    frame.width = size;
                    frame.height = size;
                    frame.format = FORMATS[format % FORMATS.len()];
                    frame.full_range = true;
                    frame.trc = video_trc::SRGB;
                    let made = (self.side.cache)(self.source, (&raw const frame).cast());
                    if made.is_null() {
                        self.refused += 1;
                    } else {
                        oracle_afr_queue(self.source, made);
                    }
                }
                Op::Stop => (self.side.free)(self.source),
                Op::Tick => oracle_afr_tick(self.source),
                Op::Get => {
                    let frame = (self.side.get)(self.source);
                    if !frame.is_null() {
                        self.kept.push(frame);
                    }
                }
                Op::Release(which) => {
                    if !self.kept.is_empty() {
                        let frame = self.kept.remove(which % self.kept.len());
                        (self.side.release)(self.source, frame);
                    }
                }
            }
        }
    }

    fn state(&self) -> State {
        // SAFETY: the live source and the frames it and the test hold.
        let (frames, kept) = unsafe {
            (
                AsyncFrames::lock(Source::new(self.source).unwrap()),
                self.kept.iter().map(|&f| Frame::new(f).unwrap()),
            )
        };
        State {
            queue: (0..frames.queued())
                .map(|i| state(frames.queued_frame(i).unwrap()))
                .collect(),
            cache: (0..frames.cached())
                .map(|i| {
                    (
                        state(frames.entry_frame(i).unwrap()),
                        frames.entry_used(i),
                        frames.entry_unused_count(i),
                    )
                })
                .collect(),
            slots: [Slot::Cur, Slot::Prev].map(|slot| frames.frame(slot).map(state)),
            kept: kept.map(state).collect(),
            key: (
                frames.cache_width(),
                frames.cache_height(),
                frames.cache_format(),
                frames.cache_full_range(),
                frames.cache_trc(),
            ),
            refused: self.refused,
        }
    }
}

impl Drop for World {
    fn drop(&mut self) {
        while !self.kept.is_empty() {
            self.step(Op::Release(0));
        }
        self.step(Op::Stop);
        // SAFETY: the source, used by nothing else any more.
        unsafe { oracle_afr_source_free(self.source) }
    }
}

fn compare(ops: &[Op]) {
    let (mut c, mut rust) = (World::new(C), World::new(RUST));
    for (i, &op) in ops.iter().enumerate() {
        c.step(op);
        rust.step(op);
        assert_eq!(c.state(), rust.state(), "step {i} of {ops:?}");
    }
}

const fn output(format: usize, size: u32) -> Op {
    Op::Output { format, size }
}

#[test]
fn a_frame_held_over_a_new_size_and_format_matches_c() {
    compare(&[
        output(0, 2),
        Op::Tick,
        Op::Get,
        output(0, 4),
        Op::Tick,
        Op::Get,
        output(2, 4),
        // the same convert type: the cache stays
        output(1, 4),
        output(0, 4),
        Op::Release(1),
        Op::Release(0),
        Op::Stop,
        output(0, 2),
    ]);
}

#[test]
fn a_full_queue_matches_c() {
    let mut ops = vec![output(0, 2); 32];
    ops.extend([Op::Tick, Op::Get, output(0, 2), Op::Tick, Op::Release(0)]);
    compare(&ops);
}

#[test]
fn an_unused_entry_that_ages_out_matches_c() {
    // three in use, then one at a time
    let mut ops = vec![output(0, 2); 3];
    ops.extend([Op::Tick; 4]);
    for _ in 0..8 {
        ops.extend([output(0, 2), Op::Tick, Op::Get, Op::Release(0)]);
    }
    compare(&ops);
}

fn any_op() -> impl Strategy<Value = Op> {
    prop_oneof![
        6 => (0..FORMATS.len(), 1..3_u32).prop_map(|(format, size)| Op::Output { format, size }),
        1 => Just(Op::Stop),
        5 => Just(Op::Tick),
        4 => Just(Op::Get),
        4 => (0..4_usize).prop_map(Op::Release),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: obs_c_oracle::parity::cases(128),
        ..ProptestConfig::default()
    })]
    #[test]
    fn any_sequence_matches_c(ops in proptest::collection::vec(any_op(), 1..60)) {
        compare(&ops);
    }
}
