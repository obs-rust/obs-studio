# `obs-output::output_module`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-output-module.c.h` | `obs-output::output_module` | #4654: borrowed module lookup and stored load state through shared `obs-util::module_registry::{Registry, Query, find}`. Real-header adapters select output IDs only; empty lists leave both query pointers unread, with no source-style NULL or scene/group override. Tier 1 mirrors unchanged C characterization; bounded original-C Tier 3 checks identity, all seven states, exact C-string bytes and immutable storage. No intentional behavior differences on defined C inputs. |
