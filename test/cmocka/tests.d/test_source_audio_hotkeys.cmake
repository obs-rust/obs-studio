# obs_source_init_audio_hotkeys (#5897), through obs_source_create: a public
# audio input registers the mute/unmute and monitor-on/off pairs, then
# push-to-mute and push-to-talk, owned by the source with the source as data,
# and stores their IDs; a video input, a filter, a private audio input and an
# unknown type register nothing and keep the invalid IDs. Uses core audio and
# the hotkey core (Linux), like test_source_push_hotkeys.
# Target and test are declared in ../build/test-graph.json.
