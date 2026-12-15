/* Unity group (BUILD.md): original end_data_capture_thread(),
 * shutdown_unstarted_encoders() and shutdown_unstarted_encoders_thread() for
 * the C reference, with obs_output_end_data_capture_thread(),
 * obs_output_shutdown_unstarted_encoders() and
 * obs_output_shutdown_unstarted_encoders_thread() calling them (#6862). */

#include "libobs/build/libobs.pch.h"

#include "libobs/obs-output-end-data-capture-threads-entry.c.h"
#include "libobs/obs-output-end-data-capture-threads-support.c.h"
#include "libobs/obs-output-end-data-capture-threads.c.h"
