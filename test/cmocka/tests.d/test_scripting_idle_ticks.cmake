include("${CMAKE_CURRENT_LIST_DIR}/../write-if-different.cmake")
# #7458 idle-tick fast path: extract the production lua_tick/python_tick bodies
# at configure time so the test can count mutex acquisitions without linking
# LuaJIT or Python. The registration/removal blocks and timer functions are
# extracted too, so the transition tests drive the real counter maintenance.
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

# Timer registration/removal functions, extracted whole up to the next symbol.
string(
  FIND "${_scripting_idle_lua_text}"
  "static inline void lua_obs_timer_init(struct lua_obs_timer *timer)"
  _lua_timer_start
)
string(
  FIND "${_scripting_idle_lua_text}"
  "static inline struct lua_obs_callback *lua_obs_timer_cb(struct lua_obs_timer *timer)"
  _lua_timer_end
)
if(_lua_timer_start LESS 0 OR _lua_timer_end LESS_EQUAL _lua_timer_start)
  message(FATAL_ERROR "Cannot locate production lua timer functions for idle-tick regression")
endif()
math(EXPR _lua_timer_length "${_lua_timer_end} - ${_lua_timer_start}")
string(SUBSTRING "${_scripting_idle_lua_text}" ${_lua_timer_start} ${_lua_timer_length} _lua_timer_functions)
obs_test_write_file("${CMAKE_CURRENT_BINARY_DIR}/lua-timer-fns-under-test.h" "${_lua_timer_functions}")

# Tick-script registration block from load_lua_script: unique start anchor,
# then the first tick-mutex unlock after it (the anchor is not unique file-wide).
string(FIND "${_scripting_idle_lua_text}" "struct obs_lua_script *next = first_tick_script;" _lua_reg_start)
if(_lua_reg_start LESS 0)
  message(FATAL_ERROR "Cannot locate production lua tick registration for idle-tick regression")
endif()
string(SUBSTRING "${_scripting_idle_lua_text}" ${_lua_reg_start} -1 _lua_reg_tail)
string(FIND "${_lua_reg_tail}" "pthread_mutex_unlock(&tick_mutex);" _lua_reg_unlock_rel)
if(_lua_reg_unlock_rel LESS 0)
  message(FATAL_ERROR "Cannot locate lua tick registration unlock for idle-tick regression")
endif()
math(EXPR _lua_reg_unlock "${_lua_reg_start} + ${_lua_reg_unlock_rel}")
string(LENGTH "pthread_mutex_unlock(&tick_mutex);" _lua_reg_unlock_len)
math(EXPR _lua_reg_stop "${_lua_reg_unlock} + ${_lua_reg_unlock_len}")
math(EXPR _lua_reg_length "${_lua_reg_stop} - ${_lua_reg_start}")
string(SUBSTRING "${_scripting_idle_lua_text}" ${_lua_reg_start} ${_lua_reg_length} _lua_reg_block)
obs_test_write_file("${CMAKE_CURRENT_BINARY_DIR}/lua-tick-register-under-test.h" "${_lua_reg_block}")

# Tick-script unhook block from obs_lua_script_unload, unique anchors on both ends.
string(FIND "${_scripting_idle_lua_text}" "struct obs_lua_script *next = data->next_tick;" _lua_unreg_start)
string(FIND "${_scripting_idle_lua_text}" "data->next_tick = NULL;" _lua_unreg_end)
if(_lua_unreg_start LESS 0 OR _lua_unreg_end LESS_EQUAL _lua_unreg_start)
  message(FATAL_ERROR "Cannot locate production lua tick unhook for idle-tick regression")
endif()
string(LENGTH "data->next_tick = NULL;" _lua_unreg_end_len)
math(EXPR _lua_unreg_stop "${_lua_unreg_end} + ${_lua_unreg_end_len}")
math(EXPR _lua_unreg_length "${_lua_unreg_stop} - ${_lua_unreg_start}")
string(SUBSTRING "${_scripting_idle_lua_text}" ${_lua_unreg_start} ${_lua_unreg_length} _lua_unreg_block)
obs_test_write_file("${CMAKE_CURRENT_BINARY_DIR}/lua-tick-unregister-under-test.h" "${_lua_unreg_block}")

file(READ "${_scripting_idle_python_source}" _scripting_idle_python_text)
string(FIND "${_scripting_idle_python_text}" "static void python_tick(void *param, float seconds)" _py_tick_start)
string(FIND "${_scripting_idle_python_text}" "void obs_python_unload(void);" _py_tick_end)
if(_py_tick_start LESS 0 OR _py_tick_end LESS_EQUAL _py_tick_start)
  message(FATAL_ERROR "Cannot locate production python_tick for idle-tick regression")
endif()
math(EXPR _py_tick_length "${_py_tick_end} - ${_py_tick_start}")
string(SUBSTRING "${_scripting_idle_python_text}" ${_py_tick_start} ${_py_tick_length} _py_tick_function)
obs_test_write_file("${CMAKE_CURRENT_BINARY_DIR}/python-tick-under-test.h" "${_py_tick_function}")

string(
  FIND "${_scripting_idle_python_text}"
  "static inline void python_obs_timer_init(struct python_obs_timer *timer)"
  _py_timer_start
)
string(
  FIND "${_scripting_idle_python_text}"
  "static inline struct python_obs_callback *python_obs_timer_cb(struct python_obs_timer *timer)"
  _py_timer_end
)
if(_py_timer_start LESS 0 OR _py_timer_end LESS_EQUAL _py_timer_start)
  message(FATAL_ERROR "Cannot locate production python timer functions for idle-tick regression")
endif()
math(EXPR _py_timer_length "${_py_timer_end} - ${_py_timer_start}")
string(SUBSTRING "${_scripting_idle_python_text}" ${_py_timer_start} ${_py_timer_length} _py_timer_functions)
obs_test_write_file("${CMAKE_CURRENT_BINARY_DIR}/python-timer-fns-under-test.h" "${_py_timer_functions}")

string(FIND "${_scripting_idle_python_text}" "struct obs_python_script *next = first_tick_script;" _py_reg_start)
if(_py_reg_start LESS 0)
  message(FATAL_ERROR "Cannot locate production python tick registration for idle-tick regression")
endif()
string(SUBSTRING "${_scripting_idle_python_text}" ${_py_reg_start} -1 _py_reg_tail)
string(FIND "${_py_reg_tail}" "pthread_mutex_unlock(&tick_mutex);" _py_reg_unlock_rel)
if(_py_reg_unlock_rel LESS 0)
  message(FATAL_ERROR "Cannot locate python tick registration unlock for idle-tick regression")
endif()
math(EXPR _py_reg_unlock "${_py_reg_start} + ${_py_reg_unlock_rel}")
string(LENGTH "pthread_mutex_unlock(&tick_mutex);" _py_reg_unlock_len)
math(EXPR _py_reg_stop "${_py_reg_unlock} + ${_py_reg_unlock_len}")
math(EXPR _py_reg_length "${_py_reg_stop} - ${_py_reg_start}")
string(SUBSTRING "${_scripting_idle_python_text}" ${_py_reg_start} ${_py_reg_length} _py_reg_block)
obs_test_write_file("${CMAKE_CURRENT_BINARY_DIR}/python-tick-register-under-test.h" "${_py_reg_block}")

string(FIND "${_scripting_idle_python_text}" "struct obs_python_script *next = data->next_tick;" _py_unreg_start)
string(FIND "${_scripting_idle_python_text}" "data->next_tick = NULL;" _py_unreg_end)
if(_py_unreg_start LESS 0 OR _py_unreg_end LESS_EQUAL _py_unreg_start)
  message(FATAL_ERROR "Cannot locate production python tick unhook for idle-tick regression")
endif()
string(LENGTH "data->next_tick = NULL;" _py_unreg_end_len)
math(EXPR _py_unreg_stop "${_py_unreg_end} + ${_py_unreg_end_len}")
math(EXPR _py_unreg_length "${_py_unreg_stop} - ${_py_unreg_start}")
string(SUBSTRING "${_scripting_idle_python_text}" ${_py_unreg_start} ${_py_unreg_length} _py_unreg_block)
obs_test_write_file("${CMAKE_CURRENT_BINARY_DIR}/python-tick-unregister-under-test.h" "${_py_unreg_block}")

# Generated include interface used by ../build/test-graph.d.
include("${CMAKE_CURRENT_LIST_DIR}/../characterization-headers.cmake")
