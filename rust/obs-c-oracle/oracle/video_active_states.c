/* Original update_active_states() and the real-header adapters of
 * obs-video-active-states-fields.c.h on one recording fixture core. Under
 * cargo test these adapters are the only definitions of their real names, so
 * the Rust shim reaches this fixture. Every read of the core, the mutex lock
 * and unlock, every atomic load/store of the activity counters and
 * texture_rendered flag, every memset of textures_copied and every deque_free
 * of the two frame-info deques (with the mix and deque kind) are traced; the
 * probe runs the original and a candidate on the same fixture and reports,
 * instead of aborting, any difference in the final mix state or the trace, a
 * count or clear outside the lock, the mutex left held, or any byte of the
 * list or mix sentinels changed, so mutants are observable.
 *
 * Excluded: an uninitialized core, a NULL or dead listed mix, a concurrent
 * mix list change and overflowing counts (outside the original's contract;
 * the real lifecycle stays unchanged Tier 2, test_video_active_states). No
 * intentional differences. */
/* The MSVC UCRT headers define snprintf and friends inline in every object
 * that includes them, which lets a COFF link pull this member into an
 * unrelated test; keep them declarations only. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stddef.h>
#include <stdint.h>
#include <string.h>

#define VATS_POOL 8
#define VATS_LIST 16
#define VATS_TRACE 512

static _Thread_local uint8_t vats_token;
static _Thread_local struct obs_core vats_core;
static _Thread_local struct obs_core_video_mix vats_pool[VATS_POOL];
static _Thread_local struct obs_core_video_mix *vats_storage[VATS_LIST];
static _Thread_local struct obs_core_video_mix *vats_storage_before[VATS_LIST];
static _Thread_local long vats_raw_counts[VATS_POOL];
static _Thread_local long vats_gpu_counts[VATS_POOL];
static _Thread_local size_t vats_armed_count;
static _Thread_local bool vats_armed;
static _Thread_local bool vats_locked;
static _Thread_local bool vats_overflow;
static _Thread_local char vats_trace[VATS_TRACE];
static _Thread_local size_t vats_trace_len;

struct vats_case {
	uint8_t list[VATS_LIST];
	size_t count;
	long raw[VATS_POOL];
	long gpu[VATS_POOL];
	uint8_t raw_was[VATS_POOL];
	uint8_t gpu_was[VATS_POOL];
	uint8_t was[VATS_POOL];
	uint8_t rendered[VATS_POOL];
	uint8_t converted[VATS_POOL];
	uint8_t copied[VATS_POOL];
	int32_t cur_texture[VATS_POOL];
};

struct vats_state {
	uint8_t raw_was[VATS_POOL];
	uint8_t gpu_was[VATS_POOL];
	uint8_t was[VATS_POOL];
	uint8_t rendered[VATS_POOL];
	uint8_t converted[VATS_POOL];
	uint8_t copied[VATS_POOL][2];
	int32_t cur_texture[VATS_POOL];
	uint8_t buffer_freed[VATS_POOL];
	uint8_t gpu_freed[VATS_POOL];
	uint8_t locked;
	uint8_t untouched;
	uint8_t list_ok;
	uint8_t overflow;
};

struct vats_result {
	struct vats_state state;
	char trace[VATS_TRACE];
};

static _Thread_local struct vats_state vats_last_state;

static void vats_event(char value)
{
	if (vats_trace_len + 1 < sizeof(vats_trace)) {
		vats_trace[vats_trace_len++] = value;
		vats_trace[vats_trace_len] = '\0';
	} else {
		vats_overflow = true;
	}
}

/* 'o' reads the core. */
static struct obs_core *vats_read_core(void)
{
	vats_event('o');
	return &vats_core;
}

/* 'L' locks; 'R' marks a wrong mutex or a reentrant lock. */
static int vats_lock(pthread_mutex_t *mutex)
{
	if (mutex != &vats_core.video.mixes_mutex) {
		vats_event('R');
		return 0;
	}
	if (vats_locked) {
		vats_event('R');
		return 0;
	}
	vats_event('L');
	int result = pthread_mutex_lock(mutex);
	vats_locked = result == 0;
	return result;
}

/* 'U' unlocks; 'R' marks an unlock without the lock or of another mutex. */
static int vats_unlock(pthread_mutex_t *mutex)
{
	if (mutex != &vats_core.video.mixes_mutex) {
		vats_event('R');
		return 0;
	}
	if (!vats_locked) {
		vats_event('R');
		return 0;
	}
	vats_event('U');
	int result = pthread_mutex_unlock(mutex);
	vats_locked = result != 0;
	return result;
}

/* 'r' or 'g' then the mix's digit loads its raw or GPU count; 'X' marks a
 * load outside the lock, '?' a load of anything else. */
static long vats_load(const volatile long *ptr)
{
	if (!vats_locked)
		vats_event('X');
	for (size_t i = 0; i < VATS_POOL; i++) {
		if (ptr == &vats_pool[i].raw_active || ptr == &vats_pool[i].gpu_encoder_active) {
			vats_event(ptr == &vats_pool[i].raw_active ? 'r' : 'g');
			vats_event((char)('0' + i));
			return os_atomic_load_long(ptr);
		}
	}
	vats_event('?');
	return os_atomic_load_long(ptr);
}

/* 'b' then the mix's digit and 'T'/'F' stores texture_rendered; 'X' marks a
 * store outside the lock, '?' a store to anything else. */
static void vats_store_bool(volatile bool *ptr, bool val)
{
	if (!vats_locked)
		vats_event('X');
	for (size_t i = 0; i < VATS_POOL; i++) {
		if (ptr == &vats_pool[i].texture_rendered) {
			vats_event('b');
			vats_event((char)('0' + i));
			vats_event(val ? 'T' : 'F');
			os_atomic_store_bool(ptr, val);
			return;
		}
	}
	vats_event('?');
	os_atomic_store_bool(ptr, val);
}

/* 'm' then the mix's digit zeroes textures_copied; 'X' marks a memset
 * outside the lock, '?' any other buffer. */
static void *vats_memset(void *dest, int value, size_t size)
{
	if (!vats_locked)
		vats_event('X');
	for (size_t i = 0; i < VATS_POOL; i++) {
		if (dest == vats_pool[i].textures_copied) {
			vats_event('m');
			vats_event((char)('0' + i));
			return memset(dest, value, size);
		}
	}
	vats_event('?');
	return memset(dest, value, size);
}

/* 'f' then the mix's digit, 'B' or 'G' for the raw or GPU frame-info deque,
 * and 'N' when the deque was non-empty or 'E' when empty before the free;
 * 'X' marks a free outside the lock, '?' any other deque. */
static void vats_deque_free(struct deque *dq)
{
	if (!vats_locked)
		vats_event('X');
	for (size_t i = 0; i < VATS_POOL; i++) {
		bool raw = dq == &vats_pool[i].vframe_info_buffer;
		bool gpu = dq == &vats_pool[i].vframe_info_buffer_gpu;
		if (raw || gpu) {
			vats_event('f');
			vats_event((char)('0' + i));
			vats_event(raw ? 'B' : 'G');
			vats_event(dq->size != 0 ? 'N' : 'E');
			deque_free(dq);
			return;
		}
	}
	vats_event('?');
	deque_free(dq);
}

void oracle_obs_video_active_states_update(void);

/* The mingw build renames every pthread function on the command line
 * (w32-pthreads): keep that name for the rest of the file and use the
 * recorders only for the original and the adapters. */
#pragma push_macro("pthread_mutex_lock")
#pragma push_macro("pthread_mutex_unlock")
#pragma push_macro("memset")
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#undef memset
#define pthread_mutex_lock vats_lock
#define pthread_mutex_unlock vats_unlock
#define memset vats_memset
#define deque_free vats_deque_free
#define os_atomic_load_long vats_load
#define os_atomic_store_bool vats_store_bool
#define obs vats_read_core()
#define obs_video_active_states_update oracle_obs_video_active_states_update
#include "libobs/obs-video-active-states.c.h"
#undef obs_video_active_states_update
#include "video_active_states_fields.inc"
#undef obs
#undef os_atomic_store_bool
#undef os_atomic_load_long
#undef deque_free
#undef memset
#undef pthread_mutex_unlock
#undef pthread_mutex_lock
#pragma pop_macro("memset")
#pragma pop_macro("pthread_mutex_unlock")
#pragma pop_macro("pthread_mutex_lock")

typedef void (*vats_fn)(void);

static void vats_cleanup(void)
{
	if (!vats_armed)
		return;
	if (vats_locked) {
		vats_locked = false;
		pthread_mutex_unlock(&vats_core.video.mixes_mutex);
	}
	pthread_mutex_destroy(&vats_core.video.mixes_mutex);
	for (size_t i = 0; i < VATS_POOL; i++) {
		deque_free(&vats_pool[i].vframe_info_buffer);
		deque_free(&vats_pool[i].vframe_info_buffer_gpu);
	}
	vats_armed = false;
}

static void vats_arm(const struct vats_case *c)
{
	vats_cleanup();
	memset(&vats_core, 0, sizeof(vats_core));
	memset(vats_pool, 0x77, sizeof(vats_pool));
	memset(vats_storage, 0, sizeof(vats_storage));
	memset(vats_storage_before, 0, sizeof(vats_storage_before));
	memset(&vats_last_state, 0, sizeof(vats_last_state));
	vats_locked = false;
	vats_overflow = false;
	vats_trace_len = 0;
	vats_trace[0] = '\0';
	vats_armed_count = 0;
	if (pthread_mutex_init(&vats_core.video.mixes_mutex, NULL) != 0)
		return;
	vats_armed = true;

	size_t count = c->count;
	if (count > VATS_LIST)
		count = VATS_LIST;
	for (size_t i = 0; i < VATS_POOL; i++) {
		struct obs_core_video_mix *mix = &vats_pool[i];
		mix->raw_active = c->raw[i];
		mix->gpu_encoder_active = c->gpu[i];
		mix->raw_was_active = c->raw_was[i] != 0;
		mix->gpu_was_active = c->gpu_was[i] != 0;
		mix->was_active = c->was[i] != 0;
		mix->texture_rendered = c->rendered[i] != 0;
		mix->texture_converted = c->converted[i] != 0;
		mix->textures_copied[0] = c->copied[i] != 0;
		mix->textures_copied[1] = c->copied[i] != 0;
		mix->cur_texture = c->cur_texture[i];
		mix->video = (video_t *)(void *)&vats_token;
		mix->view = (struct obs_view *)(void *)&vats_token;
		mix->gpu_conversion = true;
		mix->using_nv12_tex = true;
		mix->using_p010_tex = true;
		mix->encoder_only_mix = true;
		mix->mix_audio = true;
		mix->gpu_encode_gate = (struct gpu_encode_gate *)(void *)&vats_token;
		mix->gpu_encode_pending_posts = 0x5A5A;
		deque_init(&mix->vframe_info_buffer);
		deque_push_back_zero(&mix->vframe_info_buffer, 8);
		deque_init(&mix->vframe_info_buffer_gpu);
		deque_push_back_zero(&mix->vframe_info_buffer_gpu, 8);
		vats_raw_counts[i] = c->raw[i];
		vats_gpu_counts[i] = c->gpu[i];
	}
	for (size_t i = 0; i < count; i++)
		vats_storage[i] = &vats_pool[(size_t)(c->list[i] % VATS_POOL)];
	memcpy(vats_storage_before, vats_storage, sizeof(vats_storage));
	vats_core.video.mixes.array = vats_storage;
	vats_core.video.mixes.num = count;
	vats_core.video.mixes.capacity = VATS_LIST;
	vats_armed_count = count;
}

static bool vats_sentinel_ok(size_t index)
{
	const struct obs_core_video_mix *mix = &vats_pool[index];

	return mix->video == (video_t *)(void *)&vats_token && mix->view == (struct obs_view *)(void *)&vats_token &&
	       mix->gpu_conversion && mix->using_nv12_tex && mix->using_p010_tex && mix->encoder_only_mix &&
	       mix->mix_audio && mix->gpu_encode_gate == (struct gpu_encode_gate *)(void *)&vats_token &&
	       mix->gpu_encode_pending_posts == 0x5A5A && mix->raw_active == vats_raw_counts[index] &&
	       mix->gpu_encoder_active == vats_gpu_counts[index];
}

static void vats_read_state(struct vats_state *out)
{
	memset(out, 0, sizeof(*out));
	out->locked = vats_locked ? (uint8_t)1u : (uint8_t)0u;
	out->overflow = vats_overflow ? (uint8_t)1u : (uint8_t)0u;
	bool list_ok = vats_armed && vats_core.video.mixes.array == vats_storage &&
		       vats_core.video.mixes.num == vats_armed_count && vats_core.video.mixes.capacity == VATS_LIST &&
		       memcmp(vats_storage, vats_storage_before, sizeof(vats_storage)) == 0;
	bool untouched = vats_armed && !vats_locked && list_ok;
	for (size_t i = 0; i < VATS_POOL; i++) {
		const struct obs_core_video_mix *mix = &vats_pool[i];
		out->raw_was[i] = mix->raw_was_active ? (uint8_t)1u : (uint8_t)0u;
		out->gpu_was[i] = mix->gpu_was_active ? (uint8_t)1u : (uint8_t)0u;
		out->was[i] = mix->was_active ? (uint8_t)1u : (uint8_t)0u;
		out->rendered[i] = mix->texture_rendered ? (uint8_t)1u : (uint8_t)0u;
		out->converted[i] = mix->texture_converted ? (uint8_t)1u : (uint8_t)0u;
		for (size_t t = 0; t < 2; t++) {
			out->copied[i][t] = mix->textures_copied[t] ? (uint8_t)1u : (uint8_t)0u;
		}
		out->cur_texture[i] = (int32_t)mix->cur_texture;
		out->buffer_freed[i] = (mix->vframe_info_buffer.size == 0 && mix->vframe_info_buffer.data == NULL)
					       ? (uint8_t)1u
					       : (uint8_t)0u;
		out->gpu_freed[i] = (mix->vframe_info_buffer_gpu.size == 0 && mix->vframe_info_buffer_gpu.data == NULL)
					    ? (uint8_t)1u
					    : (uint8_t)0u;
		if (!vats_sentinel_ok(i))
			untouched = false;
	}
	out->list_ok = list_ok ? (uint8_t)1u : (uint8_t)0u;
	out->untouched = untouched ? (uint8_t)1u : (uint8_t)0u;
}

static void vats_copy(char *out, size_t size, const char *text)
{
	if (!size)
		return;
	size_t n = strlen(text);
	if (n >= size)
		n = size - 1;
	memcpy(out, text, n);
	out[n] = '\0';
}

static void vats_run(vats_fn fn, const struct vats_case *c, struct vats_result *out)
{
	vats_arm(c);
	fn();
	memcpy(out->trace, vats_trace, sizeof(out->trace));
	vats_read_state(&out->state);
	vats_last_state = out->state;
	vats_cleanup();
}

void oracle_vats_arm(const struct vats_case *c);
void oracle_vats_free(void);
void oracle_vats_state(struct vats_state *out);
const char *oracle_vats_trace(void);
bool oracle_vats_overflowed(void);
unsigned oracle_vats_probe(vats_fn candidate, const struct vats_case *c);
void oracle_vats_original(const struct vats_case *c, struct vats_state *state, char *trace, size_t trace_size);
bool oracle_vats_adapters(void);
void oracle_vats_lock_mixes(void);
void oracle_vats_unlock_mixes(void);
size_t oracle_vats_mix_count(void);
void *oracle_vats_mix_at(size_t index);
bool oracle_vats_raw_was_active(void *mix);
bool oracle_vats_gpu_was_active(void *mix);
bool oracle_vats_was_active(void *mix);
long oracle_vats_raw_active(void *mix);
long oracle_vats_gpu_encoder_active(void *mix);
void oracle_vats_clear_base_frame_data(void *mix);
void oracle_vats_clear_raw_frame_data(void *mix);
void oracle_vats_clear_gpu_frame_data(void *mix);
void oracle_vats_set_gpu_was_active(void *mix, bool active);
void oracle_vats_set_raw_was_active(void *mix, bool active);
void oracle_vats_set_was_active(void *mix, bool active);

void oracle_vats_arm(const struct vats_case *c)
{
	vats_arm(c);
}

void oracle_vats_free(void)
{
	vats_cleanup();
}

void oracle_vats_state(struct vats_state *out)
{
	if (out)
		*out = vats_last_state;
}

const char *oracle_vats_trace(void)
{
	return vats_trace;
}

bool oracle_vats_overflowed(void)
{
	return vats_overflow;
}

/* 0: match. 1: the final states differ, 2: the traces differ, 4: the
 * candidate (or the original) left the mutex held or changed a sentinel of
 * the list or a mix. 0x100: the list is too long for the fixture. */
unsigned oracle_vats_probe(vats_fn candidate, const struct vats_case *c)
{
	static _Thread_local struct vats_result original, actual;
	if (c->count > VATS_LIST)
		return 0x100;
	vats_run(oracle_obs_video_active_states_update, c, &original);
	vats_run(candidate, c, &actual);
	unsigned diff = 0;
	if (memcmp(&original.state, &actual.state, sizeof(original.state)) != 0)
		diff |= 1;
	if (strcmp(original.trace, actual.trace) != 0)
		diff |= 2;
	if (!actual.state.untouched || !actual.state.list_ok || !original.state.untouched || !original.state.list_ok ||
	    actual.state.locked || original.state.locked)
		diff |= 4;
	return diff;
}

void oracle_vats_original(const struct vats_case *c, struct vats_state *state, char *trace, size_t trace_size)
{
	static _Thread_local struct vats_result result;
	if (c->count > VATS_LIST) {
		if (state)
			memset(state, 0, sizeof(*state));
		if (trace && trace_size)
			trace[0] = '\0';
		return;
	}
	vats_run(oracle_obs_video_active_states_update, c, &result);
	if (state)
		*state = result.state;
	if (trace)
		vats_copy(trace, trace_size, result.trace);
}

void oracle_vats_lock_mixes(void)
{
	obs_video_active_states_lock();
}

void oracle_vats_unlock_mixes(void)
{
	obs_video_active_states_unlock();
}

size_t oracle_vats_mix_count(void)
{
	return obs_video_active_states_count();
}

void *oracle_vats_mix_at(size_t index)
{
	return obs_video_active_states_at(index);
}

bool oracle_vats_raw_was_active(void *mix)
{
	return obs_video_active_states_raw_was_active((const struct obs_core_video_mix *)mix);
}

bool oracle_vats_gpu_was_active(void *mix)
{
	return obs_video_active_states_gpu_was_active((const struct obs_core_video_mix *)mix);
}

bool oracle_vats_was_active(void *mix)
{
	return obs_video_active_states_was_active((const struct obs_core_video_mix *)mix);
}

long oracle_vats_raw_active(void *mix)
{
	return obs_video_active_states_raw_active((const struct obs_core_video_mix *)mix);
}

long oracle_vats_gpu_encoder_active(void *mix)
{
	return obs_video_active_states_gpu_encoder_active((const struct obs_core_video_mix *)mix);
}

void oracle_vats_clear_base_frame_data(void *mix)
{
	obs_video_active_states_clear_base_frame_data((struct obs_core_video_mix *)mix);
}

void oracle_vats_clear_raw_frame_data(void *mix)
{
	obs_video_active_states_clear_raw_frame_data((struct obs_core_video_mix *)mix);
}

void oracle_vats_clear_gpu_frame_data(void *mix)
{
	obs_video_active_states_clear_gpu_frame_data((struct obs_core_video_mix *)mix);
}

void oracle_vats_set_gpu_was_active(void *mix, bool active)
{
	obs_video_active_states_set_gpu_was_active((struct obs_core_video_mix *)mix, active);
}

void oracle_vats_set_raw_was_active(void *mix, bool active)
{
	obs_video_active_states_set_raw_was_active((struct obs_core_video_mix *)mix, active);
}

void oracle_vats_set_was_active(void *mix, bool active)
{
	obs_video_active_states_set_was_active((struct obs_core_video_mix *)mix, active);
}

bool oracle_vats_adapters(void)
{
	struct vats_case c;

	memset(&c, 0, sizeof(c));
	c.count = 2;
	c.list[0] = 3;
	c.list[1] = 1;
	c.raw[3] = -5;
	c.gpu[3] = 9;
	c.raw[1] = 4;
	c.gpu[1] = 0;
	c.raw_was[3] = 1;
	c.gpu_was[3] = 0;
	c.was[3] = 1;
	c.raw_was[1] = 0;
	c.gpu_was[1] = 1;
	c.was[1] = 0;
	c.rendered[3] = 1;
	c.converted[3] = 1;
	c.copied[3] = 1;
	c.cur_texture[3] = 7;
	c.rendered[1] = 1;
	c.converted[1] = 1;
	c.copied[1] = 1;
	c.cur_texture[1] = 5;
	vats_arm(&c);

	bool ok = vats_armed && !vats_locked;
	obs_video_active_states_lock();
	ok = ok && vats_locked && obs_video_active_states_count() == 2 &&
	     obs_video_active_states_at(0) == &vats_pool[3] && obs_video_active_states_at(1) == &vats_pool[1];
	ok = ok && obs_video_active_states_raw_was_active(&vats_pool[3]) &&
	     !obs_video_active_states_gpu_was_active(&vats_pool[3]) &&
	     obs_video_active_states_was_active(&vats_pool[3]) &&
	     !obs_video_active_states_raw_was_active(&vats_pool[1]) &&
	     obs_video_active_states_gpu_was_active(&vats_pool[1]) &&
	     !obs_video_active_states_was_active(&vats_pool[1]);
	ok = ok && obs_video_active_states_raw_active(&vats_pool[3]) == -5 &&
	     obs_video_active_states_gpu_encoder_active(&vats_pool[3]) == 9 &&
	     obs_video_active_states_raw_active(&vats_pool[1]) == 4 &&
	     obs_video_active_states_gpu_encoder_active(&vats_pool[1]) == 0;
	obs_video_active_states_clear_base_frame_data(&vats_pool[3]);
	ok = ok && !vats_pool[3].texture_rendered && !vats_pool[3].texture_converted && vats_pool[3].cur_texture == 0 &&
	     vats_pool[3].vframe_info_buffer.size == 0 && vats_pool[3].vframe_info_buffer.data == NULL;
	obs_video_active_states_clear_raw_frame_data(&vats_pool[3]);
	ok = ok && !vats_pool[3].textures_copied[0] && !vats_pool[3].textures_copied[1];
	obs_video_active_states_clear_gpu_frame_data(&vats_pool[3]);
	ok = ok && vats_pool[3].vframe_info_buffer_gpu.size == 0 && vats_pool[3].vframe_info_buffer_gpu.data == NULL;
	obs_video_active_states_set_gpu_was_active(&vats_pool[3], true);
	obs_video_active_states_set_raw_was_active(&vats_pool[3], false);
	obs_video_active_states_set_was_active(&vats_pool[3], true);
	ok = ok && vats_pool[3].gpu_was_active && !vats_pool[3].raw_was_active && vats_pool[3].was_active;
	obs_video_active_states_unlock();
	ok = ok && !vats_locked;
	vats_cleanup();
	return ok;
}
