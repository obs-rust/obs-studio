# obs_source_video_tick() (#5964): the shell around its steps (the plugin's
# video_tick, the rendered flags cleared last, the activate count loaded
# after the show edge, the filter texrender reset), through the video
# thread. It runs (under xvfb-run) on Linux and skips without a display.
# Canonical target and test: test/cmocka/build/test-graph.json.
