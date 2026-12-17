#include "libobs/build/libobs-ported-wait-for-queued-destroys.pch.h"

/* obs_wait_for_queued_destroys(), moved out of obs.c.h byte for byte
 * (#7101). It drains the core's destruction task queue unless the caller
 * already runs on it; a destroy can queue more work. */

void obs_wait_for_queued_destroys(void)
{
	os_task_queue_t *queue = obs->destruction_task_thread;
	if (os_task_queue_inside(queue))
		return;
	/* A destroy can queue more (a scene releasing its items' sources). */
	while (os_task_queue_wait(queue))
		;
}
