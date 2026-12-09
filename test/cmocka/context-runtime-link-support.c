/* Demand-link the unchanged production C runtime implementation, and the
 * live field adapters of the Rust context list trio (#6387). */
#include "libobs/obs-context-list-fields.c.h"
#include "libobs/obs-context-runtime.c.h"
#include "libobs/obs-context-uuid.c.h"
