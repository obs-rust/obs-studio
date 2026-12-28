/* The sample loops of plugins/obs-filters/noise-suppress-filter.c.h before
 * their port (#7696), each in a function of its own: they stood between the
 * calls to Speex, RNNoise and the resampler. The struct has only the fields
 * the loops use. */

#define NOISE_SUPPRESS_CHANNELS 8
#define RNNOISE_FRAME_SIZE 480

struct noise_suppress_data {
	size_t frames;
	size_t channels;
	float *copy_buffers[NOISE_SUPPRESS_CHANNELS];
	int16_t *spx_segment_buffers[NOISE_SUPPRESS_CHANNELS];
	float *rnn_segment_buffers[NOISE_SUPPRESS_CHANNELS];
};

typedef int16_t spx_int16_t;

static const float c_32_to_16 = (float)INT16_MAX;
static const float c_16_to_32 = ((float)INT16_MAX + 1.0f);

static void speexdsp_convert_to_16bit(struct noise_suppress_data *ng)
{
	for (size_t i = 0; i < ng->channels; i++) {
		for (size_t j = 0; j < ng->frames; j++) {
			float s = ng->copy_buffers[i][j];
			if (s > 1.0f) {
				s = 1.0f;
			} else if (s < -1.0f) {
				s = -1.0f;
			}
			ng->spx_segment_buffers[i][j] = (spx_int16_t)(s * c_32_to_16);
		}
	}
}

static void speexdsp_convert_to_32bit(struct noise_suppress_data *ng)
{
	for (size_t i = 0; i < ng->channels; i++) {
		for (size_t j = 0; j < ng->frames; j++) {
			ng->copy_buffers[i][j] = (float)ng->spx_segment_buffers[i][j] / c_16_to_32;
		}
	}
}

static void rnnoise_input_resampled(struct noise_suppress_data *ng, float **output, uint32_t out_frames)
{
	for (size_t i = 0; i < ng->channels; i++) {
		for (ssize_t j = 0, k = (ssize_t)out_frames - RNNOISE_FRAME_SIZE; j < RNNOISE_FRAME_SIZE; ++j, ++k) {
			if (k >= 0) {
				ng->rnn_segment_buffers[i][j] = output[i][k] * 32768.0f;
			} else {
				ng->rnn_segment_buffers[i][j] = 0;
			}
		}
	}
}

static void rnnoise_input(struct noise_suppress_data *ng)
{
	for (size_t i = 0; i < ng->channels; i++) {
		for (size_t j = 0; j < RNNOISE_FRAME_SIZE; ++j) {
			ng->rnn_segment_buffers[i][j] = ng->copy_buffers[i][j] * 32768.0f;
		}
	}
}

static void rnnoise_output_resampled(struct noise_suppress_data *ng, float **output, uint32_t out_frames)
{
	for (size_t i = 0; i < ng->channels; i++) {
		for (ssize_t j = 0, k = (ssize_t)out_frames - (ssize_t)ng->frames; j < (ssize_t)ng->frames; ++j, ++k) {
			if (k >= 0) {
				ng->copy_buffers[i][j] = output[i][k] / 32768.0f;
			} else {
				ng->copy_buffers[i][j] = 0;
			}
		}
	}
}

static void rnnoise_output(struct noise_suppress_data *ng)
{
	for (size_t i = 0; i < ng->channels; i++) {
		for (size_t j = 0; j < RNNOISE_FRAME_SIZE; ++j) {
			ng->copy_buffers[i][j] = ng->rnn_segment_buffers[i][j] / 32768.0f;
		}
	}
}
