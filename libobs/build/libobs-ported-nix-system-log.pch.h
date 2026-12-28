/* Precompiled header (BUILD.md) for the libobs unity group
 * libobs.ported-nix-system-log: the startup log's system information, without
 * the xcb and Xlib headers, so the C oracle compiles it on its own. C. Its
 * implementation file includes this header and nothing else. */

#pragma once

/* obs-nix-system-log.c */
#include "obs-nix-platform.h"
#include "obs-nix-x11.h"
#include "obs-nix-os-release.h"
#include "obs-nix-system-info.h"

#include <util/config-file.h>
#include <util/dstr.h>
#include <util/platform.h>

#include <inttypes.h>
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>
#if defined(__FreeBSD__) || defined(__OpenBSD__)
#include <sys/sysctl.h>
#endif
#if !defined(__OpenBSD__)
#include <sys/sysinfo.h>
#endif
#include <sys/utsname.h>
