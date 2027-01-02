/* The original plugins/linux-pipewire/pipewire-audio-nodes.h before the Rust
 * port of the device list (#7694), verbatim: the Tier 3 reference for
 * obs_linux_pipewire::audio_settings. */

/******************************************************************************
    Copyright (C) 2026 by the obs-rust contributors

    This program is free software: you can redistribute it and/or modify
    it under the terms of the GNU General Public License as published by
    the Free Software Foundation, either version 3 of the License, or
    (at your option) any later version.

    This program is distributed in the hope that it will be useful,
    but WITHOUT ANY WARRANTY; without even the implied warranty of
    MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
    GNU General Public License for more details.

    You should have received a copy of the GNU General Public License
    along with this program.  If not, see <http://www.gnu.org/licenses/>.
******************************************************************************/

#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdlib.h>
#include <string.h>

/* Host-neutral, PipeWire-header-free node filtering and label-formatting helpers
 * for pipewire_audio_capture and pipewire_audio_output (#6433). */

struct pw_audio_node_entry {
	char *id;
	char *label;
};

struct pw_audio_node_list {
	struct pw_audio_node_entry *items;
	size_t count;
	size_t capacity;
};

static inline bool pw_audio_node_matches_direction(const char *media_class, bool for_output)
{
	if (!media_class || !*media_class) {
		return false;
	}
	if (strncmp(media_class, "Audio/Duplex", 12) == 0) {
		return true;
	}
	if (for_output) {
		return strncmp(media_class, "Audio/Sink", 10) == 0;
	}
	return strncmp(media_class, "Audio/Source", 12) == 0;
}

static inline const char *pw_audio_node_pick_label(const char *description, const char *nick, const char *name)
{
	if (description && *description) {
		return description;
	}
	if (nick && *nick) {
		return nick;
	}
	return (name && *name) ? name : "Default";
}

static inline char *pw_audio_node_strdup(const char *s)
{
	if (!s) {
		return NULL;
	}
	size_t len = strlen(s);
	char *copy = (char *)malloc(len + 1);
	if (copy) {
		memcpy(copy, s, len + 1);
	}
	return copy;
}

static inline bool pw_audio_node_list_push_raw(struct pw_audio_node_list *list, const char *id, const char *label)
{
	if (!list || !id || !*id) {
		return false;
	}
	for (size_t i = 0; i < list->count; ++i) {
		if (strcmp(list->items[i].id, id) == 0) {
			return false;
		}
	}
	if (list->count == list->capacity) {
		size_t new_cap = list->capacity ? list->capacity * 2 : 16;
		struct pw_audio_node_entry *grown =
			(struct pw_audio_node_entry *)realloc(list->items, new_cap * sizeof(*grown));
		if (!grown) {
			return false;
		}
		list->items = grown;
		list->capacity = new_cap;
	}
	char *id_copy = pw_audio_node_strdup(id);
	char *label_copy = pw_audio_node_strdup(label ? label : id);
	if (!id_copy || !label_copy) {
		free(id_copy);
		free(label_copy);
		return false;
	}
	list->items[list->count].id = id_copy;
	list->items[list->count].label = label_copy;
	list->count++;
	return true;
}

static inline void pw_audio_node_list_init(struct pw_audio_node_list *list)
{
	if (!list) {
		return;
	}
	list->items = NULL;
	list->count = 0;
	list->capacity = 0;
	pw_audio_node_list_push_raw(list, "default", "Default");
}

static inline bool pw_audio_node_list_add(struct pw_audio_node_list *list, const char *node_name,
					  const char *node_description, const char *node_nick, const char *media_class,
					  bool for_output)
{
	if (!list || !node_name || !*node_name) {
		return false;
	}
	if (!pw_audio_node_matches_direction(media_class, for_output)) {
		return false;
	}
	const char *label = pw_audio_node_pick_label(node_description, node_nick, node_name);
	return pw_audio_node_list_push_raw(list, node_name, label);
}

static inline void pw_audio_node_list_free(struct pw_audio_node_list *list)
{
	if (!list) {
		return;
	}
	for (size_t i = 0; i < list->count; ++i) {
		free(list->items[i].id);
		free(list->items[i].label);
	}
	free(list->items);
	list->items = NULL;
	list->count = 0;
	list->capacity = 0;
}
