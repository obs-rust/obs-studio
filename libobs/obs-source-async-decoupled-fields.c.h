#include "libobs/build/libobs.pch.h"

void obs_source_async_decoupled_store(obs_source_t *source, bool value)
{
	source->async_decoupled = value;
}
