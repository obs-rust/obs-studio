# SourceTree scene signal routing, batched selection restore, and tinted icon
# cache (#6578). Linux only, like test_undo_stack_enable: on Windows the
# offscreen platform plugin is not deployed. Target and test are declared in
# ../build/test-graph.d/test_source_tree_updates.json.
if(OS_LINUX)
  find_package(Qt6 QUIET COMPONENTS Widgets Network)
endif()
