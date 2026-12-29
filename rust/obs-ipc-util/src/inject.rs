//! The command line of game capture's inject helper
//! (`plugins/win-capture/inject-process-cmdline.h`) and the results of its
//! start (`plugins/win-capture/inject-helper-start.h`). No host code: the
//! process start itself is Windows-only, behind [`crate::platform`].

/// `OBS_GC_INJECT_CMDLINE_MAX`: the command line's buffer, in wide
/// characters, its terminating NUL included.
pub const COMMAND_LINE_MAX: usize = 4096;

/// `enum obs_gc_inject_start_result`.
#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartResult {
    /// The helper runs; the caller owns its process handle.
    Started = 0,
    /// A path was NULL, or did not become an absolute wide path.
    PathsNotConverted = 1,
    /// [`command_line`] returned `None`.
    NoCommandLine = 2,
    /// `CreateProcessW` failed, with the error it left.
    CreateFailed = 3,
}

impl StartResult {
    /// The result for a C `enum obs_gc_inject_start_result` value.
    pub fn from_raw(raw: i32) -> Option<StartResult> {
        [
            StartResult::Started,
            StartResult::PathsNotConverted,
            StartResult::NoCommandLine,
            StartResult::CreateFailed,
        ]
        .into_iter()
        .find(|result| *result as i32 == raw)
    }
}

/// `"<inject_path>" "<hook_dll>" <anti_cheat> <target_id>` and a NUL, as
/// `obs_gc_build_inject_command_line()` formats it, from paths without
/// their NUL. `None` for an empty path, or when the line and its NUL do not
/// fit [`COMMAND_LINE_MAX`] wide characters.
pub fn command_line(
    inject_path: &[u16],
    hook_dll: &[u16],
    anti_cheat: bool,
    target_id: u32,
) -> Option<Vec<u16>> {
    if inject_path.is_empty() || hook_dll.is_empty() {
        return None;
    }
    let tail = format!(" {} {target_id}", u8::from(anti_cheat));
    let mut line = Vec::with_capacity(inject_path.len() + hook_dll.len() + tail.len() + 6);
    line.push(u16::from(b'"'));
    line.extend_from_slice(inject_path);
    line.extend("\" \"".encode_utf16());
    line.extend_from_slice(hook_dll);
    line.push(u16::from(b'"'));
    line.extend(tail.encode_utf16());
    if line.len() >= COMMAND_LINE_MAX {
        return None;
    }
    line.push(0);
    Some(line)
}
