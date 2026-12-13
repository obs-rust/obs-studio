//! Tier 1 for `output-filename-reserve.c` (#6114), 1:1 with
//! `test/cmocka/test_output_filename_reserve.c`: the reservation cases, the
//! thread and process races for one name, release/reuse, and the stream-dump
//! reservation owner. The Linux-only real `ffmpeg_muxer` case stays in its
//! Tier 2 lane.

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Barrier;
use std::sync::atomic::{AtomicU64, Ordering};

use obs_output_filename::{RealFiles, Reservation, release, reserve};

/// The file name both OBS instances chose in the report.
const ISSUE_NAME: &str = "2024-05-29 15-41-54";
/// A file name the stream dump's default format gives.
const DUMP_NAME: &str = "2026-10-16 06-07-13";
const THREADS: usize = 8;
const PROCESSES: usize = 4;
/// Set in a child of the process race, which only reserves the given name.
const HELPER: &str = "OBS_OUTPUT_FILENAME_RESERVE_HELPER";

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// A test directory, removed on drop.
struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let n = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "obs-output-filename-{tag}-{}-{n}",
            std::process::id()
        ));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn join(&self, name: &str) -> String {
        self.0.join(name).to_string_lossy().into_owned()
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn text(path: &[u8]) -> String {
    String::from_utf8_lossy(path).into_owned()
}

fn expect(what: &str, path: &[u8], expected: &str) {
    assert_eq!(text(path), expected, "{what}");
}

fn read(path: &str) -> String {
    fs::read_to_string(path).unwrap()
}

/// Checks that `n` outputs got `n` different files and that each file holds
/// what its own output wrote.
fn check_outputs(what: &str, paths: &[Vec<u8>], n: usize) {
    let mut distinct = 0;
    let mut survived = 0;
    for i in 0..n {
        let first = (0..i).all(|j| paths[j] != paths[i]);
        distinct += usize::from(first);
        let expected = format!("output {i}");
        if read(&text(&paths[i])) == expected {
            survived += 1;
        }
    }
    assert_eq!(
        (distinct, survived),
        (n, n),
        "{what}: {n} outputs started in the same second got {distinct} distinct files; {survived} of {n} recordings survived"
    );
}

fn run_thread_race(no_space: bool) {
    let dir = TempDir::new(if no_space {
        "threads-nospace"
    } else {
        "threads"
    });
    let candidate = dir.join(&format!("{ISSUE_NAME}.mkv"));
    let barrier = Barrier::new(THREADS);
    let paths: Vec<Vec<u8>> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..THREADS)
            .map(|i| {
                let (barrier, candidate) = (&barrier, &candidate);
                scope.spawn(move || {
                    // All outputs start in the same second.
                    barrier.wait();
                    let (path, _) = reserve(&RealFiles, candidate.as_bytes(), no_space, false);
                    // The muxers open their files once every output has a name.
                    barrier.wait();
                    fs::write(text(&path), format!("output {i}")).unwrap();
                    path
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|handle| handle.join().unwrap())
            .collect()
    });
    check_outputs(
        if no_space {
            "threads, no spaces"
        } else {
            "threads"
        },
        &paths,
        THREADS,
    );
}

/// A recording and a second output in one OBS, e.g. a second canvas.
#[test]
fn same_second_threads_get_distinct_files() {
    run_thread_race(false);
}

#[test]
fn same_second_threads_get_distinct_files_no_space() {
    run_thread_race(true);
}

/// Two OBS instances, as in the report. The C test forks and synchronizes on
/// pipes; this re-execs the test binary into a helper that only reserves.
#[test]
fn same_second_processes_get_distinct_files() {
    if let Ok(candidate) = std::env::var(HELPER) {
        let (path, _) = reserve(&RealFiles, candidate.as_bytes(), false, false);
        println!("PATH={}", text(&path));
        return;
    }

    let dir = TempDir::new("processes");
    let candidate = dir.join(&format!("{ISSUE_NAME}.mkv"));
    let exe = std::env::current_exe().expect("path of the test binary");
    // The name this case has in obs-tests-gpu, the frontend category binary.
    let filter = "output_filename::reserve::same_second_processes_get_distinct_files";
    let children: Vec<_> = (0..PROCESSES)
        .map(|_| {
            Command::new(&exe)
                .args(["--exact", filter, "--nocapture"])
                .env(HELPER, &candidate)
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .expect("spawn a reserving child")
        })
        .collect();

    let mut paths = Vec::new();
    for child in children {
        let out = child.wait_with_output().unwrap();
        assert!(
            out.status.success(),
            "a child failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let stdout = String::from_utf8_lossy(&out.stdout);
        let path = stdout
            .lines()
            .filter_map(|line| line.strip_prefix("PATH="))
            .next()
            .unwrap_or_else(|| panic!("a child did not report its file name: {stdout}"));
        fs::write(path, format!("output {}", paths.len())).unwrap();
        paths.push(path.as_bytes().to_vec());
    }
    check_outputs("processes", &paths, PROCESSES);
}

// ---------------------------------------------------------------------------
// the single-recording behaviour stays the same

#[test]
fn single_recording_keeps_its_name() {
    let dir = TempDir::new("single");
    let candidate = dir.join(&format!("{ISSUE_NAME}.mkv"));

    let (path, reserved) = reserve(&RealFiles, candidate.as_bytes(), false, false);
    expect("first recording", &path, &candidate);
    assert!(reserved);
    fs::write(text(&path), "first").unwrap();

    // A later recording with the same name gets " (2)", then " (3)".
    let second = dir.join(&format!("{ISSUE_NAME} (2).mkv"));
    let third = dir.join(&format!("{ISSUE_NAME} (3).mkv"));
    let (path, _) = reserve(&RealFiles, candidate.as_bytes(), false, false);
    expect("second recording", &path, &second);
    fs::write(text(&path), "second").unwrap();
    let (path, _) = reserve(&RealFiles, candidate.as_bytes(), false, false);
    expect("third recording", &path, &third);
    fs::write(text(&path), "third").unwrap();

    // "File name without space" gives "_2".
    let nospace = dir.join(&format!("{ISSUE_NAME}_2.mkv"));
    let (path, _) = reserve(&RealFiles, candidate.as_bytes(), true, false);
    expect("recording without spaces", &path, &nospace);

    expect("the first recording", read(&candidate).as_bytes(), "first");
}

#[test]
fn numbering_past_ten_stays_in_order() {
    let dir = TempDir::new("past-ten");
    let candidate = dir.join(&format!("{ISSUE_NAME}.mkv"));
    for _ in 2..=10 {
        let _ = reserve(&RealFiles, candidate.as_bytes(), false, false);
    }
    let eleventh = dir.join(&format!("{ISSUE_NAME} (10).mkv"));
    let (path, reserved) = reserve(&RealFiles, candidate.as_bytes(), false, false);
    expect("eleventh recording", &path, &eleventh);
    assert!(reserved);
}

/// "Overwrite if file exists": the same name, nothing created or truncated.
#[test]
fn overwrite_keeps_name_and_file() {
    let dir = TempDir::new("overwrite");
    let candidate = dir.join(&format!("{ISSUE_NAME}.mkv"));
    let fresh = dir.join("fresh.mkv");

    fs::write(&candidate, "old recording").unwrap();
    let (path, reserved) = reserve(&RealFiles, candidate.as_bytes(), false, true);
    expect("overwrite, existing file", &path, &candidate);
    assert!(!reserved, "overwrite must not reserve a file");
    expect(
        "the existing file",
        read(&candidate).as_bytes(),
        "old recording",
    );

    let (path, reserved) = reserve(&RealFiles, fresh.as_bytes(), false, true);
    expect("overwrite, new file", &path, &fresh);
    assert!(!reserved, "overwrite must not reserve a file");
    assert!(
        !fs::exists(&fresh).unwrap(),
        "overwrite must not create {fresh}"
    );
}

/// A path the output cannot write keeps its name, so the output reports the
/// error as before.
#[test]
fn unwritable_path_keeps_its_name() {
    let dir = TempDir::new("missing-dir");
    let candidate = dir.join(&format!("missing/{ISSUE_NAME}.mkv"));

    let (path, reserved) = reserve(&RealFiles, candidate.as_bytes(), false, false);
    expect("missing directory", &path, &candidate);
    assert!(
        !reserved,
        "a path in a missing directory cannot be reserved"
    );
}

/// A path without an extension that already exists is returned as is.
#[test]
fn existing_path_without_extension_is_returned() {
    let dir = TempDir::new("no-extension");
    let candidate = dir.join("recording");
    fs::write(&candidate, "taken").unwrap();

    let (path, reserved) = reserve(&RealFiles, candidate.as_bytes(), false, false);
    expect("path without an extension", &path, &candidate);
    assert!(!reserved);
}

/// A dot in a directory name is not the file's extension (#6621): a taken
/// path whose file name has no extension is returned as is, not numbered
/// inside the directory name (`videos (2).d/recording`).
#[test]
fn dot_in_directory_is_not_an_extension() {
    let dir = TempDir::new("dotted-dir");
    fs::create_dir(dir.join("videos.d")).unwrap();
    let candidate = dir.join("videos.d/recording");
    fs::write(&candidate, "taken").unwrap();

    let (path, reserved) = reserve(&RealFiles, candidate.as_bytes(), false, false);
    expect("dot in a directory name", &path, &candidate);
    assert!(!reserved);

    // A file that has an extension is still numbered beside it.
    let candidate = dir.join(&format!("videos.d/{ISSUE_NAME}.mkv"));
    fs::write(&candidate, "taken").unwrap();
    let (path, reserved) = reserve(&RealFiles, candidate.as_bytes(), false, false);
    expect(
        "extension under a dotted directory",
        &path,
        &dir.join(&format!("videos.d/{ISSUE_NAME} (2).mkv")),
    );
    assert!(reserved);
}

/// An output that fails to start leaves no empty file; one that wrote data
/// keeps it.
#[test]
fn release_removes_only_unwritten_reservations() {
    let dir = TempDir::new("release");
    let candidate = dir.join(&format!("{ISSUE_NAME}.mkv"));

    let (path, _) = reserve(&RealFiles, candidate.as_bytes(), false, false);
    release(&RealFiles, Some(&path));
    assert!(
        !fs::exists(text(&path)).unwrap(),
        "release left the empty reservation {}",
        text(&path)
    );

    let (path, _) = reserve(&RealFiles, candidate.as_bytes(), false, false);
    fs::write(text(&path), "recorded").unwrap();
    release(&RealFiles, Some(&path));
    assert_eq!(
        fs::metadata(text(&path)).unwrap().len(),
        8,
        "release removed the written file {}",
        text(&path)
    );

    release(&RealFiles, None);
}

// ---------------------------------------------------------------------------
// the stream dump of a failed go-live leaves no empty file

fn count_files(dir: &TempDir) -> usize {
    fs::read_dir(&dir.0)
        .unwrap()
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .count()
}

/// What GenerateMultitrackVideoStreamDumpConfig() does at each go-live: the
/// name is reserved and handed to the reservation.
fn reserve_dump(reservation: &mut Reservation, candidate: &str) -> Vec<u8> {
    let (path, reserved) = reserve(&RealFiles, candidate.as_bytes(), false, false);
    assert!(reserved, "could not reserve {candidate}");
    reservation.hold(&RealFiles, Some(&path));
    path
}

/// The go-live fails before the stream output starts (config download or
/// parse error): the dump's file goes away.
#[test]
fn failed_go_live_removes_dump_file() {
    let dir = TempDir::new("dump-failed");
    let candidate = dir.join(&format!("{DUMP_NAME}.flv"));
    let mut reservation = Reservation::default();

    let path = reserve_dump(&mut reservation, &candidate);
    reservation.cancel(&RealFiles);
    assert!(
        !fs::exists(text(&path)).unwrap(),
        "a failed go-live left the empty stream dump {}",
        text(&path)
    );
    assert!(
        reservation.path().is_none(),
        "the reservation still holds {} after cancel",
        text(reservation.path().unwrap_or_default())
    );
}

/// Three failed attempts, as a user retrying Start Streaming does: nothing
/// is left in the recording folder.
#[test]
fn repeated_failed_go_lives_leave_no_files() {
    let dir = TempDir::new("dump-retried");
    let candidate = dir.join(&format!("{DUMP_NAME}.flv"));
    let mut reservation = Reservation::default();
    for _ in 0..3 {
        let _ = reserve_dump(&mut reservation, &candidate);
        reservation.cancel(&RealFiles);
    }
    assert_eq!(
        count_files(&dir),
        0,
        "3 failed go-lives left empty files in the recording folder"
    );
}

/// A new go-live while an earlier reservation is still held (no failure or
/// start reported for it) does not leak the earlier file.
#[test]
fn new_go_live_replaces_an_unsettled_reservation() {
    let dir = TempDir::new("dump-replaced");
    let candidate = dir.join(&format!("{DUMP_NAME}.flv"));
    let mut reservation = Reservation::default();

    let first = reserve_dump(&mut reservation, &candidate);
    let second = reserve_dump(&mut reservation, &candidate);
    assert!(
        !fs::exists(text(&first)).unwrap(),
        "the earlier empty reservation {} was left behind",
        text(&first)
    );
    assert!(
        fs::exists(text(&second)).unwrap(),
        "the new reservation {} is missing",
        text(&second)
    );
    reservation.cancel(&RealFiles);
}

/// The stream starts and the dump output with it: the file is the dump's
/// now, even while it is still empty, and stays.
#[test]
fn started_dump_keeps_its_file() {
    let dir = TempDir::new("dump-started");
    let candidate = dir.join(&format!("{DUMP_NAME}.flv"));
    let mut reservation = Reservation::default();

    let path = reserve_dump(&mut reservation, &candidate);
    reservation.hand_over();
    // The frontend cancels on every later failure; nothing is held now.
    reservation.cancel(&RealFiles);
    assert!(
        fs::exists(text(&path)).unwrap(),
        "the started stream dump's file {} was removed",
        text(&path)
    );

    // A file the dump has written to survives a cancel, too.
    let written = reserve_dump(&mut reservation, &candidate);
    fs::write(text(&written), "FLV").unwrap();
    reservation.cancel(&RealFiles);
    assert_eq!(
        fs::metadata(text(&written)).unwrap().len(),
        3,
        "cancel removed the written stream dump {}",
        text(&written)
    );
}

/// "Overwrite if file exists" reserves nothing: an existing file of that
/// name, even an empty one, is not the reservation's to remove.
#[test]
fn unreserved_dump_path_is_left_alone() {
    let dir = TempDir::new("dump-unreserved");
    let candidate = dir.join(&format!("{DUMP_NAME}.flv"));
    let mut reservation = Reservation::default();

    fs::write(&candidate, "").unwrap();
    let (path, reserved) = reserve(&RealFiles, candidate.as_bytes(), false, true);
    reservation.hold(&RealFiles, reserved.then_some(path.as_slice()));
    reservation.cancel(&RealFiles);
    reservation.hold(&RealFiles, Some(b""));
    reservation.cancel(&RealFiles);
    assert!(
        fs::exists(&candidate).unwrap(),
        "cancel removed {candidate}, which it did not reserve"
    );
}
