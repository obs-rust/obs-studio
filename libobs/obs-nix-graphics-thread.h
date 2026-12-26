/* Graphics thread priority (#7802): obs_host_graphics_thread_begin() in
 * obs-nix.c calls this hidden adapter first. Rust in hybrid libobs asks the
 * Realtime portal or rtkit for high priority from a helper thread and logs
 * what it got; obs_host_graphics_thread_end() ends a request still waiting; the C
 * reference (obs-nix-graphics-thread-reference.c) leaves the thread at
 * default priority, as the C did. */
#pragma once

#ifdef __cplusplus
extern "C" {
#endif

void obs_nix_graphics_thread_raise_priority(void);
void obs_nix_graphics_thread_end_priority(void);

#ifdef __cplusplus
}
#endif
