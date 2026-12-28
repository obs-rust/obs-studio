//! C ABI for `libobs/obs-source-audio-output.c.h`, the path that puts one audio
//! packet of a source in its buffer. `obs-source.c.h` calls these inside
//! libobs: they are declared in `obs-internal.h` without `EXPORT` and stay
//! hidden (`rust-hidden.d`).
//!
//! The functions are the safe core's (`obs_source::audio_output`). Its `Buffers`
//! are the owner of the input buffers and their timing
//! (`obs_core::ffi::source_audio_buffers`, #7708). The rest of its `Source` is
//! `libobs/obs-source-audio-output-seam.h`, still C in `libobs.core-source`: one
//! seam call per method. The locking is the C's.
//!
//! As in the C, none of these checks its source or its packet. Every caller
//! has checked them.

use std::ffi::{c_int, c_void};
use std::mem::ManuallyDrop;
use std::ptr::NonNull;

use obs_core::ffi::source_audio_buffers::{AudioBuffers, MAX_CHANNELS};
use obs_source::audio_output::{self as core, Packet, Source};
use obs_source::own_clock_drift::OwnClockDriftRaw;

unsafe extern "C" {
    fn obs_source_audio_output_seam_now() -> u64;
    fn obs_source_audio_output_seam_sample_rate() -> u32;
    fn obs_source_audio_output_seam_channels() -> usize;
    fn obs_source_audio_output_seam_get_next_audio_ts_min(source: *const c_void) -> u64;
    fn obs_source_audio_output_seam_set_next_audio_ts_min(source: *mut c_void, value: u64);
    fn obs_source_audio_output_seam_get_monitoring_type(source: *const c_void) -> c_int;
    fn obs_source_audio_output_seam_get_async_unbuffered(source: *const c_void) -> bool;
    fn obs_source_audio_output_seam_get_async_decoupled(source: *const c_void) -> bool;
    fn obs_source_audio_output_seam_compensating(source: *const c_void) -> bool;
    fn obs_source_audio_output_seam_set_compensation_error(source: *mut c_void, error: i64);
    fn obs_source_audio_output_seam_log_ts_jump(
        source: *const c_void,
        diff: u64,
        expected: u64,
        timestamp: u64,
    );
    fn obs_source_audio_output_seam_log_ts_exceeded(
        source: *const c_void,
        diff: u64,
        expected: u64,
        timestamp: u64,
    );
    fn obs_source_audio_output_seam_muted(source: *mut c_void, os_time: u64) -> bool;
    fn obs_source_audio_output_seam_signal_audio_data(
        source: *mut c_void,
        data: *const c_void,
        muted: bool,
    );
}

/// `struct audio_data` of `media-io/audio-io.h`. The C seam checks the layout.
#[repr(C)]
pub struct AudioData {
    data: [*const u8; MAX_CHANNELS],
    frames: u32,
    timestamp: u64,
}

/// The live, non-NULL `obs_source_t` a shim was handed.
struct Seam(NonNull<c_void>);

// SAFETY (every method): `self.0` is the live source the C caller passed, each
// call is the one seam function that names it, and the C caller holds
// `audio_mutex`.
impl Source for Seam {
    type Data = *const AudioData;
    type Buffers<'a> = Buffers;

    fn lock_audio_buf(&self) -> Buffers {
        // SAFETY: a live source for the whole call; the core has no other
        // value while it asks for one.
        Buffers(unsafe { AudioBuffers::lock(self.0) })
    }
    fn now(&self) -> u64 {
        // SAFETY: no arguments.
        unsafe { obs_source_audio_output_seam_now() }
    }
    fn sample_rate(&self) -> u32 {
        // SAFETY: no arguments; libobs has its audio while a source runs.
        unsafe { obs_source_audio_output_seam_sample_rate() }
    }
    fn channels(&self) -> usize {
        // SAFETY: no arguments; libobs has its audio while a source runs.
        unsafe { obs_source_audio_output_seam_channels() }
    }
    fn next_audio_ts_min(&self) -> u64 {
        // SAFETY: see the impl.
        unsafe { obs_source_audio_output_seam_get_next_audio_ts_min(self.0.as_ptr()) }
    }
    fn set_next_audio_ts_min(&self, value: u64) {
        // SAFETY: see the impl.
        unsafe { obs_source_audio_output_seam_set_next_audio_ts_min(self.0.as_ptr(), value) }
    }
    fn monitoring_type(&self) -> i32 {
        // SAFETY: see the impl.
        unsafe { obs_source_audio_output_seam_get_monitoring_type(self.0.as_ptr()) }
    }
    fn async_unbuffered(&self) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_source_audio_output_seam_get_async_unbuffered(self.0.as_ptr()) }
    }
    fn async_decoupled(&self) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_source_audio_output_seam_get_async_decoupled(self.0.as_ptr()) }
    }
    fn compensating(&self) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_source_audio_output_seam_compensating(self.0.as_ptr()) }
    }
    fn set_compensation_error(&self, error: i64) {
        // SAFETY: see the impl; `compensating()` answered true.
        unsafe { obs_source_audio_output_seam_set_compensation_error(self.0.as_ptr(), error) }
    }
    fn log_ts_jump(&self, diff: u64, expected: u64, timestamp: u64) {
        // SAFETY: see the impl.
        unsafe {
            obs_source_audio_output_seam_log_ts_jump(self.0.as_ptr(), diff, expected, timestamp)
        }
    }
    fn log_ts_exceeded(&self, diff: u64, expected: u64, timestamp: u64) {
        // SAFETY: see the impl.
        unsafe {
            obs_source_audio_output_seam_log_ts_exceeded(self.0.as_ptr(), diff, expected, timestamp)
        }
    }
    fn muted(&self, os_time: u64) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_source_audio_output_seam_muted(self.0.as_ptr(), os_time) }
    }
    fn signal_audio_data(&self, data: *const AudioData, muted: bool) {
        // SAFETY: see the impl; `data` is the caller's live packet.
        unsafe {
            obs_source_audio_output_seam_signal_audio_data(self.0.as_ptr(), data.cast(), muted)
        }
    }
}

/// The source's input buffers, under `audio_buf_mutex`.
struct Buffers(AudioBuffers);

impl Buffers {
    /// The packet's samples for `channel`.
    ///
    /// # Safety
    /// `data` is a live packet.
    unsafe fn samples(data: *const AudioData, channel: usize) -> *const c_void {
        // SAFETY: a live packet; the index is checked.
        unsafe { (&(*data).data)[channel].cast() }
    }
}

impl core::Buffers for Buffers {
    type Data = *const AudioData;

    fn timing_set(&self) -> bool {
        self.0.timing_set()
    }
    fn set_timing_set(&self, value: bool) {
        self.0.set_timing_set(value);
    }
    fn timing_adjust(&self) -> u64 {
        self.0.timing_adjust()
    }
    fn set_timing_adjust(&self, value: u64) {
        self.0.set_timing_adjust(value);
    }
    fn next_audio_sys_ts_min(&self) -> u64 {
        self.0.next_audio_sys_ts_min()
    }
    fn set_next_audio_sys_ts_min(&self, value: u64) {
        self.0.set_next_audio_sys_ts_min(value);
    }
    fn audio_ts(&self) -> u64 {
        self.0.audio_ts()
    }
    fn set_audio_ts(&self, value: u64) {
        self.0.set_audio_ts(value);
    }
    fn clear_last_buf_size(&self) {
        self.0.clear_last_input_size();
    }
    fn sync_offset(&self) -> i64 {
        self.0.sync_offset()
    }
    fn last_sync_offset(&self) -> i64 {
        self.0.last_sync_offset()
    }
    fn set_last_sync_offset(&self, value: i64) {
        self.0.set_last_sync_offset(value);
    }
    fn resample_offset(&self) -> u64 {
        self.0.resample_offset()
    }
    fn last_output_frame_ts(&self) -> u64 {
        self.0.last_output_frame_ts()
    }
    fn own_clock_timing_adjust(&self) -> u64 {
        self.0.own_clock_timing_adjust()
    }
    fn set_own_clock_timing_adjust(&self, value: u64) {
        self.0.set_own_clock_timing_adjust(value);
    }
    fn own_clock_timing_set(&self) -> bool {
        self.0.own_clock_timing_set()
    }
    fn set_own_clock_timing_set(&self, value: bool) {
        self.0.set_own_clock_timing_set(value);
    }
    fn own_clock_compensation(&self) -> bool {
        self.0.own_clock_compensation()
    }
    fn set_own_clock_compensation(&self, value: bool) {
        self.0.set_own_clock_compensation(value);
    }
    fn own_clock_drift(&self) -> OwnClockDriftRaw {
        // SAFETY: the field's address, under the mutex, and `OwnClockDriftRaw`
        // is `struct obs_source_own_clock_drift`.
        unsafe { self.0.own_clock_drift().cast::<OwnClockDriftRaw>().read() }
    }
    fn set_own_clock_drift(&self, value: OwnClockDriftRaw) {
        // SAFETY: as above.
        unsafe {
            self.0
                .own_clock_drift()
                .cast::<OwnClockDriftRaw>()
                .write(value)
        }
    }
    fn buf_size(&self, channel: usize) -> usize {
        self.0.input_size(channel)
    }
    fn pop_front(&self, channel: usize, size: usize) {
        self.0.pop_front(channel, size);
    }
    fn pop_back(&self, channel: usize, size: usize) {
        self.0.pop_back(channel, size);
    }
    fn place(&self, channel: usize, placement: usize, data: *const AudioData, size: usize) {
        // SAFETY: the C caller's live packet, with `size` bytes for each output
        // channel, outside the source's buffers.
        unsafe {
            self.0
                .place(channel, placement, Self::samples(data, channel), size)
        }
    }
    fn push_back(&self, channel: usize, data: *const AudioData, size: usize) {
        // SAFETY: as for `place`.
        unsafe {
            self.0
                .push_back(channel, Self::samples(data, channel), size)
        }
    }
}

/// The input buffers of the C caller's source.
///
/// # Safety
/// `source` is a live source, not NULL. The caller holds its `audio_buf_mutex`
/// for as long as the value lives.
unsafe fn held(source: *mut c_void) -> ManuallyDrop<Buffers> {
    // SAFETY: not NULL, and the rest is the caller's.
    let buffers = unsafe { AudioBuffers::held(NonNull::new_unchecked(source)) };
    ManuallyDrop::new(Buffers(ManuallyDrop::into_inner(buffers)))
}

/// `void reset_audio_timing(obs_source_t *source, uint64_t timestamp, uint64_t
/// os_time)`.
///
/// # Safety
/// `source` is a live source, and the caller holds its `audio_buf_mutex`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn reset_audio_timing(source: *mut c_void, timestamp: u64, os_time: u64) {
    // SAFETY: the C caller's contract.
    let buffers = unsafe { held(source) };
    core::reset_audio_timing(&*buffers, timestamp, os_time);
}

/// `void reset_audio_data(obs_source_t *source, uint64_t os_time)`.
///
/// # Safety
/// `source` is a live source, and the caller holds its `audio_buf_mutex`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn reset_audio_data(source: *mut c_void, os_time: u64) {
    // SAFETY: the C caller's contract.
    let buffers = unsafe { held(source) };
    core::reset_audio_data(&*buffers, os_time);
}

/// `void reset_audio_data_at_sys_time(obs_source_t *source, uint64_t os_time)`.
///
/// # Safety
/// `source` is a live source, and the caller holds its `audio_buf_mutex`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn reset_audio_data_at_sys_time(source: *mut c_void, os_time: u64) {
    // SAFETY: the C caller's contract.
    let buffers = unsafe { held(source) };
    core::reset_audio_data_at_sys_time(&*buffers, os_time);
}

/// `void source_output_audio_data(obs_source_t *source, const struct audio_data
/// *data)`.
///
/// # Safety
/// `source` is a live source, the caller holds its `audio_mutex`, and `data` is
/// a live packet with the output's channels.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn source_output_audio_data(source: *mut c_void, data: *const AudioData) {
    // SAFETY: a live source and a live packet, per the contract above.
    let (source, timestamp, frames) = unsafe {
        (
            NonNull::new_unchecked(source),
            (*data).timestamp,
            (*data).frames,
        )
    };
    core::output_audio_data(
        &Seam(source),
        Packet {
            data,
            timestamp,
            frames,
        },
    );
}
