/*
 * Copyright (c) 2023 Lain Bailey <lain@obsproject.com>
 *
 * Permission to use, copy, modify, and distribute this software for any
 * purpose with or without fee is hereby granted, provided that the above
 * copyright notice and this permission notice appear in all copies.
 *
 * THE SOFTWARE IS PROVIDED "AS IS" AND THE AUTHOR DISCLAIMS ALL WARRANTIES
 * WITH REGARD TO THIS SOFTWARE INCLUDING ALL IMPLIED WARRANTIES OF
 * MERCHANTABILITY AND FITNESS. IN NO EVENT SHALL THE AUTHOR BE LIABLE FOR
 * ANY SPECIAL, DIRECT, INDIRECT, OR CONSEQUENTIAL DAMAGES OR ANY DAMAGES
 * WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS, WHETHER IN AN
 * ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION, ARISING OUT OF
 * OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THIS SOFTWARE.
 */

#include "build/libobs-util.pch.h"

/* ------------------------------------------------------------------------- */

struct macro_param {
	struct cf_token name;
	cf_token_array_t tokens;
};

static inline void macro_param_init(struct macro_param *param)
{
	cf_token_clear(&param->name);
	da_init(param->tokens);
}

static inline void macro_param_free(struct macro_param *param)
{
	cf_token_clear(&param->name);
	da_free(param->tokens);
}

/* ------------------------------------------------------------------------- */

struct macro_params {
	DARRAY(struct macro_param) params;
};

static inline void macro_params_init(struct macro_params *params)
{
	da_init(params->params);
}

static inline void macro_params_free(struct macro_params *params)
{
	size_t i;
	for (i = 0; i < params->params.num; i++)
		macro_param_free(params->params.array + i);
	da_free(params->params);
}

static inline struct macro_param *get_macro_param(const struct macro_params *params, const struct strref *name)
{
	size_t i;
	if (!params)
		return NULL;

	for (i = 0; i < params->params.num; i++) {
		struct macro_param *param = params->params.array + i;
		if (strref_cmp_strref(&param->name.str, name) == 0)
			return param;
	}

	return NULL;
}

/* ------------------------------------------------------------------------- */

/* The files being included on this thread, innermost first. A file is not
 * included again inside its own include, without an error: the rule #6525 has
 * for a define. Without it the walk recurses until the stack overflows
 * (#6524). */
struct cf_include {
	const char *file;
	const struct cf_include *prev;
};

static THREAD_LOCAL const struct cf_include *cf_including = NULL;

static inline bool cf_is_including(const char *file)
{
	for (const struct cf_include *include = cf_including; include; include = include->prev) {
		if (strcmp(include->file, file) == 0)
			return true;
	}
	return false;
}

static void cf_preprocess_tokens(struct cf_preprocessor *pp, struct cf_token **p_cur_token);

static inline bool go_to_newline(struct cf_token **p_cur_token)
{
	struct cf_token *cur_token = *p_cur_token;
	while (cur_token->type != CFTOKEN_NEWLINE && cur_token->type != CFTOKEN_NONE)
		cur_token++;

	*p_cur_token = cur_token;

	return cur_token->type != CFTOKEN_NONE;
}

static inline bool next_token(struct cf_token **p_cur_token, bool preprocessor)
{
	struct cf_token *cur_token = *p_cur_token;

	if (cur_token->type != CFTOKEN_NONE)
		cur_token++;

	/* if preprocessor, stop at newline */
	while (cur_token->type == CFTOKEN_SPACETAB && (preprocessor || cur_token->type == CFTOKEN_NEWLINE))
		cur_token++;

	*p_cur_token = cur_token;
	return cur_token->type != CFTOKEN_NONE;
}

/* Counts in the text of the token's own lexer: a token of an included file
 * points into that file's text, not into pp->lex (#6524). A pointer outside
 * that text (a filler space) is at row 1, column 1. */
static inline void cf_gettokenoffset(const struct cf_lexer *lex, const struct cf_token *token, uint32_t *row,
				     uint32_t *col)
{
	*row = 1;
	*col = 1;
	if (!lex)
		return;

	const struct lexer *base = &lex->base_lexer;
	uintptr_t start = (uintptr_t)base->text;
	uintptr_t pos = (uintptr_t)token->unmerged_str.array;

	if (base->text && pos >= start && pos <= start + strlen(base->text))
		lexer_getstroffset(base, token->unmerged_str.array, row, col);
}

static void cf_addew(struct cf_preprocessor *pp, const struct cf_token *token, const char *message, int error_level,
		     const char *val1, const char *val2, const char *val3)
{
	/* The end marker of a define's value or of a macro argument
	 * (append_end_token) and a hand-built define's name have no lexer:
	 * report them in the main file, at its start (#6523). */
	const struct cf_lexer *lex = token->lex ? token->lex : pp->lex;
	const char *file = lex ? lex->file : NULL;
	uint32_t row, col;
	cf_gettokenoffset(lex, token, &row, &col);

	if (!val1 && !val2 && !val3) {
		error_data_add(pp->ed, file, row, col, message, error_level);
	} else {
		struct dstr formatted;
		dstr_init(&formatted);
		dstr_safe_printf(&formatted, message, val1, val2, val3, NULL);

		error_data_add(pp->ed, file, row, col, formatted.array, error_level);
		dstr_free(&formatted);
	}
}

static inline void cf_pp_adderror(struct cf_preprocessor *pp, const struct cf_token *token, const char *error,
				  const char *val1, const char *val2, const char *val3)
{
	cf_addew(pp, token, error, LEX_ERROR, val1, val2, val3);
}

static inline void cf_addwarning(struct cf_preprocessor *pp, const struct cf_token *token, const char *warning,
				 const char *val1, const char *val2, const char *val3)
{
	cf_addew(pp, token, warning, LEX_WARNING, val1, val2, val3);
}

static inline void cf_pp_adderror_expecting(struct cf_preprocessor *pp, const struct cf_token *token,
					    const char *expecting)
{
	cf_pp_adderror(pp, token, "Expected $1", expecting, NULL, NULL);
}

static inline void cf_pp_adderror_expected_newline(struct cf_preprocessor *pp, const struct cf_token *token)
{
	cf_pp_adderror(pp, token,
		       "Unexpected token after preprocessor, expected "
		       "newline",
		       NULL, NULL, NULL);
}

static inline void cf_pp_adderror_unexpected_endif_eof(struct cf_preprocessor *pp, const struct cf_token *token)
{
	cf_pp_adderror(pp, token, "Unexpected end of file before #endif", NULL, NULL, NULL);
}

static inline void cf_pp_adderror_unexpected_eof(struct cf_preprocessor *pp, const struct cf_token *token)
{
	cf_pp_adderror(pp, token, "Unexpected end of file", NULL, NULL, NULL);
}

static inline void insert_path(struct cf_preprocessor *pp, struct dstr *str_file)
{
	const char *file;
	const char *slash;

	if (pp && pp->lex && pp->lex->file) {
		file = pp->lex->file;
		slash = strrchr(file, '/');
		if (slash) {
			struct dstr path = {0};
			dstr_ncopy(&path, file, (size_t)(slash - file + 1));
			dstr_insert_dstr(str_file, 0, &path);
			dstr_free(&path);
		}
	}
}

/* The tokens of an included file are copied into pp->tokens, so their lex
 * must outlive cf_include_file (#6524); the lexer itself is copied into
 * pp->dependencies, which can move. A copy of the lexer goes into the spare
 * capacity of its own token array, and the tokens point to it. It lives as
 * long as the tokens: cf_lexer_free on the dependency frees both. Do not add
 * tokens after this: the array can move, and lex is then invalid. */
static_assert(_Alignof(struct cf_lexer) <= _Alignof(struct cf_token), "a cf_lexer fits in cf_token slots");

static void cf_lexer_pin(struct cf_lexer *lex)
{
	const size_t slots = (sizeof(struct cf_lexer) + sizeof(struct cf_token) - 1) / sizeof(struct cf_token);
	const size_t num = lex->tokens.num;
	struct cf_lexer *pinned;

	if (!num)
		return;

	da_reserve(lex->tokens, num + slots);
	pinned = (void *)(lex->tokens.array + num);
	for (size_t i = 0; i < num; i++)
		lex->tokens.array[i].lex = pinned;
	memcpy(pinned, lex, sizeof(struct cf_lexer));
}

/* A file with no tokens (empty or unreadable) adds nothing. */
static void cf_include_tokens(struct cf_preprocessor *pp, struct cf_lexer *lex, const char *file)
{
	struct cf_token *tokens = cf_lexer_get_tokens(lex);
	struct cf_include include = {file, cf_including};

	if (!tokens)
		return;

	cf_including = &include;
	cf_preprocess_tokens(pp, &tokens);
	cf_including = include.prev;
}

static void cf_include_file(struct cf_preprocessor *pp, const struct cf_token *file_token)
{
	struct cf_lexer new_lex;
	struct dstr str_file;
	FILE *file;
	char *file_data;
	size_t i;

	dstr_init(&str_file);
	dstr_copy_strref(&str_file, &file_token->str);
	dstr_mid(&str_file, &str_file, 1, str_file.len - 2);
	insert_path(pp, &str_file);

	if (cf_is_including(str_file.array))
		goto exit;

	/* if dependency already exists, run preprocessor on it */
	for (i = 0; i < pp->dependencies.num; i++) {
		struct cf_lexer *dep = pp->dependencies.array + i;

		/* the lexer of an empty file has no file name */
		if (dep->file && strcmp(dep->file, str_file.array) == 0) {
			cf_include_tokens(pp, dep, str_file.array);
			goto exit;
		}
	}

	file = os_fopen(str_file.array, "rb");
	if (!file) {
		cf_pp_adderror(pp, file_token, "Could not open file '$1'", file_token->str.array, NULL, NULL);
		goto exit;
	}

	os_fread_utf8(file, &file_data);
	fclose(file);

	cf_lexer_init(&new_lex);
	cf_lexer_lex(&new_lex, file_data, str_file.array);
	cf_lexer_pin(&new_lex);
	cf_include_tokens(pp, &new_lex, str_file.array);
	bfree(file_data);

	da_push_back(pp->dependencies, &new_lex);

exit:
	dstr_free(&str_file);
}

static inline bool is_sys_include(struct strref *ref)
{
	return ref->len >= 2 && ref->array[0] == '<' && ref->array[ref->len - 1] == '>';
}

static inline bool is_loc_include(struct strref *ref)
{
	return ref->len >= 2 && ref->array[0] == '"' && ref->array[ref->len - 1] == '"';
}

static void cf_preprocess_include(struct cf_preprocessor *pp, struct cf_token **p_cur_token)
{
	struct cf_token *cur_token = *p_cur_token;

	if (pp->ignore_state) {
		go_to_newline(p_cur_token);
		return;
	}

	next_token(&cur_token, true);

	if (cur_token->type != CFTOKEN_STRING) {
		cf_pp_adderror_expecting(pp, cur_token, "string");
		go_to_newline(&cur_token);
		goto exit;
	}

	if (is_sys_include(&cur_token->str)) {
		/* TODO */
	} else if (is_loc_include(&cur_token->str)) {
		if (!pp->ignore_state)
			cf_include_file(pp, cur_token);
	} else {
		cf_pp_adderror(pp, cur_token, "Invalid or incomplete string", NULL, NULL, NULL);
		go_to_newline(&cur_token);
		goto exit;
	}

	cur_token++;

exit:
	*p_cur_token = cur_token;
}

static bool cf_preprocess_macro_params(struct cf_preprocessor *pp, struct cf_def *def, struct cf_token **p_cur_token)
{
	struct cf_token *cur_token = *p_cur_token;
	bool success = false;
	def->macro = true;

	do {
		next_token(&cur_token, true);
		if (cur_token->type != CFTOKEN_NAME) {
			cf_pp_adderror_expecting(pp, cur_token, "identifier");
			go_to_newline(&cur_token);
			goto exit;
		}

		cf_def_addparam(def, cur_token);

		next_token(&cur_token, true);
		if (cur_token->type != CFTOKEN_OTHER ||
		    (*cur_token->str.array != ',' && *cur_token->str.array != ')')) {

			cf_pp_adderror_expecting(pp, cur_token, "',' or ')'");
			go_to_newline(&cur_token);
			goto exit;
		}
	} while (*cur_token->str.array != ')');

	/* ended properly, now go to first define token (or newline) */
	next_token(&cur_token, true);
	success = true;

exit:
	*p_cur_token = cur_token;
	return success;
}

#define INVALID_INDEX ((size_t)-1)

static inline size_t cf_preprocess_get_def_idx(struct cf_preprocessor *pp, const struct strref *def_name)
{
	struct cf_def *array = pp->defines.array;
	size_t i;

	for (i = 0; i < pp->defines.num; i++) {
		struct cf_def *cur_def = array + i;

		if (strref_cmp_strref(&cur_def->name.str, def_name) == 0)
			return i;
	}

	return INVALID_INDEX;
}

static inline struct cf_def *cf_preprocess_get_def(struct cf_preprocessor *pp, const struct strref *def_name)
{
	size_t idx = cf_preprocess_get_def_idx(pp, def_name);
	if (idx == INVALID_INDEX)
		return NULL;

	return pp->defines.array + idx;
}

bool cf_preprocess_get_def_value(struct cf_preprocessor *pp, const struct strref *def_name, int *value);
bool cf_preprocess_get_def_value(struct cf_preprocessor *pp, const struct strref *def_name, int *value)
{
	/* a chain of defines visits each define once, so one longer than the
	 * list is a cycle: no value (#6500) */
	for (size_t i = 0; i < pp->defines.num; i++) {
		struct cf_def *def = cf_preprocess_get_def(pp, def_name);
		const struct cf_token *token;
		size_t idx = 0;

		if (def == NULL || def->macro)
			return false;

		while (idx < def->tokens.num && def->tokens.array[idx].type == CFTOKEN_SPACETAB)
			idx++;
		if (idx == def->tokens.num)
			return false;

		token = def->tokens.array + idx;
		if (token->type == CFTOKEN_NUM)
			return sscanf(token->str.array, "%i", value) == 1;
		if (token->type != CFTOKEN_NAME)
			return false;
		def_name = &token->str;
	}
	return false;
}

static char space_filler[2] = " ";

static inline void append_space(struct cf_preprocessor *pp, cf_token_array_t *tokens, const struct cf_token *base)
{
	struct cf_token token;

	strref_set(&token.str, space_filler, 1);
	token.type = CFTOKEN_SPACETAB;
	if (base) {
		token.lex = base->lex;
		strref_copy(&token.unmerged_str, &base->unmerged_str);
	} else {
		token.lex = pp->lex;
		strref_copy(&token.unmerged_str, &token.str);
	}

	da_push_back(*tokens, &token);
}

static inline void append_end_token(cf_token_array_t *tokens)
{
	struct cf_token end;
	cf_token_clear(&end);
	da_push_back(*tokens, &end);
}

static void cf_preprocess_define(struct cf_preprocessor *pp, struct cf_token **p_cur_token)
{
	struct cf_token *cur_token = *p_cur_token;
	struct cf_def def;

	if (pp->ignore_state) {
		go_to_newline(p_cur_token);
		return;
	}

	cf_def_init(&def);

	next_token(&cur_token, true);
	if (cur_token->type != CFTOKEN_NAME) {
		cf_pp_adderror_expecting(pp, cur_token, "identifier");
		go_to_newline(&cur_token);
		goto exit;
	}

	append_space(pp, &def.tokens, NULL);
	cf_token_copy(&def.name, cur_token);

	if (!next_token(&cur_token, true))
		goto complete;

	/* process macro */
	if (*cur_token->str.array == '(') {
		if (!cf_preprocess_macro_params(pp, &def, &cur_token))
			goto error;
	}

	while (cur_token->type != CFTOKEN_NEWLINE && cur_token->type != CFTOKEN_NONE)
		cf_def_addtoken(&def, cur_token++);

complete:
	append_end_token(&def.tokens);
	append_space(pp, &def.tokens, NULL);
	da_push_back(pp->defines, &def);
	goto exit;

error:
	cf_def_free(&def);

exit:
	*p_cur_token = cur_token;
}

static inline void cf_preprocess_remove_def_strref(struct cf_preprocessor *pp, const struct strref *ref)
{
	size_t def_idx = cf_preprocess_get_def_idx(pp, ref);
	if (def_idx != INVALID_INDEX) {
		struct cf_def *array = pp->defines.array;
		cf_def_free(array + def_idx);
		da_erase(pp->defines, def_idx);
	}
}

static void cf_preprocess_undef(struct cf_preprocessor *pp, struct cf_token **p_cur_token)
{
	struct cf_token *cur_token = *p_cur_token;

	if (pp->ignore_state) {
		go_to_newline(p_cur_token);
		return;
	}

	next_token(&cur_token, true);
	if (cur_token->type != CFTOKEN_NAME) {
		cf_pp_adderror_expecting(pp, cur_token, "identifier");
		go_to_newline(&cur_token);
		goto exit;
	}

	cf_preprocess_remove_def_strref(pp, &cur_token->str);
	cur_token++;

exit:
	*p_cur_token = cur_token;
}

/*
 * an open #if/#ifdef/#ifndef block. the open blocks are a list, not nested
 * calls, so their depth is bounded by memory and not by the thread's stack
 * (#6500)
 */
struct cf_block {
	/* the condition of the last #if/#ifdef/#ifndef/#elif */
	bool is_true;
	/* ignore_state outside the block */
	bool outer_ignore;
	/* in an #else, or in an #elif after the branch that was taken: the
	 * next closing directive ends the block, whichever it is */
	bool last_branch;
};

typedef DARRAY(struct cf_block) cf_block_array_t;

/* Steps into the branch after an #ifdef/#ifndef/#if/#else/#elif. The block
 * closes, without an error of its own, when the tokens end here. */
static void cf_start_branch(struct cf_preprocessor *pp, cf_block_array_t *blocks, bool ignore,
			    struct cf_token **p_cur_token)
{
	if (!next_token(p_cur_token, true)) {
		da_pop_back(*blocks);
		return;
	}

	if (ignore)
		pp->ignore_state = true;
}

static void cf_open_block(struct cf_preprocessor *pp, cf_block_array_t *blocks, bool is_true,
			  struct cf_token **p_cur_token)
{
	struct cf_block block = {is_true, pp->ignore_state, false};

	da_push_back(*blocks, &block);
	cf_start_branch(pp, blocks, !is_true, p_cur_token);
}

/* the condition of an #if or #elif. false after an error, with the cursor at
 * the end of the line */
static bool cf_if_condition(struct cf_preprocessor *pp, bool *condition, struct cf_token **p_cur_token)
{
	struct cf_token *cur_token = *p_cur_token;

	int value_a = 0;
	int value_b = 0;
	bool success = false;

	next_token(&cur_token, true);
	if ((cur_token->type != CFTOKEN_NAME || !cf_preprocess_get_def_value(pp, &cur_token->str, &value_a)) &&
	    (cur_token->type != CFTOKEN_NUM || sscanf(cur_token->str.array, "%i", &value_a) != 1)) {
		cf_pp_adderror_expecting(pp, cur_token, "identifier or number");
		go_to_newline(&cur_token);
		goto exit;
	}
	next_token(&cur_token, true);
	bool is_true = false;
	if (cur_token->type == CFTOKEN_NEWLINE) {
		is_true = value_a;
		cur_token--;
	} else {
		if (cur_token->type != CFTOKEN_OTHER) {
			cf_pp_adderror_expecting(pp, cur_token, "comparator");
			go_to_newline(&cur_token);
			goto exit;
		}
		struct strref comparator = cur_token->str;
		cur_token++;
		while (cur_token->type == CFTOKEN_OTHER) {
			comparator.len += cur_token->str.len;
			cur_token++;
		}
		cur_token--;
		next_token(&cur_token, true);
		if ((cur_token->type != CFTOKEN_NAME || !cf_preprocess_get_def_value(pp, &cur_token->str, &value_b)) &&
		    (cur_token->type != CFTOKEN_NUM || sscanf(cur_token->str.array, "%i", &value_b) != 1)) {
			cf_pp_adderror_expecting(pp, cur_token, "identifier or number");
			go_to_newline(&cur_token);
			goto exit;
		}

		if (strref_cmp(&comparator, "==") == 0) {
			is_true = value_a == value_b;
		} else if (strref_cmp(&comparator, ">=") == 0) {
			is_true = value_a >= value_b;
		} else if (strref_cmp(&comparator, "<=") == 0) {
			is_true = value_a <= value_b;
		} else if (strref_cmp(&comparator, "!=") == 0) {
			is_true = value_a != value_b;
		} else if (strref_cmp(&comparator, "<") == 0) {
			is_true = value_a < value_b;
		} else if (strref_cmp(&comparator, ">") == 0) {
			is_true = value_a > value_b;
		} else {
			cf_pp_adderror_expecting(pp, cur_token, "comparator");
			go_to_newline(&cur_token);
			goto exit;
		}
	}

	*condition = is_true;
	success = true;

exit:
	*p_cur_token = cur_token;
	return success;
}

/* the condition of an #ifdef or #ifndef, as cf_if_condition */
static bool cf_ifdef_condition(struct cf_preprocessor *pp, bool ifnot, bool *condition, struct cf_token **p_cur_token)
{
	next_token(p_cur_token, true);
	if ((*p_cur_token)->type != CFTOKEN_NAME) {
		cf_pp_adderror_expecting(pp, *p_cur_token, "identifier");
		go_to_newline(p_cur_token);
		return false;
	}

	*condition = (cf_preprocess_get_def(pp, &(*p_cur_token)->str) == NULL) == ifnot;
	return true;
}

/* the #else, #elif or #endif that ends a branch of the innermost block */
static void cf_end_branch(struct cf_preprocessor *pp, cf_block_array_t *blocks, struct cf_token **p_cur_token)
{
	struct cf_block *block = da_end(*blocks);
	const struct strref *keyword = &(*p_cur_token)->str;

	pp->ignore_state = block->outer_ignore;

	if (block->last_branch || strref_cmp(keyword, "endif") == 0) {
		da_pop_back(*blocks);
		(*p_cur_token)++;

	} else if (block->is_true || strref_cmp(keyword, "else") == 0) {
		block->last_branch = true;
		cf_start_branch(pp, blocks, block->is_true, p_cur_token);

	} else if (cf_if_condition(pp, &block->is_true, p_cur_token)) {
		cf_start_branch(pp, blocks, !block->is_true, p_cur_token);

	} else {
		/* an #elif that cannot be read leaves the block */
		da_pop_back(*blocks);
	}
}

static void cf_preprocessor(struct cf_preprocessor *pp, cf_block_array_t *blocks, struct cf_token **p_cur_token)
{
	struct cf_token *cur_token = *p_cur_token;
	bool is_true;

	if (strref_cmp(&cur_token->str, "include") == 0) {
		cf_preprocess_include(pp, p_cur_token);

	} else if (strref_cmp(&cur_token->str, "define") == 0) {
		cf_preprocess_define(pp, p_cur_token);

	} else if (strref_cmp(&cur_token->str, "undef") == 0) {
		cf_preprocess_undef(pp, p_cur_token);

	} else if (strref_cmp(&cur_token->str, "ifdef") == 0) {
		if (cf_ifdef_condition(pp, false, &is_true, p_cur_token))
			cf_open_block(pp, blocks, is_true, p_cur_token);

	} else if (strref_cmp(&cur_token->str, "ifndef") == 0) {
		if (cf_ifdef_condition(pp, true, &is_true, p_cur_token))
			cf_open_block(pp, blocks, is_true, p_cur_token);

	} else if (strref_cmp(&cur_token->str, "if") == 0) {
		if (cf_if_condition(pp, &is_true, p_cur_token))
			cf_open_block(pp, blocks, is_true, p_cur_token);

	} else if (strref_cmp(&cur_token->str, "else") == 0 || strref_cmp(&cur_token->str, "elif") == 0 ||
		   strref_cmp(&cur_token->str, "endif") == 0) {
		if (!blocks->num) {
			struct dstr name;
			dstr_init_copy_strref(&name, &cur_token->str);
			cf_pp_adderror(pp, cur_token,
				       "#$1 outside of "
				       "#if/#ifdef/#ifndef block",
				       name.array, NULL, NULL);
			dstr_free(&name);
			(*p_cur_token)++;
		} else {
			cf_end_branch(pp, blocks, p_cur_token);
		}

	} else if (cur_token->type != CFTOKEN_NEWLINE && cur_token->type != CFTOKEN_NONE) {
		/*
		 * TODO: language-specific preprocessor stuff should be sent to
		 * handler of some sort
		 */
		(*p_cur_token)++;
	}
}

/*
 * the expansion of a token is a walk over the defines and macro arguments it
 * names. the walk keeps its state in this list, not in nested calls, so its
 * depth is bounded by memory and not by the thread's stack (#6500): a chain
 * of distinct defines, or macro calls nested in their own arguments, is as
 * deep as the source is long.
 */
enum cf_walk_phase {
	CF_WALK_PARAM,     /* copies the tokens of a saved argument */
	CF_WALK_ARGS,      /* reads the '(' of a macro use */
	CF_WALK_ARG_BEGIN, /* starts the next argument */
	CF_WALK_ARG,       /* collects the tokens of the argument */
	CF_WALK_ARG_END,   /* reads the ',' or ')' after it */
	CF_WALK_VALUE,     /* expands the value of a define */
};

struct cf_walk {
	enum cf_walk_phase phase;
	cf_token_array_t *dst;
	/* the cursor at the token that named the define or the argument */
	struct cf_token **p_cur_token;
	const struct cf_token *base;
	/* the next token of the argument or of the value */
	struct cf_token *cur_token;

	/* defines only: */
	const struct cf_def *def;
	const struct macro_params *cur_params;
	struct macro_params new_params;
	/* the argument being collected, and the number of those started */
	struct macro_param param;
	size_t count;
	int brace_count;
};

/* the walks, innermost last. each is its own allocation, because the inner
 * ones point into it */
struct cf_walker {
	DARRAY(struct cf_walk *) walks;
	/* the defines whose values are being expanded. a define in this list is
	 * not expanded again (#6525, the C rule), so one that refers to itself,
	 * directly or through other defines, stops */
	DARRAY(const struct cf_def *) expanding;
};

static struct cf_walk *cf_walk_push(struct cf_walker *walker, enum cf_walk_phase phase, cf_token_array_t *dst,
				    struct cf_token **p_cur_token, const struct cf_token *base,
				    struct cf_token *cur_token)
{
	struct cf_walk *walk = bzalloc(sizeof(struct cf_walk));

	walk->phase = phase;
	walk->dst = dst;
	walk->p_cur_token = p_cur_token;
	walk->base = base;
	walk->cur_token = cur_token;
	da_push_back(walker->walks, &walk);
	return walk;
}

/* the innermost walk is done: goes on after the token that started it, but
 * never past an end marker. A macro use whose '(' is missing at the very end
 * of a stream leaves the cursor on one (#6523). */
static void cf_walk_pop(struct cf_walker *walker, struct cf_walk *walk)
{
	if ((*walk->p_cur_token)->type != CFTOKEN_NONE)
		(*walk->p_cur_token)++;
	macro_params_free(&walk->new_params);
	bfree(walk);
	da_pop_back(walker->walks);
}

/* the arguments were saved in the caller's context, so a name stays
 * expandable in its own arguments; only the value is walked with the define
 * marked as being expanded */
static void cf_walk_start_value(struct cf_walker *walker, struct cf_walk *walk)
{
	walk->phase = CF_WALK_VALUE;
	da_push_back(walker->expanding, &walk->def);
}

static bool cf_is_expanding(const struct cf_walker *walker, const struct cf_def *def)
{
	for (size_t i = 0; i < walker->expanding.num; i++)
		if (walker->expanding.array[i] == def)
			return true;
	return false;
}

/* copies a token to dst, or starts the walk over the define or argument it
 * names */
static void cf_walk_token(struct cf_preprocessor *pp, struct cf_walker *walker, cf_token_array_t *dst,
			  struct cf_token **p_cur_token, const struct cf_token *base, const struct macro_params *params)
{
	struct cf_token *cur_token = *p_cur_token;

	if (cur_token->type == CFTOKEN_NAME) {
		struct cf_def *def;
		struct macro_param *param;

		param = get_macro_param(params, &cur_token->str);
		if (param) {
			cf_walk_push(walker, CF_WALK_PARAM, dst, p_cur_token, base, param->tokens.array);
			return;
		}

		def = cf_preprocess_get_def(pp, &cur_token->str);
		if (def && !cf_is_expanding(walker, def)) {
			/* a define added with no tokens (cf_preprocessor_add_def, as
			 * ep_parse does for the graphics name) has no end marker:
			 * it expands to nothing (#6523) */
			static struct cf_token no_tokens;
			struct cf_token *value = def->tokens.num ? def->tokens.array : &no_tokens;
			struct cf_walk *walk = cf_walk_push(walker, CF_WALK_ARGS, dst, p_cur_token, base, value);
			walk->def = def;
			walk->cur_params = params;
			if (!def->macro)
				cf_walk_start_value(walker, walk);
			return;
		}
	}

	da_push_back(*dst, cur_token);
	(*p_cur_token)++;
}

/* the '(' of a macro use */
static void cf_walk_args(struct cf_preprocessor *pp, struct cf_walker *walker, struct cf_walk *walk)
{
	struct cf_token *cur_token;

	next_token(walk->p_cur_token, false);
	cur_token = *walk->p_cur_token;
	if (cur_token->type != CFTOKEN_OTHER || *cur_token->str.array != '(') {
		cf_pp_adderror_expecting(pp, cur_token, "'('");
		cf_walk_start_value(walker, walk);
		return;
	}

	walk->phase = CF_WALK_ARG_BEGIN;
}

static void cf_walk_arg_begin(struct cf_preprocessor *pp, struct cf_walk *walk)
{
	macro_param_init(&walk->param);
	append_space(pp, &walk->param.tokens, walk->base);
	walk->count++;
	walk->brace_count = 0;
	walk->phase = CF_WALK_ARG;
	(*walk->p_cur_token)++;
}

/*
 * collects tokens for a macro parameter
 *
 * note that it is important to make sure that any usage of function calls
 * within a macro parameter is preserved, example MACRO(func(1, 2), 3), do not
 * let it stop on the comma at "1,"
 */
static void cf_walk_arg(struct cf_preprocessor *pp, struct cf_walker *walker, struct cf_walk *walk)
{
	struct cf_token *cur_token = *walk->p_cur_token;

	if (cur_token->type == CFTOKEN_NONE) {
		walk->phase = CF_WALK_ARG_END;
		return;
	}

	if (*cur_token->str.array == '(') {
		walk->brace_count++;
	} else if (*cur_token->str.array == ')' || *cur_token->str.array == ',') {
		if (!walk->brace_count) {
			walk->phase = CF_WALK_ARG_END;
			return;
		}
		if (*cur_token->str.array == ')')
			walk->brace_count--;
	}

	cf_walk_token(pp, walker, &walk->param.tokens, walk->p_cur_token, walk->base, walk->cur_params);
}

/* the end of an argument: stores it for the value, then goes on with the next
 * argument or with the value */
static void cf_walk_arg_end(struct cf_preprocessor *pp, struct cf_walker *walker, struct cf_walk *walk)
{
	struct cf_token *cur_token = *walk->p_cur_token;
	struct macro_param *param = &walk->param;
	const struct cf_def *def = walk->def;
	bool last;

	if (cur_token->type == CFTOKEN_NONE)
		cf_pp_adderror_unexpected_eof(pp, cur_token);

	append_space(pp, &param->tokens, walk->base);
	append_end_token(&param->tokens);

	if (cur_token->type != CFTOKEN_OTHER || (*cur_token->str.array != ',' && *cur_token->str.array != ')')) {
		macro_param_free(param);
		cf_pp_adderror_expecting(pp, cur_token, "',' or ')'");
		cf_walk_start_value(walker, walk);
		return;
	}

	last = *cur_token->str.array == ')';

	if (walk->count <= def->params.num) {
		cf_token_copy(&param->name, cf_def_getparam(def, walk->count - 1));
		da_push_back(walk->new_params.params, param);
	} else {
		macro_param_free(param);
	}

	if (!last) {
		walk->phase = CF_WALK_ARG_BEGIN;
		return;
	}

	/* the empty argument of F() counts too, so a macro without parameters
	 * always has this error */
	if (walk->count != def->params.num)
		cf_pp_adderror(pp, cur_token, "Mismatching number of macro parameters", NULL, NULL, NULL);
	cf_walk_start_value(walker, walk);
}

/* one step of the innermost walk */
static void cf_walk_step(struct cf_preprocessor *pp, struct cf_walker *walker)
{
	struct cf_walk *walk = *(struct cf_walk **)da_end(walker->walks);

	switch (walk->phase) {
	case CF_WALK_PARAM:
		if (walk->cur_token->type != CFTOKEN_NONE)
			cf_walk_token(pp, walker, walk->dst, &walk->cur_token, walk->base, NULL);
		else
			cf_walk_pop(walker, walk);
		break;
	case CF_WALK_ARGS:
		cf_walk_args(pp, walker, walk);
		break;
	case CF_WALK_ARG_BEGIN:
		cf_walk_arg_begin(pp, walk);
		break;
	case CF_WALK_ARG:
		cf_walk_arg(pp, walker, walk);
		break;
	case CF_WALK_ARG_END:
		cf_walk_arg_end(pp, walker, walk);
		break;
	case CF_WALK_VALUE:
		if (walk->cur_token->type != CFTOKEN_NONE) {
			cf_walk_token(pp, walker, walk->dst, &walk->cur_token, walk->base, &walk->new_params);
		} else {
			da_pop_back(walker->expanding);
			cf_walk_pop(walker, walk);
		}
		break;
	}
}

static void cf_preprocess_addtoken(struct cf_preprocessor *pp, cf_token_array_t *dst, struct cf_token **p_cur_token)
{
	struct cf_walker walker;

	if (pp->ignore_state) {
		(*p_cur_token)++;
		return;
	}

	da_init(walker.walks);
	da_init(walker.expanding);

	cf_walk_token(pp, &walker, dst, p_cur_token, *p_cur_token, NULL);
	while (walker.walks.num)
		cf_walk_step(pp, &walker);

	da_free(walker.walks);
	da_free(walker.expanding);
}

static void cf_preprocess_tokens(struct cf_preprocessor *pp, struct cf_token **p_cur_token)
{
	bool newline = true;
	bool preprocessor_line = false;
	struct cf_token *cur_token = *p_cur_token;
	cf_block_array_t blocks;

	da_init(blocks);

	while (cur_token->type != CFTOKEN_NONE) {
		if (cur_token->type != CFTOKEN_SPACETAB && cur_token->type != CFTOKEN_NEWLINE) {
			if (preprocessor_line) {
				cf_pp_adderror_expected_newline(pp, cur_token);
				if (!go_to_newline(&cur_token))
					break;
			}

			if (newline && *cur_token->str.array == '#') {
				next_token(&cur_token, true);
				preprocessor_line = true;
				cf_preprocessor(pp, &blocks, &cur_token);
				continue;
			}

			newline = false;
		}

		if (cur_token->type == CFTOKEN_NEWLINE) {
			newline = true;
			preprocessor_line = false;
		} else if (cur_token->type == CFTOKEN_NONE) {
			break;
		}

		cf_preprocess_addtoken(pp, &pp->tokens, &cur_token);
	}

	/* the tokens ended inside these blocks, innermost first */
	while (blocks.num) {
		cf_pp_adderror_unexpected_endif_eof(pp, cur_token);
		pp->ignore_state = ((struct cf_block *)da_end(blocks))->outer_ignore;
		da_pop_back(blocks);
	}
	da_free(blocks);

	*p_cur_token = cur_token;
}

void cf_preprocessor_init(struct cf_preprocessor *pp)
{
	da_init(pp->defines);
	da_init(pp->sys_include_dirs);
	da_init(pp->dependencies);
	da_init(pp->tokens);
	pp->lex = NULL;
	pp->ed = NULL;
	pp->ignore_state = false;
}

void cf_preprocessor_free(struct cf_preprocessor *pp)
{
	struct cf_lexer *dependencies = pp->dependencies.array;
	char **sys_include_dirs = pp->sys_include_dirs.array;
	struct cf_def *defs = pp->defines.array;
	size_t i;

	for (i = 0; i < pp->defines.num; i++)
		cf_def_free(defs + i);
	for (i = 0; i < pp->sys_include_dirs.num; i++)
		bfree(sys_include_dirs[i]);
	for (i = 0; i < pp->dependencies.num; i++)
		cf_lexer_free(dependencies + i);

	da_free(pp->defines);
	da_free(pp->sys_include_dirs);
	da_free(pp->dependencies);
	da_free(pp->tokens);

	pp->lex = NULL;
	pp->ed = NULL;
	pp->ignore_state = false;
}

bool cf_preprocess(struct cf_preprocessor *pp, struct cf_lexer *lex, struct error_data *ed)
{
	struct cf_token *token = cf_lexer_get_tokens(lex);
	if (!token)
		return false;

	pp->ed = ed;
	pp->lex = lex;
	cf_preprocess_tokens(pp, &token);
	da_push_back(pp->tokens, token);

	return !lex->unexpected_eof;
}

void cf_preprocessor_add_def(struct cf_preprocessor *pp, struct cf_def *def)
{
	struct cf_def *existing = cf_preprocess_get_def(pp, &def->name.str);

	if (existing) {
		struct dstr name;
		dstr_init_copy_strref(&name, &def->name.str);
		cf_addwarning(pp, &def->name, "Token $1 already defined", name.array, NULL, NULL);
		cf_addwarning(pp, &existing->name, "Previous definition of $1 is here", name.array, NULL, NULL);

		cf_def_free(existing);
		memcpy(existing, def, sizeof(struct cf_def));
	} else {
		da_push_back(pp->defines, def);
	}
}

void cf_preprocessor_remove_def(struct cf_preprocessor *pp, const char *def_name)
{
	struct strref ref;
	ref.array = def_name;
	ref.len = strlen(def_name);
	cf_preprocess_remove_def_strref(pp, &ref);
}

/* File-local macros (BUILD.md): out of the next file in the unity group. */
#undef INVALID_INDEX
