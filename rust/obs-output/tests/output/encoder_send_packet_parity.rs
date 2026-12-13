//! Tier 3 (#6680): the verbatim C `send_packet()`,
//! `send_first_video_packet()` and `get_sei()` (through the C reference's
//! `obs_encoder_send_packet()`) against the Rust export, through the
//! production adapter, over the same real-layout encoder, callback, packet
//! and packet timing. The oracle records the profiler scope and its name,
//! the plugin's `get_sei_data()` call (its data and the NULL and 0 it is
//! given), each `new_packet()` (its param, whether it got the original
//! packet, every other field against the original, the size and bytes of
//! its data, the packet timing by identity and the callback's flag at that
//! moment), then the callback's flag and whether the original packet is
//! untouched. No intentional differences.
use core::ffi::c_void;
use obs_output::ffi::encoder_send_packet::obs_encoder_send_packet;
use proptest::prelude::*;

type SendFn = unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void, *mut c_void);

/// `struct sp_script` of `oracle/encoder_send_packet.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    encoder_type: i32,
    /// 0..3: an SEI, the last one NULL.
    sei: u32,
    sei_size: u32,
    /// 0..3: the packet's data, the last one NULL.
    data: u32,
    data_size: u32,
    sent_first: u8,
    keyframe: u8,
    has_get_sei: u8,
    got: u8,
    has_packet_time: u8,
    pad: [u8; 3],
}

const LOG_MAX: usize = 16;
const OP_PROFILE_START: i64 = 1;
const OP_PROFILE_END: i64 = 2;
const OP_GET_SEI: i64 = 3;
const OP_NEW_PACKET: i64 = 4;
const OP_END: i64 = 5;

unsafe extern "C" {
    fn oracle_encoder_send_packet_probe(actual: SendFn, script: *const Script) -> u32;
    fn oracle_encoder_send_packet_mutants() -> u32;
    fn oracle_encoder_send_packet_mutant_probe(index: u32, script: *const Script) -> u32;
    fn oracle_encoder_send_packet_script_size() -> usize;
    fn oracle_encoder_send_packet_log(
        send: Option<SendFn>,
        script: *const Script,
        out: *mut [[i64; 5]; LOG_MAX],
    ) -> u32;
}

fn export() -> SendFn {
    obs_encoder_send_packet
}

fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle builds the encoder, callback and packet itself; the
    // export delivers through the adapter on this thread.
    unsafe { oracle_encoder_send_packet_probe(export(), script) }
}

fn log(send: Option<SendFn>, script: &Script) -> Vec<[i64; 5]> {
    let mut out = [[0i64; 5]; LOG_MAX];
    // SAFETY: as for `probe`; `out` holds LOG_MAX entries.
    let count = unsafe { oracle_encoder_send_packet_log(send, script, &raw mut out) };
    let count = usize::try_from(count).expect("count");
    assert!(count <= LOG_MAX, "log overflowed");
    out[..count].to_vec()
}

const TYPES: [i32; 5] = [0, 1, 2, -1, i32::MAX];
const SIZES: [u32; 4] = [0, 1, 5, 16];

/// Every type, flag, keyframe, plugin, reply, SEI, size, data and timing.
fn grid() -> impl Iterator<Item = Script> {
    TYPES.into_iter().flat_map(|encoder_type| {
        (0..32u32).flat_map(move |bits| {
            (0..3u32).flat_map(move |sei| {
                SIZES.into_iter().flat_map(move |sei_size| {
                    (0..3u32).flat_map(move |data| {
                        [0u32, 2, 16].into_iter().map(move |data_size| Script {
                            encoder_type,
                            sei,
                            sei_size,
                            data,
                            data_size: if data == 2 { 0 } else { data_size },
                            sent_first: u8::from(bits & 1 != 0),
                            keyframe: u8::from(bits & 2 != 0),
                            has_get_sei: u8::from(bits & 4 != 0),
                            got: u8::from(bits & 8 != 0),
                            has_packet_time: u8::from(bits & 16 != 0),
                            pad: [0; 3],
                        })
                    })
                })
            })
        })
    })
}

#[test]
fn script_layout_matches() {
    // SAFETY: a size query.
    let size = unsafe { oracle_encoder_send_packet_script_size() };
    assert_eq!(size, core::mem::size_of::<Script>());
}

#[test]
fn export_matches_the_original_on_every_grid_case() {
    let mut cases = 0usize;
    for script in grid() {
        assert_eq!(probe(&script), 0, "{script:?}");
        cases += 1;
    }
    assert_eq!(cases, 5 * 32 * 3 * 4 * 3 * 3);
}

/// The SEI copy, as the probe sees it: one profiler scope, one
/// get_sei_data() with the NULL and 0 it is given, one delivery of a copy
/// (not the original packet) of SEI + data with every other field and the
/// timing kept, then the flag set and the original untouched.
#[test]
fn sei_copy_is_what_the_probe_sees() {
    let script = Script {
        encoder_type: 1,
        sei: 0,
        sei_size: 4,
        data: 0,
        data_size: 16,
        keyframe: 1,
        has_get_sei: 1,
        got: 1,
        has_packet_time: 1,
        ..Script::default()
    };
    let rust = log(Some(export()), &script);
    assert_eq!(rust, log(None, &script));
    let ops: Vec<i64> = rust.iter().map(|e| e[0]).collect();
    assert_eq!(
        ops,
        [
            OP_PROFILE_START,
            OP_GET_SEI,
            OP_NEW_PACKET,
            OP_PROFILE_END,
            OP_END
        ]
    );
    assert_eq!(rust[0][1], 1, "the send_packet scope");
    assert_eq!(&rust[1][1..4], &[1, 1, 0], "plugin data, NULL SEI, size 0");
    // param ok, not the original packet, timing kept, flag unset, fields
    // kept, data not NULL.
    assert_eq!(rust[2][1], 0b01_0101);
    assert_eq!(rust[2][2], 20);
    assert_eq!(&rust[4][1..3], &[1, 1], "flag set, original untouched");
}

#[test]
fn planted_mutants_are_caught() {
    // SAFETY: a count.
    let mutants = unsafe { oracle_encoder_send_packet_mutants() };
    assert!(mutants >= 8);
    for index in 0..mutants {
        let caught = grid().any(|script| {
            // SAFETY: the oracle runs the original and the mutant itself.
            unsafe { oracle_encoder_send_packet_mutant_probe(index, &script) & 1 != 0 }
        });
        assert!(caught, "mutant {index} not caught");
    }
}

proptest! {
    #[test]
    fn export_matches_the_original(
        encoder_type in any::<i32>(),
        sei in 0..3u32,
        sei_size in 0..=16u32,
        data in 0..3u32,
        data_size in 0..=16u32,
        bits in 0..32u8,
    ) {
        let script = Script {
            encoder_type,
            sei,
            sei_size,
            data,
            data_size: if data == 2 { 0 } else { data_size },
            sent_first: bits & 1,
            keyframe: (bits >> 1) & 1,
            has_get_sei: (bits >> 2) & 1,
            got: (bits >> 3) & 1,
            has_packet_time: (bits >> 4) & 1,
            pad: [0; 3],
        };
        prop_assert_eq!(probe(&script), 0, "{:?}", script);
    }
}
