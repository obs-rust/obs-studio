//! The fake host the `wasapi_monitor` Tier 1 and Tier 3 tests drive: every
//! method of [`Host`] is a field or a recording double, so a test can see the
//! order the core asks for the C's steps in ([`Fake::trace`]), the logs it
//! emits ([`Fake::logs`]) and the state it leaves in the monitor
//! ([`Fake::monitors`]).
//!
//! A monitor is an entry in [`Fake::monitors`] and a source one in
//! [`Fake::sources`]: the C's pointers, without the pointers.
//!
//! The trace names are the vocabulary the C oracle
//! (`rust/obs-c-oracle/oracle/wasapi_output_windows.c`) records too, so the
//! parity test compares the two traces as they are. Only calls go into it: the
//! C cannot record a field write, a lock, an allocation or an inline deque
//! call, so neither side records those — they are compared as state.

use std::collections::BTreeMap;

use obs_audio_monitoring::speaker_layout::speaker_layout;
use obs_audio_monitoring::wasapi_monitor::{Host, Log, MixFormat, OutputInfo, ResampleFormat};

/// An entry in [`Fake::monitors`]: a `struct audio_monitor *`.
pub type MonitorId = usize;
/// An entry in [`Fake::sources`]: an `obs_source_t *`.
pub type SourceId = usize;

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
}

impl Default for Source {
    fn default() -> Self {
        Self {
            name: String::from("source"),
            output_flags: 0,
            settings_device_id: None,
            callback: false,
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
    /// Whether the playback lock is held.
    pub locked: bool,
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
    /// `initialize_stream()`, the C's `IAudioClient3` block: whether it
    /// initialised the stream.
    pub initialize_stream: bool,
    /// `audio_resampler_create()` gave a resampler.
    pub resampler: bool,
    /// `GetBufferSize()`.
    pub buffer_size: i32,
    /// `GetService(&IID_IAudioRenderClient, ...)`.
    pub render_client: i32,
    /// `Start()`.
    pub start: i32,
    next_monitor: MonitorId,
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
            resampler: true,
            buffer_size: 0,
            render_client: 0,
            start: 0,
            next_monitor: 1,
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

    /// How many times the core made this call.
    #[must_use]
    pub fn count(&self, event: &str) -> usize {
        self.trace.iter().filter(|e| **e == event).count()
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
    }

    /// The trace from `event` on, so a test can compare one step's order.
    #[must_use]
    pub fn trace_from(&self, event: &str) -> &[&'static str] {
        match self.position(event) {
            Some(index) => &self.trace[index..],
            None => &[],
        }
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

    fn register_monitor(&mut self, monitor: Self::Monitor) {
        self.registered.push(monitor);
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

    fn self_monitor_matches(&mut self, source: Self::Source) -> bool {
        self.trace.push("self_monitor_matches");
        Fake::source(self, source).settings_device_id == self.device_id
    }

    fn add_capture_callback(&mut self, monitor: Self::Monitor) {
        self.trace.push("add_callback");
        if let Some(source) = self.monitor(monitor).source {
            self.source_mut(source).callback = true;
        }
    }

    fn remove_capture_callback(&mut self, monitor: Self::Monitor) {
        self.trace.push("remove_callback");
        if let Some(source) = self.monitor(monitor).source {
            self.source_mut(source).callback = false;
        }
    }

    fn has_device_id(&mut self) -> bool {
        self.device_id.is_some()
    }

    fn device_is_default(&mut self) -> bool {
        self.device_id.is_some_and(|id| id == &b"default"[..])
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

    fn create_enumerator(&mut self) -> i32 {
        self.trace.push("create_enumerator");
        self.enumerator
    }

    fn get_default_endpoint(&mut self) -> i32 {
        self.trace.push("get_default_endpoint");
        self.default_endpoint
    }

    fn get_device(&mut self) -> i32 {
        self.trace.push("get_device");
        self.device
    }

    fn activate_client(&mut self, monitor: Self::Monitor) -> i32 {
        self.trace.push("activate");
        self.trace.push("release_device");
        if self.activate >= 0 {
            self.monitor_mut(monitor).client = true;
        }
        self.activate
    }

    fn get_mix_format(&mut self, _monitor: Self::Monitor) -> i32 {
        self.trace.push("get_mix_format");
        self.mix_format_hr
    }

    fn initialize_stream(&mut self, _monitor: Self::Monitor) -> bool {
        self.trace.push("initialize_stream");
        self.initialize_stream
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

    fn deque_clear(&mut self, _monitor: Self::Monitor) {
        self.trace.push("deque_free");
    }

    fn free_buffer(&mut self, _monitor: Self::Monitor) {
        self.trace.push("buffer_free");
    }
}
