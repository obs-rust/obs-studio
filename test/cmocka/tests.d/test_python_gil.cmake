# Which wrappers in the Python module that SWIG generates release the GIL
# (#7946). Reads the generated file, so it needs neither libobs nor a display.
if(OS_LINUX AND TARGET OBS::python)
  add_test(
    NAME test_python_gil
    COMMAND
      uv run --script "${CMAKE_CURRENT_SOURCE_DIR}/test_python_gil.py"
      "${CMAKE_SOURCE_DIR}/shared/obs-scripting/obspython/keep-gil.i"
      "$<FILTER:$<TARGET_PROPERTY:obspython,SOURCES>,INCLUDE,_wrap\\.c$>"
  )
  add_dependencies(cmocka-tests obspython)
  set_tests_properties(test_python_gil PROPERTIES TIMEOUT 120)
endif()
