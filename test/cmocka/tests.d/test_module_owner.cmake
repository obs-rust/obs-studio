# The owning module of each source, output, encoder and service instance
# (obs-rust/obs-studio#5879). Loads its own fixture module, which registers
# one type of each kind, a versioned source and a post-load source.
if(CMAKE_SYSTEM_NAME STREQUAL "Linux")
  add_library(owner_module_stub MODULE owner_module_stub.c)
  target_link_libraries(owner_module_stub PRIVATE OBS::libobs)
  set_target_properties(owner_module_stub PROPERTIES PREFIX "")

  add_executable(test_module_owner test_module_owner.c)
  target_include_directories(test_module_owner PRIVATE ${CMOCKA_INCLUDE_DIR})
  target_compile_definitions(test_module_owner PRIVATE OWNER_STUB_PATH="$<TARGET_FILE:owner_module_stub>")
  target_link_libraries(test_module_owner PRIVATE OBS::libobs OBS::caption Uthash::Uthash ${CMOCKA_LIBRARIES})
  add_dependencies(test_module_owner owner_module_stub)
  add_dependencies(cmocka-tests test_module_owner)
  add_test(NAME test_module_owner COMMAND test_module_owner)
  set_tests_properties(test_module_owner PROPERTIES TIMEOUT 30)
endif()
