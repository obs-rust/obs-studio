/* Original C and real private adapters over a thread-local recording backend. */
#include <assert.h>
#include <stdarg.h>
#include <stdio.h>
#include <string.h>
/* Rename the optional callbacks' vtable members along with their public symbols. */
#define gs_get_driver_version oracle_gs_get_driver_version
#define gs_get_renderer oracle_gs_get_renderer
#define gs_get_gpu_dmem oracle_gs_get_gpu_dmem
#define gs_get_gpu_smem oracle_gs_get_gpu_smem
#include "graphics/graphics-internal.h"
#include "util/base.h"

const char *oracle_gs_get_driver_version(void);
const char *oracle_gs_get_renderer(void);
uint64_t oracle_gs_get_gpu_dmem(void);
uint64_t oracle_gs_get_gpu_smem(void);

static THREAD_LOCAL struct graphics_subsystem gm_graphics;
static THREAD_LOCAL unsigned gm_driver_calls, gm_renderer_calls, gm_dmem_calls, gm_smem_calls, gm_logs;
static THREAD_LOCAL int gm_level;
static THREAD_LOCAL const char *gm_driver_version, *gm_renderer;
static THREAD_LOCAL uint64_t gm_dmem, gm_smem;
static THREAD_LOCAL char gm_log[160];

#ifdef __GNUC__
__attribute__((format(printf, 2, 3)))
#endif
static void gm_blog(int level, const char *format, ...)
{
	va_list args;
	va_start(args, format);
	gm_logs++;
	gm_level = level;
	vsnprintf(gm_log, sizeof(gm_log), format, args);
	va_end(args);
}

#define blog gm_blog
#include "graphics-gpu-metadata.inc"

/* Original graphics.c.h context validator, verbatim. */
static inline bool gs_valid(const char *f)
{
	if (!thread_graphics) {
		blog(LOG_DEBUG, "%s: called while not in a graphics context", f);
		return false;
	}

	return true;
}

static graphics_t *gm_context(void)
{
	return thread_graphics;
}
#define gs_get_context gm_context
#include "graphics-gpu-metadata-fields.inc"
#undef gs_get_context
#undef blog

static const char *gm_query_driver_version(void)
{
	assert(thread_graphics == &gm_graphics);
	gm_driver_calls++;
	return gm_driver_version;
}

static const char *gm_query_renderer(void)
{
	assert(thread_graphics == &gm_graphics);
	gm_renderer_calls++;
	return gm_renderer;
}

static uint64_t gm_query_dmem(void)
{
	assert(thread_graphics == &gm_graphics);
	gm_dmem_calls++;
	return gm_dmem;
}

static uint64_t gm_query_smem(void)
{
	assert(thread_graphics == &gm_graphics);
	gm_smem_calls++;
	return gm_smem;
}

void oracle_gpu_metadata_reset(bool context, bool driver_version, bool renderer, bool dmem, bool smem,
			       const char *driver_value, const char *renderer_value, uint64_t dmem_value,
			       uint64_t smem_value);
void oracle_gpu_metadata_reset(bool context, bool driver_version, bool renderer, bool dmem, bool smem,
			       const char *driver_value, const char *renderer_value, uint64_t dmem_value,
			       uint64_t smem_value)
{
	memset(&gm_graphics, 0, sizeof(gm_graphics));
	gm_graphics.exports.gpu_get_driver_version = driver_version ? gm_query_driver_version : NULL;
	gm_graphics.exports.gpu_get_renderer = renderer ? gm_query_renderer : NULL;
	gm_graphics.exports.gpu_get_dmem = dmem ? gm_query_dmem : NULL;
	gm_graphics.exports.gpu_get_smem = smem ? gm_query_smem : NULL;
	thread_graphics = context ? &gm_graphics : NULL;
	gm_driver_calls = gm_renderer_calls = gm_dmem_calls = gm_smem_calls = gm_logs = 0;
	gm_driver_version = driver_value;
	gm_renderer = renderer_value;
	gm_dmem = dmem_value;
	gm_smem = smem_value;
	gm_level = 0;
	gm_log[0] = '\0';
}

unsigned oracle_gpu_metadata_driver_calls(void);
unsigned oracle_gpu_metadata_driver_calls(void)
{
	return gm_driver_calls;
}

unsigned oracle_gpu_metadata_renderer_calls(void);
unsigned oracle_gpu_metadata_renderer_calls(void)
{
	return gm_renderer_calls;
}

unsigned oracle_gpu_metadata_dmem_calls(void);
unsigned oracle_gpu_metadata_dmem_calls(void)
{
	return gm_dmem_calls;
}

unsigned oracle_gpu_metadata_smem_calls(void);
unsigned oracle_gpu_metadata_smem_calls(void)
{
	return gm_smem_calls;
}

unsigned oracle_gpu_metadata_logs(void);
unsigned oracle_gpu_metadata_logs(void)
{
	return gm_logs;
}

int oracle_gpu_metadata_level(void);
int oracle_gpu_metadata_level(void)
{
	return gm_level;
}

const char *oracle_gpu_metadata_log(void);
const char *oracle_gpu_metadata_log(void)
{
	return gm_log;
}

#undef gs_get_gpu_smem
#undef gs_get_gpu_dmem
#undef gs_get_renderer
#undef gs_get_driver_version
