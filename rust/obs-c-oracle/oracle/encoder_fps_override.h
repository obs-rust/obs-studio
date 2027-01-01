#pragma once

/* This thread's stand-ins for the two video output calls of the owner of an
 * encoder's frame rate override; NULL for the real call. */
typedef video_t *(*oracle_fps_override_create)(video_t *video, uint32_t divisor);
typedef void (*oracle_fps_override_free)(video_t *video);
void oracle_encoder_fps_override_set_calls(oracle_fps_override_create create, oracle_fps_override_free free_video);
