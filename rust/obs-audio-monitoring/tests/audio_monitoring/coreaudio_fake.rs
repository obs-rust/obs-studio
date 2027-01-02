//! The fake host the `coreaudio_output` Tier 1 and Tier 3 tests drive:
//! every method of the core's `Host` is a field or a recording double, so a
//! test sees the order the core asks for the C's steps in ([`Fake::trace`]),
//! the logs it emits ([`Fake::logs`]) and the state it leaves in the monitor
//! ([`Fake::monitors`]) and the call ([`Fake::calls`]).
//!
//! A monitor is an entry in [`Fake::monitors`], a source one in
//! [`Fake::sources`], a call one in [`Fake::calls`]: the C's pointers,
//! without the pointers.
//!
//! The trace names are the vocabulary the C oracle
//! (`rust/obs-c-oracle/oracle/coreaudio_output.c`) records too, so the parity
//! test compares the two traces as they are. Only calls go into it: the C
//! cannot record a field write, a lock, an allocation or an inline deque
//! call, so neither side records those — they are compared as state.

use obs_audio_monitoring::coreaudio_output::{
    Host, Log, OutputInfo, QueueFormat, ResampleFormat, StreamFormat,
};

use std::collections::{HashMap, VecDeque};

pub type MonitorId = usize;
pub type SourceId = usize;
pub type Device = u32;
pub type DeviceIdSetting = Option<&'static [u8]>;
pub type DeviceId = Option<Vec<u8>>;
pub type CfString = Option<usize>;
pub type CallId = usize;
pub type BufferId = usize;
pub type AudioData = ();

pub const UNKNOWN_DEVICE: Device = 0;

#[derive(Clone, Debug)]
pub struct Source {
    pub output_flags: u32,
    pub user_volume: f32,
    pub activate_refs: i64,
    pub settings_device_id: Option<&'static [u8]>,
    /// How many capture callbacks are installed: the C's counter, so a
    /// remove without an add leaves it negative, as the oracle's does.
    pub callbacks: i32,
    /// How many pause callbacks are installed.
    pub pause_callbacks: i32,
}

impl Default for Source {
    fn default() -> Self {
        Self {
            output_flags: 0,
            user_volume: 1.0,
            activate_refs: 1,
            settings_device_id: None,
            callbacks: 0,
            pause_callbacks: 0,
        }
    }
}

#[derive(Clone, Debug)]
pub struct FakeMonitor {
    pub source: Option<SourceId>,
    pub use_hal: bool,
    pub hal_device_id: Device,
    pub hal_device_channels: u32,
    pub io_proc: bool,
    pub hal_rings: [bool; 8],
    pub queue: bool,
    pub buffers: [bool; 3],
    pub resampler: bool,
    pub resampler_to: Option<ResampleFormat>,
    pub resampler_from: Option<ResampleFormat>,
    pub buffer_size: usize,
    pub wait_size: usize,
    pub channels: u32,
    pub active: bool,
    pub paused: bool,
    pub ignore: bool,
    pub mutex_init: bool,
    pub empty_buffers: Vec<BufferId>,
    pub new_data: Vec<u8>,
}

impl Default for FakeMonitor {
    fn default() -> Self {
        Self {
            source: None,
            use_hal: false,
            hal_device_id: UNKNOWN_DEVICE,
            hal_device_channels: 0,
            io_proc: false,
            hal_rings: [false; 8],
            queue: false,
            buffers: [false; 3],
            resampler: false,
            resampler_to: None,
            resampler_from: None,
            buffer_size: 0,
            wait_size: 0,
            channels: 0,
            active: false,
            paused: false,
            ignore: false,
            mutex_init: false,
            empty_buffers: Vec::new(),
            new_data: Vec::new(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Call {
    pub monitor: MonitorId,
    pub resample_frames: u32,
    pub planes: Vec<bool>,
    pub data: Vec<f32>,
}

pub struct Fake {
    pub trace: Vec<&'static str>,
    pub logs: Vec<Log>,
    pub monitors: Vec<FakeMonitor>,
    pub sources: Vec<Source>,
    pub calls: Vec<Call>,
    pub registered: Vec<MonitorId>,

    pub device_id: DeviceIdSetting,
    pub default_output_device_ok: bool,
    pub default_device: Device,
    pub unknown_device: Device,
    pub translate_ok: bool,
    pub translated_device: Device,
    pub cfstring_create_ok: bool,
    pub cfstrings: Vec<usize>,
    pub next_cf: usize,
    pub stream_format: StreamFormat,
    pub stream_format_status: i32,
    pub ring_create_fails: Option<u32>,
    pub resampler_create_ok: bool,
    pub io_proc_create_status: i32,
    pub device_start_status: i32,
    pub queue_new_status: i32,
    pub set_device_status: i32,
    pub set_volume_status: i32,
    pub allocate_buffer_fails: Option<u32>,
    pub init_mutex_ok: bool,
    pub start_queue_status: i32,
    pub enqueue_status: i32,
    pub resample_ok: bool,
    pub resample_frames: u32,
    pub resample_has_plane: [bool; 8],
    pub output_info: OutputInfo,
    pub releases: Vec<MonitorId>,
    pub device_id_changes: HashMap<&'static str, VecDeque<DeviceIdSetting>>,
    pub copied_device_ids: Vec<DeviceId>,
    pub cf_uids: Vec<DeviceId>,
    pub monitors_lock_depth: u32,
    pub monitors_locked: bool,
    pub locked_server_calls: Vec<&'static str>,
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
            sources: Vec::new(),
            calls: Vec::new(),
            registered: Vec::new(),
            device_id: Some(b"default"),
            default_output_device_ok: true,
            default_device: 1,
            unknown_device: UNKNOWN_DEVICE,
            translate_ok: true,
            translated_device: 2,
            cfstring_create_ok: true,
            cfstrings: Vec::new(),
            next_cf: 1,
            stream_format: StreamFormat {
                format_id: 0x6C70_636D,
                format_flags: 1 | 8,
                bits_per_channel: 32,
                sample_rate: 48000.0,
                channels: 2,
            },
            stream_format_status: 0,
            ring_create_fails: None,
            resampler_create_ok: true,
            io_proc_create_status: 0,
            device_start_status: 0,
            queue_new_status: 0,
            set_device_status: 0,
            set_volume_status: 0,
            allocate_buffer_fails: None,
            init_mutex_ok: true,
            start_queue_status: 0,
            enqueue_status: 0,
            resample_ok: true,
            resample_frames: 512,
            resample_has_plane: [true; 8],
            output_info: OutputInfo {
                sample_rate: 48000,
                speakers: 2,
            },
            releases: Vec::new(),
            device_id_changes: HashMap::new(),
            copied_device_ids: Vec::new(),
            cf_uids: Vec::new(),
            monitors_lock_depth: 0,
            monitors_locked: false,
            locked_server_calls: Vec::new(),
        }
    }

    pub fn change_device_on(&mut self, event: &'static str, id: DeviceIdSetting) {
        self.device_id_changes
            .entry(event)
            .or_default()
            .push_back(id);
    }

    fn run_hook(&mut self, event: &'static str) {
        if let Some(queue) = self.device_id_changes.get_mut(event)
            && let Some(id) = queue.pop_front()
        {
            self.device_id = id;
        }
    }

    fn note_server_call(&mut self, event: &'static str) {
        if self.monitors_locked {
            self.locked_server_calls.push(event);
        }
    }

    fn lock_monitors(&mut self) {
        self.monitors_lock_depth += 1;
        self.monitors_locked = true;
    }

    fn unlock_monitors(&mut self) {
        self.monitors_lock_depth -= 1;
        if self.monitors_lock_depth == 0 {
            self.monitors_locked = false;
        }
    }

    fn current_device_id(&self) -> DeviceId {
        self.device_id.map(<[u8]>::to_vec)
    }

    pub fn add_source(&mut self, source: Source) -> SourceId {
        self.sources.push(source);
        self.sources.len() - 1
    }

    pub fn add_monitor(&mut self) -> MonitorId {
        self.monitors.push(FakeMonitor::default());
        self.monitors.len() - 1
    }

    pub fn monitor(&self, m: MonitorId) -> &FakeMonitor {
        &self.monitors[m]
    }

    pub fn monitor_mut(&mut self, m: MonitorId) -> &mut FakeMonitor {
        &mut self.monitors[m]
    }

    pub fn call(&self, call: CallId) -> &Call {
        &self.calls[call]
    }

    fn t(&mut self, e: &'static str) {
        self.trace.push(e);
    }
}

impl Host for Fake {
    type Monitor = MonitorId;
    type Source = SourceId;
    type Device = Device;
    type DeviceId = DeviceId;
    type CfString = CfString;
    type Call = CallId;
    type Buffer = BufferId;
    type AudioData = AudioData;

    fn new_monitor(&mut self) -> MonitorId {
        self.add_monitor()
    }
    fn release_monitor(&mut self, monitor: MonitorId) {
        self.t("release_monitor");
        self.releases.push(monitor);
        self.monitors[monitor] = FakeMonitor::default();
    }
    fn zero_monitor(&mut self, monitor: MonitorId) {
        self.monitors[monitor] = FakeMonitor::default();
    }
    fn set_source(&mut self, monitor: MonitorId, source: SourceId) {
        self.monitor_mut(monitor).source = Some(source);
    }
    fn source(&mut self, monitor: MonitorId) -> SourceId {
        self.monitor(monitor).source.expect("source")
    }
    fn has_source(&mut self, monitor: MonitorId) -> bool {
        self.monitor(monitor).source.is_some()
    }
    fn set_ignore(&mut self, monitor: MonitorId) {
        self.monitor_mut(monitor).ignore = true;
    }
    fn ignored(&mut self, monitor: MonitorId) -> bool {
        self.monitor(monitor).ignore
    }
    fn set_channels(&mut self, monitor: MonitorId, channels: u32) {
        self.monitor_mut(monitor).channels = channels;
    }
    fn channels(&mut self, monitor: MonitorId) -> u32 {
        self.monitor(monitor).channels
    }
    fn set_buffer_size(&mut self, monitor: MonitorId, size: usize) {
        self.monitor_mut(monitor).buffer_size = size;
    }
    fn set_wait_size(&mut self, monitor: MonitorId, size: usize) {
        self.monitor_mut(monitor).wait_size = size;
    }
    fn buffer_size(&mut self, monitor: MonitorId) -> usize {
        self.monitor(monitor).buffer_size
    }
    fn wait_size(&mut self, monitor: MonitorId) -> usize {
        self.monitor(monitor).wait_size
    }
    fn active(&mut self, monitor: MonitorId) -> bool {
        self.monitor(monitor).active
    }
    fn set_active(&mut self, monitor: MonitorId, active: bool) {
        self.monitor_mut(monitor).active = active;
    }
    fn paused(&mut self, monitor: MonitorId) -> bool {
        self.monitor(monitor).paused
    }
    fn set_paused(&mut self, monitor: MonitorId, paused: bool) {
        self.monitor_mut(monitor).paused = paused;
    }
    fn use_hal(&mut self, monitor: MonitorId) -> bool {
        self.monitor(monitor).use_hal
    }
    fn set_hal(&mut self, monitor: MonitorId, use_hal: bool) {
        self.monitor_mut(monitor).use_hal = use_hal;
    }
    fn output_info(&mut self) -> OutputInfo {
        self.t("output_info");
        self.output_info
    }
    fn init_mutex_value(&mut self, monitor: MonitorId) {
        self.monitor_mut(monitor).mutex_init = false;
    }
    fn init_mutex(&mut self, monitor: MonitorId) -> bool {
        let ok = self.init_mutex_ok;
        self.monitor_mut(monitor).mutex_init = ok;
        ok
    }
    fn destroy_mutex(&mut self, _monitor: MonitorId) {}
    fn lock(&mut self, _monitor: MonitorId) {}
    fn unlock(&mut self, _monitor: MonitorId) {}
    fn free_new_data(&mut self, monitor: MonitorId) {
        self.monitor_mut(monitor).new_data.clear();
    }
    fn free_deques(&mut self, monitor: MonitorId) {
        let m = self.monitor_mut(monitor);
        m.empty_buffers.clear();
        m.new_data.clear();
    }
    fn empty_buffers_size(&mut self, monitor: MonitorId) -> usize {
        self.monitor(monitor).empty_buffers.len() * core::mem::size_of::<BufferId>()
    }
    fn new_data_size(&mut self, monitor: MonitorId) -> usize {
        self.monitor(monitor).new_data.len()
    }
    fn pointer_size(&mut self) -> usize {
        core::mem::size_of::<BufferId>()
    }
    fn push_empty_buffer(&mut self, monitor: MonitorId, buf: BufferId) {
        self.monitor_mut(monitor).empty_buffers.push(buf);
    }
    fn pop_empty_buffer(&mut self, monitor: MonitorId) -> BufferId {
        if self.monitor(monitor).empty_buffers.is_empty() {
            0
        } else {
            self.monitor_mut(monitor).empty_buffers.remove(0)
        }
    }
    fn push_buffer(&mut self, monitor: MonitorId, buf: BufferId) {
        self.monitor_mut(monitor).empty_buffers.push(buf);
    }
    fn push_new_data(&mut self, monitor: MonitorId, call: CallId, bytes: usize) {
        let available = self.calls[call].data.len() * 4;
        let take = bytes.min(available);
        let m = self.monitor_mut(monitor);
        for _ in 0..take {
            m.new_data.push(0);
        }
    }
    fn fill_buffer_data(&mut self, monitor: MonitorId, _buf: BufferId) {
        let size = self.monitor(monitor).buffer_size;
        let m = self.monitor_mut(monitor);
        let take = size.min(m.new_data.len());
        m.new_data.drain(..take);
    }
    fn output_flags(&mut self, source: SourceId) -> u32 {
        self.sources[source].output_flags
    }
    fn user_volume(&mut self, source: SourceId) -> f32 {
        self.sources[source].user_volume
    }
    fn activate_refs(&mut self, source: SourceId) -> i64 {
        self.sources[source].activate_refs
    }
    fn self_monitor_matches(&mut self, source: SourceId, uid: &DeviceId) -> bool {
        self.t("self_monitor_matches");
        self.sources[source].settings_device_id == uid.as_deref()
    }
    fn add_callbacks(&mut self, monitor: MonitorId) {
        self.t("add_callback");
        self.t("add_pause_callback");
        if let Some(s) = self.monitor(monitor).source {
            self.sources[s].callbacks += 1;
            self.sources[s].pause_callbacks += 1;
        }
    }
    fn remove_callbacks(&mut self, monitor: MonitorId) {
        self.t("remove_callback");
        self.t("remove_pause_callback");
        if let Some(s) = self.monitor(monitor).source {
            self.sources[s].callbacks -= 1;
            self.sources[s].pause_callbacks -= 1;
        }
    }
    fn log(&mut self, _monitor: MonitorId, log: Log) {
        self.t("log");
        self.logs.push(log);
    }
    fn copy_device_id(&mut self) -> DeviceId {
        let uid = self.current_device_id();
        self.copied_device_ids.push(uid.clone());
        uid
    }
    fn free_device_id(&mut self, _uid: DeviceId) {}
    fn device_id_is_current(&mut self, uid: &DeviceId) -> bool {
        self.lock_monitors();
        let current = self.current_device_id() == *uid;
        self.unlock_monitors();
        current
    }
    fn has_device_id(&mut self, uid: &DeviceId) -> bool {
        matches!(uid, Some(id) if !id.is_empty())
    }
    fn device_id_is_default(&mut self, uid: &DeviceId) -> bool {
        uid.as_deref() == Some(b"default".as_slice())
    }
    fn unknown_device(&mut self) -> Device {
        self.unknown_device
    }
    fn device_is_unknown(&mut self, device: Device) -> bool {
        device == self.unknown_device
    }
    fn default_output_device(&mut self, device: &mut Device) -> i32 {
        self.note_server_call("default_output_device");
        self.t("default_output_device");
        if self.default_output_device_ok {
            *device = self.default_device;
            0
        } else {
            *device = self.unknown_device;
            -1
        }
    }
    fn cfstring_from_uid(&mut self, uid: &DeviceId) -> CfString {
        self.cf_uids.push(uid.clone());
        self.run_hook("cfstring_create");
        self.t("cfstring_create");
        if self.cfstring_create_ok {
            let id = self.next_cf;
            self.next_cf += 1;
            self.cfstrings.push(id);
            Some(id)
        } else {
            None
        }
    }
    fn cfstring_is_null(&mut self, cf_uid: CfString) -> bool {
        cf_uid.is_none()
    }
    fn translate_uid_to_device(&mut self, _cf_uid: CfString, device: &mut Device) -> i32 {
        self.note_server_call("translate_uid");
        self.t("translate_uid");
        if self.translate_ok {
            *device = self.translated_device;
            0
        } else {
            *device = self.unknown_device;
            -1
        }
    }
    fn cf_release(&mut self, _cf_uid: CfString) {
        self.t("cf_release");
    }
    fn stream_format(&mut self, _device: Device, format: &mut StreamFormat) -> i32 {
        self.note_server_call("stream_format");
        self.t("stream_format");
        *format = self.stream_format;
        self.stream_format_status
    }
    fn create_ring(&mut self, monitor: MonitorId, index: u32) -> bool {
        self.t("ring_create");
        if self.ring_create_fails == Some(index) {
            return false;
        }
        self.monitor_mut(monitor).hal_rings[index as usize] = true;
        true
    }
    fn destroy_ring(&mut self, monitor: MonitorId, index: u32) {
        self.t("ring_destroy");
        self.monitor_mut(monitor).hal_rings[index as usize] = false;
    }
    fn clear_ring(&mut self, _monitor: MonitorId, _index: u32) {
        self.t("ring_clear");
    }
    fn create_resampler(&mut self, monitor: MonitorId, to: ResampleFormat, from: ResampleFormat) {
        self.t("resampler_create");
        let ok = self.resampler_create_ok;
        let m = self.monitor_mut(monitor);
        m.resampler = ok;
        if ok {
            m.resampler_to = Some(to);
            m.resampler_from = Some(from);
        } else {
            m.resampler_to = None;
            m.resampler_from = None;
        }
    }
    fn has_resampler(&mut self, monitor: MonitorId) -> bool {
        self.monitor(monitor).resampler
    }
    fn destroy_resampler(&mut self, monitor: MonitorId) {
        self.t("resampler_destroy");
        let m = self.monitor_mut(monitor);
        m.resampler = false;
        m.resampler_to = None;
        m.resampler_from = None;
    }
    fn set_hal_device(&mut self, monitor: MonitorId, device: Device, channels: u32) {
        let m = self.monitor_mut(monitor);
        m.hal_device_id = device;
        m.hal_device_channels = channels;
    }
    fn clear_hal_device(&mut self, monitor: MonitorId) {
        let unknown = self.unknown_device;
        let m = self.monitor_mut(monitor);
        m.hal_device_id = unknown;
        m.io_proc = false;
    }
    fn create_io_proc(&mut self, monitor: MonitorId, _device: Device) -> i32 {
        self.note_server_call("io_proc_create");
        self.t("io_proc_create");
        if self.io_proc_create_status == 0 {
            self.monitor_mut(monitor).io_proc = true;
        }
        self.io_proc_create_status
    }
    fn start_device(&mut self, _monitor: MonitorId) -> i32 {
        self.t("device_start");
        self.device_start_status
    }
    fn has_io_proc(&mut self, monitor: MonitorId) -> bool {
        self.monitor(monitor).io_proc
    }
    fn stop_device(&mut self, _monitor: MonitorId) {
        self.t("device_stop");
    }
    fn destroy_io_proc(&mut self, monitor: MonitorId) {
        self.t("io_proc_destroy");
        self.monitor_mut(monitor).io_proc = false;
    }
    fn create_queue(&mut self, monitor: MonitorId, _format: QueueFormat) -> i32 {
        self.note_server_call("queue_new");
        self.run_hook("queue_new");
        self.t("queue_new");
        if self.queue_new_status == 0 {
            self.monitor_mut(monitor).queue = true;
        }
        self.queue_new_status
    }
    fn set_queue_device(&mut self, _monitor: MonitorId, _cf: CfString) -> i32 {
        self.note_server_call("queue_set_device");
        self.t("queue_set_device");
        self.set_device_status
    }
    fn set_queue_volume(&mut self, _monitor: MonitorId) -> i32 {
        self.t("queue_set_volume");
        self.set_volume_status
    }
    fn allocate_buffer(&mut self, monitor: MonitorId, index: u32) -> i32 {
        self.t("buffer_allocate");
        if self.allocate_buffer_fails == Some(index) {
            return -1;
        }
        self.monitor_mut(monitor).buffers[index as usize] = true;
        0
    }
    fn push_allocated_buffer(&mut self, monitor: MonitorId, index: u32) {
        self.monitor_mut(monitor)
            .empty_buffers
            .push((index + 1) as usize);
    }
    fn buffer(&mut self, _monitor: MonitorId, index: u32) -> BufferId {
        (index + 1) as usize
    }
    fn has_buffer(&mut self, monitor: MonitorId, index: u32) -> bool {
        self.monitor(monitor).buffers[index as usize]
    }
    fn enqueue_buffer(&mut self, _monitor: MonitorId, _buf: BufferId) -> i32 {
        self.t("buffer_enqueue");
        self.enqueue_status
    }
    fn stop_queue(&mut self, _monitor: MonitorId, _immediate: bool) {
        self.t("queue_stop");
    }
    fn start_queue(&mut self, _monitor: MonitorId) -> i32 {
        self.run_hook("queue_start");
        self.note_server_call("queue_start");
        self.t("queue_start");
        self.start_queue_status
    }
    fn start_queue_unchecked(&mut self, _monitor: MonitorId) {
        self.t("queue_start");
    }
    fn pause_queue(&mut self, _monitor: MonitorId) {
        self.t("queue_pause");
    }
    fn free_buffer(&mut self, _monitor: MonitorId, _buf: BufferId) {
        self.t("buffer_free");
    }
    fn dispose_queue(&mut self, monitor: MonitorId) {
        self.t("queue_dispose");
        self.monitor_mut(monitor).queue = false;
    }
    fn has_queue(&mut self, monitor: MonitorId) -> bool {
        self.monitor(monitor).queue
    }
    fn call_create(&mut self, monitor: MonitorId) -> Option<CallId> {
        self.calls.push(Call {
            monitor,
            resample_frames: 0,
            planes: self.resample_has_plane.to_vec(),
            data: vec![0.0; 65536],
        });
        Some(self.calls.len() - 1)
    }
    fn call_destroy(&mut self, _call: CallId) {}
    fn resample(&mut self, call: CallId, _audio: AudioData) -> bool {
        self.t("resample");
        if !self.resample_ok {
            return false;
        }
        self.calls[call].resample_frames = self.resample_frames;
        true
    }
    fn resample_frames(&mut self, call: CallId) -> u32 {
        self.calls[call].resample_frames
    }
    fn has_plane(&mut self, call: CallId, index: u32) -> bool {
        self.calls[call]
            .planes
            .get(index as usize)
            .copied()
            .unwrap_or(false)
    }
    fn scale_plane(&mut self, _call: CallId, _index: u32, _vol: f32) {}
    fn apply_volume(&mut self, _call: CallId, _vol: f32) {}
    fn ring_write(&mut self, _monitor: MonitorId, _index: u32, _call: CallId) {
        self.t("ring_write");
    }
    fn register_monitor_if_current(&mut self, monitor: MonitorId, uid: &DeviceId) -> bool {
        self.run_hook("register");
        self.lock_monitors();
        let current = self.current_device_id() == *uid;
        if current {
            self.registered.push(monitor);
        }
        self.unlock_monitors();
        current
    }
    fn unregister_monitor(&mut self, monitor: MonitorId) {
        self.registered.retain(|&m| m != monitor);
    }
}
