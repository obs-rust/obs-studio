//! Safe core for `libobs/util/cf-lexer.c`: the C-family preprocessor
//! (`cf_preprocessor_init`, `cf_preprocess`, `cf_preprocessor_add_def` and
//! `cf_preprocessor_remove_def`), the last of the file's units after the
//! tokenizer and the parser (#1499).
//!
//! The preprocessor applies `#include`, `#define`/`#undef` and
//! `#ifdef`/`#ifndef`/`#if`/`#elif`/`#else`/`#endif` to a lexed token stream.
//! Tokens here are offsets into a lexer's source and reformatted text, the
//! way the tokenizer port models them; the shim turns them back into the C
//! pointers the effect parser and the shader parser walk.
//!
//! The walk over defines, macro arguments and conditional blocks keeps its
//! state on the heap ([`Walk`], [`Block`]), so the nesting depth of a source
//! is bounded by memory, not by the thread's stack (#6500). Only `#include`
//! recurses, and each of its levels needs a file of its own (#6524).
//!
//! Intentional difference, in a read C leaves undefined: C reads the first
//! byte of a token's text even when the token is the end-of-stream marker
//! with a null string; the port reads NUL there and never dereferences the
//! marker, which C itself only reaches through `next_token`'s space/tab loop.

use crate::cf_tokenizer::{CfLexed, CfTokenType, cf_lex};
use crate::lexer::str_offset_in;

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
    pub const fn filler() -> Span {
        Span {
            space: Space::Filler,
            start: 0,
            len: FILLER.len(),
        }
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
    /// The end-of-stream marker: `type` NONE, no text.
    pub const fn end(lex: usize) -> Tok {
        Tok {
            lex,
            text: Span {
                space: Space::Filler,
                start: 0,
                len: 0,
            },
            unmerged: Span {
                space: Space::Filler,
                start: 0,
                len: 0,
            },
            ty: CfTokenType::None,
        }
    }
}

/// A lexed source: `struct cf_lexer`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lexer {
    /// The path the preprocessor reports, and the key its `#include` cache
    /// matches on. Empty for an unnamed lexer.
    pub file: Vec<u8>,
    /// The input text, without its NUL.
    pub source: Vec<u8>,
    /// The tokenizer's output.
    pub lexed: CfLexed,
}

impl Lexer {
    pub fn new(file: &[u8], source: &[u8]) -> Lexer {
        Lexer {
            file: file.to_vec(),
            source: source.to_vec(),
            lexed: cf_lex(source),
        }
    }

    /// The bytes of `span`, or the empty slice when it runs past its buffer
    /// (C would read whatever follows).
    pub fn text(&self, span: Span) -> &[u8] {
        let (buffer, start) = match span.space {
            Space::Source => (self.source.as_slice(), span.start),
            Space::Reformatted => (self.lexed.reformatted.as_slice(), span.start),
            Space::Filler => return &FILLER[..span.len.min(FILLER.len())],
        };
        buffer
            .get(start..start.saturating_add(span.len))
            .unwrap_or(&[])
    }

    /// The bytes from `span` to the end of its buffer, the way a C string
    /// starting at the token reads: `dstr_safe_printf` copies until the NUL,
    /// which for a token is the end of the text it points into.
    pub fn c_string(&self, span: Span) -> &[u8] {
        let (buffer, start) = match span.space {
            Space::Source => (self.source.as_slice(), span.start),
            Space::Reformatted => (self.lexed.reformatted.as_slice(), span.start),
            Space::Filler => return &FILLER[..span.len.min(FILLER.len())],
        };
        buffer.get(start..).unwrap_or(&[])
    }

    /// The row and column C reports for the byte at `start`: 1-based, a
    /// newline moving to the next row.
    pub fn position(&self, start: usize) -> (u32, u32) {
        str_offset_in(&self.source, start)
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
        self.list
            .get(token.lex)
            .map_or(&[][..], |lexer| lexer.text(token.text))
    }

    fn c_string(&self, token: Tok) -> &[u8] {
        self.list
            .get(token.lex)
            .map_or(&[][..], |lexer| lexer.c_string(token.text))
    }

    fn first_byte(&self, token: Tok) -> u8 {
        self.text(token).first().copied().unwrap_or(0)
    }
}

/// A `struct cf_def`: one `#define`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Def {
    pub name: Tok,
    pub params: Vec<Tok>,
    pub tokens: Vec<Tok>,
    /// The definition is function-like: its body is expanded with arguments.
    pub is_macro: bool,
}

impl Def {
    pub fn new() -> Def {
        Def {
            name: Tok::end(0),
            params: Vec::new(),
            tokens: Vec::new(),
            is_macro: false,
        }
    }
}

impl Default for Def {
    fn default() -> Def {
        Def::new()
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
    /// `sys_include_dirs`: kept for the shim, which owns the strings; the
    /// preprocessor skips `<...>` includes without looking here (C does).
    pub sys_include_dirs: usize,
    /// Indices of the lexers `#include` created, in the order C pushes them
    /// into its `dependencies` array.
    pub dependencies: Vec<usize>,
    pub tokens: Vec<Tok>,
    pub ignore_state: bool,
    pub diagnostics: Vec<Diagnostic>,
    /// Indices in [`Self::defines`] of the defines whose values are being
    /// expanded, outermost first. A name in this list is not expanded again
    /// (#6525, the C rule), so a define that refers to itself stops.
    expanding: Vec<usize>,
    /// Paths of the files being included, outermost first. A file in this
    /// list is not included again (#6524), so a file that includes itself
    /// stops.
    including: Vec<Vec<u8>>,
}

/// A walk over one token stream, C's `struct cf_token **p_cur_token`.
struct Cursor {
    tokens: Vec<Tok>,
    pos: usize,
}

impl Cursor {
    fn new(tokens: Vec<Tok>) -> Cursor {
        Cursor { tokens, pos: 0 }
    }

    fn current(&self) -> Tok {
        self.tokens.get(self.pos).copied().unwrap_or(Tok::end(0))
    }

    fn advance(&mut self) {
        self.pos = self.pos.saturating_add(1);
    }

    /// `cur_token++` on a pointer that may step onto the terminator.
    fn skip(&mut self) {
        self.advance();
    }

    /// `cf_walk_pop`: goes on after the token that named a define or an
    /// argument, but never past an end marker. A macro use whose `(` is
    /// missing at the very end of a stream leaves the cursor on one (#6523).
    fn step_past_name(&mut self) {
        if self.current().ty != CfTokenType::None {
            self.advance();
        }
    }
}

/// The saved arguments of one function-like macro use.
#[derive(Clone, Debug, PartialEq, Eq)]
struct MacroParam {
    name: Tok,
    tokens: Vec<Tok>,
}

impl MacroParam {
    fn new() -> MacroParam {
        MacroParam {
            name: Tok::end(0),
            tokens: Vec::new(),
        }
    }
}

/// What a [`Walk`] does next. The variants are the points a call of C's
/// recursive functions can be at while a nested expansion runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    /// `cf_preprocess_unwrap_param`: copy the tokens of a saved argument.
    Param,
    /// `cf_preprocess_save_macro_params`: read the `(` of a macro use.
    Args,
    /// Start the next argument.
    ArgBegin,
    /// `cf_preprocess_save_macro_param`: collect the argument's tokens.
    Arg,
    /// Read the `,` or `)` after the argument.
    ArgEnd,
    /// `cf_preprocess_unwrap_define`: expand the define's body.
    Value,
}

/// One define or macro argument being expanded.
struct Walk {
    phase: Phase,
    /// The walk whose `body` named this define or argument, or `None` for
    /// the tokens [`Preprocessor::addtoken`] was called on.
    at: Option<usize>,
    /// The walk whose `arg` gets the tokens, or `None` for the output.
    dst: Option<usize>,
    /// The walk whose `params` apply to the tokens at `at`.
    outer_params: Option<usize>,
    base: Tok,
    /// The argument's tokens ([`Phase::Param`]) or the define's.
    body: Cursor,
    /// The define, unless this is an argument.
    def_index: usize,
    /// The saved arguments of this macro use.
    params: Vec<MacroParam>,
    /// The argument being collected, and the number of those started.
    arg: MacroParam,
    count: usize,
    brace_count: usize,
}

/// The expansion of one token: the cursor and output it was called with, and
/// the walks in progress, innermost last. A walk only refers to walks before
/// it, so the indices stay valid.
struct Walker<'a> {
    cursor: &'a mut Cursor,
    out: &'a mut Vec<Tok>,
    walks: Vec<Walk>,
}

impl Walker<'_> {
    fn cursor(&mut self, at: Option<usize>) -> &mut Cursor {
        match at {
            Some(index) => &mut self.walks[index].body,
            None => self.cursor,
        }
    }

    fn dst(&mut self, dst: Option<usize>) -> &mut Vec<Tok> {
        match dst {
            Some(index) => &mut self.walks[index].arg.tokens,
            None => self.out,
        }
    }

    /// The saved argument `name` refers to inside the walk at `params`.
    fn param(&self, lexers: &Lexers, params: Option<usize>, name: &[u8]) -> Option<&MacroParam> {
        self.walks[params?]
            .params
            .iter()
            .find(|param| lexers.text(param.name) == name)
    }
}

/// An open `#if`/`#ifdef`/`#ifndef` block.
struct Block {
    /// The condition of the last `#if`/`#ifdef`/`#ifndef`/`#elif`.
    is_true: bool,
    /// `ignore_state` outside the block.
    outer_ignore: bool,
    /// The block is in its last branch: an `#else`, or an `#elif` after the
    /// branch that was taken. The next closing directive ends the block,
    /// whichever it is.
    last_branch: bool,
}

impl Preprocessor {
    pub fn new() -> Preprocessor {
        Preprocessor::default()
    }

    /// `cf_preprocess`: preprocess `self.lex`'s tokens into [`Self::tokens`].
    ///
    /// Returns `false` when the lexer found an unterminated block comment,
    /// which is what C returns through `lex->unexpected_eof`. The caller
    /// returns `false` before reaching here when the lexer never ran (its
    /// token array is null), as C does.
    pub fn preprocess(&mut self, lexers: &mut Lexers, files: &mut dyn IncludeFiles) -> bool {
        let main = self.lex;
        let unexpected_eof = lexers
            .list
            .get(main)
            .is_some_and(|lexer| lexer.lexed.unexpected_eof);
        let tokens: Vec<Tok> = match lexers.list.get(main) {
            Some(lexer) => lexer
                .lexed
                .tokens
                .iter()
                .map(|token| Tok {
                    lex: main,
                    text: Span {
                        space: Space::Reformatted,
                        start: token.str_start,
                        len: token.str_len,
                    },
                    unmerged: Span {
                        space: Space::Source,
                        start: token.unmerged_start,
                        len: token.unmerged_len,
                    },
                    ty: token.kind,
                })
                .collect(),
            None => return false,
        };
        let mut cursor = Cursor::new(tokens);
        self.preprocess_tokens(lexers, files, &mut cursor);
        self.tokens.push(cursor.current());
        !unexpected_eof
    }

    /// `cf_preprocessor_add_def`: replace a definition of the same name,
    /// warning about both, or append.
    pub fn add_def(&mut self, def: Def, lexers: &Lexers) {
        let name: Vec<u8> = lexers.text(def.name).to_vec();
        match self
            .defines
            .iter()
            .position(|existing| lexers.text(existing.name) == name)
        {
            Some(index) => {
                let previous = self.defines[index].name;
                self.warning(lexers, def.name, b"Token $1 already defined", Some(&name));
                self.warning(
                    lexers,
                    previous,
                    b"Previous definition of $1 is here",
                    Some(&name),
                );
                self.defines[index] = def;
            }
            None => self.defines.push(def),
        }
    }

    /// `cf_preprocessor_remove_def`.
    pub fn remove_def(&mut self, name: &[u8], lexers: &Lexers) {
        self.remove_def_by_name(lexers, name);
    }

    fn remove_def_by_name(&mut self, lexers: &Lexers, name: &[u8]) {
        if let Some(index) = self.get_def_index(lexers, name) {
            self.defines.remove(index);
        }
    }

    fn get_def_index(&self, lexers: &Lexers, name: &[u8]) -> Option<usize> {
        self.defines
            .iter()
            .position(|def| lexers.text(def.name) == name)
    }

    fn get_def(&self, lexers: &Lexers, name: &[u8]) -> Option<&Def> {
        self.defines
            .iter()
            .find(|def| lexers.text(def.name) == name)
    }

    /// `go_to_newline`.
    fn go_to_newline(&self, lexers: &Lexers, cursor: &mut Cursor) -> bool {
        while {
            let ty = cursor.current().ty;
            ty != CfTokenType::Newline && ty != CfTokenType::None
        } {
            cursor.advance();
        }
        let _ = lexers;
        cursor.current().ty != CfTokenType::None
    }

    /// `next_token`: step past the current token, and (for a directive line)
    /// past the spaces and tabs after it.
    fn next_token(&self, cursor: &mut Cursor, preprocessor: bool) -> bool {
        if cursor.current().ty != CfTokenType::None {
            cursor.advance();
        }
        // C's loop condition is `type == SPACETAB && (preprocessor ||
        // type == NEWLINE)`, whose second disjunct cannot hold for a space or
        // tab: it skips only on a preprocessor line.
        while preprocessor && is_space_tab(cursor.current()) {
            cursor.advance();
        }
        cursor.current().ty != CfTokenType::None
    }

    /// `cf_gettokenoffset` plus `cf_addew`: the position is the token's
    /// unmerged offset in its own file (see the module note on C's own-file
    /// subtraction).
    fn diagnostic(
        &mut self,
        lexers: &Lexers,
        token: Tok,
        message: &[u8],
        level: i32,
        values: [Option<&[u8]>; 3],
    ) {
        let (file, row, column) = match lexers.list.get(token.lex) {
            Some(lexer) => {
                let start = match token.unmerged.space {
                    Space::Source => token.unmerged.start,
                    _ => 0,
                };
                let (row, column) = lexer.position(start);
                (lexer.file.clone(), row, column)
            }
            None => (Vec::new(), 1, 1),
        };
        let mut text = Vec::with_capacity(message.len());
        let mut index = 0;
        while index < message.len() {
            let rest = &message[index..];
            if rest.len() >= 2 && rest[0] == b'$' && (b'1'..=b'3').contains(&rest[1]) {
                let value = values[(rest[1] - b'1') as usize];
                if let Some(value) = value {
                    text.extend_from_slice(value);
                }
                index += 2;
            } else {
                text.push(message[index]);
                index += 1;
            }
        }
        self.diagnostics.push(Diagnostic {
            file,
            row,
            column,
            message: text,
            level,
        });
    }

    fn error(&mut self, lexers: &Lexers, token: Tok, message: &[u8], values: [Option<&[u8]>; 3]) {
        self.diagnostic(lexers, token, message, 0, values);
    }

    fn warning(&mut self, lexers: &Lexers, token: Tok, message: &[u8], value: Option<&[u8]>) {
        self.diagnostic(lexers, token, message, 1, [value, None, None]);
    }

    fn error_expecting(&mut self, lexers: &Lexers, token: Tok, expecting: &[u8]) {
        self.error(lexers, token, b"Expected $1", [Some(expecting), None, None]);
    }

    fn error_expected_newline(&mut self, lexers: &Lexers, token: Tok) {
        self.error(
            lexers,
            token,
            b"Unexpected token after preprocessor, expected newline",
            [None; 3],
        );
    }

    fn error_unexpected_endif_eof(&mut self, lexers: &Lexers, token: Tok) {
        self.error(
            lexers,
            token,
            b"Unexpected end of file before #endif",
            [None; 3],
        );
    }

    fn error_unexpected_eof(&mut self, lexers: &Lexers, token: Tok) {
        self.error(lexers, token, b"Unexpected end of file", [None; 3]);
    }

    /// `insert_path`: prefix `file` with the directory of the including
    /// file, when that file has a `/` in it.
    fn insert_path(&self, lexers: &Lexers, file: &mut Vec<u8>) {
        let Some(lexer) = lexers.list.get(self.lex) else {
            return;
        };
        let Some(slash) = lexer.file.iter().rposition(|&byte| byte == b'/') else {
            return;
        };
        let mut path = Vec::with_capacity(file.len() + slash + 1);
        path.extend_from_slice(&lexer.file[..=slash]);
        path.extend_from_slice(file);
        *file = path;
    }

    /// `cf_include_file`: run the preprocessor on an included file's tokens,
    /// reusing the tokens of an earlier include of the same path.
    fn include_file(&mut self, lexers: &mut Lexers, files: &mut dyn IncludeFiles, file_token: Tok) {
        let mut path: Vec<u8> = lexers.text(file_token).to_vec();
        // C drops the quotes with `dstr_mid(&str_file, &str_file, 1, len - 2)`.
        if path.len() >= 2 {
            path = path[1..path.len() - 1].to_vec();
        } else {
            path.clear();
        }
        self.insert_path(lexers, &mut path);

        // Skipped without an error, like a name inside its own expansion.
        if self.including.contains(&path) {
            return;
        }

        if let Some(index) = self
            .dependencies
            .iter()
            .copied()
            // C reads an empty file again: its lexer has no file name.
            .find(|&i| lexers.list[i].file == path && !lexers.list[i].source.is_empty())
        {
            self.include_tokens(lexers, files, path, index);
            return;
        }

        let Some(text) = files.read(&path) else {
            let value = lexers.c_string(file_token).to_vec();
            self.error(
                lexers,
                file_token,
                b"Could not open file '$1'",
                [Some(&value), None, None],
            );
            return;
        };

        let index = lexers.list.len();
        lexers.list.push(Lexer::new(&path, &text));
        self.include_tokens(lexers, files, path, index);
        self.dependencies.push(index);
    }

    /// Runs the preprocessor on the tokens of the lexer at `index`, with
    /// `path` in the list of files being included.
    fn include_tokens(
        &mut self,
        lexers: &mut Lexers,
        files: &mut dyn IncludeFiles,
        path: Vec<u8>,
        index: usize,
    ) {
        self.including.push(path);
        let mut cursor = Cursor::new(tokens_of_lexer(lexers, index));
        self.preprocess_tokens(lexers, files, &mut cursor);
        self.including.pop();
    }

    fn preprocess_include(
        &mut self,
        lexers: &mut Lexers,
        files: &mut dyn IncludeFiles,
        cursor: &mut Cursor,
    ) {
        if self.ignore_state {
            self.go_to_newline(lexers, cursor);
            return;
        }
        self.next_token(cursor, true);

        if cursor.current().ty != CfTokenType::String {
            let token = cursor.current();
            self.error_expecting(lexers, token, b"string");
            self.go_to_newline(lexers, cursor);
            return;
        }

        let text = lexers.text(cursor.current()).to_vec();
        if is_sys_include(&text) {
            // C leaves system includes unimplemented.
        } else if is_loc_include(&text) {
            if !self.ignore_state {
                let token = cursor.current();
                self.include_file(lexers, files, token);
            }
        } else {
            let token = cursor.current();
            self.error(lexers, token, b"Invalid or incomplete string", [None; 3]);
            self.go_to_newline(lexers, cursor);
            return;
        }

        cursor.skip();
    }

    /// `cf_preprocess_macro_params`: read `(name, name, ...)` after the
    /// macro name.
    fn preprocess_macro_params(
        &mut self,
        lexers: &Lexers,
        def: &mut Def,
        cursor: &mut Cursor,
    ) -> bool {
        def.is_macro = true;
        loop {
            self.next_token(cursor, true);
            if cursor.current().ty != CfTokenType::Name {
                let token = cursor.current();
                self.error_expecting(lexers, token, b"identifier");
                self.go_to_newline(lexers, cursor);
                return false;
            }
            def.params.push(cursor.current());

            self.next_token(cursor, true);
            let token = cursor.current();
            let byte = lexers.first_byte(token);
            if token.ty != CfTokenType::Other || (byte != b',' && byte != b')') {
                self.error_expecting(lexers, token, b"',' or ')'");
                self.go_to_newline(lexers, cursor);
                return false;
            }
            if byte == b')' {
                break;
            }
        }
        self.next_token(cursor, true);
        true
    }

    /// `cf_preprocess_define`.
    fn preprocess_define(&mut self, lexers: &Lexers, cursor: &mut Cursor) {
        if self.ignore_state {
            self.go_to_newline(lexers, cursor);
            return;
        }

        let mut def = Def::new();

        self.next_token(cursor, true);
        if cursor.current().ty != CfTokenType::Name {
            let token = cursor.current();
            self.error_expecting(lexers, token, b"identifier");
            self.go_to_newline(lexers, cursor);
            return;
        }

        push_space(&mut def.tokens);
        def.name = cursor.current();

        if !self.next_token(cursor, true) {
            push_end(&mut def.tokens);
            push_space(&mut def.tokens);
            self.defines.push(def);
            return;
        }

        if lexers.first_byte(cursor.current()) == b'('
            && !self.preprocess_macro_params(lexers, &mut def, cursor)
        {
            return;
        }

        while {
            let ty = cursor.current().ty;
            ty != CfTokenType::Newline && ty != CfTokenType::None
        } {
            def.tokens.push(cursor.current());
            cursor.advance();
        }

        push_end(&mut def.tokens);
        push_space(&mut def.tokens);
        self.defines.push(def);
    }

    /// `cf_preprocess_undef`.
    fn preprocess_undef(&mut self, lexers: &mut Lexers, cursor: &mut Cursor) {
        if self.ignore_state {
            self.go_to_newline(lexers, cursor);
            return;
        }

        self.next_token(cursor, true);
        if cursor.current().ty != CfTokenType::Name {
            let token = cursor.current();
            self.error_expecting(lexers, token, b"identifier");
            self.go_to_newline(lexers, cursor);
            return;
        }

        let name = lexers.text(cursor.current()).to_vec();
        self.remove_def_by_name(lexers, &name);
        cursor.skip();
    }

    /// `cf_preprocess_subblock` up to its `cf_preprocess_tokens`: step into
    /// the branch after an `#ifdef`/`#ifndef`/`#if`/`#else`/`#elif`,
    /// ignoring it when `ignore`. Closes the block when the source ends here,
    /// without an error for this block, as C does.
    fn start_branch(&mut self, blocks: &mut Vec<Block>, ignore: bool, cursor: &mut Cursor) {
        if !self.next_token(cursor, true) {
            blocks.pop();
            return;
        }
        self.ignore_state |= ignore;
    }

    /// The first branch of an `#if`/`#ifdef`/`#ifndef`.
    fn open_block(&mut self, blocks: &mut Vec<Block>, is_true: bool, cursor: &mut Cursor) {
        blocks.push(Block {
            is_true,
            outer_ignore: self.ignore_state,
            last_branch: false,
        });
        self.start_branch(blocks, !is_true, cursor);
    }

    /// The `#else`, `#elif` or `#endif` that ends the branch of the innermost
    /// block: what `cf_preprocess_if` and `cf_preprocess_ifdef` do after
    /// `cf_preprocess_subblock` returns.
    fn end_branch(
        &mut self,
        lexers: &Lexers,
        blocks: &mut Vec<Block>,
        keyword: &[u8],
        cursor: &mut Cursor,
    ) {
        let Some(block) = blocks.last_mut() else {
            return;
        };
        self.ignore_state = block.outer_ignore;

        if block.last_branch || keyword == b"endif" {
            blocks.pop();
            cursor.skip();
        } else if keyword == b"else" || block.is_true {
            block.last_branch = true;
            let ignore = block.is_true;
            self.start_branch(blocks, ignore, cursor);
        } else if let Some(is_true) = self.if_condition(lexers, cursor) {
            block.is_true = is_true;
            self.start_branch(blocks, !is_true, cursor);
        } else {
            // C leaves the block at an `#elif` it cannot read.
            blocks.pop();
        }
    }

    /// The condition of `cf_preprocess_if`, for an `#if` or an `#elif`.
    /// `None` after an error, with the cursor at the end of the line.
    fn if_condition(&mut self, lexers: &Lexers, cursor: &mut Cursor) -> Option<bool> {
        let mut value_a = 0i32;
        let mut value_b = 0i32;

        self.next_token(cursor, true);
        if !self.if_value(lexers, cursor.current(), &mut value_a) {
            let token = cursor.current();
            self.error_expecting(lexers, token, b"identifier or number");
            self.go_to_newline(lexers, cursor);
            return None;
        }
        self.next_token(cursor, true);
        let is_true;
        if cursor.current().ty == CfTokenType::Newline {
            is_true = value_a != 0;
            self.retreat(cursor);
        } else {
            if cursor.current().ty != CfTokenType::Other {
                let token = cursor.current();
                self.error_expecting(lexers, token, b"comparator");
                self.go_to_newline(lexers, cursor);
                return None;
            }
            let mut comparator: Vec<u8> = lexers.text(cursor.current()).to_vec();
            cursor.advance();
            while cursor.current().ty == CfTokenType::Other {
                comparator.extend_from_slice(lexers.text(cursor.current()));
                cursor.advance();
            }
            self.retreat(cursor);
            self.next_token(cursor, true);
            if !self.if_value(lexers, cursor.current(), &mut value_b) {
                let token = cursor.current();
                self.error_expecting(lexers, token, b"identifier or number");
                self.go_to_newline(lexers, cursor);
                return None;
            }

            is_true = match comparator.as_slice() {
                b"==" => value_a == value_b,
                b">=" => value_a >= value_b,
                b"<=" => value_a <= value_b,
                b"!=" => value_a != value_b,
                b"<" => value_a < value_b,
                b">" => value_a > value_b,
                _ => {
                    let token = cursor.current();
                    self.error_expecting(lexers, token, b"comparator");
                    self.go_to_newline(lexers, cursor);
                    return None;
                }
            };
        }

        Some(is_true)
    }

    /// The condition of `cf_preprocess_ifdef`. `None` after an error.
    fn ifdef_condition(
        &mut self,
        lexers: &Lexers,
        ifnot: bool,
        cursor: &mut Cursor,
    ) -> Option<bool> {
        self.next_token(cursor, true);
        if cursor.current().ty != CfTokenType::Name {
            let token = cursor.current();
            self.error_expecting(lexers, token, b"identifier");
            self.go_to_newline(lexers, cursor);
            return None;
        }

        let name = lexers.text(cursor.current());
        Some(self.get_def(lexers, name).is_none() == ifnot)
    }

    fn retreat(&self, cursor: &mut Cursor) {
        cursor.pos = cursor.pos.saturating_sub(1);
    }

    /// `cf_preprocess_get_def_value`: the integer value of a name or number,
    /// following a define through further defines. A chain visits each
    /// define once, so one longer than the list is a cycle: no value.
    fn def_value<'a>(&'a self, lexers: &'a Lexers, mut name: &'a [u8]) -> Option<i32> {
        for _ in 0..self.defines.len() {
            let def = self.get_def(lexers, name)?;
            if def.is_macro {
                return None;
            }
            let token = *def
                .tokens
                .iter()
                .find(|token| token.ty != CfTokenType::SpaceTab)?;
            match token.ty {
                CfTokenType::Num => return parse_c_int(lexers.text(token)),
                CfTokenType::Name => name = lexers.text(token),
                _ => return None,
            }
        }
        None
    }

    /// The `(type == NAME && value) || (type == NUM && sscanf("%i"))` test.
    fn if_value(&self, lexers: &Lexers, token: Tok, value: &mut i32) -> bool {
        if token.ty == CfTokenType::Name
            && let Some(found) = self.def_value(lexers, lexers.text(token))
        {
            *value = found;
            return true;
        }
        if token.ty == CfTokenType::Num
            && let Some(found) = parse_c_int(lexers.text(token))
        {
            *value = found;
            return true;
        }
        false
    }

    /// `cf_preprocessor`: dispatch one directive.
    fn preprocessor(
        &mut self,
        lexers: &mut Lexers,
        files: &mut dyn IncludeFiles,
        blocks: &mut Vec<Block>,
        cursor: &mut Cursor,
    ) {
        let name = lexers.text(cursor.current()).to_vec();
        match name.as_slice() {
            b"include" => self.preprocess_include(lexers, files, cursor),
            b"define" => self.preprocess_define(lexers, cursor),
            b"undef" => self.preprocess_undef(lexers, cursor),
            b"ifdef" | b"ifndef" => {
                if let Some(is_true) = self.ifdef_condition(lexers, name == b"ifndef", cursor) {
                    self.open_block(blocks, is_true, cursor);
                }
            }
            b"if" => {
                if let Some(is_true) = self.if_condition(lexers, cursor) {
                    self.open_block(blocks, is_true, cursor);
                }
            }
            b"else" | b"elif" | b"endif" => {
                if blocks.is_empty() {
                    let token = cursor.current();
                    let message = [Some(name.as_slice()), None, None];
                    self.diagnostic(
                        lexers,
                        token,
                        b"#$1 outside of #if/#ifdef/#ifndef block",
                        0,
                        message,
                    );
                    cursor.advance();
                } else {
                    self.end_branch(lexers, blocks, &name, cursor);
                }
            }
            _ => {
                let ty = cursor.current().ty;
                if ty != CfTokenType::Newline && ty != CfTokenType::None {
                    cursor.advance();
                }
            }
        }
    }

    /// `cf_preprocess_addtoken`: copy one token to the output, expanding a
    /// define in its place.
    fn addtoken(&mut self, lexers: &Lexers, out: &mut Vec<Tok>, cursor: &mut Cursor) {
        if self.ignore_state {
            cursor.advance();
            return;
        }

        let base = cursor.current();
        let mut walker = Walker {
            cursor,
            out,
            walks: Vec::new(),
        };
        self.walk_token(lexers, &mut walker, None, None, base, None);
        while !walker.walks.is_empty() {
            self.walk_step(lexers, &mut walker);
        }
    }

    /// `cf_preprocess_addtoken` inside an expansion: copy the token at `at`
    /// to `dst`, or start the walk over the argument or define it names.
    fn walk_token(
        &mut self,
        lexers: &Lexers,
        walker: &mut Walker<'_>,
        at: Option<usize>,
        dst: Option<usize>,
        base: Tok,
        params: Option<usize>,
    ) {
        let token = walker.cursor(at).current();
        if token.ty == CfTokenType::Name {
            let name = lexers.text(token);
            let mut walk = Walk {
                phase: Phase::Param,
                at,
                dst,
                outer_params: params,
                base,
                body: Cursor::new(Vec::new()),
                def_index: 0,
                params: Vec::new(),
                arg: MacroParam::new(),
                count: 0,
                brace_count: 0,
            };
            if let Some(param) = walker.param(lexers, params, name) {
                walk.body = Cursor::new(param.tokens.clone());
                walker.walks.push(walk);
                return;
            }
            if let Some(def_index) = self.get_def_index(lexers, name)
                && !self.expanding.contains(&def_index)
            {
                let def = &self.defines[def_index];
                walk.body = Cursor::new(def.tokens.clone());
                walk.def_index = def_index;
                if def.is_macro {
                    walk.phase = Phase::Args;
                } else {
                    self.start_value(&mut walk);
                }
                walker.walks.push(walk);
                return;
            }
        }

        walker.dst(dst).push(token);
        walker.cursor(at).advance();
    }

    /// The arguments were saved in the caller's context, so a name stays
    /// expandable in its own arguments; only the value is walked with the
    /// define marked as being expanded.
    fn start_value(&mut self, walk: &mut Walk) {
        walk.phase = Phase::Value;
        self.expanding.push(walk.def_index);
    }

    /// One step of the innermost walk.
    fn walk_step(&mut self, lexers: &Lexers, walker: &mut Walker<'_>) {
        let top = walker.walks.len() - 1;
        let walk = &mut walker.walks[top];
        let (at, base) = (walk.at, walk.base);
        match walk.phase {
            Phase::Param | Phase::Value => {
                let value = walk.phase == Phase::Value;
                if walk.body.current().ty != CfTokenType::None {
                    let dst = walk.dst;
                    self.walk_token(lexers, walker, Some(top), dst, base, value.then_some(top));
                    return;
                }
                if value {
                    self.expanding.pop();
                }
                walker.walks.pop();
                walker.cursor(at).step_past_name();
            }
            Phase::Args => {
                let cursor = walker.cursor(at);
                self.next_token(cursor, false);
                let token = cursor.current();
                if token.ty != CfTokenType::Other || lexers.first_byte(token) != b'(' {
                    self.error_expecting(lexers, token, b"'('");
                    self.start_value(&mut walker.walks[top]);
                    return;
                }
                walker.walks[top].phase = Phase::ArgBegin;
            }
            Phase::ArgBegin => {
                walk.arg = MacroParam::new();
                push_space_base(&mut walk.arg.tokens, base);
                walk.count += 1;
                walk.brace_count = 0;
                walk.phase = Phase::Arg;
                walker.cursor(at).advance();
            }
            Phase::Arg => self.walk_arg(lexers, walker, top),
            Phase::ArgEnd => self.walk_arg_end(lexers, walker, top),
        }
    }

    /// `cf_preprocess_save_macro_param`: collect one token of an argument,
    /// keeping nested calls whole (`MACRO(f(1, 2), 3)` stops at the outer
    /// comma).
    fn walk_arg(&mut self, lexers: &Lexers, walker: &mut Walker<'_>, top: usize) {
        let at = walker.walks[top].at;
        let token = walker.cursor(at).current();
        let walk = &mut walker.walks[top];
        let ends = match lexers.first_byte(token) {
            _ if token.ty == CfTokenType::None => true,
            b')' | b',' if walk.brace_count == 0 => true,
            b'(' => {
                walk.brace_count += 1;
                false
            }
            b')' => {
                walk.brace_count -= 1;
                false
            }
            _ => false,
        };
        if ends {
            walk.phase = Phase::ArgEnd;
            return;
        }
        let (base, params) = (walk.base, walk.outer_params);
        self.walk_token(lexers, walker, at, Some(top), base, params);
    }

    /// The end of an argument in `cf_preprocess_save_macro_params`: the next
    /// argument follows, or the define's value.
    fn walk_arg_end(&mut self, lexers: &Lexers, walker: &mut Walker<'_>, top: usize) {
        let at = walker.walks[top].at;
        let token = walker.cursor(at).current();
        let walk = &mut walker.walks[top];
        if token.ty == CfTokenType::None {
            self.error_unexpected_eof(lexers, token);
        }
        push_space_base(&mut walk.arg.tokens, walk.base);
        push_end(&mut walk.arg.tokens);

        let byte = lexers.first_byte(token);
        if token.ty != CfTokenType::Other || (byte != b',' && byte != b')') {
            self.error_expecting(lexers, token, b"',' or ')'");
            self.start_value(walk);
            return;
        }

        let names = &self.defines[walk.def_index].params;
        let param_count = names.len();
        if let Some(&name) = names.get(walk.count - 1) {
            walk.arg.name = name;
            walk.params
                .push(core::mem::replace(&mut walk.arg, MacroParam::new()));
        }
        if byte == b',' {
            walk.phase = Phase::ArgBegin;
            return;
        }

        // C counts the empty argument of `F()` too, so a macro without
        // parameters always has this error.
        if walk.count != param_count {
            self.error(
                lexers,
                token,
                b"Mismatching number of macro parameters",
                [None; 3],
            );
        }
        self.start_value(walk);
    }

    /// `cf_preprocess_tokens`: the main walk. The open conditional blocks are
    /// a list, where upstream C calls itself for the branch of each one.
    fn preprocess_tokens(
        &mut self,
        lexers: &mut Lexers,
        files: &mut dyn IncludeFiles,
        cursor: &mut Cursor,
    ) {
        let mut blocks: Vec<Block> = Vec::new();
        let mut newline = true;
        let mut preprocessor_line = false;

        while cursor.current().ty != CfTokenType::None {
            if cursor.current().ty != CfTokenType::SpaceTab
                && cursor.current().ty != CfTokenType::Newline
            {
                if preprocessor_line {
                    let token = cursor.current();
                    self.error_expected_newline(lexers, token);
                    if !self.go_to_newline(lexers, cursor) {
                        break;
                    }
                }

                if newline && lexers.first_byte(cursor.current()) == b'#' {
                    self.next_token(cursor, true);
                    preprocessor_line = true;
                    self.preprocessor(lexers, files, &mut blocks, cursor);
                    continue;
                }

                newline = false;
            }

            if cursor.current().ty == CfTokenType::Newline {
                newline = true;
                preprocessor_line = false;
            } else if cursor.current().ty == CfTokenType::None {
                break;
            }

            let mut output = core::mem::take(&mut self.tokens);
            self.addtoken(lexers, &mut output, cursor);
            self.tokens = output;
        }

        // The source ended inside these blocks, innermost first.
        while let Some(block) = blocks.pop() {
            let token = cursor.current();
            self.error_unexpected_endif_eof(lexers, token);
            self.ignore_state = block.outer_ignore;
        }
    }
}

fn tokens_of_lexer(lexers: &Lexers, index: usize) -> Vec<Tok> {
    match lexers.list.get(index) {
        Some(lexer) => lexer
            .lexed
            .tokens
            .iter()
            .map(|token| Tok {
                lex: index,
                text: Span {
                    space: Space::Reformatted,
                    start: token.str_start,
                    len: token.str_len,
                },
                unmerged: Span {
                    space: Space::Source,
                    start: token.unmerged_start,
                    len: token.unmerged_len,
                },
                ty: token.kind,
            })
            .collect(),
        None => vec![Tok::end(0)],
    }
}

fn is_space_tab(token: Tok) -> bool {
    token.ty == CfTokenType::SpaceTab
}

fn is_sys_include(text: &[u8]) -> bool {
    text.len() >= 2 && text[0] == b'<' && text[text.len() - 1] == b'>'
}

fn is_loc_include(text: &[u8]) -> bool {
    text.len() >= 2 && text[0] == b'"' && text[text.len() - 1] == b'"'
}

fn push_space(tokens: &mut Vec<Tok>) {
    tokens.push(Tok {
        lex: 0,
        text: Span::filler(),
        unmerged: Span::filler(),
        ty: CfTokenType::SpaceTab,
    });
}

/// `append_space` with a `base` token: the inserted space takes the base
/// token's lexer and unmerged position, so an error on it lands where the
/// base token is.
fn push_space_base(tokens: &mut Vec<Tok>, base: Tok) {
    tokens.push(Tok {
        lex: base.lex,
        text: Span::filler(),
        unmerged: base.unmerged,
        ty: CfTokenType::SpaceTab,
    });
}

fn push_end(tokens: &mut Vec<Tok>) {
    tokens.push(Tok::end(0));
}
/// `enum cf_token_type` from its C value; anything else reads as
/// [`CfTokenType::None`], which ends a walk the way C's own tests do.
pub fn token_type(raw: i32) -> CfTokenType {
    match raw {
        1 => CfTokenType::Name,
        2 => CfTokenType::Num,
        3 => CfTokenType::SpaceTab,
        4 => CfTokenType::Newline,
        5 => CfTokenType::String,
        6 => CfTokenType::Other,
        _ => CfTokenType::None,
    }
}

/// C `isspace` in the C locale.
fn is_c_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r')
}

/// `sscanf(text, "%i", &value)`: optional leading whitespace and sign, then
/// `0x` hex, leading-`0` octal or decimal. The value saturates like a
/// `long` converted to `int`.
pub fn parse_c_int(text: &[u8]) -> Option<i32> {
    let mut index = 0;
    while index < text.len() && is_c_space(text[index]) {
        index += 1;
    }
    let mut negative = false;
    if index < text.len() && (text[index] == b'+' || text[index] == b'-') {
        negative = text[index] == b'-';
        index += 1;
    }
    let (radix, start) =
        if text.len() > index + 1 && text[index] == b'0' && (text[index + 1] | 0x20) == b'x' {
            (16u32, index + 2)
        } else if text.len() > index && text[index] == b'0' {
            (8u32, index)
        } else {
            (10u32, index)
        };
    let mut value: i64 = 0;
    let mut digits = 0usize;
    for &byte in &text[start..] {
        let digit = match byte {
            b'0'..=b'9' => u32::from(byte - b'0'),
            b'a'..=b'f' => u32::from(byte - b'a') + 10,
            b'A'..=b'F' => u32::from(byte - b'A') + 10,
            _ => break,
        };
        if digit >= radix {
            break;
        }
        value = value
            .saturating_mul(i64::from(radix))
            .saturating_add(i64::from(digit));
        digits += 1;
    }
    if digits == 0 {
        return None;
    }
    if negative {
        value = -value;
    }
    Some(value.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32)
}
