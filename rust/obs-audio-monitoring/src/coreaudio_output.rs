//! Safe core of `libobs/audio-monitoring/osx/coreaudio-output.c.h`
//! (#7071): the CoreAudio audio monitor, both its low-latency HAL IOProc
//! path and its legacy AudioQueue path.
//!
//! What the core owns is every branch, log line and cleanup order of
//! `resolve_hal_output_device()`, `audio_monitor_init_hal()`,
//! `fill_buffer()`, `on_audio_pause()`, `on_audio_playback()` (the queue half
//! included), `coreaudio_buffer_audio()`, `audio_monitor_init()`,
//! `audio_monitor_init_final()`, `audio_monitor_free()`,
//! `audio_monitor_create()`, `audio_monitor_reset()` and
//! `audio_monitor_destroy()`. What it does not own is the state the C keeps:
//! `struct audio_monitor`, the queue, the buffers, the rings, the resampler,
//! the deques, the lock and the per-call resampled planes. Those stay behind
//! [`Host`]: the core names a monitor, a source, a device and a call with
//! associated types it only copies, and asks the host for one step at a
//! time. The shipped host over
//! `audio-monitoring/osx/coreaudio-output-adapter.c.h` and the tests' host
//! each keep every CoreAudio and libobs type on their side of the ABI.
//!
//! One step stays opaque in C: the real-time HAL IOProc body. CoreAudio
//! calls it on the realtime thread with zero locks, zero allocs and zero
//! deque copies, so it lives in the adapter as `coreaudio_out_hal_io_proc`
//! and the create step passes it to `AudioDeviceCreateIOProcID()`. The
//! boundary is documented there and in the adapter header; the core owns
//! creating, starting and stopping it.
//!
//! The steps keep the C's order. In particular:
//!
//! - [`init()`] reads the output info, derives the channels, fills the
//!   queue's format, stores the source, sizes the buffers, initialises the
//!   mutex value, refuses without a device id, applies the self-monitor
//!   rule (`OBS_SOURCE_DO_NOT_SELF_MONITOR` and the source's own device
//!   matching the monitored one sets `ignore`), tries [`init_hal()`], and
//!   otherwise builds the AudioQueue, its buffers, the resampler and starts
//!   it.
//! - [`init_hal()`] resolves the device, reads and checks its stream
//!   format, creates the rings and the resampler, starts the IOProc and
//!   logs; every failure after the format check reaches the C's `fail:`
//!   label (active off, resampler destroyed if created, every ring slot
//!   destroyed, device cleared).
//! - [`fill_buffer()`], [`on_audio_pause()`], [`on_audio_playback()`] and
//!   [`buffer_audio()`] are the C callbacks, lock order included; the queue
//!   pacing decisions are [`crate::coreaudio_pacing`]'s, which the shipped
//!   C calls too. The one intentional difference from the C is pacing's
//!   `recover_failed_enqueue()` (see that module): a failed enqueue's
//!   recovery runs here too, and then [`fill_buffer()`] answers `false` so
//!   the fill loop ends instead of spinning on the stopped queue.
//! - [`create()`], [`reset()`] and [`destroy()`] are the C entry points:
//!   create frees the half-built monitor and returns `None` on init
//!   failure, reset frees and zeroes then re-inits in place, destroy takes
//!   `None` for NULL.
//!
//! Every `OSStatus` arrives as an `i32`; the core tests it against
//! [`NO_ERR`], as the C tests it against `noErr` (and `success()`), and
//! carries it into the log line it came from.

#![deny(
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented,
    clippy::unreachable
)]

use crate::coreaudio_pacing::{self, usize_from};
use crate::pulse_monitor::DO_NOT_SELF_MONITOR;
use obs_media_io::audio_io::{
    SpeakerLayout, audio_channels, speaker_layout_from_c, speaker_layout_to_c,
};

/// `MAX_AUDIO_CHANNELS` (`media-io/audio-io.h`): the ring slots and the
/// channel clamp of every HAL loop.
pub const MAX_AUDIO_CHANNELS: u32 = 8;

/// `noErr` (`CoreAudio`): the `OSStatus` success value.
pub const NO_ERR: i32 = 0;

/// `kAudioFormatLinearPCM` (`CoreAudio`).
pub const FORMAT_LINEAR_PCM: u32 = 0x6C70_636D;
/// `kAudioFormatFlagIsFloat` (`CoreAudio`).
pub const FORMAT_FLAG_IS_FLOAT: u32 = 1;
/// `kAudioFormatFlagIsPacked` (`CoreAudio`).
pub const FORMAT_FLAG_IS_PACKED: u32 = 8;

/// `audio_output_get_info(obs->audio.audio)`: the format the monitor's audio
/// arrives in, which the resampler converts from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OutputInfo {
    /// `info->samples_per_sec`.
    pub sample_rate: u32,
    /// `info->speakers`, an `enum speaker_layout`.
    pub speakers: i32,
}

/// One side of the resampler: `struct resample_info`, whose remaining field is
/// the sample format the C fixes per side.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResampleFormat {
    /// `samples_per_sec`.
    pub sample_rate: u32,
    /// `speakers`, an `enum speaker_layout`.
    pub speakers: i32,
    /// `format == AUDIO_FORMAT_FLOAT_PLANAR`; the C's queue `to` is
    /// `AUDIO_FORMAT_FLOAT` and every other side is planar.
    pub planar: bool,
}

/// The HAL device's stream format, as far as `audio_monitor_init_hal()` reads
/// it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StreamFormat {
    /// `mFormatID`.
    pub format_id: u32,
    /// `mFormatFlags`.
    pub format_flags: u32,
    /// `mBitsPerChannel`.
    pub bits_per_channel: u32,
    /// `mSampleRate`.
    pub sample_rate: f64,
    /// `mChannelsPerFrame`.
    pub channels: u32,
}

/// The monitor's queue format: the C's `AudioStreamBasicDescription` for
/// `AudioQueueNewOutput()`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QueueFormat {
    /// `mSampleRate`.
    pub sample_rate: f64,
    /// `mFormatID`.
    pub format_id: u32,
    /// `mFormatFlags`.
    pub format_flags: u32,
    /// `mBytesPerPacket`.
    pub bytes_per_packet: u32,
    /// `mFramesPerPacket`.
    pub frames_per_packet: u32,
    /// `mBytesPerFrame`.
    pub bytes_per_frame: u32,
    /// `mChannelsPerFrame`.
    pub channels_per_frame: u32,
    /// `mBitsPerChannel`.
    pub bits_per_channel: u32,
}

/// A line the C logs. The host formats it with the C's `format` string, so
/// the log text is the shipped text (`success()`'s two lines included).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Log {
    /// `success(stat, "AudioQueueEnqueueBuffer")` in `fill_buffer()`.
    EnqueueBufferFailed { status: i32 },
    /// `"Failed to enqueue buffer"` in `fill_buffer()`.
    FailedToEnqueueBuffer,
    /// `success(stat, "AudioStreamBasicDescription")` in
    /// `audio_monitor_init()`.
    QueueCreateFailed { status: i32 },
    /// `success(stat, "set current device")`.
    SetCurrentDeviceFailed { status: i32 },
    /// `success(stat, "set volume")`.
    SetVolumeFailed { status: i32 },
    /// `success(stat, "allocation of buffer")`.
    AllocateBufferFailed { status: i32 },
    /// `"Failed to init mutex"`.
    InitMutexFailed,
    /// `"Failed to create resampler"`.
    CreateResamplerFailed,
    /// `success(stat, "start")`.
    StartFailed { status: i32 },
    /// `"coreaudio: initialized zero-copy HAL monitoring (%u ch @ %.0f Hz)"`.
    HalInitialized { channels: u32, sample_rate: f64 },
}

/// The C state the monitor's rules run on. Each method is one statement or one
/// call of `coreaudio-output.c`; the ones that read or write a field of
/// `struct audio_monitor` name that field.
pub trait Host {
    /// `struct audio_monitor *`.
    type Monitor: Copy;
    /// `obs_source_t *`.
    type Source: Copy;
    /// `AudioDeviceID`.
    type Device: Copy;
    /// `const char *`: `obs->audio.monitoring_device_id`.
    type DeviceId: Copy;
    /// `CFStringRef`.
    type CfString: Copy;
    /// `AudioQueueBufferRef`-sized call state: `struct coreaudio_out_call *`.
    type Call: Copy;
    /// `AudioQueueBufferRef`.
    type Buffer: Copy;
    /// `const struct audio_data *`.
    type AudioData: Copy;

    /// `bzalloc(sizeof(struct audio_monitor))`.
    fn new_monitor(&mut self) -> Self::Monitor;
    /// `bfree(monitor)`.
    fn release_monitor(&mut self, monitor: Self::Monitor);
    /// `memset(monitor, 0, sizeof(*monitor))`.
    fn zero_monitor(&mut self, monitor: Self::Monitor);
    /// `monitor->source = source`.
    fn set_source(&mut self, monitor: Self::Monitor, source: Self::Source);
    /// `monitor->source`, for `audio_monitor_reset()`.
    fn source(&mut self, monitor: Self::Monitor) -> Self::Source;
    /// `if (monitor->source)`.
    fn has_source(&mut self, monitor: Self::Monitor) -> bool;
    /// `monitor->ignore = true`.
    fn set_ignore(&mut self, monitor: Self::Monitor);
    /// `if (monitor->ignore)`.
    fn ignored(&mut self, monitor: Self::Monitor) -> bool;
    /// `monitor->channels = channels` and `monitor->channels`.
    fn set_channels(&mut self, monitor: Self::Monitor, channels: u32);
    fn channels(&mut self, monitor: Self::Monitor) -> u32;
    /// `monitor->buffer_size` and `monitor->wait_size`, set and read.
    fn set_buffer_size(&mut self, monitor: Self::Monitor, size: usize);
    fn set_wait_size(&mut self, monitor: Self::Monitor, size: usize);
    fn buffer_size(&mut self, monitor: Self::Monitor) -> usize;
    fn wait_size(&mut self, monitor: Self::Monitor) -> usize;
    /// `os_atomic_load_bool(&monitor->active)`.
    fn active(&mut self, monitor: Self::Monitor) -> bool;
    /// `os_atomic_set_bool(&monitor->active, active)`.
    fn set_active(&mut self, monitor: Self::Monitor, active: bool);
    /// `monitor->paused`, read and written.
    fn paused(&mut self, monitor: Self::Monitor) -> bool;
    fn set_paused(&mut self, monitor: Self::Monitor, paused: bool);
    /// `monitor->use_hal`.
    fn use_hal(&mut self, monitor: Self::Monitor) -> bool;
    /// `monitor->use_hal = use_hal`.
    fn set_hal(&mut self, monitor: Self::Monitor, use_hal: bool);
    /// `audio_output_get_info(obs->audio.audio)`.
    fn output_info(&mut self) -> OutputInfo;
    /// `pthread_mutex_init_value(&monitor->mutex)`.
    fn init_mutex_value(&mut self, monitor: Self::Monitor);
    /// `pthread_mutex_init(&monitor->mutex, NULL)`, reported as success.
    fn init_mutex(&mut self, monitor: Self::Monitor) -> bool;
    /// `pthread_mutex_destroy(&monitor->mutex)`.
    fn destroy_mutex(&mut self, monitor: Self::Monitor);
    /// `pthread_mutex_lock(&monitor->mutex)`.
    fn lock(&mut self, monitor: Self::Monitor);
    /// `pthread_mutex_unlock(&monitor->mutex)`.
    fn unlock(&mut self, monitor: Self::Monitor);
    /// `deque_free(&monitor->new_data)`.
    fn free_new_data(&mut self, monitor: Self::Monitor);
    /// `deque_free(&monitor->empty_buffers)` and `deque_free(&monitor->new_data)`.
    fn free_deques(&mut self, monitor: Self::Monitor);
    /// `monitor->empty_buffers.size`.
    fn empty_buffers_size(&mut self, monitor: Self::Monitor) -> usize;
    /// `monitor->new_data.size`.
    fn new_data_size(&mut self, monitor: Self::Monitor) -> usize;
    /// `sizeof(AudioQueueBufferRef)`.
    fn pointer_size(&mut self) -> usize;
    /// `deque_push_back(&monitor->empty_buffers, &buf, sizeof(buf))`.
    fn push_empty_buffer(&mut self, monitor: Self::Monitor, buf: Self::Buffer);
    /// `deque_pop_front(&monitor->empty_buffers, &buf, sizeof(buf))`.
    fn pop_empty_buffer(&mut self, monitor: Self::Monitor) -> Self::Buffer;
    /// `deque_push_back(&monitor->empty_buffers, &buf, sizeof(buf))` of the
    /// buffer `fill_buffer()` just failed to enqueue.
    fn push_buffer(&mut self, monitor: Self::Monitor, buf: Self::Buffer);
    /// `deque_push_back(&monitor->new_data, resample_data[0], bytes)`.
    fn push_new_data(&mut self, monitor: Self::Monitor, call: Self::Call, bytes: usize);
    /// `deque_pop_front(&monitor->new_data, buf->mAudioData, buffer_size)`.
    fn fill_buffer_data(&mut self, monitor: Self::Monitor, buf: Self::Buffer);
    /// `source->info.output_flags`.
    fn output_flags(&mut self, source: Self::Source) -> u32;
    /// `source->user_volume`.
    fn user_volume(&mut self, source: Self::Source) -> f32;
    /// `os_atomic_load_long(&source->activate_refs)`.
    fn activate_refs(&mut self, source: Self::Source) -> i64;
    /// `devices_match(settings device_id, monitoring_id)`.
    fn self_monitor_matches(&mut self, source: Self::Source, uid: Self::DeviceId) -> bool;
    /// `obs_source_add_audio_capture_callback()` and
    /// `obs_source_add_audio_pause_callback()` on the monitor's source.
    fn add_callbacks(&mut self, monitor: Self::Monitor);
    /// The two `obs_source_remove_*` calls on the monitor's source.
    fn remove_callbacks(&mut self, monitor: Self::Monitor);

    /// A line the C logs.
    fn log(&mut self, monitor: Self::Monitor, log: Log);

    /// `obs->audio.monitoring_device_id`.
    fn device_id(&mut self) -> Self::DeviceId;
    /// `!uid || !*uid` inverted: whether a device id is set at all.
    fn has_device_id(&mut self) -> bool;
    /// `strcmp(uid, "default") == 0`.
    fn device_id_is_default(&mut self, uid: Self::DeviceId) -> bool;
    /// `kAudioObjectUnknown`.
    fn unknown_device(&mut self) -> Self::Device;
    /// `device == kAudioObjectUnknown`.
    fn device_is_unknown(&mut self, device: Self::Device) -> bool;
    /// The default output device and its `OSStatus`.
    fn default_output_device(&mut self, device: &mut Self::Device) -> i32;
    /// `CFStringCreateWithBytes(NULL, uid, strlen(uid), kCFStringEncodingUTF8, false)`.
    fn cfstring_from_uid(&mut self, uid: Self::DeviceId) -> Self::CfString;
    /// Whether the CFString came back NULL.
    fn cfstring_is_null(&mut self, cf_uid: Self::CfString) -> bool;
    /// `AudioObjectGetPropertyData` for `kAudioHardwarePropertyTranslateUIDToDevice`.
    fn translate_uid_to_device(&mut self, cf_uid: Self::CfString, device: &mut Self::Device)
    -> i32;
    /// `CFRelease(cf_uid)`.
    fn cf_release(&mut self, cf_uid: Self::CfString);

    /// `AudioObjectGetPropertyData(device, …)` for the stream format; the
    /// status travels in the return, the format in the out parameter.
    fn stream_format(&mut self, device: Self::Device, format: &mut StreamFormat) -> i32;
    /// `obs_monitoring_mix_ring_create(32768)` into `hal_rings[index]`,
    /// reported as whether the ring came back non-NULL.
    fn create_ring(&mut self, monitor: Self::Monitor, index: u32) -> bool;
    /// `obs_monitoring_mix_ring_destroy(hal_rings[index])`, slot cleared.
    fn destroy_ring(&mut self, monitor: Self::Monitor, index: u32);
    /// `obs_monitoring_mix_ring_clear(hal_rings[index])`.
    fn clear_ring(&mut self, monitor: Self::Monitor, index: u32);
    /// `audio_resampler_create(&to, &from)` into `monitor->resampler`.
    fn create_resampler(
        &mut self,
        monitor: Self::Monitor,
        to: ResampleFormat,
        from: ResampleFormat,
    );
    /// `monitor->resampler != NULL`.
    fn has_resampler(&mut self, monitor: Self::Monitor) -> bool;
    /// `audio_resampler_destroy()` and the monitor's resampler cleared.
    fn destroy_resampler(&mut self, monitor: Self::Monitor);
    /// `monitor->hal_device_id` and `hal_device_channels`.
    fn set_hal_device(&mut self, monitor: Self::Monitor, device: Self::Device, channels: u32);
    /// `monitor->hal_device_id = kAudioObjectUnknown`, `hal_io_proc_id = NULL`.
    fn clear_hal_device(&mut self, monitor: Self::Monitor);
    /// `AudioDeviceCreateIOProcID(device, coreaudio_out_hal_io_proc, monitor, &id)`.
    fn create_io_proc(&mut self, monitor: Self::Monitor, device: Self::Device) -> i32;
    /// `AudioDeviceStart(hal_device_id, hal_io_proc_id)`.
    fn start_device(&mut self, monitor: Self::Monitor) -> i32;
    /// `if (monitor->hal_io_proc_id)`.
    fn has_io_proc(&mut self, monitor: Self::Monitor) -> bool;
    /// `AudioDeviceStop(hal_device_id, hal_io_proc_id)`.
    fn stop_device(&mut self, monitor: Self::Monitor);
    /// `AudioDeviceDestroyIOProcID(...)`, `hal_io_proc_id = NULL`.
    fn destroy_io_proc(&mut self, monitor: Self::Monitor);

    /// `AudioQueueNewOutput(&desc, coreaudio_buffer_audio, monitor, NULL, NULL, 0, &queue)`.
    fn create_queue(&mut self, monitor: Self::Monitor, format: QueueFormat) -> i32;
    /// `AudioQueueSetProperty(queue, CurrentDevice, &cf_uid, sizeof(cf_uid))`.
    fn set_queue_device(&mut self, monitor: Self::Monitor, cf_uid: Self::CfString) -> i32;
    /// `AudioQueueSetParameter(queue, kAudioQueueParam_Volume, 1.0)`.
    fn set_queue_volume(&mut self, monitor: Self::Monitor) -> i32;
    /// `AudioQueueAllocateBuffer(queue, buffer_size, &buffers[index])`.
    fn allocate_buffer(&mut self, monitor: Self::Monitor, index: u32) -> i32;
    /// `deque_push_back(&empty_buffers, &buffers[index], sizeof(...))`.
    fn push_allocated_buffer(&mut self, monitor: Self::Monitor, index: u32);
    /// `monitor->buffers[index]`, and whether it is set.
    fn buffer(&mut self, monitor: Self::Monitor, index: u32) -> Self::Buffer;
    fn has_buffer(&mut self, monitor: Self::Monitor, index: u32) -> bool;
    /// `AudioQueueEnqueueBuffer(queue, buf, 0, NULL)`.
    fn enqueue_buffer(&mut self, monitor: Self::Monitor, buf: Self::Buffer) -> i32;
    /// `AudioQueueStop(queue, immediate)`.
    fn stop_queue(&mut self, monitor: Self::Monitor, immediate: bool);
    /// `AudioQueueStart(queue, NULL)`, status checked.
    fn start_queue(&mut self, monitor: Self::Monitor) -> i32;
    /// `AudioQueueStart(queue, NULL)`, status unchecked.
    fn start_queue_unchecked(&mut self, monitor: Self::Monitor);
    /// `AudioQueuePause(queue)`.
    fn pause_queue(&mut self, monitor: Self::Monitor);
    /// `AudioQueueFreeBuffer(queue, buf)`.
    fn free_buffer(&mut self, monitor: Self::Monitor, buf: Self::Buffer);
    /// `AudioQueueDispose(queue, true)`.
    fn dispose_queue(&mut self, monitor: Self::Monitor);
    /// `if (monitor->queue)`.
    fn has_queue(&mut self, monitor: Self::Monitor) -> bool;

    /// The call's locals, for one `on_audio_playback()` packet; `None` is
    /// the C's `if (!call) return`.
    fn call_create(&mut self, monitor: Self::Monitor) -> Option<Self::Call>;
    /// Drops the call's locals.
    fn call_destroy(&mut self, call: Self::Call);
    /// `audio_resampler_resample()` into the call's planes.
    fn resample(&mut self, call: Self::Call, audio: Self::AudioData) -> bool;
    /// The call's resampled frame count.
    fn resample_frames(&mut self, call: Self::Call) -> u32;
    /// Whether `resample_data[index]` is set.
    fn has_plane(&mut self, call: Self::Call, index: u32) -> bool;
    /// `plane[f] *= vol` over the call's frames, one plane.
    fn scale_plane(&mut self, call: Self::Call, index: u32, vol: f32);
    /// `resample_data[0][i] *= vol` over the whole packet.
    fn apply_volume(&mut self, call: Self::Call, vol: f32);
    /// `obs_monitoring_mix_ring_write(hal_rings[index], plane, frames)`.
    fn ring_write(&mut self, monitor: Self::Monitor, index: u32, call: Self::Call);

    /// `pthread_mutex_lock()` on `obs->audio.monitoring_mutex`,
    /// `da_push_back(obs->audio.monitors, &monitor)`, unlock.
    fn register_monitor(&mut self, monitor: Self::Monitor);
    /// `pthread_mutex_lock()`, `da_erase_item(obs->audio.monitors, &monitor)`, unlock.
    fn unregister_monitor(&mut self, monitor: Self::Monitor);
}

/// `sizeof(float)`.
const FLOAT_BYTES: u32 = 4;

/// The C's `channels > MAX_AUDIO_CHANNELS ? MAX_AUDIO_CHANNELS : channels`,
/// the clamp every HAL loop uses.
fn channels_clamped(channels: u32) -> u32 {
    if channels > MAX_AUDIO_CHANNELS {
        MAX_AUDIO_CHANNELS
    } else {
        channels
    }
}

/// `sizeof(float) * (size_t)channels * (size_t)frames` of
/// `on_audio_playback()`, in `size_t` with the C's wrapping.
fn playback_bytes(channels: u32, frames: u32) -> usize {
    usize_from(FLOAT_BYTES)
        .wrapping_mul(usize_from(channels))
        .wrapping_mul(usize_from(frames))
}

/// The C's `(uint32_t)hal_desc.sample_rate`, which `init_hal()` has just
/// checked to be positive.
#[allow(clippy::as_conversions)] // the C's float-to-uint32 cast
fn rate_from_f64(rate: f64) -> u32 {
    rate as u32
}

/// Map a CoreAudio HAL output device's `mChannelsPerFrame` to OBS's
/// `enum speaker_layout`, returning `None` when the device exposes a channel
/// count without a standard OBS speaker layout (0, 7, or >8) so
/// [`init_hal()`] falls back to AudioQueue.
#[must_use]
pub fn hal_speaker_layout(channels: u32) -> Option<i32> {
    let layout = match channels {
        1 => SpeakerLayout::Mono,
        2 => SpeakerLayout::Stereo,
        3 => SpeakerLayout::TwoPointOne,
        4 => SpeakerLayout::FourPointZero,
        5 => SpeakerLayout::FourPointOne,
        6 => SpeakerLayout::FivePointOne,
        8 => SpeakerLayout::SevenPointOne,
        _ => return None,
    };
    Some(speaker_layout_to_c(layout))
}

/// The C's `fail:` label of `audio_monitor_init_hal()`: active off, the
/// resampler gone if it was created, every ring slot destroyed, the device
/// cleared, and `monitor->channels` restored for the AudioQueue fallback.
fn init_hal_fail<H: Host>(host: &mut H, monitor: H::Monitor, prev_channels: u32) -> bool {
    host.set_active(monitor, false);
    if host.has_resampler(monitor) {
        host.destroy_resampler(monitor);
    }
    for i in 0..MAX_AUDIO_CHANNELS {
        host.destroy_ring(monitor, i);
    }
    host.clear_hal_device(monitor);
    host.set_channels(monitor, prev_channels);
    false
}

/// `resolve_hal_output_device()`: the device for `uid`, or `None` (the C's
/// `false` with `*out_id` left at `kAudioObjectUnknown`).
pub fn resolve_hal_output_device<H: Host>(host: &mut H, out: &mut H::Device) -> bool {
    let uid = host.device_id();
    *out = host.unknown_device();
    if !host.has_device_id() {
        return false;
    }

    if host.device_id_is_default(uid) {
        let mut device = host.unknown_device();
        let stat = host.default_output_device(&mut device);
        *out = device;
        return stat == NO_ERR && !host.device_is_unknown(*out);
    }

    let cf_uid = host.cfstring_from_uid(uid);
    if host.cfstring_is_null(cf_uid) {
        return false;
    }

    let mut device = host.unknown_device();
    let stat = host.translate_uid_to_device(cf_uid, &mut device);
    *out = device;
    host.cf_release(cf_uid);
    stat == NO_ERR && !host.device_is_unknown(*out)
}

/// `audio_monitor_init_hal()`: the HAL device, rings, resampler and IOProc,
/// or the C's `fail:` cleanup and `false`.
pub fn init_hal<H: Host>(host: &mut H, monitor: H::Monitor, info: OutputInfo) -> bool {
    let mut dev_id = host.unknown_device();
    if !resolve_hal_output_device(host, &mut dev_id) {
        return false;
    }

    // The adapter fills this by value in the C; the core passes it as an out
    // parameter, so it starts zeroed.
    let mut hal_desc = StreamFormat {
        format_id: 0,
        format_flags: 0,
        bits_per_channel: 0,
        sample_rate: 0.0,
        channels: 0,
    };
    let stat = host.stream_format(dev_id, &mut hal_desc);
    if stat != NO_ERR {
        return false;
    }

    if hal_desc.format_id != FORMAT_LINEAR_PCM
        || hal_desc.format_flags & FORMAT_FLAG_IS_FLOAT == 0
        || hal_desc.bits_per_channel != 32
        || hal_desc.sample_rate <= 0.0
    {
        return false;
    }

    let Some(hal_speakers) = hal_speaker_layout(hal_desc.channels) else {
        return false;
    };

    let prev_channels = host.channels(monitor);
    let ch = hal_desc.channels;
    for i in 0..ch {
        if !host.create_ring(monitor, i) {
            return init_hal_fail(host, monitor, prev_channels);
        }
    }

    let from = ResampleFormat {
        sample_rate: info.sample_rate,
        speakers: info.speakers,
        planar: true,
    };
    let to = ResampleFormat {
        sample_rate: rate_from_f64(hal_desc.sample_rate),
        speakers: hal_speakers,
        planar: true,
    };
    host.create_resampler(monitor, to, from);
    if !host.has_resampler(monitor) {
        return init_hal_fail(host, monitor, prev_channels);
    }

    host.set_channels(monitor, ch);
    host.set_hal_device(monitor, dev_id, hal_desc.channels);
    host.set_active(monitor, true);

    let stat = host.create_io_proc(monitor, dev_id);
    if stat != NO_ERR {
        return init_hal_fail(host, monitor, prev_channels);
    }

    let stat = host.start_device(monitor);
    if stat != NO_ERR {
        host.destroy_io_proc(monitor);
        return init_hal_fail(host, monitor, prev_channels);
    }

    host.set_hal(monitor, true);
    host.log(
        monitor,
        Log::HalInitialized {
            channels: ch,
            sample_rate: hal_desc.sample_rate,
        },
    );
    true
}

/// `fill_buffer()`: one buffer filled from `new_data` and enqueued; `false`
/// when a whole buffer is not queued or when a failed enqueue was recovered
/// (the C keeps filling, the pacing's recovery ends the loop).
pub fn fill_buffer<H: Host>(host: &mut H, monitor: H::Monitor) -> bool {
    if !coreaudio_pacing::can_fill(host.new_data_size(monitor), host.buffer_size(monitor)) {
        return false;
    }

    let buf = host.pop_empty_buffer(monitor);
    host.fill_buffer_data(monitor, buf);

    let stat = host.enqueue_buffer(monitor, buf);
    if stat != NO_ERR {
        host.log(monitor, Log::EnqueueBufferFailed { status: stat });
        host.log(monitor, Log::FailedToEnqueueBuffer);
        host.stop_queue(monitor, false);

        if coreaudio_pacing::recover_failed_enqueue() {
            host.push_buffer(monitor, buf);
            host.set_paused(monitor, true);
            let buffer_size = host.buffer_size(monitor);
            host.set_wait_size(monitor, coreaudio_pacing::wait_size(buffer_size));
            return false;
        }
    }
    true
}

/// `on_audio_pause()`: clear every HAL ring under `use_hal`, else free
/// `new_data` under the lock.
pub fn on_audio_pause<H: Host>(host: &mut H, monitor: H::Monitor) {
    if host.use_hal(monitor) {
        let ch = channels_clamped(host.channels(monitor));
        for i in 0..ch {
            host.clear_ring(monitor, i);
        }
        return;
    }
    host.lock(monitor);
    host.free_new_data(monitor);
    host.unlock(monitor);
}

/// `on_audio_playback()`: one packet through the resampler to the rings
/// (HAL) or the queue (legacy), volume applied where the C applies it.
pub fn on_audio_playback<H: Host>(
    host: &mut H,
    monitor: H::Monitor,
    source: H::Source,
    audio: H::AudioData,
) {
    let vol = host.user_volume(source);

    if !host.active(monitor) {
        return;
    }

    if host.activate_refs(source) == 0 {
        return;
    }

    let Some(call) = host.call_create(monitor) else {
        return;
    };

    let ok = host.resample(call, audio);
    if !ok || host.resample_frames(call) == 0 {
        host.call_destroy(call);
        return;
    }

    if host.use_hal(monitor) {
        let ch = channels_clamped(host.channels(monitor));
        let apply_vol = coreaudio_pacing::needs_volume(vol);
        for c in 0..ch {
            if !host.has_plane(call, c) {
                continue;
            }
            if apply_vol {
                host.scale_plane(call, c, vol);
            }
            host.ring_write(monitor, c, call);
        }
        host.call_destroy(call);
        return;
    }

    let channels = host.channels(monitor);
    let frames = host.resample_frames(call);
    let bytes = playback_bytes(channels, frames);

    // apply volume
    if coreaudio_pacing::needs_volume(vol) {
        host.apply_volume(call, vol);
    }

    host.lock(monitor);
    host.push_new_data(monitor, call, bytes);

    if coreaudio_pacing::wait_over(host.new_data_size(monitor), host.wait_size(monitor)) {
        host.set_wait_size(monitor, 0);

        while host.empty_buffers_size(monitor) > 0 {
            if !fill_buffer(host, monitor) {
                break;
            }
        }

        if host.paused(monitor) {
            host.start_queue_unchecked(monitor);
            host.set_paused(monitor, false);
        }
    }

    host.unlock(monitor);
    host.call_destroy(call);
}

/// `coreaudio_buffer_audio()`: a returned buffer refilled, and the queue
/// paused once every buffer is back.
pub fn buffer_audio<H: Host>(host: &mut H, monitor: H::Monitor, buf: H::Buffer) {
    host.lock(monitor);
    host.push_empty_buffer(monitor, buf);
    while host.empty_buffers_size(monitor) > 0 {
        if !fill_buffer(host, monitor) {
            break;
        }
    }
    if coreaudio_pacing::all_back(host.empty_buffers_size(monitor), host.pointer_size()) {
        host.set_paused(monitor, true);
        let buffer_size = host.buffer_size(monitor);
        host.set_wait_size(monitor, coreaudio_pacing::wait_size(buffer_size));
        host.pause_queue(monitor);
    }
    host.unlock(monitor);
}

/// `audio_monitor_init()`: the source, the sizes, the self-monitor rule,
/// the HAL attempt and the AudioQueue build.
pub fn init<H: Host>(host: &mut H, monitor: H::Monitor, source: H::Source) -> bool {
    let info = host.output_info();
    let channels = speaker_layout_from_c(info.speakers).map_or(0, audio_channels);

    let desc = QueueFormat {
        sample_rate: f64::from(info.sample_rate),
        format_id: FORMAT_LINEAR_PCM,
        format_flags: FORMAT_FLAG_IS_FLOAT | FORMAT_FLAG_IS_PACKED,
        bytes_per_packet: FLOAT_BYTES.wrapping_mul(channels),
        frames_per_packet: 1,
        bytes_per_frame: FLOAT_BYTES.wrapping_mul(channels),
        channels_per_frame: channels,
        bits_per_channel: FLOAT_BYTES.wrapping_mul(8),
    };

    host.set_source(monitor, source);

    host.set_channels(monitor, channels);
    let buffer_size = coreaudio_pacing::buffer_size(channels, info.sample_rate);
    host.set_buffer_size(monitor, buffer_size);
    host.set_wait_size(monitor, coreaudio_pacing::wait_size(buffer_size));

    host.init_mutex_value(monitor);

    let uid = host.device_id();
    if !host.has_device_id() {
        return false;
    }

    if host.output_flags(source) & DO_NOT_SELF_MONITOR != 0
        && host.self_monitor_matches(source, uid)
    {
        host.set_ignore(monitor);
        return true;
    }

    if init_hal(host, monitor, info) {
        return true;
    }

    let stat = host.create_queue(monitor, desc);
    if stat != NO_ERR {
        host.log(monitor, Log::QueueCreateFailed { status: stat });
        return false;
    }

    if !host.device_id_is_default(uid) {
        let cf_uid = host.cfstring_from_uid(uid);

        let stat = host.set_queue_device(monitor, cf_uid);
        host.cf_release(cf_uid);

        if stat != NO_ERR {
            host.log(monitor, Log::SetCurrentDeviceFailed { status: stat });
            return false;
        }
    }

    let stat = host.set_queue_volume(monitor);
    if stat != NO_ERR {
        host.log(monitor, Log::SetVolumeFailed { status: stat });
        return false;
    }

    // The C's `for (size_t i = 0; i < 3; i++)`: the queue's buffers.
    for i in 0..3u32 {
        let stat = host.allocate_buffer(monitor, i);
        if stat != NO_ERR {
            host.log(monitor, Log::AllocateBufferFailed { status: stat });
            return false;
        }

        host.push_allocated_buffer(monitor, i);
    }

    if !host.init_mutex(monitor) {
        host.log(monitor, Log::InitMutexFailed);
        return false;
    }

    let from = ResampleFormat {
        sample_rate: info.sample_rate,
        speakers: info.speakers,
        planar: true,
    };
    let to = ResampleFormat {
        sample_rate: info.sample_rate,
        speakers: info.speakers,
        planar: false,
    };

    host.create_resampler(monitor, to, from);
    if !host.has_resampler(monitor) {
        host.log(monitor, Log::CreateResamplerFailed);
        return false;
    }

    let stat = host.start_queue(monitor);
    if stat != NO_ERR {
        host.log(monitor, Log::StartFailed { status: stat });
        return false;
    }

    host.set_active(monitor, true);
    true
}

/// `audio_monitor_init_final()`: the callbacks, unless the monitor ignores
/// itself.
pub fn init_final<H: Host>(host: &mut H, monitor: H::Monitor) {
    if host.ignored(monitor) {
        return;
    }

    host.add_callbacks(monitor);
}

/// `audio_monitor_free()`: callbacks off, HAL or queue torn down, resampler,
/// deques and mutex freed.
pub fn free<H: Host>(host: &mut H, monitor: H::Monitor) {
    if host.has_source(monitor) {
        host.remove_callbacks(monitor);
    }

    if host.use_hal(monitor) {
        host.set_active(monitor, false);
        if host.has_io_proc(monitor) {
            host.stop_device(monitor);
            host.destroy_io_proc(monitor);
        }
        for i in 0..MAX_AUDIO_CHANNELS {
            host.destroy_ring(monitor, i);
        }
        host.destroy_resampler(monitor);
        host.set_hal(monitor, false);
        return;
    }

    if host.active(monitor) {
        host.stop_queue(monitor, true);
    }

    // The C's `for (size_t i = 0; i < 3; i++)`: the queue's buffers.
    for i in 0..3u32 {
        if host.has_buffer(monitor, i) {
            let buf = host.buffer(monitor, i);
            host.free_buffer(monitor, buf);
        }
    }

    if host.has_queue(monitor) {
        host.dispose_queue(monitor);
    }

    host.destroy_resampler(monitor);
    host.free_deques(monitor);
    host.destroy_mutex(monitor);
}

/// `audio_monitor_create()`: a monitor for `source`, or `None` (the C's
/// NULL) after freeing what the init built.
#[must_use]
pub fn create<H: Host>(host: &mut H, source: H::Source) -> Option<H::Monitor> {
    let monitor = host.new_monitor();

    if !init(host, monitor, source) {
        free(host, monitor);
        host.release_monitor(monitor);
        return None;
    }

    host.register_monitor(monitor);

    init_final(host, monitor);
    Some(monitor)
}

/// `audio_monitor_reset()`: free, zero, re-init in place, callbacks again on
/// success.
pub fn reset<H: Host>(host: &mut H, monitor: H::Monitor) {
    let source = host.source(monitor);
    free(host, monitor);
    host.zero_monitor(monitor);

    let ok = init(host, monitor, source);
    if ok {
        init_final(host, monitor);
    }
}

/// `audio_monitor_destroy()`: `None` is NULL and does nothing; otherwise
/// free, unregister and release the shell.
pub fn destroy<H: Host>(host: &mut H, monitor: Option<H::Monitor>) {
    if let Some(monitor) = monitor {
        free(host, monitor);

        host.unregister_monitor(monitor);

        host.release_monitor(monitor);
    }
}
