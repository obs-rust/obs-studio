//! `shared/media-playback/media-playback/cursor.c.h`: the preload cache's
//! playback cursor over one second of 60 fps playback, as `cache.c.h` runs
//! it: a turn per frame with the next video frame and audio segment, the
//! end checks and the clock's step, and a restart at the end.

use criterion::Criterion;
use obs_c_oracle::media_cursor::{
    OracleCursor, OracleFrames, oracle_mp_cache_cursor_advance, oracle_mp_cache_cursor_audio_sent,
    oracle_mp_cache_cursor_begin_restart, oracle_mp_cache_cursor_ended,
    oracle_mp_cache_cursor_next_audio, oracle_mp_cache_cursor_next_video,
    oracle_mp_cache_cursor_reach_end, oracle_mp_cache_cursor_restart, oracle_mp_cache_cursor_seek,
    oracle_mp_cache_cursor_video_sent,
};
use obs_media_playback::cursor::Cursor;
use obs_media_playback::ffi::cursor::{self as rust, MpCacheFrames};
use std::hint::black_box;

const TURNS: u64 = 60;
const FRAME_NS: u64 = 16_666_667;

/// `cursor.h` of one side, on its own struct types. A send is 1 for
/// `MP_CACHE_SEND_FRAME`.
struct Side<T, F> {
    next_video: fn(*mut T, *const F) -> (u32, u64),
    video_sent: fn(*mut T, *const F),
    next_audio: fn(*mut T, *const F) -> (u32, u64),
    audio_sent: fn(*mut T, *const F),
    reach_end: fn(*mut T, *const F) -> bool,
    ended: fn(*const T, *const F) -> bool,
    advance: fn(*mut T, *const F),
    begin_restart: fn(*mut T, *const F) -> i64,
    seek: fn(*mut T, *const F, i64) -> bool,
    restart: fn(*mut T, *const F, i64),
}

fn second<T: Default, F>(side: &Side<T, F>, frames: &F) -> u64 {
    let mut state = T::default();
    let c = &raw mut state;
    let f = &raw const *frames;
    let mut sum = 0u64;
    for _ in 0..TURNS {
        let (send, ts) = (side.next_video)(c, f);
        sum = sum.wrapping_add(ts);
        if send == 1 {
            (side.video_sent)(c, f);
        }
        let (send, ts) = (side.next_audio)(c, f);
        sum = sum.wrapping_add(ts);
        if send == 1 {
            (side.audio_sent)(c, f);
        }
        if (side.reach_end)(c, f) {
            sum += 1;
        }
        if (side.ended)(c, f) {
            let offset = (side.begin_restart)(c, f);
            sum = sum.wrapping_add(u64::from((side.seek)(c, f, 0)));
            (side.restart)(c, f, offset);
            continue;
        }
        (side.advance)(c, f);
    }
    sum
}

pub fn benchmarks(criterion: &mut Criterion) {
    // 50 video frames and 47 audio segments of 1024 samples at 48 kHz:
    // the cache ends and restarts within the second.
    struct Video {
        _frame: [u8; 40],
        timestamp: u64,
    }
    let video: Vec<Video> = (0..50)
        .map(|i| Video {
            _frame: [0; 40],
            timestamp: i * FRAME_NS,
        })
        .collect();
    let audio: Vec<Video> = (0..47)
        .map(|i| Video {
            _frame: [0; 40],
            timestamp: i * 21_333_333,
        })
        .collect();
    let stride = size_of::<Video>();
    let ours = MpCacheFrames {
        has_video: true,
        v_timestamps: &raw const video[0].timestamp,
        v_stride: stride,
        v_count: video.len(),
        has_audio: true,
        a_timestamps: &raw const audio[0].timestamp,
        a_stride: stride,
        a_count: audio.len(),
    };
    let theirs = OracleFrames {
        has_video: true,
        v_timestamps: ours.v_timestamps,
        v_stride: stride,
        v_count: video.len(),
        has_audio: true,
        a_timestamps: ours.a_timestamps,
        a_stride: stride,
        a_count: audio.len(),
    };
    let ported: Side<Cursor, MpCacheFrames> = Side {
        next_video: |c, f| {
            // SAFETY (each): a live cursor of this thread over live frames;
            // a frame is marked sent only after it was sent.
            let n = unsafe { rust::mp_cache_cursor_next_video(c, f, false, false, false, 0) };
            (n.send as u32, n.timestamp)
        },
        // SAFETY: as above.
        video_sent: |c, f| unsafe { rust::mp_cache_cursor_video_sent(c, f) },
        next_audio: |c, f| {
            // SAFETY: as above.
            let n = unsafe { rust::mp_cache_cursor_next_audio(c, f, 0) };
            (n.send as u32, n.timestamp)
        },
        // SAFETY: as above.
        audio_sent: |c, f| unsafe { rust::mp_cache_cursor_audio_sent(c, f) },
        // SAFETY: as above.
        reach_end: |c, f| unsafe { rust::mp_cache_cursor_reach_end(c, f) },
        // SAFETY: as above.
        ended: |c, f| unsafe { rust::mp_cache_cursor_ended(c, f) },
        // SAFETY: as above.
        advance: |c, f| unsafe { rust::mp_cache_cursor_advance(c, f) },
        // SAFETY: as above.
        begin_restart: |c, f| unsafe { rust::mp_cache_cursor_begin_restart(c, f) },
        // SAFETY: as above.
        seek: |c, f, pos| unsafe { rust::mp_cache_cursor_seek(c, f, pos, 1_000_000, 100) },
        // SAFETY: as above.
        restart: |c, f, offset| unsafe { rust::mp_cache_cursor_restart(c, f, true, offset, 1) },
    };
    let original: Side<OracleCursor, OracleFrames> = Side {
        next_video: |c, f| {
            // SAFETY (each): as for the port.
            let n = unsafe { oracle_mp_cache_cursor_next_video(c, f, false, false, false, 0) };
            (n.send, n.timestamp)
        },
        // SAFETY: as above.
        video_sent: |c, f| unsafe { oracle_mp_cache_cursor_video_sent(c, f) },
        next_audio: |c, f| {
            // SAFETY: as above.
            let n = unsafe { oracle_mp_cache_cursor_next_audio(c, f, 0) };
            (n.send, n.timestamp)
        },
        // SAFETY: as above.
        audio_sent: |c, f| unsafe { oracle_mp_cache_cursor_audio_sent(c, f) },
        // SAFETY: as above.
        reach_end: |c, f| unsafe { oracle_mp_cache_cursor_reach_end(c, f) },
        // SAFETY: as above.
        ended: |c, f| unsafe { oracle_mp_cache_cursor_ended(c, f) },
        // SAFETY: as above.
        advance: |c, f| unsafe { oracle_mp_cache_cursor_advance(c, f) },
        // SAFETY: as above.
        begin_restart: |c, f| unsafe { oracle_mp_cache_cursor_begin_restart(c, f) },
        // SAFETY: as above.
        seek: |c, f, pos| unsafe { oracle_mp_cache_cursor_seek(c, f, pos, 1_000_000, 100) },
        // SAFETY: as above.
        restart: |c, f, offset| unsafe { oracle_mp_cache_cursor_restart(c, f, true, offset, 1) },
    };
    super::pair(
        criterion,
        "media_cursor/60fps_second",
        || second(&ported, black_box(&ours)),
        || second(&original, black_box(&theirs)),
    );
}
