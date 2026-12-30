//! `shared/media-playback/media-playback/control.c.h`: the requests to the
//! media thread over one second of 60 fps playback, as `media.c.h` makes
//! them: a turn per frame, the interrupt check of FFmpeg's reads, and a
//! play, a seek, a pause and an unpause, a stop and its reset.

use criterion::Criterion;
use obs_c_oracle::media_control::{
    OracleControl, oracle_mp_control_begin_reset, oracle_mp_control_interrupted,
    oracle_mp_control_play, oracle_mp_control_play_pause, oracle_mp_control_seek,
    oracle_mp_control_stop, oracle_mp_control_stop_superseded, oracle_mp_control_take,
};
use obs_media_playback::control::Control;
use obs_media_playback::ffi::control as rust;
use std::hint::black_box;

const TURNS: u32 = 60;

/// `control.h` of one side, on its own struct type.
struct Side<T> {
    play: fn(*mut T, bool, bool),
    stop: fn(*mut T),
    play_pause: fn(*mut T, bool),
    seek: fn(*mut T, i64),
    take: fn(*mut T) -> (u32, bool, i64),
    begin_reset: fn(*mut T) -> (bool, bool),
    stop_superseded: fn(*const T) -> bool,
    interrupted: fn(*const T) -> bool,
}

fn second<T: Default>(side: &Side<T>) -> u64 {
    let mut state = T::default();
    let c = &raw mut state;
    let mut sum = 0u64;
    (side.play)(c, black_box(true), false);
    for frame in 0..TURNS {
        match frame {
            10 => (side.seek)(c, black_box(2_500)),
            20 => (side.play_pause)(c, true),
            25 => (side.play_pause)(c, false),
            50 => (side.stop)(c),
            51 => (side.play)(c, false, false),
            _ => {}
        }
        let (action, preload, seek_pos) = (side.take)(c);
        sum = sum
            .wrapping_add(u64::from(action))
            .wrapping_add(u64::from(preload))
            .wrapping_add(seek_pos.cast_unsigned());
        if action == 1 {
            let (stopping, active) = (side.begin_reset)(c);
            sum = sum
                .wrapping_add(u64::from(stopping) + u64::from(active))
                .wrapping_add(u64::from((side.stop_superseded)(c)));
        }
        sum = sum.wrapping_add(u64::from((side.interrupted)(c)));
    }
    sum
}

pub fn benchmarks(criterion: &mut Criterion) {
    let ported: Side<Control> = Side {
        // SAFETY (each): a live struct of this thread.
        play: |c, l, r| unsafe { rust::mp_control_play(c, l, r) },
        // SAFETY: as above.
        stop: |c| unsafe { rust::mp_control_stop(c) },
        // SAFETY: as above.
        play_pause: |c, p| unsafe { rust::mp_control_play_pause(c, p) },
        // SAFETY: as above.
        seek: |c, pos| unsafe { rust::mp_control_seek(c, pos) },
        take: |c| {
            // SAFETY: as above.
            let t = unsafe { rust::mp_control_take(c) };
            (t.action as u32, t.preload_frame, t.seek_pos)
        },
        begin_reset: |c| {
            // SAFETY: as above.
            let r = unsafe { rust::mp_control_begin_reset(c) };
            (r.stopping, r.active)
        },
        // SAFETY: as above.
        stop_superseded: |c| unsafe { rust::mp_control_stop_superseded(c) },
        // SAFETY: as above.
        interrupted: |c| unsafe { rust::mp_control_interrupted(c) },
    };
    let original: Side<OracleControl> = Side {
        // SAFETY (each): a live struct of this thread.
        play: |c, l, r| unsafe { oracle_mp_control_play(c, l, r) },
        // SAFETY: as above.
        stop: |c| unsafe { oracle_mp_control_stop(c) },
        // SAFETY: as above.
        play_pause: |c, p| unsafe { oracle_mp_control_play_pause(c, p) },
        // SAFETY: as above.
        seek: |c, pos| unsafe { oracle_mp_control_seek(c, pos) },
        take: |c| {
            // SAFETY: as above.
            let t = unsafe { oracle_mp_control_take(c) };
            (t.action, t.preload_frame, t.seek_pos)
        },
        begin_reset: |c| {
            // SAFETY: as above.
            let r = unsafe { oracle_mp_control_begin_reset(c) };
            (r.stopping, r.active)
        },
        // SAFETY: as above.
        stop_superseded: |c| unsafe { oracle_mp_control_stop_superseded(c) },
        // SAFETY: as above.
        interrupted: |c| unsafe { oracle_mp_control_interrupted(c) },
    };
    super::pair(
        criterion,
        "media_control/60fps_second",
        || second(&ported),
        || second(&original),
    );
}
