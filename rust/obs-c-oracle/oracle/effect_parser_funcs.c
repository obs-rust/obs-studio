/* Test-only oracle: the original libobs/graphics/effect-parser-funcs.c.h,
 * unmodified, with its six functions renamed to oracle_funcs_* so they can
 * link next to the Rust shims (ep_getstruct, ep_getsampler,
 * ep_getfunc_strref, ep_getparam_strref, ep_check_for_keyword and
 * ep_parse_function; the struct and sampler token lookups, the param
 * parsers, the dependency helpers and the body walk are static). It runs on
 * the C cf-parser inlines with the C cf_adderror of oracle/decl.c, the C
 * strref_cmp of oracle/lexer.c and the C dstr of oracle/dstr.c, under their
 * oracle_* names, so the whole function parser is the original C. The C
 * entry point (oracle/effect_parser_entry.c) calls the specifier check and
 * the function parser here. bmalloc stays the real symbol: the Rust port
 * and this oracle share it. */
#define ep_getstruct oracle_funcs_ep_getstruct
#define ep_getsampler oracle_funcs_ep_getsampler
#define ep_getfunc_strref oracle_funcs_ep_getfunc_strref
#define ep_getparam_strref oracle_funcs_ep_getparam_strref
#define ep_check_for_keyword oracle_funcs_ep_check_for_keyword
#define ep_parse_function oracle_funcs_ep_parse_function

#define cf_adderror oracle_cf_adderror
#define strref_cmp oracle_strref_cmp
#define dstr_copy oracle_dstr_copy
#define dstr_ncat oracle_dstr_ncat
#define dstr_cat_dstr oracle_dstr_cat_dstr
#define dstr_cat_strref oracle_dstr_cat_strref
#define dstr_catf oracle_dstr_catf

#include "graphics/effect-parser-funcs.c.h"
