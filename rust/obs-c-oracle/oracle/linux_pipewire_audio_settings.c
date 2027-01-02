/* The original device list of plugins/linux-pipewire/pipewire-audio-nodes.h
 * (legacy/linux-pipewire-audio-nodes.h) and the original update callbacks of
 * pipewire-audio.c.h (legacy/linux-pipewire-audio-settings.h), run on nodes
 * and settings a test describes.
 *
 * The settings getters, the stream calls and the quantum are stand-ins: the
 * getters hand over the test's settings, and what the callbacks store is
 * recorded. */
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include "obs.h"

#include "../legacy/linux-pipewire-audio-nodes.h"

/* --- The device list --------------------------------------------------- */

bool oracle_pipewire_audio_node_matches(const char *media_class, bool for_output);
bool oracle_pipewire_audio_node_matches(const char *media_class, bool for_output)
{
	return pw_audio_node_matches_direction(media_class, for_output);
}

const char *oracle_pipewire_audio_node_label(const char *description, const char *nick, const char *name);
const char *oracle_pipewire_audio_node_label(const char *description, const char *nick, const char *name)
{
	return pw_audio_node_pick_label(description, nick, name);
}

/* A list after pw_audio_node_list_init, freed by oracle_pipewire_audio_nodes_free. */
struct pw_audio_node_list *oracle_pipewire_audio_nodes_new(void);
struct pw_audio_node_list *oracle_pipewire_audio_nodes_new(void)
{
	struct pw_audio_node_list *list = malloc(sizeof(*list));
	if (list)
		pw_audio_node_list_init(list);
	return list;
}

bool oracle_pipewire_audio_nodes_add(struct pw_audio_node_list *list, const char *name, const char *description,
				     const char *nick, const char *media_class, bool for_output);
bool oracle_pipewire_audio_nodes_add(struct pw_audio_node_list *list, const char *name, const char *description,
				     const char *nick, const char *media_class, bool for_output)
{
	return pw_audio_node_list_add(list, name, description, nick, media_class, for_output);
}

size_t oracle_pipewire_audio_nodes_count(const struct pw_audio_node_list *list);
size_t oracle_pipewire_audio_nodes_count(const struct pw_audio_node_list *list)
{
	return list->count;
}

const char *oracle_pipewire_audio_nodes_id(const struct pw_audio_node_list *list, size_t i);
const char *oracle_pipewire_audio_nodes_id(const struct pw_audio_node_list *list, size_t i)
{
	return list->items[i].id;
}

const char *oracle_pipewire_audio_nodes_label(const struct pw_audio_node_list *list, size_t i);
const char *oracle_pipewire_audio_nodes_label(const struct pw_audio_node_list *list, size_t i)
{
	return list->items[i].label;
}

void oracle_pipewire_audio_nodes_free(struct pw_audio_node_list *list);
void oracle_pipewire_audio_nodes_free(struct pw_audio_node_list *list)
{
	pw_audio_node_list_free(list);
	free(list);
}

/* --- The update callbacks ---------------------------------------------- */

/* The settings a test hands to a callback. */
struct oracle_pw_settings_in {
	const char *device_id;
	int64_t channels;
	int64_t quantum;
	int64_t mix_idx;
	bool use_monitoring;
};

/* What a callback stored, and whether it stopped and then started the
 * capture's stream. */
struct oracle_pw_settings_out {
	uint32_t channels;
	int64_t quantum;
	uint64_t mix_idx;
	bool use_monitoring;
	bool stopped;
	bool started;
	char device_id[64];
};

static const struct oracle_pw_settings_in *oracle_pw_in;
static struct oracle_pw_settings_out *oracle_pw_out;

static const char *oracle_pw_get_string(obs_data_t *settings, const char *name)
{
	(void)settings;
	return strcmp(name, "device_id") == 0 ? oracle_pw_in->device_id : NULL;
}

static long long oracle_pw_get_int(obs_data_t *settings, const char *name)
{
	(void)settings;
	if (strcmp(name, "channels") == 0)
		return oracle_pw_in->channels;
	if (strcmp(name, "quantum") == 0)
		return oracle_pw_in->quantum;
	if (strcmp(name, "mix_idx") == 0)
		return oracle_pw_in->mix_idx;
	return 0;
}

static bool oracle_pw_get_bool(obs_data_t *settings, const char *name)
{
	(void)settings;
	return strcmp(name, "use_monitoring") == 0 && oracle_pw_in->use_monitoring;
}

/* The device id is copied into the result, so it is never freed. */
static char *oracle_pw_strdup(const char *s)
{
	size_t len = strlen(s);
	if (len >= sizeof(oracle_pw_out->device_id))
		len = sizeof(oracle_pw_out->device_id) - 1;
	memcpy(oracle_pw_out->device_id, s, len);
	oracle_pw_out->device_id[len] = '\0';
	return oracle_pw_out->device_id;
}

static void oracle_pw_free(void *p)
{
	(void)p;
}

/* The quantum was ported before (obs_pipewire_audio_quantum): it is recorded
 * as the setting gives it. */
static int64_t oracle_pw_quantum;

static uint32_t pw_audio_clamp_quantum(int64_t raw)
{
	oracle_pw_quantum = raw;
	return 0;
}

#define obs_data_get_string oracle_pw_get_string
#define obs_data_get_int oracle_pw_get_int
#define obs_data_get_bool oracle_pw_get_bool
#define bstrdup oracle_pw_strdup
#define bfree oracle_pw_free

/* The fields of struct pw_audio_capture and struct pw_audio_output that the
 * callbacks use. */
struct pw_audio_capture {
	char *device_id;
	uint32_t channels;
	uint32_t quantum;
};

struct pw_audio_output {
	char *target_object;
	uint32_t channels;
	uint32_t quantum;
	bool use_monitoring;
	size_t mix_idx;
};

static void pw_capture_stop_stream(struct pw_audio_capture *cap)
{
	(void)cap;
	oracle_pw_out->stopped = true;
	oracle_pw_out->started = false;
}

static bool pw_capture_start_stream(struct pw_audio_capture *cap)
{
	(void)cap;
	oracle_pw_out->started = oracle_pw_out->stopped;
	return true;
}

#include "../legacy/linux-pipewire-audio-settings.h"

/* Runs the original capture update callback on `in`. */
void oracle_pipewire_audio_capture_update(const struct oracle_pw_settings_in *in, struct oracle_pw_settings_out *out);
void oracle_pipewire_audio_capture_update(const struct oracle_pw_settings_in *in, struct oracle_pw_settings_out *out)
{
	struct pw_audio_capture cap;

	memset(&cap, 0, sizeof(cap));
	memset(out, 0, sizeof(*out));
	oracle_pw_in = in;
	oracle_pw_out = out;
	pw_capture_update(&cap, NULL);
	oracle_pw_in = NULL;
	oracle_pw_out = NULL;
	out->channels = cap.channels;
	out->quantum = oracle_pw_quantum;
}

/* Runs the original output update callback on `in`. */
void oracle_pipewire_audio_output_update(const struct oracle_pw_settings_in *in, struct oracle_pw_settings_out *out);
void oracle_pipewire_audio_output_update(const struct oracle_pw_settings_in *in, struct oracle_pw_settings_out *out)
{
	struct pw_audio_output pw_out;

	memset(&pw_out, 0, sizeof(pw_out));
	memset(out, 0, sizeof(*out));
	oracle_pw_in = in;
	oracle_pw_out = out;
	pw_output_update(&pw_out, NULL);
	oracle_pw_in = NULL;
	oracle_pw_out = NULL;
	out->channels = pw_out.channels;
	out->quantum = oracle_pw_quantum;
	out->mix_idx = pw_out.mix_idx;
	out->use_monitoring = pw_out.use_monitoring;
}
