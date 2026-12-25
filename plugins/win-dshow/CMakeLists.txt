cmake_minimum_required(VERSION 3.28...3.30)

find_package(FFmpeg 8.0 REQUIRED avcodec avutil)

add_library(win-dshow MODULE)
add_library(OBS::dshow ALIAS win-dshow)

# The C++ TUs including the libobs headers report the nameless unions C4201 at
# /W4; the same per-target exemption as the other product C++ targets (#2626).
obs_msvc_exempt_c4201(win-dshow)

if(NOT TARGET OBS::tiny-nv12-scale)
  add_subdirectory("${CMAKE_SOURCE_DIR}/shared/obs-tiny-nv12-scale" obs-tiny-nv12-scale)
endif()

if(NOT TARGET OBS::shared-memory-queue)
  add_subdirectory("${CMAKE_SOURCE_DIR}/shared/obs-shared-memory-queue" obs-shared-memory-queue)
endif()

if(NOT TARGET OBS::libdshowcapture)
  add_subdirectory("${CMAKE_SOURCE_DIR}/deps/libdshowcapture" libdshowcapture)
endif()
libdshowcapture_relax_clang_warnings()

if(NOT TARGET OBS::winhandle)
  add_subdirectory("${CMAKE_SOURCE_DIR}/libobs" "${CMAKE_BINARY_DIR}/libobs")
endif()

target_sources(
  win-dshow
  PRIVATE
    build/win-dshow.windows+.hpp.cpp
    build/win-dshow.decode-windows+.h.c
    dshow-dialogs.h
    dshow-rotation.h
    encode-dstr.hpp
    ffmpeg-decode.h
)

configure_file(cmake/windows/obs-module.rc.in win-dshow.rc)
target_sources(win-dshow PRIVATE win-dshow.rc)

target_link_libraries(
  win-dshow
  PRIVATE
    OBS::libobs
    OBS::w32-pthreads
    OBS::libdshowcapture
    OBS::tiny-nv12-scale
    OBS::shared-memory-queue
    OBS::winhandle
    FFmpeg::avcodec
    FFmpeg::avutil
    strmiids
    winmm
)

add_subdirectory(virtualcam-module)

if(TARGET OBS::virtualcam AND TARGET OBS::virtualcam-guid)
  target_sources(win-dshow PRIVATE build/win-dshow.virtualcam-windows+.h.c)
  target_link_libraries(win-dshow PRIVATE OBS::virtualcam-guid ole32)
  target_compile_definitions(win-dshow PRIVATE VIRTUALCAM_AVAILABLE)

  add_dependencies(win-dshow obs-virtualcam-module)
endif()

set_target_properties_obs(win-dshow PROPERTIES FOLDER plugins/win-dshow PREFIX "")
