/* Test-only oracle: the original named-pipe server of shared/ipc-util
 * (ipc-util/pipe-server-windows.c.h, extracted after its precompiled header
 * by oracle.d/ipc-pipe-server-original.list), unmodified, with its two
 * exported functions renamed to oracle_* so it links next to the Rust port
 * (rust/obs-ipc-util, #7695). The struct layout comes from the unchanged
 * public headers; the oracle also exports it for the Rust layout test.
 * Windows-only. */

#include <stddef.h>

#define ipc_pipe_server_start oracle_ipc_pipe_server_start
#define ipc_pipe_server_free oracle_ipc_pipe_server_free

/* The precompiled header's includes (shared/ipc-util/build/ipc-util-windows.pch.h). */
#include "shared/ipc-util/ipc-util/pipe.h"
#include "shared/ipc-util/ipc-util/pipe-buffer.h"

#include "ipc-pipe-server-original.inc"

size_t oracle_ipc_pipe_server_layout(size_t *offsets, size_t count)
{
	const size_t all[] = {
		offsetof(struct ipc_pipe_server, overlap),       offsetof(struct ipc_pipe_server, handle),
		offsetof(struct ipc_pipe_server, ready_event),   offsetof(struct ipc_pipe_server, stop_event),
		offsetof(struct ipc_pipe_server, thread),        offsetof(struct ipc_pipe_server, read_data),
		offsetof(struct ipc_pipe_server, size),          offsetof(struct ipc_pipe_server, capacity),
		offsetof(struct ipc_pipe_server, read_callback), offsetof(struct ipc_pipe_server, param),
	};
	for (size_t i = 0; i < count && i < sizeof(all) / sizeof(all[0]); i++)
		offsets[i] = all[i];
	return sizeof(struct ipc_pipe_server);
}
