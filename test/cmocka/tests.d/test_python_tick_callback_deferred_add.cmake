include("${CMAKE_CURRENT_LIST_DIR}/../write-if-different.cmake")
# #7943 Python obs_add_tick_callback: extract the production tick callback
# bindings and obs_scripting_unload() at configure time, so that the test runs
# without Python. test_python_tick_callback_add runs a real script.
function(_pytickadd_extract source out_file start_anchor end_anchor)
  cmake_path(NORMAL_PATH source)
  set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS "${source}")
  file(READ "${source}" _pytickadd_text)
  string(FIND "${_pytickadd_text}" "${start_anchor}" _pytickadd_start)
  string(FIND "${_pytickadd_text}" "${end_anchor}" _pytickadd_end)
  if(_pytickadd_start LESS 0 OR _pytickadd_end LESS_EQUAL _pytickadd_start)
    message(FATAL_ERROR "Cannot locate '${start_anchor}' for the Python tick callback regression")
  endif()
  math(EXPR _pytickadd_length "${_pytickadd_end} - ${_pytickadd_start}")
  string(SUBSTRING "${_pytickadd_text}" ${_pytickadd_start} ${_pytickadd_length} _pytickadd_fragment)
  obs_test_write_file("${CMAKE_CURRENT_BINARY_DIR}/${out_file}" "${_pytickadd_fragment}")
endfunction()

_pytickadd_extract(
  "${CMAKE_CURRENT_LIST_DIR}/../../../shared/obs-scripting/obs-scripting-python.c.h"
  "python-tick-add-under-test.h"
  "static void obs_python_tick_callback(void *priv, float seconds)"
  "static void calldata_signal_callback(void *priv, calldata_t *cd)"
)
_pytickadd_extract(
  "${CMAKE_CURRENT_LIST_DIR}/../../../shared/obs-scripting/obs-scripting.c.h"
  "scripting-unload-under-test.h"
  "void obs_scripting_unload(void)"
  "const char **obs_scripting_supported_formats(void)"
)

# Generated include interface used by ../build/test-graph.d.
include("${CMAKE_CURRENT_LIST_DIR}/../characterization-headers.cmake")
