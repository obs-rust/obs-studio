/* Original can_reuse_mix_texture() and the real-header adapters of
 * obs-video-mix-reuse-fields.c.h on one recording fixture core. Under cargo
 * test these adapters are the only definitions of their real names, so the
 * Rust shim reaches this fixture. The probe arms a fixture case, runs the
 * extracted C walk (`obs-video-mix-reuse.c.h`) and a candidate on the same
 * fixture, and reports instead of aborting any difference in the boolean
 * answer, the written index, or the trace of core reads and atomic
 * texture_rendered loads. It also catches a modified list, sentinel field or
 * overflow, so mutants are observable.
 *
 * Excluded: an uninitialized core, a NULL or dead listed mix, a concurrent
 * mix list change and overflowing list sizes (outside the original's
 * contract). No intentional differences. */
/* The MSVC UCRT headers define snprintf and friends inline in every object
 * that includes them, which lets a COFF link pull this member into an
 * unrelated test; keep them declarations only. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stddef.h>
#include <stdint.h>
#include <string.h>

#define VMR_POOL 8
#define VMR_LIST 16
#define VMR_TRACE 512
#define VMR_IDX_SENTINEL ((size_t)0xDEADBEEFCAFEBABEULL)

static _Thread_local uint8_t vmr_token;
static _Thread_local struct obs_core vmr_fixture_core;
static _Thread_local struct obs_core_video_mix vmr_pool[VMR_POOL];
static _Thread_local struct obs_core_video_mix *vmr_storage[VMR_LIST];
static _Thread_local struct obs_core_video_mix *vmr_storage_before[VMR_LIST];
static _Thread_local uintptr_t vmr_armed_view[VMR_POOL];
static _Thread_local int32_t vmr_armed_render_space[VMR_POOL];
static _Thread_local uint32_t vmr_armed_base_width[VMR_POOL];
static _Thread_local uint32_t vmr_armed_base_height[VMR_POOL];
static _Thread_local uint8_t vmr_armed_rendered[VMR_POOL];
static _Thread_local const struct obs_core_video_mix *vmr_input;
static _Thread_local size_t vmr_armed_count;
static _Thread_local bool vmr_armed;
static _Thread_local bool vmr_overflow;
static _Thread_local char vmr_trace[VMR_TRACE];
static _Thread_local size_t vmr_trace_len;
static _Thread_local bool vmr_recorded_matched;
static _Thread_local size_t vmr_recorded_idx;

struct vmr_case {
	uint8_t list[VMR_LIST];
	size_t count;
	uint8_t input;
	uintptr_t view[VMR_POOL];
	int32_t render_space[VMR_POOL];
	uint32_t base_width[VMR_POOL];
	uint32_t base_height[VMR_POOL];
	uint8_t rendered[VMR_POOL];
};

struct vmr_state {
	uint8_t matched;
	size_t idx;
	uint8_t list_ok;
	uint8_t untouched;
	uint8_t overflow;
};

struct vmr_result {
	struct vmr_state state;
	char trace[VMR_TRACE];
};

static void vmr_event(char value)
{
	if (vmr_trace_len + 1 < sizeof(vmr_trace)) {
		vmr_trace[vmr_trace_len++] = value;
		vmr_trace[vmr_trace_len] = '\0';
	} else {
		vmr_overflow = true;
	}
}

/* 'o' reads the core. */
static struct obs_core *vmr_read_core(void)
{
	vmr_event('o');
	return &vmr_fixture_core;
}

/* 'b' then the mix's digit and 'T'/'F' loads texture_rendered; '?' any other
 * bool. */
static bool vmr_load_bool(const volatile bool *ptr)
{
	for (size_t i = 0; i < VMR_POOL; i++) {
		if (ptr == &vmr_pool[i].texture_rendered) {
			vmr_event('b');
			vmr_event((char)('0' + i));
			bool value = os_atomic_load_bool(ptr);
			vmr_event(value ? 'T' : 'F');
			return value;
		}
	}
	vmr_event('?');
	return os_atomic_load_bool(ptr);
}

bool oracle_obs_video_can_reuse_mix_texture(const struct obs_core_video_mix *mix, size_t *idx);

/* Keep the original's real name for the wrapper below and trace through the
 * recording doubles only for the original and the fields adapters. */
#pragma push_macro("obs")
#pragma push_macro("os_atomic_load_bool")
#undef obs
#undef os_atomic_load_bool
#define obs vmr_read_core()
#define os_atomic_load_bool vmr_load_bool
#define obs_video_can_reuse_mix_texture oracle_obs_video_can_reuse_mix_texture
#include "libobs/obs-video-mix-reuse.c.h"
#undef obs_video_can_reuse_mix_texture
#include "video_mix_reuse_fields.inc"
#undef os_atomic_load_bool
#undef obs
#pragma pop_macro("os_atomic_load_bool")
#pragma pop_macro("obs")

typedef void (*vmr_fn)(void);

static void vmr_arm(const struct vmr_case *c)
{
	memset(&vmr_fixture_core, 0, sizeof(vmr_fixture_core));
	memset(vmr_pool, 0x77, sizeof(vmr_pool));
	memset(vmr_storage, 0, sizeof(vmr_storage));
	memset(vmr_storage_before, 0, sizeof(vmr_storage_before));
	vmr_overflow = false;
	vmr_trace_len = 0;
	vmr_trace[0] = '\0';
	vmr_armed_count = 0;
	vmr_recorded_matched = false;
	vmr_recorded_idx = VMR_IDX_SENTINEL;

	size_t count = c->count;
	if (count > VMR_LIST)
		count = VMR_LIST;
	for (size_t i = 0; i < VMR_POOL; i++) {
		struct obs_core_video_mix *mix = &vmr_pool[i];
		mix->view = (struct obs_view *)c->view[i];
		mix->render_space = (enum gs_color_space)c->render_space[i];
		mix->ovi.base_width = c->base_width[i];
		mix->ovi.base_height = c->base_height[i];
		mix->texture_rendered = c->rendered[i] != 0;
		vmr_armed_view[i] = c->view[i];
		vmr_armed_render_space[i] = c->render_space[i];
		vmr_armed_base_width[i] = c->base_width[i];
		vmr_armed_base_height[i] = c->base_height[i];
		vmr_armed_rendered[i] = mix->texture_rendered ? (uint8_t)1u : (uint8_t)0u;

		mix->video = (video_t *)(void *)&vmr_token;
		mix->gpu_conversion = true;
		mix->using_nv12_tex = true;
		mix->using_p010_tex = true;
		mix->encoder_only_mix = true;
		mix->mix_audio = true;
		mix->gpu_encode_gate = (struct gpu_encode_gate *)(void *)&vmr_token;
		mix->gpu_encode_pending_posts = 0x5A5A;
	}
	for (size_t i = 0; i < count; i++)
		vmr_storage[i] = &vmr_pool[(size_t)(c->list[i] % VMR_POOL)];
	memcpy(vmr_storage_before, vmr_storage, sizeof(vmr_storage));
	vmr_fixture_core.video.mixes.array = vmr_storage;
	vmr_fixture_core.video.mixes.num = count;
	vmr_fixture_core.video.mixes.capacity = VMR_LIST;
	vmr_input = &vmr_pool[(size_t)(c->input % VMR_POOL)];
	vmr_armed_count = count;
	vmr_armed = true;
}

static void vmr_cleanup(void)
{
	vmr_armed = false;
}

static bool vmr_sentinel_ok(size_t index)
{
	const struct obs_core_video_mix *mix = &vmr_pool[index];

	return (uintptr_t)mix->view == vmr_armed_view[index] &&
	       (int)mix->render_space == vmr_armed_render_space[index] &&
	       mix->ovi.base_width == vmr_armed_base_width[index] &&
	       mix->ovi.base_height == vmr_armed_base_height[index] &&
	       (mix->texture_rendered ? (uint8_t)1u : (uint8_t)0u) == vmr_armed_rendered[index] &&
	       mix->video == (video_t *)(void *)&vmr_token && mix->gpu_conversion && mix->using_nv12_tex &&
	       mix->using_p010_tex && mix->encoder_only_mix && mix->mix_audio &&
	       mix->gpu_encode_gate == (struct gpu_encode_gate *)(void *)&vmr_token &&
	       mix->gpu_encode_pending_posts == 0x5A5A;
}

static void vmr_read_state(struct vmr_state *out)
{
	bool list_ok = vmr_armed && vmr_fixture_core.video.mixes.array == vmr_storage &&
		       vmr_fixture_core.video.mixes.num == vmr_armed_count &&
		       vmr_fixture_core.video.mixes.capacity == VMR_LIST &&
		       memcmp(vmr_storage, vmr_storage_before, sizeof(vmr_storage)) == 0;
	bool untouched = vmr_armed && list_ok;

	memset(out, 0, sizeof(*out));
	out->matched = vmr_recorded_matched ? (uint8_t)1u : (uint8_t)0u;
	out->idx = vmr_recorded_idx;
	out->overflow = vmr_overflow ? (uint8_t)1u : (uint8_t)0u;
	out->list_ok = list_ok ? (uint8_t)1u : (uint8_t)0u;
	for (size_t i = 0; i < VMR_POOL; i++) {
		if (!vmr_sentinel_ok(i))
			untouched = false;
	}
	out->untouched = untouched ? (uint8_t)1u : (uint8_t)0u;
}

static void vmr_copy(char *out, size_t size, const char *text)
{
	if (!size)
		return;
	size_t n = strlen(text);
	if (n >= size)
		n = size - 1;
	memcpy(out, text, n);
	out[n] = '\0';
}

static void vmr_original_entry(void)
{
	size_t idx = VMR_IDX_SENTINEL;
	bool matched = oracle_obs_video_can_reuse_mix_texture(vmr_input, &idx);

	vmr_recorded_matched = matched;
	vmr_recorded_idx = idx;
}

static void vmr_run(vmr_fn fn, const struct vmr_case *c, struct vmr_result *out)
{
	vmr_arm(c);
	fn();
	memset(out, 0, sizeof(*out));
	vmr_read_state(&out->state);
	memcpy(out->trace, vmr_trace, sizeof(out->trace));
	vmr_cleanup();
}

void oracle_vmr_original(const struct vmr_case *c, struct vmr_state *state, char *trace, size_t trace_size);
unsigned oracle_vmr_probe(vmr_fn candidate, const struct vmr_case *c);
bool oracle_vmr_adapters(void);
const void *oracle_vmr_input(void);
size_t oracle_vmr_count(void);
const void *oracle_vmr_at(size_t index);
uintptr_t oracle_vmr_view(const void *mix);
int oracle_vmr_render_space(const void *mix);
uint32_t oracle_vmr_base_width(const void *mix);
uint32_t oracle_vmr_base_height(const void *mix);
bool oracle_vmr_rendered(const void *mix);
void oracle_vmr_record(bool matched, size_t idx);

/* 0: match. 1: boolean answer or index differs, 2: traces differ, 4: the
 * candidate (or the original) changed a sentinel or the list, or overflowed.
 * 0x100: the list is too long for the fixture. 0x200: no candidate. */
unsigned oracle_vmr_probe(vmr_fn candidate, const struct vmr_case *c)
{
	struct vmr_result original, actual;

	if (!c || c->count > VMR_LIST)
		return 0x100u;
	if (!candidate)
		return 0x200u;
	vmr_run(vmr_original_entry, c, &original);
	vmr_run(candidate, c, &actual);
	unsigned diff = 0;
	if (memcmp(&original.state, &actual.state, sizeof(original.state)) != 0)
		diff |= 1u;
	if (strcmp(original.trace, actual.trace) != 0)
		diff |= 2u;
	if (!actual.state.untouched || !actual.state.list_ok || !original.state.untouched || !original.state.list_ok ||
	    actual.state.overflow || original.state.overflow)
		diff |= 4u;
	return diff;
}

void oracle_vmr_original(const struct vmr_case *c, struct vmr_state *state, char *trace, size_t trace_size)
{
	struct vmr_result result;

	if (!c || c->count > VMR_LIST) {
		if (state)
			memset(state, 0, sizeof(*state));
		if (trace && trace_size)
			trace[0] = '\0';
		return;
	}
	vmr_run(vmr_original_entry, c, &result);
	if (state)
		*state = result.state;
	if (trace)
		vmr_copy(trace, trace_size, result.trace);
}

const void *oracle_vmr_input(void)
{
	return (const void *)vmr_input;
}

size_t oracle_vmr_count(void)
{
	return obs_video_mix_reuse_count();
}

const void *oracle_vmr_at(size_t index)
{
	return (const void *)obs_video_mix_reuse_at(index);
}

uintptr_t oracle_vmr_view(const void *mix)
{
	return obs_video_mix_reuse_view((const struct obs_core_video_mix *)mix);
}

int oracle_vmr_render_space(const void *mix)
{
	return obs_video_mix_reuse_render_space((const struct obs_core_video_mix *)mix);
}

uint32_t oracle_vmr_base_width(const void *mix)
{
	return obs_video_mix_reuse_base_width((const struct obs_core_video_mix *)mix);
}

uint32_t oracle_vmr_base_height(const void *mix)
{
	return obs_video_mix_reuse_base_height((const struct obs_core_video_mix *)mix);
}

bool oracle_vmr_rendered(const void *mix)
{
	return obs_video_mix_reuse_rendered((const struct obs_core_video_mix *)mix);
}

void oracle_vmr_record(bool matched, size_t idx)
{
	vmr_recorded_matched = matched;
	vmr_recorded_idx = idx;
}

bool oracle_vmr_adapters(void)
{
	struct vmr_case c;

	memset(&c, 0, sizeof(c));
	c.count = 2;
	c.list[0] = 3;
	c.list[1] = 1;
	c.input = 0;
	for (size_t i = 0; i < VMR_POOL; i++) {
		c.view[i] = (uintptr_t)(0x1000 + i * 0x30);
		c.render_space[i] = (int32_t)i - 3;
		c.base_width[i] = (uint32_t)(100 + i);
		c.base_height[i] = (uint32_t)(200 + i);
		c.rendered[i] = (i == 3 || i == 0) ? (uint8_t)1u : (uint8_t)0u;
	}
	vmr_arm(&c);

	bool ok = vmr_armed && obs_video_mix_reuse_count() == 2 && obs_video_mix_reuse_at(0) == &vmr_pool[3] &&
		  obs_video_mix_reuse_at(1) == &vmr_pool[1];
	const struct obs_core_video_mix *mix3 = &vmr_pool[3];
	ok = ok && obs_video_mix_reuse_view(mix3) == c.view[3] &&
	     obs_video_mix_reuse_render_space(mix3) == c.render_space[3] &&
	     obs_video_mix_reuse_base_width(mix3) == c.base_width[3] &&
	     obs_video_mix_reuse_base_height(mix3) == c.base_height[3] && obs_video_mix_reuse_rendered(mix3) &&
	     !obs_video_mix_reuse_rendered(&vmr_pool[1]);
	for (size_t i = 0; i < VMR_POOL; i++) {
		const struct obs_core_video_mix *mix = &vmr_pool[i];
		ok = ok && obs_video_mix_reuse_view(mix) == c.view[i] &&
		     obs_video_mix_reuse_render_space(mix) == c.render_space[i] &&
		     obs_video_mix_reuse_base_width(mix) == c.base_width[i] &&
		     obs_video_mix_reuse_base_height(mix) == c.base_height[i] &&
		     obs_video_mix_reuse_rendered(mix) == (c.rendered[i] != 0);
	}
	vmr_cleanup();
	return ok;
}
