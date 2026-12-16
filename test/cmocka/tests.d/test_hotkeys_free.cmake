# Public-API characterization against whichever libobs the harness selects.
add_executable(test_hotkeys_free test_hotkeys_free.c)
target_link_libraries(test_hotkeys_free PRIVATE OBS::libobs OBS::native-test-cmocka)
add_dependencies(cmocka-tests test_hotkeys_free)
add_test(NAME test_hotkeys_free COMMAND test_hotkeys_free)
set_tests_properties(test_hotkeys_free PROPERTIES TIMEOUT 30)
