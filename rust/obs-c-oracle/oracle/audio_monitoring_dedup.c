/* Original set_monitoring_duplication_source() /
 * apply_monitoring_deduplication() (#6459), renamed oracle_*, and the
 * real-named monitoring_duplicating_source adapter of
 * obs-audio-monitoring-dedup-fields.c.h (under cargo test the only
 * definition of its name). Both read `obs` as this thread's fixture core,
 * a real struct obs_core filled with 0x5a, and the original queues through
 * a recording obs_queue_task() stand-in that the Rust probe records into
 * too. The calldata read is the one libobs links, unchanged.
 *
 * The Tier 3 probe runs the original handler and the Rust shim body on the
 * same real calldata, compares every queued task (type, which side's
 * setter, parameter, wait flag), runs the queued tasks, and compares the
 * stored source and the untouched rest of the core. No exclusions or
 * intentional differences. */
/* The MSVC UCRT headers define snprintf and friends inline in every object
 * that includes them, which lets a COFF link pull this member into an
 * unrelated test; keep them declarations only. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#define MDD_TASKS 8

/* One queued task, as obs_queue_task() was asked. */
struct mdd_task {
	int32_t type;
	obs_task_t task;
	void *param;
	bool wait;
};

/* Per thread: the Rust test harness runs cases on several threads. */
static _Thread_local struct obs_core *mdd_obs;
static _Thread_local struct mdd_task mdd_tasks[MDD_TASKS];
static _Thread_local size_t mdd_count;

/* Records a queued task; the Rust probe's queue records here too. */
void oracle_mdd_queue(int32_t type, obs_task_t task, void *param, bool wait);
void oracle_mdd_queue(int32_t type, obs_task_t task, void *param, bool wait)
{
	if (mdd_count < MDD_TASKS)
		mdd_tasks[mdd_count] = (struct mdd_task){type, task, param, wait};
	mdd_count++;
}

static void mdd_queue_task(enum obs_task_type type, obs_task_t task, void *param, bool wait)
{
	oracle_mdd_queue((int32_t)type, task, param, wait);
}

void oracle_set_monitoring_duplication_source(void *param);
void oracle_apply_monitoring_deduplication(void *ignored, calldata_t *cd);

#define obs mdd_obs
#define obs_queue_task mdd_queue_task
#define set_monitoring_duplication_source oracle_set_monitoring_duplication_source
#define apply_monitoring_deduplication oracle_apply_monitoring_deduplication
#include "libobs/obs-audio-monitoring-dedup.c.h"
#undef apply_monitoring_deduplication
#undef set_monitoring_duplication_source
#undef obs_queue_task

#include "audio_monitoring_dedup_fields.inc"
#undef obs

/* This thread's fixture core filled with 0x5a, and no task queued. */
void oracle_mdd_reset(void);
void oracle_mdd_reset(void)
{
	if (!mdd_obs)
		mdd_obs = malloc(sizeof(*mdd_obs));
	if (mdd_obs)
		memset(mdd_obs, 0x5a, sizeof(*mdd_obs));
	memset(mdd_tasks, 0, sizeof(mdd_tasks));
	mdd_count = 0;
}

/* How many tasks were queued; the first `max` are copied to `out`. */
size_t oracle_mdd_queued(struct mdd_task *out, size_t max);
size_t oracle_mdd_queued(struct mdd_task *out, size_t max)
{
	for (size_t i = 0; i < max && i < mdd_count && i < MDD_TASKS; i++)
		out[i] = mdd_tasks[i];
	return mdd_count;
}

/* The fixture core's monitoring_duplicating_source. */
void *oracle_mdd_source(void);
void *oracle_mdd_source(void)
{
	return mdd_obs ? (void *)mdd_obs->audio.monitoring_duplicating_source : NULL;
}

/* Whether every byte of the fixture core besides
 * audio.monitoring_duplicating_source is 0x5a. */
bool oracle_mdd_untouched(void);
bool oracle_mdd_untouched(void)
{
	if (!mdd_obs)
		return false;
	const size_t field = offsetof(struct obs_core, audio.monitoring_duplicating_source);
	const unsigned char *bytes = (const unsigned char *)mdd_obs;
	for (size_t i = 0; i < sizeof(*mdd_obs); i++) {
		if (i >= field && i < field + sizeof(void *))
			continue;
		if (bytes[i] != 0x5a)
			return false;
	}
	return true;
}
