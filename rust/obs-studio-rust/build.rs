#[path = "../obs-build/registration_modules.rs"]
mod registration_modules;

use std::path::Path;

fn write_if_changed(path: &Path, content: &[u8]) -> std::io::Result<()> {
    if std::fs::read(path).ok().as_deref() == Some(content) {
        return Ok(());
    }
    std::fs::write(path, content)
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../obs-build/registration_modules.rs");
    println!("cargo:rerun-if-changed=../obs-build/tests/native/registration");
    let directory =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../obs-build/tests/native/registration");
    let declarations = registration_modules::declarations(&directory)
        .expect("discover native test registration modules");
    let output = std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR"));
    write_if_changed(
        &output.join("native-registration.rs"),
        declarations.as_bytes(),
    )
    .expect("write native test registration modules");
}
