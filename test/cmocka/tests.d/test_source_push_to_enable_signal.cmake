# obs_source_push_to_enable_signal_changed (#5899), through
# obs_source_enable_push_to_mute and obs_source_enable_push_to_talk: one
# push_to_mute_changed or push_to_talk_changed per change, with "source" then
# "enabled" in a fixed 128-byte calldata, on the caller's thread under
# audio_mutex. No OBS startup, devices or display needed.
# Target and test are declared in ../build/test-graph.json.
