#pragma once

#include <stdbool.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* Preset enableLookahead applies only when the settings did not set
 * "lookahead". An explicit value, including the Enhanced Broadcasting
 * override, wins. */
bool nvenc_lookahead_enabled(bool preset_enables, bool explicit_setting, bool setting_on);

/* Explicit lookahead off must clear the preset's enableLookahead flag and
 * lookaheadDepth. Those fields are copied from the preset before the
 * override is applied. */
bool nvenc_lookahead_force_off(bool explicit_setting, bool setting_on);

/* UHQ encodes at least 4 B-frames. Other tunes keep `bframes`. */
int nvenc_bframes_for_uhq(bool uhq, int bframes);

/* Frames queued before the first bitstream is locked. Lookahead needs the
 * whole ring (its depth is bounded by this delay). Without lookahead NVENC
 * only has to hold one mini-GOP (frameIntervalP frames) plus slack, so a
 * full ring of delay only adds latency (#6572). */
int nvenc_output_delay(unsigned int buf_count, int frame_interval_p, bool lookahead);

/* HDR mastering display primaries in 0.00002 units, one named primary per
 * field. NVENC's MASTERING_DISPLAY_INFO has named r/g/b fields and orders
 * them in the SEI/OBU itself, so each field takes its own primary (#7393). */
struct nvenc_chroma_point {
	uint16_t x;
	uint16_t y;
};

struct nvenc_mastering_primaries {
	struct nvenc_chroma_point red;
	struct nvenc_chroma_point green;
	struct nvenc_chroma_point blue;
	struct nvenc_chroma_point white;
};

/* P3-D65 with a D65 white point, the values every OBS HDR encoder writes. */
struct nvenc_mastering_primaries nvenc_mastering_primaries_p3d65(void);

#ifdef __cplusplus
}
#endif
