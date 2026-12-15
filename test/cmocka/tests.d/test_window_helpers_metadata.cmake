# Characterization of the window helpers' metadata functions, split from
# libobs/util/windows/window-helpers.c to
# libobs/util/windows/window-helpers-metadata.c: the saved window string
# codec, the exe/title/class reads, and the UWP class and child tests.
# The six functions stay EXPORTed in libobs, so the test links libobs and calls
# them; it does not compile the C source into itself. Windows only: it creates
# real windows with RegisterClassW() and CreateWindowExW().
# Target and test are declared in ../build/test-graph.d.
