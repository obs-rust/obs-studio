/* The owning module of each source, output, encoder and service instance
 * (obs-rust/obs-studio#5879), the base of plugin observability (#4513).
 * libobs records it at create, from the module that registered the type:
 * also for a versioned source and for a type that the module registered in
 * obs_module_post_load. libobs's own types and a source whose type is not
 * registered have no owner. */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <string.h>
#include <cmocka.h>
#include "obs-internal.h"

static obs_module_t *module;

static int setup(void **state)
{
	(void)state;
	if (!obs_startup("en-US", NULL, NULL))
		return -1;
	module = NULL;
	if (obs_open_module(&module, OWNER_STUB_PATH, "") != MODULE_SUCCESS || !obs_init_module(module))
		return -1;
	obs_post_load_modules();
	return 0;
}

static int teardown(void **state)
{
	(void)state;
	obs_shutdown();
	return 0;
}

static obs_module_t *source_owner(obs_source_t *source)
{
	assert_non_null(source);
	return obs_context_owner(&source->context);
}

static void sources(void **state)
{
	(void)state;
	obs_source_t *plain = obs_source_create("owner_source", "plain", NULL, NULL);
	obs_source_t *versioned = obs_source_create("owner_versioned_v2", "versioned", NULL, NULL);
	obs_source_t *post = obs_source_create("owner_post_source", "post", NULL, NULL);
	obs_source_t *missing = obs_source_create("owner_not_registered", "missing", NULL, NULL);
	obs_scene_t *scene = obs_scene_create("scene");

	assert_ptr_equal(source_owner(plain), module);
	assert_ptr_equal(source_owner(versioned), module);
	assert_ptr_equal(source_owner(post), module);
	assert_null(source_owner(missing));
	assert_null(source_owner(obs_scene_get_source(scene)));

	/* The public lookup by id is unchanged, apart from a type registered
	 * in post-load, which now names its module too. */
	assert_ptr_equal(obs_source_get_module("owner_versioned"), module);
	assert_null(obs_source_get_module("owner_versioned_v2"));
	assert_ptr_equal(obs_source_get_module("owner_post_source"), module);

	obs_scene_release(scene);
	obs_source_release(missing);
	obs_source_release(post);
	obs_source_release(versioned);
	obs_source_release(plain);
}

static void outputs_encoders_services(void **state)
{
	(void)state;
	obs_output_t *output = obs_output_create("owner_output", "output", NULL, NULL);
	obs_encoder_t *encoder = obs_video_encoder_create("owner_encoder", "encoder", NULL, NULL);
	obs_service_t *service = obs_service_create("owner_service", "service", NULL, NULL);
	obs_output_t *missing_output = obs_output_create("owner_not_registered", "missing", NULL, NULL);

	assert_non_null(output);
	assert_non_null(encoder);
	assert_non_null(service);
	assert_non_null(missing_output);
	assert_ptr_equal(obs_context_owner(&output->context), module);
	assert_ptr_equal(obs_context_owner(&encoder->context), module);
	assert_ptr_equal(obs_context_owner(&service->context), module);
	assert_null(obs_context_owner(&missing_output->context));

	obs_output_release(missing_output);
	obs_service_release(service);
	obs_encoder_release(encoder);
	obs_output_release(output);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup_teardown(sources, setup, teardown),
		cmocka_unit_test_setup_teardown(outputs_encoders_services, setup, teardown),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
