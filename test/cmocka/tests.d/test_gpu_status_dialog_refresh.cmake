# GPU status window refresh (obs-rust/obs-studio#7456): the real
# OBSGpuStatusDialog on Qt's offscreen platform keeps an open dropdown and the
# selected log text across refreshes. Needs Qt Widgets, no display.
# Original Qt fixture; target and runtime contract: ../build/test-graph.d.
# Keep discovery optional and honor explicit UI/frontend disablement.
if(OS_LINUX AND (NOT DEFINED ENABLE_UI OR ENABLE_UI) AND (NOT DEFINED ENABLE_FRONTEND OR ENABLE_FRONTEND))
  find_package(Qt6 QUIET COMPONENTS Widgets)
endif()
