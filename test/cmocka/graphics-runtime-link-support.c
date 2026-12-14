/* Retain the production graphics runtime only for consumers that request it.
 * These files share the same private context and imports in the native group. */
/* The context pointer and the field adapters graphics.c.h reads live in the
 * fields unit, as they do in the native graphics group (#6760). */
#define gs_preprocessor_name obs_link_support_preprocessor_name
#include "libobs/graphics/graphics-context-fields.c.h"
#include "libobs/graphics/graphics-imports.c.h"
#include "libobs/graphics/graphics.c.h"
