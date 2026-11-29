# update_async_textures() and its update_async_texrender() and
# upload_raw_frame() steps (#5948): an async source rendered from a tick
# callback, one video tick at a time, its pixels and the fields the upload
# stored read back: a plain frame, its flip and linear alpha, and planar,
# two-plane, limited range, one-plane and 10-bit frames through the
# texrender. It renders on the video thread, so it runs (under
# xvfb-run) on Linux and skips without a display. Canonical target and
# test: test/cmocka/build/test-graph.json.
