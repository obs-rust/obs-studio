# `obs-core::output_protocol_registry`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-core-output-protocol-registry.c.h` | `obs-core::output_protocol_registry` | Exact byte membership and ordered borrowed enumeration, including NULL arguments, empty registries, duplicate entries, SIZE_MAX and unchanged output on failure. Reuses the existing byte-equality helper and read-only core pointer accessor; a private adapter retains the C darray layout. Tier 1 mirrors unchanged C registry characterization; Tier 3 compares original C and production adapter with bounded arbitrary byte names and real-header scalar layout checks. Tier 2 remains the unchanged hybrid/reference tests; Tier 4 does not apply. |
