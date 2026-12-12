#pragma once

#include "obs-internal.h"

/* The records obs_reset_video() carries across the reset, returned by the
 * helpers of obs-video-reset-repoint.c.h, which own their contents and free
 * them before they return. */

/* A video mix freed by obs_reset_video(), and the canvas that owned it. */
struct freed_video {
	video_t *video;
	obs_canvas_t *canvas;
};

/* A video encoder unbound from a freed mix, and the canvas that owned it. */
struct unbound_encoder {
	obs_encoder_t *encoder;
	obs_canvas_t *canvas;
};
