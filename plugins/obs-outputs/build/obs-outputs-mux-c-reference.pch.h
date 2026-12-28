/* Precompiled header (BUILD.md) for the plugins/obs-outputs unity groups
 * obs-outputs.codec-c-reference and obs-outputs.mux-c-reference. C. Every implementation file in them includes this header and
 * nothing else: the includes and macro setup below are theirs, in group and
 * file order. */

#pragma once

/* outputs-mux-c-reference.c */
#include <obs.h>
#include <stdio.h>
#include <util/array-serializer.h>
#include "plugins/obs-outputs/flv-mux.h"
#include "plugins/obs-outputs/outputs-mux.h"
#include "plugins/obs-outputs/rtmp-helpers.h"
