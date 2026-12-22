/* Precompiled header (BUILD.md) for the plugins/obs-nvenc unity groups
 * obs-nvenc.core, obs-nvenc.windows, obs-nvenc.linux, obs-nvenc.cuda-load, obs-nvenc.cuda-load-rust. C. Every implementation file in them includes this header and
 * nothing else: the includes and macro setup below are theirs, in group and
 * file order. */

#pragma once

/* cuda-helpers.c */
#include "plugins/obs-nvenc/obs-nvenc.h"

#include "plugins/obs-nvenc/nvenc-internal.h"
#include "plugins/obs-nvenc/cuda-helpers.h"
#include "plugins/obs-nvenc/nvenc-cuda-offload-select.h"

#include <util/platform.h>
#include <util/threading.h>
#include <util/config-file.h>
#include <util/dstr.h>
#include <util/pipe.h>

/* nvenc-compat.c */
#include "plugins/obs-nvenc/nvenc-helpers.h"

/* nvenc-helpers.c */
#include "plugins/obs-nvenc/nvenc-caps-cache.h"

/* nvenc-opts-parser.c */

#include <stdio.h>
#include <inttypes.h>
#include <obs-gpu-offload-routing.h>
#include <obs-gpu-offload-encoder.h>

/* nvenc.c */
#include "plugins/obs-nvenc/nvenc-override.h"

#include <obs-nal.h>
#include <util/darray.h>

/* obs-nvenc.c */
#include <obs-module.h>
