/* Module fixture for test_module_owner (obs-rust/obs-studio#5879): one type
 * of each kind registered while the module loads, a versioned source, and a
 * source registered in obs_module_post_load. */
#include <obs-module.h>

OBS_DECLARE_MODULE()

static int instance_data;

static const char *stub_name(void *type_data)
{
	(void)type_data;
	return "owner stub";
}

#define STUB_CREATE(kind, owner_type)                                     \
	static void *stub_create_##kind(obs_data_t *settings, owner_type *owner) \
	{                                                                    \
		(void)settings;                                              \
		(void)owner;                                                 \
		return &instance_data;                                       \
	}
STUB_CREATE(source, obs_source_t)
STUB_CREATE(output, obs_output_t)
STUB_CREATE(encoder, obs_encoder_t)
STUB_CREATE(service, obs_service_t)

static void stub_destroy(void *data)
{
	(void)data;
}

static bool stub_start(void *data)
{
	(void)data;
	return false;
}

static void stub_stop(void *data, uint64_t ts)
{
	(void)data;
	(void)ts;
}

static bool stub_encode(void *data, struct encoder_frame *frame, struct encoder_packet *packet, bool *received)
{
	(void)data;
	(void)frame;
	(void)packet;
	*received = false;
	return true;
}

static const char *stub_protocol(void *data)
{
	(void)data;
	return "RTMP";
}

static void register_source(const char *id, uint32_t version)
{
	struct obs_source_info info = {0};
	info.id = id;
	info.type = OBS_SOURCE_TYPE_INPUT;
	info.version = version;
	info.get_name = stub_name;
	info.create = stub_create_source;
	info.destroy = stub_destroy;
	obs_register_source(&info);
}

bool obs_module_load(void)
{
	register_source("owner_source", 0);
	/* Registered as "owner_versioned_v2"; the module's list names the
	 * unversioned id. */
	register_source("owner_versioned", 2);

	struct obs_output_info output = {0};
	output.id = "owner_output";
	output.get_name = stub_name;
	output.create = stub_create_output;
	output.destroy = stub_destroy;
	output.start = stub_start;
	output.stop = stub_stop;
	obs_register_output(&output);

	struct obs_encoder_info encoder = {0};
	encoder.id = "owner_encoder";
	encoder.type = OBS_ENCODER_VIDEO;
	encoder.codec = "owner";
	encoder.get_name = stub_name;
	encoder.create = stub_create_encoder;
	encoder.destroy = stub_destroy;
	encoder.encode = stub_encode;
	obs_register_encoder(&encoder);

	struct obs_service_info service = {0};
	service.id = "owner_service";
	service.get_name = stub_name;
	service.create = stub_create_service;
	service.destroy = stub_destroy;
	service.get_protocol = stub_protocol;
	obs_register_service(&service);
	return true;
}

void obs_module_post_load(void)
{
	register_source("owner_post_source", 0);
}
