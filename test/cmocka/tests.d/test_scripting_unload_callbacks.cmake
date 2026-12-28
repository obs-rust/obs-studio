# obs_scripting_unload() freed script tick callbacks that libobs still called
# on the next frame (#7947). Loads real Lua and Python scripts through
# obs-scripting, so it needs scripting support and at least one language. Needs
# core video, so it runs (under xvfb-run) on Linux and skips without a display.
if(OS_LINUX AND TARGET OBS::libobs-opengl AND TARGET OBS::scripting AND (TARGET OBS::lua OR TARGET OBS::python))
  add_executable(test_scripting_unload_callbacks test_scripting_unload_callbacks.c)
  target_compile_definitions(
    test_scripting_unload_callbacks
    PRIVATE GRAPHICS_MODULE_PATH="$<TARGET_FILE:OBS::libobs-opengl>"
  )
  target_include_directories(test_scripting_unload_callbacks PRIVATE ${CMOCKA_INCLUDE_DIR})
  target_link_libraries(test_scripting_unload_callbacks PRIVATE OBS::libobs OBS::scripting ${CMOCKA_LIBRARIES})
  add_dependencies(test_scripting_unload_callbacks libobs-opengl)
  if(TARGET OBS::lua)
    target_compile_definitions(test_scripting_unload_callbacks PRIVATE TEST_LUA)
    add_dependencies(test_scripting_unload_callbacks obslua)
  endif()
  if(TARGET OBS::python)
    target_compile_definitions(test_scripting_unload_callbacks PRIVATE TEST_PYTHON)
    add_dependencies(test_scripting_unload_callbacks obspython)
  endif()
  add_dependencies(cmocka-tests test_scripting_unload_callbacks)
  # libobs finds its effect files, and obs-scripting finds obslua and
  # obspython, relative to the working directory.
  add_test(
    NAME test_scripting_unload_callbacks
    COMMAND test_scripting_unload_callbacks
    WORKING_DIRECTORY "${OBS_OUTPUT_DIR}/$<CONFIG>"
  )
  set_tests_properties(test_scripting_unload_callbacks PROPERTIES TIMEOUT 180)
endif()
