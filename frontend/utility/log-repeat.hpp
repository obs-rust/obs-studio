#pragma once

#include <cstdlib>
#include <cstring>

/* The repeat detection behind obs-main's log handler (too_many_repeated_entries),
 * kept free of Qt, files and locks so it can be unit tested (#6370). The caller
 * holds its lock around Check. */

struct LogRepeatFilter {
	static constexpr int max_repeated_lines = 30;
	static constexpr int max_char_variation = 255 * 3;

	const char *last_msg_ptr = nullptr;
	int last_char_sum = 0;
	size_t last_len = 0;
	int rep_count = 0;

	static int SumChars(const char *str)
	{
		int val = 0;
		for (; *str != 0; str++) {
			val += *str;
		}
		return val;
	}

	/* Returns true when the line should be dropped. When a run of dropped
	 * lines ends, *repeated is set to how many lines were dropped (the
	 * caller logs "repeated for N more lines"); otherwise it is set to 0. */
	bool Check(const char *msg, const char *output_str, int *repeated)
	{
		int new_sum = SumChars(output_str);
		size_t new_len = strlen(output_str);

		*repeated = 0;

		if (last_msg_ptr == msg) {
			int diff = std::abs(new_sum - last_char_sum);
			if (diff < max_char_variation) {
				return (rep_count++ >= max_repeated_lines);
			}
		} else if (last_len == new_len && last_char_sum == new_sum) {
			/* The same text through another format string (upstream
			 * fc2bce5e9): a string built at run time, or the same
			 * message from two modules. */
			return (rep_count++ >= max_repeated_lines);
		}

		if (rep_count > max_repeated_lines) {
			*repeated = rep_count - max_repeated_lines;
		}

		last_msg_ptr = msg;
		last_char_sum = new_sum;
		last_len = new_len;
		rep_count = 0;

		return false;
	}
};
