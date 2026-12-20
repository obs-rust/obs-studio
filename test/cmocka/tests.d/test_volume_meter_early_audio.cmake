# Audio that arrives while the first VolumeMeter is still being built: the
# shared repaint timer did not exist yet and OBS crashed (#7392). Builds the
# real meter on Qt's offscreen platform against real libobs, with OBSApp
# replaced by volume-meter-stubs/; linked with --wrap (GNU ld) to deliver the
# audio at that moment, so it needs Qt Widgets and a display for obs_startup().
# Target and runtime contract: ../build/test-graph.json.
# Keep discovery optional and honor explicit UI/frontend disablement.
if(OS_LINUX AND (NOT DEFINED ENABLE_UI OR ENABLE_UI) AND (NOT DEFINED ENABLE_FRONTEND OR ENABLE_FRONTEND))
  find_package(Qt6 QUIET COMPONENTS Widgets)
endif()
