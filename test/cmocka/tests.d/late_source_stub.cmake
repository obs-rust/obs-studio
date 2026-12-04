# Module fixture of test_source_profiler_late (obs-rust/obs-studio#5903) and
# test_source_profiler_totals (#5936), test_source_profiler_run (#5939) and
# test_source_profiler_outputs (#6057),
# defined in build/test-graph.json: a source that renders for longer than one
# frame, registered by a module so the profiler's late line names a plugin.
if(CMAKE_SYSTEM_NAME STREQUAL "Linux")
  add_library(late_source_stub MODULE late_source_stub.c)
  target_link_libraries(late_source_stub PRIVATE OBS::libobs)
  set_target_properties(late_source_stub PROPERTIES PREFIX "")
endif()
