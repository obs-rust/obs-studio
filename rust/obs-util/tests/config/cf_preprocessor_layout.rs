//! Tier 2: the `#[repr(C)]` mirrors of `struct cf_preprocessor` and
//! `struct cf_def` match the layouts the C compiler produces for
//! `libobs/util/cf-lexer.h`.

use core::mem::{align_of, offset_of, size_of};

use obs_c_oracle::cf_preprocessor as c;
use obs_util::ffi::cf_parser::cf_preprocessor;
use obs_util::ffi::cf_preprocessor::cf_def;

#[test]
fn cf_preprocessor_layout_matches_c_header() {
    // SAFETY: the oracle layout functions take no arguments and only return constants.
    unsafe {
        assert_eq!(
            size_of::<cf_preprocessor>(),
            c::oracle_cf_preprocessor_size()
        );
        assert_eq!(
            align_of::<cf_preprocessor>(),
            c::oracle_cf_preprocessor_align()
        );
        assert_eq!(
            offset_of!(cf_preprocessor, lex),
            c::oracle_cf_preprocessor_offset_lex()
        );
        assert_eq!(
            offset_of!(cf_preprocessor, ed),
            c::oracle_cf_preprocessor_offset_ed()
        );
        assert_eq!(
            offset_of!(cf_preprocessor, defines),
            c::oracle_cf_preprocessor_offset_defines()
        );
        assert_eq!(
            offset_of!(cf_preprocessor, sys_include_dirs),
            c::oracle_cf_preprocessor_offset_sys_include_dirs()
        );
        assert_eq!(
            offset_of!(cf_preprocessor, dependencies),
            c::oracle_cf_preprocessor_offset_dependencies()
        );
        assert_eq!(
            offset_of!(cf_preprocessor, tokens),
            c::oracle_cf_preprocessor_offset_tokens()
        );
        assert_eq!(
            offset_of!(cf_preprocessor, ignore_state),
            c::oracle_cf_preprocessor_offset_ignore_state()
        );
    }
}

#[test]
fn cf_def_layout_matches_c_header() {
    // SAFETY: the oracle layout functions take no arguments and only return constants.
    unsafe {
        assert_eq!(size_of::<cf_def>(), c::oracle_cf_def_size());
        assert_eq!(align_of::<cf_def>(), c::oracle_cf_def_align());
        assert_eq!(offset_of!(cf_def, name), c::oracle_cf_def_offset_name());
        assert_eq!(offset_of!(cf_def, params), c::oracle_cf_def_offset_params());
        assert_eq!(offset_of!(cf_def, tokens), c::oracle_cf_def_offset_tokens());
        assert_eq!(offset_of!(cf_def, macro_), c::oracle_cf_def_offset_macro());
    }
}
