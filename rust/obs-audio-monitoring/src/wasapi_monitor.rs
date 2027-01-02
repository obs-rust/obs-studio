//! Safe core of the lifecycle half of
//! `libobs/audio-monitoring/win32/wasapi-output.c.h` (#6800): `audio_monitor_create()`,
//! `audio_monitor_reset()`, `audio_monitor_destroy()`, `audio_monitor_init()`,
//! `audio_monitor_init_final()`, `audio_monitor_free()`,
//! `audio_monitor_free_for_reconnect()` and `audio_monitor_init_wasapi()` from
//! `CoCreateInstance()` through `Start()`.
//!
//! The stream's initialisation is a unit of its own, [`crate::wasapi_probe`].
//! The core here asks for it as the single step [`Host::initialize_stream()`],
//! which logs its own failure and reports whether the stream is initialized.
//! The playback half of the file
//! (`on_audio_playback()` and `process_audio_delay()`) is
//! [`crate::wasapi_playback`]'s.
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
//!   [`init_final()`]. Without a monitoring device id it frees the half-built
//!   monitor and returns `None`; when only the device could not be opened it
//!   keeps the monitor without a client, waiting for the playback path to try
//!   the device again (#8012).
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
use crate::wasapi_retry::Retry;

/// `OBS_SOURCE_VIDEO` (`obs-source.h`): the source has video, so the monitor
/// records it for the C playback path.
pub const SOURCE_VIDEO: u32 = 1;

/// Attempts allowed when the monitoring device changes while a monitor is
/// being created or reset (#8045).
pub const MAX_MONITOR_CREATE_ATTEMPTS: usize = 8;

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
    /// Stores the monitor's owned copy of the monitoring device id: frees
    /// the old copy and duplicates `id`. `None` is NULL and `Some(&[])` is
    /// the empty string (#8045).
    fn set_device_id(&mut self, monitor: Self::Monitor, id: Option<&[u8]>);
    /// Copies `obs->audio.monitoring_device_id` with `monitoring_mutex` held.
    /// `None` is NULL and `Some(vec![])` is the empty string (#8045).
    fn monitoring_device_id(&mut self) -> Option<Vec<u8>>;
    /// Whether the monitoring device id is still `id`, compared under
    /// `monitoring_mutex` without logging.
    fn device_id_is_current(&mut self, id: Option<&[u8]>) -> bool;
    /// `pthread_mutex_lock()`, compare the monitoring device id with `id` and
    /// `da_push_back()` only on an exact match, then unlock. Returns whether
    /// the monitor was pushed.
    fn register_monitor_if_current(&mut self, monitor: Self::Monitor, id: Option<&[u8]>) -> bool;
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
    fn self_monitor_matches(&mut self, source: Self::Source, id: Option<&[u8]>) -> bool;
    /// `obs_source_add_audio_capture_callback(monitor->source,
    /// on_audio_playback, monitor)`.
    fn add_capture_callback(&mut self, monitor: Self::Monitor);
    /// `obs_source_remove_audio_capture_callback(monitor->source,
    /// on_audio_playback, monitor)`.
    fn remove_capture_callback(&mut self, monitor: Self::Monitor);
    /// `strcmp(id, "default") == 0`.
    fn device_is_default(&mut self, id: Option<&[u8]>) -> bool;

    /// `blog()` through the file's `warn()` macro.
    fn log(&mut self, monitor: Self::Monitor, log: Log);

    /// `os_gettime_ns()`.
    fn clock_ns(&mut self) -> u64;
    /// Stores when the monitor may open its device again.
    fn set_retry(&mut self, monitor: Self::Monitor, retry: Retry);
    /// `monitor->stream_lost = lost`.
    fn set_stream_lost(&mut self, monitor: Self::Monitor, lost: bool);
    /// `monitor->retry_wait != 0`: a failure to open the device is logged, and
    /// nothing has played since.
    fn is_retrying(&mut self, monitor: Self::Monitor) -> bool;

    /// `CoCreateInstance(&CLSID_MMDeviceEnumerator, NULL, CLSCTX_ALL,
    /// &IID_IMMDeviceEnumerator, (void **)&immde)`.
    fn create_enumerator(&mut self) -> i32;
    /// The `eRender`/`eConsole` endpoint:
    /// `immde->lpVtbl->GetDefaultAudioEndpoint(immde, eRender, eConsole,
    /// &device)`.
    fn get_default_endpoint(&mut self) -> i32;
    /// `os_utf8_to_wcs(id, 0, w_id, 512)` then
    /// `immde->lpVtbl->GetDevice(immde, w_id, &device)`.
    fn get_device(&mut self, id: Option<&[u8]>) -> i32;
    /// `device->lpVtbl->Activate(device, &IID_IAudioClient, CLSCTX_ALL, NULL,
    /// (void **)&monitor->client)` and the `device->lpVtbl->Release(device)`
    /// that follows it before the HRESULT is checked.
    fn activate_client(&mut self, monitor: Self::Monitor) -> i32;
    /// `monitor->client->lpVtbl->GetMixFormat(monitor->client, &wfex)`.
    fn get_mix_format(&mut self, monitor: Self::Monitor) -> i32;
    /// [`crate::wasapi_probe`]: `Initialize()` with one second of buffer. It
    /// logs its own failure and reports whether the stream is initialized.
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

/// The outcome of `audio_monitor_init()`: whether the monitor is kept, and
/// whether WASAPI opened it.
enum InitResult {
    /// No monitoring device id: the monitor is not kept.
    Refused,
    /// The source monitors its own device: kept, never opens WASAPI.
    Ignored,
    /// WASAPI, the resampler and the render client are running.
    Started,
    /// The device could not be opened now: kept without a client, waiting for
    /// the playback path to try again (#8012).
    OpenFailed,
}

/// `audio_monitor_init()`'s branches, with the outcome [`create()`] needs to
/// tell a missing device id from a device that could not be opened. The
/// device id is the owned snapshot the caller took under `monitoring_mutex`.
fn init_result<H: Host>(
    host: &mut H,
    monitor: H::Monitor,
    source: H::Source,
    id: Option<&[u8]>,
) -> InitResult {
    host.set_source(monitor, source);
    host.set_device_id(monitor, id);
    let Some(id) = id else {
        host.log(monitor, Log::NoDeviceId);
        return InitResult::Refused;
    };

    if host.output_flags(source) & DO_NOT_SELF_MONITOR != 0
        && host.self_monitor_matches(source, Some(id))
    {
        host.set_ignored(monitor);
        return InitResult::Ignored;
    }

    host.init_playback_mutex(monitor);

    if init_wasapi_with_id(host, monitor, Some(id)) {
        InitResult::Started
    } else {
        InitResult::OpenFailed
    }
}

/// `audio_monitor_init()`: stores the source, refuses without a monitoring
/// device id, and for a self-monitoring source that monitors its own device
/// sets `ignore` instead of opening WASAPI. Otherwise initialises the playback
/// lock and the WASAPI client, and reports whether that succeeded.
pub fn init<H: Host>(host: &mut H, monitor: H::Monitor, source: H::Source) -> bool {
    let id = host.monitoring_device_id();
    !matches!(
        init_result(host, monitor, source, id.as_deref()),
        InitResult::Refused | InitResult::OpenFailed
    )
}

/// `audio_monitor_init_final()`: records whether the source has video and adds
/// the capture callback. An ignored monitor is left alone.
pub fn init_final<H: Host>(host: &mut H, monitor: H::Monitor) {
    if host.is_ignored(monitor) {
        return;
    }

    let source = host.source(monitor);
    let source_has_video = host.output_flags(source) & SOURCE_VIDEO != 0;
    host.set_source_has_video(monitor, source_has_video);
    host.add_capture_callback(monitor);
}

/// Logs why the device could not be opened, unless this is a further try after
/// a logged one (#8000).
fn log_failure<H: Host>(host: &mut H, monitor: H::Monitor, log: Log) {
    if !host.is_retrying(monitor) {
        host.log(monitor, log);
    }
}

/// `audio_monitor_init_wasapi()`: snapshots the monitoring device id once
/// under `monitoring_mutex`, stores it on the monitor, then opens that copy.
pub fn init_wasapi<H: Host>(host: &mut H, monitor: H::Monitor) -> bool {
    let id = host.monitoring_device_id();
    host.set_device_id(monitor, id.as_deref());
    init_wasapi_with_id(host, monitor, id.as_deref())
}

/// `audio_monitor_init_wasapi()` over the owned snapshot: the device, the
/// client, its mix format, the stream initialisation, the resampler, the
/// render client and `Start()`. On failure the enumerator and the mix format
/// are released through [`Host::finish_wasapi_init()`] and the client stays
/// behind.
pub fn init_wasapi_with_id<H: Host>(host: &mut H, monitor: H::Monitor, id: Option<&[u8]>) -> bool {
    let hr = host.create_enumerator();
    if hr < 0 {
        // The enumerator was never created, so the C returns before `fail:`.
        log_failure(host, monitor, Log::CreateEnumerator { hr });
        return false;
    }

    let hr = if host.device_is_default(id) {
        host.get_default_endpoint()
    } else {
        host.get_device(id)
    };
    if hr < 0 {
        log_failure(host, monitor, Log::GetDevice { hr });
        host.finish_wasapi_init();
        return false;
    }

    let hr = host.activate_client(monitor);
    if hr < 0 {
        log_failure(host, monitor, Log::Activate { hr });
        host.finish_wasapi_init();
        return false;
    }

    let hr = host.get_mix_format(monitor);
    if hr < 0 {
        log_failure(host, monitor, Log::GetMixFormat { hr });
        host.finish_wasapi_init();
        return false;
    }

    if !host.initialize_stream(monitor) {
        host.finish_wasapi_init();
        return false;
    }

    let output_info = host.output_info();
    let format = host.mix_format();
    let from = ResampleFormat {
        sample_rate: output_info.sample_rate,
        speakers: output_info.speakers,
        planar: true,
    };
    let to = ResampleFormat {
        sample_rate: format.sample_rate,
        speakers: speaker_layout(format.channel_mask, format.channels),
        planar: false,
    };

    // The C stores the device format before it checks the layout, so a device
    // without one leaves the two fields behind.
    host.set_device_format(monitor, format.sample_rate, format.channels);

    if to.speakers == UNKNOWN {
        log_failure(
            host,
            monitor,
            Log::NoSpeakerLayout {
                channels: format.channels,
                channel_mask: format.channel_mask,
            },
        );
        host.finish_wasapi_init();
        return false;
    }

    if !host.create_resampler(monitor, to, from) {
        host.finish_wasapi_init();
        return false;
    }

    let hr = host.buffer_size(monitor);
    if hr < 0 {
        log_failure(host, monitor, Log::GetBufferSize { hr });
        host.finish_wasapi_init();
        return false;
    }

    let hr = host.get_render_client(monitor);
    if hr < 0 {
        log_failure(host, monitor, Log::GetRenderClient { hr });
        host.finish_wasapi_init();
        return false;
    }

    let hr = host.start_client(monitor);
    if hr < 0 {
        log_failure(host, monitor, Log::Start { hr });
        host.finish_wasapi_init();
        return false;
    }

    host.finish_wasapi_init();

    true
}

/// `audio_monitor_free()`: removes the callback, frees the device id snapshot,
/// stops and releases the client and the render client, and destroys the
/// resampler and frees the queue and the buffer. The snapshot is freed only
/// after the callback is removed, since the audio thread reads it while the
/// callback runs (#8045). An ignored monitor has none of those and returns
/// after freeing the snapshot.
pub fn free<H: Host>(host: &mut H, monitor: H::Monitor) {
    if host.is_ignored(monitor) {
        host.set_device_id(monitor, None);
        return;
    }

    if host.has_source(monitor) {
        host.remove_capture_callback(monitor);
    }

    // The audio thread can read the id until the callback is removed above,
    // so the snapshot is freed only now (#8045).
    host.set_device_id(monitor, None);
    if host.has_client(monitor) {
        host.stop_client(monitor);
    }

    host.release_client(monitor);
    host.release_render(monitor);
    host.destroy_resampler(monitor);
    host.deque_clear(monitor);
    host.free_buffer(monitor);
}

/// `audio_monitor_free_for_reconnect()`: the C's `free_for_reconnect:` label,
/// which stops and releases the client and the render client and frees the
/// resampler, the queue and the buffer, so the playback path opens the device
/// again.
pub fn free_for_reconnect<H: Host>(host: &mut H, monitor: H::Monitor) {
    if host.has_client(monitor) {
        host.stop_client(monitor);
    }

    if host.has_render(monitor) {
        host.release_render(monitor);
    }

    if host.has_client(monitor) {
        host.stop_client(monitor);
        host.release_client(monitor);
    }

    host.destroy_resampler(monitor);
    host.deque_clear(monitor);
    host.free_buffer(monitor);
}

/// `audio_monitor_create()`: a monitor for `source`, or `None` when there is
/// no monitoring device id (the C's NULL). When only the device could not be
/// opened, the half-built monitor is freed and the monitor is kept without a
/// client, marked lost and waiting one second before the playback path tries
/// the device again (#8012). It is registered either way, so a reset reaches
/// it too.
///
/// The monitoring device id is snapshotted once per attempt (#8045). A
/// monitor whose snapshot is no longer current is discarded and retried, at
/// most [`MAX_MONITOR_CREATE_ATTEMPTS`] times.
#[must_use]
pub fn create<H: Host>(host: &mut H, source: H::Source) -> Option<H::Monitor> {
    for _ in 0..MAX_MONITOR_CREATE_ATTEMPTS {
        let id = host.monitoring_device_id();
        let monitor = host.new_monitor();

        match init_result(host, monitor, source, id.as_deref()) {
            InitResult::Refused => {
                free(host, monitor);
                host.release_monitor(monitor);
                if host.device_id_is_current(id.as_deref()) {
                    return None;
                }
                continue;
            }
            InitResult::OpenFailed => {
                free(host, monitor);
                if !host.device_id_is_current(id.as_deref()) {
                    host.release_monitor(monitor);
                    continue;
                }
                host.set_device_id(monitor, id.as_deref());
                host.set_stream_lost(monitor, true);
                let retry = Retry::first(host.clock_ns());
                host.set_retry(monitor, retry);
            }
            InitResult::Ignored | InitResult::Started => {}
        }

        let out = host.duplicate(monitor);
        host.release_monitor(monitor);

        if !host.register_monitor_if_current(out, id.as_deref()) {
            free(host, out);
            host.release_monitor(out);
            continue;
        }
        init_final(host, out);
        return Some(out);
    }
    None
}

/// `audio_monitor_reset()`: re-inits the monitor on a second one while the
/// playback lock covers the candidate's open. The monitoring device id is
/// copied before that lock is taken and checked after it is released, so
/// `monitoring_mutex` is never acquired under `playback_mutex`; the lock is
/// released after every attempt. On success the old state is freed and the new
/// one installed once the callback is removed. On failure the new monitor is
/// freed, the current device id is stored on the existing monitor under the
/// playback lock and the monitor keeps playing, so its next retry opens the
/// current device (#8045). If the monitoring device changes while the new
/// monitor opens, the stale candidate is freed outside the lock and a fresh
/// attempt is made, at most [`MAX_MONITOR_CREATE_ATTEMPTS`] times.
pub fn reset<H: Host>(host: &mut H, monitor: H::Monitor) {
    let mut cleanup: Vec<H::Monitor> = Vec::new();
    let mut chosen: Option<H::Monitor> = None;

    for _ in 0..MAX_MONITOR_CREATE_ATTEMPTS {
        let id = host.monitoring_device_id();
        let candidate = host.new_monitor();
        host.lock_playback(monitor);
        let source = host.source(monitor);
        let result = init_result(host, candidate, source, id.as_deref());
        host.unlock_playback(monitor);
        let opened = matches!(result, InitResult::Ignored | InitResult::Started);
        let current = host.device_id_is_current(id.as_deref());

        if !current {
            cleanup.push(candidate);
            continue;
        }
        if opened {
            chosen = Some(candidate);
            break;
        }
        host.lock_playback(monitor);
        // The next retry opens the device that is current now, not the one
        // this monitor was opened with (#8045).
        host.set_device_id(monitor, id.as_deref());
        if !host.has_client(monitor) {
            // This was a try as well, so the monitor's wait starts again.
            let retry = Retry::first(host.clock_ns());
            host.set_retry(monitor, retry);
        }
        host.unlock_playback(monitor);
        cleanup.push(candidate);
        break;
    }

    for stale in cleanup {
        free(host, stale);
        host.release_monitor(stale);
    }
    if let Some(new_monitor) = chosen {
        free(host, monitor);
        host.install(monitor, new_monitor);
        host.release_monitor(new_monitor);
        init_final(host, monitor);
    }
}

/// `audio_monitor_destroy()`: `None` is NULL and does nothing; otherwise free,
/// unregister from `obs->audio.monitors` and release the shell.
pub fn destroy<H: Host>(host: &mut H, monitor: Option<H::Monitor>) {
    if let Some(monitor) = monitor {
        free(host, monitor);

        host.unregister_monitor(monitor);
        host.release_monitor(monitor);
    }
}
