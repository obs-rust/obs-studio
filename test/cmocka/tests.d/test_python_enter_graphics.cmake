# A Python script that waits in obs_enter_graphics() kept the GIL and could
# deadlock with the holder of the graphics lock (#8201). Loads real Python
# scripts through obs-scripting, so it needs Python scripting support. Needs
# core video, so it runs (under xvfb-run) on Linux and skips without a display.
if(OS_LINUX AND TARGET OBS::libobs-opengl AND TARGET OBS::scripting AND TARGET OBS::python)
  add_executable(test_python_enter_graphics test_python_enter_graphics.c)
  target_compile_definitions(
    test_python_enter_graphics
    PRIVATE GRAPHICS_MODULE_PATH="$<TARGET_FILE:OBS::libobs-opengl>"
  )
  target_include_directories(test_python_enter_graphics PRIVATE ${CMOCKA_INCLUDE_DIR})
  target_link_libraries(test_python_enter_graphics PRIVATE OBS::libobs OBS::scripting ${CMOCKA_LIBRARIES})
  add_dependencies(test_python_enter_graphics libobs-opengl obspython)
  add_dependencies(cmocka-tests test_python_enter_graphics)
  # libobs finds its effect files, and obs-scripting finds obspython, relative
  # to the working directory.
  add_test(
    NAME test_python_enter_graphics
    COMMAND test_python_enter_graphics
    WORKING_DIRECTORY "${OBS_OUTPUT_DIR}/$<CONFIG>"
  )
  set_tests_properties(test_python_enter_graphics PROPERTIES TIMEOUT 60)
endif()
