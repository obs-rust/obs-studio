# `obs-core::ui_task_handler`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-ui-task-handler.c.h` | `obs-core::ui_task_handler` | Stores the UI handler before the non-waiting NULL-data bootstrap, with no lock across reentrant dispatch. The safe Rust thread-local marker changes only when the private callback executes and survives replacement/clearing; the private C task-thread query calls its hidden shim. Core layout and handler storage remain in C behind checked field adapters. Tier 1 mirrors unchanged `test_ui_task_handler`; Tier 3 compares the original C setter/bootstrap with the Rust FFI over bounded operation sequences, callback identities, deferred execution and missing-handler drops. Tier 2 runs the unchanged public characterization against both libraries. No intentional behavior differences for valid initialized-core calls; Tier 4 does not apply. |
