# Header-only frontend helpers from ../build/test-graph.json need no Qt.
set(HAVE_FRONTEND_PLAIN_TEST_OWNER FALSE)
if(ENABLE_FRONTEND AND ENABLE_UNIT_TESTS)
  set(HAVE_FRONTEND_PLAIN_TEST_OWNER TRUE)
endif()
# test_source_profiler_results parses JSON with nlohmann_json (#5952).
if(HAVE_FRONTEND_PLAIN_TEST_OWNER AND NOT TARGET nlohmann_json::nlohmann_json)
  find_package(nlohmann_json 3.11 QUIET)
endif()
