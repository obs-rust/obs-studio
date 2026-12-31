#pragma once

#include <stdbool.h>
#include <stdint.h>

void obs_source_push_hotkey_dispatch(void *source, bool talk, bool pressed, uint64_t (*clock)(void),
				     void (*store)(void *, bool, bool));
