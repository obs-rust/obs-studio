//! D3D11 shaders, shader parameters, index buffers and `device_draw`:
//! the C backend's `gs_shader`, `gs_vertex_shader`, `gs_pixel_shader`,
//! `gs_index_buffer` and `gs_device` draw/bind paths
//! (`libobs-d3d11/d3d11-shader.cpp.hpp`,
//! `libobs-d3d11/d3d11-shaderprocessor.cpp.hpp`,
//! `libobs-d3d11/d3d11-indexbuffer.cpp.hpp`,
//! `libobs-d3d11/d3d11-subsystem.cpp.hpp:1552-1560, 1812-1901, 2065-2131,
//! 2403-2492, 3155-3197`), with the HLSL parser from libobs reached through
//! `dxgi::core_symbol` and `D3DCompile` / `D3DCreateBlob` from d3dcompiler.
#![allow(
    unsafe_code,
    reason = "the backend calls COM vtables and libobs C symbols directly"
)]

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::path::Path;
use std::ptr;
use std::sync::LazyLock;

use super::d3d11::{self, DeviceState, LOG_ERROR};
use super::dxgi;
use super::exports::{
    GS_DYNAMIC, gs_device_t, gs_draw_mode, gs_index_type, gs_indexbuffer_t, gs_samplerstate_t,
    gs_shader_param_info, gs_shader_t, gs_sparam_t, gs_texture_t, matrix3, matrix4, vec2, vec3,
    vec4,
};
use super::shaders_pure as pure;
use super::swapchain;
use super::swapchain_pure::HRError;
use super::textures::{self, SamplerState};
use super::textures_pure as tp;
use super::vertexbuffer;

/// `LOG_WARNING` (`libobs/util/base.h:49`).
const LOG_WARNING: c_int = 200;

/// `E_INVALIDARG`: what `ID3D11Device::CreateBuffer` returns for an invalid
/// buffer description; logged as the HRESULT when this port rejects an
/// oversized constant buffer or index buffer before the call.
const E_INVALIDARG: i32 = 0x8007_0057u32 as i32;

// --- libobs parser mirrors (`libobs/util/darray.h`, `cf-lexer.h`,
// `cf-parser.h`, `cf-preprocessor.h`, `shader-parser.h`) -------------------

mod ffi {
    use std::ffi::{c_char, c_int, c_void};

    /// `struct darray` (`darray.h`).
    #[repr(C)]
    pub struct darray {
        pub array: *mut c_void,
        pub num: usize,
        pub capacity: usize,
    }

    /// `struct strref` (`cf-lexer.h`).
    #[repr(C)]
    pub struct strref {
        pub array: *const c_char,
        pub len: usize,
    }

    /// `struct lexer` (`lexer.h`).
    #[repr(C)]
    pub struct lexer {
        pub text: *mut c_char,
        pub offset: *const c_char,
    }

    /// `struct cf_token` (`cf-lexer.h`).
    #[repr(C)]
    pub struct cf_token {
        pub lex: *const cf_lexer,
        pub str: strref,
        pub unmerged_str: strref,
        pub r#type: c_int,
    }

    /// `struct error_item` (`util/base.h`).
    #[repr(C)]
    pub struct error_item {
        pub error: *mut c_char,
        pub file: *const c_char,
        pub row: u32,
        pub column: u32,
        pub level: c_int,
    }

    /// `struct error_data` (`util/base.h`).
    #[repr(C)]
    pub struct error_data {
        pub errors: darray,
    }

    /// `struct cf_lexer` (`cf-lexer.h`).
    #[repr(C)]
    pub struct cf_lexer {
        pub file: *mut c_char,
        pub base_lexer: lexer,
        pub reformatted: *mut c_char,
        pub write_offset: *mut c_char,
        pub tokens: darray,
        pub unexpected_eof: bool,
    }

    /// `struct cf_preprocessor` (`cf-preprocessor.h`).
    #[repr(C)]
    pub struct cf_preprocessor {
        pub lex: *mut cf_lexer,
        pub ed: *mut error_data,
        pub defines: darray,
        pub sys_include_dirs: darray,
        pub dependencies: darray,
        pub tokens: darray,
        pub ignore_state: bool,
    }

    /// `struct cf_parser` (`cf-parser.h`).
    #[repr(C)]
    pub struct cf_parser {
        pub lex: cf_lexer,
        pub pp: cf_preprocessor,
        pub error_list: error_data,
        pub cur_token: *mut cf_token,
    }

    /// `struct shader_var` (`shader-parser.h`).
    #[repr(C)]
    pub struct shader_var {
        pub r#type: *mut c_char,
        pub name: *mut c_char,
        pub mapping: *mut c_char,
        pub var_type: c_int,
        pub array_count: c_int,
        pub gl_sampler_id: usize,
        pub default_val: darray,
    }

    /// `struct shader_struct` (`shader-parser.h`).
    #[repr(C)]
    pub struct shader_struct {
        pub name: *mut c_char,
        pub vars: darray,
    }

    /// `struct shader_sampler` (`shader-parser.h`).
    #[repr(C)]
    pub struct shader_sampler {
        pub name: *mut c_char,
        pub states: darray,
        pub values: darray,
    }

    /// `struct shader_func` (`shader-parser.h`).
    #[repr(C)]
    pub struct shader_func {
        pub name: *mut c_char,
        pub return_type: *mut c_char,
        pub mapping: *mut c_char,
        pub params: darray,
        pub start: *mut cf_token,
        pub end: *mut cf_token,
    }

    /// `struct shader_parser` (`shader-parser.h`).
    #[repr(C)]
    pub struct shader_parser {
        pub cfp: cf_parser,
        pub params: darray,
        pub structs: darray,
        pub samplers: darray,
        pub funcs: darray,
    }

    const _: () = {
        use std::mem::{offset_of, size_of};
        assert!(size_of::<darray>() == 3 * size_of::<usize>());
        assert!(offset_of!(darray, num) == size_of::<usize>());
        assert!(offset_of!(darray, capacity) == 2 * size_of::<usize>());
        assert!(size_of::<strref>() == 2 * size_of::<usize>());
        assert!(size_of::<lexer>() == 2 * size_of::<usize>());
        assert!(size_of::<error_data>() == size_of::<darray>());
        assert!(offset_of!(error_item, row) == 2 * size_of::<usize>());
        assert!(offset_of!(error_item, column) == 2 * size_of::<usize>() + 4);
        assert!(offset_of!(error_item, level) == 2 * size_of::<usize>() + 8);
        assert!(offset_of!(cf_token, str) == size_of::<*const cf_lexer>());
        assert!(offset_of!(shader_sampler, states) == size_of::<*mut c_char>());
        assert!(
            offset_of!(shader_sampler, values) == size_of::<*mut c_char>() + size_of::<darray>()
        );
        assert!(offset_of!(shader_func, params) == 3 * size_of::<*mut c_char>());
        assert!(offset_of!(shader_parser, params) == size_of::<cf_parser>());
    };
}

// `gs_sampler_info` (`graphics.h:242-249`): 6 32-bit fields.
const _: () = assert!(std::mem::size_of::<tp::gs_sampler_info>() == 24);

// --- Host symbol resolution ------------------------------------------------

type ShaderParseFn =
    unsafe extern "C" fn(*mut ffi::shader_parser, *const c_char, *const c_char) -> bool;
type ErrorDataBuildStringFn = unsafe extern "C" fn(*mut ffi::error_data) -> *mut c_char;
type CfLexerFreeFn = unsafe extern "C" fn(*mut ffi::cf_lexer);
type CfPreprocessorFreeFn = unsafe extern "C" fn(*mut ffi::cf_preprocessor);
type OsGetProgramDataPathFn = unsafe extern "C" fn(*const c_char) -> *mut c_char;
type OsMkdirsFn = unsafe extern "C" fn(*const c_char) -> c_int;
type GsMatrixGetFn = unsafe extern "C" fn(*mut matrix4);
type GsGetEffectFn = unsafe extern "C" fn() -> *mut c_void;
type GsEffectUpdateParamsFn = unsafe extern "C" fn(*mut c_void);
type BmallocFn = unsafe extern "C" fn(usize) -> *mut c_void;

fn resolve_symbol<T: Copy>(name: &CStr) -> Option<T> {
    let symbol = dxgi::core_symbol(name)?;
    // SAFETY: every `T` used here is an `extern "C"` function pointer, the
    // same size as the host data pointer `core_symbol` returned.
    Some(unsafe { std::mem::transmute_copy::<*const c_void, T>(&symbol) })
}

static SHADER_PARSE: LazyLock<Option<ShaderParseFn>> =
    LazyLock::new(|| resolve_symbol(c"shader_parse"));
static ERROR_DATA_BUILDSTRING: LazyLock<Option<ErrorDataBuildStringFn>> =
    LazyLock::new(|| resolve_symbol(c"error_data_buildstring"));
static CF_LEXER_FREE: LazyLock<Option<CfLexerFreeFn>> =
    LazyLock::new(|| resolve_symbol(c"cf_lexer_free"));
static CF_PREPROCESSOR_FREE: LazyLock<Option<CfPreprocessorFreeFn>> =
    LazyLock::new(|| resolve_symbol(c"cf_preprocessor_free"));
static OS_GET_PROGRAM_DATA_PATH: LazyLock<Option<OsGetProgramDataPathFn>> =
    LazyLock::new(|| resolve_symbol(c"os_get_program_data_path_ptr"));
static OS_MKDIRS: LazyLock<Option<OsMkdirsFn>> = LazyLock::new(|| resolve_symbol(c"os_mkdirs"));
static GS_MATRIX_GET: LazyLock<Option<GsMatrixGetFn>> =
    LazyLock::new(|| resolve_symbol(c"gs_matrix_get"));
static GS_GET_EFFECT: LazyLock<Option<GsGetEffectFn>> =
    LazyLock::new(|| resolve_symbol(c"gs_get_effect"));
static GS_EFFECT_UPDATE_PARAMS: LazyLock<Option<GsEffectUpdateParamsFn>> =
    LazyLock::new(|| resolve_symbol(c"gs_effect_update_params"));
static BMALLOC: LazyLock<Option<BmallocFn>> = LazyLock::new(|| resolve_symbol(c"bmalloc"));

#[link(name = "d3dcompiler")]
unsafe extern "system" {
    /// `D3DCompile` (`d3dcompiler.h`).
    fn D3DCompile(
        src_data: *const c_void,
        size: usize,
        source_name: *const c_char,
        defines: *const c_void,
        include: *const c_void,
        entrypoint: *const c_char,
        target: *const c_char,
        flags1: u32,
        flags2: u32,
        code: *mut *mut c_void,
        error_msgs: *mut *mut c_void,
    ) -> i32;
    /// `D3DCreateBlob` (`d3dcompiler.h`).
    fn D3DCreateBlob(size: usize, blob: *mut *mut c_void) -> i32;
}

// --- Small output-directory, allocation and logging helpers ----------------

fn log_plain(level: c_int, message: &'static CStr) {
    if let Some(blog) = dxgi::blog() {
        // SAFETY: static format without conversions, or a static message.
        unsafe { blog(level, message.as_ptr()) };
    }
}

/// `CreateShaderCacheDirectory` (`d3d11-subsystem.cpp.hpp:1552-1560`).
pub(crate) fn create_shader_cache_directory() {
    let Some(get_path) = *OS_GET_PROGRAM_DATA_PATH else {
        return;
    };
    // SAFETY: the resolved libobs function takes a static C string and
    // returns a newly bmalloc'd path or NULL.
    let path = unsafe { get_path(c"obs-studio/shader-cache".as_ptr()) };
    if path.is_null() {
        log_plain(LOG_WARNING, pure::LOG_CREATE_SHADER_CACHE_DIR_FAILED);
        return;
    }
    let result = match *OS_MKDIRS {
        // SAFETY: `path` is a NUL-terminated bmalloc'd string.
        Some(mkdirs) => unsafe { mkdirs(path) },
        None => 0,
    };
    if result == -1 {
        log_plain(LOG_WARNING, pure::LOG_CREATE_SHADER_CACHE_DIR_FAILED);
    }
    if let Some(bfree) = vertexbuffer::bfree_fn() {
        // SAFETY: `os_get_program_data_path_ptr` allocates with bmalloc.
        unsafe { bfree(path.cast::<c_void>()) };
    }
}

/// `bstrdup` (`util/base.h`): `bmalloc(strlen(str) + 1)` and a copy.
unsafe fn bstrdup(src: *const c_char) -> *mut c_char {
    // SAFETY: per the caller's contract `src` is NULL or a NUL-terminated C
    // string.
    unsafe {
        if src.is_null() {
            return ptr::null_mut();
        }
        let Some(bmalloc) = *BMALLOC else {
            return ptr::null_mut();
        };
        let size = CStr::from_ptr(src).to_bytes().len() + 1;
        // SAFETY: `bmalloc` is libobs's allocator; size is non-zero.
        let dst = bmalloc(size).cast::<c_char>();
        if dst.is_null() {
            return ptr::null_mut();
        }
        ptr::copy_nonoverlapping(src, dst, size);
        dst
    }
}

unsafe fn free_void(p: *mut c_void) {
    // SAFETY: per the caller, `p` came from bmalloc or is NULL.
    unsafe {
        if !p.is_null()
            && let Some(bfree) = vertexbuffer::bfree_fn()
        {
            bfree(p);
        }
    }
}

unsafe fn free_cstr(p: *mut c_char) {
    // SAFETY: per the caller, `p` came from bmalloc or is NULL.
    unsafe { free_void(p.cast::<c_void>()) };
}

unsafe fn da_free(da: &mut ffi::darray) {
    // SAFETY: per the caller, `da.array` came from bmalloc or is NULL.
    unsafe { free_void(da.array) };
    *da = ffi::darray {
        array: ptr::null_mut(),
        num: 0,
        capacity: 0,
    };
}

unsafe fn free_vars(da: &mut ffi::darray) {
    // SAFETY: per the caller, `da` is the parser's `DARRAY(shader_var)`.
    unsafe {
        if !da.array.is_null() && da.num != 0 {
            let vars = std::slice::from_raw_parts_mut(da.array.cast::<ffi::shader_var>(), da.num);
            for var in vars {
                free_cstr(var.r#type);
                free_cstr(var.name);
                free_cstr(var.mapping);
                da_free(&mut var.default_val);
            }
        }
        da_free(da);
    }
}

unsafe fn free_ptr_list(da: &mut ffi::darray) {
    // SAFETY: per the caller, `da` is a `DARRAY(char *)`.
    unsafe {
        if !da.array.is_null() && da.num != 0 {
            let list = std::slice::from_raw_parts_mut(da.array.cast::<*mut c_char>(), da.num);
            for item in list {
                free_cstr(*item);
            }
        }
        da_free(da);
    }
}

/// `shader_parser_free` (`shader-parser.c`): release every owned allocation
/// in the C parser and zero the arrays and token pointer.
unsafe fn free_parser(parser: &mut ffi::shader_parser) {
    // SAFETY: `parser` holds whatever `shader_parse` allocated, possibly
    // nothing on failure.
    unsafe {
        free_vars(&mut parser.params);

        if !parser.structs.array.is_null() && parser.structs.num != 0 {
            let list = std::slice::from_raw_parts_mut(
                parser.structs.array.cast::<ffi::shader_struct>(),
                parser.structs.num,
            );
            for item in list {
                free_cstr(item.name);
                free_vars(&mut item.vars);
            }
        }
        da_free(&mut parser.structs);

        if !parser.samplers.array.is_null() && parser.samplers.num != 0 {
            let list = std::slice::from_raw_parts_mut(
                parser.samplers.array.cast::<ffi::shader_sampler>(),
                parser.samplers.num,
            );
            for item in list {
                free_cstr(item.name);
                free_ptr_list(&mut item.states);
                free_ptr_list(&mut item.values);
            }
        }
        da_free(&mut parser.samplers);

        if !parser.funcs.array.is_null() && parser.funcs.num != 0 {
            let list = std::slice::from_raw_parts_mut(
                parser.funcs.array.cast::<ffi::shader_func>(),
                parser.funcs.num,
            );
            for item in list {
                free_cstr(item.name);
                free_cstr(item.return_type);
                free_cstr(item.mapping);
                free_vars(&mut item.params);
            }
        }
        da_free(&mut parser.funcs);

        if let Some(lexer_free) = *CF_LEXER_FREE {
            lexer_free(&mut parser.cfp.lex);
        }
        if let Some(pp_free) = *CF_PREPROCESSOR_FREE {
            pp_free(&mut parser.cfp.pp);
        }
        if !parser.cfp.error_list.errors.array.is_null() && parser.cfp.error_list.errors.num != 0 {
            let list = std::slice::from_raw_parts_mut(
                parser.cfp.error_list.errors.array.cast::<ffi::error_item>(),
                parser.cfp.error_list.errors.num,
            );
            for item in list {
                free_cstr(item.error);
            }
        }
        da_free(&mut parser.cfp.error_list.errors);
        parser.cfp.cur_token = ptr::null_mut();
    }
}

unsafe fn bytes_of(p: *const c_char) -> Vec<u8> {
    // SAFETY: per the caller, `p` is NULL or a NUL-terminated C string.
    unsafe {
        if p.is_null() {
            Vec::new()
        } else {
            CStr::from_ptr(p).to_bytes().to_vec()
        }
    }
}

unsafe fn bytes_of_owned(p: *mut c_char) -> Vec<u8> {
    // SAFETY: `p` is NULL or a NUL-terminated C string owned by the parser.
    unsafe { bytes_of(p.cast_const()) }
}

unsafe fn darray_bytes(da: &ffi::darray) -> Vec<u8> {
    // SAFETY: per the caller, `da` is a `DARRAY(uint8_t)`.
    unsafe {
        if da.array.is_null() || da.num == 0 {
            Vec::new()
        } else {
            std::slice::from_raw_parts(da.array.cast::<u8>(), da.num).to_vec()
        }
    }
}

unsafe fn parse_vars(da: &ffi::darray) -> Vec<pure::ParsedVar> {
    // SAFETY: per the caller, `da` is a `DARRAY(shader_var)` into the parser.
    unsafe {
        if da.array.is_null() || da.num == 0 {
            return Vec::new();
        }
        std::slice::from_raw_parts(da.array.cast::<ffi::shader_var>(), da.num)
            .iter()
            .map(|var| pure::ParsedVar {
                type_name: bytes_of_owned(var.r#type),
                name: bytes_of_owned(var.name),
                mapping: if var.mapping.is_null() {
                    None
                } else {
                    Some(bytes_of_owned(var.mapping))
                },
                var_type: var.var_type,
                array_count: var.array_count,
                default_value: darray_bytes(&var.default_val),
            })
            .collect()
    }
}

unsafe fn parse_structs(da: &ffi::darray) -> Vec<pure::ParsedStruct> {
    // SAFETY: per the caller, `da` is a `DARRAY(shader_struct)`.
    unsafe {
        if da.array.is_null() || da.num == 0 {
            return Vec::new();
        }
        std::slice::from_raw_parts(da.array.cast::<ffi::shader_struct>(), da.num)
            .iter()
            .map(|item| pure::ParsedStruct {
                name: bytes_of_owned(item.name),
                vars: parse_vars(&item.vars),
            })
            .collect()
    }
}

unsafe fn parse_samplers(da: &ffi::darray) -> Vec<pure::SamplerInfo> {
    // SAFETY: per the caller, `da` is a `DARRAY(shader_sampler)`.
    unsafe {
        if da.array.is_null() || da.num == 0 {
            return Vec::new();
        }
        let mut out = Vec::new();
        for item in std::slice::from_raw_parts(da.array.cast::<ffi::shader_sampler>(), da.num) {
            let mut states: Vec<Vec<u8>> = Vec::new();
            if !item.states.array.is_null() && item.states.num != 0 {
                for p in std::slice::from_raw_parts(
                    item.states.array.cast::<*mut c_char>(),
                    item.states.num,
                ) {
                    states.push(bytes_of(*p));
                }
            }
            let mut values: Vec<Vec<u8>> = Vec::new();
            if !item.values.array.is_null() && item.values.num != 0 {
                for p in std::slice::from_raw_parts(
                    item.values.array.cast::<*mut c_char>(),
                    item.values.num,
                ) {
                    values.push(bytes_of(*p));
                }
            }
            let state_refs: Vec<&[u8]> = states.iter().map(Vec::as_slice).collect();
            let value_refs: Vec<&[u8]> = values.iter().map(Vec::as_slice).collect();
            let mut info = pure::SamplerInfo::default();
            pure::shader_sampler_convert(&state_refs, &value_refs, &mut info);
            out.push(info);
        }
        out
    }
}

/// The copied-out result of C's `ShaderProcessor::Process` plus its
/// `BuildString` / `BuildParams` / layout or sampler build.
struct Processed {
    output: Vec<u8>,
    param_inits: Vec<pure::ParamInit>,
    layout: Vec<pure::InputElement>,
    buffers: pure::BuffersExpected,
    samplers: Vec<pure::SamplerInfo>,
}

unsafe fn process_shader(
    parser: &ffi::shader_parser,
    is_vertex: bool,
) -> Result<Processed, &'static CStr> {
    // SAFETY: `parser` is a successfully parsed shader parser whose arrays
    // remain valid until `free_parser`.
    unsafe {
        // `ShaderProcessor::BuildString` (`d3d11-shaderprocessor.cpp.hpp:199-232`).
        let mut token_bytes: Vec<Vec<u8>> = Vec::new();
        let pp_tokens = &parser.cfp.pp.tokens;
        if !pp_tokens.array.is_null() && pp_tokens.num != 0 {
            for token in
                std::slice::from_raw_parts(pp_tokens.array.cast::<ffi::cf_token>(), pp_tokens.num)
            {
                if token.r#type == 0 {
                    break;
                }
                let bytes = if token.str.array.is_null() || token.str.len == 0 {
                    Vec::new()
                } else {
                    std::slice::from_raw_parts(token.str.array.cast::<u8>(), token.str.len).to_vec()
                };
                token_bytes.push(bytes);
            }
        }
        let token_refs: Vec<&[u8]> = token_bytes.iter().map(Vec::as_slice).collect();
        let output = pure::build_string(&token_refs)?;

        // `ShaderProcessor::BuildParams` + `AddParam` (`:150-182`).
        let param_vars = parse_vars(&parser.params);
        let param_inits = pure::build_params(&param_vars);

        let mut layout = Vec::new();
        let mut buffers = pure::BuffersExpected::default();
        let mut samplers = Vec::new();

        if is_vertex {
            // `BuildInputLayout` (`:105-148`) runs for vertex shaders only.
            let structs = parse_structs(&parser.structs);
            let mut main_params: Option<Vec<pure::ParsedVar>> = None;
            if !parser.funcs.array.is_null() && parser.funcs.num != 0 {
                for func in std::slice::from_raw_parts(
                    parser.funcs.array.cast::<ffi::shader_func>(),
                    parser.funcs.num,
                ) {
                    if bytes_of_owned(func.name) == b"main" {
                        main_params = Some(parse_vars(&func.params));
                        break;
                    }
                }
            }
            layout = pure::build_input_layout(main_params.as_deref(), &structs)?;
            buffers = pure::get_buffers_expected(&layout);
        } else {
            // `BuildSamplers` (`:185-197`) runs for pixel shaders only.
            samplers = parse_samplers(&parser.samplers);
        }

        Ok(Processed {
            output,
            param_inits,
            layout,
            buffers,
            samplers,
        })
    }
}

/// A pixel shader's sampler state created by `BuildSamplers`.
struct ShaderSampler {
    state: Box<SamplerState>,
}

/// The heap object behind a `gs_shader_t` handle: C's
/// `gs_vertex_shader` / `gs_pixel_shader` (`d3d11-shader.cpp.hpp:56-109`,
/// `d3d11-subsystem.hpp:750-800`).
pub(crate) struct Shader {
    device: *mut gs_device_t,
    shader_type: pure::gs_shader_type,
    com_shader: *mut c_void,
    input_layout: *mut c_void,
    constants: *mut c_void,
    constant_size: usize,
    params: Box<[pure::ParamValue]>,
    const_pack: pure::ShaderConstantPack,
    tex_param_indices: Vec<usize>,
    samplers: Vec<ShaderSampler>,
    view_proj: Option<usize>,
    world: Option<usize>,
    has_normals: bool,
    has_colors: bool,
    has_tangents: bool,
    n_tex_units: u32,
    num_buffers_expected: u32,
    /// Compiled bytecode retained for `Rebuild` (`d3d11-rebuild.cpp.hpp:230-260`).
    shader_bytes: Vec<u8>,
    /// Parsed input layout retained for `Rebuild`.
    layout: Vec<pure::InputElement>,
}

impl Shader {
    /// C's shader destructor: release the shader, layout and constant
    /// buffer and NULL the slots so `release` is idempotent.
    pub(crate) fn release(&mut self) {
        for slot in [
            &mut self.com_shader,
            &mut self.input_layout,
            &mut self.constants,
        ] {
            if !(*slot).is_null() {
                // SAFETY: the field owns one COM reference.
                unsafe { dxgi::release(*slot) };
                *slot = ptr::null_mut();
            }
        }
    }

    /// C's `gs_shader::Rebuild` (`d3d11-rebuild.cpp.hpp:229-260`):
    /// release the old COM objects, recreate the shader, layout, constant
    /// buffer and samplers on the rebuilt device, then invalidate and
    /// re-upload the default constants.
    ///
    /// # Safety
    /// `d3d_device` is the live `ID3D11Device` from the rebuilt device.
    pub(crate) unsafe fn rebuild(&mut self, d3d_device: *mut c_void) -> Result<(), HRError> {
        self.release();
        let is_vertex = self.shader_type == pure::GS_SHADER_VERTEX;
        // SAFETY: `d3d_device` is the live device from the rebuild and the
        // retained bytecode and layout are unchanged since creation.
        unsafe {
            self.com_shader = create_com_shader(d3d_device, is_vertex, &self.shader_bytes)?;
            if is_vertex && !self.layout.is_empty() {
                self.input_layout = create_layout(d3d_device, &self.layout, &self.shader_bytes)?;
            }
            if self.constant_size != 0 {
                let Some(byte_width) = pure::constant_buffer_byte_width(self.constant_size) else {
                    return Err(HRError::new(
                        pure::ERR_FAILED_CREATE_CONSTANT_BUFFER,
                        E_INVALIDARG,
                    ));
                };
                let desc = vertexbuffer::BufferDesc {
                    byte_width,
                    usage: 2,
                    bind_flags: 0x4,
                    cpu_access_flags: 0x0001_0000,
                    misc_flags: 0,
                    structure_byte_stride: 0,
                };
                let mut constants = ptr::null_mut();
                let hr = create_buffer(d3d_device, &desc, ptr::null(), &mut constants);
                if hr < 0 || constants.is_null() {
                    if !constants.is_null() {
                        dxgi::release(constants);
                    }
                    return Err(HRError::new(pure::ERR_FAILED_CREATE_CONSTANT_BUFFER, hr));
                }
                self.constants = constants;
            }
            for sampler in &mut self.samplers {
                sampler.state.rebuild(d3d_device)?;
            }
        }
        self.const_pack.invalidate();
        for param in self.params.iter_mut() {
            param.next_sampler = 0;
            param.cur_value.clear();
            pure::set_default(param, &mut self.const_pack);
        }
        Ok(())
    }
}

impl Drop for Shader {
    fn drop(&mut self) {
        self.release();
    }
}

/// The heap object behind a `gs_indexbuffer_t` handle: C's `gs_index_buffer`
/// (`d3d11-indexbuffer.cpp.hpp`, `d3d11-subsystem.hpp:326-340`).
struct IndexBuffer {
    device: *mut gs_device_t,
    index_buffer: *mut c_void,
    dynamic: bool,
    index_type: gs_index_type,
    index_size: usize,
    num: usize,
    byte_width: u32,
    indices: *mut c_void,
    /// Retained `D3D11_BUFFER_DESC` for `Rebuild`.
    buffer_desc: vertexbuffer::BufferDesc,
    /// Retained `D3D11_SUBRESOURCE_DATA` pointing at `indices`.
    initial: vertexbuffer::SubresourceData,
}

impl IndexBuffer {
    /// C's `gs_index_buffer::Release`: release the COM buffer and NULL it.
    fn release(&mut self) {
        if !self.index_buffer.is_null() {
            // SAFETY: the field owns one COM reference.
            unsafe { dxgi::release(self.index_buffer) };
            self.index_buffer = ptr::null_mut();
        }
    }

    /// C's `gs_index_buffer::Rebuild` (`d3d11-rebuild.cpp.hpp:195-204`):
    /// recreate the index buffer from the retained descriptor and data.
    ///
    /// # Safety
    /// `d3d_device` is the live `ID3D11Device` from the rebuilt device.
    pub(crate) unsafe fn rebuild(&mut self, d3d_device: *mut c_void) -> Result<(), HRError> {
        let mut index_buffer = ptr::null_mut();
        // SAFETY: the retained descriptor and initial data are live and
        // `index_buffer` is a valid out pointer.
        let hr = unsafe {
            create_buffer(
                d3d_device,
                &self.buffer_desc,
                &self.initial,
                &mut index_buffer,
            )
        };
        if hr < 0 || index_buffer.is_null() {
            if !index_buffer.is_null() {
                // SAFETY: the call created the reference it returned.
                unsafe { dxgi::release(index_buffer) };
            }
            return Err(HRError::new(pure::ERR_CREATE_BUFFER, hr));
        }
        self.index_buffer = index_buffer;
        Ok(())
    }
}

impl Drop for IndexBuffer {
    fn drop(&mut self) {
        // SAFETY: the COM buffer owns one reference and `indices` is the
        // bmalloc'd array transferred from the caller of
        // `device_indexbuffer_create`.
        unsafe {
            self.release();
            if !self.indices.is_null()
                && let Some(bfree) = vertexbuffer::bfree_fn()
            {
                bfree(self.indices);
            }
        }
    }
}

/// What a shader constructor can fail with: `HRError`, `ShaderError`
/// (the compiler's `ID3DBlob` of diagnostics, whose reference is handed to
/// the caller) or a plain `const char *`.
pub(crate) enum CreateError {
    Hr(HRError),
    Shader { errors: *mut c_void },
    Const(&'static CStr),
}

/// What `device_draw`'s setup can throw: a `const char *` message or an
/// `HRError` from a state-cache COM call.
enum DrawError {
    Str(&'static CStr),
    Hr(HRError),
}

/// `D3D11_MAPPED_SUBRESOURCE` (d3d11.h).
#[repr(C)]
struct MappedSubresource {
    data: *mut c_void,
    row_pitch: u32,
    depth_pitch: u32,
}

const _: () =
    assert!(std::mem::size_of::<MappedSubresource>() == std::mem::size_of::<*mut c_void>() + 8);

/// `D3D11_INPUT_ELEMENT_DESC` (d3d11.h), with thin `SemanticName` pointer.
#[repr(C)]
struct InputElementDesc {
    semantic_name: *const c_char,
    semantic_index: u32,
    format: i32,
    input_slot: u32,
    aligned_byte_offset: u32,
    input_slot_class: i32,
    instance_data_step_rate: u32,
}

const _: () = {
    use std::mem::{offset_of, size_of};
    assert!(size_of::<InputElementDesc>() == size_of::<*const c_char>() + 24);
    assert!(offset_of!(InputElementDesc, semantic_index) == size_of::<*const c_char>());
    assert!(offset_of!(InputElementDesc, format) == size_of::<*const c_char>() + 4);
    assert!(offset_of!(InputElementDesc, input_slot) == size_of::<*const c_char>() + 8);
    assert!(offset_of!(InputElementDesc, aligned_byte_offset) == size_of::<*const c_char>() + 12);
    assert!(offset_of!(InputElementDesc, input_slot_class) == size_of::<*const c_char>() + 16);
    assert!(
        offset_of!(InputElementDesc, instance_data_step_rate) == size_of::<*const c_char>() + 20
    );
};

/// The `slot`-th vtable entry of a COM object, read as a function pointer.
unsafe fn com_method<T: Copy>(object: *mut c_void, slot: usize) -> T {
    // SAFETY: per the caller, `object` is a live COM interface whose vtable
    // has `slot` entries and `T` is that entry's `extern "system"` type.
    unsafe {
        let entry = dxgi::vtable_slot(object, slot);
        std::mem::transmute_copy::<*const c_void, T>(&entry)
    }
}

// `ID3D11Device` vtable slots (`d3d11.h`): IUnknown 0-2.
unsafe fn create_buffer(
    device: *mut c_void,
    desc: *const vertexbuffer::BufferDesc,
    initial: *const vertexbuffer::SubresourceData,
    out: *mut *mut c_void,
) -> i32 {
    // SAFETY: per the caller.
    unsafe {
        let f: unsafe extern "system" fn(
            *mut c_void,
            *const vertexbuffer::BufferDesc,
            *const vertexbuffer::SubresourceData,
            *mut *mut c_void,
        ) -> i32 = com_method(device, vertexbuffer::SLOT_CREATE_BUFFER);
        f(device, desc, initial, out)
    }
}

unsafe fn create_input_layout(
    device: *mut c_void,
    elements: *const InputElementDesc,
    count: u32,
    shader_bytes: *const c_void,
    shader_len: usize,
    out: *mut *mut c_void,
) -> i32 {
    // SAFETY: per the caller.
    unsafe {
        let f: unsafe extern "system" fn(
            *mut c_void,
            *const InputElementDesc,
            u32,
            *const c_void,
            usize,
            *mut *mut c_void,
        ) -> i32 = com_method(device, 11);
        f(device, elements, count, shader_bytes, shader_len, out)
    }
}

unsafe fn create_vertex_shader_object(
    device: *mut c_void,
    bytes: *const c_void,
    len: usize,
    out: *mut *mut c_void,
) -> i32 {
    // SAFETY: per the caller.
    unsafe {
        let f: unsafe extern "system" fn(
            *mut c_void,
            *const c_void,
            usize,
            *mut c_void,
            *mut *mut c_void,
        ) -> i32 = com_method(device, 12);
        f(device, bytes, len, ptr::null_mut(), out)
    }
}

unsafe fn create_pixel_shader_object(
    device: *mut c_void,
    bytes: *const c_void,
    len: usize,
    out: *mut *mut c_void,
) -> i32 {
    // SAFETY: per the caller.
    unsafe {
        let f: unsafe extern "system" fn(
            *mut c_void,
            *const c_void,
            usize,
            *mut c_void,
            *mut *mut c_void,
        ) -> i32 = com_method(device, 15);
        f(device, bytes, len, ptr::null_mut(), out)
    }
}

unsafe fn create_depth_stencil_state_object(
    device: *mut c_void,
    desc: *const tp::D3d11DepthStencilDesc,
    out: *mut *mut c_void,
) -> i32 {
    // SAFETY: per the caller.
    unsafe {
        let f: unsafe extern "system" fn(
            *mut c_void,
            *const tp::D3d11DepthStencilDesc,
            *mut *mut c_void,
        ) -> i32 = com_method(device, 21);
        f(device, desc, out)
    }
}

unsafe fn create_rasterizer_state_object(
    device: *mut c_void,
    desc: *const tp::D3d11RasterizerDesc,
    out: *mut *mut c_void,
) -> i32 {
    // SAFETY: per the caller.
    unsafe {
        let f: unsafe extern "system" fn(
            *mut c_void,
            *const tp::D3d11RasterizerDesc,
            *mut *mut c_void,
        ) -> i32 = com_method(device, 22);
        f(device, desc, out)
    }
}

unsafe fn create_blend_state_object(
    device: *mut c_void,
    desc: *const tp::D3d11BlendDesc,
    out: *mut *mut c_void,
) -> i32 {
    // SAFETY: per the caller.
    unsafe {
        let f: unsafe extern "system" fn(
            *mut c_void,
            *const tp::D3d11BlendDesc,
            *mut *mut c_void,
        ) -> i32 = com_method(device, 20);
        f(device, desc, out)
    }
}

// `ID3D11DeviceContext` vtable slots (`d3d11.h`).
unsafe fn vs_set_shader(context: *mut c_void, shader: *mut c_void) {
    // SAFETY: per the caller.
    unsafe {
        let f: unsafe extern "system" fn(*mut c_void, *mut c_void, *const *mut c_void, u32) =
            com_method(context, 11);
        f(context, shader, ptr::null(), 0);
    }
}

unsafe fn ps_set_shader(context: *mut c_void, shader: *mut c_void) {
    // SAFETY: per the caller.
    unsafe {
        let f: unsafe extern "system" fn(*mut c_void, *mut c_void, *const *mut c_void, u32) =
            com_method(context, 9);
        f(context, shader, ptr::null(), 0);
    }
}

unsafe fn vs_set_constant_buffers(
    context: *mut c_void,
    start_slot: u32,
    num_buffers: u32,
    buffers: *const *mut c_void,
) {
    // SAFETY: per the caller.
    unsafe {
        let f: unsafe extern "system" fn(*mut c_void, u32, u32, *const *mut c_void) =
            com_method(context, 7);
        f(context, start_slot, num_buffers, buffers);
    }
}

unsafe fn ps_set_constant_buffers(
    context: *mut c_void,
    start_slot: u32,
    num_buffers: u32,
    buffers: *const *mut c_void,
) {
    // SAFETY: per the caller.
    unsafe {
        let f: unsafe extern "system" fn(*mut c_void, u32, u32, *const *mut c_void) =
            com_method(context, 16);
        f(context, start_slot, num_buffers, buffers);
    }
}

unsafe fn ia_set_input_layout(context: *mut c_void, layout: *mut c_void) {
    // SAFETY: per the caller.
    unsafe {
        let f: unsafe extern "system" fn(*mut c_void, *mut c_void) = com_method(context, 17);
        f(context, layout);
    }
}

pub(crate) unsafe fn ia_set_vertex_buffers(
    context: *mut c_void,
    start_slot: u32,
    num_buffers: u32,
    buffers: *const *mut c_void,
    strides: *const u32,
    offsets: *const u32,
) {
    // SAFETY: per the caller.
    unsafe {
        let f: unsafe extern "system" fn(
            *mut c_void,
            u32,
            u32,
            *const *mut c_void,
            *const u32,
            *const u32,
        ) = com_method(context, 18);
        f(context, start_slot, num_buffers, buffers, strides, offsets);
    }
}

unsafe fn ia_set_index_buffer(context: *mut c_void, buffer: *mut c_void, format: i32, offset: u32) {
    // SAFETY: per the caller.
    unsafe {
        let f: unsafe extern "system" fn(*mut c_void, *mut c_void, i32, u32) =
            com_method(context, 19);
        f(context, buffer, format, offset);
    }
}

pub(crate) unsafe fn ia_set_primitive_topology(context: *mut c_void, topology: i32) {
    // SAFETY: per the caller.
    unsafe {
        let f: unsafe extern "system" fn(*mut c_void, i32) = com_method(context, 24);
        f(context, topology);
    }
}

unsafe fn om_set_blend_state(
    context: *mut c_void,
    state: *mut c_void,
    blend_factor: *const f32,
    sample_mask: u32,
) {
    // SAFETY: per the caller.
    unsafe {
        let f: unsafe extern "system" fn(*mut c_void, *mut c_void, *const f32, u32) =
            com_method(context, 35);
        f(context, state, blend_factor, sample_mask);
    }
}

unsafe fn om_set_depth_stencil_state(context: *mut c_void, state: *mut c_void, stencil_ref: u32) {
    // SAFETY: per the caller.
    unsafe {
        let f: unsafe extern "system" fn(*mut c_void, *mut c_void, u32) = com_method(context, 36);
        f(context, state, stencil_ref);
    }
}

unsafe fn rs_set_state(context: *mut c_void, state: *mut c_void) {
    // SAFETY: per the caller.
    unsafe {
        let f: unsafe extern "system" fn(*mut c_void, *mut c_void) = com_method(context, 43);
        f(context, state);
    }
}

unsafe fn map_resource(
    context: *mut c_void,
    resource: *mut c_void,
    subresource: u32,
    map_type: u32,
    flags: u32,
    mapped: *mut MappedSubresource,
) -> i32 {
    // SAFETY: per the caller.
    unsafe {
        let f: unsafe extern "system" fn(
            *mut c_void,
            *mut c_void,
            u32,
            u32,
            u32,
            *mut MappedSubresource,
        ) -> i32 = com_method(context, 14);
        f(context, resource, subresource, map_type, flags, mapped)
    }
}

unsafe fn unmap_resource(context: *mut c_void, resource: *mut c_void, subresource: u32) {
    // SAFETY: per the caller.
    unsafe {
        let f: unsafe extern "system" fn(*mut c_void, *mut c_void, u32) = com_method(context, 15);
        f(context, resource, subresource);
    }
}

unsafe fn draw_indexed(context: *mut c_void, index_count: u32, start_index: u32, base_vertex: i32) {
    // SAFETY: per the caller.
    unsafe {
        let f: unsafe extern "system" fn(*mut c_void, u32, u32, i32) = com_method(context, 12);
        f(context, index_count, start_index, base_vertex);
    }
}

pub(crate) unsafe fn draw(context: *mut c_void, vertex_count: u32, start_vertex: u32) {
    // SAFETY: per the caller.
    unsafe {
        let f: unsafe extern "system" fn(*mut c_void, u32, u32) = com_method(context, 13);
        f(context, vertex_count, start_vertex);
    }
}

/// `ID3D10Blob::GetBufferPointer` (vtable slot 3).
unsafe fn blob_pointer(blob: *mut c_void) -> *mut c_void {
    // SAFETY: per the caller, `blob` is a live `ID3D10Blob`.
    unsafe {
        let f: unsafe extern "system" fn(*mut c_void) -> *mut c_void = com_method(blob, 3);
        f(blob)
    }
}

/// `ID3D10Blob::GetBufferSize` (vtable slot 4).
unsafe fn blob_size(blob: *mut c_void) -> usize {
    // SAFETY: per the caller, `blob` is a live `ID3D10Blob`.
    unsafe {
        let f: unsafe extern "system" fn(*mut c_void) -> usize = com_method(blob, 4);
        f(blob)
    }
}

/// `removeCacheFile` (`d3d11-shader.cpp.hpp:22-36`): log the discard and
/// remove the file, ignoring removal failures.
fn remove_cache_file(path: &Path, reason: &'static CStr) {
    if let Some(blog) = dxgi::blog() {
        let display = path.to_string_lossy();
        if let Ok(display) = CString::new(display.as_bytes()) {
            // SAFETY: both `%s` arguments are NUL-terminated C strings and
            // the format is static.
            unsafe {
                blog(
                    LOG_WARNING,
                    pure::LOG_DISCARD_CACHE_FILE.as_ptr(),
                    display.as_ptr(),
                    reason.as_ptr(),
                );
            }
        }
    }
    let _ = std::fs::remove_file(path);
}

/// The cached shader blob at `path`, or `None` when Compile should compile
/// (missing, unreadable, truncated, corrupt or failed allocation).
fn read_cache_file(path: &Path) -> Option<Vec<u8>> {
    use std::io::Read;

    let mut file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(_) => return None,
    };
    let mut contents = Vec::new();
    if file.read_to_end(&mut contents).is_err() {
        remove_cache_file(path, pure::CACHE_READ_ERROR);
        return None;
    }
    let blob = match pure::check_cache_file(&contents) {
        Ok(blob) => blob,
        Err(reason) => {
            remove_cache_file(path, reason);
            return None;
        }
    };
    // The oracle reads the validated file bytes into a D3D blob's buffer;
    // here they are returned directly, and the allocation only keeps the
    // oracle's allocation-failure discard path.
    let mut blob_object = ptr::null_mut();
    // SAFETY: D3DCreateBlob allocates a COM blob of `blob.len()` bytes;
    // `blob_object` is a valid out parameter.
    let hr = unsafe { D3DCreateBlob(blob.len(), &mut blob_object) };
    if hr < 0 || blob_object.is_null() {
        if !blob_object.is_null() {
            // SAFETY: the out parameter owns one reference.
            unsafe { dxgi::release(blob_object) };
        }
        remove_cache_file(path, pure::CACHE_BLOB_ALLOC_FAILED);
        return None;
    }
    // SAFETY: `blob_object` owns one reference from `D3DCreateBlob`.
    unsafe { dxgi::release(blob_object) };
    Some(blob.to_vec())
}

/// Writes a freshly compiled shader to the cache (`d3d11-shader.cpp.hpp`):
/// a create/open failure is silent, while a write or flush failure discards
/// the file with `"write error"`.
fn write_cache_file(path: &Path, blob: &[u8]) {
    use std::io::Write;

    let contents = pure::cache_file_contents(blob);
    let Ok(mut file) = std::fs::File::create(path) else {
        return;
    };
    if file
        .write_all(&contents)
        .and_then(|()| file.flush())
        .is_err()
    {
        remove_cache_file(path, pure::CACHE_WRITE_ERROR);
    }
}

/// `os_get_program_data_path_ptr("obs-studio/shader-cache")` copied before
/// the bmalloc'd buffer is freed.
unsafe fn program_data_path() -> Option<Vec<u8>> {
    // SAFETY: the resolved libobs function returns a bmalloc'd C string.
    unsafe {
        let get_path = (*OS_GET_PROGRAM_DATA_PATH)?;
        let path = get_path(c"obs-studio/shader-cache".as_ptr());
        if path.is_null() {
            return None;
        }
        let bytes = CStr::from_ptr(path).to_bytes().to_vec();
        if let Some(bfree) = vertexbuffer::bfree_fn() {
            bfree(path.cast::<c_void>());
        }
        Some(bytes)
    }
}

/// `gs_shader::Compile` (`d3d11-shader.cpp.hpp:232-336`): reuse a valid
/// cached blob, else `D3DCompile` and write the cache. `ShaderError`'s blob
/// is returned to the caller for the `device_*shader_create` logging.
unsafe fn compile(
    shader: &[u8],
    file: *const c_char,
    target: &'static CStr,
) -> Result<Vec<u8>, CreateError> {
    // SAFETY: pointers are checked or handed to D3DCompile per its contract;
    // the shader slice is live for the call.
    unsafe {
        let hash = pure::fnv1a_hash(shader);
        let cache_path = program_data_path()
            .map(|data| pure::cache_path(&data, hash))
            .map(|bytes| std::path::PathBuf::from(String::from_utf8_lossy(&bytes).into_owned()));
        if let Some(path) = &cache_path
            && let Some(blob) = read_cache_file(path)
        {
            return Ok(blob);
        }

        let mut code = ptr::null_mut();
        let mut errors = ptr::null_mut();
        let hr = D3DCompile(
            shader.as_ptr().cast::<c_void>(),
            shader.len(),
            file,
            ptr::null(),
            ptr::null(),
            c"main".as_ptr(),
            target.as_ptr(),
            0x8000,
            0,
            &mut code,
            &mut errors,
        );
        if hr < 0 {
            // D3DCompile can still hand back a `code` blob on failure; C's
            // `ShaderBlob.Assign()` releases it on every path.
            if !code.is_null() {
                dxgi::release(code);
            }
            if !errors.is_null() {
                if blob_size(errors) != 0 {
                    return Err(CreateError::Shader { errors });
                }
                dxgi::release(errors);
            }
            return Err(CreateError::Hr(HRError::new(
                pure::ERR_FAILED_TO_COMPILE_SHADER,
                hr,
            )));
        }
        if !errors.is_null() {
            // Compilation succeeded with warnings; C releases the blob
            // without logging it.
            dxgi::release(errors);
        }
        if code.is_null() {
            return Err(CreateError::Hr(HRError::new(
                pure::ERR_FAILED_TO_COMPILE_SHADER,
                hr,
            )));
        }
        let len = blob_size(code);
        let mut out = vec![0u8; len];
        if len != 0 {
            let src = blob_pointer(code).cast::<u8>();
            if src.is_null() {
                dxgi::release(code);
                return Err(CreateError::Hr(HRError::new(
                    pure::ERR_FAILED_TO_COMPILE_SHADER,
                    hr,
                )));
            }
            ptr::copy_nonoverlapping(src, out.as_mut_ptr(), len);
        }
        dxgi::release(code);
        if let Some(path) = &cache_path {
            write_cache_file(path, &out);
        }
        Ok(out)
    }
}

fn find_param_index(params: &[pure::ParamValue], name: &[u8]) -> Option<usize> {
    params
        .iter()
        .position(|param| param.name.as_bytes() == name)
}

/// Parse the HLSL source, log parser warnings, and run
/// `ShaderProcessor::Process` (`d3d11-shader.cpp.hpp:69-109`,
/// `d3d11-shaderprocessor.cpp.hpp`).
unsafe fn parse_and_process(
    shader_string: *const c_char,
    file: *const c_char,
    is_vertex: bool,
) -> Result<Processed, CreateError> {
    // SAFETY: `shader_string` and `file` follow the export contract (NUL
    // strings or NULL file); the parser symbols are resolved from libobs.
    unsafe {
        let Some(shader_parse) = *SHADER_PARSE else {
            return Err(CreateError::Const(pure::ERR_FAILED_TO_PARSE_SHADER));
        };
        // SAFETY: the parser is initialized with zeroes as C's
        // `shader_parser_init` does; `shader_parse` fills it.
        let mut parser: ffi::shader_parser = std::mem::zeroed();
        let parsed = shader_parse(&mut parser, shader_string, file);

        if let Some(build_string) = *ERROR_DATA_BUILDSTRING {
            let error_string = build_string(&mut parser.cfp.error_list);
            if !error_string.is_null() {
                if let Some(blog) = dxgi::blog() {
                    blog(
                        LOG_WARNING,
                        pure::LOG_SHADER_PARSER_WARNINGS.as_ptr(),
                        error_string,
                    );
                }
                free_cstr(error_string);
            }
        }
        if !parsed {
            free_parser(&mut parser);
            return Err(CreateError::Const(pure::ERR_FAILED_TO_PARSE_SHADER));
        }

        let processed = match process_shader(&parser, is_vertex) {
            Ok(processed) => processed,
            Err(message) => {
                free_parser(&mut parser);
                return Err(CreateError::Const(message));
            }
        };
        free_parser(&mut parser);
        Ok(processed)
    }
}

/// The outputs of `BuildConstantBuffer`.
struct ConstantSetup {
    params: Box<[pure::ParamValue]>,
    const_pack: pure::ShaderConstantPack,
    tex_param_indices: Vec<usize>,
    constants: *mut c_void,
    constant_size: usize,
}

/// `BuildConstantBuffer` (`d3d11-shader.cpp.hpp:140-218`): constant layout,
/// `ParamValue` list, shader binding, and the default constant buffer. A
/// layout above the D3D11 64 KiB constant-buffer limit (or an overflowing
/// array size) is rejected with `ERR_FAILED_CREATE_CONSTANT_BUFFER` and
/// `E_INVALIDARG` before any buffer is created.
unsafe fn build_constant_buffer(
    d3d_device: *mut c_void,
    mut param_inits: Vec<pure::ParamInit>,
) -> Result<ConstantSetup, CreateError> {
    // SAFETY: `d3d_device` is a live ID3D11Device; the layout helpers only
    // touch the Rust-side parameter descriptions.
    unsafe {
        let constant_size = pure::build_constant_buffer_layout(&mut param_inits)
            .map_err(|message| CreateError::Hr(HRError::new(message, E_INVALIDARG)))?;
        let params: Vec<pure::ParamValue> = param_inits
            .iter()
            .map(pure::ParamValue::from_init)
            .collect();
        let mut const_pack = pure::ShaderConstantPack::default();
        const_pack.reserve(constant_size);
        let mut params = params.into_boxed_slice();
        pure::bind_params_to_shader(&mut params, &mut const_pack);
        let tex_param_indices = pure::texture_param_indices(&params);

        let mut constants = ptr::null_mut();
        if constant_size != 0 {
            let Some(byte_width) = pure::constant_buffer_byte_width(constant_size) else {
                return Err(CreateError::Hr(HRError::new(
                    pure::ERR_FAILED_CREATE_CONSTANT_BUFFER,
                    E_INVALIDARG,
                )));
            };
            let desc = vertexbuffer::BufferDesc {
                byte_width,
                usage: 2,
                bind_flags: 0x4,
                cpu_access_flags: 0x0001_0000,
                misc_flags: 0,
                structure_byte_stride: 0,
            };
            let hr = create_buffer(d3d_device, &desc, ptr::null(), &mut constants);
            if hr < 0 || constants.is_null() {
                if !constants.is_null() {
                    dxgi::release(constants);
                }
                return Err(CreateError::Hr(HRError::new(
                    pure::ERR_FAILED_CREATE_CONSTANT_BUFFER,
                    hr,
                )));
            }
        }
        Ok(ConstantSetup {
            params,
            const_pack,
            tex_param_indices,
            constants,
            constant_size,
        })
    }
}

/// `BuildSamplers` (`d3d11-shader.cpp.hpp:220-230`): one D3D sampler state
/// per parsed sampler.
unsafe fn build_samplers(
    device: *mut gs_device_t,
    infos: &[pure::SamplerInfo],
) -> Result<Vec<ShaderSampler>, HRError> {
    // SAFETY: `device` is a live gs_device handle.
    unsafe {
        let mut samplers = Vec::with_capacity(infos.len());
        for info in infos {
            let gs_info = tp::gs_sampler_info {
                filter: info.filter,
                address_u: info.address_u,
                address_v: info.address_v,
                address_w: info.address_w,
                max_anisotropy: info.max_anisotropy,
                border_color: info.border_color,
            };
            let state = SamplerState::create(device, &gs_info)?;
            samplers.push(ShaderSampler { state });
        }
        Ok(samplers)
    }
}

/// `BuildInputLayout` created from the processed vertex shader elements.
unsafe fn create_layout(
    d3d_device: *mut c_void,
    layout: &[pure::InputElement],
    bytes: &[u8],
) -> Result<*mut c_void, HRError> {
    // SAFETY: `d3d_device` is a live ID3D11Device; `layout` names are live
    // strings and `bytes` is the compiled vertex shader bytecode.
    unsafe {
        let elements: Vec<InputElementDesc> = layout
            .iter()
            .map(|element| InputElementDesc {
                semantic_name: element.semantic_name.as_ptr(),
                semantic_index: element.semantic_index,
                format: element.format,
                input_slot: element.input_slot,
                aligned_byte_offset: 0,
                input_slot_class: 0,
                instance_data_step_rate: 0,
            })
            .collect();
        let mut input_layout = ptr::null_mut();
        let hr = create_input_layout(
            d3d_device,
            elements.as_ptr(),
            elements.len() as u32,
            bytes.as_ptr().cast::<c_void>(),
            bytes.len(),
            &mut input_layout,
        );
        if hr < 0 || input_layout.is_null() {
            if !input_layout.is_null() {
                dxgi::release(input_layout);
            }
            return Err(HRError::new(pure::ERR_FAILED_CREATE_INPUT_LAYOUT, hr));
        }
        Ok(input_layout)
    }
}

/// `CreateVertexShader` / `CreatePixelShader` over the compiled bytecode.
unsafe fn create_com_shader(
    d3d_device: *mut c_void,
    is_vertex: bool,
    bytes: &[u8],
) -> Result<*mut c_void, HRError> {
    // SAFETY: `d3d_device` is a live ID3D11Device and `bytes` is compiled
    // shader bytecode.
    unsafe {
        let mut com_shader = ptr::null_mut();
        let hr = if is_vertex {
            create_vertex_shader_object(
                d3d_device,
                bytes.as_ptr().cast::<c_void>(),
                bytes.len(),
                &mut com_shader,
            )
        } else {
            create_pixel_shader_object(
                d3d_device,
                bytes.as_ptr().cast::<c_void>(),
                bytes.len(),
                &mut com_shader,
            )
        };
        if hr < 0 || com_shader.is_null() {
            if !com_shader.is_null() {
                dxgi::release(com_shader);
            }
            let message = if is_vertex {
                pure::ERR_FAILED_CREATE_VERTEX_SHADER
            } else {
                pure::ERR_FAILED_CREATE_PIXEL_SHADER
            };
            return Err(HRError::new(message, hr));
        }
        Ok(com_shader)
    }
}

/// The `gs_vertex_shader` / `gs_pixel_shader` constructors
/// (`d3d11-shader.cpp.hpp:56-109`), bringing the parser copy and the D3D
/// objects up in the oracle's order.
pub(crate) unsafe fn create_shader(
    device: *mut gs_device_t,
    shader_type: pure::gs_shader_type,
    shader_string: *const c_char,
    file: *const c_char,
) -> Result<Box<Shader>, CreateError> {
    // SAFETY: `device` is a live gs_device handle; `shader_string` and
    // `file` follow the export contract (NULL or C strings).
    unsafe {
        if device.is_null() {
            return Err(CreateError::Const(c"No device specified"));
        }
        if shader_string.is_null() {
            return Err(CreateError::Const(pure::ERR_NO_SHADER_STRING));
        }
        let is_vertex = shader_type == pure::GS_SHADER_VERTEX;
        let processed = parse_and_process(shader_string, file, is_vertex)?;

        let d3d_device = d3d11::state(device).device;
        if d3d_device.is_null() {
            return Err(CreateError::Const(c"No D3D11 device"));
        }

        let ConstantSetup {
            params,
            const_pack,
            tex_param_indices,
            constants,
            constant_size,
        } = build_constant_buffer(d3d_device, processed.param_inits)?;

        let samplers = match build_samplers(device, &processed.samplers) {
            Ok(samplers) => samplers,
            Err(error) => {
                if !constants.is_null() {
                    dxgi::release(constants);
                }
                return Err(CreateError::Hr(error));
            }
        };

        let target = if is_vertex { c"vs_4_0" } else { c"ps_4_0" };
        let bytes = match compile(&processed.output, file, target) {
            Ok(bytes) => bytes,
            Err(error) => {
                if !constants.is_null() {
                    dxgi::release(constants);
                }
                return Err(error);
            }
        };

        let com_shader = match create_com_shader(d3d_device, is_vertex, &bytes) {
            Ok(shader) => shader,
            Err(error) => {
                if !constants.is_null() {
                    dxgi::release(constants);
                }
                return Err(CreateError::Hr(error));
            }
        };

        let input_layout = if is_vertex && !processed.layout.is_empty() {
            match create_layout(d3d_device, &processed.layout, &bytes) {
                Ok(layout) => layout,
                Err(error) => {
                    dxgi::release(com_shader);
                    if !constants.is_null() {
                        dxgi::release(constants);
                    }
                    return Err(CreateError::Hr(error));
                }
            }
        } else {
            ptr::null_mut()
        };

        let num_buffers_expected = pure::num_buffers_expected(&processed.buffers);
        let mut shader = Box::new(Shader {
            device,
            shader_type,
            com_shader,
            input_layout,
            constants,
            constant_size,
            params,
            const_pack,
            tex_param_indices,
            samplers,
            view_proj: None,
            world: None,
            has_normals: processed.buffers.has_normals,
            has_colors: processed.buffers.has_colors,
            has_tangents: processed.buffers.has_tangents,
            n_tex_units: processed.buffers.n_tex_units,
            num_buffers_expected,
            shader_bytes: bytes,
            layout: processed.layout,
        });
        let shader_ptr: *mut Shader = &mut *shader;
        for param in shader.params.iter_mut() {
            param.shader = shader_ptr as usize;
        }
        shader.view_proj = find_param_index(&shader.params, b"ViewProj");
        shader.world = find_param_index(&shader.params, b"World");
        Ok(shader)
    }
}

/// `gs_shader::UpdateTextureParam` (`d3d11-shader.cpp.hpp:338-357`): only a
/// 16-byte `gs_shader_texture` value loads the texture (and next sampler).
unsafe fn update_texture_param(shader: &mut Shader, index: usize) {
    // SAFETY: `shader` is alive and its device handle is a live device.
    unsafe {
        let device = shader.device;
        let Some(param) = shader.params.get_mut(index) else {
            return;
        };
        let Some(decoded) = pure::decode_texture_param(&param.cur_value) else {
            return;
        };
        let texture = decoded.tex as *mut gs_texture_t;
        let unit = param.texture_id as c_int;
        if decoded.srgb {
            textures::device_load_texture_srgb(device, texture, unit);
        } else {
            textures::device_load_texture(device, texture, unit);
        }

        if param.next_sampler != 0 {
            let sampler = textures::sampler_state_ptr(param.next_sampler as *mut gs_samplerstate_t);
            let unit_slot = param.texture_id;
            let set_immediate = d3d11::state(device)
                .core
                .pipeline_state
                .set_sampler_immediate(unit_slot as usize, sampler);
            if set_immediate {
                let context = d3d11::state(device).context;
                if !context.is_null() {
                    let state_ptr: *const c_void = sampler;
                    textures::ps_set_samplers(context, unit_slot, 1, &state_ptr);
                }
            }
            param.next_sampler = 0;
        }
    }
}

/// `gs_shader::UploadParams` (`d3d11-shader.cpp.hpp:374-413`). The plan
/// clones the pack for the full path, so its `data` is installed in
/// `const_pack` before `MarkUploaded`.
unsafe fn upload_params(shader: &mut Shader) -> Result<(), DrawError> {
    // SAFETY: `shader` is a live shader created by `create_shader`.
    unsafe {
        let plan = match pure::upload_plan(
            &shader.params,
            &shader.tex_param_indices,
            shader.constant_size,
            &shader.const_pack,
        ) {
            Ok(plan) => plan,
            Err(message) => return Err(DrawError::Str(message)),
        };

        for index in plan.texture_indices {
            update_texture_param(shader, index);
        }
        if !plan.full {
            return Ok(());
        }

        shader.const_pack.data = plan.data;
        if plan.needs_upload {
            let device = shader.device;
            let context = d3d11::state(device).context;
            if context.is_null() {
                return Err(DrawError::Hr(HRError::new(
                    pure::ERR_COULD_NOT_LOCK_CONSTANT_BUFFER,
                    -1,
                )));
            }
            let mut mapped = MappedSubresource {
                data: ptr::null_mut(),
                row_pitch: 0,
                depth_pitch: 0,
            };
            let hr = map_resource(
                context,
                shader.constants,
                0,
                vertexbuffer::D3D11_MAP_WRITE_DISCARD,
                0,
                &mut mapped,
            );
            if hr < 0 || mapped.data.is_null() {
                return Err(DrawError::Hr(HRError::new(
                    pure::ERR_COULD_NOT_LOCK_CONSTANT_BUFFER,
                    hr,
                )));
            }
            if !shader.const_pack.data.is_empty() {
                ptr::copy_nonoverlapping(
                    shader.const_pack.data.as_ptr(),
                    mapped.data.cast::<u8>(),
                    shader.const_pack.data.len(),
                );
            }
            unmap_resource(context, shader.constants, 0);
        }
        shader.const_pack.mark_uploaded();
        for param in shader.params.iter_mut() {
            if param.param_type != pure::param::TEXTURE {
                param.changed = false;
            }
        }
        Ok(())
    }
}

/// `ShaderError` reporting in `device_vertexshader_create` /
/// `device_pixelshader_create` (`d3d11-subsystem.cpp.hpp:1812-1866`).
unsafe fn report_shader_error(
    errors: *mut c_void,
    file: *const c_char,
    error_string: *mut *mut c_char,
    format: &'static CStr,
) {
    // SAFETY: `errors` is the `ID3DBlob` returned by D3DCompile; `file` is
    // NULL or the caller's C string; `error_string` is NULL or writable.
    unsafe {
        let buf = blob_pointer(errors).cast::<c_char>();
        let buf_ptr = if buf.is_null() {
            c"(null)".as_ptr()
        } else {
            buf
        };
        if !error_string.is_null() {
            *error_string = bstrdup(buf_ptr);
        }
        if let Some(blog) = dxgi::blog() {
            let file_ptr = if file.is_null() {
                c"(null)".as_ptr()
            } else {
                file
            };
            blog(LOG_ERROR, format.as_ptr(), file_ptr, buf_ptr);
        }
        dxgi::release(errors);
    }
}

fn log_const_error(format: &'static CStr, message: &'static CStr) {
    if let Some(blog) = dxgi::blog() {
        // SAFETY: static format string with one `%s` C string.
        unsafe { blog(LOG_ERROR, format.as_ptr(), message.as_ptr()) };
    }
}

/// `device_vertexshader_create` (`d3d11-subsystem.cpp.hpp:1812-1835`).
pub(crate) unsafe fn device_vertexshader_create(
    device: *mut gs_device_t,
    shader_string: *const c_char,
    file: *const c_char,
    error_string: *mut *mut c_char,
) -> *mut gs_shader_t {
    // SAFETY: per the export's contract.
    unsafe {
        match create_shader(device, pure::GS_SHADER_VERTEX, shader_string, file) {
            Ok(shader) => {
                let token = Box::into_raw(shader).cast::<gs_shader_t>();
                // SAFETY: `device` is non-NULL (create_shader rejected NULL)
                // and `token` is the newly created shader.
                d3d11::state(device).objects.register(
                    super::rebuild_pure::ObjKind::VertexShader,
                    token.cast::<c_void>(),
                );
                token
            }
            Err(CreateError::Hr(error)) => {
                swapchain::log_catch_error(pure::LOG_DEVICE_VERTEXSHADER_CREATE_HR, &error, device);
                ptr::null_mut()
            }
            Err(CreateError::Shader { errors }) => {
                report_shader_error(
                    errors,
                    file,
                    error_string,
                    pure::LOG_VERTEXSHADER_COMPILE_DETAILS,
                );
                ptr::null_mut()
            }
            Err(CreateError::Const(message)) => {
                log_const_error(pure::LOG_DEVICE_VERTEXSHADER_CREATE_CONST, message);
                ptr::null_mut()
            }
        }
    }
}

/// `device_pixelshader_create` (`d3d11-subsystem.cpp.hpp:1840-1866`).
pub(crate) unsafe fn device_pixelshader_create(
    device: *mut gs_device_t,
    shader_string: *const c_char,
    file: *const c_char,
    error_string: *mut *mut c_char,
) -> *mut gs_shader_t {
    // SAFETY: per the export's contract.
    unsafe {
        match create_shader(device, pure::GS_SHADER_PIXEL, shader_string, file) {
            Ok(shader) => {
                let token = Box::into_raw(shader).cast::<gs_shader_t>();
                // SAFETY: `device` is non-NULL (create_shader rejected NULL)
                // and `token` is the newly created shader.
                d3d11::state(device).objects.register(
                    super::rebuild_pure::ObjKind::PixelShader,
                    token.cast::<c_void>(),
                );
                token
            }
            Err(CreateError::Hr(error)) => {
                swapchain::log_catch_error(pure::LOG_DEVICE_PIXELSHADER_CREATE_HR, &error, device);
                ptr::null_mut()
            }
            Err(CreateError::Shader { errors }) => {
                report_shader_error(
                    errors,
                    file,
                    error_string,
                    pure::LOG_PIXELSHADER_COMPILE_DETAILS,
                );
                ptr::null_mut()
            }
            Err(CreateError::Const(message)) => {
                log_const_error(pure::LOG_DEVICE_PIXELSHADER_CREATE_CONST, message);
                ptr::null_mut()
            }
        }
    }
}

/// `device_load_vertexshader` (`d3d11-subsystem.cpp.hpp:2065-2082`): record
/// the desired vertex shader; `device_draw` flushes it.
pub(crate) unsafe fn device_load_vertexshader(
    device: *mut gs_device_t,
    vertshader: *mut gs_shader_t,
) {
    // SAFETY: per the export's contract.
    unsafe {
        if device.is_null() {
            return;
        }
        let state = d3d11::state(device);
        if state.cur_vertex_shader == vertshader {
            return;
        }
        if !vertshader.is_null()
            && (*vertshader.cast::<Shader>()).shader_type != pure::GS_SHADER_VERTEX
        {
            log_plain(LOG_ERROR, pure::LOG_SPECIFIED_NOT_VERTEX_SHADER);
            return;
        }
        state.cur_vertex_shader = vertshader;
        state
            .core
            .pipeline_state
            .set_vertex_shader(vertshader.cast());
    }
}

/// `device_load_pixelshader` (`d3d11-subsystem.cpp.hpp`): record the desired
/// pixel shader, restore its default samplers and clear stale `cur_samplers`
/// entries whose state differs from the default, even when the shader is
/// already current because an immediate sampler override replaced them.
pub(crate) unsafe fn device_load_pixelshader(
    device: *mut gs_device_t,
    pixelshader: *mut gs_shader_t,
) {
    // SAFETY: per the export's contract.
    unsafe {
        if device.is_null() {
            return;
        }
        let state = d3d11::state(device);
        if !pixelshader.is_null() {
            let shader = &*pixelshader.cast::<Shader>();
            if shader.shader_type != pure::GS_SHADER_PIXEL {
                log_plain(LOG_ERROR, pure::LOG_SPECIFIED_NOT_PIXEL_SHADER);
                return;
            }
            let mut desired = [ptr::null::<c_void>(); 8];
            for (slot, sampler) in shader.samplers.iter().enumerate().take(8) {
                desired[slot] = sampler.state.d3d_state();
            }
            let mut defaults = [ptr::null::<c_void>(); 8];
            for slot in 0..8 {
                defaults[slot] = desired[slot];
                if !state.cur_samplers[slot].is_null()
                    && !std::ptr::eq(
                        textures::sampler_state_ptr(state.cur_samplers[slot]).cast_const(),
                        desired[slot],
                    )
                {
                    state.cur_samplers[slot] = ptr::null_mut();
                }
            }
            state.cur_pixel_shader = pixelshader;
            state
                .core
                .pipeline_state
                .set_pixel_shader(pixelshader.cast::<c_void>(), Some(&defaults));
        } else {
            if state.cur_pixel_shader.is_null() {
                return;
            }
            state.cur_pixel_shader = ptr::null_mut();
            state
                .core
                .pipeline_state
                .set_pixel_shader(ptr::null(), None);
        }
    }
}

/// `device_get_vertex_shader` (`d3d11-subsystem.cpp.hpp:2133-2136`).
pub(crate) unsafe fn device_get_vertex_shader(device: *const gs_device_t) -> *mut gs_shader_t {
    // SAFETY: per the export's contract.
    unsafe {
        if device.is_null() {
            return ptr::null_mut();
        }
        (*device.cast::<DeviceState>()).cur_vertex_shader
    }
}

/// `device_get_pixel_shader` (`d3d11-subsystem.cpp.hpp:2138-2141`).
pub(crate) unsafe fn device_get_pixel_shader(device: *const gs_device_t) -> *mut gs_shader_t {
    // SAFETY: per the export's contract.
    unsafe {
        if device.is_null() {
            return ptr::null_mut();
        }
        (*device.cast::<DeviceState>()).cur_pixel_shader
    }
}

/// `gs_shader_destroy` (`d3d11-shader.cpp.hpp:415-461`): unbind through the
/// deferred pipeline state when the shader is still bound or desired, clear
/// matching cached sampler slots, then release the heap object.
pub(crate) unsafe fn gs_shader_destroy(shader: *mut gs_shader_t) {
    // SAFETY: per the export's contract.
    unsafe {
        if shader.is_null() {
            return;
        }
        let shader_ref = &mut *shader.cast::<Shader>();
        let device = shader_ref.device;
        if !device.is_null() {
            let state = d3d11::state(device);
            if shader_ref.shader_type == pure::GS_SHADER_VERTEX {
                if state.cur_vertex_shader == shader {
                    state.cur_vertex_shader = ptr::null_mut();
                }
                if state.last_vertex_shader == shader {
                    state.last_vertex_shader = ptr::null_mut();
                }
                if state
                    .core
                    .pipeline_state
                    .invalidate_vertex_shader(shader.cast())
                {
                    let context = state.context;
                    if !context.is_null() {
                        vs_set_shader(context, ptr::null_mut());
                        ia_set_input_layout(context, ptr::null_mut());
                        let null_buffer: *mut c_void = ptr::null_mut();
                        vs_set_constant_buffers(context, 0, 1, &null_buffer);
                    }
                }
            } else {
                if state.cur_pixel_shader == shader {
                    state.cur_pixel_shader = ptr::null_mut();
                }
                if state
                    .core
                    .pipeline_state
                    .invalidate_pixel_shader(shader.cast())
                {
                    let context = state.context;
                    if !context.is_null() {
                        ps_set_shader(context, ptr::null_mut());
                        let null_buffer: *mut c_void = ptr::null_mut();
                        ps_set_constant_buffers(context, 0, 1, &null_buffer);
                    }
                }
                for sampler in &shader_ref.samplers {
                    let sampler_state = sampler.state.d3d_state();
                    for slot in state.cur_samplers.iter_mut() {
                        if !slot.is_null() && textures::sampler_state_ptr(*slot) == sampler_state {
                            *slot = ptr::null_mut();
                        }
                    }
                    let mask = state.core.pipeline_state.invalidate_sampler(sampler_state);
                    if mask != 0 {
                        textures::unbind_sampler_slots(state, mask);
                    }
                }
            }
            state.objects.unregister(shader.cast::<c_void>());
        }
        drop(Box::from_raw(shader.cast::<Shader>()));
    }
}

// --- Cached render states (`d3d11-subsystem.cpp.hpp:692-881`) --------------

unsafe fn add_zstencil_state(state: &mut DeviceState) -> Result<*mut c_void, HRError> {
    // SAFETY: `state.device` is a live ID3D11Device.
    unsafe {
        let desc = tp::depth_stencil_desc(&state.zstencil_state);
        let mut ptr = ptr::null_mut();
        let hr = create_depth_stencil_state_object(state.device, &desc, &mut ptr);
        if hr < 0 || ptr.is_null() {
            if !ptr.is_null() {
                dxgi::release(ptr);
            }
            return Err(HRError::new(pure::ERR_CREATE_DEPTH_STENCIL_STATE, hr));
        }
        state.zstencil_states.push((state.zstencil_state, ptr));
        Ok(ptr)
    }
}

pub(crate) unsafe fn update_zstencil_state(state: &mut DeviceState) -> Result<(), HRError> {
    // SAFETY: `state.context` is a live ID3D11DeviceContext when non-NULL.
    unsafe {
        if !state.zstencil_state_changed {
            return Ok(());
        }
        let target = state.zstencil_state;
        let existing = state
            .zstencil_states
            .iter()
            .find(|(cached, _)| *cached == target)
            .map(|(_, ptr)| *ptr);
        let ptr = match existing {
            Some(ptr) => ptr,
            None => add_zstencil_state(state)?,
        };
        if state.cur_depth_stencil_state != ptr {
            let context = state.context;
            if !context.is_null() {
                om_set_depth_stencil_state(context, ptr, 0);
            }
            state.cur_depth_stencil_state = ptr;
        }
        state.zstencil_state_changed = false;
        Ok(())
    }
}

unsafe fn add_raster_state(state: &mut DeviceState) -> Result<*mut c_void, HRError> {
    // SAFETY: `state.device` is a live ID3D11Device.
    unsafe {
        let desc = tp::rasterizer_desc(&state.raster_state);
        let mut ptr = ptr::null_mut();
        let hr = create_rasterizer_state_object(state.device, &desc, &mut ptr);
        if hr < 0 || ptr.is_null() {
            if !ptr.is_null() {
                dxgi::release(ptr);
            }
            return Err(HRError::new(pure::ERR_CREATE_RASTER_STATE, hr));
        }
        state.raster_states.push((state.raster_state, ptr));
        Ok(ptr)
    }
}

pub(crate) unsafe fn update_raster_state(state: &mut DeviceState) -> Result<(), HRError> {
    // SAFETY: `state.context` is a live ID3D11DeviceContext when non-NULL.
    unsafe {
        if !state.raster_state_changed {
            return Ok(());
        }
        let target = state.raster_state;
        let existing = state
            .raster_states
            .iter()
            .find(|(cached, _)| *cached == target)
            .map(|(_, ptr)| *ptr);
        let ptr = match existing {
            Some(ptr) => ptr,
            None => add_raster_state(state)?,
        };
        if state.cur_raster_state != ptr {
            let context = state.context;
            if !context.is_null() {
                rs_set_state(context, ptr);
            }
            state.cur_raster_state = ptr;
        }
        state.raster_state_changed = false;
        Ok(())
    }
}

unsafe fn add_blend_state(state: &mut DeviceState) -> Result<*mut c_void, HRError> {
    // SAFETY: `state.device` is a live ID3D11Device.
    unsafe {
        let blend = state.blend_state;
        let desc = tp::blend_desc(
            blend.blend_enabled,
            blend.src_factor_c,
            blend.dest_factor_c,
            blend.src_factor_a,
            blend.dest_factor_a,
            blend.op,
            blend.red_enabled,
            blend.green_enabled,
            blend.blue_enabled,
            blend.alpha_enabled,
        );
        let mut ptr = ptr::null_mut();
        let hr = create_blend_state_object(state.device, &desc, &mut ptr);
        if hr < 0 || ptr.is_null() {
            if !ptr.is_null() {
                dxgi::release(ptr);
            }
            return Err(HRError::new(pure::ERR_CREATE_BLEND_STATE, hr));
        }
        state.blend_states.push((state.blend_state, ptr));
        Ok(ptr)
    }
}

pub(crate) unsafe fn update_blend_state(state: &mut DeviceState) -> Result<(), HRError> {
    // SAFETY: `state.context` is a live ID3D11DeviceContext when non-NULL.
    unsafe {
        if !state.blend_state_changed {
            return Ok(());
        }
        let target = state.blend_state;
        let existing = state
            .blend_states
            .iter()
            .find(|(cached, _)| *cached == target)
            .map(|(_, ptr)| *ptr);
        let ptr = match existing {
            Some(ptr) => ptr,
            None => add_blend_state(state)?,
        };
        if state.cur_blend_state != ptr {
            let context = state.context;
            if !context.is_null() {
                let factor = [1.0f32; 4];
                om_set_blend_state(context, ptr, factor.as_ptr(), 0xFFFF_FFFF);
            }
            state.cur_blend_state = ptr;
        }
        state.blend_state_changed = false;
        Ok(())
    }
}

/// C's `RebuildDevice` cached-state release (`d3d11-rebuild.cpp.hpp:483-491`):
/// release the three cached state lists' COM pointers and NULL them while
/// keeping their keys.
pub(crate) fn release_cached_states(state: &mut DeviceState) {
    for ptr in state
        .zstencil_states
        .iter_mut()
        .map(|(_, ptr)| ptr)
        .chain(state.raster_states.iter_mut().map(|(_, ptr)| ptr))
        .chain(state.blend_states.iter_mut().map(|(_, ptr)| ptr))
    {
        if !ptr.is_null() {
            // SAFETY: each cache entry owns one COM reference.
            unsafe { dxgi::release(*ptr) };
            *ptr = ptr::null_mut();
        }
    }
}

/// C's `RebuildDevice` cached-state recreation (`d3d11-rebuild.cpp.hpp:593-601`):
/// depth-stencil states (slot 21), rasterizer states (slot 22), blend
/// states (slot 20), each from its retained key.
///
/// # Safety
/// `state.device` is the live `ID3D11Device` from the rebuilt device.
pub(crate) unsafe fn rebuild_cached_states(state: &mut DeviceState) -> Result<(), HRError> {
    // SAFETY: per the contract above; the device is live and each retained
    // key is unchanged.
    unsafe {
        for (key, ptr) in state.zstencil_states.iter_mut() {
            let desc = tp::depth_stencil_desc(key);
            let mut created = ptr::null_mut();
            let hr = create_depth_stencil_state_object(state.device, &desc, &mut created);
            if hr < 0 || created.is_null() {
                if !created.is_null() {
                    dxgi::release(created);
                }
                return Err(HRError::new(pure::ERR_CREATE_DEPTH_STENCIL_STATE, hr));
            }
            *ptr = created;
        }
        for (key, ptr) in state.raster_states.iter_mut() {
            let desc = tp::rasterizer_desc(key);
            let mut created = ptr::null_mut();
            let hr = create_rasterizer_state_object(state.device, &desc, &mut created);
            if hr < 0 || created.is_null() {
                if !created.is_null() {
                    dxgi::release(created);
                }
                return Err(HRError::new(pure::ERR_CREATE_RASTER_STATE, hr));
            }
            *ptr = created;
        }
        for (key, ptr) in state.blend_states.iter_mut() {
            let desc = tp::blend_desc(
                key.blend_enabled,
                key.src_factor_c,
                key.dest_factor_c,
                key.src_factor_a,
                key.dest_factor_a,
                key.op,
                key.red_enabled,
                key.green_enabled,
                key.blue_enabled,
                key.alpha_enabled,
            );
            let mut created = ptr::null_mut();
            let hr = create_blend_state_object(state.device, &desc, &mut created);
            if hr < 0 || created.is_null() {
                if !created.is_null() {
                    dxgi::release(created);
                }
                return Err(HRError::new(pure::ERR_CREATE_BLEND_STATE, hr));
            }
            *ptr = created;
        }
    }
    Ok(())
}

// --- device_draw setup (`d3d11-subsystem.cpp.hpp:955-1000, 1934-1962`) ----

/// `FlushVertexShader` (`:955-970`).
pub(crate) unsafe fn flush_vertex_shader(state: &mut DeviceState) {
    // SAFETY: `state.context` is a live ID3D11DeviceContext when non-NULL.
    unsafe {
        let mut out: *const c_void = ptr::null();
        if !state.core.pipeline_state.flush_vertex_shader(&mut out) {
            return;
        }
        let context = state.context;
        if context.is_null() {
            return;
        }
        if out.is_null() {
            vs_set_shader(context, ptr::null_mut());
            ia_set_input_layout(context, ptr::null_mut());
            let null_buffer: *mut c_void = ptr::null_mut();
            vs_set_constant_buffers(context, 0, 1, &null_buffer);
        } else {
            let shader = &*out.cast::<Shader>();
            vs_set_shader(context, shader.com_shader);
            ia_set_input_layout(context, shader.input_layout);
            vs_set_constant_buffers(context, 0, 1, &shader.constants);
        }
    }
}

/// `FlushPixelShader` (`:972-985`).
pub(crate) unsafe fn flush_pixel_shader(state: &mut DeviceState) {
    // SAFETY: `state.context` is a live ID3D11DeviceContext when non-NULL.
    unsafe {
        let mut out: *const c_void = ptr::null();
        if !state.core.pipeline_state.flush_pixel_shader(&mut out) {
            return;
        }
        let context = state.context;
        if context.is_null() {
            return;
        }
        if out.is_null() {
            ps_set_shader(context, ptr::null_mut());
            let null_buffer: *mut c_void = ptr::null_mut();
            ps_set_constant_buffers(context, 0, 1, &null_buffer);
        } else {
            let shader = &*out.cast::<Shader>();
            ps_set_shader(context, shader.com_shader);
            ps_set_constant_buffers(context, 0, 1, &shader.constants);
        }
    }
}

/// `FlushSamplers` (`:987-1000`).
pub(crate) unsafe fn flush_samplers(state: &mut DeviceState) {
    // SAFETY: `state.context` is a live ID3D11DeviceContext when non-NULL.
    unsafe {
        let Some(range) = state.core.pipeline_state.flush_samplers() else {
            return;
        };
        let count = (range.count as usize).min(8);
        let mut states = [ptr::null::<c_void>(); 8];
        for (slot, state_out) in states.iter_mut().enumerate().take(count) {
            let index = range.start as usize + slot;
            if index < 8 {
                *state_out = state.core.pipeline_state.desired_samplers[index];
            }
        }
        let context = state.context;
        if !context.is_null() {
            textures::ps_set_samplers(context, range.start, count as u32, states.as_ptr());
        }
    }
}

/// `LoadVertexBufferData` (`:1934-1962`): rebuild the buffer list only when
/// the current vertex buffer or vertex shader changed.
pub(crate) unsafe fn load_vertex_buffer_data(state: &mut DeviceState) {
    // SAFETY: the current vertex buffer and shader are live handles from
    // this device.
    unsafe {
        let cur_vb = state.cur_vertex_buffer;
        let cur_vs = state.cur_vertex_shader;
        if cur_vb == state.last_vertex_buffer && cur_vs == state.last_vertex_shader {
            return;
        }
        let mut buffers = [ptr::null_mut::<c_void>(); 32];
        let mut strides = [0u32; 32];
        let offsets = [0u32; 32];
        let num_buffers = if !cur_vb.is_null() && !cur_vs.is_null() {
            let vs = &*cur_vs.cast::<Shader>();
            vertexbuffer::make_buffer_list(
                cur_vb,
                vs.has_normals,
                vs.has_colors,
                vs.has_tangents,
                vs.n_tex_units,
                &mut buffers,
                &mut strides,
            ) as u32
        } else if !cur_vs.is_null() {
            // `num_buffers_expected` indexes the 32-slot stack arrays above.
            (*cur_vs.cast::<Shader>()).num_buffers_expected.min(32)
        } else {
            0
        };
        let context = state.context;
        if !context.is_null() {
            ia_set_vertex_buffers(
                context,
                0,
                num_buffers,
                buffers.as_ptr(),
                strides.as_ptr(),
                offsets.as_ptr(),
            );
        }
        state.last_vertex_buffer = cur_vb;
        state.last_vertex_shader = cur_vs;
    }
}

/// `UpdateViewProjMatrix` (`:1002-1030`): negation of Z, view*proj,
/// transpose, and a 64-byte matrix4 store into the vertex shader's
/// `ViewProj` parameter when present.
unsafe fn update_view_proj_matrix(state: &mut DeviceState) {
    // SAFETY: `gs_matrix_get` is resolved from the loaded core and writes a
    // 16-byte-aligned `matrix4`; the vertex shader handle is live.
    unsafe {
        let Some(get_matrix) = *GS_MATRIX_GET else {
            return;
        };
        // C calls `gs_matrix_get(&curViewMatrix)` in place: when the host has
        // no current matrix it leaves the buffer untouched, and the Z
        // negation below still applies to the retained value. Start from the
        // device's stored matrix and hand `gs_matrix_get` the 16-byte-aligned
        // `matrix4` its host signature (`*mut matrix4`) writes.
        let mut view = pure::matrix4_from_floats(&state.cur_view_matrix);
        get_matrix(&mut view);
        let mut view = pure::matrix4_to_floats(&view);
        pure::negate_view_matrix_z(&mut view);
        state.cur_view_matrix = view;
        let mut view_proj = pure::matrix4_mul(&view, &state.cur_proj_matrix);
        view_proj = pure::matrix4_transpose(&view_proj);
        state.cur_view_proj_matrix = view_proj;

        let vs = state.cur_vertex_shader;
        if !vs.is_null() {
            let shader = &mut *vs.cast::<Shader>();
            if let Some(index) = shader.view_proj
                && let Some(param) = shader.params.get_mut(index)
            {
                let bytes = std::slice::from_raw_parts(view_proj.as_ptr().cast::<u8>(), 64);
                pure::set_val_inline(param, Some(bytes), 64, &mut shader.const_pack);
            }
        }
    }
}

// --- Index buffers (`d3d11-subsystem.cpp.hpp:1889-1901, 1973-2001,
// 3155-3197`, `d3d11-indexbuffer.cpp.hpp`) ---------------------------------

const DXGI_FORMAT_R32_UINT: i32 = 42;
const DXGI_FORMAT_R16_UINT: i32 = 57;

/// `device_indexbuffer_create` (`d3d11-subsystem.cpp.hpp:1889-1901`): the
/// CPU-side `indices` array transfers to the new index buffer (freed on any
/// failure), a NULL device frees it and returns NULL. A `num * index_size`
/// byte width that does not fit in a `UINT` is rejected with
/// `E_INVALIDARG` before `CreateBuffer` (the oracle truncates it).
pub(crate) unsafe fn device_indexbuffer_create(
    device: *mut gs_device_t,
    index_type: gs_index_type,
    indices: *mut c_void,
    num: usize,
    flags: u32,
) -> *mut gs_indexbuffer_t {
    // SAFETY: per the export's contract: `indices` is NULL or bmalloc'd for
    // `num * size` bytes; a non-NULL `device` is a live handle.
    unsafe {
        if device.is_null() {
            free_void(indices);
            return ptr::null_mut();
        }
        let dynamic = flags & GS_DYNAMIC != 0;
        let index_size = pure::index_size(index_type);
        let Some(desc) = pure::index_buffer_desc(index_size, num, dynamic) else {
            // The oracle truncates `indexSize * num` to UINT and then copies
            // the full product on flush; reject the descriptor with the
            // HRESULT `CreateBuffer` returns for an invalid description.
            let error = HRError::new(pure::ERR_CREATE_BUFFER, E_INVALIDARG);
            swapchain::log_catch_error(pure::LOG_DEVICE_INDEXBUFFER_CREATE_HR, &error, device);
            free_void(indices);
            return ptr::null_mut();
        };
        let byte_width = desc.byte_width;
        let buffer_desc = vertexbuffer::BufferDesc {
            byte_width,
            usage: desc.usage,
            bind_flags: desc.bind_flags,
            cpu_access_flags: desc.cpu_access_flags,
            misc_flags: 0,
            structure_byte_stride: 0,
        };
        // C leaves pSysMem set unconditionally, even for NULL data or
        // num == 0, so CreateBuffer rejects invalid buffers itself.
        let initial = vertexbuffer::SubresourceData {
            sys_mem: indices.cast_const(),
            sys_mem_pitch: 0,
            sys_mem_slice_pitch: 0,
        };
        let d3d_device = d3d11::state(device).device;
        let mut index_buffer = ptr::null_mut();
        let hr = if d3d_device.is_null() {
            -1
        } else {
            create_buffer(d3d_device, &buffer_desc, &initial, &mut index_buffer)
        };
        if hr < 0 || index_buffer.is_null() {
            if !index_buffer.is_null() {
                dxgi::release(index_buffer);
            }
            let error = HRError::new(pure::ERR_CREATE_BUFFER, hr);
            swapchain::log_catch_error(pure::LOG_DEVICE_INDEXBUFFER_CREATE_HR, &error, device);
            free_void(indices);
            return ptr::null_mut();
        }
        let buffer = Box::new(IndexBuffer {
            device,
            index_buffer,
            dynamic,
            index_type,
            index_size,
            num,
            byte_width,
            indices,
            buffer_desc,
            initial,
        });
        let token = Box::into_raw(buffer).cast::<gs_indexbuffer_t>();
        d3d11::state(device).objects.register(
            super::rebuild_pure::ObjKind::IndexBuffer,
            token.cast::<c_void>(),
        );
        token
    }
}

/// `gs_indexbuffer_destroy` (`d3d11-subsystem.cpp.hpp:3150-3153`, which is
/// only `delete indexbuffer`): release the COM buffer and CPU-side indices.
/// Clearing the device's current index buffer when it is this one is a
/// contract-mandated safe deviation from the oracle (issue #7429), matching
/// the vertex-buffer destroy pattern.
pub(crate) unsafe fn gs_indexbuffer_destroy(indexbuffer: *mut gs_indexbuffer_t) {
    // SAFETY: per the export's contract.
    unsafe {
        if indexbuffer.is_null() {
            return;
        }
        let device = (*indexbuffer.cast::<IndexBuffer>()).device;
        if !device.is_null() {
            let state = d3d11::state(device);
            if state.cur_index_buffer == indexbuffer {
                state.cur_index_buffer = ptr::null_mut();
            }
            state.objects.unregister(indexbuffer.cast::<c_void>());
        }
        drop(Box::from_raw(indexbuffer.cast::<IndexBuffer>()));
    }
}

/// `gs_indexbuffer_flush_internal` (`:3160-3177`): dynamic buffers copy
/// `num * indexSize` bytes into the mapped GPU buffer.
unsafe fn indexbuffer_flush_internal(indexbuffer: *mut gs_indexbuffer_t, data: *const c_void) {
    // SAFETY: `indexbuffer` is NULL or a live handle; `data` points to at
    // least `num * index_size` bytes (or is NULL for an empty buffer).
    unsafe {
        let Some(ib) = indexbuffer.cast::<IndexBuffer>().as_ref() else {
            return;
        };
        if !ib.dynamic || ib.index_buffer.is_null() || ib.device.is_null() {
            return;
        }
        if data.is_null() && ib.num != 0 {
            return;
        }
        // Bounded by the created `ByteWidth` (`num * index_size` for every
        // buffer `device_indexbuffer_create` accepts).
        let bytes = ib
            .num
            .saturating_mul(ib.index_size)
            .min(ib.byte_width as usize);
        let context = d3d11::state(ib.device).context;
        if context.is_null() {
            return;
        }
        let mut mapped = MappedSubresource {
            data: ptr::null_mut(),
            row_pitch: 0,
            depth_pitch: 0,
        };
        let hr = map_resource(
            context,
            ib.index_buffer,
            0,
            vertexbuffer::D3D11_MAP_WRITE_DISCARD,
            0,
            &mut mapped,
        );
        if hr < 0 || mapped.data.is_null() {
            return;
        }
        if bytes != 0 {
            ptr::copy_nonoverlapping(data.cast::<u8>(), mapped.data.cast::<u8>(), bytes);
        }
        unmap_resource(context, ib.index_buffer, 0);
    }
}

/// `gs_indexbuffer_flush` (`:3179-3182`).
pub(crate) unsafe fn gs_indexbuffer_flush(indexbuffer: *mut gs_indexbuffer_t) {
    // SAFETY: per the export's contract.
    unsafe {
        if indexbuffer.is_null() {
            return;
        }
        let data = (*indexbuffer.cast::<IndexBuffer>()).indices;
        indexbuffer_flush_internal(indexbuffer, data.cast_const());
    }
}

/// `gs_indexbuffer_flush_direct` (`:3184-3193`).
pub(crate) unsafe fn gs_indexbuffer_flush_direct(
    indexbuffer: *mut gs_indexbuffer_t,
    data: *const c_void,
) {
    // SAFETY: per the export's contract.
    unsafe {
        indexbuffer_flush_internal(indexbuffer, data);
    }
}

/// `gs_indexbuffer_get_data` (`:3185-3188`): the CPU-side array.
pub(crate) unsafe fn gs_indexbuffer_get_data(indexbuffer: *const gs_indexbuffer_t) -> *mut c_void {
    // SAFETY: per the export's contract.
    unsafe {
        if indexbuffer.is_null() {
            return ptr::null_mut();
        }
        (*indexbuffer.cast::<IndexBuffer>()).indices
    }
}

/// `gs_indexbuffer_get_num_indices` (`:3190-3193`).
pub(crate) unsafe fn gs_indexbuffer_get_num_indices(indexbuffer: *const gs_indexbuffer_t) -> usize {
    // SAFETY: per the export's contract.
    unsafe {
        if indexbuffer.is_null() {
            return 0;
        }
        (*indexbuffer.cast::<IndexBuffer>()).num
    }
}

/// `gs_indexbuffer_get_type` (`:3195-3197`); C's default for NULL is
/// `GS_UNSIGNED_SHORT (0)`.
pub(crate) unsafe fn gs_indexbuffer_get_type(
    indexbuffer: *const gs_indexbuffer_t,
) -> gs_index_type {
    // SAFETY: per the export's contract.
    unsafe {
        if indexbuffer.is_null() {
            return pure::GS_UNSIGNED_SHORT;
        }
        (*indexbuffer.cast::<IndexBuffer>()).index_type
    }
}

/// `device_load_indexbuffer` (`d3d11-subsystem.cpp.hpp:1973-2001`):
/// R16_UINT for 2-byte indices, R32_UINT otherwise (and for NULL).
pub(crate) unsafe fn device_load_indexbuffer(
    device: *mut gs_device_t,
    indexbuffer: *mut gs_indexbuffer_t,
) {
    // SAFETY: per the export's contract.
    unsafe {
        if device.is_null() {
            return;
        }
        let state = d3d11::state(device);
        if state.cur_index_buffer == indexbuffer {
            return;
        }
        let (buffer, format) = if indexbuffer.is_null() {
            (ptr::null_mut(), DXGI_FORMAT_R32_UINT)
        } else {
            let ib = &*indexbuffer.cast::<IndexBuffer>();
            let format = if ib.index_size == 2 {
                DXGI_FORMAT_R16_UINT
            } else {
                DXGI_FORMAT_R32_UINT
            };
            (ib.index_buffer, format)
        };
        state.cur_index_buffer = indexbuffer;
        let context = state.context;
        if !context.is_null() {
            ia_set_index_buffer(context, buffer, format, 0);
        }
    }
}

// --- `gs_shader_*` accessors and setters (`d3d11-shader.cpp.hpp:463-597`) --

/// `gs_shader_get_num_params`.
pub(crate) unsafe fn gs_shader_get_num_params(shader: *const gs_shader_t) -> c_int {
    // SAFETY: per the export's contract.
    unsafe {
        if shader.is_null() {
            return 0;
        }
        let shader = &*shader.cast::<Shader>();
        shader.params.len() as c_int
    }
}

/// `gs_shader_get_param_by_idx`: out-of-range indices return NULL.
pub(crate) unsafe fn gs_shader_get_param_by_idx(
    shader: *mut gs_shader_t,
    param: u32,
) -> *mut gs_sparam_t {
    // SAFETY: per the export's contract.
    unsafe {
        if shader.is_null() {
            return ptr::null_mut();
        }
        let shader = &mut *shader.cast::<Shader>();
        match shader.params.get_mut(param as usize) {
            Some(value) => (value as *mut pure::ParamValue).cast::<gs_sparam_t>(),
            None => ptr::null_mut(),
        }
    }
}

/// `gs_shader_get_param_by_name`: exact byte match.
pub(crate) unsafe fn gs_shader_get_param_by_name(
    shader: *mut gs_shader_t,
    name: *const c_char,
) -> *mut gs_sparam_t {
    // SAFETY: per the export's contract.
    unsafe {
        if shader.is_null() || name.is_null() {
            return ptr::null_mut();
        }
        let shader = &mut *shader.cast::<Shader>();
        let name = CStr::from_ptr(name).to_bytes();
        let Some(index) = find_param_index(&shader.params, name) else {
            return ptr::null_mut();
        };
        match shader.params.get_mut(index) {
            Some(value) => (value as *mut pure::ParamValue).cast::<gs_sparam_t>(),
            None => ptr::null_mut(),
        }
    }
}

/// `gs_shader_get_viewproj_matrix`: vertex shaders only.
pub(crate) unsafe fn gs_shader_get_viewproj_matrix(shader: *const gs_shader_t) -> *mut gs_sparam_t {
    // SAFETY: per the export's contract.
    unsafe {
        if shader.is_null() {
            return ptr::null_mut();
        }
        let shader = &mut *(shader as *mut gs_shader_t).cast::<Shader>();
        if shader.shader_type != pure::GS_SHADER_VERTEX {
            return ptr::null_mut();
        }
        let Some(index) = shader.view_proj else {
            return ptr::null_mut();
        };
        match shader.params.get_mut(index) {
            Some(value) => (value as *mut pure::ParamValue).cast::<gs_sparam_t>(),
            None => ptr::null_mut(),
        }
    }
}

/// `gs_shader_get_world_matrix`: vertex shaders only.
pub(crate) unsafe fn gs_shader_get_world_matrix(shader: *const gs_shader_t) -> *mut gs_sparam_t {
    // SAFETY: per the export's contract.
    unsafe {
        if shader.is_null() {
            return ptr::null_mut();
        }
        let shader = &mut *(shader as *mut gs_shader_t).cast::<Shader>();
        if shader.shader_type != pure::GS_SHADER_VERTEX {
            return ptr::null_mut();
        }
        let Some(index) = shader.world else {
            return ptr::null_mut();
        };
        match shader.params.get_mut(index) {
            Some(value) => (value as *mut pure::ParamValue).cast::<gs_sparam_t>(),
            None => ptr::null_mut(),
        }
    }
}

/// `gs_shader_get_param_info` (`d3d11-shader.cpp.hpp:463-474`): writes the
/// parameter's interned name pointer and type through `info`.
pub(crate) unsafe fn gs_shader_get_param_info(
    param: *const gs_sparam_t,
    info: *mut gs_shader_param_info,
) {
    // SAFETY: per the export's contract; `info` points to a C
    // `gs_shader_param_info` even though the export's local declaration is
    // opaque.
    unsafe {
        if param.is_null() || info.is_null() {
            return;
        }
        let source = &*param.cast::<pure::ParamValue>();
        let out = info.cast::<pure::gs_shader_param_info>();
        (*out).name = source.name.as_ptr();
        (*out).r#type = source.param_type;
    }
}

/// `shader_setval_inline` through the owning shader's constant pack when
/// `param.shader` is set; a detached parameter is valid too (no smoke test
/// fires raw params).
unsafe fn set_val_inline_ptr(param: *mut gs_sparam_t, data: Option<&[u8]>, size: usize) {
    // SAFETY: per the caller, `param` is a live parameter; its `shader`
    // back-pointer is either 0 or a live `Shader` that owns it.
    unsafe {
        if param.is_null() {
            return;
        }
        let shader_addr = (*param.cast::<pure::ParamValue>()).shader;
        let shader = shader_addr as *mut Shader;
        let mut local = pure::ShaderConstantPack::default();
        let param_ref = &mut *param.cast::<pure::ParamValue>();
        let pack = if shader.is_null() {
            &mut local
        } else {
            &mut (*shader).const_pack
        };
        pure::set_val_inline(param_ref, data, size, pack);
    }
}

/// `gs_shader_set_bool`: stores a 4-byte `int` (1 or 0).
pub(crate) unsafe fn gs_shader_set_bool(param: *mut gs_sparam_t, val: bool) {
    // SAFETY: valid stack value for the duration of the call.
    unsafe {
        let raw: c_int = i32::from(val);
        let bytes = std::slice::from_raw_parts((&raw as *const c_int).cast::<u8>(), 4);
        set_val_inline_ptr(param, Some(bytes), 4);
    }
}

/// `gs_shader_set_float`.
pub(crate) unsafe fn gs_shader_set_float(param: *mut gs_sparam_t, val: f32) {
    // SAFETY: valid stack value for the duration of the call.
    unsafe {
        let raw = val;
        let bytes = std::slice::from_raw_parts((&raw as *const f32).cast::<u8>(), 4);
        set_val_inline_ptr(param, Some(bytes), 4);
    }
}

/// `gs_shader_set_int`.
pub(crate) unsafe fn gs_shader_set_int(param: *mut gs_sparam_t, val: c_int) {
    // SAFETY: valid stack value for the duration of the call.
    unsafe {
        let raw = val;
        let bytes = std::slice::from_raw_parts((&raw as *const c_int).cast::<u8>(), 4);
        set_val_inline_ptr(param, Some(bytes), 4);
    }
}

/// `gs_shader_set_matrix3`: `matrix4_from_matrix3` then a 64-byte store.
pub(crate) unsafe fn gs_shader_set_matrix3(param: *mut gs_sparam_t, val: *const matrix3) {
    // SAFETY: per the export's contract `val` is NULL or a C `matrix3`.
    unsafe {
        if val.is_null() {
            return;
        }
        let m = &*val.cast::<pure::matrix3>();
        let raw = [
            m.x.x, m.x.y, m.x.z, m.x.w, m.y.x, m.y.y, m.y.z, m.y.w, m.z.x, m.z.y, m.z.z, m.z.w,
            m.t.x, m.t.y, m.t.z, m.t.w,
        ];
        let mat = pure::matrix4_from_matrix3(&raw);
        let bytes = std::slice::from_raw_parts(mat.as_ptr().cast::<u8>(), 64);
        set_val_inline_ptr(param, Some(bytes), 64);
    }
}

/// `gs_shader_set_matrix4`: 64-byte store.
pub(crate) unsafe fn gs_shader_set_matrix4(param: *mut gs_sparam_t, val: *const matrix4) {
    // SAFETY: per the export's contract `val` is NULL or a C `matrix4`.
    unsafe {
        if val.is_null() {
            return;
        }
        let bytes = std::slice::from_raw_parts(val.cast::<u8>(), 64);
        set_val_inline_ptr(param, Some(bytes), 64);
    }
}

/// `gs_shader_set_vec2`: 8-byte store.
pub(crate) unsafe fn gs_shader_set_vec2(param: *mut gs_sparam_t, val: *const vec2) {
    // SAFETY: per the export's contract `val` is NULL or a C `vec2`.
    unsafe {
        if val.is_null() {
            return;
        }
        let bytes = std::slice::from_raw_parts(val.cast::<u8>(), 8);
        set_val_inline_ptr(param, Some(bytes), 8);
    }
}

/// `gs_shader_set_vec3`: 12-byte store (the oracle's explicit size).
pub(crate) unsafe fn gs_shader_set_vec3(param: *mut gs_sparam_t, val: *const vec3) {
    // SAFETY: per the export's contract `val` is NULL or a C `vec3`.
    unsafe {
        if val.is_null() {
            return;
        }
        let bytes = std::slice::from_raw_parts(val.cast::<u8>(), 12);
        set_val_inline_ptr(param, Some(bytes), 12);
    }
}

/// `gs_shader_set_vec4`: 16-byte store.
pub(crate) unsafe fn gs_shader_set_vec4(param: *mut gs_sparam_t, val: *const vec4) {
    // SAFETY: per the export's contract `val` is NULL or a C `vec4`.
    unsafe {
        if val.is_null() {
            return;
        }
        let bytes = std::slice::from_raw_parts(val.cast::<u8>(), 16);
        set_val_inline_ptr(param, Some(bytes), 16);
    }
}

/// `gs_shader_set_texture`: the oracle stores only the 8-byte texture
/// pointer (`sizeof(gs_texture_t *)`), not a 16-byte `gs_shader_texture`
/// (the documented quirk; only `gs_shader_set_val` can set the srgb flag).
pub(crate) unsafe fn gs_shader_set_texture(param: *mut gs_sparam_t, val: *mut gs_texture_t) {
    // SAFETY: valid stack value for the duration of the call.
    unsafe {
        let raw = val as usize;
        let bytes = std::slice::from_raw_parts(
            (&raw as *const usize).cast::<u8>(),
            std::mem::size_of::<usize>(),
        );
        set_val_inline_ptr(param, Some(bytes), std::mem::size_of::<usize>());
    }
}

/// `gs_shader_set_val`: copies `size` bytes from `val`.
pub(crate) unsafe fn gs_shader_set_val(param: *mut gs_sparam_t, val: *const c_void, size: usize) {
    // SAFETY: per the export's contract `val` is NULL or readable for
    // `size` bytes.
    unsafe {
        if val.is_null() {
            let data = if size == 0 { Some(&[][..]) } else { None };
            set_val_inline_ptr(param, data, size);
            return;
        }
        let bytes = std::slice::from_raw_parts(val.cast::<u8>(), size);
        set_val_inline_ptr(param, Some(bytes), size);
    }
}

/// `gs_shader_set_default`: copies the parsed default value when non-empty.
pub(crate) unsafe fn gs_shader_set_default(param: *mut gs_sparam_t) {
    // SAFETY: per the export's contract `param` is a live parameter.
    unsafe {
        if param.is_null() {
            return;
        }
        let shader_addr = (*param.cast::<pure::ParamValue>()).shader;
        let shader = shader_addr as *mut Shader;
        let mut local = pure::ShaderConstantPack::default();
        let param_ref = &mut *param.cast::<pure::ParamValue>();
        let pack = if shader.is_null() {
            &mut local
        } else {
            &mut (*shader).const_pack
        };
        pure::set_default(param_ref, pack);
    }
}

/// `gs_shader_set_next_sampler`: records the sampler handle to apply on the
/// next texture upload.
pub(crate) unsafe fn gs_shader_set_next_sampler(
    param: *mut gs_sparam_t,
    sampler: *mut gs_samplerstate_t,
) {
    // SAFETY: per the export's contract `param` is a live parameter.
    unsafe {
        if param.is_null() {
            return;
        }
        (*param.cast::<pure::ParamValue>()).next_sampler = sampler as usize;
    }
}

// --- device_draw (`d3d11-subsystem.cpp.hpp:2403-2467`) -------------------

/// The try block of `device_draw`: flush deferred state, apply the cached
/// render states and upload both shaders' parameters. Errors are logged by
/// the caller before any draw is issued.
unsafe fn prepare_draw(device: *mut gs_device_t) -> Result<(), DrawError> {
    // SAFETY: `device` is a live handle and all deferred state holds live
    // pointers from this device.
    unsafe {
        {
            let state = d3d11::state(device);
            textures::flush_output_views(state);
        }
        // `gs_effect_update_params` re-derives the device state through the
        // host setters, so the borrow above ends before it.
        if let Some(get_effect) = *GS_GET_EFFECT {
            let effect = get_effect();
            if !effect.is_null()
                && let Some(update_params) = *GS_EFFECT_UPDATE_PARAMS
            {
                update_params(effect);
            }
        }
        let (vs, ps) = {
            let state = d3d11::state(device);
            flush_vertex_shader(state);
            flush_pixel_shader(state);
            flush_samplers(state);
            load_vertex_buffer_data(state);
            update_blend_state(state).map_err(DrawError::Hr)?;
            update_raster_state(state).map_err(DrawError::Hr)?;
            update_zstencil_state(state).map_err(DrawError::Hr)?;
            update_view_proj_matrix(state);
            (state.cur_vertex_shader, state.cur_pixel_shader)
        };
        // `upload_params` re-derives the device state; the borrow ends here.
        upload_params(&mut *vs.cast::<Shader>())?;
        upload_params(&mut *ps.cast::<Shader>())?;
        Ok(())
    }
}

/// `device_draw`: required-state checks with the oracle's exact message
/// strings, the fallible setup, topology update, then `DrawIndexed` or
/// `Draw` with `num_verts == 0` replaced by the index/vertex count.
pub(crate) unsafe fn device_draw(
    device: *mut gs_device_t,
    draw_mode: gs_draw_mode,
    start_vert: u32,
    num_verts: u32,
) {
    // SAFETY: per the export's contract; current handles are live or NULL.
    unsafe {
        if device.is_null() {
            return;
        }
        {
            let state = &*device.cast::<DeviceState>();
            if state.cur_vertex_shader.is_null() {
                log_const_error(pure::LOG_DEVICE_DRAW_CONST, c"No vertex shader specified");
                return;
            }
            if state.cur_pixel_shader.is_null() {
                log_const_error(pure::LOG_DEVICE_DRAW_CONST, c"No pixel shader specified");
                return;
            }
            if state.cur_vertex_buffer.is_null() && num_verts == 0 {
                log_const_error(pure::LOG_DEVICE_DRAW_CONST, c"No vertex buffer specified");
                return;
            }
            if state.core.cur_swap_chain.is_null() && state.core.cur_render_target.is_null() {
                log_const_error(
                    pure::LOG_DEVICE_DRAW_CONST,
                    c"No render target or swap chain to render to",
                );
                return;
            }
        }

        if let Err(error) = prepare_draw(device) {
            match error {
                DrawError::Str(message) => {
                    log_const_error(pure::LOG_DEVICE_DRAW_CONST, message);
                }
                DrawError::Hr(error) => {
                    swapchain::log_catch_error(pure::LOG_DEVICE_DRAW_HR, &error, device);
                }
            }
            return;
        }

        let state = d3d11::state(device);
        let new_topology = pure::convert_gs_topology(draw_mode);
        if state.cur_topology != new_topology {
            let context = state.context;
            if !context.is_null() {
                ia_set_primitive_topology(context, new_topology);
            }
            state.cur_topology = new_topology;
        }

        let context = state.context;
        if context.is_null() {
            return;
        }
        let cur_index_buffer = state.cur_index_buffer;
        let cur_vertex_buffer = state.cur_vertex_buffer;
        if !cur_index_buffer.is_null() {
            let ib = &*cur_index_buffer.cast::<IndexBuffer>();
            let count = pure::draw_count(true, num_verts, ib.num, 0);
            draw_indexed(context, count, start_vert, 0);
        } else {
            let vertex_count = if cur_vertex_buffer.is_null() {
                0
            } else {
                vertexbuffer::num_verts(cur_vertex_buffer)
            };
            let count = pure::draw_count(false, num_verts, 0, vertex_count);
            draw(context, count, start_vert);
        }
    }
}

/// Releases the `Shader` behind a registered vertex or pixel shader token,
/// leaving the heap object allocated for `rebuild_shader_token`.
pub(crate) fn release_shader_token(shader: *mut gs_shader_t) {
    if shader.is_null() {
        return;
    }
    // SAFETY: registry entries are live `Shader` handles.
    unsafe { (*shader.cast::<Shader>()).release() };
}

/// C's `gs_shader::Rebuild` for a registered shader token.
///
/// # Safety
/// `shader` is NULL or a live `Shader` handle; `d3d_device` is the live
/// device from the rebuild.
pub(crate) unsafe fn rebuild_shader_token(
    shader: *mut gs_shader_t,
    d3d_device: *mut c_void,
) -> Result<(), HRError> {
    if shader.is_null() {
        return Ok(());
    }
    // SAFETY: per the contract above; the registry keeps the handle alive
    // across the rebuild.
    unsafe { (*shader.cast::<Shader>()).rebuild(d3d_device) }
}

/// Releases the `IndexBuffer` behind a registered `ObjKind::IndexBuffer`
/// token, leaving the heap object allocated for `rebuild_indexbuffer_token`.
pub(crate) fn release_indexbuffer_token(indexbuffer: *mut gs_indexbuffer_t) {
    if indexbuffer.is_null() {
        return;
    }
    // SAFETY: registry entries are live `IndexBuffer` handles.
    unsafe { (*indexbuffer.cast::<IndexBuffer>()).release() };
}

/// C's `gs_index_buffer::Rebuild` for a registered index buffer token.
///
/// # Safety
/// `indexbuffer` is NULL or a live `IndexBuffer` handle; `d3d_device` is
/// the live device from the rebuild.
pub(crate) unsafe fn rebuild_indexbuffer_token(
    indexbuffer: *mut gs_indexbuffer_t,
    d3d_device: *mut c_void,
) -> Result<(), HRError> {
    if indexbuffer.is_null() {
        return Ok(());
    }
    // SAFETY: per the contract above; the registry keeps the handle alive
    // across the rebuild.
    unsafe { (*indexbuffer.cast::<IndexBuffer>()).rebuild(d3d_device) }
}
