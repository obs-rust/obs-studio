#include <stdarg.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <setjmp.h>
#include <stdio.h>
#include <string.h>
#include <cmocka.h>

#include <graphics/shader-parser.h>

/*
 * Characterization of the shader parser's entry, parameter and function
 * steps through the real libobs (#1785): shader_parse() on a shader's text,
 * then everything it kept, written out and compared whole:
 *
 *   ok <shader_parse()'s result>
 *   param <type> <name> kind <var_type> count <array_count> gl <id>
 *         default [<bytes>]
 *   func <name> -> <return_type> : <mapping> body <start>..<end>
 *     arg <type> <name> : <mapping> kind <var_type> gl <id>
 *   struct <name> { <type> <name>[ : <mapping>]; ... }
 *   sampler <name> { <state> = <value>; ... }
 *   error <row>:<column> <level> <text>
 *
 * Each item in the order the parser pushed it, then every error in the
 * order it was added. func.start and func.end are the token texts they
 * point at, END being the terminator; the default value is the bytes the
 * C pushes into shader_var.default_val, one by one. The params show where
 * the parser went on after a step stopped. These pin the current C
 * behaviour; cases marked "characterized, not endorsed" are odd but real.
 * No display and no graphics context, so it runs on every platform.
 */

struct parse_case {
	const char *text;
	const char *expected;
};

static char dump_buf[8192];
static size_t dump_len;

static void dump_cat(const char *fmt, ...)
{
	va_list args;
	int n;

	va_start(args, fmt);
	n = vsnprintf(dump_buf + dump_len, sizeof(dump_buf) - dump_len, fmt, args);
	va_end(args);
	if (n > 0)
		dump_len += (size_t)n;
	if (dump_len >= sizeof(dump_buf))
		dump_len = sizeof(dump_buf) - 1;
}

static const char *str_or_null(const char *s)
{
	return s ? s : "(null)";
}

/* The text of the token `t`, or `END` at the terminator. */
static void dump_token(const struct cf_token *t, char *buf, size_t size)
{
	if (!t)
		snprintf(buf, size, "(null)");
	else if (t->type == CFTOKEN_NONE)
		snprintf(buf, size, "END");
	else
		snprintf(buf, size, "%.*s", (int)t->str.len, t->str.array ? t->str.array : "");
}

static void dump_bytes(const uint8_t *bytes, size_t len)
{
	dump_cat("[");
	for (size_t i = 0; i < len; i++)
		dump_cat(i ? " %02x" : "%02x", (unsigned)bytes[i]);
	dump_cat("]");
}

static const char *dump(struct shader_parser *sp, bool ok)
{
	dump_len = 0;
	dump_buf[0] = 0;
	dump_cat("ok %d\n", ok ? 1 : 0);

	for (size_t i = 0; i < sp->params.num; i++) {
		struct shader_var *var = sp->params.array + i;

		dump_cat("param %s %s kind %d count %d gl %zu default ", str_or_null(var->type), str_or_null(var->name),
			 (int)var->var_type, var->array_count, var->gl_sampler_id);
		dump_bytes(var->default_val.array, var->default_val.num);
		dump_cat("\n");
	}
	for (size_t i = 0; i < sp->funcs.num; i++) {
		struct shader_func *func = sp->funcs.array + i;
		char start[128], end[128];

		dump_token(func->start, start, sizeof(start));
		dump_token(func->end, end, sizeof(end));
		dump_cat("func %s -> %s : %s body %s..%s\n", str_or_null(func->name), str_or_null(func->return_type),
			 str_or_null(func->mapping), start, end);
		for (size_t j = 0; j < func->params.num; j++) {
			struct shader_var *var = func->params.array + j;

			dump_cat("  arg %s %s : %s kind %d gl %zu\n", str_or_null(var->type), str_or_null(var->name),
				 str_or_null(var->mapping), (int)var->var_type, var->gl_sampler_id);
		}
	}
	for (size_t i = 0; i < sp->structs.num; i++) {
		struct shader_struct *st = sp->structs.array + i;

		dump_cat("struct %s {", str_or_null(st->name));
		for (size_t j = 0; j < st->vars.num; j++) {
			struct shader_var *var = st->vars.array + j;

			dump_cat(" %s %s", str_or_null(var->type), str_or_null(var->name));
			if (var->mapping)
				dump_cat(" : %s", var->mapping);
			dump_cat(";");
		}
		dump_cat(" }\n");
	}
	for (size_t i = 0; i < sp->samplers.num; i++) {
		struct shader_sampler *ss = sp->samplers.array + i;

		dump_cat("sampler %s {", str_or_null(ss->name));
		for (size_t j = 0; j < ss->states.num; j++)
			dump_cat(" %s = %s;", str_or_null(ss->states.array[j]),
				 j < ss->values.num ? str_or_null(ss->values.array[j]) : "(none)");
		if (ss->values.num != ss->states.num)
			dump_cat(" (%zu values)", ss->values.num);
		dump_cat(" }\n");
	}
	for (size_t i = 0; i < sp->cfp.error_list.errors.num; i++) {
		struct error_item *err = sp->cfp.error_list.errors.array + i;

		dump_cat("error %u:%u %d %s\n", (unsigned)err->row, (unsigned)err->column, err->level,
			 str_or_null(err->error));
	}
	return dump_buf;
}

static void check_cases(const struct parse_case *cases, size_t count)
{
	size_t failed = 0;

	for (size_t i = 0; i < count; i++) {
		struct shader_parser sp;
		bool ok;
		const char *got;

		shader_parser_init(&sp);
		ok = shader_parse(&sp, cases[i].text, "test_shader_parse");
		got = dump(&sp, ok);
		if (strcmp(got, cases[i].expected) != 0) {
			fprintf(stderr, "case %zu: %s\n--- expected\n%s--- got\n%s", i, cases[i].text,
				cases[i].expected, got);
			failed++;
		}
		shader_parser_free(&sp);
	}

	if (failed) {
		fprintf(stderr, "%zu of %zu cases differ\n", failed, count);
		fail();
	}
}

#define CHECK_CASES(cases) check_cases(cases, sizeof(cases) / sizeof(cases[0]))

/* ------------------------------------------------------------------------ */

static const struct parse_case param_cases[] = {
	{
		"uniform float4x4 ViewProj;\nuniform float4 color;\nconst float k;\n",
		"ok 1\nparam float4x4 ViewProj kind 3 count 0 gl 18446744073709551615 default []\nparam float4 color kind 3 count 0 gl 18446744073709551615 default []\nparam float k kind 4 count 0 gl 18446744073709551615 default []\n",
	},
	{
		"uniform float f = 1.5;\nuniform int i = -3;\nuniform float g = -2.5;\n",
		"ok 1\nparam float f kind 3 count 0 gl 18446744073709551615 default [00 00 c0 3f]\nparam int i kind 3 count 0 gl 18446744073709551615 default [fd ff ff ff]\nparam float g kind 3 count 0 gl 18446744073709551615 default [00 00 20 c0]\n",
	},
	{
		/* Characterized, not endorsed: a count that is not all digits
		 * drops the declaration, and the '-1]' after it is then read as
		 * a declaration of its own, adding "Expected 'type'" on the
		 * '-'. */
		"uniform float f[3];\nuniform int i[-1];\nuniform float4 v[2];\n",
		"ok 0\nparam float f kind 3 count 3 gl 18446744073709551615 default []\nparam float4 v kind 3 count 2 gl 18446744073709551615 default []\nerror 2:15 0 Expected 'type'\n",
	},
	{
		"uniform float4x4 m = {1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16};\n",
		"ok 1\nparam float4x4 m kind 3 count 0 gl 18446744073709551615 default [00 00 80 3f 00 00 00 40 00 00 40 40 00 00 80 40 00 00 a0 40 00 00 c0 40 00 00 e0 40 00 00 00 41 00 00 10 41 00 00 20 41 00 00 30 41 00 00 40 41 00 00 50 41 00 00 60 41 00 00 70 41 00 00 80 41]\n",
	},
	{
		"uniform float2x2 m2 = {1,2,3,4};\nuniform float3 f3 = {1,2,3};\n",
		"ok 1\nparam float2x2 m2 kind 3 count 0 gl 18446744073709551615 default [00 00 80 3f 00 00 00 40 00 00 40 40 00 00 80 40]\nparam float3 f3 kind 3 count 0 gl 18446744073709551615 default [00 00 80 3f 00 00 00 40 00 00 40 40]\n",
	},
};

static const struct parse_case func_cases[] = {
	{
		"float4 main(float4 pos : POSITION, uniform float2 uv : TEXCOORD0) : COLOR\n{\n\treturn pos;\n}\n",
		"ok 1\nfunc main -> float4 : COLOR body {..END\n  arg float4 pos : POSITION kind 0 gl 0\n  arg float2 uv : TEXCOORD0 kind 3 gl 0\n",
	},
	{
		/* No mapping: the C keeps a NULL mapping, and the end of the text
		 * after the body is the terminator. */
		"float f() { return 1.0; }\n",
		"ok 1\nfunc f -> float : (null) body {..END\n",
	},
	{
		/* The function after a body is where its end points, and the
		 * input and output keywords are the params' var_type. */
		"float4 h(inout float4 p : COLOR) : COLOR { p *= 2.0; return p; }\nfloat4 g(float4 p) : COLOR { return h(p); }\n",
		"ok 1\nfunc h -> float4 : COLOR body {..float4\n  arg float4 p : COLOR kind 1 gl 0\nfunc g -> float4 : COLOR body {..END\n  arg float4 p : (null) kind 0 gl 0\n",
	},
};

static const struct parse_case block_cases[] = {
	{
		/* Blocks and the steps after them, in one text. */
		"struct S { float4 pos : POSITION; float2 uv : TEXCOORD0; };\nsampler_state s { Filter = Linear; AddressU = Clamp; };\nuniform float4x4 w;\nfloat4 f4(float4 p) : COLOR { return p; }\n",
		"ok 1\nparam float4x4 w kind 3 count 0 gl 18446744073709551615 default []\nfunc f4 -> float4 : COLOR body {..END\n  arg float4 p : (null) kind 0 gl 0\nstruct S { float4 pos : POSITION; float2 uv : TEXCOORD0; }\nsampler s { Filter = Linear; AddressU = Clamp; }\n",
	},
};

static const struct parse_case error_cases[] = {
	{
		/* Characterized, not endorsed: the bad assignment drops the param
		 * and leaves the cursor on '=', which starts the next declaration. */
		"uniform bool b = true;\n",
		"ok 0\nerror 1:16 0 Invalid type 'bool' used for assignment\nerror 1:16 0 Expected 'type'\n",
	},
	{
		"const uniform float f(float a) { return a; }\n",
		"ok 0\nfunc f -> float : (null) body {..END\n  arg float a : (null) kind 0 gl 0\nerror 1:22 0 'const' keyword cannot be used with a function\nerror 1:22 0 'uniform' keyword cannot be used with a function\n",
	},
	{
		/* A code segment is skipped to its '}'; nothing is pushed. */
		"{ unexpected; }\n",
		"ok 0\nerror 1:1 0 Unexpected code segment\n",
	},
	{
		/* Characterized, not endorsed: the row count is invalid, but the
		 * five values are read anyway and the param is kept. */
		"uniform float5 v = {1,2,3,4,5};\n",
		"ok 0\nparam float5 v kind 3 count 0 gl 18446744073709551615 default [00 00 80 3f 00 00 00 40 00 00 40 40 00 00 80 40 00 00 a0 40]\nerror 1:18 0 Invalid row count\n",
	},
};

static const struct parse_case cut_short_cases[] = {
	{
		"uniform float x",
		"ok 0\nerror 1:16 0 Unexpected EOF\n",
	},
	{
		"uniform float4 m = {",
		"ok 0\nerror 1:21 0 Unexpected EOF\n",
	},
	{
		"float4 f(float4 p",
		"ok 0\nerror 1:18 0 Unexpected EOF\n",
	},
	{
		"struct S { float4 p",
		"ok 0\nerror 1:20 0 Unexpected EOF\n",
	},
	{
		"sampler_state s { Filter",
		"ok 0\nerror 1:25 0 Unexpected EOF\n",
	},
};

static const struct parse_case whole_cases[] = {
	{
		"uniform float4x4 ViewProj;\n\nstruct vertex_data { float4 pos : POSITION; float2 uv : TEXCOORD0; };\n\nvertex_data VS(vertex_data v) { return v; }\n\nfloat4 PS(vertex_data v) : COLOR\n{\n\treturn v.pos;\n}\n",
		"ok 1\nparam float4x4 ViewProj kind 3 count 0 gl 18446744073709551615 default []\nfunc VS -> vertex_data : (null) body {..float4\n  arg vertex_data v : (null) kind 0 gl 0\nfunc PS -> float4 : COLOR body {..END\n  arg vertex_data v : (null) kind 0 gl 0\nstruct vertex_data { float4 pos : POSITION; float2 uv : TEXCOORD0; }\n",
	},
};

static void params(void **state)
{
	(void)state;
	CHECK_CASES(param_cases);
}

static void funcs(void **state)
{
	(void)state;
	CHECK_CASES(func_cases);
}

static void blocks(void **state)
{
	(void)state;
	CHECK_CASES(block_cases);
}

static void errors(void **state)
{
	(void)state;
	CHECK_CASES(error_cases);
}

static void cut_short(void **state)
{
	(void)state;
	CHECK_CASES(cut_short_cases);
}

static void whole_shader(void **state)
{
	(void)state;
	CHECK_CASES(whole_cases);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(params), cmocka_unit_test(funcs),     cmocka_unit_test(blocks),
		cmocka_unit_test(errors), cmocka_unit_test(cut_short), cmocka_unit_test(whole_shader),
	};

	return cmocka_run_group_tests(tests, NULL, NULL);
}
