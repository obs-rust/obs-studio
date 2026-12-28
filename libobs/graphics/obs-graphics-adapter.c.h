#include "libobs/build/libobs-graphics.pch.h"

/* Private adapters for the Rust obs-graphics exports (gs_image_file_ex_*,
 * gs_texrender_*), not a new public API. obs-graphics calls the libobs
 * allocator, log and file helpers only through these, so an executable that links the Rust staticlib next to
 * libobs (test_effect_parser_lifecycle_rust) never pulls the staticlib's own
 * copies of them, which clash with libobs's exports on Windows. */
void *obs_graphics_bmalloc(size_t size);
void *obs_graphics_brealloc(void *ptr, size_t size);
void obs_graphics_bfree(void *ptr);
void obs_graphics_log(int level, const char *line);
void obs_graphics_effect_param_error(int which);
void obs_graphics_effect_loop_warning(int which, const char *name);
void obs_graphics_set_cur_effect(graphics_t *graphics, gs_effect_t *effect);
FILE *obs_graphics_fopen_rb(const char *path);
int64_t obs_graphics_ftelli64(FILE *file);
double obs_graphics_os_strtod(const char *str);
void obs_graphics_cf_adderror(struct cf_parser *p, const char *error, int level, const char *val1, const char *val2,
			      const char *val3);
bool obs_graphics_cf_pass_pair(struct cf_parser *p, char in, char out);
char *obs_graphics_cf_literal_to_str(const char *literal, size_t count);
bool obs_graphics_cf_lexer_lex(struct cf_lexer *lex, const char *str, const char *file);
bool obs_graphics_cf_preprocess(struct cf_preprocessor *pp, struct cf_lexer *lex, struct error_data *ed);
void obs_graphics_cf_preprocessor_add_def(struct cf_preprocessor *pp, struct cf_def *def);
gs_shader_t *obs_graphics_vertexshader_create(const char *shader, const char *file, char **error_string);
gs_shader_t *obs_graphics_pixelshader_create(const char *shader, const char *file, char **error_string);
gs_sparam_t *obs_graphics_shader_get_param_by_name(gs_shader_t *shader, const char *name);
void obs_graphics_effect_compile_error(int which, size_t idx, const char *name);

void *obs_graphics_bmalloc(size_t size)
{
	return bmalloc(size);
}

void *obs_graphics_brealloc(void *ptr, size_t size)
{
	return brealloc(ptr, size);
}

void obs_graphics_bfree(void *ptr)
{
	bfree(ptr);
}

void obs_graphics_log(int level, const char *line)
{
	blog(level, "%s", line);
}

/* The LOG_ERROR lines of the effect parameter values (effect-params.c), with
 * the C's literal formats, so a log handler sees the same format string as
 * before the port (test_effect_set_default_null matches on it). */
void obs_graphics_effect_param_error(int which)
{
	switch (which) {
	case 0:
		blog(LOG_ERROR, "effect_setval_inline: invalid param");
		break;
	case 1:
		blog(LOG_ERROR, "effect_setval_inline: invalid data");
		break;
	case 2:
		blog(LOG_ERROR, "gs_effect_get_val: invalid param");
		break;
	case 3:
		blog(LOG_ERROR, "gs_effect_get_default_val: invalid param");
		break;
	case 4:
		blog(LOG_ERROR, "gs_effect_set_next_sampler: invalid param");
		break;
	}
}

/* The LOG_WARNING lines of gs_effect_loop (effect-passes.c), with the C's
 * literal formats. */
void obs_graphics_effect_loop_warning(int which, const char *name)
{
	switch (which) {
	case 0:
		blog(LOG_WARNING, "gs_effect_loop: An effect is "
				  "already active");
		break;
	case 1:
		blog(LOG_WARNING,
		     "gs_effect_loop: Technique '%s' "
		     "not found.",
		     name);
		break;
	}
}

/* graphics->cur_effect for the effect pass loop (effect-passes.c), which
 * writes it through an effect's graphics subsystem; struct
 * graphics_subsystem does not cross to Rust. */
void obs_graphics_set_cur_effect(graphics_t *graphics, gs_effect_t *effect)
{
	graphics->cur_effect = effect;
}

/* Out-of-line entry for the Rust effect-passes FFI, delegating to
 * gs_effect_retains_shaders() (#6562). */
bool obs_graphics_effect_retains_shaders(gs_effect_t *effect);
bool obs_graphics_effect_retains_shaders(gs_effect_t *effect)
{
	return gs_effect_retains_shaders(effect);
}

FILE *obs_graphics_fopen_rb(const char *path)
{
	return os_fopen(path, "rb");
}

int64_t obs_graphics_ftelli64(FILE *file)
{
	return os_ftelli64(file);
}

/* os_strtod for the shader parser's float values (shader-param-values.c),
 * on the 64-byte copy the Rust core makes as os_strtod's strncpy() would. */
double obs_graphics_os_strtod(const char *str)
{
	return os_strtod(str);
}

/* cf_adderror and cf_pass_pair for the shader parser's sampler-state and
 * struct blocks (shader-parser-blocks.c), called where the C called them,
 * on the parser shader_parse() walks. */
void obs_graphics_cf_adderror(struct cf_parser *p, const char *error, int level, const char *val1, const char *val2,
			      const char *val3)
{
	cf_adderror(p, error, level, val1, val2, val3);
}

bool obs_graphics_cf_pass_pair(struct cf_parser *p, char in, char out)
{
	return cf_pass_pair(p, in, out);
}

/* cf_literal_to_str for the effect parser's string and texture path values
 * (effect-parser-params.c), on the string token the C passed it. */
char *obs_graphics_cf_literal_to_str(const char *literal, size_t count)
{
	return cf_literal_to_str(literal, count);
}

/* cf_lexer_lex, cf_preprocess and cf_preprocessor_add_def for the effect
 * parser's entry point (effect-parser-entry.c), called where the C called
 * them, on the parser ep_parse() was handed. Only the Rust ep_parse() names
 * them in a test that links the staticlib next to libobs (the private-parser
 * _rust fixtures), so without these the staticlib's own obs-util copies
 * would be linked, allocator included, and the lexer's buffers would be
 * counted by one bmalloc and freed by the other (leaked -4 on Windows). */
bool obs_graphics_cf_lexer_lex(struct cf_lexer *lex, const char *str, const char *file)
{
	return cf_lexer_lex(lex, str, file);
}

bool obs_graphics_cf_preprocess(struct cf_preprocessor *pp, struct cf_lexer *lex, struct error_data *ed)
{
	return cf_preprocess(pp, lex, ed);
}

void obs_graphics_cf_preprocessor_add_def(struct cf_preprocessor *pp, struct cf_def *def)
{
	cf_preprocessor_add_def(pp, def);
}

/* The graphics calls of the effect parser's compile step
 * (effect-parser-compile.c), called where the C called them: an executable
 * that compiles this file with the shader functions renamed
 * (test_effect_parser_compile_rust) puts its stand-ins behind them. */
gs_shader_t *obs_graphics_vertexshader_create(const char *shader, const char *file, char **error_string)
{
	return gs_vertexshader_create(shader, file, error_string);
}

gs_shader_t *obs_graphics_pixelshader_create(const char *shader, const char *file, char **error_string)
{
	return gs_pixelshader_create(shader, file, error_string);
}

gs_sparam_t *obs_graphics_shader_get_param_by_name(gs_shader_t *shader, const char *name)
{
	return gs_shader_get_param_by_name(shader, name);
}

/* The compile step's LOG_ERROR lines, with the C's literal formats. */
void obs_graphics_effect_compile_error(int which, size_t idx, const char *name)
{
	switch (which) {
	case 0:
		blog(LOG_ERROR, "Effect shader parameter not found");
		break;
	case 1:
		blog(LOG_ERROR, "Pass (%zu) <%s> missing vertex shader!", idx, name);
		break;
	case 2:
		blog(LOG_ERROR, "Pass (%zu) <%s> missing pixel shader!", idx, name);
		break;
	}
}
