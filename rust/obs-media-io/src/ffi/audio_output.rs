//! `libobs/media-io/audio-io.c`: the audio output object, its per-mix input
//! lists, and the audio thread that drives them, over the same libobs
//! platform calls the C makes (`os_*` timing, `audio_resampler_*` and
//! the profiler hooks resolve when the staticlib links into libobs, and under
//! `cargo test` into the oracle's real POSIX threading build plus its stubs).
//!
//! Layout notes carried over from the C: for a non-planar format the input
//! callback gets one `data` pointer per output and writes interleaved frames
//! across all channel rows of `mix.buffer`, so the clamp pass works on
//! `frames * block_size` bytes starting at a plane row — it deliberately
//! walks past the row boundary into the following rows. The C does the same
//! arithmetic on `float *`.
//!
//! Ownership (fork PR #35 review): `AudioOutput` is the owner — it holds the
//! `JoinHandle` — and `Shared` is the state the audio thread and concurrent
//! `connect`/`disconnect` callers reach at the same time. No `&mut
//! AudioOutput` and no `&mut Shared` is ever created after `open`; the worker
//! gets a `&Shared` for its whole life and every mutation goes through the
//! recursive `input_mutex` plus `UnsafeCell`, scoped to a single statement.
//! `Shared` is heap-allocated before the pthread mutex is initialized, so the
//! mutex is created at its final address (POSIX forbids moving an
//! initialized mutex).
//!
//! Why this is in `ffi` (#294): every tick calls C function pointers (the
//! input and output callbacks), `audio_resampler_*` handles and libobs
//! `os_*`/profiler symbols, and the audio thread shares state with FFI
//! callers, so `Shared` carries `UnsafeCell`s behind the lock — the C does
//! the same with `pthread_mutex_*` on the same fields. The safe header
//! inlines stay in `crate::audio_io`, which re-exports this module. All unsafe
//! stays in single-statement accessors with SAFETY comments. The raw
//! C-shaped boundary — `open`/`open_no_worker`/`connect`/`tick_for_test` —
//! is `unsafe` with documented name/context/thread contracts; `disconnect`,
//! `active` and drop retain nothing new and stay safe.
//!
//! Documented deviations from the C (all unreachable-but-defined inputs):
//! - `input_callback == NULL`: the C calls the pointer unconditionally and
//!   faults; the port treats the tick as failed and returns, like a callback
//!   that returned false.
//! - Output `callback == NULL`: the C accepts the connect then faults on the
//!   next dispatch; the port accepts the connect (same return value) but
//!   skips the dead call, keeping the input active.
//! - Mid-dispatch removals that shrink the list below the loop's current
//!   index: the C reads the stale darray tail (freed-capacity bytes) and
//!   invokes it; the port skips — no defined C equivalent to reproduce.
//! - Built where `crate::platform::with_audio_thread_port!` expands.
//!   Unix locks with a pthread recursive mutex. Windows locks with a
//!   `CRITICAL_SECTION` (also recursive) and the worker registers the
//!   MMCSS "Audio" task, as `audio-io.c` does under `_WIN32`. The stop
//!   flag is an atomic; C uses `os_event_try` on a manual event. The
//!   worker is a Rust thread, not `pthread_create`.
//!
use crate::audio_io::{AUDIO_OUTPUT_FRAMES, MAX_AUDIO_CHANNELS, MAX_AUDIO_MIXES};

use core::ffi::{c_char, c_int, c_void};
use core::ptr;
use std::cell::UnsafeCell;

use crate::platform::RecursiveMutex;
#[cfg(debug_assertions)]
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::thread::JoinHandle;

use crate::ffi::audio_io::{
    AUDIO_OUTPUT_FAIL, AUDIO_OUTPUT_INVALIDPARAM, audio_data, audio_input_callback_t,
    audio_output_callback_t, audio_output_data, audio_output_info, get_audio_bytes_per_channel,
    get_audio_channels, is_audio_planar, resample_info,
};
use crate::video_io::MAX_AV_PLANES;
use obs_util::ffi::tsan;
use obs_util::util_uint64::mul_div64;

const LOG_ERROR: c_int = 100;

unsafe extern "C" {
    fn os_gettime_ns() -> u64;
    fn os_sleepto_ns_fast(time_target: u64) -> bool;
    fn os_set_thread_name(name: *const c_char);
    fn obs_get_profiler_name_store() -> *mut c_void;
    fn profile_store_name(store: *mut c_void, format: *const c_char, ...) -> *const c_char;
    fn profile_register_root(name: *const c_char, expected_time_between_calls: u64);
    fn profile_start(name: *const c_char);
    fn profile_end(name: *const c_char);
    fn profile_reenable_thread();
    fn blog(level: c_int, format: *const c_char, ...);
    #[cfg_attr(test, link_name = "oracle_aio_resampler_create")]
    fn audio_resampler_create(dst: *const resample_info, src: *const resample_info) -> *mut c_void;
    #[cfg_attr(test, link_name = "oracle_aio_resampler_destroy")]
    fn audio_resampler_destroy(resampler: *mut c_void);
    #[cfg_attr(test, link_name = "oracle_aio_resampler_resample")]
    fn audio_resampler_resample(
        resampler: *mut c_void,
        output: *mut *mut u8,
        out_frames: *mut u32,
        ts_offset: *mut u64,
        input: *const *const u8,
        in_frames: u32,
    ) -> bool;
}

/// `struct audio_input`.
struct AudioInput {
    serial: u64,
    conversion: crate::ffi::audio_io::audio_convert_info,
    resampler: *mut c_void,
    callback: audio_output_callback_t,
    param: *mut c_void,
}

/// Only one tick driver exists per output. Publish its current entry under
/// input_mutex before releasing the registry. A disconnect transfers ownership
/// here so even self-removal keeps resampled planes alive through return.
struct Dispatch {
    serial: u64,
    mix: usize,
    driver: std::thread::ThreadId,
    removed: Option<AudioInput>,
    // Only contended external disconnects allocate a channel.
    waiters: Vec<std::sync::mpsc::SyncSender<()>>,
}

/// `struct audio_mix`, with the two `[MAX_AUDIO_CHANNELS][AUDIO_OUTPUT_FRAMES]`
/// buffers stored flat like the C's contiguous rows. Each field is its own
/// `UnsafeCell`: the input registry is reached only under `input_mutex`,
/// while the buffers are touched outside the lock (the tick's fill/clamp —
/// only the thread running the tick ever touches them), so a `&mut` on the
/// registry can never overlap a `&mut` on a buffer through one shared cell.
struct AudioMix {
    inputs: UnsafeCell<Vec<AudioInput>>,
    buffer: UnsafeCell<[f32; MAX_AUDIO_CHANNELS * AUDIO_OUTPUT_FRAMES]>,
    buffer_unclamped: UnsafeCell<[f32; MAX_AUDIO_CHANNELS * AUDIO_OUTPUT_FRAMES]>,
}

/// The state the audio thread and concurrent FFI callers share. Everything
/// except the atomics, registry, dispatch and buffers is immutable after
/// `open`. The registry and dispatch share `input_mutex`. The box never moves,
/// so raw pointers into `buffer`/`buffer_unclamped` stay valid across
/// re-entrant `connect`/`disconnect` calls (those only touch `inputs`).
///
/// Borrow discipline: every `&`/`&mut` into a mix field is created inside a
/// single expression and never held across a statement that can run a
/// callback or release the lock — so no borrow is ever live while a
/// re-entrant call creates another one.
pub(crate) struct Shared {
    pub(crate) info: audio_output_info,
    pub(crate) block_size: usize,
    pub(crate) channels: usize,
    pub(crate) planes: usize,

    input_cb: audio_input_callback_t,
    input_param: *mut c_void,

    stop: AtomicBool,
    /// Bitmask of mixes with at least one connected output callback; updated
    /// under `input_mutex` so `input_and_output` and `active` skip empty
    /// mixes without acquiring the recursive lock.
    active_mix_mask: AtomicU32,
    /// Bitmask of mixes with at least one `allow_clipping` output callback;
    /// updated under `input_mutex` so `clamp_audio_output` skips copying into
    /// `buffer_unclamped` when no consumer reads it.
    unclamped_mix_mask: AtomicU32,
    /// Bitmask of mixes whose `buffer` was exposed to `input_cb` since the
    /// last zeroing; only touched by the audio tick thread.
    dirty_mixes: AtomicU32,
    input_mutex: RecursiveMutex,
    // Accessed only under input_mutex, including when the list entry is gone.
    dispatch: UnsafeCell<Option<Dispatch>>,
    last_serial: AtomicU64,
    mixes: [AudioMix; MAX_AUDIO_MIXES],
}

// Raw C pointers are passed across the API (param, callback, resampler); the
// audio thread and callers share `Shared` exactly like the C shares
// `struct audio_output`.
unsafe impl Send for Shared {}
unsafe impl Sync for Shared {}

struct SendShared(*const Shared);
unsafe impl Send for SendShared {}

impl SendShared {
    fn into_inner(self) -> *const Shared {
        self.0
    }
}

/// `struct audio_output` — the owner. `audio_t` handles point at this; the
/// join handle stays here (never inside `Shared`) so close can stop and
/// join the worker before the shared box is torn down, without holding the
/// input lock — and before any `&mut AudioOutput` exists (an in-flight
/// callback can still reach `shared` through `&`; overlapping a foreign
/// shared borrow with `&mut` would be UB the C does not have).
pub struct AudioOutput {
    pub(crate) shared: Box<Shared>,
    thread: Option<JoinHandle<()>>,
    initialized: bool,
}

// FFI callers move handles across threads; all shared state sits behind
// `Shared`'s lock or its immutable fields.
unsafe impl Send for AudioOutput {}
unsafe impl Sync for AudioOutput {}

fn resample_audio_output(resampler: *mut c_void, data: &mut audio_data) -> bool {
    if resampler.is_null() {
        return true;
    }

    let mut output: [*mut u8; MAX_AV_PLANES] = [ptr::null_mut(); MAX_AV_PLANES];
    let mut frames: u32 = 0;
    let mut offset: u64 = 0;

    let success = unsafe {
        // SAFETY: `resampler` was returned by audio_resampler_create for this
        // input; output/frames/offset are valid out-params for the call.
        audio_resampler_resample(
            resampler,
            output.as_mut_ptr(),
            &mut frames,
            &mut offset,
            data.data.as_ptr() as *const *const u8,
            data.frames,
        )
    };

    data.data = output;
    data.frames = frames;
    data.timestamp = data.timestamp.wrapping_sub(offset);
    success
}

/// `audio_input_free`.
fn audio_input_free(input: &mut AudioInput) {
    // SAFETY: resampler is either NULL or a live audio_resampler_create
    // handle destroyed exactly once (disconnect erases, close frees all).
    unsafe { audio_resampler_destroy(input.resampler) };
}

impl Shared {
    /// One mix dispatch. The loop bound is fixed at entry
    /// (`for (i = inputs.num; i > 0; i--)`) and index `i-1` is re-read each
    /// iteration, so a callback that removes an earlier input re-invokes the
    /// element that shifts into the visited slot, and a callback that
    /// appends is not called this tick.
    fn do_audio_output(&self, mix_idx: usize, timestamp: u64, frames: u32, cutoff: u64) {
        let planes = self.planes;

        self.input_mutex.lock();

        let mut data = audio_data {
            data: [ptr::null_mut(); MAX_AV_PLANES],
            frames: 0,
            timestamp: 0,
        };

        let mix = &self.mixes[mix_idx];
        let mut i = {
            // SAFETY: the lock is held; no other accessor is live.
            unsafe { (*mix.inputs.get()).len() }
        };
        while i > 0 {
            i -= 1;
            // Re-read the live index, but exclude appends even if removals
            // shifted a new entry below the original loop bound.
            // SAFETY: the registry is locked. The borrow ends before unlock.
            let inputs = unsafe { &*mix.inputs.get() };
            let Some(input) = inputs.get(i).filter(|input| input.serial <= cutoff) else {
                continue;
            };
            let buf_ptr = if input.conversion.allow_clipping {
                mix.buffer_unclamped.get()
            } else {
                mix.buffer.get()
            }
            .cast::<f32>();
            let (resampler, callback, param) = (input.resampler, input.callback, input.param);
            let dispatch = Dispatch {
                serial: input.serial,
                mix: mix_idx,
                driver: std::thread::current().id(),
                removed: None,
                waiters: Vec::new(),
            };
            // SAFETY: single tick driver, registry locked.
            unsafe { *self.dispatch.get() = Some(dispatch) };
            self.input_mutex.unlock();
            for (p, slot) in data.data.iter_mut().enumerate().take(planes) {
                // SAFETY: buf_ptr points into the mix's fixed buffer rows,
                // stable for the Shared box's life.
                *slot = unsafe { buf_ptr.add(p * AUDIO_OUTPUT_FRAMES) } as *mut u8;
            }

            data.frames = frames;
            data.timestamp = timestamp;

            if resample_audio_output(resampler, &mut data)
                && let Some(callback) = callback
            {
                // SAFETY: dispatch pins the resampler and external callers
                // cannot finish disconnecting this param until we return.
                unsafe { callback(param, mix_idx, &mut data) };
            }
            self.input_mutex.lock();
            // SAFETY: only this driver clears dispatch, under the lock.
            let finished = unsafe { (*self.dispatch.get()).take() };
            if let Some(mut dispatch) = finished
                && let Some(mut removed) = dispatch.removed.take()
            {
                self.input_mutex.unlock();
                audio_input_free(&mut removed);
                // The callback and the free come before every waiting
                // disconnect's return. The channel orders them, but TSan does
                // not see it, and the C ran the callback under input_mutex
                // (#7016).
                tsan::release(&self.dispatch);
                for waiter in dispatch.waiters {
                    let _ = waiter.send(());
                }
                self.input_mutex.lock();
            }
        }

        self.input_mutex.unlock();
    }

    /// `clamp_audio_output`. `clamp_mixes` is the mask re-read after the input
    /// callback — the C's post-callback `!mix->inputs.num` check, not the mask
    /// the callback received. `unclamped_mixes` is the subset of mixes that
    /// have at least one `allow_clipping` consumer reading `buffer_unclamped`.
    fn clamp_audio_output(&self, bytes: usize, clamp_mixes: u32, unclamped_mixes: u32) {
        let float_size = bytes / core::mem::size_of::<f32>();

        for mix_idx in 0..MAX_AUDIO_MIXES {
            let bit = 1u32 << mix_idx;
            if clamp_mixes & bit == 0 {
                continue;
            }
            let copy_unclamped = unclamped_mixes & bit != 0;

            for plane in 0..self.planes {
                let start = plane * AUDIO_OUTPUT_FRAMES;
                let end = start + float_size;
                // SAFETY: scoped borrows of two disjoint cells of this mix;
                // buffers are only touched by this thread's tick path, never
                // by connect/disconnect.
                let mix = &self.mixes[mix_idx];
                if copy_unclamped {
                    let unclamped = unsafe { &mut *mix.buffer_unclamped.get() };
                    unclamped[start..end]
                        .copy_from_slice(&unsafe { &*mix.buffer.get() }[start..end]);
                }
                crate::audio_clamp::clamp_samples(
                    &mut unsafe { &mut *mix.buffer.get() }[start..end],
                );
            }
        }
    }

    /// `input_and_output`: one audio-thread tick.
    fn input_and_output(&self, audio_time: u64, prev_time: u64) {
        let bytes = AUDIO_OUTPUT_FRAMES * self.block_size;
        let used_floats = (self.planes * AUDIO_OUTPUT_FRAMES)
            .max(bytes.div_ceil(core::mem::size_of::<f32>()))
            .min(MAX_AUDIO_CHANNELS * AUDIO_OUTPUT_FRAMES);
        let mut data = [audio_output_data {
            data: [ptr::null_mut(); MAX_AUDIO_CHANNELS],
        }; MAX_AUDIO_MIXES];
        let mut new_ts: u64 = 0;

        let active_mixes = self.active_mix_mask.load(Ordering::Acquire);
        let to_zero = self.dirty_mixes.load(Ordering::Relaxed) | active_mixes;

        for (mix_idx, out) in data.iter_mut().enumerate() {
            let buf_ptr = {
                let mix = &self.mixes[mix_idx];
                // SAFETY: buffer cell only — the registry is untouched here
                // and only this thread's tick ever touches buffers.
                let buf = unsafe { &mut *mix.buffer.get() };
                if to_zero & (1u32 << mix_idx) != 0 {
                    buf[..used_floats].fill(0.0);
                }
                buf.as_mut_ptr()
            };
            for (i, slot) in out.data.iter_mut().enumerate().take(self.planes) {
                // SAFETY: fixed buffer rows, stable for the Shared box's life.
                *slot = unsafe { buf_ptr.add(i * AUDIO_OUTPUT_FRAMES) };
            }
        }

        // Mark active mixes dirty before invoking `input_cb` so even an early
        // `false` return leaves their buffers scheduled for zeroing next tick.
        self.dirty_mixes.store(active_mixes, Ordering::Relaxed);

        // `input_cb == NULL`: the C calls it unconditionally and faults; the
        // port treats the tick as failed and returns (documented deviation).
        let Some(input_cb) = self.input_cb else {
            return;
        };
        let success = unsafe {
            // SAFETY: callback + param come verbatim from the caller's
            // audio_output_info; data points at `data` above for the call.
            input_cb(
                self.input_param,
                prev_time,
                audio_time,
                &mut new_ts,
                active_mixes,
                data.as_mut_ptr(),
            )
        };
        if !success {
            return;
        }

        // Clamp activity is re-read after the input callback, like the C's
        // `!mix->inputs.num` check: a mix that gained an input mid-callback
        // is clamped anyway. `active_mixes` stays the callback's mask.
        // Freeze eligibility before selecting the buffers to prepare. An
        // output added during dispatch (even on a later mix) waits one tick.
        let cutoff = self.last_serial.load(Ordering::Acquire);
        let clamp_mixes = self.active_mix_mask.load(Ordering::Acquire);
        let unclamped_mixes = self.unclamped_mix_mask.load(Ordering::Acquire);
        if clamp_mixes != active_mixes {
            self.dirty_mixes
                .store(active_mixes | clamp_mixes, Ordering::Relaxed);
        }

        self.clamp_audio_output(bytes, clamp_mixes, unclamped_mixes);

        for i in 0..MAX_AUDIO_MIXES {
            if self.active_mix_mask.load(Ordering::Acquire) & (1u32 << i) != 0 {
                self.do_audio_output(i, new_ts, AUDIO_OUTPUT_FRAMES as u32, cutoff);
            }
        }
    }
}

/// `audio_get_input_idx`: position of (callback, param) in a mix, or None
/// like the C's `DARRAY_INVALID`.
fn input_index(
    inputs: &[AudioInput],
    callback: audio_output_callback_t,
    param: *mut c_void,
) -> Option<usize> {
    inputs.iter().position(|i| {
        let same_fn = match (i.callback, callback) {
            (Some(a), Some(b)) => std::ptr::fn_addr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        same_fn && i.param == param
    })
}

/// `audio_input_init`: create a resampler only when the conversion differs
/// from the output format/rate/layout.
fn audio_input_init(input: &mut AudioInput, info: &audio_output_info) -> bool {
    if input.conversion.format != info.format
        || input.conversion.samples_per_sec != info.samples_per_sec
        || input.conversion.speakers != info.speakers
    {
        let from = resample_info {
            format: info.format,
            samples_per_sec: info.samples_per_sec,
            speakers: info.speakers,
        };
        let to = resample_info {
            format: input.conversion.format,
            samples_per_sec: input.conversion.samples_per_sec,
            speakers: input.conversion.speakers,
        };

        // SAFETY: both info structs are valid for the call.
        input.resampler = unsafe { audio_resampler_create(&to, &from) };
        if input.resampler.is_null() {
            unsafe {
                blog(
                    LOG_ERROR,
                    c"audio_input_init: Failed to create resampler".as_ptr(),
                )
            };
            return false;
        }
    } else {
        input.resampler = ptr::null_mut();
    }

    true
}

impl AudioOutput {
    /// `valid_audio_params`.
    fn valid_audio_params(info: &audio_output_info) -> bool {
        info.format != 0 && !info.name.is_null() && info.samples_per_sec > 0 && info.speakers > 0
    }

    /// `audio_output_open` body: validate, build, start the thread. On
    /// failure returns the C error code and — like the C — leaves nothing
    /// behind.
    ///
    /// # Safety
    /// `info.name` must point to a valid NUL-terminated string that stays
    /// valid for the output's whole life — the shallow `info` copy keeps
    /// the pointer and the worker passes it to `%s` formatting. An input
    /// callback/context given in `info` must stay callable until close.
    ///
    /// An unchecked safe call does not compile:
    /// ```compile_fail
    /// use obs_media_io::audio_io::AudioOutput;
    /// use obs_media_io::ffi::audio_io::audio_output_info;
    /// let info = audio_output_info {
    ///     name: c"x".as_ptr(), samples_per_sec: 48000, format: 4,
    ///     speakers: 2, input_callback: None,
    ///     input_param: core::ptr::null_mut(),
    /// };
    /// let _ = AudioOutput::open(&info);
    /// ```
    pub unsafe fn open(info: &audio_output_info) -> Result<Box<AudioOutput>, c_int> {
        let mut out = Self::build(info)?;
        // SAFETY: `out` is live and its thread not started.
        if unsafe { Self::start(&mut *out) } {
            Ok(out)
        } else {
            Err(AUDIO_OUTPUT_FAIL)
        }
    }

    /// `audio_output_open`'s validation and allocation, with no thread yet:
    /// the FFI open stores the handle and then calls [`Self::start`], so the
    /// first tick's input callback can already reach the output through the
    /// caller's `audio_t` (#6652).
    pub(crate) fn build_unstarted(info: &audio_output_info) -> Result<Box<AudioOutput>, c_int> {
        Self::build(info)
    }

    /// Starts the audio thread of a [`Self::build_unstarted`] output; false
    /// when the thread could not be created (nothing is left running).
    /// Field-level writes through the raw pointer only: once the handle is
    /// published, an input callback may already hold `&` to `shared`.
    ///
    /// # Safety
    /// `this` must be a live output whose thread was never started.
    pub(crate) unsafe fn start(this: *mut Self) -> bool {
        // SAFETY: caller guarantees a live output; `shared` is boxed, so
        // its address is stable for the thread's life.
        let ptr = SendShared(unsafe { &*(*this).shared } as *const Shared);
        match std::thread::Builder::new().spawn(move || audio_thread(ptr.into_inner())) {
            Ok(h) => {
                // SAFETY: as above; the worker never touches these fields.
                unsafe {
                    (*this).thread = Some(h);
                    (*this).initialized = true;
                }
                true
            }
            Err(_) => false,
        }
    }

    /// Test-only fixture: the same object with no audio thread. A driver
    /// owns every tick via `tick_for_test`, so an explicit tick can never
    /// race the worker's buffer writes or lock acquisitions.
    ///
    /// # Safety
    /// Same `info.name`/input-callback validity contract as `open`; every
    /// `tick_for_test` must additionally come from one driver thread.
    #[doc(hidden)]
    pub unsafe fn open_no_worker(info: &audio_output_info) -> Result<Box<AudioOutput>, c_int> {
        Self::build(info)
    }

    fn build(info: &audio_output_info) -> Result<Box<AudioOutput>, c_int> {
        if !Self::valid_audio_params(info) {
            return Err(AUDIO_OUTPUT_INVALIDPARAM);
        }

        let planar = is_audio_planar(info.format);
        let channels = get_audio_channels(info.speakers) as usize;
        let planes = if planar { channels } else { 1 };
        let block_size =
            (if planar { 1 } else { channels }) * get_audio_bytes_per_channel(info.format);

        let mut shared = Box::new(Shared {
            info: *info,
            channels,
            planes,
            block_size,
            input_cb: info.input_callback,
            input_param: info.input_param,
            stop: AtomicBool::new(false),
            active_mix_mask: AtomicU32::new(0),
            unclamped_mix_mask: AtomicU32::new(0),
            dirty_mixes: AtomicU32::new(0),
            input_mutex: RecursiveMutex::uninit(),
            dispatch: UnsafeCell::new(None),
            last_serial: AtomicU64::new(0),
            mixes: std::array::from_fn(|_| AudioMix {
                inputs: UnsafeCell::new(Vec::new()),
                buffer: UnsafeCell::new([0.0; MAX_AUDIO_CHANNELS * AUDIO_OUTPUT_FRAMES]),
                buffer_unclamped: UnsafeCell::new([0.0; MAX_AUDIO_CHANNELS * AUDIO_OUTPUT_FRAMES]),
            }),
        });
        // SAFETY: first and only init, at the mutex's final (boxed) address.
        if unsafe { shared.input_mutex.init() }.is_err() {
            return Err(AUDIO_OUTPUT_FAIL);
        }

        let out = Box::new(AudioOutput {
            shared,
            thread: None,
            initialized: false,
        });
        Ok(out)
    }

    /// `audio_output_connect`. `&self`: the input list lives behind the
    /// shared recursive lock, so callers (including output callbacks on the
    /// audio thread) share one object — never an exclusive `&mut`.
    ///
    /// `callback == NULL` is accepted like the C's connect, but the dead
    /// call is skipped at dispatch instead of faulting (documented
    /// deviation); the input stays active.
    ///
    /// # Safety
    /// `param` must stay valid until a matching `disconnect` or the
    /// output's close — and must outlive any in-flight callback return.
    /// `callback` runs on the audio worker thread (or the single driver
    /// thread in a no-worker fixture) outside the input lock;
    /// it may re-enter `connect`/`disconnect`/`active` on the same thread
    /// only — never drop/close the output from inside it (joining the
    /// calling worker thread is UB, as it is in the C).
    ///
    /// An unchecked safe call does not compile:
    /// ```compile_fail
    /// use obs_media_io::audio_io::AudioOutput;
    /// use obs_media_io::ffi::audio_io::audio_output_info;
    /// let info = audio_output_info {
    ///     name: c"x".as_ptr(), samples_per_sec: 48000, format: 4,
    ///     speakers: 2, input_callback: None,
    ///     input_param: core::ptr::null_mut(),
    /// };
    /// let out = unsafe { AudioOutput::open_no_worker(&info) }.unwrap();
    /// let _ = out.connect(0, None, None, core::ptr::null_mut());
    /// ```
    pub unsafe fn connect(
        &self,
        mi: usize,
        conversion: Option<&crate::ffi::audio_io::audio_convert_info>,
        callback: audio_output_callback_t,
        param: *mut c_void,
    ) -> bool {
        if mi >= MAX_AUDIO_MIXES {
            return false;
        }

        let shared = &*self.shared;
        shared.input_mutex.lock();

        let mut success = false;
        {
            // SAFETY: the lock is held; this borrow ends before unlock.
            let inputs = unsafe { &mut *shared.mixes[mi].inputs.get() };
            if input_index(inputs, callback, param).is_none() {
                let serial = shared.last_serial.load(Ordering::Relaxed) + 1;
                let mut input = AudioInput {
                    serial,
                    conversion: crate::ffi::audio_io::audio_convert_info {
                        samples_per_sec: 0,
                        format: 0,
                        speakers: 0,
                        allow_clipping: false,
                    },
                    resampler: ptr::null_mut(),
                    callback,
                    param,
                };

                match conversion {
                    None => {
                        input.conversion.format = shared.info.format;
                        input.conversion.speakers = shared.info.speakers;
                        input.conversion.samples_per_sec = shared.info.samples_per_sec;
                    }
                    Some(c) => input.conversion = *c,
                }

                if input.conversion.format == 0 {
                    input.conversion.format = shared.info.format;
                }
                if input.conversion.speakers == 0 {
                    input.conversion.speakers = shared.info.speakers;
                }
                if input.conversion.samples_per_sec == 0 {
                    input.conversion.samples_per_sec = shared.info.samples_per_sec;
                }

                success = audio_input_init(&mut input, &shared.info);
                if success {
                    let allow_clipping = input.conversion.allow_clipping;
                    inputs.push(input);
                    shared
                        .active_mix_mask
                        .fetch_or(1u32 << mi, Ordering::Release);
                    if allow_clipping {
                        shared
                            .unclamped_mix_mask
                            .fetch_or(1u32 << mi, Ordering::Release);
                    }
                    shared.last_serial.store(serial, Ordering::Release);
                }
            }
        }

        shared.input_mutex.unlock();
        success
    }

    /// `audio_output_disconnect`. Unlink immediately. External callers drain
    /// the matching dispatch outside the registry lock, even if another
    /// caller already unlinked it. The callback itself cannot wait on itself.
    pub fn disconnect(
        &self,
        mix_idx: usize,
        callback: audio_output_callback_t,
        param: *mut c_void,
    ) {
        if mix_idx >= MAX_AUDIO_MIXES {
            return;
        }

        let shared = &*self.shared;
        shared.input_mutex.lock();

        let mut drain = None;
        let mut idle = None;
        {
            // SAFETY: both fields are protected by input_mutex. Neither
            // reference survives the unlock or any foreign call.
            let inputs = unsafe { &mut *shared.mixes[mix_idx].inputs.get() };
            let mut current = unsafe { &mut *shared.dispatch.get() }
                .as_mut()
                .filter(|d| d.mix == mix_idx);
            if let Some(idx) = input_index(inputs, callback, param) {
                let input = inputs.remove(idx);
                let bit = 1u32 << mix_idx;
                if inputs.is_empty() {
                    shared.active_mix_mask.fetch_and(!bit, Ordering::Release);
                    shared.unclamped_mix_mask.fetch_and(!bit, Ordering::Release);
                } else if input.conversion.allow_clipping
                    && !inputs.iter().any(|i| i.conversion.allow_clipping)
                {
                    shared.unclamped_mix_mask.fetch_and(!bit, Ordering::Release);
                }
                match current.as_deref_mut() {
                    Some(d) if d.serial == input.serial => d.removed = Some(input),
                    _ => idle = Some(input),
                }
            }
            // A second disconnect must also drain, including after a callback
            // removed itself. Never wait on the driver from the driver itself.
            if let Some(d) = current
                && let Some(entry) = &d.removed
                && input_index(std::slice::from_ref(entry), callback, param).is_some()
                && d.driver != std::thread::current().id()
            {
                // Reserve the signal slot on the disconnecting thread.
                let (tx, rx) = std::sync::mpsc::sync_channel(1);
                d.waiters.push(tx);
                drain = Some(rx);
            }
        }

        shared.input_mutex.unlock();
        if let Some(mut input) = idle {
            audio_input_free(&mut input);
        }
        if let Some(rx) = drain {
            let _ = rx.recv();
            // Pairs with the driver's release after the callback returned.
            tsan::acquire(&shared.dispatch);
        }
    }

    /// `audio_output_active`.
    pub fn active(&self) -> bool {
        self.shared.active_mix_mask.load(Ordering::Acquire) != 0
    }

    /// Returns true if `mix_idx` currently has at least one connected output
    /// callback whose function pointer differs from `callback`. Used by audio
    /// encoder connection setup to preserve synchronous reverse-registration
    /// completion order when a custom `audio_t` has a pre-registered external
    /// observer callback on the same mix.
    pub fn mix_has_other_callback(
        &self,
        mix_idx: usize,
        callback: audio_output_callback_t,
    ) -> bool {
        if mix_idx >= MAX_AUDIO_MIXES {
            return false;
        }
        let shared = &*self.shared;
        shared.input_mutex.lock();
        // SAFETY: the lock is held; the slice borrow ends before unlock.
        let has_other =
            unsafe { (*shared.mixes[mix_idx].inputs.get()).iter() }.any(|input| {
                match (input.callback, callback) {
                    (Some(a), Some(b)) => !std::ptr::fn_addr_eq(a, b),
                    (None, None) => false,
                    _ => true,
                }
            });
        shared.input_mutex.unlock();
        has_other
    }

    /// Test hooks for the Tier-3 parity test: the same tick and mix
    /// introspection the C oracle exports as `oracle_audio_*`.
    ///
    /// # Safety
    /// Only on objects from `open_no_worker` — a live worker ticks
    /// concurrently outside this call — and only from a single driver:
    /// `AudioOutput` is `Sync`, so simultaneous `tick_for_test` calls on one
    /// object would overlap buffer writes outside `input_mutex`.
    #[doc(hidden)]
    pub unsafe fn tick_for_test(&self, audio_time: u64, prev_time: u64) {
        self.shared.input_and_output(audio_time, prev_time);
    }

    #[doc(hidden)]
    pub fn mix_input_count_for_test(&self, mix_idx: usize) -> usize {
        let shared = &*self.shared;
        shared.input_mutex.lock();
        // SAFETY: the lock is held; borrow ends before unlock.
        let n = unsafe { (*shared.mixes[mix_idx].inputs.get()).len() };
        shared.input_mutex.unlock();
        n
    }

    #[doc(hidden)]
    pub fn mix_input_resampled_for_test(&self, mix_idx: usize, input_idx: usize) -> bool {
        let shared = &*self.shared;
        shared.input_mutex.lock();
        // SAFETY: the lock is held; borrow ends before unlock.
        let r = unsafe {
            !(&(*shared.mixes[mix_idx].inputs.get()))[input_idx]
                .resampler
                .is_null()
        };
        shared.input_mutex.unlock();
        r
    }

    #[doc(hidden)]
    pub fn mix_input_conversion_for_test(
        &self,
        mix_idx: usize,
        input_idx: usize,
    ) -> crate::ffi::audio_io::audio_convert_info {
        let shared = &*self.shared;
        shared.input_mutex.lock();
        // SAFETY: the lock is held; the struct is copied out before unlock.
        let conv = unsafe { (&(*shared.mixes[mix_idx].inputs.get()))[input_idx].conversion };
        shared.input_mutex.unlock();
        conv
    }
}

/// Debug-build test seam: join points reached by `stop_and_join`, so a
/// test can prove an in-flight callback ran *during* close's join rather
/// than before it (a callback that waits on this counter cannot pass a
/// close that never joins).
#[cfg(debug_assertions)]
static STOP_AND_JOIN_BEGINS: AtomicUsize = AtomicUsize::new(0);

/// Debug-build test seam: a `fn(name)` (as `usize`, 0 for none) that
/// `audio_output_open` calls once the new output's audio thread is running
/// and before it returns, with the info's name. A test parks the opening
/// thread there until the first tick has run, to check what that tick sees
/// of the handle `audio_output_open` hands back (#6652).
#[cfg(debug_assertions)]
static OPEN_STARTED_HOOK: AtomicUsize = AtomicUsize::new(0);

#[cfg(debug_assertions)]
impl AudioOutput {
    /// Sets the [`OPEN_STARTED_HOOK`] seam (debug builds only).
    #[doc(hidden)]
    pub fn set_open_started_hook(hook: Option<fn(*const c_char)>) {
        OPEN_STARTED_HOOK.store(hook.map_or(0, |f| f as usize), Ordering::SeqCst);
    }

    /// Runs the seam, if one is set.
    pub(crate) fn open_started(&self) {
        let hook = OPEN_STARTED_HOOK.load(Ordering::SeqCst);
        if hook != 0 {
            // SAFETY: only `set_open_started_hook` stores a non-zero value,
            // and it stores a `fn(*const c_char)`.
            let hook: fn(*const c_char) = unsafe { core::mem::transmute(hook) };
            hook(self.shared.info.name);
        }
    }
}

impl AudioOutput {
    /// `audio_output_close`'s stop+join half, reached through a raw
    /// pointer only. While the worker — or an in-flight output callback
    /// reaching back into `shared` through `connect`/`disconnect`/
    /// `active` — can still form `&` references into this object, no
    /// `&mut AudioOutput` may exist: forming the owning `Box` before the
    /// join would alias the foreign shared borrows, UB the C does not
    /// have. Field accesses here create at most a `&mut` on `thread`
    /// (disjoint from `shared`) and `&` on `shared` itself, both of
    /// which coexist with the callback's `&`.
    ///
    /// Once this returns, the worker is dead and every callback has
    /// returned; only then may the caller re-form `Box::from_raw` and
    /// drop, so `Drop`'s stop/join is a no-op on the FFI path.
    ///
    /// # Safety
    /// `this` must be a live `AudioOutput` handle. Must not run on the
    /// output's own worker thread — self-join is UB, exactly as
    /// `pthread_join` on the calling thread is in the C.
    pub(crate) unsafe fn stop_and_join(this: *mut Self) {
        // SAFETY: caller guarantees a live handle; field-level accesses
        // only, per the doc above.
        if unsafe { (*this).initialized } {
            unsafe { (*this).shared.stop.store(true, Ordering::SeqCst) };
            #[cfg(debug_assertions)]
            STOP_AND_JOIN_BEGINS.fetch_add(1, Ordering::SeqCst);
            if let Some(h) = unsafe { (*this).thread.take() } {
                let _ = h.join();
            }
        }
    }

    /// Join points `stop_and_join` has reached. Debug builds only, for
    /// the close/callback-overlap regression test.
    #[cfg(debug_assertions)]
    #[doc(hidden)]
    pub fn stop_and_join_begins() -> usize {
        STOP_AND_JOIN_BEGINS.load(Ordering::SeqCst)
    }
}

impl Drop for AudioOutput {
    /// `audio_output_close`'s teardown half: free every mix's resamplers
    /// (in mix order, like the C). The FFI close stops and joins through
    /// `stop_and_join` *before* this `&mut` exists, so `thread` is None
    /// here and the stop/join below is a no-op on that path; it remains
    /// for direct `drop` of a live output, where the caller accepts the
    /// same caveat as the C (a concurrent callback may still run).
    fn drop(&mut self) {
        if self.initialized {
            self.shared.stop.store(true, Ordering::SeqCst);
            if let Some(h) = self.thread.take() {
                let _ = h.join();
            }
        }
        // Worker is dead; exclusive access again.
        for mix in self.shared.mixes.iter() {
            // SAFETY: nothing shares the object once drop reaches here.
            for input in unsafe { &mut *mix.inputs.get() } {
                audio_input_free(input);
            }
        }
    }
}

/// The audio thread: `&Shared` for its whole life — never `&mut` and never
/// the owner object.
fn audio_thread(shared: *const Shared) {
    // SAFETY: the Shared box outlives the thread — AudioOutput::drop joins
    // before tearing it down.
    let s = unsafe { &*shared };
    let rate = s.info.samples_per_sec as usize;
    // MMCSS "Audio" on Windows, real-time priority on Linux (#5770), the
    // time-constraint policy on macOS (#5771). Before the start time, so a
    // slow request does not count as lateness.
    let mut thread_class = crate::platform::AudioThreadClass::enter(s.info.samples_per_sec);
    let mut samples: u64 = 0;
    let start_time = unsafe { os_gettime_ns() };
    let mut prev_time = start_time;

    unsafe { os_set_thread_name(c"audio-io: audio thread".as_ptr()) };

    let audio_thread_name = unsafe {
        profile_store_name(
            obs_get_profiler_name_store(),
            c"audio_thread(%s)".as_ptr(),
            s.info.name,
        )
    };
    // A root with the tick period, as the graphics thread registers its own
    // frame interval: the profiler output at quit then shows how regularly
    // the audio thread runs (#5769).
    unsafe {
        profile_register_root(
            audio_thread_name,
            crate::audio_io::audio_frames_to_ns(rate, AUDIO_OUTPUT_FRAMES as u64),
        )
    };

    while !s.stop.load(Ordering::SeqCst) {
        samples += AUDIO_OUTPUT_FRAMES as u64;
        let audio_time = start_time.wrapping_add(mul_div64(samples, 1_000_000_000, rate as u64));

        unsafe { os_sleepto_ns_fast(audio_time) };

        if let Some((level, line)) = thread_class.notice() {
            let line = std::ffi::CString::new(line).unwrap_or_default();
            // SAFETY: one `%s` with one NUL-terminated string.
            unsafe { blog(level, c"%s".as_ptr(), line.as_ptr()) };
        }

        unsafe { profile_start(audio_thread_name) };

        s.input_and_output(audio_time, prev_time);
        prev_time = audio_time;

        unsafe { profile_end(audio_thread_name) };

        unsafe { profile_reenable_thread() };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ffi::audio_io::{audio_convert_info, audio_data};
    use std::sync::atomic::AtomicU32;

    const FORMAT_FLOAT_PLANAR: i32 = 8;
    const SPEAKERS_STEREO: i32 = 2;

    static LAST_CLAMPED_BITS: AtomicU32 = AtomicU32::new(0);

    unsafe extern "C" fn fill_active_mix0(
        _param: *mut c_void,
        _start_ts: u64,
        end_ts: u64,
        new_ts: *mut u64,
        active_mixes: u32,
        mixes: *mut audio_output_data,
    ) -> bool {
        unsafe { *new_ts = end_ts };
        if active_mixes & 1 != 0 {
            let mix0 = unsafe { &*mixes };
            for &dst in &mix0.data[..2] {
                for i in 0..AUDIO_OUTPUT_FRAMES {
                    unsafe { *dst.add(i) = 2.5 };
                }
            }
        }
        true
    }

    unsafe extern "C" fn capture_clamped(
        _param: *mut c_void,
        _mix_idx: usize,
        data: *mut audio_data,
    ) {
        let sample = unsafe { *(*data).data[0].cast::<f32>() };
        LAST_CLAMPED_BITS.store(sample.to_bits(), Ordering::Relaxed);
    }

    #[test]
    fn clamped_only_mix_skips_unclamped_buffer_copy_and_inactive_zero() {
        let info = audio_output_info {
            name: c"perf_test".as_ptr(),
            samples_per_sec: 48_000,
            format: FORMAT_FLOAT_PLANAR,
            speakers: SPEAKERS_STEREO,
            input_callback: Some(fill_active_mix0),
            input_param: ptr::null_mut(),
        };
        let out = unsafe { AudioOutput::open_no_worker(&info) }.expect("open");
        let conv = audio_convert_info {
            samples_per_sec: 0,
            format: 0,
            speakers: 0,
            allow_clipping: false,
        };
        assert!(unsafe { out.connect(0, Some(&conv), Some(capture_clamped), ptr::null_mut()) });

        // Plant sentinels in mix 0's unclamped buffer and unused mix 5's buffer.
        const SENTINEL: f32 = 777.25;
        unsafe {
            (*out.shared.mixes[0].buffer_unclamped.get())[0] = SENTINEL;
            (*out.shared.mixes[5].buffer.get())[0] = SENTINEL;
            // Also plant sentinel past active stereo planes (plane 2) in mix 0.
            (*out.shared.mixes[0].buffer.get())[2 * AUDIO_OUTPUT_FRAMES] = SENTINEL;
        }

        LAST_CLAMPED_BITS.store(0, Ordering::Relaxed);
        unsafe { out.tick_for_test(21_333_333, 0) };

        assert_eq!(
            f32::from_bits(LAST_CLAMPED_BITS.load(Ordering::Relaxed)),
            1.0
        );
        // No allow_clipping consumer on mix 0 -> buffer_unclamped must not be overwritten.
        let unclamped0 = unsafe { (*out.shared.mixes[0].buffer_unclamped.get())[0] };
        assert_eq!(
            unclamped0, SENTINEL,
            "clamped-only mix unnecessarily copied buffer_unclamped"
        );
        // Mix 5 was never active/dirty -> its buffer must not be re-zeroed.
        let unused_mix5 = unsafe { (*out.shared.mixes[5].buffer.get())[0] };
        assert_eq!(
            unused_mix5, SENTINEL,
            "inactive clean mix 5 was unnecessarily zeroed"
        );
        // Unused planes 2..8 of stereo mix 0 must not be zeroed either.
        let unused_plane2 = unsafe { (*out.shared.mixes[0].buffer.get())[2 * AUDIO_OUTPUT_FRAMES] };
        assert_eq!(
            unused_plane2, SENTINEL,
            "unused channel plane 2 of stereo mix 0 was unnecessarily zeroed"
        );
    }
}
