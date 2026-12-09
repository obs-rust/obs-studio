/******************************************************************************
    Copyright (C) 2023 by Lain Bailey <lain@obsproject.com>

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
******************************************************************************/

#include "libobs/build/libobs.pch.h"

extern obs_module_t *loadingModule;

/* The constants obs-module-load-rules.h copies. */
_Static_assert(OBS_MODULE_LOAD_RULES_SUCCESS == MODULE_SUCCESS, "MODULE_SUCCESS");
_Static_assert(OBS_MODULE_LOAD_RULES_ERROR == MODULE_ERROR, "MODULE_ERROR");
_Static_assert(OBS_MODULE_LOAD_RULES_FAILED_TO_OPEN == MODULE_FAILED_TO_OPEN, "MODULE_FAILED_TO_OPEN");
_Static_assert(OBS_MODULE_LOAD_RULES_MISSING_EXPORTS == MODULE_MISSING_EXPORTS, "MODULE_MISSING_EXPORTS");
_Static_assert(OBS_MODULE_LOAD_RULES_INCOMPATIBLE_VER == MODULE_INCOMPATIBLE_VER, "MODULE_INCOMPATIBLE_VER");
_Static_assert(OBS_MODULE_LOAD_RULES_HARDCODED_SKIP == MODULE_HARDCODED_SKIP, "MODULE_HARDCODED_SKIP");
_Static_assert(OBS_MODULE_LOAD_RULES_TYPE_CORE == OBS_MODULE_TYPE_CORE, "OBS_MODULE_TYPE_CORE");
_Static_assert(OBS_MODULE_LOAD_RULES_TYPE_LEGACY_PLUGIN == OBS_MODULE_TYPE_LEGACY_PLUGIN,
	       "OBS_MODULE_TYPE_LEGACY_PLUGIN");
_Static_assert(OBS_MODULE_LOAD_RULES_STATE_INVALID == OBS_MODULE_INVALID, "OBS_MODULE_INVALID");
_Static_assert(OBS_MODULE_LOAD_RULES_STATE_FAILED_TO_OPEN == OBS_MODULE_FAILED_TO_OPEN, "OBS_MODULE_FAILED_TO_OPEN");
_Static_assert(OBS_MODULE_LOAD_RULES_STATE_FAILED_TO_INITIALIZE == OBS_MODULE_FAILED_TO_INITIALIZE,
	       "OBS_MODULE_FAILED_TO_INITIALIZE");
_Static_assert(sizeof(((struct obs_module_info2 *)NULL)->type) == sizeof(uint32_t), "obs_module_info2.type");
_Static_assert(sizeof(((struct obs_module *)NULL)->module_type) == sizeof(uint32_t), "obs_module.module_type");

/* The constants obs-module-type-rules.h copies. */
_Static_assert(OBS_MODULE_TYPE_RULES_OUTPUT_VIDEO == OBS_OUTPUT_VIDEO, "OBS_OUTPUT_VIDEO");
_Static_assert(OBS_MODULE_TYPE_RULES_OUTPUT_AUDIO == OBS_OUTPUT_AUDIO, "OBS_OUTPUT_AUDIO");
_Static_assert(OBS_MODULE_TYPE_RULES_OUTPUT_ENCODED == OBS_OUTPUT_ENCODED, "OBS_OUTPUT_ENCODED");
_Static_assert(OBS_MODULE_TYPE_RULES_OUTPUT_SERVICE == OBS_OUTPUT_SERVICE, "OBS_OUTPUT_SERVICE");
_Static_assert(OBS_MODULE_TYPE_RULES_OUTPUT_MULTI_TRACK == OBS_OUTPUT_MULTI_TRACK, "OBS_OUTPUT_MULTI_TRACK");
_Static_assert(OBS_MODULE_TYPE_RULES_ENCODER_AUDIO == OBS_ENCODER_AUDIO, "OBS_ENCODER_AUDIO");
_Static_assert(OBS_MODULE_TYPE_RULES_CAP_PASS_TEXTURE == OBS_ENCODER_CAP_PASS_TEXTURE, "OBS_ENCODER_CAP_PASS_TEXTURE");
_Static_assert(OBS_MODULE_TYPE_RULES_CAP_SCALING == OBS_ENCODER_CAP_SCALING, "OBS_ENCODER_CAP_SCALING");

/* File-local macros (BUILD.md): out of the next file in the unity group. */
#undef LOAD_MODULE_SYMBOL
