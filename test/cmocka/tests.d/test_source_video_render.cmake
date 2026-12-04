# obs_source_video_render() and its source_render_video() and
# source_draw_route() steps (#5962), called on the test thread inside the
# graphics context: the NULL line, the reference bracket, nothing for a
# source without video or a disabled one, the filter chain, a skipped
# filter, the filter target, the async frame and the deinterlacer. Linux
# with OpenGL, under xvfb-run. Registered once in build/test-graph.json,
# consumed by CMake and Cargo.
