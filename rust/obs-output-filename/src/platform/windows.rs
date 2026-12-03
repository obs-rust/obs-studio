//! Windows: the path is UTF-8, converted to wide the way
//! `os_utf8_to_wcs_ptr()` converts it (invalid UTF-8 cannot name a file), and
//! std's create-new is `CreateFileW(CREATE_NEW)`, the counterpart of
//! `_wopen(_O_CREAT | _O_EXCL)`.

use std::ffi::OsString;
use std::path::Path;

use crate::{Create, Files};

/// The real file system.
pub struct RealFiles;

/// The wide path for `bytes`; `None` when they are not UTF-8, as the C
/// conversion fails.
fn wide(bytes: &[u8]) -> Option<OsString> {
    std::str::from_utf8(bytes).ok().map(OsString::from)
}

impl Files for RealFiles {
    fn create_exclusive(&self, path: &[u8]) -> Create {
        let Some(path) = wide(path) else {
            return Create::Failed;
        };
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(Path::new(&path))
        {
            Ok(_file) => Create::Created,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => Create::Exists,
            Err(_) => Create::Failed,
        }
    }

    fn file_size(&self, path: &[u8]) -> i64 {
        wide(path).map_or(-1, |path| {
            std::fs::metadata(Path::new(&path)).map_or(-1, |metadata| metadata.len() as i64)
        })
    }

    fn remove(&self, path: &[u8]) {
        if let Some(path) = wide(path) {
            let _ = std::fs::remove_file(Path::new(&path));
        }
    }
}
