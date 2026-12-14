//! Oracle bindings for `libobs/util/cf-lexer.c`: the cf preprocessor.
//!
//! The C implementation is compiled by `oracle/decl.c`, which includes
//! `util/cf-lexer.c.h` with every exported name renamed to `oracle_*` (the
//! decl oracle runs on it). `oracle/cf_preprocessor.c` adds the struct
//! layouts of `util/cf-lexer.h`, so this crate measures them the way the C
//! compiler does and does not depend on `obs-util`.

use super::cf_tokenizer::{OracleCfLexer, OracleCfToken};
use super::darray::OracleDarray;
use super::lexer::OracleErrorData;

/// Independent declaration of `struct cf_def`.
#[repr(C)]
#[derive(Debug)]
pub struct OracleCfDef {
    pub name: OracleCfToken,
    pub params: OracleDarray,
    pub tokens: OracleDarray,
    pub macro_: bool,
}

/// Independent declaration of `struct cf_preprocessor`.
#[repr(C)]
#[derive(Debug)]
pub struct OracleCfPreprocessor {
    pub lex: *mut OracleCfLexer,
    pub ed: *mut OracleErrorData,
    pub defines: OracleDarray,
    pub sys_include_dirs: OracleDarray,
    pub dependencies: OracleDarray,
    pub tokens: OracleDarray,
    pub ignore_state: bool,
}

unsafe extern "C" {
    pub fn oracle_cf_preprocessor_init(pp: *mut OracleCfPreprocessor);
    pub fn oracle_cf_preprocessor_free(pp: *mut OracleCfPreprocessor);
    pub fn oracle_cf_preprocess(
        pp: *mut OracleCfPreprocessor,
        lex: *mut OracleCfLexer,
        ed: *mut OracleErrorData,
    ) -> bool;
    pub fn oracle_cf_preprocessor_add_def(pp: *mut OracleCfPreprocessor, def: *mut OracleCfDef);

    pub fn oracle_cf_preprocessor_size() -> usize;
    pub fn oracle_cf_preprocessor_align() -> usize;
    pub fn oracle_cf_preprocessor_offset_lex() -> usize;
    pub fn oracle_cf_preprocessor_offset_ed() -> usize;
    pub fn oracle_cf_preprocessor_offset_defines() -> usize;
    pub fn oracle_cf_preprocessor_offset_sys_include_dirs() -> usize;
    pub fn oracle_cf_preprocessor_offset_dependencies() -> usize;
    pub fn oracle_cf_preprocessor_offset_tokens() -> usize;
    pub fn oracle_cf_preprocessor_offset_ignore_state() -> usize;
    pub fn oracle_cf_def_size() -> usize;
    pub fn oracle_cf_def_align() -> usize;
    pub fn oracle_cf_def_offset_name() -> usize;
    pub fn oracle_cf_def_offset_params() -> usize;
    pub fn oracle_cf_def_offset_tokens() -> usize;
    pub fn oracle_cf_def_offset_macro() -> usize;
}
