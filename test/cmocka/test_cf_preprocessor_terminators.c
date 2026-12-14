#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdlib.h>
#include <string.h>
#include <cmocka.h>

#include <util/bmem.h>
#include <util/cf-lexer.h>

/* #6523: the cf preprocessor at its end markers.
 * - An error at the end marker of a define's value (`#define G F` with a
 *   function-like F, then `G`): the marker has no lexer, and the error went
 *   through its NULL lex. It is now reported at the main file's start.
 * - A macro use whose '(' is missing at the very end of the text: the walk
 *   stepped the cursor past the end marker. It now stops on it.
 * - A define added with no tokens (cf_preprocessor_add_def, as ep_parse adds
 *   the graphics name): its value was walked through a NULL token array. It
 *   now expands to nothing. */

static void join_tokens(struct cf_token *tok, char *out, size_t out_size, size_t *count)
{
	size_t used = 0;

	*count = 0;
	out[0] = 0;
	for (; tok->type != CFTOKEN_NONE; tok++) {
		assert_true(used + tok->str.len < out_size);
		memcpy(out + used, tok->str.array, tok->str.len);
		used += tok->str.len;
		out[used] = 0;
		(*count)++;
	}
}

static void check_pp(const char *src, const char *added, const char *out, size_t ntok, const char *errors)
{
	long allocs = bnum_allocs();
	struct cf_lexer lex;
	struct cf_preprocessor pp;
	struct error_data ed;
	char buf[256];
	size_t count;

	cf_lexer_init(&lex);
	cf_preprocessor_init(&pp);
	error_data_init(&ed);

	if (added) {
		struct cf_def def;
		cf_def_init(&def);
		def.name.str.array = added;
		def.name.str.len = strlen(added);
		strref_copy(&def.name.unmerged_str, &def.name.str);
		cf_preprocessor_add_def(&pp, &def);
	}

	assert_true(cf_lexer_lex(&lex, src, "t.c"));
	assert_true(cf_preprocess(&pp, &lex, &ed));

	join_tokens(cf_preprocessor_get_tokens(&pp), buf, sizeof(buf), &count);
	assert_string_equal(buf, out);
	assert_int_equal(count, ntok);

	char *built = error_data_buildstring(&ed);
	if (errors) {
		assert_non_null(built);
		assert_string_equal(built, errors);
	} else {
		assert_null(built);
	}
	bfree(built);

	error_data_free(&ed);
	cf_preprocessor_free(&pp);
	cf_lexer_free(&lex);
	assert_int_equal(bnum_allocs(), allocs);
}

static void error_at_a_define_end_marker(void **state)
{
	(void)state;
	check_pp("#define F(x) x\n#define G F\nG", NULL, "\n\n  x", 5, "t.c (1, 1): Expected '('\n");
}

static void macro_use_at_the_end(void **state)
{
	(void)state;
	check_pp("#define F(x) x\nF", NULL, "\n x", 3, "t.c (2, 2): Expected '('\n");
	check_pp("#define F(x) x\nF(1", NULL, "\n x", 3,
		 "t.c (2, 4): Unexpected end of file\nt.c (2, 4): Expected ',' or ')'\n");
}

static void define_added_without_tokens(void **state)
{
	(void)state;
	check_pp("a _OPENGL b", "_OPENGL", "a  b", 4, NULL);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(error_at_a_define_end_marker),
		cmocka_unit_test(macro_use_at_the_end),
		cmocka_unit_test(define_added_without_tokens),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
