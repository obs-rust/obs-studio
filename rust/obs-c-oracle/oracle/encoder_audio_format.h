#pragma once

/* Answers for an encoder that is not a struct obs_encoder, or watches the call:
 * true when it filled *format. */
typedef bool (*oracle_encoder_audio_format_hook)(obs_encoder_t *encoder, struct obs_encoder_audio_format *format);
/* Installs the hook of this thread; NULL removes it. */
void oracle_encoder_audio_format_set_hook(oracle_encoder_audio_format_hook hook);
