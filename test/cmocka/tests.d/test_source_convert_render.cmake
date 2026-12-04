# source_render() (#5976), the draw behind obs_source_default_render() and
# obs_source_main_render(), reached through obs_source_video_render() on the
# test thread inside the graphics context: a source in the target's colour
# space class drawn straight, any other drawn through color_space_texrender
# (kept while the source's format matches, made again when it changes) and
# that texture drawn into the target, the framebuffer sRGB flag restored, and
# a source of size 0 not drawn. It runs (under xvfb-run) on Linux and skips
# without a display.
# Canonical target and test: test/cmocka/build/test-graph.json.
