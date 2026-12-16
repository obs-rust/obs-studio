# Public-API characterization against whichever libobs the harness selects.
add_executable(test_hotkey_context_release test_hotkey_context_release.c)
target_link_libraries(test_hotkey_context_release PRIVATE OBS::libobs OBS::native-test-cmocka)
add_dependencies(cmocka-tests test_hotkey_context_release)
add_test(NAME test_hotkey_context_release COMMAND test_hotkey_context_release)
set_tests_properties(test_hotkey_context_release PROPERTIES TIMEOUT 30)
