# A source type a script registers is attributed to the script, not to the
# frontend-tools module that owns its list entry (#5906).
add_executable(test_source_owner_script test_source_owner_script.c)
target_include_directories(test_source_owner_script PRIVATE ${CMOCKA_INCLUDE_DIR})
target_link_libraries(test_source_owner_script PRIVATE OBS::libobs OBS::caption Uthash::Uthash ${CMOCKA_LIBRARIES})
if(TARGET OBS::w32-pthreads)
  target_link_libraries(test_source_owner_script PRIVATE OBS::w32-pthreads)
endif()
add_dependencies(cmocka-tests test_source_owner_script)
add_test(NAME test_source_owner_script COMMAND test_source_owner_script)
set_tests_properties(test_source_owner_script PROPERTIES TIMEOUT 30)
