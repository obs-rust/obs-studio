/* Module fixture for test_source_profiler_late (obs-rust/obs-studio#5903),
 * test_source_profiler_totals (#5936) and test_source_profiler_run (#5939): a
 * source whose video_render busy-waits for longer than one frame, so the
 * source profiler's late line, its plugin totals and its runs name this
 * module as its plugin. Its encoders (#6046) busy-wait in each encode call,
 * and its outputs (#6057) in each data call, so a run names them and this
 * module; the outputs count their calls (the proc late_stub_output_calls).
 * Its GPU source (#6087) keeps a texture from create to destroy, makes one
 * in update that its next video_render frees on the graphics thread, and
 * makes and frees one in each video_render; with the setting "leak" its
 * destroy leaves its texture alive, until the proc late_stub_gpu_free_leaked
 * frees it. */
#include <obs-module.h>
#include <util/platform.h>
#include <util/threading.h>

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
	busy_wait(ENCODE_NS / 4);
	/* A packet for each frame, so an interleaving output gets audio (#6057) */
	packet->data = &packet_byte;
	packet->size = 1;
	packet->pts = frame->pts;
	packet->dts = frame->pts;
	packet->type = OBS_ENCODER_AUDIO;
	*received = true;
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

/* What each data call of the stub outputs waits (#6057) */
#define OUTPUT_NS 500000ULL

static volatile long raw_video_calls;
static volatile long raw_audio_calls;
static volatile long encoded_calls;

struct stub_output {
	obs_output_t *output;
	volatile bool active;
};

static const char *output_name(void *type_data)
{
	(void)type_data;
	return "late stub output";
}

static void *output_create(obs_data_t *settings, obs_output_t *output)
{
	(void)settings;
	struct stub_output *out = bzalloc(sizeof(*out));
	out->output = output;
	return out;
}

static void output_destroy(void *data)
{
	bfree(data);
}

static bool output_start(void *data)
{
	struct stub_output *out = data;
	const bool encoded = (obs_output_get_flags(out->output) & OBS_OUTPUT_ENCODED) != 0;
	if (!obs_output_can_begin_data_capture(out->output, 0) ||
	    (encoded && !obs_output_initialize_encoders(out->output, 0)))
		return false;
	os_atomic_set_bool(&out->active, true);
	return obs_output_begin_data_capture(out->output, 0);
}

static void output_stop(void *data, uint64_t ts)
{
	(void)ts;
	struct stub_output *out = data;
	if (os_atomic_exchange_bool(&out->active, false))
		obs_output_end_data_capture(out->output);
}

static void output_raw_video(void *data, struct video_data *frame)
{
	(void)data;
	(void)frame;
	busy_wait(OUTPUT_NS);
	os_atomic_inc_long(&raw_video_calls);
}

static void output_raw_audio(void *data, struct audio_data *frames)
{
	(void)data;
	(void)frames;
	busy_wait(OUTPUT_NS);
	os_atomic_inc_long(&raw_audio_calls);
}

static void output_encoded_packet(void *data, struct encoder_packet *packet)
{
	(void)data;
	if (!packet)
		return;
	busy_wait(OUTPUT_NS);
	os_atomic_inc_long(&encoded_calls);
}

/* The calls each kind of data call got so far */
static void output_calls_proc(void *data, calldata_t *cd)
{
	(void)data;
	calldata_set_int(cd, "raw_video", os_atomic_load_long(&raw_video_calls));
	calldata_set_int(cd, "raw_audio", os_atomic_load_long(&raw_audio_calls));
	calldata_set_int(cd, "encoded", os_atomic_load_long(&encoded_calls));
}

static void register_outputs(void)
{
	struct obs_output_info raw = {
		.id = "late_stub_raw_output",
		.flags = OBS_OUTPUT_AV,
		.get_name = output_name,
		.create = output_create,
		.destroy = output_destroy,
		.start = output_start,
		.stop = output_stop,
		.raw_video = output_raw_video,
		.raw_audio = output_raw_audio,
	};
	obs_register_output(&raw);

	struct obs_output_info encoded = {
		.id = "late_stub_encoded_output",
		.flags = OBS_OUTPUT_AV | OBS_OUTPUT_ENCODED,
		.get_name = output_name,
		.create = output_create,
		.destroy = output_destroy,
		.start = output_start,
		.stop = output_stop,
		.encoded_packet = output_encoded_packet,
	};
	obs_register_output(&encoded);

	/* video only: its packets are not interleaved */
	encoded.id = "late_stub_encoded_video_output";
	encoded.flags = OBS_OUTPUT_VIDEO | OBS_OUTPUT_ENCODED;
	obs_register_output(&encoded);

	proc_handler_add(obs_get_proc_handler(),
			 "void late_stub_output_calls(out int raw_video, out int raw_audio, out int encoded)",
			 output_calls_proc, NULL);
}

/* ------------------------------------------------------------------------- */
/* the GPU source (#6087) */

/* 64 x 64 RGBA: 16384 bytes */
#define GPU_KEPT_SIZE 64
/* 32 x 32 RGBA: 4096 bytes */
#define GPU_UPDATE_SIZE 32
/* 16 x 16 RGBA: 1024 bytes */
#define GPU_RENDER_SIZE 16
/* At most this many sources leak at a time */
#define GPU_LEAKED_MAX 8

struct gpu_source {
	gs_texture_t *kept;
	/* made in update (any thread), freed by the next render */
	gs_texture_t *pending;
	bool leak;
};

/* Guards each source's pending texture and the leaked list */
static pthread_mutex_t gpu_leaked_mutex = PTHREAD_MUTEX_INITIALIZER;
static gs_texture_t *gpu_leaked[GPU_LEAKED_MAX];

/* Puts `texture` as the pending one; returns what was pending. */
static gs_texture_t *gpu_swap_pending(struct gpu_source *gpu, gs_texture_t *texture)
{
	pthread_mutex_lock(&gpu_leaked_mutex);
	gs_texture_t *previous = gpu->pending;
	gpu->pending = texture;
	pthread_mutex_unlock(&gpu_leaked_mutex);
	return previous;
}

static const char *gpu_name(void *type_data)
{
	(void)type_data;
	return "late stub gpu";
}

static gs_texture_t *gpu_texture(uint32_t size)
{
	obs_enter_graphics();
	gs_texture_t *texture = gs_texture_create(size, size, GS_RGBA, 1, NULL, 0);
	obs_leave_graphics();
	return texture;
}

static void gpu_update(void *data, obs_data_t *settings)
{
	struct gpu_source *gpu = data;
	gpu->leak = obs_data_get_bool(settings, "leak");
	gs_texture_t *texture = gpu_texture(GPU_UPDATE_SIZE);
	gs_texture_t *previous = gpu_swap_pending(gpu, texture);
	if (previous) {
		obs_enter_graphics();
		gs_texture_destroy(previous);
		obs_leave_graphics();
	}
}

static void *gpu_create(obs_data_t *settings, obs_source_t *source)
{
	(void)source;
	struct gpu_source *gpu = bzalloc(sizeof(*gpu));
	gpu->kept = gpu_texture(GPU_KEPT_SIZE);
	gpu->leak = obs_data_get_bool(settings, "leak");
	return gpu;
}

static void gpu_destroy(void *data)
{
	struct gpu_source *gpu = data;
	obs_enter_graphics();
	gs_texture_destroy(gpu_swap_pending(gpu, NULL));
	if (!gpu->leak) {
		gs_texture_destroy(gpu->kept);
	} else {
		pthread_mutex_lock(&gpu_leaked_mutex);
		size_t i = 0;
		while (i < GPU_LEAKED_MAX && gpu_leaked[i])
			i++;
		if (i < GPU_LEAKED_MAX)
			gpu_leaked[i] = gpu->kept;
		else
			gs_texture_destroy(gpu->kept);
		pthread_mutex_unlock(&gpu_leaked_mutex);
	}
	obs_leave_graphics();
	bfree(gpu);
}

static uint32_t gpu_size(void *data)
{
	(void)data;
	return GPU_KEPT_SIZE;
}

static void gpu_render(void *data, gs_effect_t *effect)
{
	struct gpu_source *gpu = data;
	(void)effect;
	gs_texture_destroy(gpu_swap_pending(gpu, NULL));
	gs_texture_destroy(gs_texture_create(GPU_RENDER_SIZE, GPU_RENDER_SIZE, GS_RGBA, 1, NULL, 0));
}

/* Frees what destroyed "leak" sources left alive; returns how many. */
static void gpu_free_leaked_proc(void *data, calldata_t *cd)
{
	(void)data;
	long long freed = 0;
	obs_enter_graphics();
	pthread_mutex_lock(&gpu_leaked_mutex);
	for (size_t i = 0; i < GPU_LEAKED_MAX; i++) {
		if (gpu_leaked[i]) {
			gs_texture_destroy(gpu_leaked[i]);
			gpu_leaked[i] = NULL;
			freed++;
		}
	}
	pthread_mutex_unlock(&gpu_leaked_mutex);
	obs_leave_graphics();
	calldata_set_int(cd, "freed", freed);
}

static void register_gpu_source(void)
{
	struct obs_source_info info = {
		.id = "late_stub_gpu",
		.type = OBS_SOURCE_TYPE_INPUT,
		.output_flags = OBS_SOURCE_VIDEO,
		.get_name = gpu_name,
		.create = gpu_create,
		.destroy = gpu_destroy,
		.update = gpu_update,
		.get_width = gpu_size,
		.get_height = gpu_size,
		.video_render = gpu_render,
	};
	obs_register_source(&info);
	proc_handler_add(obs_get_proc_handler(), "void late_stub_gpu_free_leaked(out int freed)", gpu_free_leaked_proc,
			 NULL);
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
	register_outputs();
	register_gpu_source();
	return true;
}
