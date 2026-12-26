mod oracle_fragments;
mod oracle_incremental;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

/// FNV-1a 64-bit over the bytes that change what the oracle archive contains:
/// this script, every *.c, *.h, and *.m under `oracle/`, `vendor/`, `libobs/`
/// and `deps/w32-pthreads/`, and the flag list. The whole of libobs is hashed
/// because oracle wrappers `#include` libobs sources and headers directly, so
/// any libobs edit can change the compiled archive. zccache keys an rlib on
/// argv + Rust inputs but never hashes the native archive a build script
/// bundles, so without this an oracle-affecting change can be served a stale
/// cached rlib (zackees/zccache#1945). `env!()` in src/lib.rs turns the value
/// into a rustc `env-dep`, which zccache does fold into the artifact key.
/// No new dependency: a simple stable hash is enough for change detection.
fn oracle_input_hash(roots: &[PathBuf], flags: &[&str]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    let mut mix = |bytes: &[u8]| {
        let (chunks, remainder) = bytes.as_chunks::<8>();
        for chunk in chunks {
            let word = u64::from_le_bytes(*chunk);
            h ^= word;
            h = h.wrapping_mul(0x100000001b3);
        }
        for &b in remainder {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x100000001b3);
        }
    };
    let hash_file = |path: &Path, mix: &mut dyn FnMut(&[u8])| {
        mix(path.to_string_lossy().as_bytes());
        mix(&std::fs::read(path).unwrap_or_else(|e| panic!("read {}: {e}", path.display())));
    };
    hash_file(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("build.rs")
            .as_path(),
        &mut mix,
    );
    hash_file(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("legacy/obs-video-render-size.inc"),
        &mut mix,
    );
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    hash_file(&manifest.join("oracle_fragments.rs"), &mut mix);
    hash_file(&manifest.join("oracle_incremental.rs"), &mut mix);
    for fragment in oracle_fragments::paths(&manifest.join("oracle.d")) {
        hash_file(&fragment, &mut mix);
    }
    for entry in oracle_fragments::load(&manifest.join("oracle.d")) {
        hash_file(
            &manifest
                .parent()
                .unwrap()
                .parent()
                .unwrap()
                .join(entry.source),
            &mut mix,
        );
    }
    let mut hash_inputs: Vec<PathBuf> = Vec::new();
    for root in roots {
        if root.is_file() {
            hash_inputs.push(root.clone());
        } else {
            collect_c_sources(root, &mut hash_inputs);
        }
    }
    hash_inputs.sort();
    for path in &hash_inputs {
        hash_file(path, &mut mix);
    }
    for flag in flags {
        mix(flag.as_bytes());
    }
    h
}

fn collect_c_sources(dir: &Path, out: &mut Vec<PathBuf>) {
    if !dir.is_dir() {
        return;
    }
    for entry in std::fs::read_dir(dir).unwrap_or_else(|e| panic!("read {}: {e}", dir.display())) {
        let path = entry.expect("dir entry").path();
        if path.is_dir() {
            collect_c_sources(&path, out);
        } else if path
            .extension()
            .is_some_and(|e| e == "c" || e == "h" || e == "m")
        {
            out.push(path);
        }
    }
}

/// Copies `[start line, end line]` (inclusive, matched by prefix) out of an
/// original plugin source, verbatim. Used where the whole file cannot be
/// compiled without a GPU SDK (plugins/obs-nvenc needs nv-codec-headers): the
/// oracle compiles exactly the original lines it needs. Panics if the markers
/// move, so a C change that breaks the extraction fails the build.
fn extract_c(src: &Path, start: &str, end: &str) -> String {
    let text =
        std::fs::read_to_string(src).unwrap_or_else(|e| panic!("read {}: {e}", src.display()));
    let lines: Vec<&str> = text.lines().collect();
    let first = lines
        .iter()
        .position(|l| l.starts_with(start))
        .unwrap_or_else(|| panic!("{}: no line starting with {start:?}", src.display()));
    let last = lines[first..]
        .iter()
        .position(|l| l.starts_with(end))
        .map(|i| first + i)
        .unwrap_or_else(|| panic!("{}: no {end:?} after {start:?}", src.display()));
    let mut out = format!(
        "#line {} \"{}\"\n",
        first + 1,
        src.display().to_string().replace('\\', "/")
    );
    for l in &lines[first..=last] {
        out.push_str(l);
        out.push('\n');
    }
    out
}

/// Keep an implementation verbatim after its native build PCH. The oracle
/// supplies the unit's own headers instead of unrelated libobs dependencies
/// (notably zlib, which the Windows Rust test runners do not install).
fn extract_after_libobs_pch(src: &Path) -> String {
    // Graphics sources use the graphics module's own PCH (#3260).
    const GRAPHICS_PCH: &str = "#include \"libobs/build/libobs-graphics.pch.h\"";
    let text = std::fs::read_to_string(src).expect("read lifecycle implementation");
    if text.contains(GRAPHICS_PCH) {
        return extract_after_pch(src, GRAPHICS_PCH);
    }
    extract_after_pch(src, "#include \"libobs/build/libobs.pch.h\"")
}

/// [`extract_after_libobs_pch`] for an implementation whose precompiled
/// header include line is `pch_line`.
fn extract_after_pch(src: &Path, pch_line: &str) -> String {
    let text = std::fs::read_to_string(src).expect("read lifecycle implementation");
    let (prefix, body) = text
        .split_once(pch_line)
        .expect("lifecycle implementation must include its libobs PCH");
    let body = body
        .strip_prefix("\r\n")
        .or_else(|| body.strip_prefix('\n'))
        .expect("libobs PCH include must occupy its own line");
    format!(
        "#line {} \"{}\"\n{body}",
        prefix.lines().count() + 2,
        src.display().to_string().replace('\\', "/")
    )
}

/// Discover the `libobs/obs-*-fields.c.h` glob without a per-port registry.
/// Preserve hyphenated names when an oracle includes them; otherwise map
/// hyphens to underscores, as the original oracle wrappers expect.
fn write_field_adapter_extracts(libobs: &Path, extract_dir: &Path, oracle_dir: &Path) {
    let mut sources = Vec::new();
    collect_c_sources(oracle_dir, &mut sources);
    let mut included_inc = HashSet::new();
    for path in &sources {
        let source = std::fs::read_to_string(path).expect("read oracle source");
        let mut rest = source.as_str();
        while let Some(pos) = rest.find("#include \"") {
            let after = &rest[pos + "#include \"".len()..];
            if let Some(end) = after.find('"') {
                let name = &after[..end];
                if name.ends_with(".inc") {
                    included_inc.insert(name.to_owned());
                }
                rest = &after[end + 1..];
            } else {
                break;
            }
        }
    }
    let mut adapters: Vec<PathBuf> = std::fs::read_dir(libobs)
        .expect("read libobs field adapters")
        .map(|entry| entry.expect("libobs directory entry").path())
        .filter(|path| {
            path.is_file()
                && path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.starts_with("obs-") && name.ends_with("-fields.c.h"))
        })
        .collect();
    adapters.sort();
    for src in adapters {
        let name = src.file_name().unwrap().to_str().unwrap();
        let stem = name
            .strip_prefix("obs-")
            .unwrap()
            .strip_suffix(".c.h")
            .unwrap();
        let hyphenated = format!("{stem}.inc");
        let output = if included_inc.contains(&hyphenated) {
            hyphenated
        } else {
            format!("{}.inc", stem.replace('-', "_"))
        };
        let out_path = extract_dir.join(output);
        let content = extract_after_libobs_pch(&src);
        oracle_incremental::write_if_changed(&out_path, content.as_bytes())
            .expect("write field adapter extract");
    }
}

/// The C optimization level the shipped libobs uses: RelWithDebInfo compiles
/// with `-O2 -g` for GCC/Clang and `/O2` for MSVC (cmake/common/compiler_common.cmake,
/// `build-project.yaml`). `cargo bench` instead builds this crate at opt-level 3,
/// and a C oracle at `-O3` vectorizes audio loops the shipped C leaves scalar,
/// so the bench reported the Rust as 3-4x faster than C where users see parity
/// (#3127). Clamp only the oracle's C; the Rust side stays at the profile's
/// level because its shipped profile is `release` (opt-level 3).
const SHIPPED_C_OPT_LEVEL: u32 = 2;

/// Oracle wrappers whose Rust counterparts (`obs-media-io`, via
/// `[profile.dev.package.obs-media-io] opt-level = 3`) always compile
/// optimized even in `cargo test`. Compiling these header-math wrappers at
/// `-O0` leaves `powf(10.0f, x)` as `_powf` while optimized Rust and shipped
/// `-O2` `libobs` both lower it to Apple libSystem's `___exp10f` on macOS,
/// which differs from `_powf` by 1 ULP on `x86_64-apple-darwin` (#7630).
const SHIPPED_OPT_ORACLE_FILES: &[&str] = &["audio_math.c", "audio_controls.c"];

/// [`SHIPPED_C_OPT_LEVEL`] when the Cargo profile is optimized; a debug or
/// test profile keeps cc's default `-O0`.
fn shipped_c_opt_level() -> Option<u32> {
    let level = std::env::var("OPT_LEVEL").ok()?.parse::<u32>().ok()?;
    (level >= SHIPPED_C_OPT_LEVEL).then_some(SHIPPED_C_OPT_LEVEL)
}

/// The strict GCC/Clang warnings enabled so far (obs-rust/obs-studio#516).
/// Add a flag once every target builds clean under it.
const STRICT_FLAGS: &[&str] = &[
    "-Wvla",
    "-Wshadow",
    "-Wundef",
    "-Wdouble-promotion",
    "-Wstrict-prototypes",
    "-Wformat=2",
    "-Wformat-nonliteral",
    "-Wpedantic",
    "-Wcast-qual",
    "-Wsign-conversion",
    "-Wconversion",
    "-Wmissing-prototypes",
];

/// On windows-gnu, libgcc's emutls (`__emutls_get_address`) calls the POSIX
/// pthread symbols and treats `pthread_key_t` as a 32-bit unsigned long.
/// w32-pthreads, which the oracle links in one object, uses a pointer-sized
/// `pthread_key_t`. High-entropy ASLR then makes the truncated key fault
/// (`STATUS_ACCESS_VIOLATION` in `pthread_getspecific`, obs-rust/obs-studio#441).
/// Wine and a debugger heap sit in the low 4GB, so the truncated pointer still
/// works there. Renaming the oracle's copies leaves the unprefixed symbols for
/// libwinpthread. MSVC has no libgcc, so it keeps the original names.
macro_rules! gnu_oracle_renames {
    ($($name:ident),* $(,)?) => {
        &[$((stringify!($name), concat!("oracle_", stringify!($name)))),*]
    };
}

const GNU_ORACLE_RENAMES: &[(&str, &str)] = gnu_oracle_renames!(
    pthread_attr_destroy,
    pthread_attr_getdetachstate,
    pthread_attr_getinheritsched,
    pthread_attr_getschedparam,
    pthread_attr_getschedpolicy,
    pthread_attr_getscope,
    pthread_attr_getstackaddr,
    pthread_attr_getstacksize,
    pthread_attr_init,
    pthread_attr_setdetachstate,
    pthread_attr_setinheritsched,
    pthread_attr_setschedparam,
    pthread_attr_setschedpolicy,
    pthread_attr_setscope,
    pthread_attr_setstackaddr,
    pthread_attr_setstacksize,
    pthread_barrier_destroy,
    pthread_barrier_init,
    pthread_barrier_wait,
    pthread_barrierattr_destroy,
    pthread_barrierattr_getpshared,
    pthread_barrierattr_init,
    pthread_barrierattr_setpshared,
    pthread_cancel,
    pthread_cond_broadcast,
    pthread_cond_destroy,
    pthread_cond_init,
    pthread_cond_signal,
    pthread_cond_timedwait,
    pthread_cond_wait,
    pthread_condattr_destroy,
    pthread_condattr_getpshared,
    pthread_condattr_init,
    pthread_condattr_setpshared,
    pthread_create,
    pthread_delay_np,
    pthread_detach,
    pthread_equal,
    pthread_exit,
    pthread_getconcurrency,
    pthread_getschedparam,
    pthread_getspecific,
    pthread_getunique_np,
    pthread_getw32threadhandle_np,
    pthread_getw32threadid_np,
    pthread_join,
    pthread_key_create,
    pthread_key_delete,
    pthread_kill,
    pthread_mutex_consistent,
    pthread_mutex_destroy,
    pthread_mutex_init,
    pthread_mutex_lock,
    pthread_mutex_timedlock,
    pthread_mutex_trylock,
    pthread_mutex_unlock,
    pthread_mutexattr_destroy,
    pthread_mutexattr_getkind_np,
    pthread_mutexattr_getpshared,
    pthread_mutexattr_getrobust,
    pthread_mutexattr_gettype,
    pthread_mutexattr_init,
    pthread_mutexattr_setkind_np,
    pthread_mutexattr_setpshared,
    pthread_mutexattr_setrobust,
    pthread_mutexattr_settype,
    pthread_num_processors_np,
    pthread_once,
    pthread_rwlock_destroy,
    pthread_rwlock_init,
    pthread_rwlock_rdlock,
    pthread_rwlock_timedrdlock,
    pthread_rwlock_timedwrlock,
    pthread_rwlock_tryrdlock,
    pthread_rwlock_trywrlock,
    pthread_rwlock_unlock,
    pthread_rwlock_wrlock,
    pthread_rwlockattr_destroy,
    pthread_rwlockattr_getpshared,
    pthread_rwlockattr_init,
    pthread_rwlockattr_setpshared,
    pthread_self,
    pthread_setcancelstate,
    pthread_setcanceltype,
    pthread_setconcurrency,
    pthread_setschedparam,
    pthread_setspecific,
    pthread_spin_destroy,
    pthread_spin_init,
    pthread_spin_lock,
    pthread_spin_trylock,
    pthread_spin_unlock,
    pthread_testcancel,
    pthread_timechange_handler_np,
    pthread_win32_process_attach_np,
    pthread_win32_process_detach_np,
    pthread_win32_test_features_np,
    pthread_win32_thread_attach_np,
    pthread_win32_thread_detach_np,
    sched_get_priority_max,
    sched_get_priority_min,
    sched_getscheduler,
    sched_setscheduler,
    sched_yield,
    sem_close,
    sem_destroy,
    sem_getvalue,
    sem_init,
    sem_open,
    sem_post,
    sem_post_multiple,
    sem_timedwait,
    sem_trywait,
    sem_unlink,
    sem_wait,
);

/// Generate the bench unit list from `benches/port_comparison` so a port adds
/// its file and edits nothing shared (#1997): the `#[path] mod` lines and the
/// `modules![...]` call used to be two hand-kept lists every port appended to,
/// and two ports touching one file collided in the merge queue.
///
/// The file stem is the module name, so a file that would shadow a prelude
/// path is named around it: `core.rs` is `core_units.rs`, because a `mod core`
/// at the crate root would make the units' `use core::ffi::...` ambiguous.
fn write_port_comparison_units(out_dir: &Path, manifest: &Path) {
    let dir = manifest.join("benches/port_comparison");
    let mut units: Vec<String> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("read {}: {e}", dir.display()))
        .map(|entry| entry.expect("dir entry").path())
        .filter(|path| path.extension().is_some_and(|e| e == "rs"))
        .map(|path| {
            path.file_stem()
                .expect("a .rs file has a stem")
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    units.sort();

    // `#[path]` with an absolute path, not `mod x { include!(..) }`: the unit
    // files open with `//!` inner docs, which `include!` cannot carry.
    let modules: String = units
        .iter()
        .map(|unit| {
            let path = dir.join(format!("{unit}.rs"));
            format!(
                "#[path = \"{}\"]\nmod {unit};\n",
                path.to_string_lossy().replace('\\', "/")
            )
        })
        .collect();
    oracle_incremental::write_if_changed(
        &out_dir.join("port_comparison_modules.rs"),
        modules.as_bytes(),
    )
    .expect("write port_comparison_modules.rs");

    let calls: String = units
        .iter()
        .map(|unit| format!("    module(criterion, \"{unit}\", {unit}::benchmarks);\n"))
        .collect();
    oracle_incremental::write_if_changed(
        &out_dir.join("port_comparison_units.rs"),
        format!(
            "/// Runs every bench unit, one per file in `benches/port_comparison`\
             \n/// (#1997). It grows by one call per unit, so it is long by design.\n\
             #[allow(clippy::too_many_lines, reason = \"one generated call per bench unit\")]\n\
             fn run_units(criterion: &mut Criterion) {{\n{calls}}}\n"
        )
        .as_bytes(),
    )
    .expect("write port_comparison_units.rs");

    println!("cargo:rerun-if-changed={}", dir.display());
}

#[expect(clippy::cognitive_complexity, reason = "one block per ported module")]
#[expect(clippy::too_many_lines, reason = "one block per ported module")]
fn main() {
    let manifest = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let out_dir =
        PathBuf::from(std::env::var_os("OUT_DIR").expect("build script runs with OUT_DIR"));
    println!("cargo:rerun-if-env-changed=OBS_ORACLE_NO_INCREMENTAL");
    let incremental_enabled = std::env::var_os("OBS_ORACLE_NO_INCREMENTAL")
        .is_none_or(|value| value.is_empty() || value == "0");
    let is_msvc_env = std::env::var("CARGO_CFG_TARGET_ENV").ok().as_deref() == Some("msvc");
    let script_files = [
        manifest.join("build.rs"),
        manifest.join("oracle_fragments.rs"),
        manifest.join("oracle_incremental.rs"),
    ];
    write_port_comparison_units(&out_dir, &manifest);
    // No canonicalize(): on Windows it yields a verbatim `\\?\` path, and
    // MSVC cannot resolve `#include "util/..."` against such an include dir.
    // CARGO_MANIFEST_DIR is already absolute.
    let libobs = manifest
        .ancestors()
        .nth(2)
        .expect("rust/obs-c-oracle has a repo root two levels up")
        .join("libobs");

    let unix = std::env::var_os("CARGO_CFG_UNIX").is_some();
    let windows = std::env::var_os("CARGO_CFG_WINDOWS").is_some();
    let gio = if unix && std::env::var("CARGO_CFG_TARGET_OS").ok().as_deref() != Some("macos") {
        pkg_config::Config::new().probe("gio-2.0").ok()
    } else {
        None
    };
    // The Wayland keysym tables (oracle/nix_wayland_keys.c) name xkbcommon's
    // keysyms, a header of defines only. Without it (macOS, Windows, a host
    // without libxkbcommon-dev) a stand-in with the same names and the
    // values of rust/obs-hotkey (nix_wayland_keys/keysyms.rs) takes its
    // place: the tables still compare case by case, and only the values
    // themselves go unchecked (the parity test asks which header it got).
    let xkbcommon = if unix && std::env::var("CARGO_CFG_TARGET_OS").ok().as_deref() != Some("macos")
    {
        pkg_config::Config::new()
            .cargo_metadata(false)
            .probe("xkbcommon")
            .ok()
    } else {
        None
    };
    let mut oracle = cc::Build::new();
    let c_opt_level = shipped_c_opt_level();
    if c_opt_level.is_some() {
        oracle.opt_level(SHIPPED_C_OPT_LEVEL);
    }
    // Rust never fuses `a * b + c` into an FMA, but GCC/Clang may (clang's
    // default -ffp-contract=on does so on aarch64), which would make float
    // oracles such as vec2_norm (`x*x + y*y`) differ in the last bit from the
    // Rust port. Pin the C oracle to unfused IEEE operations. MSVC does not
    // contract under its default /fp:precise.
    let mut flags: Vec<&str> = Vec::new();
    // Owned -D flags for the input hash. build.rs is hashed too; these keep
    // the flag list complete when the rename set changes beside the script.
    let mut owned_flags: Vec<String> = Vec::new();
    // Warnings are errors (obs-rust/obs-studio#516): cc maps these to
    // -Wall -Wextra -Werror, or /W4 /WX for MSVC and clang-cl. STRICT_FLAGS
    // is the ratchet toward the full strict set: a flag joins once every
    // target is clean under it (#516 lists the remaining ones).
    oracle
        .warnings(true)
        .extra_warnings(true)
        .warnings_into_errors(true);
    flags.extend(["-Wall", "-Wextra", "-Werror"]);
    if !oracle.get_compiler().is_like_msvc() {
        for flag in STRICT_FLAGS {
            oracle.flag(flag);
            flags.push(flag);
        }
    }
    if oracle.get_compiler().is_like_msvc() {
        // As the shipped libobs build (cmake/windows/compilerconfig.cmake).
        oracle.define("_CRT_SECURE_NO_WARNINGS", None);
        flags.push("-D_CRT_SECURE_NO_WARNINGS");
        // /W4 is stricter than the shipped /W3. C4702 (unreachable code)
        // only fires inside the vendored uthash HASH_* macros, whose
        // uthash_fatal path does not return. C4127 is the same macros'
        // `do { ... } while (0)`.
        oracle.flag("/wd4702");
        flags.push("/wd4702");
        oracle.flag("/wd4127");
        flags.push("/wd4127");
        // obs-internal.h uses a C11 flexible array for caption_text.text.
        // MSVC diagnoses it as extension C4200 even in C11 mode (#1427).
        oracle.flag("/wd4200");
        flags.push("/wd4200");
    }
    if oracle.get_compiler().is_like_clang() {
        // soldr's Apple toolchains pass -fuse-ld=lld in CFLAGS, unused by a
        // compile-only invocation; keep the warning, not the error.
        oracle.flag("-Wno-error=unused-command-line-argument");
        flags.push("-Wno-error=unused-command-line-argument");
    }
    let windows_gnu =
        windows && std::env::var("CARGO_CFG_TARGET_ENV").ok().as_deref() == Some("gnu");
    if windows_gnu {
        // audio-io.c includes <Windows.h>. MinGW's header is windows.h, and
        // a case-sensitive host (Ubuntu's windows-gnu link) will not find
        // the capital name. This directory is first, so the wrapper is the
        // one that gets included.
        oracle.include("oracle/mingw-case");
        // C99 printf (%zu) from MinGW's stdio, matching PRINTFATTR's
        // __gnu_printf__ archetype there.
        oracle.define("__USE_MINGW_ANSI_STDIO", Some("1"));
        flags.push("-D__USE_MINGW_ANSI_STDIO=1");
        // GCC 15 rejects `struct stat` in platform.h's prototype unless a
        // previous include has declared it. Force that for the oracle only.
        oracle.flag("-include").flag("sys/stat.h");
        owned_flags.push("-include sys/stat.h".to_string());
        // MinGW's isfinite() is a type-generic macro whose float branch
        // casts its argument to float. GCC checks that branch even for a
        // double, so audio-math.h's `isfinite((double)db)` (a public header)
        // trips -Wfloat-conversion here only. The Linux, macOS and clang
        // builds keep the check (obs-rust/obs-studio#2648).
        oracle.flag("-Wno-float-conversion");
        flags.push("-Wno-float-conversion");
        // audio-monitoring/win32/wasapi-output-monitor.c.h is shipped MSVC C:
        // it defines its GUIDs as `extern const GUID x = {...}`, which GCC
        // warns about by default with no -W flag to name, and it spells the
        // logging context with __FUNCTION__, a GNU extension -Wpedantic
        // rejects. The shipped build compiles the file with MSVC only; this
        // cross build exists to prove the C compiles and links for the ABI,
        // so keep the warnings and drop only their promotion to errors
        // (obs-rust/obs-studio#6800).
        oracle.flag("-Wno-error");
        flags.push("-Wno-error");
        for (from, to) in GNU_ORACLE_RENAMES {
            oracle.define(from, Some(*to));
            owned_flags.push(format!("-D{from}={to}"));
        }
        // libgcc's unprefixed pthread_* must resolve to MinGW winpthreads.
        println!("cargo:rustc-link-lib=pthread");
    }
    if !oracle.get_compiler().is_like_msvc() {
        oracle.flag("-ffp-contract=off");
        flags.push("-ffp-contract=off");
        // libobs is built with -fno-strict-aliasing (cmake/common/compiler_common.cmake,
        // cmake/linux/compilerconfig.cmake); the oracle must match the shipped C.
        oracle.flag("-fno-strict-aliasing");
        flags.push("-fno-strict-aliasing");
        // libobs/util/sse-intrin.h takes SSE from SIMDe outside MSVC. The
        // stand-in keeps `cargo test` free of a SIMDe install.
        oracle.include("oracle/sse-shim");
    }
    // Every oracle/*.c is compiled (obs-rust/obs-studio#137): a port adds its
    // wrapper file, not a line here. `*_posix.c` wrappers are Unix-only
    // (pipe-posix.c needs <spawn.h>) and `*_windows.c` wrappers are
    // Windows-only (pipe-windows.c needs <windows.h>).
    let mut sources: Vec<PathBuf> = std::fs::read_dir(manifest.join("oracle"))
        .expect("read oracle/")
        .map(|e| e.expect("dir entry").path())
        .filter(|p| p.extension().is_some_and(|e| e == "c"))
        .filter(|p| unix || !p.to_string_lossy().ends_with("_posix.c"))
        .filter(|p| windows || !p.to_string_lossy().ends_with("_windows.c"))
        // The D-Bus and portal oracles need GIO headers. Keep other oracle
        // families testable on hosts where GIO is not installed.
        .filter(|p| {
            gio.is_some()
                || p.file_name()
                    .is_none_or(|n| n != "dbus_inhibit_posix.c" && n != "portal_inhibit_posix.c")
        })
        // The original platform-windows.c has only ever been an MSVC
        // translation unit; under MinGW -Wall -Werror (#516) it fails on
        // headers and format checks, not on anything the port compares.
        // Its oracle and the tests that use it are MSVC-only (#707).
        .filter(|p| !(windows_gnu && p.file_name().is_some_and(|n| n == "platform_windows.c")))
        .collect();
    sources.sort();
    if let Some(gio) = &gio {
        for include in &gio.include_paths {
            oracle.include(include);
        }
    }
    match &xkbcommon {
        Some(xkbcommon) => {
            for include in &xkbcommon.include_paths {
                oracle.include(include);
            }
        }
        None => {
            let standin = out_dir.join("xkb-standin");
            write_xkb_keysyms_standin(&standin, &manifest);
            oracle.include(&standin);
        }
    }
    // Keep the oracle's threading helpers private. The Rust obs-util crate
    // exports the real libobs os_event/os_sem/os_set_thread_name symbols;
    // the C oracle must call its renamed copy so both implementations can link
    // into the same test executable. Unix includes them from
    // oracle/threading_posix.c, Windows from oracle/threading_windows.c.
    if unix || windows {
        for (from, to) in [
            ("os_event_init", "oracle_os_event_init"),
            ("os_event_destroy", "oracle_os_event_destroy"),
            ("os_event_wait", "oracle_os_event_wait"),
            ("os_event_timedwait", "oracle_os_event_timedwait"),
            ("os_event_try", "oracle_os_event_try"),
            ("os_event_signal", "oracle_os_event_signal"),
            ("os_event_reset", "oracle_os_event_reset"),
            ("os_sem_init", "oracle_os_sem_init"),
            ("os_sem_destroy", "oracle_os_sem_destroy"),
            ("os_sem_post", "oracle_os_sem_post"),
            ("os_sem_wait", "oracle_os_sem_wait"),
            ("os_set_thread_name", "oracle_os_set_thread_name"),
        ] {
            oracle.define(from, Some(to));
        }
    }
    // plugins/obs-nvenc loader parity (obs-rust/obs-studio#520): the
    // original load_cuda_lib(), cuda_functions[] and load_nvenc_lib(),
    // extracted verbatim for oracle/obs_nvenc_loader.c.
    let nvenc_dir = libobs.with_file_name("plugins").join("obs-nvenc");
    let extract_dir = out_dir.join("obs-nvenc-extract");
    std::fs::create_dir_all(&extract_dir).expect("create obs-nvenc-extract");
    let cuda_load = nvenc_dir.join("cuda-load.c.h");
    let nvenc_load = nvenc_dir.join("nvenc-load.c.h");
    for (name, src, start, end) in [
        (
            "load_cuda_lib.inc",
            &cuda_load,
            "bool load_cuda_lib(void)",
            "}",
        ),
        (
            "cuda_functions.inc",
            &cuda_load,
            "typedef struct cuda_function {",
            "static const size_t num_cuda_funcs",
        ),
        (
            "load_nvenc_lib.inc",
            &nvenc_load,
            "bool load_nvenc_lib(void)",
            "}",
        ),
    ] {
        oracle_incremental::write_if_changed(
            &extract_dir.join(name),
            extract_c(src, start, end).as_bytes(),
        )
        .expect("write extract");
    }
    // The parts of libobs-opengl that need no GL headers (#7697), for
    // oracle/opengl_module.c.
    let opengl_dir = libobs.with_file_name("libobs-opengl");
    for (name, src, starts) in [
        (
            "opengl-identity.inc",
            opengl_dir.join("gl-subsystem.c.h"),
            &[
                "const char *device_get_name(void)",
                "int device_get_type(void)",
                "const char *device_preprocessor_name(void)",
            ][..],
        ),
        (
            "opengl-init-winsys.inc",
            opengl_dir.join("gl-nix.c.h"),
            &["static void init_winsys(void)"][..],
        ),
    ] {
        println!("cargo:rerun-if-changed={}", src.display());
        let text: String = starts
            .iter()
            .map(|start| extract_c(&src, start, "}"))
            .collect();
        oracle_incremental::write_if_changed(&extract_dir.join(name), text.as_bytes())
            .expect("write libobs-opengl extract");
    }
    // The whole shader translator (#7710), for oracle/gl_shaderparser.c.
    let gl_shaderparser = opengl_dir.join("gl-shaderparser.c.h");
    oracle_incremental::write_if_changed(
        &extract_dir.join("gl-shaderparser.inc"),
        extract_after_pch(
            &gl_shaderparser,
            "#include \"libobs-opengl/build/opengl.pch.h\"",
        )
        .as_bytes(),
    )
    .expect("write gl-shaderparser extract");
    // Buffers, textures and GPU timers (#7710), for oracle/gl_buffers.c and
    // oracle/gl_textures.c.
    for (name, file) in [
        ("opengl-helpers.inc", "gl-helpers.c.h"),
        ("opengl-vertexbuffer.inc", "gl-vertexbuffer.c.h"),
        ("opengl-indexbuffer.inc", "gl-indexbuffer.c.h"),
        ("opengl-zstencil.inc", "gl-zstencil.c.h"),
        ("opengl-texture2d.inc", "gl-texture2d.c.h"),
        ("opengl-texture3d.inc", "gl-texture3d.c.h"),
        ("opengl-texturecube.inc", "gl-texturecube.c.h"),
        ("opengl-stagesurf.inc", "gl-stagesurf.c.h"),
        ("opengl-shader.inc", "gl-shader.c.h"),
    ] {
        let text = extract_after_pch(
            &opengl_dir.join(file),
            "#include \"libobs-opengl/build/opengl.pch.h\"",
        );
        oracle_incremental::write_if_changed(&extract_dir.join(name), text.as_bytes())
            .expect("write libobs-opengl extract");
    }
    let timers: String = [
        "gs_timer_t *device_timer_create(",
        "gs_timer_range_t *device_timer_range_create(",
        "static void timer_chain_next(",
        "void gs_timer_destroy(",
        "void gs_timer_begin(",
        "void gs_timer_end(",
        "static int gl_timer_query_available(",
        "static uint64_t gl_timer_query_result(",
        "bool gs_timer_get_data(",
        "void gs_timer_range_destroy(",
        "void gs_timer_range_begin(",
        "void gs_timer_range_end(",
        "bool gs_timer_range_get_data(",
    ]
    .iter()
    .map(|start| extract_c(&opengl_dir.join("gl-subsystem.c.h"), start, "}"))
    .collect();
    oracle_incremental::write_if_changed(&extract_dir.join("opengl-timers.inc"), timers.as_bytes())
        .expect("write GPU timer extract");
    let textures: String = [
        "void convert_sampler_info(",
        "static GLuint create_gl_sampler(",
        "gs_samplerstate_t *device_samplerstate_create(",
        "static inline bool samplerstate_owns_obj(",
        "void gs_samplerstate_destroy(",
        "void device_forget_texture(",
        "enum gs_texture_type device_get_texture_type(",
        "struct fbo_info *get_fbo(",
        "void device_copy_texture_region(",
        "void device_copy_texture(",
    ]
    .iter()
    .map(|start| extract_c(&opengl_dir.join("gl-subsystem.c.h"), start, "}"))
    .collect();
    oracle_incremental::write_if_changed(
        &extract_dir.join("opengl-textures.inc"),
        textures.as_bytes(),
    )
    .expect("write texture extract");
    // Texture units and loaded shaders, for oracle/gl_shaders.c.
    let subsystem = opengl_dir.join("gl-subsystem.c.h");
    let units: String = [
        "static void clear_textures(",
        "static void strip_mipmap_filter(",
        "static GLuint get_sampler_obj(",
        "static bool device_bind_sampler_unit(",
        "static inline bool apply_swizzle(",
        "static inline struct gs_shader_param *get_texture_param(",
        "static void device_load_texture_internal(",
        "void device_load_texture(",
        "void device_load_texture_srgb(",
        "static bool load_sampler_on_textures(",
        "void device_load_samplerstate(",
        "void device_load_vertexshader(",
        "static void load_default_pixelshader_samplers(",
        "void device_load_pixelshader(",
        "gs_shader_t *device_get_vertex_shader(",
        "gs_shader_t *device_get_pixel_shader(",
        "static inline struct gs_program *find_program(",
        "static inline struct gs_program *get_shader_program(",
    ]
    .iter()
    .map(|start| extract_c(&subsystem, start, "}"))
    .collect();
    oracle_incremental::write_if_changed(&extract_dir.join("opengl-units.inc"), units.as_bytes())
        .expect("write texture unit extract");
    // Render targets, render state and drawing, for oracle/gl_shaders.c.
    let drawing: String = [
        "enum gs_color_space device_get_color_space(",
        "uint32_t device_get_height(",
        "gs_texture_t *device_get_render_target(",
        "gs_zstencil_t *device_get_zstencil_target(",
        "static bool get_tex_dimensions(",
        "static inline struct fbo_info *get_fbo_by_tex(",
        "static bool set_current_fbo(",
        "static bool attach_rendertarget(",
        "static bool attach_zstencil(",
        "static bool set_target(",
        "void device_set_render_target(",
        "void device_set_render_target_with_color_space(",
        "void device_set_cube_render_target(",
        "void device_enable_framebuffer_srgb(",
        "bool device_framebuffer_srgb_enabled(",
        "void device_begin_scene(",
        "static inline bool can_render(",
        "static void update_viewproj_matrix(",
        "void device_draw(",
        "void device_clear(",
        "void device_set_cull_mode(",
        "enum gs_cull_mode device_get_cull_mode(",
        "void device_enable_blending(",
        "void device_enable_depth_test(",
        "void device_enable_stencil_test(",
        "void device_enable_stencil_write(",
        "void device_enable_color(",
        "void device_blend_function(",
        "void device_blend_function_separate(",
        "void device_blend_op(",
        "void device_depth_function(",
        "void device_stencil_function(",
        "void device_stencil_op(",
        "static inline uint32_t get_target_height(",
        "void device_set_viewport(",
        "void device_get_viewport(",
        "void device_set_scissor_rect(",
        "void device_ortho(",
        "void device_frustum(",
        "void device_projection_push(",
        "void device_projection_pop(",
        "void device_debug_marker_begin(",
        "void device_debug_marker_end(",
    ]
    .iter()
    .map(|start| extract_c(&subsystem, start, "}"))
    .collect();
    oracle_incremental::write_if_changed(
        &extract_dir.join("opengl-drawing.inc"),
        drawing.as_bytes(),
    )
    .expect("write drawing extract");
    let draw = extract_c(&subsystem, "void device_draw(", "}");
    let from = draw
        .find("\tprogram = get_shader_program(device);")
        .unwrap();
    let to = draw.find("\tupdate_viewproj_matrix(device);").unwrap();
    oracle_incremental::write_if_changed(
        &extract_dir.join("opengl-draw-program.inc"),
        &draw.as_bytes()[from..to],
    )
    .expect("write draw extract");
    // The first of the two is the one for macOS.
    let stage = extract_c(
        &opengl_dir.join("gl-stagesurf.c.h"),
        "void device_stage_texture(",
        "}",
    );
    assert!(stage.contains("glReadPixels"));
    oracle_incremental::write_if_changed(
        &extract_dir.join("opengl-stage-macos.inc"),
        stage.as_bytes(),
    )
    .expect("write staging extract");
    println!("cargo:rerun-if-changed={}", opengl_dir.display());
    // The precompiled header finds its own headers by name.
    oracle.include(&opengl_dir);
    // glad.h declares functions with empty parameter lists.
    let glad = libobs.with_file_name("deps").join("glad");
    if oracle.get_compiler().is_like_msvc() {
        oracle.include(glad.join("include"));
    } else {
        oracle.flag("-isystem").flag(glad.join("include"));
    }
    println!("cargo:rerun-if-changed=legacy/obs-video-render-size.inc");
    oracle_incremental::write_if_changed(
        &extract_dir.join("scene-ref-source.inc"),
        [
            extract_c(
                &libobs.join("obs-source-refs.c.h"),
                "void obs_source_release(",
                "}",
            ),
            extract_c(
                &libobs.join("obs-source-weak-refs.c.h"),
                "void obs_weak_source_release(",
                "}",
            ),
            extract_c(
                &libobs.join("obs-source-refs.c.h"),
                "obs_source_t *obs_source_get_ref(",
                "}",
            ),
            extract_c(
                &libobs.join("obs-source-refs.c.h"),
                "obs_source_t *obs_weak_source_get_source(",
                "}",
            ),
        ]
        .concat()
        .as_bytes(),
    )
    .expect("write original source lifetime helpers for scene reference parity");
    // The original FFmpeg selector, without its production PCH or reference
    // entry point. Both version branches compile over narrow access doubles.
    let orientation = extract_after_pch(
        &libobs.join("graphics/graphics-ffmpeg-orientation.c.h"),
        "#include \"libobs/build/libobs-media.pch.h\"",
    );
    oracle_incremental::write_if_changed(
        &extract_dir.join("image-orientation.inc"),
        orientation
            .split("/* C-reference entry point")
            .next()
            .expect("selector precedes reference entry point")
            .as_bytes(),
    )
    .expect("write image orientation extract");
    let render_test = libobs.join("../test/cmocka/test_video_render_passes.c");
    println!("cargo:rerun-if-changed={}", render_test.display());
    let render_mock = std::fs::read_to_string(&render_test).expect("read render characterization");
    let render_mock = render_mock
        .split("#include \"video-render-passes-under-test.h\"")
        .next()
        .unwrap();
    let render_mock = render_mock
        .replace("width", "record_width")
        .replace("height", "record_height")
        .replace("passes", "record_passes");
    let render_mock = render_mock
        .replace("gs_texture_get_record_width", "gs_texture_get_width")
        .replace("gs_texture_get_record_height", "gs_texture_get_height");
    oracle_incremental::write_if_changed(
        &extract_dir.join("video-render-passes-mocks.inc"),
        render_mock
            .replace("#include <cmocka.h>", "#include <stdlib.h>\n#define assert_true(x) do { if (!(x)) abort(); } while (0)\n#define assert_false(x) assert_true(!(x))\n#define assert_int_equal(a,b) assert_true((a)==(b))\n#define assert_ptr_equal(a,b) assert_true((a)==(b))\n#define assert_null(x) assert_true((x)==NULL)\n#define assert_string_equal(a,b) assert_true(strcmp((a),(b))==0)")
            .as_bytes(),
    )
    .expect("write render recording double");
    // Reuse production field adapters over the real private layouts, without
    // the broad production PCH; each getter oracle supplies its own headers.
    write_field_adapter_extracts(&libobs, &extract_dir, &manifest.join("oracle"));
    // The push-to setters' signal builder and forwarding seam, extracted
    // verbatim into obs-source-push-to-enable-signal.c.h (#5899). Compile the
    // same real builder in the oracle, not a model signal.
    let source = libobs.join("obs-source-push-to-enable-signal.c.h");
    let mut push_signal = extract_c(
        &libobs.join("obs-source-output-flags.c.h"),
        "uint32_t obs_source_get_output_flags(",
        "}",
    );
    push_signal.push_str(&extract_c(
        &libobs.join("obs-source-get-name.c.h"),
        "const char *obs_source_get_name(",
        "}",
    ));
    push_signal.push_str(&extract_c(
        &source,
        "static void source_signal_push_to_changed(",
        "}",
    ));
    push_signal.push_str(&extract_c(
        &source,
        "void obs_source_push_to_enable_signal_changed(",
        "}",
    ));
    oracle_incremental::write_if_changed(
        &extract_dir.join("source-push-to-enable-signal.inc"),
        push_signal.as_bytes(),
    )
    .expect("write push-to signal seam");

    oracle_incremental::write_if_changed(
        &extract_dir.join("object-ref-weak.inc"),
        [
            extract_c(
                &libobs.join("obs-weak-object-refs.c.h"),
                "void obs_weak_object_release(",
                "}",
            ),
            extract_c(
                &libobs.join("obs-weak-object-refs.c.h"),
                "obs_object_t *obs_weak_object_get_object(",
                "}",
            ),
        ]
        .concat()
        .as_bytes(),
    )
    .expect("write original generic weak reference helpers");
    // Each new oracle extract owns a fragment, never another build.rs block.
    for entry in oracle_fragments::load(&manifest.join("oracle.d")) {
        let src = libobs
            .parent()
            .expect("libobs has a repo root")
            .join(entry.source);
        println!("cargo:rerun-if-changed={}", src.display());
        let text = if entry.pch == "auto" {
            extract_after_libobs_pch(&src)
        } else {
            extract_after_pch(&src, &entry.pch)
        };
        oracle_incremental::write_if_changed(&extract_dir.join(entry.output), text.as_bytes())
            .expect("write oracle fragment extract");
    }
    oracle_incremental::write_if_changed(
        &extract_dir.join("video-scale-effects-caller.inc"),
        extract_c(
            &libobs.join("obs-video.c.h"),
            "static inline gs_effect_t *get_scale_effect(",
            "}",
        )
        .as_bytes(),
    )
    .expect("write real scale-effect caller extract");
    oracle.include(&extract_dir);

    oracle
        .include(&libobs)
        // The libobs implementation files include their precompiled header by
        // its repo-root path ("libobs/build/...", BUILD.md).
        .include(libobs.parent().expect("libobs has a parent"))
        // happy-eyeballs' PCH includes its public header and the host's
        // socket/platform header by bare name, as its CMake target does.
        .include(libobs.with_file_name("shared").join("happy-eyeballs"))
        .include(
            libobs
                .with_file_name("shared")
                .join("happy-eyeballs")
                .join("hosts")
                .join(if windows { "windows" } else { "posix" }),
        )
        // obs.h (for obs-hevc.c, obs-av1.c and obs-avc.c) needs the CMake-generated obsconfig.h.
        .include("oracle/obsconfig")
        // libobs/util/uthash.h includes <uthash.h>, a system header CMake
        // finds for the real build. The Rust test runners have no uthash
        // package, so the text-lookup oracle uses a vendored copy of the
        // same release (2.3.0, BSD-1-Clause, see vendor/uthash/LICENSE).
        .include(manifest.join("vendor/uthash"))
        // obs-properties.c includes obs-internal.h, which includes
        // <caption/caption.h> from deps/libcaption (headers only).
        .include(libobs.with_file_name("deps").join("libcaption"))
        // pulseaudio-stream-flags.h includes <pulse/def.h>. The stand-in
        // forwards to libpulse's header where one is installed and defines
        // the values the oracle needs where not (oracle/pulse-shim/pulse/def.h).
        .include(manifest.join("oracle/pulse-shim"))
        // util/profiler-io.c includes <zlib.h>, which the Windows Rust test
        // runners do not have. The stand-in writes the "gzip" stream
        // uncompressed (oracle/zlib-shim/zlib.h), so Tier 3 compares it with
        // the Rust port's decompressed output.
        .include(manifest.join("oracle/zlib-shim"))
        // media-io/media-remux.c includes libavformat, which the Rust test
        // runners do not have. The stand-in declares the parts it uses and
        // records every call (oracle/media_remux_ffmpeg.c), for the original
        // C and the Rust port's adapter alike.
        .include(manifest.join("oracle/ffmpeg-shim"))
        // audio-monitoring/osx/coreaudio-enum-devices.c.h and its adapter
        // include CoreFoundation/CFString.h and CoreAudio/CoreAudio.h;
        // audio-monitoring/osx/coreaudio-output.c.h and its adapter include
        // CoreAudio/CoreAudio.h, AudioToolbox/AudioQueue.h and
        // CoreFoundation/CFString.h, which the Rust test runners do not have.
        // The stand-in declares the types, selectors and calls they use
        // (oracle/coreaudio-shim), for the original C and the Rust port's
        // adapter alike.
        .include(manifest.join("oracle/coreaudio-shim"))
        .std("c11");
    // The real build is gnu17, whose glibc headers see _DEFAULT_SOURCE (POSIX
    // 2008: PTHREAD_MUTEX_RECURSIVE for util/threading.h). Strict c11 hides
    // it, and a unity group's precompiled header (BUILD.md) brings
    // threading.h to every oracle file of its family, not only the ones that
    // used to include it.
    if unix {
        oracle.define("_DEFAULT_SOURCE", None);
    }
    // task.c calls pthread_mutex_*/pthread_create plus os_event/os_sem helpers.
    // Those helpers come from oracle/threading_posix.c or
    // oracle/threading_windows.c, included under private names. MSVC has no
    // pthread: libobs builds against deps/w32-pthreads, so the oracle compiles
    // its single-file build. Chosen by target, not compiler: GCC/Clang
    // targeting Windows (MinGW) has no system pthread either
    // (obs-rust/obs-studio#291).
    if windows {
        let deps = libobs.with_file_name("deps");
        oracle
            .include(deps.join("w32-pthreads"))
            .define("PTW32_STATIC_LIB", None);
        flags.push("-DPTW32_STATIC_LIB");
        // Vendored third-party code: its own library, warnings off (#516).
        let mut pthreads = cc::Build::new();
        pthreads
            .include(deps.join("w32-pthreads"))
            .define("PTW32_STATIC_LIB", None)
            .file(deps.join("w32-pthreads/pthread.c"))
            .warnings(false)
            .std("c11");
        if windows_gnu {
            for (from, to) in GNU_ORACLE_RENAMES {
                pthreads.define(from, Some(*to));
            }
        }
        let pthreads_key = format!(
            "{}:tree={}",
            build_config_fingerprint(&pthreads, "obs_c_oracle_w32_pthreads", &script_files),
            oracle_incremental::hash_tree_files(&[deps.join("w32-pthreads")], &["c", "h"])
        );
        compile_cached_archive(
            &pthreads,
            "obs_c_oracle_w32_pthreads",
            &out_dir,
            &pthreads_key,
            is_msvc_env,
            incremental_enabled,
            true,
        );
        // platform-windows.c calls these. kernel32 is the default.
        for lib in [
            "shell32", "ole32", "advapi32", "psapi", "rpcrt4", "winmm", "avrt",
        ] {
            println!("cargo:rustc-link-lib={lib}");
        }
    }
    // Every directory the oracle can read C/headers from. libobs is the
    // important one: wrappers include its sources directly, so a libobs-only
    // change must change the hash. w32-pthreads only exists on Windows
    // checkouts; collect_c_sources tolerates its absence.
    let scale_effect_caller = libobs
        .with_file_name("test")
        .join("cmocka/video-scale-effects-caller.c");
    let keysyms_source = manifest.join("../obs-hotkey/src/nix_wayland_keys/keysyms.rs");
    // The decoder oracle includes its headers (oracle/media_decode_env.h).
    let media_playback = libobs.with_file_name("shared").join("media-playback");
    let roots = [
        manifest.join("oracle"),
        manifest.join("link-support"),
        manifest.join("legacy"),
        manifest.join("vendor"),
        libobs.clone(),
        libobs.with_file_name("shared").join("happy-eyeballs"),
        media_playback.clone(),
        libobs.with_file_name("deps").join("w32-pthreads"),
        nvenc_dir.clone(),
        opengl_dir.clone(),
        glad.clone(),
        scale_effect_caller.clone(),
        render_test,
        keysyms_source,
    ];
    // platform-cocoa.m is Objective-C and returns NULL from a bool
    // (cfstr_copy_dstr). It is a separate cc build so that one warning
    // does not have to be disabled for every other oracle file.
    let macos = std::env::var("CARGO_CFG_TARGET_OS").ok().as_deref() == Some("macos");
    if macos {
        owned_flags.push("-fobjc-arc".to_string());
        owned_flags.push("-Wno-int-conversion".to_string());
        // The original file stores a sysctl result it never reads.
        owned_flags.push("-Wno-unused-but-set-variable".to_string());
        // soldr appends CFLAGS after the builder flags and restates
        // -mmacosx-version-min=10.12, so a version-min here does not
        // win. The file uses NSURL keys from 10.13. The project target
        // is 13.0 (CMakePresets.json). Silence that one cross warning.
        owned_flags.push("-Wno-unguarded-availability-new".to_string());
    }
    // obs-data.c calls its own deprecated autoselect setters. The shipped
    // libobs build silences that on this one file; the oracle has to as well
    // or -Werror fails the include of the original source.
    if oracle.get_compiler().is_like_msvc() {
        oracle.flag("/wd4996");
        owned_flags.push("/wd4996".into());
    } else {
        oracle.flag("-Wno-deprecated-declarations");
        owned_flags.push("-Wno-deprecated-declarations".into());
    }
    // obs-properties.c initializes `struct list_item item = {NULL};`; the
    // shipped build tolerates it, the oracle's -Werror does not.
    if !oracle.get_compiler().is_like_msvc() || oracle.get_compiler().is_like_clang_cl() {
        oracle.flag("-Wno-missing-field-initializers");
        owned_flags.push("-Wno-missing-field-initializers".into());
    }
    let jansson_src = manifest.join("vendor/jansson/src");
    oracle.include(&jansson_src);
    owned_flags.push("-Ivendor/jansson/src".into());
    if let Some(level) = c_opt_level {
        // The compile flags carry the level too, so an archive built at a
        // different level cannot be served from the input hash's cache.
        owned_flags.push(format!("-O{level}"));
    }
    let mut hash_flags: Vec<&str> = flags.clone();
    hash_flags.extend(owned_flags.iter().map(String::as_str));
    let oracle_hash = oracle_input_hash(&roots, &hash_flags);
    println!("cargo:rustc-env=OBS_ORACLE_INPUT_HASH={oracle_hash:016x}");
    // platform-nix.c calls uuid_generate. macOS has it in libSystem.
    // Linux needs libuuid, which the OBS build already links.
    // FreeBSD also calls libsysinfo's sysinfo() for the total-memory path,
    // and the uuid header lives in /usr/local.
    match std::env::var("CARGO_CFG_TARGET_OS").ok().as_deref() {
        Some("linux") => println!("cargo:rustc-link-lib=uuid"),
        Some("freebsd") => {
            oracle.include("/usr/local/include");
            println!("cargo:rustc-link-search=native=/usr/local/lib");
            println!("cargo:rustc-link-lib=uuid");
            println!("cargo:rustc-link-lib=sysinfo");
        }
        _ => {}
    }
    let mut shipped_opt_sources = Vec::new();
    if c_opt_level.is_none() {
        sources.retain(|src| {
            let is_shipped_opt = src
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| SHIPPED_OPT_ORACLE_FILES.contains(&name));
            if is_shipped_opt {
                shipped_opt_sources.push(src.clone());
                false
            } else {
                true
            }
        });
    }
    if !shipped_opt_sources.is_empty() {
        let mut shipped_opt_oracle = oracle.clone();
        shipped_opt_oracle
            .opt_level(SHIPPED_C_OPT_LEVEL)
            .files(&shipped_opt_sources);
        let shipped_opt_key = format!(
            "{}:inputs={oracle_hash:016x}:srcs={}",
            build_config_fingerprint(
                &shipped_opt_oracle,
                "obs_c_oracle_shipped_opt",
                &script_files
            ),
            oracle_incremental::hash_sources_list(&shipped_opt_sources)
        );
        compile_cached_archive(
            &shipped_opt_oracle,
            "obs_c_oracle_shipped_opt",
            &out_dir,
            &shipped_opt_key,
            is_msvc_env,
            incremental_enabled,
            true,
        );
    }
    let oracle_cfg = build_config_fingerprint(&oracle, "obs_c_oracle", &script_files);
    let include_layout_roots = [
        manifest.join("oracle"),
        manifest.join("vendor"),
        libobs.clone(),
        libobs.with_file_name("shared").join("happy-eyeballs"),
        media_playback.clone(),
        libobs.with_file_name("deps").join("libcaption"),
        libobs.with_file_name("deps").join("w32-pthreads"),
        extract_dir.clone(),
        out_dir.join("xkb-standin"),
    ];
    let tu_config_fingerprint = format!(
        "{oracle_cfg}:layout={}",
        oracle_incremental::hash_include_layout(&include_layout_roots)
    );
    let whole_archive_key = format!(
        "{oracle_cfg}:inputs={oracle_hash:016x}:srcs={}",
        oracle_incremental::hash_sources_list(&sources)
    );
    compile_oracle_incremental(
        &mut oracle,
        &sources,
        &out_dir,
        &manifest,
        &whole_archive_key,
        &tu_config_fingerprint,
        is_msvc_env,
        incremental_enabled,
    );
    if windows {
        // COFF cannot discover a fallback in an unselected platform.o.
        // Carry its directive/weak definition into every consumer; a real
        // Rust definition still takes precedence over the fallback.
        let source = manifest.join("link-support/video-info-query-fallback.c");
        println!("cargo:rerun-if-changed={}", source.display());
        let mut fallback = cc::Build::new();
        fallback.file(&source).cargo_metadata(false);
        let fallback_key = format!(
            "{}:tree={}",
            build_config_fingerprint(&fallback, "obs_video_info_query_fallback", &script_files),
            oracle_incremental::hash_tree_files(std::slice::from_ref(&source), &["c"])
        );
        compile_cached_archive(
            &fallback,
            "obs_video_info_query_fallback",
            &out_dir,
            &fallback_key,
            is_msvc_env,
            incremental_enabled,
            false,
        );
        println!("cargo:rustc-link-lib=static:+whole-archive=obs_video_info_query_fallback");
    }

    // The GL loader of libobs-opengl, for oracle/gl_buffers.c and for the port
    // that the tests build into the same program. Generated third-party code.
    let mut glad_loader = cc::Build::new();
    glad_loader
        .include(glad.join("include"))
        .file(glad.join("src/glad.c"))
        .warnings(false);
    let glad_key = format!(
        "{}:tree={}",
        build_config_fingerprint(&glad_loader, "obs_c_oracle_glad", &script_files),
        oracle_incremental::hash_tree_files(std::slice::from_ref(&glad), &["c", "h"])
    );
    compile_cached_archive(
        &glad_loader,
        "obs_c_oracle_glad",
        &out_dir,
        &glad_key,
        is_msvc_env,
        incremental_enabled,
        true,
    );

    // Jansson 2.14.1 for cargo test. libobs links its own copy, so this
    // staticlib stays on the oracle and is not a rustc-link-lib of obs-data.
    // Warnings stay off: the third-party sources are not part of the ratchet.
    let mut jansson = cc::Build::new();
    jansson
        .include(&jansson_src)
        .warnings(false)
        .define("HAVE_CONFIG_H", None);
    for name in [
        "dump.c",
        "error.c",
        "hashtable.c",
        "hashtable_seed.c",
        "load.c",
        "memory.c",
        "pack_unpack.c",
        "strbuffer.c",
        "strconv.c",
        "utf.c",
        "value.c",
        "version.c",
    ] {
        jansson.file(jansson_src.join(name));
    }
    let jansson_key = format!(
        "{}:tree={}",
        build_config_fingerprint(&jansson, "jansson_vendor", &script_files),
        oracle_incremental::hash_tree_files(std::slice::from_ref(&jansson_src), &["c", "h"])
    );
    compile_cached_archive(
        &jansson,
        "jansson_vendor",
        &out_dir,
        &jansson_key,
        is_msvc_env,
        incremental_enabled,
        true,
    );

    // libnsgif is ported (graphics/libnsgif, #2466, #2488, #2501, #2510):
    // image-file.c.h's nsgif_* calls in the oracle reach the Rust shims of
    // obs-graphics, as the hybrid libobs does. The C of libnsgif is in the
    // oracle only renamed, for the parity tests (oracle/gif*.c, lzw.c).

    if macos {
        let mut objc = cc::Build::new();
        objc.warnings(true)
            .extra_warnings(true)
            .warnings_into_errors(true)
            .flag("-fobjc-arc")
            .flag("-Wno-int-conversion")
            .flag("-Wno-unused-but-set-variable")
            .flag("-Wno-error=unused-command-line-argument")
            .flag("-Wno-unguarded-availability-new")
            .include(&libobs)
            .include(libobs.parent().expect("libobs has a parent"))
            .include("oracle/obsconfig")
            .file(manifest.join("oracle/platform_cocoa.m"));
        let objc_key = format!(
            "{}:inputs={oracle_hash:016x}",
            build_config_fingerprint(&objc, "obs_c_oracle_cocoa", &script_files)
        );
        compile_cached_archive(
            &objc,
            "obs_c_oracle_cocoa",
            &out_dir,
            &objc_key,
            is_msvc_env,
            incremental_enabled,
            true,
        );
        for framework in ["Foundation", "CoreFoundation", "IOKit", "Cocoa"] {
            println!("cargo:rustc-link-lib=framework={framework}");
        }
    }

    println!("cargo:rerun-if-changed={}", scale_effect_caller.display());
    println!("cargo:rerun-if-changed=oracle");
    println!("cargo:rerun-if-changed=oracle.d");
    println!("cargo:rerun-if-changed=vendor");
    // Cargo scans a watched directory recursively, so any libobs source or
    // header an oracle includes reruns this script.
    println!("cargo:rerun-if-changed={}", libobs.display());
    println!("cargo:rerun-if-changed={}", media_playback.display());
    println!("cargo:rerun-if-changed={}", cuda_load.display());
    println!("cargo:rerun-if-changed={}", nvenc_load.display());
}

/// Writes `<dir>/xkbcommon/xkbcommon-keysyms.h`, a stand-in for xkbcommon's
/// header with the keysyms of rust/obs-hotkey's Wayland tables
/// (`pub const XKB_KEY_<name>: u32 = <value>;` lines).
fn write_xkb_keysyms_standin(dir: &Path, manifest: &Path) {
    let source = manifest.join("../obs-hotkey/src/nix_wayland_keys/keysyms.rs");
    println!("cargo:rerun-if-changed={}", source.display());
    let text = std::fs::read_to_string(&source).expect("read nix_wayland_keys/keysyms.rs");
    let mut header = String::from(
        "/* Generated by rust/obs-c-oracle/build.rs: a stand-in for\n * <xkbcommon/xkbcommon-keysyms.h>. */\n#pragma once\n#define OBS_ORACLE_XKB_KEYSYMS_STANDIN 1\n",
    );
    for line in text.lines() {
        let Some(rest) = line.strip_prefix("pub const XKB_KEY_") else {
            continue;
        };
        let (name, value) = rest
            .strip_suffix(';')
            .and_then(|r| r.split_once(": u32 = "))
            .expect("pub const XKB_KEY_<name>: u32 = <value>;");
        header.push_str(&format!("#define XKB_KEY_{name} {value}\n"));
    }
    let dir = dir.join("xkbcommon");
    std::fs::create_dir_all(&dir).expect("create the xkbcommon stand-in directory");
    oracle_incremental::write_if_changed(&dir.join("xkbcommon-keysyms.h"), header.as_bytes())
        .expect("write the xkbcommon stand-in");
}

fn build_config_fingerprint(build: &cc::Build, tag: &str, script_files: &[PathBuf]) -> String {
    let mut hasher = oracle_incremental::Hasher128::new();
    hasher.mix_str(tag);
    for script in script_files {
        hasher.mix_str(&script.to_string_lossy());
        let bytes =
            std::fs::read(script).unwrap_or_else(|e| panic!("read {}: {e}", script.display()));
        hasher.mix_bytes(&bytes);
    }
    for var in [
        "TARGET",
        "HOST",
        "OPT_LEVEL",
        "DEBUG",
        "PROFILE",
        "CARGO_CFG_TARGET_OS",
        "CARGO_CFG_TARGET_ARCH",
        "CARGO_CFG_TARGET_ENV",
        "OUT_DIR",
        "SDKROOT",
        "MACOSX_DEPLOYMENT_TARGET",
    ] {
        hasher.mix_str(var);
        hasher.mix_str(&std::env::var(var).unwrap_or_default());
    }
    // Hash compiler identity, arguments, and tool-specific env (e.g. MSVC
    // INCLUDE/LIB) without inherited process env like Cargo's ephemeral
    // jobserver FDs/FIFOs.
    let compiler = build.get_compiler();
    hash_binary_metadata(&mut hasher, compiler.path());
    for arg in compiler.args() {
        hasher.mix_str(&arg.to_string_lossy());
    }
    for (key, value) in compiler.env() {
        hasher.mix_str(&key.to_string_lossy());
        hasher.mix_str(&value.to_string_lossy());
    }
    let archiver = build.get_archiver();
    hasher.mix_str(&archiver.get_program().to_string_lossy());
    for arg in archiver.get_args() {
        hasher.mix_str(&arg.to_string_lossy());
    }
    hasher.finish_hex()
}

fn hash_binary_metadata(hasher: &mut oracle_incremental::Hasher128, path: &Path) {
    hasher.mix_str(&path.to_string_lossy());
    if let Ok(meta) = std::fs::metadata(path) {
        hasher.mix_bytes(&meta.len().to_le_bytes());
        if let Ok(modified) = meta.modified()
            && let Ok(dur) = modified.duration_since(UNIX_EPOCH)
        {
            hasher.mix_bytes(&dur.as_nanos().to_le_bytes());
        }
    }
}

fn compile_cached_archive(
    build: &cc::Build,
    lib_name: &str,
    out_dir: &Path,
    cache_key: &str,
    is_msvc_env: bool,
    incremental_enabled: bool,
    emit_directives: bool,
) {
    if incremental_enabled
        && oracle_incremental::whole_archive_is_fresh(out_dir, lib_name, cache_key, is_msvc_env)
    {
        if emit_directives {
            cc::emit_link_directives(build, out_dir.join(format!("lib{lib_name}.a")));
        }
        return;
    }
    oracle_incremental::clear_archive_stamp(out_dir, lib_name);
    build.compile(lib_name);
    oracle_incremental::write_archive_stamp(out_dir, lib_name, cache_key)
        .expect("write archive stamp");
}

#[allow(
    clippy::too_many_arguments,
    reason = "build-script helper passes explicit paths and keys without global state"
)]
fn compile_oracle_incremental(
    oracle: &mut cc::Build,
    sources: &[PathBuf],
    out_dir: &Path,
    manifest: &Path,
    whole_archive_key: &str,
    tu_config_fingerprint: &str,
    is_msvc_env: bool,
    incremental_enabled: bool,
) {
    const LIB_NAME: &str = "obs_c_oracle";
    let tu_state_path = out_dir.join("obs_c_oracle.tu-state-v1");

    if !incremental_enabled {
        oracle_incremental::clear_archive_stamp(out_dir, LIB_NAME);
        let _ = std::fs::remove_file(&tu_state_path);
        oracle.files(sources);
        oracle.compile(LIB_NAME);
        return;
    }

    if oracle_incremental::whole_archive_is_fresh(out_dir, LIB_NAME, whole_archive_key, is_msvc_env)
    {
        cc::emit_link_directives(oracle, out_dir.join(format!("lib{LIB_NAME}.a")));
        return;
    }

    let compiler = oracle.get_compiler();
    let supports_mmd =
        !compiler.is_like_msvc() && (compiler.is_like_gnu() || compiler.is_like_clang());
    if !supports_mmd {
        oracle_incremental::clear_archive_stamp(out_dir, LIB_NAME);
        oracle.files(sources);
        oracle.compile(LIB_NAME);
        oracle_incremental::write_archive_stamp(out_dir, LIB_NAME, whole_archive_key)
            .expect("write obs_c_oracle stamp");
        return;
    }

    let previous_state = std::fs::read_to_string(&tu_state_path)
        .ok()
        .and_then(|text| oracle_incremental::parse_tu_state(&text));
    let mut file_hash_cache = HashMap::new();
    let plan = oracle_incremental::plan_incremental_compile(
        sources,
        tu_config_fingerprint,
        previous_state.as_ref(),
        out_dir,
        LIB_NAME,
        is_msvc_env,
        &mut file_hash_cache,
    );

    if plan.dirty.is_empty() && plan.archive_reuse_valid {
        oracle_incremental::write_archive_stamp(out_dir, LIB_NAME, whole_archive_key)
            .expect("write obs_c_oracle stamp");
        cc::emit_link_directives(oracle, out_dir.join(format!("lib{LIB_NAME}.a")));
        return;
    }

    oracle_incremental::clear_archive_stamp(out_dir, LIB_NAME);
    for dirty_src in &plan.dirty {
        if let Some(prev_entry) = previous_state
            .as_ref()
            .and_then(|state| state.entries.get(dirty_src))
        {
            let _ = std::fs::remove_file(oracle_incremental::depfile_path_for_object(
                &prev_entry.obj_path,
            ));
        }
    }

    let compiled_pairs: Vec<(PathBuf, PathBuf)> = if plan.dirty.is_empty() {
        Vec::new()
    } else {
        oracle.flag("-MMD");
        oracle.files(&plan.dirty);
        let compiled_objs = oracle.compile_intermediates();
        assert_eq!(compiled_objs.len(), plan.dirty.len());
        plan.dirty.iter().cloned().zip(compiled_objs).collect()
    };

    let compiled_map: HashMap<&Path, &Path> = compiled_pairs
        .iter()
        .map(|(src, obj)| (src.as_path(), obj.as_path()))
        .collect();
    let all_objects: Vec<PathBuf> = sources
        .iter()
        .map(|src| {
            compiled_map
                .get(src.as_path())
                .map(|path| (*path).to_path_buf())
                .or_else(|| plan.reusable.get(src).cloned())
                .unwrap_or_else(|| panic!("missing object for {}", src.display()))
        })
        .collect();

    let library = oracle.create_archive(LIB_NAME, &all_objects);
    cc::emit_link_directives(oracle, &library);

    let updated_state = oracle_incremental::build_updated_tu_state(
        sources,
        tu_config_fingerprint,
        previous_state.as_ref(),
        &plan.reusable,
        &compiled_pairs,
        manifest,
        &mut file_hash_cache,
    );
    oracle_incremental::write_if_changed(
        &tu_state_path,
        oracle_incremental::serialize_tu_state(&updated_state).as_bytes(),
    )
    .expect("write obs_c_oracle tu state");
    oracle_incremental::write_archive_stamp(out_dir, LIB_NAME, whole_archive_key)
        .expect("write obs_c_oracle stamp");
}
