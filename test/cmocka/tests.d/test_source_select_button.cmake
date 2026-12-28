# Add Source dialog's source buttons (obs-rust/obs-studio#8209): the real
# SourceSelectButton on Qt's offscreen platform shows the whole source name as
# its tooltip and follows a rename. Needs Qt Widgets, no display.
# Original Qt fixture; target and runtime contract: ../build/test-graph.d.
# Keep discovery optional and honor explicit UI/frontend disablement.
if(OS_LINUX AND (NOT DEFINED ENABLE_UI OR ENABLE_UI) AND (NOT DEFINED ENABLE_FRONTEND OR ENABLE_FRONTEND))
  find_package(Qt6 QUIET COMPONENTS Widgets)
endif()
