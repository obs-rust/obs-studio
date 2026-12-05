# The right-button guard on the shared spin boxes (obs-rust/obs-studio#6175)
# lives in build/test-graph.d. Keep discovery optional and honor explicit
# UI/frontend disablement, as the other Qt fixtures do.
if(OS_LINUX AND (NOT DEFINED ENABLE_UI OR ENABLE_UI) AND (NOT DEFINED ENABLE_FRONTEND OR ENABLE_FRONTEND))
  find_package(Qt6 QUIET COMPONENTS Widgets Test)
endif()
