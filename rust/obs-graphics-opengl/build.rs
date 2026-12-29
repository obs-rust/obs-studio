//! Builds the GL function loader (`deps/glad`), which the C module links too.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../../deps/glad/src/glad.c");
    println!("cargo:rerun-if-changed=../../deps/glad/include");
    let mut glad = cc::Build::new();
    glad.file("../../deps/glad/src/glad.c")
        .include("../../deps/glad/include")
        // Generated third-party code.
        .warnings(false);
    // glad.c and glad_wgl.c share a tentative definition.
    if glad.get_compiler().is_like_clang_cl() {
        glad.flag("/clang:-fcommon");
    }
    glad.compile("obsglad");
}
