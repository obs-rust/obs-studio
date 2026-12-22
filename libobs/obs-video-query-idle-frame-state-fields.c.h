#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust obs_video_query_idle_frame_state(). The core
 * data's valid flag, the display list and its displays_mutex, and the draw
 * and rendered callback lists and their draw_callbacks_mutex stay in C; Rust
 * decides when each is locked or read, in the original's order. As in the
 * original, the display list and each display's enabled flag (through
 * obs_display_enabled()) are read only under displays_mutex, and the callback
 * counts only under draw_callbacks_mutex. */
bool obs_video_query_idle_frame_state_valid(void);
bool obs_video_query_idle_frame_state_valid(void)
{
	return obs->data.valid;
}

void obs_video_query_idle_frame_state_displays_lock(void);
void obs_video_query_idle_frame_state_displays_lock(void)
{
	pthread_mutex_lock(&obs->data.displays_mutex);
}

void obs_video_query_idle_frame_state_displays_unlock(void);
void obs_video_query_idle_frame_state_displays_unlock(void)
{
	pthread_mutex_unlock(&obs->data.displays_mutex);
}

struct obs_display *obs_video_query_idle_frame_state_first_display(void);
struct obs_display *obs_video_query_idle_frame_state_first_display(void)
{
	return obs->data.first_display;
}

struct obs_display *obs_video_query_idle_frame_state_next_display(const struct obs_display *display);
struct obs_display *obs_video_query_idle_frame_state_next_display(const struct obs_display *display)
{
	return display->next;
}

bool obs_video_query_idle_frame_state_display_enabled(struct obs_display *display);
bool obs_video_query_idle_frame_state_display_enabled(struct obs_display *display)
{
	return obs_display_enabled(display);
}

void obs_video_query_idle_frame_state_callbacks_lock(void);
void obs_video_query_idle_frame_state_callbacks_lock(void)
{
	pthread_mutex_lock(&obs->data.draw_callbacks_mutex);
}

void obs_video_query_idle_frame_state_callbacks_unlock(void);
void obs_video_query_idle_frame_state_callbacks_unlock(void)
{
	pthread_mutex_unlock(&obs->data.draw_callbacks_mutex);
}

size_t obs_video_query_idle_frame_state_draw_callbacks(void);
size_t obs_video_query_idle_frame_state_draw_callbacks(void)
{
	return obs->data.draw_callbacks.num;
}

size_t obs_video_query_idle_frame_state_rendered_callbacks(void);
size_t obs_video_query_idle_frame_state_rendered_callbacks(void)
{
	return obs->data.rendered_callbacks.num;
}
