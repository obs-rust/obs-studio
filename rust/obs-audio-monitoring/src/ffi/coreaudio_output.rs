//! C ABI for `libobs/audio-monitoring/osx/coreaudio-output.c.h` (#7071).
//!
//! `coreaudio-output.c.h` holds the monitor's rules; the adapter,
//! `coreaudio-output-adapter.c.h`, keeps `struct audio_monitor`, every
//! CoreAudio and libobs call, the real-time HAL IOProc body and the ten log
//! lines, and answers the `coreaudio_out_*` steps for the safe core in
//! [`crate::coreaudio_output`]. No CoreAudio type and no field of
//! `struct audio_monitor` crosses this boundary: a monitor, a source, a
//! CFString, a packet's call and an `AudioQueueBufferRef` are opaque
//! pointers, and the four plain structs travel by value.
//!
//! Three symbols are the C callbacks the adapter and libobs name:
//! `on_audio_pause()` and `on_audio_playback()`, which the adapter registers
//! on the source, and `coreaudio_buffer_audio()`, which it hands to
//! `AudioQueueNewOutput()`. They are declared in `coreaudio-output-monitor.h`
//! without `EXPORT`, as `audio_monitor_create()`, `_reset()` and `_destroy()`
//! are in `obs-internal.h`, so all six shims stay hidden through
//! `rust-hidden.d`.
//!
//! macOS is the only host that calls them, and the only host whose C no
//! longer defines them: the pulse, null and wasapi backends each keep
//! `audio_monitor_create()`, `_reset()` and `_destroy()` (wasapi in its own
//! shims, `ffi/wasapi_monitor.rs`), so the module is
//! `#[cfg(all(target_os = "macos", feature = "libobs-adapters"))]` and
//! those hosts have no second definition to collide with.

use core::ffi::{c_char, c_void};

use crate::coreaudio_output::{
    self, Host, Log, OutputInfo, QueueFormat, ResampleFormat, StreamFormat,
};

/// `MAX_AV_PLANES` of `media-io/media-io-defs.h`.
const MAX_AV_PLANES: usize = 8;

/// `audio_output_get_info(obs->audio.audio)`'s two fields the monitor uses;
/// the C's `struct coreaudio_out_output_info`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct OutputInfoC {
    sample_rate: u32,
    speakers: i32,
}

/// `struct resample_info` without its format, which the adapter derives from
/// `planar`; the C's `struct coreaudio_out_resample_format`.
#[repr(C)]
#[derive(Clone, Copy)]
struct ResampleFormatC {
    sample_rate: u32,
    speakers: i32,
    planar: bool,
}

/// The HAL device's `AudioStreamBasicDescription` fields the monitor reads;
/// the C's `struct coreaudio_out_stream_format`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct StreamFormatC {
    format_id: u32,
    format_flags: u32,
    bits_per_channel: u32,
    sample_rate: f64,
    channels: u32,
}

/// The monitor's queue format; the C's `struct coreaudio_out_queue_format`,
/// which the adapter turns into the `AudioStreamBasicDescription` it hands to
/// `AudioQueueNewOutput()`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct QueueFormatC {
    sample_rate: f64,
    format_id: u32,
    format_flags: u32,
    bytes_per_packet: u32,
    frames_per_packet: u32,
    bytes_per_frame: u32,
    channels_per_frame: u32,
    bits_per_channel: u32,
}

/// `struct audio_data` of `media-io/audio-io.h`, as far as the monitor's
/// steps read it: the planes and the frame count. No step of the monitor
/// reads the packet's `timestamp`, which follows them in the C struct.
#[repr(C)]
struct AudioDataC {
    data: [*mut u8; MAX_AV_PLANES],
    frames: u32,
}

impl From<OutputInfoC> for OutputInfo {
    fn from(value: OutputInfoC) -> Self {
        Self {
            sample_rate: value.sample_rate,
            speakers: value.speakers,
        }
    }
}

impl From<StreamFormatC> for StreamFormat {
    fn from(value: StreamFormatC) -> Self {
        Self {
            format_id: value.format_id,
            format_flags: value.format_flags,
            bits_per_channel: value.bits_per_channel,
            sample_rate: value.sample_rate,
            channels: value.channels,
        }
    }
}

impl From<ResampleFormat> for ResampleFormatC {
    fn from(value: ResampleFormat) -> Self {
        Self {
            sample_rate: value.sample_rate,
            speakers: value.speakers,
            planar: value.planar,
        }
    }
}

impl From<QueueFormat> for QueueFormatC {
    fn from(value: QueueFormat) -> Self {
        Self {
            sample_rate: value.sample_rate,
            format_id: value.format_id,
            format_flags: value.format_flags,
            bytes_per_packet: value.bytes_per_packet,
            frames_per_packet: value.frames_per_packet,
            bytes_per_frame: value.bytes_per_frame,
            channels_per_frame: value.channels_per_frame,
            bits_per_channel: value.bits_per_channel,
        }
    }
}

// The 101 steps of `audio-monitoring/osx/coreaudio-output-adapter.h`, in its
// order: the monitor's fields, its deques, the source queries, the ten log
// lines, the device and stream queries, the HAL path, the AudioQueue path,
// one packet's call and the registration in `obs->audio.monitors`. A monitor,
// a source, a CFString, a call and a buffer are opaque pointers;
// `coreaudio_out_activate_refs()` returns the C's `long`, 64-bit on macOS.
unsafe extern "C" {
    fn coreaudio_out_new_monitor() -> *mut c_void;
    fn coreaudio_out_release_monitor(monitor: *mut c_void);
    fn coreaudio_out_zero_monitor(monitor: *mut c_void);
    fn coreaudio_out_set_source(monitor: *mut c_void, source: *mut c_void);
    fn coreaudio_out_source(monitor: *mut c_void) -> *mut c_void;
    fn coreaudio_out_has_source(monitor: *mut c_void) -> bool;
    fn coreaudio_out_set_ignore(monitor: *mut c_void);
    fn coreaudio_out_ignored(monitor: *mut c_void) -> bool;
    fn coreaudio_out_set_channels(monitor: *mut c_void, channels: u32);
    fn coreaudio_out_channels(monitor: *mut c_void) -> u32;
    fn coreaudio_out_set_buffer_size(monitor: *mut c_void, size: usize);
    fn coreaudio_out_set_wait_size(monitor: *mut c_void, size: usize);
    fn coreaudio_out_buffer_size(monitor: *mut c_void) -> usize;
    fn coreaudio_out_wait_size(monitor: *mut c_void) -> usize;
    fn coreaudio_out_active(monitor: *mut c_void) -> bool;
    fn coreaudio_out_set_active(monitor: *mut c_void, active: bool);
    fn coreaudio_out_paused(monitor: *mut c_void) -> bool;
    fn coreaudio_out_set_paused(monitor: *mut c_void, paused: bool);
    fn coreaudio_out_use_hal(monitor: *mut c_void) -> bool;
    fn coreaudio_out_set_hal(monitor: *mut c_void, use_hal: bool);
    fn coreaudio_out_output_info() -> OutputInfoC;
    fn coreaudio_out_init_mutex_value(monitor: *mut c_void);
    fn coreaudio_out_init_mutex(monitor: *mut c_void) -> bool;
    fn coreaudio_out_destroy_mutex(monitor: *mut c_void);
    fn coreaudio_out_lock(monitor: *mut c_void);
    fn coreaudio_out_unlock(monitor: *mut c_void);
    fn coreaudio_out_free_new_data(monitor: *mut c_void);
    fn coreaudio_out_free_deques(monitor: *mut c_void);
    fn coreaudio_out_empty_buffers_size(monitor: *mut c_void) -> usize;
    fn coreaudio_out_new_data_size(monitor: *mut c_void) -> usize;
    fn coreaudio_out_pointer_size() -> usize;
    fn coreaudio_out_push_empty_buffer(monitor: *mut c_void, buf: *mut c_void);
    fn coreaudio_out_pop_empty_buffer(monitor: *mut c_void) -> *mut c_void;
    fn coreaudio_out_push_buffer(monitor: *mut c_void, buf: *mut c_void);
    fn coreaudio_out_push_new_data(monitor: *mut c_void, call: *mut c_void, bytes: usize);
    fn coreaudio_out_fill_buffer_data(monitor: *mut c_void, buf: *mut c_void);
    fn coreaudio_out_output_flags(source: *mut c_void) -> u32;
    fn coreaudio_out_user_volume(source: *mut c_void) -> f32;
    fn coreaudio_out_activate_refs(source: *mut c_void) -> i64;
    fn coreaudio_out_self_monitor_matches(
        source: *mut c_void,
        monitoring_id: *const c_char,
    ) -> bool;
    fn coreaudio_out_add_callbacks(monitor: *mut c_void);
    fn coreaudio_out_remove_callbacks(monitor: *mut c_void);

    fn coreaudio_out_log_enqueue_buffer_failed(monitor: *mut c_void, status: i32);
    fn coreaudio_out_log_failed_to_enqueue_buffer(monitor: *mut c_void);
    fn coreaudio_out_log_queue_create_failed(monitor: *mut c_void, status: i32);
    fn coreaudio_out_log_set_current_device_failed(monitor: *mut c_void, status: i32);
    fn coreaudio_out_log_set_volume_failed(monitor: *mut c_void, status: i32);
    fn coreaudio_out_log_allocate_buffer_failed(monitor: *mut c_void, status: i32);
    fn coreaudio_out_log_init_mutex_failed(monitor: *mut c_void);
    fn coreaudio_out_log_create_resampler_failed(monitor: *mut c_void);
    fn coreaudio_out_log_start_failed(monitor: *mut c_void, status: i32);
    fn coreaudio_out_log_hal_initialized(monitor: *mut c_void, channels: u32, sample_rate: f64);

    fn coreaudio_out_copy_device_id() -> *mut c_char;
    fn coreaudio_out_free_device_id(uid: *mut c_char);
    fn coreaudio_out_device_id_is_current(uid: *const c_char) -> bool;
    fn coreaudio_out_has_device_id(uid: *const c_char) -> bool;
    fn coreaudio_out_device_id_is_default(uid: *const c_char) -> bool;
    fn coreaudio_out_unknown_device() -> u32;
    fn coreaudio_out_device_is_unknown(device: u32) -> bool;
    fn coreaudio_out_default_output_device(status: *mut i32) -> u32;
    fn coreaudio_out_cfstring_from_uid(uid: *const c_char) -> *mut c_void;
    fn coreaudio_out_cfstring_is_null(cf_uid: *mut c_void) -> bool;
    fn coreaudio_out_translate_uid_to_device(cf_uid: *mut c_void, device: *mut u32) -> i32;
    fn coreaudio_out_cf_release(cf_uid: *mut c_void);
    fn coreaudio_out_stream_format(device: u32, status: *mut i32) -> StreamFormatC;

    fn coreaudio_out_create_ring(monitor: *mut c_void, index: u32) -> bool;
    fn coreaudio_out_destroy_ring(monitor: *mut c_void, index: u32);
    fn coreaudio_out_clear_ring(monitor: *mut c_void, index: u32);
    fn coreaudio_out_create_resampler(
        monitor: *mut c_void,
        to: ResampleFormatC,
        from: ResampleFormatC,
    );
    fn coreaudio_out_has_resampler(monitor: *mut c_void) -> bool;
    fn coreaudio_out_destroy_resampler(monitor: *mut c_void);
    fn coreaudio_out_set_hal_device(monitor: *mut c_void, device: u32, channels: u32);
    fn coreaudio_out_clear_hal_device(monitor: *mut c_void);
    fn coreaudio_out_create_io_proc(monitor: *mut c_void, device: u32) -> i32;
    fn coreaudio_out_start_device(monitor: *mut c_void) -> i32;
    fn coreaudio_out_has_io_proc(monitor: *mut c_void) -> bool;
    fn coreaudio_out_stop_device(monitor: *mut c_void);
    fn coreaudio_out_destroy_io_proc(monitor: *mut c_void);

    fn coreaudio_out_create_queue(monitor: *mut c_void, format: QueueFormatC) -> i32;
    fn coreaudio_out_set_queue_device(monitor: *mut c_void, cf_uid: *mut c_void) -> i32;
    fn coreaudio_out_set_queue_volume(monitor: *mut c_void) -> i32;
    fn coreaudio_out_allocate_buffer(monitor: *mut c_void, index: u32) -> i32;
    fn coreaudio_out_push_allocated_buffer(monitor: *mut c_void, index: u32);
    fn coreaudio_out_buffer(monitor: *mut c_void, index: u32) -> *mut c_void;
    fn coreaudio_out_has_buffer(monitor: *mut c_void, index: u32) -> bool;
    fn coreaudio_out_enqueue_buffer(monitor: *mut c_void, buf: *mut c_void) -> i32;
    fn coreaudio_out_stop_queue(monitor: *mut c_void, immediate: bool);
    fn coreaudio_out_start_queue(monitor: *mut c_void) -> i32;
    fn coreaudio_out_start_queue_unchecked(monitor: *mut c_void);
    fn coreaudio_out_pause_queue(monitor: *mut c_void);
    fn coreaudio_out_free_buffer(monitor: *mut c_void, buf: *mut c_void);
    fn coreaudio_out_dispose_queue(monitor: *mut c_void);
    fn coreaudio_out_has_queue(monitor: *mut c_void) -> bool;

    fn coreaudio_out_call_create(monitor: *mut c_void) -> *mut c_void;
    fn coreaudio_out_call_destroy(call: *mut c_void);
    fn coreaudio_out_resample(call: *mut c_void, input: *const *mut u8, frames: u32) -> bool;
    fn coreaudio_out_resample_frames(call: *mut c_void) -> u32;
    fn coreaudio_out_has_plane(call: *mut c_void, index: u32) -> bool;
    fn coreaudio_out_scale_plane(call: *mut c_void, index: u32, vol: f32);
    fn coreaudio_out_apply_volume(call: *mut c_void, vol: f32);
    fn coreaudio_out_ring_write(monitor: *mut c_void, index: u32, call: *mut c_void);

    fn coreaudio_out_register_monitor_if_current(monitor: *mut c_void, uid: *const c_char) -> bool;
    fn coreaudio_out_unregister_monitor(monitor: *mut c_void);
}

/// The host for one shim call. It holds nothing: every field the C keeps in
/// `struct audio_monitor` and every per-call local stays on the adapter's
/// side of the boundary.
struct Adapter;

impl Host for Adapter {
    type Monitor = *mut c_void;
    type Source = *mut c_void;
    type Device = u32;
    type DeviceId = *mut c_char;
    type CfString = *mut c_void;
    type Call = *mut c_void;
    type Buffer = *mut c_void;
    type AudioData = *const c_void;

    fn new_monitor(&mut self) -> Self::Monitor {
        // SAFETY: no argument; the adapter allocates it.
        unsafe { coreaudio_out_new_monitor() }
    }

    fn release_monitor(&mut self, monitor: Self::Monitor) {
        // SAFETY: a monitor the adapter returned, released once.
        unsafe { coreaudio_out_release_monitor(monitor) };
    }

    fn zero_monitor(&mut self, monitor: Self::Monitor) {
        // SAFETY: a monitor the adapter returned, still owned.
        unsafe { coreaudio_out_zero_monitor(monitor) };
    }

    fn set_source(&mut self, monitor: Self::Monitor, source: Self::Source) {
        // SAFETY: a monitor the adapter returned and the source it is for.
        unsafe { coreaudio_out_set_source(monitor, source) };
    }

    fn source(&mut self, monitor: Self::Monitor) -> Self::Source {
        // SAFETY: a monitor the adapter returned.
        unsafe { coreaudio_out_source(monitor) }
    }

    fn has_source(&mut self, monitor: Self::Monitor) -> bool {
        // SAFETY: a monitor the adapter returned.
        unsafe { coreaudio_out_has_source(monitor) }
    }

    fn set_ignore(&mut self, monitor: Self::Monitor) {
        // SAFETY: a monitor the adapter returned.
        unsafe { coreaudio_out_set_ignore(monitor) };
    }

    fn ignored(&mut self, monitor: Self::Monitor) -> bool {
        // SAFETY: a monitor the adapter returned.
        unsafe { coreaudio_out_ignored(monitor) }
    }

    fn set_channels(&mut self, monitor: Self::Monitor, channels: u32) {
        // SAFETY: a monitor the adapter returned.
        unsafe { coreaudio_out_set_channels(monitor, channels) };
    }

    fn channels(&mut self, monitor: Self::Monitor) -> u32 {
        // SAFETY: a monitor the adapter returned.
        unsafe { coreaudio_out_channels(monitor) }
    }

    fn set_buffer_size(&mut self, monitor: Self::Monitor, size: usize) {
        // SAFETY: a monitor the adapter returned.
        unsafe { coreaudio_out_set_buffer_size(monitor, size) };
    }

    fn set_wait_size(&mut self, monitor: Self::Monitor, size: usize) {
        // SAFETY: a monitor the adapter returned.
        unsafe { coreaudio_out_set_wait_size(monitor, size) };
    }

    fn buffer_size(&mut self, monitor: Self::Monitor) -> usize {
        // SAFETY: a monitor the adapter returned.
        unsafe { coreaudio_out_buffer_size(monitor) }
    }

    fn wait_size(&mut self, monitor: Self::Monitor) -> usize {
        // SAFETY: a monitor the adapter returned.
        unsafe { coreaudio_out_wait_size(monitor) }
    }

    fn active(&mut self, monitor: Self::Monitor) -> bool {
        // SAFETY: a monitor the adapter returned.
        unsafe { coreaudio_out_active(monitor) }
    }

    fn set_active(&mut self, monitor: Self::Monitor, active: bool) {
        // SAFETY: a monitor the adapter returned.
        unsafe { coreaudio_out_set_active(monitor, active) };
    }

    fn paused(&mut self, monitor: Self::Monitor) -> bool {
        // SAFETY: a monitor the adapter returned.
        unsafe { coreaudio_out_paused(monitor) }
    }

    fn set_paused(&mut self, monitor: Self::Monitor, paused: bool) {
        // SAFETY: a monitor the adapter returned.
        unsafe { coreaudio_out_set_paused(monitor, paused) };
    }

    fn use_hal(&mut self, monitor: Self::Monitor) -> bool {
        // SAFETY: a monitor the adapter returned.
        unsafe { coreaudio_out_use_hal(monitor) }
    }

    fn set_hal(&mut self, monitor: Self::Monitor, use_hal: bool) {
        // SAFETY: a monitor the adapter returned.
        unsafe { coreaudio_out_set_hal(monitor, use_hal) };
    }

    fn output_info(&mut self) -> OutputInfo {
        // SAFETY: no argument; the adapter reads `obs->audio.audio`'s info.
        unsafe { coreaudio_out_output_info() }.into()
    }

    fn init_mutex_value(&mut self, monitor: Self::Monitor) {
        // SAFETY: a monitor the adapter returned.
        unsafe { coreaudio_out_init_mutex_value(monitor) };
    }

    fn init_mutex(&mut self, monitor: Self::Monitor) -> bool {
        // SAFETY: a monitor the adapter returned.
        unsafe { coreaudio_out_init_mutex(monitor) }
    }

    fn destroy_mutex(&mut self, monitor: Self::Monitor) {
        // SAFETY: a monitor the adapter returned, its mutex initialized.
        unsafe { coreaudio_out_destroy_mutex(monitor) };
    }

    fn lock(&mut self, monitor: Self::Monitor) {
        // SAFETY: a monitor the adapter returned.
        unsafe { coreaudio_out_lock(monitor) };
    }

    fn unlock(&mut self, monitor: Self::Monitor) {
        // SAFETY: a monitor the adapter returned, locked by `lock()`.
        unsafe { coreaudio_out_unlock(monitor) };
    }

    fn free_new_data(&mut self, monitor: Self::Monitor) {
        // SAFETY: a monitor the adapter returned.
        unsafe { coreaudio_out_free_new_data(monitor) };
    }

    fn free_deques(&mut self, monitor: Self::Monitor) {
        // SAFETY: a monitor the adapter returned.
        unsafe { coreaudio_out_free_deques(monitor) };
    }

    fn empty_buffers_size(&mut self, monitor: Self::Monitor) -> usize {
        // SAFETY: a monitor the adapter returned.
        unsafe { coreaudio_out_empty_buffers_size(monitor) }
    }

    fn new_data_size(&mut self, monitor: Self::Monitor) -> usize {
        // SAFETY: a monitor the adapter returned.
        unsafe { coreaudio_out_new_data_size(monitor) }
    }

    fn pointer_size(&mut self) -> usize {
        // SAFETY: no argument; the adapter returns `sizeof(AudioQueueBufferRef)`.
        unsafe { coreaudio_out_pointer_size() }
    }

    fn push_empty_buffer(&mut self, monitor: Self::Monitor, buf: Self::Buffer) {
        // SAFETY: a monitor the adapter returned and one of its buffers.
        unsafe { coreaudio_out_push_empty_buffer(monitor, buf) };
    }

    fn pop_empty_buffer(&mut self, monitor: Self::Monitor) -> Self::Buffer {
        // SAFETY: a monitor the adapter returned, with a buffer on its free list.
        unsafe { coreaudio_out_pop_empty_buffer(monitor) }
    }

    fn push_buffer(&mut self, monitor: Self::Monitor, buf: Self::Buffer) {
        // SAFETY: a monitor the adapter returned and the buffer just popped.
        unsafe { coreaudio_out_push_buffer(monitor, buf) };
    }

    fn push_new_data(&mut self, monitor: Self::Monitor, call: Self::Call, bytes: usize) {
        // SAFETY: a monitor the adapter returned and the packet's call.
        unsafe { coreaudio_out_push_new_data(monitor, call, bytes) };
    }

    fn fill_buffer_data(&mut self, monitor: Self::Monitor, buf: Self::Buffer) {
        // SAFETY: a monitor the adapter returned and its buffer.
        unsafe { coreaudio_out_fill_buffer_data(monitor, buf) };
    }

    fn output_flags(&mut self, source: Self::Source) -> u32 {
        // SAFETY: the source whose monitoring libobs just validated.
        unsafe { coreaudio_out_output_flags(source) }
    }

    fn user_volume(&mut self, source: Self::Source) -> f32 {
        // SAFETY: the source whose monitoring libobs just validated.
        unsafe { coreaudio_out_user_volume(source) }
    }

    fn activate_refs(&mut self, source: Self::Source) -> i64 {
        // SAFETY: the source whose monitoring libobs just validated.
        unsafe { coreaudio_out_activate_refs(source) }
    }

    fn self_monitor_matches(&mut self, source: Self::Source, uid: &Self::DeviceId) -> bool {
        // SAFETY: the source being monitored and the copied device id.
        unsafe { coreaudio_out_self_monitor_matches(source, uid.cast_const()) }
    }

    fn add_callbacks(&mut self, monitor: Self::Monitor) {
        // SAFETY: a monitor the adapter returned, with its source set.
        unsafe { coreaudio_out_add_callbacks(monitor) };
    }

    fn remove_callbacks(&mut self, monitor: Self::Monitor) {
        // SAFETY: a monitor the adapter returned, with its source set.
        unsafe { coreaudio_out_remove_callbacks(monitor) };
    }

    fn log(&mut self, monitor: Self::Monitor, log: Log) {
        // SAFETY: a monitor the adapter returned.
        unsafe {
            match log {
                Log::EnqueueBufferFailed { status } => {
                    coreaudio_out_log_enqueue_buffer_failed(monitor, status);
                }
                Log::FailedToEnqueueBuffer => coreaudio_out_log_failed_to_enqueue_buffer(monitor),
                Log::QueueCreateFailed { status } => {
                    coreaudio_out_log_queue_create_failed(monitor, status);
                }
                Log::SetCurrentDeviceFailed { status } => {
                    coreaudio_out_log_set_current_device_failed(monitor, status);
                }
                Log::SetVolumeFailed { status } => {
                    coreaudio_out_log_set_volume_failed(monitor, status);
                }
                Log::AllocateBufferFailed { status } => {
                    coreaudio_out_log_allocate_buffer_failed(monitor, status);
                }
                Log::InitMutexFailed => coreaudio_out_log_init_mutex_failed(monitor),
                Log::CreateResamplerFailed => coreaudio_out_log_create_resampler_failed(monitor),
                Log::StartFailed { status } => coreaudio_out_log_start_failed(monitor, status),
                Log::HalInitialized {
                    channels,
                    sample_rate,
                } => coreaudio_out_log_hal_initialized(monitor, channels, sample_rate),
            }
        }
    }

    fn copy_device_id(&mut self) -> Self::DeviceId {
        // SAFETY: no argument; the adapter locks, copies and unlocks.
        unsafe { coreaudio_out_copy_device_id() }
    }

    fn free_device_id(&mut self, uid: Self::DeviceId) {
        // SAFETY: a copy from `copy_device_id`, freed once.
        unsafe { coreaudio_out_free_device_id(uid) };
    }

    fn device_id_is_current(&mut self, uid: &Self::DeviceId) -> bool {
        // SAFETY: a live copy from `copy_device_id`.
        unsafe { coreaudio_out_device_id_is_current(uid.cast_const()) }
    }

    fn has_device_id(&mut self, uid: &Self::DeviceId) -> bool {
        // SAFETY: a live copy from `copy_device_id`.
        unsafe { coreaudio_out_has_device_id(uid.cast_const()) }
    }

    fn device_id_is_default(&mut self, uid: &Self::DeviceId) -> bool {
        // SAFETY: a live copy from `copy_device_id`.
        unsafe { coreaudio_out_device_id_is_default(uid.cast_const()) }
    }

    fn unknown_device(&mut self) -> Self::Device {
        // SAFETY: no argument; the adapter returns `kAudioObjectUnknown`.
        unsafe { coreaudio_out_unknown_device() }
    }

    fn device_is_unknown(&mut self, device: Self::Device) -> bool {
        // SAFETY: no pointer; the adapter compares against `kAudioObjectUnknown`.
        unsafe { coreaudio_out_device_is_unknown(device) }
    }

    fn default_output_device(&mut self, device: &mut Self::Device) -> i32 {
        let mut status: i32 = 0;
        // SAFETY: `status` is a live out value; the adapter fills both.
        *device = unsafe { coreaudio_out_default_output_device(&mut status) };
        status
    }

    fn cfstring_from_uid(&mut self, uid: &Self::DeviceId) -> Self::CfString {
        // SAFETY: a live copy from `copy_device_id`.
        unsafe { coreaudio_out_cfstring_from_uid(uid.cast_const()) }
    }

    fn cfstring_is_null(&mut self, cf_uid: Self::CfString) -> bool {
        // SAFETY: no pointer is dereferenced; the adapter compares against NULL.
        unsafe { coreaudio_out_cfstring_is_null(cf_uid) }
    }

    fn translate_uid_to_device(
        &mut self,
        cf_uid: Self::CfString,
        device: &mut Self::Device,
    ) -> i32 {
        // SAFETY: a CFString the adapter created; `device` is the core's out value.
        unsafe { coreaudio_out_translate_uid_to_device(cf_uid, device) }
    }

    fn cf_release(&mut self, cf_uid: Self::CfString) {
        // SAFETY: a CFString the adapter created, released once.
        unsafe { coreaudio_out_cf_release(cf_uid) };
    }

    fn stream_format(&mut self, device: Self::Device, format: &mut StreamFormat) -> i32 {
        let mut status: i32 = 0;
        // SAFETY: a device the adapter resolved; `status` is a live out value.
        let desc = unsafe { coreaudio_out_stream_format(device, &mut status) };
        *format = desc.into();
        status
    }

    fn create_ring(&mut self, monitor: Self::Monitor, index: u32) -> bool {
        // SAFETY: a monitor the adapter returned.
        unsafe { coreaudio_out_create_ring(monitor, index) }
    }

    fn destroy_ring(&mut self, monitor: Self::Monitor, index: u32) {
        // SAFETY: a monitor the adapter returned.
        unsafe { coreaudio_out_destroy_ring(monitor, index) };
    }

    fn clear_ring(&mut self, monitor: Self::Monitor, index: u32) {
        // SAFETY: a monitor the adapter returned.
        unsafe { coreaudio_out_clear_ring(monitor, index) };
    }

    fn create_resampler(
        &mut self,
        monitor: Self::Monitor,
        to: ResampleFormat,
        from: ResampleFormat,
    ) {
        // SAFETY: a monitor the adapter returned.
        unsafe { coreaudio_out_create_resampler(monitor, to.into(), from.into()) };
    }

    fn has_resampler(&mut self, monitor: Self::Monitor) -> bool {
        // SAFETY: a monitor the adapter returned.
        unsafe { coreaudio_out_has_resampler(monitor) }
    }

    fn destroy_resampler(&mut self, monitor: Self::Monitor) {
        // SAFETY: a monitor the adapter returned, its resampler released once.
        unsafe { coreaudio_out_destroy_resampler(monitor) };
    }

    fn set_hal_device(&mut self, monitor: Self::Monitor, device: Self::Device, channels: u32) {
        // SAFETY: a monitor the adapter returned.
        unsafe { coreaudio_out_set_hal_device(monitor, device, channels) };
    }

    fn clear_hal_device(&mut self, monitor: Self::Monitor) {
        // SAFETY: a monitor the adapter returned.
        unsafe { coreaudio_out_clear_hal_device(monitor) };
    }

    fn create_io_proc(&mut self, monitor: Self::Monitor, device: Self::Device) -> i32 {
        // SAFETY: a monitor the adapter returned and the HAL device it resolved.
        unsafe { coreaudio_out_create_io_proc(monitor, device) }
    }

    fn start_device(&mut self, monitor: Self::Monitor) -> i32 {
        // SAFETY: a monitor the adapter returned, its IOProc created.
        unsafe { coreaudio_out_start_device(monitor) }
    }

    fn has_io_proc(&mut self, monitor: Self::Monitor) -> bool {
        // SAFETY: a monitor the adapter returned.
        unsafe { coreaudio_out_has_io_proc(monitor) }
    }

    fn stop_device(&mut self, monitor: Self::Monitor) {
        // SAFETY: a monitor the adapter returned, its IOProc running.
        unsafe { coreaudio_out_stop_device(monitor) };
    }

    fn destroy_io_proc(&mut self, monitor: Self::Monitor) {
        // SAFETY: a monitor the adapter returned, its IOProc stopped.
        unsafe { coreaudio_out_destroy_io_proc(monitor) };
    }

    fn create_queue(&mut self, monitor: Self::Monitor, format: QueueFormat) -> i32 {
        // SAFETY: a monitor the adapter returned.
        unsafe { coreaudio_out_create_queue(monitor, format.into()) }
    }

    fn set_queue_device(&mut self, monitor: Self::Monitor, cf_uid: Self::CfString) -> i32 {
        // SAFETY: a monitor the adapter returned, its queue created.
        unsafe { coreaudio_out_set_queue_device(monitor, cf_uid) }
    }

    fn set_queue_volume(&mut self, monitor: Self::Monitor) -> i32 {
        // SAFETY: a monitor the adapter returned, its queue created.
        unsafe { coreaudio_out_set_queue_volume(monitor) }
    }

    fn allocate_buffer(&mut self, monitor: Self::Monitor, index: u32) -> i32 {
        // SAFETY: a monitor the adapter returned, its queue created.
        unsafe { coreaudio_out_allocate_buffer(monitor, index) }
    }

    fn push_allocated_buffer(&mut self, monitor: Self::Monitor, index: u32) {
        // SAFETY: a monitor the adapter returned, buffer `index` allocated.
        unsafe { coreaudio_out_push_allocated_buffer(monitor, index) };
    }

    fn buffer(&mut self, monitor: Self::Monitor, index: u32) -> Self::Buffer {
        // SAFETY: a monitor the adapter returned.
        unsafe { coreaudio_out_buffer(monitor, index) }
    }

    fn has_buffer(&mut self, monitor: Self::Monitor, index: u32) -> bool {
        // SAFETY: a monitor the adapter returned.
        unsafe { coreaudio_out_has_buffer(monitor, index) }
    }

    fn enqueue_buffer(&mut self, monitor: Self::Monitor, buf: Self::Buffer) -> i32 {
        // SAFETY: a monitor the adapter returned and one of its buffers.
        unsafe { coreaudio_out_enqueue_buffer(monitor, buf) }
    }

    fn stop_queue(&mut self, monitor: Self::Monitor, immediate: bool) {
        // SAFETY: a monitor the adapter returned, its queue created.
        unsafe { coreaudio_out_stop_queue(monitor, immediate) };
    }

    fn start_queue(&mut self, monitor: Self::Monitor) -> i32 {
        // SAFETY: a monitor the adapter returned, its queue created.
        unsafe { coreaudio_out_start_queue(monitor) }
    }

    fn start_queue_unchecked(&mut self, monitor: Self::Monitor) {
        // SAFETY: a monitor the adapter returned, its queue created.
        unsafe { coreaudio_out_start_queue_unchecked(monitor) };
    }

    fn pause_queue(&mut self, monitor: Self::Monitor) {
        // SAFETY: a monitor the adapter returned, its queue created.
        unsafe { coreaudio_out_pause_queue(monitor) };
    }

    fn free_buffer(&mut self, monitor: Self::Monitor, buf: Self::Buffer) {
        // SAFETY: a monitor the adapter returned and one of its buffers.
        unsafe { coreaudio_out_free_buffer(monitor, buf) };
    }

    fn dispose_queue(&mut self, monitor: Self::Monitor) {
        // SAFETY: a monitor the adapter returned, its queue disposed once.
        unsafe { coreaudio_out_dispose_queue(monitor) };
    }

    fn has_queue(&mut self, monitor: Self::Monitor) -> bool {
        // SAFETY: a monitor the adapter returned.
        unsafe { coreaudio_out_has_queue(monitor) }
    }

    fn call_create(&mut self, monitor: Self::Monitor) -> Option<Self::Call> {
        // SAFETY: a monitor the adapter returned.
        let call = unsafe { coreaudio_out_call_create(monitor) };
        (!call.is_null()).then_some(call)
    }

    fn call_destroy(&mut self, call: Self::Call) {
        // SAFETY: a call the adapter allocated, dropped once.
        unsafe { coreaudio_out_call_destroy(call) };
    }

    fn resample(&mut self, call: Self::Call, audio: Self::AudioData) -> bool {
        // SAFETY: the callback's `const struct audio_data *`, live for the call.
        let data = unsafe { &*audio.cast::<AudioDataC>() };
        // SAFETY: a call the adapter allocated; `data.data` is the packet's planes.
        unsafe { coreaudio_out_resample(call, data.data.as_ptr(), data.frames) }
    }

    fn resample_frames(&mut self, call: Self::Call) -> u32 {
        // SAFETY: a call the adapter allocated.
        unsafe { coreaudio_out_resample_frames(call) }
    }

    fn has_plane(&mut self, call: Self::Call, index: u32) -> bool {
        // SAFETY: a call the adapter allocated.
        unsafe { coreaudio_out_has_plane(call, index) }
    }

    fn scale_plane(&mut self, call: Self::Call, index: u32, vol: f32) {
        // SAFETY: a call the adapter allocated and resampled.
        unsafe { coreaudio_out_scale_plane(call, index, vol) };
    }

    fn apply_volume(&mut self, call: Self::Call, vol: f32) {
        // SAFETY: a call the adapter allocated and resampled.
        unsafe { coreaudio_out_apply_volume(call, vol) };
    }

    fn ring_write(&mut self, monitor: Self::Monitor, index: u32, call: Self::Call) {
        // SAFETY: a monitor the adapter returned with its rings, and the packet's call.
        unsafe { coreaudio_out_ring_write(monitor, index, call) };
    }

    fn register_monitor_if_current(
        &mut self,
        monitor: Self::Monitor,
        uid: &Self::DeviceId,
    ) -> bool {
        // SAFETY: a monitor the adapter returned and its copied device id.
        unsafe { coreaudio_out_register_monitor_if_current(monitor, uid.cast_const()) }
    }

    fn unregister_monitor(&mut self, monitor: Self::Monitor) {
        // SAFETY: a monitor the adapter returned, registered once.
        unsafe { coreaudio_out_unregister_monitor(monitor) };
    }
}

/// `audio_monitor_create()`: the monitor for `source`, owned by the caller
/// after this, or null if it could not be created.
///
/// A null `source` is no monitor: `audio_monitor_init()` stores it and reads
/// its `output_flags`, so the C only ever gets the source whose monitoring
/// libobs just validated, and a null one creates nothing.
///
/// # Safety
///
/// `source` is an `obs_source_t *` libobs keeps alive for as long as the
/// monitor, as the C requires.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn audio_monitor_create(source: *mut c_void) -> *mut c_void {
    if source.is_null() {
        return core::ptr::null_mut();
    }
    let mut adapter = Adapter;
    match coreaudio_output::create(&mut adapter, source) {
        Some(monitor) => monitor,
        None => core::ptr::null_mut(),
    }
}

/// `audio_monitor_reset()`: re-initializes `monitor` in place for its source.
///
/// # Safety
///
/// `monitor` is a monitor `audio_monitor_create()` returned that the caller
/// still owns; the C dereferences it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn audio_monitor_reset(monitor: *mut c_void) {
    if monitor.is_null() {
        return;
    }
    let mut adapter = Adapter;
    coreaudio_output::reset(&mut adapter, monitor);
}

/// `audio_monitor_reset_finish()`: nothing to do, [`audio_monitor_reset`]
/// finished each reset already (#7981).
#[unsafe(no_mangle)]
pub extern "C" fn audio_monitor_reset_finish() {}

/// `audio_monitor_destroy()`: frees `monitor` and unregisters it. A null
/// pointer is ignored, as the C's `if (monitor)` does.
///
/// # Safety
///
/// `monitor` is a monitor `audio_monitor_create()` returned, released once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn audio_monitor_destroy(monitor: *mut c_void) {
    let mut adapter = Adapter;
    coreaudio_output::destroy(&mut adapter, (!monitor.is_null()).then_some(monitor));
}

/// `on_audio_pause()`: the source's pause callback, which the adapter
/// registers in `coreaudio_out_add_callbacks()`.
///
/// # Safety
///
/// `data` is the `struct audio_monitor *` the adapter registered as the
/// callback's parameter; the C dereferences it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn on_audio_pause(data: *mut c_void, _calldata: *mut c_void) {
    if data.is_null() {
        return;
    }
    let mut adapter = Adapter;
    coreaudio_output::on_audio_pause(&mut adapter, data);
}

/// `on_audio_playback()`: the source's capture callback, which the adapter
/// registers in `coreaudio_out_add_callbacks()` and libobs runs for every
/// packet of the monitored source.
///
/// # Safety
///
/// `param` is the `struct audio_monitor *` the adapter registered as the
/// callback's parameter, `source` the `obs_source_t *` libobs passes with it,
/// and `audio_data` a live `const struct audio_data *` for the call; the C
/// dereferences all three.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn on_audio_playback(
    param: *mut c_void,
    source: *mut c_void,
    audio_data: *const c_void,
    _muted: bool,
) {
    if param.is_null() || audio_data.is_null() {
        return;
    }
    let mut adapter = Adapter;
    coreaudio_output::on_audio_playback(&mut adapter, param, source, audio_data);
}

/// `coreaudio_buffer_audio()`: the AudioQueue output callback the adapter
/// hands to `AudioQueueNewOutput()`.
///
/// # Safety
///
/// `data` is the `struct audio_monitor *` the queue was created for and
/// `buf` the `AudioQueueBufferRef` CoreAudio returned; the C dereferences
/// both.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn coreaudio_buffer_audio(
    data: *mut c_void,
    _aq: *mut c_void,
    buf: *mut c_void,
) {
    if data.is_null() || buf.is_null() {
        return;
    }
    let mut adapter = Adapter;
    coreaudio_output::buffer_audio(&mut adapter, data, buf);
}
