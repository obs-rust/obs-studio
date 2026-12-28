include("${CMAKE_CURRENT_LIST_DIR}/../write-if-different.cmake")
# #7458 Lua callback presence mask: extract the production hot callbacks
# (get_width, get_height, video_tick, video_render) at configure time so the
# test can count definition_mutex acquisitions without linking LuaJIT.
set(_scripting_mask_source "${CMAKE_CURRENT_LIST_DIR}/../../../shared/obs-scripting/obs-scripting-lua-source.c.h")
cmake_path(NORMAL_PATH _scripting_mask_source)
set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS "${_scripting_mask_source}")

file(READ "${_scripting_mask_source}" _scripting_mask_text)

function(_scripting_mask_extract name start end)
  string(FIND "${_scripting_mask_text}" "${start}" _start)
  string(FIND "${_scripting_mask_text}" "${end}" _end)
  if(_start LESS 0 OR _end LESS_EQUAL _start)
    message(FATAL_ERROR "Cannot locate production ${name} for callback-mask regression")
  endif()
  math(EXPR _length "${_end} - ${_start}")
  string(SUBSTRING "${_scripting_mask_text}" ${_start} ${_length} _function)
  obs_test_write_file("${CMAKE_CURRENT_BINARY_DIR}/lua-source-${name}-under-test.h" "${_function}")
endfunction()

_scripting_mask_extract("get_width"
  "static uint32_t obs_lua_source_get_width(void *data)"
  "static uint32_t obs_lua_source_get_height(void *data)"
)
_scripting_mask_extract("get_height"
  "static uint32_t obs_lua_source_get_height(void *data)"
  "static void obs_lua_source_get_defaults(void *type_data, obs_data_t *settings)"
)
_scripting_mask_extract("video_tick"
  "static void obs_lua_source_video_tick(void *data, float seconds)"
  "static void obs_lua_source_video_render(void *data, gs_effect_t *effect)"
)
_scripting_mask_extract("video_render"
  "static void obs_lua_source_video_render(void *data, gs_effect_t *effect)"
  "static void obs_lua_source_save(void *data, obs_data_t *settings)"
)
_scripting_mask_extract("defined_funcs_mask"
  "static long lua_source_defined_funcs_mask(const struct obs_lua_source *ls)"
  "extern pthread_mutex_t lua_source_def_mutex;"
)

# Generated include interface used by ../build/test-graph.d.
include("${CMAKE_CURRENT_LIST_DIR}/../characterization-headers.cmake")
