//! What the status light and its dialog show, and what obs-websocket's
//! `GetStats` returns as `gpuAcceleration` (obs-rust/obs-studio#846).

use std::fmt::Write as _;

use crate::backend::{
    CrossAdapterTransferStats, EngineCapabilities, EngineUtilization, GpuCapabilities,
    GpuPipelineRoles, GpuSnapshot, LabelQualifier, ProcessGpuUsage, TelemetryFrame, VramMetrics,
};
use crate::usage::{Readout, Text, UsageSample};
use crate::{FrameStats, GpuDevice, State, Vendor, classify};

/// The classified state plus the plain-words text the dialog shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    pub state: State,
    /// The active adapter, `None` when graphics initialization failed.
    pub adapter: Option<String>,
    pub devices: Vec<GpuDevice>,
    /// One or two sentences: what is happening and what it means.
    pub summary: String,
    /// Likely causes to check, empty when there is nothing to fix.
    pub causes: Vec<String>,
    /// OBS log lines that explain the state (#944).
    pub log_lines: Vec<String>,
    /// Locale key of `summary` (frontend/data/locale), filled with
    /// `summary_args` as %1, %2, ... (#945).
    pub summary_key: &'static str,
    pub summary_args: Vec<String>,
    /// Locale keys of `causes`, in order.
    pub cause_keys: Vec<&'static str>,
    /// The render adapter's utilization (#1025), `None` without a source.
    pub usage: Option<UsageSample>,
    /// The last reading is too old to show ([`crate::usage::current`]).
    pub usage_stale: bool,
    /// Multi-GPU telemetry snapshot and runtime capability flags (#6895).
    pub telemetry: Option<TelemetryFrame>,
}

/// Locale keys of [`SOFTWARE_CAUSES`], in the same order (#945).
const SOFTWARE_CAUSE_KEYS: [&str; 3] = [
    "Basic.StatusBar.GpuStatus.Cause.Sandbox",
    "Basic.StatusBar.GpuStatus.Cause.Driver",
    "Basic.StatusBar.GpuStatus.Cause.RenderNode",
];

const SOFTWARE_CAUSES: [&str; 3] = [
    "OBS runs in a sandbox or container (Flatpak, AppImage, a Nix FHS wrapper) \
     that is missing the vendor's EGL/GLX libraries or the egl-wayland \
     external platform config (__EGL_EXTERNAL_PLATFORM_CONFIG_DIRS).",
    "The GPU driver is missing, or its user-space libraries do not match the \
     loaded kernel driver.",
    "The /dev/dri render node is missing or not accessible to OBS \
     (log: \"Unable to open DRM render node.\").",
];

impl Report {
    pub fn new(adapter: Option<&str>, devices: Vec<GpuDevice>, frames: Option<FrameStats>) -> Self {
        let state = classify(adapter, &devices, frames);
        let mut causes = Vec::new();
        let mut cause_keys = Vec::new();
        let (summary_key, summary_args): (&'static str, Vec<String>);
        let summary = match adapter {
            None => {
                (summary_key, summary_args) =
                    ("Basic.StatusBar.GpuStatus.Summary.InitFailed", vec![]);
                "Graphics initialization failed, so OBS cannot render video. \
                 Check the log for the graphics error."
                    .to_owned()
            }
            Some(a) if frames.is_some_and(|f| f.median_frame_ns > f.interval_ns) => {
                let f = frames.unwrap_or(FrameStats {
                    median_frame_ns: 0,
                    interval_ns: 0,
                });
                let (frame, budget) = (
                    format!("{:.1}", ms(f.median_frame_ns)),
                    format!("{:.1}", ms(f.interval_ns)),
                );
                (summary_key, summary_args) = (
                    "Basic.StatusBar.GpuStatus.Summary.OverBudget",
                    vec![frame.clone(), budget.clone(), a.to_owned()],
                );
                format!(
                    "Frames take {frame} ms to render against a {budget} ms budget on {a}; expect choppy video."
                )
            }
            Some(a) => match state {
                State::Green => {
                    (summary_key, summary_args) = (
                        "Basic.StatusBar.GpuStatus.Summary.Green",
                        vec![a.to_owned()],
                    );
                    format!("Rendering on {a}.")
                }
                // Software rendering: the text follows the situation (a GPU
                // OBS can't use, or no GPU at all), the color follows #1005.
                _ if !devices.is_empty() => {
                    causes = SOFTWARE_CAUSES.iter().map(|c| (*c).to_owned()).collect();
                    cause_keys = SOFTWARE_CAUSE_KEYS.to_vec();
                    let gpu = devices
                        .iter()
                        .find_map(|d| d.name.clone())
                        .unwrap_or_else(|| devices[0].vendor.display().to_owned());
                    (summary_key, summary_args) = (
                        "Basic.StatusBar.GpuStatus.Summary.Unused",
                        vec![gpu.clone(), a.to_owned()],
                    );
                    format!(
                        "Your GPU ({gpu}) was detected, but OBS is not using its driver. \
                         Rendering on the CPU ({a}); expect choppy video."
                    )
                }
                _ => {
                    causes = SOFTWARE_CAUSES[1..]
                        .iter()
                        .map(|c| (*c).to_owned())
                        .collect();
                    cause_keys = SOFTWARE_CAUSE_KEYS[1..].to_vec();
                    (summary_key, summary_args) = (
                        "Basic.StatusBar.GpuStatus.Summary.NoGpu",
                        vec![a.to_owned()],
                    );
                    format!(
                        "No GPU was detected and OBS is rendering on the CPU ({a}); \
                         expect choppy video."
                    )
                }
            },
        };
        Self {
            state,
            adapter: adapter.map(str::to_owned),
            devices,
            summary,
            causes,
            log_lines: Vec::new(),
            summary_key,
            summary_args,
            cause_keys,
            usage: None,
            usage_stale: false,
            telemetry: None,
        }
    }

    /// Attach multi-GPU telemetry and runtime capability flags (#6895).
    ///
    /// The telemetry gives its roles to the display's GPU without knowing the
    /// renderer. When OBS renders on the CPU, that GPU is not in use, so it
    /// loses them (#8332). A GPU that only encodes keeps its role.
    pub fn with_telemetry(self, mut telemetry: Option<TelemetryFrame>) -> Self {
        let on_cpu = self
            .adapter
            .as_deref()
            .is_some_and(crate::is_software_renderer);
        if on_cpu && let Some(frame) = &mut telemetry {
            for gpu in &mut frame.gpus {
                if gpu.roles.composite {
                    gpu.roles = GpuPipelineRoles::default();
                }
            }
        }
        Self { telemetry, ..self }
    }

    /// Whether OBS is rendering on an integrated GPU while a discrete GPU is
    /// idle, without altering [`Self::state`].
    pub fn idle_dgpu_advisory(&self) -> bool {
        let Some(adapter) = self.adapter.as_deref() else {
            return false;
        };
        if crate::is_software_renderer(adapter) {
            return false;
        }
        self.telemetry
            .as_ref()
            .is_some_and(TelemetryFrame::idle_dgpu_advisory)
    }

    /// True when the active GPU is >95% saturated while another GPU sits idle
    /// and cross-adapter offload is not yet enabled (#6981 / #6894).
    pub fn offload_saturation_advisory(&self) -> bool {
        let Some(adapter) = self.adapter.as_deref() else {
            return false;
        };
        if crate::is_software_renderer(adapter) {
            return false;
        }
        self.telemetry
            .as_ref()
            .is_some_and(TelemetryFrame::offload_saturation_advisory)
    }

    /// What the user should know about the renderer itself, whatever the
    /// state's causes are (#8331).
    ///
    /// Mesa's llvmpipe can use a fence after it is freed and abort the process
    /// (#8306). OBS cannot see that coming, only that it draws with llvmpipe.
    /// Every Mesa version has the bug so far. Once one has the fix
    /// (<https://gitlab.freedesktop.org/mesa/mesa/-/merge_requests/46712>),
    /// leave the notice out from that version on.
    pub fn notice(&self) -> Option<Text> {
        let adapter = self.adapter.as_deref()?;
        adapter
            .to_ascii_lowercase()
            .contains("llvmpipe")
            .then(|| Text {
                key: "Basic.StatusBar.GpuStatus.Notice.Llvmpipe",
                args: vec![],
                english:
                    "Mesa's CPU renderer (llvmpipe) has a known bug that can crash OBS in rare \
                          cases. Rendering on a GPU avoids it."
                        .to_owned(),
            })
    }

    /// Attach the render adapter's utilization ([`crate::usage::Sampler`]).
    pub fn with_usage(self, usage: Option<UsageSample>) -> Self {
        Self { usage, ..self }
    }

    /// Mark the reading as too old: the label is "n/a" and the tooltip
    /// says that the reading is late, not that there is no source.
    pub fn with_usage_stale(self, usage_stale: bool) -> Self {
        Self {
            usage_stale,
            ..self
        }
    }

    /// The status bar label for this state and [`Self::usage`] (#1025, #6895).
    /// Software rendering says so instead of a percent: a GPU OBS does not
    /// use can sit at 0 % (#1004). Graphics init failure is "n/a"; its
    /// summary already says why.
    pub fn readout(&self) -> Readout {
        let Some(adapter) = self.adapter.as_deref() else {
            return Readout {
                label: unavailable_label(LabelQualifier::Default),
                details: vec![],
            };
        };
        if crate::is_software_renderer(adapter) {
            return Readout {
                label: Text {
                    key: "Basic.StatusBar.Gpu.Software",
                    args: vec![],
                    english: "CPU rendering".to_owned(),
                },
                details: vec![],
            };
        }
        let qualifier = self
            .telemetry
            .as_ref()
            .map_or(LabelQualifier::Default, TelemetryFrame::active_qualifier);
        let percent = if self.usage_stale {
            None
        } else {
            self.usage.map(|u| u.percent).or_else(|| {
                self.telemetry
                    .as_ref()
                    .and_then(TelemetryFrame::active_percent)
            })
        };
        let Some(percent) = percent else {
            let detail = if self.usage_stale {
                Text {
                    key: "Basic.StatusBar.Gpu.Stale",
                    args: vec![],
                    english: "The GPU reading is late.".to_owned(),
                }
            } else {
                Text {
                    key: "Basic.StatusBar.Gpu.NoSource",
                    args: vec![],
                    english: "No utilization source for this GPU.".to_owned(),
                }
            };
            return Readout {
                label: unavailable_label(qualifier),
                details: vec![detail],
            };
        };
        Readout {
            label: usage_label(qualifier, percent),
            details: vec![],
        }
    }

    /// Attach the log lines that explain the state ([`crate::LogCapture`]).
    pub fn with_log_lines(self, log_lines: Vec<String>) -> Self {
        Self { log_lines, ..self }
    }

    /// The `gpuAcceleration` JSON object:
    /// `{"state","adapter","detectedGpus":[{"vendor","deviceId","name","renderNode"}],"summary","causes",`
    /// `"notice":{"text","key","args"}|null,"usage":{"percent","source"}|null,"readout":{"text","key","args","details":[…]},"logLines"}`.
    pub fn to_json(&self) -> String {
        let mut j = String::from("{\"state\":");
        string(&mut j, Some(self.state.as_str()));
        j.push_str(",\"adapter\":");
        string(&mut j, self.adapter.as_deref());
        let _ = write!(
            j,
            ",\"adapterIsApiName\":{}",
            self.adapter
                .as_deref()
                .is_some_and(crate::is_graphics_api_name)
        );
        j.push_str(",\"detectedGpus\":[");
        for (i, d) in self.devices.iter().enumerate() {
            if i > 0 {
                j.push(',');
            }
            j.push_str("{\"vendor\":");
            string(&mut j, Some(d.vendor.as_str()));
            j.push_str(",\"deviceId\":");
            string(&mut j, d.device_id.as_deref());
            j.push_str(",\"name\":");
            string(&mut j, d.name.as_deref());
            let _ = write!(j, ",\"renderNode\":{}}}", d.render_node);
        }
        j.push_str("],\"summary\":");
        string(&mut j, Some(&self.summary));
        j.push_str(",\"causes\":[");
        for (i, c) in self.causes.iter().enumerate() {
            if i > 0 {
                j.push(',');
            }
            string(&mut j, Some(c));
        }
        j.push_str("],\"summaryKey\":");
        string(&mut j, Some(self.summary_key));
        j.push_str(",\"summaryArgs\":[");
        for (i, a) in self.summary_args.iter().enumerate() {
            if i > 0 {
                j.push(',');
            }
            string(&mut j, Some(a));
        }
        j.push_str("],\"causeKeys\":[");
        for (i, k) in self.cause_keys.iter().enumerate() {
            if i > 0 {
                j.push(',');
            }
            string(&mut j, Some(k));
        }
        j.push_str("],\"notice\":");
        match self.notice() {
            Some(notice) => {
                j.push('{');
                text_fields(&mut j, &notice);
                j.push('}');
            }
            None => j.push_str("null"),
        }
        j.push_str(",\"usage\":");
        match self.usage {
            Some(u) => {
                let _ = write!(j, "{{\"percent\":{},\"source\":", u.percent);
                string(&mut j, Some(u.source.as_str()));
                j.push('}');
            }
            None => j.push_str("null"),
        }
        let readout = self.readout();
        j.push_str(",\"readout\":{");
        text_fields(&mut j, &readout.label);
        j.push_str(",\"details\":[");
        for (i, t) in readout.details.iter().enumerate() {
            if i > 0 {
                j.push(',');
            }
            j.push('{');
            text_fields(&mut j, t);
            j.push('}');
        }
        j.push_str("]}");
        append_telemetry_fields(&mut j, self);
        j.push_str(",\"logLines\":[");
        for (i, line) in self.log_lines.iter().enumerate() {
            if i > 0 {
                j.push(',');
            }
            string(&mut j, Some(line));
        }
        j.push_str("]}");
        j
    }
}

fn ms(ns: u64) -> f64 {
    ns as f64 / 1_000_000.0
}

fn usage_label(qualifier: LabelQualifier, percent: u8) -> Text {
    let pct = percent.to_string();
    match qualifier {
        LabelQualifier::Default => Text {
            key: "Basic.StatusBar.Gpu.Usage",
            args: vec![pct],
            english: format!("GPU: {percent}%"),
        },
        LabelQualifier::Integrated => Text {
            key: "Basic.StatusBar.Gpu.UsageIntegrated",
            args: vec![pct],
            english: format!("iGPU: {percent}%"),
        },
        LabelQualifier::Discrete => Text {
            key: "Basic.StatusBar.Gpu.UsageDiscrete",
            args: vec![pct],
            english: format!("dGPU: {percent}%"),
        },
        LabelQualifier::Indexed(idx) => Text {
            key: "Basic.StatusBar.Gpu.UsageIndexed",
            args: vec![idx.to_string(), pct],
            english: format!("GPU{idx}: {percent}%"),
        },
    }
}

fn unavailable_label(qualifier: LabelQualifier) -> Text {
    match qualifier {
        LabelQualifier::Default => Text {
            key: "Basic.StatusBar.Gpu.Unavailable",
            args: vec![],
            english: "GPU: n/a".to_owned(),
        },
        LabelQualifier::Integrated => Text {
            key: "Basic.StatusBar.Gpu.UnavailableIntegrated",
            args: vec![],
            english: "iGPU: n/a".to_owned(),
        },
        LabelQualifier::Discrete => Text {
            key: "Basic.StatusBar.Gpu.UnavailableDiscrete",
            args: vec![],
            english: "dGPU: n/a".to_owned(),
        },
        LabelQualifier::Indexed(idx) => Text {
            key: "Basic.StatusBar.Gpu.UnavailableIndexed",
            args: vec![idx.to_string()],
            english: format!("GPU{idx}: n/a"),
        },
    }
}

fn append_telemetry_fields(out: &mut String, report: &Report) {
    let caps = report
        .telemetry
        .as_ref()
        .map_or_else(GpuCapabilities::default, |t| t.capabilities);
    out.push_str(",\"capabilities\":");
    append_capabilities(out, caps);
    out.push_str(",\"gpus\":[");
    if let Some(telemetry) = &report.telemetry {
        for (i, gpu) in telemetry.gpus.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            append_gpu_snapshot(out, gpu);
        }
    }
    let _ = write!(
        out,
        "],\"idleDgpuAdvisory\":{},\"offloadSaturationAdvisory\":{}",
        report.idle_dgpu_advisory(),
        report.offload_saturation_advisory()
    );
    out.push_str(",\"crossAdapterTransfer\":");
    match report
        .telemetry
        .as_ref()
        .and_then(|t| t.cross_adapter_transfer.as_ref())
    {
        Some(xfer) => append_cross_adapter_transfer(out, xfer),
        None => out.push_str("null"),
    }
}

fn append_capabilities(out: &mut String, c: GpuCapabilities) {
    let _ = write!(
        out,
        "{{\"multiGpuEnumeration\":{},\"wholeGpuUtilization\":{},\"perProcessUtilization\":{},\"topExternalProcesses\":{},\"engineBreakdown\":",
        c.multi_gpu_enumeration,
        c.whole_gpu_utilization,
        c.per_process_utilization,
        c.top_external_processes,
    );
    append_engine_capabilities(out, c.engine_breakdown);
    let _ = write!(
        out,
        ",\"vramUsage\":{},\"vramBudget\":{},\"idleDgpuDetection\":{},\"gpuPassTimers\":{},\"crossAdapterTransfer\":{},\"scope\":",
        c.vram_usage,
        c.vram_budget,
        c.idle_dgpu_detection,
        c.gpu_pass_timers,
        c.cross_adapter_transfer,
    );
    string(out, Some(c.scope.as_str()));
    out.push('}');
}

fn append_engine_capabilities(out: &mut String, e: EngineCapabilities) {
    let _ = write!(
        out,
        "{{\"render3d\":{},\"compute\":{},\"videoEncode\":{},\"videoDecode\":{},\"videoUnified\":{},\"copy\":{},\"tiler\":{}}}",
        e.render_3d, e.compute, e.video_encode, e.video_decode, e.video_unified, e.copy, e.tiler,
    );
}

fn append_gpu_snapshot(out: &mut String, g: &GpuSnapshot) {
    let _ = write!(out, "{{\"index\":{},\"id\":", g.index);
    string(out, Some(&g.id.display_id()));
    out.push_str(",\"name\":");
    string(out, Some(&g.name));
    out.push_str(",\"vendor\":");
    string(out, Some(g.vendor.as_str()));
    out.push_str(",\"role\":");
    string(out, Some(g.role.as_str()));
    out.push_str(",\"roles\":");
    append_pipeline_roles(out, g.roles);
    out.push_str(",\"utilization\":");
    match g.utilization {
        crate::Utilization::Percent(p) => {
            let _ = write!(out, "{p}");
        }
        crate::Utilization::Unavailable => out.push_str("null"),
    }
    out.push_str(",\"obsUtilization\":");
    opt_u8(out, g.obs_utilization);
    out.push_str(",\"engines\":");
    append_engine_utilization(out, g.engines);
    out.push_str(",\"vram\":");
    match g.vram {
        Some(v) => append_vram(out, v),
        None => out.push_str("null"),
    }
    out.push_str(",\"topProcesses\":[");
    for (i, p) in g.top_processes.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        append_process(out, p);
    }
    out.push_str("],\"backendTag\":");
    string(out, Some(&g.backend_tag));
    out.push('}');
}

fn append_pipeline_roles(out: &mut String, r: GpuPipelineRoles) {
    let _ = write!(
        out,
        "{{\"capture\":{},\"composite\":{},\"encode\":{}}}",
        r.capture, r.composite, r.encode,
    );
}

fn append_engine_utilization(out: &mut String, e: EngineUtilization) {
    out.push_str("{\"render3d\":");
    opt_u8(out, e.render_3d);
    out.push_str(",\"compute\":");
    opt_u8(out, e.compute);
    out.push_str(",\"videoEncode\":");
    opt_u8(out, e.video_encode);
    out.push_str(",\"videoDecode\":");
    opt_u8(out, e.video_decode);
    out.push_str(",\"videoUnified\":");
    opt_u8(out, e.video_unified);
    out.push_str(",\"copy\":");
    opt_u8(out, e.copy);
    out.push_str(",\"tiler\":");
    opt_u8(out, e.tiler);
    out.push('}');
}

fn append_vram(out: &mut String, v: VramMetrics) {
    out.push_str("{\"usedBytes\":");
    opt_u64(out, v.used_bytes);
    out.push_str(",\"totalBytes\":");
    opt_u64(out, v.total_bytes);
    out.push_str(",\"obsUsedBytes\":");
    opt_u64(out, v.obs_used_bytes);
    out.push_str(",\"obsBudgetBytes\":");
    opt_u64(out, v.obs_budget_bytes);
    out.push('}');
}

fn append_process(out: &mut String, p: &ProcessGpuUsage) {
    let _ = write!(out, "{{\"pid\":{},\"name\":", p.pid);
    string(out, Some(&p.name));
    out.push_str(",\"percent\":");
    opt_u8(out, p.percent);
    out.push_str(",\"vramBytes\":");
    opt_u64(out, p.vram_bytes);
    let _ = write!(out, ",\"isSelf\":{}}}", p.is_self);
}

fn append_cross_adapter_transfer(out: &mut String, x: &CrossAdapterTransferStats) {
    out.push_str("{\"sourceAdapter\":");
    string(out, Some(&x.source_adapter.display_id()));
    out.push_str(",\"destAdapter\":");
    string(out, Some(&x.dest_adapter.display_id()));
    let _ = write!(
        out,
        ",\"copyLatencyNs\":{},\"throughputMbS\":{},\"droppedFrames\":{},\"transport\":",
        x.copy_latency_ns, x.throughput_mb_s, x.dropped_frames,
    );
    string(out, Some(&x.transport));
    out.push('}');
}

fn opt_u8(out: &mut String, v: Option<u8>) {
    match v {
        Some(n) => {
            let _ = write!(out, "{n}");
        }
        None => out.push_str("null"),
    }
}

fn opt_u64(out: &mut String, v: Option<u64>) {
    match v {
        Some(n) => {
            let _ = write!(out, "{n}");
        }
        None => out.push_str("null"),
    }
}

/// Append `"text":…,"key":…,"args":[…]` for a localized text.
fn text_fields(out: &mut String, t: &Text) {
    out.push_str("\"text\":");
    string(out, Some(&t.english));
    out.push_str(",\"key\":");
    string(out, Some(t.key));
    out.push_str(",\"args\":[");
    for (i, a) in t.args.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        string(out, Some(a));
    }
    out.push(']');
}

/// Append `s` as a JSON string, or `null`.
fn string(out: &mut String, s: Option<&str>) {
    let Some(s) = s else {
        out.push_str("null");
        return;
    };
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c < ' ' => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

impl State {
    /// `"green"`, `"yellow"` or `"red"`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Green => "green",
            Self::Yellow => "yellow",
            Self::Red => "red",
        }
    }
}

impl Vendor {
    /// `"nvidia"`, `"amd"`, `"intel"` or `"apple"`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Nvidia => "nvidia",
            Self::Amd => "amd",
            Self::Intel => "intel",
            Self::Apple => "apple",
        }
    }

    pub(crate) fn display(self) -> &'static str {
        match self {
            Self::Nvidia => "NVIDIA",
            Self::Amd => "AMD",
            Self::Intel => "Intel",
            Self::Apple => "Apple",
        }
    }
}
