# Characterization of the window helpers,
# libobs/util/windows/window-helpers.c: the window list the window and game
# capture property lists show, and the saved-window lookup their sources find
# their window by.
# The four functions stay EXPORTed in libobs, so the test links libobs and
# calls them; it does not compile the C source into itself. Windows only: it
# creates real windows with RegisterClassW() and CreateWindowExW().
# Target and test are declared in ../build/test-graph.d.
