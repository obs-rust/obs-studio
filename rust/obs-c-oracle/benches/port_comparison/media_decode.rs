//! `shared/media-playback/media-playback/decode.c.h`: a second of 60 fps video
//! (60 packets queued, then a frame from each) and the flush of a loop. Both
//! sides run over the oracle's recording FFmpeg stand-in, the Rust port
//! through its C adapter, so the numbers compare the packet queue and the
//! decoder's own logic plus the same stand-in work.

use std::ffi::c_void;

use criterion::Criterion;
use obs_c_oracle::media_decode::{
    OracleDecodePacket, OracleDecodeScript, OracleDecodeState, obs_media_decode_of,
    oracle_decode_media_free, oracle_decode_media_new, oracle_decode_packet_new,
    oracle_decode_state, oracle_mp_decode_flush, oracle_mp_decode_free, oracle_mp_decode_init,
    oracle_mp_decode_next, oracle_mp_decode_push_packet,
};
use obs_media_playback::ffi::decode as rust;

const PACKETS: i64 = 60;
const VIDEO: i32 = 0;

/// `mp_decode_*` of one side, over an open decoder.
struct Side {
    decode: *mut c_void,
    push: unsafe fn(*mut c_void, *mut c_void),
    next: unsafe fn(*mut c_void) -> bool,
    flush: unsafe fn(*mut c_void),
}

fn second(side: &Side) -> i64 {
    let mut frames = 0;
    let mut state = OracleDecodeState::default();
    // SAFETY: an open decoder that only this thread uses, and new packets.
    unsafe {
        for i in 0..PACKETS {
            let packet = OracleDecodePacket {
                pts: i * 1000 / 60,
                duration: 16,
                ..OracleDecodePacket::default()
            };
            (side.push)(side.decode, oracle_decode_packet_new(&packet));
        }
        for _ in 0..PACKETS {
            (side.next)(side.decode);
            oracle_decode_state(side.decode, &mut state);
            frames += i64::from(state.frame_ready);
        }
        (side.flush)(side.decode);
    }
    assert_eq!(frames, PACKETS);
    state.next_pts
}

pub fn benchmarks(criterion: &mut Criterion) {
    let script = OracleDecodeScript::default();
    // SAFETY: two valid medias. The stand-in's log and counters are shared,
    // which only matters to the parity tests.
    unsafe {
        let ported = oracle_decode_media_new(&script);
        let original = oracle_decode_media_new(&script);
        assert!(rust::mp_decode_init(ported, VIDEO, false));
        assert!(oracle_mp_decode_init(original, VIDEO, false));
        let ported_side = Side {
            decode: obs_media_decode_of(ported, false),
            push: |d, packet| rust::mp_decode_push_packet(d.cast(), packet),
            next: |d| rust::mp_decode_next(d.cast()),
            flush: |d| rust::mp_decode_flush(d.cast()),
        };
        let original_side = Side {
            decode: obs_media_decode_of(original, false),
            push: |d, packet| oracle_mp_decode_push_packet(d, packet),
            next: |d| oracle_mp_decode_next(d),
            flush: |d| oracle_mp_decode_flush(d),
        };
        super::pair(
            criterion,
            "media_decode/60_packets",
            || second(&ported_side),
            || second(&original_side),
        );
        rust::mp_decode_free(ported_side.decode.cast());
        oracle_mp_decode_free(original_side.decode);
        oracle_decode_media_free(ported);
        oracle_decode_media_free(original);
    }
}
