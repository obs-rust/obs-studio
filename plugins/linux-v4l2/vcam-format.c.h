/*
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

#include "plugins/linux-v4l2/build/linux-v4l2-nix.pch.h"

bool vcam_format_negotiate(uint32_t requested_width, uint32_t requested_height,
			   const struct v4l2_pix_format *negotiated, struct vcam_format *out)
{
	(void)requested_width;
	(void)requested_height;

	out->pixelformat = negotiated->pixelformat;
	out->width = negotiated->width;
	out->height = negotiated->height;

	/* OBS scales its output to the size the device kept. NV12 is OBS's own
	 * canvas format, so libobs hands it over without a CPU conversion
	 * (#6565); it needs even sizes for its half-size chroma plane. */
	if (negotiated->pixelformat == V4L2_PIX_FMT_NV12) {
		if ((negotiated->width & 1) || (negotiated->height & 1))
			return false;
		out->frame_size = negotiated->width * negotiated->height * 3 / 2;
		return true;
	}
	if (negotiated->pixelformat != V4L2_PIX_FMT_YUYV)
		return false;
	out->frame_size = negotiated->width * negotiated->height * 2;
	return true;
}
