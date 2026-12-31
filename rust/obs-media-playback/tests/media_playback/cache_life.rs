//! Tier 1: the preload cache's public lifecycle and send glue
//! (`obs_media_playback::cache_life`) against a scripted cache that records
//! every step it calls. Each case gives the answers of the steps.

use core::ffi::c_void;

use obs_media_playback::cache_life::{
    AUDIO_PLANES, AudioLayout, CacheInner, CacheLifeHost, CacheMedia, CachePosition, INNER,
    audio_layout, command, current_time, duration, frames, free, init, preload_frame, seek_to,
    send_audio, send_video,
};
use obs_media_playback::cursor::{Next, Send};
use obs_media_playback::ffi::cache_life::MpCacheLifeHost;
use obs_media_playback::media_life::{
    KILL, LifeCommand, LifePreload, NO_MUTEX, NO_SEMAPHORE, NO_THREAD, NO_WAKE, PLAY, PLAY_PAUSE,
    PRELOAD, SEEK, STOP,
};

/// `AV_NOPTS_VALUE`.
const NO_PTS: i64 = i64::MIN;

/// One step the lifecycle called, with its arguments.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Call {
    InitMutexValue,
    InitMedia(CacheInner),
    OpenMedia,
    KeepCallbacks,
    Media,
    KeepMedia(CacheMedia),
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
    FreeMedia,
    VideoCount,
    FreeVideoFrame(usize),
    AudioCount,
    FreeAudioSegment(usize),
    FreeArrays,
    FreeStrings,
    DestroyMutex,
    DestroySem,
    HasWake,
    DestroyWake,
    Clear,
    Position,
    Frames,
    Duration,
    NextVideo(bool),
    NextAudio,
    HasVideoCb,
    HasAudioCb,
    SendVideo(Next),
    SendAudio(Next),
    VideoSent,
    AudioSent,
    Seek(i64),
    LogInvalidSeek,
}

/// A cache that answers from its script and records the calls.
#[derive(Clone, Debug)]
pub(crate) struct Script {
    pub media_ok: bool,
    pub open_ok: bool,
    pub mutex_ok: bool,
    pub sem_ok: bool,
    pub wake_ok: bool,
    pub thread_ok: bool,
    /// The opened inner media.
    pub media: CacheMedia,
    /// `thread_valid` as the cache has it; set_thread_valid() sets it.
    pub thread_valid: bool,
    pub has_wake: bool,
    pub preload: LifePreload,
    pub video_frames: usize,
    pub audio_segments: usize,
    pub position: CachePosition,
    pub frames: i64,
    pub duration: i64,
    pub next_video: Next,
    pub next_audio: Next,
    pub has_video_cb: bool,
    pub has_audio_cb: bool,
    pub seek_ok: bool,
    pub log: Vec<Call>,
}

impl Default for Script {
    fn default() -> Self {
        Self {
            media_ok: true,
            open_ok: true,
            mutex_ok: true,
            sem_ok: true,
            wake_ok: true,
            thread_ok: true,
            media: CacheMedia {
                duration: 5_000_000,
                has_video: true,
                has_audio: true,
            },
            thread_valid: false,
            has_wake: true,
            preload: LifePreload {
                request_preload: true,
                thread_valid: true,
                has_preload_cb: true,
            },
            video_frames: 0,
            audio_segments: 0,
            position: CachePosition {
                base_pts: 0,
                speed: 100,
            },
            frames: 50,
            duration: 5_000_000,
            next_video: Next::default(),
            next_audio: Next::default(),
            has_video_cb: true,
            has_audio_cb: true,
            seek_ok: true,
            log: Vec::new(),
        }
    }
}

impl CacheLifeHost for Script {
    fn init_mutex_value(&mut self) {
        self.log.push(Call::InitMutexValue);
    }
    fn init_media(&mut self, inner: CacheInner) -> bool {
        self.log.push(Call::InitMedia(inner));
        self.media_ok
    }
    fn open_media(&mut self) -> bool {
        self.log.push(Call::OpenMedia);
        self.open_ok
    }
    fn keep_callbacks(&mut self) {
        self.log.push(Call::KeepCallbacks);
    }
    fn media(&mut self) -> CacheMedia {
        self.log.push(Call::Media);
        self.media
    }
    fn keep_media(&mut self, media: CacheMedia) {
        self.log.push(Call::KeepMedia(media));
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
    fn free_media(&mut self) {
        self.log.push(Call::FreeMedia);
    }
    fn video_count(&mut self) -> usize {
        self.log.push(Call::VideoCount);
        self.video_frames
    }
    fn free_video_frame(&mut self, index: usize) {
        self.log.push(Call::FreeVideoFrame(index));
    }
    fn audio_count(&mut self) -> usize {
        self.log.push(Call::AudioCount);
        self.audio_segments
    }
    fn free_audio_segment(&mut self, index: usize) {
        self.log.push(Call::FreeAudioSegment(index));
    }
    fn free_arrays(&mut self) {
        self.log.push(Call::FreeArrays);
    }
    fn free_strings(&mut self) {
        self.log.push(Call::FreeStrings);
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
    fn clear(&mut self) {
        self.log.push(Call::Clear);
        // memset() of the cache.
        self.thread_valid = false;
        self.video_frames = 0;
        self.audio_segments = 0;
    }
    fn position(&mut self) -> CachePosition {
        self.log.push(Call::Position);
        self.position
    }
    fn frames(&mut self) -> i64 {
        self.log.push(Call::Frames);
        self.frames
    }
    fn duration(&mut self) -> i64 {
        self.log.push(Call::Duration);
        self.duration
    }
    fn next_video(&mut self, preload: bool) -> Next {
        self.log.push(Call::NextVideo(preload));
        self.next_video
    }
    fn next_audio(&mut self) -> Next {
        self.log.push(Call::NextAudio);
        self.next_audio
    }
    fn has_video_cb(&mut self) -> bool {
        self.log.push(Call::HasVideoCb);
        self.has_video_cb
    }
    fn has_audio_cb(&mut self) -> bool {
        self.log.push(Call::HasAudioCb);
        self.has_audio_cb
    }
    fn send_video(&mut self, next: Next) {
        self.log.push(Call::SendVideo(next));
    }
    fn send_audio(&mut self, next: Next) {
        self.log.push(Call::SendAudio(next));
    }
    fn video_sent(&mut self) {
        self.log.push(Call::VideoSent);
    }
    fn audio_sent(&mut self) {
        self.log.push(Call::AudioSent);
    }
    fn seek(&mut self, pos: i64) -> bool {
        self.log.push(Call::Seek(pos));
        self.seek_ok
    }
    fn log_invalid_seek(&mut self) {
        self.log.push(Call::LogInvalidSeek);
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
                <Script as CacheLifeHost>::$method(unsafe { script(o) } $(, $arg)*)
            }
        )*
    };
}

trampolines! {
    c_init_mutex_value => init_mutex_value();
    c_init_media => init_media(inner: CacheInner) -> bool;
    c_open_media => open_media() -> bool;
    c_keep_callbacks => keep_callbacks();
    c_media => media() -> CacheMedia;
    c_keep_media => keep_media(media: CacheMedia);
    c_start_clock => start_clock();
    c_init_mutex => init_mutex() -> bool;
    c_init_sem => init_sem() -> bool;
    c_init_wake => init_wake() -> bool;
    c_log_failed => log_failed(failure: i32);
    c_copy_source => copy_source();
    c_create_thread => create_thread() -> bool;
    c_set_thread_valid => set_thread_valid();
    c_lock => lock();
    c_unlock => unlock();
    c_wake => wake();
    c_control => control(command: LifeCommand);
    c_preload => preload() -> LifePreload;
    c_thread_valid => thread_valid() -> bool;
    c_join => join();
    c_free_media => free_media();
    c_video_count => video_count() -> usize;
    c_free_video_frame => free_video_frame(index: usize);
    c_audio_count => audio_count() -> usize;
    c_free_audio_segment => free_audio_segment(index: usize);
    c_free_arrays => free_arrays();
    c_free_strings => free_strings();
    c_destroy_mutex => destroy_mutex();
    c_destroy_sem => destroy_sem();
    c_has_wake => has_wake() -> bool;
    c_destroy_wake => destroy_wake();
    c_clear => clear();
    c_position => position() -> CachePosition;
    c_frames => frames() -> i64;
    c_duration => duration() -> i64;
    c_next_video => next_video(preload: bool) -> Next;
    c_next_audio => next_audio() -> Next;
    c_has_video_cb => has_video_cb() -> bool;
    c_has_audio_cb => has_audio_cb() -> bool;
    c_send_video => send_video(next: Next);
    c_send_audio => send_audio(next: Next);
    c_video_sent => video_sent();
    c_audio_sent => audio_sent();
    c_seek => seek(pos: i64) -> bool;
    c_log_invalid_seek => log_invalid_seek();
}

/// The C table of `script`, as `cache.c.h` builds it.
pub(crate) fn cache_life_table(script: &mut Script) -> MpCacheLifeHost {
    MpCacheLifeHost {
        opaque: (&raw mut *script).cast(),
        init_mutex_value: c_init_mutex_value,
        init_media: c_init_media,
        open_media: c_open_media,
        keep_callbacks: c_keep_callbacks,
        media: c_media,
        keep_media: c_keep_media,
        start_clock: c_start_clock,
        init_mutex: c_init_mutex,
        init_sem: c_init_sem,
        init_wake: c_init_wake,
        log_failed: c_log_failed,
        copy_source: c_copy_source,
        create_thread: c_create_thread,
        set_thread_valid: c_set_thread_valid,
        lock: c_lock,
        unlock: c_unlock,
        wake: c_wake,
        control: c_control,
        preload: c_preload,
        thread_valid: c_thread_valid,
        join: c_join,
        free_media: c_free_media,
        video_count: c_video_count,
        free_video_frame: c_free_video_frame,
        audio_count: c_audio_count,
        free_audio_segment: c_free_audio_segment,
        free_arrays: c_free_arrays,
        free_strings: c_free_strings,
        destroy_mutex: c_destroy_mutex,
        destroy_sem: c_destroy_sem,
        has_wake: c_has_wake,
        destroy_wake: c_destroy_wake,
        clear: c_clear,
        position: c_position,
        frames: c_frames,
        duration: c_duration,
        next_video: c_next_video,
        next_audio: c_next_audio,
        has_video_cb: c_has_video_cb,
        has_audio_cb: c_has_audio_cb,
        send_video: c_send_video,
        send_audio: c_send_audio,
        video_sent: c_video_sent,
        audio_sent: c_audio_sent,
        seek: c_seek,
        log_invalid_seek: c_log_invalid_seek,
    }
}

/// A request under the mutex, then the wake.
fn request(command: LifeCommand) -> [Call; 4] {
    [Call::Lock, Call::Control(command), Call::Unlock, Call::Wake]
}

/// The release after the thread ended, with no cached frames.
const RELEASE: [Call; 10] = [
    Call::FreeMedia,
    Call::VideoCount,
    Call::AudioCount,
    Call::FreeArrays,
    Call::FreeStrings,
    Call::DestroyMutex,
    Call::DestroySem,
    Call::HasWake,
    Call::DestroyWake,
    Call::Clear,
];

/// The free of a cache whose thread never started and that has nothing
/// cached.
fn free_without_thread() -> Vec<Call> {
    let mut log = Vec::new();
    log.extend(request(LifeCommand::of(STOP)));
    log.push(Call::ThreadValid);
    log.extend(RELEASE);
    log
}

/// The init up to (and with) the clock, the media opened.
fn opened(media: CacheMedia) -> Vec<Call> {
    vec![
        Call::InitMutexValue,
        Call::InitMedia(INNER),
        Call::OpenMedia,
        Call::KeepCallbacks,
        Call::Media,
        Call::KeepMedia(media),
        Call::StartClock,
    ]
}

#[test]
fn the_inner_media_is_a_full_decode_that_fills_the_cache() {
    assert_eq!(
        INNER,
        CacheInner {
            fill_callbacks: true,
            keep_preload_cb: false,
            keep_seek_cb: false,
            keep_stop_cb: false,
            full_decode: true,
        }
    );
}

#[test]
fn an_init_opens_the_media_keeps_it_then_starts_the_thread() {
    let mut s = Script::default();
    assert!(init(&mut s));

    let mut expected = opened(s.media);
    expected.extend([
        Call::InitMutex,
        Call::InitSem,
        Call::InitWake,
        Call::CopySource,
        Call::CreateThread,
        Call::SetThreadValid,
    ]);
    assert_eq!(s.log, expected);
    assert!(s.thread_valid);
}

#[test]
fn a_media_without_a_duration_in_its_header_keeps_0() {
    let mut s = Script {
        media: CacheMedia {
            duration: NO_PTS,
            has_video: false,
            has_audio: true,
        },
        ..Script::default()
    };
    assert!(init(&mut s));
    assert!(s.log.contains(&Call::KeepMedia(CacheMedia {
        duration: 0,
        has_video: false,
        has_audio: true,
    })));
}

#[test]
fn an_init_whose_media_fails_frees_the_cache_once() {
    let mut s = Script {
        media_ok: false,
        ..Script::default()
    };
    assert!(!init(&mut s));

    let mut expected = vec![Call::InitMutexValue, Call::InitMedia(INNER)];
    expected.extend(free_without_thread());
    assert_eq!(s.log, expected);
}

#[test]
fn an_init_whose_media_does_not_open_frees_the_cache_once() {
    let mut s = Script {
        open_ok: false,
        ..Script::default()
    };
    assert!(!init(&mut s));

    let mut expected = vec![
        Call::InitMutexValue,
        Call::InitMedia(INNER),
        Call::OpenMedia,
    ];
    expected.extend(free_without_thread());
    assert_eq!(s.log, expected);
}

#[test]
fn each_failure_after_the_open_is_warned_then_the_cache_freed_once() {
    type Fail = fn(&mut Script);
    let cases: [(Fail, i32, &[Call]); 4] = [
        (|s| s.mutex_ok = false, NO_MUTEX, &[Call::InitMutex]),
        (
            |s| s.sem_ok = false,
            NO_SEMAPHORE,
            &[Call::InitMutex, Call::InitSem],
        ),
        (
            |s| s.wake_ok = false,
            NO_WAKE,
            &[Call::InitMutex, Call::InitSem, Call::InitWake],
        ),
        (
            |s| s.thread_ok = false,
            NO_THREAD,
            &[
                Call::InitMutex,
                Call::InitSem,
                Call::InitWake,
                Call::CopySource,
                Call::CreateThread,
            ],
        ),
    ];
    for (fail, failure, steps) in cases {
        let mut s = Script::default();
        fail(&mut s);
        assert!(!init(&mut s), "failure {failure}");

        let mut expected = opened(s.media);
        expected.extend_from_slice(steps);
        expected.push(Call::LogFailed(failure));
        expected.extend(free_without_thread());
        assert_eq!(s.log, expected, "failure {failure}");
        assert_eq!(
            s.log.iter().filter(|c| **c == Call::Clear).count(),
            1,
            "failure {failure}"
        );
    }
}

#[test]
fn a_free_stops_kills_and_joins_the_thread_then_releases_every_frame() {
    let mut s = Script {
        thread_valid: true,
        video_frames: 2,
        audio_segments: 3,
        ..Script::default()
    };
    free(&mut s);

    let mut expected = Vec::new();
    expected.extend(request(LifeCommand::of(STOP)));
    expected.push(Call::ThreadValid);
    expected.extend(request(LifeCommand::of(KILL)));
    expected.extend([
        Call::Join,
        Call::FreeMedia,
        Call::VideoCount,
        Call::FreeVideoFrame(0),
        Call::FreeVideoFrame(1),
        Call::AudioCount,
        Call::FreeAudioSegment(0),
        Call::FreeAudioSegment(1),
        Call::FreeAudioSegment(2),
        Call::FreeArrays,
        Call::FreeStrings,
        Call::DestroyMutex,
        Call::DestroySem,
        Call::HasWake,
        Call::DestroyWake,
        Call::Clear,
    ]);
    assert_eq!(s.log, expected);
}

#[test]
fn a_free_without_a_thread_or_a_wake_event_joins_and_destroys_neither() {
    let mut s = Script {
        has_wake: false,
        ..Script::default()
    };
    free(&mut s);

    let mut expected = Vec::new();
    expected.extend(request(LifeCommand::of(STOP)));
    expected.push(Call::ThreadValid);
    expected.extend([
        Call::FreeMedia,
        Call::VideoCount,
        Call::AudioCount,
        Call::FreeArrays,
        Call::FreeStrings,
        Call::DestroyMutex,
        Call::DestroySem,
        Call::HasWake,
        Call::Clear,
    ]);
    assert_eq!(s.log, expected);
}

#[test]
fn each_request_is_made_under_the_mutex_then_wakes_the_thread() {
    let requests = [
        LifeCommand {
            looping: true,
            ..LifeCommand::of(PLAY)
        },
        LifeCommand {
            pause: true,
            ..LifeCommand::of(PLAY_PAUSE)
        },
        LifeCommand::of(STOP),
        LifeCommand {
            pos: 1234,
            ..LifeCommand::of(SEEK)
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
    for bits in 0..8_u8 {
        let gates = LifePreload {
            request_preload: bits & 1 != 0,
            thread_valid: bits & 2 != 0,
            has_preload_cb: bits & 4 != 0,
        };
        let mut s = Script {
            preload: gates,
            ..Script::default()
        };
        preload_frame(&mut s);

        let mut expected = vec![Call::Preload];
        if bits == 7 {
            expected.extend(request(LifeCommand::of(PRELOAD)));
        }
        assert_eq!(s.log, expected, "{gates:?}");
    }
}

#[test]
fn the_current_time_is_the_base_pts_unscaled_in_milliseconds() {
    let cases = [
        (0, 100, 0),
        (3_000_000_000, 100, 3_000),
        (3_000_000_000, 50, 1_500),
        (3_000_000_000, 200, 6_000),
        (99_999_999, 100, 99),
        // rounds toward 0, as C's division
        (-150_000_001, 100, -150),
    ];
    for (base_pts, speed, ms) in cases {
        let mut s = Script {
            position: CachePosition { base_pts, speed },
            ..Script::default()
        };
        assert_eq!(current_time(&mut s), ms, "{base_pts} at {speed}");
        assert_eq!(s.log, [Call::Lock, Call::Position, Call::Unlock]);
    }
}

#[test]
fn the_frame_count_and_the_duration_are_read_under_the_mutex() {
    let mut s = Script::default();
    assert_eq!(frames(&mut s), 50);
    assert_eq!(s.log, [Call::Lock, Call::Frames, Call::Unlock]);

    let mut s = Script::default();
    assert_eq!(duration(&mut s), 5_000_000);
    assert_eq!(s.log, [Call::Lock, Call::Duration, Call::Unlock]);
}

const fn next(send: Send) -> Next {
    Next {
        send,
        index: 7,
        timestamp: 123_456,
    }
}

#[test]
fn no_video_frame_due_sends_nothing() {
    for preload in [false, true] {
        let mut s = Script::default();
        send_video(&mut s, preload);
        assert_eq!(s.log, [Call::NextVideo(preload)]);
    }
}

#[test]
fn a_due_video_frame_goes_to_the_video_callback_then_the_cursor_moves_on() {
    let mut s = Script {
        next_video: next(Send::Frame),
        ..Script::default()
    };
    send_video(&mut s, false);
    assert_eq!(
        s.log,
        [
            Call::NextVideo(false),
            Call::HasVideoCb,
            Call::SendVideo(next(Send::Frame)),
            Call::Lock,
            Call::VideoSent,
            Call::Unlock,
        ]
    );
}

#[test]
fn without_a_video_callback_the_cursor_still_moves_on() {
    let mut s = Script {
        next_video: next(Send::Frame),
        has_video_cb: false,
        ..Script::default()
    };
    send_video(&mut s, false);
    assert_eq!(
        s.log,
        [
            Call::NextVideo(false),
            Call::HasVideoCb,
            Call::Lock,
            Call::VideoSent,
            Call::Unlock,
        ]
    );
}

#[test]
fn a_preloaded_frame_goes_to_the_seek_or_the_preload_callback_alone() {
    for send in [Send::Seek, Send::Preload] {
        let mut s = Script {
            next_video: next(send),
            has_video_cb: false,
            ..Script::default()
        };
        send_video(&mut s, true);
        assert_eq!(
            s.log,
            [Call::NextVideo(true), Call::SendVideo(next(send))],
            "{send:?}"
        );
    }
}

#[test]
fn only_a_due_audio_segment_is_sent() {
    for send in [Send::None, Send::Seek, Send::Preload] {
        let mut s = Script {
            next_audio: next(send),
            ..Script::default()
        };
        send_audio(&mut s);
        assert_eq!(s.log, [Call::NextAudio], "{send:?}");
    }
}

#[test]
fn a_due_audio_segment_goes_to_the_audio_callback_then_the_cursor_moves_on() {
    let mut s = Script {
        next_audio: next(Send::Frame),
        ..Script::default()
    };
    send_audio(&mut s);
    assert_eq!(
        s.log,
        [
            Call::NextAudio,
            Call::HasAudioCb,
            Call::SendAudio(next(Send::Frame)),
            Call::Lock,
            Call::AudioSent,
            Call::Unlock,
        ]
    );

    let mut s = Script {
        next_audio: next(Send::Frame),
        has_audio_cb: false,
        ..Script::default()
    };
    send_audio(&mut s);
    assert_eq!(
        s.log,
        [
            Call::NextAudio,
            Call::HasAudioCb,
            Call::Lock,
            Call::AudioSent,
            Call::Unlock,
        ]
    );
}

#[test]
fn a_seek_past_the_end_is_warned_after_the_unlock() {
    let mut s = Script::default();
    seek_to(&mut s, 2_000);
    assert_eq!(s.log, [Call::Lock, Call::Seek(2_000), Call::Unlock]);

    let mut s = Script {
        seek_ok: false,
        ..Script::default()
    };
    seek_to(&mut s, 9_000);
    assert_eq!(
        s.log,
        [
            Call::Lock,
            Call::Seek(9_000),
            Call::Unlock,
            Call::LogInvalidSeek
        ]
    );
}

fn layout(planes: usize, offsets: &[usize], sizes: &[usize]) -> AudioLayout {
    let mut l = AudioLayout {
        planes,
        ..AudioLayout::default()
    };
    l.offset[..offsets.len()].copy_from_slice(offsets);
    l.size[..sizes.len()].copy_from_slice(sizes);
    l
}

#[test]
fn packed_audio_is_one_copy_of_all_of_it() {
    // 2 channels of packed 16-bit, 480 frames
    assert_eq!(audio_layout(1, 1920, 4, 480), layout(1, &[0], &[1920]));
    // an unknown format has no planes
    assert_eq!(audio_layout(0, 0, 0, 480), layout(1, &[0], &[0]));
}

#[test]
fn planar_audio_lays_the_planes_back_to_back() {
    // 2 channels of planar float, 480 frames
    assert_eq!(
        audio_layout(2, 3840, 4, 480),
        layout(2, &[0, 1920], &[1920, 1920])
    );
    // 5.1 of planar 16-bit, 1024 frames
    assert_eq!(
        audio_layout(6, 12_288, 2, 1024),
        layout(
            6,
            &[0, 2048, 4096, 6144, 8192, 10_240],
            &[2048, 2048, 2048, 2048, 2048, 2048]
        )
    );
}

#[test]
fn planar_audio_stops_at_the_most_planes_a_segment_has() {
    let l = audio_layout(AUDIO_PLANES + 3, 0, 1, 10);
    assert_eq!(l.planes, AUDIO_PLANES);
    assert_eq!(l.offset[AUDIO_PLANES - 1], 10 * (AUDIO_PLANES - 1));
}
