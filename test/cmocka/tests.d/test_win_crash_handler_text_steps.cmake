# Characterization of the crash-report text of
# libobs/obs-win-crash-handler.c, moved to
# libobs/obs-win-crash-handler-text.c before its port to rust/obs-core
# (win_crash_handler): the header, the thread banner, the frame line, the
# module line and the module-list header. Builds the moved file into itself
# (it takes no Windows type) and links libobs for dstr, so it runs on every
# platform. The functions are hidden in libobs, so this characterizes that C
# source; the test calls only them.
# Target and test are declared in ../build/test-graph.d.

# No _rust variant, as for test_windows_symbol_paths_steps: the shims' archive
# member (an obs_core codegen unit) also holds the other obs-core ports, which
# pull in obs-util's platform code, and would carry a second copy of libobs's
# Rust code beside the libobs this test links. The Tier 3 parity tests
# (rust/obs-core/tests/obs_core/win_crash_handler_parity.rs) compare the shims
# with this C instead.
