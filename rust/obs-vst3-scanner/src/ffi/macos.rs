use std::path::Path;

pub(crate) fn prepare_process() {}

pub(crate) fn is_candidate(path: &Path) -> bool {
    path.is_dir()
}

pub(crate) fn metadata_root(path: &Path) -> Option<&Path> {
    Some(path)
}
