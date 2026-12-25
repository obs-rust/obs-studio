//! The shaders of every `.effect` file in the repository, as libobs hands
//! them to the backend: the original C effect parser compiles each file, and
//! the recording graphics stand-in keeps the text of each vertex and pixel
//! shader.

use core::ffi::c_void;
use core::ptr;
use std::collections::BTreeSet;
use std::ffi::CString;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use obs_c_oracle::effect_parser_compile as device;
use obs_c_oracle::effect_parser_entry as effect_parser_c;
use obs_graphics::ffi::effect_lookups::gs_effect;
use obs_graphics::ffi::effect_parser_lifecycle::effect_parser;

use super::glsl::port::Stage;

/// A shader that OBS creates when it loads `file`.
#[derive(Clone, Debug)]
pub struct EffectShader {
    /// The file, and the position of the shader in it.
    pub name: String,
    pub stage: Stage,
    pub text: CString,
}

/// Where effect files are. The rest of the repository has none, and may hold
/// large build directories.
const ROOTS: &[&str] = &["frontend", "libobs", "plugins", "shared", "test"];

/// The files that other effects include, with no technique of their own.
const NO_TECHNIQUE: &[&str] = &[
    "libobs/data/color.effect",
    "libobs/data/deinterlace_base.effect",
    "plugins/nv-filters/data/color.effect",
    "plugins/obs-filters/data/color.effect",
];

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn find(dir: &Path, files: &mut BTreeSet<PathBuf>) {
    let entries = std::fs::read_dir(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display()));
    for entry in entries {
        let entry = entry.unwrap();
        let path = entry.path();
        if entry.file_type().unwrap().is_dir() {
            find(&path, files);
        } else if path.extension().is_some_and(|ext| ext == "effect") {
            files.insert(path);
        }
    }
}

/// Every shader of every effect file, a pass's vertex shader before its pixel
/// shader.
pub fn shaders() -> &'static [EffectShader] {
    static SHADERS: OnceLock<Vec<EffectShader>> = OnceLock::new();
    SHADERS.get_or_init(|| {
        let root = repository();
        let mut files = BTreeSet::new();
        for dir in ROOTS {
            find(&root.join(dir), &mut files);
        }
        let mut shaders = Vec::new();
        for path in files {
            let name = path
                .strip_prefix(&root)
                .unwrap()
                .to_str()
                .unwrap()
                .replace('\\', "/");
            let found = compile(&path, &name);
            assert_eq!(
                found.is_empty(),
                NO_TECHNIQUE.contains(&name.as_str()),
                "{name}: {} shaders",
                found.len()
            );
            shaders.extend(found);
        }
        shaders
    })
}

/// The shaders the effect at `path` creates.
fn compile(path: &Path, name: &str) -> Vec<EffectShader> {
    // The stand-in keeps one log for the whole process.
    let _guard = crate::shader::LOG_HANDLER
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let text = CString::new(std::fs::read(path).unwrap()).unwrap();
    // The effect parser finds included files next to this one.
    let file = CString::new(path.to_str().unwrap().replace('\\', "/")).unwrap();
    // SAFETY: every field of both permits zero, and the oracle initializes
    // them before it reads them; the boxes do not move them.
    let (mut ep, mut effect): (Box<effect_parser>, Box<gs_effect>) =
        unsafe { (Box::new(core::mem::zeroed()), Box::new(core::mem::zeroed())) };
    let ep: *mut c_void = (&raw mut *ep).cast();
    let effect: *mut c_void = (&raw mut *effect).cast();
    // SAFETY: a fresh parser and effect, freed once; the strings outlive the
    // parse; the log is copied while the lock is held.
    let events = unsafe {
        effect_parser_c::oracle_effect_parser_entry_init(ep, effect);
        effect_parser_c::oracle_effect_parser_entry_set_backend(c"_OPENGL".as_ptr());
        device::oracle_compile_device_reset(0, 0, 0, 0, ptr::null());
        let parsed = effect_parser_c::oracle_ep_parse(ep, effect, text.as_ptr(), file.as_ptr());
        device::oracle_compile_device_stop();
        effect_parser_c::oracle_effect_parser_entry_set_backend(ptr::null());
        effect_parser_c::oracle_effect_parser_entry_free(ep, effect);
        assert!(parsed, "{name}: the effect parser reports an error");
        let mut len = 0;
        let events = device::oracle_compile_device_events(&raw mut len);
        core::slice::from_raw_parts(events.cast::<u8>(), len).to_vec()
    };
    recorded_shaders(&events, name)
}

/// Reads `create <stage> <n> ...` and `text <length> [<shader>]` from the
/// stand-in's log.
fn recorded_shaders(mut events: &[u8], name: &str) -> Vec<EffectShader> {
    let mut shaders = Vec::new();
    let mut stage = None;
    while let Some(end) = events.iter().position(|&byte| byte == b'\n') {
        let line = &events[..end];
        if line.starts_with(b"create vertex ") {
            stage = Some(Stage::Vertex);
        } else if line.starts_with(b"create pixel ") {
            stage = Some(Stage::Pixel);
        } else if let Some(rest) = line.strip_prefix(b"text ") {
            let digits = rest.iter().take_while(|byte| byte.is_ascii_digit()).count();
            let len: usize = str::from_utf8(&rest[..digits]).unwrap().parse().unwrap();
            let start = b"text ".len() + digits + b" [".len();
            let shader = events
                .get(start..start + len)
                .unwrap_or_else(|| panic!("{name}: the stand-in's log is full"));
            shaders.push(EffectShader {
                name: format!("{name}#{}", shaders.len()),
                stage: stage.take().unwrap(),
                text: CString::new(shader).unwrap(),
            });
            events = &events[start + len + b"]\n".len()..];
            continue;
        }
        events = &events[end + 1..];
    }
    shaders
}
