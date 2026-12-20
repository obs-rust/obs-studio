/* Precompiled header (BUILD.md) for the libobs unity groups libobs.core, libobs.core-output, libobs.core-source, libobs.util. C.
 * Every implementation file in them includes this header and nothing else: the includes and macro setup below are
 * theirs, in group and file order. */

#pragma once

/* obs-canvas-draw.c */
#include "obs-canvas-draw.h"

/* obs-hotkey.c */
#include <inttypes.h>

#include "obs-internal.h"
#include "obs-context-name-lookup.h"

/* obs-missing-files.c */
#include "util/threading.h"
#include "util/dstr.h"
#include "obs-missing-files.h"
#include "obs.h"

/* obs-module.c */
#include "obs-core-modules-loader.h"
#include "obs-core-modules.h"
#include "obs-defs.h"
#include "obs-module.h"
#include "obs-module-lists-seam.h"
#include "obs-module-load-rules.h"
#include "obs-module-register-copy.h"
#include "obs-module-type-rules.h"
#include "obs-host/module-paths.h"
#include "obs-host/module-symbols.h"
#include "util/platform.h"

/* obs-source-load.c */
#include "obs-source-load.h"

/* obs-shutdown-detach.c */
#include "obs-shutdown-detach.h"

/* obs.c */

#include "graphics/matrix4.h"
#include "callback/calldata.h"

#include "obs-core-setup-rules.h"
#include "obs-data-paths.h"

#include "obs-host/com.h"
#include "obs-host/graphics-thread.h"
#include "obs-host/shared-texture.h"

/* obs-audio-controls.c */
#include <math.h>

#include "util/sse-intrin.h"

#include "util/bmem.h"
#include "media-io/audio-math.h"

#include "obs-audio-controls.h"

/* obs-audio.c */
#include "obs-audio-discard.h"
#include "obs-audio-min-ts.h"
#include "obs-audio-mix.h"
#include "obs-audio-render.h"
#include "obs-audio-seam.h"
#include "util/util_uint64.h"

/* obs-encoder-audio-start.c */
#include "obs-encoder-audio-start.h"

/* obs-encoder-audio-start-frames.c */
#include "obs-encoder-audio-start-frames.h"

/* obs-encoder-bind.c */
#include "obs-encoder-bind.h"

/* obs-encoder-gpu-gates.c */
#include "obs-encoder-gpu-gates.h"

/* obs-encoder-gpu-rescale.c */
#include "obs-encoder-gpu-rescale.h"

/* obs-encoder-group-reconfig.c */
#include "obs-encoder-group-reconfig.h"

/* obs-encoder-lifecycle.c */
#include "obs-encoder-lifecycle.h"

/* obs-encoder-packet-ts.c */
#include "obs-encoder-packet-ts.h"

/* obs-encoder-pause.c */
#include "obs-encoder-pause.h"

/* obs-encoder-roi.c */
#include "obs-encoder-roi.h"

/* obs-encoder-size.c */
#include "obs-encoder-size.h"

/* obs-output-begin.c */
#include "obs-output-begin.h"

/* obs-output-caption.c */
#include "obs-output-caption.h"

/* obs-output-pause.c */
#include "obs-output-pause.h"

/* obs-output-raw-audio.c */
#include "obs-output-raw-audio.h"

/* obs-output-raw-audio-trim.c */
#include "obs-output-raw-audio-trim.h"

/* obs-output-reconnect.c */
#include "obs-output-reconnect.h"

/* obs-output-slots.c */
#include "obs-output-slots.h"

/* obs-output-start.c */
#include "obs-output-start.h"

/* obs-output-stop-stats.c */
#include "obs-output-stop-stats.h"

/* obs-output-stop.c */
#include "obs-output-stop.h"

/* obs-output-video-checks.c */
#include "obs-output-video-checks.h"

/* obs-output.c */
#include "util/array-serializer.h"
#include "graphics/math-extra.h"
#include "obs-av1.h"

#include <caption/caption.h>
#include <caption/mpeg.h>

/* obs-video-copy-plan.c */
#include "obs-video-copy-plan.h"

/* obs-video-frame-copy.c */
#include "obs-video-frame-copy.h"

/* obs-video-frame-timing.c */
#include "obs-video-frame-timing.h"

/* obs-video-graphics-tasks.c */
#include "obs-video-graphics-tasks.h"

/* obs-video-output-step.c */
#include "obs-video-output-step.h"

/* obs-video-pacing.c */
#include "obs-video-pacing.h"

/* obs-video-stop-requested.c */
#include "obs-video-stop-requested.h"

/* obs-video-tick-callbacks.c */
#include "obs-video-tick-callbacks.h"

/* obs-video-tick-sources.c */
#include "obs-video-tick-sources.h"

/* obs-video-unmap-last-surface.c */
#include "obs-video-unmap-last-surface.h"

/* obs-video.c */
#include <time.h>
#include <stdlib.h>

#include "graphics/vec4.h"
#include "media-io/format-conversion.h"
#include "media-io/video-frame.h"
#include "obs-host/graphics-thread-hooks.h"

/* obs-canvas.c */
#include "obs-scene.h"
#include "obs-canvas-rules.h"

/* obs-display.c */
#include "obs-display-seam.h"
#include "obs-host/display-clear-workaround.h"
#include "obs-host/display-srgb-clear.h"

/* obs-scene-item-audio-actions.c */

#include "obs-scene-audio-actions.h"

/* obs-scene-audio-mix.c */

#include "obs-scene-audio-mix.h"

/* obs-scene-audio-window.c */

#include "obs-scene-audio-window.h"

/* obs-scene-bounds.c */

#include "obs-scene-bounds.h"

/* obs-scene-coords.c */

#include "obs-scene-coords.h"

/* obs-scene-group-transform.c */

#include "obs-scene-group-transform.h"

/* obs-scene-extent.c */

#include "obs-scene-extent.h"

/* obs-scene-crop.c */

#include "obs-scene-crop.h"

/* obs-scene-item-names.c */

#include "obs-scene-item-names.h"

/* obs-scene-item-order.c */

#include "obs-scene-item-order.h"

/* obs-scene-item-transform.c */

#include "obs-scene-item-transform.h"

/* obs-scene-item-transform-update.c */

#include "obs-scene-item-transform-update.h"

/* obs-scene-render-plan.c */

#include "obs-scene-render-plan.h"

/* obs-scene-transform-update.c */

#include "obs-scene-transform-update.h"

/* obs-scene.c */
#include "graphics/math-defs.h"
#include "obs-scene-blend.h"

/* obs-source-deinterlace.c */

#include "obs-source-deinterlace-draw.h"
#include "obs-source-deinterlace-pacing.h"
#include "obs-source-deinterlace-seam.h"
#include "obs-source-deinterlace-select.h"

/* obs-source-transition.c */

#include "obs-source-transition-clock.h"
#include "obs-source-transition-load.h"
#include "obs-source-transition-render.h"
#include "obs-source-transition-sample-time.h"
#include "obs-hotkey-seam.h"
#include "obs-source-audio-input-path-seam.h"
#include "obs-source-audio-output-seam.h"
#include "obs-source-audio-settings-seam.h"
#include "obs-source-push-to-enable.h"
#include "obs-source-transition-seam.h"
#include "obs-source-transition-size.h"
#include "obs-source-transition-start.h"
#include "obs-source-transition-state.h"
#include "obs-source-transition-stop.h"

/* obs-source.c */

#include "obs-source-async-pacing.h"
#include "obs-source-async-upload.h"
#include "obs-source-audio-input.h"
#include "obs-source-audio-place.h"
#include "obs-source-audio-render.h"
#include "obs-source-audio-timing.h"
#include "obs-source-color-space.h"
#include "obs-source-conversion-plan.h"
#include "obs-source-draw-plan.h"
#include "obs-source-duplicate.h"
#include "obs-source-filter-chain.h"
#include "obs-source-frame-copy.h"
#include "obs-source-media-admission.h"
#include "obs-source-monitoring.h"
#include "obs-source-mute-monitor-hotkey-seam.h"
#include "obs-source-ptm-gate.h"
#include "obs-source-push-hotkey-seam.h"
#include "obs-source-render-route.h"
#include "obs-source-size.h"
#include "obs-source-video-tick.h"
#include "obs-source-volume.h"
#include "obs-source-volume-mul.h"

#include "audio-monitoring/monitoring-mix-outputs.h"
#include "audio-monitoring/monitoring-mix-period.h"
#include "audio-monitoring/monitoring-mix.h"
#include "media-io/audio-io.h"
#include "obs-host/default-monitoring-device.h"
#include "obs-host/monitoring-mix.h"
#include "graphics/matrix3.h"
#include "graphics/vec3.h"

/* callback/calldata.c */
#include <string.h>

#include "util/base.h"

/* callback/decl.c */
#include "util/cf-parser.h"
#include "callback/decl.h"

/* callback/proc.c */
#include "util/darray.h"

#include "callback/proc.h"

/* callback/signal.c */

#include "callback/signal.h"

/* util/cf-lexer.c */
#include <ctype.h>
#include <stdio.h>
#include "util/cf-lexer.h"

/* graphics/effect-parser.c */
#include <assert.h>
#include <limits.h>
#include "graphics/effect-param-types.h"
#include "graphics/effect-parser.h"
#include "graphics/effect.h"

/* graphics/effect.c */
#include "graphics/graphics-state-stacks.h"
#include "graphics/graphics-internal.h"
#include "graphics/vec2.h"

/* graphics/graphics.c */

#include "graphics/graphics-immediate.h"
#include "graphics/graphics-sprite.h"
#include "graphics/quat.h"
#include "graphics/axisang.h"

/* graphics/shader-parser.c */
#include "graphics/shader-parser.h"

/* obs-video-reset-repoint.c */
#include "obs-video-reset-repoint.h"

/* obs-video-init.c */
#include "obs-video-init.h"

/* obs-video-free.c */
#include "obs-video-free.h"

/* obs-video-init-graphics.c */
#include "obs-video-init-graphics.h"
/* obs-video-active-states.c */
#include "obs-video-active-states.h"

/* obs-video-mix-reuse.c */
#include "obs-video-mix-reuse.h"
/* obs-video-idle-skip.c */
#include "obs-video-idle-skip.h"
