#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust start_raw_video() / stop_raw_video(): the
 * mix's raw_active count, raised or lowered atomically as the original did.
 * The mix layout stays in C; Rust decides when the count moves. */
void obs_raw_video_raw_active_inc(struct obs_core_video_mix *mix);
void obs_raw_video_raw_active_inc(struct obs_core_video_mix *mix)
{
	os_atomic_inc_long(&mix->raw_active);
}

void obs_raw_video_raw_active_dec(struct obs_core_video_mix *mix);
void obs_raw_video_raw_active_dec(struct obs_core_video_mix *mix)
{
	os_atomic_dec_long(&mix->raw_active);
}
