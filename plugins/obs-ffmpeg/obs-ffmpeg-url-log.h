/* Output URLs as the log may print them (#6932).
 *
 * Users upload their logs to get help, and an SRT, RIST or custom FFmpeg
 * output URL can carry the stream's secrets: `?passphrase=`/`streamid=` in
 * the query, `user:password@` in the authority, a stream key in the path. The
 * log keeps the scheme, host and port, which is what a failure needs, and
 * replaces the rest with "[redacted]". A string without "://" is a local file
 * path and is printed as is. No FFmpeg or libobs dependency, so a C test
 * builds it on its own. */

#pragma once

#include <stddef.h>

#ifdef __cplusplus
extern "C" {
#endif

/* Writes url's printable form into out, at most size bytes and always
 * NUL-terminated when size > 0, and returns out. A NULL url prints as
 * "(null)". */
const char *obs_ffmpeg_url_for_log(char *out, size_t size, const char *url);

/* Large enough for any server URL the settings accept. */
#define OBS_FFMPEG_URL_LOG_SIZE 1024

#ifdef __cplusplus
}
#endif
