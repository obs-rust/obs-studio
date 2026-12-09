/* Test-only oracle: the cf preprocessor's struct layouts as the C compiler
 * sees them (util/cf-lexer.h), for the Tier 2 layout test and the Tier 3
 * parity test. The preprocessor's functions are compiled by oracle/decl.c,
 * which includes util/cf-lexer.c.h under the oracle_* names; this file only
 * adds the layouts, so the two do not define a symbol twice. */
#include <stddef.h>

#include "util/cf-lexer.h"

/* The declarations are part of the macros: the exports have no header. */
#define LAYOUT(type)                          \
	size_t oracle_##type##_size(void);    \
	size_t oracle_##type##_align(void);   \
	size_t oracle_##type##_size(void)     \
	{                                     \
		return sizeof(struct type);   \
	}                                     \
	size_t oracle_##type##_align(void)    \
	{                                     \
		return _Alignof(struct type); \
	}
#define OFFSET(type, field)                          \
	size_t oracle_##type##_offset_##field(void); \
	size_t oracle_##type##_offset_##field(void)  \
	{                                            \
		return offsetof(struct type, field); \
	}

LAYOUT(cf_preprocessor)
OFFSET(cf_preprocessor, lex)
OFFSET(cf_preprocessor, ed)
OFFSET(cf_preprocessor, defines)
OFFSET(cf_preprocessor, sys_include_dirs)
OFFSET(cf_preprocessor, dependencies)
OFFSET(cf_preprocessor, tokens)
OFFSET(cf_preprocessor, ignore_state)

LAYOUT(cf_def)
OFFSET(cf_def, name)
OFFSET(cf_def, params)
OFFSET(cf_def, tokens)
OFFSET(cf_def, macro)
