/* The original cursor block of plugins/linux-pipewire/pipewire.c.h
 * (legacy/linux-pipewire-cursor.h), run on a cursor meta a test builds.
 *
 * This is built where PipeWire's headers are not installed, so it declares
 * the SPA structs and the buffer lookups the block uses, as
 * spa/buffer/buffer.h and spa/buffer/meta.h define them. They are
 * PipeWire's ABI and do not change. The texture calls are stand-ins that
 * record what the block uploads. */
#include <assert.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include "obs.h"

/* spa/utils/defs.h */
#define SPA_PTROFF(ptr_, offset_, type_) ((type_ *)((uintptr_t)(ptr_) + (ptrdiff_t)(offset_)))
#define SPA_MEMBER(b, o, t) SPA_PTROFF(b, o, t)

struct spa_point {
	int32_t x;
	int32_t y;
};

struct spa_rectangle {
	uint32_t width;
	uint32_t height;
};

/* spa/buffer/meta.h */
enum { SPA_META_Cursor = 5 };

struct spa_meta {
	uint32_t type;
	uint32_t size;
	void *data;
};

struct spa_meta_bitmap {
	uint32_t format;
	struct spa_rectangle size;
	int32_t stride;
	uint32_t offset;
};

struct spa_meta_cursor {
	uint32_t id;
	uint32_t flags;
	struct spa_point position;
	struct spa_point hotspot;
	uint32_t bitmap_offset;
};

static inline bool spa_meta_cursor_is_valid(const struct spa_meta_cursor *m)
{
	return m->id != 0;
}

/* spa/buffer/buffer.h */
struct spa_buffer {
	uint32_t n_metas;
	uint32_t n_datas;
	struct spa_meta *metas;
	void *datas;
};

static inline struct spa_meta *spa_buffer_find_meta(const struct spa_buffer *b, uint32_t type)
{
	uint32_t i;

	for (i = 0; i < b->n_metas; i++)
		if (b->metas[i].type == type)
			return &b->metas[i];

	return NULL;
}

static inline void *spa_buffer_find_meta_data(const struct spa_buffer *b, uint32_t type, size_t size)
{
	struct spa_meta *m;
	if ((m = spa_buffer_find_meta(b, type)) && m->size >= size)
		return m->data;
	return NULL;
}

/* spa/param/video/raw.h */
enum {
	SPA_VIDEO_FORMAT_RGBx = 7,
	SPA_VIDEO_FORMAT_BGRx = 8,
	SPA_VIDEO_FORMAT_RGBA = 11,
	SPA_VIDEO_FORMAT_BGRA = 12,
	SPA_VIDEO_FORMAT_YUY2 = 4,
};

/* formats.h and the 32-bit RGB rows and one YUV row of formats.c.h. */
struct obs_pw_video_format {
	uint32_t spa_format;
	enum gs_color_format gs_format;
	bool swap_red_blue;
	uint32_t bpp;
};

static const struct obs_pw_video_format oracle_pw_cursor_formats[] = {
	{SPA_VIDEO_FORMAT_BGRA, GS_BGRA, false, 4},    {SPA_VIDEO_FORMAT_RGBA, GS_RGBA, false, 4},
	{SPA_VIDEO_FORMAT_BGRx, GS_BGRX, false, 4},    {SPA_VIDEO_FORMAT_RGBx, GS_BGRX, true, 4},
	{SPA_VIDEO_FORMAT_YUY2, GS_UNKNOWN, false, 2},
};

static bool oracle_pw_cursor_format(uint32_t spa_format, struct obs_pw_video_format *out)
{
	for (size_t i = 0; i < sizeof(oracle_pw_cursor_formats) / sizeof(oracle_pw_cursor_formats[0]); i++) {
		if (oracle_pw_cursor_formats[i].spa_format == spa_format) {
			*out = oracle_pw_cursor_formats[i];
			return true;
		}
	}
	return false;
}

/* The fields of pipewire.c.h's stream that the block reads and writes. */
typedef struct {
	struct {
		bool visible;
		bool valid;
		int x, y;
		int hotspot_x, hotspot_y;
		uint32_t width, height;
		gs_texture_t *texture;
	} cursor;
} obs_pipewire_stream;

/* What the block did. `data_offset` is where the uploaded pixels start,
 * from the start of the meta. */
struct oracle_pw_cursor_out {
	bool valid;
	bool cleared;
	bool created;
	bool swapped;
	uint32_t format;
	uint32_t width;
	uint32_t height;
	uint32_t data_offset;
	int32_t hotspot_x;
	int32_t hotspot_y;
	int32_t x;
	int32_t y;
};

static struct oracle_pw_cursor_out *oracle_pw_cursor_out;
static const uint8_t *oracle_pw_cursor_meta;
/* Any address stands for a texture; nothing reads it. */
static char oracle_pw_cursor_texture;

static void oracle_pw_cursor_destroy(gs_texture_t *texture)
{
	(void)texture;
	oracle_pw_cursor_out->cleared = true;
}

static gs_texture_t *oracle_pw_cursor_create(uint32_t width, uint32_t height, enum gs_color_format format,
					     uint32_t levels, const uint8_t **data, uint32_t flags)
{
	(void)levels;
	(void)flags;
	oracle_pw_cursor_out->created = true;
	oracle_pw_cursor_out->format = (uint32_t)format;
	oracle_pw_cursor_out->width = width;
	oracle_pw_cursor_out->height = height;
	oracle_pw_cursor_out->data_offset = (uint32_t)(data[0] - oracle_pw_cursor_meta);
	return (gs_texture_t *)&oracle_pw_cursor_texture;
}

static void oracle_pw_cursor_swap(gs_texture_t *texture)
{
	(void)texture;
	oracle_pw_cursor_out->swapped = true;
}

#define g_clear_pointer(pp, destroy)       \
	do {                               \
		if (*(pp)) {               \
			destroy(*(pp));    \
			*(pp) = NULL;      \
		}                          \
	} while (0)
#define gs_texture_destroy oracle_pw_cursor_destroy
#define gs_texture_create oracle_pw_cursor_create
#define swap_texture_red_blue oracle_pw_cursor_swap
#define obs_pw_video_format_from_spa_format oracle_pw_cursor_format

/* SPA_PTROFF adds a ptrdiff_t to a uintptr_t, as PipeWire's own macro does.
 * The oracle builds with -Wsign-conversion and the plugin does not. */
#if defined(__clang__) || defined(__GNUC__)
#pragma GCC diagnostic push
#pragma GCC diagnostic ignored "-Wsign-conversion"
#endif

#include "../legacy/linux-pipewire-cursor.h"

#if defined(__clang__) || defined(__GNUC__)
#pragma GCC diagnostic pop
#endif

/* Runs the block on a buffer whose one meta is the `size` bytes at `meta`,
 * for a stream that shows the cursor (`visible`) and already has one. */
void oracle_pipewire_cursor(const uint8_t *meta, uint32_t size, bool visible, struct oracle_pw_cursor_out *out);
void oracle_pipewire_cursor(const uint8_t *meta, uint32_t size, bool visible, struct oracle_pw_cursor_out *out)
{
	struct spa_meta metas[1] = {{SPA_META_Cursor, size, (void *)(uintptr_t)meta}};
	struct spa_buffer buffer = {1, 0, metas, NULL};
	obs_pipewire_stream stream = {0};

	stream.cursor.visible = visible;
	stream.cursor.texture = (gs_texture_t *)&oracle_pw_cursor_texture;
	stream.cursor.x = stream.cursor.y = -7;
	stream.cursor.hotspot_x = stream.cursor.hotspot_y = -7;

	*out = (struct oracle_pw_cursor_out){0};
	oracle_pw_cursor_out = out;
	oracle_pw_cursor_meta = meta;
	read_cursor(&stream, &buffer);
	out->valid = stream.cursor.valid;
	out->hotspot_x = stream.cursor.hotspot_x;
	out->hotspot_y = stream.cursor.hotspot_y;
	out->x = stream.cursor.x;
	out->y = stream.cursor.y;
	oracle_pw_cursor_out = NULL;
	oracle_pw_cursor_meta = NULL;
}
