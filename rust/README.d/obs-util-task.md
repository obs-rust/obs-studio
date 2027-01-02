# `obs-util::task`

| C source | Rust | Notes |
|---|---|---|
| `libobs/util/task.c` | `obs-util::task` | A NULL `os_task_t` aborts when it runs (C calls the NULL pointer). A NULL queue to `os_task_queue_queue_task` or `os_task_queue_inside` returns false (C dereferences it). The worker is a Rust thread and waits on the ported semaphore. Several threads may wait at once, in Rust and in the C reference: each wait has its own answer (#8479). |
