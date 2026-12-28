/* A scene's Image source decodes its picture on its own thread while a
 * scene collection loads, so loading does not wait for every picture (seven
 * Image sources held the window back 570 ms on an i7-8700K).
 *
 * A public Image source that obs_load_sources() creates returns before a
 * large picture is decoded and reports 0x0 until then; the size and the
 * texture follow within a few ticks. libobs says a load is running through
 * the core proc "sources_loading". An Image source created at runtime
 * (obs-websocket CreateInput, the Add Source dialog) decodes at create, so
 * its size and a screenshot are there at once (#6084). A slideshow's slides
 * are private sources and still have their size as soon as they exist.
 * Releasing a source while its picture is still decoding must wait for the
 * decode and not crash.
 *
 * The test loads the real image-source module with core video running and
 * generates one 4096x4096 PNG (64 MiB once decoded, far more than the
 * microseconds between create and the first check).
 *
 * Core video needs a graphics module and libobs needs an X display on Linux,
 * so the cases skip without one (run under xvfb-run). */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#include <zlib.h>

#include <obs.h>
#include <obs-module.h>
#include <util/platform.h>
#include <util/threading.h>

#include <pthread.h>

#define SIDE 4096
#define PIC_CY (SIDE + 8)

static bool obs_up;
static obs_module_t *image_module;
static char dir[512];
static char pic_path[600];

/* ------------------------------------------------------------------------- */
/* PNG writer (RGB, 8 bits per channel, one colour), one row at a time */

static void put_be32(uint8_t *p, uint32_t v)
{
	p[0] = (uint8_t)(v >> 24);
	p[1] = (uint8_t)(v >> 16);
	p[2] = (uint8_t)(v >> 8);
	p[3] = (uint8_t)v;
}

static bool write_chunk(FILE *f, const char *type, const uint8_t *data, uint32_t size)
{
	uint8_t be[4];
	put_be32(be, size);
	if (fwrite(be, 1, 4, f) != 4 || fwrite(type, 1, 4, f) != 4)
		return false;
	if (size && fwrite(data, 1, size, f) != size)
		return false;
	uLong crc = crc32(0L, (const Bytef *)type, 4);
	if (size)
		crc = crc32(crc, data, size);
	put_be32(be, (uint32_t)crc);
	return fwrite(be, 1, 4, f) == 4;
}

static bool write_png(const char *path, uint32_t cx, uint32_t cy, uint8_t shade)
{
	FILE *f = fopen(path, "wb");
	if (!f)
		return false;

	static const uint8_t sig[8] = {0x89, 'P', 'N', 'G', '\r', '\n', 0x1a, '\n'};
	bool ok = fwrite(sig, 1, sizeof(sig), f) == sizeof(sig);

	uint8_t ihdr[13] = {0};
	put_be32(ihdr, cx);
	put_be32(ihdr + 4, cy);
	ihdr[8] = 8; /* bit depth */
	ihdr[9] = 2; /* colour type: RGB */
	ok = ok && write_chunk(f, "IHDR", ihdr, sizeof(ihdr));

	const size_t row_size = 1 + (size_t)cx * 3;
	uint8_t *row = malloc(row_size);
	const size_t out_size = 1 << 16;
	uint8_t *out = malloc(out_size);
	ok = ok && row && out;

	z_stream z = {0};
	ok = ok && deflateInit(&z, 9) == Z_OK;
	if (ok) {
		row[0] = 0; /* filter: none */
		memset(row + 1, shade, row_size - 1);
	}
	for (uint32_t y = 0; ok && y <= cy; y++) {
		const bool last = y == cy;
		if (!last) {
			z.next_in = row;
			z.avail_in = (uInt)row_size;
		}
		int ret;
		do {
			z.next_out = out;
			z.avail_out = (uInt)out_size;
			ret = deflate(&z, last ? Z_FINISH : Z_NO_FLUSH);
			ok = ok && (ret == Z_OK || ret == Z_STREAM_END || ret == Z_BUF_ERROR);
			const uint32_t have = (uint32_t)(out_size - z.avail_out);
			if (ok && have)
				ok = write_chunk(f, "IDAT", out, have);
		} while (ok && (z.avail_out == 0 || (last && ret != Z_STREAM_END)));
	}
	deflateEnd(&z);
	ok = ok && write_chunk(f, "IEND", NULL, 0);

	free(out);
	free(row);
	return fclose(f) == 0 && ok;
}

/* ------------------------------------------------------------------------- */

static obs_source_t *create_image(const char *name, bool private_source)
{
	obs_data_t *settings = obs_data_create();
	obs_data_set_string(settings, "file", pic_path);
	obs_source_t *source = private_source ? obs_source_create_private("image_source", name, settings)
					      : obs_source_create("image_source", name, settings, NULL);
	obs_data_release(settings);
	assert_non_null(source);
	return source;
}

static void keep_loaded(void *private_data, obs_source_t *source)
{
	obs_source_t **loaded = private_data;
	*loaded = obs_source_get_ref(source);
}

/* The way a scene collection loads it: through obs_load_sources(). */
static obs_source_t *load_image(const char *name)
{
	obs_data_t *settings = obs_data_create();
	obs_data_set_string(settings, "file", pic_path);
	obs_data_t *data = obs_data_create();
	obs_data_set_string(data, "id", "image_source");
	obs_data_set_string(data, "name", name);
	obs_data_set_obj(data, "settings", settings);
	obs_data_array_t *array = obs_data_array_create();
	obs_data_array_push_back(array, data);

	obs_source_t *source = NULL;
	obs_load_sources(array, keep_loaded, &source);

	obs_data_array_release(array);
	obs_data_release(data);
	obs_data_release(settings);
	assert_non_null(source);
	return source;
}

static bool sources_loading(bool *loading)
{
	calldata_t cd = {0};
	bool found = proc_handler_call(obs_get_proc_handler(), "sources_loading", &cd);
	*loading = calldata_bool(&cd, "loading");
	calldata_free(&cd);
	return found;
}

static bool wait_for_size(obs_source_t *source)
{
	for (int i = 0; i < 500; i++) {
		if (obs_source_get_width(source) == SIDE && obs_source_get_height(source) == PIC_CY)
			return true;
		os_sleep_ms(20);
	}
	return false;
}

/* A load returns before the picture is decoded; the size follows. */
static void scene_image_decodes_in_background(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	uint64_t start = os_gettime_ns();
	obs_source_t *source = load_image("scene image");
	uint64_t load_ns = os_gettime_ns() - start;
	uint32_t cx = obs_source_get_width(source);
	uint32_t cy = obs_source_get_height(source);
	printf("load took %.1f ms, size right after load %ux%u\n", (double)load_ns / 1e6, cx, cy);

	assert_int_equal(cx, 0);
	assert_int_equal(cy, 0);

	/* on the program output, so it ticks and loads its texture */
	obs_set_output_source(0, source);
	start = os_gettime_ns();
	bool sized = wait_for_size(source);
	printf("decoded after %.1f ms\n", (double)(os_gettime_ns() - start) / 1e6);
	assert_true(sized);

	obs_set_output_source(0, NULL);
	obs_source_release(source);
}

/* Created at runtime (CreateInput, Add Source): the size is there at once,
 * and so is the picture for a screenshot (#6084). */
static void runtime_image_decodes_at_create(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	uint64_t start = os_gettime_ns();
	obs_source_t *source = create_image("runtime image", false);
	printf("create took %.1f ms\n", (double)(os_gettime_ns() - start) / 1e6);
	assert_int_equal(obs_source_get_width(source), SIDE);
	assert_int_equal(obs_source_get_height(source), PIC_CY);
	obs_source_release(source);
}

/* The core proc says no load is running, outside obs_load_sources(). */
static void sources_loading_false_outside_a_load(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	bool loading = true;
	assert_true(sources_loading(&loading));
	assert_false(loading);
}

/* A slideshow's slide (a private source) has its size as soon as it exists. */
static void private_image_decodes_at_create(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	obs_source_t *source = create_image(NULL, true);
	assert_int_equal(obs_source_get_width(source), SIDE);
	assert_int_equal(obs_source_get_height(source), PIC_CY);
	obs_source_release(source);
}

/* Released mid-decode: destroy waits for the decode thread. */
static void release_while_decoding(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	for (int i = 0; i < 3; i++) {
		obs_source_t *source = load_image("released image");
		obs_source_release(source);
	}
	/* sources are destroyed off the caller's thread */
	os_sleep_ms(1000);
}

/* Changing the file mid-decode waits for the decode; the new size arrives. */
static void update_while_decoding(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	obs_source_t *source = load_image("updated image");
	obs_set_output_source(0, source);

	obs_data_t *settings = obs_data_create();
	obs_data_set_string(settings, "file", pic_path);
	obs_data_set_bool(settings, "linear_alpha", true);
	obs_source_update(source, settings);
	obs_data_release(settings);

	assert_true(wait_for_size(source));

	obs_set_output_source(0, NULL);
	obs_source_release(source);
}

/* ------------------------------------------------------------------------- */
/* obs-rust/obs-studio#7957: the size and the color space were read from the
 * picture while another thread decoded or freed it. */

#define SWAPS 60

struct size_reader {
	obs_source_t *source;
	volatile bool stop;
	unsigned long reads;
	unsigned long wrong;
};

static enum gs_color_space color_space_of(obs_source_t *source)
{
	const enum gs_color_space preferred = GS_CS_SRGB;
	return obs_source_get_color_space(source, 1, &preferred);
}

/* Between two pictures there is no size. Any other value is wrong. */
static void *read_sizes(void *arg)
{
	struct size_reader *reader = arg;

	while (!os_atomic_load_bool(&reader->stop)) {
		const uint32_t cx = obs_source_get_width(reader->source);
		const uint32_t cy = obs_source_get_height(reader->source);
		if ((cx != 0 && cx != 40 && cx != 24) || (cy != 0 && cy != 16 && cy != 56))
			reader->wrong++;
		if (color_space_of(reader->source) != GS_CS_SRGB)
			reader->wrong++;
		reader->reads++;
	}
	return NULL;
}

static void set_picture(obs_source_t *source, const char *path, bool unload)
{
	obs_data_t *settings = obs_data_create();
	obs_data_set_string(settings, "file", path);
	obs_data_set_bool(settings, "unload", unload);
	obs_source_update(source, settings);
	obs_data_release(settings);
}

/* A video source applies an update on the next tick. */
static bool wait_for(obs_source_t *source, uint32_t cx, uint32_t cy)
{
	for (int i = 0; i < 10000; i++) {
		if (obs_source_get_width(source) == cx && obs_source_get_height(source) == cy)
			return true;
		os_sleep_ms(1);
	}
	return false;
}

static void metadata_while_the_picture_changes(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	char wide[600], tall[600];
	snprintf(wide, sizeof(wide), "%s/wide.png", dir);
	snprintf(tall, sizeof(tall), "%s/tall.png", dir);
	assert_true(write_png(wide, 40, 16, 200));
	assert_true(write_png(tall, 24, 56, 100));

	obs_source_t *source = obs_source_create_private("image_source", NULL, NULL);
	assert_non_null(source);
	assert_int_equal(obs_source_get_width(source), 0);
	assert_int_equal(obs_source_get_height(source), 0);
	assert_int_equal(color_space_of(source), GS_CS_SRGB);

	struct size_reader reader = {.source = source};
	pthread_t thread;
	assert_int_equal(pthread_create(&thread, NULL, read_sizes, &reader), 0);
	int changed = 0;
	for (int i = 0; i < SWAPS; i++) {
		const bool first = i % 2 == 0;
		set_picture(source, first ? wide : tall, false);
		changed += wait_for(source, first ? 40 : 24, first ? 16 : 56);
	}
	os_atomic_set_bool(&reader.stop, true);
	pthread_join(thread, NULL);
	printf("%lu reads during %d changes\n", reader.reads, SWAPS);
	assert_int_equal(changed, SWAPS);
	assert_true(reader.reads > 0);
	assert_int_equal(reader.wrong, 0);

	/* Not showing, and told to unload then: no picture. */
	set_picture(source, wide, true);
	assert_true(wait_for(source, 0, 0));
	assert_int_equal(color_space_of(source), GS_CS_SRGB);

	obs_source_release(source);
	obs_wait_for_destroy_queue();
	unlink(wide);
	unlink(tall);
}

/* ------------------------------------------------------------------------- */
/* A scene collection that is still loading on another thread: its one
 * source holds obs_load_sources() inside create until the test lets go. */

static os_event_t *gate_entered;
static os_event_t *gate_open;

static const char *gate_name(void *type_data)
{
	(void)type_data;
	return "load gate";
}

static void *gate_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	(void)source;
	os_event_signal(gate_entered);
	os_event_wait(gate_open);
	return (void *)1;
}

static void gate_destroy(void *data)
{
	(void)data;
}

static struct obs_source_info gate_info = {
	.id = "test_load_gate",
	.type = OBS_SOURCE_TYPE_INPUT,
	.get_name = gate_name,
	.create = gate_create,
	.destroy = gate_destroy,
};

static void keep_nothing(void *private_data, obs_source_t *source)
{
	(void)private_data;
	(void)source;
}

static void *load_gate_thread(void *arg)
{
	(void)arg;
	obs_data_t *data = obs_data_create();
	obs_data_set_string(data, "id", "test_load_gate");
	obs_data_set_string(data, "name", "load gate");
	obs_data_array_t *array = obs_data_array_create();
	obs_data_array_push_back(array, data);
	obs_load_sources(array, keep_nothing, NULL);
	obs_data_array_release(array);
	obs_data_release(data);
	return NULL;
}

/* CreateInput from obs-websocket's thread while the frontend loads a scene
 * collection on its own: the load is not this thread's, so the Image source
 * still decodes at create and has its size and picture at once (#6084). */
static void runtime_image_during_other_thread_load(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	assert_int_equal(os_event_init(&gate_entered, OS_EVENT_TYPE_MANUAL), 0);
	assert_int_equal(os_event_init(&gate_open, OS_EVENT_TYPE_MANUAL), 0);
	obs_register_source(&gate_info);

	pthread_t loader;
	assert_int_equal(pthread_create(&loader, NULL, load_gate_thread, NULL), 0);
	os_event_wait(gate_entered);

	bool loading = true;
	assert_true(sources_loading(&loading));
	obs_source_t *source = create_image("runtime image during a load", false);
	uint32_t cx = obs_source_get_width(source);
	uint32_t cy = obs_source_get_height(source);
	printf("another thread loading: proc says %s here, size %ux%u\n", loading ? "true" : "false", cx, cy);

	os_event_signal(gate_open);
	pthread_join(loader, NULL);
	obs_source_t *gate = obs_get_source_by_name("load gate");
	if (gate) {
		obs_source_remove(gate);
		obs_source_release(gate);
	}
	os_event_destroy(gate_entered);
	os_event_destroy(gate_open);

	obs_source_release(source);
	assert_false(loading);
	assert_int_equal(cx, SIDE);
	assert_int_equal(cy, PIC_CY);
}

/* ------------------------------------------------------------------------- */

static int group_setup(void **state)
{
	(void)state;

	const char *display = getenv("DISPLAY");
	if (!display || !*display)
		return 0;

	if (!obs_startup("en-US", NULL, NULL))
		return 0;

	struct obs_video_info ovi = {
		.graphics_module = GRAPHICS_MODULE_PATH,
		.fps_num = 30,
		.fps_den = 1,
		.base_width = 64,
		.base_height = 64,
		.output_width = 64,
		.output_height = 64,
		.output_format = VIDEO_FORMAT_NV12,
		.colorspace = VIDEO_CS_709,
		.range = VIDEO_RANGE_PARTIAL,
		.scale_type = OBS_SCALE_BICUBIC,
	};
	int ret = obs_reset_video(&ovi);
	if (ret != OBS_VIDEO_SUCCESS) {
		fprintf(stderr, "obs_reset_video failed: %d\n", ret);
		obs_shutdown();
		return 0;
	}

	if (obs_open_module(&image_module, IMAGE_SOURCE_MODULE_PATH, IMAGE_SOURCE_DATA_PATH) != MODULE_SUCCESS ||
	    !obs_init_module(image_module)) {
		fprintf(stderr, "could not load the image-source module\n");
		obs_shutdown();
		return -1;
	}

	const char *tmp = getenv("TMPDIR") ? getenv("TMPDIR") : "/tmp";
	snprintf(dir, sizeof(dir), "%s/obs-image-async-%d", tmp, (int)getpid());
	snprintf(pic_path, sizeof(pic_path), "%s/picture.png", dir);
	if (os_mkdirs(dir) == MKDIR_ERROR || !write_png(pic_path, SIDE, PIC_CY, 90)) {
		fprintf(stderr, "could not write the picture %s\n", pic_path);
		obs_shutdown();
		return -1;
	}

	obs_up = true;
	return 0;
}

static int group_teardown(void **state)
{
	(void)state;
	if (*pic_path)
		unlink(pic_path);
	if (*dir)
		rmdir(dir);
	if (obs_up) {
		obs_set_output_source(0, NULL);
		obs_shutdown();
		obs_up = false;
	}
	return 0;
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(scene_image_decodes_in_background),
		cmocka_unit_test(runtime_image_decodes_at_create),
		cmocka_unit_test(sources_loading_false_outside_a_load),
		cmocka_unit_test(runtime_image_during_other_thread_load),
		cmocka_unit_test(private_image_decodes_at_create),
		cmocka_unit_test(release_while_decoding),
		cmocka_unit_test(update_while_decoding),
		cmocka_unit_test(metadata_while_the_picture_changes),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
