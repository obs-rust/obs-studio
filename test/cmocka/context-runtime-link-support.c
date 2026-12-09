/* Demand-link the unchanged production C runtime implementation, and the
 * live field adapters of the Rust context list trio (#6387), context
 * rename pair (#6402), context name pair (#6398) and context UUID pair
 * (#6394). */
#include "libobs/obs-context-list-fields.c.h"
#include "libobs/obs-context-runtime.c.h"
#include "libobs/obs-context-setname-fields.c.h"
#include "libobs/obs-context-setup.c.h"
#include "libobs/obs-context-table-names-fields.c.h"
#include "libobs/obs-context-uuid-fields.c.h"
#include "libobs/obs-object-data.c.h"
