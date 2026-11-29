# obs_source_audio_render() (#5923) and its custom, submix and tick steps,
# one tick of the audio mix at a time. Mixing needs core video, so it runs
# (under xvfb-run) on Linux and skips without a display.
# Canonical target and test: test/cmocka/build/test-graph.json.
