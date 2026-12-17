/* Test-only oracle: the hybrid's C half of the CoreAudio monitor's device
 * enumeration (#7068), libobs/audio-monitoring/osx/coreaudio-enum-devices-
 * adapter.c.h, in a translation unit of its own, so the extraction and then
 * the Rust port of the reference file are compiled by the test build as well
 * as by libobs. Its body is the adapter coreaudio-enum-devices.c.h calls;
 * the fakes and the trace live in coreaudio_enum_devices.c.
 *
 * coreaudio_enum_devices_host.h renames the Apple, CoreFoundation and libobs
 * calls to the oracle's fakes, so this file needs none of its own. */
#include "coreaudio_enum_devices_host.h"
#include "audio-monitoring/osx/coreaudio-enum-devices-adapter.c.h"
