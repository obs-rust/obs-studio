cmake_minimum_required(VERSION 3.28...3.30)

# The pipe client: the graphics hook, which runs inside games, links only
# this, and it stays C in every backend (#7695).
add_library(ipc-util-client INTERFACE)
add_library(OBS::ipc-util-client ALIAS ipc-util-client)

target_sources(
  ipc-util-client
  INTERFACE
    ipc-util/pipe.h
    ipc-util/platform-pipe-compat.h
    ipc-util/platform-pipe.h
    "$<$<PLATFORM_ID:Windows>:${CMAKE_CURRENT_SOURCE_DIR}/ipc-util/pipe-windows.h>"
)

# Unity groups (BUILD.md), listed plainly: groups.cmake doesn't read sources
# behind generator expressions.
if(OS_WINDOWS)
  target_sources(ipc-util-client INTERFACE build/ipc-util.windows+.h.c)
endif()

target_include_directories(ipc-util-client INTERFACE "${CMAKE_CURRENT_SOURCE_DIR}")

set_target_properties(ipc-util-client PROPERTIES FOLDER deps)

# The pipe client and the pipe server, for game capture.
add_library(ipc-util INTERFACE)
add_library(OBS::ipc-util ALIAS ipc-util)
target_link_libraries(ipc-util INTERFACE OBS::ipc-util-client)

if(OS_WINDOWS)
  target_sources(ipc-util INTERFACE build/ipc-util.server-windows+.h.c)
endif()

set_target_properties(ipc-util PROPERTIES FOLDER deps)
