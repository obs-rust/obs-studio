/* Unity group (BUILD.md): original scene-item moves for the C reference:
 * obs_sceneitem_set_order() and obs_sceneitem_set_order_position() (#5672),
 * which call the same static helpers of obs-scene.c.h through one support
 * file. */

#include "libobs/build/libobs.pch.h"

#include "libobs/obs-scene-item-set-order-position.c.h"
#include "libobs/obs-scene-item-set-order-support.c.h"
#include "libobs/obs-scene-item-set-order.c.h"
