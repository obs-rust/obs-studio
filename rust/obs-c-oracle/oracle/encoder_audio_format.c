/* The production adapter of the Rust owner of an audio encoder's format
 * (libobs/obs-encoder-audio-format-fields.c.h, #7706), compiled here once for
 * every test binary, and a test encoder that C fills and reads. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdlib.h>
#include "encoder_audio_format.h"

struct oracle_audio_format {
	size_t samplerate;
	size_t planes;
	size_t blocksize;
	size_t framesize;
	size_t framesize_bytes;
};

struct obs_encoder *oracle_encoder_audio_format_new(const struct oracle_audio_format *format);
void oracle_encoder_audio_format_read(const struct obs_encoder *encoder, struct oracle_audio_format *format);
void oracle_encoder_audio_format_delete(struct obs_encoder *encoder);

struct obs_encoder *oracle_encoder_audio_format_new(const struct oracle_audio_format *format)
{
	struct obs_encoder *encoder = calloc(1, sizeof(*encoder));
	if (!encoder)
		abort();
	encoder->samplerate = (uint32_t)format->samplerate;
	encoder->planes = format->planes;
	encoder->blocksize = format->blocksize;
	encoder->framesize = format->framesize;
	encoder->framesize_bytes = format->framesize_bytes;
	return encoder;
}

void oracle_encoder_audio_format_read(const struct obs_encoder *encoder, struct oracle_audio_format *format)
{
	format->samplerate = encoder->samplerate;
	format->planes = encoder->planes;
	format->blocksize = encoder->blocksize;
	format->framesize = encoder->framesize;
	format->framesize_bytes = encoder->framesize_bytes;
}

void oracle_encoder_audio_format_delete(struct obs_encoder *encoder)
{
	free(encoder);
}

static _Thread_local oracle_encoder_audio_format_hook audio_format_hook;

void oracle_encoder_audio_format_set_hook(oracle_encoder_audio_format_hook hook)
{
	audio_format_hook = hook;
}

/* The adapter, renamed so that the hook comes first. */
#define obs_encoder_audio_format_of audio_format_adapter
struct obs_encoder_audio_format obs_encoder_audio_format_of(obs_encoder_t *encoder);
#include "encoder_audio_format_fields.inc"
#undef obs_encoder_audio_format_of

struct obs_encoder_audio_format obs_encoder_audio_format_of(obs_encoder_t *encoder)
{
	struct obs_encoder_audio_format format = {0};
	if (audio_format_hook && audio_format_hook(encoder, &format))
		return format;
	return audio_format_adapter(encoder);
}
