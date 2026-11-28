# obs_source_default_render (#5893), called directly on the graphics
# thread: a source with data is drawn once with the default effect and its
# "Draw" technique current, which is ended afterwards; a source without data
# is not drawn and no technique is begun. Linux with OpenGL, under xvfb-run.
# Registered once in build/test-graph.json, consumed by CMake and Cargo.
