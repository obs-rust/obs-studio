/******************************************************************************
    Copyright (C) 2023 by Lain Bailey <lain@obsproject.com>

    This program is free software: you can redistribute it and/or modify
    it under the terms of the GNU General Public License as published by
    the Free Software Foundation, either version 2 of the License, or
    (at your option) any later version.

    This program is distributed in the hope that it will be useful,
    but WITHOUT ANY WARRANTY; without even the implied warranty of
    MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
    GNU General Public License for more details.

    You should have received a copy of the GNU General Public License
    along with this program.  If not, see <http://www.gnu.org/licenses/>.
******************************************************************************/

#pragma once

#include <callback/calldata.h>
#include <util/threading.h>
#include <util/bmem.h>
#include <util/darray.h>
#include "obs-scripting-internal.h"

extern pthread_mutex_t detach_mutex;
extern struct script_callback *detached_callbacks;

struct script_callback {
	struct script_callback *next;
	struct script_callback **p_prev_next;

	void (*on_remove)(void *p_cb);
	obs_script_t *script;
	calldata_t extra;

	volatile bool removed;
};

static inline bool script_callback_removed(struct script_callback *cb)
{
	return os_atomic_load_bool(&cb->removed);
}

static inline void *add_script_callback(struct script_callback **first, obs_script_t *script, size_t extra_size)
{
	struct script_callback *cb = bzalloc(sizeof(*cb) + extra_size);
	cb->script = script;

	struct script_callback *next = *first;
	cb->next = next;
	cb->p_prev_next = first;
	if (next)
		next->p_prev_next = &cb->next;
	*first = cb;

	return cb;
}

static inline void remove_script_callback(struct script_callback *cb)
{
	os_atomic_set_bool(&cb->removed, true);

	struct script_callback *next = cb->next;
	if (next)
		next->p_prev_next = cb->p_prev_next;
	*cb->p_prev_next = cb->next;

	pthread_mutex_lock(&detach_mutex);
	next = detached_callbacks;
	cb->next = next;
	if (next)
		next->p_prev_next = &cb->next;
	cb->p_prev_next = &detached_callbacks;
	detached_callbacks = cb;
	pthread_mutex_unlock(&detach_mutex);

	if (cb->on_remove)
		cb->on_remove(cb);
}

/* #7947: a script's signal callback is connected with a reference on its
 * signal handler (signal_handler_connect_ref()), so the handler stays valid
 * until the callback is disconnected, also after its source is destroyed. The
 * disconnect runs on the deferred-call thread when the callback is removed, or
 * at obs_scripting_unload() when the deferred call did not run. Only those two
 * places, and the connect before them, touch `connected`. Python connects
 * without the GIL, so the callback can be removed before the connect is done:
 * the connect then posts the disconnect itself, after it set `connected`
 * (finish_registration(), #7946).
 *
 * libobs takes the reference only when the handler has the signal, and says
 * so only in its log. So only a callback that libobs has called (`called`) is
 * known to hold one and is disconnected. Any other may sit on a handler that
 * is already gone: obs_scripting_unload() leaves it allocated and connected.
 *
 * A removed callback that libobs still calls returns without
 * signal_handler_remove_current(): that would give the reference back while
 * the deferred disconnect still uses the handler. */
struct script_signal_link {
	bool connected;
	volatile bool called;
};

static inline void script_signal_called(struct script_signal_link *link)
{
	if (!os_atomic_load_bool(&link->called))
		os_atomic_set_bool(&link->called, true);
}

static inline bool script_signal_holds_ref(struct script_signal_link *link)
{
	return link->connected && os_atomic_load_bool(&link->called);
}

/* #7947: takes a detached callback that libobs may still call off the list
 * that obs_scripting_unload() frees, and leaves it allocated. */
static inline void keep_detached_script_callback(struct script_callback *cb)
{
	pthread_mutex_lock(&detach_mutex);
	struct script_callback *next = cb->next;
	if (next)
		next->p_prev_next = cb->p_prev_next;
	*cb->p_prev_next = next;
	cb->next = NULL;
	cb->p_prev_next = &cb->next;
	pthread_mutex_unlock(&detach_mutex);
}

static inline void just_free_script_callback(struct script_callback *cb)
{
	calldata_free(&cb->extra);
	bfree(cb);
}

static inline void free_script_callback(struct script_callback *cb)
{
	pthread_mutex_lock(&detach_mutex);
	struct script_callback *next = cb->next;
	if (next)
		next->p_prev_next = cb->p_prev_next;
	*cb->p_prev_next = cb->next;
	pthread_mutex_unlock(&detach_mutex);

	just_free_script_callback(cb);
}

/* #7947: a removed callback leaves libobs' lists only when libobs calls it
 * next, and obs_scripting_unload() frees it. So before that, each language
 * takes its detached callbacks out of libobs with `remove`, which also waits
 * for a call in progress. The pointers are copied first because `remove`
 * waits for libobs' lock, which a running callback holds while it may detach
 * another one. `remove` only compares them. */
static inline void remove_detached_script_callbacks(void (*remove)(struct script_callback *cb))
{
	DARRAY(struct script_callback *) cbs;
	da_init(cbs);

	pthread_mutex_lock(&detach_mutex);
	for (struct script_callback *cur = detached_callbacks; cur; cur = cur->next)
		da_push_back(cbs, &cur);
	pthread_mutex_unlock(&detach_mutex);

	for (size_t i = 0; i < cbs.num; i++)
		remove(cbs.array[i]);
	da_free(cbs);
}
