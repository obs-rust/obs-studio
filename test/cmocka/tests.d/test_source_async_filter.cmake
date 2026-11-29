# filter_async_video() and filter_async_audio() (#5917): an async source's
# frame and audio packet through its filters. The video walk runs on the
# video thread, so it runs (under xvfb-run) on Linux and skips without a
# display. Canonical target and test: test/cmocka/build/test-graph.json.
