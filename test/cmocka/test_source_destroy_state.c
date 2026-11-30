/* What obs_source_destroy() leaves behind (#5998), read through the real
 * libobs after the last obs_source_release() of a source:
 *
 * - a second destroy of a source whose deferred destroy has not run yet
 *   (an addref after the last release, then a release) logs "Double
 *   destroy just occurred. ..." at LOG_ERROR and does nothing else: the
 *   type's destroy runs once, "source_destroy" fires once;
 * - a filter whose last reference goes while it is still attached leaves
 *   its parent's chain (without a release of the parent's reference), with
 *   the parent's "filter_remove" signal;
 * - a source's own filters are removed first, in chain order, each with
 *   the source's "filter_remove" signal, and their destroys run before
 *   the source's;
 * - an audio source is unlinked from the core's audio source list, from
 *   the middle, the head and the tail; a source that is not audio leaves
 *   the list alone;
 * - a public source is no longer found by name or UUID, a private one no
 *   longer by UUID, a scene no longer in its canvas;
 * - a private source with a canvas gives back its weak canvas reference.
 *
 * The deferred destroy runs on the destruction thread; a blocker source
 * whose type destroy waits on an event holds that thread, so the source of
 * the double destroy is still alive for the second release. The core global
 * is hidden from tests, so the audio list head is read through the
 * sources' own links. */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdio.h>
#include <string.h>
#include <cmocka.h>

#include <obs-internal.h>
#include <util/threading.h>

#define INPUT_ID "test_source_destroy_input"
#define AUDIO_ID "test_source_destroy_audio"
#define FILTER_ID "test_source_destroy_filter"
#define BLOCKER_ID "test_source_destroy_blocker"

#define DOUBLE_DESTROY                                         \
	"Double destroy just occurred. Something called addref " \
	"on a source after it was already fully released, I guess."

#define MAX_LOGS 64
#define MAX_EVENTS 32

struct log_capture {
	unsigned count;
	int level[MAX_LOGS];
	char message[MAX_LOGS][160];
};

static struct log_capture logs;
static pthread_mutex_t logs_mutex;

#if defined(__GNUC__) || defined(__clang__)
static void capture_log(int level, const char *format, va_list args, void *param) __attribute__((format(printf, 2, 0)));
#endif
static void capture_log(int level, const char *format, va_list args, void *param)
{
	(void)param;
	pthread_mutex_lock(&logs_mutex);
	if (logs.count < MAX_LOGS) {
		logs.level[logs.count] = level;
		vsnprintf(logs.message[logs.count], sizeof(logs.message[0]), format, args);
		logs.count++;
	}
	pthread_mutex_unlock(&logs_mutex);
}

static log_handler_t saved_handler;
static void *saved_param;

static void capture_start(void)
{
	memset(&logs, 0, sizeof(logs));
	base_get_log_handler(&saved_handler, &saved_param);
	base_set_log_handler(capture_log, NULL);
}

static void capture_stop(void)
{
	base_set_log_handler(saved_handler, saved_param);
}

/* How many messages equal `message` at `level`. */
static unsigned logged(int level, const char *message)
{
	unsigned found = 0;
	for (unsigned i = 0; i < logs.count; i++) {
		if (logs.level[i] == level && strcmp(logs.message[i], message) == 0)
			found++;
	}
	return found;
}

/* What happened, in order, from the test thread and the destruction
 * thread alike. */
static struct {
	unsigned count;
	char text[MAX_EVENTS][128];
} events;
static pthread_mutex_t events_mutex;

static void event(const char *kind, const char *name)
{
	pthread_mutex_lock(&events_mutex);
	if (events.count < MAX_EVENTS) {
		snprintf(events.text[events.count], sizeof(events.text[0]), "%s:%s", kind, name);
		events.count++;
	}
	pthread_mutex_unlock(&events_mutex);
}

static unsigned events_of(const char *text)
{
	unsigned found = 0;
	for (unsigned i = 0; i < events.count; i++) {
		if (strcmp(events.text[i], text) == 0)
			found++;
	}
	return found;
}

/* The index of the first event equal to `text`, or -1. */
static int event_at(const char *text)
{
	for (unsigned i = 0; i < events.count; i++) {
		if (strcmp(events.text[i], text) == 0)
			return (int)i;
	}
	return -1;
}

static void reset(void)
{
	memset(&events, 0, sizeof(events));
}

/* Each source's data is a copy of its name, for the destroy event. */
static const char *probe_name(void *unused)
{
	(void)unused;
	return "destroy probe";
}

static void *probe_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	return bstrdup(obs_source_get_name(source));
}

static void probe_destroy(void *data)
{
	event("destroy", data);
	bfree(data);
}

static uint32_t probe_size(void *data)
{
	(void)data;
	return 16;
}

static void probe_render(void *data, gs_effect_t *effect)
{
	(void)data;
	(void)effect;
}

/* The blocker's type destroy holds the destruction thread until the test
 * lets it go. */
static os_event_t *blocker_entered;
static os_event_t *blocker_release;

static void blocker_destroy(void *data)
{
	os_event_signal(blocker_entered);
	os_event_wait(blocker_release);
	bfree(data);
}

static struct obs_source_info input_info = {
	.id = INPUT_ID,
	.type = OBS_SOURCE_TYPE_INPUT,
	.output_flags = OBS_SOURCE_VIDEO,
	.get_name = probe_name,
	.create = probe_create,
	.destroy = probe_destroy,
	.get_width = probe_size,
	.get_height = probe_size,
	.video_render = probe_render,
};

static struct obs_source_info audio_info = {
	.id = AUDIO_ID,
	.type = OBS_SOURCE_TYPE_INPUT,
	.output_flags = OBS_SOURCE_AUDIO,
	.get_name = probe_name,
	.create = probe_create,
	.destroy = probe_destroy,
};

static struct obs_source_info filter_info = {
	.id = FILTER_ID,
	.type = OBS_SOURCE_TYPE_FILTER,
	.output_flags = OBS_SOURCE_VIDEO,
	.get_name = probe_name,
	.create = probe_create,
	.destroy = probe_destroy,
	.video_render = probe_render,
};

static struct obs_source_info blocker_info = {
	.id = BLOCKER_ID,
	.type = OBS_SOURCE_TYPE_INPUT,
	.output_flags = OBS_SOURCE_VIDEO,
	.get_name = probe_name,
	.create = probe_create,
	.destroy = blocker_destroy,
	.get_width = probe_size,
	.get_height = probe_size,
	.video_render = probe_render,
};

static int setup(void **unused)
{
	(void)unused;
	if (pthread_mutex_init(&logs_mutex, NULL) != 0 || pthread_mutex_init(&events_mutex, NULL) != 0)
		return -1;
	if (os_event_init(&blocker_entered, OS_EVENT_TYPE_AUTO) != 0 ||
	    os_event_init(&blocker_release, OS_EVENT_TYPE_AUTO) != 0)
		return -1;
	if (!obs_startup("en-US", NULL, NULL))
		return -1;
	obs_register_source(&input_info);
	obs_register_source(&audio_info);
	obs_register_source(&filter_info);
	obs_register_source(&blocker_info);
	return 0;
}

static int teardown(void **unused)
{
	(void)unused;
	obs_shutdown();
	os_event_destroy(blocker_entered);
	os_event_destroy(blocker_release);
	pthread_mutex_destroy(&events_mutex);
	pthread_mutex_destroy(&logs_mutex);
	return 0;
}

static void release(obs_source_t *source)
{
	obs_source_release(source);
	obs_wait_for_destroy_queue();
}

static void on_source_destroy(void *param, calldata_t *data)
{
	(void)param;
	obs_source_t *source = calldata_ptr(data, "source");
	event("source_destroy", obs_source_get_name(source));
}

static void on_filter_remove(void *param, calldata_t *data)
{
	(void)param;
	obs_source_t *source = calldata_ptr(data, "source");
	obs_source_t *filter = calldata_ptr(data, "filter");
	char text[64];
	snprintf(text, sizeof(text), "%s>%s", obs_source_get_name(source), obs_source_get_name(filter));
	event("filter_remove", text);
}

static void watch_filter_remove(obs_source_t *source)
{
	signal_handler_connect(obs_source_get_signal_handler(source), "filter_remove", on_filter_remove, NULL);
}

/* What the hidden obs_source_addref() does: one more strong reference on
 * the source's control, also after the last one went. */
static void addref(obs_source_t *source)
{
	obs_weak_source_t *control = (obs_weak_source_t *)source->context.control;
	os_atomic_inc_long(&control->ref.refs);
}

static bool found_by_name(const char *name)
{
	obs_source_t *found = obs_get_source_by_name(name);
	obs_source_release(found);
	return found != NULL;
}

static bool found_by_uuid(const char *uuid)
{
	obs_source_t *found = obs_get_source_by_uuid(uuid);
	obs_source_release(found);
	return found != NULL;
}

static bool found_in_canvas(obs_canvas_t *canvas, const char *name)
{
	obs_source_t *found = obs_canvas_get_source_by_name(canvas, name);
	obs_source_release(found);
	return found != NULL;
}

static void double_destroy_is_logged_and_ignored(void **unused)
{
	(void)unused;
	reset();
	signal_handler_connect(obs_get_signal_handler(), "source_destroy", on_source_destroy, NULL);

	obs_source_t *blocker = obs_source_create(BLOCKER_ID, "destroy blocker", NULL, NULL);
	obs_source_t *source = obs_source_create(INPUT_ID, "double destroy", NULL, NULL);
	assert_non_null(blocker);
	assert_non_null(source);
	/* Two weak references: each release that destroys drops the source's
	 * own weak reference once more. */
	obs_weak_source_t *weak = obs_source_get_weak_source(source);
	obs_weak_source_t *spare = obs_source_get_weak_source(source);
	assert_ptr_equal(spare, weak);

	/* The destruction thread waits in the blocker's type destroy. */
	obs_source_release(blocker);
	os_event_wait(blocker_entered);

	capture_start();
	obs_source_release(source);
	assert_int_equal(source->destroying, 1);
	/* The deferred destroy waits behind the blocker: the source is alive.
	 * An addref after the last release, then a release, destroys again. */
	addref(source);
	obs_source_release(source);
	capture_stop();

	assert_int_equal(logged(LOG_ERROR, DOUBLE_DESTROY), 1);
	/* Nothing of the deferred destroy ran yet. */
	assert_int_equal(events_of("destroy:double destroy"), 0);
	assert_int_equal(events_of("source_destroy:double destroy"), 0);

	os_event_signal(blocker_release);
	obs_wait_for_destroy_queue();
	signal_handler_disconnect(obs_get_signal_handler(), "source_destroy", on_source_destroy, NULL);

	/* The second destroy queued nothing: one deferred destroy ran. */
	assert_int_equal(events_of("destroy:double destroy"), 1);
	assert_int_equal(events_of("source_destroy:double destroy"), 1);
	assert_int_equal(events_of("source_destroy:destroy blocker"), 1);
	/* The second release took the spare weak reference; the control goes
	 * with the last one. */
	assert_null(obs_weak_source_get_source(weak));
	obs_weak_source_release(weak);
}

static void attached_filter_leaves_its_parents_chain(void **unused)
{
	(void)unused;
	reset();
	obs_source_t *parent = obs_source_create(INPUT_ID, "filter parent", NULL, NULL);
	obs_source_t *filter = obs_source_create(FILTER_ID, "attached filter", NULL, NULL);
	obs_source_t *other = obs_source_create(FILTER_ID, "other filter", NULL, NULL);
	assert_non_null(parent);
	assert_non_null(filter);
	assert_non_null(other);
	obs_source_filter_add(parent, other);
	obs_source_filter_add(parent, filter);
	assert_int_equal(obs_source_filter_count(parent), 2);
	assert_ptr_equal(filter->filter_parent, parent);
	watch_filter_remove(parent);

	/* Our reference, then the parent's: the filter is destroyed while it
	 * is still in the chain. */
	obs_source_release(filter);
	obs_source_release(filter);
	obs_wait_for_destroy_queue();

	assert_int_equal(events_of("filter_remove:filter parent>attached filter"), 1);
	assert_int_equal(events_of("destroy:attached filter"), 1);
	assert_int_equal(obs_source_filter_count(parent), 1);
	assert_ptr_equal(parent->filters.array[0], other);
	/* The other filter is still the parent's, with its reference. */
	assert_int_equal(events_of("destroy:other filter"), 0);
	assert_ptr_equal(other->filter_parent, parent);
	obs_source_release(other);

	reset();
	release(parent);
	assert_int_equal(events_of("filter_remove:filter parent>other filter"), 1);
	assert_int_equal(events_of("destroy:other filter"), 1);
	assert_int_equal(events_of("destroy:filter parent"), 1);
	assert_int_equal(events_of("destroy:attached filter"), 0);
}

static void own_filters_are_removed_first(void **unused)
{
	(void)unused;
	reset();
	obs_source_t *source = obs_source_create(INPUT_ID, "filtered source", NULL, NULL);
	obs_source_t *a = obs_source_create(FILTER_ID, "filter a", NULL, NULL);
	obs_source_t *b = obs_source_create(FILTER_ID, "filter b", NULL, NULL);
	obs_source_t *c = obs_source_create(FILTER_ID, "filter c", NULL, NULL);
	assert_non_null(source);
	/* Each one goes to the front of the chain: c, b, a. */
	obs_source_filter_add(source, a);
	obs_source_filter_add(source, b);
	obs_source_filter_add(source, c);
	obs_source_release(a);
	obs_source_release(b);
	obs_source_release(c);
	assert_ptr_equal(source->filters.array[0], c);
	watch_filter_remove(source);

	release(source);

	int rc = event_at("filter_remove:filtered source>filter c");
	int rb = event_at("filter_remove:filtered source>filter b");
	int ra = event_at("filter_remove:filtered source>filter a");
	int dc = event_at("destroy:filter c");
	int db = event_at("destroy:filter b");
	int da = event_at("destroy:filter a");
	int ds = event_at("destroy:filtered source");
	assert_true(rc >= 0 && rb > rc && ra > rb);
	/* The filters' destroys are queued first, in the order removed (each
	 * may run while the next filter is being removed), and the source's
	 * own after every removal. */
	assert_true(dc >= 0 && db > dc && da > db && ds > da && ds > ra);
	assert_int_equal(events.count, 7);
}

/* The source heads the audio list: the list head points at it. */
static void assert_head(const obs_source_t *source)
{
	assert_non_null(source->prev_next_audio_source);
	assert_ptr_equal(*source->prev_next_audio_source, source);
}

static void audio_source_is_unlinked(void **unused)
{
	(void)unused;
	reset();
	obs_source_t *a = obs_source_create(AUDIO_ID, "audio a", NULL, NULL);
	obs_source_t *b = obs_source_create_private(AUDIO_ID, "audio b", NULL);
	obs_source_t *c = obs_source_create(AUDIO_ID, "audio c", NULL, NULL);
	obs_source_t *d = obs_source_create(AUDIO_ID, "audio d", NULL, NULL);
	obs_source_t *video = obs_source_create(INPUT_ID, "not audio", NULL, NULL);
	assert_non_null(a);
	assert_non_null(b);
	assert_non_null(c);
	assert_non_null(d);
	assert_non_null(video);
	/* d, c, b, a. */
	assert_head(d);
	struct obs_source **head = d->prev_next_audio_source;
	assert_ptr_equal(d->next_audio_source, c);
	assert_ptr_equal(c->next_audio_source, b);
	assert_ptr_equal(b->next_audio_source, a);

	/* A source that is not audio leaves the list alone. */
	release(video);
	assert_head(d);
	assert_ptr_equal(d->next_audio_source, c);

	/* From the middle: the previous one links past it, both ways. */
	release(b);
	assert_ptr_equal(c->next_audio_source, a);
	assert_ptr_equal(a->prev_next_audio_source, &c->next_audio_source);

	/* The head: the next one heads the list. */
	release(d);
	assert_head(c);
	assert_ptr_equal(c->prev_next_audio_source, head);
	assert_ptr_equal(c->next_audio_source, a);

	/* The tail: the previous one ends the list. */
	release(a);
	assert_head(c);
	assert_null(c->next_audio_source);

	release(c);
	assert_int_equal(events_of("destroy:audio a"), 1);
	assert_int_equal(events_of("destroy:audio b"), 1);
	assert_int_equal(events_of("destroy:audio c"), 1);
	assert_int_equal(events_of("destroy:audio d"), 1);
}

static void lookups_no_longer_find_it(void **unused)
{
	(void)unused;
	reset();
	obs_source_t *source = obs_source_create(INPUT_ID, "public destroyed", NULL, NULL);
	obs_source_t *hidden = obs_source_create_private(INPUT_ID, "private destroyed", NULL);
	assert_non_null(source);
	assert_non_null(hidden);
	char uuid[64];
	char hidden_uuid[64];
	snprintf(uuid, sizeof(uuid), "%s", obs_source_get_uuid(source));
	snprintf(hidden_uuid, sizeof(hidden_uuid), "%s", obs_source_get_uuid(hidden));
	assert_true(found_by_name("public destroyed"));
	assert_true(found_by_uuid(uuid));
	assert_true(found_by_uuid(hidden_uuid));

	/* Gone from the lists as soon as the release returns, before the
	 * deferred destroy. */
	obs_source_release(source);
	assert_false(found_by_name("public destroyed"));
	assert_false(found_by_uuid(uuid));
	obs_source_release(hidden);
	assert_false(found_by_uuid(hidden_uuid));
	obs_wait_for_destroy_queue();
	assert_int_equal(events_of("destroy:public destroyed"), 1);
	assert_int_equal(events_of("destroy:private destroyed"), 1);

	/* A scene on its own canvas leaves that canvas's list, not the public
	 * one (it was never there). */
	obs_canvas_t *canvas = obs_canvas_create_private("destroy canvas", NULL, EPHEMERAL);
	assert_non_null(canvas);
	obs_scene_t *scene = obs_canvas_scene_create(canvas, "destroyed scene");
	assert_non_null(scene);
	obs_source_t *scene_source = obs_scene_get_source(scene);
	snprintf(uuid, sizeof(uuid), "%s", obs_source_get_uuid(scene_source));
	assert_true(found_in_canvas(canvas, "destroyed scene"));
	assert_true(found_by_uuid(uuid));
	obs_scene_release(scene);
	assert_false(found_in_canvas(canvas, "destroyed scene"));
	assert_false(found_by_uuid(uuid));
	obs_wait_for_destroy_queue();
	obs_canvas_remove(canvas);
	obs_canvas_release(canvas);
}

static long weak_refs(obs_canvas_t *canvas)
{
	obs_weak_canvas_t *weak = (obs_weak_canvas_t *)canvas->context.control;
	return os_atomic_load_long(&weak->ref.weak_refs);
}

static void private_source_gives_back_its_weak_canvas(void **unused)
{
	(void)unused;
	reset();
	obs_canvas_t *canvas = obs_canvas_create_private("destroy weak canvas", NULL, EPHEMERAL);
	assert_non_null(canvas);
	obs_scene_t *original = obs_canvas_scene_create(canvas, "weak original");
	assert_non_null(original);
	long before = weak_refs(canvas);

	obs_scene_t *copy = obs_scene_duplicate(original, "weak private copy", OBS_SCENE_DUP_PRIVATE_REFS);
	assert_non_null(copy);
	obs_source_t *copy_source = obs_scene_get_source(copy);
	assert_true(copy_source->context.private);
	assert_non_null(copy_source->canvas);
	assert_int_equal(weak_refs(canvas), before + 1);

	/* Given back by the destroy itself, before the deferred part. */
	obs_scene_release(copy);
	assert_int_equal(weak_refs(canvas), before);
	obs_wait_for_destroy_queue();
	assert_int_equal(weak_refs(canvas), before);

	obs_scene_release(original);
	obs_wait_for_destroy_queue();
	obs_canvas_remove(canvas);
	obs_canvas_release(canvas);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(double_destroy_is_logged_and_ignored),
		cmocka_unit_test(attached_filter_leaves_its_parents_chain),
		cmocka_unit_test(own_filters_are_removed_first),
		cmocka_unit_test(audio_source_is_unlinked),
		cmocka_unit_test(lookups_no_longer_find_it),
		cmocka_unit_test(private_source_gives_back_its_weak_canvas),
	};
	return cmocka_run_group_tests(tests, setup, teardown);
}
