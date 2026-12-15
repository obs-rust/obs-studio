#include "libobs/build/libobs.pch.h"

/* obs_source_filter_set_index(), the filter move behind obs-websocket's
 * SetSourceFilterIndex helper and the filters dialog's drag, with its
 * set_filter_index() step. Moved verbatim out of obs-source.c.h (#5605);
 * obs_source_filter_set_index() is declared in obs.h with EXPORT. The
 * lookup, the move, the retarget and the signal are in the obs-source crate
 * (obs-source::filter_set_order::set_index), over the field adapters of
 * obs-source-filter-set-index-fields.c.h. reorder_filter_targets() is
 * obs-source-reorder-filter-targets.c.h's (#6021). */

static bool set_filter_index(obs_source_t *source, obs_source_t *filter, size_t index)
{
	size_t idx = da_find(source->filters, &filter, 0);
	if (idx == DARRAY_INVALID)
		return false;
	/* da_move_item() would read and write past the list (#6511). */
	if (index >= source->filters.num)
		return false;

	da_move_item(source->filters, idx, index);
	reorder_filter_targets(source);

	return true;
}

void obs_source_filter_set_index(obs_source_t *source, obs_source_t *filter, size_t index)
{
	bool success;

	if (!obs_source_valid(source, "obs_source_filter_set_index"))
		return;
	if (!obs_ptr_valid(filter, "obs_source_filter_set_index"))
		return;

	pthread_mutex_lock(&source->filter_mutex);
	success = set_filter_index(source, filter, index);
	pthread_mutex_unlock(&source->filter_mutex);

	if (success)
		obs_source_dosignal(source, NULL, "reorder_filters");
}
