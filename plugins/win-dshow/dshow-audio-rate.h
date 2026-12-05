/*
 * This program is free software; you can redistribute it and/or modify
 * it under the terms of the GNU General Public License as published by
 * the Free Software Foundation; either version 2 of the License, or
 * (at your option) any later version.
 *
 * This program is distributed in the hope that it will be useful,
 * but WITHOUT ANY WARRANTY; without even the implied warranty of
 * MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
 * GNU General Public License for more details.
 *
 * You should have received a copy of the GNU General Public License
 * along with this program.  If not, see <http://www.gnu.org/licenses/>.
 */

#pragma once

/* The DirectShow audio sample rate to request for OBS's current audio output
 * rate (win-dshow.cpp.hpp, DShowInput::UpdateAudioConfig,
 * obs-rust/obs-studio#6178, upstream obsproject/obs-studio#13867).
 *
 * libdshowcapture treats AudioConfig::sampleRate 0 as "use the device
 * default", which made a 44.1 kHz capture device feed 48 kHz OBS at the wrong
 * rate. OBS therefore has to ask for its own rate explicitly; this helper is
 * the plain-C seam the cmocka test drives on every host. It has no Windows
 * headers, and 0 (OBS has no audio output rate) stays 0 so the device keeps
 * its former default. */

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

static inline int dshow_audio_sample_rate(uint32_t obs_sample_rate)
{
	return obs_sample_rate == 0 ? 0 : (int)obs_sample_rate;
}

#ifdef __cplusplus
}
#endif
