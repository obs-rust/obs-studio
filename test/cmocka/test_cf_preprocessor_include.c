#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdlib.h>
#include <string.h>
#include <cmocka.h>

#include <util/bmem.h>
#include <util/cf-lexer.h>
#include <util/platform.h>

/* #6524: #include in the cf preprocessor. Theme files and the shader text of
 * plugins go through it. Each case here overflowed the stack, dereferenced
 * NULL or read freed memory before its fix, in the C code, the Rust port or
 * both. test_cf_preprocessor.c has the characterization of correct input. */

#define DIR "cf_pp_include"
#define MAIN DIR "/main.c"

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

/* As check_pp in test_cf_preprocessor.c. */
static void check_pp(const char *src, const char *file, const char *out, size_t ntok, size_t defines, size_t deps,
		     size_t errors, const char *msg)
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

	assert_true(cf_lexer_lex(&lex, src, file));
	assert_true(cf_preprocess(&pp, &lex, &ed));

	join_tokens(cf_preprocessor_get_tokens(&pp), buf, sizeof(buf), &count);
	assert_string_equal(buf, out);
	assert_int_equal(count, ntok);
	assert_int_equal(pp.defines.num, defines);
	assert_int_equal(pp.dependencies.num, deps);

	if (msg) {
		char *text = error_data_buildstring(&ed);
		assert_int_equal(ed.errors.num, errors);
		assert_string_equal(text, msg);
		bfree(text);
	} else {
		assert_int_equal(ed.errors.num, 0);
	}

	error_data_free(&ed);
	cf_preprocessor_free(&pp);
	cf_lexer_free(&lex);
	assert_int_equal(bnum_allocs(), allocs);
}

static void write_file(const char *path, const char *text)
{
	assert_true(os_quick_write_utf8_file(path, text, strlen(text), false));
}

static const char *const files[][2] = {
	{DIR "/self.inc", "#include \"self.inc\"\nfrom_self\n"},
	{DIR "/x.inc", "#include \"y.inc\"\nfrom_x\n"},
	{DIR "/y.inc", "#include \"x.inc\"\nfrom_y\n"},
	{DIR "/a.inc", "#define A_VAL 1\nfrom_a\n"},
	{DIR "/e.inc", "ok\n#undef 3\n"},
	{DIR "/empty.inc", ""},
};
#define NUM_FILES (sizeof(files) / sizeof(files[0]))

static int setup_files(void **state)
{
	UNUSED_PARAMETER(state);

	os_mkdir(DIR);
	for (size_t i = 0; i < NUM_FILES; i++)
		write_file(files[i][0], files[i][1]);
	return 0;
}

static int teardown_files(void **state)
{
	UNUSED_PARAMETER(state);

	for (size_t i = 0; i < NUM_FILES; i++)
		os_unlink(files[i][0]);
	os_rmdir(DIR);
	return 0;
}

/* A file is not included again inside its own include, without an error:
 * the rule #6525 has for a define. It stays includable after that. */
static void include_cycle_test(void **state)
{
	UNUSED_PARAMETER(state);

	check_pp("#include \"self.inc\"\nx", MAIN, "\nfrom_self\n\nx", 5, 0, 1, 0, NULL);
	check_pp("#include \"self.inc\"\n#include \"self.inc\"\nx", MAIN, "\nfrom_self\n\n\nfrom_self\n\nx", 9, 0, 1, 0,
		 NULL);

	/* two files that include each other */
	check_pp("#include \"x.inc\"\nz", MAIN, "\nfrom_y\n\nfrom_x\n\nz", 8, 0, 2, 0, NULL);
}

/* The tokens of an included file point to a lexer that lives until
 * cf_preprocessor_free. C lexed into a stack variable, so their lex pointed
 * to a returned stack frame (ASan: stack-use-after-return, with
 * ASAN_OPTIONS=detect_stack_use_after_return=1). */
static void included_tokens_lexer_test(void **state)
{
	UNUSED_PARAMETER(state);

	long allocs = bnum_allocs();
	struct cf_lexer lex;
	struct cf_preprocessor pp;
	struct error_data ed;
	size_t included = 0;

	cf_lexer_init(&lex);
	cf_preprocessor_init(&pp);
	error_data_init(&ed);

	assert_true(cf_lexer_lex(&lex, "#include \"a.inc\"\nA_VAL x", MAIN));
	assert_true(cf_preprocess(&pp, &lex, &ed));

	for (struct cf_token *tok = cf_preprocessor_get_tokens(&pp); tok->type != CFTOKEN_NONE; tok++) {
		if (tok->lex == &lex)
			continue;
		assert_non_null(tok->lex);
		assert_string_equal(tok->lex->file, DIR "/a.inc");
		included++;
	}
	assert_int_equal(included, 4);

	error_data_free(&ed);
	cf_preprocessor_free(&pp);
	cf_lexer_free(&lex);
	assert_int_equal(bnum_allocs(), allocs);
}

/* An error in an included file is at its position in that file. C counted it
 * in the main text, reading past its end. */
static void included_error_position_test(void **state)
{
	UNUSED_PARAMETER(state);

	check_pp("#include \"e.inc\"\nx", MAIN, "ok\n\n\nx", 5, 0, 1, 1, DIR "/e.inc (2, 8): Expected identifier\n");
}

/* An empty included file adds nothing. C dereferenced its NULL token array,
 * and on a second include its NULL file name. */
static void empty_include_test(void **state)
{
	UNUSED_PARAMETER(state);

	check_pp("#include \"empty.inc\"\nx", MAIN, "\nx", 2, 0, 1, 0, NULL);
	check_pp("#include \"empty.inc\"\n#include \"empty.inc\"\nx", MAIN, "\n\nx", 3, 0, 2, 0, NULL);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(include_cycle_test),
		cmocka_unit_test(included_tokens_lexer_test),
		cmocka_unit_test(included_error_position_test),
		cmocka_unit_test(empty_include_test),
	};

	return cmocka_run_group_tests(tests, setup_files, teardown_files);
}
