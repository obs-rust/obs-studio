#include "frontend/build/frontend-gpu-status.pch.hpp"

namespace GpuStatus {

bool Available()
{
#ifdef OBS_GPU_STATUS
	return true;
#else
	return false;
#endif
}

#ifdef OBS_GPU_STATUS
/* The locale string for `key` with %1, %2, ... filled from `args`, or
 * `english` (from Rust) if the locale has no such key (#945). */
static QString Localized(const QJsonValue &key, const QJsonArray &args, const QString &english)
{
	const char *text = nullptr;
	if (!key.isString() || !App()->TranslateString(key.toString().toUtf8().constData(), &text) || !text) {
		return english;
	}
	QString out = QString::fromUtf8(text);
	for (const auto arg : args) {
		out = out.arg(arg.toString());
	}
	return out;
}

static std::optional<int> OptInt(const QJsonValue &v)
{
	return v.isDouble() ? std::optional<int>(v.toInt()) : std::nullopt;
}

static std::optional<uint64_t> OptU64(const QJsonValue &v)
{
	if (!v.isDouble()) {
		return std::nullopt;
	}
	const double d = v.toDouble();
	return d >= 0.0 ? std::optional<uint64_t>(static_cast<uint64_t>(d)) : std::nullopt;
}

static void ParseTelemetryModel(const QJsonObject &obj, Info &info)
{
	auto &m = info.model;
	m.adapter = info.adapter.toStdString();
	m.summary = info.summary.toStdString();
	for (const QString &d : std::as_const(info.details)) {
		m.details.push_back(d.toStdString());
	}
	for (const QString &c : std::as_const(info.causes)) {
		m.causes.push_back(c.toStdString());
	}
	for (const QString &l : std::as_const(info.logLines)) {
		m.logLines.push_back(l.toStdString());
	}

	m.idleDgpuAdvisory = obj["idleDgpuAdvisory"].toBool(false);
	m.offloadSaturationAdvisory = obj["offloadSaturationAdvisory"].toBool(false);
	if (obj["crossAdapterTransfer"].isObject()) {
		const QJsonObject xo = obj["crossAdapterTransfer"].toObject();
		GpuStatusViewModel::CrossAdapterTransferSummary xfer;
		xfer.sourceAdapter = xo["sourceAdapter"].toString().toStdString();
		xfer.destAdapter = xo["destAdapter"].toString().toStdString();
		xfer.copyLatencyNs = static_cast<uint64_t>(std::max(0.0, xo["copyLatencyNs"].toDouble(0.0)));
		xfer.throughputMbS = xo["throughputMbS"].toDouble(0.0);
		xfer.droppedFrames = static_cast<uint64_t>(std::max(0.0, xo["droppedFrames"].toDouble(0.0)));
		xfer.transport = xo["transport"].toString().toStdString();
		m.crossAdapterTransfer = std::move(xfer);
	}

	const QJsonObject caps = obj["capabilities"].toObject();
	m.capabilities.multiGpuEnumeration = caps["multiGpuEnumeration"].toBool(false);
	m.capabilities.wholeGpuUtilization = caps["wholeGpuUtilization"].toBool(false);
	m.capabilities.perProcessUtilization = caps["perProcessUtilization"].toBool(false);
	m.capabilities.topExternalProcesses = caps["topExternalProcesses"].toBool(false);
	m.capabilities.vramUsage = caps["vramUsage"].toBool(false);
	m.capabilities.vramBudget = caps["vramBudget"].toBool(false);
	m.capabilities.idleDgpuDetection = caps["idleDgpuDetection"].toBool(false);
	m.capabilities.gpuPassTimers = caps["gpuPassTimers"].toBool(false);
	m.capabilities.crossAdapterTransfer = caps["crossAdapterTransfer"].toBool(false);
	if (caps["scope"].isString()) {
		m.capabilities.scope = caps["scope"].toString().toStdString();
	}

	const QJsonObject engCaps = caps["engineBreakdown"].toObject();
	m.capabilities.engines.render3d = engCaps["render3d"].toBool(false);
	m.capabilities.engines.compute = engCaps["compute"].toBool(false);
	m.capabilities.engines.videoEncode = engCaps["videoEncode"].toBool(false);
	m.capabilities.engines.videoDecode = engCaps["videoDecode"].toBool(false);
	m.capabilities.engines.videoUnified = engCaps["videoUnified"].toBool(false);
	m.capabilities.engines.copy = engCaps["copy"].toBool(false);
	m.capabilities.engines.tiler = engCaps["tiler"].toBool(false);

	const QJsonArray gpusArr = obj["gpus"].toArray();
	for (const auto value : gpusArr) {
		const QJsonObject g = value.toObject();
		GpuStatusViewModel::AdapterSnapshot snap;
		snap.index = g["index"].toInt(0);
		snap.id = g["id"].toString().toStdString();
		snap.name = g["name"].toString().toStdString();
		snap.vendor = g["vendor"].toString().toStdString();
		snap.role = g["role"].toString().toStdString();
		const QJsonObject roles = g["roles"].toObject();
		snap.roles.capture = roles["capture"].toBool(false);
		snap.roles.composite = roles["composite"].toBool(false);
		snap.roles.encode = roles["encode"].toBool(false);
		snap.utilization = OptInt(g["utilization"]);
		snap.obsUtilization = OptInt(g["obsUtilization"]);

		const QJsonObject eng = g["engines"].toObject();
		snap.engines.render3d = OptInt(eng["render3d"]);
		snap.engines.compute = OptInt(eng["compute"]);
		snap.engines.videoEncode = OptInt(eng["videoEncode"]);
		snap.engines.videoDecode = OptInt(eng["videoDecode"]);
		snap.engines.videoUnified = OptInt(eng["videoUnified"]);
		snap.engines.copy = OptInt(eng["copy"]);
		snap.engines.tiler = OptInt(eng["tiler"]);

		if (g["vram"].isObject()) {
			const QJsonObject v = g["vram"].toObject();
			GpuStatusViewModel::VramMetrics vm;
			vm.usedBytes = OptU64(v["usedBytes"]);
			vm.totalBytes = OptU64(v["totalBytes"]);
			vm.obsUsedBytes = OptU64(v["obsUsedBytes"]);
			vm.obsBudgetBytes = OptU64(v["obsBudgetBytes"]);
			snap.vram = vm;
		}

		const QJsonArray topProcs = g["topProcesses"].toArray();
		for (const auto pv : topProcs) {
			const QJsonObject p = pv.toObject();
			GpuStatusViewModel::ProcessUsage pu;
			pu.pid = static_cast<uint32_t>(std::max(0, p["pid"].toInt(0)));
			pu.name = p["name"].toString().toStdString();
			pu.percent = OptInt(p["percent"]);
			pu.vramBytes = OptU64(p["vramBytes"]);
			pu.isSelf = p["isSelf"].toBool(false);
			snap.topProcesses.push_back(std::move(pu));
		}

		snap.backendTag = g["backendTag"].toString().toStdString();
		m.gpus.push_back(std::move(snap));
	}
}

static Info Parse(int state, const char *json)
{
	Info info;
	info.state = state == 0 ? State::Green : state == 1 ? State::Yellow : State::Red;
	info.json = json ? json : "null";

	QJsonObject obj = QJsonDocument::fromJson(QByteArray(info.json.c_str())).object();
	info.adapter = obj["adapter"].toString();
	info.summary = Localized(obj["summaryKey"], obj["summaryArgs"].toArray(), obj["summary"].toString());
	QJsonObject readout = obj["readout"].toObject();
	info.label = Localized(readout["key"], readout["args"].toArray(), readout["text"].toString());
	const QJsonArray detailsArr = readout["details"].toArray();
	for (const auto value : detailsArr) {
		QJsonObject detail = value.toObject();
		info.details << Localized(detail["key"], detail["args"].toArray(), detail["text"].toString());
	}
	QJsonArray causes = obj["causes"].toArray();
	QJsonArray causeKeys = obj["causeKeys"].toArray();
	for (qsizetype i = 0; i < causes.size(); i++) {
		info.causes << Localized(causeKeys.at(i), {}, causes.at(i).toString());
	}
	const QJsonObject notice = obj["notice"].toObject();
	info.notice = Localized(notice["key"], notice["args"].toArray(), notice["text"].toString());
	const QJsonArray logLinesArr = obj["logLines"].toArray();
	for (const auto line : logLinesArr) {
		info.logLines << line.toString();
	}
	const QJsonArray detectedGpusArr = obj["detectedGpus"].toArray();
	for (const auto value : detectedGpusArr) {
		QJsonObject gpu = value.toObject();
		QString name = gpu["name"].toString();
		if (name.isEmpty()) {
			name = gpu["vendor"].toString().toUpper() + " " + gpu["deviceId"].toString();
		}
		if (!gpu["renderNode"].toBool()) {
			name += " (no render node)";
		}
		info.gpus << name;
	}
	ParseTelemetryModel(obj, info);
	return info;
}
#endif

GpuStatusViewModel::Strings LocalizedStrings()
{
	GpuStatusViewModel::Strings s;
	const auto tr = [](const char *key, const std::string &fallback) -> std::string {
		const char *text = nullptr;
		if (App() && App()->TranslateString(key, &text) && text && *text) {
			return std::string(text);
		}
		return fallback;
	};
	s.badgeObs = tr("Basic.StatusBar.GpuInspector.Badge.Obs", s.badgeObs);
	s.badgeObsActive = tr("Basic.StatusBar.GpuInspector.Badge.ObsActive", s.badgeObsActive);
	s.badgeCapture = tr("Basic.StatusBar.GpuInspector.Badge.Capture", s.badgeCapture);
	s.badgeComposite = tr("Basic.StatusBar.GpuInspector.Badge.Composite", s.badgeComposite);
	s.badgeEncode = tr("Basic.StatusBar.GpuInspector.Badge.Encode", s.badgeEncode);
	s.roleIntegrated = tr("Basic.StatusBar.GpuInspector.Role.Integrated", s.roleIntegrated);
	s.roleDiscrete = tr("Basic.StatusBar.GpuInspector.Role.Discrete", s.roleDiscrete);
	s.engine3d = tr("Basic.StatusBar.GpuInspector.Engine.3D", s.engine3d);
	s.engineRenderer = tr("Basic.StatusBar.GpuInspector.Engine.Renderer", s.engineRenderer);
	s.engineTiler = tr("Basic.StatusBar.GpuInspector.Engine.Tiler", s.engineTiler);
	s.engineCompute = tr("Basic.StatusBar.GpuInspector.Engine.Compute", s.engineCompute);
	s.engineVideoEncode = tr("Basic.StatusBar.GpuInspector.Engine.VideoEncode", s.engineVideoEncode);
	s.engineVideoDecode = tr("Basic.StatusBar.GpuInspector.Engine.VideoDecode", s.engineVideoDecode);
	s.engineVideoUnified = tr("Basic.StatusBar.GpuInspector.Engine.VideoUnified", s.engineVideoUnified);
	s.engineCopy = tr("Basic.StatusBar.GpuInspector.Engine.Copy", s.engineCopy);
	s.scopeSameUser = tr("Basic.StatusBar.GpuInspector.Scope.SameUser", s.scopeSameUser);
	s.scopeSandboxed = tr("Basic.StatusBar.GpuInspector.Scope.Sandboxed", s.scopeSandboxed);
	s.scopeExcludesMediaEngine =
		tr("Basic.StatusBar.GpuInspector.Scope.ExcludesMediaEngine", s.scopeExcludesMediaEngine);
	s.scopeUnavailable = tr("Basic.StatusBar.GpuInspector.Scope.Unavailable", s.scopeUnavailable);
	s.idleDgpuTooltip = tr("Basic.StatusBar.GpuInspector.IdleDgpu.Tooltip", s.idleDgpuTooltip);
	s.offloadSaturationTooltip =
		tr("Basic.StatusBar.GpuInspector.Offload.SaturationTooltip", s.offloadSaturationTooltip);
	s.offloadActiveBadge = tr("Basic.StatusBar.GpuInspector.Offload.Active", s.offloadActiveBadge);
	s.offloadInactiveBadge = tr("Basic.StatusBar.GpuInspector.Offload.Inactive", s.offloadInactiveBadge);
	s.offloadLatencyLabel = tr("Basic.StatusBar.GpuInspector.Offload.Latency", s.offloadLatencyLabel);
	s.offloadThroughputLabel = tr("Basic.StatusBar.GpuInspector.Offload.Throughput", s.offloadThroughputLabel);
	s.offloadDroppedLabel = tr("Basic.StatusBar.GpuInspector.Offload.Dropped", s.offloadDroppedLabel);
	s.offloadAutoTarget = tr("Basic.StatusBar.GpuInspector.Offload.AutoTarget", s.offloadAutoTarget);
	s.offloadPolicyAuto = tr("Basic.StatusBar.GpuInspector.Offload.PolicyAuto", s.offloadPolicyAuto);
	s.offloadPolicyRaw = tr("Basic.StatusBar.GpuInspector.Offload.PolicyRaw", s.offloadPolicyRaw);
	s.offloadPolicyYuv = tr("Basic.StatusBar.GpuInspector.Offload.PolicyYuv", s.offloadPolicyYuv);
	s.vramBudgetHigh = tr("Basic.StatusBar.GpuInspector.Vram.BudgetHigh", s.vramBudgetHigh);
	s.tooltipFooter = tr("Basic.StatusBar.GpuInspector.Tooltip.Footer", s.tooltipFooter);
	s.totalPrefix = tr("Basic.StatusBar.GpuInspector.Label.Total", s.totalPrefix);
	s.wholeGpuPrefix = tr("Basic.StatusBar.GpuInspector.Label.WholeGpu", s.wholeGpuPrefix);
	s.obsPrefix = tr("Basic.StatusBar.GpuInspector.Label.Obs", s.obsPrefix);
	s.otherPrefix = tr("Basic.StatusBar.GpuInspector.Label.Other", s.otherPrefix);
	s.vramPrefix = tr("Basic.StatusBar.GpuInspector.Label.Vram", s.vramPrefix);
	return s;
}

#ifdef OBS_GPU_STATUS
typedef const unsigned char *(*GlGetStringFn)(unsigned int);
static constexpr unsigned int GL_VENDOR_ENUM = 0x1F00;
static constexpr unsigned int GL_RENDERER_ENUM = 0x1F01;

struct AdapterSearch {
	uint32_t id;
	std::string name;
};

/* "Loading up D3D11 on adapter <name> (<index>)": the adapter libobs-d3d11
 * opened. Its device_enum_adapters skips Microsoft's Basic Render Driver
 * (WARP), so on a machine rendering with WARP only the log names it. */
static std::mutex loggedD3DAdapterMutex;
static std::string loggedD3DAdapter;

static void RememberD3DAdapter(const char *line)
{
	static constexpr char prefix[] = "Loading up D3D11 on adapter ";
	const char *start = strstr(line, prefix);
	if (!start) {
		return;
	}
	std::string name(start + sizeof(prefix) - 1);
	size_t paren = name.rfind(" (");
	if (paren != std::string::npos) {
		name.resize(paren);
	}
	std::lock_guard<std::mutex> lock(loggedD3DAdapterMutex);
	loggedD3DAdapter = name;
}

static bool FindAdapter(void *param, const char *name, uint32_t id)
{
	auto *search = static_cast<AdapterSearch *>(param);
	if (id != search->id) {
		return true;
	}
	search->name = name ? name : "";
	return false;
}

/* The active adapter as libobs logs it ("Loading up OpenGL on adapter ..."),
 * not gs_get_device_name(), which only names the API ("OpenGL"). Call with
 * the graphics context entered. */
static std::string ActiveAdapterName()
{
	if (gs_get_device_type() == GS_DEVICE_OPENGL) {
		static auto glGetStringFn = reinterpret_cast<GlGetStringFn>(GetGlGetStringProc());
		if (glGetStringFn) {
			const char *vendor = reinterpret_cast<const char *>(glGetStringFn(GL_VENDOR_ENUM));
			const char *renderer = reinterpret_cast<const char *>(glGetStringFn(GL_RENDERER_ENUM));
			if (renderer && *renderer) {
				return vendor && *vendor ? std::string(vendor) + " " + renderer : std::string(renderer);
			}
		}
	} else {
		obs_video_info ovi = {};
		if (obs_get_video_info(&ovi)) {
			AdapterSearch search = {ovi.adapter, ""};
			gs_enum_adapters(FindAdapter, &search);
			if (!search.name.empty()) {
				return search.name;
			}
		}
		std::lock_guard<std::mutex> lock(loggedD3DAdapterMutex);
		if (!loggedD3DAdapter.empty()) {
			return loggedD3DAdapter;
		}
	}
	const char *api = gs_get_device_name();
	return api ? api : "";
}
#endif

#ifdef OBS_GPU_STATUS
/* The active adapter, read once: libobs keeps its graphics device across
 * video resets, and the label refreshes every second, which must not enter
 * graphics against the render thread each time (#1025). */
static std::mutex adapterMutex;
static bool adapterRead = false;
static bool haveAdapter = false;
static std::string adapterName;

/* False when graphics init failed. */
static bool CurrentAdapter(std::string &adapter)
{
	std::lock_guard<std::mutex> lock(adapterMutex);
	if (!adapterRead) {
		obs_enter_graphics();
		haveAdapter = gs_get_device_name() != nullptr;
		if (haveAdapter) {
			adapterName = ActiveAdapterName();
		}
		obs_leave_graphics();
		adapterRead = true;
	}
	adapter = adapterName;
	return haveAdapter;
}

/* Tell the sampler which adapter OBS renders on (#1020): adapter 0 of
 * gs_enum_adapters is the EGL display's render node on Linux, and
 * obs_video_info.adapter the DXGI index on Windows. macOS needs neither. */
static void StartUsageSampler()
{
	AdapterSearch search = {0, ""};
	obs_enter_graphics();
	if (gs_get_device_name() && gs_get_device_type() == GS_DEVICE_OPENGL) {
		gs_enum_adapters(FindAdapter, &search);
	}
	obs_leave_graphics();

	obs_video_info ovi = {};
	int adapterIndex = obs_get_video_info(&ovi) ? (int)ovi.adapter : -1;
	obs_gpu_status_usage_start(search.name.empty() ? nullptr : search.name.c_str(), adapterIndex);
}
#endif

void OnLogLine(const char *line)
{
#ifdef OBS_GPU_STATUS
	RememberD3DAdapter(line);
	obs_gpu_status_log_line(line);
#else
	(void)line;
#endif
}

void Sample()
{
#ifdef OBS_GPU_STATUS
	obs_gpu_status_sample(obs_get_average_frame_time_ns());
#endif
}

Info Query()
{
#ifdef OBS_GPU_STATUS
	std::string adapter;
	bool rendering = CurrentAdapter(adapter);

	int state = 2;
	char *json = obs_gpu_status_report(rendering ? adapter.c_str() : nullptr, obs_get_frame_interval_ns(), &state);
	Info info = Parse(state, json);
	obs_gpu_status_free(json);

	// The sampling thread's log lines (#1022), logged once by whoever asks first.
	if (char *log = obs_gpu_status_take_log()) {
		const QStringList lines = QString::fromUtf8(log).split('\n', Qt::SkipEmptyParts);
		for (const QString &line : lines) {
			blog(LOG_WARNING, "%s", line.toUtf8().constData());
		}
		obs_gpu_status_free(log);
	}
	return info;
#else
	return Info();
#endif
}

#ifdef OBS_GPU_STATUS
static void GetGpuStatusProc(void *, calldata_t *cd)
{
	Info info = Query();
	calldata_set_string(cd, "json", info.json.c_str());
}

static void PublishGpuOffloadProc(void *, calldata_t *cd)
{
	const char *src = calldata_string(cd, "source_adapter_id");
	const char *dst = calldata_string(cd, "dest_adapter_id");
	const char *transport = calldata_string(cd, "transport");
	const long long latency = calldata_int(cd, "copy_latency_ns");
	const double throughput = calldata_float(cd, "throughput_mb_s");
	const long long dropped = calldata_int(cd, "dropped_offloads");
	obs_gpu_status_publish_offload(src, dst, transport, latency > 0 ? static_cast<uint64_t>(latency) : 0ULL,
				       throughput, dropped > 0 ? static_cast<uint64_t>(dropped) : 0ULL);
}

static void ClearGpuOffloadProc(void *, calldata_t *)
{
	obs_gpu_status_clear_offload();
}
#endif

GpuStatusViewModel::OffloadConfig LoadOffloadConfig()
{
	GpuStatusViewModel::OffloadConfig cfg;
	config_t *userCfg = App() ? App()->GetUserConfig() : nullptr;
	if (!userCfg) {
		return cfg;
	}
	cfg.enabled = config_get_bool(userCfg, "Video", "GpuOffloadEnabled");
	if (const char *target = config_get_string(userCfg, "Video", "GpuOffloadTargetAdapter"); target && *target) {
		cfg.targetAdapterId = target;
	}
	if (const char *policy = config_get_string(userCfg, "Video", "GpuOffloadPolicy"); policy && *policy) {
		cfg.policy = policy;
	}
	return cfg;
}

void SaveOffloadConfig(const GpuStatusViewModel::OffloadConfig &config)
{
	config_t *userCfg = App() ? App()->GetUserConfig() : nullptr;
	if (!userCfg) {
		return;
	}
	config_set_bool(userCfg, "Video", "GpuOffloadEnabled", config.enabled);
	config_set_string(userCfg, "Video", "GpuOffloadTargetAdapter", config.targetAdapterId.c_str());
	config_set_string(userCfg, "Video", "GpuOffloadPolicy", config.policy.c_str());
	config_save_safe(userCfg, "tmp", nullptr);
}

void ApplyOffloadEncoderSettings(obs_data_t *settings)
{
	if (!settings) {
		return;
	}
	const auto patch = GpuStatusViewModel::BuildOffloadEncoderSettingsPatch(LoadOffloadConfig());
	if (patch.enabled.has_value()) {
		obs_data_set_bool(settings, "gpu_offload_enabled", *patch.enabled);
	}
	if (patch.policy.has_value()) {
		obs_data_set_string(settings, "gpu_offload_policy", patch.policy->c_str());
	}
	if (patch.luid.has_value()) {
		obs_data_set_int(settings, "gpu_offload_luid", static_cast<long long>(*patch.luid));
	}
	if (patch.device.has_value()) {
		obs_data_set_string(settings, "gpu_offload_device", patch.device->c_str());
	}
}

void Prefetch()
{
#ifdef OBS_GPU_STATUS
	obs_gpu_status_prefetch();
#endif
}

void Init()
{
#ifdef OBS_GPU_STATUS
	static bool registered = false;
	if (!registered) {
		proc_handler_t *ph = obs_get_proc_handler();
		proc_handler_add(ph, "void get_gpu_status(out string json)", GetGpuStatusProc, nullptr);
		proc_handler_add(ph,
				 "void gpu_offload_publish(in string source_adapter_id, in string dest_adapter_id, "
				 "in string transport, in int copy_latency_ns, in float throughput_mb_s, "
				 "in int dropped_offloads)",
				 PublishGpuOffloadProc, nullptr);
		proc_handler_add(ph, "void gpu_offload_clear()", ClearGpuOffloadProc, nullptr);
		registered = true;
	}
	StartUsageSampler();

	Info info = Query();
	if (info.state == State::Green) {
		blog(LOG_INFO, "GPU acceleration: green: %s", info.summary.toUtf8().constData());
		return;
	}

	const char *color = info.state == State::Yellow ? "YELLOW" : "RED";
	blog(LOG_WARNING, "==== GPU acceleration: %s ====", color);
	blog(LOG_WARNING, "%s", info.summary.toUtf8().constData());
	for (const QString &gpu : std::as_const(info.gpus)) {
		blog(LOG_WARNING, "  detected GPU: %s", gpu.toUtf8().constData());
	}
	for (const QString &cause : std::as_const(info.causes)) {
		blog(LOG_WARNING, "  possible cause: %s", cause.toUtf8().constData());
	}
	if (!info.notice.isEmpty()) {
		blog(LOG_WARNING, "  note: %s", info.notice.toUtf8().constData());
	}
#endif
}

} // namespace GpuStatus
