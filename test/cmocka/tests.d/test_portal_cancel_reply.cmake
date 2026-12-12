# A portal request cancelled while a reply to a call made with the same
# cancellable is being delivered (#2099). Runs the portal request code on a
# private D-Bus bus that the test starts itself, so it needs dbus-daemon, but no
# display, session bus, PipeWire or portal. Without dbus-daemon it exits with
# 77 and ctest reports it as skipped.
set(HAVE_OBS_PIPEWIRE FALSE)
if(TARGET OBS::pipewire)
  set(HAVE_OBS_PIPEWIRE TRUE)
  find_package(PkgConfig REQUIRED)
  pkg_check_modules(_portal_cancel_glib REQUIRED IMPORTED_TARGET glib-2.0 gobject-2.0)
endif()
# Registered once in build/test-graph.d, consumed by CMake and Cargo.
