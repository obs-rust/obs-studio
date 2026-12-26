project(obs-cmocka)

# 1.1: Debian 13 and Ubuntu 24.04 ship 1.1.7. cmocka-compat.h maps the 2.x
# names that the tests use (#2197).
find_package(CMocka 1.1 CONFIG REQUIRED)
add_library(obs-native-test-cmocka INTERFACE)
add_library(OBS::native-test-cmocka ALIAS obs-native-test-cmocka)
target_include_directories(obs-native-test-cmocka INTERFACE ${CMOCKA_INCLUDE_DIR})
target_link_libraries(obs-native-test-cmocka INTERFACE ${CMOCKA_LIBRARIES})
if(NOT MSVC)
  find_package(Threads REQUIRED)
endif()

# Every test executable joins this target, so the Tier 2 validators
# (rust/tools/*-validate) build `cmocka-tests` instead of a hand-kept list and a
# new test cannot go unbuilt (and show up in ctest as "Not Run").
add_custom_target(cmocka-tests)

# The tests that load a real script (tests.d/) need obs-scripting, which only
# plugins/frontend-tools adds. Without the frontend, as in Tier 2, add it here,
# or those tests are left out without a message (#7978).
if(ENABLE_SCRIPTING AND NOT TARGET OBS::scripting)
  add_subdirectory("${CMAKE_SOURCE_DIR}/shared/obs-scripting" "${CMAKE_BINARY_DIR}/shared/obs-scripting")
endif()

# The display tests' add_test commands wrap themselves in xvfb-run, found as
# XVFB_RUN, XVFB_RUN_PROGRAM or XVFB_RUN_EXECUTABLE. Point all three at
# xvfb-run-or-display.sh, which reuses the display ctest already runs under
# instead of every test racing to start its own server (the fragments'
# find_program keeps a variable that is already set).
find_program(OBS_XVFB_RUN_REAL xvfb-run)
if(OBS_XVFB_RUN_REAL)
  configure_file(xvfb-run-or-display.sh.in "${CMAKE_CURRENT_BINARY_DIR}/xvfb-run-or-display.sh" @ONLY)
  file(
    CHMOD
    "${CMAKE_CURRENT_BINARY_DIR}/xvfb-run-or-display.sh"
    PERMISSIONS OWNER_READ OWNER_WRITE OWNER_EXECUTE GROUP_READ GROUP_EXECUTE WORLD_READ WORLD_EXECUTE
  )
  foreach(_xvfb_var IN ITEMS XVFB_RUN XVFB_RUN_PROGRAM XVFB_RUN_EXECUTABLE)
    set(${_xvfb_var} "${CMAKE_CURRENT_BINARY_DIR}/xvfb-run-or-display.sh" CACHE FILEPATH "" FORCE)
  endforeach()
endif()

# Existing C tests are never edited to satisfy a new warning, and they pass
# float to double varargs and math freely (as does the SWIG-generated code some
# of them compile), so -Wdouble-promotion (obs-rust/obs-studio#516) covers the
# product code, not the tests.
add_compile_options($<$<COMPILE_LANG_AND_ID:C,AppleClang,Clang,GNU>:-Wno-double-promotion>)
# Existing C tests are never edited to satisfy a new warning, and they cast
# const away freely, so -Wcast-qual (obs-rust/obs-studio#516) covers the
# product code, not the tests.
add_compile_options($<$<COMPILE_LANG_AND_ID:C,AppleClang,Clang,GNU>:-Wno-cast-qual>)
# Likewise -Wformat=2 (obs-rust/obs-studio#516) covers the product code only.
add_compile_options($<$<COMPILE_LANG_AND_ID:C,AppleClang,Clang,GNU>:-Wno-format-nonliteral>)
# Existing C tests are never edited (obs-rust/obs-studio#516).
add_compile_options($<$<COMPILE_LANG_AND_ID:C,AppleClang,Clang,GNU>:-Wno-shadow>)
# Existing C tests are never edited to satisfy a new warning, and -Wpedantic
# rejects the ISO-C extensions they and the vendored librtmp sources some of
# them compile rely on (__FUNCTION__, object <-> function pointer casts,
# `__int128`), so it covers the product code, not the tests
# (obs-rust/obs-studio#516, #2623).
add_compile_options($<$<COMPILE_LANG_AND_ID:C,AppleClang,Clang,GNU>:-Wno-pedantic>)
# Existing C tests are never edited to satisfy a new warning, and they declare
# helpers without a prototype (or with an empty one), so -Wmissing-prototypes
# and -Wstrict-prototypes (obs-rust/obs-studio#516, #2624) cover the product
# code, not the tests.
add_compile_options($<$<COMPILE_LANG_AND_ID:C,AppleClang,Clang,GNU>:-Wno-missing-prototypes>)
add_compile_options($<$<COMPILE_LANG_AND_ID:C,AppleClang,Clang,GNU>:-Wno-strict-prototypes>)
# Existing C tests are never edited to satisfy a new warning, and -Wcomma
# (clang's "possible misuse of comma operator") rejects the deliberate
# `(asked++, call())` chain in test_module_load_steps.c, which counts how many
# operands of the `||` chain actually ran. It is the expression the test is
# about, not a misplaced semicolon, so -Wcomma covers the product code, not the
# tests (obs-rust/obs-studio#516, #2842). The macOS CI preset builds with
# CMAKE_COMPILE_WARNING_AS_ERROR, so without this the lane does not compile.
add_compile_options($<$<COMPILE_LANG_AND_ID:C,AppleClang,Clang,GNU>:-Wno-comma>)
# What cl.exe reports as C4701 and C4703 and stops the Windows build on (#7998).
add_compile_options($<$<COMPILE_LANG_AND_ID:C,AppleClang,Clang>:-Werror=conditional-uninitialized>)
# A false alarm in an existing C test: the loop sets all three elements of 'moved'.
set_source_files_properties(
  test_sceneitem_group_add_remove.c
  PROPERTIES COMPILE_OPTIONS "$<$<COMPILE_LANG_AND_ID:C,AppleClang,Clang>:-Wno-conditional-uninitialized>"
)
# The MSVC /W4 set (obs-rust/obs-studio#2626) needs the same split, and for the
# same reason: these are existing C tests, never edited to satisfy a new
# warning (obs-rust/obs-studio#516), and several of them compile libobs /
# libobs-rust sources into their own executable, so the classes the /W4 level
# adds are reported against them rather than against product code.
#   C4132  a const struct the test fills in field by field
#   C4201  the nameless unions in libobs/graphics/vec{2,3,4}.h and
#          libobs/util/profiler.h (an API change, not a test bug)
#   C4244/C4245  uint32 -> uint16 and int -> SOCKET in their fixtures, and the
#          librtmp sources some of them compile
#   C4310  constant truncation in their tables
#   C4456/C4459  a test helper or local shadowing an outer local/global
#   C4702  the non-returning uthash_fatal path at the end of every HASH_* block
#          (the reason libobs-objects carries /wd4702 as well)
#   C4206/C4706  the vendored librtmp classes (empty unity TU, assignment used as
#          a condition); these tests compile librtmp into their own executable,
#          the same reason C4244/C4245 are listed. The product target's own
#          handling is a separate decision: the Visual Studio generator ignores
#          its per-source COMPILE_OPTIONS.
add_compile_options(
  $<$<COMPILE_LANG_AND_ID:C,MSVC>:/wd4132>
  $<$<COMPILE_LANG_AND_ID:C,MSVC>:/wd4201>
  $<$<COMPILE_LANG_AND_ID:C,MSVC>:/wd4206>
  $<$<COMPILE_LANG_AND_ID:C,MSVC>:/wd4244>
  $<$<COMPILE_LANG_AND_ID:C,MSVC>:/wd4245>
  $<$<COMPILE_LANG_AND_ID:C,MSVC>:/wd4310>
  $<$<COMPILE_LANG_AND_ID:C,MSVC>:/wd4456>
  $<$<COMPILE_LANG_AND_ID:C,MSVC>:/wd4459>
  $<$<COMPILE_LANG_AND_ID:C,MSVC>:/wd4702>
  $<$<COMPILE_LANG_AND_ID:C,MSVC>:/wd4706>
)
# C4201 reaches the tests through C++ TUs too: several test executables compile
# frontend *.cpp sources against the libobs headers, and the nameless structs in
# libobs/graphics/vec{2,3,4}.h and libobs/util/profiler.h are a nonstandard C++
# extension (C11 6.7.2.1p13 is what makes them legal C).
add_compile_options($<$<COMPILE_LANG_AND_ID:CXX,MSVC>:/wd4201>)

# Per-test sanitizers (obs-rust/obs-studio#159). Some tests compile the code
# they check with ASan/UBSan so a bug fails the test. Those flags are added
# only here: never on MSVC, never when the whole build is already sanitized
# (mixing -fsanitize=thread with address does not build, and valgrind can't
# run ASan binaries), and not when OBS_TEST_SANITIZE_PER_TARGET is OFF.
# ci/test_cmocka_sanitize.py rejects raw -fsanitize flags anywhere else.
option(OBS_TEST_SANITIZE_PER_TARGET "Build selected cmocka tests with their own ASan/UBSan" ON)
# A Linux cross build cannot use soldr's LLVM 21 ASan runtime on macOS 26: it
# deadlocks in AsanInitFromRtl before main (#5009). It then keeps UBSan and the
# native macOS job builds and runs the ASan targets listed in asan-tests.txt.
option(OBS_TEST_SANITIZE_ADDRESS "Build the per-target ASan variants" ON)
function(obs_test_sanitize target sanitizers)
  if(MSVC OR NOT OBS_TEST_SANITIZE_PER_TARGET)
    return()
  endif()
  if("${CMAKE_C_FLAGS} ${CMAKE_CXX_FLAGS} ${CMAKE_EXE_LINKER_FLAGS}" MATCHES "-fsanitize=")
    return()
  endif()
  if(sanitizers MATCHES "address")
    set_property(GLOBAL APPEND PROPERTY OBS_ASAN_TEST_TARGETS ${target})
    if(NOT OBS_TEST_SANITIZE_ADDRESS)
      string(REPLACE "address," "" sanitizers "${sanitizers}")
      string(REPLACE ",address" "" sanitizers "${sanitizers}")
      if(sanitizers STREQUAL "address")
        return()
      endif()
    endif()
  endif()
  set(compile_options -fsanitize=${sanitizers} -fno-omit-frame-pointer)
  if(sanitizers MATCHES "undefined")
    list(APPEND compile_options -fno-sanitize-recover=undefined)
  endif()
  target_compile_options(${target} PRIVATE ${compile_options})
  target_link_options(${target} PRIVATE -fsanitize=${sanitizers})
endfunction()

# Serializer test
# test_serializer is defined in build/test-graph.d.

# darray test
# test_darray is defined in build/test-graph.d.

# bitstream test
# test_bitstream is defined in build/test-graph.d.

# OS path test
# test_os_path is defined in build/test-graph.d.

# Product name shown by the frontend (frontend/utility/product-name.c), built
# without Qt.
# test_product_name is defined in build/test-graph.d.

# Exercise hotkey loading with an isolated core and no platform input thread.
# test_hotkey_load is defined in build/test-graph.d.

# A core module that cannot be loaded (its file is missing, or a library it
# needs, like libcef.so for obs-browser, is not installed) must not stop OBS
# from loading the others or from starting (obs-rust/obs-studio#404). The test
# lays out stub modules under every core module name next to a copy of itself.
if(CMAKE_SYSTEM_NAME STREQUAL "Linux" AND TARGET OBS::libobs-core-modules)
  add_library(core_module_stub_dep SHARED core_module_stub_dep.c)
  set_target_properties(core_module_stub_dep PROPERTIES OUTPUT_NAME obs-test-missing-dep)

  add_library(core_module_stub MODULE core_module_stub.c)
  target_link_libraries(core_module_stub PRIVATE OBS::libobs)
  set_target_properties(core_module_stub PROPERTIES PREFIX "")

  # No RPATH: the dependency is out of reach at run time, as libcef.so was.
  add_library(core_module_stub_needs_dep MODULE core_module_stub.c)
  target_compile_definitions(core_module_stub_needs_dep PRIVATE CORE_STUB_NEEDS_DEP)
  target_link_libraries(core_module_stub_needs_dep PRIVATE OBS::libobs core_module_stub_dep)
  set_target_properties(core_module_stub_needs_dep PROPERTIES PREFIX "" SKIP_BUILD_RPATH TRUE)

  # Registers accepted and rejected source, output, encoder and service types
  # while it loads (obs-rust/obs-studio#1953).
  add_library(core_module_stub_registers MODULE core_module_stub.c)
  target_compile_definitions(core_module_stub_registers PRIVATE CORE_STUB_REGISTERS)
  target_link_libraries(core_module_stub_registers PRIVATE OBS::libobs)
  set_target_properties(core_module_stub_registers PROPERTIES PREFIX "")

  # Reports a newer libobs, so loading it fails as a core module built for a
  # newer libobs does, and obs_load_core_modules() records a failure.
  add_library(core_module_stub_newer MODULE core_module_stub_newer.c)
  target_link_libraries(core_module_stub_newer PRIVATE OBS::libobs)
  set_target_properties(core_module_stub_newer PROPERTIES PREFIX "")

  add_executable(test_core_module_load test_core_module_load.c)
  target_include_directories(test_core_module_load PRIVATE ${CMOCKA_INCLUDE_DIR})
  target_compile_definitions(
    test_core_module_load
    PRIVATE
      CORE_STUB_PATH="$<TARGET_FILE:core_module_stub>"
      CORE_STUB_NEEDS_DEP_PATH="$<TARGET_FILE:core_module_stub_needs_dep>"
      CORE_STUB_REGISTERS_PATH="$<TARGET_FILE:core_module_stub_registers>"
      CORE_STUB_NEWER_VER_PATH="$<TARGET_FILE:core_module_stub_newer>"
  )
  target_link_libraries(test_core_module_load PRIVATE OBS::libobs OBS::libobs-core-modules ${CMOCKA_LIBRARIES})
  add_dependencies(
    test_core_module_load
    core_module_stub
    core_module_stub_needs_dep
    core_module_stub_registers
    core_module_stub_newer
  )
  add_dependencies(cmocka-tests test_core_module_load)
  add_test(test_core_module_load ${CMAKE_CURRENT_BINARY_DIR}/test_core_module_load)
  set_tests_properties(test_core_module_load PROPERTIES SKIP_RETURN_CODE 77 TIMEOUT 60)
endif()

# /dev/full reproduces delayed disk-write errors without fault injection.
if(CMAKE_SYSTEM_NAME STREQUAL "Linux")
  # test_config_save is defined in build/test-graph.d.

  # test_file_serializer_safe is defined in build/test-graph.d.

  # test_quick_write is defined in build/test-graph.d.
endif()

# AV1 OBU helpers (obs-av1.c)
# test_av1 is defined in build/test-graph.d.

# NAL start-code search (obs-nal.c)
# test_nal is defined in build/test-graph.d.

# AVC header test. Where the toolchain supports it, obs-avc.c is compiled into
# the test with UBSan (no recovery) so undefined behavior fails the test
# (obs-rust/obs-studio#11); its definitions take precedence over libobs's.
# test_avc is defined in build/test-graph.d.

# AVC helpers through libobs only, so ENABLE_RUST_LIBOBS=ON tests the port
# (test_avc above compiles its own obs-avc.c where UBSan is available).
# test_avc_parse is defined in build/test-graph.d.

# HEVC helpers (obs-hevc.c, built only with ENABLE_HEVC)
if(ENABLE_HEVC)
  # test_hevc is defined in build/test-graph.d.
endif()

# Formatted filename test (obs-rust/obs-studio#21). platform-filename.c is
# compiled into the test so the test's obs_get_video_info and time fixtures
# replace libobs's and libc's and no obs core has to be started; its definitions
# take precedence over libobs's.
# test_formatted_filename is defined in build/test-graph.d.

# CRC32 test
# test_crc32 is defined in build/test-graph.d.

# UTF-8 test. utf8.c is not exported by libobs, so it is compiled into the test
# (non-Windows only: the Windows implementation wraps the Win32 API).
# test_utf8 is defined in build/test-graph.d.

# dstr test
# test_dstr is defined in build/test-graph.d.

# dstr regression tests (obs-rust/obs-studio#46, #47)
# test_dstr_regressions is defined in build/test-graph.d.

# lexer test
# test_lexer is defined in build/test-graph.d.

# cf lexer test
# test_cf_lexer is defined in build/test-graph.d.

# text lookup test
# test_text_lookup is defined in build/test-graph.d.

# base (logging) test
# test_base is defined in build/test-graph.d.

# bmem test
# test_bmem is defined in build/test-graph.d.

# file serializer test (file-serializer.c, buffered-file-serializer.c)
# test_file_serializer is defined in build/test-graph.d.

# config file test (config-file.c)
# test_config_file is defined in build/test-graph.d.

# threading test (threading-posix.c, threading-windows.c)
# test_threading is defined in build/test-graph.d.

# Concurrent reads and writes of the private video-stat storage (#175).
# The sanitizer lane compiles this test with TSan to detect data races.
# test_video_stats_race is defined in build/test-graph.d.

# Qt-free concurrency check for the frontend meter's locked snapshot (#131).
# test_volume_meter_snapshot is defined in build/test-graph.d.

# task test (task.c)
# test_task is defined in build/test-graph.d.

# pipe test (pipe.c, pipe-posix.c, pipe-windows.c)
# test_pipe is defined in build/test-graph.d.

# profiler test (profiler.c, source-profiler.c)
# test_profiler is defined in build/test-graph.d.

# platform test (platform.c, platform-nix*.c, platform-windows.c)
# test_platform is defined in build/test-graph.d.

# os_dtostr exponent normalization (obs-rust/obs-studio#754)
# test_dtostr_exponent is defined in build/test-graph.d.

# quat test (graphics/quat.h inline setters)
# test_quat is defined in build/test-graph.d.

# axisang test (graphics/axisang.c)
# test_axisang is defined in build/test-graph.d.

# vec2 test (graphics/vec2.c)
# test_vec2 is defined in build/test-graph.d.

# vec3 test (graphics/vec3.c)
# test_vec3 is defined in build/test-graph.d.

# vec4 test (graphics/vec4.c)
# test_vec4 is defined in build/test-graph.d.

# video fourcc test (media-io/video-fourcc.c)
# test_video_fourcc is defined in build/test-graph.d.

# video matrices test (media-io/video-matrices.c)
# test_video_matrices is defined in build/test-graph.d.

# video-io.h and frame-rate.h header-inline helpers
# test_video_io_inlines is defined in build/test-graph.d.

# util_uint64.h header-inline helper
# test_util_uint64 is defined in build/test-graph.d.

# Exercise AV1 encoder configuration against real FFmpeg options without a
# running OBS video session, then encode a small synthetic sequence with SVT.
find_package(FFmpeg 8.0 REQUIRED avcodec avformat avutil)
# test_svt_av1 is defined in build/test-graph.d.

# Exercise AMF decoding and RTMP server messages through the same
# authentication-enabled sources as obs-outputs, without starting OBS or
# connecting to a server.
# RTMP, AMF and FLV tests are defined in build/test-graph.d.

# Load .cube LUTs through the Color Grade filter's loader.
# test_cube_lut defined in build/test-graph.d.

# Linux capture reconnection after a PipeWire restart (obs-rust/obs-studio#108).
# The decisions are compiled into the tests directly; no PipeWire daemon,
# portal or PulseAudio server is needed.
# test_pipewire_reconnect defined in build/test-graph.d.

# test_pulse_reconnect and test_pulse_default_id defined in build/test-graph.d.

# video frame test (media-io/video-frame.c + video-frame.h inlines)
# test_video_frame is defined in build/test-graph.d.

include("${CMAKE_CURRENT_SOURCE_DIR}/qt-runtime.cmake")

# obs-ffmpeg-url.h includes its host's obs-ffmpeg-net-host.h (#853); every
# test that compiles obs-ffmpeg sources finds it here.
include_directories("${CMAKE_SOURCE_DIR}/plugins/obs-ffmpeg/hosts/$<IF:$<PLATFORM_ID:Windows>,windows,posix>")
# net-if.h (obs-outputs) includes its host's net-if-os.h (#851); every
# test that compiles obs-outputs sources finds it here.
include_directories("${CMAKE_SOURCE_DIR}/plugins/obs-outputs/hosts/$<IF:$<PLATFORM_ID:Windows>,windows,posix>")

# One file per test from here on (obs-rust/obs-studio#137): add
# tests.d/<test>.cmake instead of appending to this file, so concurrent PRs
# that add tests do not conflict. Included in this directory's scope, so
# relative source paths and CMAKE_CURRENT_SOURCE_DIR are test/cmocka.
file(GLOB _cmocka_test_fragments CONFIGURE_DEPENDS "${CMAKE_CURRENT_SOURCE_DIR}/tests.d/*.cmake")
list(SORT _cmocka_test_fragments)
foreach(_fragment IN LISTS _cmocka_test_fragments)
  include("${_fragment}")
endforeach()
# The original directory-level net-host include is also an explicit graph interface.
add_library(native-test-ffmpeg-net-host INTERFACE)
add_library(OBS::ffmpeg-net-host ALIAS native-test-ffmpeg-net-host)
target_include_directories(
  native-test-ffmpeg-net-host
  INTERFACE "${CMAKE_SOURCE_DIR}/plugins/obs-ffmpeg/hosts/$<IF:$<PLATFORM_ID:Windows>,windows,posix>"
)
include("${CMAKE_CURRENT_SOURCE_DIR}/native-test-graph.cmake")
# Match the existing plugin-target guards independently of core feature options.
foreach(
  _graph_plugin
  IN
  ITEMS alsa decklink ffmpeg filters pipewire pulseaudio outputs qsv11 v4l2
)
  string(TOUPPER "${_graph_plugin}" _graph_plugin_upper)
  if(TARGET OBS::${_graph_plugin})
    set(HAVE_OBS_${_graph_plugin_upper} TRUE)
  else()
    set(HAVE_OBS_${_graph_plugin_upper} FALSE)
  endif()
endforeach()

# These explicit false defaults retain the original if() semantics on hosts
# where a platform-only option is not declared.
foreach(
  _graph_fact
  IN
  ITEMS MSVC OS_LINUX OS_FREEBSD OS_OPENBSD OS_WINDOWS OS_MACOS ENABLE_PULSEAUDIO ENABLE_HEVC
)
  if(NOT DEFINED ${_graph_fact})
    set(${_graph_fact} FALSE)
  endif()
endforeach()
set(HAVE_OBS_OPENGL FALSE)
if(TARGET OBS::libobs-opengl)
  set(HAVE_OBS_OPENGL TRUE)
endif()
set(HAVE_VLC_MODULE FALSE)
if(TARGET vlc-video)
  get_target_property(_graph_vlc_type vlc-video TYPE)
  if(_graph_vlc_type STREQUAL "MODULE_LIBRARY")
    set(HAVE_VLC_MODULE TRUE)
  endif()
endif()
set(C_COMPILER_CLANG FALSE)
if(CMAKE_C_COMPILER_ID MATCHES "^(AppleClang|Clang)$")
  set(C_COMPILER_CLANG TRUE)
endif()
if(CMAKE_SYSTEM_NAME STREQUAL "OpenBSD")
  set(OS_OPENBSD TRUE)
endif()
if(OS_MACOS)
  foreach(_framework IN ITEMS Foundation Security)
    string(TOLOWER "${_framework}" _framework_lower)
    add_library(native-test-${_framework_lower} INTERFACE)
    add_library(OBS::native-test-${_framework_lower} ALIAS native-test-${_framework_lower})
    target_link_libraries(native-test-${_framework_lower} INTERFACE "$<LINK_LIBRARY:FRAMEWORK,${_framework}.framework>")
  endforeach()
endif()
obs_native_test_graph("${CMAKE_CURRENT_SOURCE_DIR}/build/test-graph.d" "${CMAKE_SOURCE_DIR}")
include("${CMAKE_CURRENT_SOURCE_DIR}/parallel-environment.cmake")
# Consolidated link-support registration runs once after tests.d and
# native-test-graph targets exist, before shared-link-support deduplication.
include("${CMAKE_CURRENT_SOURCE_DIR}/consolidated-link-support.cmake")
# Enqueue last: link-support fragments above add their sources through DEFER.
include("${CMAKE_CURRENT_SOURCE_DIR}/shared-link-support.cmake")
cmake_language(DEFER CALL obs_share_test_link_support)

# The ASan-instrumented tests: native macOS builds and runs exactly these.
add_custom_target(cmocka-asan-tests)
cmake_language(DEFER DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}" CALL _obs_cmocka_record_asan_tests)
function(_obs_cmocka_record_asan_tests)
  get_property(_asan_targets GLOBAL PROPERTY OBS_ASAN_TEST_TARGETS)
  list(REMOVE_DUPLICATES _asan_targets)
  list(SORT _asan_targets)
  foreach(_asan_target IN LISTS _asan_targets)
    if(TARGET ${_asan_target})
      add_dependencies(cmocka-asan-tests ${_asan_target})
    endif()
  endforeach()
  list(JOIN _asan_targets "\n" _asan_lines)
  file(GENERATE OUTPUT "${CMAKE_CURRENT_BINARY_DIR}/asan-tests.txt" CONTENT "${_asan_lines}\n")
endfunction()
