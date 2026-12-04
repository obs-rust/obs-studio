# What obs_source_destroy_defer() does (#6001): the destroy signals, then the
# type's destroy once on the destruction thread (not for a source without
# data), the "destroyed" debug line with its private prefix, the audio
# hotkeys unregistered and everything the source allocated freed.
# Defined in ../build/test-graph.json.
