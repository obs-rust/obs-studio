/* pipewire-audio.c.h
 *
 * Copyright (C) 2026 by the obs-rust contributors
 *
 * This program is free software: you can redistribute it and/or modify
 * it under the terms of the GNU General Public License as published by
 * the Free Software Foundation, either version 2 of the License, or
 * (at your option) any later version.
 *
 * This program is distributed in the hope that it will be useful,
 * but WITHOUT ANY WARRANTY; without even the implied warranty of
 * MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
 * GNU General Public License for more details.
 *
 * You should have received a copy of the GNU General Public License
 * along with this program.  If not, see <http://www.gnu.org/licenses/>.
 *
 * SPDX-License-Identifier: GPL-2.0-or-later
 */

/* The update callbacks of the original plugins/linux-pipewire/pipewire-audio.c.h
 * before the port of the settings they take (#7694), without the plugin PCH.
 * The wrapper declares the struct fields, the stream calls and the settings
 * getters they use. */

static void pw_capture_update(void *vptr, obs_data_t *settings)
{
	struct pw_audio_capture *cap = vptr;
	if (!cap) {
		return;
	}

	pw_capture_stop_stream(cap);

	bfree(cap->device_id);
	const char *dev = obs_data_get_string(settings, "device_id");
	cap->device_id = bstrdup(dev ? dev : "default");

	int64_t ch = obs_data_get_int(settings, "channels");
	if (ch < 1) {
		ch = 1;
	}
	if (ch > MAX_AUDIO_CHANNELS) {
		ch = MAX_AUDIO_CHANNELS;
	}
	cap->channels = (uint32_t)ch;
	cap->quantum = pw_audio_clamp_quantum(obs_data_get_int(settings, "quantum"));

	pw_capture_start_stream(cap);
}

static void pw_output_update(void *vptr, obs_data_t *settings)
{
	struct pw_audio_output *out = vptr;
	if (!out) {
		return;
	}

	bfree(out->target_object);
	const char *dev = obs_data_get_string(settings, "device_id");
	out->target_object = bstrdup(dev ? dev : "default");

	int64_t ch = obs_data_get_int(settings, "channels");
	if (ch < 1) {
		ch = 1;
	}
	if (ch > MAX_AUDIO_CHANNELS) {
		ch = MAX_AUDIO_CHANNELS;
	}
	out->channels = (uint32_t)ch;
	out->quantum = pw_audio_clamp_quantum(obs_data_get_int(settings, "quantum"));
	out->use_monitoring = obs_data_get_bool(settings, "use_monitoring");
	int64_t mix = obs_data_get_int(settings, "mix_idx");
	if (mix < 0 || mix >= MAX_AUDIO_MIXES) {
		mix = 0;
	}
	out->mix_idx = (size_t)mix;
}
