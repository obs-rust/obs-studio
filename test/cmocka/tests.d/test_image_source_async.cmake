# A scene's Image source decodes its picture on its own thread, so loading a
# scene collection does not wait for every picture; a slideshow's slides still
# decode at create. Loads the built image-source module and generates a large
# PNG. Needs core video, so it runs (under xvfb-run) on Linux and skips
# without a display.
if(OS_LINUX AND TARGET image-source AND TARGET OBS::libobs-opengl)
  add_executable(test_image_source_async test_image_source_async.c)
  target_compile_definitions(
    test_image_source_async
    PRIVATE
      GRAPHICS_MODULE_PATH="$<TARGET_FILE:OBS::libobs-opengl>"
      IMAGE_SOURCE_MODULE_PATH="$<TARGET_FILE:image-source>"
      IMAGE_SOURCE_DATA_PATH="${CMAKE_SOURCE_DIR}/plugins/image-source/data"
  )
  target_include_directories(test_image_source_async PRIVATE ${CMOCKA_INCLUDE_DIR})
  target_link_libraries(test_image_source_async PRIVATE OBS::libobs ZLIB::ZLIB ${CMOCKA_LIBRARIES})
  add_dependencies(test_image_source_async image-source libobs-opengl)
  add_dependencies(cmocka-tests test_image_source_async)
  # libobs finds its effect files relative to the working directory.
  add_test(NAME test_image_source_async COMMAND test_image_source_async WORKING_DIRECTORY "${OBS_OUTPUT_DIR}/$<CONFIG>")
  # It checks the size right after create: the asan pool runs it alone.
  set_tests_properties(test_image_source_async PROPERTIES TIMEOUT 120 RESOURCE_LOCK timing)
endif()
