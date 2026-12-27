/* Precompiled header (BUILD.md) for the libobs.rust-wasapi-probe unity group:
 * the C half of how the Windows WASAPI audio monitor initialises its stream
 * (#6800, unit B), which the hybrid keeps next to the safe core in
 * rust/obs-audio-monitoring. Its one file includes this header and nothing
 * else.
 *
 * It is a header of its own rather than libobs-ported-wasapi-output.pch.h
 * because its dependencies are the COM interfaces and the monitor's own
 * header alone: the probe never touches the playback half's deque, darray or
 * resampler, which that header brings in (BUILD.md: a group gets a header of
 * its own where its dependencies differ). */

#pragma once

#include "obs-internal.h"

#include "audio-monitoring/win32/wasapi-output-adapter.h"
