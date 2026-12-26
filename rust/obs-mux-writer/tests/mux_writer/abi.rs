//! The C ABI of `mux-writer.h`, on packets that libobs counts.

use core::mem::{MaybeUninit, align_of, offset_of, size_of};
use core::ptr;

use obs_c_oracle::encoder_packet as c;
use obs_encoder::ffi::packet_ownership::{
    encoder_packet, obs_encoder_packet_create_instance, obs_encoder_packet_release,
};
use obs_mux_writer::ffi::{
    EncoderPacket, obs_mux_replay_clear, obs_mux_replay_count, obs_mux_replay_create,
    obs_mux_replay_destroy, obs_mux_replay_push, obs_mux_replay_snapshot, obs_mux_replay_sort,
    obs_mux_replay_start,
};
use obs_util::platform::CLong;

#[test]
fn encoder_packet_layout_matches_c_header() {
    type P = EncoderPacket;
    // SAFETY: the oracle layout functions take no arguments and only return constants.
    unsafe {
        assert_eq!(size_of::<P>(), c::oracle_encoder_packet_size());
        assert_eq!(align_of::<P>(), c::oracle_encoder_packet_align());
        assert_eq!(offset_of!(P, data), c::oracle_encoder_packet_offset_data());
        assert_eq!(offset_of!(P, size), c::oracle_encoder_packet_offset_size());
        assert_eq!(offset_of!(P, pts), c::oracle_encoder_packet_offset_pts());
        assert_eq!(offset_of!(P, dts), c::oracle_encoder_packet_offset_dts());
        assert_eq!(
            offset_of!(P, timebase_num),
            c::oracle_encoder_packet_offset_timebase_num()
        );
        assert_eq!(
            offset_of!(P, timebase_den),
            c::oracle_encoder_packet_offset_timebase_den()
        );
        assert_eq!(offset_of!(P, kind), c::oracle_encoder_packet_offset_type());
        assert_eq!(
            offset_of!(P, keyframe),
            c::oracle_encoder_packet_offset_keyframe()
        );
        assert_eq!(
            offset_of!(P, dts_usec),
            c::oracle_encoder_packet_offset_dts_usec()
        );
        assert_eq!(
            offset_of!(P, sys_dts_usec),
            c::oracle_encoder_packet_offset_sys_dts_usec()
        );
        assert_eq!(
            offset_of!(P, priority),
            c::oracle_encoder_packet_offset_priority()
        );
        assert_eq!(
            offset_of!(P, drop_priority),
            c::oracle_encoder_packet_offset_drop_priority()
        );
        assert_eq!(
            offset_of!(P, track_idx),
            c::oracle_encoder_packet_offset_track_idx()
        );
        assert_eq!(
            offset_of!(P, encoder),
            c::oracle_encoder_packet_offset_encoder()
        );
    }
}

/// A frame that libobs owns, with one reference.
fn frame(id: u8, keyframe: bool) -> EncoderPacket {
    let mut payload = [id; 4];
    let borrowed = EncoderPacket {
        data: payload.as_mut_ptr(),
        size: payload.len(),
        pts: i64::from(id),
        dts: i64::from(id),
        timebase_num: 1,
        timebase_den: 1_000_000,
        kind: 1,
        keyframe,
        dts_usec: i64::from(id),
        sys_dts_usec: 0,
        priority: 0,
        drop_priority: 0,
        track_idx: 0,
        encoder: ptr::null_mut(),
    };
    let mut owned = MaybeUninit::<EncoderPacket>::uninit();
    // SAFETY: the layout test above; libobs copies the payload.
    unsafe {
        obs_encoder_packet_create_instance(
            owned.as_mut_ptr().cast(),
            (&raw const borrowed).cast::<encoder_packet>(),
        );
        owned.assume_init()
    }
}

/// The reference count in front of the payload.
fn references(packet: &EncoderPacket) -> CLong {
    // SAFETY: a live packet of libobs, on one thread.
    unsafe { packet.data.cast::<CLong>().sub(1).read() }
}

fn release(packet: &mut EncoderPacket) {
    // SAFETY: the packet owns one reference.
    unsafe { obs_encoder_packet_release(ptr::from_mut(packet).cast()) };
}

#[test]
fn every_call_keeps_the_references() {
    let mut frames: Vec<EncoderPacket> = (0..8).map(|id| frame(id, id % 2 == 0)).collect();
    // SAFETY: the calls of mux-writer.h, one after the other.
    unsafe {
        obs_mux_replay_destroy(ptr::null_mut());
        let replay = obs_mux_replay_create();
        // 24 bytes are six frames.
        obs_mux_replay_start(replay, 24, i64::MAX);
        for packet in &mut frames {
            obs_mux_replay_push(replay, packet);
        }
        assert_eq!(obs_mux_replay_count(replay), 6);
        let counts = |frames: &[EncoderPacket]| frames.iter().map(references).collect::<Vec<_>>();
        assert_eq!(counts(&frames), [1, 1, 2, 2, 2, 2, 2, 2]);

        let mut saved: Vec<MaybeUninit<EncoderPacket>> = vec![MaybeUninit::uninit(); 6];
        let out = saved.as_mut_ptr().cast();
        assert_eq!(obs_mux_replay_snapshot(replay, out, 4), 4);
        assert_eq!(counts(&frames), [1, 1, 3, 3, 3, 3, 2, 2]);
        saved.truncate(4);
        let mut saved: Vec<_> = saved.into_iter().map(|p| p.assume_init()).collect();
        saved[2].dts_usec = saved[0].dts_usec;
        obs_mux_replay_sort(saved.as_mut_ptr().cast(), saved.len());
        let ids: Vec<u8> = saved.iter().map(|packet| *packet.data).collect();
        assert_eq!(ids, [4, 2, 3, 5]);
        assert_eq!(saved[1].dts, 0);
        assert_eq!(counts(&frames), [1, 1, 3, 3, 3, 3, 2, 2]);

        // A save outlives the buffer.
        obs_mux_replay_clear(replay);
        assert_eq!(obs_mux_replay_count(replay), 0);
        assert_eq!(counts(&frames), [1, 1, 2, 2, 2, 2, 1, 1]);
        saved.iter_mut().for_each(release);

        obs_mux_replay_start(replay, 0, i64::MAX);
        obs_mux_replay_push(replay, &raw mut frames[0]);
        obs_mux_replay_start(replay, 0, i64::MAX);
        obs_mux_replay_push(replay, &raw mut frames[1]);
        assert_eq!(references(&frames[0]), 1);
        obs_mux_replay_destroy(replay);
        assert_eq!(counts(&frames), [1; 8]);
        obs_mux_replay_sort(ptr::null_mut(), 0);
    }
    frames.iter_mut().for_each(release);
}

#[test]
fn every_track_crosses_the_border() {
    let mut frames = [frame(10, true), frame(20, false), frame(30, false)];
    for (track, audio) in frames[1..].iter_mut().enumerate() {
        audio.kind = 0;
        audio.track_idx = track;
    }
    let mut saved = [const { MaybeUninit::<EncoderPacket>::uninit() }; 3];
    // SAFETY: the calls of mux-writer.h, one after the other.
    let mut saved = unsafe {
        let replay = obs_mux_replay_create();
        obs_mux_replay_start(replay, 0, i64::MAX);
        for packet in &mut frames {
            obs_mux_replay_push(replay, packet);
        }
        assert_eq!(
            obs_mux_replay_snapshot(replay, saved.as_mut_ptr().cast(), 3),
            3
        );
        obs_mux_replay_destroy(replay);
        saved.map(|packet| packet.assume_init())
    };
    for (packet, original) in saved.iter().zip(&frames) {
        assert_eq!((packet.pts, packet.dts, packet.dts_usec), (0, 0, 0));
        assert_eq!(packet.data, original.data);
        assert_eq!(
            (packet.kind, packet.track_idx, packet.keyframe),
            (original.kind, original.track_idx, original.keyframe)
        );
    }
    saved.iter_mut().chain(&mut frames).for_each(release);
}
