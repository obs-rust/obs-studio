/* Test-only oracle: the hybrid's C half of the CoreAudio audio monitor
 * (#7071), libobs/audio-monitoring/osx/coreaudio-output-adapter.c.h, in a
 * translation unit of its own, so the extraction and then the Rust port of
 * the reference file are compiled by the test build as well as by libobs.
 * Its body is the adapter coreaudio-output.c.h calls; the fakes, the driver
 * and the trace live in coreaudio_output.c.
 *
 * coreaudio_output_host.h renames the Apple, CoreFoundation and libobs calls
 * to the oracle's fakes, so this file needs none of its own. */
#include "coreaudio_output_host.h"
#include "audio-monitoring/osx/coreaudio-output-adapter.c.h"
