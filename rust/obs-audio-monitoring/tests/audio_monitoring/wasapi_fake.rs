//! The fake host the `wasapi_monitor` and `wasapi_playback` Tier 1 and Tier 3
//! tests drive: every method of either [`Host`] is a field or a recording
//! double, so a test can see the order the core asks for the C's steps in
//! ([`Fake::trace`]), the logs it emits ([`Fake::logs`]) and the state it
//! leaves in the monitor ([`Fake::monitors`]) and the call's locals
//! ([`Fake::playbacks`]).
//!
//! A monitor is an entry in [`Fake::monitors`] and a source one in
//! [`Fake::sources`]: the C's pointers, without the pointers.
//!
//! The trace names are the vocabulary the C oracle
//! (`rust/obs-c-oracle/oracle/wasapi_output_windows.c`) records too, so the
//! parity test compares the two traces as they are. Only calls go into it: the
//! C cannot record a field write, a lock, an allocation or an inline deque
//! call, so neither side records those — they are compared as state.

use std::cell::Cell;
use std::collections::{BTreeMap, VecDeque};

use obs_audio_monitoring::monitor_delay;
use obs_audio_monitoring::speaker_layout::speaker_layout;
use obs_audio_monitoring::wasapi_monitor::{
    self, Host, Log, MixFormat, OutputInfo, ResampleFormat,
};
use obs_audio_monitoring::wasapi_playback::{self, Audio, StreamCall};
use obs_audio_monitoring::wasapi_probe;
use obs_audio_monitoring::wasapi_retry::Retry;
use obs_util::util_uint64::mul_div64;

use super::wasapi_probe_fake;

/// One packet of the delay queue, in the three `deque_push_back()` calls the
/// C makes for it: the timestamp, the frame count and the resampled floats.
#[derive(Clone, Debug, PartialEq)]
pub struct Packet {
    /// The packet's timestamp, the first `sizeof(uint64_t)` of the queue.
    pub ts: u64,
    /// Its frame count.
    pub frames: u32,
    /// Its `frames * channels` floats.
    pub samples: Vec<f32>,
}

impl Packet {
    /// The bytes it takes in the deque: the C's `delay_buffer.size`.
    #[must_use]
    pub fn size(&self) -> usize {
        size_of::<u64>() + size_of::<u32>() + self.samples.len() * size_of::<f32>()
    }
}

/// `AUDCLNT_E_BUFFER_TOO_LARGE` (`0x88890006`): `GetBuffer()` was asked for more
/// frames than the buffer has free.
pub const AUDCLNT_E_BUFFER_TOO_LARGE: i32 = -2_004_287_482;

/// A 48 kHz endpoint with the buffer its initialisation asked for, which the
/// plain knobs of [`Fake`] cannot say.
#[derive(Debug, Default)]
pub struct Endpoint {
    /// The endpoint, as the stream's initialisation sees it.
    pub probe: wasapi_probe_fake::Fake,
    /// The buffer the last initialisation gave, in frames.
    pub buffer_frames: u32,
}

impl Endpoint {
    /// Runs the shipped initialisation and sizes the buffer from it:
    /// `Initialize()` gives at least the duration it was asked for.
    fn initialize(&mut self) -> bool {
        let initialized = wasapi_probe::initialize_stream(&mut self.probe);
        let duration = u64::try_from(self.probe.legacy_duration).expect("a duration");
        self.buffer_frames =
            u32::try_from(mul_div64(duration, 48_000, 10_000_000)).expect("a buffer size");
        initialized
    }
}

/// An entry in [`Fake::monitors`]: a `struct audio_monitor *`.
pub type MonitorId = usize;
/// An entry in [`Fake::sources`]: an `obs_source_t *`.
pub type SourceId = usize;
/// An entry in [`Fake::playbacks`]: a `struct wasapi_playback *`.
pub type PlaybackId = usize;

/// `obs_source_t`, whose fields the monitor reads.
#[derive(Clone, Debug)]
pub struct Source {
    /// `obs_source_get_name()`.
    pub name: String,
    /// `source->info.output_flags`.
    pub output_flags: u32,
    /// `obs_data_get_string(obs_source_get_settings(), "device_id")`.
    pub settings_device_id: Option<&'static [u8]>,
    /// Whether the monitor's capture callback is on the source.
    pub callback: bool,
    /// The monitor whose callback is registered: libobs matches the callback
    /// parameter, so removing another monitor's callback leaves it in place.
    pub callback_monitor: Option<MonitorId>,
    /// `source->activate_refs`.
    pub activate_refs: i64,
    /// `source->user_volume`.
    pub user_volume: f32,
    /// `source->last_frame_ts`.
    pub last_frame_ts: u64,
    /// `source->async_unbuffered`.
    pub async_unbuffered: bool,
    /// `source->async_decoupled`.
    pub async_decoupled: bool,
    /// `obs_source_get_sync_offset()`.
    pub sync_offset: i64,
}

impl Default for Source {
    fn default() -> Self {
        Self {
            name: String::from("source"),
            output_flags: 0,
            settings_device_id: None,
            callback: false,
            callback_monitor: None,
            activate_refs: 1,
            user_volume: 1.0,
            last_frame_ts: 0,
            async_unbuffered: false,
            async_decoupled: false,
            sync_offset: 0,
        }
    }
}

/// `struct audio_monitor`, as far as a test can see it.
#[derive(Clone, Debug, Default)]
pub struct FakeMonitor {
    /// `monitor->source`.
    pub source: Option<SourceId>,
    /// `monitor->client != NULL`.
    pub client: bool,
    /// `monitor->render != NULL`.
    pub render: bool,
    /// `monitor->resampler != NULL`.
    pub resampler: bool,
    /// `monitor->sample_rate`.
    pub sample_rate: u32,
    /// `monitor->channels`.
    pub channels: u32,
    /// `monitor->source_has_video`.
    pub source_has_video: bool,
    /// `monitor->ignore`.
    pub ignore: bool,
    /// `monitor->stream_lost`.
    pub stream_lost: bool,
    /// `monitor->retry_wait` and `monitor->retry_at`.
    pub retry: Retry,
    /// Whether the playback lock is held.
    pub locked: bool,
    /// Whether the playback callback's `TryAcquireSRWLockExclusive()` owns
    /// `playback_mutex`.
    pub playback_lock_held: bool,
    /// `monitor->playback_epoch`.
    pub playback_epoch: u64,
    /// `monitor->last_recv_time`.
    pub last_recv_time: u64,
    /// `monitor->prev_video_ts`.
    pub prev_video_ts: u64,
    /// `monitor->time_since_prev`.
    pub time_since_prev: u64,
    /// `monitor->delay_buffer`: the packet queue, whose C size in bytes is the
    /// sum of each packet's [`Packet::size`].
    pub delay_buffer: VecDeque<Packet>,
    /// `monitor->buf`: the scratch buffer the popped packet is moved into.
    pub buf: Vec<f32>,
}

/// `struct wasapi_playback`, one call's C locals, as far as a test can see
/// them.
#[derive(Clone, Debug)]
pub struct FakePlayback {
    /// `playback->monitor`.
    pub monitor: MonitorId,
    /// `playback->resample_frames`.
    pub resample_frames: u32,
    /// `playback->ts_offset`, read from the resampler.
    pub ts_offset: u64,
    /// `playback->pad`.
    pub pad: u32,
    /// `playback->resample_data[0]`, the resampled floats.
    pub resample: Vec<f32>,
    /// `playback->output`, the render buffer `GetBuffer()` handed out.
    pub output: Vec<f32>,
}

/// A state change applied while the playback callback copies the monitoring
/// device id with `playback_mutex` released (#8045).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaybackSnapshot {
    /// A reset bumps the epoch and switches the global device id.
    Reset { device_id: &'static [u8] },
    /// A reset installs a live stream.
    ClientAppears,
    /// A reset marks the monitor ignored.
    Ignored,
    /// Another reset owns `playback_mutex` when the callback reacquires it.
    LockLost,
}

/// The fake host. Its public fields are the knobs a test turns; everything the
/// core did lands in [`Fake::trace`], [`Fake::logs`], [`Fake::monitors`] and
/// [`Fake::registered`].
#[derive(Debug)]
pub struct Fake {
    /// The calls the core made, in order.
    pub trace: Vec<&'static str>,
    /// The logs the core emitted, with the source name the C would print.
    pub logs: Vec<(String, Log)>,
    /// Every monitor the core allocated, by id.
    pub monitors: BTreeMap<MonitorId, FakeMonitor>,
    /// Every source, by id.
    pub sources: BTreeMap<SourceId, Source>,
    /// `obs->audio.monitors`, in `da_push_back()` order.
    pub registered: Vec<MonitorId>,
    /// `obs->audio.monitoring_device_id`; `None` is NULL.
    pub device_id: Option<&'static [u8]>,
    /// `wfex`, the endpoint's mix format.
    pub mix_format: MixFormat,
    /// `audio_output_get_info(obs->audio.audio)`.
    pub output_info: OutputInfo,
    /// `CoCreateInstance(&CLSID_MMDeviceEnumerator, ...)`.
    pub enumerator: i32,
    /// `GetDefaultAudioEndpoint()`.
    pub default_endpoint: i32,
    /// `GetDevice()`.
    pub device: i32,
    /// `Activate(&IID_IAudioClient, ...)`.
    pub activate: i32,
    /// `GetMixFormat()`.
    pub mix_format_hr: i32,
    /// `initialize_stream()`: whether it initialised the stream.
    pub initialize_stream: bool,
    /// The endpoint whose buffer the stream writes to; `None` never runs full.
    pub endpoint: Option<Endpoint>,
    /// `audio_resampler_create()` gave a resampler.
    pub resampler: bool,
    /// `GetBufferSize()`.
    pub buffer_size: i32,
    /// `GetService(&IID_IAudioRenderClient, ...)`.
    pub render_client: i32,
    /// `Start()`.
    pub start: i32,
    /// Scripted `(operation, new id)` changes applied during that operation.
    pub device_changes: VecDeque<(&'static str, Option<&'static [u8]>)>,
    /// Scripted results for `GetDefaultAudioEndpoint()`/`GetDevice()` calls;
    /// when empty the plain knob is used.
    pub endpoint_results: VecDeque<i32>,
    /// The monitoring device id each endpoint open was given.
    pub opened_ids: Vec<Option<Vec<u8>>>,
    default_open_id: Option<Vec<u8>>,
    /// Every playback call's locals, by id.
    pub playbacks: BTreeMap<PlaybackId, FakePlayback>,
    /// The change applied by the next playback `monitoring_device_id()`.
    pub playback_snapshot: Option<PlaybackSnapshot>,
    /// `TryAcquireSRWLockExclusive()`: whether it succeeds.
    pub playback_try_lock: bool,
    /// `audio_resampler_resample()`: whether it succeeds.
    pub playback_resample: bool,
    /// The frames it produces.
    pub playback_resample_frames: u32,
    /// The `ts_offset` it stores.
    pub playback_ts_offset: u64,
    /// `GetCurrentPadding()`.
    pub playback_padding: i32,
    /// The pad it reads.
    pub playback_padding_value: u32,
    /// `GetBuffer()`.
    pub playback_get_buffer: i32,
    /// `ReleaseBuffer()`.
    pub playback_release_buffer: i32,
    /// `os_gettime_ns()`.
    pub playback_now_ns: u64,
    /// The frames `ReleaseBuffer()` was given.
    pub playback_output_frames: u32,
    /// The sum of the floats it wrote.
    pub playback_output_checksum: f64,
    /// The losses of the stream the core logged.
    pub playback_logs: Vec<(StreamCall, i32)>,
    /// The "plays again" lines the core logged.
    pub plays_again_logs: usize,
    next_monitor: MonitorId,
    next_playback: PlaybackId,
    trace_scan_steps: Cell<usize>,
}

impl Default for Fake {
    fn default() -> Self {
        Self {
            trace: Vec::new(),
            logs: Vec::new(),
            monitors: BTreeMap::new(),
            sources: BTreeMap::new(),
            registered: Vec::new(),
            device_id: Some(b"default"),
            mix_format: MixFormat {
                sample_rate: 48_000,
                channels: 2,
                channel_mask: 0,
            },
            output_info: OutputInfo {
                sample_rate: 44_100,
                speakers: 2,
            },
            enumerator: 0,
            default_endpoint: 0,
            device: 0,
            activate: 0,
            mix_format_hr: 0,
            initialize_stream: true,
            endpoint: None,
            resampler: true,
            buffer_size: 0,
            render_client: 0,
            start: 0,
            device_changes: VecDeque::new(),
            endpoint_results: VecDeque::new(),
            opened_ids: Vec::new(),
            default_open_id: None,

            playbacks: BTreeMap::new(),
            playback_snapshot: None,
            playback_try_lock: true,
            playback_resample: true,
            playback_resample_frames: 64,
            playback_ts_offset: 0,
            playback_padding: 0,
            playback_padding_value: 0,
            playback_get_buffer: 0,
            playback_release_buffer: 0,
            playback_now_ns: 1_000_000_000,
            playback_output_frames: 0,
            playback_output_checksum: 0.0,
            playback_logs: Vec::new(),
            plays_again_logs: 0,
            next_monitor: 1,
            next_playback: 1,
            trace_scan_steps: Cell::new(0),
        }
    }
}

impl Fake {
    /// A fake with the default knobs: a `"default"` device, a stereo 48 kHz
    /// mix format, a 44.1 kHz output and every COM call succeeding.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a source and returns its id.
    pub fn add_source(&mut self, source: Source) -> SourceId {
        let id = self.sources.len() + 1;
        self.sources.insert(id, source);
        id
    }

    /// The monitor with this id.
    #[must_use]
    pub fn monitor(&self, monitor: MonitorId) -> &FakeMonitor {
        self.monitors.get(&monitor).expect("a live monitor")
    }

    /// The monitor with this id, mutably.
    pub fn monitor_mut(&mut self, monitor: MonitorId) -> &mut FakeMonitor {
        self.monitors.get_mut(&monitor).expect("a live monitor")
    }

    /// The source with this id.
    #[must_use]
    pub fn source(&self, source: SourceId) -> &Source {
        self.sources.get(&source).expect("a live source")
    }

    /// The source with this id, mutably.
    pub fn source_mut(&mut self, source: SourceId) -> &mut Source {
        self.sources.get_mut(&source).expect("a live source")
    }

    /// The playback with this id.
    #[must_use]
    pub fn playback(&self, playback: PlaybackId) -> &FakePlayback {
        self.playbacks.get(&playback).expect("a live playback")
    }

    /// The playback with this id, mutably.
    pub fn playback_mut(&mut self, playback: PlaybackId) -> &mut FakePlayback {
        self.playbacks.get_mut(&playback).expect("a live playback")
    }

    /// The floats one call's resample produces: `resample_frames * channels`.
    #[must_use]
    pub fn playback_samples(&self, playback: PlaybackId) -> usize {
        let locals = self.playback(playback);
        locals.resample_frames as usize * self.monitor(locals.monitor).channels as usize
    }

    /// How many times the core made this call.
    #[must_use]
    pub fn count(&self, event: &str) -> usize {
        self.trace_scan_steps
            .set(self.trace_scan_steps.get().saturating_add(self.trace.len()));
        self.trace.iter().filter(|e| **e == event).count()
    }

    /// How many trace elements [`Self::count`] has scanned since the last
    /// [`Self::clear_trace`].
    #[must_use]
    pub fn trace_scan_steps(&self) -> usize {
        self.trace_scan_steps.get()
    }

    /// Where in the trace this call first appears.
    #[must_use]
    pub fn position(&self, event: &str) -> Option<usize> {
        self.trace.iter().position(|e| *e == event)
    }

    /// Forgets the trace and the logs, so a test can look at one step.
    pub fn clear_trace(&mut self) {
        self.trace.clear();
        self.logs.clear();
        self.trace_scan_steps.set(0);
    }

    /// The trace from `event` on, so a test can compare one step's order.
    #[must_use]
    pub fn trace_from(&self, event: &str) -> &[&'static str] {
        match self.position(event) {
            Some(index) => &self.trace[index..],
            None => &[],
        }
    }

    /// Changes the monitoring device id when `operation` runs.
    pub fn change_device_at(&mut self, operation: &'static str, id: Option<&'static [u8]>) {
        self.device_changes.push_back((operation, id));
    }

    fn apply_device_change(&mut self, operation: &'static str) {
        if matches!(self.device_changes.front(), Some((at, _)) if *at == operation)
            && let Some((_, id)) = self.device_changes.pop_front()
        {
            self.device_id = id;
        }
    }

    /// A step that takes `monitoring_mutex` must not run while any
    /// `playback_mutex` is held (WASAPI AB-BA lock order, #8045).
    fn assert_monitoring_lock_free(&self, operation: &str) {
        assert!(
            self.monitors
                .values()
                .all(|monitor| !monitor.locked && !monitor.playback_lock_held),
            "{operation} took monitoring_mutex while playback_mutex was held"
        );
    }
}

impl Host for Fake {
    type Monitor = MonitorId;
    type Source = SourceId;

    fn new_monitor(&mut self) -> Self::Monitor {
        let id = self.next_monitor;
        self.next_monitor += 1;
        self.monitors.insert(id, FakeMonitor::default());
        id
    }

    fn duplicate(&mut self, monitor: Self::Monitor) -> Self::Monitor {
        let copy = self.monitor(monitor).clone();
        let id = self.next_monitor;
        self.next_monitor += 1;
        self.monitors.insert(id, copy);
        id
    }

    fn install(&mut self, monitor: Self::Monitor, new_monitor: Self::Monitor) {
        let new = self.monitor(new_monitor).clone();
        *self.monitor_mut(monitor) = new;
    }

    fn release_monitor(&mut self, monitor: Self::Monitor) {
        self.monitors.remove(&monitor);
    }

    fn set_source(&mut self, monitor: Self::Monitor, source: Self::Source) {
        self.monitor_mut(monitor).source = Some(source);
    }

    fn source(&mut self, monitor: Self::Monitor) -> Self::Source {
        self.monitor(monitor).source.unwrap_or(0)
    }

    fn has_source(&mut self, monitor: Self::Monitor) -> bool {
        self.monitor(monitor).source.is_some()
    }

    fn is_ignored(&mut self, monitor: Self::Monitor) -> bool {
        self.monitor(monitor).ignore
    }

    fn set_ignored(&mut self, monitor: Self::Monitor) {
        self.monitor_mut(monitor).ignore = true;
    }

    fn set_source_has_video(&mut self, monitor: Self::Monitor, source_has_video: bool) {
        self.monitor_mut(monitor).source_has_video = source_has_video;
    }

    fn init_playback_mutex(&mut self, monitor: Self::Monitor) {
        self.monitor_mut(monitor).locked = false;
    }

    fn lock_playback(&mut self, monitor: Self::Monitor) {
        self.monitor_mut(monitor).locked = true;
    }

    fn unlock_playback(&mut self, monitor: Self::Monitor) {
        self.monitor_mut(monitor).locked = false;
    }

    fn bump_playback_epoch(&mut self, monitor: Self::Monitor) -> u64 {
        let m = self.monitor_mut(monitor);
        m.playback_epoch = m.playback_epoch.wrapping_add(1);
        m.playback_epoch
    }

    fn set_playback_epoch(&mut self, monitor: Self::Monitor, epoch: u64) {
        self.monitor_mut(monitor).playback_epoch = epoch;
    }

    fn monitoring_device_id(&mut self) -> Option<Vec<u8>> {
        self.assert_monitoring_lock_free("monitoring_device_id");
        self.device_id.map(|id| id.to_vec())
    }

    fn device_id_is_current(&mut self, id: Option<&[u8]>) -> bool {
        self.assert_monitoring_lock_free("device_id_is_current");
        self.device_id == id
    }

    fn register_monitor_if_current(&mut self, monitor: Self::Monitor, id: Option<&[u8]>) -> bool {
        self.assert_monitoring_lock_free("register_monitor_if_current");
        self.apply_device_change("register");
        let current = self.device_id == id;
        if current {
            self.registered.push(monitor);
        }
        current
    }

    fn unregister_monitor(&mut self, monitor: Self::Monitor) {
        self.registered.retain(|m| *m != monitor);
    }

    fn set_device_format(&mut self, monitor: Self::Monitor, sample_rate: u32, channels: u32) {
        let m = self.monitor_mut(monitor);
        m.sample_rate = sample_rate;
        m.channels = channels;
    }

    fn output_flags(&mut self, source: Self::Source) -> u32 {
        Fake::source(self, source).output_flags
    }

    fn self_monitor_matches(&mut self, source: Self::Source, id: Option<&[u8]>) -> bool {
        self.trace.push("self_monitor_matches");
        self.apply_device_change("self_monitor");
        Fake::source(self, source).settings_device_id == id
    }

    fn add_capture_callback(&mut self, monitor: Self::Monitor) {
        self.trace.push("add_callback");
        if let Some(source) = self.monitor(monitor).source {
            let source = self.source_mut(source);
            source.callback = true;
            source.callback_monitor = Some(monitor);
        }
    }

    fn remove_capture_callback(&mut self, monitor: Self::Monitor) {
        self.trace.push("remove_callback");
        if let Some(source) = self.monitor(monitor).source {
            let source = self.source_mut(source);
            if source.callback_monitor == Some(monitor) {
                source.callback = false;
                source.callback_monitor = None;
            }
        }
    }

    fn device_is_default(&mut self, id: Option<&[u8]>) -> bool {
        self.default_open_id = id.map(<[u8]>::to_vec);
        id.is_some_and(|id| id == &b"default"[..])
    }

    fn log(&mut self, monitor: Self::Monitor, log: Log) {
        self.trace.push("log");
        let name = self
            .monitor(monitor)
            .source
            .and_then(|source| self.sources.get(&source))
            .map_or_else(String::new, |source| source.name.clone());
        self.logs.push((name, log));
    }

    fn clock_ns(&mut self) -> u64 {
        self.trace.push("now_ns");
        self.playback_now_ns
    }

    fn set_retry(&mut self, monitor: Self::Monitor, retry: Retry) {
        self.monitor_mut(monitor).retry = retry;
    }
    fn set_stream_lost(&mut self, monitor: Self::Monitor, lost: bool) {
        self.monitor_mut(monitor).stream_lost = lost;
    }

    fn is_retrying(&mut self, monitor: Self::Monitor) -> bool {
        self.monitor(monitor).retry.wait_ns != 0
    }

    fn create_enumerator(&mut self) -> i32 {
        self.trace.push("create_enumerator");
        self.enumerator
    }

    fn get_default_endpoint(&mut self) -> i32 {
        self.trace.push("get_default_endpoint");
        let result = self
            .endpoint_results
            .pop_front()
            .unwrap_or(self.default_endpoint);
        let opened = self.default_open_id.take();
        if result >= 0 {
            self.opened_ids.push(opened);
        }
        self.apply_device_change("get_default_endpoint");
        result
    }

    fn get_device(&mut self, id: Option<&[u8]>) -> i32 {
        self.trace.push("get_device");
        let result = self.endpoint_results.pop_front().unwrap_or(self.device);
        if result >= 0 {
            self.opened_ids.push(id.map(<[u8]>::to_vec));
        }
        self.apply_device_change("get_device");
        result
    }

    fn activate_client(&mut self, monitor: Self::Monitor) -> i32 {
        self.trace.push("activate");
        self.trace.push("release_device");
        if self.activate >= 0 {
            self.monitor_mut(monitor).client = true;
        }
        self.apply_device_change("activate");
        self.activate
    }

    fn get_mix_format(&mut self, _monitor: Self::Monitor) -> i32 {
        self.trace.push("get_mix_format");
        self.apply_device_change("get_mix_format");
        self.mix_format_hr
    }

    fn initialize_stream(&mut self, monitor: Self::Monitor) -> bool {
        self.trace.push("initialize_stream");
        let retrying = self.monitor(monitor).retry.wait_ns != 0;
        match &mut self.endpoint {
            Some(endpoint) => {
                endpoint.probe.retrying = retrying;
                endpoint.initialize()
            }
            None => self.initialize_stream,
        }
    }

    fn output_info(&mut self) -> OutputInfo {
        self.trace.push("output_info");
        self.output_info
    }

    fn mix_format(&mut self) -> MixFormat {
        self.mix_format
    }

    fn create_resampler(
        &mut self,
        monitor: Self::Monitor,
        to: ResampleFormat,
        from: ResampleFormat,
    ) -> bool {
        self.trace.push("resampler_create");
        assert!(!to.planar, "the device side is AUDIO_FORMAT_FLOAT");
        assert!(from.planar, "the source side is AUDIO_FORMAT_FLOAT_PLANAR");
        // `to` is the device's own format: `wfex->nSamplesPerSec` and the
        // layout audio_monitor_speaker_layout() makes of the mix format.
        assert_eq!(to.sample_rate, self.mix_format.sample_rate);
        assert_eq!(
            to.speakers,
            speaker_layout(self.mix_format.channel_mask, self.mix_format.channels)
        );
        // `from` is audio_output_get_info()'s format.
        assert_eq!(from.sample_rate, self.output_info.sample_rate);
        assert_eq!(from.speakers, self.output_info.speakers);
        if self.resampler {
            self.monitor_mut(monitor).resampler = true;
        }
        self.resampler
    }

    fn destroy_resampler(&mut self, monitor: Self::Monitor) {
        self.trace.push("resampler_destroy");
        self.monitor_mut(monitor).resampler = false;
    }

    fn buffer_size(&mut self, _monitor: Self::Monitor) -> i32 {
        self.trace.push("buffer_size");
        self.buffer_size
    }

    fn get_render_client(&mut self, monitor: Self::Monitor) -> i32 {
        self.trace.push("get_render_client");
        if self.render_client >= 0 {
            self.monitor_mut(monitor).render = true;
        }
        self.render_client
    }

    fn start_client(&mut self, _monitor: Self::Monitor) -> i32 {
        self.trace.push("start");
        self.apply_device_change("start");
        self.start
    }

    fn has_client(&mut self, monitor: Self::Monitor) -> bool {
        self.monitor(monitor).client
    }

    fn stop_client(&mut self, _monitor: Self::Monitor) {
        self.trace.push("stop");
    }

    fn release_client(&mut self, monitor: Self::Monitor) {
        // `safe_release(monitor->client)`: a NULL client releases nothing.
        if self.monitor(monitor).client {
            self.trace.push("release_client");
            self.monitor_mut(monitor).client = false;
        }
    }

    fn has_render(&mut self, monitor: Self::Monitor) -> bool {
        self.monitor(monitor).render
    }

    fn release_render(&mut self, monitor: Self::Monitor) {
        if self.monitor(monitor).render {
            self.trace.push("release_render");
            self.monitor_mut(monitor).render = false;
        }
    }

    fn finish_wasapi_init(&mut self) {
        self.trace.push("finish_init");
    }

    fn deque_clear(&mut self, monitor: Self::Monitor) {
        self.trace.push("deque_free");
        self.monitor_mut(monitor).delay_buffer.clear();
    }

    fn free_buffer(&mut self, monitor: Self::Monitor) {
        self.trace.push("buffer_free");
        self.monitor_mut(monitor).buf.clear();
    }
}

/// The playback half's host: the same monitor and source, plus the call's own
/// locals and the knobs the C's COM calls and resampler take. The lifecycle
/// steps it does not own it hands to the `wasapi_monitor` core over the same
/// fake, so a playback call that loses the stream frees it exactly as
/// `audio_monitor_free_for_reconnect()` does.
impl wasapi_playback::Host for Fake {
    type Monitor = MonitorId;
    type Source = SourceId;
    type Playback = PlaybackId;

    fn create_playback(&mut self, monitor: Self::Monitor) -> Self::Playback {
        let id = self.next_playback;
        self.next_playback += 1;
        self.playbacks.insert(
            id,
            FakePlayback {
                monitor,
                resample_frames: 0,
                ts_offset: 0,
                pad: 0,
                resample: Vec::new(),
                output: Vec::new(),
            },
        );
        id
    }

    fn destroy_playback(&mut self, playback: Self::Playback) {
        // The C's `wasapi_playback_destroy(NULL)` is a no-op; the core only
        // destroys what it created, so a missing id means it did not.
        assert!(
            self.playbacks.remove(&playback).is_some(),
            "a live playback"
        );
    }

    fn try_lock(&mut self, monitor: Self::Monitor) -> bool {
        if self.playback_try_lock {
            let m = self.monitor_mut(monitor);
            m.locked = true;
            m.playback_lock_held = true;
            true
        } else {
            false
        }
    }

    fn unlock(&mut self, monitor: Self::Monitor) {
        let m = self.monitor_mut(monitor);
        m.locked = false;
        m.playback_lock_held = false;
    }

    fn activate_refs(&mut self, source: Self::Source) -> i64 {
        Fake::source(self, source).activate_refs
    }

    fn user_volume(&mut self, source: Self::Source) -> f32 {
        Fake::source(self, source).user_volume
    }

    fn has_client(&mut self, monitor: Self::Monitor) -> bool {
        self.monitor(monitor).client
    }

    fn monitoring_device_id(&mut self, monitor: Self::Monitor) -> Option<Vec<u8>> {
        if let Some(hook) = self.playback_snapshot.take() {
            match hook {
                PlaybackSnapshot::Reset { device_id } => {
                    let m = self.monitor_mut(monitor);
                    m.playback_epoch = m.playback_epoch.wrapping_add(1);
                    self.device_id = Some(device_id);
                }
                PlaybackSnapshot::ClientAppears => {
                    let m = self.monitor_mut(monitor);
                    m.client = true;
                    m.render = true;
                    m.resampler = true;
                    m.sample_rate = 48_000;
                    m.channels = 2;
                }
                PlaybackSnapshot::Ignored => self.monitor_mut(monitor).ignore = true,
                PlaybackSnapshot::LockLost => self.playback_try_lock = false,
            }
        }
        wasapi_monitor::Host::monitoring_device_id(self)
    }

    fn is_ignored(&mut self, monitor: Self::Monitor) -> bool {
        self.monitor(monitor).ignore
    }

    fn playback_epoch(&mut self, monitor: Self::Monitor) -> u64 {
        self.monitor(monitor).playback_epoch
    }

    fn init_wasapi_with_id(&mut self, monitor: Self::Monitor, id: Option<&[u8]>) -> bool {
        wasapi_monitor::init_wasapi_with_id(self, monitor, id)
    }

    fn free_for_reconnect(&mut self, monitor: Self::Monitor) {
        wasapi_monitor::free_for_reconnect(self, monitor);
    }

    fn resample(&mut self, playback: Self::Playback, audio: Audio<'_>) -> bool {
        // The fake's resampler never reads the packet: it hands back the ramp
        // and the offset the scenario asked for.
        let _ = audio;
        self.trace.push("resample");
        if !self.playback_resample {
            return false;
        }

        let frames = self.playback_resample_frames;
        let ts_offset = self.playback_ts_offset;
        let samples = self.playback_ramp(playback, frames);
        let locals = self.playback_mut(playback);
        locals.resample_frames = frames;
        locals.ts_offset = ts_offset;
        locals.resample = samples;
        true
    }

    fn audio_ts(&mut self, playback: Self::Playback, audio: Audio<'_>) -> u64 {
        audio
            .timestamp
            .wrapping_sub(self.playback(playback).ts_offset)
    }

    fn get_current_padding(&mut self, playback: Self::Playback) -> i32 {
        self.trace.push("get_current_padding");
        let hr = self.playback_padding;
        let pad = self.playback_padding_value;
        self.playback_mut(playback).pad = pad;
        hr
    }

    fn pad(&mut self, playback: Self::Playback) -> u32 {
        self.playback(playback).pad
    }

    fn source_has_video(&mut self, monitor: Self::Monitor) -> bool {
        self.monitor(monitor).source_has_video
    }

    fn decoupled(&mut self, source: Self::Source) -> bool {
        let source = Fake::source(self, source);
        source.async_unbuffered && source.async_decoupled
    }

    fn get_buffer(&mut self, playback: Self::Playback) -> i32 {
        self.trace.push("get_buffer");
        let locals = self.playback(playback);
        let full = self
            .endpoint
            .as_ref()
            .is_some_and(|e| locals.resample_frames > e.buffer_frames.saturating_sub(locals.pad));
        let hr = if full {
            AUDCLNT_E_BUFFER_TOO_LARGE
        } else {
            self.playback_get_buffer
        };
        if hr >= 0 {
            let samples = self.playback_samples(playback);
            self.playback_mut(playback).output = vec![0.0; samples];
        }
        hr
    }

    fn apply_volume(&mut self, playback: Self::Playback, volume: f32) {
        for sample in &mut self.playback_mut(playback).resample {
            *sample *= volume;
        }
    }

    fn copy_to_output(&mut self, playback: Self::Playback) {
        let locals = self.playback_mut(playback);
        assert_eq!(
            locals.output.len(),
            locals.resample.len(),
            "the render buffer"
        );
        locals.output.copy_from_slice(&locals.resample);
    }

    fn release_buffer(&mut self, playback: Self::Playback) -> i32 {
        self.trace.push("release_buffer");
        let locals = self.playback(playback);
        let checksum = locals.output.iter().map(|sample| f64::from(*sample)).sum();
        self.playback_output_frames = locals.resample_frames;
        self.playback_output_checksum = checksum;
        self.playback_release_buffer
    }

    fn stream_lost(&mut self, monitor: Self::Monitor) -> bool {
        self.monitor(monitor).stream_lost
    }

    fn set_stream_lost(&mut self, monitor: Self::Monitor, lost: bool) {
        self.monitor_mut(monitor).stream_lost = lost;
    }

    fn log_stream_lost(&mut self, _monitor: Self::Monitor, call: StreamCall, hr: i32) {
        self.trace.push("log");
        self.playback_logs.push((call, hr));
    }

    fn log_plays_again(&mut self, _monitor: Self::Monitor) {
        self.trace.push("log");
        self.plays_again_logs += 1;
    }

    fn retry(&mut self, monitor: Self::Monitor) -> Retry {
        self.monitor(monitor).retry
    }

    fn set_retry(&mut self, monitor: Self::Monitor, retry: Retry) {
        self.monitor_mut(monitor).retry = retry;
    }

    fn last_frame_ts(&mut self, monitor: Self::Monitor) -> u64 {
        let source = self
            .monitor(monitor)
            .source
            .expect("a monitor with a source");
        Fake::source(self, source).last_frame_ts
    }

    fn now_ns(&mut self) -> u64 {
        self.trace.push("now_ns");
        self.playback_now_ns
    }

    fn stale(&mut self, monitor: Self::Monitor, cur_time: u64) -> bool {
        let monitor = self.monitor_mut(monitor);
        monitor_delay::stale(&mut monitor.last_recv_time, cur_time)
    }

    fn deque_clear(&mut self, monitor: Self::Monitor) {
        self.trace.push("deque_free");
        self.monitor_mut(monitor).delay_buffer.clear();
    }

    fn sync_offset(&mut self, monitor: Self::Monitor) -> i64 {
        self.trace.push("sync_offset");
        let source = self
            .monitor(monitor)
            .source
            .expect("a monitor with a source");
        Fake::source(self, source).sync_offset
    }

    fn push_packet(&mut self, playback: Self::Playback, ts: u64) {
        let locals = self.playback(playback);
        let packet = Packet {
            ts,
            frames: locals.resample_frames,
            samples: locals.resample.clone(),
        };
        self.monitor_mut(locals.monitor)
            .delay_buffer
            .push_back(packet);
    }

    fn track_video_ts(&mut self, playback: Self::Playback, last_frame_ts: u64) {
        let monitor = self.playback(playback).monitor;
        let frames = u64::from(self.playback(playback).resample_frames);
        let sample_rate = u64::from(self.monitor(monitor).sample_rate);
        let packet_ns = mul_div64(frames, 1_000_000_000, sample_rate);
        let monitor = self.monitor_mut(monitor);
        monitor_delay::track_video_ts(
            &mut monitor.prev_video_ts,
            &mut monitor.time_since_prev,
            last_frame_ts,
            packet_ns,
        );
    }

    fn queue_size(&mut self, monitor: Self::Monitor) -> usize {
        self.monitor(monitor)
            .delay_buffer
            .iter()
            .map(Packet::size)
            .sum()
    }

    fn peek_ts(&mut self, monitor: Self::Monitor) -> u64 {
        self.monitor(monitor)
            .delay_buffer
            .front()
            .map_or(0, |packet| packet.ts)
    }

    fn pad_ns(&mut self, monitor: Self::Monitor, pad: u32) -> u64 {
        let sample_rate = u64::from(self.monitor(monitor).sample_rate);
        mul_div64(u64::from(pad), 1_000_000_000, sample_rate)
    }

    fn time_since_prev(&mut self, monitor: Self::Monitor) -> u64 {
        self.monitor(monitor).time_since_prev
    }

    fn pop_packet(&mut self, playback: Self::Playback) {
        let monitor = self.playback(playback).monitor;
        let packet = self
            .monitor_mut(monitor)
            .delay_buffer
            .pop_front()
            .expect("a queued packet");
        let samples = packet.samples;
        // `size = frames * channels * sizeof(float); da_resize(monitor->buf,
        // size);` passes that byte count as an element count, so the C's
        // `buf.num` is the bytes, not the floats.
        let bytes = samples.len() * size_of::<f32>();
        self.monitor_mut(monitor).buf = vec![0.0; bytes];
        let locals = self.playback_mut(playback);
        locals.resample_frames = packet.frames;
        locals.resample = samples;
    }
}

impl Fake {
    /// The floats the fake resampler produces for a call of `frames` frames:
    /// `(i+1)` for each, as `audio_resampler_resample()`'s fake does.
    #[must_use]
    pub fn playback_ramp(&self, playback: PlaybackId, frames: u32) -> Vec<f32> {
        let channels = self.monitor(self.playback(playback).monitor).channels;
        let samples = frames as usize * channels as usize;
        (1..=samples).map(|sample| sample as f32).collect()
    }
}
