//! `shared/media-playback/media-playback/media-thread.c.h`: the media
//! thread's loop over one second of 60 fps playback with video and audio, a
//! turn per frame and a looping reset at the end, on a media whose steps
//! only count and answer.

use core::ffi::c_void;

use criterion::Criterion;
use obs_c_oracle::media_media_thread::oracle_mp_media_thread_run;
use obs_media_playback::control::{Action, Reset, Turn};
use obs_media_playback::ffi::media_thread::{MpMediaHost, mp_media_thread_run};
use obs_media_playback::media_thread::{Facts, State};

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
    facts() -> Facts = |_| Facts {
        has_video: true,
        has_audio: true,
        is_local_file: true,
        has_preload_cb: true,
        has_stop_cb: true,
        start_time: 0,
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
    seek_to(pos: i64, exact: bool) -> () = |_| ();
    seek_next_ts() -> () = |_| ();
    due_now() -> () = |_| ();
    preload_ready() -> bool = |_| false;
    send_preload_frame() -> () = |_| ();
    next_video(preload: bool) -> () = |_| ();
    next_audio() -> () = |_| ();
    prepare() -> bool = |_| true;
    ended() -> bool = |c| c.turn == TURNS;
    held() -> bool = |_| false;
    set_held(held: bool) -> () = |_| ();
    looping() -> bool = |_| true;
    hold() -> bool = |_| true;
    end() -> () = |_| ();
    begin_reset() -> i64 = |_| 0;
    take_reset() -> Reset = |_| Reset { stopping: false, active: true };
    restart_clock(active: bool, offset: i64) -> () = |_| ();
    clear_pause() -> () = |_| ();
    stop_superseded() -> bool = |_| false;
    report_stop() -> () = |_| ();
    advance() -> () = |_| ();
}

fn table(c: &mut Counter) -> MpMediaHost {
    MpMediaHost {
        opaque: core::ptr::from_mut(c).cast(),
        facts,
        state,
        wait,
        sleep,
        take,
        reset_ts,
        seek_to,
        seek_next_ts,
        due_now,
        preload_ready,
        send_preload_frame,
        next_video,
        next_audio,
        prepare,
        ended,
        held,
        set_held,
        looping,
        hold,
        end,
        begin_reset,
        take_reset,
        restart_clock,
        clear_pause,
        stop_superseded,
        report_stop,
        advance,
    }
}

fn second(run: unsafe fn(*const MpMediaHost) -> bool) -> (bool, u32) {
    let mut c = Counter::default();
    let host = table(&mut c);
    // SAFETY: every pointer is set and `c` outlives the call.
    let ok = unsafe { run(&raw const host) };
    (ok, c.steps)
}

pub fn benchmarks(criterion: &mut Criterion) {
    super::pair(
        criterion,
        "media_media_thread/60fps_second",
        // SAFETY: every pointer of the table is set (table()).
        || second(|h| unsafe { mp_media_thread_run(h) }),
        // SAFETY: the oracle's struct mp_media_host has this layout (the
        // Tier 3 layout test).
        || second(|h| unsafe { oracle_mp_media_thread_run(h.cast()) }),
    );
}
