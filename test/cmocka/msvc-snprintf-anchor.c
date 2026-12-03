/*
 * Linked into standalone Windows Rust-static Tier 2 executables (#6102).
 *
 * The cmocka import library exports snprintf, and the prebuilt jansson.lib
 * objects carry UCRT's inline snprintf as a COMDAT. When a Rust archive
 * member that is later discarded by /OPT:REF still references json_*, link.exe
 * resolves snprintf from cmocka.lib first and then reports LNK2005 against
 * jansson's copy. Taking the address here emits UCRT's inline snprintf into a
 * linked object, so snprintf is defined before any library is searched and
 * every jansson copy folds into it.
 */
#include <stddef.h>
#include <stdio.h>

int (*const obs_test_msvc_snprintf_anchor)(char *, size_t, const char *, ...) = snprintf;
