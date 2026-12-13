//! The recording, replay buffer, screenshot and stream-dump file names
//! (obs-rust/obs-studio#6114), ported from
//! `frontend/utility/output-filename-format.c.h` and
//! `frontend/utility/output-filename-reserve.c.h`.
//!
//! [`format_filename`] turns the output's format string into a file name:
//! the prefix goes in front of the last path component, the suffix after it,
//! `\` becomes `/` so subdirectories stay subdirectories, and the characters
//! Windows filesystems reject (`* ? " | : > <`) become `_`.
//!
//! [`reserve`] picks the file a new output writes to and reserves it by
//! creating it empty with an exclusive create, so two outputs (or two OBS
//! instances) starting in the same second never get the same file. A name
//! that cannot be created for another reason (a missing directory, no
//! permission) is returned without a reservation and the output reports the
//! error when it opens the file. [`release`] removes a reservation the
//! output never wrote to, and [`Reservation`] is the owner of a file
//! reserved for an output that starts later than its name is chosen (the
//! Enhanced Broadcasting stream dump).
//!
//! The safe core works on bytes, as the C does: file names are UTF-8 in
//! practice but the format is not text. Host file-system calls, the UTF-8 to
//! wide conversion and the allocation the C API returns live in `platform`;
//! the C ABI shims are in `src/ffi/` and are compiled by the separate
//! `obs-output-filename-ffi` crate (the frontend links it through
//! `rust/obs-frontend`, and the Tier 2 tests link it through
//! `rust/libobs-rust`).
//!
//! # Known limits
//!
//! There is no Tier 3 differential oracle for this unit. The surface that
//! could differ is the platform file system (exclusive create,
//! `os_get_file_size()` and `os_unlink()`), which cannot be compared byte for
//! byte between two implementations without racing on the same names; the
//! format half has no state to compare either. The unchanged C
//! characterization is the parity baseline instead: the C units stay in the
//! tree and compile into builds without the frontend's Rust, so
//! `test_output_filename_format` and `test_output_filename_reserve` run the
//! same assertions against the Rust shims (hybrid builds) and the C (the
//! rollback build). The real `ffmpeg_muxer` case stays in its Linux/xvfb
//! Tier 2 lane.

#![deny(unsafe_code)]

#[doc(hidden)]
pub mod platform;

pub use platform::RealFiles;

/// What an exclusive create found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Create {
    /// The file did not exist and is now created, empty.
    Created,
    /// Something already has that name.
    Exists,
    /// The file could not be created for any other reason.
    Failed,
}

/// The host file-system calls the reservation makes. Implemented for the
/// real file system in [`RealFiles`]; tests use a directory of their own.
pub trait Files {
    /// Creates `path` as an empty file, failing if anything already has that
    /// name. One step, also between processes.
    fn create_exclusive(&self, path: &[u8]) -> Create;

    /// The size of `path`, or a negative value when it cannot be read (as
    /// `os_get_file_size()` returns).
    fn file_size(&self, path: &[u8]) -> i64;

    /// Removes `path`, ignoring errors.
    fn remove(&self, path: &[u8]);
}

/// A reserved file name, released while it is still empty.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Reservation {
    path: Option<Vec<u8>>,
}

impl Reservation {
    /// The held path, if any.
    pub fn path(&self) -> Option<&[u8]> {
        self.path.as_deref()
    }

    /// Takes over `path`, a file [`reserve`] created (`None` or empty when it
    /// created none). A reservation still held from an earlier attempt is
    /// cancelled first.
    pub fn hold(&mut self, files: &impl Files, path: Option<&[u8]>) {
        self.cancel(files);
        if let Some(path) = path.filter(|path| !path.is_empty()) {
            self.path = Some(path.to_vec());
        }
    }

    /// The output has started and owns the file now: it is kept.
    pub fn hand_over(&mut self) {
        self.path = None;
    }

    /// The output never started: the file is removed if it is still empty.
    pub fn cancel(&mut self, files: &impl Files) {
        if let Some(path) = self.path.take() {
            release(files, Some(&path));
        }
    }
}

/// Characters Windows filesystems reject, translated for the file name.
/// `\` becomes `/` so subdirectories in the format stay subdirectories.
fn replace_reserved(byte: u8) -> u8 {
    match byte {
        b'\\' => b'/',
        b'*' | b'?' | b'"' | b'|' | b':' | b'>' | b'<' => b'_',
        other => other,
    }
}

/// The file name `format` gives, with `prefix` in front of its last path
/// component and `suffix` after it. NULL arguments are the empty string.
pub fn format_filename(format: &[u8], prefix: &[u8], suffix: &[u8]) -> Vec<u8> {
    // The prefix goes in front of the last path component.
    let insert_pos = format
        .iter()
        .rposition(|&byte| byte == b'/' || byte == b'\\')
        .map_or(0, |slash| slash + 1);
    let prefix_space = prefix.last().is_some_and(|&last| last != b' ');
    let suffix_space = suffix.first().is_some_and(|&first| first != b' ');

    let mut out = Vec::with_capacity(format.len() + prefix.len() + suffix.len() + 3);
    out.extend_from_slice(&format[..insert_pos]);
    out.extend_from_slice(prefix);
    if prefix_space {
        out.push(b' ');
    }
    out.extend_from_slice(&format[insert_pos..]);
    if suffix_space {
        out.push(b' ');
    }
    out.extend_from_slice(suffix);

    for byte in &mut out {
        *byte = replace_reserved(*byte);
    }
    out
}

/// The first of `path`, `name (2).ext`, `name (3).ext`, ... (`name_2.ext`,
/// ... with `no_space`) that can be created exclusively, created empty.
/// With `overwrite`, `path` is returned unchanged and nothing is created.
/// Returns the chosen path and whether this call created it.
pub fn reserve(
    files: &impl Files,
    path: &[u8],
    no_space: bool,
    overwrite: bool,
) -> (Vec<u8>, bool) {
    if overwrite {
        return (path.to_vec(), false);
    }

    match files.create_exclusive(path) {
        Create::Exists => {}
        created => return (path.to_vec(), created == Create::Created),
    }

    // The same numbering FindBestFilename() used: "name (2).ext" or
    // "name_2.ext". A path without an extension is returned as it is. The
    // extension is looked for in the file name only, as
    // os_get_path_extension() does: a dot in a directory name is not one
    // (#6621).
    let Some(dot) = path
        .iter()
        .rposition(|&byte| matches!(byte, b'.' | b'/' | b'\\'))
        .filter(|&at| path[at] == b'.')
    else {
        return (path.to_vec(), false);
    };

    let mut test = Vec::with_capacity(path.len() + 8);
    for number in 2.. {
        test.clear();
        test.extend_from_slice(&path[..dot]);
        test.extend_from_slice(if no_space { b"_" } else { b" (" });
        test.extend_from_slice(number.to_string().as_bytes());
        if !no_space {
            test.push(b')');
        }
        test.extend_from_slice(&path[dot..]);

        match files.create_exclusive(&test) {
            Create::Exists => {}
            created => return (test, created == Create::Created),
        }
    }
    unreachable!("the numbering never ends")
}

/// Removes `path` if it is still empty, for an output that failed before
/// writing anything. A file the output wrote to is kept.
pub fn release(files: &impl Files, path: Option<&[u8]>) {
    if let Some(path) = path.filter(|path| !path.is_empty())
        && files.file_size(path) == 0
    {
        files.remove(path);
    }
}
