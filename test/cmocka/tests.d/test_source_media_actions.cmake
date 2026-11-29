# process_media_actions (#5902), reached through the core's video thread: a
# tick callback queues a batch with the obs_source_media_* calls (or straight
# into the queue), and the same frame's tick runs every action oldest first,
# its callback with the source's data then its signal (set-time none) on the
# source's own handler with only "source" in a fixed 128-byte calldata,
# unlocked, so callbacks may queue more for the same tick; a type outside the
# enum is dropped, a MEDIA_ACTION_NONE ends the tick. Linux with OpenGL,
# under xvfb-run.
# Target and test are declared in ../build/test-graph.json.
