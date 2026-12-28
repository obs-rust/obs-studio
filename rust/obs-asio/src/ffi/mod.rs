//! C ABI shims for `plugins/win-asio/` linking `obs_asio-static` (`rust/obs-asio-native`).

use core::ffi::{CStr, c_char};
use core::slice;

use crate::clock_pll::AsioClockPll;
use crate::input_ring::{
    AsioInputRing, DrainedInputChunk, buffer_start_timestamp_ns, frames_to_ns,
};
use crate::{
    AsioDeviceBank, AsioSampleFormat, MAX_DEVICE_CHANNELS, OutputRoute, clear_hardware_buffer,
    compute_active_input_mask, convert_from_float, convert_to_float, decode_output_route,
    encode_output_route, is_blacklisted_driver,
};

/// C-compatible representation of [`OutputRoute`].
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ObsAsioOutputRoute {
    pub mix_index: i32,
    pub channel_index: i32,
}

impl From<OutputRoute> for ObsAsioOutputRoute {
    fn from(r: OutputRoute) -> Self {
        Self {
            mix_index: r.mix_index,
            channel_index: r.channel_index,
        }
    }
}

/// Opaque handle owning an [`AsioDeviceBank`].
pub struct ObsAsioBank(AsioDeviceBank);

/// Opaque handle owning an [`AsioClockPll`].
pub struct ObsAsioPll(AsioClockPll);

/// Opaque handle owning an [`AsioInputRing`].
pub struct ObsAsioInputRing(AsioInputRing);

/// C-compatible metadata for one chunk drained from [`ObsAsioInputRing`].
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ObsAsioInputChunk {
    pub frames: u32,
    pub sample_rate: u32,
    pub active_mask: u64,
    pub timestamp_ns: u64,
}

impl From<DrainedInputChunk> for ObsAsioInputChunk {
    fn from(c: DrainedInputChunk) -> Self {
        Self {
            frames: c.frames,
            sample_rate: c.sample_rate,
            active_mask: c.active_mask,
            timestamp_ns: c.timestamp_ns,
        }
    }
}

/// Validates a Steinberg `ASIOSampleType` and writes bit depth, stride, and float flag.
/// Returns `true` if supported.
///
/// # Safety
/// Optional output pointers must be null or valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_asio_format_init(
    asio_type: i32,
    out_bit_depth: *mut i32,
    out_byte_stride: *mut i32,
    out_is_float: *mut bool,
) -> bool {
    let Some(fmt) = AsioSampleFormat::from_asio_type(asio_type) else {
        return false;
    };
    if !out_bit_depth.is_null() {
        // SAFETY: caller provided non-null writable pointer.
        unsafe { *out_bit_depth = fmt.bit_depth() as i32 };
    }
    if !out_byte_stride.is_null() {
        // SAFETY: caller provided non-null writable pointer.
        unsafe { *out_byte_stride = fmt.byte_stride() as i32 };
    }
    if !out_is_float.is_null() {
        // SAFETY: caller provided non-null writable pointer.
        unsafe { *out_is_float = fmt.is_float() };
    }
    true
}

/// Converts `frames` samples from ASIO hardware buffer `src` to planar `f32` buffer `dst`.
///
/// # Safety
/// `src` must hold `frames * stride` readable bytes and `dst` must hold `frames` writable `f32`s.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_asio_format_convert_to_float(
    asio_type: i32,
    src: *const u8,
    dst: *mut f32,
    frames: i32,
) {
    let Some(fmt) = AsioSampleFormat::from_asio_type(asio_type) else {
        return;
    };
    if src.is_null() || dst.is_null() || frames <= 0 {
        return;
    }
    let n = frames as usize;
    let Some(bytes) = n.checked_mul(fmt.byte_stride()) else {
        return;
    };
    // SAFETY: caller guarantees buffer lengths match `frames`.
    let src_slice = unsafe { slice::from_raw_parts(src, bytes) };
    // SAFETY: caller guarantees `dst` has `n` writable `f32`s.
    let dst_slice = unsafe { slice::from_raw_parts_mut(dst, n) };
    convert_to_float(fmt, src_slice, dst_slice);
}

/// Converts `frames` planar `f32` samples from `src` to ASIO hardware buffer `dst`.
///
/// # Safety
/// `src` must hold `frames` readable `f32`s and `dst` must hold `frames * stride` writable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_asio_format_convert_from_float(
    asio_type: i32,
    src: *const f32,
    dst: *mut u8,
    frames: i32,
) {
    let Some(fmt) = AsioSampleFormat::from_asio_type(asio_type) else {
        return;
    };
    if src.is_null() || dst.is_null() || frames <= 0 {
        return;
    }
    let n = frames as usize;
    let Some(bytes) = n.checked_mul(fmt.byte_stride()) else {
        return;
    };
    // SAFETY: caller guarantees `src` has `n` readable `f32`s.
    let src_slice = unsafe { slice::from_raw_parts(src, n) };
    // SAFETY: caller guarantees `dst` has `bytes` writable bytes.
    let dst_slice = unsafe { slice::from_raw_parts_mut(dst, bytes) };
    convert_from_float(fmt, src_slice, dst_slice);
}

/// Zeroes `frames` samples in ASIO hardware buffer `dst`.
///
/// # Safety
/// `dst` must hold `frames * stride` writable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_asio_format_clear(asio_type: i32, dst: *mut u8, frames: i32) {
    let Some(fmt) = AsioSampleFormat::from_asio_type(asio_type) else {
        return;
    };
    if dst.is_null() || frames <= 0 {
        return;
    }
    let n = frames as usize;
    let Some(bytes) = n.checked_mul(fmt.byte_stride()) else {
        return;
    };
    // SAFETY: caller guarantees `dst` has `bytes` writable bytes.
    let dst_slice = unsafe { slice::from_raw_parts_mut(dst, bytes) };
    clear_hardware_buffer(fmt, dst_slice, n);
}

/// Returns whether a NUL-terminated UTF-8 driver name is blacklisted.
///
/// # Safety
/// `name` must be null or a valid NUL-terminated C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_asio_is_blacklisted_driver(
    name: *const c_char,
    debug_build: bool,
) -> bool {
    if name.is_null() {
        return false;
    }
    // SAFETY: caller guarantees valid NUL-terminated C string.
    let Ok(s) = unsafe { CStr::from_ptr(name) }.to_str() else {
        return false;
    };
    is_blacklisted_driver(s, debug_build)
}

/// Encodes `(mix_index, channel_index)` into the OBS property routing bitmask.
#[unsafe(no_mangle)]
pub extern "C" fn obs_asio_encode_output_route(mix_index: i32, channel_index: i32) -> i64 {
    if mix_index < 0 || channel_index < 0 {
        return -1;
    }
    encode_output_route(mix_index as usize, channel_index as usize)
}

/// Decodes a property bitmask into an [`ObsAsioOutputRoute`].
#[unsafe(no_mangle)]
pub extern "C" fn obs_asio_decode_output_route(
    encoded: i64,
    channel_count: i32,
) -> ObsAsioOutputRoute {
    if channel_count <= 0 {
        return ObsAsioOutputRoute {
            mix_index: -1,
            channel_index: -1,
        };
    }
    decode_output_route(encoded, channel_count as usize).into()
}

/// Computes the 64-bit active-input-channel bitmask from a flat `client_count * stride` table.
///
/// # Safety
/// `routes` must be null or point to `client_count * stride` readable `i32`s.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_asio_compute_active_input_mask(
    routes: *const i32,
    client_count: usize,
    stride: usize,
) -> u64 {
    if routes.is_null() || client_count == 0 || stride == 0 {
        return 0;
    }
    let Some(total) = client_count.checked_mul(stride) else {
        return 0;
    };
    // SAFETY: caller guarantees `routes` has `total` readable elements.
    let flat = unsafe { slice::from_raw_parts(routes, total) };
    compute_active_input_mask(&[flat])
}

/// Allocates a new lock-free [`ObsAsioBank`] for `output_channels` and `block_frames`.
#[unsafe(no_mangle)]
pub extern "C" fn obs_asio_bank_create(
    output_channels: u32,
    block_frames: u32,
) -> *mut ObsAsioBank {
    let Some(bank) = AsioDeviceBank::new(output_channels as usize, block_frames as usize) else {
        return core::ptr::null_mut();
    };
    Box::into_raw(Box::new(ObsAsioBank(bank)))
}

/// Destroys an [`ObsAsioBank`] created by [`obs_asio_bank_create`].
///
/// # Safety
/// `bank` must be null or exclusively owned by the caller.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_asio_bank_destroy(bank: *mut ObsAsioBank) {
    if !bank.is_null() {
        // SAFETY: caller guarantees exclusive ownership on teardown.
        drop(unsafe { Box::from_raw(bank) });
    }
}

/// Producer-side write of `frames` planar `f32` samples into output channel `ch`.
///
/// # Safety
/// `bank` must be live and `src` must have `frames` readable `f32`s.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_asio_bank_write_channel(
    bank: *const ObsAsioBank,
    ch: u32,
    src: *const f32,
    frames: u32,
) -> u32 {
    if bank.is_null() || src.is_null() || frames == 0 {
        return 0;
    }
    // SAFETY: caller guarantees `bank` is live.
    let b = unsafe { &(*bank).0 };
    // SAFETY: caller guarantees `src` has `frames` readable `f32`s.
    let slice = unsafe { slice::from_raw_parts(src, frames as usize) };
    b.write_output(ch as usize, slice) as u32
}

/// RT consumer-side single-pass render from channel `ch`'s FIFO directly into `dst`.
///
/// # Safety
/// `bank` must be live and `dst` must hold `frames * stride` writable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_asio_bank_render_channel(
    bank: *const ObsAsioBank,
    ch: u32,
    asio_type: i32,
    dst: *mut u8,
    frames: u32,
) -> u32 {
    let Some(fmt) = AsioSampleFormat::from_asio_type(asio_type) else {
        return 0;
    };
    if bank.is_null() || dst.is_null() || frames == 0 {
        return 0;
    }
    let n = frames as usize;
    let Some(bytes) = n.checked_mul(fmt.byte_stride()) else {
        return 0;
    };
    // SAFETY: caller guarantees `bank` is live.
    let b = unsafe { &(*bank).0 };
    // SAFETY: caller guarantees `dst` has `bytes` writable bytes.
    let out = unsafe { slice::from_raw_parts_mut(dst, bytes) };
    b.render_output_channel(ch as usize, fmt, out, n) as u32
}

/// Requests clearing of all output FIFOs on the next RT callback.
///
/// # Safety
/// `bank` must be null or live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_asio_bank_request_clear(bank: *const ObsAsioBank) {
    if !bank.is_null() {
        // SAFETY: caller guarantees `bank` is live.
        unsafe { &(*bank).0 }.request_clear();
    }
}

/// Returns true while a clear request is still pending.
///
/// # Safety
/// `bank` must be null or live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_asio_bank_clear_pending(bank: *const ObsAsioBank) -> bool {
    if bank.is_null() {
        return false;
    }
    // SAFETY: caller guarantees `bank` is live.
    unsafe { &(*bank).0 }.clear_pending()
}

/// Honors any pending clear request on the RT callback thread.
///
/// # Safety
/// `bank` must be null or live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_asio_bank_poll_clear(bank: *const ObsAsioBank) {
    if !bank.is_null() {
        // SAFETY: caller guarantees `bank` is live.
        unsafe { &(*bank).0 }.poll_and_clear();
    }
}

/// Stores the active-input-channel bitmask for RT input conversion skipping.
///
/// # Safety
/// `bank` must be null or live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_asio_bank_set_active_input_mask(bank: *const ObsAsioBank, mask: u64) {
    if !bank.is_null() {
        // SAFETY: caller guarantees `bank` is live.
        unsafe { &(*bank).0 }.set_active_input_mask(mask);
    }
}

/// Loads the active-input-channel bitmask on the RT callback thread.
///
/// # Safety
/// `bank` must be null or live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_asio_bank_active_input_mask(bank: *const ObsAsioBank) -> u64 {
    if bank.is_null() {
        return 0;
    }
    // SAFETY: caller guarantees `bank` is live.
    unsafe { &(*bank).0 }.active_input_mask()
}

/// Stores the cached OBS speaker layout and channel count off the RT thread.
///
/// # Safety
/// `bank` must be null or live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_asio_bank_set_audio_info(
    bank: *const ObsAsioBank,
    speakers: u32,
    obs_channels: u32,
) {
    if !bank.is_null() {
        // SAFETY: caller guarantees `bank` is live.
        unsafe { &(*bank).0 }.set_cached_audio_info(speakers, obs_channels);
    }
}

/// Reads the cached OBS speaker layout and channel count on the RT thread.
///
/// # Safety
/// `bank` must be null or live; non-null output pointers must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_asio_bank_audio_info(
    bank: *const ObsAsioBank,
    out_speakers: *mut u32,
    out_obs_channels: *mut u32,
) {
    if bank.is_null() {
        return;
    }
    // SAFETY: caller guarantees `bank` is live.
    let (speakers, channels) = unsafe { &(*bank).0 }.cached_audio_info();
    if !out_speakers.is_null() {
        // SAFETY: caller provided writable pointer.
        unsafe { *out_speakers = speakers };
    }
    if !out_obs_channels.is_null() {
        // SAFETY: caller provided writable pointer.
        unsafe { *out_obs_channels = channels };
    }
}

/// Records on the RT thread that `bufferSwitchTimeInfo` was invoked unexpectedly.
///
/// # Safety
/// `bank` must be null or live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_asio_bank_note_time_info_compat(bank: *const ObsAsioBank) {
    if !bank.is_null() {
        // SAFETY: caller guarantees `bank` is live.
        unsafe { &(*bank).0 }.note_time_info_compat();
    }
}

/// Polls (off-RT) whether the `bufferSwitchTimeInfo` compatibility warning should be logged.
///
/// # Safety
/// `bank` must be null or live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_asio_bank_take_time_info_warning(bank: *const ObsAsioBank) -> bool {
    if bank.is_null() {
        return false;
    }
    // SAFETY: caller guarantees `bank` is live.
    unsafe { &(*bank).0 }.take_time_info_compat_warning()
}

/// Updates atomic hardware `(input_samples, output_samples)` latencies on `bank`.
///
/// # Safety
/// `bank` must be null or live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_asio_bank_set_latencies(
    bank: *const ObsAsioBank,
    input_samples: u32,
    output_samples: u32,
) {
    if !bank.is_null() {
        // SAFETY: caller guarantees `bank` is live.
        unsafe { &(*bank).0 }.set_latencies(input_samples, output_samples);
    }
}

/// Reads atomic hardware `(input_samples, output_samples)` latencies from `bank`.
///
/// # Safety
/// `bank` must be null or live; output pointers may be null or writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_asio_bank_latencies(
    bank: *const ObsAsioBank,
    out_input: *mut u32,
    out_output: *mut u32,
) {
    if bank.is_null() {
        return;
    }
    // SAFETY: caller guarantees `bank` is live.
    let (inp, out) = unsafe { &(*bank).0 }.latencies();
    if !out_input.is_null() {
        // SAFETY: caller provided writable pointer.
        unsafe { *out_input = inp };
    }
    if !out_output.is_null() {
        // SAFETY: caller provided writable pointer.
        unsafe { *out_output = out };
    }
}

/// Records whether the driver supports `kAsioCanInputMonitor`.
///
/// # Safety
/// `bank` must be null or live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_asio_bank_set_input_monitor_supported(
    bank: *const ObsAsioBank,
    supported: bool,
) {
    if !bank.is_null() {
        // SAFETY: caller guarantees `bank` is live.
        unsafe { &(*bank).0 }.set_input_monitor_supported(supported);
    }
}

/// Returns whether the driver supports `kAsioCanInputMonitor`.
///
/// # Safety
/// `bank` must be null or live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_asio_bank_input_monitor_supported(bank: *const ObsAsioBank) -> bool {
    if bank.is_null() {
        return false;
    }
    // SAFETY: caller guarantees `bank` is live.
    unsafe { &(*bank).0 }.input_monitor_supported()
}

/// Returns whether `bank`'s output ring buffers use mirrored virtual memory.
///
/// # Safety
/// `bank` must be null or live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_asio_bank_is_mirrored(bank: *const ObsAsioBank) -> bool {
    if bank.is_null() {
        return false;
    }
    // SAFETY: caller guarantees `bank` is live.
    unsafe { &(*bank).0 }.ring_backing_is_mirrored()
}

/// Allocates a new software clock PLL for `sample_rate` Hz.
#[unsafe(no_mangle)]
pub extern "C" fn obs_asio_pll_create(sample_rate: f64) -> *mut ObsAsioPll {
    Box::into_raw(Box::new(ObsAsioPll(AsioClockPll::new(sample_rate))))
}

/// Destroys a PLL created by [`obs_asio_pll_create`].
///
/// # Safety
/// `pll` must be null or exclusively owned by the caller.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_asio_pll_destroy(pll: *mut ObsAsioPll) {
    if !pll.is_null() {
        // SAFETY: caller guarantees exclusive ownership on teardown.
        drop(unsafe { Box::from_raw(pll) });
    }
}

/// Resets `pll` for a new `sample_rate` Hz.
///
/// # Safety
/// `pll` must be null or exclusively accessed by the caller.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_asio_pll_reset(pll: *mut ObsAsioPll, sample_rate: f64) {
    if !pll.is_null() {
        // SAFETY: caller guarantees exclusive access on reset.
        unsafe { &mut (*pll).0 }.reset(sample_rate);
    }
}

/// Feeds a hardware `bufferSwitchTimeInfo` observation into `pll` and returns the
/// drift-compensated monotonic timestamp in nanoseconds.
///
/// # Safety
/// `pll` must be null or exclusively accessed on the single ASIO callback thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_asio_pll_update(
    pll: *mut ObsAsioPll,
    sample_pos: u64,
    host_now_ns: u64,
    has_driver_sys_ns: bool,
    driver_sys_ns: u64,
) -> u64 {
    if pll.is_null() {
        return host_now_ns;
    }
    let sys_opt = has_driver_sys_ns.then_some(driver_sys_ns);
    // SAFETY: ASIO invokes bufferSwitch/bufferSwitchTimeInfo sequentially on one RT thread.
    unsafe { &mut (*pll).0 }.update(sample_pos, host_now_ns, sys_opt)
}

/// Converts `frames` at `sample_rate` Hz to nanoseconds.
#[unsafe(no_mangle)]
pub extern "C" fn obs_asio_frames_to_ns(frames: u64, sample_rate: u32) -> u64 {
    frames_to_ns(frames, sample_rate)
}

/// Subtracts one captured block duration from `callback_end_ts_ns` (saturating at 0).
#[unsafe(no_mangle)]
pub extern "C" fn obs_asio_buffer_start_timestamp_ns(
    callback_end_ts_ns: u64,
    frames: u32,
    sample_rate: u32,
) -> u64 {
    buffer_start_timestamp_ns(callback_end_ts_ns, frames, sample_rate)
}

/// Allocates a new lock-free [`ObsAsioInputRing`] for `input_channels` and `capacity_frames`.
#[unsafe(no_mangle)]
pub extern "C" fn obs_asio_input_ring_create(
    input_channels: u32,
    capacity_frames: u32,
) -> *mut ObsAsioInputRing {
    let Some(ring) = AsioInputRing::new(input_channels as usize, capacity_frames as usize) else {
        return core::ptr::null_mut();
    };
    Box::into_raw(Box::new(ObsAsioInputRing(ring)))
}

/// Destroys an [`ObsAsioInputRing`] created by [`obs_asio_input_ring_create`].
///
/// # Safety
/// `ring` must be null or exclusively owned by the caller.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_asio_input_ring_destroy(ring: *mut ObsAsioInputRing) {
    if !ring.is_null() {
        // SAFETY: caller guarantees exclusive ownership on teardown.
        drop(unsafe { Box::from_raw(ring) });
    }
}

/// Producer-side (RT callback) non-blocking push of one planar `f32` capture block.
///
/// # Safety
/// `ring` must be live; if `planes` is non-null it must point to `channel_count`
/// pointers, and every non-null entry whose bit is set in `active_mask` must
/// point to `frames` readable `f32` samples.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_asio_input_ring_push_planar(
    ring: *const ObsAsioInputRing,
    planes: *const *const f32,
    channel_count: u32,
    frames: u32,
    active_mask: u64,
    timestamp_ns: u64,
    sample_rate: u32,
) -> bool {
    if ring.is_null() || frames == 0 {
        return false;
    }
    // SAFETY: caller guarantees `ring` is live.
    let r = unsafe { &(*ring).0 };
    let ring_ch = r.input_channels();
    let n = frames as usize;
    let mut slices: [&[f32]; MAX_DEVICE_CHANNELS] = [&[]; MAX_DEVICE_CHANNELS];
    let mut effective_mask = 0u64;
    if !planes.is_null() && active_mask != 0 {
        let ch_limit = (channel_count as usize)
            .min(ring_ch)
            .min(MAX_DEVICE_CHANNELS);
        // SAFETY: caller guarantees `planes` has `channel_count` readable pointers.
        let ptrs = unsafe { slice::from_raw_parts(planes, ch_limit) };
        for (ch, &ptr) in ptrs.iter().enumerate() {
            if ((active_mask >> ch) & 1) != 0 && !ptr.is_null() {
                // SAFETY: caller guarantees each active plane has `n` readable `f32`s.
                slices[ch] = unsafe { slice::from_raw_parts(ptr, n) };
                effective_mask |= 1u64 << ch;
            }
        }
    }
    r.push_planar(
        &slices[..ring_ch],
        n,
        effective_mask,
        timestamp_ns,
        sample_rate,
    )
}

/// Consumer-side (non-RT thread) bounded drain of up to `max_frames` frames.
///
/// # Safety
/// `ring` must be live, `out_chunk` must be non-null and writable, and if
/// `out_planes` is non-null it must point to `channel_count` pointers where
/// every non-null entry points to a disjoint buffer of `max_frames` writable `f32`s.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_asio_input_ring_drain_chunk(
    ring: *const ObsAsioInputRing,
    out_planes: *const *mut f32,
    channel_count: u32,
    max_frames: u32,
    out_chunk: *mut ObsAsioInputChunk,
) -> bool {
    if ring.is_null() || out_chunk.is_null() || max_frames == 0 {
        return false;
    }
    // SAFETY: caller guarantees `ring` is live.
    let r = unsafe { &(*ring).0 };
    let ring_ch = r.input_channels();
    let max_n = max_frames as usize;
    let mut out_slices: [&mut [f32]; MAX_DEVICE_CHANNELS] = core::array::from_fn(|_| &mut [][..]);
    if !out_planes.is_null() {
        let ch_limit = (channel_count as usize)
            .min(ring_ch)
            .min(MAX_DEVICE_CHANNELS);
        // SAFETY: caller guarantees `out_planes` has `channel_count` readable pointers.
        let ptrs = unsafe { slice::from_raw_parts(out_planes, ch_limit) };
        for (ch, &ptr) in ptrs.iter().enumerate() {
            if !ptr.is_null() {
                // SAFETY: caller guarantees each non-null output plane is disjoint and writable for `max_n`.
                out_slices[ch] = unsafe { slice::from_raw_parts_mut(ptr, max_n) };
            }
        }
    }
    let Some(chunk) = r.drain_chunk(&mut out_slices[..ring_ch], max_n) else {
        return false;
    };
    // SAFETY: caller guarantees `out_chunk` is non-null and writable.
    unsafe { *out_chunk = chunk.into() };
    true
}

/// Atomically takes and resets `(overrun_events, overrun_frames)` off the RT thread.
///
/// # Safety
/// `ring` must be null or live; non-null output pointers must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_asio_input_ring_take_overruns(
    ring: *const ObsAsioInputRing,
    out_events: *mut u64,
    out_frames: *mut u64,
) {
    if ring.is_null() {
        if !out_events.is_null() {
            // SAFETY: caller provided writable pointer.
            unsafe { *out_events = 0 };
        }
        if !out_frames.is_null() {
            // SAFETY: caller provided writable pointer.
            unsafe { *out_frames = 0 };
        }
        return;
    }
    // SAFETY: caller guarantees `ring` is live.
    let (events, frames) = unsafe { &(*ring).0 }.take_overruns();
    if !out_events.is_null() {
        // SAFETY: caller provided writable pointer.
        unsafe { *out_events = events };
    }
    if !out_frames.is_null() {
        // SAFETY: caller provided writable pointer.
        unsafe { *out_frames = frames };
    }
}

/// Consumer-side clear of all queued frames and metadata in `ring`.
///
/// # Safety
/// `ring` must be null or live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_asio_input_ring_clear(ring: *const ObsAsioInputRing) {
    if !ring.is_null() {
        // SAFETY: caller guarantees `ring` is live.
        unsafe { &(*ring).0 }.clear();
    }
}
