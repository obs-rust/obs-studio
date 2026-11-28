# source_signal_audio_data() (#5880) through obs_source_output_audio() and
# the audio capture callbacks. obs_startup() needs a display on Linux, so it
# runs under xvfb-run and skips without one. Canonical target and test:
# test/cmocka/build/test-graph.json.
