/* The public headers leave the printf format attribute out for every _MSC_VER
 * compiler, clang-cl included. libobs's own files declare it here, so clang-cl
 * checks these functions and the format strings they pass on. No include guard:
 * this file defines nothing, and declares nothing for other compilers. */
#if defined(_MSC_VER) && defined(__clang__)
#define PRINTF_CHECK(f, a) __attribute__((__format__(__printf__, f, a)))

PRINTF_CHECK(2, 3) void dstr_printf(struct dstr *dst, const char *format, ...);
PRINTF_CHECK(2, 3) void dstr_catf(struct dstr *dst, const char *format, ...);
PRINTF_CHECK(2, 0) void dstr_vprintf(struct dstr *dst, const char *format, va_list args);
PRINTF_CHECK(2, 0) void dstr_vcatf(struct dstr *dst, const char *format, va_list args);
PRINTF_CHECK(2, 3) void os_process_args_add_argf(struct os_process_args *args, const char *format, ...);
PRINTF_CHECK(2, 3) const char *profile_store_name(profiler_name_store_t *store, const char *format, ...);

#undef PRINTF_CHECK
#endif
