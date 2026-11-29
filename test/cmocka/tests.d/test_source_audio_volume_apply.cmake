# obs_source_apply_audio_volume() (#5915): the volume and the queued audio
# actions of a source, one tick of the audio mix at a time. Mixing needs core
# video, so it runs (under xvfb-run) on Linux and skips without a display.
# Canonical target and test: test/cmocka/build/test-graph.json.
