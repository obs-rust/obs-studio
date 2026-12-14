#include <stdarg.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <setjmp.h>
#include <cmocka.h>

#include "obs-output-caption.h"

/* #6771: add_caption() passes an HEVC packet's data and size to
 * obs_output_caption_hevc_sei_header_sized(). A packet shorter than its
 * Annex B start code and 2 header bytes gives false, with the header left
 * alone, and nothing past the packet is read.
 *
 * The functions are hidden in libobs, so this test compiles the C source into
 * itself, as test_output_caption_steps does. Each packet is copied into a heap
 * buffer of exactly its size, so AddressSanitizer reports any read past it. A
 * 0-byte packet is NULL, as an encoder may hand one over. */

static bool header_of(const uint8_t *bytes, size_t size, uint8_t header[2])
{
	uint8_t *packet = NULL;
	if (size) {
		packet = malloc(size);
		assert_non_null(packet);
		memcpy(packet, bytes, size);
	}
	bool found = obs_output_caption_hevc_sei_header_sized(packet, size, header);
	free(packet);
	return found;
}

/* Every prefix of a packet: false and the header untouched until the start
 * code and both header bytes are there, then the SEI's header. */
static void check_prefixes(const uint8_t *bytes, size_t full, size_t needed, uint8_t first, uint8_t second)
{
	for (size_t size = 0; size <= full; size++) {
		uint8_t header[2] = {0xEE, 0xEE};
		bool found = header_of(bytes, size, header);
		print_message("size %zu: %s\n", size, found ? "true" : "false");
		if (size < needed) {
			assert_false(found);
			assert_int_equal(header[0], 0xEE);
			assert_int_equal(header[1], 0xEE);
		} else {
			assert_true(found);
			assert_int_equal(header[0], first);
			assert_int_equal(header[1], second);
		}
	}
}

/* 00 00 01, then the packet's header 40 01: needs 5 bytes. */
static void test_three_byte_start_code(void **state)
{
	(void)state;
	static const uint8_t packet[] = {0x00, 0x00, 0x01, 0x40, 0x01, 0xAA};
	check_prefixes(packet, sizeof(packet), 5, 0x50, 0x01);
}

/* 00 00 00 01, then 41 07: needs 6 bytes; the first byte's last bit stays. */
static void test_four_byte_start_code(void **state)
{
	(void)state;
	static const uint8_t packet[] = {0x00, 0x00, 0x00, 0x01, 0x41, 0x07, 0xAA};
	check_prefixes(packet, sizeof(packet), 6, 0x51, 0x07);
}

/* No start code: false at every size, from NULL and 0 up. */
static void test_no_start_code(void **state)
{
	(void)state;
	static const uint8_t packet[] = {0x00, 0x00, 0x02, 0x40, 0x01, 0xAA};
	check_prefixes(packet, sizeof(packet), sizeof(packet) + 1, 0, 0);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(test_three_byte_start_code),
		cmocka_unit_test(test_four_byte_start_code),
		cmocka_unit_test(test_no_start_code),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
