/* Original query over the real private layout. */
#include <stddef.h>
#include <stdlib.h>
#include <string.h>
#define obs_weak_encoder_references_encoder oracle_obs_weak_encoder_references_encoder
#include "obs-weak-encoder-identity.c.h"
#undef obs_weak_encoder_references_encoder

struct weak_encoder_identity_fixture {
	struct obs_weak_encoder weak;
	struct obs_weak_encoder before;
	struct obs_encoder encoders[2];
};

void *oracle_weak_encoder_identity_new(unsigned stored);
void *oracle_weak_encoder_identity_new(unsigned stored)
{
	struct weak_encoder_identity_fixture *fixture = calloc(1, sizeof(*fixture));
	if (fixture) {
		fixture->weak.encoder = stored ? &fixture->encoders[stored - 1] : NULL;
		memcpy(&fixture->before, &fixture->weak, sizeof(fixture->weak));
	}
	return fixture;
}
void *oracle_weak_encoder_identity_target(void *handle, unsigned target);
void *oracle_weak_encoder_identity_target(void *handle, unsigned target)
{
	struct weak_encoder_identity_fixture *fixture = handle;
	return target ? &fixture->encoders[target - 1] : NULL;
}
bool oracle_weak_encoder_identity_unchanged(const void *handle);
bool oracle_weak_encoder_identity_unchanged(const void *handle)
{
	const struct weak_encoder_identity_fixture *fixture = handle;
	return memcmp(&fixture->weak, &fixture->before, sizeof(fixture->weak)) == 0;
}
void oracle_weak_encoder_identity_free(void *handle);
void oracle_weak_encoder_identity_free(void *handle)
{
	free(handle);
}
