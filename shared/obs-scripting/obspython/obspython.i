%module(threads="1") obspython
%{
#define SWIG_FILE_WITH_INIT
#define DEPRECATED_START
#define DEPRECATED_END
#include <graphics/graphics.h>
#include <graphics/vec4.h>
#include <graphics/vec3.h>
#include <graphics/vec2.h>
#include <graphics/matrix4.h>
#include <graphics/matrix3.h>
#include <graphics/quat.h>
#include <obs.h>
#include <obs-hotkey.h>
#include <obs-source.h>
#include <obs-data.h>
#include <obs-properties.h>
#include <obs-interaction.h>
#include <callback/calldata.h>
#include <callback/decl.h>
#include <callback/proc.h>
#include <callback/signal.h>
#include <util/bmem.h>
#include <util/base.h>
#include "obspython.h"
#include <util/platform.h>
#include <util/config-file.h>

#if defined(ENABLE_FRONTEND)
#include "obs-frontend-api.h"
#endif

/* Redefine SWIG_PYTHON_INITIALIZE_THREADS if:
 * - Python version is 3.7 or later because PyEval_InitThreads() became deprecated and unnecessary
 * - SWIG version is not 4.1 or later because SWIG_PYTHON_INITIALIZE_THREADS will be define correctly
 *   with Python 3.7 and later */
#if PY_VERSION_HEX >= 0x03070000 && SWIGVERSION < 0x040100
#undef SWIG_PYTHON_INITIALIZE_THREADS
#define SWIG_PYTHON_INITIALIZE_THREADS
#endif
%}

%feature("python:annotations", "c");
%feature("autodoc", "2");

#define DEPRECATED_START
#define DEPRECATED_END
#define OBS_DEPRECATED
#define OBS_EXTERNAL_DEPRECATED
#define EXPORT

%rename(blog) wrap_blog;
%inline %{
static inline void wrap_blog(int log_level, const char *message)
{
        blog(log_level, "%s", message);
}
%}

%include "stdint.i"

/* Used to free when using %newobject functions.  E.G.:
 * %newobject obs_module_get_config_path; */
%typemap(newfree) char * "bfree($1);";

/* Wrappers release the GIL around the C call, except for the ones listed here. */
%include "keep-gil.i"

/* Only the first enter on a thread waits for the graphics lock. In a draw callback
 * the thread already has it, and taking the GIL back beside a busy Python thread
 * would cost Python's switch interval (5 ms) for nothing. */
%nothread obs_enter_graphics;
%feature("action") obs_enter_graphics {
	PyThreadState *released = gs_get_context() ? NULL : PyEval_SaveThread();
	obs_enter_graphics();
	if (released)
		PyEval_RestoreThread(released);
}

/* These release the GIL and return a string they do not own. SWIG converts it
 * after it has the GIL back, and until then another script could free it. So the
 * wrapper copies it before it waits for the GIL, and frees the copy. */
%define %copy_string(name, args...)
%newobject name;
%feature("action") name {
	result = bstrdup(name(args));
}
%enddef

%copy_string(gs_get_device_name)
%copy_string(gs_get_driver_version)
%copy_string(gs_get_renderer)
%copy_string(obs_encoder_get_display_name, arg1)
%copy_string(obs_get_module_author, arg1)
%copy_string(obs_get_module_description, arg1)
%copy_string(obs_get_module_name, arg1)
%copy_string(obs_hotkeys_get_background_app_id)
%copy_string(obs_module_get_locale_text, arg1, arg2)
%copy_string(obs_output_get_display_name, arg1)
%copy_string(obs_service_get_connect_info, arg1, arg2)
%copy_string(obs_service_get_display_name, arg1)
%copy_string(obs_service_get_preferred_output_type, arg1)
%copy_string(obs_service_get_protocol, arg1)
%copy_string(obs_source_get_dark_icon, arg1)
%copy_string(obs_source_get_display_name, arg1)
%copy_string(obs_source_get_light_icon, arg1)
#if defined(ENABLE_FRONTEND)
%copy_string(obs_frontend_get_locale_string, arg1)
#endif

%ignore blog;
%ignore blogva;
%ignore bcrash;
%ignore base_set_crash_handler;
%ignore obs_source_info;
%ignore obs_register_source_s(const struct obs_source_info *info, size_t size);
%ignore obs_output_set_video(obs_output_t *output, video_t *video);
%ignore obs_output_video(const obs_output_t *output);
%ignore obs_add_tick_callback;
%ignore obs_remove_tick_callback;
%ignore obs_add_main_render_callback;
%ignore obs_remove_main_render_callback;
%ignore obs_enum_sources;
%ignore obs_source_enum_filters;
%ignore obs_properties_add_button;
%ignore obs_property_set_modified_callback;
%ignore signal_handler_connect;
%ignore signal_handler_disconnect;
%ignore signal_handler_connect_global;
%ignore signal_handler_disconnect_global;
%ignore signal_handler_remove_current;
%ignore obs_hotkey_register_frontend;
%ignore obs_hotkey_register_encoder;
%ignore obs_hotkey_register_output;
%ignore obs_hotkey_register_service;
%ignore obs_hotkey_register_source;
%ignore obs_hotkey_pair_register_frontend;
%ignore obs_hotkey_pair_register_encoder;
%ignore obs_hotkey_pair_register_output;
%ignore obs_hotkey_pair_register_service;
%ignore obs_hotkey_pair_register_source;

/* The function gs_debug_marker_begin_format has a va_args.
 * By default, SWIG just drop it and replace it with a single NULL pointer.
 * Source: http://swig.org/Doc4.0/Varargs.html#Varargs_nn4
 *
 * But the generated wrapper will make the compiler emit a warning
 * because varargs is an unused parameter.
 * So in the check step, varargs will be treated like any unused parameter. */
%typemap(check) (const float color[4], const char *format, ...) {
	(void)varargs;
}

%include "graphics/graphics.h"
%include "graphics/vec4.h"
%include "graphics/vec3.h"
%include "graphics/vec2.h"
%include "graphics/matrix4.h"
%include "graphics/matrix3.h"
%include "graphics/quat.h"
%include "obspython.h"
%include "obs-data.h"
%include "obs-source.h"
%include "obs-properties.h"
%include "obs-interaction.h"
%include "obs-hotkey.h"
/* obs.h includes obs-defs.h, but SWIG does not follow #include */
%include "obs-defs.h"
%include "obs.h"
%include "callback/calldata.h"
%include "callback/proc.h"
%include "callback/signal.h"
%include "util/bmem.h"
%include "util/base.h"
%include "util/platform.h"
%include "util/config-file.h"

#if defined(ENABLE_FRONTEND)
%include "obs-frontend-api.h"
#endif
