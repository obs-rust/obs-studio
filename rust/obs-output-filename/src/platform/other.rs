//! Any other host: file names cannot be created, so a reservation always
//! fails and the output reports the error when it opens the file, as it does
//! for an unwritable path.

use crate::{Create, Files};

/// The real file system.
pub struct RealFiles;

impl Files for RealFiles {
    fn create_exclusive(&self, _path: &[u8]) -> Create {
        Create::Failed
    }

    fn file_size(&self, _path: &[u8]) -> i64 {
        -1
    }

    fn remove(&self, _path: &[u8]) {}
}
