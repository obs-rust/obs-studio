//! Tier 1 on the safe core: every call goes through [`AudioOutput`]'s raw
//! boundary. `open`/`connect`/`tick_for_test` are `unsafe` with documented
//! name/context/thread contracts, so the boundary calls sit inside
//! `unsafe` here — the fixture arguments (no worker, one driver, `'static`
//! name and context) are what satisfy them, argued once in the helpers
//! below.
//!
//! The no-worker fixtures make every tick explicit here: `os_*` timing and
//! the profiler/resampler symbols resolve into the oracle staticlib plus its
//! stubs, like the FFI-level Tier 1 file.
//!
use std::ptr;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Serializes the explicit-tick tests on no-worker fixtures: the shared
/// counters can still race across parallel test bodies (several
/// `tick_for_test(MAGIC)` calls at once).
static DRIVER: Mutex<()> = Mutex::new(());

use obs_c_oracle as _;
use obs_media_io::audio_io::AudioOutput;
use obs_media_io::ffi::audio_io::{
    audio_convert_info, audio_data, audio_output_data, audio_output_info,
};
use obs_util as _;

const FORMAT_FLOAT: i32 = 4;
const SPEAKERS_STEREO: i32 = 2;
/// Explicit-tick timestamps the counting callbacks accept; the real audio
/// thread's own ticks are ignored by checking `start_ts` against this.
const MAGIC: u64 = 0x1eaf_dead_beef;

static INPUT_CALLS: AtomicUsize = AtomicUsize::new(0);
static OUTPUT_CALLS: AtomicUsize = AtomicUsize::new(0);

fn lock_driver() -> std::sync::MutexGuard<'static, ()> {
    DRIVER.lock().unwrap_or_else(|e| e.into_inner())
}

fn reset_counts() {
    INPUT_CALLS.store(0, Ordering::SeqCst);
    OUTPUT_CALLS.store(0, Ordering::SeqCst);
}

unsafe extern "C" fn counting_input(
    _param: *mut core::ffi::c_void,
    start_ts: u64,
    end_ts: u64,
    new_ts: *mut u64,
    _active: u32,
    mixes: *mut audio_output_data,
) -> bool {
    if start_ts == MAGIC {
        INPUT_CALLS.fetch_add(1, Ordering::SeqCst);
        unsafe {
            *new_ts = end_ts;
            *(*mixes).data[0] = 0.5;
        }
    }
    true
}

unsafe extern "C" fn counting_output(
    _param: *mut core::ffi::c_void,
    _mix_idx: usize,
    _data: *mut audio_data,
) {
    OUTPUT_CALLS.fetch_add(1, Ordering::SeqCst);
}

fn stereo_info() -> audio_output_info {
    audio_output_info {
        name: c"core".as_ptr(),
        samples_per_sec: 48000,
        format: FORMAT_FLOAT,
        speakers: SPEAKERS_STEREO,
        input_callback: Some(counting_input),
        input_param: ptr::null_mut(),
    }
}

/// Fixture open: SAFETY — `info.name` is a `'static` C string and every
/// fixture has no worker, so no live worker ticks against these calls.
fn open_fixture(info: &audio_output_info) -> Box<AudioOutput> {
    unsafe { AudioOutput::open_no_worker(info) }.expect("open")
}

/// Fixture connect: SAFETY — the param points at a stack/heap context that
/// outlives the output's drop, and the callbacks tolerate this thread.
fn connect(
    out: &AudioOutput,
    mi: usize,
    conv: Option<&audio_convert_info>,
    cb: obs_media_io::ffi::audio_io::audio_output_callback_t,
    param: *mut core::ffi::c_void,
) -> bool {
    unsafe { out.connect(mi, conv, cb, param) }
}

/// Fixture tick: SAFETY — no-worker object, and `lock_driver()` serializes
/// the single driver across parallel test bodies.
fn drive(out: &AudioOutput, now: u64, prev: u64) {
    unsafe { out.tick_for_test(now, prev) };
}

/// Mutation guard: a tick must actually dispatch the output callback —
/// deleting the call site in `do_audio_output` fails this test.
#[test]
fn output_callback_runs_each_tick() {
    let _drive = lock_driver();
    reset_counts();
    let out = open_fixture(&stereo_info());
    assert!(connect(
        &out,
        0,
        None,
        Some(counting_output),
        ptr::null_mut()
    ));

    drive(&out, MAGIC + 21_000_000, MAGIC);

    assert_eq!(INPUT_CALLS.load(Ordering::SeqCst), 1);
    assert_eq!(OUTPUT_CALLS.load(Ordering::SeqCst), 1);
    assert!(out.active());
}

/// `input_callback == NULL`: the C calls the pointer unconditionally and
/// faults inside `input_and_output`. The port documents the deviation as a
/// no-op tick — it must never panic.
#[test]
fn tick_without_input_callback_is_noop() {
    let _drive = lock_driver();
    let mut info = stereo_info();
    info.input_callback = None;
    let out = open_fixture(&info);
    drive(&out, MAGIC + 21_000_000, MAGIC);
}

/// `callback == NULL` output input: the C accepts the connect and then
/// dereferences NULL on the next tick. The port accepts the connect (same
/// return value) but skips the dead call and keeps the input active —
/// documented deviation.
#[test]
fn null_output_callback_connects_and_stays_silent() {
    let _drive = lock_driver();
    reset_counts();
    let out = open_fixture(&stereo_info());
    assert!(connect(&out, 0, None, None, ptr::null_mut()));
    assert!(out.active());

    drive(&out, MAGIC + 21_000_000, MAGIC);
    assert_eq!(OUTPUT_CALLS.load(Ordering::SeqCst), 0);
}

/// An output callback may disconnect its own input mid-dispatch (the C's
/// recursive input_mutex exists exactly for this). The live-list walk must
/// not corrupt or double-run a remaining input.
#[test]
fn output_callback_may_disconnect_itself() {
    let _drive = lock_driver();
    struct Ctx {
        audio: *const AudioOutput,
        hits: AtomicUsize,
    }
    unsafe impl Sync for Ctx {}

    unsafe extern "C" fn self_disconnecting(
        param: *mut core::ffi::c_void,
        _mix_idx: usize,
        _data: *mut audio_data,
    ) {
        let ctx = unsafe { &*(param as *const Ctx) };
        ctx.hits.fetch_add(1, Ordering::SeqCst);
        // SAFETY: `param` is this fixture's `ctx`, valid until drop.
        unsafe { &*ctx.audio }.disconnect(0, Some(self_disconnecting), param);
    }

    let out = Box::new(open_fixture(&stereo_info()));
    let ctx = Ctx {
        audio: &**out,
        hits: AtomicUsize::new(0),
    };
    assert!(connect(
        &out,
        0,
        None,
        Some(self_disconnecting),
        &ctx as *const Ctx as *mut core::ffi::c_void
    ));

    drive(&out, MAGIC + 21_000_000, MAGIC);

    assert_eq!(ctx.hits.load(Ordering::SeqCst), 1);
    assert!(!out.active());
    // `ctx` stays live in this frame until here: the callback param points at it.
    let _ = &ctx;
}

/// An output callback may connect a new input mid-dispatch (recursive lock
/// again); the new input is appended and gets its first callback on the
/// NEXT tick, like the C's fixed loop bound.
#[test]
fn output_callback_may_connect_a_new_input() {
    let _drive = lock_driver();
    struct Ctx {
        audio: *const AudioOutput,
        second: AtomicUsize,
    }
    unsafe impl Sync for Ctx {}

    unsafe extern "C" fn second_cb(
        param: *mut core::ffi::c_void,
        _mix_idx: usize,
        _data: *mut audio_data,
    ) {
        let ctx = unsafe { &*(param as *const Ctx) };
        ctx.second.fetch_add(1, Ordering::SeqCst);
    }

    unsafe extern "C" fn connector(
        param: *mut core::ffi::c_void,
        _mix_idx: usize,
        _data: *mut audio_data,
    ) {
        let ctx = unsafe { &*(param as *const Ctx) };
        // SAFETY: `param` is this fixture's `ctx`, valid until drop; this
        // is a same-thread re-entrant connect under the held lock.
        unsafe { (&*ctx.audio).connect(0, None, Some(second_cb), param) };
    }

    let out = Box::new(open_fixture(&stereo_info()));
    let ctx = Box::new(Ctx {
        audio: &**out,
        second: AtomicUsize::new(0),
    });
    let param = &*ctx as *const Ctx as *mut core::ffi::c_void;
    assert!(connect(&out, 0, None, Some(connector), param));

    drive(&out, MAGIC + 21_000_000, MAGIC);
    // C's loop bound is fixed at dispatch start: the appended input is not
    // invoked this tick.
    assert_eq!(ctx.second.load(Ordering::SeqCst), 0);

    drive(&out, MAGIC + 42_000_000, MAGIC);
    assert!(ctx.second.load(Ordering::SeqCst) >= 1);
    // `ctx` must outlive the last tick: the callback param points at it.
    let _ = &ctx;
}

/// The clamp pass: an unclamped input (allow_clipping=false, the default)
/// sees the [-1,1] clamped buffer with NaN folded to 0; an allow_clipping
/// input sees the raw unclamped copy. Deleting the clamp fails this test.
#[test]
fn clamping_respects_allow_clipping() {
    let _drive = lock_driver();
    static SEEN: [AtomicUsize; 2] = [AtomicUsize::new(0), AtomicUsize::new(0)];

    unsafe extern "C" fn writing_input(
        _param: *mut core::ffi::c_void,
        start_ts: u64,
        end_ts: u64,
        new_ts: *mut u64,
        _active: u32,
        mixes: *mut audio_output_data,
    ) -> bool {
        if start_ts == MAGIC {
            unsafe {
                *new_ts = end_ts;
                (*mixes).data[0].add(0).write(2.5);
                (*mixes).data[0].add(1).write(f32::NAN);
            }
        }
        true
    }

    fn record(slot: usize, _mix_idx: usize, data: *mut audio_data, dst: &AtomicUsize) {
        let bits = unsafe { *(*data).data[0].cast::<f32>() }.to_bits() as usize;
        dst.store(bits, Ordering::SeqCst);
        let _ = slot;
    }

    unsafe extern "C" fn clipped_cb(
        _param: *mut core::ffi::c_void,
        mix_idx: usize,
        data: *mut audio_data,
    ) {
        record(0, mix_idx, data, &SEEN[0]);
    }

    unsafe extern "C" fn raw_cb(
        _param: *mut core::ffi::c_void,
        mix_idx: usize,
        data: *mut audio_data,
    ) {
        record(1, mix_idx, data, &SEEN[1]);
    }

    let mut info = stereo_info();
    info.input_callback = Some(writing_input);
    let out = open_fixture(&info);
    assert!(connect(&out, 0, None, Some(clipped_cb), ptr::null_mut()));
    let conv = audio_convert_info {
        samples_per_sec: 0,
        format: 0,
        speakers: 0,
        allow_clipping: true,
    };
    assert!(connect(&out, 0, Some(&conv), Some(raw_cb), ptr::null_mut()));

    drive(&out, MAGIC + 21_000_000, MAGIC);

    assert_eq!(SEEN[0].load(Ordering::SeqCst), 1.0f32.to_bits() as usize);
    assert_eq!(SEEN[1].load(Ordering::SeqCst), 2.5f32.to_bits() as usize);
}

#[test]
fn blocked_output_allows_other_mix_changes_but_disconnect_drains() {
    use std::sync::{Barrier, mpsc};
    use std::time::{Duration, Instant};

    unsafe extern "C" fn block(param: *mut core::ffi::c_void, _: usize, _: *mut audio_data) {
        // SAFETY: the scoped driver joins before the barrier goes away.
        let gate = unsafe { &*param.cast::<Barrier>() };
        gate.wait();
        gate.wait();
    }

    let _driver = lock_driver();
    let gate = Barrier::new(2);
    let param = || ptr::from_ref(&gate).cast_mut().cast();
    let out = open_fixture(&stereo_info());
    assert!(connect(&out, 0, None, Some(block), param()));
    let (changed, change) = mpsc::channel();
    let (started, start) = mpsc::channel();
    let (done, drain) = mpsc::channel();
    std::thread::scope(|scope| {
        scope.spawn(|| drive(&out, 2, 1));
        gate.wait();
        scope.spawn(|| {
            started.send(()).unwrap();
            out.disconnect(0, Some(block), param());
            done.send(()).unwrap();
        });
        start.recv().unwrap();
        scope.spawn(|| {
            let before = Instant::now();
            let ok = connect(&out, 1, None, Some(counting_output), ptr::null_mut());
            out.disconnect(1, Some(counting_output), ptr::null_mut());
            changed.send((ok, before.elapsed())).unwrap();
        });
        let result = change.recv_timeout(Duration::from_secs(1));
        let early = drain.recv_timeout(Duration::from_millis(20));
        gate.wait();
        let (ok, elapsed) = result.unwrap_or_else(|_| change.recv().unwrap());
        eprintln!("mix 1 connect + disconnect: {elapsed:?}");
        assert!(ok && result.is_ok(), "mix 1 waited for mix 0");
        assert_eq!(early, Err(mpsc::RecvTimeoutError::Timeout));
        drain.recv_timeout(Duration::from_secs(1)).unwrap();
    });
    assert!(!out.active());
}

#[test]
fn removal_revisits_live_index_and_defers_replacement() {
    struct State<'a> {
        out: &'a AudioOutput,
        calls: AtomicUsize,
    }
    unsafe extern "C" fn edit(param: *mut core::ffi::c_void, _: usize, _: *mut audio_data) {
        // SAFETY: state spans both synchronous ticks.
        let state = unsafe { &*param.cast::<State<'_>>() };
        if state.calls.fetch_add(1, Ordering::Relaxed) == 0 {
            state.out.disconnect(0, None, ptr::null_mut());
            state.out.disconnect(0, None, param);
            connect(state.out, 0, None, Some(counting_output), ptr::null_mut());
        }
    }

    let _driver = lock_driver();
    reset_counts();
    let out = open_fixture(&stereo_info());
    let state = State {
        out: &out,
        calls: AtomicUsize::new(0),
    };
    let param = ptr::from_ref(&state).cast_mut().cast();
    assert!(connect(&out, 0, None, None, ptr::null_mut()));
    assert!(connect(&out, 0, None, None, param));
    assert!(connect(&out, 0, None, Some(edit), param));
    drive(&out, MAGIC + 1, MAGIC);
    assert_eq!(state.calls.load(Ordering::Relaxed), 2);
    assert_eq!(OUTPUT_CALLS.load(Ordering::SeqCst), 0);
    drive(&out, MAGIC + 2, MAGIC);
    assert_eq!(OUTPUT_CALLS.load(Ordering::SeqCst), 1);
    out.disconnect(0, Some(edit), param);
}

#[test]
fn external_disconnect_drains_even_after_resampled_callback_removes_itself() {
    use std::sync::{Barrier, mpsc};
    use std::time::Duration;

    struct State<'a> {
        out: &'a AudioOutput,
        gate: Barrier,
        returned: AtomicUsize,
    }

    unsafe extern "C" fn remove(param: *mut core::ffi::c_void, _: usize, data: *mut audio_data) {
        // SAFETY: state lives through the scoped driver and data is valid
        // through callback return, including after self-disconnect.
        let state = unsafe { &*param.cast::<State<'_>>() };
        state.out.disconnect(0, Some(remove), param);
        state.gate.wait();
        state.gate.wait();
        let sample = unsafe { (*data).data[0].cast::<f32>().read_unaligned() };
        state
            .returned
            .store(usize::from(sample == 0.5), Ordering::Release);
    }

    let _driver = lock_driver();
    let out = open_fixture(&stereo_info());
    let state = State {
        out: &out,
        gate: Barrier::new(2),
        returned: AtomicUsize::new(0),
    };
    let param = || ptr::from_ref(&state).cast_mut().cast();
    let conv = audio_convert_info {
        samples_per_sec: 24_000,
        format: FORMAT_FLOAT,
        speakers: SPEAKERS_STEREO,
        allow_clipping: false,
    };
    assert!(connect(&out, 0, Some(&conv), Some(remove), param()));
    let (started, start) = mpsc::channel();
    let (done, drain) = mpsc::channel();
    std::thread::scope(|scope| {
        scope.spawn(|| drive(&out, MAGIC + 1, MAGIC));
        state.gate.wait();
        scope.spawn(|| {
            started.send(()).unwrap();
            out.disconnect(0, Some(remove), param());
            done.send(state.returned.load(Ordering::Acquire)).unwrap();
        });
        start.recv().unwrap();
        let early = drain.recv_timeout(Duration::from_millis(20));
        state.gate.wait();
        assert_eq!(early, Err(mpsc::RecvTimeoutError::Timeout));
        assert_eq!(drain.recv_timeout(Duration::from_secs(1)).unwrap(), 1);
    });
}
