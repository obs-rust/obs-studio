#include "libobs/build/libobs-ported-image-wic-checks.pch.h"

bool gs_image_host_fallback_refuses(const char *file, size_t len)
{
	return len <= 4 && astrcmpi(file + len - 4, ".jxr") != 0;
}

enum gs_image_wic_kind gs_image_wic_kind(bool scrgb, bool pq10)
{
	if (scrgb || pq10)
		return pq10 ? GS_IMAGE_WIC_PQ10 : GS_IMAGE_WIC_COPY;

	return GS_IMAGE_WIC_UNSUPPORTED;
}

bool gs_image_wic_sizes(uint32_t width, uint32_t height, uint32_t *size, uint32_t *intermediate_size)
{
	const uint64_t texels = (uint64_t)width * height;
	if (!texels || texels > UINT32_MAX / 8)
		return false;

	*size = (uint32_t)(texels * 8);
	*intermediate_size = (uint32_t)(texels * 4);
	return true;
}
