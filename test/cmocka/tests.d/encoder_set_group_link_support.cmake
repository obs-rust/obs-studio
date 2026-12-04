# Keep the real private adapter available to standalone Rust-static tests.
# An archive leaves it unselected when the test never reaches the port, so the
# adapter's libobs core globals are not forced into every step test.
function(_encoder_set_group_link_support)
  get_directory_property(_targets BUILDSYSTEM_TARGETS)
  foreach(_target IN LISTS _targets)
    get_target_property(_links ${_target} LINK_LIBRARIES)
    if(_target MATCHES "^test_" AND "libobs_rust-static" IN_LIST _links)
      if(NOT TARGET obs-encoder-set-group-link-support)
        add_library(obs-encoder-set-group-link-support STATIC encoder-set-group-link-support.c)
        target_include_directories(
          obs-encoder-set-group-link-support
          PRIVATE "${CMAKE_SOURCE_DIR}" "${CMAKE_SOURCE_DIR}/libobs" "${CMAKE_BINARY_DIR}/config"
        )
        target_link_libraries(
          obs-encoder-set-group-link-support
          PRIVATE OBS::caption SIMDe::SIMDe Uthash::Uthash "$<$<PLATFORM_ID:Windows>:OBS::w32-pthreads>"
        )
      endif()
      target_link_libraries(${_target} PRIVATE obs-encoder-set-group-link-support)
    endif()
  endforeach()
endfunction()
cmake_language(DEFER CALL _encoder_set_group_link_support)
