# `obs-util::buffered_file_serializer`

| C source | Rust | Notes |
|---|---|---|
| `libobs/util/buffered-file-serializer.c` | `obs-util::buffered_file_serializer` | `SERIALIZE_SEEK_END` subtracts from the virtual write position. Chunks under 64 KiB stay off disk until free, a discontinuous seek, or `chunk_size`. A flushed chunk goes out through `File::write`, so those bytes can show up before close. C's `fwrite` can keep them in the stdio buffer until `fclose`. If a seek fails or targets a negative offset, Rust stops before writing the chunk and wakes blocked producers. C ignores the failure and can write at the previous offset. Debug and error `blog` lines are not emitted. A null serializer pointer to `buffered_file_serializer_free` returns. A null data pointer with a non-zero size returns 0. |
