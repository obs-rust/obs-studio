# Status-bar update indicator widget (obs-rust/obs-studio#6911): hidden with
# zero idle timers when up to date, neon-orange badge when an update is
# available, animation paused on hideEvent / minimized window / reduced motion,
# and cleared on skip. Builds the real UpdateBadgeButton (its own unity group,
# frontend/build/) without the frontend and runs it on Qt's offscreen platform.
# Original Qt fixture; target and runtime contract: ../build/test-graph.d.
# Keep discovery optional and honor explicit UI/frontend disablement.
if(OS_LINUX AND (NOT DEFINED ENABLE_UI OR ENABLE_UI) AND (NOT DEFINED ENABLE_FRONTEND OR ENABLE_FRONTEND))
  find_package(Qt6 QUIET COMPONENTS Widgets Test)
endif()
