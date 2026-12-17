#include "libobs/build/libobs.pch.h"

/* Field adapters for the Rust obs_wait_for_queued_destroys() (obs-core,
 * #7101): none are needed. The three C operations it makes are already
 * exposed: obs->destruction_task_thread by obs_task_queue_destruction()
 * (obs-task-queue-fields.c.h), and os_task_queue_inside() and
 * os_task_queue_wait() by obs-util. The Rust calls those through its own
 * private declarations, so this file is intentionally empty. */
