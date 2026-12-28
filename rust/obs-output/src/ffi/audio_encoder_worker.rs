//! FFI registry wiring `obs_encoder` audio connections (`add_connection`,
//! `remove_connection`, `receive_audio`) to per-encoder lock-free async
//! [`AudioEncoderWorker`] instances (Refs #6559, Refs #6569).
//!
//! No `#[no_mangle]` C exports live here, keeping `libobs` and
//! `libobs-c-reference` symbol sets identical. Unit/oracle tests that call
//! `receive_audio()` directly without `add_connection()` see `ACTIVE_COUNT == 0`
//! and fall straight through to synchronous `receive_audio_sync()`.

use crate::audio_encoder_worker::{
    AudioEncoderWorker, AudioPacket, DEFAULT_RING_CAPACITY, EnqueueResult, StopMode,
};
use crate::encoder_receive_audio::MAX_AV_PLANES;
use crate::ffi::encoder_receive_audio::{AudioData, receive_audio_sync};
use core::ffi::{c_char, c_int, c_ulonglong, c_void};
use core::ptr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock, Mutex, RwLock};
use std::thread::{self, JoinHandle};

unsafe extern "C" {
    fn obs_encoder_receive_audio_first_received(encoder: *mut c_void) -> bool;
    fn obs_encoder_receive_audio_set_first_raw_ts(encoder: *mut c_void, timestamp: u64);
    fn obs_encoder_receive_audio_mark_first_received(encoder: *mut c_void);
    fn obs_encoder_receive_audio_input_free(encoder: *mut c_void, plane: usize);
    fn obs_encoder_get_name(encoder: *const c_void) -> *const c_char;
    fn blog(level: c_int, format: *const c_char, ...);
}

const LOG_WARNING: c_int = 200;

struct SendEncoderPtr(*mut c_void);

impl SendEncoderPtr {
    fn ptr(&self) -> *mut c_void {
        self.0
    }
}

// SAFETY: `encoder` is a live `struct obs_encoder` owned by libobs for the
// lifetime of its audio connection. `add_connection()` attaches before
// `audio_output_connect()`, and `remove_connection()` calls
// `audio_output_disconnect()` then joins (or defers reap on self-stop) the
// worker before `obs_encoder_shutdown()` / `obs_encoder_destroy()`.
unsafe impl Send for SendEncoderPtr {}

struct WorkerEntry {
    key: usize,
    worker: Arc<AudioEncoderWorker>,
    planes: usize,
    blocksize: usize,
}

static ACTIVE_COUNT: AtomicUsize = AtomicUsize::new(0);
static REGISTRY: LazyLock<RwLock<Vec<WorkerEntry>>> = LazyLock::new(|| RwLock::new(Vec::new()));

static PENDING_COUNT: AtomicUsize = AtomicUsize::new(0);
static PENDING_JOINS: LazyLock<Mutex<Vec<JoinHandle<()>>>> =
    LazyLock::new(|| Mutex::new(Vec::new()));

/// Reaps any worker `JoinHandle`s that were deferred when `full_stop()` ran
/// `remove_connection()` on the worker thread itself. Fast path is a single
/// atomic load when no deferred joins exist.
pub(crate) fn reap_pending_joins() {
    if PENDING_COUNT.load(Ordering::Acquire) == 0 {
        return;
    }
    let current = thread::current().id();
    let to_join = {
        let Ok(mut pending) = PENDING_JOINS.lock() else {
            return;
        };
        let mut ready = Vec::new();
        let mut idx = 0usize;
        while idx < pending.len() {
            if pending[idx].thread().id() != current {
                ready.push(pending.swap_remove(idx));
            } else {
                idx += 1;
            }
        }
        PENDING_COUNT.store(pending.len(), Ordering::Release);
        ready
    };
    for handle in to_join {
        let _ = handle.join();
    }
}

fn defer_join(handle: JoinHandle<()>) {
    if let Ok(mut pending) = PENDING_JOINS.lock() {
        pending.push(handle);
        PENDING_COUNT.store(pending.len(), Ordering::Release);
    }
}

/// Runs one dequeued planar packet through the synchronous `receive_audio()`
/// pipeline on this encoder's dedicated worker thread.
///
/// # Safety
/// `encoder` must remain a live connected audio encoder for the duration of
/// the call.
unsafe fn process_packet(encoder: *mut c_void, packet: &mut AudioPacket) {
    if packet.lost.frames != 0 {
        // SAFETY: `encoder` is live, so its name is, and the format is static.
        unsafe {
            blog(
                LOG_WARNING,
                c"Audio encoder '%s' was too slow: %llu frames of audio were lost and are silent"
                    .as_ptr(),
                obs_encoder_get_name(encoder),
                c_ulonglong::from(packet.lost.frames),
            );
        }
    }
    let mut audio = AudioData {
        data: [ptr::null_mut(); MAX_AV_PLANES],
        frames: packet.frames,
        timestamp: packet.timestamp,
    };
    let planes = packet.planes.min(MAX_AV_PLANES);
    let bpp = packet.bytes_per_plane;
    let base = packet.data.as_mut_ptr();
    for (p, slot) in audio.data.iter_mut().enumerate().take(planes) {
        if packet.plane_present & (1u8 << p) != 0 {
            // SAFETY: `AudioPacket::write_from_planes` allocates at least
            // `planes * bpp` bytes in `packet.data`.
            *slot = unsafe { base.add(p * bpp) };
        }
    }
    // SAFETY: `audio` plane pointers remain valid for the whole call; `encoder`
    // is exclusively owned on its audio-receive path by this single worker.
    unsafe { receive_audio_sync(encoder, &raw const audio) };
}

/// Attaches a dedicated lock-free async audio worker to `encoder` before
/// `audio_output_connect()` registers `receive_audio`.
///
/// # Safety
/// `encoder` must be a live `obs_encoder` that will stay valid until
/// [`detach`] completes (or, on `full_stop()` self-stop, until
/// [`reap_pending_joins`] completes).
pub(crate) unsafe fn attach(encoder: *mut c_void, planes: usize, blocksize: usize) {
    reap_pending_joins();
    if encoder.is_null() || planes == 0 || planes > MAX_AV_PLANES || blocksize == 0 {
        return;
    }

    let send_ptr = SendEncoderPtr(encoder);
    let Ok(worker) = AudioEncoderWorker::spawn(DEFAULT_RING_CAPACITY, move |packet| {
        // SAFETY: `send_ptr` stays valid until the worker exits (joined in
        // `detach` or `reap_pending_joins` before `obs_encoder_shutdown` /
        // `obs_encoder_destroy`).
        unsafe { process_packet(send_ptr.ptr(), packet) };
    }) else {
        // Graceful degradation: fall back to synchronous receive_audio() if
        // thread creation fails.
        return;
    };

    let key = encoder as usize;
    let entry = WorkerEntry {
        key,
        worker: Arc::new(worker),
        planes,
        blocksize,
    };

    let replaced = {
        let Ok(mut reg) = REGISTRY.write() else {
            return;
        };
        let old = reg
            .iter()
            .position(|e| e.key == key)
            .map(|idx| reg.swap_remove(idx).worker);
        reg.push(entry);
        ACTIVE_COUNT.store(reg.len(), Ordering::Release);
        old
    };

    if let Some(old_worker) = replaced
        && let Some(handle) = old_worker.stop_and_join(StopMode::Abort)
    {
        defer_join(handle);
    }
}

/// Detaches and stops `encoder`'s async audio worker after
/// `audio_output_disconnect()` guarantees no `receive_audio()` calls are
/// running or upcoming.
///
/// When `drain` is true (normal `obs_encoder_stop`), all queued packets are
/// encoded before joining; when false (`full_stop()` on encode error), the
/// worker aborts immediately and, if called from the worker thread itself,
/// defers joining via [`reap_pending_joins`].
pub(crate) fn detach(encoder: *mut c_void, drain: bool) {
    if encoder.is_null() || ACTIVE_COUNT.load(Ordering::Acquire) == 0 {
        reap_pending_joins();
        return;
    }

    let key = encoder as usize;
    let removed = {
        let Ok(mut reg) = REGISTRY.write() else {
            return;
        };
        let found = reg
            .iter()
            .position(|e| e.key == key)
            .map(|idx| reg.swap_remove(idx).worker);
        ACTIVE_COUNT.store(reg.len(), Ordering::Release);
        found
    };

    if let Some(worker) = removed {
        let on_self = worker.is_current_thread();
        let mode = if drain && !on_self {
            StopMode::Drain
        } else {
            StopMode::Abort
        };
        if let Some(handle) = worker.stop_and_join(mode) {
            defer_join(handle);
        }
        if !on_self {
            reap_pending_joins();
        }
    } else {
        reap_pending_joins();
    }
}

/// Attempts to offload `input` to `encoder`'s async worker from the RT audio
/// thread. Returns `true` if `encoder` has an attached worker (whether
/// enqueued or dropped on overflow), or `false` if no worker is attached and
/// the caller should run synchronously.
///
/// # Safety
/// `input` must point to a valid `AudioData` whose non-null planes contain at
/// least `input.frames * blocksize` readable bytes.
pub(crate) unsafe fn try_enqueue(encoder: *mut c_void, input: *const AudioData) -> bool {
    if encoder.is_null() || input.is_null() || ACTIVE_COUNT.load(Ordering::Acquire) == 0 {
        return false;
    }

    let key = encoder as usize;
    let found = {
        let Ok(reg) = REGISTRY.read() else {
            return false;
        };
        reg.iter()
            .find(|e| e.key == key)
            .map(|e| (Arc::clone(&e.worker), e.planes, e.blocksize))
    };

    let Some((worker, planes, blocksize)) = found else {
        return false;
    };

    // SAFETY: caller guarantees `input` is a valid audio packet for this call.
    let audio = unsafe { &*input };
    let frames = audio.frames;
    let timestamp = audio.timestamp;

    // Publish first_raw_ts and first_received synchronously on packet 0 before
    // enqueuing (while the worker is still idle on an empty ring), so paired
    // video encoders immediately see first_received == true and never drop
    // their initial keyframe waiting for the worker thread to wake.
    // SAFETY: `encoder` is a live connected audio encoder and no packets have
    // been sent to the worker yet when `!first_received`.
    if unsafe { !obs_encoder_receive_audio_first_received(encoder) } {
        unsafe {
            obs_encoder_receive_audio_set_first_raw_ts(encoder, timestamp);
            obs_encoder_receive_audio_mark_first_received(encoder);
            for p in 0..planes {
                obs_encoder_receive_audio_input_free(encoder, p);
            }
        }
    }

    let Some(bpp) = usize::try_from(frames)
        .ok()
        .and_then(|f| f.checked_mul(blocksize))
    else {
        return true;
    };

    let mut slices: [Option<&[u8]>; MAX_AV_PLANES] = [None; MAX_AV_PLANES];
    for (p, dst) in slices.iter_mut().enumerate().take(planes) {
        let ptr = audio.data[p];
        if !ptr.is_null() {
            // SAFETY: `audio-io` hands planar buffers of `frames * blocksize`
            // bytes per non-null plane for the duration of `receive_audio()`.
            *dst = Some(unsafe { core::slice::from_raw_parts(ptr, bpp) });
        }
    }

    // Whatever finds no room is replaced with silence by the worker.
    let _res: EnqueueResult = worker.enqueue(planes, bpp, frames, timestamp, &slices[..planes]);
    true
}
