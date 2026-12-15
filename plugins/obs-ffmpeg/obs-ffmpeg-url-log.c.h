#include "plugins/obs-ffmpeg/build/obs-ffmpeg-url-log.pch.h"

const char *obs_ffmpeg_url_for_log(char *out, size_t size, const char *url)
{
	if (size)
		snprintf(out, size, "%s", url ? url : "(null)");
	return out;
}
