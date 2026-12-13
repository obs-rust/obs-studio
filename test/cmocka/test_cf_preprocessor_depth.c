#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdlib.h>
#include <string.h>
#include <cmocka.h>

#include <util/bmem.h>
#include <util/cf-lexer.h>
#include <util/dstr.h>
#include <util/threading.h>

/* #6500: the nesting depth of a source is bounded only by its length. The
 * cases run on a thread with the 512 KiB stack of a macOS secondary thread
 * (the graphics thread preprocesses effects). Before the fix each level took
 * a few hundred bytes of stack, so these inputs overflowed it, in the C code
 * and in the Rust port. cmocka asserts only on the test's own thread, so the
 * worker records what the test checks. */
#define DEEP_STACK (512 * 1024)
#define DEEP_LEVELS 5000
/* Each level keeps its arguments, so the memory is quadratic. */
#define DEEP_PARAM_LEVELS 1200
/* These walks are not quadratic, or take only a few bytes per level. */
#define DEEP_IF_LEVELS 20000

struct deep_result {
	const char *src;
	char text[32]; /* the tokens that are not spaces or newlines */
	size_t errors;
	bool ok;
};

static void *deep_run(void *arg)
{
	struct deep_result *res = arg;
	struct cf_lexer lex;
	struct cf_preprocessor pp;
	struct error_data ed;
	size_t used = 0;

	cf_lexer_init(&lex);
	cf_preprocessor_init(&pp);
	error_data_init(&ed);

	res->ok = cf_lexer_lex(&lex, res->src, "t.c") && cf_preprocess(&pp, &lex, &ed);
	for (struct cf_token *tok = cf_preprocessor_get_tokens(&pp); tok->type != CFTOKEN_NONE; tok++) {
		if (tok->type == CFTOKEN_SPACETAB || tok->type == CFTOKEN_NEWLINE)
			continue;
		if (used + tok->str.len >= sizeof(res->text)) {
			res->ok = false;
			break;
		}
		memcpy(res->text + used, tok->str.array, tok->str.len);
		used += tok->str.len;
	}
	res->text[used] = 0;
	res->errors = ed.errors.num;

	error_data_free(&ed);
	cf_preprocessor_free(&pp);
	cf_lexer_free(&lex);
	return NULL;
}

/* Preprocesses res->src on a DEEP_STACK thread. */
static void run_deep(struct deep_result *res)
{
	long allocs = bnum_allocs();
	pthread_attr_t attr;
	pthread_t thread;

	assert_int_equal(pthread_attr_init(&attr), 0);
	assert_int_equal(pthread_attr_setstacksize(&attr, DEEP_STACK), 0);
	assert_int_equal(pthread_create(&thread, &attr, deep_run, res), 0);
	assert_int_equal(pthread_join(thread, NULL), 0);
	pthread_attr_destroy(&attr);
	assert_int_equal(bnum_allocs(), allocs);
}

/* The only token that is not a space or a newline is "1", with no errors. */
static void check_deep(const char *src)
{
	struct deep_result res = {.src = src};

	run_deep(&res);
	assert_true(res.ok);
	assert_string_equal(res.text, "1");
	assert_int_equal(res.errors, 0);
}

/* A chain of distinct defines, D0 to D1 to ... to 1. No name repeats, so the
 * #6525 rule does not stop it. */
static void define_chain_test(void **state)
{
	UNUSED_PARAMETER(state);

	struct dstr src = {0};
	for (int i = 0; i < DEEP_LEVELS - 1; i++)
		dstr_catf(&src, "#define D%d D%d\n", i, i + 1);
	dstr_catf(&src, "#define D%d 1\nD0", DEEP_LEVELS - 1);

	check_deep(src.array);
	dstr_free(&src);
}

/* #if on the first define of a chain follows its value through the whole
 * chain. The Rust port gave up after 32 defines. */
static void define_chain_if_test(void **state)
{
	UNUSED_PARAMETER(state);

	struct dstr src = {0};
	for (int i = 0; i < DEEP_IF_LEVELS - 1; i++)
		dstr_catf(&src, "#define D%d D%d\n", i, i + 1);
	dstr_catf(&src, "#define D%d 1\n#if D0\n1\n#endif", DEEP_IF_LEVELS - 1);

	check_deep(src.array);
	dstr_free(&src);
}

/* Macro calls nested in their own arguments, F(F(...F(1)...)). A name stays expandable in its own arguments, so each
 * "F(" is one level: about 3 bytes of input. */
static void nested_macro_args_test(void **state)
{
	UNUSED_PARAMETER(state);

	struct dstr src = {0};
	dstr_copy(&src, "#define F(a) a\n");
	for (int i = 0; i < DEEP_LEVELS; i++)
		dstr_cat(&src, "F(");
	dstr_cat(&src, "1");
	for (int i = 0; i < DEEP_LEVELS; i++)
		dstr_cat(&src, ")");

	check_deep(src.array);
	dstr_free(&src);
}

/* A parameter whose argument is a macro call that
 * passes it on, G0(x) to G1(x) to ... to x. Each level unwraps a parameter
 * inside a define inside a parameter. */
static void macro_param_chain_test(void **state)
{
	UNUSED_PARAMETER(state);

	struct dstr src = {0};
	for (int i = 0; i < DEEP_PARAM_LEVELS - 1; i++)
		dstr_catf(&src, "#define G%d(x) G%d(x)\n", i, i + 1);
	dstr_catf(&src, "#define G%d(x) x\nG0(1)", DEEP_PARAM_LEVELS - 1);

	check_deep(src.array);
	dstr_free(&src);
}

/* Nested conditional blocks are a second
 * recursion, through cf_preprocess_tokens / cf_preprocessor /
 * cf_preprocess_subblock, not the expansion walk. #ifdef X ... #endif
 * nested, with a define that keeps the inner 1 reached. */
static void nested_ifdef_test(void **state)
{
	UNUSED_PARAMETER(state);

	struct dstr src = {0};
	dstr_copy(&src, "#define X\n");
	for (int i = 0; i < DEEP_IF_LEVELS; i++)
		dstr_cat(&src, "#ifdef X\n");
	dstr_cat(&src, "1\n");
	for (int i = 0; i < DEEP_IF_LEVELS; i++)
		dstr_cat(&src, "#endif\n");

	check_deep(src.array);
	dstr_free(&src);
}

/* Nested #if blocks, the same recursion
 * reached through the comparison branch of cf_preprocess_if. */
static void nested_if_test(void **state)
{
	UNUSED_PARAMETER(state);

	struct dstr src = {0};
	for (int i = 0; i < DEEP_IF_LEVELS; i++)
		dstr_cat(&src, "#if 1\n");
	dstr_cat(&src, "1\n");
	for (int i = 0; i < DEEP_IF_LEVELS; i++)
		dstr_cat(&src, "#endif\n");

	check_deep(src.array);
	dstr_free(&src);
}

/* A long #elif chain re-reads its condition for each branch. */
static void elif_chain_test(void **state)
{
	UNUSED_PARAMETER(state);

	struct dstr src = {0};
	dstr_copy(&src, "#if 0\n2\n");
	for (int i = 0; i < DEEP_IF_LEVELS; i++)
		dstr_cat(&src, "#elif 0\n2\n");
	dstr_cat(&src, "#elif 1\n1\n#else\n2\n#endif\n");

	check_deep(src.array);
	dstr_free(&src);
}

/* #if on a define that names itself, directly or through others, has no
 * value. C followed it until the stack overflowed. */
static void define_cycle_if_test(void **state)
{
	UNUSED_PARAMETER(state);

	static const char *const sources[] = {
		"#define A A\n#if A\n1\n",
		"#define A B\n#define B A\n#if A\n1\n",
		"#define A B\n#define B C\n#define C B\n#if A == 1\n1\n",
	};

	for (size_t i = 0; i < sizeof(sources) / sizeof(sources[0]); i++) {
		struct deep_result res = {.src = sources[i]};
		run_deep(&res);
		assert_true(res.ok);
		assert_string_equal(res.text, "1");
		assert_int_equal(res.errors, 1);
	}
}

/* An argument runs only the tests whose name matches it: before the fix a
 * case crashes the process, so each one can be run on its own. */
int main(int argc, char **argv)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(define_chain_test),      cmocka_unit_test(define_chain_if_test),
		cmocka_unit_test(nested_macro_args_test), cmocka_unit_test(macro_param_chain_test),
		cmocka_unit_test(nested_ifdef_test),      cmocka_unit_test(nested_if_test),
		cmocka_unit_test(elif_chain_test),        cmocka_unit_test(define_cycle_if_test),
	};

	if (argc > 1)
		cmocka_set_test_filter(argv[1]);

	return cmocka_run_group_tests(tests, NULL, NULL);
}
