include("${CMAKE_CURRENT_LIST_DIR}/../write-if-different.cmake")
# #7458 SWIG type descriptor cache: extract the production typed helpers, the
# Lua enumeration callbacks and obs_python_unload at configure time so the test
# can count SWIG_TypeQuery calls without linking LuaJIT or Python. The two
# cache query functions are extracted leniently: they do not exist in the RED
# state, and the harness reaches them only through the extracted helpers.
set(_swig_lua_source_file "${CMAKE_CURRENT_LIST_DIR}/../../../shared/obs-scripting/obs-scripting-lua-source.c.h")
set(_swig_lua_file "${CMAKE_CURRENT_LIST_DIR}/../../../shared/obs-scripting/obs-scripting-lua.c.h")
set(_swig_python_file "${CMAKE_CURRENT_LIST_DIR}/../../../shared/obs-scripting/obs-scripting-python.c.h")
cmake_path(NORMAL_PATH _swig_lua_source_file)
cmake_path(NORMAL_PATH _swig_lua_file)
cmake_path(NORMAL_PATH _swig_python_file)
set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS "${_swig_lua_source_file}")
set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS "${_swig_lua_file}")
set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS "${_swig_python_file}")

file(READ "${_swig_lua_source_file}" _swig_lua_source_text)
file(READ "${_swig_lua_file}" _swig_lua_text)
file(READ "${_swig_python_file}" _swig_python_text)

# _swig_extract <text> <out-file> <start-anchor> <end-anchor> <lenient>
# Extracts [start, end) from <text>. With <lenient>, a missing start anchor
# writes a placeholder instead of failing, so the RED state (no cache query
# function yet) still configures and the harness compiles.
function(
  _swig_extract
  text
  out_file
  start_anchor
  end_anchor
  lenient
)
  string(FIND "${text}" "${start_anchor}" _swig_start)
  if(_swig_start LESS 0)
    if(lenient)
      obs_test_write_file("${out_file}" "/* #7458 RED: the cache query function is not present yet. */")
      return()
    endif()
    message(FATAL_ERROR "Cannot locate '${start_anchor}' for the SWIG cache regression")
  endif()
  string(FIND "${text}" "${end_anchor}" _swig_end)
  if(_swig_end LESS 0 OR _swig_end LESS_EQUAL _swig_start)
    message(FATAL_ERROR "Cannot locate '${end_anchor}' for the SWIG cache regression")
  endif()
  math(EXPR _swig_length "${_swig_end} - ${_swig_start}")
  string(SUBSTRING "${text}" ${_swig_start} ${_swig_length} _swig_fragment)
  obs_test_write_file("${out_file}" "${_swig_fragment}")
endfunction()

# The cached query function, then the two typed helpers that must use it.
_swig_extract("${_swig_lua_source_text}"
	"${CMAKE_CURRENT_BINARY_DIR}/lua-swig-query-under-test.h"
	"static swig_type_info *ls_query_type(lua_State *script, const char *type)"
	"bool ls_get_libobs_obj_(lua_State *script, const char *type, int lua_idx"
	1
)
_swig_extract("${_swig_lua_source_text}"
	"${CMAKE_CURRENT_BINARY_DIR}/lua-swig-get-under-test.h"
	"bool ls_get_libobs_obj_(lua_State *script, const char *type, int lua_idx"
	"#define ls_get_libobs_obj(type, lua_index, obs_obj)"
	0
)
_swig_extract("${_swig_lua_source_text}"
	"${CMAKE_CURRENT_BINARY_DIR}/lua-swig-push-under-test.h"
	"bool ls_push_libobs_obj_(lua_State *script, const char *type, void *libobs_in"
	"#define ls_push_libobs_obj(type, obs_obj, ownership)"
	0
)

# The enumeration callbacks: they must fill the table with a counter instead
# of lua_rawlen on every item. Extracted through the last enum entry point
# (sceneitem_group_enum_items) up to the next symbol.
_swig_extract("${_swig_lua_text}"
	"${CMAKE_CURRENT_BINARY_DIR}/lua-enum-under-test.h"
	"static bool enum_sources_proc(void *param, obs_source_t *source)"
	"static void defer_hotkey_unregister(void *p_cb)"
	0
)

# The unload section that must clear the SWIG cache before the interpreter
# closes (a reload can hand the wrapper a new state at the same address), and
# the load failure path that must not leave reusable entries (#7458 review).
_swig_extract("${_swig_lua_text}"
	"${CMAKE_CURRENT_BINARY_DIR}/lua-unload-cache-under-test.h"
	"/* call script_unload"
	"/* close script"
	0
)
_swig_extract("${_swig_lua_text}"
	"${CMAKE_CURRENT_BINARY_DIR}/lua-load-fail-under-test.h"
	"if (script) {\n\t\tlua_settop(script, 0);"
	"current_lua_script = NULL;"
	0
)

# The Python cached query function and the two typed helpers.
_swig_extract("${_swig_python_text}"
	"${CMAKE_CURRENT_BINARY_DIR}/python-swig-query-under-test.h"
	"static swig_type_info *py_query_type(const char *type)"
	"bool py_to_libobs_(const char *type, PyObject *py_in, void *libobs_out"
	1
)
_swig_extract("${_swig_python_text}"
	"${CMAKE_CURRENT_BINARY_DIR}/python-swig-py-to-under-test.h"
	"bool py_to_libobs_(const char *type, PyObject *py_in, void *libobs_out"
	"bool libobs_to_py_(const char *type, void *libobs_in, bool ownership"
	0
)
_swig_extract("${_swig_python_text}"
	"${CMAKE_CURRENT_BINARY_DIR}/python-swig-obs-to-py-under-test.h"
	"bool libobs_to_py_(const char *type, void *libobs_in, bool ownership"
	"#define libobs_to_py(type, obs_obj, ownership, py_obj)"
	0
)

# obs_python_unload whole: it must reset the cache when the interpreter
# finalizes. The definition opens with a brace on the next line, which the
# forward declaration at the top of the file does not have.
string(
  FIND "${_swig_python_text}"
  "void obs_python_unload(void)
{"
  _swig_unload_start
)
if(_swig_unload_start LESS 0)
  message(FATAL_ERROR "Cannot locate production obs_python_unload for the SWIG cache regression")
endif()
string(SUBSTRING "${_swig_python_text}" ${_swig_unload_start} -1 _swig_unload_tail)
string(
  FIND "${_swig_unload_tail}"
  "python_loaded_at_all = false;
}"
  _swig_unload_end_rel
)
if(_swig_unload_end_rel LESS 0)
  message(FATAL_ERROR "Cannot locate the end of obs_python_unload for the SWIG cache regression")
endif()
math(EXPR _swig_unload_end "${_swig_unload_start} + ${_swig_unload_end_rel}")
string(
  LENGTH
    "python_loaded_at_all = false;
}"
  _swig_unload_end_len
)
math(EXPR _swig_unload_stop "${_swig_unload_end} + ${_swig_unload_end_len}")
math(EXPR _swig_unload_length "${_swig_unload_stop} - ${_swig_unload_start}")
string(SUBSTRING "${_swig_python_text}" ${_swig_unload_start} ${_swig_unload_length} _swig_unload_fragment)
obs_test_write_file("${CMAKE_CURRENT_BINARY_DIR}/python-unload-under-test.h" "${_swig_unload_fragment}")

# Generated include interface used by ../build/test-graph.d.
include("${CMAKE_CURRENT_LIST_DIR}/../characterization-headers.cmake")
