/* Original obs_gpu_encode_add_outputs() (#7706), renamed, next to the production adapter
 * that the Rust one calls. Both list the outputs of the same jobs. An encoder shows its
 * outputs only while its mutex is held, so a list read without it is empty. */
#include "encoder_outputs_owner.h"
#include <stdlib.h>

#define GO_JOBS 3
#define GO_OUTPUTS 4
#define GO_LOG_MAX 16

struct go_script {
	/* How many outputs each job's encoder has, and which. */
	uint8_t num[GO_JOBS];
	uint8_t outputs[GO_JOBS][GO_OUTPUTS];
	/* Bit i: output i has audio. */
	uint8_t audio;
	/* Refs in the array before the first call. */
	uint8_t before;
};

struct go_run {
	struct obs_encoder *encoders[GO_JOBS];
	struct obs_output *outputs[GO_OUTPUTS];
	struct obs_output *list[GO_JOBS][GO_OUTPUTS];
	size_t num[GO_JOBS];
	int log[GO_LOG_MAX];
	unsigned count;
	DARRAY(struct gpu_encode_output_ref) refs;
};

typedef void (*add_fn)(obs_encoder_t *encoder, size_t job_index, struct darray *output_refs);

static THREAD_LOCAL struct go_run *current_run;

static void go_record(pthread_mutex_t *mutex, bool lock)
{
	struct go_run *run = current_run;
	for (int i = 0; i < GO_JOBS; i++) {
		if (mutex != &run->encoders[i]->outputs_mutex)
			continue;
		run->encoders[i]->outputs.num = lock ? run->num[i] : 0;
		if (run->count < GO_LOG_MAX)
			run->log[run->count] = lock ? i + 1 : -(i + 1);
	}
	run->count++;
}

static int go_lock(pthread_mutex_t *mutex)
{
	go_record(mutex, true);
	return 0;
}

static int go_unlock(pthread_mutex_t *mutex)
{
	go_record(mutex, false);
	return 0;
}

#include "gpu_encode_outputs_fields.inc"

#pragma push_macro("pthread_mutex_lock")
#pragma push_macro("pthread_mutex_unlock")
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#define pthread_mutex_lock go_lock
#define pthread_mutex_unlock go_unlock

#define obs_gpu_encode_add_outputs oracle_obs_gpu_encode_add_outputs
void oracle_obs_gpu_encode_add_outputs(obs_encoder_t *encoder, size_t job_index, struct darray *output_refs);
#include "libobs/obs-gpu-encode-outputs.c.h"
#undef obs_gpu_encode_add_outputs

/* Planted mutants of the original, each one change. */
enum go_mutant { GO_NO_LOCK, GO_SKIPS_LAST, GO_AUDIO_INVERTED, GO_RESTARTS, GO_JOB_ZERO, GO_KEEPS_LOCK, GO_MUTANTS };
static THREAD_LOCAL enum go_mutant current_mutant;

static void mutant_add(obs_encoder_t *encoder, size_t job_index, struct darray *output_refs)
{
	const enum go_mutant m = current_mutant;
	DARRAY(struct gpu_encode_output_ref) refs;
	refs.da = *output_refs;
	if (m == GO_RESTARTS)
		refs.num = 0;
	if (m != GO_NO_LOCK)
		pthread_mutex_lock(&encoder->outputs_mutex);
	for (size_t o = 0; o + (m == GO_SKIPS_LAST) < encoder->outputs.num; o++) {
		struct obs_output *out = encoder->outputs.array[o];
		struct gpu_encode_output_ref ref = {
			.output = out,
			.job_index = m == GO_JOB_ZERO ? 0 : job_index,
			.non_interleaved = ((out->info.flags & OBS_OUTPUT_AUDIO) == 0) != (m == GO_AUDIO_INVERTED),
		};
		da_push_back(refs, &ref);
	}
	if (m != GO_NO_LOCK && m != GO_KEEPS_LOCK)
		pthread_mutex_unlock(&encoder->outputs_mutex);
	*output_refs = refs.da;
}

#undef pthread_mutex_unlock
#undef pthread_mutex_lock
#pragma pop_macro("pthread_mutex_unlock")
#pragma pop_macro("pthread_mutex_lock")

/* The Rust owner of the output list locks through the same recorder. */
static const struct oracle_encoder_outputs_hooks outputs_hooks = {go_lock, go_unlock, NULL};

static void *go_calloc(size_t size)
{
	void *ptr = calloc(1, size);
	if (!ptr)
		abort();
	return ptr;
}

static struct go_run *go_start(const struct go_script *s)
{
	struct go_run *run = go_calloc(sizeof(*run));
	for (int i = 0; i < GO_OUTPUTS; i++) {
		run->outputs[i] = go_calloc(sizeof(struct obs_output));
		run->outputs[i]->info.flags = OBS_OUTPUT_VIDEO | ((s->audio >> i) & 1 ? OBS_OUTPUT_AUDIO : 0);
	}
	for (int i = 0; i < GO_JOBS; i++) {
		run->encoders[i] = go_calloc(sizeof(struct obs_encoder));
		for (int o = 0; o < GO_OUTPUTS; o++)
			run->list[i][o] = run->outputs[s->outputs[i][o] % GO_OUTPUTS];
		run->num[i] = s->num[i] <= GO_OUTPUTS ? s->num[i] : GO_OUTPUTS;
		run->encoders[i]->outputs.array = run->list[i];
		run->encoders[i]->outputs.capacity = GO_OUTPUTS;
	}
	for (size_t i = 0; i < s->before; i++) {
		struct gpu_encode_output_ref ref = {.output = run->outputs[0], .job_index = 90 + i, .shares = true};
		da_push_back(run->refs, &ref);
	}
	return run;
}

static void go_call(struct go_run *run, add_fn add)
{
	current_run = run;
	oracle_encoder_outputs_set(&outputs_hooks);
	for (size_t i = 0; i < GO_JOBS; i++)
		add(run->encoders[i], i, &run->refs.da);
	oracle_encoder_outputs_set(NULL);
	current_run = NULL;
}

static void go_end(struct go_run *run)
{
	for (int i = 0; i < GO_JOBS; i++)
		free(run->encoders[i]);
	for (int i = 0; i < GO_OUTPUTS; i++)
		free(run->outputs[i]);
	da_free(run->refs);
	free(run);
}

static int go_output_index(const struct go_run *run, const struct obs_output *output)
{
	for (int i = 0; i < GO_OUTPUTS; i++) {
		if (output == run->outputs[i])
			return i;
	}
	return -1;
}

static bool go_equal(const struct go_run *x, const struct go_run *y)
{
	if (x->count != y->count || x->count > GO_LOG_MAX || x->refs.num != y->refs.num)
		return false;
	for (unsigned i = 0; i < x->count; i++) {
		if (x->log[i] != y->log[i])
			return false;
	}
	for (size_t i = 0; i < x->refs.num; i++) {
		const struct gpu_encode_output_ref *a = &x->refs.array[i], *b = &y->refs.array[i];
		if (go_output_index(x, a->output) != go_output_index(y, b->output) || a->job_index != b->job_index ||
		    a->non_interleaved != b->non_interleaved || a->shares != b->shares ||
		    a->shares_non_interleaved != b->shares_non_interleaved)
			return false;
	}
	return true;
}

size_t oracle_gpu_encode_outputs_script_size(void);
bool oracle_gpu_encode_outputs_probe(add_fn actual, const struct go_script *script, size_t *refs);
unsigned oracle_gpu_encode_outputs_mutants(void);
bool oracle_gpu_encode_outputs_mutant_probe(unsigned mutant, const struct go_script *script);

/* So the layout of the Rust mirror is checked. */
size_t oracle_gpu_encode_outputs_script_size(void)
{
	return sizeof(struct go_script);
}

/* Whether `actual` leaves the refs and takes the locks as the original does; *refs is how
 * many refs the original leaves. */
bool oracle_gpu_encode_outputs_probe(add_fn actual, const struct go_script *script, size_t *refs)
{
	struct go_run *expected = go_start(script), *run = go_start(script);
	go_call(expected, oracle_obs_gpu_encode_add_outputs);
	go_call(run, actual);
	*refs = expected->refs.num;
	const bool equal = go_equal(expected, run);
	go_end(expected);
	go_end(run);
	return equal;
}

unsigned oracle_gpu_encode_outputs_mutants(void)
{
	return GO_MUTANTS;
}

/* Whether the planted mutant behaves as the original does. */
bool oracle_gpu_encode_outputs_mutant_probe(unsigned mutant, const struct go_script *script)
{
	size_t refs;
	current_mutant = (enum go_mutant)mutant;
	return oracle_gpu_encode_outputs_probe(mutant_add, script, &refs);
}
