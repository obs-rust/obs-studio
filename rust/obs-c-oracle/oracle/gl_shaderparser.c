/* Test-only oracle: the original libobs-opengl/gl-shaderparser.c.h
 * (obs-rust/obs-studio#7710), with gl_shader_parse renamed. build.rs copies
 * the file verbatim after its PCH include, which needs the GL headers. It runs
 * on the original C shader parser (oracle/shader_parse.c), lexer and
 * preprocessor (oracle/decl.c) and dstr functions (oracle/dstr.c,
 * oracle/dstr_libc.c), so the whole way from the text to the GLSL is the
 * original C. bmalloc stays the real symbol. */
#define gl_shader_parse oracle_gl_shader_parse
#define shader_parse oracle_shader_parse

#define cf_preprocessor_init oracle_cf_preprocessor_init
#define cf_preprocessor_free oracle_cf_preprocessor_free
#define cf_lexer_init oracle_cf_lexer_init
#define cf_lexer_free oracle_cf_lexer_free
#define strref_cmp oracle_strref_cmp

#define astrcmp_n oracle_astrcmp_n
#define dstr_copy oracle_dstr_copy
#define dstr_cat_dstr oracle_dstr_cat_dstr
#define dstr_cat_strref oracle_dstr_cat_strref
#define dstr_ncat oracle_dstr_ncat
#define dstr_printf oracle_dstr_printf
#define dstr_replace oracle_dstr_replace

#include "libobs-opengl/gl-shaderparser.h"
#include "util/base.h"

/* Nothing compares the log lines, and the malformed cases write many. */
#undef blog
#define blog(...) ((void)0)
#include "gl-shaderparser.inc"

struct gl_shader_parser *oracle_gl_shaderparser_new(int type);
void oracle_gl_shaderparser_free(struct gl_shader_parser *glsp);
const char *oracle_gl_shaderparser_string(const struct gl_shader_parser *glsp, size_t *len);
bool oracle_gl_shaderparser_attrib(const struct gl_shader_parser *glsp, size_t idx, const char **name,
				   const char **mapping, bool *input);
bool oracle_gl_shaderparser_sampler_id(const struct gl_shader_parser *glsp, size_t idx, size_t *id);

struct gl_shader_parser *oracle_gl_shaderparser_new(int type)
{
	struct gl_shader_parser *glsp = bzalloc(sizeof(*glsp));
	gl_shader_parser_init(glsp, (enum gs_shader_type)type);
	return glsp;
}

void oracle_gl_shaderparser_free(struct gl_shader_parser *glsp)
{
	gl_shader_parser_free(glsp);
	bfree(glsp);
}

const char *oracle_gl_shaderparser_string(const struct gl_shader_parser *glsp, size_t *len)
{
	*len = glsp->gl_string.len;
	return glsp->gl_string.array;
}

/* False past the last attribute. */
bool oracle_gl_shaderparser_attrib(const struct gl_shader_parser *glsp, size_t idx, const char **name,
				   const char **mapping, bool *input)
{
	if (idx >= glsp->attribs.num)
		return false;
	*name = glsp->attribs.array[idx].name.array;
	*mapping = glsp->attribs.array[idx].mapping;
	*input = glsp->attribs.array[idx].input;
	return true;
}

/* False past the last parameter. */
bool oracle_gl_shaderparser_sampler_id(const struct gl_shader_parser *glsp, size_t idx, size_t *id)
{
	if (idx >= glsp->parser.params.num)
		return false;
	*id = glsp->parser.params.array[idx].gl_sampler_id;
	return true;
}
