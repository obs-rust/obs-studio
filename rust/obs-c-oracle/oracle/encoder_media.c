/* The production adapter of the Rust owner of the outputs that an encoder is bound to
 * (libobs/obs-encoder-media-fields.c.h, #7706), compiled here once for every test
 * binary, and a test encoder that C fills and reads. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdlib.h>

struct obs_encoder *oracle_encoder_media_owner_new(void *media, void *original_video);
void oracle_encoder_media_owner_read(const struct obs_encoder *encoder, void **pointers);
void oracle_encoder_media_owner_delete(struct obs_encoder *encoder);

struct obs_encoder *oracle_encoder_media_owner_new(void *media, void *original_video)
{
	struct obs_encoder *encoder = calloc(1, sizeof(*encoder));
	if (!encoder)
		abort();
	encoder->media = media;
	encoder->original_video = original_video;
	return encoder;
}

/* The two pointers are media and original_video. */
void oracle_encoder_media_owner_read(const struct obs_encoder *encoder, void **pointers)
{
	pointers[0] = encoder->media;
	pointers[1] = encoder->original_video;
}

void oracle_encoder_media_owner_delete(struct obs_encoder *encoder)
{
	free(encoder);
}

#include "encoder_media_fields.inc"
