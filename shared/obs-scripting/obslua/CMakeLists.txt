cmake_minimum_required(VERSION 3.28...3.30)

if(POLICY CMP0078)
  cmake_policy(SET CMP0078 NEW)
endif()

if(POLICY CMP0086)
  cmake_policy(SET CMP0086 NEW)
endif()

find_package(Luajit REQUIRED)
find_package(SWIG 4 REQUIRED)

include(UseSWIG)

set_source_files_properties(obslua.i PROPERTIES USE_TARGET_INCLUDE_DIRECTORIES TRUE)

swig_add_library(obslua LANGUAGE lua TYPE MODULE SOURCES obslua.i)

add_library(OBS::lua ALIAS obslua)

target_compile_options(
  obslua
  PRIVATE
    $<$<PLATFORM_ID:Windows>:/wd4054>
    $<$<PLATFORM_ID:Windows>:/wd4197>
    $<$<PLATFORM_ID:Windows>:/wd4244>
    $<$<PLATFORM_ID:Windows>:/wd4267>
    # MSVC /W4 (#2626): the wrapper also leaves its IStream-style parameters
    # unreferenced (C4100) and declares locals only to convert them (C4189).
    $<$<PLATFORM_ID:Windows>:/wd4100>
    $<$<PLATFORM_ID:Windows>:/wd4189>
    $<$<COMPILE_LANG_AND_ID:C,AppleClang,Clang>:-Wno-shorten-64-to-32>
    $<$<COMPILE_LANG_AND_ID:C,AppleClang,Clang>:-Wno-unreachable-code>
    $<$<COMPILE_LANG_AND_ID:C,AppleClang,Clang>:-Wno-unused-but-set-variable>
    $<$<COMPILE_LANG_AND_ID:C,AppleClang,Clang>:-Wno-unused-variable>
    $<$<COMPILE_LANG_AND_ID:C,AppleClang,Clang>:-Wno-unused-function>
    $<$<COMPILE_LANG_AND_ID:C,GNU>:-Wno-maybe-uninitialized>
    $<$<COMPILE_LANG_AND_ID:C,AppleClang,Clang,GNU>:-Wno-undef>
    $<$<COMPILE_LANG_AND_ID:C,AppleClang,Clang,GNU>:-Wno-double-promotion>
    $<$<COMPILE_LANG_AND_ID:C,AppleClang,Clang,GNU>:-Wno-cast-qual>
    # The SWIG-generated wrapper converts function pointers to object pointers,
    # which -Wpedantic rejects in strict C (obs-rust/obs-studio#2695), and
    # declares its entry points with no prototype in scope, which
    # -Wmissing-prototypes rejects (obs-rust/obs-studio#2703).
    $<$<COMPILE_LANG_AND_ID:C,AppleClang,Clang,GNU>:-Wno-pedantic>
    $<$<COMPILE_LANG_AND_ID:C,AppleClang,Clang,GNU>:-Wno-missing-prototypes;-Wno-strict-prototypes>
)

target_compile_definitions(
  obslua
  PRIVATE SWIG_TYPE_TABLE=obslua SWIG_LUA_INTERPRETER_NO_DEBUG $<$<BOOL:${ENABLE_FRONTEND}>:ENABLE_FRONTEND>
)

target_link_libraries(
  obslua
  PRIVATE OBS::cstrcache OBS::libobs OBS::scripting Luajit::Luajit $<$<BOOL:${ENABLE_FRONTEND}>:OBS::frontend-api>
)

set_property(
  TARGET obslua
  APPEND
  PROPERTY
    SWIG_COMPILE_DEFINITIONS
      "SWIG_TYPE_TABLE=obslua"
      "SWIG_LUA_INTERPRETER_NO_DEBUG"
      "$<$<BOOL:${ENABLE_FRONTEND}>:ENABLE_FRONTEND>"
)

set_target_properties_obs(obslua PROPERTIES FOLDER scripting XCODE_ATTRIBUTE_STRIP_STYLE non-global)
