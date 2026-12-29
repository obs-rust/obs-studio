//! Tier 1 and Tier 3: `obs_gc_start_inject_helper()` really starts a
//! helper, the Rust one and the C reference (`obs_c_oracle::
//! inject_helper_start`) on the same inputs (#7695). Windows-only; on Linux
//! CI it runs under Wine.
//!
//! The helper is this test executable under the name `inject-helper64.exe`
//! (a hard link or a copy in a temporary directory). Started under that
//! name, a C runtime initializer below writes the command line it got next
//! to it and exits with [`STAND_IN_EXIT`] before `main`, so no test runs in
//! the child.

use obs_c_oracle::inject_helper_start as c;
use obs_ipc_util::ffi::obs_gc_start_inject_helper;
use obs_ipc_util::inject::StartResult;
use std::ffi::{CStr, CString, c_char, c_void};
use std::path::{Path, PathBuf};
use std::ptr;

const STAND_IN: &str = "inject-helper64.exe";
const RECORD: &str = "command-line.utf16";
const STAND_IN_EXIT: u32 = 23;
const WAIT_MS: u32 = 30_000;
const WAIT_OBJECT_0: u32 = 0;
const ERROR_FILE_NOT_FOUND: u32 = 2;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCommandLineW() -> *const u16;
    fn WaitForSingleObject(handle: *mut c_void, milliseconds: u32) -> u32;
    fn GetExitCodeProcess(handle: *mut c_void, code: *mut u32) -> i32;
    fn GetProcessId(handle: *mut c_void) -> u32;
    fn CloseHandle(handle: *mut c_void) -> i32;
}

/// In a process started as [`STAND_IN`]: record the command line, exit.
extern "C" fn record_when_stand_in() {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    if !exe
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.eq_ignore_ascii_case(STAND_IN))
    {
        return;
    }
    // SAFETY: the process's own NUL-terminated command line, read only.
    let line = unsafe {
        let start = GetCommandLineW();
        let mut len = 0;
        while *start.add(len) != 0 {
            len += 1;
        }
        std::slice::from_raw_parts(start, len)
    };
    let bytes: Vec<u8> = line.iter().flat_map(|unit| unit.to_le_bytes()).collect();
    let _ = std::fs::write(exe.with_file_name(RECORD), bytes);
    std::process::exit(STAND_IN_EXIT as i32);
}

/// A C++-style initializer of the C runtime: runs before `main`.
#[used]
#[unsafe(link_section = ".CRT$XCU")]
static RECORD_WHEN_STAND_IN: extern "C" fn() = record_when_stand_in;

/// A temporary directory holding the stand-in helper at `<dir>\<sub>`.
struct Helper {
    _root: tempfile::TempDir,
    dir: PathBuf,
}

impl Helper {
    fn new(sub: &str) -> Helper {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join(sub);
        std::fs::create_dir_all(&dir).unwrap();
        let exe = std::env::current_exe().unwrap();
        let helper = dir.join(STAND_IN);
        if std::fs::hard_link(&exe, &helper).is_err() {
            std::fs::copy(&exe, &helper).unwrap();
        }
        Helper { _root: root, dir }
    }

    fn exe(&self) -> PathBuf {
        self.dir.join(STAND_IN)
    }

    fn hook(&self) -> PathBuf {
        self.dir.join("graphics-hook64.dll")
    }

    /// The command line the last helper recorded, and removes it.
    fn take_record(&self) -> Option<String> {
        let path = self.dir.join(RECORD);
        let bytes = std::fs::read(&path).ok()?;
        std::fs::remove_file(&path).unwrap();
        let (pairs, rest) = bytes.as_chunks::<2>();
        assert!(rest.is_empty(), "odd record length");
        let units: Vec<u16> = pairs.iter().map(|pair| u16::from_le_bytes(*pair)).collect();
        Some(String::from_utf16(&units).unwrap())
    }
}

fn text(path: &Path) -> String {
    path.to_str().unwrap().to_owned()
}

fn c_path(path: &Path) -> CString {
    CString::new(text(path)).unwrap()
}

/// What one start did.
#[derive(Debug, PartialEq, Eq)]
struct Outcome {
    result: StartResult,
    /// The helper ran as the returned process: its exit code.
    exit_code: Option<u32>,
    /// `*error`, if written.
    error: Option<u32>,
    /// The command line the helper got.
    command_line: Option<String>,
}

type Start = unsafe fn(*const c_char, *const c_char, bool, u32, *mut *mut c_void, *mut u32) -> i32;

unsafe fn start_rust(
    inject: *const c_char,
    hook: *const c_char,
    anti_cheat: bool,
    id: u32,
    process: *mut *mut c_void,
    error: *mut u32,
) -> i32 {
    // SAFETY: forwarded.
    let result =
        unsafe { obs_gc_start_inject_helper(inject, hook, anti_cheat, id, process, error) };
    result as i32
}

unsafe fn start_c(
    inject: *const c_char,
    hook: *const c_char,
    anti_cheat: bool,
    id: u32,
    process: *mut *mut c_void,
    error: *mut u32,
) -> i32 {
    // SAFETY: forwarded.
    unsafe { c::oracle_obs_gc_start_inject_helper(inject, hook, anti_cheat, id, process, error) }
}

const UNTOUCHED_PROCESS: *mut c_void = 0x5a5a as *mut c_void;
const UNTOUCHED_ERROR: u32 = 0xdead_beef;

fn run(
    start: Start,
    helper: &Helper,
    inject: Option<&CStr>,
    hook: Option<&CStr>,
    anti_cheat: bool,
    id: u32,
) -> Outcome {
    let mut process = UNTOUCHED_PROCESS;
    let mut error = UNTOUCHED_ERROR;
    // SAFETY: NULL or C strings that outlive the call; writable outputs.
    let raw = unsafe {
        start(
            inject.map_or(ptr::null(), CStr::as_ptr),
            hook.map_or(ptr::null(), CStr::as_ptr),
            anti_cheat,
            id,
            &mut process,
            &mut error,
        )
    };
    let result = StartResult::from_raw(raw).unwrap_or_else(|| panic!("result {raw}"));
    let exit_code = (result == StartResult::Started).then(|| {
        assert_ne!(process, UNTOUCHED_PROCESS, "no process handle");
        // SAFETY: the process handle the start returned, closed once.
        unsafe {
            assert_ne!(GetProcessId(process), 0, "not a process handle");
            assert_eq!(WaitForSingleObject(process, WAIT_MS), WAIT_OBJECT_0);
            let mut code = 0;
            assert_ne!(GetExitCodeProcess(process, &mut code), 0);
            assert_ne!(CloseHandle(process), 0);
            code
        }
    });
    if result != StartResult::Started {
        assert_eq!(process, UNTOUCHED_PROCESS, "{result:?} wrote a process");
    }
    Outcome {
        result,
        exit_code,
        error: (error != UNTOUCHED_ERROR).then_some(error),
        command_line: helper.take_record(),
    }
}

/// Runs the Rust start, then the C one, on the same inputs; both must do
/// the same. The Rust outcome.
fn both(
    helper: &Helper,
    inject: Option<&CStr>,
    hook: Option<&CStr>,
    anti_cheat: bool,
    id: u32,
) -> Outcome {
    let rust = run(start_rust, helper, inject, hook, anti_cheat, id);
    let c = run(start_c, helper, inject, hook, anti_cheat, id);
    assert_eq!(rust, c, "Rust and C started the helper differently");
    rust
}

fn started(command_line: String) -> Outcome {
    Outcome {
        result: StartResult::Started,
        exit_code: Some(STAND_IN_EXIT),
        error: None,
        command_line: Some(command_line),
    }
}

#[test]
fn a_direct_hook_starts_the_helper_with_absolute_paths_and_the_process_id() {
    let helper = Helper::new("obs");
    // `sub\..` must be gone: both paths are made absolute.
    let inject = helper.dir.join("sub").join("..").join(STAND_IN);
    let hook = helper
        .dir
        .join("sub")
        .join("..")
        .join("graphics-hook64.dll");
    let outcome = both(
        &helper,
        Some(&c_path(&inject)),
        Some(&c_path(&hook)),
        false,
        4242,
    );
    assert_eq!(
        outcome,
        started(format!(
            "\"{}\" \"{}\" 0 4242",
            text(&helper.exe()),
            text(&helper.hook())
        ))
    );
}

#[test]
fn an_anti_cheat_hook_passes_1_and_the_thread_id() {
    let helper = Helper::new("obs");
    let outcome = both(
        &helper,
        Some(&c_path(&helper.exe())),
        Some(&c_path(&helper.hook())),
        true,
        u32::MAX,
    );
    assert_eq!(
        outcome,
        started(format!(
            "\"{}\" \"{}\" 1 4294967295",
            text(&helper.exe()),
            text(&helper.hook())
        ))
    );
}

#[test]
fn a_path_outside_ascii_reaches_the_helper_unchanged() {
    let helper = Helper::new("Spiel Ü 夏");
    let outcome = both(
        &helper,
        Some(&c_path(&helper.exe())),
        Some(&c_path(&helper.hook())),
        false,
        1,
    );
    assert_eq!(
        outcome,
        started(format!(
            "\"{}\" \"{}\" 0 1",
            text(&helper.exe()),
            text(&helper.hook())
        ))
    );
}

#[test]
fn a_missing_helper_fails_with_the_error_of_the_start() {
    let helper = Helper::new("obs");
    let missing = helper.dir.join("inject-helper32.exe");
    let outcome = both(
        &helper,
        Some(&c_path(&missing)),
        Some(&c_path(&helper.hook())),
        false,
        1,
    );
    assert_eq!(
        outcome,
        Outcome {
            result: StartResult::CreateFailed,
            exit_code: None,
            error: Some(ERROR_FILE_NOT_FOUND),
            command_line: None,
        }
    );
}

#[test]
fn a_path_that_is_not_utf8_is_converted_lossily_and_names_no_helper() {
    // libobs replaces the bad bytes instead of failing the conversion, so
    // the start goes as far as `CreateProcessW`, in the C as in the Rust.
    let helper = Helper::new("obs");
    let invalid = CString::new(vec![0xff, 0xfe]).unwrap();
    let outcome = both(
        &helper,
        Some(&invalid),
        Some(&c_path(&helper.hook())),
        false,
        1,
    );
    assert_eq!(
        outcome,
        Outcome {
            result: StartResult::CreateFailed,
            exit_code: None,
            error: Some(ERROR_FILE_NOT_FOUND),
            command_line: None,
        }
    );
}

#[test]
fn a_path_that_does_not_convert_starts_nothing() {
    let helper = Helper::new("obs");
    let exe = c_path(&helper.exe());
    let hook = c_path(&helper.hook());
    let empty = CString::new("").unwrap();
    let nothing = Outcome {
        result: StartResult::PathsNotConverted,
        exit_code: None,
        error: None,
        command_line: None,
    };
    for (inject, hook) in [
        (None, Some(hook.as_c_str())),
        (Some(exe.as_c_str()), None),
        (None, None),
        (Some(empty.as_c_str()), Some(hook.as_c_str())),
        (Some(exe.as_c_str()), Some(empty.as_c_str())),
    ] {
        assert_eq!(
            both(&helper, inject, hook, false, 1),
            nothing,
            "{inject:?} {hook:?}"
        );
    }
}
