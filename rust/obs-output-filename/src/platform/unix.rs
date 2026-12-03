//! Unix: paths are bytes, and std's create-new is `O_WRONLY | O_CREAT |
//! O_EXCL | O_CLOEXEC` with mode 0666, exactly the C's exclusive open.

use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use crate::{Create, Files};

/// The real file system.
pub struct RealFiles;

impl Files for RealFiles {
    fn create_exclusive(&self, path: &[u8]) -> Create {
        let path = Path::new(OsStr::from_bytes(path));
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
        {
            Ok(_file) => Create::Created,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => Create::Exists,
            Err(_) => Create::Failed,
        }
    }

    fn file_size(&self, path: &[u8]) -> i64 {
        std::fs::metadata(Path::new(OsStr::from_bytes(path)))
            .map_or(-1, |metadata| metadata.len() as i64)
    }

    fn remove(&self, path: &[u8]) {
        let _ = std::fs::remove_file(Path::new(OsStr::from_bytes(path)));
    }
}
