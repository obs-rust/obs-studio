# A Python call could be taken for another script's, or crash on a thread that
# the script started (#7948), and loading a script while another one ticks
# could deadlock (#7946). Loads real Python scripts through obs-scripting, so
# it needs Python scripting support. Needs core video, so it runs (under
# xvfb-run) on Linux and skips without a display.
if(OS_LINUX AND TARGET OBS::libobs-opengl AND TARGET OBS::scripting AND TARGET OBS::python)
  add_executable(test_python_script_context test_python_script_context.c)
  target_compile_definitions(
    test_python_script_context
    PRIVATE GRAPHICS_MODULE_PATH="$<TARGET_FILE:OBS::libobs-opengl>"
  )
  target_include_directories(test_python_script_context PRIVATE ${CMOCKA_INCLUDE_DIR})
  target_link_libraries(
    test_python_script_context
    PRIVATE OBS::libobs OBS::scripting ${CMOCKA_LIBRARIES} ${CMAKE_DL_LIBS}
  )
  add_dependencies(test_python_script_context libobs-opengl obspython)
  add_dependencies(cmocka-tests test_python_script_context)
  # libobs finds its effect files, and obs-scripting finds obspython, relative
  # to the working directory.
  add_test(
    NAME test_python_script_context
    COMMAND test_python_script_context
    WORKING_DIRECTORY "${OBS_OUTPUT_DIR}/$<CONFIG>"
  )
  set_tests_properties(test_python_script_context PROPERTIES TIMEOUT 600)
endif()
