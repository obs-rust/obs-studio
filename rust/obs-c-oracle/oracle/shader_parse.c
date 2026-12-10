/* Test-only oracle: the original libobs/graphics/shader-parser.c.h, with
 * shader_parse renamed to oracle_shader_parse so it can link next to the Rust
 * shim. The sampler-state and struct blocks it calls are the original
 * graphics/shader-parser-blocks.c.h in this same translation unit, under
 * internal names (oracle/shader_parser_blocks.c owns the oracle_sp_parse_*
 * ones). It runs on the original cf-parser.h inlines, with the C cf_adderror,
 * cf_pass_pair, lexer and preprocessor of oracle/decl.c and the C strref_cmp
 * of oracle/lexer.c, under their oracle_* names, so the whole parser is the
 * original C. The number reads are oracle/shader_param_values.c's.
 * bmalloc stays the real symbol: the Rust port and this oracle share it. */
#define shader_parse oracle_shader_parse

#define sp_parse_sampler_state oracle_shader_parse_sampler_state
#define sp_parse_struct oracle_shader_parse_struct

#define shader_param_array_count oracle_shader_param_array_count
#define shader_param_int_value oracle_shader_param_int_value
#define shader_param_float_value oracle_shader_param_float_value

#define cf_adderror oracle_cf_adderror
#define cf_pass_pair oracle_cf_pass_pair
#define cf_preprocess oracle_cf_preprocess
#define cf_preprocessor_init oracle_cf_preprocessor_init
#define cf_preprocessor_free oracle_cf_preprocessor_free
#define cf_lexer_init oracle_cf_lexer_init
#define cf_lexer_free oracle_cf_lexer_free
#define cf_lexer_lex oracle_cf_lexer_lex
#define strref_cmp oracle_strref_cmp

#include "graphics/shader-parser-blocks.c.h"
#include "graphics/shader-parser.c.h"

#undef strref_cmp
#undef cf_lexer_lex
#undef cf_lexer_free
#undef cf_lexer_init
#undef cf_preprocessor_free
#undef cf_preprocessor_init
#undef cf_preprocess
#undef cf_pass_pair
#undef cf_adderror
#undef shader_param_float_value
#undef shader_param_int_value
#undef shader_param_array_count
#undef sp_parse_struct
#undef sp_parse_sampler_state
#undef shader_parse

/* The index of cur_token in the preprocessed token array: what a
 * shader_func's start and end index into. */
size_t oracle_shader_parse_position(struct shader_parser *sp);
/* size, align, then the offset of every field, of struct shader_func, in
 * declaration order. Returns how many values it wrote. */
size_t oracle_shader_parse_layout(size_t *out);

size_t oracle_shader_parse_position(struct shader_parser *sp)
{
	return (size_t)(sp->cfp.cur_token - cf_preprocessor_get_tokens(&sp->cfp.pp));
}

size_t oracle_shader_parse_layout(size_t *out)
{
	size_t n = 0;

	out[n++] = sizeof(struct shader_func);
	out[n++] = _Alignof(struct shader_func);
	out[n++] = offsetof(struct shader_func, name);
	out[n++] = offsetof(struct shader_func, return_type);
	out[n++] = offsetof(struct shader_func, mapping);
	out[n++] = offsetof(struct shader_func, params);
	out[n++] = offsetof(struct shader_func, start);
	out[n++] = offsetof(struct shader_func, end);
	return n;
}
