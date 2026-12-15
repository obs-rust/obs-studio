#include "plugins/obs-ffmpeg/build/obs-ffmpeg-url-log.pch.h"

#define OBS_FFMPEG_URL_REDACTED "[redacted]"

struct url_log_writer {
	char *out;
	size_t size;
	size_t len;
};

/* Appends up to n bytes of text, keeping the buffer NUL-terminated. */
static void url_log_append(struct url_log_writer *w, const char *text, size_t n)
{
	if (!w->size || w->len >= w->size - 1)
		return;
	size_t room = w->size - 1 - w->len;
	if (n > room)
		n = room;
	memcpy(w->out + w->len, text, n);
	w->len += n;
	w->out[w->len] = '\0';
}

static void url_log_puts(struct url_log_writer *w, const char *text)
{
	url_log_append(w, text, strlen(text));
}

const char *obs_ffmpeg_url_for_log(char *out, size_t size, const char *url)
{
	struct url_log_writer w = {out, size, 0};
	if (size)
		out[0] = '\0';

	if (!url) {
		url_log_puts(&w, "(null)");
		return out;
	}

	const char *scheme_end = strstr(url, "://");
	if (!scheme_end) {
		/* A local file path: nothing in it is a credential. */
		url_log_puts(&w, url);
		return out;
	}

	const char *authority = scheme_end + 3;
	const char *tail = authority + strcspn(authority, "/?#");

	url_log_append(&w, url, (size_t)(authority - url));

	/* Credentials end at the authority's last "@": a password may hold one,
	 * a host never does. */
	const char *host = authority;
	for (const char *p = authority; p < tail; p++) {
		if (*p == '@')
			host = p + 1;
	}
	if (host != authority) {
		url_log_puts(&w, OBS_FFMPEG_URL_REDACTED);
		url_log_append(&w, "@", 1);
	}
	url_log_append(&w, host, (size_t)(tail - host));

	/* The path, query or fragment: keep the character that starts it, so the
	 * reader sees which one there was. A lone "/" carries nothing. */
	if (*tail && strcmp(tail, "/") != 0) {
		url_log_append(&w, tail, 1);
		url_log_puts(&w, OBS_FFMPEG_URL_REDACTED);
	} else {
		url_log_puts(&w, tail);
	}
	return out;
}

#undef OBS_FFMPEG_URL_REDACTED
