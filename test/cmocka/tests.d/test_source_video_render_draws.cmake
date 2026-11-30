# obs_source_main_render() and obs_source_render_filters() (#5972), the two
# draws obs_source_video_render() makes, reached through it on the test
# thread inside the graphics context: the default effect, the current effect
# or none, the linear sRGB flag cleared and restored (kept for an sRGB-aware
# source), a source without data, and the first filter drawn inside one more
# reference. It runs (under xvfb-run) on Linux and skips without a display.
# Canonical target and test: test/cmocka/build/test-graph.json.
