//! Safe core of the lifecycle half of
//! `libobs/audio-monitoring/win32/wasapi-output.c.h` (#6800): `audio_monitor_create()`,
//! `audio_monitor_reset()`, `audio_monitor_destroy()`, `audio_monitor_init()`,
//! `audio_monitor_init_final()`, `audio_monitor_free()`,
//! `audio_monitor_free_for_reconnect()` and `audio_monitor_init_wasapi()` from
//! `CoCreateInstance()` through `Start()`.
//!
//! The unit stops at the low-latency `IAudioClient3` probe. That probe
//! (`QueryInterface(IID_IAudioClient3)` -> `GetSharedModeEnginePeriod()` ->
//! min-period `InitializeSharedAudioStream()` -> the legacy one-second
//! `Initialize()` fallback, `wasapi-output.c:158-187`) stays C in the
//! `IAudioClient3` port of its own; the core here asks for it as the single
//! step [`Host::initialize_stream()`], which logs its own two lines and
//! reports whether the stream is initialized. `on_audio_playback()` and
//! `process_audio_delay()` stay C as well.
//!
//! What the core owns is every branch and log line of the eight functions
//! above. What it does not own is the state the C keeps: the
//! `IMMDeviceEnumerator`, the `IAudioClient`/`IAudioRenderClient` COM objects,
//! the Win32 lock, the resampler, the delay deque, the scratch `DARRAY(float)`
//! and the monitor struct itself. Those stay behind [`Host`]: the core names a
//! monitor and a source with associated types it only copies, and asks the
//! host for one step at a time. The shipped host
//! (`ffi/wasapi_monitor.rs` over `audio-monitoring/win32/wasapi-output-adapter.c.h`)
//! and the tests' host each keep every COM type and every field of
//! `struct audio_monitor` on their side of the ABI.
//!
//! The steps keep the C's order:
//!
//! - [`create()`] inits a fresh monitor, copies it with the host's
//!   `duplicate()` (the C's `bmemdup()`), registers the copy under
//!   `obs->audio.monitoring_mutex`, and adds the capture callback through
//!   [`init_final()`] - or frees the half-built monitor and returns `None`.
//! - [`reset()`] inits a second monitor under the monitor's own playback lock,
//!   frees the old state, installs the second one field for field (the C's
//!   `*monitor = new_monitor`) and adds the callback again. When the init
//!   fails the second monitor is freed and the old one keeps playing.
//! - [`destroy()`] takes `None` for NULL: free, unregister, release the shell.
//! - [`init()`] stores the source, refuses without a monitoring device id, and
//!   for a source with `OBS_SOURCE_DO_NOT_SELF_MONITOR` whose own `device_id`
//!   matches the monitoring one sets `ignore` and reports success without
//!   touching WASAPI. Everything else initialises the playback lock and goes
//!   to [`init_wasapi()`].
//! - [`init_wasapi()`] creates the enumerator, opens the endpoint (`"default"`
//!   is `GetDefaultAudioEndpoint()`, any other id `GetDevice()`), activates the
//!   client, reads the mix format, initialises the stream (the C block that is
//!   not this unit), builds the resampler from the audio output's format to the
//!   device's, then reads the buffer size, gets the render client and starts the
//!   client. Every failure after the enumerator reaches the C's `fail:` label
//!   ([`Host::finish_wasapi_init()`], which releases the enumerator and frees
//!   the mix format) and leaves the client behind for
//!   [`free_for_reconnect()`], exactly as the C does.
//! - [`free()`] returns at once for an ignored monitor; otherwise it removes
//!   the callback, stops and releases the client and the render client,
//!   destroys the resampler and frees the queue and the scratch buffer.
//! - [`free_for_reconnect()`] is the C's `free_for_reconnect:` label: stop,
//!   drop the render client, stop and release the client, then the resampler,
//!   the queue and the buffer.
//!
//! The speaker-layout rule is not repeated here: it is
//! [`crate::speaker_layout`], the module the shipped C calls too. Every HRESULT
//! arrives as an `i32`; the core tests it against 0, as the C tests it against
//! `FAILED()`, and carries it into the log line it came from.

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

use crate::pulse_monitor::DO_NOT_SELF_MONITOR;
use crate::speaker_layout::{UNKNOWN, speaker_layout};

/// `OBS_SOURCE_VIDEO` (`obs-source.h`): the source has video, so the monitor
/// records it for the C playback path.
pub const SOURCE_VIDEO: u32 = 1;

/// `WAVEFORMATEX`'s fields `init_wasapi()` reads: the device's mix format.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MixFormat {
    /// `wfex->nSamplesPerSec`, the device's rate.
    pub sample_rate: u32,
    /// `wfex->nChannels`.
    pub channels: u32,
    /// `((WAVEFORMATEXTENSIBLE *)wfex)->dwChannelMask`.
    pub channel_mask: u32,
}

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
    /// `format == AUDIO_FORMAT_FLOAT_PLANAR`; the C's `from` is planar and its
    /// `to` (`AUDIO_FORMAT_FLOAT`) is not.
    pub planar: bool,
}

/// A line the C logs. The host formats it with the C's `format` string and the
/// `[audio monitoring: '%s']` prefix, naming the monitor's source, so the log
/// text is the shipped text. `%s` in those strings is the C's `__FUNCTION__`,
/// which the host supplies per variant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Log {
    /// `"Failed to create IMMDeviceEnumerator: %08lX"`.
    CreateEnumerator { hr: i32 },
    /// `"Failed to get device: %08lX"`.
    GetDevice { hr: i32 },
    /// `"Failed to activate device: %08lX"`.
    Activate { hr: i32 },
    /// `"Failed to get mix format: %08lX"`.
    GetMixFormat { hr: i32 },
    /// `"No speaker layout for %u channels (channel mask 0x%08lX)"`.
    NoSpeakerLayout { channels: u32, channel_mask: u32 },
    /// `"Failed to get buffer size: %08lX"`.
    GetBufferSize { hr: i32 },
    /// `"Failed to get IAudioRenderClient: %08lX"`.
    GetRenderClient { hr: i32 },
    /// `"Failed to start audio: %08lX"`.
    Start { hr: i32 },
    /// `"No device ID set"`.
    NoDeviceId,
}

/// The C state the monitor's rules run on. Each method is one statement or one
/// call of `wasapi-output.c`; the ones that read or write a field of
/// `struct audio_monitor` name that field, and the ones that call a COM method
/// or a libobs function name that call. The host is the only side that knows
/// what a monitor or a source is.
pub trait Host {
    /// `struct audio_monitor *`.
    type Monitor: Copy;
    /// `obs_source_t *`.
    type Source: Copy;

    /// A zeroed monitor for `struct audio_monitor monitor = {0}`.
    fn new_monitor(&mut self) -> Self::Monitor;
    /// `bmemdup(&monitor, sizeof(monitor))`.
    fn duplicate(&mut self, monitor: Self::Monitor) -> Self::Monitor;
    /// `*monitor = new_monitor`.
    fn install(&mut self, monitor: Self::Monitor, new_monitor: Self::Monitor);
    /// Gives back a monitor shell: `bfree()` in `destroy()`, and the stack
    /// local of `create()`/`reset()`, which the host may have to release.
    fn release_monitor(&mut self, monitor: Self::Monitor);
    /// `monitor->source = source`.
    fn set_source(&mut self, monitor: Self::Monitor, source: Self::Source);
    /// `monitor->source`, for `reset()`'s `audio_monitor_init(&new_monitor,
    /// monitor->source)`.
    fn source(&mut self, monitor: Self::Monitor) -> Self::Source;
    /// `if (monitor->source)`: whether `monitor->source` is not NULL.
    fn has_source(&mut self, monitor: Self::Monitor) -> bool;
    /// `monitor->ignore`.
    fn is_ignored(&mut self, monitor: Self::Monitor) -> bool;
    /// `monitor->ignore = true`.
    fn set_ignored(&mut self, monitor: Self::Monitor);
    /// `monitor->source_has_video = ...`.
    fn set_source_has_video(&mut self, monitor: Self::Monitor, source_has_video: bool);
    /// `InitializeSRWLock(&monitor->playback_mutex)`.
    fn init_playback_mutex(&mut self, monitor: Self::Monitor);
    /// `AcquireSRWLockExclusive(&monitor->playback_mutex)`.
    fn lock_playback(&mut self, monitor: Self::Monitor);
    /// `ReleaseSRWLockExclusive(&monitor->playback_mutex)`.
    fn unlock_playback(&mut self, monitor: Self::Monitor);
    /// `pthread_mutex_lock()`, `da_push_back()`, `pthread_mutex_unlock()` on
    /// `obs->audio.monitors` under `obs->audio.monitoring_mutex`.
    fn register_monitor(&mut self, monitor: Self::Monitor);
    /// `pthread_mutex_lock()`, `da_erase_item()`, `pthread_mutex_unlock()` on
    /// `obs->audio.monitors` under `obs->audio.monitoring_mutex`.
    fn unregister_monitor(&mut self, monitor: Self::Monitor);
    /// `monitor->sample_rate = ...` and `monitor->channels = wfex->nChannels`,
    /// set together right after `to.speakers` is computed and before the
    /// speaker layout is checked.
    fn set_device_format(&mut self, monitor: Self::Monitor, sample_rate: u32, channels: u32);

    /// `source->info.output_flags`.
    fn output_flags(&mut self, source: Self::Source) -> u32;
    /// `obs_source_get_settings()`, `obs_data_get_string(s, "device_id")`,
    /// `devices_match(s_dev_id, id)` and `obs_data_release()`, in that order:
    /// whether the source's own device is the one being monitored.
    fn self_monitor_matches(&mut self, source: Self::Source) -> bool;
    /// `obs_source_add_audio_capture_callback(monitor->source,
    /// on_audio_playback, monitor)`.
    fn add_capture_callback(&mut self, monitor: Self::Monitor);
    /// `obs_source_remove_audio_capture_callback(monitor->source,
    /// on_audio_playback, monitor)`.
    fn remove_capture_callback(&mut self, monitor: Self::Monitor);
    /// `obs->audio.monitoring_device_id` is not NULL. The id itself never
    /// leaves the host: the core only asks the two questions the C asks of it.
    fn has_device_id(&mut self) -> bool;
    /// `strcmp(obs->audio.monitoring_device_id, "default") == 0`.
    fn device_is_default(&mut self) -> bool;

    /// `blog()` through the file's `warn()` macro.
    fn log(&mut self, monitor: Self::Monitor, log: Log);

    /// `CoCreateInstance(&CLSID_MMDeviceEnumerator, NULL, CLSCTX_ALL,
    /// &IID_IMMDeviceEnumerator, (void **)&immde)`.
    fn create_enumerator(&mut self) -> i32;
    /// The `eRender`/`eConsole` endpoint:
    /// `immde->lpVtbl->GetDefaultAudioEndpoint(immde, eRender, eConsole,
    /// &device)`.
    fn get_default_endpoint(&mut self) -> i32;
    /// `os_utf8_to_wcs(id, 0, w_id, 512)` then
    /// `immde->lpVtbl->GetDevice(immde, w_id, &device)`.
    fn get_device(&mut self) -> i32;
    /// `device->lpVtbl->Activate(device, &IID_IAudioClient, CLSCTX_ALL, NULL,
    /// (void **)&monitor->client)` and the `device->lpVtbl->Release(device)`
    /// that follows it before the HRESULT is checked.
    fn activate_client(&mut self, monitor: Self::Monitor) -> i32;
    /// `monitor->client->lpVtbl->GetMixFormat(monitor->client, &wfex)`.
    fn get_mix_format(&mut self, monitor: Self::Monitor) -> i32;
    /// The `IAudioClient3` probe and its legacy fallback,
    /// `wasapi-output.c:158-187`, still C: it logs its own
    /// `"initialized low-latency WASAPI shared stream"` and
    /// `"Failed to initialize: %08lX"` lines and reports whether the stream is
    /// initialized.
    fn initialize_stream(&mut self, monitor: Self::Monitor) -> bool;
    /// `audio_output_get_info(obs->audio.audio)`.
    fn output_info(&mut self) -> OutputInfo;
    /// The `wfex` the endpoint's `GetMixFormat()` gave.
    fn mix_format(&mut self) -> MixFormat;
    /// `audio_resampler_create(&to, &from)` into `monitor->resampler`.
    fn create_resampler(
        &mut self,
        monitor: Self::Monitor,
        to: ResampleFormat,
        from: ResampleFormat,
    ) -> bool;
    /// `audio_resampler_destroy(monitor->resampler)` and
    /// `monitor->resampler = NULL`.
    fn destroy_resampler(&mut self, monitor: Self::Monitor);
    /// `monitor->client->lpVtbl->GetBufferSize(monitor->client, &frames)`.
    fn buffer_size(&mut self, monitor: Self::Monitor) -> i32;
    /// `monitor->client->lpVtbl->GetService(monitor->client,
    /// &IID_IAudioRenderClient, (void **)&monitor->render)`.
    fn get_render_client(&mut self, monitor: Self::Monitor) -> i32;
    /// `monitor->client->lpVtbl->Start(monitor->client)`.
    fn start_client(&mut self, monitor: Self::Monitor) -> i32;
    /// `if (monitor->client)`.
    fn has_client(&mut self, monitor: Self::Monitor) -> bool;
    /// `monitor->client->lpVtbl->Stop(monitor->client)`.
    fn stop_client(&mut self, monitor: Self::Monitor);
    /// `safe_release(monitor->client)`: `Release()` when it is not NULL. The C
    /// macro leaves the pointer as it was.
    fn release_client(&mut self, monitor: Self::Monitor);
    /// `if (monitor->render)`.
    fn has_render(&mut self, monitor: Self::Monitor) -> bool;
    /// `Release()` and `monitor->render = NULL`, as `free_for_reconnect()`
    /// does.
    fn release_render(&mut self, monitor: Self::Monitor);
    /// The C's `fail:` label: `safe_release(immde)` then
    /// `CoTaskMemFree(wfex)` when it is not NULL.
    fn finish_wasapi_init(&mut self);

    /// `deque_free(&monitor->delay_buffer)`.
    fn deque_clear(&mut self, monitor: Self::Monitor);
    /// `da_free(monitor->buf)`.
    fn free_buffer(&mut self, monitor: Self::Monitor);
}

/// `audio_monitor_init()`: stores the source, refuses without a monitoring
/// device id, and for a self-monitoring source that monitors its own device
/// sets `ignore` instead of opening WASAPI. Otherwise initialises the playback
/// lock and the WASAPI client, and reports whether that succeeded.
pub fn init<H: Host>(host: &mut H, monitor: H::Monitor, source: H::Source) -> bool {
    todo!()
}

/// `audio_monitor_init_final()`: records whether the source has video and adds
/// the capture callback. An ignored monitor is left alone.
pub fn init_final<H: Host>(host: &mut H, monitor: H::Monitor) {
    todo!()
}

/// `audio_monitor_init_wasapi()`: the device, the client, its mix format, the
/// stream initialisation, the resampler, the render client and `Start()`. On
/// failure the enumerator and the mix format are released through
/// [`Host::finish_wasapi_init()`] and the client stays behind.
pub fn init_wasapi<H: Host>(host: &mut H, monitor: H::Monitor) -> bool {
    todo!()
}

/// `audio_monitor_free()`: removes the callback, stops and releases the client
/// and the render client, destroys the resampler and frees the queue and the
/// buffer. An ignored monitor has none of those and returns at once.
pub fn free<H: Host>(host: &mut H, monitor: H::Monitor) {
    todo!()
}

/// `audio_monitor_free_for_reconnect()`: the C's `free_for_reconnect:` label,
/// which stops and releases the client and the render client and frees the
/// resampler, the queue and the buffer, so the playback path opens the device
/// again.
pub fn free_for_reconnect<H: Host>(host: &mut H, monitor: H::Monitor) {
    todo!()
}

/// `audio_monitor_create()`: a monitor for `source`, or `None` when the init
/// fails (the C's NULL), after freeing what the init built.
#[must_use]
pub fn create<H: Host>(host: &mut H, source: H::Source) -> Option<H::Monitor> {
    todo!()
}

/// `audio_monitor_reset()`: re-inits the monitor on a second one under the
/// playback lock and, when that succeeds, frees the old state and installs the
/// new. On failure the second monitor is freed and the monitor keeps playing.
pub fn reset<H: Host>(host: &mut H, monitor: H::Monitor) {
    todo!()
}

/// `audio_monitor_destroy()`: `None` is NULL and does nothing; otherwise free,
/// unregister from `obs->audio.monitors` and release the shell.
pub fn destroy<H: Host>(host: &mut H, monitor: Option<H::Monitor>) {
    todo!()
}
