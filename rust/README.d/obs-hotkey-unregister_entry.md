# `obs-hotkey::unregister_entry`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-hotkey-unregister-entry.c.h` | `obs-hotkey::unregister_entry` | Public single/pair unregistration dispatch through the existing lock/unlock seams, with exact size_t forwarding and no-core silence. The existing single remover and real C pair helper retain notification, binding/weak-owner release and member/hash/free order. Frozen Tier 2 recorder and existing API tests run unchanged; Tier 3 compares original-C seam traces with bounded edge/random calls. No intentional differences; no layouts cross the new boundary. |
