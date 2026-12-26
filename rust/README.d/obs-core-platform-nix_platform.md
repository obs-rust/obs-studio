# `obs-core::platform::nix_platform`, `obs-core::ffi::nix_platform`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-nix-platform.c.h` | `obs-core::platform::nix_platform`, `obs-core::ffi::nix_platform` | Linux/BSD platform and borrowed display state, swapped through `LIBOBS_LINUX_PORTED_SOURCES`. Preserves X11_EGL/NULL defaults, independent values and borrowed pointer identity without locking. A thin C setter retains the C build's INVALID assertion before forwarding to hidden Rust state storage, because Corrosion always builds Rust in release mode. C characterization: `test_nix_platform`; Core category unit, ABI and differential operation-sequence tests retain the original C oracle. |
