//! Safe core for `libobs/util/cf-lexer.c`: the C-family preprocessor
//! (`cf_preprocessor_init`, `cf_preprocess`, `cf_preprocessor_add_def` and
//! `cf_preprocessor_remove_def`), the last of the file's units after the
//! tokenizer and the parser (#1499).
//!
//! RED: the shapes the port needs, with every step unimplemented.

use crate::cf_tokenizer::{CfLexed, CfTokenType};

/// The one-byte filler text C keeps in the file-static `space_filler`.
pub const FILLER: &[u8] = b" ";

/// Which buffer a [`Span`] indexes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Space {
    /// A lexer's input text (`unmerged_str`).
    Source,
    /// A lexer's reformatted text, spliced lines merged and comments to one
    /// space (`str`).
    Reformatted,
    /// [`FILLER`], the space the preprocessor inserts between insertions.
    Filler,
}

/// A token's text, as a range in one of the buffers of its lexer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub space: Space,
    pub start: usize,
    pub len: usize,
}

impl Span {
    pub fn filler() -> Span {
        todo!()
    }
}

/// A `struct cf_token`: `lex` indexes [`Lexers::list`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tok {
    pub lex: usize,
    pub text: Span,
    pub unmerged: Span,
    pub ty: CfTokenType,
}

impl Tok {
    pub fn end(lex: usize) -> Tok {
        todo!()
    }
}

/// A lexed source: `struct cf_lexer`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lexer {
    /// The path the preprocessor reports, and the key its `#include` cache
    /// compares.
    pub file: Vec<u8>,
    /// The text as read.
    pub source: Vec<u8>,
    /// The tokenizer's view: tokens and the reformatted text.
    pub lexed: CfLexed,
}

impl Lexer {
    pub fn new(file: &[u8], source: &[u8]) -> Lexer {
        todo!()
    }

    pub fn text(&self, span: Span) -> &[u8] {
        todo!()
    }

    pub fn c_string(&self, span: Span) -> &[u8] {
        todo!()
    }

    pub fn position(&self, start: usize) -> (u32, u32) {
        todo!()
    }
}

/// The lexers one preprocessing run walks: the main one, then the
/// `#include`d files it depends on.
#[derive(Clone, Debug, Default)]
pub struct Lexers {
    pub list: Vec<Lexer>,
}

impl Lexers {
    pub fn text(&self, token: Tok) -> &[u8] {
        todo!()
    }
}

/// A `struct cf_def`: one `#define`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Def {
    pub name: Tok,
    /// The parameters of a function-like macro, in order.
    pub params: Vec<Tok>,
    pub tokens: Vec<Tok>,
    pub is_macro: bool,
}

impl Def {
    pub fn new() -> Def {
        todo!()
    }
}

/// One `error_data_add` the run made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    pub file: Vec<u8>,
    pub row: u32,
    pub column: u32,
    pub message: Vec<u8>,
    pub level: i32,
}

/// Reads an `#include`d file by path: `os_fopen` plus `os_fread_utf8` in C.
pub trait IncludeFiles {
    fn read(&mut self, path: &[u8]) -> Option<Vec<u8>>;
}

/// The preprocessor state C keeps in `struct cf_preprocessor`.
#[derive(Clone, Debug, Default)]
pub struct Preprocessor {
    /// Index in [`Lexers::list`] of the stream being preprocessed.
    pub lex: usize,
    pub defines: Vec<Def>,
    pub sys_include_dirs: usize,
    /// Indices of the lexers `#include` created, in the order C pushes them
    /// into its `dependencies` array.
    pub dependencies: Vec<usize>,
    pub tokens: Vec<Tok>,
    pub ignore_state: bool,
    pub diagnostics: Vec<Diagnostic>,
}

impl Preprocessor {
    pub fn new() -> Preprocessor {
        todo!()
    }

    /// `cf_preprocess`: runs the preprocessor over `lexers.list[0]`, whose
    /// tokens are already lexed.
    pub fn preprocess(&mut self, lexers: &mut Lexers, files: &mut dyn IncludeFiles) -> bool {
        todo!()
    }

    /// `cf_preprocessor_add_def`: a later `#define` of the same name replaces
    /// the earlier one, with the C's two warnings.
    pub fn add_def(&mut self, def: Def, lexers: &Lexers) {
        todo!()
    }

    /// `cf_preprocessor_remove_def`.
    pub fn remove_def(&mut self, name: &[u8], lexers: &Lexers) {
        todo!()
    }
}

/// `enum cf_token_type` from its C value; anything else reads as
/// [`CfTokenType::None`], which ends a walk the way C's own tests do.
pub fn token_type(raw: i32) -> CfTokenType {
    todo!()
}

/// `sscanf(text, "%i", &value)`.
pub fn parse_c_int(text: &[u8]) -> Option<i32> {
    todo!()
}
