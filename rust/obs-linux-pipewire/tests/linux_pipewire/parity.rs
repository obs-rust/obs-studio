//! Tier 3: the Rust against the original C
//! (`obs-c-oracle/legacy/linux-pipewire-*.h`), through both C ABIs.

use core::mem::{MaybeUninit, offset_of};

use obs_linux_pipewire::ffi::{
    obs_pipewire_core_error_is_lost, obs_pipewire_frame_layout, obs_pipewire_node_removed_is_lost,
    obs_pipewire_reconnect_attempt_failed, obs_pipewire_reconnect_check_stream,
    obs_pipewire_reconnect_next_delay, obs_pipewire_stream_state_is_lost, obs_pw_frame_pacer_flush,
    obs_pw_frame_pacer_init, obs_pw_frame_pacer_push, obs_pw_frame_pacer_tick,
};
use obs_linux_pipewire::frame_layout::{
    Block, Frame, MAX_PLANES, Plane, VIDEO_FORMAT_I420, VIDEO_FORMAT_NV12, VIDEO_FORMAT_YUY2,
};
use obs_linux_pipewire::frame_pacing::{FramePacer, MAX_FRAMES};
use proptest::prelude::*;

unsafe extern "C" {
    fn oracle_pipewire_frame_layout(
        frame: *const Frame,
        blocks: *const Block,
        n_blocks: u32,
        planes: *mut [Plane; MAX_PLANES],
    ) -> bool;
    fn oracle_pw_frame_pacer_init(pacer: *mut FramePacer);
    fn oracle_pw_frame_pacer_push(pacer: *mut FramePacer, frame: u64) -> u64;
    fn oracle_pw_frame_pacer_tick(pacer: *mut FramePacer, released: *mut u64) -> u64;
    fn oracle_pw_frame_pacer_flush(pacer: *mut FramePacer, released: *mut u64) -> usize;
    fn oracle_pipewire_core_error_is_lost(disconnected: *mut bool, id: u32, res: i32) -> bool;
    fn oracle_pipewire_stream_state_is_lost(
        disconnected: *mut bool,
        streamed: *mut bool,
        replacing: bool,
        state: i32,
    ) -> bool;
    fn oracle_pipewire_node_removed_is_lost(disconnected: *mut bool, node: u32, id: u32) -> bool;
    fn oracle_pipewire_reconnect_next_delay(attempts: *mut u32) -> u32;
    fn oracle_pipewire_reconnect_attempt_failed(active: bool, cancelled_by_user: bool) -> u32;
    fn oracle_pipewire_reconnect_check_stream(streamed: bool, showing: bool) -> u32;
    fn oracle_pipewire_layouts(layout: *mut usize);
}

#[test]
fn the_structs_have_the_layout_of_the_c() {
    let mut c = [0usize; 26];
    // SAFETY: the probe writes 26 values.
    unsafe { oracle_pipewire_layouts(c.as_mut_ptr()) };
    let rust = [
        size_of::<Frame>(),
        offset_of!(Frame, width),
        offset_of!(Frame, height),
        offset_of!(Frame, format),
        offset_of!(Frame, bpp),
        offset_of!(Frame, v_before_u),
        size_of::<Block>(),
        offset_of!(Block, maxsize),
        offset_of!(Block, offset),
        offset_of!(Block, size),
        offset_of!(Block, stride),
        offset_of!(Block, has_data),
        offset_of!(Block, has_chunk),
        size_of::<Plane>(),
        offset_of!(Plane, block),
        offset_of!(Plane, offset),
        offset_of!(Plane, linesize),
        size_of::<FramePacer>(),
        offset_of!(FramePacer, queue),
        offset_of!(FramePacer, queued),
        offset_of!(FramePacer, shown),
        offset_of!(FramePacer, pushes),
        offset_of!(FramePacer, recent_pushes),
    ];
    assert_eq!(c[..23], rust);
    let formats = [VIDEO_FORMAT_I420, VIDEO_FORMAT_NV12, VIDEO_FORMAT_YUY2];
    assert_eq!(c[23..], formats.map(|format| format as usize));
}

fn side() -> impl Strategy<Value = u32> {
    prop_oneof![12 => 0u32..70, 1 => any::<u32>(), 1 => (0u32..4).prop_map(|n| u32::MAX - n)]
}

fn frame() -> impl Strategy<Value = Frame> {
    let format = prop_oneof![
        3 => Just(VIDEO_FORMAT_NV12),
        4 => Just(VIDEO_FORMAT_I420),
        1 => Just(VIDEO_FORMAT_YUY2),
        2 => Just(9),
    ];
    (side(), side(), format, 0u32..12, any::<bool>()).prop_map(
        |(width, height, format, bpp, v_before_u)| Frame {
            width,
            height,
            format,
            bpp,
            v_before_u,
        },
    )
}

/// Up to four blocks around the size `frame` needs, so that each check decides
/// some cases by one byte, or with any numbers at all.
fn frame_and_blocks() -> impl Strategy<Value = (Frame, Vec<Block>)> {
    (frame(), 0usize..=4).prop_flat_map(|(frame, count)| {
        let row = u64::from(frame.width) * u64::from(frame.bpp.max(1));
        let near = move |value: u64| {
            let value = u32::try_from(value).unwrap_or(u32::MAX);
            (-3i64..=16).prop_map(move |by| {
                u32::try_from((i64::from(value) + by).clamp(0, i64::from(u32::MAX))).expect("clamped")
            })
        };
        let stride = prop_oneof![
            1 => Just(0i32),
            1 => any::<i32>(),
            4 => near(row).prop_map(|stride| i32::try_from(stride).unwrap_or(i32::MAX)),
            4 => near(u64::from(frame.width)).prop_map(|stride| i32::try_from(stride).unwrap_or(i32::MAX)),
        ];
        let need = row.saturating_mul(u64::from(frame.height));
        let size = prop_oneof![
            3 => near(need),
            2 => near(need.saturating_add(need / 2)),
            2 => near((u64::from(frame.width) * u64::from(frame.height)).saturating_mul(2)),
            3 => 0u32..60_000,
            1 => any::<u32>(),
        ];
        let offset = prop_oneof![4 => Just(0u32), 2 => 0u32..100, 1 => any::<u32>()];
        let spare = prop_oneof![4 => Just(0i64), 2 => 0i64..200, 1 => -3i64..0];
        let flag = || prop::bool::weighted(0.97);
        let block = (size, offset, stride, spare, flag(), flag()).prop_map(
            |(size, offset, stride, spare, has_data, has_chunk)| {
                let end = i64::from(size) + i64::from(offset) + spare;
                Block {
                    maxsize: u32::try_from(end.clamp(0, i64::from(u32::MAX))).expect("clamped"),
                    offset,
                    size,
                    stride,
                    has_data,
                    has_chunk,
                }
            },
        );
        (Just(frame), prop::collection::vec(block, count))
    })
}

fn pacer_state(pacer: &FramePacer) -> (Vec<u64>, u64, usize, [usize; 2]) {
    let waiting = pacer.queue[..pacer.queued].to_vec();
    (waiting, pacer.shown, pacer.pushes, pacer.recent_pushes)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2048))]

    #[test]
    fn frame_layout_matches_oracle((frame, blocks) in frame_and_blocks()) {
        let count = u32::try_from(blocks.len()).expect("few blocks");
        let before = [Plane { block: 9, offset: 9, linesize: 9 }; MAX_PLANES];
        let (mut rust, mut original) = (before, before);
        // SAFETY: `blocks` has `count` blocks, at most the 4 the wrapper takes.
        let (rust_ok, original_ok) = unsafe {
            (
                obs_pipewire_frame_layout(&frame, blocks.as_ptr(), count, &mut rust),
                oracle_pipewire_frame_layout(&frame, blocks.as_ptr(), count, &mut original),
            )
        };
        prop_assert_eq!(rust_ok, original_ok);
        prop_assert_eq!(rust, original);
        if !rust_ok {
            return Ok(());
        }
        // What the C promises libobs: every row lies inside its block.
        for plane in rust.iter().filter(|plane| plane.linesize != 0) {
            let block = &blocks[plane.block as usize];
            prop_assert!(block.has_data && block.has_chunk);
            prop_assert!(u64::from(plane.offset) <= u64::from(block.maxsize));
        }
    }

    /// Pushes, ticks and flushes in any order.
    #[test]
    fn frame_pacer_matches_oracle(
        steps in prop::collection::vec(prop_oneof![10 => Just(0u8), 8 => Just(1u8), 1 => Just(2u8)], 0..60),
    ) {
        let (mut rust, mut original) = (MaybeUninit::uninit(), MaybeUninit::uninit());
        // SAFETY: both functions initialise the pacer they get.
        let (mut rust, mut original) = unsafe {
            obs_pw_frame_pacer_init(rust.as_mut_ptr());
            oracle_pw_frame_pacer_init(original.as_mut_ptr());
            (rust.assume_init(), original.assume_init())
        };
        for (frame, step) in (100u64..).zip(steps) {
            let (mut rust_freed, mut original_freed) = ([7u64; MAX_FRAMES + 1], [7u64; MAX_FRAMES + 1]);
            let (a, b) = (rust_freed.as_mut_ptr(), original_freed.as_mut_ptr());
            // SAFETY: both pacers are initialised, and the frames given back
            // have the room `flush` needs.
            let results = unsafe {
                match step {
                    0 => (
                        obs_pw_frame_pacer_push(&mut rust, frame),
                        oracle_pw_frame_pacer_push(&mut original, frame),
                    ),
                    1 => (
                        obs_pw_frame_pacer_tick(&mut rust, a),
                        oracle_pw_frame_pacer_tick(&mut original, b),
                    ),
                    _ => (
                        obs_pw_frame_pacer_flush(&mut rust, a) as u64,
                        oracle_pw_frame_pacer_flush(&mut original, b) as u64,
                    ),
                }
            };
            prop_assert_eq!(results.0, results.1);
            prop_assert_eq!(rust_freed, original_freed);
            prop_assert_eq!(pacer_state(&rust), pacer_state(&original));
        }
    }
}

/// Every combination of flags, states, and ids that matter.
#[test]
fn reconnect_decisions_match_oracle() {
    let flags = [false, true];
    let ids = [0u32, 1, 42, u32::MAX - 1, u32::MAX];
    for disconnected in flags {
        for id in ids {
            for res in [0, -1, -31, -32, -33, 32, i32::MIN, i32::MAX] {
                let (mut a, mut b) = (disconnected, disconnected);
                // SAFETY: the flags are live locals.
                let (rust, original) = unsafe {
                    (
                        obs_pipewire_core_error_is_lost(&mut a, id, res),
                        oracle_pipewire_core_error_is_lost(&mut b, id, res),
                    )
                };
                assert_eq!((rust, a), (original, b), "core {disconnected} {id} {res}");
            }
            for node in ids {
                let (mut a, mut b) = (disconnected, disconnected);
                // SAFETY: as above.
                let (rust, original) = unsafe {
                    (
                        obs_pipewire_node_removed_is_lost(&mut a, node, id),
                        oracle_pipewire_node_removed_is_lost(&mut b, node, id),
                    )
                };
                assert_eq!((rust, a), (original, b), "node {disconnected} {node} {id}");
            }
        }
        for (streamed, replacing) in flags.into_iter().flat_map(|s| flags.map(|r| (s, r))) {
            for state in -1..=3 {
                let (mut a, mut b) = ((disconnected, streamed), (disconnected, streamed));
                // SAFETY: as above.
                let (rust, original) = unsafe {
                    (
                        obs_pipewire_stream_state_is_lost(&mut a.0, &mut a.1, replacing, state),
                        oracle_pipewire_stream_state_is_lost(&mut b.0, &mut b.1, replacing, state),
                    )
                };
                assert_eq!((rust, a), (original, b), "stream {b:?} {replacing} {state}");
            }
        }
    }
    for (first, second) in flags.into_iter().flat_map(|a| flags.map(|b| (a, b))) {
        // SAFETY: no pointers.
        let (step, state) = unsafe {
            (
                oracle_pipewire_reconnect_attempt_failed(first, second),
                oracle_pipewire_reconnect_check_stream(first, second),
            )
        };
        assert_eq!(
            obs_pipewire_reconnect_attempt_failed(first, second) as u32,
            step
        );
        assert_eq!(
            obs_pipewire_reconnect_check_stream(first, second) as u32,
            state
        );
    }
    for attempts in (0..40).chain([u32::MAX - 1, u32::MAX]) {
        let (mut a, mut b) = (attempts, attempts);
        // SAFETY: the counters are live locals.
        let (rust, original) = unsafe {
            (
                obs_pipewire_reconnect_next_delay(&mut a),
                oracle_pipewire_reconnect_next_delay(&mut b),
            )
        };
        assert_eq!((rust, a), (original, b), "attempt {attempts}");
    }
}
