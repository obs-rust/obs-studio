# os_sleepto_ns absolute-deadline sleep lives in platform-nix.c.h (#6563).
if(OS_LINUX OR OS_FREEBSD OR OS_OPENBSD)
  add_executable(test_sleepto_deadline test_sleepto_deadline.c)
  target_include_directories(test_sleepto_deadline PRIVATE ${CMOCKA_INCLUDE_DIR})
  target_link_libraries(test_sleepto_deadline PRIVATE OBS::libobs Threads::Threads ${CMOCKA_LIBRARIES})
  set_target_properties(test_sleepto_deadline PROPERTIES FOLDER tests)
  add_dependencies(cmocka-tests test_sleepto_deadline)
  add_test(NAME test_sleepto_deadline COMMAND test_sleepto_deadline)
  # A 10 ms wall-clock bound: beside the parallel suite the CI CPU quota
  # throttles the woken thread for tens of ms (#7504).
  set_tests_properties(test_sleepto_deadline PROPERTIES RUN_SERIAL TRUE)
endif()
