/* Precompiled header (BUILD.md) for the plugins/obs-webrtc unity groups
 * obs-webrtc.core. C++. Every implementation file in them includes this header and
 * nothing else: the includes and macro setup below are theirs, in group and
 * file order. */

#pragma once

/* obs-webrtc.cpp */
#include <obs-module.h>

#include "whip-output.h"
#include "whip-service.h"

/* whip-output.cpp */
#include "whip-utils.h"
#include "whip-link-header.h"

#include <obs.hpp>
