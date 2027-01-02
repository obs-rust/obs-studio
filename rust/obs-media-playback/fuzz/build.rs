//! Compiles the hybrid shared/media-playback C (the unity groups the hybrid
//! build links, BUILD.md) with the fuzz target's driver and libobs stand-ins,
//! and links the host's FFmpeg (#7691). The Rust half comes from the
//! `obs-media-playback` dependency.

use std::path::{Path, PathBuf};
use std::process::Command;

const FFMPEG: &[&str] = &[
    "libavformat",
    "libavcodec",
    "libavdevice",
    "libavutil",
    "libswscale",
];

fn main() {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let root = manifest.join("../../..").canonicalize().unwrap();
    let mp = root.join("shared/media-playback");

    let mut build = cc::Build::new();
    // Coverage and ASan for the C as well when cargo-fuzz builds the target
    // (`--cfg fuzzing`); libFuzzer needs clang's instrumentation.
    if std::env::var_os("CARGO_CFG_FUZZING").is_some() {
        build.compiler("clang").flag("-fsanitize=fuzzer-no-link");
        let sanitize = std::env::var("CARGO_CFG_SANITIZE").unwrap_or_default();
        if sanitize.split(',').any(|s| s == "address") {
            build.flag("-fsanitize=address");
        }
    }
    build
        .std("gnu17")
        .include(&root)
        .include(root.join("libobs"))
        .include(root.join("deps/libcaption"))
        .include(&mp)
        // obs.h needs the CMake-generated obsconfig.h; the oracle's copy.
        .include(root.join("rust/obs-c-oracle/oracle/obsconfig"))
        .warnings(true)
        .file(mp.join("build/media-playback.core+.h.c"))
        .file(mp.join("build/media-playback.cache+.h.c"))
        .file(mp.join("build/media-playback.decode-ffmpeg+.h.c"))
        .file(manifest.join("support/driver.c"))
        .file(manifest.join("support/libobs-host.c"));
    for flag in pkg_config(&["--cflags"]) {
        build.flag(&flag);
    }
    build.compile("obs_media_playback_fuzz_c");
    // A compiler cache keys the target's link on its Rust inputs, not on the
    // native archive: without this a C change can leave the old binary in
    // place (soldr cache HIT on `media_open`). The target reads the hash with
    // env!(), so a new archive is a new input.
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let archive = std::fs::read(out.join("libobs_media_playback_fuzz_c.a")).unwrap();
    let mut hasher = std::hash::DefaultHasher::new();
    std::hash::Hash::hash(&archive, &mut hasher);
    println!(
        "cargo:rustc-env=OBS_MEDIA_PLAYBACK_FUZZ_C={:016x}",
        std::hash::Hasher::finish(&hasher)
    );

    for flag in pkg_config(&["--libs"]) {
        if let Some(dir) = flag.strip_prefix("-L") {
            println!("cargo:rustc-link-search=native={dir}");
        } else if let Some(lib) = flag.strip_prefix("-l") {
            println!("cargo:rustc-link-lib={lib}");
        }
    }
    println!("cargo:rustc-link-lib=pthread");

    for dir in [
        mp.as_path(),
        &manifest.join("support"),
        &root.join("libobs"),
    ] {
        rerun(dir);
    }
}

fn pkg_config(args: &[&str]) -> Vec<String> {
    let out = Command::new("pkg-config")
        .args(args)
        .args(FFMPEG)
        .output()
        .expect("pkg-config is needed to find FFmpeg (docs/rust-port/fuzzing.md)");
    assert!(
        out.status.success(),
        "FFmpeg development libraries not found: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout)
        .unwrap()
        .split_whitespace()
        .map(str::to_owned)
        .collect()
}

fn rerun(dir: &Path) {
    println!("cargo:rerun-if-changed={}", dir.display());
}
