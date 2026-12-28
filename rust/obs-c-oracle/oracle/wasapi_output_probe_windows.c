/* Test-only oracle: the hybrid's stream initialisation,
 * libobs/audio-monitoring/win32/wasapi-output-probe.c.h, in a translation unit
 * of its own, so the extraction and then the Rust port of that file are
 * compiled by the test build as well as by libobs. Its body is the block
 * wasapi-output-monitor.c.h runs inline, so the two must agree; the probe's
 * driver (oracle_wasapi_probe_run()) compares them against the Rust core.
 *
 * wasapi_output_host.h renames the libobs and COM calls to the oracle's fakes,
 * so this file needs none of its own. Windows-only. */

#include "wasapi_output_host.h"
#include "audio-monitoring/win32/wasapi-output-probe.c.h"
