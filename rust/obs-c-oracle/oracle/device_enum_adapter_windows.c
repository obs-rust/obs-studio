/* Test-only oracle: the hybrid's C half of the graphics device enumeration
 * (#7145), libobs/util/windows/device-enum-adapter.c.h, in a translation unit
 * of its own, so the extraction and then the Rust port of the reference file
 * are compiled by the test build as well as by libobs. Its three steps are
 * what the reference calls; the fakes and the trace live in
 * device_enum_windows.c.
 *
 * device_enum_host.h renames CreateDXGIFactory1() and the factory IID to the
 * oracle's fakes, so this file needs none of its own. Windows-only. */

#include "device_enum_host.h"
#include "libobs/util/windows/device-enum-adapter.c.h"
