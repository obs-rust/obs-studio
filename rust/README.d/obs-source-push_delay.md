# `obs-source::push_delay`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-source-push-to-delay.c.h` | `obs-source::push_delay` | Public delay setters (#4538): full uint64 storage and signed calldata payload, unconditional synchronous signals before audio-mutex unlock, NULL diagnostics and independent-source reentry. Reuses query fields and signal adapter; Tier 1 characterization, original-C Tier 3 and unchanged actual-library Tier 2. No intentional differences; Tier 4 does not apply. |
