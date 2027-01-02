# A test that runs out of time prints the stacks of its threads before CTest
# kills it (#7726).
#
# Only for a harness that preloads rust/tools/linux-validate/crash-stack.c into
# the tests, which answers the signal. Without it the signal ends the test's
# command, and CTest does not stop the programs that a wrapper script started.
option(OBS_TEST_TIMEOUT_STACKS "CTest sends SIGUSR1 to a test before it ends it for running out of time" OFF)
mark_as_advanced(OBS_TEST_TIMEOUT_STACKS)

function(_obs_test_timeout_stacks)
  get_property(_tests DIRECTORY PROPERTY TESTS)
  if(_tests)
    set_tests_properties(${_tests} PROPERTIES TIMEOUT_SIGNAL_NAME SIGUSR1 TIMEOUT_SIGNAL_GRACE_PERIOD 5)
  endif()
endfunction()

if(OBS_TEST_TIMEOUT_STACKS)
  cmake_language(DEFER CALL _obs_test_timeout_stacks)
endif()
