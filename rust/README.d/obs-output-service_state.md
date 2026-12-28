# `obs-output::service_state`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-service-state.c.h` | `obs-output::service_state` | Hidden state accessors (#3840), using a private C field view without changing service/output layouts. Plain bool/pointer loads and stores; detach clears only the output reverse link, clear_output only the service link, get_control borrows without reference changes. NULL services and detach with no live output are undefined in C and excluded from differential inputs. |
