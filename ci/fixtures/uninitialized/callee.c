/* The kind of mp4_write_esds() in #7967: the callee does not set 'data' when it fails. Clang takes the call for an
 * assignment; GCC looks into the callee when it optimizes. */
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

struct encoder {
	uint8_t *data;
};

void put(const uint8_t *data);
void write_box(const struct encoder *encoder);

static bool get_extra_data(const struct encoder *encoder, uint8_t **data)
{
	if (!encoder->data)
		return false;
	*data = encoder->data;
	return true;
}

void write_box(const struct encoder *encoder)
{
	uint8_t *data;

	if (!get_extra_data(encoder, &data))
		put(NULL);
	put(data);
}
