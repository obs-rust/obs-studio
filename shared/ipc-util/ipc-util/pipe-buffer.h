/*
 * Copyright (c) 2023 Lain Bailey <lain@obsproject.com>
 *
 * Permission to use, copy, modify, and distribute this software for any
 * purpose with or without fee is hereby granted, provided that the above
 * copyright notice and this permission notice appear in all copies.
 *
 * THE SOFTWARE IS PROVIDED "AS IS" AND THE AUTHOR DISCLAIMS ALL WARRANTIES
 * WITH REGARD TO THIS SOFTWARE INCLUDING ALL IMPLIED WARRANTIES OF
 * MERCHANTABILITY AND FITNESS. IN NO EVENT SHALL THE AUTHOR BE LIABLE FOR
 * ANY SPECIAL, DIRECT, INDIRECT, OR CONSEQUENTIAL DAMAGES OR ANY DAMAGES
 * WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS, WHETHER IN AN
 * ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION, ARISING OUT OF
 * OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THIS SOFTWARE.
 */

/* Platform-neutral byte buffer growth and append helpers for ipc-util (#7541). */

#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef void *(*ipc_pipe_realloc_fn)(void *ptr, size_t size);

static inline bool ipc_pipe_buffer_ensure_capacity_with(uint8_t **read_data, size_t *capacity, size_t new_size,
							ipc_pipe_realloc_fn realloc_fn)
{
	if (!read_data || !capacity || !realloc_fn) {
		return false;
	}

	if (*capacity >= new_size && (*read_data || new_size == 0)) {
		return true;
	}

	uint8_t *grown = (uint8_t *)realloc_fn(*read_data, new_size);
	if (!grown) {
		return false;
	}

	*read_data = grown;
	*capacity = new_size;
	return true;
}

static inline bool ipc_pipe_buffer_append_bytes_with(uint8_t **read_data, size_t *size, size_t *capacity,
						     const uint8_t *bytes, size_t count, ipc_pipe_realloc_fn realloc_fn)
{
	if (!read_data || !size || !capacity || !realloc_fn) {
		return false;
	}

	if (count == 0) {
		return true;
	}

	if (!bytes) {
		return false;
	}

	if (count > SIZE_MAX - *size) {
		return false;
	}

	const size_t new_size = *size + count;
	if (!ipc_pipe_buffer_ensure_capacity_with(read_data, capacity, new_size, realloc_fn)) {
		return false;
	}

	if (!*read_data) {
		return false;
	}

	memcpy(*read_data + *size, bytes, count);
	*size = new_size;
	return true;
}

static inline bool ipc_pipe_buffer_ensure_capacity(uint8_t **read_data, size_t *capacity, size_t new_size)
{
	return ipc_pipe_buffer_ensure_capacity_with(read_data, capacity, new_size, realloc);
}

static inline bool ipc_pipe_buffer_append_bytes(uint8_t **read_data, size_t *size, size_t *capacity,
						const uint8_t *bytes, size_t count)
{
	return ipc_pipe_buffer_append_bytes_with(read_data, size, capacity, bytes, count, realloc);
}

#ifdef __cplusplus
}
#endif
