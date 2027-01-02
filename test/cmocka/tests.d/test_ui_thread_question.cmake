# The test lives in build/test-graph.d. This fragment makes the Qt frontend lane
# run it: ci/linux_qt_frontend.py selects the fragments that find Qt6 (#8381).
if(OS_LINUX)
  find_package(Qt6 QUIET COMPONENTS Core)
endif()
