/* Precompiled header (BUILD.md) for the libobs unity group
 * libobs.ported-shader-parse: the shader parser's entry, parameter and
 * function steps. graphics/shader-parser.c needs only its declarations
 * (graphics/shader-parser.h, which brings in shader-parser-blocks.h and the
 * cf parser), not the rest of the graphics module, so the C oracle can
 * compile it on its own. The implementation file includes this header and
 * nothing else. */

#pragma once

#include "graphics/shader-param-values.h"
#include "graphics/shader-parser-blocks.h"
#include "graphics/shader-parser.h"
