# The high contrast query of the frontend on Linux and FreeBSD against a fake
# desktop portal that hangs (#7791). Needs Qt DBus and dbus-daemon at run time
# (skips with 77 without it), but no display and no frontend build.
if(OS_LINUX)
  find_package(Qt6 QUIET COMPONENTS Core DBus)
  if(TARGET Qt6::DBus)
    add_executable(
      test_portal_contrast
      test_portal_contrast.cpp
      "${CMAKE_SOURCE_DIR}/frontend/utility/hosts/posix/portal-contrast.hpp"
    )
    target_include_directories(
      test_portal_contrast
      PRIVATE ${CMOCKA_INCLUDE_DIR} "${CMAKE_SOURCE_DIR}/frontend/utility/hosts/posix"
    )
    target_link_libraries(test_portal_contrast PRIVATE Qt6::Core Qt6::DBus ${CMOCKA_LIBRARIES})
    add_dependencies(cmocka-tests test_portal_contrast)
    add_test(test_portal_contrast ${CMAKE_CURRENT_BINARY_DIR}/test_portal_contrast)
    set_tests_properties(test_portal_contrast PROPERTIES SKIP_RETURN_CODE 77 TIMEOUT 120)
  endif()
endif()
