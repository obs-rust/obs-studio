/* Tier 3: the unchanged extracted obs_source_init_audio_hotkeys()
 * (libobs/obs-source-audio-hotkeys.c.h), renamed oracle_*, and the
 * production adapters the Rust shim calls
 * (obs-source-audio-hotkeys-fields.c.h, under their real names, the one
 * definition of each in the test binaries), over the real private layout of
 * a noise-filled source and core.
 *
 * Both compile against the same recording stand-ins for the two hotkey
 * registrations and the callback getters of obs-source.c.h: each
 * registration records what it is given as indexes (the source, the names,
 * the descriptions as which of the core's strings, the callbacks, the
 * data, and which of the source's four fields already changed) and answers
 * the case's next ID. The source's flags, type and fields and the core's
 * descriptions are real fields, the core a private one per thread so this
 * fixture never shares another oracle's global. */
#define _NO_CRT_STDIO_INLINE
#include <stdlib.h>
#include <string.h>
#include "libobs/build/libobs.pch.h"

#define SAH_EVENTS 8
/* An index for NULL, and for a pointer that is none of the fixture's. */
#define SAH_NULL 0xfe
#define SAH_OTHER 0xff

/* One call on a source with these flags and type, in a core whose
 * descriptions are NULL where `null_descriptions` has a bit (bit 0 mute ..
 * bit 5 push-to-talk). The registrations answer `ids` in turn. */
struct sah_case {
	uint32_t flags;
	int32_t type;
	uint8_t noise;
	uint8_t null_descriptions;
	uint64_t ids[4];
};

/* What one side did: each registration in order as {kind, source, name0,
 * description0, name1, description1, callbacks, data, fields changed so
 * far}, the four fields after, and whether every other byte of the source
 * and every byte of the core is as before. */
struct sah_result {
	uint32_t events;
	int64_t trace[SAH_EVENTS][9];
	uint64_t keys[4];
	bool untouched;
};

struct sah_fixture {
	struct obs_source source;
	struct obs_core core;
	char descriptions[6][4];
	const struct sah_case *c;
	struct sah_result *out;
	struct obs_source before;
	uint32_t next;
};

/* Per thread: the Rust test harness runs cases on several threads. */
static _Thread_local struct sah_fixture *sah_current;
static _Thread_local struct obs_core *sah_core;

static int64_t sah_index(const void *ptr, const void *mine)
{
	if (!ptr)
		return SAH_NULL;
	return ptr == mine ? 1 : SAH_OTHER;
}

static const char *const sah_names[] = {"libobs.mute",        "libobs.unmute",       "libobs.monitor-on",
					"libobs.monitor-off", "libobs.push-to-mute", "libobs.push-to-talk"};

/* 1..6 for the names libobs registers, SAH_OTHER else. */
static int64_t sah_name(const char *name)
{
	if (!name)
		return SAH_NULL;
	for (size_t i = 0; i < 6; i++)
		if (strcmp(name, sah_names[i]) == 0)
			return (int64_t)i + 1;
	return SAH_OTHER;
}

/* 1..6 for which of the core's descriptions (by pointer). */
static int64_t sah_description(const char *description)
{
	if (!description)
		return SAH_NULL;
	for (size_t i = 0; i < 6; i++)
		if (description == sah_current->descriptions[i])
			return (int64_t)i + 1;
	return SAH_OTHER;
}

/* Bit i: field i of the source no longer holds its noise. */
static int64_t sah_changed(void)
{
	const struct obs_source *now = &sah_current->source;
	const struct obs_source *before = &sah_current->before;
	return (now->mute_unmute_key != before->mute_unmute_key) |
	       (now->monitor_on_off_key != before->monitor_on_off_key) << 1 |
	       (now->push_to_mute_key != before->push_to_mute_key) << 2 |
	       (now->push_to_talk_key != before->push_to_talk_key) << 3;
}

static void sah_event(const int64_t event[9])
{
	struct sah_result *out = sah_current->out;
	if (out->events < SAH_EVENTS)
		memcpy(out->trace[out->events], event, sizeof(out->trace[0]));
	out->events++;
}

static size_t sah_next_id(void)
{
	struct sah_fixture *f = sah_current;
	return f->next < 4 ? (size_t)f->c->ids[f->next++] : (size_t)-1;
}

/* ------------------------------------------------------------------------- */
/* the stand-ins */

/* Stand-ins for the static callbacks; only their identity is used, so
 * each body differs (identical ones could be folded into one). */
static _Thread_local int sah_pushed;

static bool sah_mute(void *data, obs_hotkey_pair_id id, obs_hotkey_t *key, bool pressed)
{
	(void)data, (void)id, (void)key, (void)pressed;
	return false;
}

static bool sah_unmute(void *data, obs_hotkey_pair_id id, obs_hotkey_t *key, bool pressed)
{
	(void)data, (void)id, (void)key, (void)pressed;
	return true;
}

static bool sah_monitor_on(void *data, obs_hotkey_pair_id id, obs_hotkey_t *key, bool pressed)
{
	(void)data, (void)id, (void)key;
	return pressed;
}

static bool sah_monitor_off(void *data, obs_hotkey_pair_id id, obs_hotkey_t *key, bool pressed)
{
	(void)data, (void)id, (void)key;
	return !pressed;
}

static void sah_push_to_mute(void *data, obs_hotkey_id id, obs_hotkey_t *key, bool pressed)
{
	(void)data, (void)id, (void)key;
	sah_pushed = pressed ? 1 : 2;
}

static void sah_push_to_talk(void *data, obs_hotkey_id id, obs_hotkey_t *key, bool pressed)
{
	(void)data, (void)id, (void)key;
	sah_pushed = pressed ? 3 : 4;
}

obs_hotkey_active_func sah_pair_func(bool monitor, bool on);
obs_hotkey_active_func sah_pair_func(bool monitor, bool on)
{
	if (monitor)
		return on ? sah_monitor_on : sah_monitor_off;
	return on ? sah_mute : sah_unmute;
}

obs_hotkey_func sah_push_func(bool talk);
obs_hotkey_func sah_push_func(bool talk)
{
	return talk ? sah_push_to_talk : sah_push_to_mute;
}

/* 1..4: mute, unmute, monitor on, monitor off; 5, 6: push-to-mute and
 * push-to-talk. */
static int64_t sah_pair_index(obs_hotkey_active_func func)
{
	if (!func)
		return SAH_NULL;
	if (func == sah_mute)
		return 1;
	if (func == sah_unmute)
		return 2;
	if (func == sah_monitor_on)
		return 3;
	if (func == sah_monitor_off)
		return 4;
	return SAH_OTHER;
}

static int64_t sah_push_index(obs_hotkey_func func)
{
	if (!func)
		return SAH_NULL;
	if (func == sah_push_to_mute)
		return 5;
	if (func == sah_push_to_talk)
		return 6;
	return SAH_OTHER;
}

obs_hotkey_pair_id sah_register_pair(obs_source_t *source, const char *name0, const char *description0,
				     const char *name1, const char *description1, obs_hotkey_active_func func0,
				     obs_hotkey_active_func func1, void *data0, void *data1);
obs_hotkey_pair_id sah_register_pair(obs_source_t *source, const char *name0, const char *description0,
				     const char *name1, const char *description1, obs_hotkey_active_func func0,
				     obs_hotkey_active_func func1, void *data0, void *data1)
{
	struct sah_fixture *f = sah_current;
	const int64_t event[9] = {
		'P',
		sah_index(source, &f->source),
		sah_name(name0),
		sah_description(description0),
		sah_name(name1),
		sah_description(description1),
		sah_pair_index(func0) * 16 + sah_pair_index(func1),
		sah_index(data0, &f->source) * 16 + sah_index(data1, &f->source),
		sah_changed(),
	};
	sah_event(event);
	return sah_next_id();
}

obs_hotkey_id sah_register(obs_source_t *source, const char *name, const char *description, obs_hotkey_func func,
			   void *data);
obs_hotkey_id sah_register(obs_source_t *source, const char *name, const char *description, obs_hotkey_func func,
			   void *data)
{
	struct sah_fixture *f = sah_current;
	const int64_t event[9] = {
		'S',
		sah_index(source, &f->source),
		sah_name(name),
		sah_description(description),
		0,
		0,
		sah_push_index(func),
		sah_index(data, &f->source),
		sah_changed(),
	};
	sah_event(event);
	return sah_next_id();
}

/* ------------------------------------------------------------------------- */
/* the original and the production adapters, over the stand-ins */

#define obs sah_core
#define obs_hotkey_pair_register_source sah_register_pair
#define obs_hotkey_register_source sah_register
#define obs_source_audio_hotkeys_pair_func sah_pair_func
#define obs_source_audio_hotkeys_push_func sah_push_func
#define obs_source_init_audio_hotkeys oracle_obs_source_init_audio_hotkeys
#include "source-audio-hotkeys.inc"
#undef obs_source_init_audio_hotkeys
#include "source_audio_hotkeys_fields.inc"
#undef obs_source_audio_hotkeys_push_func
#undef obs_source_audio_hotkeys_pair_func
#undef obs_hotkey_register_source
#undef obs_hotkey_pair_register_source
#undef obs

/* ------------------------------------------------------------------------- */
/* the parity run */

typedef void (*sah_init)(obs_source_t *);

/* The original, for the parity test's other side. */
sah_init oracle_source_audio_hotkeys_original(void);
sah_init oracle_source_audio_hotkeys_original(void)
{
	return oracle_obs_source_init_audio_hotkeys;
}

/* Runs one case through `init` on a fresh noise-filled source and core.
 * False when the fixture could not be built or an adapter does not reach
 * its field. */
bool oracle_source_audio_hotkeys_run(sah_init init, const struct sah_case *c, struct sah_result *out);
bool oracle_source_audio_hotkeys_run(sah_init init, const struct sah_case *c, struct sah_result *out)
{
	struct sah_fixture *f = malloc(sizeof(*f));
	struct obs_core *core_before = malloc(sizeof(f->core));
	if (!f || !core_before) {
		free(f);
		free(core_before);
		return false;
	}
	memset(f, c->noise, sizeof(*f));
	memset(out, 0, sizeof(*out));
	f->c = c;
	f->out = out;
	f->next = 0;
	f->source.info.output_flags = c->flags;
	f->source.info.type = (enum obs_source_type)c->type;
	char **descriptions[] = {&f->core.hotkeys.mute,         &f->core.hotkeys.unmute,
				 &f->core.hotkeys.monitor_on,   &f->core.hotkeys.monitor_off,
				 &f->core.hotkeys.push_to_mute, &f->core.hotkeys.push_to_talk};
	for (size_t i = 0; i < 6; i++)
		*descriptions[i] = (c->null_descriptions >> i) & 1 ? NULL : f->descriptions[i];
	sah_current = f;
	sah_core = &f->core;

	/* The real adapters reach the fields they name. */
	bool valid = obs_source_audio_hotkeys_output_flags(&f->source) == c->flags &&
		     obs_source_audio_hotkeys_type(&f->source) == c->type &&
		     obs_source_audio_hotkeys_description(6) == NULL &&
		     obs_source_audio_hotkeys_description(-1) == NULL;
	for (int i = 0; i < 6; i++)
		valid = valid && obs_source_audio_hotkeys_description(i) == *descriptions[i];
	memcpy(&f->before, &f->source, sizeof(f->source));
	memcpy(core_before, &f->core, sizeof(f->core));

	init(&f->source);
	sah_current = NULL;
	sah_core = NULL;

	out->keys[0] = f->source.mute_unmute_key;
	out->keys[1] = f->source.monitor_on_off_key;
	out->keys[2] = f->source.push_to_mute_key;
	out->keys[3] = f->source.push_to_talk_key;
	f->source.mute_unmute_key = f->before.mute_unmute_key;
	f->source.monitor_on_off_key = f->before.monitor_on_off_key;
	f->source.push_to_mute_key = f->before.push_to_mute_key;
	f->source.push_to_talk_key = f->before.push_to_talk_key;
	out->untouched = memcmp(&f->before, &f->source, sizeof(f->source)) == 0 &&
			 memcmp(core_before, &f->core, sizeof(f->core)) == 0;
	free(core_before);
	free(f);
	return valid;
}

/* The set_key adapter: each key writes its own field only; anything else
 * writes none. */
bool oracle_source_audio_hotkeys_set_key_reaches(void);
bool oracle_source_audio_hotkeys_set_key_reaches(void)
{
	struct obs_source *source = malloc(sizeof(*source));
	struct obs_source *before = malloc(sizeof(*source));
	bool ok = source && before;
	for (int key = -1; ok && key <= 4; key++) {
		memset(source, 0x5a, sizeof(*source));
		memcpy(before, source, sizeof(*source));
		obs_source_audio_hotkeys_set_key(source, key, (size_t)0x1234);
		size_t *fields[] = {&before->mute_unmute_key, &before->monitor_on_off_key, &before->push_to_mute_key,
				    &before->push_to_talk_key};
		if (key >= 0 && key < 4)
			*fields[key] = 0x1234;
		ok = memcmp(before, source, sizeof(*source)) == 0;
	}
	free(before);
	free(source);
	return ok;
}
