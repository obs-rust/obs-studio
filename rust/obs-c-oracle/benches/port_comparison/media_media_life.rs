//! `shared/media-playback/media-playback/media-life.c.h`: the requests and
//! getters a media source makes while it plays (1000 seeks, each followed
//! by the current time, the duration and the frame count), on a media whose
//! steps only count and answer.

use core::ffi::c_void;

use criterion::Criterion;
use obs_c_oracle::media_media_life::{
    OracleLifeCommand, oracle_mp_life_command, oracle_mp_life_current_time,
    oracle_mp_life_duration, oracle_mp_life_frames,
};
use obs_media_playback::ffi::media_life::{
    MpLifeHost, mp_life_command, mp_life_current_time, mp_life_duration, mp_life_frames,
};
use obs_media_playback::media_life::{
    LifeCommand, LifeFacts, LifeOptions, LifePosition, LifePreload, LifeSettings, SEEK,
};

const SEEKS: i64 = 1000;

/// # Safety
///
/// `o` is the step count of the table, used by no one else during the run.
unsafe fn count(o: *mut c_void) -> u64 {
    // SAFETY: the caller's contract.
    unsafe {
        *o.cast::<u64>() += 1;
        *o.cast::<u64>()
    }
}

macro_rules! steps {
    ($($name:ident($($arg:ident: $ty:ty),*) -> $ret:ty = |$n:ident| $value:expr;)*) => {
        $(
            unsafe extern "C" fn $name(o: *mut c_void $(, $arg: $ty)*) -> $ret {
                $(let _ = $arg;)*
                // SAFETY: the table's opaque is the count.
                let $n = unsafe { count(o) };
                $value
            }
        )*
    };
}

steps! {
    options() -> LifeOptions = |_n| LifeOptions::default();
    prepare(settings: LifeSettings) -> () = |_n| ();
    no_op() -> () = |_n| ();
    yes() -> bool = |_n| true;
    log_failed(failure: i32) -> () = |_n| ();
    control(command: LifeCommand) -> () = |_n| ();
    preload() -> LifePreload = |_n| LifePreload::default();
    position() -> LifePosition = |n| LifePosition {
        base_pts: i64::try_from(n).unwrap_or(0) * 1_000_000,
        speed: 100,
        start_time: 0,
    };
    facts() -> LifeFacts = |_n| LifeFacts {
        has_fmt: true,
        video_index: 0,
        nb_frames: 0,
        rate_num: 30,
        rate_den: 1,
        header_duration: 60_000_000,
        measured_duration: 0,
        measured_frames: 0,
    };
}

fn table(steps: &mut u64) -> MpLifeHost {
    MpLifeHost {
        opaque: (&raw mut *steps).cast(),
        options,
        prepare,
        register_ffmpeg: no_op,
        start_clock: no_op,
        init_mutex: yes,
        init_sem: yes,
        init_wake: yes,
        log_failed,
        copy_source: no_op,
        create_thread: yes,
        set_thread_valid: no_op,
        lock: no_op,
        unlock: no_op,
        wake: no_op,
        control,
        preload,
        thread_valid: yes,
        join: no_op,
        free_decoders: no_op,
        free_packets: no_op,
        close_input: no_op,
        destroy_mutex: no_op,
        destroy_sem: no_op,
        has_wake: yes,
        destroy_wake: no_op,
        free_scaler: no_op,
        free_strings: no_op,
        clear: no_op,
        position,
        facts,
        log_no_video: no_op,
        log_estimate: no_op,
    }
}

/// The entries of one build.
struct Entries {
    command: unsafe fn(*const MpLifeHost, LifeCommand),
    getters: [unsafe fn(*const MpLifeHost) -> i64; 3],
}

fn playing(entries: &Entries) -> (u64, i64) {
    let mut steps = 0_u64;
    let host = table(&mut steps);
    let mut sum = 0_i64;
    for pos in 0..SEEKS {
        let seek = LifeCommand {
            pos,
            ..LifeCommand::of(SEEK)
        };
        // SAFETY: every pointer is set and `steps` outlives the calls.
        unsafe {
            (entries.command)(&raw const host, seek);
            for get in entries.getters {
                sum = sum.wrapping_add(get(&raw const host));
            }
        }
    }
    (steps, sum)
}

pub fn benchmarks(criterion: &mut Criterion) {
    // SAFETY (every entry): the table's pointers are all set (playing()); the
    // oracle's struct mp_life_host and struct mp_life_command have these
    // layouts (the Tier 3 layout test).
    let rust = Entries {
        command: |h, c| unsafe { mp_life_command(h, c) },
        getters: [
            |h| unsafe { mp_life_current_time(h) },
            |h| unsafe { mp_life_duration(h) },
            |h| unsafe { mp_life_frames(h) },
        ],
    };
    let original = Entries {
        command: |h, c| unsafe {
            oracle_mp_life_command(
                h.cast(),
                OracleLifeCommand {
                    kind: c.kind,
                    looping: c.looping,
                    reconnecting: c.reconnecting,
                    pause: c.pause,
                    pos: c.pos,
                },
            );
        },
        getters: [
            |h| unsafe { oracle_mp_life_current_time(h.cast()) },
            |h| unsafe { oracle_mp_life_duration(h.cast()) },
            |h| unsafe { oracle_mp_life_frames(h.cast()) },
        ],
    };
    super::pair(
        criterion,
        "media_media_life/1000_seeks_and_reads",
        || playing(&rust),
        || playing(&original),
    );
}
