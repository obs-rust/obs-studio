#pragma once

#include "frontend/utility/window-activation.hpp"

namespace window_activation_tests {
static void token_is_reserved_until_activation(void **)
{
	WindowActivationToken token;
	token.Store("sni-token");
	assert_true(token.Take() == "sni-token");
	assert_true(token.Take().isEmpty());
}

static void latest_nonempty_token_wins(void **)
{
	WindowActivationToken token;
	token.Store("launch-token");
	token.Store("sni-token");
	token.Store({});
	assert_true(token.Take() == "sni-token");
	token.Store("handoff-token");
	assert_true(token.Take() == "handoff-token");
	assert_true(token.Take().isEmpty());
}

static void log_reports_presence_without_disclosing_token(void **)
{
	WindowActivationToken token;
	token.Store("secret-token");
	assert_string_equal(WindowActivationToken::LogLine(!token.Take().isEmpty()),
			    "Wayland window activation: token supplied=yes");
	assert_string_equal(WindowActivationToken::LogLine(!token.Take().isEmpty()),
			    "Wayland window activation: token supplied=no");
}

inline int run()
{
	const CMUnitTest tests[] = {
		cmocka_unit_test(token_is_reserved_until_activation),
		cmocka_unit_test(latest_nonempty_token_wins),
		cmocka_unit_test(log_reports_presence_without_disclosing_token),
	};
	return cmocka_run_group_tests_name("window_activation", tests, nullptr, nullptr);
}
} // namespace window_activation_tests
