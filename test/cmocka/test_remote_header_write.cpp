/* The header callback GetRemoteFile() gives curl for signed downloads
 * (header_write in utility/RemoteTextThread.cpp) strips a trailing "\n" and
 * then a trailing "\r" with std::string::back(), without checking that the
 * line is not empty. Two lines reach back() on an empty string, which is
 * undefined behaviour: a zero-length chunk, and a bare "\n" (the blank line
 * that ends the headers of a server answering with LF-only line ends), which
 * the first strip empties before the second check. Standard libraries with
 * their assertions on (_GLIBCXX_ASSERTIONS, which this test sets, and which
 * distribution builds commonly use) abort the process there. Upstream
 * obsproject/obs-studio PR 14366 reports the same.
 *
 * The test includes the real utility/RemoteTextThread.cpp and feeds its
 * header callback those lines directly. QtCore only; no network. */

// The C++ and Qt headers go first: cmocka.h defines macros (fail, ...) that
// clash with them.
#include "frontend/utility/RemoteTextThread.cpp.hpp"

#include <string>
#include <vector>

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
// The Windows cmocka.h has no extern "C" guard of its own.
extern "C" {
#include <cmocka.h>
}

namespace {
OBSApp app;
}

OBSApp *App()
{
	return &app;
}

static size_t feed(const char *line, size_t len, vector<string> &list)
{
	string chunk(line, len);
	return header_write(chunk.data(), 1, len, list);
}

static void strips_crlf_and_lf(void **state)
{
	UNUSED_PARAMETER(state);

	vector<string> list;
	assert_int_equal(feed("X-Signature: abc\r\n", 18, list), 18);
	assert_int_equal(feed("Content-Length: 3\n", 18, list), 18);
	assert_int_equal(feed("\r\n", 2, list), 2);

	assert_int_equal(list.size(), 3);
	assert_string_equal(list[0].c_str(), "X-Signature: abc");
	assert_string_equal(list[1].c_str(), "Content-Length: 3");
	assert_true(list[2].empty());
}

static void bare_lf_line_is_kept_empty(void **state)
{
	UNUSED_PARAMETER(state);

	vector<string> list;
	assert_int_equal(feed("\n", 1, list), 1);

	assert_int_equal(list.size(), 1);
	assert_true(list[0].empty());
}

static void zero_length_chunk_is_kept_empty(void **state)
{
	UNUSED_PARAMETER(state);

	vector<string> list;
	char none = 0;
	assert_int_equal(header_write(&none, 1, 0, list), 0);

	assert_int_equal(list.size(), 1);
	assert_true(list[0].empty());
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(strips_crlf_and_lf),
		cmocka_unit_test(bare_lf_line_is_kept_empty),
		cmocka_unit_test(zero_length_chunk_is_kept_empty),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
