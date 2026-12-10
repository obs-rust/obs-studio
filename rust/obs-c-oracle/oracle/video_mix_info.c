/* Original make_video_info() / set_video_matrix() (#6449), renamed
 * oracle_make_video_info / oracle_set_video_matrix, and the real-named
 * color_matrix adapter of obs-video-mix-info-fields.c.h (under cargo test the
 * only definition of its name). The math they call (format_is_yuv,
 * video_format_get_parameters_for_format, matrix4_inv, matrix4_identity) is
 * the one libobs links, unchanged. The Tier 3 probe runs the original and the
 * Rust shims on two fixture mixes filled with 0x5a, and on the same
 * video_output_info / obs_video_info inputs, then compares every field, the
 * 16 floats bit for bit and the untouched rest of each mix.
 *
 * Excluded: a colorspace outside enum video_colorspace (the original then
 * inverts an uninitialized matrix). No intentional differences. */
/* The MSVC UCRT headers define snprintf and friends inline in every object
 * that includes them, which lets a COFF link pull this member into an
 * unrelated test; keep them declarations only. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stddef.h>
#include <stdint.h>
#include <string.h>

void oracle_make_video_info(struct video_output_info *vi, struct obs_video_info *ovi);
void oracle_set_video_matrix(struct obs_core_video_mix *video, struct video_output_info *info);

#define make_video_info oracle_make_video_info
#define set_video_matrix oracle_set_video_matrix
#include "libobs/obs-video-mix-info.c.h"
#undef set_video_matrix
#undef make_video_info

#include "video_mix_info_fields.inc"

#define VMI_MIXES 2

static struct obs_core_video_mix vmi_mixes[VMI_MIXES];

/* Fills both fixture mixes with 0x5a. */
void oracle_vmi_reset(void);
void oracle_vmi_reset(void)
{
	memset(vmi_mixes, 0x5a, sizeof(vmi_mixes));
}

/* Fixture mix `index`. */
struct obs_core_video_mix *oracle_vmi_mix(size_t index);
struct obs_core_video_mix *oracle_vmi_mix(size_t index)
{
	return index < VMI_MIXES ? &vmi_mixes[index] : NULL;
}

/* Copies fixture mix `index`'s color_matrix out. */
void oracle_vmi_matrix(size_t index, float *out);
void oracle_vmi_matrix(size_t index, float *out)
{
	if (index < VMI_MIXES)
		memcpy(out, vmi_mixes[index].color_matrix, sizeof(vmi_mixes[index].color_matrix));
}

/* Whether every byte of fixture mix `index` besides color_matrix is 0x5a. */
bool oracle_vmi_untouched(size_t index);
bool oracle_vmi_untouched(size_t index)
{
	if (index >= VMI_MIXES)
		return false;
	const unsigned char *bytes = (const unsigned char *)&vmi_mixes[index];
	const size_t at = offsetof(struct obs_core_video_mix, color_matrix);
	for (size_t b = 0; b < sizeof(vmi_mixes[index]); b++) {
		if (b >= at && b < at + sizeof(vmi_mixes[index].color_matrix))
			continue;
		if (bytes[b] != 0x5a)
			return false;
	}
	return true;
}

/* The C layout the Rust mirrors must match: the size of struct
 * video_output_info then its 9 field offsets, and the size of struct
 * obs_video_info then its 13. Returns the count of values. */
size_t oracle_vmi_layout(size_t *out, size_t max);
size_t oracle_vmi_layout(size_t *out, size_t max)
{
	const size_t values[] = {
		sizeof(struct video_output_info),
		offsetof(struct video_output_info, name),
		offsetof(struct video_output_info, format),
		offsetof(struct video_output_info, fps_num),
		offsetof(struct video_output_info, fps_den),
		offsetof(struct video_output_info, width),
		offsetof(struct video_output_info, height),
		offsetof(struct video_output_info, cache_size),
		offsetof(struct video_output_info, colorspace),
		offsetof(struct video_output_info, range),
		sizeof(struct obs_video_info),
		offsetof(struct obs_video_info, graphics_module),
		offsetof(struct obs_video_info, fps_num),
		offsetof(struct obs_video_info, fps_den),
		offsetof(struct obs_video_info, base_width),
		offsetof(struct obs_video_info, base_height),
		offsetof(struct obs_video_info, output_width),
		offsetof(struct obs_video_info, output_height),
		offsetof(struct obs_video_info, output_format),
		offsetof(struct obs_video_info, adapter),
		offsetof(struct obs_video_info, gpu_conversion),
		offsetof(struct obs_video_info, colorspace),
		offsetof(struct obs_video_info, range),
		offsetof(struct obs_video_info, scale_type),
	};
	const size_t n = sizeof(values) / sizeof(values[0]);
	for (size_t i = 0; i < n && i < max; i++)
		out[i] = values[i];
	return n;
}
