/* The original sample loops of the obs-filters noise suppression
 * (legacy/obs-filters-noise-suppress.h) on one caller-owned channel. */
#include <stddef.h>
#include <stdint.h>
#include <sys/types.h>
#ifdef _MSC_VER
#include <BaseTsd.h>
typedef SSIZE_T ssize_t;
#endif
#include "../legacy/obs-filters-noise-suppress.h"

void oracle_noise_suppress_to_i16(float *src, int16_t *dst, size_t frames);
void oracle_noise_suppress_to_i16(float *src, int16_t *dst, size_t frames)
{
	struct noise_suppress_data ng = {.frames = frames,
					 .channels = 1,
					 .copy_buffers = {src},
					 .spx_segment_buffers = {dst}};
	speexdsp_convert_to_16bit(&ng);
}

void oracle_noise_suppress_from_i16(int16_t *src, float *dst, size_t frames);
void oracle_noise_suppress_from_i16(int16_t *src, float *dst, size_t frames)
{
	struct noise_suppress_data ng = {.frames = frames,
					 .channels = 1,
					 .copy_buffers = {dst},
					 .spx_segment_buffers = {src}};
	speexdsp_convert_to_32bit(&ng);
}

/* `dst` has RNNOISE_FRAME_SIZE floats. */
void oracle_noise_suppress_rnnoise_input(float *src, uint32_t src_frames, float *dst, int resampled);
void oracle_noise_suppress_rnnoise_input(float *src, uint32_t src_frames, float *dst, int resampled)
{
	struct noise_suppress_data ng = {.frames = src_frames,
					 .channels = 1,
					 .copy_buffers = {src},
					 .rnn_segment_buffers = {dst}};
	if (resampled)
		rnnoise_input_resampled(&ng, &src, src_frames);
	else
		rnnoise_input(&ng);
}

void oracle_noise_suppress_rnnoise_output(float *src, uint32_t src_frames, float *dst, size_t frames, int resampled);
void oracle_noise_suppress_rnnoise_output(float *src, uint32_t src_frames, float *dst, size_t frames, int resampled)
{
	struct noise_suppress_data ng = {.frames = frames,
					 .channels = 1,
					 .copy_buffers = {dst},
					 .rnn_segment_buffers = {src}};
	if (resampled)
		rnnoise_output_resampled(&ng, &src, src_frames);
	else
		rnnoise_output(&ng);
}
