#include "plugins/obs-ffmpeg/ffmpeg-mux/build/ffmpeg-mux-protocol-c-reference.pch.h"

/* The C backend's pipe reads: what the helper did before the Rust port
 * (#7693). Headers are not checked, and one cut off part way is a normal end. */

static size_t safe_read(obs_mux_read_t read_fn, void *opaque, void *vdata, size_t size)
{
	uint8_t *data = vdata;
	size_t total = size;

	while (size > 0) {
		size_t in_size = read_fn(opaque, data, size);
		if (in_size == 0)
			return 0;

		size -= in_size;
		data += in_size;
	}

	return total;
}

int obs_mux_read_header(obs_mux_read_t read_fn, void *opaque, uint32_t tracks, struct ffm_packet_info *info)
{
	(void)tracks;
	return obs_mux_read_packet(read_fn, opaque, info);
}

int obs_mux_read_packet(obs_mux_read_t read_fn, void *opaque, struct ffm_packet_info *info)
{
	return safe_read(read_fn, opaque, info, sizeof(*info)) == sizeof(*info) ? OBS_MUX_READ_OK : OBS_MUX_READ_END;
}

bool obs_mux_read_payload(obs_mux_read_t read_fn, void *opaque, void *data, size_t capacity, uint32_t size)
{
	(void)capacity;
	return safe_read(read_fn, opaque, data, size) == size;
}
