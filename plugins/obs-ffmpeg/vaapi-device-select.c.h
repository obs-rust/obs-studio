/*
Copyright (C) 2026 by Ryan Doupe

This program is free software: you can redistribute it and/or modify
it under the terms of the GNU General Public License as published by
the Free Software Foundation, either version 2 of the License, or
(at your option) any later version.

This program is distributed in the hope that it will be useful,
but WITHOUT ANY WARRANTY; without even the implied warranty of
MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
GNU General Public License for more details.

You should have received a copy of the GNU General Public License
along with this program.  If not, see <http://www.gnu.org/licenses/>.
*/

#include "plugins/obs-ffmpeg/build/obs-ffmpeg-vaapi-device-select.pch.h"

static inline bool is_set(const char *path)
{
	return path && *path;
}

const char *vaapi_select_device(const char *configured, const char *const *candidates, size_t num_candidates,
				vaapi_device_usable_cb usable, void *param)
{
	if (is_set(configured) && usable(configured, param))
		return configured;

	for (size_t i = 0; i < num_candidates; i++) {
		const char *candidate = candidates[i];

		if (!is_set(candidate))
			continue;
		if (is_set(configured) && strcmp(candidate, configured) == 0)
			continue;
		if (usable(candidate, param))
			return candidate;
	}

	return configured;
}

const char *vaapi_select_offload_device(const char *configured, const char *offload_device,
					const char *const *candidates, size_t num_candidates,
					vaapi_device_usable_cb usable, void *param)
{
	if (is_set(offload_device)) {
		return usable(offload_device, param) ? offload_device : NULL;
	}

	return vaapi_select_device(configured, candidates, num_candidates, usable, param);
}

static inline bool is_ascii_hex(char c)
{
	return (c >= '0' && c <= '9') || (c >= 'a' && c <= 'f') || (c >= 'A' && c <= 'F');
}

static inline bool is_ascii_digit(char c)
{
	return c >= '0' && c <= '9';
}

static inline char to_ascii_lower(char c)
{
	return (c >= 'A' && c <= 'Z') ? (char)(c + ('a' - 'A')) : c;
}

static bool has_prefix_ci(const char *s, size_t len, const char *prefix, size_t prefix_len)
{
	if (len < prefix_len) {
		return false;
	}
	for (size_t i = 0; i < prefix_len; i++) {
		if (to_ascii_lower(s[i]) != to_ascii_lower(prefix[i])) {
			return false;
		}
	}
	return true;
}

static bool has_suffix_ci(const char *s, size_t len, const char *suffix, size_t suffix_len)
{
	if (len < suffix_len) {
		return false;
	}
	const char *tail = s + (len - suffix_len);
	for (size_t i = 0; i < suffix_len; i++) {
		if (to_ascii_lower(tail[i]) != to_ascii_lower(suffix[i])) {
			return false;
		}
	}
	return true;
}

static bool is_bare_render_node_name(const char *s)
{
	static const char prefix[] = "renderD";
	const size_t prefix_len = sizeof(prefix) - 1;
	if (!is_set(s) || strncmp(s, prefix, prefix_len) != 0) {
		return false;
	}
	const char *digits = s + prefix_len;
	if (!*digits) {
		return false;
	}
	for (const char *p = digits; *p; p++) {
		if (!is_ascii_digit(*p)) {
			return false;
		}
	}
	return true;
}

static bool format_joined(char *buf, size_t buf_len, const char *prefix, const char *mid, const char *suffix)
{
	if (!buf || buf_len == 0) {
		return false;
	}
	const size_t p_len = strlen(prefix);
	const size_t m_len = strlen(mid);
	const size_t s_len = strlen(suffix);
	if (p_len + m_len + s_len + 1 > buf_len) {
		return false;
	}
	memcpy(buf, prefix, p_len);
	memcpy(buf + p_len, mid, m_len);
	memcpy(buf + p_len + m_len, suffix, s_len);
	buf[p_len + m_len + s_len] = '\0';
	return true;
}

static bool is_valid_pci_bdf(const char *s, size_t len)
{
	/* <domain>:<bus>:<device>.<function> where domain is 4..8 hex digits
	 * (Intel VMD uses 5-digit domains such as 10000), bus and device are
	 * 2 hex digits each, and function is 0..7. */
	size_t colon1 = 0;
	while (colon1 < len && is_ascii_hex(s[colon1])) {
		colon1++;
	}
	if (colon1 < 4 || colon1 > 8 || colon1 >= len || s[colon1] != ':') {
		return false;
	}
	if (len != colon1 + 8) {
		return false;
	}
	const char *rest = s + colon1 + 1;
	return is_ascii_hex(rest[0]) && is_ascii_hex(rest[1]) && rest[2] == ':' && is_ascii_hex(rest[3]) &&
	       is_ascii_hex(rest[4]) && rest[5] == '.' && rest[6] >= '0' && rest[6] <= '7';
}

bool vaapi_parse_pci_address(const char *input, char *normalized, size_t normalized_len)
{
	if (!is_set(input) || !normalized || normalized_len == 0) {
		return false;
	}

	const char *start = input;
	size_t len = strlen(input);

	if (has_prefix_ci(start, len, "pci:", 4)) {
		start += 4;
		len -= 4;
	} else if (has_prefix_ci(start, len, "pci-", 4) && has_suffix_ci(start, len, "-render", 7) && len > 11) {
		start += 4;
		len -= 11;
	}

	if (!is_valid_pci_bdf(start, len) || len + 1 > normalized_len) {
		return false;
	}

	for (size_t i = 0; i < len; i++) {
		normalized[i] = to_ascii_lower(start[i]);
	}
	normalized[len] = '\0';
	return true;
}

const char *vaapi_resolve_offload_device(const char *configured, const char *offload_device,
					 const char *const *candidates, size_t num_candidates,
					 vaapi_device_usable_cb usable, vaapi_pci_to_render_node_cb pci_fallback,
					 void *param, char *resolved_buf, size_t resolved_buf_len)
{
	if (!is_set(offload_device)) {
		return vaapi_select_device(configured, candidates, num_candidates, usable, param);
	}

	if (offload_device[0] == '/') {
		return usable(offload_device, param) ? offload_device : NULL;
	}

	if (is_bare_render_node_name(offload_device)) {
		if (!format_joined(resolved_buf, resolved_buf_len, "/dev/dri/", offload_device, "")) {
			return NULL;
		}
		return usable(resolved_buf, param) ? resolved_buf : NULL;
	}

	char bdf[32];
	if (vaapi_parse_pci_address(offload_device, bdf, sizeof(bdf))) {
		if (format_joined(resolved_buf, resolved_buf_len, "/dev/dri/by-path/pci-", bdf, "-render") &&
		    usable(resolved_buf, param)) {
			return resolved_buf;
		}
		if (pci_fallback && resolved_buf && resolved_buf_len > 0) {
			resolved_buf[0] = '\0';
			if (pci_fallback(bdf, resolved_buf, resolved_buf_len, param) && is_set(resolved_buf) &&
			    usable(resolved_buf, param)) {
				return resolved_buf;
			}
		}
		return NULL;
	}

	return usable(offload_device, param) ? offload_device : NULL;
}
