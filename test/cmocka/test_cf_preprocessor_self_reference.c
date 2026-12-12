#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdlib.h>
#include <string.h>
#include <cmocka.h>

#include <util/bmem.h>
#include <util/cf-lexer.h>

/* #6525: the cf preprocessor does not expand a name again inside its own
 * expansion (the C rule). A define that refers to itself, directly or
 * through other defines, used to recurse until the stack overflowed; now its
 * name is left as a plain token. A name stays expandable in its own macro
 * arguments. */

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

static void check_pp(const char *src, const char *out, size_t ntok, size_t defines)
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

	assert_true(cf_lexer_lex(&lex, src, "t.c"));
	assert_true(cf_preprocess(&pp, &lex, &ed));

	join_tokens(cf_preprocessor_get_tokens(&pp), buf, sizeof(buf), &count);
	assert_string_equal(buf, out);
	assert_int_equal(count, ntok);
	assert_int_equal(pp.defines.num, defines);
	assert_int_equal(ed.errors.num, 0);

	error_data_free(&ed);
	cf_preprocessor_free(&pp);
	cf_lexer_free(&lex);
	assert_int_equal(bnum_allocs(), allocs);
}

static void direct_self_reference(void **state)
{
	(void)state;
	check_pp("#define A A\nA", "\n A", 3, 1);
	check_pp("#define A A\nA A", "\n A  A", 6, 1);
}

static void mutual_self_reference(void **state)
{
	(void)state;
	check_pp("#define A B\n#define B A\nA", "\n\n  A", 5, 2);
	check_pp("#define A B\n#define B A\nB", "\n\n  B", 5, 2);
}

static void macro_self_reference(void **state)
{
	(void)state;
	check_pp("#define F(x) F(x)\nF(1)", "\n F( 1 )", 8, 1);
}

static void macro_argument_still_expands(void **state)
{
	(void)state;
	check_pp("#define ADD(a, b) (a+b)\nADD(ADD(1,2), 3)", "\n (  ( 1 + 2 ) +  3 )", 21, 1);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(direct_self_reference),
		cmocka_unit_test(mutual_self_reference),
		cmocka_unit_test(macro_self_reference),
		cmocka_unit_test(macro_argument_still_expands),
	};

	return cmocka_run_group_tests(tests, NULL, NULL);
}
