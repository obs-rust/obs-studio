include("${CMAKE_CURRENT_LIST_DIR}/../write-if-different.cmake")
# #7458 Python tick cleanup: extract the production python_tick, timer_call and
# obs_python_tick_callback at configure time so the test can count GIL
# acquisitions, tick_mutex acquisitions and per-frame tuple allocations without
# linking Python. The extraction is lenient where the GREEN state adds new
# symbols: a missing anchor writes a placeholder so the RED state still
# configures and the harness compiles against counting doubles.
set(_pytick_python_source "${CMAKE_CURRENT_LIST_DIR}/../../../shared/obs-scripting/obs-scripting-python.c.h")
cmake_path(NORMAL_PATH _pytick_python_source)
set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS "${_pytick_python_source}")

file(READ "${_pytick_python_source}" _pytick_python_text)

# _pytick_extract <text> <out-file> <start-anchor> <end-anchor> <lenient>
# Extracts [start, end) from <text>. With <lenient>, a missing start anchor
# writes a placeholder instead of failing, so the RED state (no helper yet)
# still configures and the harness compiles.
function(
  _pytick_extract
  text
  out_file
  start_anchor
  end_anchor
  lenient
)
  string(FIND "${text}" "${start_anchor}" _pytick_start)
  if(_pytick_start LESS 0)
    if(lenient)
      obs_test_write_file("${out_file}" "/* #7458 RED: the tick helper is not present yet. */")
      return()
    endif()
    message(FATAL_ERROR "Cannot locate '${start_anchor}' for the Python tick cleanup regression")
  endif()
  string(FIND "${text}" "${end_anchor}" _pytick_end)
  if(_pytick_end LESS 0 OR _pytick_end LESS_EQUAL _pytick_start)
    message(FATAL_ERROR "Cannot locate '${end_anchor}' for the Python tick cleanup regression")
  endif()
  math(EXPR _pytick_length "${_pytick_end} - ${_pytick_start}")
  string(SUBSTRING "${text}" ${_pytick_start} ${_pytick_length} _pytick_fragment)
  obs_test_write_file("${out_file}" "${_pytick_fragment}")
endfunction()

# python_tick whole: the fast path, coalesced tick_mutex and the timer loop.
_pytick_extract("${_pytick_python_text}"
	"${CMAKE_CURRENT_BINARY_DIR}/python-tick-cleanup-under-test.h"
	"static void python_tick(void *param, float seconds)"
	"void obs_python_unload(void);"
	0
)

# timer_call whole: must not take the GIL itself (the caller holds it).
_pytick_extract("${_pytick_python_text}"
	"${CMAKE_CURRENT_BINARY_DIR}/python-timer-call-under-test.h"
	"static void timer_call(struct script_callback *p_cb)"
	"static void defer_timer_init(void *p_cb)"
	0
)

# obs_python_tick_callback whole: the script-level tick callback must reuse a
# 1-tuple instead of building one per frame.
_pytick_extract("${_pytick_python_text}"
	"${CMAKE_CURRENT_BINARY_DIR}/python-tick-callback-under-test.h"
	"static void obs_python_tick_callback(void *priv, float seconds)"
	"static PyObject *obs_python_remove_tick_callback(PyObject *self, PyObject *args)"
	0
)

# Generated include interface used by ../build/test-graph.d.
include("${CMAKE_CURRENT_LIST_DIR}/../characterization-headers.cmake")
