target_link_libraries(
  libobs-objects
  PUBLIC
    "$<LINK_LIBRARY:FRAMEWORK,AppKit.framework>"
    "$<LINK_LIBRARY:FRAMEWORK,AudioToolbox.framework>"
    "$<LINK_LIBRARY:FRAMEWORK,AudioUnit.framework>"
    "$<LINK_LIBRARY:FRAMEWORK,Carbon.framework>"
    "$<LINK_LIBRARY:FRAMEWORK,Cocoa.framework>"
    "$<LINK_LIBRARY:FRAMEWORK,CoreAudio.framework>"
    "$<LINK_LIBRARY:FRAMEWORK,IOKit.framework>"
)

libobs_add_host_sources(MACOS)
# audio-monitoring/osx/coreaudio-enum-devices.c: the adapter the hybrid keeps,
# next to the Rust coreaudio_enum_devices shims (#7068).
target_sources(libobs-objects PRIVATE build/libobs.rust-coreaudio-enum-devices+.h.c)

foreach(target libobs-objects libobs)
  target_compile_options(${target} PUBLIC "$<$<NOT:$<COMPILE_LANGUAGE:Swift>>:-Wno-shorten-64-to-32>")
endforeach()

set_property(SOURCE build/libobs.macos-cocoa+.h.m PROPERTY COMPILE_OPTIONS -fobjc-arc)
set_property(TARGET ${LIBOBS_SHARED_TARGETS} PROPERTY FRAMEWORK TRUE)
set_property(TARGET libobs APPEND PROPERTY OBS_PUBLIC_HEADERS util/apple/cfstring-utils.h)
