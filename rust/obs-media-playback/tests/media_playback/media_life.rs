//! Tier 1: the media's public lifecycle (`obs_media_playback::media_life`)
//! against a scripted media that records every step it calls. Each case
//! gives the answers of the steps.

use core::ffi::c_void;

use obs_media_playback::ffi::media_life::MpLifeHost;
use obs_media_playback::media_life::{
    KILL, LifeCommand, LifeFacts, LifeHost, LifeOptions, LifePosition, LifePreload, LifeSettings,
    NO_MUTEX, NO_SEMAPHORE, NO_THREAD, NO_WAKE, PLAY, PLAY_PAUSE, PRELOAD, SEEK, STOP, command,
    current_time, duration, frames, free, init, normalize, preload_frame,
};

/// `AV_NOPTS_VALUE`.
const NO_PTS: i64 = i64::MIN;

/// One step the lifecycle called, with its arguments.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Call {
    Options,
    Prepare(LifeSettings),
    RegisterFfmpeg,
    StartClock,
    InitMutex,
    InitSem,
    InitWake,
    LogFailed(i32),
    CopySource,
    CreateThread,
    SetThreadValid,
    Lock,
    Unlock,
    Wake,
    Control(LifeCommand),
    Preload,
    ThreadValid,
    Join,
    FreeDecoders,
    FreePackets,
    CloseInput,
    DestroyMutex,
    DestroySem,
    HasWake,
    DestroyWake,
    FreeScaler,
    FreeStrings,
    Clear,
    Position,
    Facts,
    LogNoVideo,
    LogEstimate,
}

/// A media that answers from its script and records the calls.
#[derive(Clone, Debug)]
pub(crate) struct Script {
    pub options: LifeOptions,
    pub mutex_ok: bool,
    pub sem_ok: bool,
    pub wake_ok: bool,
    pub thread_ok: bool,
    /// `thread_valid` as the media has it; set_thread_valid() sets it.
    pub thread_valid: bool,
    pub has_wake: bool,
    pub preload: LifePreload,
    pub position: LifePosition,
    pub facts: LifeFacts,
    pub log: Vec<Call>,
}

impl Default for Script {
    fn default() -> Self {
        Self {
            options: LifeOptions {
                is_local_file: true,
                full_decode: false,
                measure_duration: true,
                speed: 100,
            },
            mutex_ok: true,
            sem_ok: true,
            wake_ok: true,
            thread_ok: true,
            thread_valid: false,
            has_wake: true,
            preload: LifePreload {
                request_preload: true,
                thread_valid: true,
                has_preload_cb: true,
            },
            position: LifePosition {
                base_pts: 0,
                speed: 100,
                start_time: 0,
            },
            facts: LifeFacts {
                has_fmt: true,
                video_index: 0,
                nb_frames: 300,
                rate_num: 30,
                rate_den: 1,
                header_duration: 10_000_000,
                measured_duration: 0,
                measured_frames: 0,
            },
            log: Vec::new(),
        }
    }
}

impl LifeHost for Script {
    fn options(&mut self) -> LifeOptions {
        self.log.push(Call::Options);
        self.options
    }
    fn prepare(&mut self, settings: LifeSettings) {
        self.log.push(Call::Prepare(settings));
        // memset() of the media.
        self.thread_valid = false;
    }
    fn register_ffmpeg(&mut self) {
        self.log.push(Call::RegisterFfmpeg);
    }
    fn start_clock(&mut self) {
        self.log.push(Call::StartClock);
    }
    fn init_mutex(&mut self) -> bool {
        self.log.push(Call::InitMutex);
        self.mutex_ok
    }
    fn init_sem(&mut self) -> bool {
        self.log.push(Call::InitSem);
        self.sem_ok
    }
    fn init_wake(&mut self) -> bool {
        self.log.push(Call::InitWake);
        self.wake_ok
    }
    fn log_failed(&mut self, failure: i32) {
        self.log.push(Call::LogFailed(failure));
    }
    fn copy_source(&mut self) {
        self.log.push(Call::CopySource);
    }
    fn create_thread(&mut self) -> bool {
        self.log.push(Call::CreateThread);
        self.thread_ok
    }
    fn set_thread_valid(&mut self) {
        self.log.push(Call::SetThreadValid);
        self.thread_valid = true;
    }
    fn lock(&mut self) {
        self.log.push(Call::Lock);
    }
    fn unlock(&mut self) {
        self.log.push(Call::Unlock);
    }
    fn wake(&mut self) {
        self.log.push(Call::Wake);
    }
    fn control(&mut self, command: LifeCommand) {
        self.log.push(Call::Control(command));
    }
    fn preload(&mut self) -> LifePreload {
        self.log.push(Call::Preload);
        self.preload
    }
    fn thread_valid(&mut self) -> bool {
        self.log.push(Call::ThreadValid);
        self.thread_valid
    }
    fn join(&mut self) {
        self.log.push(Call::Join);
    }
    fn free_decoders(&mut self) {
        self.log.push(Call::FreeDecoders);
    }
    fn free_packets(&mut self) {
        self.log.push(Call::FreePackets);
    }
    fn close_input(&mut self) {
        self.log.push(Call::CloseInput);
    }
    fn destroy_mutex(&mut self) {
        self.log.push(Call::DestroyMutex);
    }
    fn destroy_sem(&mut self) {
        self.log.push(Call::DestroySem);
    }
    fn has_wake(&mut self) -> bool {
        self.log.push(Call::HasWake);
        self.has_wake
    }
    fn destroy_wake(&mut self) {
        self.log.push(Call::DestroyWake);
    }
    fn free_scaler(&mut self) {
        self.log.push(Call::FreeScaler);
    }
    fn free_strings(&mut self) {
        self.log.push(Call::FreeStrings);
    }
    fn clear(&mut self) {
        self.log.push(Call::Clear);
        self.thread_valid = false;
    }
    fn position(&mut self) -> LifePosition {
        self.log.push(Call::Position);
        self.position
    }
    fn facts(&mut self) -> LifeFacts {
        self.log.push(Call::Facts);
        self.facts
    }
    fn log_no_video(&mut self) {
        self.log.push(Call::LogNoVideo);
    }
    fn log_estimate(&mut self) {
        self.log.push(Call::LogEstimate);
    }
}

/// # Safety
///
/// `o` is the table's opaque, a `Script` used by no one else during the
/// call.
unsafe fn script<'a>(o: *mut c_void) -> &'a mut Script {
    // SAFETY: the caller's contract.
    unsafe { &mut *o.cast::<Script>() }
}

macro_rules! trampolines {
    ($($name:ident => $method:ident($($arg:ident: $ty:ty),*) $(-> $ret:ty)?;)*) => {
        $(
            unsafe extern "C" fn $name(o: *mut c_void $(, $arg: $ty)*) $(-> $ret)? {
                // SAFETY: the table's opaque is the script.
                <Script as LifeHost>::$method(unsafe { script(o) } $(, $arg)*)
            }
        )*
    };
}

trampolines! {
    l_options => options() -> LifeOptions;
    l_prepare => prepare(settings: LifeSettings);
    l_register_ffmpeg => register_ffmpeg();
    l_start_clock => start_clock();
    l_init_mutex => init_mutex() -> bool;
    l_init_sem => init_sem() -> bool;
    l_init_wake => init_wake() -> bool;
    l_log_failed => log_failed(failure: i32);
    l_copy_source => copy_source();
    l_create_thread => create_thread() -> bool;
    l_set_thread_valid => set_thread_valid();
    l_lock => lock();
    l_unlock => unlock();
    l_wake => wake();
    l_control => control(command: LifeCommand);
    l_preload => preload() -> LifePreload;
    l_thread_valid => thread_valid() -> bool;
    l_join => join();
    l_free_decoders => free_decoders();
    l_free_packets => free_packets();
    l_close_input => close_input();
    l_destroy_mutex => destroy_mutex();
    l_destroy_sem => destroy_sem();
    l_has_wake => has_wake() -> bool;
    l_destroy_wake => destroy_wake();
    l_free_scaler => free_scaler();
    l_free_strings => free_strings();
    l_clear => clear();
    l_position => position() -> LifePosition;
    l_facts => facts() -> LifeFacts;
    l_log_no_video => log_no_video();
    l_log_estimate => log_estimate();
}

/// The C table of `script`, as `media.c.h` builds it.
pub(crate) fn life_table(script: &mut Script) -> MpLifeHost {
    MpLifeHost {
        opaque: (&raw mut *script).cast(),
        options: l_options,
        prepare: l_prepare,
        register_ffmpeg: l_register_ffmpeg,
        start_clock: l_start_clock,
        init_mutex: l_init_mutex,
        init_sem: l_init_sem,
        init_wake: l_init_wake,
        log_failed: l_log_failed,
        copy_source: l_copy_source,
        create_thread: l_create_thread,
        set_thread_valid: l_set_thread_valid,
        lock: l_lock,
        unlock: l_unlock,
        wake: l_wake,
        control: l_control,
        preload: l_preload,
        thread_valid: l_thread_valid,
        join: l_join,
        free_decoders: l_free_decoders,
        free_packets: l_free_packets,
        close_input: l_close_input,
        destroy_mutex: l_destroy_mutex,
        destroy_sem: l_destroy_sem,
        has_wake: l_has_wake,
        destroy_wake: l_destroy_wake,
        free_scaler: l_free_scaler,
        free_strings: l_free_strings,
        clear: l_clear,
        position: l_position,
        facts: l_facts,
        log_no_video: l_log_no_video,
        log_estimate: l_log_estimate,
    }
}

/// A request under the mutex, then the wake.
fn request(command: LifeCommand) -> [Call; 4] {
    [Call::Lock, Call::Control(command), Call::Unlock, Call::Wake]
}

/// The release after the thread ended.
const RELEASE: [Call; 9] = [
    Call::FreeDecoders,
    Call::FreePackets,
    Call::CloseInput,
    Call::DestroyMutex,
    Call::DestroySem,
    Call::HasWake,
    Call::DestroyWake,
    Call::FreeScaler,
    Call::FreeStrings,
];

/// The log of a free whose media has no thread.
fn free_without_thread() -> Vec<Call> {
    let mut log = request(LifeCommand::of(STOP)).to_vec();
    log.push(Call::ThreadValid);
    log.extend(RELEASE);
    log.push(Call::Clear);
    log
}

fn options(is_local_file: bool, full_decode: bool, measure: bool, speed: i32) -> LifeOptions {
    LifeOptions {
        is_local_file,
        full_decode,
        measure_duration: measure,
        speed,
    }
}

#[test]
fn a_local_file_keeps_a_speed_from_1_to_200() {
    for speed in [1, 50, 100, 200] {
        assert_eq!(normalize(options(true, false, false, speed)).speed, speed);
    }
}

#[test]
fn a_speed_outside_1_to_200_or_outside_a_local_file_is_100() {
    for speed in [i32::MIN, -1, 0, 201, i32::MAX] {
        assert_eq!(normalize(options(true, false, false, speed)).speed, 100);
    }
    assert_eq!(normalize(options(false, false, false, 50)).speed, 100);
}

#[test]
fn only_a_local_file_not_decoded_whole_measures_its_duration() {
    assert!(normalize(options(true, false, true, 100)).measure_duration);
    assert!(!normalize(options(false, false, true, 100)).measure_duration);
    assert!(!normalize(options(true, true, true, 100)).measure_duration);
    assert!(!normalize(options(true, false, false, 100)).measure_duration);
}

#[test]
fn init_sets_the_media_up_and_starts_its_thread() {
    let mut s = Script::default();
    assert!(init(&mut s));
    assert_eq!(
        s.log,
        [
            Call::Options,
            Call::Prepare(LifeSettings {
                speed: 100,
                measure_duration: true,
            }),
            Call::RegisterFfmpeg,
            Call::StartClock,
            Call::InitMutex,
            Call::InitSem,
            Call::InitWake,
            Call::CopySource,
            Call::CreateThread,
            Call::SetThreadValid,
        ]
    );
}

#[test]
fn a_full_decode_starts_no_thread() {
    let mut s = Script {
        options: options(true, true, true, 150),
        ..Script::default()
    };
    assert!(init(&mut s));
    assert_eq!(
        s.log,
        [
            Call::Options,
            Call::Prepare(LifeSettings {
                speed: 150,
                measure_duration: false,
            }),
            Call::RegisterFfmpeg,
            Call::StartClock,
            Call::InitMutex,
            Call::InitSem,
            Call::InitWake,
            Call::CopySource,
        ]
    );
}

/// The log of an init that failed at `failure`, after `steps`, then freed
/// the media again.
fn failed_init(script: Script) -> Vec<Call> {
    let mut s = script;
    assert!(!init(&mut s));
    s.log
}

#[test]
fn each_failed_step_of_init_warns_and_frees_the_media() {
    let cases = [
        (
            Script {
                mutex_ok: false,
                ..Script::default()
            },
            vec![Call::InitMutex],
            NO_MUTEX,
        ),
        (
            Script {
                sem_ok: false,
                ..Script::default()
            },
            vec![Call::InitMutex, Call::InitSem],
            NO_SEMAPHORE,
        ),
        (
            Script {
                wake_ok: false,
                ..Script::default()
            },
            vec![Call::InitMutex, Call::InitSem, Call::InitWake],
            NO_WAKE,
        ),
        (
            Script {
                thread_ok: false,
                ..Script::default()
            },
            vec![
                Call::InitMutex,
                Call::InitSem,
                Call::InitWake,
                Call::CopySource,
                Call::CreateThread,
            ],
            NO_THREAD,
        ),
    ];
    for (script, steps, failure) in cases {
        let mut want = vec![
            Call::Options,
            Call::Prepare(LifeSettings {
                speed: 100,
                measure_duration: true,
            }),
            Call::RegisterFfmpeg,
            Call::StartClock,
        ];
        want.extend(steps);
        want.push(Call::LogFailed(failure));
        want.extend(free_without_thread());
        assert_eq!(failed_init(script), want, "failure {failure}");
    }
}

#[test]
fn free_stops_kills_and_joins_the_thread_then_releases_the_media() {
    let mut s = Script {
        thread_valid: true,
        ..Script::default()
    };
    free(&mut s);
    let mut want = request(LifeCommand::of(STOP)).to_vec();
    want.push(Call::ThreadValid);
    want.extend(request(LifeCommand::of(KILL)));
    want.push(Call::Join);
    want.extend(RELEASE);
    want.push(Call::Clear);
    assert_eq!(s.log, want);
}

#[test]
fn free_without_a_thread_joins_nothing_and_without_a_wake_event_destroys_none() {
    let mut s = Script {
        has_wake: false,
        ..Script::default()
    };
    free(&mut s);
    let want: Vec<Call> = free_without_thread()
        .into_iter()
        .filter(|c| *c != Call::DestroyWake)
        .collect();
    assert_eq!(s.log, want);
}

#[test]
fn each_request_runs_under_the_mutex_then_wakes_the_thread() {
    let requests = [
        LifeCommand {
            kind: PLAY,
            looping: true,
            reconnecting: true,
            ..LifeCommand::default()
        },
        LifeCommand {
            kind: PLAY_PAUSE,
            pause: true,
            ..LifeCommand::default()
        },
        LifeCommand::of(STOP),
        LifeCommand {
            kind: SEEK,
            pos: 12_345,
            ..LifeCommand::default()
        },
    ];
    for r in requests {
        let mut s = Script::default();
        command(&mut s, r);
        assert_eq!(s.log, request(r));
    }
}

#[test]
fn a_preload_needs_a_request_a_thread_and_a_callback() {
    let mut s = Script::default();
    preload_frame(&mut s);
    let mut want = vec![Call::Preload];
    want.extend(request(LifeCommand::of(PRELOAD)));
    assert_eq!(s.log, want);

    for gates in [
        LifePreload {
            request_preload: false,
            thread_valid: true,
            has_preload_cb: true,
        },
        LifePreload {
            request_preload: true,
            thread_valid: false,
            has_preload_cb: true,
        },
        LifePreload {
            request_preload: true,
            thread_valid: true,
            has_preload_cb: false,
        },
    ] {
        let mut s = Script {
            preload: gates,
            ..Script::default()
        };
        preload_frame(&mut s);
        assert_eq!(s.log, [Call::Preload], "{gates:?}");
    }
}

#[test]
fn the_current_time_is_read_under_the_mutex_from_the_start_time() {
    let mut s = Script {
        position: LifePosition {
            base_pts: 5_000_000_000,
            speed: 200,
            start_time: 1_000_000,
        },
        ..Script::default()
    };
    let t = current_time(&mut s);
    assert_eq!(
        t,
        obs_media_playback::clock::position_ms(5_000_000_000, 200, 1_000_000)
    );
    assert_eq!(s.log, [Call::Lock, Call::Position, Call::Unlock]);
}

#[test]
fn the_duration_is_0_before_the_media_is_open() {
    let mut s = Script {
        facts: LifeFacts {
            has_fmt: false,
            ..Script::default().facts
        },
        ..Script::default()
    };
    assert_eq!(duration(&mut s), 0);
    assert_eq!(s.log, [Call::Lock, Call::Facts, Call::Unlock]);
}

#[test]
fn the_duration_is_the_longer_of_the_header_and_the_measured_one() {
    let mut s = Script {
        facts: LifeFacts {
            header_duration: 1_000,
            measured_duration: 2_500,
            ..Script::default().facts
        },
        ..Script::default()
    };
    assert_eq!(
        duration(&mut s),
        obs_media_playback::clock::duration(1_000, 2_500)
    );

    let mut s = Script {
        facts: LifeFacts {
            header_duration: NO_PTS,
            measured_duration: 0,
            ..Script::default().facts
        },
        ..Script::default()
    };
    assert_eq!(duration(&mut s), 0);
}

#[test]
fn the_frame_count_is_0_before_the_media_is_open() {
    let mut s = Script {
        facts: LifeFacts {
            has_fmt: false,
            ..Script::default().facts
        },
        ..Script::default()
    };
    assert_eq!(frames(&mut s), 0);
    assert_eq!(s.log, [Call::Lock, Call::Facts, Call::Unlock]);
}

#[test]
fn the_frame_count_without_a_video_stream_is_0_with_a_warning_after_the_unlock() {
    let mut s = Script {
        facts: LifeFacts {
            video_index: -1,
            ..Script::default().facts
        },
        ..Script::default()
    };
    assert_eq!(frames(&mut s), 0);
    assert_eq!(
        s.log,
        [Call::Lock, Call::Facts, Call::Unlock, Call::LogNoVideo]
    );
}

#[test]
fn the_header_frame_count_is_given_without_a_note() {
    let mut s = Script::default();
    assert_eq!(frames(&mut s), 300);
    assert_eq!(s.log, [Call::Lock, Call::Facts, Call::Unlock]);
}

#[test]
fn without_a_header_frame_count_it_is_estimated_with_a_note() {
    let mut s = Script {
        facts: LifeFacts {
            nb_frames: 0,
            header_duration: 10_000_000,
            rate_num: 30,
            rate_den: 1,
            ..Script::default().facts
        },
        ..Script::default()
    };
    assert_eq!(
        frames(&mut s),
        obs_media_playback::clock::frames(0, 10_000_000, 30, 1, 0)
    );
    assert_eq!(
        s.log,
        [Call::Lock, Call::Facts, Call::Unlock, Call::LogEstimate]
    );
}
