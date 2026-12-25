# `obs-data`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-data.c` | `obs-data` | Swapped in hybrid `libobs`. Objects, items and arrays are `Arc<RwLock<_>>`, so they can be shared across threads like the C objects (atomic reference count, concurrent reads); a set of a new name is one step under the write lock, so two threads cannot add the same name twice (C can). JSON text comes from jansson 2.14, same flags as the C file. Item pointers stay stable across set; C may realloc the item. A user value left in place when `set_autoselect` changes the type is not read back as the new type; those getters return the empty value. The safe core replaces a file by removing the destination and renaming, and it does not log; the C shim calls `os_quick_write_utf8_file` and `os_quick_write_utf8_file_safe`. A null name, or a null vec out-pointer, does nothing. `obs_data_newref` stays inline in the header. |
