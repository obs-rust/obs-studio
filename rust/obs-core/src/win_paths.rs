//! Windows module suffix and built-in data lookup from `obs-windows-paths.c.h`.

use std::ffi::CStr;

pub fn module_extension() -> &'static CStr {
    todo!()
}

/// Return the first existing candidate, keeping the exact bytes we probed.
pub fn find_libobs_data_file(
    _file: &[u8],
    _exists: impl FnMut(&[u8]) -> bool,
    _executable_path: impl FnOnce(&[u8]) -> Option<Vec<u8>>,
) -> Option<Vec<u8>> {
    todo!()
}
