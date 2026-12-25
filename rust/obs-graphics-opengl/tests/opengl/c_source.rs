//! What the C sources say about the module's exports. Everything here is
//! read from the files `libobs` and `libobs-opengl` compile, so an import
//! that is added to the loader fails the tests until the crate has it.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Platform {
    Linux,
    MacOs,
    Windows,
}

impl Platform {
    pub(super) const ALL: [Self; 3] = [Self::Linux, Self::MacOs, Self::Windows];

    /// The macro that selects the platform's part of the headers.
    fn c_macro(self) -> &'static str {
        match self {
            Self::Linux => "__linux__",
            Self::MacOs => "__APPLE__",
            Self::Windows => "_WIN32",
        }
    }

    /// The unity groups `libobs-opengl/CMakeLists.txt` compiles.
    fn unity_groups(self) -> [&'static str; 2] {
        let host = match self {
            Self::Linux => "opengl.nix+.h.c",
            Self::MacOs => "opengl.macos-cocoa+.h.m",
            Self::Windows => "opengl.windows+.h.c",
        };
        ["opengl.core+.h.c", host]
    }

    /// The crate's files that hold the platform's exports.
    fn rust_files(self) -> [&'static str; 2] {
        let host = match self {
            Self::Linux => "exports_linux.rs",
            Self::MacOs => "exports_macos.rs",
            Self::Windows => "exports_windows.rs",
        };
        ["exports.rs", host]
    }
}

fn read(path: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(path);
    std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

fn without_comments(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find("/*") {
        out.push_str(&rest[..start]);
        let end = rest[start..].find("*/").expect("unterminated comment");
        rest = &rest[start + end + 2..];
    }
    out.push_str(rest);
    out.lines()
        .map(|line| line.split("//").next().unwrap())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Whether `#ifdef`, `#ifndef` or `#if defined(..) || defined(..)` holds.
/// Any other condition panics: the tests must not guess.
fn holds(directive: &str, platform: Platform) -> bool {
    let is_defined = |name: &str| name.trim() == platform.c_macro();
    if let Some(name) = directive.strip_prefix("ifdef ") {
        return is_defined(name);
    }
    if let Some(name) = directive.strip_prefix("ifndef ") {
        return !is_defined(name);
    }
    directive
        .strip_prefix("if ")
        .unwrap_or_else(|| panic!("unknown directive #{directive}"))
        .split("||")
        .map(|term| {
            term.trim()
                .strip_prefix("defined(")
                .and_then(|term| term.strip_suffix(')'))
                .unwrap_or_else(|| panic!("cannot evaluate #{directive}"))
        })
        .any(is_defined)
}

/// `libobs/graphics/<file>` as `platform` compiles it: without comments,
/// directives and inactive lines, and with its `graphics-imports-*.h` and
/// `graphics-exports-*.h` fragments in place.
fn preprocessed(file: &str, platform: Platform) -> String {
    let text = without_comments(&read(&format!("libobs/graphics/{file}")));
    let mut active = vec![true];
    let mut out = String::new();
    let mut lines = text.lines();
    while let Some(line) = lines.next() {
        let is_active = active.iter().all(|&on| on);
        let Some(directive) = line.trim_start().strip_prefix('#') else {
            if is_active {
                out.push_str(line);
                out.push('\n');
            }
            continue;
        };
        let directive = directive.trim();
        let (keyword, argument) = directive.split_once(' ').unwrap_or((directive, ""));
        match keyword {
            "if" | "ifdef" | "ifndef" => active.push(holds(directive, platform)),
            "else" => {
                let last = active.last_mut().unwrap();
                *last = !*last;
            }
            "endif" => {
                active.pop();
            }
            "elif" => panic!("{file}: cannot evaluate #{directive}"),
            "define" => {
                // A macro's body is not code of this file.
                let mut last = line;
                while last.trim_end().ends_with('\\') {
                    last = lines.next().unwrap();
                }
            }
            "include" => {
                let name = argument.trim_matches(['"', '<', '>']);
                let name = name.rsplit('/').next().unwrap();
                let fragment =
                    name.starts_with("graphics-imports-") || name.starts_with("graphics-exports-");
                if fragment && is_active {
                    out.push_str(&preprocessed(name, platform));
                }
            }
            _ => {}
        }
    }
    assert_eq!(active, [true], "{file}: unbalanced conditions");
    out
}

/// The loader's imports.
pub(super) struct Imports {
    pub(super) required: BTreeSet<String>,
    pub(super) optional: BTreeSet<String>,
}

/// What `load_graphics_imports()` asks a module for on `platform`.
pub(super) fn loader_imports(platform: Platform) -> Imports {
    let text = preprocessed("graphics-imports.c.h", platform);
    let mut imports = Imports {
        required: BTreeSet::new(),
        optional: BTreeSet::new(),
    };
    for line in text.lines().map(str::trim) {
        if !line.contains("GRAPHICS_IMPORT") {
            continue;
        }
        let (list, call) = if let Some(call) = line.strip_prefix("GRAPHICS_IMPORT_OPTIONAL(") {
            (&mut imports.optional, call)
        } else if let Some(call) = line.strip_prefix("GRAPHICS_IMPORT(") {
            (&mut imports.required, call)
        } else {
            panic!("cannot read the import {line:?}");
        };
        let name = call
            .strip_suffix(");")
            .unwrap_or_else(|| panic!("cannot read the import {line:?}"));
        assert!(list.insert(name.to_owned()), "{name} is imported twice");
    }
    imports
}

fn last_identifier(text: &str) -> &str {
    let start = text
        .rfind(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .map_or(0, |at| at + 1);
    &text[start..]
}

/// The functions `text` defines with external linkage: the name before the
/// first parenthesis of a line that starts in the first column, is not
/// `static` and does not end a declaration.
fn defined_functions(text: &str) -> BTreeSet<String> {
    without_comments(text)
        .lines()
        .filter(|line| line.starts_with(|c: char| c.is_ascii_alphabetic()))
        .filter(|line| !line.starts_with("static") && !line.trim_end().ends_with(';'))
        .filter_map(|line| Some(last_identifier(line.split_once('(')?.0).to_owned()))
        .collect()
}

/// The exports of the C module on `platform`: every function that the
/// loader asks for or `device-exports.h` declares, and that the module's
/// sources define.
pub(super) fn c_module_exports(platform: Platform) -> BTreeSet<String> {
    let mut defined = BTreeSet::new();
    for group in platform.unity_groups() {
        for line in read(&format!("libobs-opengl/build/{group}")).lines() {
            if let Some(path) = line
                .strip_prefix("#include \"")
                .and_then(|path| path.strip_suffix('"'))
                .filter(|path| !path.contains("/build/"))
            {
                defined.extend(defined_functions(&read(path)));
            }
        }
    }
    let imports = loader_imports(platform);
    let mut named = &imports.required | &imports.optional;
    let declarations = preprocessed("device-exports.h", platform);
    for declaration in declarations.split("EXPORT ").skip(1) {
        let (head, _) = declaration.split_once('(').unwrap();
        named.insert(last_identifier(head).to_owned());
    }
    &named & &defined
}

/// A function's parameter types and return type, in Rust's notation.
pub(super) type Signature = (Vec<String>, String);

fn rust_scalar(c: &str) -> &str {
    match c {
        "void" => "c_void",
        "char" => "c_char",
        "int" => "c_int",
        "float" => "f32",
        "uint8_t" => "u8",
        "uint32_t" => "u32",
        "uint64_t" => "u64",
        "size_t" => "usize",
        "gs_texture" => "gs_texture_t",
        other => other,
    }
}

/// The Rust type of a C parameter (`const float color[4]`) or return type.
fn rust_type(c: &str) -> String {
    if c.contains("(*callback)") {
        return "gs_enum_adapters_callback".to_owned();
    }
    let spaced = c.replace('*', " * ").replace('[', " [");
    let mut tokens = spaced.split_whitespace();
    let mut is_const = false;
    let mut ty: Option<String> = None;
    while let Some(token) = tokens.next() {
        match token {
            "const" => is_const = true,
            "struct" => {}
            "enum" => {
                tokens.next();
                ty = Some("c_int".to_owned());
            }
            "unsigned" => {
                assert_eq!(tokens.next(), Some("int"), "{c}");
                ty = Some("c_uint".to_owned());
            }
            _ if token == "*" || token.starts_with('[') => {
                let mutability = if is_const { "const" } else { "mut" };
                ty = Some(format!("*{mutability} {}", ty.unwrap()));
                is_const = false;
            }
            _ if ty.is_some() => {} // the parameter's name
            _ => ty = Some(rust_scalar(token).to_owned()),
        }
    }
    ty.unwrap()
}

/// Splits at the commas that are not inside parentheses.
fn split_parameters(text: &str) -> Vec<&str> {
    let mut depth = 0;
    text.split(|c| {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
        c == ',' && depth == 0
    })
    .map(str::trim)
    .filter(|parameter| !parameter.is_empty())
    .collect()
}

/// The function pointers of `struct gs_exports` on `platform`.
pub(super) fn gs_exports_signatures(platform: Platform) -> BTreeMap<String, Signature> {
    let text = preprocessed("graphics-internal.h", platform);
    let (_, text) = text.split_once("struct gs_exports {").unwrap();
    let (text, _) = text.split_once("\n};").unwrap();
    text.split(';')
        .map(str::trim)
        .filter(|field| !field.is_empty())
        .map(|field| {
            let (ret, rest) = field.split_once("(*").unwrap();
            let (name, parameters) = rest.split_once(")(").unwrap();
            let parameters = match parameters.strip_suffix(')').unwrap() {
                "void" => Vec::new(),
                list => split_parameters(list).into_iter().map(rust_type).collect(),
            };
            let ret = match rust_type(ret) {
                void if void == "c_void" => "()".to_owned(),
                ret => ret,
            };
            (name.to_owned(), (parameters, ret))
        })
        .collect()
}

/// The `#[unsafe(no_mangle)]` functions in the crate's files for `platform`.
pub(super) fn crate_exports(platform: Platform) -> BTreeMap<String, Signature> {
    let mut exports = BTreeMap::new();
    for file in platform.rust_files() {
        let text = read(&format!("rust/obs-graphics-opengl/src/ffi/{file}"));
        for item in text.split("#[unsafe(no_mangle)]").skip(1) {
            let (head, _) = item.split_once('{').unwrap();
            let (_, head) = head.split_once("extern \"C\" fn ").unwrap();
            let (name, rest) = head.split_once('(').unwrap();
            let (parameters, ret) = rest.rsplit_once(')').unwrap();
            let parameters = split_parameters(parameters)
                .into_iter()
                .map(|parameter| parameter.split_once(": ").unwrap().1.to_owned())
                .collect();
            let ret = ret.trim().strip_prefix("-> ").unwrap_or("()").to_owned();
            let previous = exports.insert(name.to_owned(), (parameters, ret));
            assert!(previous.is_none(), "{name} is exported twice");
        }
    }
    exports
}
