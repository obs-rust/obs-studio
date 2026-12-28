# GPU flame graph rebuilds (obs-rust/obs-studio#7456): the real
# GpuFlameGraphWidget on Qt's offscreen platform lays out its parent only when
# its height changes. Needs Qt Widgets, no display.
# Original Qt fixture; target and runtime contract: ../build/test-graph.d.
# Keep discovery optional and honor explicit UI/frontend disablement.
if(OS_LINUX AND (NOT DEFINED ENABLE_UI OR ENABLE_UI) AND (NOT DEFINED ENABLE_FRONTEND OR ENABLE_FRONTEND))
  find_package(Qt6 QUIET COMPONENTS Widgets)
endif()
