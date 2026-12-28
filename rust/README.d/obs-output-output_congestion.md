# `obs-output::output_congestion`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-output-congestion.c.h` | `obs-output::output_congestion` | Public congestion callback query swapped in hybrid libobs (#4130). Preserves NULL debug diagnostic, missing-callback zero, exact callback data and one invocation, and the existing clamp including negative zero and NaN payloads. Real-header adapter layout, state-preserving original-C property parity and mutation coverage in the shared core test binary; unchanged C getter and clamp fixtures remain Tier 2 checks. |
