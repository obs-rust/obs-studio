#include "libobs/build/libobs.pch.h"

/* What the Rust owner of a pause record (obs-core, ffi/pause_record.rs, #7706)
 * needs from C: where an encoder's and an output's record and its times are, and
 * the record's mutex. They stay in the C structs, because the unchanged C tests
 * read and write them there. The mutex is locked here, not from Rust: on
 * Windows, C and Rust can link two pthread libraries with different mutex
 * types. */

struct pause_data *obs_pause_record_of_encoder(obs_encoder_t *encoder)
{
	return &encoder->pause;
}

struct pause_data *obs_pause_record_of_output(obs_output_t *output)
{
	return &output->pause;
}

struct obs_pause_times obs_pause_record_times(struct pause_data *pause)
{
	return (struct obs_pause_times){
		.last_video_ts = &pause->last_video_ts,
		.ts_start = &pause->ts_start,
		.ts_end = &pause->ts_end,
		.ts_offset = &pause->ts_offset,
	};
}

void obs_pause_record_lock(struct pause_data *pause)
{
	pthread_mutex_lock(&pause->mutex);
}

void obs_pause_record_unlock(struct pause_data *pause)
{
	pthread_mutex_unlock(&pause->mutex);
}
