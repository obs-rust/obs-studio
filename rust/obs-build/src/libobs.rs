//! The native libobs graph, shared by bundled obs-sys and the application build.
mod archive_path;
mod lockfile;
mod source_plan;

use crate::{NativeBuild, SharedLibrary};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug)]
pub struct Options {
    /// Keep explicit BUILD.md unity groups; false compiles their members separately.
    pub unity: bool,
    /// Compile the explicit group headers; independent of the unity option.
    pub pch: bool,
    pub hevc: bool,
    pub wayland: bool,
    pub pulseaudio: bool,
    pub gio: bool,
    pub core_modules: Vec<String>,
    /// Include cmocka-only library fixtures when comparing test-enabled CMake builds.
    /// Production builds leave this disabled so the private test seams never ship.
    pub test_support: bool,
    /// Prebuilt OBS dependency bundle for targets without pkg-config metadata.
    pub native_dependencies: Option<PathBuf>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            unity: true,
            pch: false,
            hevc: true,
            wayland: true,
            pulseaudio: true,
            gio: true,
            core_modules: vec![],
            test_support: false,
            native_dependencies: None,
        }
    }
}

/// Build production hybrid libobs using the externally built release Rust archive.
pub fn build(build: &NativeBuild, root: &Path) -> Result<PathBuf, String> {
    build_with_options(build, root, &Options::default())
}

pub fn build_with_options(
    build: &NativeBuild,
    root: &Path,
    options: &Options,
) -> Result<PathBuf, String> {
    let archive = std::env::var_os("OBS_BUILD_RUST_ARCHIVE")
        .map(PathBuf::from)
        .ok_or("set OBS_BUILD_RUST_ARCHIVE to the release libobs-rust staticlib; C rollback uses build_c_reference_with_options explicitly")?;
    build_hybrid_with_options(build, root, options, &archive)
}

/// Explicit C baseline for migration testing and temporary rollback.
pub fn build_c_reference_with_options(
    build: &NativeBuild,
    root: &Path,
    options: &Options,
) -> Result<PathBuf, String> {
    let plan = prepare(build, root, options)?;
    let mut library = plan.common;
    add_variant(build, &plan.root, &plan.sets, options, &mut library, None)?;
    finish(build, &library)
}

/// Build only the production hybrid; never compile its replaced C sources.
pub fn build_hybrid_with_options(
    build: &NativeBuild,
    root: &Path,
    options: &Options,
    rust_archive: &Path,
) -> Result<PathBuf, String> {
    if !rust_archive.is_file() {
        return Err(format!(
            "Rust archive does not exist: {}",
            rust_archive.display()
        ));
    }
    check_rust_archive(root, rust_archive)?;
    let plan = prepare(build, root, options)?;
    let mut library = plan.common;
    add_variant(
        build,
        &plan.root,
        &plan.sets,
        options,
        &mut library,
        Some(rust_archive),
    )?;
    finish(build, &library)
}

/// Cargo's adjacent depfile lists the archive's exact inputs. Check each listed
/// path (a listed directory covers all its children) plus the manifests and
/// configuration Cargo reads without listing: the workspace manifest, the
/// manifest of every local crate the depfile references, the lockfile, the
/// toolchain pin, `.cargo` and the hotkey header. A crate is never walked just
/// because one of its files is listed (#5323): a vendored header must not make
/// its crate's build script an archive input. A newer lockfile counts only
/// when it changes the packages of libobs-rust (#5323, see `check_lockfile`).
/// This is an mtime guard, not a content attestation: preserve source timestamps
/// honestly and retain the depfile when supplying an external archive.
fn check_rust_archive(root: &Path, archive: &Path) -> Result<(), String> {
    let modified = fs::metadata(archive)
        .and_then(|metadata| metadata.modified())
        .map_err(|error| format!("read Rust archive {}: {error}", archive.display()))?;
    let depfile = archive.with_extension("d");
    let dependencies = fs::read_to_string(&depfile).map_err(|error| {
        format!(
            "cannot verify Rust archive {}: read {}: {error}; retain Cargo's depfile and \
         rebuild with soldr cargo build --locked --release -p libobs-rust",
            archive.display(),
            depfile.display(),
        )
    })?;
    let (_, dependencies) = dependencies
        .lines()
        .next()
        .unwrap_or("")
        .split_once(": ")
        .ok_or_else(|| format!("invalid Rust archive depfile {}", depfile.display()))?;
    let root = dunce::canonicalize(root).map_err(|error| error.to_string())?;
    let mut crates = std::collections::BTreeSet::new();
    let mut listed = Vec::new();
    for dependency in depfile_paths(dependencies) {
        // Canonicalizing rejects a removed input: its absence is stale too.
        let dependency = dunce::canonicalize(&dependency).map_err(|error| format!("read Rust archive input {dependency}: {error}; rebuild with soldr cargo build --locked --release -p libobs-rust"))?;
        if let Ok(local) = dependency.strip_prefix(root.join("rust"))
            && let Some(name) = local.components().next()
        {
            crates.insert(root.join("rust").join(name));
        }
        listed.push(dependency);
    }
    // Reject another checkout's depfile before comparing any of its mtimes.
    if !crates.contains(&root.join("rust/libobs-rust")) {
        return Err(format!(
            "Rust archive depfile {} does not describe this tree {}; rebuild with soldr cargo build --locked --release -p libobs-rust",
            depfile.display(),
            root.display()
        ));
    }
    // Every listed input counts, including generated build-script output
    // outside rust/.
    for dependency in &listed {
        check_rust_input(&root, dependency, archive, modified)?;
    }
    for input in crates {
        let manifest = input.join("Cargo.toml");
        if manifest.try_exists().map_err(|error| error.to_string())? {
            check_rust_input(&root, &manifest, archive, modified)?;
        }
    }
    for input in [
        "Cargo.toml",
        "rust-toolchain.toml",
        ".cargo",
        "libobs/obs-hotkeys.h",
    ] {
        let input = root.join(input);
        if input.try_exists().map_err(|error| error.to_string())? {
            check_rust_input(&root, &input, archive, modified)?;
        }
    }
    // Last: it saves the lockfile stamp only for an archive that is fresh.
    check_lockfile(&root, archive, modified)
}

// Make depfiles escape whitespace and backslashes. Preserve ordinary Windows
// path separators; the target rule was split at colon-space, not a drive colon.
fn depfile_paths(dependencies: &str) -> Vec<String> {
    let mut paths = Vec::new();
    let mut path = String::new();
    let mut chars = dependencies.chars().peekable();
    while let Some(character) = chars.next() {
        if character == '\\'
            && chars
                .peek()
                .is_some_and(|next| next.is_whitespace() || *next == '\\')
        {
            path.push(chars.next().unwrap());
        } else if character.is_whitespace() {
            if !path.is_empty() {
                paths.push(std::mem::take(&mut path));
            }
        } else {
            path.push(character);
        }
    }
    if !path.is_empty() {
        paths.push(path);
    }
    paths
}

fn check_rust_input(
    root: &Path,
    input: &Path,
    archive: &Path,
    modified: std::time::SystemTime,
) -> Result<(), String> {
    let metadata = fs::metadata(input)
        .map_err(|error| format!("read Rust input {}: {error}", input.display()))?;
    if metadata.is_dir() {
        // Only explicitly listed directories reach here: check all children.
        for entry in fs::read_dir(input).map_err(|error| error.to_string())? {
            let entry = entry.map_err(|error| error.to_string())?;
            check_rust_input(root, &entry.path(), archive, modified)?;
        }
    } else if metadata.modified().map_err(|error| error.to_string())? > modified {
        return Err(stale_archive(root, input, archive, ""));
    }
    Ok(())
}

/// A newer `Cargo.lock` is stale only when it changes the packages the
/// archive was built from: adding or updating a crate the archive does not
/// use leaves the archive as Cargo correctly kept it (#5323). An archive newer
/// than the lockfile saves its closure in a stamp for the next check; see
/// `lockfile`.
fn check_lockfile(
    root: &Path,
    archive: &Path,
    modified: std::time::SystemTime,
) -> Result<(), String> {
    let lock = root.join("Cargo.lock");
    if !lock.try_exists().map_err(|error| error.to_string())? {
        return Ok(());
    }
    let newer = fs::metadata(&lock)
        .and_then(|metadata| metadata.modified())
        .map_err(|error| format!("read Rust input {}: {error}", lock.display()))?
        > modified;
    let closure = fs::read_to_string(root.join("rust/libobs-rust/Cargo.toml"))
        .ok()
        .and_then(|manifest| lockfile::package_name(&manifest))
        .zip(fs::read_to_string(&lock).ok())
        .and_then(|(name, text)| lockfile::closure(&text, &name));
    let stamp = lockfile::stamp_path(archive);
    if !newer {
        // Best effort: a read-only external archive keeps the mtime rule.
        match &closure {
            Some(closure) => {
                let _ = fs::write(&stamp, lockfile::stamp(modified, closure));
            }
            None => {
                let _ = fs::remove_file(&stamp);
            }
        }
        return Ok(());
    }
    let detail = match (&closure, fs::read_to_string(&stamp)) {
        (None, _) => "its libobs-rust packages cannot be read",
        (Some(_), Err(_)) => "no lockfile stamp for this archive",
        (Some(closure), Ok(text)) => match lockfile::stamp_matches(&text, modified, closure) {
            Ok(()) => return Ok(()),
            Err(detail) => detail,
        },
    };
    Err(stale_archive(root, &lock, archive, &format!(" ({detail})")))
}

fn stale_archive(root: &Path, input: &Path, archive: &Path, detail: &str) -> String {
    format!(
        "stale Rust archive {}: newer input {}{detail}; rebuild from {} with \
         soldr cargo build --locked --release -p libobs-rust before linking hybrid libobs",
        archive.display(),
        archive_path::portable_input(input.strip_prefix(root).unwrap_or(input)),
        root.display(),
    )
}

struct Plan {
    common: SharedLibrary,
    root: PathBuf,
    sets: BTreeMap<String, Vec<String>>,
}

/// Optional fields of a `ported-source-sets/<unit>.json` beside its set keys.
const UNIT_FIELDS: [&str; 2] = ["compile_options", "headers"];

pub(crate) fn read_source_sets(root: &Path) -> Result<BTreeMap<String, Vec<String>>, String> {
    let build = root.join("libobs/build");
    // One JSON list per set, named after it (#3235).
    let set_dir = build.join("source-sets.d");
    println!("cargo:rerun-if-changed={}", set_dir.display());
    let mut sets: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for path in json_files(&set_dir)? {
        println!("cargo:rerun-if-changed={}", path.display());
        let name = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .ok_or_else(|| format!("bad source set name: {}", path.display()))?
            .to_owned();
        let members: Vec<String> =
            serde_json::from_slice(&fs::read(&path).map_err(|e| e.to_string())?)
                .map_err(|e| format!("read {}: {e}", path.display()))?;
        sets.insert(name, members);
    }
    if sets.is_empty() {
        return Err(format!("no libobs source sets in {}", set_dir.display()));
    }
    let fragments = build.join("ported-source-sets");
    println!("cargo:rerun-if-changed={}", fragments.display());
    if fragments.exists() {
        for path in json_files(&fragments)? {
            println!("cargo:rerun-if-changed={}", path.display());
            let additions: BTreeMap<String, serde_json::Value> =
                serde_json::from_slice(&fs::read(&path).map_err(|e| e.to_string())?)
                    .map_err(|e| format!("read {}: {e}", path.display()))?;
            for (name, members) in additions {
                // Per-unit compile options and headers (#3236) are applied by
                // cmake/sources.cmake; this build compiles no C reference.
                if UNIT_FIELDS.contains(&name.as_str()) {
                    continue;
                }
                let members: Vec<String> = serde_json::from_value(members)
                    .map_err(|e| format!("read {}: {name}: {e}", path.display()))?;
                if !name.ends_with("_PORTED_SOURCES") {
                    return Err(format!(
                        "unknown ported source set in {}: {name}",
                        path.display()
                    ));
                }
                let Some(existing) = sets.get_mut(&name) else {
                    return Err(format!(
                        "unknown ported source set in {}: {name}",
                        path.display()
                    ));
                };
                for member in members {
                    if existing.contains(&member) {
                        return Err(format!(
                            "duplicate ported source in {}: {member}",
                            path.display()
                        ));
                    }
                    existing.push(member);
                }
            }
        }
    }
    for (name, members) in &mut sets {
        if name.ends_with("_PORTED_SOURCES") {
            members.sort();
        }
    }
    Ok(sets)
}

/// The `*.json` files of `dir`, sorted by path.
fn json_files(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut paths = fs::read_dir(dir)
        .map_err(|e| format!("read {}: {e}", dir.display()))?
        .map(|entry| entry.map(|entry| entry.path()).map_err(|e| e.to_string()))
        .collect::<Result<Vec<_>, _>>()?;
    paths.retain(|path| path.extension().is_some_and(|ext| ext == "json"));
    paths.sort();
    Ok(paths)
}

fn prepare(build: &NativeBuild, root: &Path, options: &Options) -> Result<Plan, String> {
    let root = root.canonicalize().map_err(|e| e.to_string())?;
    let sets = read_source_sets(&root)?;
    let config = build.output.join("config");
    fs::create_dir_all(&config).map_err(|e| e.to_string())?;
    let config = config.canonicalize().map_err(|e| e.to_string())?;
    let mut library = SharedLibrary {
        name: "obs".into(),
        include_dirs: vec![
            root.clone(),
            root.join("libobs"),
            root.join("deps/libcaption"),
            root.join("deps/libcaption/caption"),
            config.clone(),
        ],
        definitions: vec![
            ("IS_LIBOBS".into(), None),
            ("__STDC_CONSTANT_MACROS".into(), None),
        ],
        // Source manifests already contain explicit unity groups. Preserve their
        // boundaries: merging all groups into one TU would introduce collisions.
        unity: false,
        ..SharedLibrary::default()
    };
    library.sources = source_plan::common_sources(&sets, &root, options.test_support)?;
    if options.hevc {
        library.definitions.push(("ENABLE_HEVC".into(), None));
    }
    crate::platform::configure_libobs(build, &root, options, &sets, &mut library)?;
    crate::platform::configure_core_dependencies(&build.target, options, &mut library)?;
    library.dependencies.push(build_caption(build, &root)?);
    let mut header = String::from(
        "#pragma once\n#define OBS_DATA_PATH \"share/obs\"\n#define OBS_PLUGIN_PATH \"lib64/obs-modules/core\"\n#define OBS_PLUGIN_DESTINATION \"lib64/obs-modules\"\n#define OBS_RELEASE_CANDIDATE 0\n#define OBS_BETA 6\n",
    );
    crate::platform::configure_core_features(&build.target, options, &mut header);
    write_if_changed(&config.join("obsconfig.h"), &header)?;
    let version = fs::read_to_string(root.join("libobs/obsversion.c.in"))
        .map_err(|e| e.to_string())?
        .replace("@OBS_VERSION@", "33.0.0-cc-build")
        .replace("@OBS_VERSION_CANONICAL@", "33.0.0")
        .replace("@OBS_COMMIT@", "cc-build");
    let version_source = config.join("obsversion.c");
    write_if_changed(&version_source, &version)?;
    library.sources.push(version_source);
    let names = options
        .core_modules
        .iter()
        .map(|name| serde_json::to_string(name).map_err(|e| e.to_string()))
        .collect::<Result<Vec<_>, _>>()?;
    let module_names = if names.is_empty() {
        "NULL".into()
    } else {
        names.join(",\n")
    };
    let modules = fs::read_to_string(root.join("libobs/obs-core-modules.c.in"))
        .map_err(|e| e.to_string())?
        .replace("@OBS_CORE_MODULE_LIST@", &module_names)
        .replace("@OBS_CORE_MODULE_COUNT@", &names.len().to_string());
    let module_source = config.join("obs-core-modules.c");
    write_if_changed(&module_source, &modules)?;
    library.sources.push(module_source);
    if !options.unity {
        build.separate_target_sources(&root, &mut library)?;
    }
    if options.pch {
        library.precompiled_headers = crate::groups::headers(&root, &library.sources)?;
    }
    Ok(Plan {
        common: library,
        root,
        sets,
    })
}

fn finish(build: &NativeBuild, library: &SharedLibrary) -> Result<PathBuf, String> {
    let artifact = build.shared_library(library)?;
    let linker_name =
        artifact.with_file_name(crate::platform::shared_filename(&build.target, "obs"));
    if linker_name != artifact {
        fs::copy(&artifact, &linker_name)
            .map_err(|e| format!("create {}: {e}", linker_name.display()))?;
    }
    crate::platform::stage_core_identity(&build.target, &artifact)?;
    Ok(artifact)
}

fn add_variant(
    build: &NativeBuild,
    root: &Path,
    sets: &BTreeMap<String, Vec<String>>,
    options: &Options,
    library: &mut SharedLibrary,
    rust_archive: Option<&Path>,
) -> Result<(), String> {
    if rust_archive.is_some() {
        append_sources(sets, "LIBOBS_RUST_SOURCES", root, library)?;
    } else {
        append_sources(sets, "LIBOBS_PORTED_SOURCES", root, library)?;
        if options.hevc {
            append_sources(sets, "LIBOBS_HEVC_PORTED_SOURCES", root, library)?;
        }
    }
    crate::platform::configure_libobs_variant(build, root, options, sets, library, rust_archive)?;
    if !options.unity {
        build.separate_target_sources(root, library)?;
    }
    if options.pch {
        library.precompiled_headers = crate::groups::headers(root, &library.sources)?;
    }
    Ok(())
}

pub(crate) fn append_sources(
    sets: &BTreeMap<String, Vec<String>>,
    name: &str,
    root: &Path,
    library: &mut SharedLibrary,
) -> Result<(), String> {
    library
        .sources
        .extend(source_plan::sources(sets, name, root)?);
    Ok(())
}

pub(crate) fn add_package(
    library: &mut SharedLibrary,
    target: &str,
    package: &str,
) -> Result<(), String> {
    let (host, _) = crate::qt::build_triples();
    if let Some(qt) = crate::qt::package(&host, target, package, &crate::qt::Inputs::from_env())? {
        library.include_dirs.extend(qt.include_dirs);
        library.definitions.extend(qt.definitions);
        library.compile_options.extend(qt.compile_options);
        library.c_compile_options.extend(qt.c_compile_options);
        library.cpp_compile_options.extend(qt.cpp_compile_options);
        library.link_options.extend(qt.link_options);
        return Ok(());
    }
    let dependency = pkg_config::Config::new()
        .cargo_metadata(false)
        .probe(package)
        .map_err(|e| format!("native dependency {package}: {e}"))?;
    library.include_dirs.extend(dependency.include_paths);
    // pkg-config stores these in a randomly seeded HashMap. Stable command
    // ordering prevents equivalent definitions from changing compiler cache keys.
    let mut definitions: Vec<_> = dependency.defines.into_iter().collect();
    definitions.sort();
    library.definitions.extend(definitions);
    library
        .link_options
        .extend(crate::platform::package_link_options(
            target,
            &dependency.link_paths,
            &dependency.libs,
        ));
    Ok(())
}

/// Build the vendored caption archive for native consumers that do not need libobs.
pub fn build_caption(build: &NativeBuild, root: &Path) -> Result<PathBuf, String> {
    let mut caption = SharedLibrary {
        name: "caption".into(),
        include_dirs: vec![
            root.join("deps/libcaption"),
            root.join("deps/libcaption/caption"),
        ],
        compile_options: vec![],
        definitions: vec![("__STDC_CONSTANT_MACROS".into(), None)],
        ..SharedLibrary::default()
    };
    crate::platform::configure_caption(&build.target, &mut caption)?;
    for source in [
        "caption",
        "cea708",
        "eia608",
        "eia608_charmap",
        "eia608_from_utf8",
        "mpeg",
        "scc",
        "srt",
        "utf8",
        "xds",
    ] {
        caption
            .sources
            .push(root.join(format!("deps/libcaption/src/{source}.c")));
    }
    build.static_library(&caption)
}

fn write_if_changed(path: &Path, text: &str) -> Result<(), String> {
    if fs::read_to_string(path).ok().as_deref() != Some(text) {
        fs::write(path, text).map_err(|e| format!("write {}: {e}", path.display()))?;
    }
    Ok(())
}

/// Which linker reads a hidden-symbol list.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum HiddenLinker {
    Elf,
    Macos,
}

const HEVC_SHIMS: [&str; 4] = [
    "obs_hevc_keyframe",
    "obs_parse_hevc_packet",
    "obs_parse_hevc_packet_priority",
    "obs_extract_hevc_headers",
];

/// Writes the hidden-symbol list `libobs/cmake/rust-hidden.cmake` generates
/// for `linker` from `rust-hidden-base.txt` and the `rust-hidden.d/`
/// fragments (#3233): the ELF version script or the ld64 unexports list.
/// With `hevc` off it also hides the HEVC shims, matching the C baseline.
pub(crate) fn write_hidden_list(
    root: &Path,
    linker: HiddenLinker,
    hevc: bool,
    output: &Path,
) -> Result<(), String> {
    let dir = root.join("libobs/cmake");
    let read =
        |path: &Path| fs::read_to_string(path).map_err(|e| format!("read {}: {e}", path.display()));
    let mut fragments = fs::read_dir(dir.join("rust-hidden.d"))
        .map_err(|e| format!("read libobs/cmake/rust-hidden.d: {e}"))?
        .map(|entry| entry.map(|e| e.path()).map_err(|e| e.to_string()))
        .collect::<Result<Vec<_>, _>>()?;
    fragments.retain(|p| p.extension().is_some_and(|e| e == "txt"));
    // CMake's list(SORT) compares the full paths byte-wise.
    fragments.sort();
    let mut lines = read(&dir.join("rust-hidden-base.txt"))?;
    for fragment in &fragments {
        lines.push('\n');
        lines.push_str(&read(fragment)?);
    }
    if !hevc {
        for name in HEVC_SHIMS {
            lines.push('\n');
            lines.push_str(name);
        }
    }
    let (mut text, line_prefix, line_suffix) = match linker {
        HiddenLinker::Elf => (
            "/* Generated by libobs/cmake/rust-hidden.cmake from rust-hidden-base.txt\n \
             * and rust-hidden.d/*.txt. Do not edit. */\n{\n  local:\n"
                .to_owned(),
            "    ",
            ";",
        ),
        HiddenLinker::Macos => (
            "# Generated by libobs/cmake/rust-hidden.cmake from rust-hidden-base.txt\n\
             # and rust-hidden.d/*.txt. Do not edit.\n"
                .to_owned(),
            "_",
            "",
        ),
    };
    for line in lines.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (name, only) = match line.split_once(' ') {
            Some((name, "elf")) => (name, Some(HiddenLinker::Elf)),
            Some((name, "macos")) => (name, Some(HiddenLinker::Macos)),
            Some(_) => return Err(format!("bad hidden-symbol line `{line}`")),
            None => (line, None),
        };
        if only.is_none_or(|only| only == linker) {
            text.push_str(&format!("{line_prefix}{name}{line_suffix}\n"));
        }
    }
    if linker == HiddenLinker::Elf {
        text.push_str("};\n");
    }
    write_if_changed(output, &text)
}

/// Explicit ABI-validation pair; production installs the hybrid only.
#[derive(Debug)]
pub struct Libraries {
    pub reference: PathBuf,
    pub with_rust: PathBuf,
}

/// Compile common native sources once, then link C and Rust implementation twins.
pub fn build_pair(
    build: &NativeBuild,
    root: &Path,
    options: &Options,
    rust_archive: &Path,
) -> Result<Libraries, String> {
    // The Rust staticlib is built by the outer Cargo invocation, never a nested
    // Cargo process inside obs-sys/build.rs (which would wait on its own lock).
    if !rust_archive.is_file() {
        return Err(format!(
            "Rust archive does not exist: {}",
            rust_archive.display()
        ));
    }
    check_rust_archive(root, rust_archive)?;
    let plan = prepare(build, root, options)?;
    let mut common = plan.common;
    common.name = "obs-common".into();
    let (_, _, objects) = build.objects(&common)?;
    common.sources.clear();
    common.precompiled_headers.clear();
    common.source_compile_options.clear();
    common.resource_files.clear();
    common.resource_compile_options.clear();
    common.resource_input_files.clear();
    common.precompiled_objects = objects;
    let mut reference = common.clone();
    reference.name = "obs-c-reference".into();
    add_variant(build, &plan.root, &plan.sets, options, &mut reference, None)?;
    let mut with_rust = common;
    with_rust.name = "obs".into();
    add_variant(
        build,
        &plan.root,
        &plan.sets,
        options,
        &mut with_rust,
        Some(rust_archive),
    )?;
    Ok(Libraries {
        reference: finish(build, &reference)?,
        with_rust: finish(build, &with_rust)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Per-unit files carry compile options and headers beside their set keys
    /// (#3236); the set members still land in their sets.
    #[test]
    fn unit_fields_are_skipped_and_members_kept() {
        let dir = tempfile::tempdir().unwrap();
        let build = dir.path().join("libobs/build");
        fs::create_dir_all(build.join("source-sets.d")).unwrap();
        fs::create_dir_all(build.join("ported-source-sets")).unwrap();
        fs::write(
            build.join("source-sets.d/LIBOBS_PORTED_SOURCES.json"),
            r#"["build/b+.h.c"]"#,
        )
        .unwrap();
        fs::write(
            build.join("ported-source-sets/a.json"),
            r#"{"LIBOBS_PORTED_SOURCES": ["build/a+.h.c"],
                "compile_options": {"gnu": ["-ffp-contract=off"]},
                "headers": ["a.h"]}"#,
        )
        .unwrap();
        let sets = read_source_sets(dir.path()).unwrap();
        assert_eq!(
            sets["LIBOBS_PORTED_SOURCES"],
            ["build/a+.h.c", "build/b+.h.c"]
        );
        assert_eq!(sets.len(), 1);
    }
}
