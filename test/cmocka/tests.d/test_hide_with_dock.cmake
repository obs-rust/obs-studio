# A native preview is hidden while its dock is behind another tab (#7665).
# Linux only, like test_settings_lazy_tabs: on Windows the offscreen platform
# plugin is not deployed. Target and test are declared in
# ../build/test-graph.d/test_hide_with_dock.json.
if(OS_LINUX)
  find_package(Qt6 QUIET COMPONENTS Widgets)
endif()
