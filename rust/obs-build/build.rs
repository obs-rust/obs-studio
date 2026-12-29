fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!(
        "cargo:rustc-env=OBS_BUILD_HOST={}",
        std::env::var("HOST").unwrap()
    );
    println!(
        "cargo:rustc-env=OBS_BUILD_TARGET={}",
        std::env::var("TARGET").unwrap()
    );
}
