# A Python script that adds a tick callback could deadlock with a Python
# callback on the graphics thread (#7943). Loads a real Python script through
# obs-scripting, so it needs Python scripting support. Needs core video, so it
# runs (under xvfb-run) on Linux and skips without a display.
if(OS_LINUX AND TARGET OBS::libobs-opengl AND TARGET OBS::scripting AND TARGET OBS::python)
  add_executable(test_python_tick_callback_add test_python_tick_callback_add.c)
  target_compile_definitions(
    test_python_tick_callback_add
    PRIVATE GRAPHICS_MODULE_PATH="$<TARGET_FILE:OBS::libobs-opengl>"
  )
  target_include_directories(test_python_tick_callback_add PRIVATE ${CMOCKA_INCLUDE_DIR})
  target_link_libraries(test_python_tick_callback_add PRIVATE OBS::libobs OBS::scripting ${CMOCKA_LIBRARIES})
  add_dependencies(test_python_tick_callback_add libobs-opengl obspython)
  add_dependencies(cmocka-tests test_python_tick_callback_add)
  # libobs finds its effect files, and obs-scripting finds obspython, relative
  # to the working directory.
  add_test(
    NAME test_python_tick_callback_add
    COMMAND test_python_tick_callback_add
    WORKING_DIRECTORY "${OBS_OUTPUT_DIR}/$<CONFIG>"
  )
  set_tests_properties(test_python_tick_callback_add PROPERTIES TIMEOUT 180)
endif()
