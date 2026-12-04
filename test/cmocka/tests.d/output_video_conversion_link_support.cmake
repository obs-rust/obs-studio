# A Rust archive member can pull this getter into unrelated source-step tests.
# Keep the real private adapter in its own lazy archive, as the device-query
# and viewport link support do, so a consumer only pays for the member it
# references and no test target compiles the adapter itself.
function(_output_video_conversion_link_support)
  get_directory_property(_targets BUILDSYSTEM_TARGETS)
  foreach(_target IN LISTS _targets)
    get_target_property(_links ${_target} LINK_LIBRARIES)
    if(_target MATCHES "^test_" AND "libobs_rust-static" IN_LIST _links)
      if(NOT TARGET obs-output-video-conversion-link-support)
        add_library(obs-output-video-conversion-link-support STATIC output-video-conversion-link-support.c)
        target_include_directories(
          obs-output-video-conversion-link-support
          PRIVATE "${CMAKE_SOURCE_DIR}" "${CMAKE_SOURCE_DIR}/libobs" "${CMAKE_BINARY_DIR}/config"
        )
        target_link_libraries(
          obs-output-video-conversion-link-support
          PRIVATE OBS::caption Uthash::Uthash "$<$<PLATFORM_ID:Windows>:OBS::w32-pthreads>"
        )
      endif()
      target_link_libraries(${_target} PRIVATE obs-output-video-conversion-link-support)
    endif()
  endforeach()
endfunction()
cmake_language(DEFER CALL _output_video_conversion_link_support)
