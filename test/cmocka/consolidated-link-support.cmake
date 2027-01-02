# Consolidated deferred link-support registration for standalone Rust-static
# cmocka tests (#6580). Replaces 175 per-file tests.d/*_link_support.cmake
# DEFER hooks (which each scanned all BUILDSYSTEM_TARGETS and injected ~110
# adapter .c files directly into ~96 executables) with a single deferred pass
# and demand-linked STATIC archives compiled once per build.
include_guard(GLOBAL)
include("${CMAKE_CURRENT_LIST_DIR}/write-if-different.cmake")
include("${CMAKE_CURRENT_LIST_DIR}/rust-static-link-support.cmake")

function(_obs_link_support_gen_include output_var filename libobs_rel)
  if(NOT EXISTS "${CMAKE_SOURCE_DIR}/${libobs_rel}")
    set(${output_var} "" PARENT_SCOPE)
    return()
  endif()
  set(_out "${CMAKE_CURRENT_BINARY_DIR}/${filename}")
  obs_test_write_file("${_out}" "#include \"${libobs_rel}\"\n")
  set(${output_var} "${_out}" PARENT_SCOPE)
endfunction()

function(
  _obs_link_support_gen_replace
  output_var
  filename
  libobs_rel
  old_inc
  new_inc
  prefix
)
  set(_src "${CMAKE_SOURCE_DIR}/${libobs_rel}")
  if(NOT EXISTS "${_src}")
    set(${output_var} "" PARENT_SCOPE)
    return()
  endif()
  set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS "${_src}")
  file(READ "${_src}" _body)
  string(REPLACE "${old_inc}" "${new_inc}" _body "${_body}")
  set(_out "${CMAKE_CURRENT_BINARY_DIR}/${filename}")
  obs_test_write_file("${_out}" "${prefix}${_body}")
  set(${output_var} "${_out}" PARENT_SCOPE)
endfunction()

function(_obs_apply_consolidated_link_support)
  set(_cmocka_dir "${CMAKE_CURRENT_SOURCE_DIR}")

  # Single scan of BUILDSYSTEM_TARGETS for all Rust-static consumers.
  get_directory_property(_targets BUILDSYSTEM_TARGETS)
  set(_rust_consumers)
  foreach(_target IN LISTS _targets)
    get_target_property(_type ${_target} TYPE)
    if(NOT _type STREQUAL "EXECUTABLE")
      continue()
    endif()
    get_target_property(_links ${_target} LINK_LIBRARIES)
    if("libobs_rust-static" IN_LIST _links)
      list(APPEND _rust_consumers "${_target}")
    endif()
  endforeach()

  # 1. Per-target hotkey overrides (require each fixture's -Dobs=hotkey_test_obs
  #    / -Dobs=inject_test_obs compile definitions, so they remain per-target).
  if(TARGET libobs_rust-static)
    foreach(
      _target
      IN
      ITEMS
        test_hotkey_background_enum
        test_hotkey_background_press
        test_hotkey_background_trigger
        test_hotkey_binding_press_steps
        test_hotkey_getters_characterization
        test_hotkey_load
        test_hotkey_pair_steps
        test_hotkey_press_steps
        test_hotkey_unregister_entry
        test_portal_shortcuts
        test_wayland_hotkeys
    )
      if(TARGET ${_target})
        target_compile_definitions(
          ${_target}
          PRIVATE
            obs_hotkey_enable_background_press=obs_hotkey_background_press_request
            obs_hotkey_combination_get_background_trigger=obs_hotkey_background_trigger_request
            obs_hotkeys_background_status_changed=obs_hotkeys_background_status_request
        )
        get_target_property(_links ${_target} LINK_LIBRARIES)
        if("libobs_rust-static" IN_LIST _links)
          get_target_property(_sources ${_target} SOURCES)
          get_target_property(_graph_sources ${_target} OBS_NATIVE_TEST_GRAPH_SOURCES)
          foreach(
            _hk_file
            IN
            ITEMS
              hotkey-background-press-link-support.c
              hotkey-background-trigger-link-support.c
              hotkeys-background-status-link-support.c
          )
            set(_adapter "${_cmocka_dir}/${_hk_file}")
            set(_graph_adapter "test/cmocka/${_hk_file}")
            if(NOT _adapter IN_LIST _sources AND NOT _graph_adapter IN_LIST _graph_sources)
              target_sources(${_target} PRIVATE "${_adapter}")
            endif()
          endforeach()
        endif()
      endif()
    endforeach()

    foreach(
      _target
      IN
      ITEMS
        test_hotkey_background_enum
        test_hotkey_binding_press_steps
        test_hotkey_getters_characterization
        test_hotkey_load
        test_hotkey_pair_steps
        test_hotkey_press_steps
        test_portal_shortcuts
        test_wayland_hotkeys
    )
      if(TARGET ${_target})
        get_target_property(_links ${_target} LINK_LIBRARIES)
        if("libobs_rust-static" IN_LIST _links)
          get_target_property(_sources ${_target} SOURCES)
          get_target_property(_graph_sources ${_target} OBS_NATIVE_TEST_GRAPH_SOURCES)
          set(_adapter "${_cmocka_dir}/hotkey-enum-link-support.c")
          set(_graph_adapter "test/cmocka/hotkey-enum-link-support.c")
          if(NOT _adapter IN_LIST _sources AND NOT _graph_adapter IN_LIST _graph_sources)
            target_sources(${_target} PRIVATE "${_adapter}")
          endif()
        endif()
      endif()
    endforeach()

    if(TARGET test_hotkey_inject_entry)
      get_target_property(_links test_hotkey_inject_entry LINK_LIBRARIES)
      if("libobs_rust-static" IN_LIST _links)
        get_target_property(_sources test_hotkey_inject_entry SOURCES)
        get_target_property(_graph_sources test_hotkey_inject_entry OBS_NATIVE_TEST_GRAPH_SOURCES)
        set(_adapter "${_cmocka_dir}/hotkey-inject-entry-link-support.c")
        set(_graph_adapter "test/cmocka/hotkey-inject-entry-link-support.c")
        if(NOT _adapter IN_LIST _sources AND NOT _graph_adapter IN_LIST _graph_sources)
          target_sources(test_hotkey_inject_entry PRIVATE "${_adapter}")
        endif()
      endif()
    endif()
  endif()

  if(TARGET test_portal_shortcuts)
    get_target_property(_sources test_portal_shortcuts SOURCES)
    get_target_property(_graph_sources test_portal_shortcuts OBS_NATIVE_TEST_GRAPH_SOURCES)
    set(_adapter "${_cmocka_dir}/hotkey-background-error-link-support.c")
    set(_graph_adapter "test/cmocka/hotkey-background-error-link-support.c")
    if(NOT _adapter IN_LIST _sources AND NOT _graph_adapter IN_LIST _graph_sources)
      target_sources(test_portal_shortcuts PRIVATE "${_adapter}")
    endif()
  endif()

  if(NOT _rust_consumers)
    return()
  endif()

  # 2. Generate content-preserved C wrappers for libobs/*-fields.c.h adapters.
  set(_gen_real_sources)
  foreach(
    _pair
    IN
    ITEMS
      "depth-dispatch-link-support.c;libobs/obs-depth-dispatch-fields.c.h"
      "graphics-stencil-link-support.c;libobs/graphics/graphics-stencil-adapter.c.h"
      "timer-dispatch-link-support.c;libobs/obs-timer-dispatch-fields.c.h"
      "timer-range-dispatch-link-support.c;libobs/obs-timer-range-dispatch-fields.c.h"
      "vertexbuffer-access-link-support.c;libobs/obs-vertexbuffer-access-fields.c.h"
  )
    list(GET _pair 0 _out_name)
    list(GET _pair 1 _libobs_rel)
    _obs_link_support_gen_include(_gen_path "${_out_name}" "${_libobs_rel}")
    if(_gen_path)
      list(APPEND _gen_real_sources "${_gen_path}")
    endif()
  endforeach()

  foreach(
    _pair
    IN
    ITEMS
      "canvas-set-name-link-support.c;libobs/obs-canvas-set-name-fields.c.h"
      "enum-scenes-fields.c;libobs/obs-enum-scenes-fields.c.h"
      "get-audio-fields.c;libobs/obs-get-audio-fields.c.h"
      "get-main-canvas-fields.c;libobs/obs-get-main-canvas-fields.c.h"
      "get-output-source-fields.c;libobs/obs-get-output-source-fields.c.h"
      "scene-from-source-fields.c;libobs/obs-scene-from-source-fields.c.h"
      "set-output-source-fields.c;libobs/obs-set-output-source-fields.c.h"
      "source-enabled-setter-link-support.c;libobs/obs-source-enabled-setter-fields.c.h"
      "video-level-queries-fields.c;libobs/obs-video-level-queries-fields.c.h"
  )
    list(GET _pair 0 _out_name)
    list(GET _pair 1 _libobs_rel)
    _obs_link_support_gen_replace(
      _gen_path
      "${_out_name}"
      "${_libobs_rel}"
      "#include \"libobs/build/libobs.pch.h\""
      "#include \"obs-internal.h\""
      ""
    )
    if(_gen_path)
      list(APPEND _gen_real_sources "${_gen_path}")
    endif()
  endforeach()

  foreach(
    _pair
    IN
    ITEMS
      "scene-create-fields.c;libobs/obs-scene-create-fields.c.h"
      "scene-item-locked-fields.c;libobs/obs-scene-item-locked-fields.c.h"
      "scene-item-select-fields.c;libobs/obs-scene-item-select-fields.c.h"
      "scene-lookup-link-support.c;libobs/obs-scene-lookup-fields.c.h"
  )
    list(GET _pair 0 _out_name)
    list(GET _pair 1 _libobs_rel)
    _obs_link_support_gen_replace(
      _gen_path
      "${_out_name}"
      "${_libobs_rel}"
      "#include \"libobs/build/libobs.pch.h\""
      "#include \"obs-internal.h\"\n#include \"obs-scene.h\""
      ""
    )
    if(_gen_path)
      list(APPEND _gen_real_sources "${_gen_path}")
    endif()
  endforeach()

  foreach(
    _pair
    IN
    ITEMS
      "texture-cube-access-link-support.c;libobs/obs-cubetexture-access-fields.c.h"
      "shader-param-introspection-link-support.c;libobs/obs-shader-param-introspection-fields.c.h"
      "texture-metadata-link-support.c;libobs/obs-texture-metadata-fields.c.h"
      "voltexture-metadata-link-support.c;libobs/obs-voltexture-metadata-fields.c.h"
  )
    list(GET _pair 0 _out_name)
    list(GET _pair 1 _libobs_rel)
    _obs_link_support_gen_replace(
      _gen_path
      "${_out_name}"
      "${_libobs_rel}"
      "#include \"libobs/build/libobs.pch.h\""
      "#include \"graphics/graphics-internal.h\"\n#include \"util/base.h\""
      ""
    )
    if(_gen_path)
      list(APPEND _gen_real_sources "${_gen_path}")
    endif()
  endforeach()

  _obs_link_support_gen_replace(
    _push_enable_gen
    "source-push-to-enable-link-support.c"
    "libobs/obs-source-push-to-enable-fields.c.h"
    "#include \"libobs/build/libobs.pch.h\""
    "#include \"obs-internal.h\""
    "#include \"obs-source-push-to-enable.h\"\n"
  )
  if(_push_enable_gen)
    list(APPEND _gen_real_sources "${_push_enable_gen}")
  endif()

  # 3. Consolidated real-adapter STATIC archive (compiled ONCE, demand-linked).
  if(NOT TARGET obs-rust-test-link-support)
    set(_real_sources ${_gen_real_sources})
    foreach(
      _src_name
      IN
      ITEMS
        "base-effect-link-support.c"
        "blend-entrypoints-link-support.c"
        "canvas-move-link-support.c"
        "canvas-ref-link-support.c"
        "canvas-scene-link-support.c"
        "canvas-signals-link-support.c"
        "core-main-rendered-callbacks-link-support.c"
        "core-monitoring-device-link-support.c"
        "core-output-protocol-registry-link-support.c"
        "core-private-data-link-support.c"
        "core-tick-callbacks-link-support.c"
        "encoder-clear-roi-link-support.c"
        "encoder-configuration-link-support.c"
        "encoder-defaults-link-support.c"
        "encoder-error-ownership-link-support.c"
        "encoder-extra-data-link-support.c"
        "encoder-fps-override-link-support.c"
        "encoder-init-lock-link-support.c"
        "encoder-loop-state-link-support.c"
        "encoder-media-getters-link-support.c"
        "encoder-media-link-support.c"
        "encoder-module-link-support.c"
        "encoder-priming-samples-link-support.c"
        "encoder-properties-link-support.c"
        "encoder-refcounts-link-support.c"
        "encoder-registry-query-link-support.c"
        "encoder-reroute-link-support.c"
        "encoder-set-group-link-support.c"
        "encoder-set-name-link-support.c"
        "encoder-settings-link-support.c"
        "encoder-state-link-support.c"
        "encoder-timebase-link-support.c"
        "encoder-type-info-link-support.c"
        "encoder-video-request-link-support.c"
        "gpu-metadata-link-support.c"
        "graphics-device-load-link-support.c"
        "graphics-effect-file-link-support.c"
        "graphics-render-target-setters-link-support.c"
        "graphics-samplerstate-lifecycle-link-support.c"
        "graphics-shader-matrix-queries-link-support.c"
        "graphics-target-size-link-support.c"
        "graphics-texture-copy-link-support.c"
        "graphics-viewport-link-support.c"
        "image-orientation-link-support.c"
        "indexbuffer-create-link-support.c"
        "matrix-entrypoints-link-support.c"
        "module-init-link-support.c"
        "module-load-metadata-link-support.c"
        "module-post-load-link-support.c"
        "object-ref-link-support.c"
        "output-active-link-support.c"
        "output-caption-queue-link-support.c"
        "output-congestion-link-support.c"
        "output-connect-time-link-support.c"
        "output-conversion-callbacks-link-support.c"
        "output-enum-types-with-protocol-link-support.c"
        "output-frames-dropped-link-support.c"
        "output-last-error-link-support.c"
        "output-mixer-setters-link-support.c"
        "output-module-link-support.c"
        "output-properties-link-support.c"
        "output-reconnect-callback-link-support.c"
        "output-reconnect-settings-link-support.c"
        "output-reconnecting-link-support.c"
        "output-set-media-link-support.c"
        "output-settings-link-support.c"
        "output-size-getters-link-support.c"
        "output-strong-ref-link-support.c"
        "output-total-bytes-link-support.c"
        "output-total-frames-link-support.c"
        "output-type-info-link-support.c"
        "output-video-conversion-link-support.c"
        "output-video-encoder-getter-link-support.c"
        "output-weak-lifetime-link-support.c"
        "perspective-link-support.c"
        "present-entrypoints-link-support.c"
        "raster-entrypoints-link-support.c"
        "scene-color-space-link-support.c"
        "scene-group-resize-defer-link-support.c"
        "scene-item-audio-actions-link-support.c"
        "scene-item-blending-method-link-support.c"
        "scene-item-blending-mode-link-support.c"
        "scene-item-group-scene-link-support.c"
        "scene-item-set-visibility-link-support.c"
        "scene-item-visible-link-support.c"
        "scene-ref-link-support.c"
        "service-context-getters-link-support.c"
        "service-handler-getters-link-support.c"
        "shader-params-link-support.c"
        "source-async-compensation-link-support.c"
        "source-async-decoupled-link-support.c"
        "source-async-rotation-link-support.c"
        "source-audio-active-setter-link-support.c"
        "source-audio-mixers-getter-link-support.c"
        "source-canvas-getter-link-support.c"
        "source-caption-callback-link-support.c"
        "source-default-flags-link-support.c"
        "source-deinterlace-texture-link-support.c"
        "source-filter-backup-link-support.c"
        "source-filter-count-link-support.c"
        "source-filter-index-link-support.c"
        "source-handler-getter-link-support.c"
        "source-hidden-setter-link-support.c"
        "source-icon-type-link-support.c"
        "source-interaction-link-support.c"
        "source-media-getter-link-support.c"
        "source-missing-files-getter-link-support.c"
        "source-module-link-support.c"
        "source-name-link-support.c"
        "source-properties-link-support.c"
        "source-push-query-link-stubs.c"
        "source-type-data-link-support.c"
        "source-type-enum-link-support.c"
        "source-type-id-link-support.c"
        "source-type-info-link-support.c"
        "source-weak-predicates-link-support.c"
        "vertexbuffer-create-link-support.c"
        "video-scale-effects-link-support.c"
        "viewport-entrypoints-link-support.c"
        "weak-object-expired-link-support.c"
        "weak-object-refs-link-support.c"
    )
      if(EXISTS "${_cmocka_dir}/${_src_name}")
        list(APPEND _real_sources "${_cmocka_dir}/${_src_name}")
      endif()
    endforeach()
    add_library(obs-rust-test-link-support STATIC EXCLUDE_FROM_ALL ${_real_sources})
    set_target_properties(obs-rust-test-link-support PROPERTIES UNITY_BUILD OFF)
    target_include_directories(
      obs-rust-test-link-support
      PRIVATE "${CMAKE_SOURCE_DIR}" "${CMAKE_SOURCE_DIR}/libobs" "${CMAKE_BINARY_DIR}/config"
    )
    if(TARGET OBS::libobs)
      target_include_directories(
        obs-rust-test-link-support
        PRIVATE "$<TARGET_PROPERTY:OBS::libobs,INTERFACE_INCLUDE_DIRECTORIES>"
      )
    endif()
    foreach(_dep IN ITEMS OBS::caption Uthash::Uthash SIMDe::SIMDe)
      if(TARGET ${_dep})
        target_link_libraries(obs-rust-test-link-support PRIVATE ${_dep})
      endif()
    endforeach()
    if(TARGET OBS::w32-pthreads)
      target_link_libraries(obs-rust-test-link-support PRIVATE "$<$<PLATFORM_ID:Windows>:OBS::w32-pthreads>")
    endif()
  endif()

  # 4. FFmpeg real-adapter STATIC archive (compiled ONCE when FFmpeg targets exist).
  set(_ffmpeg_support_target "")
  if(TARGET FFmpeg::avcodec AND TARGET FFmpeg::avformat AND TARGET FFmpeg::avutil)
    if(NOT TARGET obs-rust-test-ffmpeg-link-support)
      _obs_link_support_gen_replace(
        _ffmpeg_init_gen
        "ffmpeg-image-init-link-support.c"
        "libobs/graphics/graphics-ffmpeg-init-adapter.c.h"
        "#include \"build/libobs-media.pch.h\""
        ""
        "#include <errno.h>\n#include <inttypes.h>\n#include <string.h>\n#include \"util/base.h\"\n#include <libavcodec/avcodec.h>\n#include <libavformat/avformat.h>\n#include \"graphics/graphics.h\"\n#include \"graphics/graphics-ffmpeg-orient.h\"\n#include \"graphics/graphics-ffmpeg-init-private.h\"\n"
      )
      set(_ffmpeg_sources)
      if(_ffmpeg_init_gen)
        list(APPEND _ffmpeg_sources "${_ffmpeg_init_gen}")
      endif()
      if(EXISTS "${CMAKE_SOURCE_DIR}/libobs/build/libobs.image-decode-adapter+.h.c")
        list(APPEND _ffmpeg_sources "${CMAKE_SOURCE_DIR}/libobs/build/libobs.image-decode-adapter+.h.c")
      endif()
      if(TARGET FFmpeg::swresample AND EXISTS "${_cmocka_dir}/audio-resampler-kernel-link-support.c")
        list(APPEND _ffmpeg_sources "${_cmocka_dir}/audio-resampler-kernel-link-support.c")
      endif()
      add_library(obs-rust-test-ffmpeg-link-support STATIC EXCLUDE_FROM_ALL ${_ffmpeg_sources})
      set_target_properties(obs-rust-test-ffmpeg-link-support PROPERTIES UNITY_BUILD OFF)
      target_include_directories(
        obs-rust-test-ffmpeg-link-support
        PRIVATE "${CMAKE_SOURCE_DIR}" "${CMAKE_SOURCE_DIR}/libobs" "${CMAKE_BINARY_DIR}/config"
      )
      target_link_libraries(obs-rust-test-ffmpeg-link-support PRIVATE FFmpeg::avcodec FFmpeg::avformat FFmpeg::avutil)
      if(TARGET FFmpeg::swresample)
        target_link_libraries(obs-rust-test-ffmpeg-link-support PRIVATE FFmpeg::swresample)
      endif()
      foreach(_dep IN ITEMS OBS::caption Uthash::Uthash SIMDe::SIMDe)
        if(TARGET ${_dep})
          target_link_libraries(obs-rust-test-ffmpeg-link-support PRIVATE ${_dep})
        endif()
      endforeach()
      if(TARGET OBS::w32-pthreads)
        target_link_libraries(obs-rust-test-ffmpeg-link-support PRIVATE "$<$<PLATFORM_ID:Windows>:OBS::w32-pthreads>")
      endif()
    endif()
    set(_ffmpeg_support_target obs-rust-test-ffmpeg-link-support)
  endif()

  # 5. Generated obs-core-modules matcher STATIC archive.
  set(_core_modules_support_target "")
  if(TARGET OBS::libobs-core-modules)
    if(NOT TARGET obs-rust-test-core-modules-link-support)
      get_target_property(_core_modules OBS::libobs-core-modules ALIASED_TARGET)
      if(NOT _core_modules)
        set(_core_modules OBS::libobs-core-modules)
      endif()
      get_target_property(_core_sources ${_core_modules} SOURCES)
      list(FILTER _core_sources INCLUDE REGEX "obs-core-modules\\.c$")
      if(_core_sources)
        set_source_files_properties(${_core_sources} PROPERTIES GENERATED TRUE)
        add_library(obs-rust-test-core-modules-link-support STATIC EXCLUDE_FROM_ALL ${_core_sources})
        target_include_directories(obs-rust-test-core-modules-link-support PRIVATE "${CMAKE_SOURCE_DIR}/libobs")
        set_target_properties(
          obs-rust-test-core-modules-link-support
          PROPERTIES POSITION_INDEPENDENT_CODE TRUE UNITY_BUILD OFF
        )
      endif()
    endif()
    if(TARGET obs-rust-test-core-modules-link-support)
      set(_core_modules_support_target obs-rust-test-core-modules-link-support)
    endif()
  endif()

  # 6. source-update-properties real adapters + host libs (separate lazy members).
  set(_gio_target "")
  if(TARGET gio::gio)
    find_package(PkgConfig REQUIRED)
    pkg_check_modules(_obs_link_support_gio REQUIRED IMPORTED_TARGET gio-2.0 glib-2.0 gobject-2.0)
    set(_gio_target PkgConfig::_obs_link_support_gio)
  endif()

  set(_source_update_props_target "")
  if(
    EXISTS "${_cmocka_dir}/source-update-properties-link-support.c"
    AND EXISTS "${_cmocka_dir}/source-update-properties-base-log-link-support.c"
    AND EXISTS "${_cmocka_dir}/source-update-properties-base-crash-link-support.c"
  )
    if(NOT TARGET obs-rust-test-source-update-props-link-support)
      add_library(
        obs-rust-test-source-update-props-link-support
        STATIC
        EXCLUDE_FROM_ALL
        "${_cmocka_dir}/source-update-properties-link-support.c"
        "${_cmocka_dir}/source-update-properties-base-log-link-support.c"
        "${_cmocka_dir}/source-update-properties-base-crash-link-support.c"
      )
      set_target_properties(obs-rust-test-source-update-props-link-support PROPERTIES UNITY_BUILD OFF)
      target_include_directories(
        obs-rust-test-source-update-props-link-support
        PRIVATE "${CMAKE_SOURCE_DIR}" "${CMAKE_SOURCE_DIR}/libobs" "${CMAKE_BINARY_DIR}/config"
      )
      foreach(
        _dep
        IN
        ITEMS OBS::caption Uthash::Uthash SIMDe::SIMDe LibUUID::LibUUID ${_gio_target}
      )
        if(_dep AND TARGET ${_dep})
          target_link_libraries(obs-rust-test-source-update-props-link-support PRIVATE ${_dep})
        endif()
      endforeach()
      if(TARGET OBS::w32-pthreads)
        target_link_libraries(
          obs-rust-test-source-update-props-link-support
          PRIVATE "$<$<PLATFORM_ID:Windows>:OBS::w32-pthreads>"
        )
      endif()
      target_link_libraries(
        obs-rust-test-source-update-props-link-support
        PRIVATE "$<$<PLATFORM_ID:Windows>:Rpcrt4;winmm>"
      )
    endif()
    set(_source_update_props_target obs-rust-test-source-update-props-link-support)
  endif()

  # 7. Non-conflicting abort-only fallback stubs archive (compiled ONCE, placed
  #    last so real adapters and fixture-owned definitions always win).
  set(_stubs_support_target "")
  set(_stub_sources)
  foreach(
    _src_name
    IN
    ITEMS
      "core-texture-activity-link-stubs.c"
      "module-name-lookup-link-stubs.c"
      "object-validity-query-link-stubs.c"
      "scene-group-query-link-stubs.c"
      "scene-item-parent-getter-link-stub.c"
      "scene-item-transition-getter-link-stub.c"
      "source-async-flag-getter-link-stubs.c"
      "source-audio-active-link-stubs.c"
      "source-base-size-link-stubs.c"
      "source-boolean-query-link-stubs.c"
      "source-deinterlace-getter-link-stubs.c"
      "source-filter-relationship-getter-link-stubs.c"
      "source-identity-getter-link-stubs.c"
      "source-state-getter-link-stubs.c"
  )
    if(EXISTS "${_cmocka_dir}/${_src_name}")
      list(APPEND _stub_sources "${_cmocka_dir}/${_src_name}")
    endif()
  endforeach()
  if(_stub_sources)
    if(NOT TARGET obs-rust-test-stubs-link-support)
      add_library(obs-rust-test-stubs-link-support STATIC EXCLUDE_FROM_ALL ${_stub_sources})
      set_target_properties(obs-rust-test-stubs-link-support PROPERTIES UNITY_BUILD OFF)
      target_include_directories(
        obs-rust-test-stubs-link-support
        PRIVATE "${CMAKE_SOURCE_DIR}" "${CMAKE_SOURCE_DIR}/libobs" "${CMAKE_BINARY_DIR}/config"
      )
      foreach(_dep IN ITEMS OBS::caption Uthash::Uthash SIMDe::SIMDe)
        if(TARGET ${_dep})
          target_link_libraries(obs-rust-test-stubs-link-support PRIVATE ${_dep})
        endif()
      endforeach()
      if(TARGET OBS::w32-pthreads)
        target_link_libraries(obs-rust-test-stubs-link-support PRIVATE "$<$<PLATFORM_ID:Windows>:OBS::w32-pthreads>")
      endif()
    endif()
    set(_stubs_support_target obs-rust-test-stubs-link-support)
  endif()

  # 8. Conflict-isolated scoped archives (scene source real vs stubs, source log
  #    stub, and scene/source/service platform stubs).
  if(EXISTS "${_cmocka_dir}/scene-source-getter-link-support.c" AND NOT TARGET obs-rust-test-scene-source-real)
    add_library(
      obs-rust-test-scene-source-real
      STATIC
      EXCLUDE_FROM_ALL
      "${_cmocka_dir}/scene-source-getter-link-support.c"
    )
    set_target_properties(obs-rust-test-scene-source-real PROPERTIES UNITY_BUILD OFF)
    target_include_directories(
      obs-rust-test-scene-source-real
      PRIVATE "${CMAKE_SOURCE_DIR}" "${CMAKE_SOURCE_DIR}/libobs" "${CMAKE_BINARY_DIR}/config"
    )
    foreach(_dep IN ITEMS OBS::caption Uthash::Uthash SIMDe::SIMDe)
      if(TARGET ${_dep})
        target_link_libraries(obs-rust-test-scene-source-real PRIVATE ${_dep})
      endif()
    endforeach()
    if(TARGET OBS::w32-pthreads)
      target_link_libraries(obs-rust-test-scene-source-real PRIVATE "$<$<PLATFORM_ID:Windows>:OBS::w32-pthreads>")
    endif()
  endif()

  if(EXISTS "${_cmocka_dir}/scene-source-getter-link-stubs.c" AND NOT TARGET obs-rust-test-scene-source-stubs)
    add_library(
      obs-rust-test-scene-source-stubs
      STATIC
      EXCLUDE_FROM_ALL
      "${_cmocka_dir}/scene-source-getter-link-stubs.c"
    )
    set_target_properties(obs-rust-test-scene-source-stubs PROPERTIES UNITY_BUILD OFF)
    target_include_directories(
      obs-rust-test-scene-source-stubs
      PRIVATE "${CMAKE_SOURCE_DIR}" "${CMAKE_SOURCE_DIR}/libobs" "${CMAKE_BINARY_DIR}/config"
    )
  endif()

  if(EXISTS "${_cmocka_dir}/source-getter-log-link-stub.c" AND NOT TARGET obs-rust-test-source-log-stub)
    add_library(obs-rust-test-source-log-stub STATIC EXCLUDE_FROM_ALL "${_cmocka_dir}/source-getter-log-link-stub.c")
    set_target_properties(obs-rust-test-source-log-stub PROPERTIES UNITY_BUILD OFF)
    target_include_directories(
      obs-rust-test-source-log-stub
      PRIVATE "${CMAKE_SOURCE_DIR}" "${CMAKE_SOURCE_DIR}/libobs" "${CMAKE_BINARY_DIR}/config"
    )
  endif()

  if(
    EXISTS "${_cmocka_dir}/source-enabled-setter-crash-link-stub.c"
    AND EXISTS "${_cmocka_dir}/source-enabled-setter-log-link-stubs.c"
    AND EXISTS "${_cmocka_dir}/source-enabled-setter-video-link-stub.c"
    AND NOT TARGET obs-rust-test-platform-link-support
  )
    add_library(
      obs-rust-test-platform-link-support
      STATIC
      EXCLUDE_FROM_ALL
      "${_cmocka_dir}/source-enabled-setter-crash-link-stub.c"
      "${_cmocka_dir}/source-enabled-setter-log-link-stubs.c"
      "${_cmocka_dir}/source-enabled-setter-video-link-stub.c"
    )
    set_target_properties(obs-rust-test-platform-link-support PROPERTIES UNITY_BUILD OFF)
    target_include_directories(
      obs-rust-test-platform-link-support
      PRIVATE "${CMAKE_SOURCE_DIR}" "${CMAKE_SOURCE_DIR}/libobs" "${CMAKE_BINARY_DIR}/config"
    )
  endif()

  if(
    EXISTS "${_cmocka_dir}/source-enabled-setter-video-link-stub.c"
    AND NOT TARGET obs-rust-test-service-platform-link-support
  )
    add_library(
      obs-rust-test-service-platform-link-support
      STATIC
      EXCLUDE_FROM_ALL
      "${_cmocka_dir}/source-enabled-setter-video-link-stub.c"
    )
    set_target_properties(obs-rust-test-service-platform-link-support PROPERTIES UNITY_BUILD OFF)
    target_include_directories(
      obs-rust-test-service-platform-link-support
      PRIVATE "${CMAKE_SOURCE_DIR}" "${CMAKE_SOURCE_DIR}/libobs" "${CMAKE_BINARY_DIR}/config"
    )
  endif()

  # 9. Wire consolidated archives to the cached Rust-static consumers.
  set(_global_archives obs-rust-test-link-support)
  foreach(
    _opt_lib
    IN
    ITEMS
      ${_ffmpeg_support_target}
      ${_core_modules_support_target}
      ${_source_update_props_target}
      ${_stubs_support_target}
  )
    if(_opt_lib)
      list(APPEND _global_archives "${_opt_lib}")
    endif()
  endforeach()

  foreach(_target IN LISTS _rust_consumers)
    set(_target_scoped)
    if(_target STREQUAL "test_scene_item_crop_rust" AND TARGET obs-rust-test-scene-source-real)
      list(APPEND _target_scoped obs-rust-test-scene-source-real)
    elseif(_target MATCHES "^test_scene" AND TARGET obs-rust-test-scene-source-stubs)
      list(APPEND _target_scoped obs-rust-test-scene-source-stubs)
    endif()

    if(
      (
        _target MATCHES "^test_(async_|deinterlace_|source_|transition_)"
        OR
          _target
            MATCHES
            "^test_(audio_monitor_delay|coreaudio_device_rules|coreaudio_pacing|monitor_speaker_layout|monitor_video_sync|monitor_wasapi|pulse_monitor)_steps_rust$"
        OR _target MATCHES "^test_(coreaudio_device_rules|monitor_speaker_layout|monitor_video_sync)_rust$"
      )
      AND TARGET obs-rust-test-source-log-stub
    )
      list(APPEND _target_scoped obs-rust-test-source-log-stub)
    endif()

    if(
      (_target MATCHES "^test_scene" OR _target MATCHES "^test_(async_|deinterlace_|source_|transition_)")
      AND TARGET obs-rust-test-platform-link-support
    )
      list(APPEND _target_scoped obs-rust-test-platform-link-support)
      if(WIN32)
        target_link_libraries(${_target} PRIVATE Rpcrt4 winmm)
      endif()
      foreach(_host_lib IN ITEMS LibUUID::LibUUID ${_gio_target})
        if(_host_lib AND TARGET ${_host_lib})
          target_link_libraries(${_target} PRIVATE ${_host_lib})
        endif()
      endforeach()
    endif()

    if(_target STREQUAL "test_service_handler_getters_rust" AND TARGET obs-rust-test-service-platform-link-support)
      list(APPEND _target_scoped obs-rust-test-service-platform-link-support)
      if(WIN32)
        target_link_libraries(${_target} PRIVATE Rpcrt4 winmm)
      endif()
      foreach(_host_lib IN ITEMS LibUUID::LibUUID ${_gio_target})
        if(_host_lib AND TARGET ${_host_lib})
          target_link_libraries(${_target} PRIVATE ${_host_lib})
        endif()
      endforeach()
    endif()

    target_link_libraries(${_target} PRIVATE ${_target_scoped} ${_global_archives})
  endforeach()

  # 10. Wire video_info_query_link_support (rust-static-support.json) + ELF
  #     LINK_GROUP:RESCAN + MSVC/macOS/ELF dead-stripping in the same pass.
  if(EXISTS "${CMAKE_SOURCE_DIR}/test/cmocka/build/rust-static-support.json")
    obs_add_rust_static_support("${CMAKE_SOURCE_DIR}" OBS::libobs-native-dependencies)
  endif()
endfunction()

cmake_language(DEFER CALL _obs_apply_consolidated_link_support)
