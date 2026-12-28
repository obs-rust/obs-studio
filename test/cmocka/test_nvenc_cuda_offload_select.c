#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <string.h>

#include <cmocka.h>

#include "plugins/obs-nvenc/nvenc-cuda-offload-select.h"

/* Regression tests for obs-rust/obs-studio#7517:
 * On Linux, ApplyOffloadEncoderSettings() passes AdapterId::Pci values
 * (e.g. "0000:01:00.0") in gpu_offload_device. obs-nvenc must parse and
 * resolve PCI bus IDs via cuDeviceGetByPCIBusId (and cuda:<N> ordinals via
 * cuDeviceGet), never silently falling back to CUDA device 0 when an explicit
 * target is invalid or unavailable. */

struct mock_cuda_env {
	int device_count;
	const char *pci_by_ordinal[4];
	int pci_calls;
	int ordinal_calls;
};

static bool mock_get_by_ordinal(int ordinal, int *out_device, void *param)
{
	struct mock_cuda_env *env = (struct mock_cuda_env *)param;
	if (!env || !out_device) {
		return false;
	}
	env->ordinal_calls++;
	if (ordinal < 0 || ordinal >= env->device_count) {
		return false;
	}
	*out_device = ordinal;
	return true;
}

static bool mock_get_by_pci(const char *pci_bus_id, int *out_device, void *param)
{
	struct mock_cuda_env *env = (struct mock_cuda_env *)param;
	if (!env || !pci_bus_id || !out_device) {
		return false;
	}
	env->pci_calls++;
	for (int i = 0; i < env->device_count; i++) {
		if (env->pci_by_ordinal[i] && strcmp(env->pci_by_ordinal[i], pci_bus_id) == 0) {
			*out_device = i;
			return true;
		}
	}
	return false;
}

static void test_parse_pci_and_cuda_ordinal_formats(void **state)
{
	(void)state;
	struct nvenc_cuda_offload_target t;

	/* Explicit gpu_offload_cuda_device ordinal takes precedence. */
	nvenc_cuda_parse_offload_target("0000:01:00.0", true, 2, &t);
	assert_int_equal((int)t.kind, (int)NVENC_CUDA_OFFLOAD_TARGET_ORDINAL);
	assert_int_equal(t.ordinal, 2);

	/* Bare PCI BDF, uppercase hex, extended PCI domain (Intel VMD), prefixes, by-path. */
	nvenc_cuda_parse_offload_target("0000:01:00.0", false, -1, &t);
	assert_int_equal((int)t.kind, (int)NVENC_CUDA_OFFLOAD_TARGET_PCI);
	assert_string_equal(t.pci_bus_id, "0000:01:00.0");

	nvenc_cuda_parse_offload_target("0000:0A:1B.7", false, -1, &t);
	assert_int_equal((int)t.kind, (int)NVENC_CUDA_OFFLOAD_TARGET_PCI);
	assert_string_equal(t.pci_bus_id, "0000:0a:1b.7");

	nvenc_cuda_parse_offload_target("10000:00:02.0", false, -1, &t);
	assert_int_equal((int)t.kind, (int)NVENC_CUDA_OFFLOAD_TARGET_PCI);
	assert_string_equal(t.pci_bus_id, "10000:00:02.0");

	nvenc_cuda_parse_offload_target("pci:0000:02:00.0", false, -1, &t);
	assert_int_equal((int)t.kind, (int)NVENC_CUDA_OFFLOAD_TARGET_PCI);
	assert_string_equal(t.pci_bus_id, "0000:02:00.0");

	nvenc_cuda_parse_offload_target("pci-0000:02:00.0-render", false, -1, &t);
	assert_int_equal((int)t.kind, (int)NVENC_CUDA_OFFLOAD_TARGET_PCI);
	assert_string_equal(t.pci_bus_id, "0000:02:00.0");

	nvenc_cuda_parse_offload_target("/dev/dri/by-path/pci-0000:02:00.0-render", false, -1, &t);
	assert_int_equal((int)t.kind, (int)NVENC_CUDA_OFFLOAD_TARGET_PCI);
	assert_string_equal(t.pci_bus_id, "0000:02:00.0");

	/* Explicit cuda:<N> syntax. */
	nvenc_cuda_parse_offload_target("cuda:1", false, -1, &t);
	assert_int_equal((int)t.kind, (int)NVENC_CUDA_OFFLOAD_TARGET_ORDINAL);
	assert_int_equal(t.ordinal, 1);

	nvenc_cuda_parse_offload_target("CUDA:0", false, -1, &t);
	assert_int_equal((int)t.kind, (int)NVENC_CUDA_OFFLOAD_TARGET_ORDINAL);
	assert_int_equal(t.ordinal, 0);

	/* Empty -> NONE (default). */
	nvenc_cuda_parse_offload_target("", false, -1, &t);
	assert_int_equal((int)t.kind, (int)NVENC_CUDA_OFFLOAD_TARGET_NONE);

	nvenc_cuda_parse_offload_target(NULL, false, -1, &t);
	assert_int_equal((int)t.kind, (int)NVENC_CUDA_OFFLOAD_TARGET_NONE);

	/* Invalid strings -> INVALID (never silently fall back to GPU 0). */
	nvenc_cuda_parse_offload_target("cuda:-1", false, -1, &t);
	assert_int_equal((int)t.kind, (int)NVENC_CUDA_OFFLOAD_TARGET_INVALID);

	nvenc_cuda_parse_offload_target("cuda:1abc", false, -1, &t);
	assert_int_equal((int)t.kind, (int)NVENC_CUDA_OFFLOAD_TARGET_INVALID);

	nvenc_cuda_parse_offload_target("0000:01:00.8", false, -1, &t);
	assert_int_equal((int)t.kind, (int)NVENC_CUDA_OFFLOAD_TARGET_INVALID);

	nvenc_cuda_parse_offload_target("/dev/dri/renderD128", false, -1, &t);
	assert_int_equal((int)t.kind, (int)NVENC_CUDA_OFFLOAD_TARGET_INVALID);

	nvenc_cuda_parse_offload_target("not-a-gpu", false, -1, &t);
	assert_int_equal((int)t.kind, (int)NVENC_CUDA_OFFLOAD_TARGET_INVALID);
}

static void test_select_pci_target_binds_exact_gpu_and_never_falls_back(void **state)
{
	(void)state;
	struct mock_cuda_env env = {
		.device_count = 2,
		.pci_by_ordinal = {"0000:01:00.0", "0000:02:00.0", NULL, NULL},
		.pci_calls = 0,
		.ordinal_calls = 0,
	};
	struct nvenc_cuda_offload_target t;
	int dev = -1;

	/* Explicit secondary PCI GPU -> selects ordinal 1 via get_by_pci, NOT ordinal 0. */
	nvenc_cuda_parse_offload_target("0000:02:00.0", false, -1, &t);
	assert_true(nvenc_cuda_select_offload_device(&t, 0, env.device_count, mock_get_by_ordinal, mock_get_by_pci,
						     &env, &dev));
	assert_int_equal(dev, 1);
	assert_int_equal(env.pci_calls, 1);
	assert_int_equal(env.ordinal_calls, 0);

	/* Non-NVIDIA / missing PCI GPU -> MUST fail (false), never silently bind device 0! */
	dev = -1;
	nvenc_cuda_parse_offload_target("0000:06:00.0", false, -1, &t);
	assert_false(nvenc_cuda_select_offload_device(&t, 0, env.device_count, mock_get_by_ordinal, mock_get_by_pci,
						      &env, &dev));

	/* Missing cuDeviceGetByPCIBusId callback -> MUST fail cleanly for PCI targets. */
	nvenc_cuda_parse_offload_target("0000:02:00.0", false, -1, &t);
	assert_false(nvenc_cuda_select_offload_device(&t, 0, env.device_count, mock_get_by_ordinal, NULL, &env, &dev));

	/* Out-of-range explicit CUDA ordinal -> MUST fail cleanly. */
	nvenc_cuda_parse_offload_target("cuda:5", false, -1, &t);
	assert_false(nvenc_cuda_select_offload_device(&t, 0, env.device_count, mock_get_by_ordinal, mock_get_by_pci,
						      &env, &dev));

	/* Invalid target -> MUST fail cleanly. */
	nvenc_cuda_parse_offload_target("not-a-gpu", false, -1, &t);
	assert_false(nvenc_cuda_select_offload_device(&t, 0, env.device_count, mock_get_by_ordinal, mock_get_by_pci,
						      &env, &dev));

	/* Empty target -> delegates to default_gpu cleanly. */
	dev = -1;
	nvenc_cuda_parse_offload_target("", false, -1, &t);
	assert_true(nvenc_cuda_select_offload_device(&t, -1, env.device_count, mock_get_by_ordinal, mock_get_by_pci,
						     &env, &dev));
	assert_int_equal(dev, 0);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(test_parse_pci_and_cuda_ordinal_formats),
		cmocka_unit_test(test_select_pci_target_binds_exact_gpu_and_never_falls_back),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
