/******************************************************************************
    Copyright (C) 2025-2026 pkv <pkv@obsproject.com>
    This file is part of obs-vst3.
    It uses the Steinberg VST3 SDK, which is licensed under MIT license.
    See https://github.com/steinbergmedia/vst3sdk for details.
    This program is free software: you can redistribute it and/or modify
    it under the terms of the GNU General Public License as published by
    the Free Software Foundation, either version 3 of the License, or
    (at your option) any later version.
    This program is distributed in the hope that it will be useful,
    but WITHOUT ANY WARRANTY; without even the implied warranty of
    MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
    GNU General Public License for more details.
    You should have received a copy of the GNU General Public License
    along with this program.  If not, see <http://www.gnu.org/licenses/>.
******************************************************************************/

#include "plugins/obs-vst3/build/obs-vst3.core.pch.hpp"

#define MT_ obs_module_text
constexpr auto S_PLUGIN = "vst3_plugin";
constexpr auto S_EDITOR = "vst3_open_gui";
constexpr auto S_ERR = "vst3_error";
constexpr auto S_NOGUI = "vst3_noview";
constexpr auto S_RESCAN = "vst3_rescan";
constexpr auto S_SCAN = "vst3_scan";
constexpr auto S_SIDECHAIN_SOURCE = "sidechain_source";

#define TEXT_EDITOR MT_("VST3.Button")
#define TEXT_ERR MT_("VST3.Failure")
#define TEXT_NOGUI MT_("VST3.NOGUI")
#define TEXT_PLUGIN MT_("VST3.Plugin")
#define TEXT_RESCAN MT_("VST3.Rescan")
#define TEXT_SCAN MT_("VST3.Scanning")
#define TEXT_SIDECHAIN_SOURCE  MT_("VST3.SidechainSource")

// --------------------------------------------------------
#define do_log(level, format, ...) \
	blog(level, "[VST3 filter ('%s')]: " format, obs_source_get_name(filterData->context), ## __VA_ARGS__)

#define warnvst3(format, ...) do_log(LOG_WARNING, format, ## __VA_ARGS__)
#define infovst3(format, ...) do_log(LOG_INFO, format, ## __VA_ARGS__)

#ifdef _DEBUG
#define debugvst3(format, ...) do_log(LOG_DEBUG, format, ## __VA_ARGS__)
#endif
// --------------------------------------------------------

struct vst3_audio_info {
	uint32_t frames;
	uint64_t timestamp;
};

struct sidechain_prop_info {
	obs_property_t *sources;
	obs_source_t *parent;
};
// ----------------- global host & runloop ----------------
namespace {
std::unique_ptr<VST3HostApp> gHostApp;
} // namespace

VST3HostApp *getHostApp() noexcept
{
	return gHostApp.get();
}

bool loadHost()
{
	const VST3Backend backend = vst3_host_backend();

	if (backend == VST3Backend::Unknown || backend == VST3Backend::Wayland) {
		blog(LOG_WARNING, "[VST3 Host] Unsupported platform");
		return false;
	}

	gHostApp = std::make_unique<VST3HostApp>(backend);
	vst3_attach_run_loop(*gHostApp);

	return true;
}

void unloadHost()
{
	if (gHostApp) {
		vst3_detach_run_loop(*gHostApp);
	}

	gHostApp.reset();
}
// -------------------- initial scanning ------------------
#ifdef OBS_VST3_RUST_HOST
static AtomicSharedPtr<CatalogState> rustCatalog;
#else
VST3Scanner *list;
#endif
std::atomic<bool> vst3ScanDone;
static std::thread vst3ScanThread;
os_process_pipe_t *vst3ScanPipe;

static os_process_pipe_t *start_pipe(const char *jsonpath)
{
	char *exe = os_get_executable_path_ptr(vst3_scanner_executable());
	os_process_args_t *args = os_process_args_create(exe);
	bfree(exe);

	os_process_args_add_arg(args, jsonpath);

	os_process_pipe_t *pipe = os_process_pipe_create2(args, "r");
	os_process_args_destroy(args);
	return pipe;
}

static bool vst3JSONLoad()
{
	char *path = obs_module_config_path("vst3list.json");
	if (!path) {
		return false;
	}

	obs_data_t *root = obs_data_create_from_json_file_safe(path, "bak");
	bfree(path);
	if (!root) {
		return false;
	}

	obs_data_array_t *jsonPluginList = obs_data_get_array(root, "plugins");
	if (!jsonPluginList) {
		obs_data_release(root);
		return false;
	}

#ifdef OBS_VST3_RUST_HOST
	auto *builder = vst3_filter_catalog_begin();
#else
	list->pluginList.clear();
	list->classCount.clear();
#endif

	size_t jsonPluginNumber = obs_data_array_count(jsonPluginList);
	for (size_t i = 0; i < jsonPluginNumber; ++i) {
		obs_data_t *obj = obs_data_array_item(jsonPluginList, i);
#ifdef OBS_VST3_RUST_HOST
		vst3_filter_catalog_add(builder, obs_data_get_string(obj, "id"), obs_data_get_string(obj, "path"),
					obs_data_get_string(obj, "name"), obs_data_get_string(obj, "pluginName"),
					obs_data_get_bool(obj, "isFX"));
		obs_data_release(obj);
#else
		VST3ClassInfo classInfo;

		classInfo.name = obs_data_get_string(obj, "name");
		classInfo.id = obs_data_get_string(obj, "id");
		classInfo.path = obs_data_get_string(obj, "path");
		classInfo.pluginName = obs_data_get_string(obj, "pluginName");
		classInfo.discardable = obs_data_get_bool(obj, "discardable");
		classInfo.isFX = obs_data_get_bool(obj, "isFX");

		obs_data_release(obj);

		if (classInfo.path.empty()) {
			continue;
		}

		try {
			if (!std::filesystem::exists(std::filesystem::u8path(classInfo.path))) {
				continue;
			}
		} catch (const std::filesystem::filesystem_error &e) {
			blog(LOG_ERROR, "[VST3 Scanner] Cannot access %s: %s", classInfo.path.c_str(), e.what());
			continue;
		}

		++list->classCount[classInfo.path];
		list->pluginList.push_back(std::move(classInfo));
#endif
	}
	obs_data_array_release(jsonPluginList);
	obs_data_release(root);

#ifdef OBS_VST3_RUST_HOST
	std::shared_ptr<CatalogState> catalog(vst3_filter_catalog_finish(builder), vst3_filter_catalog_destroy);
	std::atomic_store(&rustCatalog, catalog);
#else
	list->sort();
#endif

	return true;
}

static void getScanResult(obs_source_t *src)
{
	// A plug-in can fill the scanner's stderr pipe before the status
	// arrives. Drain it while reading stdout.
	std::string scanInfo;
	std::thread stderrReader([&scanInfo] {
		constexpr size_t maxDiagnostics = 16384;
		uint8_t data[4096];
		while (size_t len = os_process_pipe_read_err(vst3ScanPipe, data, sizeof(data))) {
			len = std::min(len, maxDiagnostics - scanInfo.size());
			scanInfo.append(reinterpret_cast<const char *>(data), len);
		}
	});
	uint8_t data[64];
	std::string status;
	bool scanCompleted = false;
	bool noVst3 = false;

	while (size_t len = os_process_pipe_read(vst3ScanPipe, data, sizeof(data))) {
		status.append(reinterpret_cast<const char *>(data), len);
		scanCompleted = scanCompleted || status.find("VST3_SCAN_DONE\n") != std::string::npos ||
				status.find("VST3_SCAN_DONE\r\n") != std::string::npos;
		noVst3 = noVst3 || status.find("NO_VST3\n") != std::string::npos ||
			 status.find("NO_VST3\r\n") != std::string::npos;
		// Keep enough output to detect a marker that straddles two reads.
		constexpr size_t trailingStatus = sizeof("VST3_SCAN_DONE\r\n") - 2;
		if (status.size() > trailingStatus) {
			status.erase(0, status.size() - trailingStatus);
		}
	}
	stderrReader.join();
	if (!scanCompleted && !noVst3) {
		blog(LOG_ERROR, "[VST3 Scanner] Pipe closed before result");
	}

	bool ready = false;
	if (noVst3) {
#ifdef OBS_VST3_RUST_HOST
		std::atomic_store(&rustCatalog, std::shared_ptr<CatalogState>{});
		blog(LOG_INFO, "OBS-VST3: install VST3s before using this plugin.");
#else
		list->pluginList.clear();
		list->classCount.clear();
#endif
		ready = true;
	} else if (scanCompleted) {
		ready = vst3JSONLoad();
		if (!ready) {
			blog(LOG_ERROR, "[VST3 Scanner] Failed to load VST3 list");
		}
	}

	if (ready) {
		blog(LOG_INFO, "[VST3 Scanner] Available plugins:");
#ifdef OBS_VST3_RUST_HOST
		const auto catalog = std::atomic_load(&rustCatalog);
		vst3_filter_catalog_choices(catalog.get(), nullptr, [](void *, const char *name, const char *) {
			blog(LOG_INFO, "[VST3 Scanner]   %s", name);
		});
#else
		for (const auto &plugin : list->pluginList) {
			if (!plugin.isFX) {
				continue;
			}
			blog(LOG_INFO, "[VST3 Scanner]   %s", plugin.name.c_str());
		}
#endif
	}

	if (!scanInfo.empty()) {
		blog(LOG_INFO, "%s", scanInfo.c_str());
	}

	os_process_pipe_destroy(vst3ScanPipe);
	vst3ScanPipe = nullptr;

	vst3ScanDone.store(true, std::memory_order_release);
	if (src) {
		obs_source_update_properties(src);
		obs_source_release(src);
	}
}

bool retrieveVst3List(obs_source_t *src)
{
	vst3ScanDone.store(false, std::memory_order_relaxed);
#ifndef OBS_VST3_RUST_HOST
	list = new VST3Scanner();
	if (!list->hasVST3()) {
		vst3ScanDone.store(true, std::memory_order_release);
		blog(LOG_INFO, "OBS-VST3: install VST3s before using this plugin.");
		return false;
	}
#endif
	char *path = obs_module_config_path(nullptr);
	os_mkdirs(path);
	bfree(path);

	char *filepath = obs_module_config_path("vst3list.json");

	vst3ScanPipe = start_pipe(filepath);
	bfree(filepath);
	if (!vst3ScanPipe) {
		blog(LOG_ERROR, "[VST3 Scanner] Could not start scanner");
		vst3ScanDone.store(true, std::memory_order_release);
		return false;
	}

	vst3ScanThread = std::thread(getScanResult, obs_source_get_ref(src));

	return true;
}

void freeVst3List()
{
	if (vst3ScanThread.joinable()) {
		vst3ScanThread.join();
	}
#ifdef OBS_VST3_RUST_HOST
	std::atomic_store(&rustCatalog, std::shared_ptr<CatalogState>{});
#else
	delete list;
	list = nullptr;
#endif
}

#ifdef OBS_VST3_RUST_HOST
using FilterStatePtr = std::unique_ptr<FilterState, decltype(&vst3_filter_state_destroy)>;

std::string toHex(const std::vector<uint8_t> &data)
{
	const FilterStatePtr encoded(vst3_filter_state_transcode(data.data(), data.size(), true),
				     vst3_filter_state_destroy);
	size_t size = 0;
	const auto *bytes = vst3_filter_state_bytes(encoded.get(), &size);
	return size ? std::string(reinterpret_cast<const char *>(bytes), size) : std::string{};
}

std::vector<uint8_t> fromHex(const std::string &hex)
{
	const FilterStatePtr decoded(vst3_filter_state_transcode(reinterpret_cast<const uint8_t *>(hex.data()),
								 hex.size(), false),
				     vst3_filter_state_destroy);
	if (!decoded) {
		blog(LOG_INFO, "Corrupted VST3 settings.");
		return {};
	}
	size_t size = 0;
	const auto *bytes = vst3_filter_state_bytes(decoded.get(), &size);
	return size ? std::vector<uint8_t>(bytes, bytes + size) : std::vector<uint8_t>{};
}
#else
static bool isValidHex(const std::string &hex)
{
	if (hex.empty()) {
		return false;
	}

	if ((hex.size() & 1) != 0) {
		return false;
	}

	for (char c : hex) {
		if (!((c >= '0' && c <= '9') || (c >= 'a' && c <= 'f') || (c >= 'A' && c <= 'F'))) {
			return false;
		}
	}
	return true;
}

std::string toHex(const std::vector<uint8_t> &data)
{
	std::ostringstream oss;
	for (auto b : data) {
		oss << std::hex << std::setw(2) << std::setfill('0') << static_cast<int>(b);
	}

	return oss.str();
}

std::vector<uint8_t> fromHex(const std::string &hex)
{
	if (!isValidHex(hex)) {
		blog(LOG_INFO, "Corrupted VST3 settings.");
		return {};
	}

	std::vector<uint8_t> data;
	for (size_t i = 0; i + 1 < hex.size(); i += 2) {
		data.push_back(static_cast<uint8_t>(std::stoi(hex.substr(i, 2), nullptr, 16)));
	}

	return data;
}

#endif

Steinberg::Vst::SpeakerArrangement obsToVst3SpeakerArrangement(speaker_layout layout)
{
	switch (layout) {
	case SPEAKERS_MONO:
		return Steinberg::Vst::SpeakerArr::kMono;
	case SPEAKERS_STEREO:
		return Steinberg::Vst::SpeakerArr::kStereo;
	case SPEAKERS_2POINT1:
		return Steinberg::Vst::SpeakerArr::kStereo | kSpeakerLfe;
	case SPEAKERS_4POINT0:
		return Steinberg::Vst::SpeakerArr::k40Music;
	case SPEAKERS_4POINT1:
		return Steinberg::Vst::SpeakerArr::k41Music;
	case SPEAKERS_5POINT1:
		return Steinberg::Vst::SpeakerArr::k51;
	case SPEAKERS_7POINT1:
		return Steinberg::Vst::SpeakerArr::k71Music;
	case SPEAKERS_UNKNOWN:
	default:
		return Steinberg::Vst::SpeakerArr::kEmpty;
	}
}

static inline enum speaker_layout convertSpeakerLayout(uint8_t channels)
{
	switch (channels) {
	case 0:
		return SPEAKERS_UNKNOWN;
	case 1:
		return SPEAKERS_MONO;
	case 2:
		return SPEAKERS_STEREO;
	case 3:
		return SPEAKERS_2POINT1;
	case 4:
		return SPEAKERS_4POINT0;
	case 5:
		return SPEAKERS_4POINT1;
	case 6:
		return SPEAKERS_5POINT1;
	case 8:
		return SPEAKERS_7POINT1;
	default:
		return SPEAKERS_UNKNOWN;
	}
}

#ifndef OBS_VST3_RUST_HOST
//--------------------- deque management --------------------------

static inline void clearDeque(struct deque *buf)
{
	deque_pop_front(buf, nullptr, buf->size);
}

static void resetDequeData(struct Vst3AudioData *filterData)
{
	for (size_t i = 0; i < filterData->channels; ++i) {
		clearDeque(&filterData->inputBuffers[i]);
		clearDeque(&filterData->outputBuffers[i]);
	}

	clearDeque(&filterData->infoBuffer);
}

static void resetSidechainData(struct Vst3AudioData *filterData)
{
	std::lock_guard<std::mutex> lock(filterData->sidechainMutex);
	for (size_t i = 0; i < filterData->channels; ++i) {
		clearDeque(&filterData->sidechainInputBuffers[i]);
	}
}

#endif

// -------------------- main functions -------------------

static const char *vst3Name(void *unused)
{
	UNUSED_PARAMETER(unused);
	return TEXT_PLUGIN;
}

static void sidechainCapture(void *data, obs_source_t *source, const struct audio_data *audio, bool muted);

#ifdef OBS_VST3_RUST_HOST
static void detachSidechain(Vst3AudioData *filterData, obs_weak_source_t *weak)
{
	if (!weak) {
		return;
	}
	obs_source_t *source = obs_weak_source_get_source(weak);
	if (source) {
		obs_source_remove_audio_capture_callback(source, sidechainCapture, filterData);
		obs_source_release(source);
	}
	obs_weak_source_release(weak);
}
#endif

static void vst3Destroy(void *data)
{
	auto *filterData = static_cast<struct Vst3AudioData *>(data);
	filterData->bypass.store(true, std::memory_order_relaxed);
	filterData->sidechainEnabled.store(false, std::memory_order_relaxed);

#ifdef OBS_VST3_RUST_HOST
	obs_weak_source_t *weak;
	{
		std::lock_guard<std::mutex> lock(filterData->sidechainUpdateMutex);
		weak = static_cast<obs_weak_source_t *>(vst3_filter_route_detach(filterData->rustRoute));
	}
	detachSidechain(filterData, weak);
	vst3_filter_route_destroy(filterData->rustRoute);
#else
	if (filterData->weakSidechain) {
		obs_source_t *sidechain = obs_weak_source_get_source(filterData->weakSidechain);
		if (sidechain) {
			obs_source_remove_audio_capture_callback(sidechain, sidechainCapture, filterData);
			obs_source_release(sidechain);
		}
		obs_weak_source_release(filterData->weakSidechain);
	}
#endif

	std::atomic_store(&filterData->sidechainResampler, std::shared_ptr<audio_resampler>{});
	filterData->sidechainLastTimestamp = 0;

#ifdef OBS_VST3_RUST_HOST
	vst3_filter_capture_destroy(filterData->rustCapture);
	vst3_filter_audio_destroy(filterData->rustAudio);
#else
	for (size_t i = 0; i < filterData->channels; ++i) {
		deque_free(&filterData->inputBuffers[i]);
		deque_free(&filterData->outputBuffers[i]);
		{
			std::lock_guard<std::mutex> lock(filterData->sidechainMutex);
			deque_free(&filterData->sidechainInputBuffers[i]);
		}
	}
	bfree(filterData->copyBuffers[0]);
	bfree(filterData->sidechainCopyBuffers[0]);
	deque_free(&filterData->infoBuffer);
	da_free(filterData->outputData);
#endif

	auto plugin = std::atomic_exchange(&filterData->plugin, std::shared_ptr<VST3Plugin>{});

	if (!plugin) {
		delete filterData;
		return;
	}

	QObject::connect(plugin.get(), &QObject::destroyed, [filterData](QObject *) { delete filterData; });
}

static void teardownSidechain(Vst3AudioData *filterData, obs_data *settings)
{
#ifdef OBS_VST3_RUST_HOST
	obs_weak_source_t *weak;
	{
		std::lock_guard<std::mutex> lock(filterData->sidechainUpdateMutex);
		weak = static_cast<obs_weak_source_t *>(vst3_filter_route_detach(filterData->rustRoute));
		if (!weak) {
			return;
		}
		filterData->sidechainEnabled.store(false, std::memory_order_relaxed);
		vst3_filter_route_select(filterData->rustRoute, "");
		obs_data_set_string(settings, S_SIDECHAIN_SOURCE, nullptr);
	}
	detachSidechain(filterData, weak);
#else
	if (!filterData->weakSidechain || filterData->sidechainName.empty()) {
		return;
	}
	filterData->sidechainEnabled.store(false, std::memory_order_relaxed);

	obs_weak_source_t *oldWeak = nullptr;
	{
		std::lock_guard<std::mutex> lock(filterData->sidechainUpdateMutex);
		if (filterData->weakSidechain) {
			oldWeak = filterData->weakSidechain;
			filterData->weakSidechain = nullptr;
		}
		filterData->sidechainName.clear();
		obs_data_set_string(settings, S_SIDECHAIN_SOURCE, nullptr);
	}

	if (oldWeak) {
		obs_source_t *oldSource = obs_weak_source_get_source(oldWeak);

		if (oldSource) {
			obs_source_remove_audio_capture_callback(oldSource, sidechainCapture, filterData);

			obs_source_release(oldSource);
		}

		obs_weak_source_release(oldWeak);
	}
#endif

#ifdef OBS_VST3_RUST_HOST
	vst3_filter_capture_reset_timestamp(filterData->rustCapture);
#else
	filterData->sidechainLastTimestamp = 0;
#endif
	std::atomic_store(&filterData->sidechainResampler, std::shared_ptr<audio_resampler>{});
}

static void destroyCurrentVST3Plugin(Vst3AudioData *filterData, obs_data *settings)
{
	filterData->bypass.store(true, std::memory_order_relaxed);
	auto plugin = std::atomic_load(&filterData->plugin);
	if (!plugin) {
		return;
	}

	std::atomic_store(&filterData->plugin, std::shared_ptr<VST3Plugin>{});

	plugin->setProcessing(false);
	plugin->hideEditor();
	plugin->deactivateComponent();
	filterData->noview.store(true, std::memory_order_relaxed);

	teardownSidechain(filterData, settings);
}

static bool createVST3Plugin(Vst3AudioData *filterData)
{
	if (filterData->vst3Id.empty() || filterData->vst3Path.empty()) {
		return true;
	}

	const std::string classId = filterData->vst3Id;
	const std::string vst3Path = filterData->vst3Path;
	const int sampleRate = filterData->sampleRate;
	int maxBlock = static_cast<int>(filterData->frames);

	Steinberg::Vst::SpeakerArrangement speakerArrangement = obsToVst3SpeakerArrangement(filterData->layout);

	auto *raw = new VST3Plugin();
	raw->filterData = filterData;

	if (!raw->init(classId, vst3Path, sampleRate, maxBlock, speakerArrangement)) {
		infovst3("Failed to initialize VST3 plugin %s", raw->name.c_str());
		filterData->lastInitFailed = true;
		delete raw;
		return false;
	} else {
		infovst3("Plugin %s was successfully initialized.", raw->name.c_str());
	}

	// not all VST3s have a GUI!
	if (!raw->createView()) {
		infovst3("Failed to create editor view for plugin at: %s", vst3Path.c_str());
		filterData->noview.store(true, std::memory_order_relaxed);
	} else {
		filterData->noview.store(false, std::memory_order_relaxed);
		infovst3("Plugin %s has a GUI.", raw->name.c_str());
	}

	auto plugin = std::shared_ptr<VST3Plugin>(raw, [](VST3Plugin *p) {
		if (p) {
			p->deleteLater();
		}
	});

	plugin->setProcessing(true);
	std::atomic_store(&filterData->plugin, plugin);
	filterData->bypass.store(false, std::memory_order_relaxed);

	return true;
}

// Main init function; in case of failure, the obs-vst3 filter is bypassed; if the new vst3 is empty, it just deletes
// safely the previous vst3.
static bool initVST3Plugin(void *data, obs_data *settings)
{
	auto *filterData = static_cast<Vst3AudioData *>(data);

	if (filterData->initInProgress.test_and_set()) {
		return false;
	}

	struct ClearFlag {
		std::atomic_flag &f;
		~ClearFlag() { f.clear(); }
	} guard_{filterData->initInProgress};

	destroyCurrentVST3Plugin(filterData, settings);

	return createVST3Plugin(filterData);
}

static void sidechainSwap(Vst3AudioData *filterData, obs_data *settings)
{
	if (!filterData->hasSidechain.load(std::memory_order_relaxed)) {
		return;
	}

	filterData->sidechainEnabled.store(false, std::memory_order_relaxed);

#ifdef OBS_VST3_RUST_HOST
	const char *name = obs_data_get_string(settings, S_SIDECHAIN_SOURCE);
	obs_weak_source_t *old;
	{
		std::lock_guard<std::mutex> lock(filterData->sidechainUpdateMutex);
		old = static_cast<obs_weak_source_t *>(vst3_filter_route_select(filterData->rustRoute, name));
	}
	filterData->sidechainEnabled.store(true, std::memory_order_relaxed);
	detachSidechain(filterData, old);
#else
	std::string sidechainName(obs_data_get_string(settings, S_SIDECHAIN_SOURCE));
	bool validSidechain = sidechainName != "none" && !sidechainName.empty();
	obs_weak_source_t *oldWeakSidechain = nullptr;

	{
		std::lock_guard<std::mutex> lock(filterData->sidechainUpdateMutex);
		if (!validSidechain) {
			{
				if (filterData->weakSidechain) {
					oldWeakSidechain = filterData->weakSidechain;
					filterData->weakSidechain = nullptr;
				}
				filterData->sidechainName = "";
			}
		} else {

			if (filterData->sidechainName.empty() || filterData->sidechainName != sidechainName) {
				if (filterData->weakSidechain) {
					oldWeakSidechain = filterData->weakSidechain;
					filterData->weakSidechain = nullptr;
				}
				filterData->sidechainName = sidechainName;
				filterData->sidechainCheckTime = os_gettime_ns() - 3000000000;
			}
		}
	}
	filterData->sidechainEnabled.store(true, std::memory_order_relaxed);

	if (oldWeakSidechain) {
		obs_source_t *oldSidechain = obs_weak_source_get_source(oldWeakSidechain);

		if (oldSidechain) {
			obs_source_remove_audio_capture_callback(oldSidechain, sidechainCapture, filterData);
			obs_source_release(oldSidechain);
		}

		obs_weak_source_release(oldWeakSidechain);
	}
#endif
}

static void clear_vst3_state(obs_data_t *settings)
{
	obs_data_set_string(settings, "vst3_state", "");
	obs_data_set_string(settings, "vst3_ctrl_state", "");
}

// Our logic differs significantly from a DAW. We indeed allow swapping of VST3s which may or may not have a sc.
// 2 or 3 threads are then involved (UI, audio and possibly video due to the trick of sidechain audio capture
// leveraging video_tick). We've taken great care to implement Ross Bencina's cardinal rule for audio programming.
// http://www.rossbencina.com/code/real-time-audio-programming-101-time-waits-for-nothing but for sidechain there's
// still a mutex that's inherited from the obs-filter compressor...
static void vst3Update(void *data, obs_data_t *settings)
{
	auto *filterData = static_cast<struct Vst3AudioData *>(data);
	if (!filterData) {
		return;
	}

	std::string vst3PluginId(obs_data_get_string(settings, S_PLUGIN));

#ifdef OBS_VST3_RUST_HOST
	auto plugin = std::atomic_load(&filterData->plugin);
	const auto catalog = std::atomic_load(&rustCatalog);
	std::pair<std::string, std::string> location;
	const uint8_t change = vst3_filter_class_change(
		catalog.get(), filterData->vst3Id.c_str(), !!plugin, vst3PluginId.c_str(),
		obs_data_get_string(settings, "vst3_path"), obs_data_get_string(settings, "vst3_name"), &location,
		[](void *context, const char *path, const char *name) {
			*static_cast<decltype(location) *>(context) = {path, name};
		});
	if (change == ClearClass) {
#else
	if (vst3PluginId.empty()) {
#endif
		filterData->bypass.store(true, std::memory_order_relaxed);
		filterData->vst3Id.clear();
		filterData->vst3Path.clear();
		filterData->vst3Name.clear();
		clear_vst3_state(settings);
		filterData->hasSidechain.store(false, std::memory_order_relaxed);
		destroyCurrentVST3Plugin(filterData, settings);

		return;
	}

#ifdef OBS_VST3_RUST_HOST
	const bool initialLoad = change == InitialClass;
	const bool isSwap = change == InitialClass || change == SwapClass;
#else
	auto plugin = std::atomic_load(&filterData->plugin);
	bool initialLoad = filterData->vst3Id.empty() && !plugin;
	bool isSwap = (filterData->vst3Id != vst3PluginId);
#endif

	if (isSwap) {
		if (!initialLoad) {
			clear_vst3_state(settings);
			destroyCurrentVST3Plugin(filterData, settings);
		}

		filterData->vst3Id = vst3PluginId;
		filterData->lastInitFailed = false;

#ifdef OBS_VST3_RUST_HOST
		filterData->vst3Path = std::move(location.first);
		filterData->vst3Name = std::move(location.second);
		if (filterData->vst3Path.empty() && *obs_data_get_string(settings, "vst3_path")) {
			warnvst3(
				"not loading '%s' from %s: it is not installed in a VST3 folder; pick the plug-in again",
				filterData->vst3Name.c_str(), obs_data_get_string(settings, "vst3_path"));
		}
#else
		if (vst3ScanDone.load(std::memory_order_acquire) && !list->getPathById(vst3PluginId).empty()) {
			filterData->vst3Path = list->getPathById(vst3PluginId);
			filterData->vst3Name = list->getNameById(vst3PluginId);
		} else {
			filterData->vst3Path = obs_data_get_string(settings, "vst3_path");
			filterData->vst3Name = obs_data_get_string(settings, "vst3_name");
		}
#endif

		infovst3("filter applied: %s, path: %s", filterData->vst3Name.c_str(), filterData->vst3Path.c_str());

		if (initVST3Plugin(filterData, settings)) {
			auto plugin2 = std::atomic_load(&filterData->plugin);
			if (plugin2) {
				filterData->sidechainChannels = plugin2->sidechainNumberChannels;
			}
			// we support sidechain only for mono or stereo buses (sanity check)
			filterData->hasSidechain.store(filterData->sidechainChannels == 1 ||
							       filterData->sidechainChannels == 2,
						       std::memory_order_relaxed);
			filterData->bypass.store(false, std::memory_order_relaxed);
			plugin = plugin2;
		} else {
			infovst3("VST3 failure; plugin deactivated.");
			filterData->bypass.store(true, std::memory_order_relaxed);
			filterData->hasSidechain.store(false, std::memory_order_relaxed);
			filterData->sidechainEnabled.store(false, std::memory_order_relaxed);
		}
	}

	// Only load the state the first time the filter is loaded
	if (plugin && initialLoad) {
		const char *hexComp = obs_data_get_string(settings, "vst3_state");
		const char *hexCtrl = obs_data_get_string(settings, "vst3_ctrl_state");
		if (hexComp && *hexComp) {
			std::vector<uint8_t> comp = fromHex(hexComp);
			std::vector<uint8_t> ctrl;
			if (hexCtrl && *hexCtrl) {
				ctrl = fromHex(hexCtrl);
			}
			if (!plugin->loadStates(comp, ctrl)) {
				infovst3("VST3 failure; failed to load settings.");
			}
		}
	}
	// Sidechain specific code starts here, cf obs-filters/compressor-filter.c for the logic. The sidechain swap is
	// done in 2 steps with the swapping proper in the video tick callback after a 3 sec wait.
	if (filterData->hasSidechain.load(std::memory_order_relaxed)) {
		sidechainSwap(filterData, settings);
	}
}

static void *vst3Create(obs_data_t *settings, obs_source_t *filter)
{
	auto *filterData = new Vst3AudioData();

	filterData->context = filter;
	filterData->vst3Id = {};
	filterData->vst3Name = {};
	filterData->vst3Path = {};

	audio_t *audio = obs_get_audio();
	const struct audio_output_info *aoi = audio_output_get_info(audio);

	const size_t channels = audio_output_get_channels(audio);
	filterData->channels = channels;
	filterData->sampleRate = audio_output_get_sample_rate(audio);
	filterData->frames = static_cast<size_t>(filterData->sampleRate) * kBufferSizeMilliseconds / 1000;
	filterData->layout = aoi->speakers;
	filterData->hasSidechain.store(false, std::memory_order_relaxed);
	filterData->sidechainEnabled.store(false, std::memory_order_relaxed);
	filterData->noview.store(true, std::memory_order_relaxed);

	filterData->latency = kBufferSizeMilliseconds * 1000000000LL / 1000;

#ifdef OBS_VST3_RUST_HOST
	// Direct variable-block processing (#6570): raise maxSamplesPerBlock to at
	// least AUDIO_OUTPUT_FRAMES so standard OBS audio packets process in one
	// pass with zero mandatory 10 ms reblocking latency.
	if (filterData->frames < AUDIO_OUTPUT_FRAMES) {
		filterData->frames = AUDIO_OUTPUT_FRAMES;
	}
	filterData->latency = 0;
	filterData->rustAudio = vst3_filter_audio_create_direct(channels, filterData->frames);
	if (!filterData->rustAudio) {
		delete filterData;
		return nullptr;
	}
	filterData->rustCapture = vst3_filter_capture_create(filterData->rustAudio);
	filterData->rustRoute = vst3_filter_route_create();
#else
	const size_t frames = filterData->frames;
	filterData->copyBuffers[0] = static_cast<float *>(bmalloc(frames * channels * sizeof(float)));
	filterData->sidechainCopyBuffers[0] = static_cast<float *>(bmalloc(frames * channels * sizeof(float)));

	for (size_t c = 1; c < channels; ++c) {
		filterData->copyBuffers[c] = filterData->copyBuffers[c - 1] + frames;
		filterData->sidechainCopyBuffers[c] = filterData->sidechainCopyBuffers[c - 1] + frames;
	}

	for (size_t i = 0; i < channels; ++i) {
		deque_reserve(&filterData->inputBuffers[i], 8 * frames * sizeof(float));
		deque_reserve(&filterData->outputBuffers[i], 8 * frames * sizeof(float));
		deque_reserve(&filterData->sidechainInputBuffers[i], 8 * frames * sizeof(float));
	}
#endif

	filterData->bypass.store(true, std::memory_order_relaxed);

	vst3Update(filterData, settings);
	return filterData;
}

void vst3Save(void *data, obs_data_t *settings)
{
	auto *filterData = static_cast<Vst3AudioData *>(data);
	if (!filterData) {
		return;
	}

	auto plugin = std::atomic_load(&filterData->plugin);
	if (plugin) {
		std::vector<uint8_t> comp;
		std::vector<uint8_t> ctrl;
		if (plugin->saveStates(comp, ctrl)) {
			obs_data_set_string(settings, "vst3_state", toHex(comp).c_str());
			if (!ctrl.empty()) {
				obs_data_set_string(settings, "vst3_ctrl_state", toHex(ctrl).c_str());
			} else {
				obs_data_set_string(settings, "vst3_ctrl_state", "");
			}
		} else {
			infovst3("VST3 failure; failed to save settings.");
			clear_vst3_state(settings);
		}
		// We store these because the filter might load before VST3s list has been populated with this info.
		obs_data_set_string(settings, "vst3_path", filterData->vst3Path.c_str());
		obs_data_set_string(settings, "vst3_name", filterData->vst3Name.c_str());
	}
}

// -------------- audio processing (incl. sidechain) ---------------
#ifdef OBS_VST3_RUST_HOST
struct RustFilterBlock {
	Vst3AudioData *filter;
	VST3Plugin *plugin;
};

static void processRustBlock(void *opaque, float *const *main, const float *const *aux, size_t channels, size_t frames)
{
	const auto &block = *static_cast<RustFilterBlock *>(opaque);
	const size_t auxChannels = block.plugin->sidechainNumberChannels;
	const float *sidechain[MAX_AV_PLANES] = {};
	size_t sidechainFrames = 0;

	if (aux && (auxChannels == 1 || auxChannels == 2)) {
		auto resampler = std::atomic_load(&block.filter->sidechainResampler);
		if (channels != auxChannels && resampler) {
			const uint8_t *input[MAX_AV_PLANES] = {};
			for (size_t channel = 0; channel < channels; ++channel) {
				input[channel] = reinterpret_cast<const uint8_t *>(aux[channel]);
			}
			uint8_t *resampled[2] = {};
			uint32_t outputFrames;
			uint64_t offset;
			if (audio_resampler_resample(resampler.get(), resampled, &outputFrames, &offset, input,
						     static_cast<uint32_t>(frames))) {
				sidechainFrames = outputFrames;
				for (size_t channel = 0; channel < auxChannels; ++channel) {
					sidechain[channel] = reinterpret_cast<const float *>(resampled[channel]);
				}
			}
		} else {
			sidechainFrames = frames;
			for (size_t channel = 0; channel < std::min(auxChannels, channels); ++channel) {
				sidechain[channel] = aux[channel];
			}
		}
	}

	block.plugin->processBlock(main, channels, sidechain, sidechainFrames, frames);
}

static struct obs_audio_data *vst3FilterAudio(void *data, struct obs_audio_data *audio)
{
	auto *filter = static_cast<Vst3AudioData *>(data);
	auto plugin = std::atomic_load(&filter->plugin);
	if (filter->bypass.load(std::memory_order_relaxed) || !plugin || !plugin->numEnabledOutputAudioBuses) {
		return audio;
	}

	const float *planes[MAX_AV_PLANES] = {};
	float *output[MAX_AV_PLANES] = {};
	for (size_t channel = 0; channel < filter->channels; ++channel) {
		planes[channel] = reinterpret_cast<const float *>(audio->data[channel]);
	}
	const bool auxEnabled = filter->hasSidechain.load(std::memory_order_relaxed) &&
				filter->sidechainEnabled.load(std::memory_order_relaxed);
	RustFilterBlock block{filter, plugin.get()};
	if (!vst3_filter_audio_process(filter->rustAudio, planes, audio->frames, audio->timestamp, auxEnabled, &block,
				       processRustBlock, output, &filter->outputAudio.frames,
				       &filter->outputAudio.timestamp)) {
		return nullptr;
	}

	for (size_t channel = 0; channel < filter->channels; ++channel) {
		filter->outputAudio.data[channel] = reinterpret_cast<uint8_t *>(output[channel]);
	}
	filter->runningSampleCount += filter->outputAudio.frames;
	filter->systemTime = os_gettime_ns();
	return &filter->outputAudio;
}

static void sidechainCapture(void *data, obs_source_t *source, const struct audio_data *audio, bool muted)
{
	UNUSED_PARAMETER(source);
	UNUSED_PARAMETER(muted);
	auto *filter = static_cast<Vst3AudioData *>(data);
	auto plugin = std::atomic_load(&filter->plugin);
	if (filter->bypass.load(std::memory_order_relaxed) || !plugin ||
	    !filter->sidechainEnabled.load(std::memory_order_relaxed) ||
	    (plugin->sidechainNumberChannels != 1 && plugin->sidechainNumberChannels != 2)) {
		return;
	}

	const float *planes[MAX_AV_PLANES] = {};
	for (size_t channel = 0; channel < filter->channels; ++channel) {
		planes[channel] = reinterpret_cast<const float *>(audio->data[channel]);
	}
	vst3_filter_capture_push(filter->rustCapture, planes, audio->frames, audio->timestamp);
}
#else
static inline void processBlock(struct Vst3AudioData *filterData, const std::shared_ptr<VST3Plugin> &plugin)
{
	const int numberChannels = static_cast<int>(filterData->channels);
	const int sidechainNumberChannels = plugin->sidechainNumberChannels;
	const size_t segmentSize = filterData->frames * sizeof(float);
	const bool hasSidechain = filterData->hasSidechain.load(std::memory_order_relaxed);
	const bool sidechainEnabled = filterData->sidechainEnabled.load(std::memory_order_relaxed);

	if (hasSidechain && sidechainEnabled) {
		std::lock_guard<std::mutex> lock(filterData->sidechainMutex);
		for (int i = 0; i < numberChannels; ++i) {
			if (filterData->sidechainInputBuffers[i].size < segmentSize) {
				deque_push_back_zero(&filterData->sidechainInputBuffers[i], segmentSize);
			}
		}
	}

	for (int i = 0; i < numberChannels; ++i) {
		deque_pop_front(&filterData->inputBuffers[i], filterData->copyBuffers[i],
				filterData->frames * sizeof(float));
	}

	if (hasSidechain && sidechainEnabled) {
		std::lock_guard<std::mutex> lock(filterData->sidechainMutex);
		for (int i = 0; i < numberChannels; ++i) {
			deque_pop_front(&filterData->sidechainInputBuffers[i], filterData->sidechainCopyBuffers[i],
					filterData->frames * sizeof(float));
		}
	}

	const float *sidechain[MAX_AV_PLANES] = {};
	size_t sidechainFrames = 0;
	auto sidechainResampler = std::atomic_load(&filterData->sidechainResampler);
	if (hasSidechain && sidechainEnabled) {
		const bool needsResampling = numberChannels != sidechainNumberChannels &&
					     (sidechainNumberChannels == 1 || sidechainNumberChannels == 2);
		if (needsResampling && sidechainResampler) {
			uint8_t *resampled[2] = {};
			uint32_t outputResamplerFrames;
			uint64_t timestampOffset;

			if (audio_resampler_resample(sidechainResampler.get(), resampled, &outputResamplerFrames,
						     &timestampOffset,
						     (const uint8_t **)filterData->sidechainCopyBuffers,
						     static_cast<uint32_t>(filterData->frames))) {
				sidechainFrames = outputResamplerFrames;
				for (int ch = 0; ch < sidechainNumberChannels; ++ch) {
					sidechain[ch] = reinterpret_cast<const float *>(resampled[ch]);
				}
			}
		} else {
			sidechainFrames = filterData->frames;
			for (int ch = 0; ch < std::min(sidechainNumberChannels, numberChannels); ++ch) {
				sidechain[ch] = filterData->sidechainCopyBuffers[ch];
			}
		}
	}
	plugin->processBlock(filterData->copyBuffers, filterData->channels, sidechain, sidechainFrames,
			     filterData->frames);
}

static inline void process(struct Vst3AudioData *filterData, const std::shared_ptr<VST3Plugin> &plugin)
{
	processBlock(filterData, plugin);

	for (size_t i = 0; i < filterData->channels; ++i) {
		deque_push_back(&filterData->outputBuffers[i], filterData->copyBuffers[i],
				filterData->frames * sizeof(float));
	}
}

// This re-uses the main logic from obs-filters/noise-suppress.c
static struct obs_audio_data *vst3FilterAudio(void *data, struct obs_audio_data *audio)
{
	auto *filterData = static_cast<Vst3AudioData *>(data);
	struct vst3_audio_info info = {};
	size_t segmentSize = filterData->frames * sizeof(float);
	size_t outputSize;
	auto plugin = std::atomic_load(&filterData->plugin);
	bool bypass = filterData->bypass.load(std::memory_order_relaxed);

	if (bypass || !plugin) {
		return audio;
	}

	if (!plugin->numEnabledOutputAudioBuses) {
		return audio;
	}

	// If timestamp has dramatically changed, consider it a new stream of audio data. Clear all deques to prevent
	// old audio data from being processed as part of the new data.
	if (filterData->lastTimestamp) {
		int64_t diff =
			llabs(static_cast<int64_t>(filterData->lastTimestamp) - static_cast<int64_t>(audio->timestamp));

		if (diff > 1000000000LL) {
			resetDequeData(filterData);
		}
	}

	filterData->lastTimestamp = audio->timestamp;

	info.frames = audio->frames;
	info.timestamp = audio->timestamp;
	deque_push_back(&filterData->infoBuffer, &info, sizeof(info));

	for (size_t i = 0; i < filterData->channels; ++i) {
		deque_push_back(&filterData->inputBuffers[i], audio->data[i], audio->frames * sizeof(float));
	}

	while (filterData->inputBuffers[0].size >= segmentSize) {
		process(filterData, plugin);
	}

	memset(&info, 0, sizeof(info));
	deque_peek_front(&filterData->infoBuffer, &info, sizeof(info));
	outputSize = info.frames * sizeof(float);

	if (filterData->outputBuffers[0].size < outputSize) {
		return nullptr;
	}

	deque_pop_front(&filterData->infoBuffer, nullptr, sizeof(info));
	// The stride rounds the frame count to a multiple of 8 floats so audio is aligned for the volume-meter.
	const size_t stride = (static_cast<size_t>(info.frames) + 7) & ~size_t(7);
	da_resize(filterData->outputData, stride * filterData->channels);

	for (size_t i = 0; i < filterData->channels; ++i) {
		filterData->outputAudio.data[i] =
			reinterpret_cast<uint8_t *>(filterData->outputData.array + i * stride);
		deque_pop_front(&filterData->outputBuffers[i], filterData->outputAudio.data[i], outputSize);
	}

	filterData->runningSampleCount += info.frames;
	filterData->systemTime = os_gettime_ns();
	filterData->outputAudio.frames = info.frames;
	filterData->outputAudio.timestamp = info.timestamp - filterData->latency;
	return &filterData->outputAudio;
}

static void sidechainCapture(void *data, obs_source_t *source, const struct audio_data *audio, bool muted)
{
	UNUSED_PARAMETER(source);
	UNUSED_PARAMETER(muted);
	auto *filterData = static_cast<struct Vst3AudioData *>(data);
	auto plugin = std::atomic_load(&filterData->plugin);
	bool bypass = filterData->bypass.load(std::memory_order_relaxed);
	bool sidechainEnabled = filterData->sidechainEnabled.load(std::memory_order_relaxed);

	if (bypass || !plugin) {
		return;
	}

	if (!sidechainEnabled) {
		return;
	}

	if (plugin->sidechainNumberChannels != 1 && plugin->sidechainNumberChannels != 2) {
		return;
	}

	if (filterData->sidechainLastTimestamp) {
		int64_t diff = llabs(static_cast<int64_t>(filterData->sidechainLastTimestamp) -
				     static_cast<int64_t>(audio->timestamp));

		if (diff > 1000000000LL) {
			resetSidechainData(filterData);
		}
	}

	filterData->sidechainLastTimestamp = audio->timestamp;

	{
		std::lock_guard<std::mutex> lock(filterData->sidechainMutex);
		for (size_t i = 0; i < filterData->channels; ++i) {
			deque_push_back(&filterData->sidechainInputBuffers[i], audio->data[i],
					audio->frames * sizeof(float));
		}
	}
}

#endif

// written after obs-filters/compressor-filter.c for the sidechain logic
static void vst3Tick(void *data, float seconds)
{
	auto *filterData = static_cast<struct Vst3AudioData *>(data);
	if (!filterData) {
		return;
	}

	bool hasSidechain = filterData->hasSidechain.load(std::memory_order_relaxed);

	if (!hasSidechain) {
		return;
	}

	auto plugin = std::atomic_load(&filterData->plugin);
	if (!plugin) {
		return;
	}

	const auto sidechainChannels = plugin->sidechainNumberChannels;
	if (sidechainChannels != 1 && sidechainChannels != 2) {
		return;
	}

#ifdef OBS_VST3_RUST_HOST
	RouteLookup *lookup;
	{
		std::lock_guard<std::mutex> lock(filterData->sidechainUpdateMutex);
		lookup = vst3_filter_route_lookup(filterData->rustRoute, os_gettime_ns());
	}
	if (lookup) {
		obs_source_t *sidechain = obs_get_source_by_name(vst3_filter_route_name(lookup));
		obs_weak_source_t *weak = sidechain ? obs_source_get_weak_source(sidechain) : nullptr;
		if (weak) {
			std::lock_guard<std::mutex> lock(filterData->sidechainUpdateMutex);
			if (std::atomic_load(&filterData->plugin) == plugin &&
			    vst3_filter_route_attach(filterData->rustRoute, lookup, weak)) {
				weak = nullptr;
#else
	std::string newName = {};
	{
		std::lock_guard<std::mutex> lock(filterData->sidechainUpdateMutex);
		if (!filterData->sidechainName.empty() && !filterData->weakSidechain) {
			uint64_t time = os_gettime_ns();

			if (time - filterData->sidechainCheckTime > 3000000000) {
				newName = filterData->sidechainName;
				filterData->sidechainCheckTime = time;
			}
		}
	}

	if (!newName.empty()) {
		obs_source_t *sidechain = obs_get_source_by_name(newName.c_str());
		obs_weak_source_t *weakSidechain = sidechain ? obs_source_get_weak_source(sidechain) : nullptr;
		{
			std::lock_guard<std::mutex> lock(filterData->sidechainUpdateMutex);
			if (!filterData->sidechainName.empty() && filterData->sidechainName == newName) {
				filterData->weakSidechain = weakSidechain;
				weakSidechain = nullptr;
			}
		}
		if (sidechain) {
#endif
				// downmix or upmix if channel count is mismatched
				bool needsResampling = filterData->channels != static_cast<size_t>(sidechainChannels);
				if (needsResampling) {
					struct resample_info src = {};
					struct resample_info dst = {};
					src.samples_per_sec = filterData->sampleRate;
					src.format = AUDIO_FORMAT_FLOAT_PLANAR;
					src.speakers = convertSpeakerLayout(static_cast<uint8_t>(filterData->channels));

					dst.samples_per_sec = filterData->sampleRate;
					dst.format = AUDIO_FORMAT_FLOAT_PLANAR;
					dst.speakers = convertSpeakerLayout(static_cast<uint8_t>(sidechainChannels));

					audio_resampler *rawResampler = audio_resampler_create(&dst, &src);
					if (!rawResampler) {
						std::atomic_store(&filterData->sidechainResampler,
								  std::shared_ptr<audio_resampler>{});
					} else {
						std::shared_ptr<audio_resampler> sharedResampler(
							rawResampler, [](audio_resampler *resampler) {
								if (resampler) {
									audio_resampler_destroy(resampler);
								}
							});
						std::atomic_store(&filterData->sidechainResampler, sharedResampler);
					}
				} else {
					std::atomic_store(&filterData->sidechainResampler,
							  std::shared_ptr<audio_resampler>{});
				}
				obs_source_add_audio_capture_callback(sidechain, sidechainCapture, filterData);
#ifdef OBS_VST3_RUST_HOST
			}
		}
		obs_weak_source_release(weak);
		obs_source_release(sidechain);
		vst3_filter_route_lookup_destroy(lookup);
	}
#else
			obs_weak_source_release(weakSidechain);
			obs_source_release(sidechain);
		}
	}
#endif
	UNUSED_PARAMETER(seconds);
}

// ---------------- properties functions ---------------------

static bool vst3_show_gui_callback(obs_properties_t *props, obs_property_t *p, void *data)
{
	UNUSED_PARAMETER(props);
	UNUSED_PARAMETER(p);
	auto *filterData = static_cast<Vst3AudioData *>(data);
	if (!filterData) {
		return false;
	}

	auto plugin = std::atomic_load(&filterData->plugin);
	if (!plugin) {
		return false;
	}

	bool noview = filterData->noview.load(std::memory_order_relaxed);
	if (noview) {
		return false;
	}

	if (!plugin->isEditorVisible()) {
		plugin->showEditor();
	} else {
		plugin->hideEditor();
	}

	return true;
}

static bool add_sources(void *data, obs_source_t *source)
{
	const auto *info = static_cast<struct sidechain_prop_info *>(data);
	const uint32_t caps = obs_source_get_output_flags(source);

	if (source == info->parent) {
		return true;
	}

	if ((caps & OBS_SOURCE_AUDIO) == 0) {
		return true;
	}

	const char *name = obs_source_get_name(source);
	obs_property_list_add_string(info->sources, name, name);
	return true;
}

bool on_vst3_changed_cb(void *priv, obs_properties_t *props, obs_property_t *property, obs_data_t *settings)
{
	UNUSED_PARAMETER(property);
	UNUSED_PARAMETER(settings);
	auto filterData = static_cast<struct Vst3AudioData *>(priv);
	if (!filterData) {
		return false;
	}

	const bool hasSidechain = filterData->hasSidechain.load(std::memory_order_relaxed);

	auto plugin = std::atomic_load(&filterData->plugin);
	const bool pluginReady = plugin && !filterData->lastInitFailed;
	const bool hasView = !filterData->noview.load(std::memory_order_relaxed);
	obs_property_t *gui = obs_properties_get(props, S_EDITOR);
	obs_property_set_visible(gui, pluginReady && hasView);

	obs_property_t *p = obs_properties_get(props, S_SIDECHAIN_SOURCE);
	if (hasSidechain && !filterData->lastInitFailed) {
		obs_source_t *parent = obs_filter_get_parent(filterData->context);
		obs_property_list_clear(p);
		obs_property_list_add_string(p, obs_module_text("None"), "none");
		struct sidechain_prop_info info = {p, parent};
		obs_enum_sources(add_sources, &info);
		obs_property_set_visible(p, true);
	} else {
		obs_property_set_visible(p, false);
	}

	obs_property_t *noview = obs_properties_get(props, S_NOGUI);
	obs_property_set_visible(noview, pluginReady && !hasView);

	obs_property_t *err = obs_properties_get(props, S_ERR);
	if (err) {
		obs_properties_remove_by_name(props, S_ERR);
	}
	if (filterData->lastInitFailed) {
		obs_property_t *err2 = obs_properties_add_text(props, S_ERR, TEXT_ERR, OBS_TEXT_INFO);
		obs_property_text_set_info_type(err2, OBS_TEXT_INFO_ERROR);
	}
	return true;
}

static bool vst3_rescan_callback(obs_properties_t *props, obs_property_t *property, void *data)
{
	UNUSED_PARAMETER(property);

	auto filterData = static_cast<struct Vst3AudioData *>(data);
	obs_source_t *source = filterData->context;

	if (!vst3ScanDone.exchange(false, std::memory_order_acq_rel)) {
		return false;
	}

	freeVst3List();
	retrieveVst3List(source);

	if (!vst3ScanDone.load(std::memory_order_acquire)) {
		obs_property_set_enabled(obs_properties_get(props, S_PLUGIN), false);
		obs_property_set_enabled(obs_properties_get(props, S_RESCAN), false);
		obs_property_t *scan_err = obs_properties_get(props, S_SCAN);
		if (!scan_err) {
			scan_err = obs_properties_add_text(props, S_SCAN, TEXT_SCAN, OBS_TEXT_INFO);
			obs_property_text_set_info_type(scan_err, OBS_TEXT_INFO_ERROR);
		}
	}

	return true;
}

static obs_properties_t *vst3Properties(void *data)
{
	auto filterData = static_cast<struct Vst3AudioData *>(data);
	obs_properties_t *props = obs_properties_create();
	obs_property_t *sources;
	obs_property_t *rescan;
	obs_property_t *vst3list =
		obs_properties_add_list(props, S_PLUGIN, TEXT_PLUGIN, OBS_COMBO_TYPE_LIST, OBS_COMBO_FORMAT_STRING);

	obs_property_list_add_string(vst3list, obs_module_text("VST3.Select"), "");

	const bool scanDone = vst3ScanDone.load(std::memory_order_acquire);

	if (scanDone) {
#ifdef OBS_VST3_RUST_HOST
		const auto catalog = std::atomic_load(&rustCatalog);
		vst3_filter_catalog_choices(
			catalog.get(), vst3list, [](void *property, const char *display, const char *id) {
				obs_property_list_add_string(static_cast<obs_property_t *>(property), display, id);
			});
#else
		for (const auto &plugin : list->pluginList) {
			if (!plugin.isFX) {
				continue;
			}
			const bool multi = list->moduleHasMultipleClasses(plugin.path);
			std::string display = multi ? plugin.name + " (" + plugin.pluginName + ")" : plugin.name;
			std::string value = plugin.id;
			obs_property_list_add_string(vst3list, display.c_str(), value.c_str());
		}
#endif
	} else {
		obs_property_set_enabled(vst3list, false);
		obs_property_t *scan_err = obs_properties_add_text(props, S_SCAN, TEXT_SCAN, OBS_TEXT_INFO);
		obs_property_text_set_info_type(scan_err, OBS_TEXT_INFO_ERROR);
	}

	auto plugin = std::atomic_load(&filterData->plugin);
	const bool pluginReady = plugin && !filterData->lastInitFailed;
	const bool hasView = !filterData->noview.load(std::memory_order_relaxed);
	obs_property_t *gui = obs_properties_add_button2(props, S_EDITOR, obs_module_text(TEXT_EDITOR),
							 vst3_show_gui_callback, nullptr);
	obs_property_set_visible(gui, pluginReady && hasView);

	sources = obs_properties_add_list(props, S_SIDECHAIN_SOURCE, TEXT_SIDECHAIN_SOURCE, OBS_COMBO_TYPE_LIST,
					  OBS_COMBO_FORMAT_STRING);
	obs_property_set_visible(sources, !filterData->lastInitFailed);

	obs_property_set_modified_callback2(vst3list, on_vst3_changed_cb, data);

	obs_property_t *noview = obs_properties_add_text(props, S_NOGUI, TEXT_NOGUI, OBS_TEXT_INFO);
	obs_property_text_set_info_type(noview, OBS_TEXT_INFO_WARNING);
	rescan = obs_properties_add_button2(props, S_RESCAN, obs_module_text(TEXT_RESCAN), vst3_rescan_callback,
					    filterData);
	obs_property_set_enabled(rescan, scanDone);
	obs_property_set_visible(noview, pluginReady && !hasView);

	if (filterData->lastInitFailed) {
		obs_property_t *err = obs_properties_add_text(props, S_ERR, TEXT_ERR, OBS_TEXT_INFO);
		obs_property_text_set_info_type(err, OBS_TEXT_INFO_ERROR);
	}

	return props;
}

void register_vst3_source()
{
	struct obs_source_info vst3_filter = {};
	vst3_filter.id = "vst3_filter";
	vst3_filter.type = OBS_SOURCE_TYPE_FILTER;
	vst3_filter.output_flags = OBS_SOURCE_AUDIO;
	vst3_filter.get_name = vst3Name;
	vst3_filter.create = vst3Create;
	vst3_filter.destroy = vst3Destroy;
	vst3_filter.update = vst3Update;
	vst3_filter.filter_audio = vst3FilterAudio;
	vst3_filter.get_properties = vst3Properties;
	vst3_filter.save = vst3Save;
	vst3_filter.video_tick = vst3Tick;
	obs_register_source(&vst3_filter);
}

#undef MT_
#undef TEXT_EDITOR
#undef TEXT_ERR
#undef TEXT_NOGUI
#undef TEXT_PLUGIN
#undef TEXT_RESCAN
#undef TEXT_SCAN
#undef TEXT_SIDECHAIN_SOURCE
#undef do_log
#undef warnvst3
#undef infovst3
#undef debugvst3
