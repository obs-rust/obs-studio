# async_tick() and its filter_frame() and get_closest_frame() steps (#5929):
# an async source's frames through one video tick at a time. The tick runs
# on the video thread, so it runs (under xvfb-run) on Linux and skips
# without a display. Canonical target and test:
# test/cmocka/build/test-graph.json.
