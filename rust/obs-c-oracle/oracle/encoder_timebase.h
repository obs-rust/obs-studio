#pragma once

/* Answers for an encoder that is not a struct obs_encoder, or watches the call:
 * true when it filled *timebase. */
typedef bool (*oracle_encoder_timebase_hook)(obs_encoder_t *encoder, struct obs_encoder_timebase *timebase);
/* Installs the hook of this thread; NULL removes it. */
void oracle_encoder_timebase_set_hook(oracle_encoder_timebase_hook hook);
