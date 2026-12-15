#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust obs_output_output_caption_text2() (#6910):
 * the NULL check with its diagnostic, active(), the text log, the caption
 * track slots, their mutexes, and the queue's nodes. Rust decides which run
 * and in which order. Hidden in libobs: not EXPORT.
 *
 * The nodes stay C allocations (bzalloc), since add_caption() and
 * destroy_caption_track() free them with bfree(), and their layout (a
 * flexible text array) stays here. */

static inline bool active(const struct obs_output *output);

bool obs_output_caption_text2_valid(const struct obs_output *output);
bool obs_output_caption_text2_valid(const struct obs_output *output)
{
	return obs_output_valid(output, "obs_output_output_caption_text2");
}

bool obs_output_caption_text2_active(const struct obs_output *output);
bool obs_output_caption_text2_active(const struct obs_output *output)
{
	return active(output);
}

void obs_output_caption_text2_log(const char *text);
void obs_output_caption_text2_log(const char *text)
{
	blog(LOG_DEBUG, "Caption text: %s", text);
}

struct caption_track_data *obs_output_caption_text2_track(struct obs_output *output, size_t idx);
struct caption_track_data *obs_output_caption_text2_track(struct obs_output *output, size_t idx)
{
	return output->caption_tracks[idx];
}

void obs_output_caption_text2_lock(struct caption_track_data *ctrack);
void obs_output_caption_text2_lock(struct caption_track_data *ctrack)
{
	pthread_mutex_lock(&ctrack->caption_mutex);
}

void obs_output_caption_text2_unlock(struct caption_track_data *ctrack);
void obs_output_caption_text2_unlock(struct caption_track_data *ctrack)
{
	pthread_mutex_unlock(&ctrack->caption_mutex);
}

struct caption_text *obs_output_caption_text2_new_node(const char *text, size_t bytes, double display_duration);
struct caption_text *obs_output_caption_text2_new_node(const char *text, size_t bytes, double display_duration)
{
	struct caption_text *next = bzalloc(sizeof(*next) + bytes + 1);
	memcpy(next->text, text, bytes);
	next->display_duration = display_duration;
	return next;
}

struct caption_text *obs_output_caption_text2_head(const struct caption_track_data *ctrack);
struct caption_text *obs_output_caption_text2_head(const struct caption_track_data *ctrack)
{
	return ctrack->caption_head;
}

struct caption_text *obs_output_caption_text2_tail(const struct caption_track_data *ctrack);
struct caption_text *obs_output_caption_text2_tail(const struct caption_track_data *ctrack)
{
	return ctrack->caption_tail;
}

void obs_output_caption_text2_set_head(struct caption_track_data *ctrack, struct caption_text *node);
void obs_output_caption_text2_set_head(struct caption_track_data *ctrack, struct caption_text *node)
{
	ctrack->caption_head = node;
}

void obs_output_caption_text2_link(struct caption_text *tail, struct caption_text *node);
void obs_output_caption_text2_link(struct caption_text *tail, struct caption_text *node)
{
	tail->next = node;
}

void obs_output_caption_text2_set_tail(struct caption_track_data *ctrack, struct caption_text *node);
void obs_output_caption_text2_set_tail(struct caption_track_data *ctrack, struct caption_text *node)
{
	ctrack->caption_tail = node;
}
