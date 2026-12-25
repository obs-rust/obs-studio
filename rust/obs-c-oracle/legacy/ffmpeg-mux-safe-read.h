/* From plugins/obs-ffmpeg/ffmpeg-mux/ffmpeg-mux.c.h before the Rust pipe
 * protocol (#7693): how the helper read each fixed-size piece of a message.
 * Only braces were added, by this tree's clang-format. The wrapper supplies
 * the headers the build PCH would, and points fread(..., stdin) at memory. */

static size_t safe_read(void *vdata, size_t size)
{
	uint8_t *data = vdata;
	size_t total = size;

	while (size > 0) {
		size_t in_size = fread(data, 1, size, stdin);
		if (in_size == 0) {
			return 0;
		}

		size -= in_size;
		data += in_size;
	}

	return total;
}
