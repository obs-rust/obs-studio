# Encoder and output type lookups through the public calls, against hybrid and C-reference libobs.
add_executable(test_output_info_lookup test_output_info_lookup.c)
target_include_directories(test_output_info_lookup PRIVATE ${CMOCKA_INCLUDE_DIR})
target_link_libraries(test_output_info_lookup PRIVATE OBS::libobs ${CMOCKA_LIBRARIES})
add_dependencies(cmocka-tests test_output_info_lookup)
add_test(NAME test_output_info_lookup COMMAND test_output_info_lookup)
set_tests_properties(test_output_info_lookup PROPERTIES TIMEOUT 30)
