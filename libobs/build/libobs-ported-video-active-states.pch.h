/* Precompiled header (BUILD.md) for the libobs unity group
 * libobs.ported-video-active-states. obs-video-active-states.c needs the core
 * (obs-internal.h: the mixes_mutex, the mix list and struct
 * obs_core_video_mix with its atomics and deques), the activation rule's
 * declarations (obs-video-output-step.h) and its own prototype, so the C
 * oracle and the C test can compile it against a fixture core. The
 * implementation file includes this header and nothing else. */

#pragma once

#include "obs-internal.h"
#include "obs-video-active-states.h"
#include "obs-video-output-step.h"
