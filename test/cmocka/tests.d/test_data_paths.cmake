# Actual public API characterization, against hybrid and C-reference libobs.
add_executable(test_data_paths test_data_paths.c)
target_link_libraries(test_data_paths PRIVATE OBS::libobs OBS::native-test-cmocka)
add_dependencies(cmocka-tests test_data_paths)
if(OS_LINUX AND OBS_XVFB_RUN_REAL)
  add_test(NAME test_data_paths COMMAND "${OBS_XVFB_RUN_REAL}" -a $<TARGET_FILE:test_data_paths>)
else()
  add_test(NAME test_data_paths COMMAND test_data_paths)
endif()

# The direct C fixture observes allocation identity and list order on every host.
add_executable(test_data_paths_storage test_data_paths_storage.c)
target_include_directories(
  test_data_paths_storage
  PRIVATE "${CMAKE_SOURCE_DIR}" "${CMAKE_SOURCE_DIR}/libobs" "${CMAKE_SOURCE_DIR}/deps/libcaption"
)
target_link_libraries(test_data_paths_storage PRIVATE OBS::libobs OBS::native-test-cmocka Uthash::Uthash)
add_dependencies(cmocka-tests test_data_paths_storage)
add_test(NAME test_data_paths_storage COMMAND test_data_paths_storage)
