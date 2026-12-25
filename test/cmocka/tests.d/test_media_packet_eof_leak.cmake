# Registered once in ../build/test-graph.d; both native consumers use that graph.
if(TARGET OBS::libobs AND TARGET FFmpeg::avformat)
  find_package(FFmpeg 8.0 REQUIRED avdevice)
endif()
set(HAVE_MEDIA_PACKET_TEST_SDK FALSE)
if(TARGET OBS::libobs AND TARGET FFmpeg::avformat)
  set(HAVE_MEDIA_PACKET_TEST_SDK TRUE)
  # test_media_live_probe_and_scale links the decoder of the backend built.
  if(NOT TARGET OBS::media-decode)
    add_subdirectory("${CMAKE_SOURCE_DIR}/shared/media-playback" "${CMAKE_BINARY_DIR}/shared/media-playback")
  endif()
endif()
