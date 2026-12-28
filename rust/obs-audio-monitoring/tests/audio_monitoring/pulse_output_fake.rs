//! Test-only host for `obs_audio_monitoring::pulse_output`.
//!
//! It holds the C monitor fields in plain Rust maps and records every step in
//! order. The decisions delegate to the existing pure helpers, so a Tier 1
//! test exercises the safe core's control flow rather than a second model of
//! the rules.

use std::collections::HashMap;

use obs_audio_monitoring::pulse_format::{self, DropSplit, SAMPLE_INVALID};
use obs_audio_monitoring::pulse_monitor::{self, SinkResult};
use obs_audio_monitoring::pulse_output::{Audio, Host, Timing};
use obs_audio_monitoring::pulse_stream_flags;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct M(pub u32);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct S(pub u32);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings(pub u32);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Playback(pub u32);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Write(pub u32);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Event(pub u32);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Queue(pub u32);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Info(pub u32);

#[derive(Clone)]
pub struct Monitor {
    pub source: Option<S>,
    pub stream: bool,
    pub device: Option<Vec<u8>>,
    pub attr_tlength: u32,
    pub bytes_per_frame: u64,
    pub samples_per_sec: u64,
    pub format: i32,
    pub packets: u64,
    pub frames: u64,
    pub queued_size: usize,
    pub rewind: usize,
    pub sink_idx: u32,
    pub channels: u8,
    pub ignore: bool,
    pub fallback: bool,
    pub opening: u64,
    pub timing: Option<Timing>,
}

impl Default for Monitor {
    fn default() -> Self {
        Self {
            source: None,
            stream: false,
            device: None,
            attr_tlength: 0,
            bytes_per_frame: 0,
            samples_per_sec: 0,
            format: 0,
            packets: 0,
            frames: 0,
            queued_size: 0,
            rewind: 0,
            sink_idx: 0,
            channels: 2,
            ignore: false,
            fallback: false,
            opening: 0,
            timing: None,
        }
    }
}

#[derive(Clone, Default)]
pub struct InfoData {
    pub name: Option<Vec<u8>>,
    pub version: Option<Vec<u8>>,
    pub format: i32,
    pub rate: u32,
    pub channels: u8,
    pub index: u32,
}

#[derive(Clone, Default)]
pub struct SourceData {
    pub output_flags: u32,
    pub activate_refs: i64,
    pub user_volume: f32,
    pub settings: Option<Settings>,
}

pub struct Fake {
    pub trace: Vec<String>,
    pub logs: Vec<String>,
    pub monitors: Vec<Monitor>,
    pub sources: HashMap<u32, SourceData>,
    pub settings: HashMap<u32, Vec<u8>>,
    pub playback: HashMap<u32, M>,
    pub writes: HashMap<u32, (M, usize)>,
    pub events: HashMap<u32, (u32, u32)>,
    pub infos: HashMap<u32, InfoData>,
    pub registered: Vec<M>,
    pub queue: Option<Queue>,
    pub server_lost: bool,
    pub delay: u32,
    pub context_locked: bool,
    pub playback_locked: bool,
    pub sink_locked: bool,
    pub monitors_locked: bool,
    pub monitors_lock_depth: u32,
    pub monitors_max_lock_depth: u32,
    pub next: u32,
    pub now: u64,

    // knobs
    pub monitoring_id: Option<Vec<u8>>,
    pub monitoring_snapshots: u32,
    pub device_current_checks: u32,
    pub registration_checks: u32,
    pub registration_rejections: u32,
    pub default_device: Option<Vec<u8>>,
    pub server_ok: bool,
    pub sink_ok: bool,
    /// What `find_sink()` answers, and the name it was asked for.
    pub found_sink: Option<u32>,
    pub looked_up: Option<Vec<u8>>,
    /// What another thread does to the new monitor during that lookup.
    pub during_find_sink: Option<fn(&mut Fake, M)>,
    /// What another thread does to the first listed monitor during the next
    /// sink info request, and whether each request held the monitors' lock.
    pub during_sink_info: Option<fn(&mut Fake, M)>,
    pub sink_info_locked: Vec<bool>,
    /// The monitors `reset()` noted, and whether each note held the lock.
    pub noted_resets: Vec<(M, u64, S)>,
    pub note_locked: Vec<bool>,
    /// Runs after each duplicate, before a created monitor is registered.
    pub during_duplicate: Option<fn(&mut Fake)>,
    /// Runs before each playback connection opens.
    pub during_connect: Option<fn(&mut Fake)>,
    pub openings: u64,
    pub new_monitor_format: i32,
    pub sink_named: bool,
    pub create_resampler: bool,
    pub create_stream: bool,
    pub connect: i32,
    pub sample_spec_valid: bool,
    pub stream_corked: bool,
    /// Monitors whose stream is not ready yet, and those whose stream failed.
    pub stream_connecting: Vec<M>,
    pub stream_failed: Vec<M>,
    pub stream_lost_retry: u64,
    pub grow: bool,
    pub uncork: bool,
    pub write_more: bool,
    pub write_short: bool,
    pub begin_write: bool,
    pub needs_volume: bool,
    pub playback_idle: bool,
    pub resample: bool,
    pub context_good: bool,
    pub context_state_good: bool,
    pub stream_state: Option<u32>,
    pub reset_on_sink_event: bool,
    pub event_queued: bool,
    pub has_queue: bool,
    /// Another thread destroys the last registered monitor, and with it the
    /// queue, after a new monitor opened and before it is registered.
    pub last_one_leaves_before_register: bool,
    pub sink_format_override: Option<i32>,
    pub sink_channels_override: Option<u8>,
    pub sink_result_override: Option<i32>,
    /// Format the sink info gives on the fallback lookup.
    pub fallback_format: Option<i32>,
}

impl Default for Fake {
    fn default() -> Self {
        Self::new()
    }
}

impl Fake {
    pub fn new() -> Self {
        Self {
            trace: Vec::new(),
            logs: Vec::new(),
            monitors: Vec::new(),
            sources: HashMap::new(),
            settings: HashMap::new(),
            playback: HashMap::new(),
            writes: HashMap::new(),
            events: HashMap::new(),
            infos: HashMap::new(),
            registered: Vec::new(),
            queue: None,
            server_lost: false,
            delay: 250,
            context_locked: false,
            playback_locked: false,
            sink_locked: false,
            monitors_locked: false,
            monitors_lock_depth: 0,
            monitors_max_lock_depth: 0,
            next: 1,
            now: 1_000_000_000,
            monitoring_id: Some(b"dev".to_vec()),
            monitoring_snapshots: 0,
            device_current_checks: 0,
            registration_checks: 0,
            registration_rejections: 0,
            new_monitor_format: 0,
            default_device: Some(b"dev".to_vec()),
            server_ok: true,
            sink_ok: true,
            found_sink: None,
            looked_up: None,
            during_find_sink: None,
            during_sink_info: None,
            sink_info_locked: Vec::new(),
            noted_resets: Vec::new(),
            note_locked: Vec::new(),
            during_duplicate: None,
            during_connect: None,
            openings: 0,
            sink_named: true,
            create_resampler: true,
            create_stream: true,
            connect: 0,
            sample_spec_valid: true,
            stream_corked: false,
            stream_connecting: Vec::new(),
            stream_failed: Vec::new(),
            stream_lost_retry: 0,
            grow: false,
            uncork: false,
            write_more: false,
            write_short: false,
            begin_write: true,
            needs_volume: true,
            playback_idle: false,
            resample: true,
            context_good: true,
            context_state_good: true,
            stream_state: Some(1),
            reset_on_sink_event: false,
            event_queued: false,
            has_queue: true,
            last_one_leaves_before_register: false,
            sink_format_override: None,
            sink_channels_override: None,
            sink_result_override: None,
            fallback_format: None,
        }
    }

    pub fn step(&mut self, name: &str) {
        self.trace.push(name.to_string());
    }

    pub fn add_monitor(&mut self, monitor: Monitor) -> M {
        let index = self.monitors.len() as u32;
        self.monitors.push(monitor);
        M(index)
    }

    pub fn add_source(&mut self, data: SourceData) -> S {
        let id = self.next;
        self.next += 1;
        self.sources.insert(id, data);
        S(id)
    }

    pub fn add_settings(&mut self, device_id: &[u8]) -> Settings {
        let id = self.next;
        self.next += 1;
        self.settings.insert(id, device_id.to_vec());
        Settings(id)
    }

    pub fn add_info(&mut self, data: InfoData) -> Info {
        let id = self.next;
        self.next += 1;
        self.infos.insert(id, data);
        Info(id)
    }

    pub fn m(&self, handle: M) -> &Monitor {
        &self.monitors[handle.0 as usize]
    }

    pub fn mm(&mut self, handle: M) -> &mut Monitor {
        &mut self.monitors[handle.0 as usize]
    }
}

impl Host for Fake {
    type Monitor = M;
    type Source = S;
    type Settings = Settings;
    type Playback = Playback;
    type Write = Write;
    type Event = Event;
    type Queue = Queue;
    type Info = Info;

    fn new_monitor(&mut self) -> M {
        self.step("new_monitor");
        self.openings += 1;
        let format = self.new_monitor_format;
        self.add_monitor(Monitor {
            opening: self.openings,
            format,
            ..Monitor::default()
        })
    }

    fn duplicate_monitor(&mut self, monitor: M) -> M {
        self.step("duplicate_monitor");
        if self.last_one_leaves_before_register {
            self.queue = None;
        }
        if let Some(during) = self.during_duplicate {
            during(self);
        }
        let copy = self.monitors[monitor.0 as usize].clone();
        self.add_monitor(copy)
    }

    fn install_monitor(&mut self, monitor: M, new_monitor: M) {
        self.step("install_monitor");
        self.monitors[monitor.0 as usize] = self.monitors[new_monitor.0 as usize].clone();
        self.stream_failed.retain(|m| *m != monitor);
    }

    fn release_monitor(&mut self, _monitor: M) {
        self.step("release_monitor");
    }

    fn mark_ignored(&mut self, monitor: M, source: Option<S>) {
        self.step("mark_ignored");
        self.monitors[monitor.0 as usize] = Monitor {
            source,
            ignore: true,
            ..Monitor::default()
        };
    }

    fn source(&mut self, monitor: M) -> Option<S> {
        self.m(monitor).source
    }

    fn set_source(&mut self, monitor: M, source: S) {
        self.mm(monitor).source = Some(source);
    }

    fn has_stream(&mut self, monitor: M) -> bool {
        self.m(monitor).stream
    }

    fn set_stream_none(&mut self, monitor: M) {
        self.mm(monitor).stream = false;
    }

    fn device(&mut self, monitor: M) -> Option<Vec<u8>> {
        self.m(monitor).device.clone()
    }

    fn set_device(&mut self, monitor: M, id: &[u8]) {
        self.mm(monitor).device = Some(id.to_vec());
    }

    fn free_device(&mut self, monitor: M) {
        self.step("free_device");
        self.mm(monitor).device = None;
    }

    fn set_default_device(&mut self, monitor: M) {
        self.step("set_default_device");
        self.mm(monitor).device = self.default_device.clone();
    }

    fn attr_tlength(&mut self, monitor: M) -> u32 {
        self.m(monitor).attr_tlength
    }

    fn grow_buffer_attr(&mut self, monitor: M) {
        self.step("grow_buffer_attr");
        let queued = self.m(monitor).queued_size;
        self.mm(monitor).attr_tlength = pulse_monitor::grown_tlength(queued);
    }

    fn set_buffer_attr(&mut self, _monitor: M) {
        self.step("set_buffer_attr");
    }

    fn bytes_per_frame(&mut self, monitor: M) -> u64 {
        self.m(monitor).bytes_per_frame
    }

    fn samples_per_sec(&mut self, monitor: M) -> u64 {
        self.m(monitor).samples_per_sec
    }

    fn format(&mut self, monitor: M) -> i32 {
        self.m(monitor).format
    }

    fn set_format(&mut self, monitor: M, format: i32) {
        self.mm(monitor).format = format;
    }

    fn set_sink_fields(&mut self, monitor: M, sink_idx: u32, rate: u32, channels: u8) {
        let fields = &mut self.mm(monitor);
        fields.sink_idx = sink_idx;
        fields.samples_per_sec = u64::from(rate);
        fields.channels = channels;
    }

    fn set_speakers(&mut self, _monitor: M) {
        self.step("set_speakers");
    }
    fn set_frame_size(&mut self, monitor: M) {
        self.step("set_frame_size");
        let sample_size = pulse_format::sample_size(self.m(monitor).format).unwrap_or(2) as u64;
        let channels = u64::from(self.m(monitor).channels);
        self.mm(monitor).bytes_per_frame = channels * sample_size;
    }

    fn packets(&mut self, monitor: M) -> u64 {
        self.m(monitor).packets
    }

    fn frames(&mut self, monitor: M) -> u64 {
        self.m(monitor).frames
    }

    fn count_packet(&mut self, monitor: M, frames: u32) {
        let m = self.mm(monitor);
        m.packets += 1;
        m.frames += u64::from(frames);
    }

    fn clear_counts(&mut self, monitor: M) {
        let m = self.mm(monitor);
        m.packets = 0;
        m.frames = 0;
    }

    fn queued_size(&mut self, monitor: M) -> usize {
        self.m(monitor).queued_size
    }

    fn add_rewind(&mut self, monitor: M, rewind: usize) {
        self.mm(monitor).rewind += rewind;
    }

    fn sink_idx(&mut self, monitor: M) -> u32 {
        self.m(monitor).sink_idx
    }

    fn ignore(&mut self, monitor: M) -> bool {
        self.m(monitor).ignore
    }

    fn set_ignore(&mut self, monitor: M, ignore: bool) {
        self.mm(monitor).ignore = ignore;
    }

    fn opening(&mut self, monitor: M) -> u64 {
        self.m(monitor).opening
    }

    fn renumber(&mut self, monitor: M) {
        self.step("renumber");
        self.openings += 1;
        let opening = self.openings;
        self.mm(monitor).opening = opening;
    }

    fn fallback(&mut self, monitor: M) -> bool {
        self.m(monitor).fallback
    }

    fn set_fallback(&mut self, monitor: M, fallback: bool) {
        self.mm(monitor).fallback = fallback;
    }

    fn timing(&mut self, monitor: M) -> Option<Timing> {
        self.m(monitor).timing
    }

    fn queued_bytes(
        &mut self,
        write_index: i64,
        read_index: i64,
        played_usec: u64,
        bps: u64,
        unwritten: usize,
    ) -> u64 {
        pulse_format::queued_bytes(write_index, read_index, played_usec, bps, unwritten)
    }

    fn drop_split(&mut self, excess: u64, bps: u64, bpf: u64, unwritten: usize) -> DropSplit {
        pulse_format::drop_split(excess, bps, bpf as usize, unwritten)
    }

    fn backlog_excess(&mut self, _monitor: M, _now: u64, queued: u64, target: u64) -> u64 {
        // A stall that has been observed for 1s: drop whatever exceeds target.
        queued.saturating_sub(target)
    }

    fn now_ns(&mut self) -> u64 {
        self.now
    }

    fn mul_div(&mut self, num: u64, mul: u64, div: u64) -> u64 {
        num.wrapping_mul(mul).checked_div(div).unwrap_or(0)
    }

    fn grow(&mut self, queued: usize, tlength: u32) -> bool {
        self.grow && pulse_monitor::grow(queued, tlength)
    }
    fn uncork(&mut self, queued: usize, tlength: u32) -> bool {
        self.uncork && pulse_monitor::uncork(queued, tlength)
    }
    fn write_more(&mut self, queued: usize) -> bool {
        self.write_more && pulse_monitor::write_more(queued)
    }
    fn write_short(&mut self, asked: usize, queued: usize) -> bool {
        self.write_short || pulse_monitor::write_short(asked, queued)
    }
    fn playback_idle(&mut self, activate_refs: i64) -> bool {
        self.playback_idle || pulse_monitor::playback_idle(activate_refs)
    }
    fn playback_bytes(&mut self, bytes_per_frame: u64, frames: u32) -> usize {
        pulse_monitor::playback_bytes(bytes_per_frame, frames, true)
    }
    fn needs_volume(&mut self, volume: f32) -> bool {
        self.needs_volume && pulse_monitor::needs_volume(volume)
    }
    fn sink_result(&mut self, eol: i32) -> SinkResult {
        self.sink_result_override
            .map(|v| match v {
                0 => SinkResult::Info,
                1 => SinkResult::End,
                _ => SinkResult::Error,
            })
            .unwrap_or_else(|| pulse_monitor::sink_result(eol))
    }
    fn has_device(&mut self, id: Option<&[u8]>) -> bool {
        pulse_monitor::has_device(id)
    }
    fn self_monitor_check(&mut self, output_flags: u32) -> bool {
        pulse_monitor::self_monitor_check(output_flags)
    }
    fn is_default(&mut self, id: Option<&[u8]>) -> bool {
        id.is_some_and(pulse_monitor::is_default)
    }
    fn fallback_sink(&mut self, format: i32, id: Option<&[u8]>) -> bool {
        id.is_some_and(|id| pulse_monitor::fallback(format, id))
    }
    fn sink_named(&mut self, _device: Option<&[u8]>) -> bool {
        self.sink_named
    }
    fn format_invalid(&mut self, format: i32) -> bool {
        pulse_monitor::format_invalid(format)
    }
    fn event_queued(&mut self, event: u32) -> bool {
        self.event_queued || pulse_monitor::event_queued(event)
    }
    fn context_state_good(&mut self, state: u32) -> bool {
        self.context_state_good && pulse_monitor::context_good(state)
    }
    fn last_monitor(&mut self, count: usize) -> bool {
        pulse_monitor::last(count)
    }
    fn reset_on_sink_event(
        &mut self,
        event: u32,
        event_idx: u32,
        sink_idx: u32,
        fallback: bool,
    ) -> bool {
        self.reset_on_sink_event
            && pulse_stream_flags::reset_on_sink_event(event, event_idx, sink_idx, fallback)
    }
    fn sink_format(&mut self, format: i32) -> i32 {
        self.sink_format_override
            .unwrap_or_else(|| pulse_format::sink_format(format))
    }
    fn sink_channels(&mut self, channels: u8) -> u8 {
        self.sink_channels_override
            .unwrap_or_else(|| pulse_format::sink_channels(channels))
    }

    fn stream_is_corked(&mut self, monitor: M) -> i32 {
        if self.stream_connecting.contains(&monitor) || self.stream_failed.contains(&monitor) {
            return -15; // -PA_ERR_BADSTATE
        }
        i32::from(self.stream_corked)
    }
    fn stream_failed(&mut self, monitor: M) -> bool {
        assert!(self.context_locked, "the stream state needs the lock");
        self.stream_failed.contains(&monitor)
    }
    fn stream_cork(&mut self, _monitor: M, cork: bool) {
        self.stream_corked = cork;
        self.step("stream_cork");
    }
    fn begin_write(&mut self, monitor: M, queued: usize) -> Option<Write> {
        if !self.begin_write {
            return None;
        }
        let id = self.next;
        self.next += 1;
        self.writes.insert(id, (monitor, queued));
        Some(Write(id))
    }
    fn write_bytes(&mut self, write: Write) -> usize {
        self.writes.get(&write.0).map_or(0, |(_, queued)| *queued)
    }
    fn cancel_write(&mut self, _write: Write) {
        self.step("cancel_write");
    }
    fn write_data(&mut self, write: Write, bytes: usize) {
        self.step("write_data");
        if let Some((monitor, _)) = self.writes.remove(&write.0) {
            let m = self.mm(monitor);
            m.queued_size = m.queued_size.saturating_sub(bytes);
        }
    }
    fn free_write(&mut self, _write: Write) {}
    fn deque_pop(&mut self, monitor: M, bytes: usize) {
        self.step("deque_pop");
        let m = self.mm(monitor);
        m.queued_size = m.queued_size.saturating_sub(bytes);
    }
    fn deque_free(&mut self, _monitor: M) {
        self.step("deque_free");
    }

    fn playback_create(&mut self, monitor: M) -> Playback {
        let id = self.next;
        self.next += 1;
        self.playback.insert(id, monitor);
        Playback(id)
    }
    fn playback_destroy(&mut self, playback: Playback) {
        self.playback.remove(&playback.0);
    }
    fn playback_lock(&mut self, _monitor: M) {
        self.playback_locked = true;
        self.step("playback_lock");
    }
    fn playback_try_lock(&mut self, _monitor: M) -> bool {
        if self.playback_locked {
            false
        } else {
            self.playback_locked = true;
            true
        }
    }
    fn playback_unlock(&mut self, _monitor: M) {
        self.playback_locked = false;
        self.step("playback_unlock");
    }
    fn activate_refs(&mut self, source: S) -> i64 {
        self.sources.get(&source.0).map_or(0, |s| s.activate_refs)
    }
    fn user_volume(&mut self, source: S) -> f32 {
        self.sources.get(&source.0).map_or(1.0, |s| s.user_volume)
    }
    fn resample(&mut self, _playback: Playback, audio: &Audio) -> bool {
        self.resample && audio.frames > 0
    }
    fn playback_frames(&mut self, _playback: Playback) -> u32 {
        self.resample as u32 * 10
    }
    fn playback_volume(&mut self, _playback: Playback, _volume: f32) {
        self.step("playback_volume");
    }
    fn playback_push(&mut self, playback: Playback, bytes: usize) {
        self.step("playback_push");
        if let Some(monitor) = self.playback.get(&playback.0).copied() {
            self.mm(monitor).queued_size += bytes;
        }
    }

    fn get_server_info(&mut self, _monitor: M) -> i32 {
        self.step("get_server_info");
        if self.server_ok { 0 } else { -1 }
    }
    fn get_sink_info(&mut self, monitor: M, _device: Option<&[u8]>) -> i32 {
        self.step("get_sink_info");
        self.sink_info_locked.push(self.monitors_locked);
        if let Some(meanwhile) = self.during_sink_info.take() {
            let monitor = *self.registered.first().expect("a listed monitor");
            meanwhile(self, monitor);
        }
        if !self.sink_ok {
            return -1;
        }
        if self.m(monitor).fallback {
            if let Some(format) = self.fallback_format {
                self.mm(monitor).format = format;
            }
        }
        0
    }
    fn find_sink(&mut self, device: Option<&[u8]>) -> Option<u32> {
        self.step("find_sink");
        // The server may not answer, and must not keep other monitors waiting.
        assert!(!self.monitors_locked);
        self.looked_up = device.map(<[u8]>::to_vec);
        if let Some(meanwhile) = self.during_find_sink.take() {
            let monitor = *self.registered.last().expect("a listed monitor");
            meanwhile(self, monitor);
        }
        self.found_sink
    }
    fn server_name(&mut self, info: Info) -> Option<Vec<u8>> {
        self.infos.get(&info.0).and_then(|i| i.name.clone())
    }
    fn server_version(&mut self, info: Info) -> Option<Vec<u8>> {
        self.infos.get(&info.0).and_then(|i| i.version.clone())
    }
    fn sink_info_format(&mut self, info: Info) -> i32 {
        self.infos.get(&info.0).map_or(SAMPLE_INVALID, |i| i.format)
    }
    fn sink_info_rate(&mut self, info: Info) -> u32 {
        self.infos.get(&info.0).map_or(0, |i| i.rate)
    }
    fn sink_info_channels(&mut self, info: Info) -> u8 {
        self.infos.get(&info.0).map_or(0, |i| i.channels)
    }
    fn sink_info_index(&mut self, info: Info) -> u32 {
        self.infos.get(&info.0).map_or(0, |i| i.index)
    }
    fn sample_format_name(&mut self, format: i32) -> Option<Vec<u8>> {
        Some(match format {
            pulse_format::SAMPLE_U8 => b"u8".to_vec(),
            pulse_format::SAMPLE_S16LE => b"s16le".to_vec(),
            pulse_format::SAMPLE_FLOAT32LE => b"float32le".to_vec(),
            _ => b"invalid".to_vec(),
        })
    }

    fn init_mutex(&mut self, _monitor: M) {
        self.step("init_mutex");
    }
    fn monitoring_device_id(&mut self) -> Option<Vec<u8>> {
        self.monitors_lock();
        self.monitoring_snapshots += 1;
        let id = self.monitoring_id.clone();
        self.monitors_unlock();
        id
    }
    fn device_id_is_current(&mut self, id: Option<&[u8]>) -> bool {
        self.monitors_lock();
        self.device_current_checks += 1;
        let current = self.monitoring_id.as_deref() == id;
        self.monitors_unlock();
        current
    }
    fn source_output_flags(&mut self, source: S) -> u32 {
        self.sources.get(&source.0).map_or(0, |s| s.output_flags)
    }
    fn source_settings(&mut self, source: S) -> Settings {
        self.sources
            .get(&source.0)
            .and_then(|s| s.settings)
            .unwrap_or(Settings(0))
    }
    fn settings_device_id(&mut self, settings: Settings) -> Option<Vec<u8>> {
        self.settings.get(&settings.0).cloned()
    }
    fn release_settings(&mut self, _settings: Settings) {
        self.step("release_settings");
    }
    fn source_get_ref(&mut self, source: S) -> Option<S> {
        self.step("source_get_ref");
        Some(source)
    }
    fn source_release(&mut self, _source: S) {
        self.step("source_release");
    }
    fn note_reset(&mut self, monitor: M, opening: u64, source: S) {
        self.step("note_reset");
        self.note_locked.push(self.monitors_locked);
        self.noted_resets.push((monitor, opening, source));
    }
    fn take_resets(&mut self) -> Vec<(M, u64, S)> {
        self.step("take_resets");
        assert!(self.monitors_locked, "the list is taken under the lock");
        std::mem::take(&mut self.noted_resets)
    }
    fn devices_match(&mut self, id1: Option<&[u8]>, id2: Option<&[u8]>) -> bool {
        pulse_format::devices_match(id1, id2, self.default_device.as_deref())
    }
    fn init_context(&mut self) {
        self.step("init_context");
    }
    fn sample_spec_valid(&mut self, _monitor: M) -> bool {
        self.sample_spec_valid
    }
    fn create_resampler(&mut self, _monitor: M) -> bool {
        self.step("create_resampler");
        self.create_resampler
    }
    fn destroy_resampler(&mut self, _monitor: M) {
        self.step("destroy_resampler");
    }
    fn create_stream(&mut self, monitor: M) -> bool {
        self.step("create_stream");
        if self.create_stream {
            self.mm(monitor).stream = true;
        }
        self.create_stream
    }
    fn prepare_attr(&mut self, _monitor: M) {
        self.step("prepare_attr");
    }
    fn unref_context(&mut self) {
        self.step("unref_context");
    }
    fn context_lock(&mut self) {
        self.context_locked = true;
        self.step("context_lock");
    }
    fn context_unlock(&mut self) {
        self.context_locked = false;
        self.step("context_unlock");
    }
    fn context_signal(&mut self) {
        self.step("context_signal");
    }
    fn context_good(&mut self) -> bool {
        self.context_good
    }
    fn set_failed_callback(&mut self) {
        self.step("set_failed_callback");
    }
    fn subscribe_sinks(&mut self) {
        self.step("subscribe_sinks");
    }
    fn stream_disconnect(&mut self, monitor: M) -> bool {
        self.step("stream_disconnect");
        !self.stream_connecting.contains(&monitor) && !self.stream_failed.contains(&monitor)
    }
    fn stream_disconnect_when_ready(&mut self, _monitor: M) {
        self.step("stream_disconnect_when_ready");
    }
    fn stream_clear_write_callback(&mut self, _monitor: M) {
        self.step("stream_clear_write_callback");
    }
    fn stream_unref(&mut self, _monitor: M) {
        self.step("stream_unref");
    }
    fn stream_context_state(&mut self, _monitor: M) -> Option<u32> {
        self.stream_state
    }
    fn connect_playback(
        &mut self,
        _monitor: M,
        _device: Option<&[u8]>,
        _fallback: bool,
        _id: Option<&[u8]>,
    ) -> i32 {
        self.step("connect_playback");
        if let Some(during) = self.during_connect {
            during(self);
        }
        self.connect
    }

    fn sink_lock(&mut self) {
        self.sink_locked = true;
        self.step("sink_lock");
    }
    fn sink_unlock(&mut self) {
        self.sink_locked = false;
        self.step("sink_unlock");
    }
    fn has_queue(&mut self) -> bool {
        self.has_queue && self.queue.is_some()
    }
    fn create_queue(&mut self) {
        self.step("create_queue");
        self.queue = Some(Queue(1));
    }
    fn take_queue(&mut self) -> Option<Queue> {
        self.step(if self.monitors_locked {
            "take_queue under the monitors lock"
        } else {
            "take_queue"
        });
        self.queue.take()
    }
    fn destroy_queue(&mut self, _queue: Option<Queue>) {
        self.step("destroy_queue");
    }
    fn event_new(&mut self, event: u32, idx: u32) -> Event {
        let id = self.next;
        self.next += 1;
        self.events.insert(id, (event, idx));
        Event(id)
    }
    fn event_type(&mut self, event: Event) -> u32 {
        self.events.get(&event.0).map_or(0, |e| e.0)
    }
    fn event_index(&mut self, event: Event) -> u32 {
        self.events.get(&event.0).map_or(0, |e| e.1)
    }
    fn free_event(&mut self, event: Event) {
        self.events.remove(&event.0);
        self.step("free_event");
    }
    fn queue_sink_event(&mut self, _event: Event) {
        self.step("queue_sink_event");
    }
    fn queue_server_lost(&mut self) {
        self.step("queue_server_lost");
    }
    fn server_lost_queued(&mut self) -> bool {
        self.server_lost
    }
    fn set_server_lost_queued(&mut self, queued: bool) {
        self.server_lost = queued;
    }
    fn server_lost_delay(&mut self) -> u32 {
        self.delay
    }
    fn set_server_lost_delay(&mut self, delay: u32) {
        self.delay = delay;
    }
    fn queue_stream_lost(&mut self) {
        assert!(self.sink_locked, "the queue needs its lock");
        self.step("queue_stream_lost");
    }
    fn stream_lost_retry(&mut self) -> u64 {
        self.stream_lost_retry
    }
    fn set_stream_lost_retry(&mut self, retry_ns: u64) {
        self.stream_lost_retry = retry_ns;
    }
    fn sleep_ms(&mut self, _ms: u32) {
        self.step("sleep_ms");
    }
    fn reset_audio_monitoring(&mut self) {
        self.step("reset_audio_monitoring");
    }
    fn monitors_lock(&mut self) {
        self.monitors_lock_depth += 1;
        self.monitors_max_lock_depth = self.monitors_max_lock_depth.max(self.monitors_lock_depth);
        self.monitors_locked = true;
    }
    fn monitors_unlock(&mut self) {
        assert!(
            self.monitors_lock_depth > 0,
            "monitors_unlock without a held lock"
        );
        self.monitors_lock_depth -= 1;
        self.monitors_locked = self.monitors_lock_depth > 0;
    }
    fn monitor_count(&mut self) -> usize {
        self.registered.len()
    }
    fn monitor_at(&mut self, index: usize) -> M {
        self.registered[index]
    }
    fn register_monitor_if_current(&mut self, monitor: M, id: Option<&[u8]>) -> bool {
        self.monitors_lock();
        self.registration_checks += 1;
        let current = self.monitoring_id.as_deref() == id;
        if current {
            self.registered.push(monitor);
        } else {
            self.registration_rejections += 1;
        }
        self.monitors_unlock();
        current
    }
    fn unregister_monitor(&mut self, monitor: M) {
        self.registered.retain(|m| *m != monitor);
    }
    fn add_capture_callback(&mut self, _monitor: M) {
        self.step("add_capture_callback");
    }
    fn remove_capture_callback(&mut self, _monitor: M) {
        self.step("remove_capture_callback");
    }

    fn log_server(&mut self, name: Option<&[u8]>, version: Option<&[u8]>) {
        self.logs.push(format!("server:{:?}:{:?}", name, version));
    }
    fn log_sink_format(&mut self, format: Option<&[u8]>, rate: u32, channels: u8) {
        self.logs
            .push(format!("sink:{:?}:{}:{}", format, rate, channels));
    }
    fn log_format_unsupported(&mut self, from: Option<&[u8]>, to: Option<&[u8]>) {
        self.logs.push(format!("format:{:?}:{:?}", from, to));
    }
    fn log_channels_unsupported(&mut self, from: u8, to: u8) {
        self.logs.push(format!("channels:{from}:{to}"));
    }
    fn log_dropped(&mut self, device: Option<&[u8]>, behind: u64, dropped: u64) {
        self.logs
            .push(format!("dropped:{:?}:{behind}:{dropped}", device));
    }
    fn log_stopped(&mut self, device: Option<&[u8]>) {
        self.logs.push(format!("stopped:{:?}", device));
    }
    fn log_counts(&mut self, packets: u64, frames: u64) {
        self.logs.push(format!("counts:{packets}:{frames}"));
    }
    fn log_feedback(&mut self, device: Option<&[u8]>) {
        self.logs.push(format!("feedback:{:?}", device));
    }
    fn log_no_server_info(&mut self) {
        self.logs.push("no_server".to_string());
    }
    fn log_no_sink_info(&mut self) {
        self.logs.push("no_sink".to_string());
    }
    fn log_fallback(&mut self, device: Option<&[u8]>) {
        self.logs.push(format!("fallback:{:?}", device));
    }
    fn log_invalid_source_info(&mut self) {
        self.logs.push("invalid_source".to_string());
    }
    fn log_invalid_spec(&mut self) {
        self.logs.push("invalid_spec".to_string());
    }
    fn log_resampler_failed(&mut self, func: &[u8]) {
        self.logs.push(format!("resampler:{:?}", func));
    }
    fn log_no_stream(&mut self) {
        self.logs.push("no_stream".to_string());
    }
    fn log_no_connect(&mut self) {
        self.logs.push("no_connect".to_string());
    }
    fn log_started(&mut self, device: Option<&[u8]>, fallback: bool) {
        self.logs.push(format!("started:{:?}:{fallback}", device));
    }
    fn log_server_lost(&mut self) {
        self.logs.push("server_lost".to_string());
    }
    fn log_stream_lost(&mut self, device: Option<&[u8]>) {
        self.logs.push(format!("stream_lost:{:?}", device));
    }
}
