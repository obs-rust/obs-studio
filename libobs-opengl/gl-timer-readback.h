/* Non-blocking OpenGL GPU timer query readback (obs-rust/obs-studio#6897).
 * Platform neutral, so cmocka tests it directly (test/cmocka/test_gl_timer_readback.c). */

#pragma once

#include <stdbool.h>
#include <stdint.h>

typedef int (*obs_gl_query_available_fn)(unsigned int query, void *ctx);
typedef uint64_t (*obs_gl_query_result_fn)(unsigned int query, void *ctx);

/* Honors GL_QUERY_RESULT_AVAILABLE on both timestamp queries, returning false
 * immediately without blocking on glGetQueryObjectui64v(..., GL_QUERY_RESULT)
 * when either query is not ready. */
static inline bool obs_gl_timer_read_nonblocking(unsigned int query_begin, unsigned int query_end,
						 obs_gl_query_available_fn is_available,
						 obs_gl_query_result_fn get_result, void *ctx, uint64_t *ticks)
{
	if (!is_available(query_end, ctx) || !is_available(query_begin, ctx))
		return false;

	const uint64_t begin = get_result(query_begin, ctx);
	const uint64_t end = get_result(query_end, ctx);
	*ticks = end - begin;
	return true;
}
