# A failed RTMP connection detached its connect thread before clearing
# stream->connecting, so destroying the output from the "stop" signal (as
# Aitum Multistream does) joined a detached thread: a crash on upstream OBS,
# a frozen UI here. Builds the real rtmp-stream.c with a fake output whose
# service has no server URL, so no network is needed.
# Defined in ../build/test-graph.d.
