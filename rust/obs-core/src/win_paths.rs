//! Windows module suffix and built-in data lookup from `obs-windows-paths.c.h`.

use std::ffi::CStr;

pub fn module_extension() -> &'static CStr {
    c".dll"
}

/// Probe relative to the working directory first, then the executable.
/// The returned spelling is visible to callers, including the `..` components.
pub fn find_libobs_data_file(
    file: &[u8],
    mut exists: impl FnMut(&[u8]) -> bool,
    executable_path: impl FnOnce(&[u8]) -> Option<Vec<u8>>,
) -> Option<Vec<u8>> {
    const PREFIX: &[u8] = b"../../data/libobs/";

    let path = [PREFIX, file].concat();
    if exists(&path) {
        return Some(path);
    }

    let mut path = executable_path(PREFIX)?;
    path.extend_from_slice(file);
    exists(&path).then_some(path)
}
