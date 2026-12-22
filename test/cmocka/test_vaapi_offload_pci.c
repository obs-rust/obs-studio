#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdio.h>
#include <string.h>
#include <cmocka.h>

#include "plugins/obs-ffmpeg/vaapi-device-select.h"

/* Regression tests for obs-rust/obs-studio#7464:
 * Linux Split-GPU offload persists obs-gpu-status AdapterId::Pci values
 * (e.g. "0000:01:00.0") into gpu_offload_device. VAAPI must resolve those PCI
 * addresses to DRM render nodes (/dev/dri/by-path/pci-<bdf>-render, or a sysfs
 * fallback /dev/dri/renderD*) while preserving the strict #6979 rule that an
 * unusable explicit offload target returns NULL instead of falling back to
 * GPU A. */

struct mock_vaapi_env {
	const char *const *usable;
	size_t num_usable;
	const char *sysfs_bdf;
	const char *sysfs_node;
	int sysfs_calls;
};

static bool mock_usable(const char *path, void *param)
{
	const struct mock_vaapi_env *env = (const struct mock_vaapi_env *)param;
	if (!path || !env) {
		return false;
	}
	for (size_t i = 0; i < env->num_usable; i++) {
		if (strcmp(env->usable[i], path) == 0) {
			return true;
		}
	}
	return false;
}

static bool mock_sysfs_lookup(const char *pci_bdf, char *buf, size_t buf_len, void *param)
{
	struct mock_vaapi_env *env = (struct mock_vaapi_env *)param;
	if (!env || !pci_bdf || !buf || buf_len == 0) {
		return false;
	}
	env->sysfs_calls++;
	if (!env->sysfs_bdf || !env->sysfs_node || strcmp(pci_bdf, env->sysfs_bdf) != 0) {
		return false;
	}
	int written = snprintf(buf, buf_len, "%s", env->sysfs_node);
	return written > 0 && (size_t)written < buf_len;
}

static void test_parse_pci_address_formats(void **state)
{
	(void)state;
	char bdf[32] = {0};

	assert_true(vaapi_parse_pci_address("0000:01:00.0", bdf, sizeof(bdf)));
	assert_string_equal(bdf, "0000:01:00.0");

	assert_true(vaapi_parse_pci_address("0000:0A:1B.7", bdf, sizeof(bdf)));
	assert_string_equal(bdf, "0000:0a:1b.7");

	/* Intel VMD / extended PCI domains have >4 hex digits. */
	assert_true(vaapi_parse_pci_address("10000:00:02.0", bdf, sizeof(bdf)));
	assert_string_equal(bdf, "10000:00:02.0");

	assert_true(vaapi_parse_pci_address("pci:0000:01:00.0", bdf, sizeof(bdf)));
	assert_string_equal(bdf, "0000:01:00.0");

	assert_true(vaapi_parse_pci_address("PCI:0000:06:00.0", bdf, sizeof(bdf)));
	assert_string_equal(bdf, "0000:06:00.0");

	assert_true(vaapi_parse_pci_address("pci-0000:01:00.0-render", bdf, sizeof(bdf)));
	assert_string_equal(bdf, "0000:01:00.0");

	/* Invalid / non-PCI inputs must be rejected. */
	assert_false(vaapi_parse_pci_address(NULL, bdf, sizeof(bdf)));
	assert_false(vaapi_parse_pci_address("", bdf, sizeof(bdf)));
	assert_false(vaapi_parse_pci_address("/dev/dri/renderD128", bdf, sizeof(bdf)));
	assert_false(vaapi_parse_pci_address("../0000:01:00.0", bdf, sizeof(bdf)));
	assert_false(vaapi_parse_pci_address("000:01:00.0", bdf, sizeof(bdf)));
	assert_false(vaapi_parse_pci_address("0000:01:00.8", bdf, sizeof(bdf)));
	assert_false(vaapi_parse_pci_address("0000:01:00.0/extra", bdf, sizeof(bdf)));
	assert_false(vaapi_parse_pci_address("0x1002", bdf, sizeof(bdf)));
	assert_false(vaapi_parse_pci_address("gpu1", bdf, sizeof(bdf)));

	/* Undersized output buffer must fail cleanly. */
	char tiny[8] = {0};
	assert_false(vaapi_parse_pci_address("0000:01:00.0", tiny, sizeof(tiny)));
}

static void test_resolve_pci_bdf_to_by_path_render_node(void **state)
{
	(void)state;
	static const char *const usable[] = {
		"/dev/dri/by-path/pci-0000:01:00.0-render",
		"/dev/dri/by-path/pci-0000:0a:00.0-render",
		"/dev/dri/by-path/pci-10000:00:02.0-render",
		"/dev/dri/renderD129",
	};
	static const char *const candidates[] = {"/dev/dri/renderD128"};
	struct mock_vaapi_env env = {usable, sizeof(usable) / sizeof(usable[0]), "0000:01:00.0", "/dev/dri/renderD128",
				     0};
	char resolved[128] = {0};

	const char *chosen = vaapi_resolve_offload_device("/dev/dri/by-path/pci-0000:01:00.0-render", "0000:01:00.0",
							  candidates, 1, mock_usable, mock_sysfs_lookup, &env, resolved,
							  sizeof(resolved));
	assert_non_null(chosen);
	assert_string_equal(chosen, "/dev/dri/by-path/pci-0000:01:00.0-render");
	assert_int_equal(env.sysfs_calls, 0);

	chosen = vaapi_resolve_offload_device("/dev/dri/renderD128", "0000:0A:00.0", candidates, 1, mock_usable,
					      mock_sysfs_lookup, &env, resolved, sizeof(resolved));
	assert_non_null(chosen);
	assert_string_equal(chosen, "/dev/dri/by-path/pci-0000:0a:00.0-render");

	chosen = vaapi_resolve_offload_device("/dev/dri/renderD128", "10000:00:02.0", candidates, 1, mock_usable,
					      mock_sysfs_lookup, &env, resolved, sizeof(resolved));
	assert_non_null(chosen);
	assert_string_equal(chosen, "/dev/dri/by-path/pci-10000:00:02.0-render");

	chosen = vaapi_resolve_offload_device("/dev/dri/renderD128", "pci:0000:01:00.0", candidates, 1, mock_usable,
					      mock_sysfs_lookup, &env, resolved, sizeof(resolved));
	assert_non_null(chosen);
	assert_string_equal(chosen, "/dev/dri/by-path/pci-0000:01:00.0-render");

	chosen = vaapi_resolve_offload_device("/dev/dri/renderD128", "pci-0000:01:00.0-render", candidates, 1,
					      mock_usable, mock_sysfs_lookup, &env, resolved, sizeof(resolved));
	assert_non_null(chosen);
	assert_string_equal(chosen, "/dev/dri/by-path/pci-0000:01:00.0-render");

	chosen = vaapi_resolve_offload_device("/dev/dri/renderD128", "renderD129", candidates, 1, mock_usable,
					      mock_sysfs_lookup, &env, resolved, sizeof(resolved));
	assert_non_null(chosen);
	assert_string_equal(chosen, "/dev/dri/renderD129");
}

static void test_resolve_pci_bdf_uses_sysfs_fallback_without_by_path(void **state)
{
	(void)state;
	/* Container / minimal udev host: /dev/dri/by-path is absent, only /dev/dri/renderD128 exists. */
	static const char *const usable[] = {"/dev/dri/renderD128"};
	static const char *const candidates[] = {"/dev/dri/renderD129"};
	struct mock_vaapi_env env = {usable, 1, "0000:01:00.0", "/dev/dri/renderD128", 0};
	char resolved[128] = {0};

	const char *chosen = vaapi_resolve_offload_device("/dev/dri/renderD129", "0000:01:00.0", candidates, 1,
							  mock_usable, mock_sysfs_lookup, &env, resolved,
							  sizeof(resolved));
	assert_non_null(chosen);
	assert_string_equal(chosen, "/dev/dri/renderD128");
	assert_int_equal(env.sysfs_calls, 1);
}

static void test_resolve_unusable_pci_never_silently_redirects(void **state)
{
	(void)state;
	/* Primary GPU (/dev/dri/renderD129) is usable, but requested secondary PCI 0000:01:00.0 is not. */
	static const char *const usable[] = {"/dev/dri/renderD129"};
	static const char *const candidates[] = {"/dev/dri/renderD129"};
	struct mock_vaapi_env env = {usable, 1, "0000:01:00.0", "/dev/dri/renderD128", 0};
	char resolved[128] = {0};

	const char *failed = vaapi_resolve_offload_device("/dev/dri/renderD129", "0000:01:00.0", candidates, 1,
							  mock_usable, mock_sysfs_lookup, &env, resolved,
							  sizeof(resolved));
	assert_null(failed);

	/* Explicit absolute paths keep exact behavior. */
	const char *direct = vaapi_resolve_offload_device("/dev/dri/renderD128", "/dev/dri/renderD129", candidates, 1,
							  mock_usable, mock_sysfs_lookup, &env, resolved,
							  sizeof(resolved));
	assert_non_null(direct);
	assert_string_equal(direct, "/dev/dri/renderD129");

	const char *direct_fail = vaapi_resolve_offload_device("/dev/dri/renderD129", "/dev/dri/renderD130", candidates,
							       1, mock_usable, mock_sysfs_lookup, &env, resolved,
							       sizeof(resolved));
	assert_null(direct_fail);

	/* Empty offload device delegates to vaapi_select_device. */
	const char *fallback = vaapi_resolve_offload_device("/dev/dri/renderD128", "", candidates, 1, mock_usable,
							    mock_sysfs_lookup, &env, resolved, sizeof(resolved));
	assert_non_null(fallback);
	assert_string_equal(fallback, "/dev/dri/renderD129");
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(test_parse_pci_address_formats),
		cmocka_unit_test(test_resolve_pci_bdf_to_by_path_render_node),
		cmocka_unit_test(test_resolve_pci_bdf_uses_sysfs_fallback_without_by_path),
		cmocka_unit_test(test_resolve_unusable_pci_never_silently_redirects),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
