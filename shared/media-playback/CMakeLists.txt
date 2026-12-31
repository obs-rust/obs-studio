cmake_minimum_required(VERSION 3.28...3.30)

find_package(FFmpeg 8.0 REQUIRED avcodec avdevice avutil avformat)

# The decoder and packet queue (media-playback/decode.h), the playback clock
# (media-playback/clock.h), the frame description
# (media-playback/frame-format.h), the requests to the media thread
# (media-playback/control.h), what it asks of FFmpeg when it opens and
# seeks (media-playback/open-options.h), the preload cache's playback
# cursor (media-playback/cursor.h), its thread's loop
# (media-playback/cache-thread.h), the media thread's loop
# (media-playback/media-thread.h), the frame pump
# (media-playback/frame-pump.h), the frame build
# (media-playback/frame-build.h), the open and the seek
# (media-playback/open-seek.h), the FFmpeg glue's order
# (media-playback/media-glue.h), the public lifecycle
# (media-playback/media-life.h) and the preload cache's public lifecycle
# (media-playback/cache-life.h), #7691. The hybrid backend links the Rust
# port and the C file with the decoder's FFmpeg calls; the C backend compiles
# the originals. Both are INTERFACE sources, as the rest of
# this library, so the unchanged tests get whichever backend is built.
add_library(media-decode INTERFACE)
add_library(OBS::media-decode ALIAS media-decode)
target_include_directories(media-decode INTERFACE "${CMAKE_CURRENT_SOURCE_DIR}")
target_link_libraries(media-decode INTERFACE FFmpeg::avcodec FFmpeg::avutil FFmpeg::avformat)
if(OBS_LIBOBS_BACKEND STREQUAL HYBRID)
  corrosion_import_crate(
    MANIFEST_PATH "${CMAKE_SOURCE_DIR}/Cargo.toml"
    CRATES obs-media-playback-plugin
    CRATE_TYPES staticlib
    PROFILE "${OBS_RUST_PROFILE}"
  )
  obs_serialize_cargo_build(obs-media-playback-plugin)
  target_sources(media-decode INTERFACE build/media-playback.decode-ffmpeg+.h.c)
  target_link_libraries(media-decode INTERFACE obs_media_playback_plugin-static)
  if(OS_LINUX)
    target_link_options(media-decode INTERFACE "LINKER:--exclude-libs,ALL")
  endif()
else()
  target_sources(
    media-decode
    INTERFACE
      build/media-playback.decode+.h.c
      build/media-playback.clock+.h.c
      build/media-playback.frame-format+.h.c
      build/media-playback.control+.h.c
      build/media-playback.open-options+.h.c
      build/media-playback.cursor+.h.c
      build/media-playback.cache-thread+.h.c
      build/media-playback.media-thread+.h.c
      build/media-playback.frame-pump+.h.c
      build/media-playback.frame-build+.h.c
      build/media-playback.open-seek+.h.c
      build/media-playback.media-glue+.h.c
      build/media-playback.media-life+.h.c
      build/media-playback.cache-life+.h.c
  )
endif()

add_library(media-playback INTERFACE)
add_library(OBS::media-playback ALIAS media-playback)

# Unity groups (BUILD.md), compiled in each target that links this library:
# build/media-playback.<name>+.h.c #includes the implementation files
# (media-playback/foo.c.h) behind one precompiled header per group.
target_sources(
  media-playback
  INTERFACE
    build/media-playback.cache+.h.c
    build/media-playback.core+.h.c
    media-playback/cache.h
    media-playback/cache-life.h
    media-playback/cache-thread.h
    media-playback/clock.h
    media-playback/closest-format.h
    media-playback/control.h
    media-playback/cursor.h
    media-playback/decode.h
    media-playback/frame-build.h
    media-playback/frame-format.h
    media-playback/frame-pump.h
    media-playback/media-playback.h
    media-playback/media.h
    media-playback/media-glue.h
    media-playback/media-life.h
    media-playback/media-thread.h
    media-playback/network-timeout.h
    media-playback/open-options.h
    media-playback/open-seek.h
    media-playback/platform-decode-ffmpeg.h
    media-playback/platform-media-ffmpeg.h
)

target_include_directories(media-playback INTERFACE "${CMAKE_CURRENT_SOURCE_DIR}")

target_link_libraries(
  media-playback
  INTERFACE OBS::media-decode FFmpeg::avcodec FFmpeg::avdevice FFmpeg::avutil FFmpeg::avformat
)
