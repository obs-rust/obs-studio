//! Windows core sources, import libraries, native resources and Rust exports.
use crate::{
    NativeBuild, SharedLibrary, SourceCompileOptions,
    libobs::{Options, append_sources},
};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

pub fn defaults(library: &mut SharedLibrary) {
    library.c_compile_options.push("/std:c17".into());
    library
        .compile_options
        .extend(["/utf-8", "/Zc:preprocessor", "/EHc-"].map(String::from));
    library.definitions.extend(
        [
            "NOMINMAX",
            "UNICODE",
            "_UNICODE",
            "_CRT_SECURE_NO_WARNINGS",
            "_CRT_NONSTDC_NO_WARNINGS",
        ]
        .map(|name| (name.into(), None)),
    );
}

pub fn configure(
    build: &NativeBuild,
    root: &Path,
    sets: &BTreeMap<String, Vec<String>>,
    library: &mut SharedLibrary,
) -> Result<(), String> {
    defaults(library);
    append_sources(sets, "LIBOBS_WINDOWS_SOURCES", root, library)?;
    append_sources(sets, "LIBOBS_WINDOWS_OBFUSCATE_SOURCES", root, library)?;
    library.file_name = Some("obs.dll".into());
    library.include_dirs.push(root.join("deps/w32-pthreads"));
    for name in [
        "kernel32", "user32", "gdi32", "winspool", "shell32", "ole32", "oleaut32", "uuid",
        "comdlg32", "advapi32", "avrt", "dwmapi", "dxgi", "winmm", "rpcrt4",
    ] {
        library.link_options.push(format!("{name}.lib"));
    }
    library
        .link_options
        .extend(["/IGNORE:4098".into(), "/SAFESEH:NO".into()]);
    add_resource(
        root,
        "libobs/cmake/windows/obs-module.rc.in",
        &build.output.join("config/libobs.rc"),
        library,
    )?;
    library.dependencies.push(pthreads(build, root)?);
    Ok(())
}

pub fn dependencies(options: &Options, library: &mut SharedLibrary) -> Result<(), String> {
    let root = options
        .native_dependencies
        .as_ref()
        .ok_or("Windows requires an explicit OBS native dependency bundle")?
        .canonicalize()
        .map_err(|e| e.to_string())?;
    for header in [
        "libavcodec/avcodec.h",
        "jansson.h",
        "simde/x86/sse2.h",
        "uthash.h",
    ] {
        if !root.join("include").join(header).is_file() {
            return Err(format!("native dependency header missing: {header}"));
        }
    }
    library.include_dirs.push(root.join("include"));
    for name in [
        "avformat",
        "avcodec",
        "avutil",
        "swscale",
        "swresample",
        "jansson",
        "zlib",
    ] {
        let path = root.join(format!("lib/{name}.lib"));
        if !path.is_file() {
            return Err(format!("native dependency missing: {}", path.display()));
        }
        library.dependencies.push(path);
    }
    Ok(())
}

pub fn configure_variant(
    root: &Path,
    options: &Options,
    sets: &BTreeMap<String, Vec<String>>,
    library: &mut SharedLibrary,
    rust_archive: Option<&Path>,
) -> Result<(), String> {
    if let Some(archive) = rust_archive {
        // The C halves that call a Rust-only entry: hybrid only (#7002).
        append_sources(sets, "LIBOBS_WINDOWS_RUST_SOURCES", root, library)?;
        // Only the hybrid builds this group; options for a source outside the
        // target fail the C reference build.
        let version = api_version(root)?;
        library.source_compile_options.push(SourceCompileOptions {
            sources: vec![root.join("libobs/build/libobs.rust-win-crash-handler+.h.c")],
            options: vec![format!("/DOBS_VERSION=\"{}\"", version.join("."))],
        });
        let archive = dunce::canonicalize(archive).map_err(|e| e.to_string())?;
        library
            .link_options
            .push(format!("/WHOLEARCHIVE:{}", archive.display()));
        library.dependencies.push(archive);
        let mut fragments = std::fs::read_dir(root.join("libobs/cmake/rust-exports.d"))
            .map_err(|e| e.to_string())?
            .map(|entry| entry.map(|entry| entry.path()))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        fragments.sort();
        for fragment in fragments {
            if fragment.extension().is_none_or(|ext| ext != "txt")
                || (!options.hevc
                    && fragment
                        .file_name()
                        .is_some_and(|name| name == "obs-codec-hevc.txt"))
            {
                continue;
            }
            println!("cargo:rerun-if-changed={}", fragment.display());
            for line in std::fs::read_to_string(&fragment)
                .map_err(|e| e.to_string())?
                .lines()
            {
                let line = line.trim();
                if line.is_empty() || line.starts_with('#') || line.ends_with(" unix") {
                    continue;
                }
                if !line
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
                {
                    return Err(format!(
                        "invalid Windows export in {}: {line}",
                        fragment.display()
                    ));
                }
                library.link_options.push(format!("/EXPORT:{line}"));
            }
        }
        for name in [
            "legacy_stdio_definitions",
            "ntdll",
            "userenv",
            "ws2_32",
            "dbghelp",
            // std's WaitOnAddress/WakeByAddress* (nightly-2026-11-13, #6967),
            // as cmake/cross/CMakeLists.txt links for the CMake build.
            "synchronization",
        ] {
            library.link_options.push(format!("{name}.lib"));
        }
    } else {
        append_sources(sets, "LIBOBS_WINDOWS_PORTED_SOURCES", root, library)?;
        let version = api_version(root)?;
        library.source_compile_options.push(SourceCompileOptions {
            sources: vec![root.join("libobs/build/libobs.ported-win-crash-handler+.h.c")],
            options: vec![format!("/DOBS_VERSION=\"{}\"", version.join("."))],
        });
        library.source_compile_options.push(SourceCompileOptions {
            sources: vec![root.join("libobs/build/libobs.ported-data+.h.c")],
            options: vec!["/wd4996".into()],
        });
    }
    Ok(())
}

fn pthreads(build: &NativeBuild, root: &Path) -> Result<PathBuf, String> {
    println!(
        "cargo:rerun-if-changed={}",
        root.join("deps/w32-pthreads").display()
    );
    let mut library = SharedLibrary {
        name: "w32-pthreads".into(),
        sources: vec![root.join("deps/w32-pthreads/pthread.c")],
        include_dirs: vec![root.join("deps/w32-pthreads")],
        definitions: vec![("__CLEANUP_C".into(), None), ("PTW32_BUILD".into(), None)],
        ..SharedLibrary::default()
    };
    defaults(&mut library);
    add_resource(
        root,
        "deps/w32-pthreads/cmake/windows/obs-module.rc.in",
        &build.output.join("config/w32-pthreads.rc"),
        &mut library,
    )?;
    build.shared_library(&library)
}

fn api_version(root: &Path) -> Result<[String; 3], String> {
    let header =
        std::fs::read_to_string(root.join("libobs/obs-config.h")).map_err(|e| e.to_string())?;
    let mut version = Vec::new();
    for part in ["MAJOR", "MINOR", "PATCH"] {
        let prefix = format!("#define LIBOBS_API_{part}_VER ");
        let value = header
            .lines()
            .find_map(|line| line.strip_prefix(&prefix))
            .ok_or_else(|| format!("missing LIBOBS_API_{part}_VER"))?;
        value.trim().parse::<u16>().map_err(|e| e.to_string())?;
        version.push(value.trim().to_owned());
    }
    version.try_into().map_err(|_| "invalid API version".into())
}

pub(super) fn add_resource(
    root: &Path,
    template: &str,
    output: &Path,
    library: &mut SharedLibrary,
) -> Result<(), String> {
    let template = root.join(template);
    let bootstrap = root.join("cmake/common/bootstrap.cmake");
    let metadata = std::fs::read_to_string(&bootstrap).map_err(|e| e.to_string())?;
    let mut text = std::fs::read_to_string(&template).map_err(|e| e.to_string())?;
    let version = api_version(root)?;
    for (name, value) in ["MAJOR", "MINOR", "PATCH"].into_iter().zip(&version) {
        text = text.replace(&format!("${{OBS_VERSION_{name}}}"), value);
    }
    text = text.replace("${OBS_VERSION_CANONICAL}", &version.join("."));
    for name in [
        "OBS_COMPANY_NAME",
        "OBS_PRODUCT_NAME",
        "OBS_COMMENTS",
        "OBS_LEGAL_COPYRIGHT",
    ] {
        let prefix = format!("set({name} \"");
        let value = metadata
            .lines()
            .find_map(|line| {
                line.trim()
                    .strip_prefix(&prefix)
                    .and_then(|line| line.strip_suffix("\")"))
            })
            .ok_or_else(|| format!("missing literal resource metadata {name}"))?;
        text = text.replace(&format!("${{{name}}}"), value);
    }
    if text.contains("${") {
        return Err(format!(
            "unresolved resource template {}",
            template.display()
        ));
    }
    crate::frontend::write(output, &text)?;
    library.resource_files.push(output.into());
    library
        .resource_input_files
        .extend([template, bootstrap, root.join("libobs/obs-config.h")]);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The C reference and the hybrid each get compiler options only for
    /// sources they build: `compile_target` rejects options naming a source
    /// outside the target, which broke the Windows reference build when the
    /// hybrid-only crash-handler group's options sat in `configure` (#7010).
    #[test]
    fn each_variant_sets_options_only_on_its_own_sources() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let sets = crate::libobs::read_source_sets(&root).unwrap();
        let archive = tempfile::NamedTempFile::new().unwrap();
        for rust_archive in [None, Some(archive.path())] {
            let mut library = SharedLibrary::default();
            configure_variant(
                &root,
                &Options::default(),
                &sets,
                &mut library,
                rust_archive,
            )
            .unwrap();
            let mut other = SharedLibrary::default();
            append_sources(
                &sets,
                if rust_archive.is_some() {
                    "LIBOBS_WINDOWS_PORTED_SOURCES"
                } else {
                    "LIBOBS_WINDOWS_RUST_SOURCES"
                },
                &root,
                &mut other,
            )
            .unwrap();
            for entry in &library.source_compile_options {
                for source in &entry.sources {
                    assert!(
                        !other.sources.contains(source),
                        "{} names options for the other variant's {}",
                        if rust_archive.is_some() {
                            "hybrid"
                        } else {
                            "reference"
                        },
                        source.display()
                    );
                }
            }
            let crash_handler = root.join(if rust_archive.is_some() {
                "libobs/build/libobs.rust-win-crash-handler+.h.c"
            } else {
                "libobs/build/libobs.ported-win-crash-handler+.h.c"
            });
            assert!(
                library.source_compile_options.iter().any(|entry| entry
                    .sources
                    .contains(&crash_handler)
                    && entry
                        .options
                        .iter()
                        .any(|o| o.starts_with("/DOBS_VERSION="))),
                "{} needs OBS_VERSION",
                crash_handler.display()
            );
        }
    }
}
