# obs-nvenc: the DTS lead follows the final encoder configuration, custom
# options included. Builds the plugin's unity files directly, with the driver
# calls replaced, so it needs the NVENC headers but no GPU.
if(OS_LINUX AND TARGET obs-nvenc)
  find_package(FFnvcodec 12 REQUIRED)
  include("${CMAKE_SOURCE_DIR}/plugins/obs-nvenc/cmake/sources.cmake")
  obs_nvenc_sources(_nvenc_config_sources common)
  obs_nvenc_sources(_nvenc_config_linux linux)
  obs_nvenc_sources(_nvenc_config_cuda reference)
  # The test includes the core unity file itself.
  list(FILTER _nvenc_config_sources EXCLUDE REGEX "obs-nvenc[.]core")
  add_executable(
    test_nvenc_dts_config
    test_nvenc_dts_config.c
    ${_nvenc_config_sources}
    ${_nvenc_config_linux}
    ${_nvenc_config_cuda}
  )
  target_include_directories(
    test_nvenc_dts_config
    PRIVATE ${CMOCKA_INCLUDE_DIR} "${CMAKE_SOURCE_DIR}" "${CMAKE_SOURCE_DIR}/plugins/obs-nvenc"
  )
  target_link_libraries(
    test_nvenc_dts_config
    PRIVATE OBS::libobs OBS::opts-parser OBS::glad FFnvcodec::FFnvcodec ${CMOCKA_LIBRARIES}
  )
  add_dependencies(cmocka-tests test_nvenc_dts_config)
  add_test(test_nvenc_dts_config ${CMAKE_CURRENT_BINARY_DIR}/test_nvenc_dts_config)
endif()
