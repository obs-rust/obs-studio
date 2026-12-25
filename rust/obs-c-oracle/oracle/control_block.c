/* Tier 3 (#7689): the real private layouts that the one Rust control block
 * stands for. */
#include <stddef.h>
#include "obs-internal.h"

/* sizeof and _Alignof of struct obs_weak_ref, then its two offsets. */
void oracle_control_block_counts_layout(size_t *layout);
void oracle_control_block_counts_layout(size_t *layout)
{
	layout[0] = sizeof(struct obs_weak_ref);
	layout[1] = _Alignof(struct obs_weak_ref);
	layout[2] = offsetof(struct obs_weak_ref, refs);
	layout[3] = offsetof(struct obs_weak_ref, weak_refs);
}

#define BLOCK(row, type, object)                             \
	do {                                                 \
		layouts[row][0] = sizeof(struct type);       \
		layouts[row][1] = _Alignof(struct type);     \
		layouts[row][2] = offsetof(struct type, ref); \
		layouts[row][3] = offsetof(struct type, object); \
	} while (0)

/* The six blocks: size, alignment, the counts' and the object's offsets. */
void oracle_control_block_layouts(size_t (*layouts)[4]);
void oracle_control_block_layouts(size_t (*layouts)[4])
{
	BLOCK(0, obs_weak_object, object);
	BLOCK(1, obs_weak_source, source);
	BLOCK(2, obs_weak_output, output);
	BLOCK(3, obs_weak_encoder, encoder);
	BLOCK(4, obs_weak_service, service);
	BLOCK(5, obs_weak_canvas, canvas);
}

/* Where each object keeps its context: an object pointer must be a context
 * pointer. */
void oracle_control_block_context_offsets(size_t *offsets);
void oracle_control_block_context_offsets(size_t *offsets)
{
	offsets[0] = offsetof(struct obs_source, context);
	offsets[1] = offsetof(struct obs_output, context);
	offsets[2] = offsetof(struct obs_encoder, context);
	offsets[3] = offsetof(struct obs_service, context);
	offsets[4] = offsetof(struct obs_canvas, context);
}
