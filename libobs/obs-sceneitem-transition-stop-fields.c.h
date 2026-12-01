#include "libobs/build/libobs.pch.h"

/* The libobs calls of obs_sceneitem_transition_stop(), the "transition_stop"
 * handler obs_sceneitem_do_transition() connects. The Rust handler runs them
 * in the original's order: the calldata's "source", its removal from the
 * parent's active children, its signal handler and, when there is one, the
 * disconnect of the handler itself, which names obs_sceneitem_transition_stop
 * as the original does: the Rust export in hybrid libobs, the original in the
 * C reference. */
void obs_sceneitem_transition_stop(void *data, calldata_t *calldata);
obs_source_t *obs_sceneitem_transition_stop_source(calldata_t *calldata);
void obs_sceneitem_transition_stop_remove(obs_source_t *parent, obs_source_t *transition);
signal_handler_t *obs_sceneitem_transition_stop_handler(obs_source_t *transition);
void obs_sceneitem_transition_stop_disconnect(signal_handler_t *sh, obs_source_t *parent);

/* calldata_get_ptr() leaves its output alone without a "source" pointer; the
 * original's local is then uninitialized, here it stays NULL. */
obs_source_t *obs_sceneitem_transition_stop_source(calldata_t *calldata)
{
	obs_source_t *transition = NULL;
	calldata_get_ptr(calldata, "source", &transition);
	return transition;
}

void obs_sceneitem_transition_stop_remove(obs_source_t *parent, obs_source_t *transition)
{
	obs_source_remove_active_child(parent, transition);
}

signal_handler_t *obs_sceneitem_transition_stop_handler(obs_source_t *transition)
{
	return obs_source_get_signal_handler(transition);
}

void obs_sceneitem_transition_stop_disconnect(signal_handler_t *sh, obs_source_t *parent)
{
	signal_handler_disconnect(sh, "transition_stop", obs_sceneitem_transition_stop, parent);
}
