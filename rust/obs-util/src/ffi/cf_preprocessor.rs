//! C ABI shim for the `EXPORT` functions of `libobs/util/cf-lexer.c`
//! (declared in `util/cf-lexer.h`): the cf preprocessor.
//!
//! C keeps `struct cf_preprocessor` on the caller's stack, with darrays of
//! `struct cf_def`, `struct cf_lexer` and `struct cf_token`. The shim reads
//! those into the offset-based values [`crate::cf_preprocessor`] works with,
//! runs the safe core, then writes the same `bmalloc` arrays back. Token
//! strings keep pointing into the caller's lexer buffers, so the effect and
//! shader parsers walk the bytes C wrote.
//!
//! The include-created lexers are built through [`cf_lexer_lex`], exactly as
//! `cf_include_file` did in C, so every token in `pp->tokens` points into a
//! `struct cf_lexer` that `cf_preprocessor_free` owns.

use core::ffi::{CStr, c_char, c_int};
use core::ptr::{self, addr_of_mut};
use core::slice;

use super::cf_parser::cf_preprocessor;
use super::cf_tokenizer::{cf_lexer, cf_lexer_init, cf_lexer_lex, cf_token};
use super::darray::{darray, darray_free, darray_push_back_array, darray_resize};
use super::lexer::{error_data, error_data_add, strref};
use crate::cf_preprocessor::{
    self as safe, Def, Diagnostic, IncludeFiles, Lexer, Lexers, Preprocessor, Space, Span, Tok,
};
use crate::cf_tokenizer::{CfLexed, CfToken, CfTokenType};
use crate::platform_file::{fopen, fread_utf8};

/// Mirrors `struct cf_def`.
#[repr(C)]
#[derive(Debug)]
pub struct cf_def {
    pub name: cf_token,
    /// `cf_token_array_t` parameters.
    pub params: darray,
    /// `cf_token_array_t` body.
    pub tokens: darray,
    pub macro_: bool,
}

/// The space `append_space` inserted: C keeps it in a file-static array, so
/// every inserted token points here.
static FILLER: [c_char; 2] = [b' ' as c_char, 0];

/// `os_fopen` plus `os_fread_utf8` for an `#include`.
struct OsFiles;

impl IncludeFiles for OsFiles {
    fn read(&mut self, path: &[u8]) -> Option<Vec<u8>> {
        let path = nul_terminated(path);
        let path = CStr::from_bytes_with_nul(&path).ok()?;
        let mut file = fopen(path, c"rb")?;
        // An empty or unreadable file adds nothing. Only a file that does
        // not open is an error (#6524).
        Some(fread_utf8(&mut file).unwrap_or_default())
    }
}

/// Copies `bytes` and a NUL into a new `Vec`, which is what the C string
/// functions the preprocessor calls see.
fn nul_terminated(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len() + 1);
    out.extend_from_slice(bytes);
    out.push(0);
    out
}

/// # Safety
///
/// `p` must be null or NUL-terminated.
unsafe fn bytes_of(p: *const c_char) -> Vec<u8> {
    if p.is_null() {
        Vec::new()
    } else {
        // SAFETY: the caller guarantees the string.
        unsafe { CStr::from_ptr(p) }.to_bytes().to_vec()
    }
}

/// Backing C pointers for one entry in [`Context::lexers`].
#[derive(Clone, Copy)]
enum LexerBacking {
    /// A real `struct cf_lexer` (`pp->lex` or an entry of `pp->dependencies`).
    Real(*const cf_lexer),
    /// A caller-owned token outside any lexer (e.g. a static-string define
    /// passed to `cf_preprocessor_add_def` before `cf_preprocess`).
    External {
        lex: *const cf_lexer,
        reformatted: *const c_char,
        reformatted_len: usize,
        source: *const c_char,
        source_len: usize,
    },
}

/// One entry of the run's lexer table: what the C caller has.
struct Context {
    /// The same lexers as offsets; entry 0 is `pp->lex` when non-null.
    lexers: Lexers,
    /// Backing C pointers for each entry in `lexers`, index for index.
    backing: Vec<LexerBacking>,
}

impl Context {
    /// Reads `pp->lex` and `pp->dependencies` into the offset form.
    ///
    /// # Safety
    ///
    /// `pp` must point to a valid, initialized `struct cf_preprocessor` whose
    /// lexers are live.
    unsafe fn new(pp: *const cf_preprocessor) -> Context {
        // SAFETY: the caller guarantees the preprocessor.
        let pp = unsafe { &*pp };
        let mut lexers = Vec::new();
        let mut backing = Vec::new();
        if !pp.lex.is_null() {
            // SAFETY: `lex` is live while the caller preprocesses.
            lexers.push(unsafe { lexer_from_c(pp.lex) });
            backing.push(LexerBacking::Real(pp.lex.cast_const()));
        }
        if !pp.dependencies.array.is_null() && pp.dependencies.num != 0 {
            // SAFETY: the darray holds `num` initialized `struct cf_lexer`s.
            let dependencies = unsafe {
                slice::from_raw_parts(
                    pp.dependencies.array.cast::<cf_lexer>(),
                    pp.dependencies.num,
                )
            };
            for dependency in dependencies {
                // SAFETY: each entry is a live, initialized lexer.
                let pointer = ptr::from_ref(dependency);
                lexers.push(unsafe { lexer_from_c(pointer) });
                backing.push(LexerBacking::Real(pointer));
            }
        }
        Context {
            lexers: Lexers { list: lexers },
            backing,
        }
    }

    /// The buffer a span can index, as `(address, length)` in C memory.
    fn buffer(&self, index: usize, space: Space) -> Option<(usize, usize)> {
        if space == Space::Filler {
            return Some((FILLER.as_ptr() as usize, 1));
        }
        match *self.backing.get(index)? {
            LexerBacking::Real(pointer) => {
                if pointer.is_null() {
                    return None;
                }
                // SAFETY: every non-null Real pointer in the table is a live lexer.
                let lexer = unsafe { &*pointer };
                let source = self.lexers.list.get(index)?;
                match space {
                    Space::Reformatted => {
                        if lexer.reformatted.is_null() {
                            None
                        } else {
                            Some((lexer.reformatted as usize, source.lexed.reformatted.len()))
                        }
                    }
                    Space::Source => {
                        if lexer.base_lexer.text.is_null() {
                            None
                        } else {
                            Some((lexer.base_lexer.text as usize, source.source.len()))
                        }
                    }
                    Space::Filler => unreachable!(),
                }
            }
            LexerBacking::External {
                reformatted,
                reformatted_len,
                source,
                source_len,
                ..
            } => match space {
                Space::Reformatted => {
                    if reformatted.is_null() {
                        None
                    } else {
                        Some((reformatted as usize, reformatted_len))
                    }
                }
                Space::Source => {
                    if source.is_null() {
                        None
                    } else {
                        Some((source as usize, source_len))
                    }
                }
                Space::Filler => unreachable!(),
            },
        }
    }

    /// Finds an existing buffer holding `at..at+len`, or `None` if it belongs
    /// to caller-owned memory outside the registered lexers.
    fn try_classify(&self, at: usize, len: usize, preferred: Space) -> Option<(Span, usize)> {
        if at == 0 {
            return None;
        }
        let order = match preferred {
            Space::Source => [Space::Source, Space::Reformatted],
            _ => [Space::Reformatted, Space::Source],
        };
        for space in order {
            for index in 0..self.backing.len() {
                let Some((base, size)) = self.buffer(index, space) else {
                    continue;
                };
                if at >= base && at <= base + size {
                    return Some((
                        Span {
                            space,
                            start: at - base,
                            len,
                        },
                        index,
                    ));
                }
            }
        }
        if at == FILLER.as_ptr() as usize {
            return Some((
                Span {
                    space: Space::Filler,
                    start: 0,
                    len,
                },
                0,
            ));
        }
        None
    }

    /// # Safety
    ///
    /// `token` must be an initialized `struct cf_token`.
    unsafe fn token(&mut self, token: &cf_token) -> Tok {
        let text_hit =
            self.try_classify(token.str.array as usize, token.str.len, Space::Reformatted);
        let unmerged_hit = self.try_classify(
            token.unmerged_str.array as usize,
            token.unmerged_str.len,
            Space::Source,
        );
        let text_unmatched = !token.str.array.is_null() && text_hit.is_none();
        let unmerged_unmatched = !token.unmerged_str.array.is_null() && unmerged_hit.is_none();

        if text_unmatched || unmerged_unmatched {
            let reformatted = if token.str.array.is_null() || token.str.len == 0 {
                Vec::new()
            } else {
                // SAFETY: caller guarantees `token.str` points to `len` valid bytes.
                unsafe { slice::from_raw_parts(token.str.array.cast::<u8>(), token.str.len) }
                    .to_vec()
            };
            let source = if token.unmerged_str.array.is_null() || token.unmerged_str.len == 0 {
                Vec::new()
            } else {
                // SAFETY: caller guarantees `token.unmerged_str` points to `len` valid bytes.
                unsafe {
                    slice::from_raw_parts(
                        token.unmerged_str.array.cast::<u8>(),
                        token.unmerged_str.len,
                    )
                }
                .to_vec()
            };
            let index = self.lexers.list.len();
            self.lexers.list.push(Lexer {
                file: Vec::new(),
                source,
                lexed: CfLexed {
                    reformatted,
                    tokens: Vec::new(),
                    offset: 0,
                    unexpected_eof: false,
                },
            });
            self.backing.push(LexerBacking::External {
                lex: token.lex,
                reformatted: token.str.array,
                reformatted_len: token.str.len,
                source: token.unmerged_str.array,
                source_len: token.unmerged_str.len,
            });
            return Tok {
                lex: index,
                text: Span {
                    space: Space::Reformatted,
                    start: 0,
                    len: token.str.len,
                },
                unmerged: Span {
                    space: Space::Source,
                    start: 0,
                    len: token.unmerged_str.len,
                },
                ty: safe::token_type(token.r#type),
            };
        }

        let (text, text_index) = text_hit.unwrap_or((
            Span {
                space: Space::Filler,
                start: 0,
                len: token.str.len,
            },
            0,
        ));
        let (unmerged, _) = unmerged_hit.unwrap_or((
            Span {
                space: Space::Filler,
                start: 0,
                len: token.unmerged_str.len,
            },
            0,
        ));
        // An inserted space keeps its base token's lexer, which C took from
        // the token the space was copied for.
        let lex = match text.space {
            Space::Filler => self
                .backing
                .iter()
                .position(|b| matches!(*b, LexerBacking::Real(p) if p == token.lex))
                .unwrap_or(text_index),
            _ => text_index,
        };
        Tok {
            lex,
            text,
            unmerged,
            ty: safe::token_type(token.r#type),
        }
    }

    /// # Safety
    ///
    /// `array` must be a valid `cf_token_array_t`.
    unsafe fn tokens(&mut self, array: &darray) -> Vec<Tok> {
        if array.array.is_null() || array.num == 0 {
            return Vec::new();
        }
        // SAFETY: the darray holds `num` initialized tokens.
        let tokens = unsafe { slice::from_raw_parts(array.array.cast::<cf_token>(), array.num) };
        tokens
            .iter()
            .map(|token| unsafe { self.token(token) })
            .collect()
    }

    /// # Safety
    ///
    /// `def` must be an initialized `struct cf_def`.
    unsafe fn def(&mut self, def: &cf_def) -> Def {
        Def {
            name: unsafe { self.token(&def.name) },
            params: unsafe { self.tokens(&def.params) },
            tokens: unsafe { self.tokens(&def.tokens) },
            is_macro: def.macro_,
        }
    }

    /// # Safety
    ///
    /// `array` must be a valid `DARRAY(struct cf_def)`.
    unsafe fn defs(&mut self, array: &darray) -> Vec<Def> {
        if array.array.is_null() || array.num == 0 {
            return Vec::new();
        }
        // SAFETY: the darray holds `num` initialized defs.
        let defs = unsafe { slice::from_raw_parts(array.array.cast::<cf_def>(), array.num) };
        defs.iter().map(|def| unsafe { self.def(def) }).collect()
    }

    /// The C token a core token names: same buffers, same offsets.
    fn to_c(&self, lexers: &Lexers, token: Tok) -> cf_token {
        let cleared = || cf_token {
            lex: ptr::null(),
            str: strref {
                array: ptr::null(),
                len: 0,
            },
            unmerged_str: strref {
                array: ptr::null(),
                len: 0,
            },
            r#type: CfTokenType::None as c_int,
        };
        // Every inserted or closing token C clears ends up all-null: the
        // terminator `append_end_token` pushes, and the cleared token it
        // starts from.
        if token.ty == CfTokenType::None
            && token.text.space == Space::Filler
            && token.text.len == 0
            && token.unmerged.space == Space::Filler
            && token.unmerged.len == 0
        {
            return cleared();
        }
        let Some(&backing) = self.backing.get(token.lex) else {
            return cleared();
        };
        let (lex, reform_ptr, reform_max, src_ptr, src_max) = match backing {
            LexerBacking::Real(lex) => {
                if lex.is_null() {
                    return cleared();
                }
                // SAFETY: the pointer is in this run's table.
                let lexer = unsafe { &*lex };
                let r_max = lexers
                    .list
                    .get(token.lex)
                    .map_or(0, |l| l.lexed.reformatted.len());
                let s_max = lexers.list.get(token.lex).map_or(0, |l| l.source.len());
                (
                    lex,
                    lexer.reformatted.cast_const(),
                    r_max,
                    lexer.base_lexer.text.cast_const(),
                    s_max,
                )
            }
            LexerBacking::External {
                lex,
                reformatted,
                reformatted_len,
                source,
                source_len,
            } => (lex, reformatted, reformatted_len, source, source_len),
        };
        let resolve = |span: Span| -> strref {
            let (array, max) = match span.space {
                Space::Reformatted => (reform_ptr, reform_max),
                Space::Source => (src_ptr, src_max),
                Space::Filler => (FILLER.as_ptr(), 1),
            };
            if array.is_null() {
                return strref {
                    array: ptr::null(),
                    len: 0,
                };
            }
            let start = span.start.min(max);
            // SAFETY: `start` is clamped to the buffer the pointer owns.
            strref {
                array: unsafe { array.add(start) },
                len: span.len,
            }
        };
        cf_token {
            lex,
            str: resolve(token.text),
            unmerged_str: resolve(token.unmerged),
            r#type: token.ty as c_int,
        }
    }
}

/// # Safety
///
/// `lex` must point to a live, initialized `struct cf_lexer`.
unsafe fn lexer_from_c(lex: *const cf_lexer) -> Lexer {
    // SAFETY: the caller guarantees the lexer.
    let lexer = unsafe { &*lex };
    let source = unsafe { bytes_of(lexer.base_lexer.text) };
    let reformatted = if lexer.reformatted.is_null() {
        Vec::new()
    } else {
        let len = (lexer.write_offset as usize).saturating_sub(lexer.reformatted as usize);
        // SAFETY: both pointers are one allocation, `write_offset` at its end.
        unsafe { slice::from_raw_parts(lexer.reformatted.cast::<u8>(), len) }.to_vec()
    };
    let text_base = lexer.base_lexer.text as usize;
    let reform_base = lexer.reformatted as usize;
    let tokens = if lexer.tokens.array.is_null() || lexer.tokens.num == 0 {
        Vec::new()
    } else {
        // SAFETY: the darray holds `num` initialized `struct cf_token`s.
        let tokens = unsafe {
            slice::from_raw_parts(lexer.tokens.array.cast::<cf_token>(), lexer.tokens.num)
        };
        tokens
            .iter()
            .map(|token| CfToken {
                str_start: (token.str.array as usize).saturating_sub(reform_base),
                str_len: token.str.len,
                unmerged_start: (token.unmerged_str.array as usize).saturating_sub(text_base),
                unmerged_len: token.unmerged_str.len,
                kind: safe::token_type(token.r#type),
            })
            .collect()
    };
    Lexer {
        file: unsafe { bytes_of(lexer.file) },
        source,
        lexed: CfLexed {
            reformatted,
            tokens,
            offset: 0,
            unexpected_eof: lexer.unexpected_eof,
        },
    }
}

/// Frees a `DARRAY(struct cf_def)` and the token arrays inside it.
///
/// # Safety
///
/// `array` must be valid and its items own their `params`/`tokens` arrays.
unsafe fn free_defs(array: *mut darray) {
    // SAFETY: the caller guarantees the darray.
    unsafe {
        if !(*array).array.is_null() && (*array).num != 0 {
            let defs = slice::from_raw_parts_mut((*array).array.cast::<cf_def>(), (*array).num);
            for def in defs.iter_mut() {
                darray_free(addr_of_mut!(def.params));
                darray_free(addr_of_mut!(def.tokens));
            }
        }
        darray_free(array);
    }
}

/// Replaces `pp->defines` with `defs`.
///
/// # Safety
///
/// `pp` must be valid; `ctx` must describe the lexers `defs` point into.
unsafe fn write_defs(pp: *mut cf_preprocessor, ctx: &Context, lexers: &Lexers, defs: &[Def]) {
    // SAFETY: the caller guarantees the preprocessor.
    unsafe {
        let array = addr_of_mut!((*pp).defines);
        free_defs(array);
        for def in defs {
            let mut stored = cf_def {
                name: ctx.to_c(lexers, def.name),
                params: darray {
                    array: ptr::null_mut(),
                    num: 0,
                    capacity: 0,
                },
                tokens: darray {
                    array: ptr::null_mut(),
                    num: 0,
                    capacity: 0,
                },
                macro_: def.is_macro,
            };
            for token in &def.params {
                let token = ctx.to_c(lexers, *token);
                darray_push_back_array(
                    size_of::<cf_token>(),
                    addr_of_mut!(stored.params),
                    ptr::from_ref(&token).cast(),
                    1,
                );
            }
            for token in &def.tokens {
                let token = ctx.to_c(lexers, *token);
                darray_push_back_array(
                    size_of::<cf_token>(),
                    addr_of_mut!(stored.tokens),
                    ptr::from_ref(&token).cast(),
                    1,
                );
            }
            darray_push_back_array(size_of::<cf_def>(), array, ptr::from_ref(&stored).cast(), 1);
        }
    }
}

/// Replaces a `cf_token_array_t` with `tokens`.
///
/// # Safety
///
/// `array` must be valid; `ctx` must describe the lexers `tokens` point into.
unsafe fn write_tokens(array: *mut darray, ctx: &Context, lexers: &Lexers, tokens: &[Tok]) {
    // SAFETY: the caller guarantees the darray.
    unsafe {
        darray_free(array);
        for token in tokens {
            let token = ctx.to_c(lexers, *token);
            darray_push_back_array(
                size_of::<cf_token>(),
                array,
                ptr::from_ref(&token).cast(),
                1,
            );
        }
    }
}

/// Adds the safe core's diagnostics to `pp->ed`.
///
/// # Safety
///
/// `pp` must be valid; `ctx` must describe the lexers the diagnostics came
/// from, and their file strings must outlive the error list.
unsafe fn write_diagnostics(
    pp: *mut cf_preprocessor,
    ctx: &Context,
    lexers: &Lexers,
    diagnostics: &[Diagnostic],
) {
    // SAFETY: the caller guarantees the preprocessor.
    unsafe {
        let ed = (*pp).ed;
        if ed.is_null() {
            return;
        }
        for diagnostic in diagnostics {
            let file = ctx
                .backing
                .iter()
                .zip(lexers.list.iter())
                .find_map(|(backing, lexer)| match *backing {
                    LexerBacking::Real(pointer)
                        if !pointer.is_null() && lexer.file == diagnostic.file =>
                    {
                        Some((*pointer).file.cast_const())
                    }
                    _ => None,
                })
                .unwrap_or(ptr::null());
            let message = nul_terminated(&diagnostic.message);
            error_data_add(
                ed,
                file,
                diagnostic.row,
                diagnostic.column,
                message.as_ptr().cast(),
                diagnostic.level,
            );
        }
    }
}

/// Builds the C lexers for the files this run included, the way
/// `cf_include_file` did: `cf_lexer_init` + `cf_lexer_lex` per file,
/// appended to `pp->dependencies` in the order the core created them (a
/// file's lexer goes in after the lexers of the files it included).
///
/// # Safety
///
/// `pp` must be valid and `ctx` must hold its lexers.
unsafe fn create_dependencies(
    pp: *mut cf_preprocessor,
    ctx: &mut Context,
    lexers: &Lexers,
    dependencies: &[usize],
) {
    let first_new = ctx.backing.len();
    let created: Vec<usize> = dependencies
        .iter()
        .copied()
        .filter(|&index| index >= first_new)
        .collect();
    if created.is_empty() {
        return;
    }
    // SAFETY: the caller guarantees the preprocessor.
    unsafe {
        let field = addr_of_mut!((*pp).dependencies);
        let old = (*field).num;
        // Resize once, then lex each element where it stays: a later push
        // would move the lexers under the token `lex` pointers.
        darray_resize(size_of::<cf_lexer>(), field, old + created.len());
        ctx.backing
            .resize(lexers.list.len(), LexerBacking::Real(ptr::null()));
        for (offset, index) in created.into_iter().enumerate() {
            let element = (*field).array.cast::<cf_lexer>().add(old + offset);
            cf_lexer_init(element);
            let path = nul_terminated(&lexers.list[index].file);
            let text = nul_terminated(&lexers.list[index].source);
            cf_lexer_lex(element, text.as_ptr().cast(), path.as_ptr().cast());
            ctx.backing[index] = LexerBacking::Real(element.cast_const());
        }
    }
}

/// # Safety
///
/// `pp` must be valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cf_preprocessor_init(pp: *mut cf_preprocessor) {
    // SAFETY: `pp` is valid for writes; every field is written.
    unsafe {
        pp.write(cf_preprocessor {
            lex: ptr::null_mut(),
            ed: ptr::null_mut(),
            defines: darray {
                array: ptr::null_mut(),
                num: 0,
                capacity: 0,
            },
            sys_include_dirs: darray {
                array: ptr::null_mut(),
                num: 0,
                capacity: 0,
            },
            dependencies: darray {
                array: ptr::null_mut(),
                num: 0,
                capacity: 0,
            },
            tokens: darray {
                array: ptr::null_mut(),
                num: 0,
                capacity: 0,
            },
            ignore_state: false,
        });
    }
}

/// # Safety
///
/// `pp` must point to a preprocessor initialized with
/// [`cf_preprocessor_init`] and not freed yet.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cf_preprocessor_free(pp: *mut cf_preprocessor) {
    // SAFETY: the caller guarantees the preprocessor owns its arrays.
    unsafe {
        let defines = addr_of_mut!((*pp).defines);
        free_defs(defines);
        let dirs = addr_of_mut!((*pp).sys_include_dirs);
        if !(*dirs).array.is_null() && (*dirs).num != 0 {
            let strings =
                slice::from_raw_parts_mut((*dirs).array.cast::<*mut c_char>(), (*dirs).num);
            for string in strings.iter() {
                super::darray::bfree((*string).cast());
            }
        }
        darray_free(dirs);
        let dependencies = addr_of_mut!((*pp).dependencies);
        if !(*dependencies).array.is_null() && (*dependencies).num != 0 {
            let lexers = slice::from_raw_parts_mut(
                (*dependencies).array.cast::<cf_lexer>(),
                (*dependencies).num,
            );
            for lexer in lexers.iter_mut() {
                super::cf_tokenizer::cf_lexer_free(lexer);
            }
        }
        darray_free(dependencies);
        darray_free(addr_of_mut!((*pp).tokens));
        (*pp).lex = ptr::null_mut();
        (*pp).ed = ptr::null_mut();
        (*pp).ignore_state = false;
    }
}

/// # Safety
///
/// `pp` must be valid; `lex` must be a live lexer whose tokens the caller
/// keeps alive for as long as the preprocessed tokens point into them.
/// `ed` must be initialized, or null to drop diagnostics.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cf_preprocess(
    pp: *mut cf_preprocessor,
    lex: *mut cf_lexer,
    ed: *mut error_data,
) -> bool {
    // SAFETY: the caller guarantees the pointers.
    unsafe {
        if pp.is_null() || lex.is_null() {
            return false;
        }
        // C returns before preprocess when the lexer never lexed: `cf_lexer_get_tokens`
        // hands back a null array.
        if (*lex).tokens.array.is_null() {
            return false;
        }
        (*pp).ed = ed;
        (*pp).lex = lex;

        let mut ctx = Context::new(pp);
        let mut core = Preprocessor::new();
        core.lex = 0;
        core.ignore_state = (*pp).ignore_state;
        core.defines = ctx.defs(&(*pp).defines);
        core.tokens = ctx.tokens(&(*pp).tokens);

        let mut lexers = ctx.lexers.clone();
        let result = core.preprocess(&mut lexers, &mut OsFiles);

        create_dependencies(pp, &mut ctx, &lexers, &core.dependencies);
        write_defs(pp, &ctx, &lexers, &core.defines);
        write_tokens(addr_of_mut!((*pp).tokens), &ctx, &lexers, &core.tokens);
        write_diagnostics(pp, &ctx, &lexers, &core.diagnostics);
        (*pp).ignore_state = core.ignore_state;
        result
    }
}

/// # Safety
///
/// `pp` must be valid and `def` must point to an initialized `struct cf_def`
/// whose tokens point into live lexers. C takes ownership by copying.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cf_preprocessor_add_def(pp: *mut cf_preprocessor, def: *mut cf_def) {
    // SAFETY: the caller guarantees the pointers.
    unsafe {
        if pp.is_null() || def.is_null() {
            return;
        }
        let mut ctx = Context::new(pp);
        let mut core = Preprocessor::new();
        core.lex = 0;
        core.defines = ctx.defs(&(*pp).defines);
        let incoming = ctx.def(&*def);
        // C transfers ownership of `def`'s darrays to `pp->defines`; release
        // the incoming buffers because `write_defs` allocates fresh arrays.
        darray_free(addr_of_mut!((*def).params));
        darray_free(addr_of_mut!((*def).tokens));
        core.add_def(incoming, &ctx.lexers);

        let lexers = ctx.lexers.clone();
        write_defs(pp, &ctx, &lexers, &core.defines);
        write_diagnostics(pp, &ctx, &lexers, &core.diagnostics);
    }
}

/// # Safety
///
/// `pp` must be valid and `def_name` a NUL-terminated string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cf_preprocessor_remove_def(
    pp: *mut cf_preprocessor,
    def_name: *const c_char,
) {
    // SAFETY: the caller guarantees the pointers.
    unsafe {
        if pp.is_null() || def_name.is_null() {
            return;
        }
        let name = CStr::from_ptr(def_name).to_bytes();
        let mut ctx = Context::new(pp);
        let mut core = Preprocessor::new();
        core.lex = 0;
        core.defines = ctx.defs(&(*pp).defines);
        core.remove_def(name, &ctx.lexers);

        let lexers = ctx.lexers.clone();
        write_defs(pp, &ctx, &lexers, &core.defines);
        write_diagnostics(pp, &ctx, &lexers, &core.diagnostics);
    }
}
