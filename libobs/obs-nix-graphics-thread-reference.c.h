#include "libobs/build/libobs-ported-nix-graphics-thread.pch.h"

/* The C behaviour, for the C reference: the graphics thread runs at default
 * priority (the no-op obs_host_graphics_thread_begin() this replaces). */

void obs_nix_graphics_thread_raise_priority(void) {}

void obs_nix_graphics_thread_end_priority(void) {}
