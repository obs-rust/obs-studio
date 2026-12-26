/* Stand-ins for ci/uninitialized_lint.py only, never for a build that ships or runs tests: soldr's GCC 13, which
 * reports what the system's newer GCC misses, compiles against glibc 2.17. That has no libuuid, and its sys/mman.h
 * (next to this directory) has no memfd_create(). */
#pragma once

typedef unsigned char uuid_t[16];

void uuid_generate(uuid_t out);
void uuid_unparse_lower(const uuid_t uu, char *out);
