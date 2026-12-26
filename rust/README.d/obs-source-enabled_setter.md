# `obs-source::enabled_setter`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-source-enabled-setter.c.h` | `obs-source::enabled_setter` | Swapped in hybrid `libobs`; the C reference keeps the unchanged extracted setter. Rejects NULL with its original debug diagnostic, stores the enabled bool before synchronous `enable` dispatch, and emits even for repeated values. Calldata retains the source pointer and C bool representation on a fixed 128-byte stack. Callback payload edits do not rewrite source state; reentrant setters retain their final write. Tier 1 covers state, order, repeats and NULL; Tier 3 checks the real private layout, unchanged C setter, full callback traces, payload mutation, reentrancy and diagnostics. Existing C audio/filter callers remain unchanged Tier 2 coverage. No intentional differences or new test binary. |
