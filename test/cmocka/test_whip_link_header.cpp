// The C++ headers go first: cmocka.h defines macros (fail, ...) that clash
// with libc++/libstdc++, and without <stdint.h> first it typedefs a 32-bit
// uintptr_t that breaks libc++ on macOS.
#include "whip-link-header.h"

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
extern "C" {
#include <cmocka.h>
}

/*
 * The ICE server a WHIP output takes from one Link header of the server's
 * answer (obs-rust/obs-studio#6139, upstream obsproject/obs-studio#14283).
 */

static void test_stun_url(void **state)
{
	(void)state;
	std::string val = "<stun:stun.example.net>; rel=\"ice-server\"";
	whip_link_ice_server server = whip_parse_link_header(val);

	assert_string_equal(server.url.c_str(), "stun:stun.example.net");
	assert_true(server.username.empty());
	assert_true(server.password.empty());
}

static void test_turn_url_and_credentials(void **state)
{
	(void)state;
	std::string val = "<turn:turn.example.net?transport=udp>; rel=\"ice-server\"; username=\"user\"; "
			  "credential=\"myPassword\"; credential-type=\"password\"";
	whip_link_ice_server server = whip_parse_link_header(val);

	assert_string_equal(server.url.c_str(), "turn:turn.example.net?transport=udp");
	assert_string_equal(server.username.c_str(), "user");
	assert_string_equal(server.password.c_str(), "myPassword");
	/* The caller logs what is left of val on failure: the last token only. */
	assert_string_equal(val.c_str(), " credential-type=\"password\"");
}

/* TURN over TLS (RFC 7065): the URL from the upstream report's server. */
static void test_turns_url_and_credentials(void **state)
{
	(void)state;
	std::string val = "<turns:turn.example.net:443?transport=tcp>; rel=\"ice-server\"; username=\"user\"; "
			  "credential=\"myPassword\"; credential-type=\"password\"";
	whip_link_ice_server server = whip_parse_link_header(val);

	assert_string_equal(server.url.c_str(), "turns:turn.example.net:443?transport=tcp");
	assert_string_equal(server.username.c_str(), "user");
	assert_string_equal(server.password.c_str(), "myPassword");
}

/* Any other scheme is still not an ICE server URL. */
static void test_other_scheme_has_no_url(void **state)
{
	(void)state;
	std::string val = "<https://example.net/resource>; rel=\"ice-server\"";
	whip_link_ice_server server = whip_parse_link_header(val);

	assert_true(server.url.empty());
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(test_stun_url),
		cmocka_unit_test(test_turn_url_and_credentials),
		cmocka_unit_test(test_turns_url_and_credentials),
		cmocka_unit_test(test_other_scheme_has_no_url),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
