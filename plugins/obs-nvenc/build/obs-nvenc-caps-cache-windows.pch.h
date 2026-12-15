/* Precompiled header (BUILD.md) for the plugins/obs-nvenc unity group
 * obs-nvenc.caps-cache-windows. C. Every implementation file in it includes
 * this header and nothing else: the includes and macro setup below are theirs,
 * in group and file order. */

#pragma once

/* nvenc-caps-cache-windows.c */
#include "plugins/obs-nvenc/nvenc-caps-cache.h"

#include <util/bmem.h>
#include <util/c99defs.h>

#define WIN32_LEAN_AND_MEAN
#include <windows.h>

#include <stdio.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/types.h>
