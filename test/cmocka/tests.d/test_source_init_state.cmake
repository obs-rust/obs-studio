# The state obs_source_init() leaves a created source in (#5986): the
# defaults every type starts with, the output buffer of an audio or composite
# source, the mix buffer of a source with audio_mix, the recursive filter and
# async mutexes, and a transition's own initialization.
# Defined in ../build/test-graph.json.
