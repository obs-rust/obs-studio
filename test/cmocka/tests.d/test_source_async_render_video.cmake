# obs_source_render_async_video() and its rotate_async_video() and
# obs_source_draw_texture() steps (#5941): an async source rendered from a
# tick callback, one video tick at a time, its pixels read back. It renders
# on the video thread, so it runs (under xvfb-run) on Linux and skips
# without a display. Canonical target and test:
# test/cmocka/build/test-graph.json.
