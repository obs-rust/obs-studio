#include "libobs/build/libobs-obfuscate.pch.h"

#define LOWER_HALFBYTE(x) ((x) & 0xF)
#define UPPER_HALFBYTE(x) (((x) >> 4) & 0xF)

static void deobfuscate_str(char *str, uint64_t val)
{
	uint8_t *dec_val = (uint8_t *)&val;
	int i = 0;

	while (*str != 0) {
		int pos = i / 2;
		bool bottom = (i % 2) == 0;
		uint8_t *ch = (uint8_t *)str;
		uint8_t xor = bottom ? LOWER_HALFBYTE(dec_val[pos]) : UPPER_HALFBYTE(dec_val[pos]);

		*ch ^= xor;

		if (++i == sizeof(uint64_t) * 2)
			i = 0;

		str++;
	}
}

void *ms_get_obfuscated_func(HMODULE module, const char *str, uint64_t val)
{
	char new_name[128];
	FARPROC proc;
	void *result = NULL;

	/* A name with no room for its terminator is not looked up, as
	 * GetProcAddress() gives NULL for a name it does not know (#6773). */
	if (!str || strlen(str) >= sizeof(new_name))
		return NULL;

	strcpy(new_name, str);
	deobfuscate_str(new_name, val);

	/* GetProcAddress() yields a FARPROC and this returns the object pointer
	 * its callers convert back to their own prototype; ISO C forbids the
	 * direct conversion, so copy the address through memory the way
	 * GET_DBGHELP_IMPORT (obs-win-crash-handler.c.h) does. */
	proc = GetProcAddress(module, new_name);
	memcpy(&result, &proc, sizeof(result));
	return result;
}

/* File-local macros (BUILD.md): out of the next file in the unity group. */
#undef LOWER_HALFBYTE
#undef UPPER_HALFBYTE
