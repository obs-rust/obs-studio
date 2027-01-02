//! `shared/media-playback/media-playback/cache-thread.c.h`: the preload
//! cache's thread loop over one second of 60 fps playback with video and
//! audio, a turn per frame and a looping restart at the end, on a cache whose
//! steps only count and answer.

use core::ffi::c_void;

use criterion::Criterion;
use obs_c_oracle::media_cache_thread::oracle_mp_cache_thread_run;
use obs_media_playback::cache_thread::{Facts, State};
use obs_media_playback::control::{Action, Reset, Turn};
use obs_media_playback::ffi::cache_thread::{MpCacheHost, mp_cache_thread_run};

const TURNS: u32 = 60;

#[derive(Default)]
struct Counter {
    turn: u32,
    steps: u32,
}

/// # Safety
///
/// `o` is the `Counter` of the table, used by no one else during the loop.
unsafe fn counter<'a>(o: *mut c_void) -> &'a mut Counter {
    // SAFETY: the caller's contract.
    let c = unsafe { &mut *o.cast::<Counter>() };
    c.steps += 1;
    c
}

macro_rules! steps {
    ($($name:ident($($arg:ident: $ty:ty),*) -> $ret:ty = $body:expr;)*) => {
        $(
            unsafe extern "C" fn $name(o: *mut c_void $(, $arg: $ty)*) -> $ret {
                $(let _ = $arg;)*
                // SAFETY: the table's opaque is the counter.
                let c = unsafe { counter(o) };
                let body: fn(&mut Counter) -> $ret = $body;
                body(c)
            }
        )*
    };
}

steps! {
    decode() -> bool = |_| true;
    facts() -> Facts = |_| Facts {
        has_video: true,
        has_audio: true,
        has_video_frames: true,
        has_seek_cb: true,
        has_preload_cb: true,
        has_stop_cb: true,
    };
    state() -> State = |_| State { active: true, pause: false };
    wait() -> bool = |_| true;
    sleep() -> bool = |_| false;
    take() -> Turn = |c| {
        c.turn += 1;
        Turn {
            action: if c.turn > TURNS { Action::Kill } else { Action::Run },
            ..Turn::default()
        }
    };
    reset_ts() -> () = |_| ();
    seek_to(pos: i64) -> () = |_| ();
    seek_next_ts() -> () = |_| ();
    due_now() -> () = |_| ();
    next_video(preload: bool) -> () = |_| ();
    next_audio() -> () = |_| ();
    send_preload_frame() -> () = |_| ();
    reach_end() -> bool = |c| c.turn == TURNS;
    looping() -> bool = |_| true;
    hold() -> () = |_| ();
    ended() -> bool = |c| c.turn == TURNS;
    end() -> () = |_| ();
    begin_restart() -> i64 = |_| 0;
    restart(offset: i64) -> Reset = |_| Reset { stopping: false, active: true };
    clear_pause() -> () = |_| ();
    stop_superseded() -> bool = |_| false;
    report_stop() -> () = |_| ();
    advance() -> () = |_| ();
}

fn table(c: &mut Counter) -> MpCacheHost {
    MpCacheHost {
        opaque: core::ptr::from_mut(c).cast(),
        decode,
        facts,
        state,
        wait,
        sleep,
        take,
        reset_ts,
        seek_to,
        seek_next_ts,
        due_now,
        next_video,
        next_audio,
        send_preload_frame,
        reach_end,
        looping,
        hold,
        ended,
        end,
        begin_restart,
        restart,
        clear_pause,
        stop_superseded,
        report_stop,
        advance,
    }
}

fn second(run: unsafe fn(*const MpCacheHost) -> bool) -> (bool, u32) {
    let mut c = Counter::default();
    let host = table(&mut c);
    // SAFETY: every pointer is set and `c` outlives the call.
    let ok = unsafe { run(&raw const host) };
    (ok, c.steps)
}

pub fn benchmarks(criterion: &mut Criterion) {
    super::pair(
        criterion,
        "media_cache_thread/60fps_second",
        // SAFETY: every pointer of the table is set (table()).
        || second(|h| unsafe { mp_cache_thread_run(h) }),
        // SAFETY: the oracle's struct mp_cache_host has this layout (the
        // Tier 3 layout test).
        || second(|h| unsafe { oracle_mp_cache_thread_run(h.cast()) }),
    );
}
