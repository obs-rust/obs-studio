/* Precompiled header (BUILD.md) for the libobs unity groups libobs.nix, libobs.nix-main, libobs.null-audio. C.
 * Every implementation file in them includes this header and nothing else: the includes and macro setup below are
 * theirs, in group and file order. */

#pragma once

/* obs-core-modules-loader-nix.c */
#include "obs-core-modules.h"

#include <obs-internal.h>
#include <obs.h>
#include <util/dstr.h>
#include <util/platform.h>

/* obs-nix-platform.c */
#include "obs-nix-platform.h"
#include "libobs/obs-nix-platform-rust.h"

#include <assert.h>

/* obs-nix-x11.c */
#include "obs-internal.h"
#include "obs-nix-x11.h"
#include "obs-nix-x11-hotkeys.h"
#include "obs-nix-x11-input.h"
#include "obs-nix-x11-keymap.h"
#include "obs-nix-x11-keys.h"

#include <xcb/xcb.h>
#if defined(XCB_XINPUT_FOUND)
#include <xcb/xinput.h>
#endif
#include <X11/Xlib.h>
#include <X11/Xutil.h>
#include <X11/Xlib-xcb.h>
#include <X11/XF86keysym.h>
#include <X11/Sunkeysym.h>

/* obs-nix.c */
#include "obs-nix.h"
#include "obs-host/graphics-thread-hooks.h"
#include "obs-host/monitoring-mix.h"
#include "libobs/obs-nix-graphics-thread.h"

#ifdef ENABLE_WAYLAND
#include "obs-nix-wayland.h"
#endif

#if defined(__FreeBSD__)
#define _GNU_SOURCE
#endif
#include <stdlib.h>
#include <stdio.h>
#if defined(__FreeBSD__)
#include <sys/sysinfo.h>
#endif

/* audio-monitoring/null/null-audio-monitoring.c */
#include "audio-monitoring/null/null-audio-monitoring.h"
