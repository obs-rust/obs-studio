# A label too narrow for its text ends in an ellipsis (#7798).
# Linux only, like test_settings_lazy_tabs: on Windows the offscreen platform
# plugin is not deployed. Target and test are declared in
# ../build/test-graph.d/test_paint_elided_label.json.
if(OS_LINUX)
  find_package(Qt6 QUIET COMPONENTS Widgets)
endif()
