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

#pragma once

#include <stdbool.h>
#include <stddef.h>

/* Choosing the device a VAAPI encoder opens, kept free of libva and FFmpeg
 * calls so it can be tested on its own. */

/* Returns true if the device at path can be opened and encodes the codec. */
typedef bool (*vaapi_device_usable_cb)(const char *path, void *param);

/**
 * The device to open for the vaapi_device setting configured.
 *
 * A profile can name a device that is gone or unusable here: one copied
 * from another machine, or left over from a GPU or driver change. Then the
 * first usable candidate is used instead. If nothing is usable, configured
 * is returned so the encoder fails as it did before.
 */
const char *vaapi_select_device(const char *configured, const char *const *candidates, size_t num_candidates,
				vaapi_device_usable_cb usable, void *param);

/**
 * Resolve an explicit secondary render node (/dev/dri/renderD*) for cross-GPU
 * offload (#6979 / #6894). When `offload_device` is non-empty, returns it only
 * if usable (returning NULL rather than silently redirecting back to GPU A).
 * When `offload_device` is empty, delegates to `vaapi_select_device`.
 */
const char *vaapi_select_offload_device(const char *configured, const char *offload_device,
					const char *const *candidates, size_t num_candidates,
					vaapi_device_usable_cb usable, void *param);

/**
 * Parse a Linux PCI bus address (e.g. "0000:01:00.0", "pci:0000:01:00.0",
 * or "pci-0000:01:00.0-render") into a canonical lowercase BDF string.
 */
bool vaapi_parse_pci_address(const char *input, char *normalized, size_t normalized_len);

/* Optional fallback that maps a normalized PCI BDF (e.g. "0000:01:00.0") to
 * a DRM render node path (e.g. "/dev/dri/renderD128") when /dev/dri/by-path
 * is unavailable. */
typedef bool (*vaapi_pci_to_render_node_cb)(const char *pci_bdf, char *buf, size_t buf_len, void *param);

/**
 * Resolve an explicit secondary GPU offload identifier to a usable DRM render
 * node path (#7464). Accepts absolute paths (/dev/dri/...), bare render node
 * names (renderD129), and Linux PCI bus addresses (0000:01:00.0,
 * pci:0000:01:00.0, pci-0000:01:00.0-render), preferring
 * /dev/dri/by-path/pci-<bdf>-render with an optional sysfs fallback.
 * Never silently falls back to GPU A when an explicit offload target is set
 * but unusable.
 */
const char *vaapi_resolve_offload_device(const char *configured, const char *offload_device,
					 const char *const *candidates, size_t num_candidates,
					 vaapi_device_usable_cb usable, vaapi_pci_to_render_node_cb pci_fallback,
					 void *param, char *resolved_buf, size_t resolved_buf_len);
