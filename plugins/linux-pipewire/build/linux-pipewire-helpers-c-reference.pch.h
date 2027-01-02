/* Precompiled header (BUILD.md) for the plugins/linux-pipewire unity groups
 * linux-pipewire.helpers-c-reference. C. Every implementation file in them includes this header and
 * nothing else: the includes and macro setup below are theirs, in group and
 * file order. */

#pragma once

/* pipewire-helpers-c-reference.c */
#include <errno.h>
#include <stdio.h>
#include <string.h>
#include <media-io/audio-io.h>
#include <media-io/video-io.h>
#include <util/util_uint64.h>
#include <pipewire/core.h>
#include "plugins/linux-pipewire/frame-pacing.h"
#include "plugins/linux-pipewire/pipewire-audio-nodes.h"
#include "plugins/linux-pipewire/pipewire-helpers.h"
#include "plugins/linux-pipewire/reconnect-policy.h"
