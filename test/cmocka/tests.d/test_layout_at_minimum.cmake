# A main window below its minimum size lays out at the minimum (#7799).
# Linux only, like test_settings_lazy_tabs: on Windows the offscreen platform
# plugin is not deployed. Target and test are declared in
# ../build/test-graph.d/test_layout_at_minimum.json.
if(OS_LINUX)
  find_package(Qt6 QUIET COMPONENTS Widgets)
endif()
