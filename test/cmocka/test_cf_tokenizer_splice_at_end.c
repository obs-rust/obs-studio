#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdlib.h>
#include <string.h>
#include <cmocka.h>

#include <util/bmem.h>
#include <util/cf-lexer.h>

/* #6501: a comment or string that ends in a line splice at the very end of
 * the text must stop the cf tokenizer at the terminator. The C tokenizer
 * stepped past the NUL after skipping the splice and kept reading (and, for
 * a string, writing) beyond the text; the Rust one read a NUL there but still
 * ended one byte past the text. The lexer works on its own exactly sized
 * copy of the text (lexer_start), so a read past it is a heap overread. */

static void check_lex(const char *src, bool ok, const char *reformatted, enum cf_token_type type)
{
	long allocs = bnum_allocs();
	struct cf_lexer lex;
	const size_t len = strlen(src);

	cf_lexer_init(&lex);
	assert_int_equal(cf_lexer_lex(&lex, src, "t.c"), ok);

	const char *text = lex.base_lexer.text;
	assert_non_null(text);
	assert_ptr_equal(lex.base_lexer.offset, text + len);

	/* the merged text holds no NUL before write_offset */
	assert_int_equal(strlen(lex.reformatted), (size_t)(lex.write_offset - lex.reformatted));
	assert_string_equal(lex.reformatted, reformatted);

	struct cf_token *tokens = cf_lexer_get_tokens(&lex);
	assert_true(lex.tokens.num >= 2);
	assert_int_equal(tokens[0].type, type);
	for (size_t i = 0; i < lex.tokens.num; i++) {
		const struct cf_token *tok = tokens + i;
		assert_true(tok->unmerged_str.array >= text);
		/* a string's unmerged_str counts its opening quote twice, so it
		 * can reach the terminator, never pass it */
		assert_true(tok->unmerged_str.array + tok->unmerged_str.len <= text + len + 1);
		assert_true(tok->str.array + tok->str.len <= lex.write_offset);
	}
	struct cf_token *end = tokens + lex.tokens.num - 1;
	assert_int_equal(end->type, CFTOKEN_NONE);
	assert_ptr_equal(end->unmerged_str.array, text + len);

	cf_lexer_free(&lex);
	assert_int_equal(bnum_allocs(), allocs);
}

static void line_comment_ending_in_a_splice(void **state)
{
	(void)state;
	check_lex("// x\\\n", true, " ", CFTOKEN_SPACETAB);
	check_lex("// x\\\r\n", true, " ", CFTOKEN_SPACETAB);
}

static void block_comment_ending_in_a_splice(void **state)
{
	(void)state;
	/* an unterminated block comment: cf_lexer_lex reports the early end */
	check_lex("/* x\\\n", false, " ", CFTOKEN_SPACETAB);
	check_lex("/* x*\\\n", false, " ", CFTOKEN_SPACETAB);
}

static void string_ending_in_a_splice(void **state)
{
	(void)state;
	check_lex("\"x\\\n", true, "\"x", CFTOKEN_STRING);
	check_lex("'x\\\r\n", true, "'x", CFTOKEN_STRING);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(line_comment_ending_in_a_splice),
		cmocka_unit_test(block_comment_ending_in_a_splice),
		cmocka_unit_test(string_ending_in_a_splice),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
