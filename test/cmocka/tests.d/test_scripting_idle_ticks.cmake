include("${CMAKE_CURRENT_LIST_DIR}/../write-if-different.cmake")
# #7458 idle-tick fast path: extract the production lua_tick/python_tick bodies
# at configure time so the test can count mutex acquisitions without linking
# LuaJIT or Python.
set(_scripting_idle_lua_source "${CMAKE_CURRENT_LIST_DIR}/../../../shared/obs-scripting/obs-scripting-lua.c.h")
set(_scripting_idle_python_source "${CMAKE_CURRENT_LIST_DIR}/../../../shared/obs-scripting/obs-scripting-python.c.h")
cmake_path(NORMAL_PATH _scripting_idle_lua_source)
cmake_path(NORMAL_PATH _scripting_idle_python_source)
set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS "${_scripting_idle_lua_source}")
set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS "${_scripting_idle_python_source}")

file(READ "${_scripting_idle_lua_source}" _scripting_idle_lua_text)
string(FIND "${_scripting_idle_lua_text}" "static void lua_tick(void *param, float seconds)" _lua_tick_start)
string(
  FIND "${_scripting_idle_lua_text}"
  "void obs_lua_script_update(obs_script_t *script, obs_data_t *settings);"
  _lua_tick_end
)
if(_lua_tick_start LESS 0 OR _lua_tick_end LESS_EQUAL _lua_tick_start)
  message(FATAL_ERROR "Cannot locate production lua_tick for idle-tick regression")
endif()
math(EXPR _lua_tick_length "${_lua_tick_end} - ${_lua_tick_start}")
string(SUBSTRING "${_scripting_idle_lua_text}" ${_lua_tick_start} ${_lua_tick_length} _lua_tick_function)
obs_test_write_file("${CMAKE_CURRENT_BINARY_DIR}/lua-tick-under-test.h" "${_lua_tick_function}")

file(READ "${_scripting_idle_python_source}" _scripting_idle_python_text)
string(FIND "${_scripting_idle_python_text}" "static void python_tick(void *param, float seconds)" _py_tick_start)
string(FIND "${_scripting_idle_python_text}" "void obs_python_unload(void);" _py_tick_end)
if(_py_tick_start LESS 0 OR _py_tick_end LESS_EQUAL _py_tick_start)
  message(FATAL_ERROR "Cannot locate production python_tick for idle-tick regression")
endif()
math(EXPR _py_tick_length "${_py_tick_end} - ${_py_tick_start}")
string(SUBSTRING "${_scripting_idle_python_text}" ${_py_tick_start} ${_py_tick_length} _py_tick_function)
obs_test_write_file("${CMAKE_CURRENT_BINARY_DIR}/python-tick-under-test.h" "${_py_tick_function}")

# Generated include interface used by ../build/test-graph.d.
include("${CMAKE_CURRENT_LIST_DIR}/../characterization-headers.cmake")
