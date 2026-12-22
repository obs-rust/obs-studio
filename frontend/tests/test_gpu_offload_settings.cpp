#include "../utility/GpuStatusViewModel.hpp"

#include <cstdio>
#include <cstdlib>
#include <string>

namespace {

int failures = 0;

void check(bool cond, const char *msg)
{
	if (!cond) {
		std::fprintf(stderr, "FAIL: %s\n", msg);
		failures++;
	}
}

/* Mirrors obs_data_apply() merge semantics: only keys explicitly set in patch
 * overwrite the encoder's stored settings (#7464). */
struct StoredEncoderSettings {
	bool gpu_offload_enabled = false;
	std::string gpu_offload_policy;
	uint64_t gpu_offload_luid = 0;
	std::string gpu_offload_device;

	void Apply(const GpuStatusViewModel::OffloadEncoderSettingsPatch &patch)
	{
		if (patch.enabled.has_value()) {
			gpu_offload_enabled = *patch.enabled;
		}
		if (patch.policy.has_value()) {
			gpu_offload_policy = *patch.policy;
		}
		if (patch.luid.has_value()) {
			gpu_offload_luid = *patch.luid;
		}
		if (patch.device.has_value()) {
			gpu_offload_device = *patch.device;
		}
	}
};

} // namespace

int main()
{
	using namespace GpuStatusViewModel;

	StoredEncoderSettings stored;

	// 1. Enable explicit Linux PCI target.
	OffloadConfig pciCfg{true, "0000:01:00.0", "auto"};
	stored.Apply(BuildOffloadEncoderSettingsPatch(pciCfg));
	check(stored.gpu_offload_enabled, "enabling PCI offload sets gpu_offload_enabled");
	check(stored.gpu_offload_device == "0000:01:00.0", "enabling PCI offload sets gpu_offload_device");
	check(stored.gpu_offload_luid == 0ULL, "PCI offload keeps gpu_offload_luid cleared");

	// 2. Switch target back to Auto (empty targetAdapterId): stale device MUST be cleared!
	OffloadConfig autoCfg{true, "", "pre_convert_yuv"};
	stored.Apply(BuildOffloadEncoderSettingsPatch(autoCfg));
	check(stored.gpu_offload_enabled, "Auto offload keeps gpu_offload_enabled true");
	check(stored.gpu_offload_policy == "pre_convert_yuv", "Auto offload updates policy");
	check(stored.gpu_offload_device.empty(), "switching to Auto clears stale gpu_offload_device");
	check(stored.gpu_offload_luid == 0ULL, "switching to Auto keeps gpu_offload_luid cleared");

	// 3. Switch to explicit Windows hex LUID, then to PCI device: opposite key MUST be cleared.
	OffloadConfig luidCfg{true, "0x1002", "copy_engine_raw"};
	stored.Apply(BuildOffloadEncoderSettingsPatch(luidCfg));
	check(stored.gpu_offload_luid == 0x1002ULL, "LUID offload sets gpu_offload_luid");
	check(stored.gpu_offload_device.empty(), "LUID offload clears gpu_offload_device");

	stored.Apply(BuildOffloadEncoderSettingsPatch(pciCfg));
	check(stored.gpu_offload_device == "0000:01:00.0", "switching back to PCI sets gpu_offload_device");
	check(stored.gpu_offload_luid == 0ULL, "switching from LUID to PCI clears stale gpu_offload_luid");

	// 4. Disable offload (even if targetAdapterId remains persisted): ALL keys MUST be cleared!
	OffloadConfig disabledCfg{false, "0000:01:00.0", "auto"};
	stored.Apply(BuildOffloadEncoderSettingsPatch(disabledCfg));
	check(!stored.gpu_offload_enabled, "disabling offload clears gpu_offload_enabled");
	check(stored.gpu_offload_device.empty(), "disabling offload clears stale gpu_offload_device");
	check(stored.gpu_offload_luid == 0ULL, "disabling offload clears stale gpu_offload_luid");
	check(stored.gpu_offload_policy.empty(), "disabling offload clears stale gpu_offload_policy");

	if (failures > 0) {
		std::fprintf(stderr, "test_gpu_offload_settings: %d failure(s)\n", failures);
		return 1;
	}
	std::puts("test_gpu_offload_settings: ok");
	return 0;
}
