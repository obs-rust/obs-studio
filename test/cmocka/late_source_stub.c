/* Module fixture for test_source_profiler_late (obs-rust/obs-studio#5903),
 * test_source_profiler_totals (#5936) and test_source_profiler_run (#5939): a
 * source whose video_render busy-waits for longer than one frame, so the
 * source profiler's late line, its plugin totals and its runs name this
 * module as its plugin. Its encoders (#6046) busy-wait in each encode call,
 * so a run names them and this module. */
#include <obs-module.h>
#include <util/platform.h>

OBS_DECLARE_MODULE()

/* Longer than one frame at 30 fps (33.3 ms). */
#define SLOW_NS 45000000ULL

static int instance_data;

static const char *slow_name(void *type_data)
{
	(void)type_data;
	return "late stub";
}

static void *slow_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	(void)source;
	return &instance_data;
}

static void slow_destroy(void *data)
{
	(void)data;
}

static uint32_t slow_size(void *data)
{
	(void)data;
	return 8;
}

static void slow_render(void *data, gs_effect_t *effect)
{
	(void)data;
	(void)effect;
	const uint64_t end = os_gettime_ns() + SLOW_NS;
	while (os_gettime_ns() < end)
		;
}

/* What each encode call of the stub encoders waits (#6046) */
#define ENCODE_NS 2000000ULL

static uint8_t packet_byte;

static void busy_wait(uint64_t ns)
{
	const uint64_t end = os_gettime_ns() + ns;
	while (os_gettime_ns() < end)
		;
}

static const char *encoder_name(void *type_data)
{
	(void)type_data;
	return "late stub encoder";
}

static void *encoder_create(obs_data_t *settings, obs_encoder_t *encoder)
{
	(void)settings;
	(void)encoder;
	return &instance_data;
}

static void video_packet(struct encoder_packet *packet, int64_t pts, bool *received)
{
	packet->data = &packet_byte;
	packet->size = 1;
	packet->pts = pts;
	packet->dts = pts;
	packet->type = OBS_ENCODER_VIDEO;
	packet->keyframe = true;
	*received = true;
}

static bool raw_encode(void *data, struct encoder_frame *frame, struct encoder_packet *packet, bool *received)
{
	(void)data;
	busy_wait(ENCODE_NS);
	video_packet(packet, frame->pts, received);
	return true;
}

static bool texture_encode(void *data, struct encoder_texture *texture, int64_t pts, uint64_t lock_key,
			   uint64_t *next_key, struct encoder_packet *packet, bool *received)
{
	(void)data;
	(void)texture;
	(void)lock_key;
	(void)next_key;
	busy_wait(ENCODE_NS);
	video_packet(packet, pts, received);
	return true;
}

static bool audio_encode(void *data, struct encoder_frame *frame, struct encoder_packet *packet, bool *received)
{
	(void)data;
	(void)frame;
	(void)packet;
	busy_wait(ENCODE_NS / 4);
	*received = false;
	return true;
}

static size_t audio_frame_size(void *data)
{
	(void)data;
	return 1024;
}

static void register_encoders(void)
{
	struct obs_encoder_info raw = {
		.id = "late_stub_raw_encoder",
		.type = OBS_ENCODER_VIDEO,
		.codec = "h264",
		.get_name = encoder_name,
		.create = encoder_create,
		.destroy = slow_destroy,
		.encode = raw_encode,
	};
	obs_register_encoder(&raw);

	/* texture only, like a hardware encoder */
	struct obs_encoder_info texture = {
		.id = "late_stub_texture_encoder",
		.type = OBS_ENCODER_VIDEO,
		.codec = "h264",
		.get_name = encoder_name,
		.create = encoder_create,
		.destroy = slow_destroy,
		.encode_texture2 = texture_encode,
		.caps = OBS_ENCODER_CAP_PASS_TEXTURE,
	};
	obs_register_encoder(&texture);

	struct obs_encoder_info audio = {
		.id = "late_stub_audio_encoder",
		.type = OBS_ENCODER_AUDIO,
		.codec = "aac",
		.get_name = encoder_name,
		.create = encoder_create,
		.destroy = slow_destroy,
		.encode = audio_encode,
		.get_frame_size = audio_frame_size,
	};
	obs_register_encoder(&audio);
}

bool obs_module_load(void)
{
	struct obs_source_info info = {
		.id = "late_stub_slow",
		.type = OBS_SOURCE_TYPE_INPUT,
		.output_flags = OBS_SOURCE_VIDEO,
		.get_name = slow_name,
		.create = slow_create,
		.destroy = slow_destroy,
		.get_width = slow_size,
		.get_height = slow_size,
		.video_render = slow_render,
	};
	obs_register_source(&info);
	register_encoders();
	return true;
}
