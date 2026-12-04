# obs_source_update_async_video() and its check_to_swap_bgrx_bgra() and
# recreate_async_texture() steps (#5938): an async source rendered from a
# tick callback, one video tick at a time. It renders on the video thread,
# so it runs (under xvfb-run) on Linux and skips without a display.
# Canonical target and test: test/cmocka/build/test-graph.json.
