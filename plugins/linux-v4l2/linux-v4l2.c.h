/*
Copyright (C) 2014 by Leonhard Oelke <leonhard@in-verted.de>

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

OBS_DECLARE_MODULE()
OBS_MODULE_USE_DEFAULT_LOCALE("linux-v4l2", "en-US")
MODULE_EXPORT const char *obs_module_description(void)
{
	return "Video4Linux2(V4L2) sources/virtual camera";
}

extern struct obs_source_info v4l2_input;
extern struct obs_output_info virtualcam_info;
extern bool loopback_module_available(void);
extern const char *(*virtualcam_text)(const char *key);

bool obs_module_load(void)
{
	obs_register_source(&v4l2_input);

	if (loopback_module_available()) {
		virtualcam_text = obs_module_text;
		obs_register_output(&virtualcam_info);
	} else {
		blog(LOG_WARNING, "v4l2loopback not installed, virtual camera not registered");
	}

	return true;
}
