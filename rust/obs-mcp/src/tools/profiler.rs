//! Source profiler runs (#5944): start, stop, status and results over the
//! global procs of libobs (#5939, `docs/source-profiler.md`).
use std::rc::Rc;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::server::{ToolError, ToolRegistry};
use crate::tools::EmptyInput;
use crate::tools::waiting::{LastValue, Observation};

/// A run to start.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProfilerStartInput {
    /// Also measure GPU time.
    #[serde(default)]
    pub gpu: bool,
    /// Seconds to run; 0 runs until `profiler_stop`.
    #[serde(default)]
    pub seconds: u32,
}

/// The status of the active or the last run.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ProfilerStatus {
    /// A run is active.
    pub active: bool,
    /// The run measures GPU time.
    pub gpu: bool,
    /// Profiled frames of the run.
    pub frames: u64,
    /// Whole seconds left, rounded up; null without a duration or when no
    /// run is active.
    pub seconds_left: Option<u64>,
}

/// One plugin's values over a run, times in nanoseconds.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ProfilerPlugin {
    /// The module's `mod_name`, or `core`.
    pub plugin: String,
    /// Self time of its sources' render passes per frame.
    pub render_avg_ns: u64,
    /// The highest such value of one frame.
    pub render_max_ns: u64,
    /// GPU self time per frame (#5957), over the frames with a GPU value;
    /// absent when the run had none (no GPU timing, or a renderer without
    /// GPU timers).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gpu_render_avg_ns: Option<u64>,
    /// The highest such value of one frame.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gpu_render_max_ns: Option<u64>,
    /// Tick time per frame.
    pub tick_avg_ns: u64,
    /// Frames in which one of its sources was over one frame interval.
    pub late_frames: u64,
    /// The highest frame queue of its async video sources (#5992); absent
    /// without one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub queue_max: Option<u64>,
    /// Frames pacing dropped from those queues.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dropped_frames: Option<u64>,
    /// Frames those sources output into a full queue (30 queued).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refused_frames: Option<u64>,
    /// The most audio buffered in one frame by one of its sources with audio,
    /// in ns (#5996); the audio fields are absent without one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_queued_max_ns: Option<u64>,
    /// Audio buffering libobs added because of its sources, in ns.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_buffering_added_ns: Option<u64>,
    /// Audio its sources dropped, in ns.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_dropped_ns: Option<u64>,
    /// Times libobs restarted the audio of its sources.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_restarts: Option<u64>,
    /// Time in its audio filters' `filter_audio` per frame, in ns (#6015);
    /// the audio filter fields are absent without an audio filter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_filter_ns: Option<u64>,
    /// The slowest `filter_audio` call of its filters, in ns.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_filter_max_ns: Option<u64>,
    /// The `filter_audio` calls of its filters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_filter_calls: Option<u64>,
    /// Time in its encoders' encode calls per frame, in ns (#6046); the
    /// encode fields are absent without an encoder call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub encode_ns: Option<u64>,
    /// The slowest encode call of its encoders, in ns.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub encode_max_ns: Option<u64>,
    /// The encode calls of its encoders.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub encode_calls: Option<u64>,
    /// Time in its outputs' data calls per frame, in ns (#6057); the
    /// output fields are absent without an output call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_ns: Option<u64>,
    /// The slowest data call of its outputs, in ns.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_max_ns: Option<u64>,
    /// The data calls of its outputs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_calls: Option<u64>,
    /// Time in its objects' `update` calls over the run, in ns (#6085);
    /// the update fields are absent without an update call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub update_ns: Option<u64>,
    /// The slowest `update` call of its objects, in ns.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub update_max_ns: Option<u64>,
    /// The `update` calls of its objects.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub update_calls: Option<u64>,
    /// Time in its objects' `get_properties` calls over the run, in ns
    /// (#6085); the properties fields are absent without a call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub properties_ns: Option<u64>,
    /// The slowest `get_properties` call of its objects, in ns.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub properties_max_ns: Option<u64>,
    /// The `get_properties` calls of its objects.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub properties_calls: Option<u64>,
    /// Bytes of the GPU resources its sources made through libobs, live at
    /// the end of the run (#6087): the logical size, not the driver's;
    /// the GPU memory fields are absent while it never had one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gpu_mem_bytes: Option<u64>,
    /// The highest live value during the run, in bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gpu_mem_peak_bytes: Option<u64>,
    /// Its sources' GPU resources live at the end of the run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gpu_mem_resources: Option<u64>,
    /// GPU resources its sources made in the run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gpu_mem_creates: Option<u64>,
    /// GPU resources of its sources freed in the run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gpu_mem_destroys: Option<u64>,
}

/// One source's values over a run, times in nanoseconds.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ProfilerSource {
    /// The name at its first profiled tick.
    pub name: String,
    /// The module's `mod_name`, or `core`.
    pub plugin: String,
    /// Self time of its render passes per frame.
    pub render_avg_ns: u64,
    /// The highest such value of one frame.
    pub render_max_ns: u64,
    /// GPU self time per frame (#5957), over the frames with a GPU value;
    /// absent when the run had none (no GPU timing, or a renderer without
    /// GPU timers).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gpu_render_avg_ns: Option<u64>,
    /// The highest such value of one frame.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gpu_render_max_ns: Option<u64>,
    /// Tick time per frame.
    pub tick_avg_ns: u64,
    /// Frames in which it was over one frame interval.
    pub late_frames: u64,
    /// Frames queued per frame, in thousandths (#5992); the frame queue
    /// fields are absent for a source that is not async video.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub queue_avg_milli: Option<u64>,
    /// The most frames queued in one frame.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub queue_max: Option<u64>,
    /// Frames pacing dropped from the queue.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dropped_frames: Option<u64>,
    /// Frames output into a full queue (30 queued).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refused_frames: Option<u64>,
    /// Frames output per second, in thousandths.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_fps_milli: Option<u64>,
    /// Frames drawn per second, in thousandths.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rendered_fps_milli: Option<u64>,
    /// Audio buffered per frame, in ns (#5996); the audio fields are absent
    /// for a source without audio.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_queued_avg_ns: Option<u64>,
    /// The most audio buffered in one frame, in ns.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_queued_max_ns: Option<u64>,
    /// Audio buffering libobs added because of this source, in ns.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_buffering_added_ns: Option<u64>,
    /// Audio this source dropped, in ns.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_dropped_ns: Option<u64>,
    /// Times libobs restarted this source's audio.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_restarts: Option<u64>,
    /// Time in its `filter_audio` per frame, in ns (#6015); the audio filter
    /// fields are absent for a source that is not an audio filter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_filter_ns: Option<u64>,
    /// The slowest `filter_audio` call, in ns.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_filter_max_ns: Option<u64>,
    /// The `filter_audio` calls.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_filter_calls: Option<u64>,
    /// The source was removed during the run.
    pub removed: bool,
}

/// One encoder's values over a run (#6046), times in nanoseconds.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ProfilerEncoder {
    /// The encoder's name when the run first saw a call.
    pub name: String,
    /// The `mod_name` of the module that registered its type.
    pub plugin: String,
    /// `video` or `audio`.
    #[serde(rename = "type")]
    pub kind: String,
    /// Time in its encode calls per profiled frame.
    pub encode_ns: u64,
    /// The slowest encode call.
    pub encode_max_ns: u64,
    /// The encode calls.
    pub encode_calls: u64,
    /// The encoder was destroyed during the run.
    pub removed: bool,
}

/// One output's values over a run (#6057), times in nanoseconds.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ProfilerOutput {
    /// The output's name when the run first saw a call.
    pub name: String,
    /// The `mod_name` of the module that registered its type.
    pub plugin: String,
    /// `raw` or `encoded`.
    #[serde(rename = "type")]
    pub kind: String,
    /// Time in its data calls (`raw_video`, `raw_audio`, `encoded_packet`)
    /// per profiled frame.
    pub output_ns: u64,
    /// The slowest data call.
    pub output_max_ns: u64,
    /// The data calls.
    pub output_calls: u64,
    /// The output was destroyed during the run.
    pub removed: bool,
}

/// One object's settings callbacks over a run (#6085), times in
/// nanoseconds over the run, not per frame.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ProfilerSettings {
    /// The object's name when the run first saw a call.
    pub name: String,
    /// The `mod_name` of the module that registered its type.
    pub plugin: String,
    /// `source`, `encoder` or `output`.
    #[serde(rename = "type")]
    pub kind: String,
    /// Time in its `update` calls.
    pub update_ns: u64,
    /// The slowest `update` call.
    pub update_max_ns: u64,
    /// The `update` calls.
    pub update_calls: u64,
    /// Time in its `get_properties` calls.
    pub properties_ns: u64,
    /// The slowest `get_properties` call.
    pub properties_max_ns: u64,
    /// The `get_properties` calls.
    pub properties_calls: u64,
}

/// One source's GPU resources over a run (#6087), made through libobs:
/// textures, render targets, depth/stencil and stage surfaces, vertex and
/// index buffers, at their logical size. `core` is libobs itself.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ProfilerGpuMemory {
    /// The source's name when it made its first resource.
    pub name: String,
    /// The `mod_name` of the module that registered its type, or `core`.
    pub plugin: String,
    /// Bytes live at the end of the run.
    pub bytes: u64,
    /// The highest live value during the run, in bytes.
    pub peak_bytes: u64,
    /// Resources live at the end of the run.
    pub resources: u64,
    /// Resources made in the run.
    pub creates: u64,
    /// Resources freed in the run.
    pub destroys: u64,
    /// The source was destroyed; what is live was never freed.
    pub removed: bool,
}

/// The results of the active or the last run, highest render time first.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ProfilerResults {
    /// A run is active.
    pub active: bool,
    /// Profiled frames of the run.
    pub frames: u64,
    /// Per plugin.
    pub plugins: Vec<ProfilerPlugin>,
    /// Per source.
    pub sources: Vec<ProfilerSource>,
    /// The encoders with calls in the run, highest encode time first
    /// (#6046); absent without one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub encoders: Vec<ProfilerEncoder>,
    /// The outputs with data calls in the run, highest output time first
    /// (#6057); absent without one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub outputs: Vec<ProfilerOutput>,
    /// The objects with `update` or `get_properties` calls in the run,
    /// highest time in both first (#6085); absent without one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub settings: Vec<ProfilerSettings>,
    /// The sources with GPU resources in the run, highest peak first
    /// (#6087); absent without one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub gpu_memory: Vec<ProfilerGpuMemory>,
}

/// Backend seam over libobs's run procs.
pub trait ProfilerBackend {
    /// Starts or restarts a run and returns its status.
    /// # Errors
    /// Reports a duration without a frame rate (207) or a missing proc.
    fn profiler_start(&self, request: ProfilerStartInput) -> Result<ProfilerStatus, ToolError>;
    /// Stops the active run and returns its status.
    /// # Errors
    /// Reports a missing proc.
    fn profiler_stop(&self, request: EmptyInput) -> Result<ProfilerStatus, ToolError>;
    /// The status of the active or last run.
    /// # Errors
    /// Reports a missing proc or unreadable JSON.
    fn profiler_status(&self, request: EmptyInput) -> Result<ProfilerStatus, ToolError>;
    /// The results of the active or last run.
    /// # Errors
    /// Reports a missing proc or unreadable JSON.
    fn profiler_results(&self, request: EmptyInput) -> Result<ProfilerResults, ToolError>;
}

/// The status proc's JSON.
/// # Errors
/// 702 when the JSON does not have the fields of `docs/source-profiler.md`.
pub fn parse_status(json: &str) -> Result<ProfilerStatus, ToolError> {
    serde_json::from_str(json)
        .map_err(|e| ToolError::processing(format!("source profiler status: {e}")))
}

/// The results proc's JSON.
/// # Errors
/// 702 when the JSON does not have the fields of `docs/source-profiler.md`.
pub fn parse_results(json: &str) -> Result<ProfilerResults, ToolError> {
    serde_json::from_str(json)
        .map_err(|e| ToolError::processing(format!("source profiler results: {e}")))
}

/// `wait_for ProfilerRunEnded`: satisfied when no run is active.
#[must_use]
pub fn run_ended(status: &ProfilerStatus) -> Observation {
    Observation {
        satisfied: !status.active,
        value: LastValue::Profiler {
            active: status.active,
            frames: status.frames,
        },
    }
}

typed_tool!(
    ProfilerStart,
    "profiler_start",
    ProfilerBackend,
    ProfilerStartInput,
    ProfilerStatus,
    IDEMPOTENT,
    "profiler start: start a source profiler run (seconds 0 runs until profiler_stop); a start restarts the active run.",
    |backend, input| { backend.profiler_start(input) }
);

typed_tool!(
    ProfilerStop,
    "profiler_stop",
    ProfilerBackend,
    EmptyInput,
    ProfilerStatus,
    IDEMPOTENT,
    "profiler stop: end the active source profiler run; its results stay.",
    |backend, input| { backend.profiler_stop(input) }
);

typed_tool!(
    ProfilerGetStatus,
    "profiler_status",
    ProfilerBackend,
    EmptyInput,
    ProfilerStatus,
    READ_ONLY,
    "profiler status: the active or last source profiler run.",
    |backend, input| { backend.profiler_status(input) }
);

typed_tool!(
    ProfilerGetResults,
    "profiler_results",
    ProfilerBackend,
    EmptyInput,
    ProfilerResults,
    READ_ONLY,
    "profiler results: per plugin and per source CPU time of the active or last run.",
    |backend, input| { backend.profiler_results(input) }
);

/// Registers the profiler tools.
pub fn register(registry: &mut ToolRegistry, backend: &Rc<dyn ProfilerBackend>) {
    registry.register(Box::new(ProfilerStart {
        backend: Rc::clone(backend),
    }));
    registry.register(Box::new(ProfilerStop {
        backend: Rc::clone(backend),
    }));
    registry.register(Box::new(ProfilerGetStatus {
        backend: Rc::clone(backend),
    }));
    registry.register(Box::new(ProfilerGetResults {
        backend: Rc::clone(backend),
    }));
}

/// Generated tool contracts.
#[must_use]
pub fn schemas() -> Vec<serde_json::Value> {
    vec![
        crate::server::tool_schema::<ProfilerStart>(),
        crate::server::tool_schema::<ProfilerStop>(),
        crate::server::tool_schema::<ProfilerGetStatus>(),
        crate::server::tool_schema::<ProfilerGetResults>(),
    ]
}
